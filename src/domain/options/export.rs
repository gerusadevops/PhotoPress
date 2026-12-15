use serde::{Deserialize, Serialize};

use super::Naming;

/// The single export action occupying the Export Type slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportType {
    ProcessedImages,
    CloneSubdirectory,
    MoveSubdirectory,
}

impl ExportType {
    pub const ALL: [Self; 3] = [
        Self::ProcessedImages,
        Self::CloneSubdirectory,
        Self::MoveSubdirectory,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::ProcessedImages => "Export processed images",
            Self::CloneSubdirectory => "Clone in subdirectory",
            Self::MoveSubdirectory => "Move to subdirectory",
        }
    }

    pub fn is_relocation(self) -> bool {
        matches!(self, Self::CloneSubdirectory | Self::MoveSubdirectory)
    }
}

/// Output settings for Clone in subdirectory. Metadata is always preserved
/// because files are copied byte for byte.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CloneOutputOptions {
    pub subfolder: String,
    pub naming: Naming,
    pub recursive: bool,
    pub overwrite: bool,
}

impl Default for CloneOutputOptions {
    fn default() -> Self {
        Self {
            subfolder: "cloned".to_string(),
            naming: Naming::Same,
            recursive: true,
            overwrite: true,
        }
    }
}

/// Output settings for Move to subdirectory. Metadata is always preserved
/// because files are moved byte for byte.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MoveOutputOptions {
    pub subfolder: String,
    pub naming: Naming,
    pub recursive: bool,
    pub overwrite: bool,
}

impl Default for MoveOutputOptions {
    fn default() -> Self {
        Self {
            subfolder: "moved".to_string(),
            naming: Naming::Same,
            recursive: true,
            overwrite: true,
        }
    }
}
