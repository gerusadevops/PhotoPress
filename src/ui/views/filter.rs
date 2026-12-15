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
        self.process_queue.set_kind_enabled(kind, true);
        match kind {
            ProcessKind::Compression => self.options.compression.compression_enabled = true,
            ProcessKind::Watermark => self.options.watermark.watermark_enabled = true,
            ProcessKind::FilterFavorites => {}
        }
    }

    pub(crate) fn set_procedure_enabled(&mut self, kind: ProcessKind, enabled: bool) {
        if kind == ProcessKind::FilterFavorites {
            self.set_filter_favorites(enabled);
            return;
        }
        self.process_queue.set_kind_enabled(kind, enabled);
        match kind {
            ProcessKind::Compression => self.options.compression.compression_enabled = enabled,
            ProcessKind::Watermark => self.options.watermark.watermark_enabled = enabled,
            ProcessKind::FilterFavorites => {}
        }
    }
}
