mod clone;
mod compression;
mod filter;
mod output;
mod relocate;
mod watermark;

use std::ops::Deref;

use serde::{Deserialize, Serialize};

pub use clone::CloneOptions;
pub use compression::{CompressionOptions, OutputFormat};
pub use filter::FilterOptions;
pub use relocate::MoveOptions;
pub use output::{ExifMode, Naming, OutputOptions, validate_subfolder};
pub use watermark::{Position, SizeMode, WatermarkOptions, WatermarkSize};

/// All settings that describe a processing run.
///
/// The sub-structs are flattened when serialized so the on-disk JSON format
/// stays flat and backwards compatible with existing settings files.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    #[serde(flatten)]
    pub compression: CompressionOptions,
    #[serde(flatten)]
    pub watermark: WatermarkOptions,
    #[serde(flatten)]
    pub filter: FilterOptions,
    #[serde(flatten)]
    pub clone: CloneOptions,
    #[serde(flatten)]
    pub relocate: MoveOptions,
    #[serde(flatten)]
    pub output: OutputOptions,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            compression: CompressionOptions::default(),
            watermark: WatermarkOptions::default(),
            filter: FilterOptions::default(),
            clone: CloneOptions::default(),
            relocate: MoveOptions::default(),
            output: OutputOptions::default(),
        }
    }
}

impl Options {
    pub fn watermark_size(&self) -> WatermarkSize {
        self.watermark.size()
    }

    pub fn has_work(&self) -> bool {
        self.compression.compression_enabled || self.watermark.watermark_enabled
    }

    /// Clone/Move in subdirectory are export procedures on their own even
    /// though they do not render pixels.
    pub fn has_export_work(&self) -> bool {
        self.has_work() || self.clone.clone_enabled || self.relocate.move_enabled
    }

    /// Compression defines the output quality for lossy formats; watermark-only
    /// output keeps maximum quality.
    pub fn effective_jpeg_quality(&self) -> u8 {
        if self.compression.compression_enabled {
            self.compression.jpeg_quality
        } else {
            100
        }
    }

    /// Final dimensions after the optional resize step (never upscales).
    pub fn resized_dimensions(&self, width: u32, height: u32) -> (u32, u32) {
        if !(self.compression.compression_enabled && self.compression.resize_enabled)
            || self.compression.max_side_px == 0
        {
            return (width, height);
        }
        let longest = width.max(height);
        if longest == 0 || longest <= self.compression.max_side_px {
            return (width, height);
        }
        let scale = f64::from(self.compression.max_side_px) / f64::from(longest);
        let new_width = (f64::from(width) * scale).round().max(1.0) as u32;
        let new_height = (f64::from(height) * scale).round().max(1.0) as u32;
        (new_width, new_height)
    }

    pub fn validate(&self) -> Result<(), String> {
        validate_subfolder(&self.output.subfolder)
    }
}

/// Options that have passed the cross-field validation required before any
/// processing or scanning happens.
#[derive(Clone, Debug, PartialEq)]
pub struct ValidatedOptions(Options);

impl ValidatedOptions {
    pub fn new(options: Options) -> Result<Self, String> {
        options.validate()?;
        Ok(Self(options))
    }

    pub fn from_ref(options: &Options) -> Result<Self, String> {
        Self::new(options.clone())
    }

    pub fn into_inner(self) -> Options {
        self.0
    }
}

impl Deref for ValidatedOptions {
    type Target = Options;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_product_decisions() {
        let opts = Options::default();
        assert_eq!(opts.watermark.position, Position::BottomRight);
        assert_eq!(opts.watermark.size_mode, SizeMode::Percent);
        assert_eq!(opts.watermark.scale_pct, 20);
        assert_eq!(opts.watermark.scale_px, 200);
        assert_eq!(opts.watermark.opacity_pct, 100);
        assert!(!opts.watermark.white_to_transparent);
        assert!(opts.compression.compression_enabled);
        assert!(!opts.compression.resize_enabled);
        assert_eq!(opts.compression.max_side_px, 2048);
        assert!(!opts.watermark.watermark_enabled);
        assert!(!opts.filter.filter_favorites_enabled);
        assert!(!opts.clone.clone_enabled);
        assert!(!opts.relocate.move_enabled);
        assert_eq!(opts.output.subfolder, "watermarked");
        assert_eq!(opts.output.naming, Naming::Same);
        assert!(opts.output.recursive);
        assert_eq!(opts.compression.jpeg_quality, 92);
        assert_eq!(opts.compression.format, OutputFormat::Jpeg);
        assert_eq!(opts.output.exif_mode, ExifMode::Preserve);
        assert!(opts.output.overwrite);
    }

    #[test]
    fn effective_quality_uses_100_when_only_watermark_is_enabled() {
        let mut opts = Options::default();
        opts.compression.compression_enabled = false;
        opts.watermark.watermark_enabled = true;
        opts.compression.jpeg_quality = 70;
        assert_eq!(opts.effective_jpeg_quality(), 100);

        opts.compression.compression_enabled = true;
        assert_eq!(opts.effective_jpeg_quality(), 70);
    }

    #[test]
    fn resize_only_applies_inside_the_compression_stage_and_never_upscales() {
        let mut opts = Options::default();
        opts.compression.resize_enabled = true;
        opts.compression.max_side_px = 1000;
        assert_eq!(opts.resized_dimensions(4000, 3000), (1000, 750));
        assert_eq!(opts.resized_dimensions(800, 600), (800, 600));

        opts.compression.compression_enabled = false;
        assert_eq!(opts.resized_dimensions(4000, 3000), (4000, 3000));
    }

    #[test]
    fn has_work_requires_at_least_one_stage() {
        let mut opts = Options {
            compression: CompressionOptions {
                compression_enabled: false,
                ..CompressionOptions::default()
            },
            watermark: WatermarkOptions {
                watermark_enabled: false,
                ..WatermarkOptions::default()
            },
            filter: FilterOptions {
                filter_favorites_enabled: true,
            },
            ..Options::default()
        };
        assert!(!opts.has_work());
        assert!(!opts.has_export_work());
        opts.clone.clone_enabled = true;
        assert!(!opts.has_work());
        assert!(opts.has_export_work());
        opts.clone.clone_enabled = false;
        opts.relocate.move_enabled = true;
        assert!(!opts.has_work());
        assert!(opts.has_export_work());
        opts.relocate.move_enabled = false;
        opts.watermark.watermark_enabled = true;
        assert!(opts.has_work());
        opts.watermark.watermark_enabled = false;
        opts.compression.compression_enabled = true;
        assert!(opts.has_work());
    }

    #[test]
    fn watermark_size_follows_the_selected_mode() {
        let mut opts = Options::default();
        assert_eq!(opts.watermark_size(), WatermarkSize::Percent(20));

        opts.watermark.size_mode = SizeMode::Pixels;
        opts.watermark.scale_px = 150;
        assert_eq!(opts.watermark_size(), WatermarkSize::Pixels(150));
    }

    #[test]
    fn legacy_flat_json_deserializes_into_composed_options() {
        let json = r#"{
            "compression_enabled": false,
            "watermark_enabled": true,
            "jpeg_quality": 75,
            "subfolder": "exports",
            "position": "center",
            "scale_px": 120
        }"#;
        let opts: Options = serde_json::from_str(json).unwrap();
        assert!(!opts.compression.compression_enabled);
        assert!(opts.watermark.watermark_enabled);
        assert_eq!(opts.compression.jpeg_quality, 75);
        assert_eq!(opts.output.subfolder, "exports");
        assert_eq!(opts.watermark.position, Position::Center);
        assert_eq!(opts.watermark.scale_px, 120);
        assert_eq!(opts.compression.max_side_px, 2048);
        assert_eq!(opts.compression.format, OutputFormat::Jpeg);
        assert!(!opts.filter.filter_favorites_enabled);
        assert!(!opts.clone.clone_enabled);
        assert!(!opts.relocate.move_enabled);
    }

    #[test]
    fn options_serialize_with_flat_field_names() {
        let json = serde_json::to_value(Options::default()).unwrap();
        assert_eq!(json["jpeg_quality"], 92);
        assert_eq!(json["format"], "jpeg");
        assert_eq!(json["subfolder"], "watermarked");
        assert_eq!(json["position"], "bottom_right");
        assert_eq!(json["filter_favorites_enabled"], false);
        assert_eq!(json["clone_enabled"], false);
        assert_eq!(json["move_enabled"], false);
        assert!(json.get("compression").is_none());
        assert!(json.get("filter").is_none());
        assert!(json.get("clone").is_none());
        assert!(json.get("relocate").is_none());
        assert!(json.get("output").is_none());
    }

    #[test]
    fn validated_options_reject_unsafe_subfolders() {
        let mut opts = Options::default();
        opts.output.subfolder = "../escape".to_string();
        assert!(ValidatedOptions::new(opts).is_err());
    }
}
