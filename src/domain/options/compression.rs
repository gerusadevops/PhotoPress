use serde::{Deserialize, Serialize};

/// Stage 1: re-encode JPEGs, optionally limiting their longest side.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CompressionOptions {
    pub compression_enabled: bool,
    pub resize_enabled: bool,
    pub max_side_px: u32,
    pub jpeg_quality: u8,
}

impl Default for CompressionOptions {
    fn default() -> Self {
        Self {
            compression_enabled: true,
            resize_enabled: false,
            max_side_px: 2048,
            jpeg_quality: 92,
        }
    }
}
