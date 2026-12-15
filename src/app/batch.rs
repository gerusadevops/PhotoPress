use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use image::RgbaImage;
use rayon::prelude::*;

use crate::domain::options::{ExportType, ValidatedOptions};
use crate::domain::plan::Job;
use crate::imaging::pipeline::{self, Outcome};

#[derive(Debug, Default)]
pub struct Report {
    pub total: usize,
    pub processed: usize,
    pub skipped: usize,
    pub failed: usize,
    pub errors: Vec<(PathBuf, String)>,
    pub cancelled: bool,
    pub elapsed: Duration,
    pub input_bytes: u64,
    pub output_bytes: u64,
    pub gpu: Option<String>,
    pub moved_originals: bool,
}

pub enum BatchEvent {
    Progress {
        done: usize,
        total: usize,
        current: String,
    },
    Finished(Report),
}

/// Starts the worker thread and streams progress through `sender`.
pub fn spawn(
    jobs: Vec<Job>,
    watermark: Option<Arc<RgbaImage>>,
    options: ValidatedOptions,
    cancel: Arc<AtomicBool>,
    sender: Sender<BatchEvent>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let started = Instant::now();
        crate::imaging::gpu::reset_usage();
        let total = jobs.len();
        let done = AtomicUsize::new(0);
        let processed = AtomicUsize::new(0);
        let skipped = AtomicUsize::new(0);
        let input_bytes = AtomicU64::new(0);
        let output_bytes = AtomicU64::new(0);
        let errors: Mutex<Vec<(PathBuf, String)>> = Mutex::new(Vec::new());

        jobs.par_iter().for_each(|job| {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let input_size = fs::metadata(&job.input).map(|meta| meta.len()).unwrap_or(0);
            let result = match options.export_type {
                ExportType::ProcessedImages => {
                    pipeline::process_job(job, watermark.as_deref(), &options)
                }
                ExportType::CloneSubdirectory => pipeline::clone_job(job, &options),
                ExportType::MoveSubdirectory => pipeline::move_job(job, &options),
            };
            match result {
                Ok(Outcome::Processed) => {
                    processed.fetch_add(1, Ordering::Relaxed);
                    input_bytes.fetch_add(input_size, Ordering::Relaxed);
                    output_bytes.fetch_add(
                        fs::metadata(&job.output)
                            .map(|meta| meta.len())
                            .unwrap_or(0),
                        Ordering::Relaxed,
                    );
                }
                Ok(Outcome::Skipped) => {
                    skipped.fetch_add(1, Ordering::Relaxed);
                }
                Err(error) => {
                    errors
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .push((job.input.clone(), format!("{error:#}")));
                }
            }
            let finished = done.fetch_add(1, Ordering::Relaxed) + 1;
            let _ = sender.send(BatchEvent::Progress {
                done: finished,
                total,
                current: job
                    .input
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            });
        });

        let errors = errors
            .into_inner()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let report = Report {
            total,
            processed: processed.load(Ordering::Relaxed),
            skipped: skipped.load(Ordering::Relaxed),
            failed: errors.len(),
            errors,
            cancelled: cancel.load(Ordering::Relaxed),
            elapsed: started.elapsed(),
            input_bytes: input_bytes.load(Ordering::Relaxed),
            output_bytes: output_bytes.load(Ordering::Relaxed),
            gpu: crate::imaging::gpu::was_used()
                .then(crate::imaging::gpu::active_summary)
                .flatten(),
            moved_originals: options.export_type == ExportType::MoveSubdirectory,
        };
        let _ = sender.send(BatchEvent::Finished(report));
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::options::{ExportType, Options};

    fn jpeg_bytes() -> Vec<u8> {
        let image = image::RgbImage::new(40, 30);
        let mut buffer = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buffer, 90);
        encoder.encode_image(&image).unwrap();
        buffer
    }

    #[test]
    fn report_includes_input_and_output_sizes() {
        let dir = tempfile::tempdir().unwrap();
        let job = Job {
            input: dir.path().join("photo.jpg"),
            output: dir.path().join("watermarked").join("photo.jpg"),
        };
        fs::write(&job.input, jpeg_bytes()).unwrap();

        let (sender, receiver) = std::sync::mpsc::channel();
        spawn(
            vec![job.clone()],
            None,
            ValidatedOptions::new(Options::default()).unwrap(),
            Arc::new(AtomicBool::new(false)),
            sender,
        );
        let report = loop {
            match receiver.recv().unwrap() {
                BatchEvent::Progress { .. } => continue,
                BatchEvent::Finished(report) => break report,
            }
        };

        assert_eq!(report.processed, 1);
        assert_eq!(report.input_bytes, fs::metadata(&job.input).unwrap().len());
        assert_eq!(
            report.output_bytes,
            fs::metadata(&job.output).unwrap().len()
        );
    }

    #[test]
    fn clone_batch_copies_original_bytes_and_reports_sizes() {
        let dir = tempfile::tempdir().unwrap();
        let job = Job {
            input: dir.path().join("photo.jpg"),
            output: dir.path().join("cloned").join("photo.jpg"),
        };
        let original = jpeg_bytes();
        fs::write(&job.input, &original).unwrap();

        let mut options = Options::default();
        options.compression.compression_enabled = false;
        options.export_type = ExportType::CloneSubdirectory;
        options.clone_output.subfolder = "cloned".to_string();

        let (sender, receiver) = std::sync::mpsc::channel();
        spawn(
            vec![job.clone()],
            None,
            ValidatedOptions::new(options).unwrap(),
            Arc::new(AtomicBool::new(false)),
            sender,
        );
        let report = loop {
            match receiver.recv().unwrap() {
                BatchEvent::Progress { .. } => continue,
                BatchEvent::Finished(report) => break report,
            }
        };

        assert_eq!(report.processed, 1);
        assert_eq!(fs::read(&job.output).unwrap(), original);
        assert_eq!(report.input_bytes, report.output_bytes);
    }

    #[test]
    fn move_batch_moves_original_bytes_and_reports_sizes() {
        let dir = tempfile::tempdir().unwrap();
        let job = Job {
            input: dir.path().join("photo.jpg"),
            output: dir.path().join("moved").join("photo.jpg"),
        };
        let original = jpeg_bytes();
        fs::write(&job.input, &original).unwrap();

        let mut options = Options::default();
        options.compression.compression_enabled = false;
        options.export_type = ExportType::MoveSubdirectory;
        options.move_output.subfolder = "moved".to_string();

        let (sender, receiver) = std::sync::mpsc::channel();
        spawn(
            vec![job.clone()],
            None,
            ValidatedOptions::new(options).unwrap(),
            Arc::new(AtomicBool::new(false)),
            sender,
        );
        let report = loop {
            match receiver.recv().unwrap() {
                BatchEvent::Progress { .. } => continue,
                BatchEvent::Finished(report) => break report,
            }
        };

        assert_eq!(report.processed, 1);
        assert!(!job.input.exists());
        assert_eq!(fs::read(&job.output).unwrap(), original);
        assert_eq!(report.input_bytes, report.output_bytes);
    }
}
