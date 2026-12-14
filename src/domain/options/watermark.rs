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

/// Stage 2: draw the watermark on the (possibly compressed) photo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WatermarkOptions {
    pub watermark_enabled: bool,
    pub position: Position,
    pub size_mode: SizeMode,
    pub scale_pct: u32,
    pub scale_px: u32,
    pub opacity_pct: u32,
    pub white_to_transparent: bool,
}

impl WatermarkOptions {
    pub fn size(&self) -> WatermarkSize {
        match self.size_mode {
            SizeMode::Percent => WatermarkSize::Percent(self.scale_pct),
            SizeMode::Pixels => WatermarkSize::Pixels(self.scale_px),
        }
    }
}

impl Default for WatermarkOptions {
    fn default() -> Self {
        Self {
            watermark_enabled: false,
            position: Position::BottomRight,
            size_mode: SizeMode::Percent,
            scale_pct: 20,
            scale_px: 200,
            opacity_pct: 100,
            white_to_transparent: false,
        }
    }
}
