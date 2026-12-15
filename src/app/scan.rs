use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::Path;

use crate::domain::options::{ExportType, Naming, Options, OutputFormat, validate_subfolder};
use crate::domain::plan::Job;
use crate::infra::favorites::{Favorites, FolderFavorites};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FolderStats {
    pub files: usize,
    pub total_bytes: u64,
}

pub fn is_jpeg(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(OsStr::to_str) else {
        return false;
    };
    // macOS creates AppleDouble resource forks (`._DSC0001.JPG`) on exFAT/FAT
    // volumes such as camera SD cards; they are not images. Skip all dotfiles.
    if name.starts_with('.') {
        return false;
    }
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg"))
}

pub fn output_file_name(file_name: &OsStr, naming: Naming, format: OutputFormat) -> OsString {
    let path = Path::new(file_name);
    let stem = path.file_stem().unwrap_or(file_name);
    let extension = match format {
        // Keep `.jpeg`/`.JPG` as found in the source for JPEG exports.
        OutputFormat::Jpeg => path
            .extension()
            .unwrap_or(OsStr::new(OutputFormat::Jpeg.extension()))
            .to_os_string(),
        format => OsString::from(format.extension()),
    };
    match naming {
        Naming::Same => {
            let mut name = stem.to_os_string();
            name.push(".");
            name.push(&extension);
            name
        }
        Naming::Suffix => {
            let mut name = stem.to_os_string();
            name.push("_wm.");
            name.push(&extension);
            name
        }
        Naming::Prefix => {
            let mut name = OsString::from("wm_");
            name.push(stem);
            name.push(".");
            name.push(&extension);
            name
        }
    }
}

/// Returns every JPG under `source` mapped to its destination inside the output
/// subfolder. The output subfolder itself is never scanned, so repeated runs
/// don't re-watermark their own output. When `favorites` is provided, only
/// photos marked as favorites are collected.
pub fn collect_jobs(
    source: &Path,
    options: &Options,
    favorites: Option<&Favorites>,
) -> io::Result<Vec<Job>> {
    let out_root = source.join(options.active_subfolder().trim());
    let skip_roots: Vec<_> = [
        &options.output.subfolder,
        &options.clone_output.subfolder,
        &options.move_output.subfolder,
    ]
    .into_iter()
    .filter(|subfolder| validate_subfolder(subfolder).is_ok())
    .map(|subfolder| source.join(subfolder.trim()))
    .collect();
    let favorites = favorites.map(|favorites| favorites.for_folder(source));
    let (naming, format) = match options.export_type {
        ExportType::ProcessedImages => (options.output.naming, options.compression.format),
        ExportType::CloneSubdirectory => (options.clone_output.naming, OutputFormat::Jpeg),
        ExportType::MoveSubdirectory => (options.move_output.naming, OutputFormat::Jpeg),
    };
    let mut jobs = Vec::new();
    walk(
        source,
        source,
        &out_root,
        &skip_roots,
        options.active_recursive(),
        favorites.as_ref(),
        naming,
        format,
        &mut jobs,
    )?;
    jobs.sort_by(|a, b| a.input.cmp(&b.input));
    Ok(jobs)
}

/// Validates the output subfolder and scans `source`, returning a summary for
/// the UI. Errors are already user-facing strings.
pub fn folder_stats(
    source: &Path,
    options: &Options,
    favorites: &Favorites,
) -> Result<FolderStats, String> {
    validate_subfolder(options.active_subfolder())?;
    let filter = options.filter.filter_favorites_enabled.then_some(favorites);
    let jobs = collect_jobs(source, options, filter)
        .map_err(|error| format!("Cannot read the folder: {error}"))?;
    Ok(FolderStats {
        files: jobs.len(),
        total_bytes: total_bytes(&jobs),
    })
}

/// Sum of the file sizes of the jobs' inputs, in bytes.
pub fn total_bytes(jobs: &[Job]) -> u64 {
    jobs.iter()
        .filter_map(|job| fs::metadata(&job.input).ok())
        .map(|meta| meta.len())
        .sum()
}

fn walk(
    root: &Path,
    dir: &Path,
    out_root: &Path,
    skip_roots: &[std::path::PathBuf],
    recursive: bool,
    favorites: Option<&FolderFavorites<'_>>,
    naming: Naming,
    format: OutputFormat,
    jobs: &mut Vec<Job>,
) -> io::Result<()> {
    let mut entries: Vec<fs::DirEntry> = fs::read_dir(dir)?.filter_map(Result::ok).collect();
    entries.sort_by_key(fs::DirEntry::file_name);

    for entry in entries {
        let path = entry.path();
        let file_type = entry.file_type()?;

        if file_type.is_dir() {
            if skip_roots.iter().any(|skip_root| path == *skip_root) {
                continue;
            }
            if recursive {
                walk(
                    root, &path, out_root, skip_roots, recursive, favorites, naming, format, jobs,
                )?;
            }
        } else if file_type.is_file() && is_jpeg(&path) {
            if favorites.is_some_and(|favorites| !favorites.contains(&path)) {
                continue;
            }
            let relative = match path.strip_prefix(root) {
                Ok(relative) => relative,
                Err(_) => continue,
            };
            let file_name = relative.file_name().unwrap_or(OsStr::new(""));
            let relative_dir = relative.parent().unwrap_or(Path::new(""));
            let output_name = output_file_name(file_name, naming, format);
            let output = out_root.join(relative_dir).join(output_name);
            jobs.push(Job {
                input: path,
                output,
            });
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write(path: &Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, b"not a real jpeg").unwrap();
    }

    fn tree() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(&root.join("a.jpg"));
        write(&root.join("b.JPEG"));
        write(&root.join("c.png"));
        write(&root.join("notes.txt"));
        write(&root.join("._a.jpg"));
        write(&root.join(".hidden.jpg"));
        write(&root.join("nested/d.jpg"));
        write(&root.join("nested/deeper/e.Jpg"));
        write(&root.join("watermarked/old.jpg"));
        dir
    }

    #[test]
    fn matches_extensions_case_insensitively() {
        assert!(is_jpeg(Path::new("photo.jpg")));
        assert!(is_jpeg(Path::new("photo.JPEG")));
        assert!(is_jpeg(Path::new("photo.Jpg")));
        assert!(!is_jpeg(Path::new("photo.png")));
        assert!(!is_jpeg(Path::new("photo")));
    }

    #[test]
    fn collects_recursively_and_skips_output_folder() {
        let dir = tree();
        let options = Options::default();
        let jobs = collect_jobs(dir.path(), &options, None).unwrap();

        let inputs: Vec<String> = jobs
            .iter()
            .map(|job| {
                job.input
                    .strip_prefix(dir.path())
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        assert_eq!(
            inputs,
            vec!["a.jpg", "b.JPEG", "nested/d.jpg", "nested/deeper/e.Jpg"]
        );
        assert!(
            !jobs
                .iter()
                .any(|job| job.input.starts_with(dir.path().join("watermarked")))
        );
    }

    #[test]
    fn maps_outputs_preserving_structure_and_naming() {
        let dir = tree();
        let mut options = Options::default();
        options.output.naming = Naming::Suffix;
        let jobs = collect_jobs(dir.path(), &options, None).unwrap();

        let outputs: Vec<String> = jobs
            .iter()
            .map(|job| {
                job.output
                    .strip_prefix(dir.path())
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        assert_eq!(
            outputs,
            vec![
                "watermarked/a_wm.jpg",
                "watermarked/b_wm.JPEG",
                "watermarked/nested/d_wm.jpg",
                "watermarked/nested/deeper/e_wm.Jpg",
            ]
        );
    }

    #[test]
    fn non_recursive_only_scans_top_level() {
        let dir = tree();
        let mut options = Options::default();
        options.output.recursive = false;
        let jobs = collect_jobs(dir.path(), &options, None).unwrap();
        assert_eq!(jobs.len(), 2);
    }

    #[test]
    fn ignores_hidden_and_appledouble_files() {
        assert!(!is_jpeg(Path::new("._DSC02259.JPG")));
        assert!(!is_jpeg(Path::new(".hidden.jpg")));
        assert!(is_jpeg(Path::new("DSC02259.JPG")));
    }

    #[test]
    fn total_bytes_sums_the_input_files() {
        let dir = tree();
        let jobs = collect_jobs(dir.path(), &Options::default(), None).unwrap();
        // write() stores 15 bytes per file and the tree has 4 real JPGs.
        assert_eq!(total_bytes(&jobs), 4 * 15);
    }

    #[test]
    fn output_names_follow_the_selected_strategy() {
        assert_eq!(
            output_file_name(OsStr::new("photo.jpg"), Naming::Same, OutputFormat::Jpeg),
            OsString::from("photo.jpg")
        );
        assert_eq!(
            output_file_name(OsStr::new("photo.jpeg"), Naming::Suffix, OutputFormat::Jpeg),
            OsString::from("photo_wm.jpeg")
        );
        assert_eq!(
            output_file_name(OsStr::new("photo.jpg"), Naming::Prefix, OutputFormat::Jpeg),
            OsString::from("wm_photo.jpg")
        );
    }

    #[test]
    fn output_names_use_the_exported_format_extension() {
        assert_eq!(
            output_file_name(OsStr::new("photo.JPG"), Naming::Same, OutputFormat::Png),
            OsString::from("photo.png")
        );
        assert_eq!(
            output_file_name(OsStr::new("photo.jpeg"), Naming::Suffix, OutputFormat::Heif),
            OsString::from("photo_wm.heic")
        );
        assert_eq!(
            output_file_name(OsStr::new("photo.jpg"), Naming::Prefix, OutputFormat::Png),
            OsString::from("wm_photo.png")
        );
    }

    #[test]
    fn filter_favorites_limits_jobs_and_stats() {
        let dir = tree();
        let root = dir.path();
        let mut favorites = Favorites::default();
        favorites.toggle(root, &root.join("a.jpg"));
        favorites.toggle(root, &root.join("nested/d.jpg"));

        let mut options = Options::default();
        options.filter.filter_favorites_enabled = true;

        let stats = folder_stats(root, &options, &favorites).unwrap();
        assert_eq!(stats.files, 2);
        assert_eq!(stats.total_bytes, 2 * 15);

        let jobs = collect_jobs(root, &options, Some(&favorites)).unwrap();
        let inputs: Vec<String> = jobs
            .iter()
            .map(|job| {
                job.input
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        assert_eq!(inputs, vec!["a.jpg", "nested/d.jpg"]);
    }

    #[test]
    fn disabled_filter_keeps_all_jobs() {
        let dir = tree();
        let root = dir.path();
        let mut favorites = Favorites::default();
        favorites.toggle(root, &root.join("a.jpg"));

        let options = Options::default();
        let stats = folder_stats(root, &options, &favorites).unwrap();
        assert_eq!(stats.files, 4);
    }

    #[test]
    fn relocation_exports_use_their_own_options_and_keep_the_original_extension() {
        let dir = tree();
        let root = dir.path();
        let mut options = Options::default();
        options.export_type = ExportType::CloneSubdirectory;
        options.clone_output.subfolder = "cloned".to_string();
        options.clone_output.naming = Naming::Prefix;
        options.output.naming = Naming::Suffix;
        options.compression.format = OutputFormat::Png;

        let jobs = collect_jobs(root, &options, None).unwrap();
        let outputs: Vec<String> = jobs
            .iter()
            .map(|job| {
                job.output
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        assert_eq!(
            outputs,
            vec![
                "cloned/wm_a.jpg",
                "cloned/wm_b.JPEG",
                "cloned/nested/wm_d.jpg",
                "cloned/nested/deeper/wm_e.Jpg",
            ]
        );
    }
}
