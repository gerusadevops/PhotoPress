use std::path::PathBuf;
use std::sync::Arc;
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

pub type ThumbnailWorker = Worker<ThumbnailRequest, ThumbnailResult>;

pub fn spawn_thumbnail_worker(ctx: egui::Context) -> ThumbnailWorker {
    let threads = std::thread::available_parallelism().map_or(2, |p| p.get().clamp(1, 4));
    Worker::spawn(ctx, threads, false, |request: ThumbnailRequest| {
        let image = thumbs::generate_square_thumbnail(&request.path, THUMB_EDGE)
            .map(RgbaImage::into_raw)
            .map_err(|error| format!("{error:#}"));
        ThumbnailResult {
            generation: request.generation,
            index: request.index,
            image,
        }
    })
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
    use std::time::Duration;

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
}
