use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use bytes::Bytes;
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, RgbaImage};
use img_parts::jpeg::Jpeg;
use img_parts::{ImageEXIF, ImageICC};

use crate::domain::options::ExifMode;

pub fn encode_jpeg(rgba: &RgbaImage, quality: u8) -> Result<Vec<u8>> {
    let rgb = DynamicImage::ImageRgba8(rgba.clone()).into_rgb8();
    let mut encoded = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut encoded, quality);
    encoder
        .encode_image(&rgb)
        .context("encoding the watermarked image as JPEG")?;
    Ok(encoded)
}

/// Encodes `rgba` as JPEG and, when requested, re-attaches the metadata of the
/// original file. The orientation tag is cleared because the pixels were
/// already rotated while decoding.
pub fn save_jpeg(
    rgba: &RgbaImage,
    original_jpeg: &[u8],
    output: &Path,
    quality: u8,
    exif_mode: ExifMode,
) -> Result<()> {
    let encoded = encode_jpeg(rgba, quality)?;
    let bytes = match exif_mode {
        ExifMode::Ignore => encoded,
        ExifMode::OrientationOnly => encoded,
        ExifMode::Preserve => copy_metadata(encoded, original_jpeg)?,
    };
    fs::write(output, bytes).with_context(|| format!("writing {}", output.display()))?;
    Ok(())
}

fn copy_metadata(encoded: Vec<u8>, original_jpeg: &[u8]) -> Result<Vec<u8>> {
    let original = Jpeg::from_bytes(Bytes::copy_from_slice(original_jpeg))
        .context("reading metadata from the original JPEG")?;
    let mut output = Jpeg::from_bytes(Bytes::from(encoded)).context("reading the encoded JPEG")?;

    if let Some(exif) = original.exif() {
        let mut exif = exif.to_vec();
        let _ = image::metadata::Orientation::remove_from_exif_chunk(&mut exif);
        output.set_exif(Some(Bytes::from(exif)));
    }
    if let Some(icc) = original.icc_profile() {
        output.set_icc_profile(Some(icc));
    }

    let mut bytes = Vec::new();
    output
        .encoder()
        .write_to(&mut bytes)
        .context("writing the JPEG with metadata")?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn gradient() -> RgbaImage {
        let mut image = RgbaImage::new(64, 48);
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            *pixel = Rgba([(x * 4) as u8, (y * 5) as u8, 128, 255]);
        }
        image
    }

    #[test]
    fn encoded_output_is_a_readable_jpeg() {
        let encoded = encode_jpeg(&gradient(), 92).unwrap();
        assert!(encoded.starts_with(&[0xFF, 0xD8]));
        let decoded = image::load_from_memory(&encoded).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (64, 48));
    }

    #[test]
    fn saving_without_metadata_writes_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.jpg");
        let original = encode_jpeg(&gradient(), 90).unwrap();
        save_jpeg(&gradient(), &original, &path, 92, ExifMode::Ignore).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert!(image::load_from_memory(&bytes).is_ok());
    }

    #[test]
    fn preserved_metadata_is_copied_and_orientation_cleared() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.jpg");
        let original = jpeg_with_orientation(6);

        save_jpeg(&gradient(), &original, &path, 92, ExifMode::Preserve).unwrap();
        let bytes = fs::read(&path).unwrap();

        let jpeg = Jpeg::from_bytes(Bytes::from(bytes)).unwrap();
        let exif = jpeg.exif().expect("EXIF block should be preserved");
        assert_eq!(
            image::metadata::Orientation::from_exif_chunk(&exif),
            Some(image::metadata::Orientation::NoTransforms)
        );
    }

    /// Builds a tiny JPEG whose EXIF block carries the given orientation tag.
    fn jpeg_with_orientation(orientation: u16) -> Vec<u8> {
        let mut buffer = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buffer, 90);
        encoder.encode_image(&gradient()).unwrap();

        let mut jpeg = Jpeg::from_bytes(Bytes::from(buffer)).unwrap();
        jpeg.set_exif(Some(Bytes::from(exif_with_orientation(orientation))));
        let mut out = Vec::new();
        jpeg.encoder().write_to(&mut out).unwrap();
        out
    }

    /// Minimal little-endian TIFF/EXIF block with a single Orientation entry.
    fn exif_with_orientation(orientation: u16) -> Vec<u8> {
        let mut exif = Vec::new();
        exif.extend_from_slice(b"II\x2a\x00"); // little-endian TIFF header
        exif.extend_from_slice(&8u32.to_le_bytes()); // IFD0 offset
        exif.extend_from_slice(&1u16.to_le_bytes()); // one entry
        exif.extend_from_slice(&0x0112u16.to_le_bytes()); // Orientation tag
        exif.extend_from_slice(&3u16.to_le_bytes()); // SHORT
        exif.extend_from_slice(&1u32.to_le_bytes()); // count
        exif.extend_from_slice(&orientation.to_le_bytes()); // inline value
        exif.extend_from_slice(&0u16.to_le_bytes()); // pad
        exif.extend_from_slice(&0u32.to_le_bytes()); // next IFD offset
        exif
    }
}
