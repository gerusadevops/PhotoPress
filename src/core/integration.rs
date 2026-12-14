//! OS integration for opening a folder with PhotoPress from the file manager.

use std::path::PathBuf;

use anyhow::{Context, Result};

fn exe_path() -> Result<PathBuf> {
    std::env::current_exe().context("locating the PhotoPress executable")
}

pub fn install() -> Result<()> {
    platform::install()
}

pub fn uninstall() -> Result<()> {
    platform::uninstall()
}

pub fn is_installed() -> bool {
    platform::is_installed()
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    const BUNDLE_NAME: &str = "PhotoPress.app";
    const BUNDLE_ID: &str = "com.photopress.app";
    const LSREGISTER: &str = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";

    fn app_path() -> Result<PathBuf> {
        let home = std::env::var_os("HOME").context("HOME is not set")?;
        Ok(PathBuf::from(home).join("Applications").join(BUNDLE_NAME))
    }

    pub fn install() -> Result<()> {
        let app = app_path()?;
        let exe = exe_path()?;
        let contents = app.join("Contents");
        let macos_dir = contents.join("MacOS");
        let resources = contents.join("Resources");
        fs::create_dir_all(&macos_dir)
            .with_context(|| format!("creating {}", macos_dir.display()))?;
        fs::create_dir_all(&resources)
            .with_context(|| format!("creating {}", resources.display()))?;

        let destination_exe = macos_dir.join("PhotoPress");
        if destination_exe != exe {
            if destination_exe.exists() {
                fs::remove_file(&destination_exe).ok();
            }
            fs::copy(&exe, &destination_exe).with_context(|| {
                format!("copying {} to {}", exe.display(), destination_exe.display())
            })?;
        }
        let mut permissions = fs::metadata(&destination_exe)?.permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&destination_exe, permissions)?;

        let has_icon = write_icns(&resources);
        write_info_plist(&contents, has_icon)?;

        if std::path::Path::new(LSREGISTER).is_file() {
            let _ = Command::new(LSREGISTER).arg("-f").arg(&app).status();
        }
        Ok(())
    }

    pub fn uninstall() -> Result<()> {
        let app = app_path()?;
        if app.exists() {
            if std::path::Path::new(LSREGISTER).is_file() {
                let _ = Command::new(LSREGISTER).arg("-u").arg(&app).status();
            }
            fs::remove_dir_all(&app).with_context(|| format!("removing {}", app.display()))?;
        }
        Ok(())
    }

    pub fn is_installed() -> bool {
        app_path()
            .map(|app| app.join("Contents").join("Info.plist").is_file())
            .unwrap_or(false)
    }

    fn write_info_plist(contents: &std::path::Path, has_icon: bool) -> Result<()> {
        let icon_entry = if has_icon {
            "  <key>CFBundleIconFile</key>\n  <string>AppIcon</string>\n"
        } else {
            ""
        };
        let version = env!("CARGO_PKG_VERSION");
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>PhotoPress</string>
  <key>CFBundleDisplayName</key>
  <string>PhotoPress</string>
  <key>CFBundleIdentifier</key>
  <string>{BUNDLE_ID}</string>
  <key>CFBundleVersion</key>
  <string>{version}</string>
  <key>CFBundleShortVersionString</key>
  <string>{version}</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleExecutable</key>
  <string>PhotoPress</string>
{icon_entry}  <key>NSHighResolutionCapable</key>
  <true/>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key>
      <string>Folder</string>
      <key>CFBundleTypeRole</key>
      <string>Viewer</string>
      <key>LSHandlerRank</key>
      <string>Alternate</string>
      <key>LSItemContentTypes</key>
      <array>
        <string>public.folder</string>
      </array>
    </dict>
  </array>
</dict>
</plist>
"#
        );
        let path = contents.join("Info.plist");
        fs::write(&path, plist).with_context(|| format!("writing {}", path.display()))?;
        Ok(())
    }

    fn write_icns(resources: &std::path::Path) -> bool {
        use image::imageops::FilterType;

        let Ok(source) = image::load_from_memory(include_bytes!("../../assets/icon.png")) else {
            return false;
        };
        let iconset =
            std::env::temp_dir().join(format!("photopress-{}.iconset", std::process::id()));
        let _ = fs::remove_dir_all(&iconset);
        if fs::create_dir_all(&iconset).is_err() {
            return false;
        }
        let sizes: [(&str, u32); 10] = [
            ("icon_16x16.png", 16),
            ("icon_16x16@2x.png", 32),
            ("icon_32x32.png", 32),
            ("icon_32x32@2x.png", 64),
            ("icon_128x128.png", 128),
            ("icon_128x128@2x.png", 256),
            ("icon_256x256.png", 256),
            ("icon_256x256@2x.png", 512),
            ("icon_512x512.png", 512),
            ("icon_512x512@2x.png", 1024),
        ];
        for (name, size) in sizes {
            let resized = source.resize_exact(size, size, FilterType::Lanczos3);
            if resized.save(iconset.join(name)).is_err() {
                let _ = fs::remove_dir_all(&iconset);
                return false;
            }
        }
        let output = resources.join("AppIcon.icns");
        let status = Command::new("/usr/bin/iconutil")
            .arg("-c")
            .arg("icns")
            .arg(&iconset)
            .arg("-o")
            .arg(&output)
            .status();
        let _ = fs::remove_dir_all(&iconset);
        status.map(|status| status.success()).unwrap_or(false) && output.is_file()
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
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
}

#[cfg(all(unix, not(target_os = "macos")))]
mod platform {
    use super::*;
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
}
