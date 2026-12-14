use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText, TextureHandle};
use image::{DynamicImage, RgbaImage};

use crate::core::encode;
use crate::core::integration;
use crate::core::library;
use crate::core::options::{
    ExifMode, Naming, Options, Position, SizeMode, WatermarkSize, validate_subfolder,
};
use crate::core::process::{self, Message, Report};
use crate::core::scan;
use crate::core::settings::Settings;
use crate::core::thumbs;
use crate::core::watermark;

const MAX_PREVIEW_EDGE: u32 = 1100;

// Typography scale and text palette (hierarchy: title > section > value > label > hint).
const FONT_TITLE: f32 = 18.0;
const FONT_SECTION: f32 = 14.0;
const FONT_BODY: f32 = 12.0;
const COLOR_ACCENT: Color32 = Color32::from_rgb(240, 170, 60);
const COLOR_ON_ACCENT: Color32 = Color32::from_rgb(24, 26, 29);
const COLOR_TITLE: Color32 = COLOR_ACCENT;
const COLOR_SECTION: Color32 = Color32::from_rgb(232, 237, 242);
const COLOR_LABEL: Color32 = Color32::from_rgb(148, 157, 168);
const COLOR_MUTED: Color32 = Color32::from_rgb(118, 127, 139);
const FONT_SECTION_ICON: f32 = 16.0;
const SECTION_ICON_COLUMN: f32 = 20.0;
const SECTION_HEADER_HEIGHT: f32 = 20.0;
const ICON_FOLDER: &str = "\u{e0d7}";
const ICON_COMPRESSION: &str = "\u{e220}";
const ICON_WATERMARK: &str = "\u{e3bb}";
const ICON_OUTPUT: &str = "\u{e331}";
const THUMB_EDGE: u32 = 64;
const THUMB_DISPLAY: f32 = 32.0;
const THUMB_GAP: f32 = 4.0;
const THUMB_STRIP_HEIGHT: f32 = 44.0;

pub struct PhotoPressApp {
    source_dir: Option<PathBuf>,
    thumbnail_worker: ThumbnailWorker,
    thumbnails: Thumbnails,
    preview_worker: PreviewWorker,
    preview_generation: u64,
    pending_preview: Option<(PathBuf, ExifMode)>,
    preview_error: Option<String>,
    watermark_path: Option<PathBuf>,
    watermark_source: Option<DynamicImage>,
    watermark_prepared: Option<(bool, Arc<RgbaImage>)>,
    watermark_texture: Option<TextureHandle>,
    watermark_library: Vec<WatermarkEntry>,
    icon_texture: Option<TextureHandle>,
    options: Options,
    last_source_folder: Option<PathBuf>,
    saved_settings: Settings,
    last_window_save: Instant,
    folder_stats: Option<Result<FolderStats, String>>,
    preview: Option<Preview>,
    preview_list: Option<PreviewList>,
    running: Option<Running>,
    report: Option<Report>,
    notice: Option<Notice>,
}

struct Preview {
    path: PathBuf,
    base: DynamicImage,
    original_width: u32,
    original_height: u32,
    base_exif_mode: ExifMode,
    options: Options,
    watermark_path: Option<PathBuf>,
    estimated_bytes: Option<u64>,
    texture: TextureHandle,
}

struct PreviewList {
    scan_key: PreviewScanKey,
    jobs: Vec<PathBuf>,
    index: usize,
    error: Option<String>,
    load_failed: bool,
    failed: Vec<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreviewScanKey {
    source: PathBuf,
    recursive: bool,
    subfolder: String,
}

struct WatermarkEntry {
    path: PathBuf,
    name: String,
    texture: Option<TextureHandle>,
}

struct ThumbnailWorker {
    job_tx: Sender<ThumbnailRequest>,
    result_rx: Receiver<ThumbnailResult>,
}

struct ThumbnailRequest {
    generation: u64,
    index: usize,
    path: PathBuf,
}

struct ThumbnailResult {
    generation: u64,
    index: usize,
    image: Result<Vec<u8>, String>,
}

struct Thumbnails {
    generation: u64,
    list_key: Option<PreviewScanKey>,
    states: Vec<ThumbState>,
    last_centered: Option<usize>,
}

impl Thumbnails {
    fn new() -> Self {
        Self {
            generation: 0,
            list_key: None,
            states: Vec::new(),
            last_centered: None,
        }
    }
}

enum ThumbState {
    Pending,
    Loading,
    Ready(TextureHandle),
    Failed,
}

fn spawn_thumbnail_worker(ctx: egui::Context) -> ThumbnailWorker {
    let (job_tx, job_rx) = channel::<ThumbnailRequest>();
    let (result_tx, result_rx) = channel::<ThumbnailResult>();
    let threads = std::thread::available_parallelism().map_or(2, |p| p.get().clamp(1, 4));
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .ok();

    std::thread::spawn(move || {
        while let Ok(request) = job_rx.recv() {
            let result_tx = result_tx.clone();
            let ctx = ctx.clone();
            let task = move || {
                let image = thumbs::generate_square_thumbnail(&request.path, THUMB_EDGE)
                    .map(RgbaImage::into_raw)
                    .map_err(|error| format!("{error:#}"));
                let result = ThumbnailResult {
                    generation: request.generation,
                    index: request.index,
                    image,
                };
                if result_tx.send(result).is_ok() {
                    ctx.request_repaint();
                }
            };
            match &pool {
                Some(pool) => pool.spawn(task),
                None => task(),
            }
        }
    });

    ThumbnailWorker { job_tx, result_rx }
}

struct PreviewWorker {
    request_tx: Sender<PreviewRequest>,
    result_rx: Receiver<PreviewResult>,
}

struct PreviewRequest {
    generation: u64,
    path: PathBuf,
    exif_mode: ExifMode,
}

struct PreviewResult {
    generation: u64,
    path: PathBuf,
    exif_mode: ExifMode,
    result: Result<DecodedPreview, String>,
}

struct DecodedPreview {
    base: DynamicImage,
    original_width: u32,
    original_height: u32,
}

fn spawn_preview_worker(ctx: egui::Context) -> PreviewWorker {
    let (request_tx, request_rx) = channel::<PreviewRequest>();
    let (result_tx, result_rx) = channel::<PreviewResult>();
    std::thread::spawn(move || {
        while let Ok(mut request) = request_rx.recv() {
            // Latest request wins: drop queued requests superseded while waiting.
            while let Ok(newer) = request_rx.try_recv() {
                request = newer;
            }
            let result = load_preview_base(&request.path, request.exif_mode).map(
                |(base, original_width, original_height)| DecodedPreview {
                    base,
                    original_width,
                    original_height,
                },
            );
            let message = PreviewResult {
                generation: request.generation,
                path: request.path,
                exif_mode: request.exif_mode,
                result,
            };
            if result_tx.send(message).is_err() {
                break;
            }
            ctx.request_repaint();
        }
    });
    PreviewWorker {
        request_tx,
        result_rx,
    }
}

struct Running {
    receiver: Receiver<Message>,
    cancel: Arc<AtomicBool>,
    output_dir: PathBuf,
    done: usize,
    total: usize,
    current: String,
}

struct Notice {
    text: String,
    is_error: bool,
}

#[derive(Clone, Copy, Debug)]
struct FolderStats {
    files: usize,
    total_bytes: u64,
}

impl Notice {
    fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: true,
        }
    }
}

impl PhotoPressApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        settings: Settings,
        initial_folder: Option<PathBuf>,
    ) -> Self {
        configure_appearance(&cc.egui_ctx);
        let mut app = Self {
            source_dir: None,
            thumbnail_worker: spawn_thumbnail_worker(cc.egui_ctx.clone()),
            thumbnails: Thumbnails::new(),
            preview_worker: spawn_preview_worker(cc.egui_ctx.clone()),
            preview_generation: 0,
            pending_preview: None,
            preview_error: None,
            watermark_path: None,
            watermark_source: None,
            watermark_prepared: None,
            watermark_texture: None,
            watermark_library: Vec::new(),
            icon_texture: load_icon_texture(&cc.egui_ctx),
            options: settings.options.clone(),
            last_source_folder: settings.last_source_folder.clone(),
            saved_settings: settings.clone(),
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
            && let Some(dir) = library::directory()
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

    fn drain_messages(&mut self) {
        let mut finished = None;
        let output_dir = {
            let Some(running) = &mut self.running else {
                return;
            };
            loop {
                match running.receiver.try_recv() {
                    Ok(Message::Progress {
                        done,
                        total,
                        current,
                    }) => {
                        running.done = done;
                        running.total = total;
                        running.current = current;
                    }
                    Ok(Message::Finished(report)) => {
                        finished = Some(report);
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => break,
                }
            }
            self.running
                .as_ref()
                .map(|running| running.output_dir.clone())
        };
        if let Some(report) = finished {
            let should_open = !report.cancelled && report.processed > 0;
            self.report = Some(report);
            self.running = None;
            if should_open
                && let Some(dir) = output_dir
                && dir.is_dir()
            {
                open_folder(&dir);
            }
        }
    }

    fn sync_watermark(&mut self) {
        let Some(source) = &self.watermark_source else {
            return;
        };
        let needs_refresh = match &self.watermark_prepared {
            Some((white_key, _)) => *white_key != self.options.white_to_transparent,
            None => true,
        };
        if needs_refresh {
            let prepared = watermark::prepare_watermark(source, self.options.white_to_transparent);
            self.watermark_prepared = Some((self.options.white_to_transparent, Arc::new(prepared)));
        }
    }

    fn ensure_watermark_texture(&mut self, ctx: &egui::Context) {
        if self.watermark_texture.is_none()
            && let Some(source) = &self.watermark_source
        {
            self.watermark_texture = Some(texture_from_dynamic(ctx, "watermark-thumb", source, 56));
        }
    }

    fn update_preview(&mut self, ctx: &egui::Context) {
        if validate_subfolder(&self.options.subfolder).is_err() {
            self.preview = None;
            self.preview_list = None;
            return;
        }
        let Some(source_dir) = self.source_dir.clone() else {
            self.preview = None;
            self.preview_list = None;
            return;
        };

        let scan_key = PreviewScanKey {
            source: source_dir,
            recursive: self.options.recursive,
            subfolder: self.options.subfolder.trim().to_string(),
        };

        let scan_key_matches = self
            .preview_list
            .as_ref()
            .is_some_and(|list| list.scan_key == scan_key);
        if !scan_key_matches {
            self.preview = None;
            self.pending_preview = None;
            self.preview_error = None;
            self.preview_generation = self.preview_generation.wrapping_add(1);
            let jobs = match scan::collect_jobs(&scan_key.source, &self.options) {
                Ok(jobs) => jobs.into_iter().map(|job| job.input).collect::<Vec<_>>(),
                Err(error) => {
                    self.preview_list = Some(PreviewList {
                        scan_key,
                        jobs: Vec::new(),
                        index: 0,
                        error: Some(format!("Cannot read the folder: {error}")),
                        load_failed: true,
                        failed: Vec::new(),
                    });
                    return;
                }
            };
            let failed = vec![false; jobs.len()];
            self.preview_list = Some(PreviewList {
                scan_key,
                jobs,
                index: 0,
                error: None,
                load_failed: false,
                failed,
            });
        }

        let active_watermark = self.active_watermark();
        let watermark_image = active_watermark
            .as_ref()
            .map(|(image, _)| Arc::clone(image));
        let watermark_path = active_watermark.map(|(_, path)| path);

        let Some(list) = self.preview_list.as_mut() else {
            return;
        };
        if list.jobs.is_empty() {
            list.error = Some("No JPG files found to preview.".to_string());
            list.load_failed = true;
            self.preview = None;
            return;
        }
        if self.thumbnails.list_key.as_ref() != Some(&list.scan_key) {
            self.thumbnails.generation = self.thumbnails.generation.wrapping_add(1);
            self.thumbnails.list_key = Some(list.scan_key.clone());
            self.thumbnails.states = (0..list.jobs.len()).map(|_| ThumbState::Pending).collect();
            self.thumbnails.last_centered = None;
        }
        if list.index >= list.jobs.len() {
            list.index = 0;
        }
        let target = list.jobs[list.index].clone();

        let needs_reload = self.preview.as_ref().is_none_or(|preview| {
            preview.path != target || preview.base_exif_mode != self.options.exif_mode
        });

        if !needs_reload {
            let render_changed = self.preview.as_ref().is_some_and(|preview| {
                preview.options != self.options || preview.watermark_path != watermark_path
            });
            if render_changed {
                let Some(preview) = self.preview.as_mut() else {
                    return;
                };
                let rendered = compose_preview(
                    &preview.base,
                    watermark_image.as_deref(),
                    &self.options,
                    preview.original_width,
                    preview.original_height,
                );
                preview.estimated_bytes = estimate_jpeg_size(
                    &rendered,
                    &self.options,
                    preview.original_width,
                    preview.original_height,
                );
                preview.texture = texture_from_rgba(ctx, "preview", &rendered);
                preview.options = self.options.clone();
                preview.watermark_path = watermark_path;
            }
            return;
        }

        // Decode in a background thread; the UI shows the thumbnail meanwhile.
        if list.load_failed {
            return;
        }
        let request_key = (target.clone(), self.options.exif_mode);
        if self.pending_preview.as_ref() == Some(&request_key) {
            return;
        }
        self.pending_preview = Some(request_key);
        let _ = self.preview_worker.request_tx.send(PreviewRequest {
            generation: self.preview_generation,
            path: target,
            exif_mode: self.options.exif_mode,
        });
    }

    fn drain_preview_results(&mut self, ctx: &egui::Context) {
        while let Ok(result) = self.preview_worker.result_rx.try_recv() {
            if result.generation != self.preview_generation {
                continue;
            }
            if self.pending_preview.as_ref() == Some(&(result.path.clone(), result.exif_mode)) {
                self.pending_preview = None;
            }
            let current = self.preview_list.as_ref().and_then(|list| {
                list.jobs
                    .get(list.index)
                    .map(|path| (list.index, path.clone()))
            });
            let Some((index, current_path)) = current else {
                continue;
            };
            if result.path != current_path || result.exif_mode != self.options.exif_mode {
                continue;
            }

            match result.result {
                Ok(decoded) => {
                    let active_watermark = self.active_watermark();
                    let watermark_image = active_watermark
                        .as_ref()
                        .map(|(image, _)| Arc::clone(image));
                    let watermark_path = active_watermark.map(|(_, path)| path);
                    let rendered = compose_preview(
                        &decoded.base,
                        watermark_image.as_deref(),
                        &self.options,
                        decoded.original_width,
                        decoded.original_height,
                    );
                    let estimated_bytes = estimate_jpeg_size(
                        &rendered,
                        &self.options,
                        decoded.original_width,
                        decoded.original_height,
                    );
                    let texture = texture_from_rgba(ctx, "preview", &rendered);
                    self.preview = Some(Preview {
                        path: result.path,
                        base: decoded.base,
                        original_width: decoded.original_width,
                        original_height: decoded.original_height,
                        base_exif_mode: result.exif_mode,
                        options: self.options.clone(),
                        watermark_path,
                        estimated_bytes,
                        texture,
                    });
                    self.preview_error = None;
                    if let Some(list) = self.preview_list.as_mut() {
                        list.error = None;
                    }
                }
                Err(error) => {
                    self.preview_error = Some(format!("{}: {error}", result.path.display()));
                    self.preview = None;
                    if let Some(list) = self.preview_list.as_mut() {
                        if let Some(failed) = list.failed.get_mut(index) {
                            *failed = true;
                        }
                        list.error = self.preview_error.clone();
                        let len = list.jobs.len();
                        let next =
                            (1..len)
                                .map(|offset| (index + offset) % len)
                                .find(|candidate| {
                                    !list.failed.get(*candidate).copied().unwrap_or(true)
                                });
                        match next {
                            Some(next_index) => {
                                list.index = next_index;
                                list.load_failed = false;
                            }
                            None => list.load_failed = true,
                        }
                    }
                }
            }
        }
    }

    fn current_preview(&self) -> Option<&Preview> {
        let list = self.preview_list.as_ref()?;
        let target = list.jobs.get(list.index)?;
        let preview = self.preview.as_ref()?;
        if preview.path == *target && preview.base_exif_mode == self.options.exif_mode {
            Some(preview)
        } else {
            None
        }
    }

    fn active_watermark(&self) -> Option<(Arc<RgbaImage>, PathBuf)> {
        if !self.options.watermark_enabled {
            return None;
        }
        let (_, prepared) = self.watermark_prepared.as_ref()?;
        let path = self.watermark_path.clone()?;
        Some((Arc::clone(prepared), path))
    }

    /// Estimated output size of the previewed photo and its original size on
    /// disk, used to extrapolate the folder total before processing.
    fn preview_estimate(&self) -> Option<(u64, u64)> {
        if !self.options.compression_enabled {
            return None;
        }
        let preview = self.current_preview()?;
        let estimated = preview.estimated_bytes?;
        let original_size = std::fs::metadata(&preview.path).ok()?.len();
        if estimated == 0 || original_size == 0 {
            return None;
        }
        Some((estimated, original_size))
    }

    fn drain_thumbnails(&mut self, ctx: &egui::Context) {
        while let Ok(result) = self.thumbnail_worker.result_rx.try_recv() {
            if result.generation != self.thumbnails.generation {
                continue;
            }
            let Some(state) = self.thumbnails.states.get_mut(result.index) else {
                continue;
            };
            match result.image {
                Ok(raw) => {
                    let color = egui::ColorImage::from_rgba_unmultiplied(
                        [THUMB_EDGE as usize, THUMB_EDGE as usize],
                        &raw,
                    );
                    let texture = ctx.load_texture(
                        format!("thumb-{}", result.index),
                        color,
                        egui::TextureOptions::LINEAR,
                    );
                    *state = ThumbState::Ready(texture);
                }
                Err(_) => *state = ThumbState::Failed,
            }
        }
    }

    fn select_preview(&mut self, ctx: &egui::Context, index: usize) {
        let Some(list) = &mut self.preview_list else {
            return;
        };
        if index >= list.jobs.len() {
            return;
        }
        list.index = index;
        list.load_failed = false;
        list.error = None;
        ctx.request_repaint();
    }

    fn thumbnail_strip(&mut self, ui: &mut egui::Ui, current: usize, len: usize) {
        let ctx = ui.ctx().clone();
        let mut clicked = None;

        // Ask for the current photo's thumbnail first (used as preview placeholder).
        if matches!(
            self.thumbnails.states.get(current),
            Some(ThumbState::Pending)
        ) && let Some(path) = self
            .preview_list
            .as_ref()
            .and_then(|list| list.jobs.get(current))
        {
            if let Some(state) = self.thumbnails.states.get_mut(current) {
                *state = ThumbState::Loading;
            }
            let _ = self.thumbnail_worker.job_tx.send(ThumbnailRequest {
                generation: self.thumbnails.generation,
                index: current,
                path: path.clone(),
            });
        }

        egui::ScrollArea::horizontal()
            .id_salt("thumbnail-strip")
            .max_height(THUMB_STRIP_HEIGHT)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = THUMB_GAP;
                ui.horizontal(|ui| {
                    let mut current_rect = None;
                    for index in 0..len {
                        let (rect, response) = ui.allocate_exact_size(
                            egui::vec2(THUMB_DISPLAY, THUMB_DISPLAY),
                            egui::Sense::click(),
                        );
                        let visible = ui.is_rect_visible(rect);
                        if visible
                            && matches!(
                                self.thumbnails.states.get(index),
                                Some(ThumbState::Pending)
                            )
                            && let Some(path) = self
                                .preview_list
                                .as_ref()
                                .and_then(|list| list.jobs.get(index))
                        {
                            if let Some(state) = self.thumbnails.states.get_mut(index) {
                                *state = ThumbState::Loading;
                            }
                            let _ = self.thumbnail_worker.job_tx.send(ThumbnailRequest {
                                generation: self.thumbnails.generation,
                                index,
                                path: path.clone(),
                            });
                        }

                        let painter = ui.painter();
                        let background = Color32::from_rgb(34, 38, 43);
                        painter.rect_filled(rect, egui::CornerRadius::ZERO, background);
                        if let Some(ThumbState::Ready(texture)) = self.thumbnails.states.get(index)
                        {
                            painter.image(
                                texture.id(),
                                rect,
                                egui::Rect::from_min_max(
                                    egui::pos2(0.0, 0.0),
                                    egui::pos2(1.0, 1.0),
                                ),
                                Color32::WHITE,
                            );
                        }

                        let is_current = index == current;
                        let (stroke_color, stroke_width) = if is_current {
                            (COLOR_ACCENT, 2.0)
                        } else if response.hovered() {
                            (COLOR_LABEL, 1.0)
                        } else {
                            (Color32::from_rgb(64, 70, 78), 1.0)
                        };
                        painter.rect_stroke(
                            rect,
                            egui::CornerRadius::ZERO,
                            egui::Stroke::new(stroke_width, stroke_color),
                            egui::StrokeKind::Inside,
                        );

                        if response.clicked() {
                            clicked = Some(index);
                        }
                        if is_current {
                            current_rect = Some(rect);
                        }
                    }

                    if self.thumbnails.last_centered != Some(current)
                        && let Some(rect) = current_rect
                    {
                        ui.scroll_to_rect(rect, Some(egui::Align::Center));
                        self.thumbnails.last_centered = Some(current);
                    }
                });
            });

        if let Some(index) = clicked {
            self.select_preview(&ctx, index);
        }
    }

    fn step_preview(&mut self, ctx: &egui::Context, delta: isize) {
        let Some(list) = &mut self.preview_list else {
            return;
        };
        if list.jobs.is_empty() {
            return;
        }
        list.index = step_index(list.index, list.jobs.len(), delta);
        list.load_failed = false;
        list.error = None;
        ctx.request_repaint();
    }

    fn refresh_count(&mut self) {
        self.folder_stats = match &self.source_dir {
            None => None,
            Some(dir) => match validate_subfolder(&self.options.subfolder) {
                Err(error) => Some(Err(error)),
                Ok(()) => match scan::collect_jobs(dir, &self.options) {
                    Ok(jobs) => Some(Ok(FolderStats {
                        files: jobs.len(),
                        total_bytes: scan::total_bytes(&jobs),
                    })),
                    Err(error) => Some(Err(format!("Cannot read the folder: {error}"))),
                },
            },
        };
    }

    fn can_process(&self) -> bool {
        self.source_dir.is_some()
            && self.options.has_work()
            && validate_subfolder(&self.options.subfolder).is_ok()
            && (!self.options.watermark_enabled || self.active_watermark().is_some())
    }

    fn start_processing(&mut self) -> Result<(), String> {
        let source = self
            .source_dir
            .clone()
            .ok_or("Choose a source folder first.")?;
        validate_subfolder(&self.options.subfolder)?;
        if !self.options.has_work() {
            return Err("Enable at least one stage: Compression or Watermark.".to_string());
        }
        let watermark = if self.options.watermark_enabled {
            Some(
                self.active_watermark()
                    .map(|(watermark, _)| watermark)
                    .ok_or("Choose a watermark image first.")?,
            )
        } else {
            None
        };

        let jobs = scan::collect_jobs(&source, &self.options)
            .map_err(|error| format!("Cannot read the folder: {error}"))?;
        if jobs.is_empty() {
            return Err("No JPG files found in the selected folder.".to_string());
        }

        let total = jobs.len();
        let output_dir = source.join(self.options.subfolder.trim());
        let (sender, receiver) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        process::spawn(
            jobs,
            watermark,
            self.options.clone(),
            Arc::clone(&cancel),
            sender,
        );

        self.running = Some(Running {
            receiver,
            cancel,
            output_dir,
            done: 0,
            total,
            current: String::new(),
        });
        self.report = None;
        self.notice = None;
        Ok(())
    }

    fn choose_folder(&mut self) {
        let mut dialog =
            rfd::FileDialog::new().set_title("Choose the folder that contains your JPGs");
        if let Some(dir) = self.last_source_folder.as_ref().filter(|dir| dir.is_dir()) {
            dialog = dialog.set_directory(dir);
        }
        let Some(dir) = dialog.pick_folder() else {
            return;
        };
        self.last_source_folder = Some(dir.clone());
        self.source_dir = Some(dir);
        self.preview = None;
        self.preview_list = None;
        self.report = None;
        self.notice = None;
        self.refresh_count();
    }

    fn choose_watermark(&mut self, ctx: &egui::Context) {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Choose the watermark image")
            .add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp"]);
        if let Some(dir) = library::directory().filter(|dir| dir.is_dir()) {
            dialog = dialog.set_directory(dir);
        }
        let Some(path) = dialog.pick_file() else {
            return;
        };
        match library::import(&path) {
            Ok(copied) => {
                self.refresh_watermark_library(ctx);
                self.load_watermark_file(copied);
            }
            Err(error) => {
                self.notice = Some(Notice::error(format!(
                    "Could not copy the watermark to the library: {error}"
                )));
                self.load_watermark_file(path);
            }
        }
    }

    fn load_watermark_file(&mut self, path: PathBuf) {
        match image::open(&path) {
            Ok(image) => {
                self.watermark_path = Some(path);
                self.watermark_source = Some(image);
                self.watermark_prepared = None;
                self.watermark_texture = None;
                self.notice = None;
                self.sync_watermark();
            }
            Err(error) => {
                self.watermark_path = None;
                self.watermark_source = None;
                self.watermark_prepared = None;
                self.watermark_texture = None;
                self.preview = None;
                self.preview_list = None;
                self.notice = Some(Notice::error(format!(
                    "Could not load the watermark image: {error}"
                )));
            }
        }
    }

    fn refresh_watermark_library(&mut self, ctx: &egui::Context) {
        self.watermark_library = library::list()
            .into_iter()
            .map(|path| {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let texture = image::open(&path).ok().map(|image| {
                    texture_from_dynamic(ctx, &format!("watermark-library-{name}"), &image, 48)
                });
                WatermarkEntry {
                    path,
                    name,
                    texture,
                }
            })
            .collect();
    }

    fn remove_current_library_watermark(&mut self, ctx: &egui::Context) {
        let Some(path) = self.watermark_path.clone() else {
            return;
        };
        match library::remove(&path) {
            Ok(()) => {
                self.watermark_path = None;
                self.watermark_source = None;
                self.watermark_prepared = None;
                self.watermark_texture = None;
                self.refresh_watermark_library(ctx);
                self.notice = Some(Notice {
                    text: "Watermark removed from the library.".to_string(),
                    is_error: false,
                });
            }
            Err(error) => {
                self.notice = Some(Notice::error(format!(
                    "Could not remove the watermark: {error}"
                )));
            }
        }
    }

    fn library_watermark_name(&self) -> Option<String> {
        self.watermark_path.as_ref().and_then(|path| {
            if library::is_in_library(path) {
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            } else {
                None
            }
        })
    }

    fn persist_settings(&mut self, ctx: &egui::Context) {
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
            options: self.options.clone(),
            last_source_folder: self.last_source_folder.clone(),
            last_watermark: self.library_watermark_name(),
            window_size: window_size.or(self.saved_settings.window_size),
        };
        if current == self.saved_settings {
            return;
        }
        let content_changed = current.options != self.saved_settings.options
            || current.last_source_folder != self.saved_settings.last_source_folder
            || current.last_watermark != self.saved_settings.last_watermark;
        if content_changed || self.last_window_save.elapsed() >= Duration::from_millis(500) {
            current.save();
            self.saved_settings = current;
            self.last_window_save = Instant::now();
        }
    }

    fn source_section(&mut self, ui: &mut egui::Ui) {
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                section_icon_cell(ui, ICON_FOLDER, true);
                ui.label(section_title("Source folder"));
            });
            ui.horizontal(|ui| {
                if ui.button("Choose folder…").clicked() {
                    self.choose_folder();
                }
                match &self.source_dir {
                    Some(dir) => {
                        ui.label(dir.display().to_string());
                    }
                    None => {
                        ui.label(muted("No folder selected"));
                    }
                }
            });
            ui.horizontal(|ui| {
                let installed = integration::is_installed();
                let label = if installed {
                    "Remove from folder menu"
                } else {
                    "Add to folder menu"
                };
                if ui
                    .small_button(label)
                    .on_hover_text("Show 'Open with PhotoPress' when right-clicking folders")
                    .clicked()
                {
                    let result = if installed {
                        integration::uninstall()
                    } else {
                        integration::install()
                    };
                    match result {
                        Ok(()) => {
                            self.notice = Some(Notice {
                                text: if installed {
                                    "Removed from the folder menu.".to_string()
                                } else {
                                    "Added to the folder menu.".to_string()
                                },
                                is_error: false,
                            });
                        }
                        Err(error) => {
                            self.notice = Some(Notice::error(format!(
                                "Could not update the folder menu: {error:#}"
                            )));
                        }
                    }
                }
            });
            match &self.folder_stats {
                Some(Ok(stats)) if stats.files == 0 => {
                    ui.colored_label(Color32::from_rgb(230, 190, 90), "No JPG files found.");
                }
                Some(Ok(stats)) => {
                    ui.label(format!(
                        "{} JPG file(s) found — {}",
                        stats.files,
                        format_bytes(stats.total_bytes)
                    ));
                }
                Some(Err(error)) => {
                    ui.colored_label(Color32::from_rgb(230, 110, 110), error);
                }
                None => {}
            }
        });
    }

    fn compression_section(&mut self, ui: &mut egui::Ui) {
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                section_icon_cell(ui, ICON_COMPRESSION, self.options.compression_enabled);
                ui.checkbox(
                    &mut self.options.compression_enabled,
                    section_title("Compression"),
                );
            });
            if !self.options.compression_enabled {
                return;
            }
            ui.add_space(4.0);
            egui::Grid::new("compression-grid")
                .num_columns(2)
                .spacing([16.0, 8.0])
                .show(ui, |ui| {
                    ui.label(option_label("JPEG quality"));
                    ui.add(egui::Slider::new(&mut self.options.jpeg_quality, 1..=100));
                    ui.end_row();

                    ui.label(option_label("Estimated size"));
                    match self
                        .current_preview()
                        .and_then(|preview| preview.estimated_bytes)
                    {
                        Some(bytes) => {
                            ui.label(format!("≈ {}", format_bytes(bytes)))
                                .on_hover_text(
                                    "Approximate output JPEG size based on the selected photo.",
                                );
                        }
                        None => {
                            ui.label(RichText::new("—").weak());
                        }
                    }
                    ui.end_row();

                    ui.label(option_label("Resize"));
                    ui.checkbox(&mut self.options.resize_enabled, "Limit longest side");
                    ui.end_row();

                    if self.options.resize_enabled {
                        ui.label(option_label("Max side"));
                        ui.add(
                            egui::Slider::new(&mut self.options.max_side_px, 256..=8192)
                                .suffix(" px"),
                        );
                        ui.end_row();
                    }
                });
        });
    }

    fn watermark_section(&mut self, ui: &mut egui::Ui) {
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                section_icon_cell(ui, ICON_WATERMARK, self.options.watermark_enabled);
                ui.checkbox(
                    &mut self.options.watermark_enabled,
                    section_title("Watermark"),
                );
            });
            if !self.options.watermark_enabled {
                return;
            }
            ui.add_space(4.0);
            let mut remove_selected = false;
            ui.horizontal(|ui| {
                if ui.button("Choose image…").clicked() {
                    self.choose_watermark(ui.ctx());
                }
                match &self.watermark_path {
                    Some(path) => {
                        ui.label(
                            path.file_name()
                                .map(|name| name.to_string_lossy().into_owned())
                                .unwrap_or_else(|| path.display().to_string()),
                        );
                        if library::is_in_library(path)
                            && ui
                                .small_button("Remove")
                                .on_hover_text("Delete this watermark from the library")
                                .clicked()
                        {
                            remove_selected = true;
                        }
                    }
                    None => {
                        ui.label(muted("No watermark selected"));
                    }
                }
            });
            if remove_selected {
                self.remove_current_library_watermark(ui.ctx());
            }
            if let Some(texture) = &self.watermark_texture {
                ui.add(egui::Image::new(texture).max_height(56.0));
            }
            if !self.watermark_library.is_empty() {
                ui.add_space(2.0);
                ui.label(option_label("Saved watermarks"));
                self.watermark_gallery(ui);
            }
            ui.add_space(4.0);
            egui::Grid::new("watermark-grid")
                .num_columns(2)
                .spacing([16.0, 8.0])
                .show(ui, |ui| {
                    ui.label(option_label("Position"));
                    egui::ComboBox::from_id_salt("position")
                        .selected_text(self.options.position.label())
                        .show_ui(ui, |ui| {
                            for position in Position::ALL {
                                ui.selectable_value(
                                    &mut self.options.position,
                                    position,
                                    position.label(),
                                );
                            }
                        });
                    ui.end_row();

                    ui.label(option_label("Size mode"));
                    egui::ComboBox::from_id_salt("size-mode")
                        .selected_text(self.options.size_mode.label())
                        .show_ui(ui, |ui| {
                            for mode in SizeMode::ALL {
                                ui.selectable_value(
                                    &mut self.options.size_mode,
                                    mode,
                                    mode.label(),
                                );
                            }
                        });
                    ui.end_row();

                    ui.label(option_label("Size"));
                    match self.options.size_mode {
                        SizeMode::Percent => {
                            ui.add(
                                egui::Slider::new(&mut self.options.scale_pct, 5..=60)
                                    .suffix(" % of width"),
                            );
                        }
                        SizeMode::Pixels => {
                            ui.add(
                                egui::Slider::new(&mut self.options.scale_px, 8..=2000)
                                    .suffix(" px wide"),
                            );
                        }
                    }
                    ui.end_row();

                    ui.label(option_label("Opacity"));
                    ui.add(egui::Slider::new(&mut self.options.opacity_pct, 0..=100).suffix(" %"));
                    ui.end_row();

                    ui.label(option_label("White background"));
                    ui.checkbox(
                        &mut self.options.white_to_transparent,
                        "Make white transparent",
                    );
                    ui.end_row();
                });
        });
    }

    fn watermark_gallery(&mut self, ui: &mut egui::Ui) {
        let mut selected: Option<usize> = None;
        egui::ScrollArea::horizontal()
            .id_salt("watermark-gallery")
            .max_height(46.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for index in 0..self.watermark_library.len() {
                        let entry = &self.watermark_library[index];
                        let is_current = self.watermark_path.as_ref() == Some(&entry.path);
                        let (rect, response) =
                            ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::click());
                        let painter = ui.painter();
                        painter.rect_filled(
                            rect,
                            egui::CornerRadius::ZERO,
                            Color32::from_rgb(34, 38, 43),
                        );
                        if let Some(texture) = &entry.texture {
                            painter.image(
                                texture.id(),
                                rect.shrink(2.0),
                                egui::Rect::from_min_max(
                                    egui::pos2(0.0, 0.0),
                                    egui::pos2(1.0, 1.0),
                                ),
                                Color32::WHITE,
                            );
                        }
                        let (color, width) = if is_current {
                            (COLOR_ACCENT, 2.0)
                        } else if response.hovered() {
                            (COLOR_LABEL, 1.0)
                        } else {
                            (Color32::from_rgb(64, 70, 78), 1.0)
                        };
                        painter.rect_stroke(
                            rect,
                            egui::CornerRadius::ZERO,
                            egui::Stroke::new(width, color),
                            egui::StrokeKind::Inside,
                        );
                        if response.on_hover_text(&entry.name).clicked() {
                            selected = Some(index);
                        }
                    }
                });
            });
        if let Some(index) = selected
            && let Some(path) = self
                .watermark_library
                .get(index)
                .map(|entry| entry.path.clone())
        {
            self.load_watermark_file(path);
        }
    }

    fn output_section(&mut self, ui: &mut egui::Ui) {
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                section_icon_cell(ui, ICON_OUTPUT, true);
                ui.label(section_title("Output"));
            });
            let mut rescan = false;

            egui::Grid::new("output-grid")
                .num_columns(2)
                .spacing([16.0, 8.0])
                .show(ui, |ui| {
                    ui.label(option_label("Output subfolder"));
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut self.options.subfolder)
                                .desired_width(220.0),
                        )
                        .changed()
                    {
                        rescan = true;
                    }
                    ui.end_row();

                    ui.label(option_label("File names"));
                    egui::ComboBox::from_id_salt("naming")
                        .selected_text(self.options.naming.label())
                        .show_ui(ui, |ui| {
                            for naming in Naming::ALL {
                                ui.selectable_value(
                                    &mut self.options.naming,
                                    naming,
                                    naming.label(),
                                );
                            }
                        });
                    ui.end_row();

                    ui.label(option_label("Subfolders"));
                    if ui
                        .checkbox(&mut self.options.recursive, "Include subfolders")
                        .changed()
                    {
                        rescan = true;
                    }
                    ui.end_row();

                    ui.label(option_label("Metadata"));
                    egui::ComboBox::from_id_salt("exif")
                        .selected_text(self.options.exif_mode.label())
                        .show_ui(ui, |ui| {
                            for mode in ExifMode::ALL {
                                ui.selectable_value(
                                    &mut self.options.exif_mode,
                                    mode,
                                    mode.label(),
                                );
                            }
                        });
                    ui.end_row();

                    ui.label(option_label("Existing files"));
                    ui.checkbox(&mut self.options.overwrite, "Overwrite");
                    ui.end_row();
                });

            if let Err(error) = validate_subfolder(&self.options.subfolder) {
                ui.colored_label(Color32::from_rgb(230, 110, 110), error);
            }

            if rescan {
                self.refresh_count();
            }
        });
    }

    fn preview_section(&mut self, ui: &mut egui::Ui) {
        egui::Frame::group(ui.style())
            .fill(Color32::from_rgb(20, 22, 25))
            .show(ui, |ui| {
                let full_width = ui.available_width();
                let full_height = ui.available_height();
                ui.set_width(full_width);
                ui.set_min_height(full_height);

                let nav = self
                    .preview_list
                    .as_ref()
                    .map(|list| (list.index, list.jobs.len()))
                    .filter(|(_, len)| *len > 0);

                if let Some((index, len)) = nav {
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("→").on_hover_text("Next photo").clicked() {
                                self.step_preview(ui.ctx(), 1);
                            }
                            ui.label(format!("{} / {}", index + 1, len));
                            if ui.button("←").on_hover_text("Previous photo").clicked() {
                                self.step_preview(ui.ctx(), -1);
                            }
                            let strip_width = ui.available_width();
                            if strip_width > THUMB_DISPLAY {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(strip_width, THUMB_STRIP_HEIGHT),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        self.thumbnail_strip(ui, index, len);
                                    },
                                );
                            }
                        });
                    });
                }
                ui.add_space(4.0);

                const PREVIEW_FOOTER_HEIGHT: f32 = 22.0;
                let max_width = ui.available_width();
                let max_height = (ui.available_height() - PREVIEW_FOOTER_HEIGHT).max(80.0);
                let mut footer: Option<String> = None;

                if let Some(preview) = self.current_preview() {
                    let texture_size = preview.texture.resolution_vec2();
                    // Fill the container while keeping the photo's aspect ratio.
                    let scale = (max_width / texture_size.x).min(max_height / texture_size.y);
                    ui.add(
                        egui::Image::new(&preview.texture).fit_to_exact_size(texture_size * scale),
                    );
                    footer = Some(format!("{} — preview scaled down", preview.path.display()));
                } else if let Some(list) = self
                    .preview_list
                    .as_ref()
                    .filter(|list| !list.jobs.is_empty())
                {
                    let index = list.index.min(list.jobs.len() - 1);
                    if let Some(path) = list.jobs.get(index) {
                        let mut shown_thumbnail = false;
                        if let Some(ThumbState::Ready(texture)) = self.thumbnails.states.get(index)
                        {
                            let texture_size = texture.resolution_vec2();
                            let scale =
                                (max_width / texture_size.x).min(max_height / texture_size.y);
                            ui.add(
                                egui::Image::new(texture).fit_to_exact_size(texture_size * scale),
                            );
                            shown_thumbnail = true;
                        }
                        if !shown_thumbnail {
                            if let Some(error) = &self.preview_error {
                                ui.colored_label(Color32::from_rgb(230, 110, 110), error);
                            } else {
                                ui.label(muted("Loading preview…"));
                            }
                        }
                        footer = Some(format!("{} — loading…", path.display()));
                    }
                } else if let Some(error) = self
                    .preview_list
                    .as_ref()
                    .and_then(|list| list.error.as_deref())
                {
                    ui.colored_label(Color32::from_rgb(230, 110, 110), error);
                } else {
                    ui.label(
                        RichText::new("Choose a folder and a watermark image to see a preview.")
                            .weak(),
                    );
                }

                if let Some(text) = footer {
                    let spacer = (ui.available_height() - PREVIEW_FOOTER_HEIGHT).max(0.0);
                    ui.add_space(spacer);
                    ui.label(RichText::new(text).weak());
                }
            });
    }

    fn action_section(&mut self, ui: &mut egui::Ui) {
        let can_process = self.can_process();
        let running = self.running.is_some();

        let stats_text = self
            .folder_stats
            .as_ref()
            .and_then(|result| result.as_ref().ok())
            .filter(|stats| stats.files > 0)
            .map(|stats| {
                if let Some(report) = &self.report
                    && report.processed > 0
                {
                    let mut text = format!(
                        "{} files · {} → {}",
                        report.processed,
                        format_bytes(report.input_bytes),
                        format_bytes(report.output_bytes)
                    );
                    if report.input_bytes > 0 {
                        text.push_str(&percent_change(report.output_bytes, report.input_bytes));
                    }
                    text
                } else {
                    let mut text = format!(
                        "{} files · {}",
                        stats.files,
                        format_bytes(stats.total_bytes)
                    );
                    if let Some((estimated, original_size)) = self.preview_estimate() {
                        let estimated_total =
                            estimate_folder_output(stats.total_bytes, original_size, estimated);
                        text.push_str(&format!(" → ≈ {} estimated", format_bytes(estimated_total)));
                        text.push_str(&percent_change(estimated_total, stats.total_bytes));
                    }
                    text
                }
            });

        let ready = can_process && !running;

        ui.horizontal(|ui| {
            let button = if ready {
                egui::Button::new(
                    RichText::new("Export Now")
                        .size(FONT_BODY)
                        .strong()
                        .color(COLOR_ON_ACCENT),
                )
                .fill(COLOR_ACCENT)
            } else {
                egui::Button::new(RichText::new("Export Now").size(FONT_BODY).strong())
            };
            if ui.add_enabled(ready, button).clicked()
                && let Err(error) = self.start_processing()
            {
                self.notice = Some(Notice::error(error));
            }
            if running
                && ui.button("Cancel").clicked()
                && let Some(job) = &self.running
            {
                job.cancel.store(true, Ordering::Relaxed);
            }
            if let Some(text) = stats_text {
                ui.separator();
                ui.label(text);
            }
        });

        if let Some(running) = &self.running {
            let fraction = if running.total == 0 {
                0.0
            } else {
                running.done as f32 / running.total as f32
            };
            ui.add(
                egui::ProgressBar::new(fraction)
                    .show_percentage()
                    .animate(true),
            );
            ui.label(format!(
                "{}/{}  {}",
                running.done, running.total, running.current
            ));
        }

        if let Some(notice) = &self.notice {
            let color = if notice.is_error {
                Color32::from_rgb(230, 110, 110)
            } else {
                Color32::from_rgb(120, 200, 120)
            };
            ui.colored_label(color, &notice.text);
        }
    }

    fn report_section(&mut self, ui: &mut egui::Ui) {
        let Some(report) = &self.report else {
            return;
        };
        ui.separator();
        ui.label(RichText::new("Last run").strong());
        if report.cancelled {
            ui.label(format!(
                "Cancelled after {} of {} file(s): {} processed, {} skipped, {} failed.",
                report.processed + report.skipped + report.failed,
                report.total,
                report.processed,
                report.skipped,
                report.failed
            ));
        } else {
            ui.label(format!(
                "Finished in {:.1} s: {} processed, {} skipped, {} failed.",
                report.elapsed.as_secs_f32(),
                report.processed,
                report.skipped,
                report.failed
            ));
        }
        if !report.errors.is_empty() {
            egui::CollapsingHeader::new(format!("Errors ({})", report.errors.len())).show(
                ui,
                |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(120.0)
                        .show(ui, |ui| {
                            for (path, error) in &report.errors {
                                ui.label(format!("{}: {error}", path.display()));
                            }
                        });
                },
            );
        }
    }
}

impl eframe::App for PhotoPressApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drain_messages();
        self.sync_watermark();
        self.ensure_watermark_texture(&ctx);
        self.drain_preview_results(&ctx);
        self.update_preview(&ctx);
        self.drain_thumbnails(&ctx);

        egui::Panel::bottom("status-panel")
            .resizable(false)
            .show(ui, |ui| {
                self.action_section(ui);
                self.report_section(ui);
            });

        egui::CentralPanel::default().show(ui, |ui| {
            ui.columns(2, |columns| {
                egui::ScrollArea::vertical()
                    .id_salt("settings-scroll")
                    .auto_shrink([false, false])
                    .show(&mut columns[0], |ui| {
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if let Some(icon) = &self.icon_texture {
                                ui.add(
                                    egui::Image::new(icon)
                                        .fit_to_exact_size(egui::vec2(36.0, 36.0)),
                                );
                            }
                            ui.label(
                                RichText::new("PhotoPress")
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
                        self.compression_section(ui);
                        ui.add_space(10.0);
                        self.watermark_section(ui);
                        ui.add_space(10.0);
                        self.output_section(ui);
                        ui.add_space(8.0);
                    });

                self.preview_section(&mut columns[1]);
            });
        });

        self.persist_settings(&ctx);

        if self.running.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn on_exit(&mut self) {
        let settings = Settings {
            options: self.options.clone(),
            last_source_folder: self.last_source_folder.clone(),
            last_watermark: self.library_watermark_name(),
            window_size: self.saved_settings.window_size,
        };
        settings.save();
    }
}

fn load_preview_base(
    path: &std::path::Path,
    exif_mode: ExifMode,
) -> Result<(DynamicImage, u32, u32), String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let image = process::decode_upright(&bytes, exif_mode).map_err(|error| format!("{error:#}"))?;
    let original_width = image.width();
    let original_height = image.height();
    let (width, height) = (image.width(), image.height());
    let longest_edge = width.max(height);
    if longest_edge <= MAX_PREVIEW_EDGE {
        return Ok((image, original_width, original_height));
    }
    let scale = f64::from(MAX_PREVIEW_EDGE) / f64::from(longest_edge);
    let new_width = (f64::from(width) * scale).round().max(1.0) as u32;
    let new_height = (f64::from(height) * scale).round().max(1.0) as u32;
    let resized = image.resize_exact(new_width, new_height, image::imageops::FilterType::Triangle);
    Ok((resized, original_width, original_height))
}

/// Renders the preview image for the currently enabled stages.
fn compose_preview(
    base: &DynamicImage,
    watermark_image: Option<&RgbaImage>,
    options: &Options,
    original_width: u32,
    original_height: u32,
) -> RgbaImage {
    let Some(watermark_image) = watermark_image.filter(|_| options.watermark_enabled) else {
        return base.to_rgba8();
    };
    let size = preview_watermark_size(options, base.width(), original_width, original_height);
    watermark::render(
        base,
        watermark_image,
        options.position,
        size,
        options.opacity_pct,
    )
}

/// Fixed-pixel sizes must shrink with the downscaled preview, relative to the
/// final (possibly resized) output, so the preview matches the real result.
fn preview_watermark_size(
    options: &Options,
    preview_width: u32,
    original_width: u32,
    original_height: u32,
) -> WatermarkSize {
    match options.watermark_size() {
        WatermarkSize::Percent(pct) => WatermarkSize::Percent(pct),
        WatermarkSize::Pixels(px) => {
            let (final_width, _) = options.resized_dimensions(original_width, original_height);
            let ratio = f64::from(preview_width) / f64::from(final_width.max(1));
            let scaled = (f64::from(px) * ratio).round().max(1.0) as u32;
            WatermarkSize::Pixels(scaled)
        }
    }
}

fn estimate_jpeg_size(
    rendered: &RgbaImage,
    options: &Options,
    original_width: u32,
    original_height: u32,
) -> Option<u64> {
    if !options.compression_enabled {
        return None;
    }
    // Encode a small sample for speed and scale the result to the final
    // resolution; JPEG size grows roughly with the pixel count.
    const SAMPLE_EDGE: u32 = 400;
    let longest = rendered.width().max(rendered.height());
    let sample = if longest > SAMPLE_EDGE {
        let scale = f64::from(SAMPLE_EDGE) / f64::from(longest);
        let width = (f64::from(rendered.width()) * scale).round().max(1.0) as u32;
        let height = (f64::from(rendered.height()) * scale).round().max(1.0) as u32;
        image::imageops::resize(
            rendered,
            width,
            height,
            image::imageops::FilterType::Triangle,
        )
    } else {
        rendered.clone()
    };

    let encoded = encode::encode_jpeg(&sample, options.effective_jpeg_quality()).ok()?;
    let (final_width, final_height) = options.resized_dimensions(original_width, original_height);
    let sample_pixels = u64::from(sample.width()) * u64::from(sample.height());
    let final_pixels = u64::from(final_width) * u64::from(final_height);
    Some(encoded.len() as u64 * final_pixels / sample_pixels.max(1))
}

pub const APP_ICON_PNG: &[u8] = include_bytes!("../../assets/icon.png");

/// RGBA icon for the OS window/dock, decoded from the embedded PNG.
pub fn window_icon() -> Option<egui::IconData> {
    let image = image::load_from_memory(APP_ICON_PNG).ok()?;
    let resized = image
        .resize_exact(256, 256, image::imageops::FilterType::Lanczos3)
        .to_rgba8();
    Some(egui::IconData {
        rgba: resized.into_raw(),
        width: 256,
        height: 256,
    })
}

/// Sets the application icon for the running OS where winit's window icon is
/// not applicable (macOS uses the dock icon instead).
pub fn install_platform_icon() {
    #[cfg(target_os = "macos")]
    {
        use objc2::AnyThread;
        use objc2::MainThreadMarker;
        use objc2_app_kit::{NSApplication, NSImage};
        use objc2_foundation::NSData;

        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let data = NSData::with_bytes(APP_ICON_PNG);
        let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) else {
            return;
        };
        let app = NSApplication::sharedApplication(mtm);
        // SAFETY: called on the main thread with a valid NSImage.
        unsafe {
            app.setApplicationIconImage(Some(&image));
        }
    }
}

fn load_icon_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    let image = image::load_from_memory(APP_ICON_PNG).ok()?;
    let rgba = image.thumbnail(64, 64).to_rgba8();
    Some(texture_from_rgba(ctx, "app-icon", &rgba))
}

/// Fixed-width cell so every section icon sits on the same vertical line.
fn section_icon_cell(ui: &mut egui::Ui, glyph: &str, active: bool) {
    ui.add_sized(
        [SECTION_ICON_COLUMN, SECTION_HEADER_HEIGHT],
        egui::Label::new(section_icon(glyph, active)),
    );
}

fn section_icon(glyph: &str, active: bool) -> RichText {
    RichText::new(glyph)
        .font(egui::FontId::new(
            FONT_SECTION_ICON,
            egui::FontFamily::Name("icons".into()),
        ))
        .color(if active { COLOR_ACCENT } else { COLOR_MUTED })
}

fn section_title(text: &str) -> RichText {
    RichText::new(text)
        .size(FONT_SECTION)
        .strong()
        .color(COLOR_SECTION)
}

fn option_label(text: &str) -> RichText {
    RichText::new(text).size(FONT_BODY).color(COLOR_LABEL)
}

fn muted(text: &str) -> RichText {
    RichText::new(text).size(FONT_BODY).color(COLOR_MUTED)
}

fn configure_appearance(ctx: &egui::Context) {
    configure_fonts(ctx);
    ctx.set_theme(egui::ThemePreference::Dark);

    ctx.all_styles_mut(|style| {
        style.spacing.button_padding = egui::vec2(14.0, 7.0);
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.text_styles = [
            (
                egui::TextStyle::Heading,
                egui::FontId::new(FONT_TITLE, egui::FontFamily::Proportional),
            ),
            (
                egui::TextStyle::Body,
                egui::FontId::new(FONT_BODY, egui::FontFamily::Proportional),
            ),
            (
                egui::TextStyle::Button,
                egui::FontId::new(FONT_BODY, egui::FontFamily::Proportional),
            ),
            (
                egui::TextStyle::Small,
                egui::FontId::new(10.0, egui::FontFamily::Proportional),
            ),
            (
                egui::TextStyle::Monospace,
                egui::FontId::new(FONT_BODY, egui::FontFamily::Monospace),
            ),
        ]
        .into();
        style.visuals.weak_text_color = Some(COLOR_MUTED);

        let border = Color32::from_rgb(96, 104, 114);
        let accent = COLOR_ACCENT;
        let background = Color32::from_rgb(28, 31, 35);
        let surface = Color32::from_rgb(42, 46, 51);
        let surface_hover = Color32::from_rgb(56, 61, 68);
        let surface_active = Color32::from_rgb(70, 76, 84);
        let text = Color32::from_rgb(226, 229, 233);

        let visuals = &mut style.visuals;
        visuals.panel_fill = background;
        visuals.window_corner_radius = egui::CornerRadius::ZERO;
        visuals.menu_corner_radius = egui::CornerRadius::ZERO;

        for widget in [
            &mut visuals.widgets.noninteractive,
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
            &mut visuals.widgets.open,
        ] {
            widget.corner_radius = egui::CornerRadius::ZERO;
            widget.expansion = 0.0;
        }

        visuals.widgets.noninteractive.bg_fill = background;
        visuals.widgets.noninteractive.weak_bg_fill = background;
        visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, border);
        visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, text);

        visuals.widgets.inactive.bg_fill = surface;
        visuals.widgets.inactive.weak_bg_fill = surface;
        visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, border);
        visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, text);

        visuals.widgets.hovered.bg_fill = surface_hover;
        visuals.widgets.hovered.weak_bg_fill = surface_hover;
        visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, accent);
        visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, text);

        visuals.widgets.active.bg_fill = surface_active;
        visuals.widgets.active.weak_bg_fill = surface_active;
        visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0, accent);
        visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0, text);

        visuals.widgets.open.bg_fill = surface_hover;
        visuals.widgets.open.weak_bg_fill = surface_hover;
        visuals.widgets.open.bg_stroke = egui::Stroke::new(1.0, accent);
        visuals.widgets.open.fg_stroke = egui::Stroke::new(1.0, text);

        visuals.selection.bg_fill = Color32::from_rgb(88, 74, 40);
        visuals.selection.stroke = egui::Stroke::new(1.0, accent);
    });
}

fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "jetbrains_mono".to_owned(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../../assets/fonts/JetBrainsMono-Regular.ttf"
        ))),
    );
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, "jetbrains_mono".to_owned());
    }
    fonts.font_data.insert(
        "lucide_icons".to_owned(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../../assets/fonts/lucide-icons.ttf"
        ))),
    );
    fonts.families.insert(
        egui::FontFamily::Name("icons".into()),
        vec!["lucide_icons".to_owned()],
    );
    ctx.set_fonts(fonts);
}

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    let value = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if value < MB {
        format!("{:.1} KB", value / KB)
    } else {
        format!("{:.2} MB", value / MB)
    }
}

fn percent_change(new_bytes: u64, old_bytes: u64) -> String {
    if old_bytes == 0 {
        return String::new();
    }
    let pct = (new_bytes as f64 / old_bytes as f64 - 1.0) * 100.0;
    if pct <= 0.0 {
        format!(" (-{:.0}%)", -pct)
    } else {
        format!(" (+{:.0}%)", pct)
    }
}

/// Extrapolates the whole folder's output weight from the compression ratio
/// observed on the reference (previewed) photo.
fn estimate_folder_output(
    total_bytes: u64,
    sample_original_bytes: u64,
    sample_estimated_bytes: u64,
) -> u64 {
    if sample_original_bytes == 0 {
        return total_bytes;
    }
    (u128::from(total_bytes) * u128::from(sample_estimated_bytes)
        / u128::from(sample_original_bytes)) as u64
}

fn open_folder(path: &std::path::Path) {
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(target_os = "windows")]
    let mut command = std::process::Command::new("explorer");
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = std::process::Command::new("xdg-open");
    let _ = command.arg(path).spawn();
}

fn texture_from_rgba(ctx: &egui::Context, name: &str, image: &RgbaImage) -> TextureHandle {
    let color = egui::ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    );
    ctx.load_texture(name, color, egui::TextureOptions::LINEAR)
}

fn texture_from_dynamic(
    ctx: &egui::Context,
    name: &str,
    image: &DynamicImage,
    max_edge: u32,
) -> TextureHandle {
    let thumbnail = image.thumbnail(max_edge, max_edge).to_rgba8();
    texture_from_rgba(ctx, name, &thumbnail)
}

fn step_index(index: usize, len: usize, delta: isize) -> usize {
    if len == 0 {
        return 0;
    }
    (index as isize + delta).rem_euclid(len as isize) as usize
}

#[cfg(test)]
mod tests {
    use super::{
        Options, SizeMode, WatermarkSize, estimate_folder_output, estimate_jpeg_size, format_bytes,
        percent_change, preview_watermark_size, step_index,
    };
    use crate::core::encode;
    use image::{Rgba, RgbaImage};

    #[test]
    fn step_index_wraps_in_both_directions() {
        assert_eq!(step_index(0, 3, 1), 1);
        assert_eq!(step_index(2, 3, 1), 0);
        assert_eq!(step_index(0, 3, -1), 2);
        assert_eq!(step_index(1, 3, -1), 0);
        assert_eq!(step_index(5, 0, 1), 0);
    }

    #[test]
    fn fixed_pixels_scale_with_the_downscaled_preview() {
        let options = Options {
            size_mode: SizeMode::Pixels,
            scale_px: 200,
            ..Options::default()
        };
        assert_eq!(
            preview_watermark_size(&options, 1100, 5500, 3667),
            WatermarkSize::Pixels(40)
        );
    }

    #[test]
    fn fixed_pixels_account_for_the_resize_stage() {
        let options = Options {
            size_mode: SizeMode::Pixels,
            scale_px: 200,
            resize_enabled: true,
            max_side_px: 2000,
            ..Options::default()
        };
        // Final width is 2000px, so 200px is 10% of the output; on an 1100px
        // preview that is 110px.
        assert_eq!(
            preview_watermark_size(&options, 1100, 5500, 3667),
            WatermarkSize::Pixels(110)
        );
    }

    #[test]
    fn percentage_size_is_unchanged_in_the_preview() {
        let options = Options::default();
        assert_eq!(
            preview_watermark_size(&options, 1100, 5500, 3667),
            WatermarkSize::Percent(20)
        );
    }

    #[test]
    fn estimate_matches_encoding_when_sample_is_full_size() {
        let image = RgbaImage::from_pixel(60, 40, Rgba([90, 120, 150, 255]));
        let options = Options::default();
        let encoded = encode::encode_jpeg(&image, options.effective_jpeg_quality())
            .unwrap()
            .len() as u64;
        assert_eq!(estimate_jpeg_size(&image, &options, 60, 40), Some(encoded));
    }

    #[test]
    fn estimate_scales_with_the_final_pixel_count() {
        let image = RgbaImage::from_pixel(60, 40, Rgba([90, 120, 150, 255]));
        let options = Options::default();
        let base = estimate_jpeg_size(&image, &options, 60, 40).unwrap();
        let scaled = estimate_jpeg_size(&image, &options, 120, 80).unwrap();
        assert_eq!(scaled, base * 4);

        let resized = Options {
            resize_enabled: true,
            max_side_px: 120,
            ..Options::default()
        };
        assert_eq!(estimate_jpeg_size(&image, &resized, 60, 40), Some(base));
    }

    #[test]
    fn estimate_is_absent_when_compression_is_disabled() {
        let image = RgbaImage::from_pixel(10, 10, Rgba([0, 0, 0, 255]));
        let options = Options {
            compression_enabled: false,
            watermark_enabled: true,
            ..Options::default()
        };
        assert_eq!(estimate_jpeg_size(&image, &options, 10, 10), None);
    }

    #[test]
    fn byte_formatting_is_human_readable() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(5 * 1024 * 1024 / 2), "2.50 MB");
    }

    #[test]
    fn folder_output_estimate_scales_with_the_reference_ratio() {
        assert_eq!(estimate_folder_output(1000, 100, 25), 250);
        assert_eq!(estimate_folder_output(1000, 0, 25), 1000);
        assert_eq!(
            estimate_folder_output(u64::MAX, 3, 2),
            (u64::MAX as u128 * 2 / 3) as u64
        );
    }

    #[test]
    fn percent_change_formats_savings_and_growth() {
        assert_eq!(percent_change(75, 100), " (-25%)");
        assert_eq!(percent_change(125, 100), " (+25%)");
        assert_eq!(percent_change(100, 0), "");
    }
}
