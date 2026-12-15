use eframe::egui::{self, RichText};

use crate::ui::app::PhotoPressApp;

impl PhotoPressApp {
    pub(crate) fn report_section(&mut self, ui: &mut egui::Ui) {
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
        match report.gpu.as_deref() {
            Some(gpu) => ui.label(format!("GPU acceleration: {gpu}")),
            None => ui.label("GPU acceleration: CPU fallback"),
        };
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
