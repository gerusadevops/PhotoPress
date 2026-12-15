use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText};
use image::DynamicImage;

use crate::app::batch::BatchEvent;
use crate::app::controller::AppController;
use crate::domain::brand::APP_NAME;
use crate::domain::options::{ExifMode, Options};
use crate::domain::process::{ProcessKind, ProcessQueue};
use crate::infra::favorites::Favorites;
use crate::infra::settings::{SETTINGS_SCHEMA_VERSION, Settings};
use crate::ui::icon::load_icon_texture;
use crate::ui::state::{
    Notice, Preview, PreviewList, PreviewRequestKey, PreviewScanKey, Running, Thumbnails,
    WatermarkEntry,
};
use crate::ui::theme::{COLOR_TITLE, FONT_TITLE, configure_appearance};
use crate::ui::workers::{
    FolderScanWorker, FolderStatsWorker, PreviewWorker, StartBatchWorker, ThumbnailWorker,
    TimelineWorker, spawn_folder_scan_worker, spawn_folder_stats_worker, spawn_preview_worker,
    spawn_start_batch_worker, spawn_thumbnail_worker, spawn_timeline_worker,
};

const OPTIONS_PANEL_ID: &str = "options-panel";
const OPTIONS_PANEL_DEFAULT_WIDTH: f32 = 600.0;
const OPTIONS_PANEL_MIN_WIDTH: f32 = 500.0;
const OPTIONS_PANEL_NARROW_MIN_WIDTH: f32 = 320.0;
const PREVIEW_PANEL_MIN_WIDTH: f32 = 320.0;

pub struct PhotoPressApp {
    pub(crate) source_dir: Option<PathBuf>,
    pub(crate) thumbnail_worker: ThumbnailWorker,
    pub(crate) thumbnails: Thumbnails,
    pub(crate) preview_worker: PreviewWorker,
    pub(crate) preview_generation: u64,
    pub(crate) pending_preview: Option<PreviewRequestKey>,
    pub(crate) preview_prefetch_target: Option<(PathBuf, ExifMode)>,
    pub(crate) preview_prefetch_key: Option<(PathBuf, ExifMode)>,
    pub(crate) preview_motion_at: Option<Instant>,
    pub(crate) preview_scan_worker: FolderScanWorker,
    pub(crate) preview_scan_generation: u64,
    pub(crate) pending_preview_scan: Option<PreviewScanKey>,
    pub(crate) timeline_worker: TimelineWorker,
    pub(crate) timeline_generation: u64,
    pub(crate) stats_worker: FolderStatsWorker,
    pub(crate) stats_generation: u64,
    pub(crate) stats_pending: bool,
    pub(crate) start_batch_worker: StartBatchWorker,
    pub(crate) export_starting: bool,
    pub(crate) context_menu_installed: bool,
    pub(crate) preview_error: Option<String>,
    pub(crate) watermark_path: Option<PathBuf>,
    pub(crate) watermark_source: Option<DynamicImage>,
    pub(crate) watermark_prepared: Option<(bool, std::sync::Arc<image::RgbaImage>)>,
    pub(crate) watermark_texture: Option<egui::TextureHandle>,
    pub(crate) watermark_library: Vec<WatermarkEntry>,
    pub(crate) icon_texture: Option<egui::TextureHandle>,
    pub(crate) options: Options,
    pub(crate) process_queue: ProcessQueue,
    pub(crate) favorites: Favorites,
    pub(crate) last_source_folder: Option<PathBuf>,
    pub(crate) saved_settings: Settings,
    pub(crate) options_panel_width: Option<f32>,
    pub(crate) collapsed_processes: Vec<ProcessKind>,
    pub(crate) last_window_save: Instant,
    pub(crate) folder_stats: Option<Result<crate::app::scan::FolderStats, String>>,
    pub(crate) preview: Option<Preview>,
    pub(crate) preview_list: Option<PreviewList>,
    pub(crate) running: Option<Running>,
    pub(crate) report: Option<crate::app::batch::Report>,
    pub(crate) notice: Option<Notice>,
}

impl PhotoPressApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        settings: Settings,
        initial_folder: Option<PathBuf>,
    ) -> Self {
        configure_appearance(&cc.egui_ctx);
        let mut process_queue = ProcessQueue::default();
        process_queue.push(ProcessKind::Compression);
        process_queue.set_kind_enabled(
            ProcessKind::Compression,
            settings.options.compression.compression_enabled,
        );
        process_queue.push(ProcessKind::Watermark);
        process_queue.set_kind_enabled(
            ProcessKind::Watermark,
            settings.options.watermark.watermark_enabled,
        );
        if settings.options.filter.filter_favorites_enabled {
            process_queue.push(ProcessKind::FilterFavorites);
            process_queue.set_kind_enabled(ProcessKind::FilterFavorites, true);
        }
        if settings.options.clone.clone_enabled {
            process_queue.push(ProcessKind::CloneSubdirectory);
            process_queue.set_kind_enabled(ProcessKind::CloneSubdirectory, true);
        }
        if settings.options.relocate.move_enabled {
            process_queue.push(ProcessKind::MoveToSubdirectory);
            process_queue.set_kind_enabled(ProcessKind::MoveToSubdirectory, true);
        }
        let mut app = Self {
            source_dir: None,
            thumbnail_worker: spawn_thumbnail_worker(cc.egui_ctx.clone()),
            thumbnails: Thumbnails::new(),
            preview_worker: spawn_preview_worker(cc.egui_ctx.clone()),
            preview_generation: 0,
            pending_preview: None,
            preview_prefetch_target: None,
            preview_prefetch_key: None,
            preview_motion_at: None,
            preview_scan_worker: spawn_folder_scan_worker(cc.egui_ctx.clone()),
            preview_scan_generation: 0,
            pending_preview_scan: None,
            timeline_worker: spawn_timeline_worker(cc.egui_ctx.clone()),
            timeline_generation: 0,
            stats_worker: spawn_folder_stats_worker(cc.egui_ctx.clone()),
            stats_generation: 0,
            stats_pending: false,
            start_batch_worker: spawn_start_batch_worker(cc.egui_ctx.clone()),
            export_starting: false,
            context_menu_installed: AppController::is_context_menu_installed(),
            preview_error: None,
            watermark_path: None,
            watermark_source: None,
            watermark_prepared: None,
            watermark_texture: None,
            watermark_library: Vec::new(),
            icon_texture: load_icon_texture(&cc.egui_ctx),
            options: settings.options.clone(),
            process_queue,
            favorites: Favorites::load(),
            last_source_folder: settings.last_source_folder.clone(),
            saved_settings: settings.clone(),
            options_panel_width: settings.options_panel_width,
            collapsed_processes: settings.collapsed_processes.clone(),
            last_window_save: Instant::now(),
            folder_stats: None,
            preview: None,
            preview_list: None,
            running: None,
            report: None,
            notice: None,
        };
        app.refresh_watermark_library(&cc.egui_ctx);
        if let Some(name) = settings.last_watermark
            && let Some(dir) = AppController::library_directory()
        {
            let path = dir.join(name);
            if path.is_file() {
                app.load_watermark_file(path);
            }
        }
        if let Some(folder) = initial_folder {
            app.last_source_folder = Some(folder.clone());
            app.source_dir = Some(folder);
            app.refresh_count();
        }
        app
    }

    pub(crate) fn drain_messages(&mut self) {
        let mut finished = None;
        let output_dir = {
            let Some(running) = &mut self.running else {
                return;
            };
            loop {
                match running.receiver.try_recv() {
                    Ok(BatchEvent::Progress {
                        done,
                        total,
                        current,
                    }) => {
                        running.done = done;
                        running.total = total;
                        running.current = current;
                    }
                    Ok(BatchEvent::Finished(report)) => {
                        finished = Some(report);
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty)
                    | Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                }
            }
            self.running
                .as_ref()
                .map(|running| running.output_dir.clone())
        };
        if let Some(report) = finished {
            let should_open = !report.cancelled && report.processed > 0;
            let moved_originals = report.moved_originals;
            self.report = Some(report);
            self.running = None;
            if moved_originals {
                self.refresh_count();
                self.preview = None;
                self.preview_list = None;
                self.pending_preview_scan = None;
                self.pending_preview = None;
                self.preview_error = None;
            }
            if should_open
                && let Some(dir) = output_dir
                && dir.is_dir()
            {
                AppController::open_folder(&dir);
            }
        }
    }

    pub(crate) fn persist_settings(&mut self, ctx: &egui::Context) {
        let window_size = ctx.input(|input| {
            let viewport = input.viewport();
            if viewport.minimized == Some(true) {
                None
            } else {
                viewport
                    .inner_rect
                    .map(|rect| [rect.width(), rect.height()])
                    .filter(|size| size[0] >= 100.0 && size[1] >= 100.0)
            }
        });
        let current = Settings {
            schema_version: self.saved_settings.schema_version,
            options: self.options.clone(),
            last_source_folder: self.last_source_folder.clone(),
            last_watermark: self.library_watermark_name(),
            window_size: window_size.or(self.saved_settings.window_size),
            options_panel_width: self
                .options_panel_width
                .or(self.saved_settings.options_panel_width),
            collapsed_processes: self.collapsed_processes.clone(),
        };
        if current == self.saved_settings {
            return;
        }
        let content_changed = current.options != self.saved_settings.options
            || current.last_source_folder != self.saved_settings.last_source_folder
            || current.last_watermark != self.saved_settings.last_watermark
            || current.options_panel_width != self.saved_settings.options_panel_width
            || current.collapsed_processes != self.saved_settings.collapsed_processes;
        if content_changed || self.last_window_save.elapsed() >= Duration::from_millis(500) {
            current.save();
            self.saved_settings = current;
            self.last_window_save = Instant::now();
        }
    }
}

impl eframe::App for PhotoPressApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drain_messages();
        self.drain_export_start();
        self.sync_watermark();
        self.ensure_watermark_texture(&ctx);
        self.drain_stats_results();
        self.drain_preview_scan_results();
        self.drain_timeline_results();
        self.drain_preview_results(&ctx);
        self.update_preview(&ctx);
        self.drain_thumbnails(&ctx);

        egui::Panel::bottom("status-panel")
            .resizable(false)
            .show(ui, |ui| {
                self.action_section(ui);
                self.report_section(ui);
            });

        let available_width = ui.available_width();
        let (min_options_width, max_options_width) = options_panel_size_range(available_width);
        let preferred_options_width =
            options_panel_width(available_width, self.options_panel_width);
        let options_panel_id = ui.scope_id().with_salt(egui::IdSalt::new(OPTIONS_PANEL_ID));
        let options_resize_id = options_panel_id.with("__resize");
        let options_drag_stopped = ui.ctx().drag_stopped_id() == Some(options_resize_id);
        let resizing_options =
            ui.ctx().dragged_id() == Some(options_resize_id) || options_drag_stopped;
        if !resizing_options {
            ui.ctx()
                .data_mut(|data| data.remove::<egui::PanelState>(options_panel_id));
        }

        let options_panel = egui::Panel::left(OPTIONS_PANEL_ID)
            .resizable(true)
            .default_size(preferred_options_width)
            .size_range(min_options_width..=max_options_width)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("settings-scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if let Some(icon) = &self.icon_texture {
                                ui.add(
                                    egui::Image::new(icon)
                                        .fit_to_exact_size(egui::vec2(36.0, 36.0)),
                                );
                            }
                            ui.label(
                                RichText::new(APP_NAME)
                                    .size(FONT_TITLE)
                                    .strong()
                                    .color(COLOR_TITLE),
                            );
                        });
                        ui.label(
                            RichText::new(
                                "Watermarks every JPG in a folder and saves the copies into a subfolder.",
                            )
                            .weak(),
                        );
                        ui.add_space(8.0);

                        self.source_section(ui);
                        ui.add_space(10.0);
                        self.process_queue_section(ui);
                        ui.add_space(10.0);
                        self.output_section(ui);
                        ui.add_space(8.0);
                    });
            });
        if options_drag_stopped {
            self.options_panel_width = Some(options_panel.response.rect.width());
        }

        egui::CentralPanel::default().show(ui, |ui| {
            self.preview_section(ui);
        });

        self.persist_settings(&ctx);

        if self.running.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn on_exit(&mut self) {
        let settings = Settings {
            schema_version: SETTINGS_SCHEMA_VERSION,
            options: self.options.clone(),
            last_source_folder: self.last_source_folder.clone(),
            last_watermark: self.library_watermark_name(),
            window_size: self.saved_settings.window_size,
            options_panel_width: self
                .options_panel_width
                .or(self.saved_settings.options_panel_width),
            collapsed_processes: self.collapsed_processes.clone(),
        };
        settings.save();
    }
}

fn options_panel_size_range(available_width: f32) -> (f32, f32) {
    let available = available_width.max(0.0);
    let min_width = if available >= OPTIONS_PANEL_MIN_WIDTH + PREVIEW_PANEL_MIN_WIDTH {
        OPTIONS_PANEL_MIN_WIDTH
    } else {
        OPTIONS_PANEL_NARROW_MIN_WIDTH.min(available)
    };
    let max_width = (available - PREVIEW_PANEL_MIN_WIDTH).max(min_width);
    (min_width, max_width)
}

fn options_panel_width(available_width: f32, saved_width: Option<f32>) -> f32 {
    let (min_width, max_width) = options_panel_size_range(available_width);
    saved_width
        .unwrap_or(OPTIONS_PANEL_DEFAULT_WIDTH)
        .clamp(min_width, max_width)
}

#[cfg(test)]
mod tests {
    use super::{options_panel_size_range, options_panel_width};

    #[test]
    fn options_panel_keeps_five_hundred_pixel_minimum_when_window_allows_it() {
        assert_eq!(options_panel_size_range(1200.0), (500.0, 880.0));
        assert_eq!(options_panel_size_range(820.0), (500.0, 500.0));
    }

    #[test]
    fn options_panel_shrinks_below_five_hundred_only_on_narrow_windows() {
        assert_eq!(options_panel_size_range(720.0), (320.0, 400.0));
        assert_eq!(options_panel_size_range(200.0), (200.0, 200.0));
    }

    #[test]
    fn options_panel_width_defaults_to_six_hundred_and_clamps_saved_width() {
        assert_eq!(options_panel_width(1200.0, None), 600.0);
        assert_eq!(options_panel_width(820.0, None), 500.0);
        assert_eq!(options_panel_width(1200.0, Some(700.0)), 700.0);
        assert_eq!(options_panel_width(1200.0, Some(400.0)), 500.0);
        assert_eq!(options_panel_width(820.0, Some(700.0)), 500.0);
    }
}
