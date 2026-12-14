use std::path::Path;

use anyhow::Result;
use image::imageops::FilterType;
use image::{DynamicImage, RgbaImage};

use crate::domain::options::{ExifMode, Options};
use crate::domain::plan::RenderPlan;
use crate::imaging::pipeline;

pub const MAX_PREVIEW_EDGE: u32 = 1100;

/// Upright decoded image ready for preview, downscaled to keep the UI fast.
pub struct PreviewSource {
    pub base: DynamicImage,
    pub original_width: u32,
    pub original_height: u32,
}

pub fn load_preview_base(path: &Path, exif_mode: ExifMode) -> Result<PreviewSource, String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let image = crate::imaging::decode::decode_upright(&bytes, exif_mode)
        .map_err(|error| format!("{error:#}"))?;
    let original_width = image.width();
    let original_height = image.height();
    let longest_edge = original_width.max(original_height);
    if longest_edge <= MAX_PREVIEW_EDGE {
        return Ok(PreviewSource {
            base: image,
            original_width,
            original_height,
        });
    }
    let scale = f64::from(MAX_PREVIEW_EDGE) / f64::from(longest_edge);
    let new_width = (f64::from(original_width) * scale).round().max(1.0) as u32;
    let new_height = (f64::from(original_height) * scale).round().max(1.0) as u32;
    let base = image.resize_exact(new_width, new_height, FilterType::Triangle);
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
