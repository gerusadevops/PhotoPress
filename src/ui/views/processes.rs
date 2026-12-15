use eframe::egui::{self, RichText};

use crate::domain::process::{ProcessKind, QueuedProcess};
use crate::ui::app::PhotoPressApp;
use crate::ui::theme::{
    COLOR_ACCENT, COLOR_MUTED, FONT_BODY, FONT_SECTION_ICON, ICON_COMPRESSION,
    ICON_FILTER_FAVORITES, ICON_OUTPUT, ICON_WATERMARK,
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
            let collapsible = queued.kind.has_settings();
            let expanded = !self.process_collapsed(queued.kind);
            ui.group(|ui| {
                ui.set_min_width(ui.available_width());
                if collapsible {
                    self.collapsible_process_card(
                        ui,
                        index,
                        *queued,
                        expanded,
                        &mut toggle,
                        &mut remove,
                    );
                } else {
                    ui.horizontal(|ui| {
                        // Reserve the disclosure gutter so every process icon aligns.
                        ui.allocate_space(egui::vec2(ui.spacing().indent, ui.spacing().icon_width));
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

    fn collapsible_process_card(
        &mut self,
        ui: &mut egui::Ui,
        index: usize,
        queued: QueuedProcess,
        expanded: bool,
        toggle: &mut Option<(usize, bool)>,
        remove: &mut Option<usize>,
    ) {
        let state_id = ui.make_persistent_id(("process-collapse", queued.kind));
        let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
            ui.ctx(),
            state_id,
            expanded,
        );
        state.set_open(expanded);
        let mut checked = queued.enabled;
        let mut checkbox_rect = egui::Rect::NOTHING;
        let mut remove_rect = egui::Rect::NOTHING;
        let mut arrow_rect = egui::Rect::NOTHING;
        let header = ui.horizontal(|ui| {
            let arrow = state.show_toggle_button(ui, egui::collapsing_header::paint_default_icon);
            arrow_rect = arrow.rect;
            section_icon_cell(ui, process_icon(queued.kind), queued.enabled);
            let checkbox = ui
                .checkbox(&mut checked, "")
                .on_hover_text("Enable or disable this process");
            checkbox_rect = checkbox.rect;
            if checkbox.changed() {
                *toggle = Some((index, checked));
            }
            ui.label(section_title(queued.kind.name()));
            if !expanded {
                ui.label(muted(self.process_summary(queued.kind)))
                    .on_hover_text(queued.kind.description());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let response = ui.small_button("✕").on_hover_text("Remove this process");
                remove_rect = response.rect;
                if response.clicked() {
                    *remove = Some(index);
                }
            });
        });
        let header_active_pos = |pos: egui::Pos2| {
            header.response.rect.contains(pos)
                && !checkbox_rect.contains(pos)
                && !remove_rect.contains(pos)
                && !arrow_rect.contains(pos)
        };
        let header_clicked = ui.input(|input| {
            input.pointer.button_clicked(egui::PointerButton::Primary)
                && input.pointer.interact_pos().is_some_and(header_active_pos)
        });
        if header_clicked {
            state.toggle(ui);
        }
        let header_hovered =
            ui.input(|input| input.pointer.hover_pos().is_some_and(header_active_pos));
        if header_hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if state.is_open() != expanded {
            self.set_process_collapsed(queued.kind, !state.is_open());
        }
        state.show_body_unindented(ui, |ui| {
            ui.label(muted(queued.kind.description()));
            match queued.kind {
                ProcessKind::Compression => self.compression_settings(ui),
                ProcessKind::Watermark => self.watermark_settings(ui),
                ProcessKind::FilterFavorites
                | ProcessKind::CloneSubdirectory
                | ProcessKind::MoveToSubdirectory => {}
            }
        });
    }

    fn process_collapsed(&self, kind: ProcessKind) -> bool {
        self.collapsed_processes.contains(&kind)
    }

    fn set_process_collapsed(&mut self, kind: ProcessKind, collapsed: bool) {
        if collapsed {
            if !self.collapsed_processes.contains(&kind) {
                self.collapsed_processes.push(kind);
            }
        } else {
            self.collapsed_processes
                .retain(|collapsed_kind| *collapsed_kind != kind);
        }
    }

    fn process_summary(&self, kind: ProcessKind) -> String {
        match kind {
            ProcessKind::Compression => self.compression_summary(),
            ProcessKind::Watermark => self.watermark_summary(),
            ProcessKind::FilterFavorites
            | ProcessKind::CloneSubdirectory
            | ProcessKind::MoveToSubdirectory => String::new(),
        }
    }
}

fn process_icon(kind: ProcessKind) -> &'static str {
    match kind {
        ProcessKind::Compression => ICON_COMPRESSION,
        ProcessKind::Watermark => ICON_WATERMARK,
        ProcessKind::FilterFavorites => ICON_FILTER_FAVORITES,
        ProcessKind::CloneSubdirectory | ProcessKind::MoveToSubdirectory => ICON_OUTPUT,
    }
}
