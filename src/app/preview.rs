use std::path::Path;

use anyhow::Result;
use image::imageops::FilterType;
use image::{DynamicImage, RgbaImage};

use crate::domain::options::{ExifMode, Options};
use crate::domain::plan::RenderPlan;
use crate::imaging::decode::JpegTarget;
use crate::imaging::{decode, pipeline};

pub const MAX_PREVIEW_EDGE: u32 = 1100;

/// Upright decoded image ready for preview, downscaled to keep the UI fast.
pub struct PreviewSource {
    pub base: DynamicImage,
    pub original_width: u32,
    pub original_height: u32,
}

pub fn load_preview_base(path: &Path, exif_mode: ExifMode) -> Result<PreviewSource, String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let decoded =
        decode::decode_upright_scaled(&bytes, exif_mode, JpegTarget::Longest(MAX_PREVIEW_EDGE))
            .map_err(|error| format!("{error:#}"))?;
    let original_width = decoded.original_width;
    let original_height = decoded.original_height;
    let longest_edge = original_width.max(original_height);
    if longest_edge <= MAX_PREVIEW_EDGE {
        return Ok(PreviewSource {
            base: decoded.image,
            original_width,
            original_height,
        });
    }
    let scale = f64::from(MAX_PREVIEW_EDGE) / f64::from(longest_edge);
    let new_width = (f64::from(original_width) * scale).round().max(1.0) as u32;
    let new_height = (f64::from(original_height) * scale).round().max(1.0) as u32;
    let base = decoded
        .image
        .resize_exact(new_width, new_height, FilterType::Triangle);
    Ok(PreviewSource {
        base,
        original_width,
        original_height,
    })
}

/// Renders the preview using the same imaging pipeline as the batch export.
pub fn compose_preview(
    base: &DynamicImage,
    original_width: u32,
    original_height: u32,
    watermark_image: Option<&RgbaImage>,
    options: &Options,
) -> RgbaImage {
    let plan = RenderPlan::for_preview(options, base.width(), original_width, original_height);
    pipeline::render_with_plan(base, watermark_image, &plan).unwrap_or_else(|_| base.to_rgba8())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{GenericImageView, Rgb, RgbImage};

    #[test]
    fn load_preview_base_decodes_large_jpegs_to_the_preview_edge() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.jpg");
        let photo = RgbImage::from_pixel(2400, 1200, Rgb([80, 140, 200]));
        let mut bytes = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 90);
        encoder.encode_image(&photo).unwrap();
        std::fs::write(&path, bytes).unwrap();

        let source = load_preview_base(&path, ExifMode::Ignore).unwrap();
        assert_eq!(source.base.dimensions(), (1100, 550));
        assert_eq!(
            (source.original_width, source.original_height),
            (2400, 1200)
        );
    }
}
