use std::path::PathBuf;

use anyhow::{Context, Result};

use crate::infra::platform::exe_path;
use std::fs;
use std::os::unix::fs::PermissionsExt;

fn data_home() -> Result<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_DATA_HOME")
        && !dir.is_empty()
    {
        return Ok(PathBuf::from(dir));
    }
    let home = std::env::var_os("HOME").context("HOME is not set")?;
    Ok(PathBuf::from(home).join(".local").join("share"))
}

fn nautilus_script() -> Result<PathBuf> {
    Ok(data_home()?
        .join("nautilus")
        .join("scripts")
        .join("Open with PhotoPress"))
}

fn kde_service_menu() -> Result<PathBuf> {
    Ok(data_home()?
        .join("kio")
        .join("servicemenus")
        .join("photopress.desktop"))
}

fn desktop_entry() -> Result<PathBuf> {
    Ok(data_home()?.join("applications").join("photopress.desktop"))
}

pub fn install() -> Result<()> {
    let exe = exe_path()?;
    let exe_str = exe.to_string_lossy();

    let script = nautilus_script()?;
    if let Some(parent) = script.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&script, format!("#!/bin/sh\nexec \"{exe_str}\" \"$@\"\n"))?;
    let mut permissions = fs::metadata(&script)?.permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&script, permissions)?;

    let menu = kde_service_menu()?;
    if let Some(parent) = menu.parent() {
        fs::create_dir_all(parent)?;
    }
    let menu_contents = format!(
        "[Desktop Entry]\nType=Service\nServiceTypes=KonqPopupMenu/Plugin\nMimeType=inode/directory;\nActions=open;\nX-KDE-Priority=TopLevel\n\n[Desktop Action open]\nName=Open with PhotoPress\nIcon=photo\nExec=\"{exe_str}\" %f\n"
    );
    fs::write(&menu, menu_contents)?;

    let entry = desktop_entry()?;
    if let Some(parent) = entry.parent() {
        fs::create_dir_all(parent)?;
    }
    let desktop_contents = format!(
        "[Desktop Entry]\nType=Application\nName=PhotoPress\nExec=\"{exe_str}\" %F\nIcon={exe_str}\nTerminal=false\nMimeType=inode/directory;\nCategories=Graphics;\n"
    );
    fs::write(&entry, desktop_contents)?;
    Ok(())
}

pub fn uninstall() -> Result<()> {
    for path in [nautilus_script()?, kde_service_menu()?, desktop_entry()?] {
        if path.exists() {
            fs::remove_file(&path).with_context(|| format!("removing {}", path.display()))?;
        }
    }
    Ok(())
}

pub fn is_installed() -> bool {
    [nautilus_script(), kde_service_menu(), desktop_entry()]
        .iter()
        .any(|path| path.as_ref().map(|path| path.exists()).unwrap_or(false))
}
