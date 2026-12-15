use std::io::Cursor;

use anyhow::{Context, Result};
use image::metadata::Orientation;
use image::{DynamicImage, GrayImage, ImageDecoder, ImageReader, RgbImage};
use jpeg_decoder::PixelFormat;

use crate::domain::options::ExifMode;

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

/// Minimum decoded size requested from the DCT-scaled JPEG decoder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JpegTarget {
    /// The longest side of the decoded image must reach at least this edge.
    Longest(u32),
    /// The shortest side of the decoded image must reach at least this edge.
    Shortest(u32),
}

/// A decoded photo together with its original upright dimensions.
pub struct DecodedPhoto {
    pub image: DynamicImage,
    pub original_width: u32,
    pub original_height: u32,
}

/// Decodes a photo, rotating it upright. JPEGs are decoded with DCT scaling:
/// `jpeg-decoder` runs the inverse DCT at 1/8, 1/4 or 1/2 resolution, using the
/// smallest scale whose output satisfies `target`. Other formats, and JPEGs
/// that the scaled path cannot handle, fall back to a regular full decode.
pub fn decode_upright_scaled(
    bytes: &[u8],
    exif_mode: ExifMode,
    target: JpegTarget,
) -> Result<DecodedPhoto> {
    // Scaled decoding is an optimization; any failure degrades to the regular
    // decoder so unusual or broken JPEGs keep the previous behaviour.
    if let Ok(Some(photo)) = decode_jpeg_scaled(bytes, exif_mode, target) {
        return Ok(photo);
    }
    let image = decode_upright(bytes, exif_mode)?;
    let (original_width, original_height) = (image.width(), image.height());
    Ok(DecodedPhoto {
        image,
        original_width,
        original_height,
    })
}

fn decode_jpeg_scaled(
    bytes: &[u8],
    exif_mode: ExifMode,
    target: JpegTarget,
) -> Result<Option<DecodedPhoto>> {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return Ok(None);
    }
    let mut decoder = jpeg_decoder::Decoder::new(Cursor::new(bytes));
    decoder.read_info().context("reading the JPEG header")?;
    let info = decoder.info().context("missing JPEG image info")?;
    if !matches!(info.pixel_format, PixelFormat::RGB24 | PixelFormat::L8) {
        return Ok(None);
    }

    let raw_width = u32::from(info.width);
    let raw_height = u32::from(info.height);
    let (requested_width, requested_height) = requested_size(raw_width, raw_height, target);
    let (scaled_width, scaled_height) = decoder
        .scale(requested_width, requested_height)
        .context("configuring scaled JPEG decoding")?;
    let pixels = decoder.decode().context("decoding the JPEG")?;

    let orientation = if exif_mode == ExifMode::Ignore {
        Orientation::NoTransforms
    } else {
        decoder
            .exif_data()
            .and_then(Orientation::from_exif_chunk)
            .unwrap_or(Orientation::NoTransforms)
    };

    let (width, height) = (u32::from(scaled_width), u32::from(scaled_height));
    let mut image = match info.pixel_format {
        PixelFormat::RGB24 => {
            RgbImage::from_raw(width, height, pixels).map(DynamicImage::ImageRgb8)
        }
        PixelFormat::L8 => GrayImage::from_raw(width, height, pixels).map(DynamicImage::ImageLuma8),
        _ => None,
    }
    .context("scaled JPEG decode returned an unexpected buffer size")?;
    image.apply_orientation(orientation);

    let swaps_axes = matches!(
        orientation,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    );
    let (original_width, original_height) = if swaps_axes {
        (raw_height, raw_width)
    } else {
        (raw_width, raw_height)
    };
    Ok(Some(DecodedPhoto {
        image,
        original_width,
        original_height,
    }))
}

/// Width and height to request from `jpeg-decoder::Decoder::scale`, preserving
/// the source aspect ratio. The decoder picks the smallest IDCT scale (1/8,
/// 1/4 or 1/2) for which the output meets the request on at least one axis;
/// requesting matching proportions turns that into the desired axis.
fn requested_size(width: u32, height: u32, target: JpegTarget) -> (u16, u16) {
    let longest = width.max(height).max(1) as u64;
    let shortest = width.min(height).max(1) as u64;
    let desired_longest = match target {
        JpegTarget::Longest(edge) => u64::from(edge.max(1)),
        JpegTarget::Shortest(edge) => ceil_div(longest * u64::from(edge.max(1)), shortest),
    }
    .min(u64::from(u16::MAX));
    let desired_shortest =
        ceil_div(shortest * desired_longest, longest).clamp(1, u64::from(u16::MAX));
    let (requested_width, requested_height) = if width >= height {
        (desired_longest, desired_shortest)
    } else {
        (desired_shortest, desired_longest)
    };
    (requested_width as u16, requested_height as u16)
}

fn ceil_div(numerator: u64, denominator: u64) -> u64 {
    (numerator + denominator - 1) / denominator
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{GenericImageView, Rgb, RgbImage};

    fn solid_jpeg(width: u32, height: u32) -> Vec<u8> {
        let image = RgbImage::from_pixel(width, height, Rgb([60, 120, 180]));
        let mut buffer = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buffer, 90);
        encoder.encode_image(&image).unwrap();
        buffer
    }

    fn jpeg_with_orientation(jpeg: &[u8], orientation: u16) -> Vec<u8> {
        let mut exif = Vec::new();
        exif.extend_from_slice(b"Exif\0\0");
        exif.extend_from_slice(b"II\x2a\x00");
        exif.extend_from_slice(&8u32.to_le_bytes());
        exif.extend_from_slice(&1u16.to_le_bytes());
        exif.extend_from_slice(&0x0112u16.to_le_bytes());
        exif.extend_from_slice(&3u16.to_le_bytes());
        exif.extend_from_slice(&1u32.to_le_bytes());
        exif.extend_from_slice(&orientation.to_le_bytes());
        exif.extend_from_slice(&0u16.to_le_bytes());
        exif.extend_from_slice(&0u32.to_le_bytes());

        let mut out = Vec::new();
        out.extend_from_slice(&jpeg[..2]);
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&((exif.len() + 2) as u16).to_be_bytes());
        out.extend_from_slice(&exif);
        out.extend_from_slice(&jpeg[2..]);
        out
    }

    #[test]
    fn scaled_decode_uses_the_smallest_dct_scale_meeting_the_target() {
        let bytes = solid_jpeg(1600, 1200);

        let photo =
            decode_upright_scaled(&bytes, ExifMode::Ignore, JpegTarget::Longest(200)).unwrap();
        assert_eq!(photo.image.dimensions(), (200, 150));
        assert_eq!((photo.original_width, photo.original_height), (1600, 1200));

        let photo =
            decode_upright_scaled(&bytes, ExifMode::Ignore, JpegTarget::Longest(400)).unwrap();
        assert_eq!(photo.image.dimensions(), (400, 300));

        let photo =
            decode_upright_scaled(&bytes, ExifMode::Ignore, JpegTarget::Shortest(500)).unwrap();
        assert_eq!(photo.image.dimensions(), (800, 600));
    }

    #[test]
    fn scaled_decode_applies_exif_orientation() {
        let bytes = jpeg_with_orientation(&solid_jpeg(1600, 1200), 6);

        let photo =
            decode_upright_scaled(&bytes, ExifMode::OrientationOnly, JpegTarget::Longest(200))
                .unwrap();
        assert_eq!(photo.image.dimensions(), (150, 200));
        assert_eq!((photo.original_width, photo.original_height), (1200, 1600));

        let photo =
            decode_upright_scaled(&bytes, ExifMode::Ignore, JpegTarget::Longest(200)).unwrap();
        assert_eq!(photo.image.dimensions(), (200, 150));
        assert_eq!((photo.original_width, photo.original_height), (1600, 1200));
    }

    #[test]
    fn non_jpeg_inputs_fall_back_to_the_regular_decoder() {
        let image = RgbImage::from_pixel(320, 200, Rgb([20, 40, 60]));
        let mut bytes = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();

        let photo =
            decode_upright_scaled(&bytes, ExifMode::Ignore, JpegTarget::Longest(32)).unwrap();
        assert_eq!(photo.image.dimensions(), (320, 200));
        assert_eq!((photo.original_width, photo.original_height), (320, 200));
    }
}
