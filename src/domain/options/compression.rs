use serde::{Deserialize, Serialize};

/// Image format the compression stage exports to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputFormat {
    Jpeg,
    Heif,
    Png,
}

impl OutputFormat {
    pub const ALL: [Self; 3] = [Self::Jpeg, Self::Heif, Self::Png];

    pub fn label(self) -> &'static str {
        match self {
            Self::Jpeg => "JPEG",
            Self::Heif => "HEIF",
            Self::Png => "PNG",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Heif => "heic",
            Self::Png => "png",
        }
    }

    pub fn is_lossless(self) -> bool {
        matches!(self, Self::Png)
    }
}

/// Stage 1: re-encode JPEGs to the selected format, optionally limiting their
/// longest side.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CompressionOptions {
    pub compression_enabled: bool,
    pub resize_enabled: bool,
    pub max_side_px: u32,
    pub jpeg_quality: u8,
    pub format: OutputFormat,
}

impl Default for CompressionOptions {
    fn default() -> Self {
        Self {
            compression_enabled: true,
            resize_enabled: false,
            max_side_px: 2048,
            jpeg_quality: 92,
            format: OutputFormat::Jpeg,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_metadata_and_defaults() {
        assert_eq!(CompressionOptions::default().format, OutputFormat::Jpeg);
        assert_eq!(OutputFormat::Jpeg.extension(), "jpg");
        assert_eq!(OutputFormat::Heif.extension(), "heic");
        assert_eq!(OutputFormat::Png.extension(), "png");
        assert!(OutputFormat::Png.is_lossless());
        assert!(!OutputFormat::Jpeg.is_lossless());
        assert!(!OutputFormat::Heif.is_lossless());
    }
}
