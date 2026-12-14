use std::path::{Component, Path};

use serde::{Deserialize, Serialize};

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

/// Where and how processed photos are written.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputOptions {
    pub subfolder: String,
    pub naming: Naming,
    pub recursive: bool,
    pub exif_mode: ExifMode,
    pub overwrite: bool,
}

impl Default for OutputOptions {
    fn default() -> Self {
        Self {
            subfolder: "watermarked".to_string(),
            naming: Naming::Same,
            recursive: true,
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
}
