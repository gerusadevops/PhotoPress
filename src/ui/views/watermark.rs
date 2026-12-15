use std::sync::Arc;

use eframe::egui::{self, Color32};

use crate::app::controller::AppController;
use crate::domain::options::{Position, SizeMode, WatermarkOptions};
use crate::imaging::watermark;
use crate::ui::app::PhotoPressApp;
use crate::ui::state::{Notice, WatermarkEntry};
use crate::ui::theme::{COLOR_ACCENT, COLOR_BORDER, COLOR_LABEL, COLOR_SURFACE_DARK};
use crate::ui::widgets::{muted, option_label, texture_from_dynamic};

impl PhotoPressApp {
    pub(crate) fn sync_watermark(&mut self) {
        let Some(source) = &self.watermark_source else {
            return;
        };
        let needs_refresh = match &self.watermark_prepared {
            Some((white_key, _)) => *white_key != self.options.watermark.white_to_transparent,
            None => true,
        };
        if needs_refresh {
            let prepared =
                watermark::prepare_watermark(source, self.options.watermark.white_to_transparent);
            self.watermark_prepared = Some((
                self.options.watermark.white_to_transparent,
                Arc::new(prepared),
            ));
        }
    }

    pub(crate) fn ensure_watermark_texture(&mut self, ctx: &egui::Context) {
        if self.watermark_texture.is_none()
            && let Some(source) = &self.watermark_source
        {
            self.watermark_texture = Some(texture_from_dynamic(ctx, "watermark-thumb", source, 56));
        }
    }

    pub(crate) fn active_watermark(&self) -> Option<(Arc<image::RgbaImage>, std::path::PathBuf)> {
        if !self.options.watermark.watermark_enabled {
            return None;
        }
        let (_, prepared) = self.watermark_prepared.as_ref()?;
        let path = self.watermark_path.clone()?;
        Some((Arc::clone(prepared), path))
    }

    pub(crate) fn choose_watermark(&mut self, ctx: &egui::Context) {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Choose the watermark image")
            .add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp"]);
        if let Some(dir) = AppController::library_directory().filter(|dir| dir.is_dir()) {
            dialog = dialog.set_directory(dir);
        }
        let Some(path) = dialog.pick_file() else {
            return;
        };
        match AppController::import_watermark(&path) {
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

    pub(crate) fn load_watermark_file(&mut self, path: std::path::PathBuf) {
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

    pub(crate) fn refresh_watermark_library(&mut self, ctx: &egui::Context) {
        self.watermark_library = AppController::list_watermarks()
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

    pub(crate) fn remove_current_library_watermark(&mut self, ctx: &egui::Context) {
        let Some(path) = self.watermark_path.clone() else {
            return;
        };
        match AppController::remove_watermark(&path) {
            Ok(()) => {
                self.watermark_path = None;
                self.watermark_source = None;
                self.watermark_prepared = None;
                self.watermark_texture = None;
                self.refresh_watermark_library(ctx);
                self.notice = Some(Notice::success("Watermark removed from the library."));
            }
            Err(error) => {
                self.notice = Some(Notice::error(format!(
                    "Could not remove the watermark: {error}"
                )));
            }
        }
    }

    pub(crate) fn library_watermark_name(&self) -> Option<String> {
        self.watermark_path.as_ref().and_then(|path| {
            if AppController::is_in_library(path) {
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            } else {
                None
            }
        })
    }

    pub(crate) fn watermark_summary(&self) -> String {
        let details = watermark_summary_text(&self.options.watermark);
        if self.watermark_path.is_some() {
            details
        } else {
            format!("No image · {details}")
        }
    }

    pub(crate) fn watermark_settings(&mut self, ui: &mut egui::Ui) {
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
                    if AppController::is_in_library(path)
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
                    .selected_text(self.options.watermark.position.label())
                    .show_ui(ui, |ui| {
                        for position in Position::ALL {
                            ui.selectable_value(
                                &mut self.options.watermark.position,
                                position,
                                position.label(),
                            );
                        }
                    });
                ui.end_row();

                ui.label(option_label("Size mode"));
                egui::ComboBox::from_id_salt("size-mode")
                    .selected_text(self.options.watermark.size_mode.label())
                    .show_ui(ui, |ui| {
                        for mode in SizeMode::ALL {
                            ui.selectable_value(
                                &mut self.options.watermark.size_mode,
                                mode,
                                mode.label(),
                            );
                        }
                    });
                ui.end_row();

                ui.label(option_label("Size"));
                match self.options.watermark.size_mode {
                    SizeMode::Percent => {
                        ui.add(
                            egui::Slider::new(&mut self.options.watermark.scale_pct, 5..=60)
                                .suffix(" % of width"),
                        );
                    }
                    SizeMode::Pixels => {
                        ui.add(
                            egui::Slider::new(&mut self.options.watermark.scale_px, 8..=2000)
                                .suffix(" px wide"),
                        );
                    }
                }
                ui.end_row();

                ui.label(option_label("Opacity"));
                ui.add(
                    egui::Slider::new(&mut self.options.watermark.opacity_pct, 0..=100)
                        .suffix(" %"),
                );
                ui.end_row();

                ui.label(option_label("White background"));
                ui.checkbox(
                    &mut self.options.watermark.white_to_transparent,
                    "Make white transparent",
                );
                ui.end_row();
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
                        painter.rect_filled(rect, egui::CornerRadius::ZERO, COLOR_SURFACE_DARK);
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
                            (COLOR_BORDER, 1.0)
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
}

fn watermark_summary_text(options: &WatermarkOptions) -> String {
    let size = match options.size_mode {
        SizeMode::Percent => format!("{} %", options.scale_pct),
        SizeMode::Pixels => format!("{} px", options.scale_px),
    };
    let mut summary = format!("{} · {size}", options.position.label());
    if options.opacity_pct < 100 {
        summary.push_str(&format!(" · {} % opacity", options.opacity_pct));
    }
    summary
}

#[cfg(test)]
mod tests {
    use super::watermark_summary_text;
    use crate::domain::options::{Position, SizeMode, WatermarkOptions};

    #[test]
    fn watermark_summary_reflects_position_size_and_opacity() {
        let mut options = WatermarkOptions {
            position: Position::Center,
            size_mode: SizeMode::Percent,
            scale_pct: 40,
            ..WatermarkOptions::default()
        };
        assert_eq!(watermark_summary_text(&options), "Center · 40 %");

        options.opacity_pct = 70;
        assert_eq!(
            watermark_summary_text(&options),
            "Center · 40 % · 70 % opacity"
        );

        options.size_mode = SizeMode::Pixels;
        options.scale_px = 200;
        assert_eq!(
            watermark_summary_text(&options),
            "Center · 200 px · 70 % opacity"
        );
    }
}
