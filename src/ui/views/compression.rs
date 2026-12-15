use eframe::egui::{self, RichText};

use crate::domain::options::{CompressionOptions, OutputFormat};
use crate::ui::app::PhotoPressApp;
use crate::ui::format::format_bytes;
use crate::ui::widgets::option_label;

impl PhotoPressApp {
    pub(crate) fn compression_summary(&self) -> String {
        compression_summary_text(&self.options.compression)
    }

    pub(crate) fn compression_settings(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        egui::Grid::new("compression-grid")
            .num_columns(2)
            .spacing([16.0, 8.0])
            .show(ui, |ui| {
                ui.label(option_label("Format"));
                egui::ComboBox::from_id_salt("output-format")
                    .selected_text(self.options.compression.format.label())
                    .show_ui(ui, |ui| {
                        for format in OutputFormat::ALL {
                            ui.selectable_value(
                                &mut self.options.compression.format,
                                format,
                                format.label(),
                            );
                        }
                    });
                ui.end_row();

                ui.label(option_label("Quality"));
                if self.options.compression.format.is_lossless() {
                    ui.label(RichText::new("Lossless").weak());
                } else {
                    ui.add(egui::Slider::new(
                        &mut self.options.compression.jpeg_quality,
                        1..=100,
                    ));
                }
                ui.end_row();

                ui.label(option_label("Estimated size"));
                match self
                    .current_preview()
                    .and_then(|preview| preview.estimated_bytes)
                {
                    Some(bytes) => {
                        let format = self.options.compression.format.label();
                        ui.label(format!("≈ {}", format_bytes(bytes)))
                            .on_hover_text(format!(
                                "Approximate output {format} size based on the selected photo."
                            ));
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
                        egui::Slider::new(&mut self.options.compression.max_side_px, 256..=8192)
                            .suffix(" px"),
                    );
                    ui.end_row();
                }
            });
    }
}

fn compression_summary_text(options: &CompressionOptions) -> String {
    let format = options.format;
    let mut summary = if format.is_lossless() {
        format.label().to_string()
    } else {
        format!("{} {}", format.label(), options.jpeg_quality)
    };
    if options.resize_enabled {
        summary.push_str(&format!(" · {} px", options.max_side_px));
    } else {
        summary.push_str(" · No resize");
    }
    summary
}

#[cfg(test)]
mod tests {
    use super::compression_summary_text;
    use crate::domain::options::{CompressionOptions, OutputFormat};

    #[test]
    fn compression_summary_reflects_quality_and_resize() {
        let mut options = CompressionOptions {
            jpeg_quality: 85,
            resize_enabled: true,
            max_side_px: 1920,
            ..CompressionOptions::default()
        };
        assert_eq!(compression_summary_text(&options), "JPEG 85 · 1920 px");

        options.resize_enabled = false;
        assert_eq!(compression_summary_text(&options), "JPEG 85 · No resize");
    }

    #[test]
    fn compression_summary_reflects_heif_and_png() {
        let mut options = CompressionOptions {
            jpeg_quality: 80,
            format: OutputFormat::Heif,
            ..CompressionOptions::default()
        };
        assert_eq!(compression_summary_text(&options), "HEIF 80 · No resize");

        options.format = OutputFormat::Png;
        options.resize_enabled = true;
        options.max_side_px = 1024;
        assert_eq!(compression_summary_text(&options), "PNG · 1024 px");
    }
}
