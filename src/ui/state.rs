use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Receiver;
use std::time::Instant;

use eframe::egui::{TextureHandle, Vec2};

use crate::app::batch::BatchEvent;
use crate::domain::options::{ExifMode, Options};
use crate::domain::timeline::PhotoTime;

pub const THUMB_EDGE: u32 = 64;

pub struct Preview {
    pub path: PathBuf,
    pub original_width: u32,
    pub original_height: u32,
    pub original_bytes: Option<u64>,
    pub captured_at: Option<PhotoTime>,
    pub base_exif_mode: ExifMode,
    pub options: Options,
    pub watermark_path: Option<PathBuf>,
    pub estimated_bytes: Option<u64>,
    pub texture: TextureHandle,
    /// Zoom relative to the fit-to-viewport scale (1.0 = fit).
    pub zoom: f32,
    /// Pan offset in points from the centered position.
    pub pan: Vec2,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PreviewRequestKey {
    pub path: PathBuf,
    pub exif_mode: ExifMode,
    pub options: Options,
    pub watermark_path: Option<PathBuf>,
}

pub struct PreviewList {
    pub scan_key: PreviewScanKey,
    pub jobs: Vec<PathBuf>,
    pub index: usize,
    pub error: Option<String>,
    pub load_failed: bool,
    pub failed: Vec<bool>,
    pub favorite_flags: Arc<Vec<bool>>,
    /// Capture times aligned with `jobs`; `None` while the background scan reads them.
    pub times: Option<Arc<Vec<Option<PhotoTime>>>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineMarker {
    pub display_pos: usize,
    pub original_index: usize,
    pub burst_range: Range<usize>,
    pub start_time: Option<PhotoTime>,
    pub end_time: Option<PhotoTime>,
    pub day_start: bool,
    pub folder_start: bool,
    pub folder: Option<String>,
    pub count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimelineCacheKey {
    pub generation: u64,
    pub timeline_revision: u64,
    pub favorites_only: bool,
    pub filter_favorites: bool,
    pub current_key: usize,
}

#[derive(Clone)]
pub struct TimelineSnapshot {
    pub markers: Arc<Vec<TimelineMarker>>,
    pub eligible_originals: Arc<Vec<usize>>,
}

pub struct TimelineCache {
    pub key: TimelineCacheKey,
    pub snapshot: TimelineSnapshot,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewScanKey {
    pub source: PathBuf,
    pub recursive: bool,
    pub subfolder: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StackColumnState {
    pub display_pos: usize,
    /// Horizontal left offset relative to the stack's anchoring viewport edge.
    pub x_rel: f32,
    pub width: f32,
    pub alpha: f32,
    pub show_day: bool,
    pub show_folder: bool,
}

#[derive(Default)]
pub struct SideStackAnimation {
    pub initialized: bool,
    pub animating: bool,
    pub started_at: f64,
    pub from: Vec<StackColumnState>,
    pub target: Vec<StackColumnState>,
}

#[derive(Default)]
pub struct TimelineStackAnimations {
    pub left: SideStackAnimation,
    pub right: SideStackAnimation,
}

pub struct WatermarkEntry {
    pub path: PathBuf,
    pub name: String,
    pub texture: Option<TextureHandle>,
}

pub struct Running {
    pub receiver: Receiver<BatchEvent>,
    pub cancel: Arc<AtomicBool>,
    pub output_dir: PathBuf,
    pub done: usize,
    pub total: usize,
    pub current: String,
}

pub struct Notice {
    pub text: String,
    pub is_error: bool,
}

impl Notice {
    pub fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: true,
        }
    }

    pub fn success(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: false,
        }
    }
}

pub enum ThumbState {
    Pending,
    Loading,
    Ready(TextureHandle),
    Failed,
}

pub struct Thumbnails {
    pub generation: u64,
    pub list_key: Option<PreviewScanKey>,
    pub states: Vec<ThumbState>,
    pub last_centered: Option<usize>,
    /// Whether the strip was last rendered showing only favorites.
    pub last_favorites_only: Option<bool>,
    /// Horizontal scroll offset observed on the previous frame.
    pub last_scroll_offset: Option<f32>,
    /// When the thumbnail strip last moved.
    pub last_scroll_at: Option<Instant>,
    /// Load visible thumbnails without waiting for the idle delay (first open).
    pub immediate_load: bool,
    /// Incremented whenever a new timeline (capture times) becomes available.
    pub timeline_revision: u64,
    pub timeline_cache: Option<TimelineCache>,
    pub stack_animations: TimelineStackAnimations,
}

impl Thumbnails {
    pub fn new() -> Self {
        Self {
            generation: 0,
            list_key: None,
            states: Vec::new(),
            last_centered: None,
            last_favorites_only: None,
            last_scroll_offset: None,
            last_scroll_at: None,
            immediate_load: false,
            timeline_revision: 0,
            timeline_cache: None,
            stack_animations: TimelineStackAnimations::default(),
        }
    }
}

pub fn step_index(index: usize, len: usize, delta: isize) -> usize {
    if len == 0 {
        return 0;
    }
    (index as isize + delta).rem_euclid(len as isize) as usize
}

#[cfg(test)]
mod tests {
    use super::step_index;

    #[test]
    fn step_index_wraps_in_both_directions() {
        assert_eq!(step_index(0, 3, 1), 1);
        assert_eq!(step_index(2, 3, 1), 0);
        assert_eq!(step_index(0, 3, -1), 2);
        assert_eq!(step_index(1, 3, -1), 0);
        assert_eq!(step_index(5, 0, 1), 0);
    }
}
