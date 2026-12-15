use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};

use eframe::egui;
use image::RgbaImage;

use crate::app::controller::{AppController, BatchHandle};
use crate::app::estimate::estimate_output_size;
use crate::app::preview::{self, PreviewSource};
use crate::app::scan::FolderStats;
use crate::domain::options::{ExifMode, Options};
use crate::domain::timeline::PhotoTime;
use crate::imaging::thumbs;
use crate::infra::favorites::Favorites;
use crate::infra::timestamps;
use crate::ui::state::{PreviewScanKey, THUMB_EDGE};

/// Generic background worker: requests are handled on a dedicated thread (or a
/// small Rayon pool) and results are streamed back to the UI thread.
pub struct Worker<Req, Res> {
    request_tx: Sender<Req>,
    result_rx: Receiver<Res>,
}

impl<Req, Res> Worker<Req, Res> {
    pub fn spawn(
        ctx: egui::Context,
        threads: usize,
        latest_only: bool,
        handler: impl Fn(Req) -> Res + Send + Sync + 'static,
    ) -> Self
    where
        Req: Send + 'static,
        Res: Send + 'static,
    {
        let (request_tx, request_rx) = channel::<Req>();
        let (result_tx, result_rx) = channel::<Res>();
        let pool = if threads > 1 {
            rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .ok()
        } else {
            None
        };
        let handler = Arc::new(handler);

        std::thread::spawn(move || {
            while let Ok(mut request) = request_rx.recv() {
                if latest_only {
                    while let Ok(newer) = request_rx.try_recv() {
                        request = newer;
                    }
                }
                let result_tx = result_tx.clone();
                let ctx = ctx.clone();
                let handler = Arc::clone(&handler);
                let task = move || {
                    let result = handler(request);
                    if result_tx.send(result).is_ok() {
                        ctx.request_repaint();
                    }
                };
                match &pool {
                    Some(pool) => pool.spawn(task),
                    None => task(),
                }
            }
        });

        Self {
            request_tx,
            result_rx,
        }
    }

    pub fn send(&self, request: Req) {
        let _ = self.request_tx.send(request);
    }

    pub fn try_recv(&self) -> Result<Res, TryRecvError> {
        self.result_rx.try_recv()
    }
}

pub struct ThumbnailRequest {
    pub generation: u64,
    pub index: usize,
    pub path: PathBuf,
}

pub struct ThumbnailResult {
    pub generation: u64,
    pub index: usize,
    pub image: Result<egui::ColorImage, String>,
}

struct ThumbnailJob {
    epoch: u64,
    request: ThumbnailRequest,
}

struct ThumbnailOutcome {
    epoch: u64,
    result: ThumbnailResult,
}

/// Thumbnail worker with cooperative cancellation: `cancel` bumps the epoch so
/// queued jobs are skipped and in-flight results are discarded.
pub struct ThumbnailWorker {
    worker: Worker<ThumbnailJob, ThumbnailOutcome>,
    epoch: Arc<AtomicU64>,
}

impl ThumbnailWorker {
    pub fn send(&self, request: ThumbnailRequest) {
        let epoch = self.epoch.load(Ordering::SeqCst);
        self.worker.send(ThumbnailJob { epoch, request });
    }

    pub fn cancel(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
    }

    pub fn try_recv(&self) -> Result<ThumbnailResult, TryRecvError> {
        let current = self.epoch.load(Ordering::SeqCst);
        loop {
            match self.worker.try_recv() {
                Ok(outcome) if outcome.epoch == current => return Ok(outcome.result),
                Ok(_) => continue,
                Err(error) => return Err(error),
            }
        }
    }
}

pub fn spawn_thumbnail_worker(ctx: egui::Context) -> ThumbnailWorker {
    let threads = std::thread::available_parallelism().map_or(2, |p| p.get().clamp(1, 4));
    let epoch = Arc::new(AtomicU64::new(0));
    let job_epoch = Arc::clone(&epoch);
    let worker = Worker::spawn(ctx, threads, false, move |job: ThumbnailJob| {
        let image = if job.epoch == job_epoch.load(Ordering::SeqCst) {
            thumbs::generate_square_thumbnail(&job.request.path, THUMB_EDGE)
                .map(|image| {
                    let raw = image.into_raw();
                    egui::ColorImage::from_rgba_unmultiplied(
                        [THUMB_EDGE as usize, THUMB_EDGE as usize],
                        &raw,
                    )
                })
                .map_err(|error| format!("{error:#}"))
        } else {
            Err("cancelled".to_string())
        };
        ThumbnailOutcome {
            epoch: job.epoch,
            result: ThumbnailResult {
                generation: job.request.generation,
                index: job.request.index,
                image,
            },
        }
    });
    ThumbnailWorker { worker, epoch }
}

pub struct PreviewRequest {
    pub generation: u64,
    pub path: PathBuf,
    pub exif_mode: ExifMode,
    pub options: Options,
    pub watermark_image: Option<Arc<RgbaImage>>,
    pub watermark_path: Option<PathBuf>,
}

pub struct RenderedPreview {
    pub color: egui::ColorImage,
    pub original_width: u32,
    pub original_height: u32,
    pub estimated_bytes: Option<u64>,
    pub original_bytes: Option<u64>,
    pub captured_at: Option<PhotoTime>,
}

pub struct PreviewResult {
    pub generation: u64,
    pub path: PathBuf,
    pub exif_mode: ExifMode,
    pub options: Options,
    pub watermark_path: Option<PathBuf>,
    pub result: Result<RenderedPreview, String>,
}

type PreviewCacheKey = (PathBuf, ExifMode);

const PREVIEW_CACHE_CAPACITY: usize = 4;

struct PreviewCache {
    entries: Mutex<Vec<(PreviewCacheKey, Arc<PreviewSource>)>>,
}

impl PreviewCache {
    fn new() -> Self {
        Self {
            entries: Mutex::new(Vec::new()),
        }
    }

    fn get(&self, path: &Path, mode: ExifMode) -> Option<Arc<PreviewSource>> {
        let mut entries = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        let position = entries
            .iter()
            .position(|((entry_path, entry_mode), _)| *entry_mode == mode && entry_path == path)?;
        let entry = entries.remove(position);
        let source = Arc::clone(&entry.1);
        entries.push(entry);
        Some(source)
    }

    fn contains(&self, path: &Path, mode: ExifMode) -> bool {
        let entries = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        entries
            .iter()
            .any(|((entry_path, entry_mode), _)| *entry_mode == mode && entry_path == path)
    }

    fn insert(&self, key: PreviewCacheKey, source: Arc<PreviewSource>) {
        let mut entries = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        entries.retain(|(existing, _)| *existing != key);
        entries.push((key, source));
        if entries.len() > PREVIEW_CACHE_CAPACITY {
            let excess = entries.len() - PREVIEW_CACHE_CAPACITY;
            entries.drain(..excess);
        }
    }

    fn clear(&self) {
        self.entries
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
    }
}

struct PrefetchJob {
    epoch: u64,
    paths: Vec<(PathBuf, ExifMode)>,
}

pub struct PreviewWorker {
    worker: Worker<PreviewRequest, PreviewResult>,
    prefetch_tx: Sender<PrefetchJob>,
    prefetch_epoch: Arc<AtomicU64>,
    cache: Arc<PreviewCache>,
}

impl PreviewWorker {
    pub fn send(&self, request: PreviewRequest) {
        self.worker.send(request);
    }

    pub fn try_recv(&self) -> Result<PreviewResult, TryRecvError> {
        self.worker.try_recv()
    }

    /// Decodes the given photos into the shared cache so switching to them
    /// only has to compose the final preview.
    pub fn prefetch(&self, paths: Vec<(PathBuf, ExifMode)>) {
        let epoch = self.prefetch_epoch.fetch_add(1, Ordering::SeqCst) + 1;
        let _ = self.prefetch_tx.send(PrefetchJob { epoch, paths });
    }

    pub fn cancel_prefetch(&self) {
        self.prefetch_epoch.fetch_add(1, Ordering::SeqCst);
    }

    pub fn clear_cache(&self) {
        self.cache.clear();
    }
}

pub fn spawn_preview_worker(ctx: egui::Context) -> PreviewWorker {
    let cache = Arc::new(PreviewCache::new());
    let render_cache = Arc::clone(&cache);
    let worker = Worker::spawn(ctx, 1, true, move |request: PreviewRequest| {
        let result = render_preview(&request, &render_cache);
        PreviewResult {
            generation: request.generation,
            path: request.path,
            exif_mode: request.exif_mode,
            options: request.options,
            watermark_path: request.watermark_path,
            result,
        }
    });

    let prefetch_cache = Arc::clone(&cache);
    let prefetch_epoch = Arc::new(AtomicU64::new(0));
    let job_epoch = Arc::clone(&prefetch_epoch);
    let (prefetch_tx, prefetch_rx) = channel::<PrefetchJob>();
    std::thread::spawn(move || {
        while let Ok(mut job) = prefetch_rx.recv() {
            while let Ok(newer) = prefetch_rx.try_recv() {
                job = newer;
            }
            for (path, exif_mode) in job.paths {
                if job.epoch != job_epoch.load(Ordering::SeqCst) {
                    break;
                }
                if prefetch_cache.contains(&path, exif_mode) {
                    continue;
                }
                if let Ok(source) = preview::load_preview_base(&path, exif_mode)
                    && job.epoch == job_epoch.load(Ordering::SeqCst)
                {
                    prefetch_cache.insert((path, exif_mode), Arc::new(source));
                }
            }
        }
    });

    PreviewWorker {
        worker,
        prefetch_tx,
        prefetch_epoch,
        cache,
    }
}

fn render_preview(
    request: &PreviewRequest,
    cache: &PreviewCache,
) -> Result<RenderedPreview, String> {
    let source = match cache.get(&request.path, request.exif_mode) {
        Some(source) => source,
        None => {
            let loaded = Arc::new(preview::load_preview_base(
                &request.path,
                request.exif_mode,
            )?);
            cache.insert(
                (request.path.clone(), request.exif_mode),
                Arc::clone(&loaded),
            );
            loaded
        }
    };
    let rendered = preview::compose_preview(
        &source.base,
        source.original_width,
        source.original_height,
        request.watermark_image.as_deref(),
        &request.options,
    );
    let estimated_bytes = estimate_output_size(
        &rendered,
        &request.options,
        source.original_width,
        source.original_height,
    );
    let color = egui::ColorImage::from_rgba_unmultiplied(
        [rendered.width() as usize, rendered.height() as usize],
        rendered.as_raw(),
    );
    let original_bytes = std::fs::metadata(&request.path).ok().map(|meta| meta.len());
    let captured_at = timestamps::read_photo_time(&request.path);
    Ok(RenderedPreview {
        color,
        original_width: source.original_width,
        original_height: source.original_height,
        estimated_bytes,
        original_bytes,
        captured_at,
    })
}

pub struct FolderScanRequest {
    pub generation: u64,
    pub scan_key: PreviewScanKey,
    pub options: Options,
    pub favorites: Favorites,
}

pub struct FolderScanOutput {
    pub jobs: Vec<PathBuf>,
    pub favorite_flags: Vec<bool>,
}

pub struct FolderScanResult {
    pub generation: u64,
    pub scan_key: PreviewScanKey,
    pub result: Result<FolderScanOutput, String>,
}

pub type FolderScanWorker = Worker<FolderScanRequest, FolderScanResult>;

pub fn spawn_folder_scan_worker(ctx: egui::Context) -> FolderScanWorker {
    Worker::spawn(ctx, 1, true, |request: FolderScanRequest| {
        let result =
            AppController::collect_jobs(&request.scan_key.source, &request.options).map(|jobs| {
                let jobs: Vec<PathBuf> = jobs.into_iter().map(|job| job.input).collect();
                let favorite_flags = request
                    .favorites
                    .favorite_flags(&request.scan_key.source, &jobs);
                FolderScanOutput {
                    jobs,
                    favorite_flags,
                }
            });
        FolderScanResult {
            generation: request.generation,
            scan_key: request.scan_key,
            result,
        }
    })
}

pub struct TimelineRequest {
    pub generation: u64,
    pub paths: Vec<PathBuf>,
}

pub struct TimelineResult {
    pub generation: u64,
    pub times: Vec<Option<PhotoTime>>,
}

pub type TimelineWorker = Worker<TimelineRequest, TimelineResult>;

pub fn spawn_timeline_worker(ctx: egui::Context) -> TimelineWorker {
    Worker::spawn(ctx, 1, true, |request: TimelineRequest| {
        let times = timestamps::photo_times(&request.paths);
        TimelineResult {
            generation: request.generation,
            times,
        }
    })
}

pub struct FolderStatsRequest {
    pub generation: u64,
    pub source: PathBuf,
    pub options: Options,
    pub favorites: Favorites,
}

pub struct FolderStatsResult {
    pub generation: u64,
    pub result: Result<FolderStats, String>,
}

pub type FolderStatsWorker = Worker<FolderStatsRequest, FolderStatsResult>;

pub fn spawn_folder_stats_worker(ctx: egui::Context) -> FolderStatsWorker {
    Worker::spawn(ctx, 1, true, |request: FolderStatsRequest| {
        let result =
            AppController::folder_stats(&request.source, &request.options, &request.favorites);
        FolderStatsResult {
            generation: request.generation,
            result,
        }
    })
}

pub struct StartBatchRequest {
    pub source: PathBuf,
    pub options: Options,
    pub watermark: Option<Arc<RgbaImage>>,
    pub favorites: Favorites,
}

pub struct StartBatchResult {
    pub result: Result<BatchHandle, String>,
}

pub type StartBatchWorker = Worker<StartBatchRequest, StartBatchResult>;

pub fn spawn_start_batch_worker(ctx: egui::Context) -> StartBatchWorker {
    Worker::spawn(ctx, 1, true, |request: StartBatchRequest| {
        let result = AppController::start_batch(
            &request.source,
            &request.options,
            request.watermark,
            &request.favorites,
        );
        StartBatchResult { result }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn worker_streams_results_back() {
        let worker = Worker::spawn(egui::Context::default(), 1, false, |value: u32| value * 2);
        worker.send(21);
        let result = worker
            .result_rx
            .recv_timeout(Duration::from_secs(2))
            .unwrap();
        assert_eq!(result, 42);
    }

    fn tiny_jpeg() -> Vec<u8> {
        let image = image::RgbImage::from_pixel(8, 8, image::Rgb([10, 20, 30]));
        let mut buffer = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buffer, 90);
        encoder.encode_image(&image).unwrap();
        buffer
    }

    #[test]
    fn preview_prefetch_caches_decoded_base_images() {
        let worker = spawn_preview_worker(egui::Context::default());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.jpg");
        std::fs::write(&path, tiny_jpeg()).unwrap();

        worker.prefetch(vec![(path.clone(), ExifMode::Ignore)]);
        let deadline = Instant::now() + Duration::from_secs(2);
        while !worker.cache.contains(&path, ExifMode::Ignore) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(worker.cache.contains(&path, ExifMode::Ignore));
    }

    #[test]
    fn cancelled_thumbnail_requests_are_dropped() {
        let worker = spawn_thumbnail_worker(egui::Context::default());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.jpg");
        std::fs::write(&path, tiny_jpeg()).unwrap();

        worker.send(ThumbnailRequest {
            generation: 1,
            index: 0,
            path: path.clone(),
        });
        worker.cancel();

        std::thread::sleep(Duration::from_millis(50));
        assert!(worker.try_recv().is_err());

        worker.send(ThumbnailRequest {
            generation: 1,
            index: 0,
            path,
        });
        let deadline = Instant::now() + Duration::from_secs(2);
        let result = loop {
            match worker.try_recv() {
                Ok(result) => break result,
                Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
                Err(error) => panic!("thumbnail not delivered: {error}"),
            }
        };
        assert_eq!(result.generation, 1);
        assert_eq!(result.index, 0);
        let edge = THUMB_EDGE as usize;
        assert_eq!(result.image.unwrap().resolution(), [edge, edge]);
    }
}
