use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::settings::watermark_library_dir;

fn supported(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(OsStr::to_str) else {
        return false;
    };
    if name.starts_with('.') {
        return false;
    }
    path.extension().and_then(OsStr::to_str).is_some_and(|ext| {
        matches!(
            ext.to_ascii_lowercase().as_str(),
            "png" | "jpg" | "jpeg" | "webp" | "bmp"
        )
    })
}

pub fn directory() -> Option<PathBuf> {
    watermark_library_dir()
}

pub fn list() -> Vec<PathBuf> {
    watermark_library_dir().map_or_else(Vec::new, |dir| list_in(&dir))
}

pub fn list_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && supported(path))
        .collect();
    files.sort();
    files
}

/// Copies a watermark image into the library, using a unique name on collisions.
pub fn import(source: &Path) -> Result<PathBuf> {
    let dir = watermark_library_dir().context("no application data directory available")?;
    import_into(&dir, source)
}

pub fn import_into(dir: &Path, source: &Path) -> Result<PathBuf> {
    fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let file_name = source
        .file_name()
        .context("the watermark has no file name")?;
    let destination = unique_destination(dir, file_name);
    fs::copy(source, &destination)
        .with_context(|| format!("copying {} to {}", source.display(), destination.display()))?;
    Ok(destination)
}

fn unique_destination(dir: &Path, file_name: &OsStr) -> PathBuf {
    let candidate = dir.join(file_name);
    if !candidate.exists() {
        return candidate;
    }
    let path = Path::new(file_name);
    let stem = path
        .file_stem()
        .unwrap_or(file_name)
        .to_string_lossy()
        .into_owned();
    let extension = path
        .extension()
        .and_then(OsStr::to_str)
        .map(|ext| format!(".{ext}"))
        .unwrap_or_default();
    for counter in 2u32.. {
        let candidate = dir.join(format!("{stem}-{counter}{extension}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    unreachable!()
}

/// Deletes a file only if it lives directly inside the watermark library.
pub fn remove(path: &Path) -> Result<()> {
    let dir = watermark_library_dir().context("no application data directory available")?;
    remove_in(&dir, path)
}

pub fn remove_in(dir: &Path, path: &Path) -> Result<()> {
    let file_name = path.file_name().context("the watermark has no file name")?;
    let target = dir.join(file_name);
    if target != path || !target.is_file() {
        anyhow::bail!("refusing to delete a file outside the watermark library");
    }
    fs::remove_file(&target).with_context(|| format!("deleting {}", target.display()))?;
    Ok(())
}

pub fn is_in_library(path: &Path) -> bool {
    watermark_library_dir().is_some_and(|dir| path.parent() == Some(dir.as_path()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_avoids_overwriting_existing_names() {
        let dir = tempfile::tempdir().unwrap();
        let library_dir = dir.path().join("watermarks");
        let source = dir.path().join("logo.png");
        fs::write(&source, b"first").unwrap();

        let first = import_into(&library_dir, &source).unwrap();
        assert_eq!(first.file_name().unwrap(), "logo.png");

        fs::write(&source, b"second").unwrap();
        let second = import_into(&library_dir, &source).unwrap();
        assert_eq!(second.file_name().unwrap(), "logo-2.png");
        assert_eq!(fs::read(&first).unwrap(), b"first");
        assert_eq!(fs::read(&second).unwrap(), b"second");

        let third = import_into(&library_dir, &source).unwrap();
        assert_eq!(third.file_name().unwrap(), "logo-3.png");
    }

    #[test]
    fn list_only_returns_supported_images() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("logo.png"), b"x").unwrap();
        fs::write(dir.path().join("notes.txt"), b"x").unwrap();
        fs::write(dir.path().join("._logo.png"), b"x").unwrap();

        let entries = list_in(dir.path());
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].file_name().unwrap(), "logo.png");
    }

    #[test]
    fn remove_refuses_paths_outside_the_library() {
        let dir = tempfile::tempdir().unwrap();
        let library_dir = dir.path().join("watermarks");
        fs::create_dir_all(&library_dir).unwrap();
        let inside = library_dir.join("logo.png");
        fs::write(&inside, b"x").unwrap();
        let outside = dir.path().join("outside.png");
        fs::write(&outside, b"x").unwrap();

        assert!(remove_in(&library_dir, &outside).is_err());
        assert!(outside.exists());
        assert!(remove_in(&library_dir, &inside).is_ok());
        assert!(!inside.exists());
    }
}
