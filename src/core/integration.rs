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
    const WORKFLOW_NAME: &str = "Open with PhotoPress.workflow";
    const LSREGISTER: &str = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";
    const PBS: &str = "/System/Library/CoreServices/pbs";

    fn app_path() -> Result<PathBuf> {
        let home = std::env::var_os("HOME").context("HOME is not set")?;
        Ok(PathBuf::from(home).join("Applications").join(BUNDLE_NAME))
    }

    fn workflow_path() -> Result<PathBuf> {
        let home = std::env::var_os("HOME").context("HOME is not set")?;
        Ok(PathBuf::from(home)
            .join("Library")
            .join("Services")
            .join(WORKFLOW_NAME))
    }

    fn refresh_services() {
        if std::path::Path::new(PBS).is_file() {
            let _ = Command::new(PBS).arg("-update").status();
        }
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
        write_workflow()?;
        refresh_services();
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
        let workflow = workflow_path()?;
        if workflow.exists() {
            fs::remove_dir_all(&workflow)
                .with_context(|| format!("removing {}", workflow.display()))?;
        }
        refresh_services();
        Ok(())
    }

    pub fn is_installed() -> bool {
        let bundle = app_path()
            .map(|app| app.join("Contents").join("Info.plist").is_file())
            .unwrap_or(false);
        let workflow = workflow_path()
            .map(|workflow| workflow.join("Contents").join("document.wflow").is_file())
            .unwrap_or(false);
        bundle && workflow
    }

    // Finder does not offer "Open With" for folders. A Quick Action workflow is
    // surfaced directly in the folder context menu under "Quick Actions".
    fn write_workflow() -> Result<()> {
        let workflow = workflow_path()?;
        let contents = workflow.join("Contents");
        fs::create_dir_all(&contents)
            .with_context(|| format!("creating {}", contents.display()))?;

        let info = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key>
  <string>com.photopress.finder.quickaction</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>Open with PhotoPress</string>
</dict>
</plist>
"#;
        let info_path = contents.join("Info.plist");
        fs::write(&info_path, info).with_context(|| format!("writing {}", info_path.display()))?;

        let command = "target=\"$1\"\nif [ -d \"$target\" ]; then\n  folder=\"$target\"\nelse\n  folder=\"$(dirname \"$target\")\"\nfi\nopen -na \"$HOME/Applications/PhotoPress.app\" --args \"$folder\"";
        let workflow_doc = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>AMApplicationBuild</key>
  <string>534</string>
  <key>AMApplicationVersion</key>
  <string>2.10</string>
  <key>AMDocumentVersion</key>
  <string>2</string>
  <key>actions</key>
  <array>
    <dict>
      <key>action</key>
      <dict>
        <key>AMAccepts</key>
        <dict>
          <key>Container</key>
          <string>List</string>
          <key>Optional</key>
          <true/>
          <key>Types</key>
          <array>
            <string>com.apple.cocoa.string</string>
          </array>
        </dict>
        <key>AMActionVersion</key>
        <string>2.0.3</string>
        <key>AMApplication</key>
        <array>
          <string>Automator</string>
        </array>
        <key>AMParameterProperties</key>
        <dict>
          <key>COMMAND_STRING</key>
          <dict>
            <key>Value</key>
            <string>{command}</string>
            <key>ValueType</key>
            <string>NSString</string>
          </dict>
          <key>CheckedForUserDefaultShell</key>
          <dict>
            <key>Value</key>
            <false/>
            <key>ValueType</key>
            <string>Bool</string>
          </dict>
          <key>inputMethod</key>
          <dict>
            <key>Value</key>
            <integer>1</integer>
            <key>ValueType</key>
            <string>NSNumber</string>
          </dict>
          <key>shell</key>
          <dict>
            <key>Value</key>
            <string>/bin/zsh</string>
            <key>ValueType</key>
            <string>NSString</string>
          </dict>
          <key>source</key>
          <dict>
            <key>Value</key>
            <string></string>
            <key>ValueType</key>
            <string>NSString</string>
          </dict>
        </dict>
        <key>ActionBundlePath</key>
        <string>/System/Library/Automator/Run Shell Script.action</string>
        <key>ActionName</key>
        <string>Run Shell Script</string>
        <key>ActionParameters</key>
        <dict>
          <key>COMMAND_STRING</key>
          <string>{command}</string>
          <key>CheckedForUserDefaultShell</key>
          <false/>
          <key>inputMethod</key>
          <integer>1</integer>
          <key>shell</key>
          <string>/bin/zsh</string>
          <key>source</key>
          <string></string>
        </dict>
        <key>BundleIdentifier</key>
        <string>com.apple.RunShellScript</string>
        <key>CFBundleVersion</key>
        <string>2.0.3</string>
        <key>CanShowSelectedItemsWhenRun</key>
        <false/>
        <key>CanShowWhenRun</key>
        <true/>
        <key>Category</key>
        <array>
          <string>AMCategoryUtilities</string>
        </array>
        <key>Class Name</key>
        <string>RunShellScriptAction</string>
        <key>InputUUID</key>
        <string>A1175B16-6F0C-4A2F-9C31-8F6D04D2C101</string>
        <key>Keywords</key>
        <array>
          <string>Shell</string>
          <string>Script</string>
        </array>
        <key>OutputUUID</key>
        <string>B2276C27-7A1D-4B3F-8D42-9A7E15E3D212</string>
        <key>UUID</key>
        <string>C3377D38-8B2E-4C4F-AF53-AB8F26F4E323</string>
        <key>arguments</key>
        <dict>
          <key>0</key>
          <dict>
            <key>default value</key>
            <integer>0</integer>
            <key>name</key>
            <string>inputMethod</string>
            <key>required</key>
            <string>no</string>
            <key>type</key>
            <string>number</string>
            <key>uuid</key>
            <string>C3377D38-8B2E-4C4F-AF53-AB8F26F4E323</string>
            <key>variableUUID</key>
            <string>D4488E49-9C3F-4D5F-B064-BC903705F434</string>
          </dict>
          <key>1</key>
          <dict>
            <key>default value</key>
            <string></string>
            <key>name</key>
            <string>COMMAND_STRING</string>
            <key>required</key>
            <string>no</string>
            <key>type</key>
            <string>string</string>
            <key>uuid</key>
            <string>C3377D38-8B2E-4C4F-AF53-AB8F26F4E323</string>
            <key>variableUUID</key>
            <string>E5599F5A-AD40-4E6F-9175-CD0148160545</string>
          </dict>
          <key>2</key>
          <dict>
            <key>default value</key>
            <string>/bin/zsh</string>
            <key>name</key>
            <string>shell</string>
            <key>required</key>
            <string>no</string>
            <key>type</key>
            <string>string</string>
            <key>uuid</key>
            <string>C3377D38-8B2E-4C4F-AF53-AB8F26F4E323</string>
            <key>variableUUID</key>
            <string>F66AA06B-BE51-4F7F-A286-DE1259271656</string>
          </dict>
          <key>3</key>
          <dict>
            <key>default value</key>
            <false/>
            <key>name</key>
            <string>CheckedForUserDefaultShell</string>
            <key>required</key>
            <string>no</string>
            <key>type</key>
            <string>boolean</string>
            <key>uuid</key>
            <string>C3377D38-8B2E-4C4F-AF53-AB8F26F4E323</string>
            <key>variableUUID</key>
            <string>077BB17C-CF62-4080-B397-EF236A382767</string>
          </dict>
          <key>4</key>
          <dict>
            <key>default value</key>
            <string></string>
            <key>name</key>
            <string>source</string>
            <key>required</key>
            <string>no</string>
            <key>type</key>
            <string>string</string>
            <key>uuid</key>
            <string>C3377D38-8B2E-4C4F-AF53-AB8F26F4E323</string>
            <key>variableUUID</key>
            <string>188CC28D-D073-4191-C4A8-F0347B493878</string>
          </dict>
        </dict>
      </dict>
      <key>isViewVisible</key>
      <integer>1</integer>
    </dict>
  </array>
  <key>connectors</key>
  <dict/>
  <key>workflowMetaData</key>
  <dict>
    <key>serviceApplicationBundleID</key>
    <string>com.apple.finder</string>
    <key>serviceApplicationPath</key>
    <string>/System/Library/CoreServices/Finder.app</string>
    <key>serviceInputTypeIdentifier</key>
    <string>com.apple.Automator.fileSystemObject</string>
    <key>serviceOutputTypeIdentifier</key>
    <string>com.apple.Automator.nothing</string>
    <key>serviceProcessesInput</key>
    <true/>
    <key>workflowTypeIdentifier</key>
    <string>com.apple.Automator.QuickAction</string>
    <key>workflowTypeVersion</key>
    <string>1.0</string>
  </dict>
</dict>
</plist>
"#
        );
        let doc_path = contents.join("document.wflow");
        fs::write(&doc_path, workflow_doc)
            .with_context(|| format!("writing {}", doc_path.display()))?;
        Ok(())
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
