use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, channel};

use anyhow::Result;
use image::RgbaImage;

use crate::app::batch::{self, BatchEvent};
use crate::app::scan;
use crate::domain::options::{Options, ValidatedOptions};
use crate::domain::plan::Job;
use crate::infra::favorites::Favorites;
use crate::infra::library;
use crate::infra::platform;
use crate::infra::settings::Settings;

pub struct BatchHandle {
    pub receiver: Receiver<BatchEvent>,
    pub cancel: Arc<AtomicBool>,
    pub total: usize,
    pub output_dir: PathBuf,
}

/// Application boundary for the UI: validates requests, orchestrates scanning
/// and background batches, and exposes the platform/storage operations.
pub struct AppController;

impl AppController {
    pub fn start_batch(
        source: &Path,
        options: &Options,
        watermark: Option<Arc<RgbaImage>>,
        favorites: &Favorites,
    ) -> Result<BatchHandle, String> {
        let validated = ValidatedOptions::from_ref(options)?;
        if !validated.has_export_work() {
            return Err(
                "Enable at least one stage: Compression, Watermark, Clone in subdirectory or Move to subdirectory."
                    .to_string(),
            );
        }
        if validated.watermark.watermark_enabled && watermark.is_none() {
            return Err("Choose a watermark image first.".to_string());
        }
        let filter = validated
            .filter
            .filter_favorites_enabled
            .then_some(favorites);
        let jobs = if validated.relocate.move_enabled {
            scan::collect_move_jobs(source, &validated, filter)
        } else if validated.clone.clone_enabled {
            scan::collect_clone_jobs(source, &validated, filter)
        } else {
            scan::collect_jobs(source, &validated, filter)
        }
        .map_err(|error| format!("Cannot read the folder: {error}"))?;
        if jobs.is_empty() {
            return Err(if validated.filter.filter_favorites_enabled {
                "No favorite JPG files found in the selected folder.".to_string()
            } else {
                "No JPG files found in the selected folder.".to_string()
            });
        }

        let total = jobs.len();
        let output_dir = source.join(validated.output.subfolder.trim());
        let (sender, receiver) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        batch::spawn(jobs, watermark, validated, Arc::clone(&cancel), sender);
        Ok(BatchHandle {
            receiver,
            cancel,
            total,
            output_dir,
        })
    }

    pub fn folder_stats(
        source: &Path,
        options: &Options,
        favorites: &Favorites,
    ) -> Result<scan::FolderStats, String> {
        scan::folder_stats(source, options, favorites)
    }

    pub fn collect_jobs(source: &Path, options: &Options) -> Result<Vec<Job>, String> {
        scan::collect_jobs(source, options, None)
            .map_err(|error| format!("Cannot read the folder: {error}"))
    }

    pub fn load_settings() -> Settings {
        Settings::load()
    }

    pub fn save_settings(settings: &Settings) {
        settings.save();
    }

    pub fn list_watermarks() -> Vec<PathBuf> {
        library::list()
    }

    pub fn library_directory() -> Option<PathBuf> {
        library::directory()
    }

    pub fn import_watermark(source: &Path) -> Result<PathBuf> {
        library::import(source)
    }

    pub fn remove_watermark(path: &Path) -> Result<()> {
        library::remove(path)
    }

    pub fn is_in_library(path: &Path) -> bool {
        library::is_in_library(path)
    }

    pub fn is_context_menu_installed() -> bool {
        platform::is_installed()
    }

    pub fn install_context_menu() -> Result<()> {
        platform::install()
    }

    pub fn uninstall_context_menu() -> Result<()> {
        platform::uninstall()
    }

    pub fn open_folder(path: &Path) {
        platform::open_folder(path);
    }
}
