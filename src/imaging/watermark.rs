use image::imageops::{self, FilterType};
use image::{DynamicImage, RgbaImage};

use crate::domain::options::{Position, WatermarkSize};

/// Converts a watermark image to RGBA and, optionally, keys out a white
/// background (common when the reference is a JPG logo).
pub fn prepare_watermark(source: &DynamicImage, white_to_transparent: bool) -> RgbaImage {
    let mut rgba = source.to_rgba8();
    if white_to_transparent {
        for pixel in rgba.pixels_mut() {
            // The darkest channel drives the alpha: pure white becomes fully
            // transparent while dark or saturated pixels stay opaque.
            let min_channel = pixel[0].min(pixel[1]).min(pixel[2]);
            let keyed = 255u16.saturating_sub(u16::from(min_channel));
            pixel[3] = (u16::from(pixel[3]) * keyed / 255) as u8;
        }
    }
    rgba
}

/// Draws the watermark over a copy of `base` and returns the result.
pub fn render(
    base: &DynamicImage,
    watermark: &RgbaImage,
    position: Position,
    size: WatermarkSize,
    opacity_pct: u32,
) -> RgbaImage {
    render_on_canvas(base.to_rgba8(), watermark, position, size, opacity_pct)
}

pub(crate) fn render_on_canvas(
    mut canvas: RgbaImage,
    watermark: &RgbaImage,
    position: Position,
    size: WatermarkSize,
    opacity_pct: u32,
) -> RgbaImage {
    let Some(scaled) = prepare_for_canvas(
        watermark,
        canvas.width(),
        canvas.height(),
        size,
        opacity_pct,
    ) else {
        return canvas;
    };

    let canvas_w = i64::from(canvas.width());
    let canvas_h = i64::from(canvas.height());
    let wm_w = i64::from(scaled.width());
    let wm_h = i64::from(scaled.height());
    let margin = f64::from(canvas.width().min(canvas.height())) * 0.02;
    let margin = margin.round().max(8.0) as i64;

    match position {
        Position::TopLeft => overlay_at(&mut canvas, &scaled, margin, margin),
        Position::TopCenter => overlay_at(&mut canvas, &scaled, (canvas_w - wm_w) / 2, margin),
        Position::TopRight => overlay_at(&mut canvas, &scaled, canvas_w - wm_w - margin, margin),
        Position::BottomLeft => overlay_at(&mut canvas, &scaled, margin, canvas_h - wm_h - margin),
        Position::BottomCenter => overlay_at(
            &mut canvas,
            &scaled,
            (canvas_w - wm_w) / 2,
            canvas_h - wm_h - margin,
        ),
        Position::BottomRight => overlay_at(
            &mut canvas,
            &scaled,
            canvas_w - wm_w - margin,
            canvas_h - wm_h - margin,
        ),
        Position::Center => overlay_at(
            &mut canvas,
            &scaled,
            (canvas_w - wm_w) / 2,
            (canvas_h - wm_h) / 2,
        ),
        Position::Tiled => {
            let step_x = (wm_w + wm_w / 2).max(1);
            let step_y = (wm_h + wm_h / 2).max(1);
            let mut y = margin;
            while y < canvas_h {
                let mut x = margin;
                while x < canvas_w {
                    overlay_at(&mut canvas, &scaled, x, y);
                    x += step_x;
                }
                y += step_y;
            }
        }
    }

    canvas
}

pub(crate) fn prepare_for_canvas(
    watermark: &RgbaImage,
    canvas_width: u32,
    canvas_height: u32,
    size: WatermarkSize,
    opacity_pct: u32,
) -> Option<RgbaImage> {
    if watermark.width() == 0
        || watermark.height() == 0
        || canvas_width == 0
        || canvas_height == 0
        || opacity_pct == 0
    {
        return None;
    }
    let target_width = match size {
        WatermarkSize::Percent(pct) => {
            if pct == 0 {
                return None;
            }
            (f64::from(canvas_width) * f64::from(pct) / 100.0)
                .round()
                .max(1.0) as u32
        }
        WatermarkSize::Pixels(px) => {
            if px == 0 {
                return None;
            }
            px
        }
    };
    let scaled = scale_watermark(watermark, target_width, canvas_width, canvas_height);
    Some(apply_opacity(&scaled, opacity_pct))
}

fn scale_watermark(
    watermark: &RgbaImage,
    target_width: u32,
    max_width: u32,
    max_height: u32,
) -> RgbaImage {
    let (source_w, source_h) = watermark.dimensions();
    let mut target_w = target_width.max(1).min(max_width.max(1));
    let mut target_h = (f64::from(source_h) * f64::from(target_w) / f64::from(source_w))
        .round()
        .max(1.0) as u32;

    if target_h > max_height {
        target_h = max_height.max(1);
        target_w = (f64::from(source_w) * f64::from(target_h) / f64::from(source_h))
            .round()
            .max(1.0) as u32;
    }

    if (target_w, target_h) == (source_w, source_h) {
        return watermark.clone();
    }
    imageops::resize(watermark, target_w, target_h, FilterType::Lanczos3)
}

fn apply_opacity(watermark: &RgbaImage, opacity_pct: u32) -> RgbaImage {
    let opacity = opacity_pct.min(100);
    if opacity >= 100 {
        return watermark.clone();
    }
    let mut out = watermark.clone();
    for pixel in out.pixels_mut() {
        pixel[3] = (u16::from(pixel[3]) * opacity as u16 / 100) as u8;
    }
    out
}

fn overlay_at(canvas: &mut RgbaImage, watermark: &RgbaImage, x: i64, y: i64) {
    imageops::overlay(canvas, watermark, x, y);
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    fn solid(color: Rgba<u8>, width: u32, height: u32) -> DynamicImage {
        DynamicImage::ImageRgba8(RgbaImage::from_pixel(width, height, color))
    }

    fn watermark(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_pixel(width, height, Rgba([255, 0, 0, 255]))
    }

    fn pixel(img: &RgbaImage, x: u32, y: u32) -> Rgba<u8> {
        *img.get_pixel(x, y)
    }

    #[test]
    fn bottom_right_position_uses_proportional_margin() {
        let base = solid(Rgba([255, 255, 255, 255]), 100, 100);
        let result = render(
            &base,
            &watermark(20, 10),
            Position::BottomRight,
            WatermarkSize::Percent(20),
            100,
        );

        // 20% of 100 = 20px wide; margin = max(8, 2% of 100) = 8.
        assert_eq!(pixel(&result, 72, 82), Rgba([255, 0, 0, 255]));
        assert_eq!(pixel(&result, 71, 82), Rgba([255, 255, 255, 255]));
        assert_eq!(pixel(&result, 91, 91), Rgba([255, 0, 0, 255]));
    }

    #[test]
    fn top_left_position_uses_margin() {
        let base = solid(Rgba([255, 255, 255, 255]), 100, 100);
        let result = render(
            &base,
            &watermark(20, 10),
            Position::TopLeft,
            WatermarkSize::Percent(20),
            100,
        );
        assert_eq!(pixel(&result, 8, 8), Rgba([255, 0, 0, 255]));
        assert_eq!(pixel(&result, 7, 7), Rgba([255, 255, 255, 255]));
    }

    #[test]
    fn center_position_is_centered() {
        let base = solid(Rgba([255, 255, 255, 255]), 100, 100);
        let result = render(
            &base,
            &watermark(20, 20),
            Position::Center,
            WatermarkSize::Percent(20),
            100,
        );
        assert_eq!(pixel(&result, 40, 40), Rgba([255, 0, 0, 255]));
        assert_eq!(pixel(&result, 59, 59), Rgba([255, 0, 0, 255]));
    }

    #[test]
    fn top_center_position_is_horizontally_centered_at_the_top() {
        let base = solid(Rgba([255, 255, 255, 255]), 100, 100);
        let result = render(
            &base,
            &watermark(20, 10),
            Position::TopCenter,
            WatermarkSize::Percent(20),
            100,
        );
        // 20x10 tile centered horizontally (x 40..=59), 8px from the top.
        assert_eq!(pixel(&result, 39, 8), Rgba([255, 255, 255, 255]));
        assert_eq!(pixel(&result, 40, 8), Rgba([255, 0, 0, 255]));
        assert_eq!(pixel(&result, 59, 17), Rgba([255, 0, 0, 255]));
        assert_eq!(pixel(&result, 60, 8), Rgba([255, 255, 255, 255]));
    }

    #[test]
    fn bottom_center_position_is_horizontally_centered_at_the_bottom() {
        let base = solid(Rgba([255, 255, 255, 255]), 100, 100);
        let result = render(
            &base,
            &watermark(20, 10),
            Position::BottomCenter,
            WatermarkSize::Percent(20),
            100,
        );
        // 20x10 tile centered horizontally (x 40..=59), 8px from the bottom.
        assert_eq!(pixel(&result, 39, 82), Rgba([255, 255, 255, 255]));
        assert_eq!(pixel(&result, 40, 82), Rgba([255, 0, 0, 255]));
        assert_eq!(pixel(&result, 59, 91), Rgba([255, 0, 0, 255]));
        assert_eq!(pixel(&result, 60, 82), Rgba([255, 255, 255, 255]));
    }

    #[test]
    fn scale_is_relative_to_base_width() {
        let base = solid(Rgba([255, 255, 255, 255]), 400, 300);
        let result = render(
            &base,
            &watermark(100, 100),
            Position::TopLeft,
            WatermarkSize::Percent(25),
            100,
        );
        // 25% of 400 = 100px.
        assert_eq!(pixel(&result, 107, 7), Rgba([255, 255, 255, 255]));
        assert_eq!(pixel(&result, 8, 8), Rgba([255, 0, 0, 255]));
        assert_eq!(pixel(&result, 107, 8), Rgba([255, 0, 0, 255]));
    }

    #[test]
    fn fixed_pixel_size_sets_absolute_width() {
        let base = solid(Rgba([255, 255, 255, 255]), 400, 300);
        let result = render(
            &base,
            &watermark(100, 100),
            Position::TopLeft,
            WatermarkSize::Pixels(80),
            100,
        );
        // Margin = max(8, 2% of 300) = 8, so the tile spans x 8..=87.
        assert_eq!(pixel(&result, 8, 8), Rgba([255, 0, 0, 255]));
        assert_eq!(pixel(&result, 87, 8), Rgba([255, 0, 0, 255]));
        assert_eq!(pixel(&result, 88, 8), Rgba([255, 255, 255, 255]));
    }

    #[test]
    fn fixed_pixel_size_is_clamped_to_base_size() {
        let base = solid(Rgba([255, 255, 255, 255]), 100, 100);
        let result = render(
            &base,
            &watermark(50, 50),
            Position::TopLeft,
            WatermarkSize::Pixels(500),
            100,
        );
        assert_eq!(pixel(&result, 8, 8), Rgba([255, 0, 0, 255]));
        assert_eq!(pixel(&result, 99, 99), Rgba([255, 0, 0, 255]));
    }

    #[test]
    fn watermark_never_exceeds_base_height() {
        let base = solid(Rgba([255, 255, 255, 255]), 100, 100);
        let result = render(
            &base,
            &watermark(100, 1000),
            Position::Center,
            WatermarkSize::Percent(100),
            100,
        );
        // A 100x1000 watermark must be clamped to 100px tall (10x100 here)
        // and centered horizontally.
        assert_eq!(pixel(&result, 44, 50), Rgba([255, 255, 255, 255]));
        assert_eq!(pixel(&result, 45, 50), Rgba([255, 0, 0, 255]));
        assert_eq!(pixel(&result, 54, 99), Rgba([255, 0, 0, 255]));
    }

    #[test]
    fn opacity_blends_with_background() {
        let base = solid(Rgba([255, 255, 255, 255]), 100, 100);
        let result = render(
            &base,
            &watermark(20, 20),
            Position::TopLeft,
            WatermarkSize::Percent(20),
            50,
        );
        let blended = pixel(&result, 8, 8);
        assert!((blended[0] as i32 - 255).abs() <= 1);
        assert!((blended[1] as i32 - 127).abs() <= 2);
        assert_eq!(blended[3], 255);
    }

    #[test]
    fn zero_opacity_leaves_base_untouched() {
        let base = solid(Rgba([255, 255, 255, 255]), 100, 100);
        let result = render(
            &base,
            &watermark(20, 20),
            Position::TopLeft,
            WatermarkSize::Percent(20),
            0,
        );
        assert_eq!(pixel(&result, 8, 8), Rgba([255, 255, 255, 255]));
    }

    #[test]
    fn tiled_position_covers_multiple_areas() {
        let base = solid(Rgba([255, 255, 255, 255]), 300, 300);
        let result = render(
            &base,
            &watermark(20, 20),
            Position::Tiled,
            WatermarkSize::Percent(10),
            100,
        );
        let hits = result
            .pixels()
            .filter(|pixel| pixel[0] == 255 && pixel[1] == 0 && pixel[2] == 0)
            .count();
        assert!(hits > 900, "expected many tiled pixels, got {hits}");
    }

    #[test]
    fn white_background_can_be_keyed_out() {
        let mut source = RgbaImage::from_pixel(2, 1, Rgba([255, 255, 255, 255]));
        source.put_pixel(1, 0, Rgba([0, 0, 0, 255]));
        let prepared = prepare_watermark(&DynamicImage::ImageRgba8(source), true);
        assert_eq!(prepared.get_pixel(0, 0)[3], 0);
        assert_eq!(prepared.get_pixel(1, 0)[3], 255);
    }

    #[test]
    fn white_background_is_kept_when_disabled() {
        let source = RgbaImage::from_pixel(1, 1, Rgba([255, 255, 255, 255]));
        let prepared = prepare_watermark(&DynamicImage::ImageRgba8(source), false);
        assert_eq!(prepared.get_pixel(0, 0)[3], 255);
    }
}
