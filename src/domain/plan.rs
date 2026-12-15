use std::path::PathBuf;

use crate::domain::options::{Options, OutputFormat, Position, WatermarkSize};

/// A single input/output pair to process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub input: PathBuf,
    pub output: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WatermarkSpec {
    pub position: Position,
    pub size: WatermarkSize,
    pub opacity_pct: u32,
}

/// Everything the rendering pipeline needs to turn a decoded image into an
/// RGBA canvas. Both the batch processor and the preview derive one of these
/// from the same [`Options`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderPlan {
    pub resize_to: Option<(u32, u32)>,
    pub quality: u8,
    pub format: OutputFormat,
    pub watermark: Option<WatermarkSpec>,
}

impl RenderPlan {
    pub fn for_output(options: &Options, width: u32, height: u32) -> Self {
        let dimensions = options.resized_dimensions(width, height);
        let resize_to = (dimensions != (width, height)).then_some(dimensions);
        Self {
            resize_to,
            quality: options.effective_jpeg_quality(),
            format: options.compression.format,
            watermark: watermark_spec(options, options.watermark_size()),
        }
    }

    /// Preview plan for an already downscaled base image. Fixed-pixel
    /// watermarks are scaled down proportionally to the final output size.
    pub fn for_preview(
        options: &Options,
        preview_width: u32,
        original_width: u32,
        original_height: u32,
    ) -> Self {
        let size = preview_watermark_size(options, preview_width, original_width, original_height);
        Self {
            resize_to: None,
            quality: options.effective_jpeg_quality(),
            format: options.compression.format,
            watermark: watermark_spec(options, size),
        }
    }
}

fn watermark_spec(options: &Options, size: WatermarkSize) -> Option<WatermarkSpec> {
    options.watermark.watermark_enabled.then(|| WatermarkSpec {
        position: options.watermark.position,
        size,
        opacity_pct: options.watermark.opacity_pct,
    })
}

/// Fixed-pixel sizes must shrink with the downscaled preview, relative to the
/// final (possibly resized) output, so the preview matches the real result.
pub fn preview_watermark_size(
    options: &Options,
    preview_width: u32,
    original_width: u32,
    original_height: u32,
) -> WatermarkSize {
    match options.watermark_size() {
        WatermarkSize::Percent(pct) => WatermarkSize::Percent(pct),
        WatermarkSize::Pixels(px) => {
            let (final_width, _) = options.resized_dimensions(original_width, original_height);
            let ratio = f64::from(preview_width) / f64::from(final_width.max(1));
            let scaled = (f64::from(px) * ratio).round().max(1.0) as u32;
            WatermarkSize::Pixels(scaled)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::options::SizeMode;

    #[test]
    fn fixed_pixels_scale_with_the_downscaled_preview() {
        let options = Options {
            watermark: crate::domain::options::WatermarkOptions {
                size_mode: SizeMode::Pixels,
                scale_px: 200,
                ..Options::default().watermark
            },
            ..Options::default()
        };
        assert_eq!(
            preview_watermark_size(&options, 1100, 5500, 3667),
            WatermarkSize::Pixels(40)
        );
    }

    #[test]
    fn fixed_pixels_account_for_the_resize_stage() {
        let mut options = Options::default();
        options.watermark.size_mode = SizeMode::Pixels;
        options.watermark.scale_px = 200;
        options.compression.resize_enabled = true;
        options.compression.max_side_px = 2000;
        // Final width is 2000px, so 200px is 10% of the output; on an 1100px
        // preview that is 110px.
        assert_eq!(
            preview_watermark_size(&options, 1100, 5500, 3667),
            WatermarkSize::Pixels(110)
        );
    }

    #[test]
    fn percentage_size_is_unchanged_in_the_preview() {
        let options = Options::default();
        assert_eq!(
            preview_watermark_size(&options, 1100, 5500, 3667),
            WatermarkSize::Percent(20)
        );
    }

    #[test]
    fn output_plan_resizes_only_when_needed() {
        let mut options = Options::default();
        options.compression.resize_enabled = true;
        options.compression.max_side_px = 1000;

        let plan = RenderPlan::for_output(&options, 4000, 3000);
        assert_eq!(plan.resize_to, Some((1000, 750)));
        assert_eq!(plan.quality, 92);
        assert_eq!(plan.format, OutputFormat::Jpeg);

        let plan = RenderPlan::for_output(&options, 800, 600);
        assert_eq!(plan.resize_to, None);
    }
}
