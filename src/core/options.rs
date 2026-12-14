use std::path::{Component, Path};

use serde::{Deserialize, Serialize};

/// Where the watermark is placed on each photo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Position {
    TopLeft,
    TopCenter,
    TopRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
    Center,
    Tiled,
}

impl Position {
    pub const ALL: [Self; 8] = [
        Self::TopLeft,
        Self::TopCenter,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomCenter,
        Self::BottomRight,
        Self::Center,
        Self::Tiled,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::TopLeft => "Top left",
            Self::TopCenter => "Top center",
            Self::TopRight => "Top right",
            Self::BottomLeft => "Bottom left",
            Self::BottomCenter => "Bottom center",
            Self::BottomRight => "Bottom right",
            Self::Center => "Center",
            Self::Tiled => "Tiled",
        }
    }
}

/// How output file names are derived from the originals.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Naming {
    Same,
    Suffix,
    Prefix,
}

impl Naming {
    pub const ALL: [Self; 3] = [Self::Same, Self::Suffix, Self::Prefix];

    pub fn label(self) -> &'static str {
        match self {
            Self::Same => "Same name",
            Self::Suffix => "Suffix _wm",
            Self::Prefix => "Prefix wm_",
        }
    }
}

/// What to do with the metadata of the original file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExifMode {
    /// Copy the original EXIF block and clear the orientation tag (pixels are rotated).
    Preserve,
    /// Rotate pixels according to EXIF orientation but drop all metadata.
    OrientationOnly,
    /// Do not read or write any metadata.
    Ignore,
}

impl ExifMode {
    pub const ALL: [Self; 3] = [Self::Preserve, Self::OrientationOnly, Self::Ignore];

    pub fn label(self) -> &'static str {
        match self {
            Self::Preserve => "Preserve orientation + EXIF",
            Self::OrientationOnly => "Apply orientation only",
            Self::Ignore => "Ignore EXIF",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SizeMode {
    Percent,
    Pixels,
}

impl SizeMode {
    pub const ALL: [Self; 2] = [Self::Percent, Self::Pixels];

    pub fn label(self) -> &'static str {
        match self {
            Self::Percent => "Percent of width",
            Self::Pixels => "Fixed pixels",
        }
    }
}

/// Requested watermark width, either relative to the photo or absolute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatermarkSize {
    Percent(u32),
    Pixels(u32),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub position: Position,
    pub size_mode: SizeMode,
    pub scale_pct: u32,
    pub scale_px: u32,
    pub opacity_pct: u32,
    pub white_to_transparent: bool,
    /// Stage 1: re-encode JPEGs, optionally limiting their longest side.
    pub compression_enabled: bool,
    pub resize_enabled: bool,
    pub max_side_px: u32,
    /// Stage 2: draw the watermark.
    pub watermark_enabled: bool,
    pub subfolder: String,
    pub naming: Naming,
    pub recursive: bool,
    pub jpeg_quality: u8,
    pub exif_mode: ExifMode,
    pub overwrite: bool,
}

impl Options {
    pub fn watermark_size(&self) -> WatermarkSize {
        match self.size_mode {
            SizeMode::Percent => WatermarkSize::Percent(self.scale_pct),
            SizeMode::Pixels => WatermarkSize::Pixels(self.scale_px),
        }
    }

    pub fn has_work(&self) -> bool {
        self.compression_enabled || self.watermark_enabled
    }

    /// Compression defines the output quality; watermark-only output keeps
    /// maximum quality.
    pub fn effective_jpeg_quality(&self) -> u8 {
        if self.compression_enabled {
            self.jpeg_quality
        } else {
            100
        }
    }

    /// Final dimensions after the optional resize step (never upscales).
    pub fn resized_dimensions(&self, width: u32, height: u32) -> (u32, u32) {
        if !(self.compression_enabled && self.resize_enabled) || self.max_side_px == 0 {
            return (width, height);
        }
        let longest = width.max(height);
        if longest == 0 || longest <= self.max_side_px {
            return (width, height);
        }
        let scale = f64::from(self.max_side_px) / f64::from(longest);
        let new_width = (f64::from(width) * scale).round().max(1.0) as u32;
        let new_height = (f64::from(height) * scale).round().max(1.0) as u32;
        (new_width, new_height)
    }
}

impl Default for Options {
    fn default() -> Self {
        Self {
            position: Position::BottomRight,
            size_mode: SizeMode::Percent,
            scale_pct: 20,
            scale_px: 200,
            opacity_pct: 100,
            white_to_transparent: false,
            compression_enabled: true,
            resize_enabled: false,
            max_side_px: 2048,
            watermark_enabled: false,
            subfolder: "watermarked".to_string(),
            naming: Naming::Same,
            recursive: true,
            jpeg_quality: 92,
            exif_mode: ExifMode::Preserve,
            overwrite: true,
        }
    }
}

/// Ensures the subfolder is a relative path without `.`/`..` segments so the
/// output can never escape the source folder.
pub fn validate_subfolder(name: &str) -> Result<(), String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("The output subfolder name cannot be empty.".to_string());
    }
    let path = Path::new(trimmed);
    if path.is_absolute() {
        return Err(
            "Use a relative name for the output subfolder, not an absolute path.".to_string(),
        );
    }
    if path
        .components()
        .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err("The output subfolder cannot contain '.' or '..' path segments.".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subfolder_validation_accepts_relative_names() {
        assert!(validate_subfolder("watermarked").is_ok());
        assert!(validate_subfolder("out/final").is_ok());
        assert!(validate_subfolder("  watermarked  ").is_ok());
    }

    #[test]
    fn subfolder_validation_rejects_unsafe_names() {
        assert!(validate_subfolder("").is_err());
        assert!(validate_subfolder("   ").is_err());
        assert!(validate_subfolder("/tmp/out").is_err());
        assert!(validate_subfolder("../out").is_err());
        assert!(validate_subfolder("out/../../escape").is_err());
        assert!(validate_subfolder("./out").is_err());
    }

    #[test]
    fn defaults_match_product_decisions() {
        let opts = Options::default();
        assert_eq!(opts.position, Position::BottomRight);
        assert_eq!(opts.size_mode, SizeMode::Percent);
        assert_eq!(opts.scale_pct, 20);
        assert_eq!(opts.scale_px, 200);
        assert_eq!(opts.opacity_pct, 100);
        assert!(!opts.white_to_transparent);
        assert!(opts.compression_enabled);
        assert!(!opts.resize_enabled);
        assert_eq!(opts.max_side_px, 2048);
        assert!(!opts.watermark_enabled);
        assert_eq!(opts.subfolder, "watermarked");
        assert_eq!(opts.naming, Naming::Same);
        assert!(opts.recursive);
        assert_eq!(opts.jpeg_quality, 92);
        assert_eq!(opts.exif_mode, ExifMode::Preserve);
        assert!(opts.overwrite);
    }

    #[test]
    fn effective_quality_uses_100_when_only_watermark_is_enabled() {
        let mut opts = Options {
            compression_enabled: false,
            watermark_enabled: true,
            jpeg_quality: 70,
            ..Options::default()
        };
        assert_eq!(opts.effective_jpeg_quality(), 100);

        opts.compression_enabled = true;
        assert_eq!(opts.effective_jpeg_quality(), 70);
    }

    #[test]
    fn resize_only_applies_inside_the_compression_stage_and_never_upscales() {
        let mut opts = Options {
            resize_enabled: true,
            max_side_px: 1000,
            ..Options::default()
        };
        assert_eq!(opts.resized_dimensions(4000, 3000), (1000, 750));
        assert_eq!(opts.resized_dimensions(800, 600), (800, 600));

        opts.compression_enabled = false;
        assert_eq!(opts.resized_dimensions(4000, 3000), (4000, 3000));
    }

    #[test]
    fn has_work_requires_at_least_one_stage() {
        let mut opts = Options {
            compression_enabled: false,
            watermark_enabled: false,
            ..Options::default()
        };
        assert!(!opts.has_work());
        opts.watermark_enabled = true;
        assert!(opts.has_work());
        opts.watermark_enabled = false;
        opts.compression_enabled = true;
        assert!(opts.has_work());
    }

    #[test]
    fn watermark_size_follows_the_selected_mode() {
        let mut opts = Options::default();
        assert_eq!(opts.watermark_size(), WatermarkSize::Percent(20));

        opts.size_mode = SizeMode::Pixels;
        opts.scale_px = 150;
        assert_eq!(opts.watermark_size(), WatermarkSize::Pixels(150));
    }
}
