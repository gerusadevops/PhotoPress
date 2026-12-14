use std::path::Path;

use anyhow::{Context, Result};
use image::imageops::FilterType;
use image::{DynamicImage, RgbaImage};

use super::options::ExifMode;
use super::process;

/// Decodes a photo (honouring its EXIF orientation) and returns a small square
/// center-cropped thumbnail.
pub fn generate_square_thumbnail(path: &Path, edge: u32) -> Result<RgbaImage> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let image = process::decode_upright(&bytes, ExifMode::OrientationOnly)?;
    Ok(square_thumbnail(&image, edge))
}

pub fn square_thumbnail(image: &DynamicImage, edge: u32) -> RgbaImage {
    let edge = edge.max(1);
    let (width, height) = (image.width(), image.height());
    let side = width.min(height).max(1);
    let x = (width - side) / 2;
    let y = (height - side) / 2;
    image
        .crop_imm(x, y, side, side)
        .resize_exact(edge, edge, FilterType::Triangle)
        .to_rgba8()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    #[test]
    fn square_thumbnail_center_crops_and_resizes() {
        let mut image = RgbaImage::new(100, 50);
        for (x, _, pixel) in image.enumerate_pixels_mut() {
            *pixel = if x < 25 {
                Rgba([255, 0, 0, 255])
            } else if x < 75 {
                Rgba([0, 255, 0, 255])
            } else {
                Rgba([0, 0, 255, 255])
            };
        }

        let thumbnail = square_thumbnail(&DynamicImage::ImageRgba8(image), 8);
        assert_eq!(thumbnail.dimensions(), (8, 8));
        assert_eq!(*thumbnail.get_pixel(0, 0), Rgba([0, 255, 0, 255]));
        assert_eq!(*thumbnail.get_pixel(7, 7), Rgba([0, 255, 0, 255]));
    }

    #[test]
    fn generates_thumbnail_from_a_jpeg_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.jpg");
        let mut image = image::RgbImage::new(60, 30);
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            *pixel = image::Rgb([(x * 4) as u8, (y * 8) as u8, 120]);
        }
        let mut buffer = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buffer, 90);
        encoder.encode_image(&image).unwrap();
        std::fs::write(&path, buffer).unwrap();

        let thumbnail = generate_square_thumbnail(&path, 64).unwrap();
        assert_eq!(thumbnail.dimensions(), (64, 64));
    }
}
