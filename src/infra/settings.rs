use std::fs;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::domain::brand::CONFIG_DIR_NAME;
use crate::domain::options::Options;
use crate::domain::process::ProcessKind;

pub const SETTINGS_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub schema_version: u32,
    pub options: Options,
    pub last_source_folder: Option<PathBuf>,
    pub last_watermark: Option<String>,
    pub window_size: Option<[f32; 2]>,
    pub options_panel_width: Option<f32>,
    pub collapsed_processes: Vec<ProcessKind>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            options: Options::default(),
            last_source_folder: None,
            last_watermark: None,
            window_size: None,
            options_panel_width: None,
            collapsed_processes: Vec::new(),
        }
    }
}

fn project_dirs() -> Option<ProjectDirs> {
    ProjectDirs::from("", "", CONFIG_DIR_NAME)
}

pub fn config_dir() -> Option<PathBuf> {
    project_dirs().map(|dirs| dirs.config_dir().to_path_buf())
}

pub fn settings_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("settings.json"))
}

pub fn watermark_library_dir() -> Option<PathBuf> {
    project_dirs().map(|dirs| dirs.data_dir().join("watermarks"))
}

pub fn favorites_path() -> Option<PathBuf> {
    project_dirs().map(|dirs| dirs.data_dir().join("favorites.json"))
}

impl Settings {
    pub fn load() -> Self {
        settings_path().map_or_else(Self::default, |path| Self::load_from(&path))
    }

    pub fn load_from(path: &Path) -> Self {
        let mut settings = fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<Self>(&text).ok())
            .unwrap_or_default();
        settings.migrate();
        settings
    }

    /// Brings older settings files up to the current schema version. Future
    /// breaking renames can be handled before bumping `SETTINGS_SCHEMA_VERSION`.
    fn migrate(&mut self) {
        if self.schema_version < SETTINGS_SCHEMA_VERSION {
            self.schema_version = SETTINGS_SCHEMA_VERSION;
        }
    }

    pub fn save(&self) {
        if let Some(path) = settings_path() {
            self.save_to(&path);
        }
    }

    pub fn save_to(&self, path: &Path) {
        let Some(parent) = path.parent() else {
            return;
        };
        if fs::create_dir_all(parent).is_err() {
            return;
        }
        let Ok(json) = serde_json::to_string_pretty(self) else {
            return;
        };
        let temp = path.with_extension("json.tmp");
        if crate::infra::fs::write_atomic(&temp, json.as_bytes()).is_ok() {
            let _ = fs::rename(&temp, path);
        }
    }
}

/// Abstraction over settings persistence so UI and application code can be
/// tested without touching the user's real configuration directory.
pub trait SettingsStore {
    fn load(&self) -> Settings;
    fn save(&self, settings: &Settings);
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FileSettingsStore;

impl SettingsStore for FileSettingsStore {
    fn load(&self) -> Settings {
        Settings::load()
    }

    fn save(&self, settings: &Settings) {
        settings.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::options::SizeMode;

    #[test]
    fn settings_round_trip_through_json() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");

        let mut settings = Settings::default();
        settings.options.watermark.size_mode = SizeMode::Pixels;
        settings.options.watermark.scale_px = 333;
        settings.options.filter.filter_favorites_enabled = true;
        settings.options.export_type = crate::domain::options::ExportType::CloneSubdirectory;
        settings.options.clone_output.subfolder = "cloned-exports".to_string();
        settings.options.move_output.subfolder = "moved-exports".to_string();
        settings.options.output.subfolder = "exports".to_string();
        settings.last_source_folder = Some(PathBuf::from("/photos"));
        settings.last_watermark = Some("logo.png".to_string());
        settings.window_size = Some([1200.0, 800.0]);
        settings.options_panel_width = Some(640.0);
        settings.collapsed_processes = vec![ProcessKind::Compression];

        settings.save_to(&path);
        assert_eq!(Settings::load_from(&path), settings);
    }

    #[test]
    fn corrupt_or_missing_settings_fall_back_to_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");

        assert_eq!(Settings::load_from(&path), Settings::default());

        fs::write(&path, "{ not valid json").unwrap();
        assert_eq!(Settings::load_from(&path), Settings::default());
    }

    #[test]
    fn missing_fields_use_defaults_and_migrate_schema_version() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, r#"{"options":{"jpeg_quality":75}}"#).unwrap();

        let settings = Settings::load_from(&path);
        assert_eq!(settings.options.compression.jpeg_quality, 75);
        assert_eq!(settings.options.watermark.scale_pct, 20);
        assert_eq!(settings.window_size, None);
        assert_eq!(settings.options_panel_width, None);
        assert!(settings.collapsed_processes.is_empty());
        assert_eq!(settings.schema_version, SETTINGS_SCHEMA_VERSION);
    }
}
