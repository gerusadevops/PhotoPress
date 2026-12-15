use std::path::{Path, PathBuf};

use photopress::app::controller::AppController;
use photopress::ui::{app::PhotoPressApp, icon};

#[derive(Debug, PartialEq)]
enum CliAction {
    InstallMenu,
    UninstallMenu,
    Open(Option<PathBuf>),
}

fn parse_args(args: &[String]) -> CliAction {
    if args.iter().any(|arg| arg == "--install-context-menu") {
        return CliAction::InstallMenu;
    }
    if args.iter().any(|arg| arg == "--uninstall-context-menu") {
        return CliAction::UninstallMenu;
    }
    let folder = args
        .iter()
        .find(|arg| !arg.starts_with('-') && Path::new(arg).is_dir())
        .map(PathBuf::from);
    CliAction::Open(folder)
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_args(&args) {
        CliAction::InstallMenu => {
            match AppController::install_context_menu() {
                Ok(()) => println!("PhotoPress was added to the folder context menu."),
                Err(error) => {
                    eprintln!("Could not install the folder context menu entry: {error:#}");
                    std::process::exit(1);
                }
            }
            Ok(())
        }
        CliAction::UninstallMenu => {
            match AppController::uninstall_context_menu() {
                Ok(()) => println!("PhotoPress was removed from the folder context menu."),
                Err(error) => {
                    eprintln!("Could not remove the folder context menu entry: {error:#}");
                    std::process::exit(1);
                }
            }
            Ok(())
        }
        CliAction::Open(initial_folder) => run_app(initial_folder),
    }
}

fn run_app(initial_folder: Option<PathBuf>) -> eframe::Result {
    icon::install_platform_icon();

    // Default worker count to the number of logical processors.
    let threads = std::thread::available_parallelism().map_or(4, |parallelism| parallelism.get());
    let _ = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build_global();

    std::thread::spawn(|| {
        photopress::imaging::gpu::warm_up();
    });

    let initial_settings = AppController::load_settings();
    let window_size = initial_settings.window_size.unwrap_or([980.0, 820.0]);

    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("PhotoPress")
        .with_inner_size(window_size)
        .with_min_inner_size([820.0, 640.0]);
    if let Some(icon) = icon::window_icon() {
        viewport = viewport.with_icon(icon);
    }

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "PhotoPress",
        native_options,
        Box::new(move |cc| {
            Ok(Box::new(PhotoPressApp::new(
                cc,
                initial_settings,
                initial_folder,
            )))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_string()).collect()
    }

    #[test]
    fn parse_args_handles_flags() {
        assert_eq!(
            parse_args(&args(&["--install-context-menu"])),
            CliAction::InstallMenu
        );
        assert_eq!(
            parse_args(&args(&["--uninstall-context-menu"])),
            CliAction::UninstallMenu
        );
    }

    #[test]
    fn parse_args_finds_an_existing_folder_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().into_owned();
        assert_eq!(
            parse_args(&args(&["-psn_0_123", &path])),
            CliAction::Open(Some(dir.path().to_path_buf()))
        );
    }

    #[test]
    fn parse_args_ignores_flags_and_missing_paths() {
        assert_eq!(
            parse_args(&args(&["-psn_0_123", "/path/that/does/not/exist"])),
            CliAction::Open(None)
        );
        assert_eq!(parse_args(&args(&[])), CliAction::Open(None));
    }
}
