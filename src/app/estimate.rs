use image::RgbaImage;

use crate::domain::options::{Options, OutputFormat};
use crate::imaging::encode;

/// Estimates the encoded output size by encoding a downscaled sample and
/// scaling the result to the final resolution; encoded size grows roughly with
/// the pixel count.
pub fn estimate_output_size(
    rendered: &RgbaImage,
    options: &Options,
    original_width: u32,
    original_height: u32,
) -> Option<u64> {
    if !options.compression.compression_enabled {
        return None;
    }
    const SAMPLE_EDGE: u32 = 400;
    let longest = rendered.width().max(rendered.height());
    let sample = if longest > SAMPLE_EDGE {
        let scale = f64::from(SAMPLE_EDGE) / f64::from(longest);
        let width = (f64::from(rendered.width()) * scale).round().max(1.0) as u32;
        let height = (f64::from(rendered.height()) * scale).round().max(1.0) as u32;
        image::imageops::resize(
            rendered,
            width,
            height,
            image::imageops::FilterType::Triangle,
        )
    } else {
        rendered.clone()
    };

    let quality = options.effective_jpeg_quality();
    let encoded = match options.compression.format {
        OutputFormat::Jpeg => encode::encode_jpeg(&sample, quality).ok()?,
        OutputFormat::Png => encode::encode_png(&sample, None, None).ok()?,
        OutputFormat::Heif => encode::encode_heif(&sample, quality).ok()?,
    };
    let (final_width, final_height) = options.resized_dimensions(original_width, original_height);
    let sample_pixels = u64::from(sample.width()) * u64::from(sample.height());
    let final_pixels = u64::from(final_width) * u64::from(final_height);
    Some(encoded.len() as u64 * final_pixels / sample_pixels.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    #[test]
    fn estimate_matches_encoding_when_sample_is_full_size() {
        let image = RgbaImage::from_pixel(60, 40, Rgba([90, 120, 150, 255]));
        let options = Options::default();
        let encoded = encode::encode_jpeg(&image, options.effective_jpeg_quality())
            .unwrap()
            .len() as u64;
        assert_eq!(
            estimate_output_size(&image, &options, 60, 40),
            Some(encoded)
        );
    }

    #[test]
    fn estimate_uses_the_selected_output_format() {
        let image = RgbaImage::from_pixel(60, 40, Rgba([90, 120, 150, 255]));
        let mut options = Options::default();
        options.compression.format = OutputFormat::Png;
        let encoded = encode::encode_png(&image, None, None).unwrap().len() as u64;
        assert_eq!(
            estimate_output_size(&image, &options, 60, 40),
            Some(encoded)
        );

        if !encode::heif_encoding_available() {
            eprintln!("skipping: HEIF encoding is unavailable in this environment");
            return;
        }
        options.compression.format = OutputFormat::Heif;
        let encoded = encode::encode_heif(&image, options.effective_jpeg_quality())
            .unwrap()
            .len() as u64;
        assert_eq!(
            estimate_output_size(&image, &options, 60, 40),
            Some(encoded)
        );
    }

    #[test]
    fn estimate_scales_with_the_final_pixel_count() {
        let image = RgbaImage::from_pixel(60, 40, Rgba([90, 120, 150, 255]));
        let options = Options::default();
        let base = estimate_output_size(&image, &options, 60, 40).unwrap();
        let scaled = estimate_output_size(&image, &options, 120, 80).unwrap();
        assert_eq!(scaled, base * 4);

        let mut resized = Options::default();
        resized.compression.resize_enabled = true;
        resized.compression.max_side_px = 120;
        assert_eq!(estimate_output_size(&image, &resized, 60, 40), Some(base));
    }

    #[test]
    fn estimate_is_absent_when_compression_is_disabled() {
        let image = RgbaImage::from_pixel(10, 10, Rgba([0, 0, 0, 255]));
        let mut options = Options::default();
        options.compression.compression_enabled = false;
        options.watermark.watermark_enabled = true;
        assert_eq!(estimate_output_size(&image, &options, 10, 10), None);
    }
}
