use std::fs;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use super::options::Options;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub options: Options,
    pub last_source_folder: Option<PathBuf>,
    pub last_watermark: Option<String>,
    pub window_size: Option<[f32; 2]>,
}

fn project_dirs() -> Option<ProjectDirs> {
    ProjectDirs::from("", "", "PhotoPress")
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

impl Settings {
    pub fn load() -> Self {
        settings_path().map_or_else(Self::default, |path| Self::load_from(&path))
    }

    pub fn load_from(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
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
        if fs::write(&temp, json).is_ok() {
            let _ = fs::rename(&temp, path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::options::SizeMode;

    #[test]
    fn settings_round_trip_through_json() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");

        let mut settings = Settings::default();
        settings.options.size_mode = SizeMode::Pixels;
        settings.options.scale_px = 333;
        settings.options.subfolder = "exports".to_string();
        settings.last_source_folder = Some(PathBuf::from("/photos"));
        settings.last_watermark = Some("logo.png".to_string());
        settings.window_size = Some([1200.0, 800.0]);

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
    fn missing_fields_use_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, r#"{"options":{"jpeg_quality":75}}"#).unwrap();

        let settings = Settings::load_from(&path);
        assert_eq!(settings.options.jpeg_quality, 75);
        assert_eq!(settings.options.scale_pct, 20);
        assert_eq!(settings.window_size, None);
    }
}
