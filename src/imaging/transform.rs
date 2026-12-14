use image::DynamicImage;
use image::imageops::FilterType;

/// Resizes `image` only when the requested dimensions differ, using the
/// high-quality Lanczos3 filter.
pub fn resize_exact(image: DynamicImage, width: u32, height: u32) -> DynamicImage {
    if (image.width(), image.height()) == (width, height) {
        return image;
    }
    image.resize_exact(width, height, FilterType::Lanczos3)
}
