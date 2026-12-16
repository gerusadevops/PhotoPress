use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use bytes::Bytes;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::{DynamicImage, ExtendedColorType, ImageEncoder, RgbaImage};
use img_parts::jpeg::Jpeg;
use img_parts::{ImageEXIF, ImageICC};

use crate::domain::options::{ExifMode, OutputFormat};

#[derive(Clone, Debug, Default)]
struct SourceMetadata {
    exif: Option<Vec<u8>>,
    icc: Option<Vec<u8>>,
}

pub fn encode_jpeg(rgba: &RgbaImage, quality: u8) -> Result<Vec<u8>> {
    let rgb = DynamicImage::ImageRgba8(rgba.clone()).into_rgb8();
    let mut encoded = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut encoded, quality);
    encoder
        .encode_image(&rgb)
        .context("encoding the watermarked image as JPEG")?;
    Ok(encoded)
}

fn encode_jpeg_with_fallback(rgba: &RgbaImage, quality: u8) -> Result<Vec<u8>> {
    if let Some(encoded) = crate::imaging::gpu::encode_jpeg(rgba, quality) {
        return Ok(encoded);
    }
    encode_jpeg(rgba, quality)
}

pub fn encode_png(rgba: &RgbaImage, exif: Option<&[u8]>, icc: Option<&[u8]>) -> Result<Vec<u8>> {
    let rgb = DynamicImage::ImageRgba8(rgba.clone()).into_rgb8();
    let mut encoded = Vec::new();
    let mut encoder = PngEncoder::new(&mut encoded);
    if let Some(icc) = icc {
        encoder
            .set_icc_profile(icc.to_vec())
            .context("setting the PNG ICC profile")?;
    }
    if let Some(exif) = exif {
        encoder
            .set_exif_metadata(exif.to_vec())
            .context("setting the PNG EXIF metadata")?;
    }
    encoder
        .write_image(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            ExtendedColorType::Rgb8,
        )
        .context("encoding the image as PNG")?;
    Ok(encoded)
}

/// Encodes `rgba` as HEIF (HEVC, `.heic`). macOS uses the native ImageIO
/// encoder; other platforms use libheif.
pub fn encode_heif(rgba: &RgbaImage, quality: u8) -> Result<Vec<u8>> {
    encode_heif_impl(rgba, quality, None, None)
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
    let metadata = source_metadata(original_jpeg, exif_mode)?;
    let encoded = encode_jpeg_with_fallback(rgba, quality)?;
    let bytes = with_jpeg_metadata(encoded, metadata.as_ref())?;
    fs::write(output, bytes).with_context(|| format!("writing {}", output.display()))?;
    Ok(())
}

/// Saves `rgba` using the selected output format, preserving the original
/// metadata when requested and supported by the format.
pub fn save_image(
    rgba: &RgbaImage,
    original_jpeg: &[u8],
    output: &Path,
    quality: u8,
    format: OutputFormat,
    exif_mode: ExifMode,
) -> Result<()> {
    let metadata = source_metadata(original_jpeg, exif_mode)?;
    let bytes = match format {
        OutputFormat::Jpeg => {
            with_jpeg_metadata(encode_jpeg_with_fallback(rgba, quality)?, metadata.as_ref())?
        }
        OutputFormat::Png => encode_png(
            rgba,
            metadata.as_ref().and_then(|meta| meta.exif.as_deref()),
            metadata.as_ref().and_then(|meta| meta.icc.as_deref()),
        )?,
        OutputFormat::Heif => {
            encode_heif_impl(rgba, quality, Some(original_jpeg), metadata.as_ref())?
        }
    };
    fs::write(output, bytes).with_context(|| format!("writing {}", output.display()))?;
    Ok(())
}

fn source_metadata(original_jpeg: &[u8], exif_mode: ExifMode) -> Result<Option<SourceMetadata>> {
    if exif_mode != ExifMode::Preserve {
        return Ok(None);
    }
    let original = Jpeg::from_bytes(Bytes::copy_from_slice(original_jpeg))
        .context("reading metadata from the original JPEG")?;
    let exif = original.exif().map(|exif| {
        let mut exif = exif.to_vec();
        let _ = image::metadata::Orientation::remove_from_exif_chunk(&mut exif);
        exif
    });
    let icc = original.icc_profile().map(|icc| icc.to_vec());
    Ok(Some(SourceMetadata { exif, icc }))
}

fn with_jpeg_metadata(encoded: Vec<u8>, metadata: Option<&SourceMetadata>) -> Result<Vec<u8>> {
    let Some(metadata) = metadata else {
        return Ok(encoded);
    };
    let mut output = Jpeg::from_bytes(Bytes::from(encoded)).context("reading the encoded JPEG")?;
    if let Some(exif) = &metadata.exif {
        output.set_exif(Some(Bytes::from(exif.clone())));
    }
    if let Some(icc) = &metadata.icc {
        output.set_icc_profile(Some(Bytes::from(icc.clone())));
    }
    let mut bytes = Vec::new();
    output
        .encoder()
        .write_to(&mut bytes)
        .context("writing the JPEG with metadata")?;
    Ok(bytes)
}

#[cfg(target_os = "macos")]
fn encode_heif_impl(
    rgba: &RgbaImage,
    quality: u8,
    original_jpeg: Option<&[u8]>,
    metadata: Option<&SourceMetadata>,
) -> Result<Vec<u8>> {
    use objc2_core_foundation::{
        CFData, CFDictionary, CFMutableData, CFNumber, CFRetained, CFString,
    };
    use objc2_core_graphics::{
        CGBitmapInfo, CGColorRenderingIntent, CGDataProvider, CGImage, CGImageAlphaInfo,
        CGImageByteOrderInfo,
    };
    use objc2_image_io::{CGImageDestination, kCGImageDestinationLossyCompressionQuality};

    let width = rgba.width() as usize;
    let height = rgba.height() as usize;
    if width == 0 || height == 0 {
        bail!("cannot encode an empty image as HEIF");
    }

    let pixels = CFData::from_bytes(rgba.as_raw());
    let provider =
        CGDataProvider::with_cf_data(Some(&pixels)).context("creating the HEIF pixel provider")?;
    let color_space = color_space_for_icc(metadata.and_then(|meta| meta.icc.as_deref()))?;
    let bitmap_info =
        CGBitmapInfo(CGImageAlphaInfo::NoneSkipLast.0 | CGImageByteOrderInfo::OrderDefault.0);
    // SAFETY: the provider owns the RGBA bytes and the bitmap info describes
    // the same 8-bit, 4-bytes-per-pixel layout.
    let image = unsafe {
        CGImage::new(
            width,
            height,
            8,
            32,
            width * 4,
            Some(&color_space),
            bitmap_info,
            Some(&provider),
            std::ptr::null(),
            false,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }
    .context("creating the HEIF image")?;

    let output_data = CFMutableData::new(None, 0).context("allocating the HEIF output")?;
    let uti = CFString::from_static_str("public.heic");
    // SAFETY: the UTI and options match ImageIO's expectations.
    let destination = unsafe { CGImageDestination::with_data(&output_data, &uti, 1, None) }
        .context("creating the HEIF destination")?;

    let quality_value = CFNumber::new_f64(f64::from(quality.clamp(1, 100)) / 100.0);
    // SAFETY: the constant is a valid CFString provided by ImageIO.
    let quality_key = unsafe { kCGImageDestinationLossyCompressionQuality };
    let properties: CFRetained<CFDictionary<CFString, CFNumber>> =
        CFDictionary::from_slices(&[quality_key], &[&quality_value]);
    let properties = properties.as_opaque();

    let cg_metadata = original_jpeg
        .filter(|_| metadata.is_some())
        .and_then(heif_metadata_from_jpeg);
    match &cg_metadata {
        Some(cg_metadata) => {
            // SAFETY: the image, metadata and properties are valid ImageIO objects.
            unsafe {
                destination.add_image_and_metadata(&image, Some(&**cg_metadata), Some(properties));
            }
        }
        None => {
            // SAFETY: the image and properties are valid ImageIO objects.
            unsafe {
                destination.add_image(&image, Some(properties));
            }
        }
    }
    // SAFETY: finalizing a destination with an added image is safe.
    if !unsafe { destination.finalize() } {
        bail!("ImageIO could not encode the image as HEIC");
    }
    Ok(output_data.to_vec())
}

#[cfg(target_os = "macos")]
fn color_space_for_icc(
    icc: Option<&[u8]>,
) -> Result<objc2_core_foundation::CFRetained<objc2_core_graphics::CGColorSpace>> {
    use objc2_core_foundation::CFData;
    use objc2_core_graphics::{CGColorSpace, CGDataProvider, kCGColorSpaceSRGB};

    if let Some(icc) = icc {
        let data = CFData::from_bytes(icc);
        if let Some(provider) = CGDataProvider::with_cf_data(Some(&data)) {
            // SAFETY: the provider owns the ICC profile bytes.
            if let Some(space) =
                unsafe { CGColorSpace::new_icc_based(3, std::ptr::null(), Some(&provider), None) }
            {
                return Ok(space);
            }
        }
    }
    // SAFETY: the constant is a valid CFString provided by CoreGraphics.
    let srgb = unsafe { kCGColorSpaceSRGB };
    CGColorSpace::with_name(Some(srgb))
        .or_else(CGColorSpace::new_device_rgb)
        .context("creating the HEIF color space")
}

#[cfg(target_os = "macos")]
fn heif_metadata_from_jpeg(
    original_jpeg: &[u8],
) -> Option<objc2_core_foundation::CFRetained<objc2_image_io::CGMutableImageMetadata>> {
    use objc2_core_foundation::{CFData, CFString};
    use objc2_image_io::{CGImageSource, CGMutableImageMetadata};

    let source_data = CFData::from_bytes(original_jpeg);
    // SAFETY: the data is a JPEG encoded image.
    let source = unsafe { CGImageSource::with_data(&source_data, None) }?;
    // SAFETY: reading metadata from a valid image source with no options.
    let metadata = unsafe { source.metadata_at_index(0, None) }?;
    // SAFETY: creating a mutable copy of valid metadata.
    let mutable = unsafe { CGMutableImageMetadata::new_copy(&metadata) }?;
    for path in ["exif:Orientation", "tiff:Orientation"] {
        let path = CFString::from_static_str(path);
        // SAFETY: the path refers to a tag in the metadata container.
        unsafe {
            mutable.remove_tag_with_path(None, &path);
        }
    }
    Some(mutable)
}

#[cfg(not(target_os = "macos"))]
fn encode_heif_impl(
    rgba: &RgbaImage,
    quality: u8,
    _original_jpeg: Option<&[u8]>,
    metadata: Option<&SourceMetadata>,
) -> Result<Vec<u8>> {
    use libheif_rs::{
        Channel, ColorProfileRaw, ColorSpace, CompressionFormat, EncoderQuality, HeifContext,
        Image, LibHeif, RgbChroma, color_profile_types,
    };

    let (width, height) = (rgba.width(), rgba.height());
    let mut image = Image::new(width, height, ColorSpace::Rgb(RgbChroma::C444))
        .context("creating the libheif image")?;
    image
        .create_plane(Channel::R, width, height, 8)
        .context("creating the HEIF red plane")?;
    image
        .create_plane(Channel::G, width, height, 8)
        .context("creating the HEIF green plane")?;
    image
        .create_plane(Channel::B, width, height, 8)
        .context("creating the HEIF blue plane")?;
    {
        let mut planes = image.planes_mut();
        let mut red = planes.r.take().context("missing the HEIF red plane")?;
        let mut green = planes.g.take().context("missing the HEIF green plane")?;
        let mut blue = planes.b.take().context("missing the HEIF blue plane")?;
        let stride = red.stride;
        for (x, y, pixel) in rgba.enumerate_pixels() {
            let index = y as usize * stride + x as usize;
            red.data[index] = pixel[0];
            green.data[index] = pixel[1];
            blue.data[index] = pixel[2];
        }
    }
    if let Some(icc) = metadata.and_then(|meta| meta.icc.as_deref()) {
        let profile = ColorProfileRaw::new(color_profile_types::PROF, icc.to_vec());
        image
            .set_color_profile_raw(&profile)
            .context("setting the HEIF ICC profile")?;
    }

    let lib_heif = LibHeif::new();
    let mut context = HeifContext::new().context("creating the HEIF context")?;
    let mut encoder = lib_heif
        .encoder_for_format(CompressionFormat::Hevc)
        .context("libheif is missing an HEVC encoder (for example x265)")?;
    encoder
        .set_quality(EncoderQuality::Lossy(quality.clamp(1, 100)))
        .context("configuring the HEIF quality")?;
    let handle = context
        .encode_image(&image, &mut encoder, None)
        .context("encoding the image as HEIF")?;
    if let Some(exif) = metadata.and_then(|meta| meta.exif.as_deref()) {
        context
            .add_exif_metadata(&handle, exif)
            .context("embedding EXIF metadata in the HEIF image")?;
    }
    context.write_to_bytes().context("writing the HEIF image")
}

/// Whether this environment can encode HEIF images. macOS uses ImageIO's HEVC
/// encoder, which virtualized machines may not expose; other platforms need
/// libheif to have an HEVC encoder installed.
#[cfg(test)]
pub(crate) fn heif_encoding_available() -> bool {
    static AVAILABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *AVAILABLE.get_or_init(|| encode_heif(&RgbaImage::new(8, 8), 50).is_ok())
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
    fn saving_without_metadata_writes_a_jpeg_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.jpg");
        let original = encode_jpeg(&gradient(), 90).unwrap();
        save_jpeg(&gradient(), &original, &path, 92, ExifMode::Ignore).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert!(image::load_from_memory(&bytes).is_ok());
    }

    #[test]
    fn preserved_metadata_is_copied_and_orientation_cleared_in_jpeg() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.jpg");
        let original = jpeg_with_metadata(6);

        save_jpeg(&gradient(), &original, &path, 92, ExifMode::Preserve).unwrap();
        let bytes = fs::read(&path).unwrap();

        let jpeg = Jpeg::from_bytes(Bytes::from(bytes)).unwrap();
        let exif = jpeg.exif().expect("EXIF block should be preserved");
        assert_eq!(
            image::metadata::Orientation::from_exif_chunk(&exif),
            Some(image::metadata::Orientation::NoTransforms)
        );
        assert!(jpeg.icc_profile().is_some());
    }

    #[test]
    fn png_output_is_readable_and_carries_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.png");
        let original = jpeg_with_metadata(6);

        save_image(
            &gradient(),
            &original,
            &path,
            92,
            OutputFormat::Png,
            ExifMode::Preserve,
        )
        .unwrap();
        let bytes = fs::read(&path).unwrap();
        assert!(bytes.starts_with(&[0x89, b'P', b'N', b'G']));
        let decoded = image::load_from_memory(&bytes).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (64, 48));

        let exif = png_chunk(&bytes, *b"eXIf").expect("PNG should keep EXIF");
        assert_eq!(
            image::metadata::Orientation::from_exif_chunk(exif),
            Some(image::metadata::Orientation::NoTransforms)
        );
        assert!(png_chunk(&bytes, *b"iCCP").is_some(), "PNG should keep ICC");
    }

    #[test]
    fn png_output_drops_metadata_when_not_preserving() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.png");
        let original = jpeg_with_metadata(6);

        save_image(
            &gradient(),
            &original,
            &path,
            92,
            OutputFormat::Png,
            ExifMode::OrientationOnly,
        )
        .unwrap();
        let bytes = fs::read(&path).unwrap();
        assert!(png_chunk(&bytes, *b"eXIf").is_none());
        assert!(png_chunk(&bytes, *b"iCCP").is_none());
    }

    #[test]
    fn heif_output_is_a_readable_heic() {
        if !heif_encoding_available() {
            eprintln!("skipping: HEIF encoding is unavailable in this environment");
            return;
        }
        let encoded = encode_heif(&gradient(), 90).unwrap();
        assert!(encoded.len() > 12);
        assert_eq!(&encoded[4..8], b"ftyp");

        #[cfg(target_os = "macos")]
        {
            use objc2_core_foundation::CFData;
            use objc2_core_graphics::CGImage;
            use objc2_image_io::CGImageSource;

            let data = CFData::from_bytes(&encoded);
            let source = unsafe { CGImageSource::with_data(&data, None) }.unwrap();
            let image = unsafe { source.image_at_index(0, None) }.unwrap();
            assert_eq!(
                (CGImage::width(Some(&image)), CGImage::height(Some(&image))),
                (64, 48)
            );
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn heif_round_trip_preserves_pixel_colors() {
        use objc2_core_foundation::{CFData, CGPoint, CGRect, CGSize};
        use objc2_core_graphics::{
            CGBitmapContextCreate, CGBitmapInfo, CGColorSpace, CGContext, CGImageAlphaInfo,
            CGImageByteOrderInfo,
        };
        use objc2_image_io::CGImageSource;

        if !heif_encoding_available() {
            eprintln!("skipping: HEIF encoding is unavailable in this environment");
            return;
        }
        let image = RgbaImage::from_pixel(8, 8, Rgba([200, 40, 90, 255]));
        let encoded = encode_heif(&image, 100).unwrap();
        let data = CFData::from_bytes(&encoded);
        let source = unsafe { CGImageSource::with_data(&data, None) }.unwrap();
        let cg_image = unsafe { source.image_at_index(0, None) }.unwrap();

        let mut buffer = vec![0u8; 8 * 8 * 4];
        let color_space = CGColorSpace::new_device_rgb().unwrap();
        let bitmap_info = CGBitmapInfo(
            CGImageAlphaInfo::PremultipliedLast.0 | CGImageByteOrderInfo::Order32Big.0,
        );
        let context = unsafe {
            CGBitmapContextCreate(
                buffer.as_mut_ptr().cast(),
                8,
                8,
                8,
                8 * 4,
                Some(&color_space),
                bitmap_info.0,
            )
        }
        .unwrap();
        let rect = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(8.0, 8.0));
        CGContext::draw_image(Some(&context), rect, Some(&cg_image));

        assert!(
            buffer[0].abs_diff(200) <= 12,
            "red channel was {}",
            buffer[0]
        );
        assert!(
            buffer[1].abs_diff(40) <= 12,
            "green channel was {}",
            buffer[1]
        );
        assert!(
            buffer[2].abs_diff(90) <= 12,
            "blue channel was {}",
            buffer[2]
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn heif_output_preserves_metadata_without_orientation() {
        use objc2_core_foundation::{CFData, CFString};
        use objc2_image_io::CGImageSource;

        if !heif_encoding_available() {
            eprintln!("skipping: HEIF encoding is unavailable in this environment");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.heic");
        let original = jpeg_with_metadata(6);

        save_image(
            &gradient(),
            &original,
            &path,
            90,
            OutputFormat::Heif,
            ExifMode::Preserve,
        )
        .unwrap();
        let bytes = fs::read(&path).unwrap();
        let data = CFData::from_bytes(&bytes);
        let source = unsafe { CGImageSource::with_data(&data, None) }.unwrap();
        let metadata = unsafe { source.metadata_at_index(0, None) }
            .expect("HEIF output should carry metadata");

        let orientation_path = CFString::from_str("exif:Orientation");
        assert!(
            unsafe { metadata.tag_with_path(None, &orientation_path) }.is_none(),
            "orientation tag should be cleared"
        );
        let tiff_orientation_path = CFString::from_str("tiff:Orientation");
        if let Some(tag) = unsafe { metadata.tag_with_path(None, &tiff_orientation_path) } {
            let value = unsafe { tag.value() }.expect("orientation tag should have a value");
            match value.downcast::<objc2_core_foundation::CFNumber>() {
                Ok(number) => assert_eq!(number.as_i32(), Some(1), "orientation should be upright"),
                Err(value) => {
                    let text = value
                        .downcast::<CFString>()
                        .expect("orientation should be a number or string")
                        .to_string();
                    assert_eq!(text, "1", "orientation should be upright");
                }
            }
        }
        let make_path = CFString::from_str("tiff:Make");
        assert!(
            unsafe { metadata.tag_with_path(None, &make_path) }.is_some(),
            "Make tag should be preserved"
        );

        let image = unsafe { source.image_at_index(0, None) }.unwrap();
        let color_space = objc2_core_graphics::CGImage::color_space(Some(&image))
            .expect("HEIF image should have a color space");
        let icc = objc2_core_graphics::CGColorSpace::icc_data(Some(&color_space))
            .expect("HEIF image should carry an ICC profile");
        assert!(!icc.to_vec().is_empty());
    }

    /// Builds a tiny JPEG whose EXIF block carries the given orientation tag.
    fn jpeg_with_metadata(orientation: u16) -> Vec<u8> {
        let mut buffer = Vec::new();
        let mut encoder = JpegEncoder::new_with_quality(&mut buffer, 90);
        encoder.encode_image(&gradient()).unwrap();

        let mut jpeg = Jpeg::from_bytes(Bytes::from(buffer)).unwrap();
        jpeg.set_exif(Some(Bytes::from(exif_with_orientation_and_make(
            orientation,
        ))));
        jpeg.set_icc_profile(Some(Bytes::from(test_icc_profile())));
        let mut out = Vec::new();
        jpeg.encoder().write_to(&mut out).unwrap();
        out
    }

    fn test_icc_profile() -> Vec<u8> {
        #[cfg(target_os = "macos")]
        {
            let space = objc2_core_graphics::CGColorSpace::with_name(Some(unsafe {
                objc2_core_graphics::kCGColorSpaceSRGB
            }))
            .unwrap();
            objc2_core_graphics::CGColorSpace::icc_data(Some(&space))
                .unwrap()
                .to_vec()
        }
        #[cfg(not(target_os = "macos"))]
        {
            b"fake-icc-profile".to_vec()
        }
    }

    /// Minimal little-endian TIFF/EXIF block with Orientation and Make entries.
    fn exif_with_orientation_and_make(orientation: u16) -> Vec<u8> {
        let make = b"PixelTest\0";
        let mut exif = Vec::new();
        exif.extend_from_slice(b"II\x2a\x00"); // little-endian TIFF header
        exif.extend_from_slice(&8u32.to_le_bytes()); // IFD0 offset
        exif.extend_from_slice(&2u16.to_le_bytes()); // two entries
        exif.extend_from_slice(&0x0112u16.to_le_bytes()); // Orientation tag
        exif.extend_from_slice(&3u16.to_le_bytes()); // SHORT
        exif.extend_from_slice(&1u32.to_le_bytes()); // count
        exif.extend_from_slice(&orientation.to_le_bytes()); // inline value
        exif.extend_from_slice(&0u16.to_le_bytes()); // pad
        exif.extend_from_slice(&0x010Fu16.to_le_bytes()); // Make tag
        exif.extend_from_slice(&2u16.to_le_bytes()); // ASCII
        exif.extend_from_slice(&(make.len() as u32).to_le_bytes()); // count
        exif.extend_from_slice(&38u32.to_le_bytes()); // value offset
        exif.extend_from_slice(&0u32.to_le_bytes()); // next IFD offset
        debug_assert_eq!(exif.len(), 38);
        exif.extend_from_slice(make);
        exif
    }

    fn png_chunk(png: &[u8], kind: [u8; 4]) -> Option<&[u8]> {
        let mut offset = 8;
        while offset + 12 <= png.len() {
            let length = u32::from_be_bytes(png[offset..offset + 4].try_into().ok()?) as usize;
            let chunk_end = offset + 8 + length;
            if chunk_end + 4 > png.len() {
                return None;
            }
            if png[offset + 4..offset + 8] == kind {
                return Some(&png[offset + 8..chunk_end]);
            }
            offset = chunk_end + 4;
        }
        None
    }
}
