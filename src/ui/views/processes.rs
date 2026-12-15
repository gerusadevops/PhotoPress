use eframe::egui::{self, RichText};

use crate::domain::process::ProcessKind;
use crate::ui::app::PhotoPressApp;
use crate::ui::theme::{
    COLOR_ACCENT, COLOR_MUTED, FONT_BODY, FONT_SECTION_ICON, ICON_COMPRESSION,
    ICON_FILTER_FAVORITES, ICON_WATERMARK,
};
use crate::ui::widgets::{icon_text, muted, section_icon_cell, section_title};

impl PhotoPressApp {
    pub(crate) fn process_queue_section(&mut self, ui: &mut egui::Ui) {
        self.queued_processes(ui);

        ui.vertical_centered(|ui| {
            let button =
                ui.add(egui::Button::new(RichText::new("Add process").size(FONT_BODY)).small());
            egui::Popup::menu(&button).show(|ui| {
                ui.set_min_width(280.0);
                ui.label(section_title("Queue a process"));
                ui.add_space(4.0);
                let mut selected = None;
                for kind in ProcessKind::ALL {
                    let queued = self.process_queue.is_queued(kind);
                    ui.horizontal(|ui| {
                        ui.label(icon_text(
                            process_icon(kind),
                            FONT_SECTION_ICON,
                            if queued { COLOR_MUTED } else { COLOR_ACCENT },
                        ));
                        let response = ui
                            .add_enabled(!queued, egui::Button::new(kind.name()).small())
                            .on_hover_text(kind.description());
                        if response.clicked() {
                            selected = Some(kind);
                        }
                        ui.label(muted(if queued {
                            "Already queued"
                        } else {
                            kind.description()
                        }));
                    });
                }
                if let Some(kind) = selected {
                    self.add_procedure(kind);
                    ui.close();
                }
            });
        });
    }

    fn queued_processes(&mut self, ui: &mut egui::Ui) {
        if self.process_queue.is_empty() {
            return;
        }

        let items = self.process_queue.items().to_vec();
        let mut remove = None;
        let mut toggle = None;
        for (index, queued) in items.iter().enumerate() {
            let enabled = queued.enabled;
            ui.group(|ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    section_icon_cell(ui, process_icon(queued.kind), enabled);
                    let mut checked = enabled;
                    if ui
                        .checkbox(&mut checked, section_title(queued.kind.name()))
                        .on_hover_text("Enable or disable this process")
                        .changed()
                    {
                        toggle = Some((index, checked));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button("✕")
                            .on_hover_text("Remove this process")
                            .clicked()
                        {
                            remove = Some(index);
                        }
                    });
                });
                ui.label(muted(queued.kind.description()));
                if enabled {
                    match queued.kind {
                        ProcessKind::Compression => self.compression_settings(ui),
                        ProcessKind::Watermark => self.watermark_settings(ui),
                        ProcessKind::FilterFavorites => {}
                    }
                }
            });
            ui.add_space(10.0);
        }
        if let Some((index, enabled)) = toggle {
            if let Some(kind) = items.get(index).map(|queued| queued.kind) {
                self.set_procedure_enabled(kind, enabled);
            }
        }
        if let Some(index) = remove {
            if let Some(kind) = items.get(index).map(|queued| queued.kind) {
                self.process_queue.remove(index);
                self.set_procedure_enabled(kind, false);
            }
        }
    }
}

fn process_icon(kind: ProcessKind) -> &'static str {
    match kind {
        ProcessKind::Compression => ICON_COMPRESSION,
        ProcessKind::Watermark => ICON_WATERMARK,
        ProcessKind::FilterFavorites => ICON_FILTER_FAVORITES,
    }
}
