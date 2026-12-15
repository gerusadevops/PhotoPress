use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use eframe::egui;
use image::RgbaImage;

use crate::app::preview::{self, PreviewSource};
use crate::domain::options::ExifMode;
use crate::imaging::thumbs;
use crate::ui::state::THUMB_EDGE;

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
    pub image: Result<Vec<u8>, String>,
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
                .map(RgbaImage::into_raw)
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
}

pub struct PreviewResult {
    pub generation: u64,
    pub path: PathBuf,
    pub exif_mode: ExifMode,
    pub result: Result<PreviewSource, String>,
}

pub type PreviewWorker = Worker<PreviewRequest, PreviewResult>;

pub fn spawn_preview_worker(ctx: egui::Context) -> PreviewWorker {
    Worker::spawn(ctx, 1, true, |request: PreviewRequest| {
        let result = preview::load_preview_base(&request.path, request.exif_mode);
        PreviewResult {
            generation: request.generation,
            path: request.path,
            exif_mode: request.exif_mode,
            result,
        }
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
        assert_eq!(result.image.unwrap().len(), edge * edge * 4);
    }
}
