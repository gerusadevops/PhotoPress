use std::fs;

use anyhow::{Context, Result};
use image::{DynamicImage, RgbaImage};

use crate::domain::options::{ExportType, ValidatedOptions};
use crate::domain::plan::{Job, RenderPlan};
use crate::imaging::{decode, encode, gpu, transform, watermark};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Processed,
    Skipped,
}

/// Applies a render plan's resize and watermark stages to a decoded image.
/// This is the single rendering path shared by batch processing and preview.
pub fn render_with_plan(
    base: &DynamicImage,
    watermark: Option<&RgbaImage>,
    plan: &RenderPlan,
) -> Result<RgbaImage> {
    if let Some(rendered) = gpu::render_plan(base, watermark, plan) {
        return Ok(rendered);
    }
    let resized;
    let working: &DynamicImage = match plan.resize_to {
        Some((width, height)) => {
            resized = transform::resize_exact(base.clone(), width, height);
            &resized
        }
        None => base,
    };

    match &plan.watermark {
        Some(spec) => {
            let watermark =
                watermark.ok_or_else(|| anyhow::anyhow!("the watermark stage needs an image"))?;
            Ok(watermark::render(
                working,
                watermark,
                spec.position,
                spec.size,
                spec.opacity_pct,
            ))
        }
        None => Ok(working.to_rgba8()),
    }
}

pub fn process_job(
    job: &Job,
    watermark: Option<&RgbaImage>,
    options: &ValidatedOptions,
) -> Result<Outcome> {
    if job.output.exists() && !options.output.overwrite {
        return Ok(Outcome::Skipped);
    }
    if !options.has_work() {
        anyhow::bail!("no stage is enabled");
    }

    let bytes = fs::read(&job.input).with_context(|| format!("reading {}", job.input.display()))?;
    let base = decode::decode_upright(&bytes, options.output.exif_mode)?;

    // Compression stage first, so watermark pixel sizes refer to the final image.
    let plan = RenderPlan::for_output(options, base.width(), base.height());
    let rendered = render_with_plan(&base, watermark, &plan)?;

    if let Some(parent) = job.output.parent() {
        fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    }

    encode::save_image(
        &rendered,
        &bytes,
        &job.output,
        plan.quality,
        plan.format,
        options.output.exif_mode,
    )?;
    Ok(Outcome::Processed)
}

/// Copies the original file byte for byte into its destination, preserving
/// metadata and without decoding or re-encoding.
pub fn clone_job(job: &Job, options: &ValidatedOptions) -> Result<Outcome> {
    if job.output.exists() && !options.clone_output.overwrite {
        return Ok(Outcome::Skipped);
    }
    if options.export_type != ExportType::CloneSubdirectory {
        anyhow::bail!("clone export type is not selected");
    }
    if let Some(parent) = job.output.parent() {
        fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    }
    fs::copy(&job.input, &job.output).with_context(|| {
        format!(
            "copying {} to {}",
            job.input.display(),
            job.output.display()
        )
    })?;
    Ok(Outcome::Processed)
}

/// Moves the original file into its destination without re-encoding, removing
/// it from the source location. Falls back to copy + delete when rename is not
/// possible (for example across filesystems).
pub fn move_job(job: &Job, options: &ValidatedOptions) -> Result<Outcome> {
    if job.output.exists() && !options.move_output.overwrite {
        return Ok(Outcome::Skipped);
    }
    if options.export_type != ExportType::MoveSubdirectory {
        anyhow::bail!("move export type is not selected");
    }
    if let Some(parent) = job.output.parent() {
        fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    }
    if job.output.exists() {
        fs::remove_file(&job.output)
            .with_context(|| format!("replacing {}", job.output.display()))?;
    }
    if fs::rename(&job.input, &job.output).is_err() {
        fs::copy(&job.input, &job.output).with_context(|| {
            format!(
                "moving {} to {}",
                job.input.display(),
                job.output.display()
            )
        })?;
        fs::remove_file(&job.input)
            .with_context(|| format!("removing {}", job.input.display()))?;
    }
    Ok(Outcome::Processed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::options::{ExifMode, ExportType, Options, OutputFormat};
    use crate::imaging::decode;
    use image::{Rgb, RgbImage, Rgba, RgbaImage};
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

    fn validated(options: Options) -> ValidatedOptions {
        ValidatedOptions::new(options).unwrap()
    }

    #[test]
    fn rotates_pixels_using_exif_orientation() {
        let dir = tempfile::tempdir().unwrap();
        let job = job(dir.path(), "photo.jpg");
        fs::write(&job.input, jpeg_bytes(40, 20, Some(6))).unwrap();

        let options = validated(Options::default());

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

        let options = validated(Options::default());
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

        let mut options = Options::default();
        options.output.exif_mode = ExifMode::Ignore;
        let options = validated(options);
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

        let mut options = Options::default();
        options.output.overwrite = false;
        let options = validated(options);
        assert_eq!(process_job(&job, None, &options).unwrap(), Outcome::Skipped);
        assert_eq!(fs::read(&job.output).unwrap(), b"already here");
    }

    #[test]
    fn compression_stage_resizes_and_skips_the_watermark() {
        let dir = tempfile::tempdir().unwrap();
        let job = job(dir.path(), "photo.jpg");
        fs::write(&job.input, jpeg_bytes(400, 200, None)).unwrap();

        let mut options = Options::default();
        options.compression.resize_enabled = true;
        options.compression.max_side_px = 100;
        options.watermark.watermark_enabled = false;
        let options = validated(options);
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

        let mut options = Options::default();
        options.compression.compression_enabled = false;
        options.watermark.watermark_enabled = true;
        options.watermark.scale_pct = 20;
        let options = validated(options);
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

        let mut options = Options::default();
        options.compression.compression_enabled = false;
        options.watermark.watermark_enabled = true;
        let options = validated(options);
        assert!(process_job(&job, None, &options).is_err());
    }

    #[test]
    fn compression_stage_exports_png() {
        let dir = tempfile::tempdir().unwrap();
        let job = Job {
            input: dir.path().join("photo.jpg"),
            output: dir.path().join("watermarked").join("photo.png"),
        };
        fs::write(&job.input, jpeg_bytes(80, 60, None)).unwrap();

        let mut options = Options::default();
        options.compression.format = OutputFormat::Png;
        let options = validated(options);
        assert_eq!(
            process_job(&job, None, &options).unwrap(),
            Outcome::Processed
        );

        let bytes = fs::read(&job.output).unwrap();
        assert!(bytes.starts_with(&[0x89, b'P', b'N', b'G']));
        let output = image::open(&job.output).unwrap();
        assert_eq!((output.width(), output.height()), (80, 60));
    }

    #[test]
    fn compression_stage_exports_heif() {
        if !encode::heif_encoding_available() {
            eprintln!("skipping: HEIF encoding is unavailable in this environment");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let job = Job {
            input: dir.path().join("photo.jpg"),
            output: dir.path().join("watermarked").join("photo.heic"),
        };
        fs::write(&job.input, jpeg_bytes(80, 60, None)).unwrap();

        let mut options = Options::default();
        options.compression.format = OutputFormat::Heif;
        let options = validated(options);
        assert_eq!(
            process_job(&job, None, &options).unwrap(),
            Outcome::Processed
        );

        let bytes = fs::read(&job.output).unwrap();
        assert_eq!(&bytes[4..8], b"ftyp");
    }

    #[test]
    fn watermark_only_respects_the_selected_format() {
        let dir = tempfile::tempdir().unwrap();
        let job = Job {
            input: dir.path().join("photo.jpg"),
            output: dir.path().join("watermarked").join("photo.png"),
        };
        fs::write(&job.input, jpeg_bytes(80, 60, None)).unwrap();

        let mut options = Options::default();
        options.compression.compression_enabled = false;
        options.compression.format = OutputFormat::Png;
        options.watermark.watermark_enabled = true;
        options.watermark.scale_pct = 20;
        let options = validated(options);
        assert_eq!(
            process_job(&job, Some(&watermark()), &options).unwrap(),
            Outcome::Processed
        );

        let bytes = fs::read(&job.output).unwrap();
        assert!(bytes.starts_with(&[0x89, b'P', b'N', b'G']));
    }

    #[test]
    fn decode_upright_respects_ignore_mode() {
        let bytes = jpeg_bytes(40, 20, Some(6));
        let ignored = decode::decode_upright(&bytes, ExifMode::Ignore).unwrap();
        assert_eq!((ignored.width(), ignored.height()), (40, 20));
        let rotated = decode::decode_upright(&bytes, ExifMode::OrientationOnly).unwrap();
        assert_eq!((rotated.width(), rotated.height()), (20, 40));
    }

    #[test]
    fn clone_job_copies_original_bytes_without_reencoding() {
        let dir = tempfile::tempdir().unwrap();
        let job = job(dir.path(), "photo.jpg");
        let original = jpeg_bytes(40, 20, Some(6));
        fs::write(&job.input, &original).unwrap();

        let mut options = Options::default();
        options.compression.compression_enabled = false;
        options.export_type = ExportType::CloneSubdirectory;
        let options = validated(options);

        assert_eq!(clone_job(&job, &options).unwrap(), Outcome::Processed);
        assert_eq!(fs::read(&job.output).unwrap(), original);
    }

    #[test]
    fn clone_job_skips_existing_output_when_overwrite_is_off() {
        let dir = tempfile::tempdir().unwrap();
        let job = job(dir.path(), "photo.jpg");
        fs::write(&job.input, jpeg_bytes(20, 20, None)).unwrap();
        fs::create_dir_all(job.output.parent().unwrap()).unwrap();
        fs::write(&job.output, b"already here").unwrap();

        let mut options = Options::default();
        options.compression.compression_enabled = false;
        options.export_type = ExportType::CloneSubdirectory;
        options.clone_output.overwrite = false;
        let options = validated(options);

        assert_eq!(clone_job(&job, &options).unwrap(), Outcome::Skipped);
        assert_eq!(fs::read(&job.output).unwrap(), b"already here");
    }

    #[test]
    fn move_job_moves_original_bytes_and_removes_source() {
        let dir = tempfile::tempdir().unwrap();
        let job = job(dir.path(), "photo.jpg");
        let original = jpeg_bytes(40, 20, Some(6));
        fs::write(&job.input, &original).unwrap();

        let mut options = Options::default();
        options.compression.compression_enabled = false;
        options.export_type = ExportType::MoveSubdirectory;
        let options = validated(options);

        assert_eq!(move_job(&job, &options).unwrap(), Outcome::Processed);
        assert!(!job.input.exists());
        assert_eq!(fs::read(&job.output).unwrap(), original);
    }

    #[test]
    fn move_job_replaces_existing_output_when_overwrite_is_on() {
        let dir = tempfile::tempdir().unwrap();
        let job = job(dir.path(), "photo.jpg");
        let original = jpeg_bytes(20, 20, None);
        fs::write(&job.input, &original).unwrap();
        fs::create_dir_all(job.output.parent().unwrap()).unwrap();
        fs::write(&job.output, b"old file").unwrap();

        let mut options = Options::default();
        options.compression.compression_enabled = false;
        options.export_type = ExportType::MoveSubdirectory;
        let options = validated(options);

        assert_eq!(move_job(&job, &options).unwrap(), Outcome::Processed);
        assert!(!job.input.exists());
        assert_eq!(fs::read(&job.output).unwrap(), original);
    }

    #[test]
    fn move_job_skips_existing_output_when_overwrite_is_off() {
        let dir = tempfile::tempdir().unwrap();
        let job = job(dir.path(), "photo.jpg");
        fs::write(&job.input, jpeg_bytes(20, 20, None)).unwrap();
        fs::create_dir_all(job.output.parent().unwrap()).unwrap();
        fs::write(&job.output, b"already here").unwrap();

        let mut options = Options::default();
        options.compression.compression_enabled = false;
        options.export_type = ExportType::MoveSubdirectory;
        options.move_output.overwrite = false;
        let options = validated(options);

        assert_eq!(move_job(&job, &options).unwrap(), Outcome::Skipped);
        assert!(job.input.exists());
        assert_eq!(fs::read(&job.output).unwrap(), b"already here");
    }
}
