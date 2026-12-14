mod core;
mod ui;

fn main() -> eframe::Result {
    // Watermarking is memory hungry (each job decodes a full photo), so cap the
    // worker pool even on machines with many cores.
    let threads =
        std::thread::available_parallelism().map_or(4, |parallelism| parallelism.get().min(4));
    let _ = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build_global();

    let native_options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("PixelManager")
            .with_inner_size([980.0, 820.0])
            .with_min_inner_size([820.0, 640.0]),
        ..Default::default()
    };

    eframe::run_native(
        "PixelManager",
        native_options,
        Box::new(|cc| Ok(Box::new(ui::app::PixelManagerApp::new(cc)))),
    )
}
