use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader, RgbaImage};
use rayon::prelude::*;

use super::encode;
use super::options::{ExifMode, Options};
use super::scan::Job;
use super::watermark;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Processed,
    Skipped,
}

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
}

pub enum Message {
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
    options: Options,
    cancel: Arc<AtomicBool>,
    sender: Sender<Message>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let started = Instant::now();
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
            match process_job(job, watermark.as_deref(), &options) {
                Ok(Outcome::Processed) => {
                    processed.fetch_add(1, Ordering::Relaxed);
                    input_bytes.fetch_add(
                        fs::metadata(&job.input).map(|meta| meta.len()).unwrap_or(0),
                        Ordering::Relaxed,
                    );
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
            let _ = sender.send(Message::Progress {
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
        };
        let _ = sender.send(Message::Finished(report));
    })
}

fn process_job(job: &Job, watermark: Option<&RgbaImage>, options: &Options) -> Result<Outcome> {
    if job.output.exists() && !options.overwrite {
        return Ok(Outcome::Skipped);
    }
    if !options.has_work() {
        anyhow::bail!("no stage is enabled");
    }

    let bytes = fs::read(&job.input).with_context(|| format!("reading {}", job.input.display()))?;
    let base = decode_upright(&bytes, options.exif_mode)?;

    // Compression stage first, so watermark pixel sizes refer to the final image.
    let base = if options.compression_enabled && options.resize_enabled {
        let (width, height) = options.resized_dimensions(base.width(), base.height());
        if (width, height) != (base.width(), base.height()) {
            base.resize_exact(width, height, image::imageops::FilterType::Lanczos3)
        } else {
            base
        }
    } else {
        base
    };

    let rendered = if options.watermark_enabled {
        let watermark =
            watermark.ok_or_else(|| anyhow::anyhow!("the watermark stage needs an image"))?;
        watermark::render(
            &base,
            watermark,
            options.position,
            options.watermark_size(),
            options.opacity_pct,
        )
    } else {
        base.to_rgba8()
    };

    if let Some(parent) = job.output.parent() {
        fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    }

    encode::save_jpeg(
        &rendered,
        &bytes,
        &job.output,
        options.effective_jpeg_quality(),
        options.exif_mode,
    )?;
    Ok(Outcome::Processed)
}

/// Decodes a JPEG and rotates its pixels according to the EXIF orientation.
pub fn decode_upright(bytes: &[u8], exif_mode: ExifMode) -> Result<DynamicImage> {
    let mut decoder = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .context("detecting the image format")?
        .into_decoder()
        .context("creating the JPEG decoder")?;

    let orientation = if exif_mode == ExifMode::Ignore {
        Orientation::NoTransforms
    } else {
        decoder.orientation().unwrap_or(Orientation::NoTransforms)
    };

    let mut image = DynamicImage::from_decoder(decoder).context("decoding the JPEG")?;
    image.apply_orientation(orientation);
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage, Rgba};
    use img_parts::ImageEXIF;

    fn jpeg_bytes(width: u32, height: u32, orientation: Option<u16>) -> Vec<u8> {
        let mut image = RgbImage::new(width, height);
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            *pixel = Rgb([(x % 255) as u8, (y % 255) as u8, 160]);
        }
        let mut buffer = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buffer, 95);
        encoder.encode_image(&image).unwrap();

        match orientation {
            None => buffer,
            Some(value) => {
                let mut jpeg =
                    img_parts::jpeg::Jpeg::from_bytes(bytes::Bytes::from(buffer)).unwrap();
                jpeg.set_exif(Some(bytes::Bytes::from(exif_with_orientation(value))));
                let mut out = Vec::new();
                jpeg.encoder().write_to(&mut out).unwrap();
                out
            }
        }
    }

    fn exif_with_orientation(orientation: u16) -> Vec<u8> {
        let mut exif = Vec::new();
        exif.extend_from_slice(b"II\x2a\x00");
        exif.extend_from_slice(&8u32.to_le_bytes());
        exif.extend_from_slice(&1u16.to_le_bytes());
        exif.extend_from_slice(&0x0112u16.to_le_bytes());
        exif.extend_from_slice(&3u16.to_le_bytes());
        exif.extend_from_slice(&1u32.to_le_bytes());
        exif.extend_from_slice(&orientation.to_le_bytes());
        exif.extend_from_slice(&0u16.to_le_bytes());
        exif.extend_from_slice(&0u32.to_le_bytes());
        exif
    }

    fn watermark() -> RgbaImage {
        RgbaImage::from_pixel(8, 8, Rgba([0, 0, 255, 255]))
    }

    fn job(dir: &std::path::Path, name: &str) -> Job {
        Job {
            input: dir.join(name),
            output: dir.join("watermarked").join(name),
        }
    }

    #[test]
    fn rotates_pixels_using_exif_orientation() {
        let dir = tempfile::tempdir().unwrap();
        let job = job(dir.path(), "photo.jpg");
        fs::write(&job.input, jpeg_bytes(40, 20, Some(6))).unwrap();

        let options = Options::default();

        assert_eq!(
            process_job(&job, None, &options).unwrap(),
            Outcome::Processed
        );

        let output = image::open(&job.output).unwrap();
        assert_eq!((output.width(), output.height()), (20, 40));
    }

    #[test]
    fn preserved_exif_keeps_tags_but_clears_orientation() {
        let dir = tempfile::tempdir().unwrap();
        let job = job(dir.path(), "photo.jpg");
        fs::write(&job.input, jpeg_bytes(40, 20, Some(6))).unwrap();

        let options = Options::default();
        process_job(&job, None, &options).unwrap();

        let bytes = fs::read(&job.output).unwrap();
        let jpeg = img_parts::jpeg::Jpeg::from_bytes(bytes::Bytes::from(bytes)).unwrap();
        let exif = jpeg.exif().expect("EXIF should be preserved");
        assert_eq!(
            image::metadata::Orientation::from_exif_chunk(&exif),
            Some(image::metadata::Orientation::NoTransforms)
        );
    }

    #[test]
    fn ignore_exif_keeps_stored_pixel_orientation() {
        let dir = tempfile::tempdir().unwrap();
        let job = job(dir.path(), "photo.jpg");
        fs::write(&job.input, jpeg_bytes(40, 20, Some(6))).unwrap();

        let options = Options {
            exif_mode: ExifMode::Ignore,
            ..Options::default()
        };
        process_job(&job, None, &options).unwrap();

        let output = image::open(&job.output).unwrap();
        assert_eq!((output.width(), output.height()), (40, 20));
    }

    #[test]
    fn existing_output_is_skipped_when_overwrite_is_off() {
        let dir = tempfile::tempdir().unwrap();
        let job = job(dir.path(), "photo.jpg");
        fs::write(&job.input, jpeg_bytes(20, 20, None)).unwrap();
        fs::create_dir_all(job.output.parent().unwrap()).unwrap();
        fs::write(&job.output, b"already here").unwrap();

        let options = Options {
            overwrite: false,
            ..Options::default()
        };
        assert_eq!(process_job(&job, None, &options).unwrap(), Outcome::Skipped);
        assert_eq!(fs::read(&job.output).unwrap(), b"already here");
    }

    #[test]
    fn compression_stage_resizes_and_skips_the_watermark() {
        let dir = tempfile::tempdir().unwrap();
        let job = job(dir.path(), "photo.jpg");
        fs::write(&job.input, jpeg_bytes(400, 200, None)).unwrap();

        let options = Options {
            compression_enabled: true,
            resize_enabled: true,
            max_side_px: 100,
            watermark_enabled: false,
            ..Options::default()
        };
        assert_eq!(
            process_job(&job, None, &options).unwrap(),
            Outcome::Processed
        );

        let output = image::open(&job.output).unwrap();
        assert_eq!((output.width(), output.height()), (100, 50));
    }

    #[test]
    fn watermark_stage_draws_the_watermark() {
        let dir = tempfile::tempdir().unwrap();
        let job = job(dir.path(), "photo.jpg");
        fs::write(&job.input, jpeg_bytes(100, 100, None)).unwrap();

        let options = Options {
            compression_enabled: false,
            watermark_enabled: true,
            scale_pct: 20,
            ..Options::default()
        };
        assert_eq!(
            process_job(&job, Some(&watermark()), &options).unwrap(),
            Outcome::Processed
        );

        let output = image::open(&job.output).unwrap().to_rgba8();
        // 20px watermark at bottom-right with an 8px margin: (72..=91, 72..=91).
        let pixel = output.get_pixel(82, 82);
        assert!(pixel[0] < 60 && pixel[1] < 60 && pixel[2] > 200);
    }

    #[test]
    fn watermark_stage_requires_an_image() {
        let dir = tempfile::tempdir().unwrap();
        let job = job(dir.path(), "photo.jpg");
        fs::write(&job.input, jpeg_bytes(40, 20, None)).unwrap();

        let options = Options {
            compression_enabled: false,
            watermark_enabled: true,
            ..Options::default()
        };
        assert!(process_job(&job, None, &options).is_err());
    }

    #[test]
    fn report_includes_input_and_output_sizes() {
        let dir = tempfile::tempdir().unwrap();
        let job = job(dir.path(), "photo.jpg");
        fs::write(&job.input, jpeg_bytes(40, 30, None)).unwrap();

        let (sender, receiver) = std::sync::mpsc::channel();
        spawn(
            vec![job.clone()],
            None,
            Options::default(),
            Arc::new(AtomicBool::new(false)),
            sender,
        );
        let report = loop {
            match receiver.recv().unwrap() {
                Message::Progress { .. } => continue,
                Message::Finished(report) => break report,
            }
        };

        assert_eq!(report.processed, 1);
        assert_eq!(report.input_bytes, fs::metadata(&job.input).unwrap().len());
        assert_eq!(
            report.output_bytes,
            fs::metadata(&job.output).unwrap().len()
        );
    }
}
