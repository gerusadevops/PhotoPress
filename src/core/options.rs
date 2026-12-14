use std::path::{Component, Path};

/// Where the watermark is placed on each photo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub position: Position,
    pub size_mode: SizeMode,
    pub scale_pct: u32,
    pub scale_px: u32,
    pub opacity_pct: u32,
    pub white_to_transparent: bool,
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
        assert_eq!(opts.subfolder, "watermarked");
        assert_eq!(opts.naming, Naming::Same);
        assert!(opts.recursive);
        assert_eq!(opts.jpeg_quality, 92);
        assert_eq!(opts.exif_mode, ExifMode::Preserve);
        assert!(opts.overwrite);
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
