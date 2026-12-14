use eframe::egui::{self, RichText};

use crate::ui::app::PhotoPressApp;
use crate::ui::format::format_bytes;
use crate::ui::theme::ICON_COMPRESSION;
use crate::ui::widgets::{option_label, section_icon_cell, section_title};

impl PhotoPressApp {
    pub(crate) fn compression_section(&mut self, ui: &mut egui::Ui) {
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                section_icon_cell(
                    ui,
                    ICON_COMPRESSION,
                    self.options.compression.compression_enabled,
                );
                ui.checkbox(
                    &mut self.options.compression.compression_enabled,
                    section_title("Compression"),
                );
            });
            if !self.options.compression.compression_enabled {
                return;
            }
            ui.add_space(4.0);
            egui::Grid::new("compression-grid")
                .num_columns(2)
                .spacing([16.0, 8.0])
                .show(ui, |ui| {
                    ui.label(option_label("JPEG quality"));
                    ui.add(egui::Slider::new(
                        &mut self.options.compression.jpeg_quality,
                        1..=100,
                    ));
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
                    ui.checkbox(
                        &mut self.options.compression.resize_enabled,
                        "Limit longest side",
                    );
                    ui.end_row();

                    if self.options.compression.resize_enabled {
                        ui.label(option_label("Max side"));
                        ui.add(
                            egui::Slider::new(
                                &mut self.options.compression.max_side_px,
                                256..=8192,
                            )
                            .suffix(" px"),
                        );
                        ui.end_row();
                    }
                });
        });
    }
}
