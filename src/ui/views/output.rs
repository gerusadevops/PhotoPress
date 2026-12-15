use eframe::egui;

use crate::domain::options::{ExifMode, Naming, validate_subfolder};
use crate::domain::process::ProcessKind;
use crate::ui::app::PhotoPressApp;
use crate::ui::theme::COLOR_ERROR;
use crate::ui::widgets::{muted, option_label};

impl PhotoPressApp {
    pub(crate) fn export_type_summary(&self, kind: ProcessKind) -> String {
        match kind {
            ProcessKind::ExportProcessed => format!(
                "{} · {}",
                self.options.output.subfolder.trim(),
                self.options.output.naming.label()
            ),
            ProcessKind::CloneSubdirectory => format!(
                "{} · {}",
                self.options.clone_output.subfolder.trim(),
                self.options.clone_output.naming.label()
            ),
            ProcessKind::MoveSubdirectory => format!(
                "{} · {}",
                self.options.move_output.subfolder.trim(),
                self.options.move_output.naming.label()
            ),
            _ => String::new(),
        }
    }

    pub(crate) fn export_type_settings(&mut self, ui: &mut egui::Ui, kind: ProcessKind) {
        match kind {
            ProcessKind::ExportProcessed => self.processed_output_settings(ui),
            ProcessKind::CloneSubdirectory => self.clone_output_settings(ui),
            ProcessKind::MoveSubdirectory => self.move_output_settings(ui),
            _ => {}
        }
    }

    fn processed_output_settings(&mut self, ui: &mut egui::Ui) {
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
    }

    fn clone_output_settings(&mut self, ui: &mut egui::Ui) {
        let rescan = {
            let options = &mut self.options.clone_output;
            relocation_output_grid(
                ui,
                "clone-output-grid",
                &mut options.subfolder,
                &mut options.naming,
                &mut options.recursive,
                &mut options.overwrite,
            )
        };
        if let Err(error) = validate_subfolder(&self.options.clone_output.subfolder) {
            ui.colored_label(COLOR_ERROR, error);
        }
        if rescan {
            self.refresh_count();
        }
    }

    fn move_output_settings(&mut self, ui: &mut egui::Ui) {
        let rescan = {
            let options = &mut self.options.move_output;
            relocation_output_grid(
                ui,
                "move-output-grid",
                &mut options.subfolder,
                &mut options.naming,
                &mut options.recursive,
                &mut options.overwrite,
            )
        };
        if let Err(error) = validate_subfolder(&self.options.move_output.subfolder) {
            ui.colored_label(COLOR_ERROR, error);
        }
        if rescan {
            self.refresh_count();
        }
    }
}

fn relocation_output_grid(
    ui: &mut egui::Ui,
    id: &str,
    subfolder: &mut String,
    naming: &mut Naming,
    recursive: &mut bool,
    overwrite: &mut bool,
) -> bool {
    let mut rescan = false;
    egui::Grid::new(id)
        .num_columns(2)
        .spacing([16.0, 8.0])
        .show(ui, |ui| {
            ui.label(option_label("Output subfolder"));
            if ui
                .add(egui::TextEdit::singleline(subfolder).desired_width(220.0))
                .changed()
            {
                rescan = true;
            }
            ui.end_row();

            ui.label(option_label("File names"));
            egui::ComboBox::from_id_salt(format!("{id}-naming"))
                .selected_text(naming.label())
                .show_ui(ui, |ui| {
                    for option in Naming::ALL {
                        ui.selectable_value(naming, option, option.label());
                    }
                });
            ui.end_row();

            ui.label(option_label("Subfolders"));
            if ui.checkbox(recursive, "Include subfolders").changed() {
                rescan = true;
            }
            ui.end_row();

            ui.label(option_label("Metadata"));
            ui.label(muted("Preserved (byte-identical copy)"));
            ui.end_row();

            ui.label(option_label("Existing files"));
            ui.checkbox(overwrite, "Overwrite");
            ui.end_row();
        });
    rescan
}
