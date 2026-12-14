//! OS integration for opening a folder with PhotoPress from the file manager.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

#[cfg(all(unix, not(target_os = "macos")))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(all(unix, not(target_os = "macos")))]
use linux as platform_impl;
#[cfg(target_os = "macos")]
use macos as platform_impl;
#[cfg(target_os = "windows")]
use windows as platform_impl;

pub fn exe_path() -> Result<PathBuf> {
    std::env::current_exe().context("locating the PhotoPress executable")
}

pub fn install() -> Result<()> {
    platform_impl::install()
}

pub fn uninstall() -> Result<()> {
    platform_impl::uninstall()
}

pub fn is_installed() -> bool {
    platform_impl::is_installed()
}

/// Opens a folder in the system file manager.
pub fn open_folder(path: &Path) {
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(target_os = "windows")]
    let mut command = std::process::Command::new("explorer");
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = std::process::Command::new("xdg-open");
    let _ = command.arg(path).spawn();
}
