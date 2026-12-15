use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path};

use serde::{Deserialize, Serialize};

use super::settings::favorites_path;

pub const FAVORITES_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Favorites {
    pub schema_version: u32,
    /// Marked photos per selected folder, keyed by the folder path and storing
    /// paths relative to it.
    pub folders: BTreeMap<String, BTreeSet<String>>,
}

impl Default for Favorites {
    fn default() -> Self {
        Self {
            schema_version: FAVORITES_SCHEMA_VERSION,
            folders: BTreeMap::new(),
        }
    }
}

fn folder_key(root: &Path) -> String {
    root.canonicalize()
        .unwrap_or_else(|_| root.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

fn normalize_relative(relative: &Path) -> Option<String> {
    let mut parts = Vec::new();
    for component in relative.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
            _ => return None,
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

fn relative_key(root: &Path, path: &Path) -> Option<String> {
    if let Ok(relative) = path.strip_prefix(root) {
        return normalize_relative(relative);
    }
    let canonical_root = root.canonicalize().ok()?;
    let canonical_path = path.canonicalize().ok()?;
    normalize_relative(canonical_path.strip_prefix(&canonical_root).ok()?)
}

impl Favorites {
    pub fn load() -> Self {
        favorites_path().map_or_else(Self::default, |path| Self::load_from(&path))
    }

    pub fn load_from(path: &Path) -> Self {
        let mut favorites = fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<Self>(&text).ok())
            .unwrap_or_default();
        if favorites.schema_version < FAVORITES_SCHEMA_VERSION {
            favorites.schema_version = FAVORITES_SCHEMA_VERSION;
        }
        favorites
    }

    pub fn save(&self) {
        if let Some(path) = favorites_path() {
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

    pub fn is_favorite(&self, root: &Path, path: &Path) -> bool {
        let Some(relative) = relative_key(root, path) else {
            return false;
        };
        self.folders
            .get(&folder_key(root))
            .is_some_and(|files| files.contains(&relative))
    }

    /// Toggles the favorite state of `path` inside `root` and returns whether
    /// it is marked after the change.
    pub fn toggle(&mut self, root: &Path, path: &Path) -> bool {
        let Some(relative) = relative_key(root, path) else {
            return false;
        };
        let key = folder_key(root);
        let files = self.folders.entry(key.clone()).or_default();
        let marked = if files.remove(&relative) {
            false
        } else {
            files.insert(relative);
            true
        };
        if self.folders.get(&key).is_some_and(BTreeSet::is_empty) {
            self.folders.remove(&key);
        }
        marked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_persists_and_restores_favorites_with_relative_paths() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("favorites.json");
        let root = dir.path().join("photos");
        let photo = root.join("nested/photo.jpg");

        let mut favorites = Favorites::default();
        assert!(favorites.toggle(&root, &photo));
        assert!(favorites.is_favorite(&root, &photo));
        favorites.save_to(&path);

        let restored = Favorites::load_from(&path);
        assert!(restored.is_favorite(&root, &photo));
        let key = folder_key(&root);
        assert!(
            restored
                .folders
                .get(&key)
                .unwrap()
                .contains("nested/photo.jpg")
        );
    }

    #[test]
    fn toggle_removes_favorites_and_empty_folders() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("photos");
        let photo = root.join("photo.jpg");

        let mut favorites = Favorites::default();
        assert!(favorites.toggle(&root, &photo));
        assert!(!favorites.toggle(&root, &photo));
        assert!(!favorites.is_favorite(&root, &photo));
        assert!(favorites.folders.is_empty());
    }

    #[test]
    fn favorites_are_isolated_per_folder() {
        let dir = tempfile::tempdir().unwrap();
        let first_root = dir.path().join("first");
        let second_root = dir.path().join("second");
        let first_photo = first_root.join("photo.jpg");
        let second_photo = second_root.join("photo.jpg");

        let mut favorites = Favorites::default();
        assert!(favorites.toggle(&first_root, &first_photo));
        assert!(favorites.is_favorite(&first_root, &first_photo));
        assert!(!favorites.is_favorite(&second_root, &second_photo));
    }

    #[test]
    fn corrupt_or_missing_favorites_fall_back_to_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("favorites.json");

        assert_eq!(Favorites::load_from(&path), Favorites::default());

        fs::write(&path, "{ not valid json").unwrap();
        assert_eq!(Favorites::load_from(&path), Favorites::default());
    }

    #[test]
    fn missing_fields_migrate_schema_version() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("favorites.json");
        fs::write(&path, r#"{"folders":{"/photos":["a.jpg"]}}"#).unwrap();

        let favorites = Favorites::load_from(&path);
        assert_eq!(favorites.schema_version, FAVORITES_SCHEMA_VERSION);
        assert_eq!(
            favorites.folders.get("/photos").unwrap().len(),
            1
        );
    }
}
