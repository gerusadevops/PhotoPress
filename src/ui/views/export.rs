use std::sync::atomic::Ordering;

use eframe::egui::{self, RichText};

use crate::domain::options::{ExportType, validate_subfolder};
use crate::ui::app::PhotoPressApp;
use crate::ui::format::{estimate_folder_output, format_bytes, percent_change};
use crate::ui::state::{Notice, Running};
use crate::ui::theme::{
    COLOR_ACCENT, COLOR_ERROR, COLOR_ON_ACCENT, COLOR_SUCCESS, COLOR_WARNING, FONT_BODY,
};
use crate::ui::workers::StartBatchRequest;

impl PhotoPressApp {
    pub(crate) fn can_process(&self) -> bool {
        let has_favorites_to_export = !self.options.filter.filter_favorites_enabled
            || self
                .folder_stats
                .as_ref()
                .and_then(|result| result.as_ref().ok())
                .is_some_and(|stats| stats.files > 0);
        self.source_dir.is_some()
            && self.options.has_export_work()
            && validate_subfolder(self.options.active_subfolder()).is_ok()
            && (self.options.export_type.is_relocation()
                || !self.options.watermark.watermark_enabled
                || self.active_watermark().is_some())
            && has_favorites_to_export
    }

    pub(crate) fn start_processing(&mut self) -> Result<(), String> {
        let source = self
            .source_dir
            .clone()
            .ok_or("Choose a source folder first.")?;
        validate_subfolder(self.options.active_subfolder())?;
        if !self.options.has_export_work() {
            return Err(
                "Enable at least one image processing stage: Compression or Watermark."
                    .to_string(),
            );
        }
        let watermark = if self.options.export_type == ExportType::ProcessedImages
            && self.options.watermark.watermark_enabled
        {
            Some(
                self.active_watermark()
                    .map(|(watermark, _)| watermark)
                    .ok_or("Choose a watermark image first.")?,
            )
        } else {
            None
        };

        self.export_starting = true;
        self.start_batch_worker.send(StartBatchRequest {
            source,
            options: self.options.clone(),
            watermark,
            favorites: self.favorites.clone(),
        });
        Ok(())
    }

    pub(crate) fn drain_export_start(&mut self) {
        while let Ok(result) = self.start_batch_worker.try_recv() {
            self.export_starting = false;
            match result.result {
                Ok(handle) => {
                    self.running = Some(Running {
                        receiver: handle.receiver,
                        cancel: handle.cancel,
                        output_dir: handle.output_dir,
                        done: 0,
                        total: handle.total,
                        current: String::new(),
                    });
                    self.report = None;
                    self.notice = None;
                }
                Err(error) => {
                    self.notice = Some(Notice::error(error));
                }
            }
        }
    }

    pub(crate) fn action_section(&mut self, ui: &mut egui::Ui) {
        let can_process = self.can_process();
        let running = self.running.is_some();
        let starting = self.export_starting;

        let filter_favorites = self.options.filter.filter_favorites_enabled;
        let stats_text = self
            .folder_stats
            .as_ref()
            .and_then(|result| result.as_ref().ok())
            .filter(|stats| stats.files > 0 || filter_favorites)
            .map(|stats| {
                if let Some(report) = &self.report
                    && report.processed > 0
                    && (!filter_favorites || report.total == stats.files)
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

        let ready = can_process && !running && !starting;
        let relocation_text = match self.options.export_type {
            ExportType::ProcessedImages => None,
            ExportType::CloneSubdirectory | ExportType::MoveSubdirectory => {
                let label = if self.options.export_type == ExportType::CloneSubdirectory {
                    "Duplicate"
                } else {
                    "Move"
                };
                self.folder_stats
                    .as_ref()
                    .and_then(|result| result.as_ref().ok())
                    .filter(|stats| stats.files > 0 || filter_favorites)
                    .map(|stats| {
                        let files = if stats.files == 1 {
                            "1 file".to_string()
                        } else {
                            format!("{} files", stats.files)
                        };
                        format!("{label}: {files} + {}", format_bytes(stats.total_bytes))
                    })
            }
        };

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
            if starting {
                ui.label("Scanning folder…");
            }
            if let Some(text) = stats_text {
                ui.separator();
                ui.label(text);
            }
            if let Some(text) = relocation_text {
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

        if filter_favorites
            && self
                .folder_stats
                .as_ref()
                .and_then(|result| result.as_ref().ok())
                .is_some_and(|stats| stats.files == 0)
        {
            ui.colored_label(
                COLOR_WARNING,
                "No favorite photos found in this folder. Mark photos with M or the thumbnail marker.",
            );
        }

        if let Some(notice) = &self.notice {
            let color = if notice.is_error {
                COLOR_ERROR
            } else {
                COLOR_SUCCESS
            };
            ui.colored_label(color, &notice.text);
        }
    }
}
