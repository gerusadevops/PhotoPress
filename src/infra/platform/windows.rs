use anyhow::{Context, Result};

use crate::infra::platform::exe_path;
use std::process::Command;

const KEY: &str = r"HKCU\Software\Classes\Directory\shell\PhotoPress";

fn run_reg(args: &[&str]) -> Result<()> {
    let output = Command::new("reg")
        .args(args)
        .output()
        .context("running reg.exe")?;
    if !output.status.success() {
        anyhow::bail!(
            "reg.exe failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

pub fn install() -> Result<()> {
    let exe = exe_path()?;
    let exe_str = exe.to_string_lossy();
    let command = format!("\"{exe_str}\" \"%1\"");
    let icon = format!("\"{exe_str}\",0");
    let command_key = format!("{KEY}\\command");

    run_reg(&["add", KEY, "/ve", "/d", "Open with PhotoPress", "/f"])?;
    run_reg(&["add", KEY, "/v", "Icon", "/d", &icon, "/f"])?;
    run_reg(&["add", &command_key, "/ve", "/d", &command, "/f"])?;
    Ok(())
}

pub fn uninstall() -> Result<()> {
    run_reg(&["delete", KEY, "/f"])
}

pub fn is_installed() -> bool {
    Command::new("reg")
        .args(["query", KEY])
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}
