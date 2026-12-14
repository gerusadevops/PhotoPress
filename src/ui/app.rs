use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use eframe::egui::{self, Color32, RichText, TextureHandle};
use image::{DynamicImage, RgbaImage};

use crate::core::options::{
    ExifMode, Naming, Options, Position, SizeMode, WatermarkSize, validate_subfolder,
};
use crate::core::process::{self, Message, Report};
use crate::core::scan;
use crate::core::watermark;

const MAX_PREVIEW_EDGE: u32 = 1100;

pub struct PixelManagerApp {
    source_dir: Option<PathBuf>,
    watermark_path: Option<PathBuf>,
    watermark_source: Option<DynamicImage>,
    watermark_prepared: Option<(bool, Arc<RgbaImage>)>,
    watermark_texture: Option<TextureHandle>,
    options: Options,
    found_count: Option<Result<usize, String>>,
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
    base_exif_mode: ExifMode,
    options: Options,
    texture: TextureHandle,
}

struct PreviewList {
    scan_key: PreviewScanKey,
    jobs: Vec<PathBuf>,
    index: usize,
    error: Option<String>,
    load_failed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreviewScanKey {
    source: PathBuf,
    recursive: bool,
    subfolder: String,
    watermark: PathBuf,
}

struct Running {
    receiver: Receiver<Message>,
    cancel: Arc<AtomicBool>,
    done: usize,
    total: usize,
    current: String,
}

struct Notice {
    text: String,
    is_error: bool,
}

impl Notice {
    fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: true,
        }
    }
}

impl PixelManagerApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        Self {
            source_dir: None,
            watermark_path: None,
            watermark_source: None,
            watermark_prepared: None,
            watermark_texture: None,
            options: Options::default(),
            found_count: None,
            preview: None,
            preview_list: None,
            running: None,
            report: None,
            notice: None,
        }
    }

    fn drain_messages(&mut self) {
        let mut finished = None;
        {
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
        }
        if let Some(report) = finished {
            self.report = Some(report);
            self.running = None;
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

        let Some(watermark) = self
            .watermark_prepared
            .as_ref()
            .map(|(_, watermark)| Arc::clone(watermark))
        else {
            self.preview = None;
            self.preview_list = None;
            return;
        };
        let (Some(source_dir), Some(watermark_path)) =
            (self.source_dir.clone(), self.watermark_path.clone())
        else {
            self.preview = None;
            self.preview_list = None;
            return;
        };

        let scan_key = PreviewScanKey {
            source: source_dir,
            recursive: self.options.recursive,
            subfolder: self.options.subfolder.trim().to_string(),
            watermark: watermark_path,
        };

        let scan_key_matches = self
            .preview_list
            .as_ref()
            .is_some_and(|list| list.scan_key == scan_key);
        if !scan_key_matches {
            let jobs = match scan::collect_jobs(&scan_key.source, &self.options) {
                Ok(jobs) => jobs.into_iter().map(|job| job.input).collect::<Vec<_>>(),
                Err(error) => {
                    self.preview = None;
                    self.preview_list = Some(PreviewList {
                        scan_key,
                        jobs: Vec::new(),
                        index: 0,
                        error: Some(format!("Cannot read the folder: {error}")),
                        load_failed: true,
                    });
                    return;
                }
            };
            // Keep showing the same photo when only the watermark changed.
            let index = self
                .preview
                .as_ref()
                .and_then(|preview| jobs.iter().position(|path| *path == preview.path))
                .unwrap_or(0);
            self.preview = None;
            self.preview_list = Some(PreviewList {
                scan_key,
                jobs,
                index,
                error: None,
                load_failed: false,
            });
        }

        let Some(list) = self.preview_list.as_mut() else {
            return;
        };
        if list.jobs.is_empty() {
            list.error = Some("No JPG files found to preview.".to_string());
            list.load_failed = true;
            self.preview = None;
            return;
        }
        if list.index >= list.jobs.len() {
            list.index = 0;
        }
        let target = list.jobs[list.index].clone();

        let needs_reload = self.preview.as_ref().is_none_or(|preview| {
            preview.path != target || preview.base_exif_mode != self.options.exif_mode
        });

        if !needs_reload {
            let base_width = self
                .preview
                .as_ref()
                .map_or(1, |preview| preview.base.width());
            let original_width = self
                .preview
                .as_ref()
                .map_or(1, |preview| preview.original_width);
            let size = preview_watermark_size(&self.options, base_width, original_width);
            if let Some(preview) = self.preview.as_mut()
                && preview.options != self.options
            {
                let rendered = watermark::render(
                    &preview.base,
                    &watermark,
                    self.options.position,
                    size,
                    self.options.opacity_pct,
                );
                preview.texture = texture_from_rgba(ctx, "preview", &rendered);
                preview.options = self.options.clone();
            }
            return;
        }

        // Avoid retrying a list where every file failed to decode.
        if list.load_failed {
            return;
        }

        let len = list.jobs.len();
        let start = list.index;
        let mut last_error = None;
        for offset in 0..len {
            let index = (start + offset) % len;
            let path = list.jobs[index].clone();
            match load_preview_base(&path, self.options.exif_mode) {
                Ok((base, original_width)) => {
                    let size = preview_watermark_size(&self.options, base.width(), original_width);
                    let rendered = watermark::render(
                        &base,
                        &watermark,
                        self.options.position,
                        size,
                        self.options.opacity_pct,
                    );
                    let texture = texture_from_rgba(ctx, "preview", &rendered);
                    list.index = index;
                    list.error = None;
                    list.load_failed = false;
                    self.preview = Some(Preview {
                        path,
                        base,
                        original_width,
                        base_exif_mode: self.options.exif_mode,
                        options: self.options.clone(),
                        texture,
                    });
                    return;
                }
                Err(error) => {
                    last_error = Some(format!("{}: {error}", path.display()));
                }
            }
        }

        list.error = last_error;
        list.load_failed = true;
        self.preview = None;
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
        self.found_count = match &self.source_dir {
            None => None,
            Some(dir) => match validate_subfolder(&self.options.subfolder) {
                Err(error) => Some(Err(error)),
                Ok(()) => match scan::collect_jobs(dir, &self.options) {
                    Ok(jobs) => Some(Ok(jobs.len())),
                    Err(error) => Some(Err(format!("Cannot read the folder: {error}"))),
                },
            },
        };
    }

    fn can_process(&self) -> bool {
        self.source_dir.is_some()
            && self.watermark_prepared.is_some()
            && validate_subfolder(&self.options.subfolder).is_ok()
    }

    fn start_processing(&mut self) -> Result<(), String> {
        let source = self
            .source_dir
            .clone()
            .ok_or("Choose a source folder first.")?;
        validate_subfolder(&self.options.subfolder)?;
        let watermark = self
            .watermark_prepared
            .as_ref()
            .map(|(_, watermark)| Arc::clone(watermark))
            .ok_or("Choose a watermark image first.")?;

        let jobs = scan::collect_jobs(&source, &self.options)
            .map_err(|error| format!("Cannot read the folder: {error}"))?;
        if jobs.is_empty() {
            return Err("No JPG files found in the selected folder.".to_string());
        }

        let total = jobs.len();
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
            done: 0,
            total,
            current: String::new(),
        });
        self.report = None;
        self.notice = None;
        Ok(())
    }

    fn choose_folder(&mut self) {
        let Some(dir) = rfd::FileDialog::new()
            .set_title("Choose the folder that contains your JPGs")
            .pick_folder()
        else {
            return;
        };
        self.source_dir = Some(dir);
        self.preview = None;
        self.preview_list = None;
        self.report = None;
        self.notice = None;
        self.refresh_count();
    }

    fn choose_watermark(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Choose the watermark image")
            .add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp"])
            .pick_file()
        else {
            return;
        };
        match image::open(&path) {
            Ok(image) => {
                self.watermark_path = Some(path);
                self.watermark_source = Some(image);
                self.watermark_prepared = None;
                self.watermark_texture = None;
                self.preview_list = None;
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

    fn source_section(&mut self, ui: &mut egui::Ui) {
        ui.group(|ui| {
            ui.label(RichText::new("1. Source folder").strong());
            ui.horizontal(|ui| {
                if ui.button("Choose folder…").clicked() {
                    self.choose_folder();
                }
                match &self.source_dir {
                    Some(dir) => {
                        ui.label(dir.display().to_string());
                    }
                    None => {
                        ui.label(RichText::new("No folder selected").weak());
                    }
                }
            });
            match &self.found_count {
                Some(Ok(0)) => {
                    ui.colored_label(Color32::from_rgb(230, 190, 90), "No JPG files found.");
                }
                Some(Ok(count)) => {
                    ui.label(format!("{count} JPG file(s) found."));
                }
                Some(Err(error)) => {
                    ui.colored_label(Color32::from_rgb(230, 110, 110), error);
                }
                None => {}
            }
        });
    }

    fn watermark_section(&mut self, ui: &mut egui::Ui) {
        ui.group(|ui| {
            ui.label(RichText::new("2. Watermark image").strong());
            ui.horizontal(|ui| {
                if ui.button("Choose image…").clicked() {
                    self.choose_watermark();
                }
                match &self.watermark_path {
                    Some(path) => {
                        ui.label(
                            path.file_name()
                                .map(|name| name.to_string_lossy().into_owned())
                                .unwrap_or_else(|| path.display().to_string()),
                        );
                    }
                    None => {
                        ui.label(RichText::new("No watermark selected").weak());
                    }
                }
            });
            if let Some(texture) = &self.watermark_texture {
                ui.add(egui::Image::new(texture).max_height(56.0));
            }
        });
    }

    fn options_section(&mut self, ui: &mut egui::Ui) {
        ui.group(|ui| {
            ui.label(RichText::new("3. Options").strong());
            let mut rescan = false;

            egui::Grid::new("options-grid")
                .num_columns(2)
                .spacing([16.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Position");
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

                    ui.label("Size mode");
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

                    ui.label("Size");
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

                    ui.label("Opacity");
                    ui.add(egui::Slider::new(&mut self.options.opacity_pct, 0..=100).suffix(" %"));
                    ui.end_row();

                    ui.label("White background");
                    ui.checkbox(
                        &mut self.options.white_to_transparent,
                        "Make white transparent",
                    );
                    ui.end_row();

                    ui.label("Output subfolder");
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

                    ui.label("File names");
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

                    ui.label("Subfolders");
                    if ui
                        .checkbox(&mut self.options.recursive, "Include subfolders")
                        .changed()
                    {
                        rescan = true;
                    }
                    ui.end_row();

                    ui.label("JPEG quality");
                    ui.add(egui::Slider::new(&mut self.options.jpeg_quality, 1..=100));
                    ui.end_row();

                    ui.label("Metadata");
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

                    ui.label("Existing files");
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
        ui.group(|ui| {
            let full_width = ui.available_width();
            let full_height = ui.available_height();
            ui.set_width(full_width);
            ui.set_min_height(full_height);

            let nav = self
                .preview_list
                .as_ref()
                .map(|list| (list.index, list.jobs.len()))
                .filter(|(_, len)| *len > 0);

            ui.horizontal(|ui| {
                ui.label(RichText::new("Preview").strong());
                if let Some((index, len)) = nav {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("→").on_hover_text("Next photo").clicked() {
                            self.step_preview(ui.ctx(), 1);
                        }
                        ui.label(format!("{} / {}", index + 1, len));
                        if ui.button("←").on_hover_text("Previous photo").clicked() {
                            self.step_preview(ui.ctx(), -1);
                        }
                    });
                }
            });
            ui.add_space(4.0);

            let max_width = ui.available_width();
            let max_height = (ui.available_height() - 24.0).max(80.0);
            if let Some(preview) = &self.preview {
                let texture_size = preview.texture.resolution_vec2();
                let scale = (max_width / texture_size.x)
                    .min(max_height / texture_size.y)
                    .min(1.0);
                ui.add(egui::Image::new(&preview.texture).fit_to_exact_size(texture_size * scale));
                ui.label(
                    RichText::new(format!("{} — preview scaled down", preview.path.display()))
                        .weak(),
                );
            } else if let Some(error) = self
                .preview_list
                .as_ref()
                .and_then(|list| list.error.as_deref())
            {
                ui.colored_label(Color32::from_rgb(230, 110, 110), error);
            } else {
                ui.label(
                    RichText::new("Choose a folder and a watermark image to see a preview.").weak(),
                );
            }
        });
    }

    fn action_section(&mut self, ui: &mut egui::Ui) {
        let can_process = self.can_process();
        let running = self.running.is_some();

        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    can_process && !running,
                    egui::Button::new(RichText::new("Apply watermark").strong()),
                )
                .clicked()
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

impl eframe::App for PixelManagerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drain_messages();
        self.sync_watermark();
        self.ensure_watermark_texture(&ctx);
        self.update_preview(&ctx);

        egui::Panel::bottom("status-panel")
            .resizable(false)
            .show(ui, |ui| {
                self.action_section(ui);
                self.report_section(ui);
            });

        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(4.0);
            ui.heading("PixelManager");
            ui.label(
                RichText::new(
                    "Watermarks every JPG in a folder and saves the copies into a subfolder.",
                )
                .weak(),
            );
            ui.add_space(8.0);

            ui.columns(2, |columns| {
                egui::ScrollArea::vertical()
                    .id_salt("settings-scroll")
                    .auto_shrink([false, false])
                    .show(&mut columns[0], |ui| {
                        self.source_section(ui);
                        ui.add_space(10.0);
                        self.watermark_section(ui);
                        ui.add_space(10.0);
                        self.options_section(ui);
                        ui.add_space(8.0);
                    });

                self.preview_section(&mut columns[1]);
            });
        });

        if self.running.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

fn load_preview_base(
    path: &std::path::Path,
    exif_mode: ExifMode,
) -> Result<(DynamicImage, u32), String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let image = process::decode_upright(&bytes, exif_mode).map_err(|error| format!("{error:#}"))?;
    let original_width = image.width();
    let (width, height) = (image.width(), image.height());
    let longest_edge = width.max(height);
    if longest_edge <= MAX_PREVIEW_EDGE {
        return Ok((image, original_width));
    }
    let scale = f64::from(MAX_PREVIEW_EDGE) / f64::from(longest_edge);
    let new_width = (f64::from(width) * scale).round().max(1.0) as u32;
    let new_height = (f64::from(height) * scale).round().max(1.0) as u32;
    let resized = image.resize_exact(new_width, new_height, image::imageops::FilterType::Triangle);
    Ok((resized, original_width))
}

/// Fixed-pixel sizes must shrink with the downscaled preview so the result
/// looks the same as the final full-resolution output.
fn preview_watermark_size(
    options: &Options,
    preview_width: u32,
    original_width: u32,
) -> WatermarkSize {
    match options.watermark_size() {
        WatermarkSize::Percent(pct) => WatermarkSize::Percent(pct),
        WatermarkSize::Pixels(px) => {
            let ratio = f64::from(preview_width) / f64::from(original_width.max(1));
            let scaled = (f64::from(px) * ratio).round().max(1.0) as u32;
            WatermarkSize::Pixels(scaled)
        }
    }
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
    use super::{Options, SizeMode, WatermarkSize, preview_watermark_size, step_index};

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
            preview_watermark_size(&options, 1100, 5500),
            WatermarkSize::Pixels(40)
        );
    }

    #[test]
    fn percentage_size_is_unchanged_in_the_preview() {
        let options = Options::default();
        assert_eq!(
            preview_watermark_size(&options, 1100, 5500),
            WatermarkSize::Percent(20)
        );
    }
}
