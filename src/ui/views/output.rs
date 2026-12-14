use eframe::egui;

use crate::domain::options::{ExifMode, Naming, validate_subfolder};
use crate::ui::app::PhotoPressApp;
use crate::ui::theme::{COLOR_ERROR, ICON_OUTPUT};
use crate::ui::widgets::{option_label, section_icon_cell, section_title};

impl PhotoPressApp {
    pub(crate) fn output_section(&mut self, ui: &mut egui::Ui) {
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
                            egui::TextEdit::singleline(&mut self.options.output.subfolder)
                                .desired_width(220.0),
                        )
                        .changed()
                    {
                        rescan = true;
                    }
                    ui.end_row();

                    ui.label(option_label("File names"));
                    egui::ComboBox::from_id_salt("naming")
                        .selected_text(self.options.output.naming.label())
                        .show_ui(ui, |ui| {
                            for naming in Naming::ALL {
                                ui.selectable_value(
                                    &mut self.options.output.naming,
                                    naming,
                                    naming.label(),
                                );
                            }
                        });
                    ui.end_row();

                    ui.label(option_label("Subfolders"));
                    if ui
                        .checkbox(&mut self.options.output.recursive, "Include subfolders")
                        .changed()
                    {
                        rescan = true;
                    }
                    ui.end_row();

                    ui.label(option_label("Metadata"));
                    egui::ComboBox::from_id_salt("exif")
                        .selected_text(self.options.output.exif_mode.label())
                        .show_ui(ui, |ui| {
                            for mode in ExifMode::ALL {
                                ui.selectable_value(
                                    &mut self.options.output.exif_mode,
                                    mode,
                                    mode.label(),
                                );
                            }
                        });
                    ui.end_row();

                    ui.label(option_label("Existing files"));
                    ui.checkbox(&mut self.options.output.overwrite, "Overwrite");
                    ui.end_row();
                });

            if let Err(error) = validate_subfolder(&self.options.output.subfolder) {
                ui.colored_label(COLOR_ERROR, error);
            }

            if rescan {
                self.refresh_count();
            }
        });
    }
}
