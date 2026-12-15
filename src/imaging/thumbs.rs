use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use anyhow::{Context, Result};
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, ImageFormat, RgbaImage};

use crate::domain::options::ExifMode;
use crate::imaging::decode;

/// Decodes a photo (honouring its EXIF orientation) and returns a small square
/// center-cropped thumbnail. Uses the embedded EXIF thumbnail when present and
/// falls back to decoding the full image otherwise.
pub fn generate_square_thumbnail(path: &Path, edge: u32) -> Result<RgbaImage> {
    if let Some(image) = embedded_thumbnail_from_file(path) {
        return Ok(square_thumbnail(&image, edge));
    }
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let decoded = decode::decode_upright_scaled(
        &bytes,
        ExifMode::OrientationOnly,
        decode::JpegTarget::Shortest(edge.max(1)),
    )?;
    Ok(square_thumbnail(&decoded.image, edge))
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

/// Reads only the JPEG header segments needed to find the embedded EXIF
/// thumbnail, avoiding loading entire (often large) camera files up front.
fn embedded_thumbnail_from_file(path: &Path) -> Option<DynamicImage> {
    let mut file = File::open(path).ok()?;
    let mut soi = [0u8; 2];
    file.read_exact(&mut soi).ok()?;
    if soi != [0xFF, 0xD8] {
        return None;
    }
    loop {
        let mut byte = [0u8; 1];
        file.read_exact(&mut byte).ok()?;
        if byte[0] != 0xFF {
            return None;
        }
        let mut marker = 0xFF;
        while marker == 0xFF {
            file.read_exact(&mut byte).ok()?;
            marker = byte[0];
        }
        if marker == 0xDA || marker == 0xD9 {
            return None;
        }
        if marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            continue;
        }
        let mut length_bytes = [0u8; 2];
        file.read_exact(&mut length_bytes).ok()?;
        let length = usize::from(u16::from_be_bytes(length_bytes));
        if length < 2 {
            return None;
        }
        let payload_len = length - 2;
        if marker == 0xE1 {
            let mut payload = vec![0u8; payload_len];
            file.read_exact(&mut payload).ok()?;
            if let Some(tiff) = payload.strip_prefix(b"Exif\0\0") {
                let (thumbnail, orientation) = parse_thumbnail(tiff)?;
                let mut image =
                    image::load_from_memory_with_format(thumbnail, ImageFormat::Jpeg).ok()?;
                if let Some(orientation) = orientation {
                    image.apply_orientation(orientation);
                }
                if image.width() < 16 || image.height() < 16 {
                    return None;
                }
                return Some(image);
            }
            continue;
        }
        file.seek(SeekFrom::Current(payload_len as i64)).ok()?;
    }
}

fn parse_thumbnail(tiff: &[u8]) -> Option<(&[u8], Option<Orientation>)> {
    let little = match tiff.get(0..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    if tiff_u16(tiff, 2, little)? != 42 {
        return None;
    }
    let ifd0_offset = tiff_u32(tiff, 4, little)? as usize;
    let (entries0, next_offset) = parse_ifd(tiff, ifd0_offset, little)?;

    let orientation = entries0
        .iter()
        .find(|(tag, _)| *tag == 0x0112)
        .and_then(|(_, value)| {
            let raw = if little {
                u16::from_le_bytes([value[0], value[1]])
            } else {
                u16::from_be_bytes([value[0], value[1]])
            };
            u8::try_from(raw).ok().and_then(Orientation::from_exif)
        });

    if next_offset == 0 {
        return None;
    }
    let (entries1, _) = parse_ifd(tiff, next_offset as usize, little)?;
    let offset = entries1
        .iter()
        .find(|(tag, _)| *tag == 0x0201)
        .map(|(_, value)| read_u32(*value, little) as usize)?;
    let length = entries1
        .iter()
        .find(|(tag, _)| *tag == 0x0202)
        .map(|(_, value)| read_u32(*value, little) as usize)?;
    let end = offset.checked_add(length)?;
    let thumbnail = tiff.get(offset..end)?;
    if thumbnail.len() < 4 || thumbnail[0] != 0xFF || thumbnail[1] != 0xD8 {
        return None;
    }
    Some((thumbnail, orientation))
}

type IfdEntry = (u16, [u8; 4]);

fn parse_ifd(data: &[u8], offset: usize, little: bool) -> Option<(Vec<IfdEntry>, u32)> {
    let count = usize::from(tiff_u16(data, offset, little)?);
    let entries_start = offset.checked_add(2)?;
    let entries_end = entries_start.checked_add(count.checked_mul(12)?)?;
    if entries_end.checked_add(4)? > data.len() {
        return None;
    }
    let mut entries = Vec::with_capacity(count);
    for index in 0..count {
        let base = entries_start + index * 12;
        let tag = tiff_u16(data, base, little)?;
        let mut value = [0u8; 4];
        value.copy_from_slice(data.get(base + 8..base + 12)?);
        entries.push((tag, value));
    }
    let next = tiff_u32(data, entries_end, little)?;
    Some((entries, next))
}

fn read_u32(value: [u8; 4], little: bool) -> u32 {
    if little {
        u32::from_le_bytes(value)
    } else {
        u32::from_be_bytes(value)
    }
}

fn tiff_u16(data: &[u8], offset: usize, little: bool) -> Option<u16> {
    let bytes = data.get(offset..offset + 2)?;
    Some(if little {
        u16::from_le_bytes([bytes[0], bytes[1]])
    } else {
        u16::from_be_bytes([bytes[0], bytes[1]])
    })
}

fn tiff_u32(data: &[u8], offset: usize, little: bool) -> Option<u32> {
    let bytes = data.get(offset..offset + 4)?;
    Some(if little {
        u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
    } else {
        u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage, Rgba};

    fn solid_jpeg(width: u32, height: u32, color: [u8; 3]) -> Vec<u8> {
        let image = RgbImage::from_pixel(width, height, Rgb(color));
        let mut buffer = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buffer, 90);
        encoder.encode_image(&image).unwrap();
        buffer
    }

    fn jpeg_with_embedded_thumbnail(
        main_jpeg: Vec<u8>,
        thumbnail_jpeg: &[u8],
        orientation: u16,
    ) -> Vec<u8> {
        // Minimal little-endian TIFF: IFD0 (orientation) -> IFD1 (thumbnail).
        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"II\x2a\x00");
        tiff.extend_from_slice(&8u32.to_le_bytes());

        let ifd0_offset = 8usize;
        let ifd0_size = 2 + 12 + 4;
        let ifd1_offset = ifd0_offset + ifd0_size;
        tiff.extend_from_slice(&1u16.to_le_bytes());
        tiff.extend_from_slice(&0x0112u16.to_le_bytes());
        tiff.extend_from_slice(&3u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&orientation.to_le_bytes());
        tiff.extend_from_slice(&0u16.to_le_bytes());
        tiff.extend_from_slice(&(ifd1_offset as u32).to_le_bytes());

        let ifd1_size = 2 + 24 + 4;
        let thumb_offset = ifd1_offset + ifd1_size;
        tiff.extend_from_slice(&2u16.to_le_bytes());
        tiff.extend_from_slice(&0x0201u16.to_le_bytes());
        tiff.extend_from_slice(&4u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&(thumb_offset as u32).to_le_bytes());
        tiff.extend_from_slice(&0x0202u16.to_le_bytes());
        tiff.extend_from_slice(&4u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&(thumbnail_jpeg.len() as u32).to_le_bytes());
        tiff.extend_from_slice(&0u32.to_le_bytes());
        tiff.extend_from_slice(thumbnail_jpeg);

        let mut payload = Vec::new();
        payload.extend_from_slice(b"Exif\0\0");
        payload.extend_from_slice(&tiff);

        let mut out = Vec::new();
        out.extend_from_slice(&main_jpeg[..2]);
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
        out.extend_from_slice(&payload);
        out.extend_from_slice(&main_jpeg[2..]);
        out
    }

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
        std::fs::write(&path, solid_jpeg(60, 30, [40, 90, 140])).unwrap();

        let thumbnail = generate_square_thumbnail(&path, 64).unwrap();
        assert_eq!(thumbnail.dimensions(), (64, 64));
    }

    #[test]
    fn prefers_the_embedded_exif_thumbnail() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.jpg");

        let main_jpeg = solid_jpeg(80, 60, [0, 0, 255]);
        let thumbnail_jpeg = solid_jpeg(40, 30, [255, 0, 0]);
        let jpeg = jpeg_with_embedded_thumbnail(main_jpeg, &thumbnail_jpeg, 1);
        std::fs::write(&path, jpeg).unwrap();

        let thumbnail = generate_square_thumbnail(&path, 16).unwrap();
        let pixel = thumbnail.get_pixel(8, 8);
        assert!(
            pixel[0] > 200 && pixel[2] < 60,
            "expected the embedded red thumbnail, got {pixel:?}"
        );
    }

    #[test]
    fn reads_embedded_thumbnail_after_other_header_segments() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.jpg");

        let main_jpeg = solid_jpeg(80, 60, [0, 0, 255]);
        let thumbnail_jpeg = solid_jpeg(40, 30, [255, 0, 0]);
        let jpeg = jpeg_with_embedded_thumbnail(main_jpeg, &thumbnail_jpeg, 1);
        let mut app0 = vec![0xFF, 0xE0, 0x00, 0x10];
        app0.extend_from_slice(b"JFIF\0");
        app0.extend_from_slice(&[0u8; 9]);
        let mut with_app0 = Vec::new();
        with_app0.extend_from_slice(&jpeg[..2]);
        with_app0.extend_from_slice(&app0);
        with_app0.extend_from_slice(&jpeg[2..]);
        std::fs::write(&path, with_app0).unwrap();

        let thumbnail = generate_square_thumbnail(&path, 16).unwrap();
        let pixel = thumbnail.get_pixel(8, 8);
        assert!(
            pixel[0] > 200 && pixel[2] < 60,
            "expected the embedded red thumbnail, got {pixel:?}"
        );
    }
}
