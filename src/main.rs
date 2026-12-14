mod core;
mod ui;

fn main() -> eframe::Result {
    ui::app::install_platform_icon();

    // Default worker count to the number of logical processors.
    let threads = std::thread::available_parallelism().map_or(4, |parallelism| parallelism.get());
    let _ = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build_global();

    let initial_settings = core::settings::Settings::load();
    let window_size = initial_settings.window_size.unwrap_or([980.0, 820.0]);

    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("PhotoPress")
        .with_inner_size(window_size)
        .with_min_inner_size([820.0, 640.0]);
    if let Some(icon) = ui::app::window_icon() {
        viewport = viewport.with_icon(icon);
    }

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "PhotoPress",
        native_options,
        Box::new(move |cc| Ok(Box::new(ui::app::PhotoPressApp::new(cc, initial_settings)))),
    )
}
