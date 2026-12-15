use crate::domain::process::ProcessKind;
use crate::ui::app::PhotoPressApp;

impl PhotoPressApp {
    pub(crate) fn set_filter_favorites(&mut self, enabled: bool) {
        self.options.filter.filter_favorites_enabled = enabled;
        if enabled {
            if !self.process_queue.is_queued(ProcessKind::FilterFavorites) {
                self.process_queue.push(ProcessKind::FilterFavorites);
            }
            self.process_queue
                .set_kind_enabled(ProcessKind::FilterFavorites, true);
        } else {
            self.process_queue
                .set_kind_enabled(ProcessKind::FilterFavorites, false);
        }
        self.refresh_count();
    }

    pub(crate) fn add_procedure(&mut self, kind: ProcessKind) {
        if kind == ProcessKind::FilterFavorites {
            self.set_filter_favorites(true);
            return;
        }
        self.process_queue.push(kind);
        self.set_procedure_enabled(kind, true);
    }

    pub(crate) fn set_procedure_enabled(&mut self, kind: ProcessKind, enabled: bool) {
        match kind {
            ProcessKind::FilterFavorites => self.set_filter_favorites(enabled),
            ProcessKind::Compression => {
                if enabled {
                    self.disable_relocation_procedures();
                }
                self.process_queue
                    .set_kind_enabled(ProcessKind::Compression, enabled);
                self.options.compression.compression_enabled = enabled;
            }
            ProcessKind::Watermark => {
                if enabled {
                    self.disable_relocation_procedures();
                }
                self.process_queue
                    .set_kind_enabled(ProcessKind::Watermark, enabled);
                self.options.watermark.watermark_enabled = enabled;
            }
            ProcessKind::CloneSubdirectory => {
                if enabled {
                    self.disable_render_stages();
                    self.disable_move();
                }
                self.process_queue
                    .set_kind_enabled(ProcessKind::CloneSubdirectory, enabled);
                self.options.clone.clone_enabled = enabled;
            }
            ProcessKind::MoveToSubdirectory => {
                if enabled {
                    self.disable_render_stages();
                    self.disable_clone();
                }
                self.process_queue
                    .set_kind_enabled(ProcessKind::MoveToSubdirectory, enabled);
                self.options.relocate.move_enabled = enabled;
            }
        }
    }

    fn disable_relocation_procedures(&mut self) {
        self.disable_clone();
        self.disable_move();
    }

    fn disable_render_stages(&mut self) {
        self.options.compression.compression_enabled = false;
        self.options.watermark.watermark_enabled = false;
        self.process_queue
            .set_kind_enabled(ProcessKind::Compression, false);
        self.process_queue
            .set_kind_enabled(ProcessKind::Watermark, false);
    }

    fn disable_clone(&mut self) {
        self.options.clone.clone_enabled = false;
        self.process_queue
            .set_kind_enabled(ProcessKind::CloneSubdirectory, false);
    }

    fn disable_move(&mut self) {
        self.options.relocate.move_enabled = false;
        self.process_queue
            .set_kind_enabled(ProcessKind::MoveToSubdirectory, false);
    }
}
