use eframe::egui;

use crate::app::controller::AppController;
use crate::ui::app::PhotoPressApp;
use crate::ui::format::format_bytes;
use crate::ui::state::Notice;
use crate::ui::theme::{COLOR_ERROR, COLOR_WARNING, ICON_FOLDER};
use crate::ui::widgets::{muted, section_icon_cell, section_title};
use crate::ui::workers::FolderStatsRequest;

impl PhotoPressApp {
    pub(crate) fn choose_folder(&mut self) {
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

    pub(crate) fn refresh_count(&mut self) {
        self.stats_generation = self.stats_generation.wrapping_add(1);
        match &self.source_dir {
            None => {
                self.stats_pending = false;
                self.folder_stats = None;
            }
            Some(dir) => {
                self.stats_pending = true;
                self.folder_stats = None;
                self.stats_worker.send(FolderStatsRequest {
                    generation: self.stats_generation,
                    source: dir.clone(),
                    options: self.options.clone(),
                    favorites: self.favorites.clone(),
                });
            }
        }
    }

    pub(crate) fn drain_stats_results(&mut self) {
        while let Ok(result) = self.stats_worker.try_recv() {
            if result.generation != self.stats_generation {
                continue;
            }
            self.stats_pending = false;
            self.folder_stats = Some(result.result);
        }
    }

    pub(crate) fn source_section(&mut self, ui: &mut egui::Ui) {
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
                let installed = self.context_menu_installed;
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
                        AppController::uninstall_context_menu()
                    } else {
                        AppController::install_context_menu()
                    };
                    match result {
                        Ok(()) => {
                            self.context_menu_installed = !installed;
                            self.notice = Some(Notice::success(if installed {
                                "Removed from the folder menu."
                            } else {
                                "Added to the folder menu."
                            }));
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
                    let message = if self.options.filter.filter_favorites_enabled {
                        "No favorite JPG files found."
                    } else {
                        "No JPG files found."
                    };
                    ui.colored_label(COLOR_WARNING, message);
                }
                Some(Ok(stats)) => {
                    let label = if self.options.filter.filter_favorites_enabled {
                        format!(
                            "{} favorite JPG file(s) found — {}",
                            stats.files,
                            format_bytes(stats.total_bytes)
                        )
                    } else {
                        format!(
                            "{} JPG file(s) found — {}",
                            stats.files,
                            format_bytes(stats.total_bytes)
                        )
                    };
                    ui.label(label);
                }
                Some(Err(error)) => {
                    ui.colored_label(COLOR_ERROR, error);
                }
                None if self.stats_pending => {
                    ui.label(muted("Scanning folder…"));
                }
                None => {}
            }
        });
    }
}
