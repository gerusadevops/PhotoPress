use std::io::Cursor;

use anyhow::{Context, Result};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader};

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
