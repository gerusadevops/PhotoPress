use crate::domain::options::ExportType;
use crate::domain::process::{ProcessCategory, ProcessKind};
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

    /// Returns why a procedure cannot be enabled right now, if it conflicts
    /// with the selected export type.
    pub(crate) fn procedure_block_reason(&self, kind: ProcessKind) -> Option<&'static str> {
        match kind.category() {
            ProcessCategory::Selection => None,
            ProcessCategory::ImageProcessing => self
                .options
                .export_type
                .is_relocation()
                .then_some("Select Export processed images first."),
            ProcessCategory::ExportType => None,
        }
    }

    pub(crate) fn set_export_type(&mut self, export_type: ExportType) {
        if self.options.export_type == export_type {
            return;
        }
        let previous = self.options.export_type;
        if export_type.is_relocation() {
            if !previous.is_relocation() {
                self.saved_processing_state = Some((
                    self.options.compression.compression_enabled,
                    self.options.watermark.watermark_enabled,
                ));
            }
            self.options.compression.compression_enabled = false;
            self.options.watermark.watermark_enabled = false;
            self.process_queue
                .set_kind_enabled(ProcessKind::Compression, false);
            self.process_queue
                .set_kind_enabled(ProcessKind::Watermark, false);
        } else if export_type == ExportType::ProcessedImages && previous.is_relocation() {
            if let Some((compression, watermark)) = self.saved_processing_state.take() {
                if self.process_queue.is_queued(ProcessKind::Compression) {
                    self.options.compression.compression_enabled = compression;
                    self.process_queue
                        .set_kind_enabled(ProcessKind::Compression, compression);
                }
                if self.process_queue.is_queued(ProcessKind::Watermark) {
                    self.options.watermark.watermark_enabled = watermark;
                    self.process_queue
                        .set_kind_enabled(ProcessKind::Watermark, watermark);
                }
            }
        }
        self.options.export_type = export_type;
        self.process_queue
            .set_export_type_kind(ProcessKind::from_export_type(export_type));
        self.refresh_count();
    }

    pub(crate) fn add_procedure(&mut self, kind: ProcessKind) {
        if kind == ProcessKind::FilterFavorites {
            self.set_filter_favorites(true);
            return;
        }
        if let Some(export_type) = kind.export_type() {
            self.set_export_type(export_type);
            return;
        }
        self.process_queue.push(kind);
        if self.procedure_block_reason(kind).is_some() {
            self.process_queue.set_kind_enabled(kind, false);
        } else {
            self.set_procedure_enabled(kind, true);
        }
    }

    pub(crate) fn set_procedure_enabled(&mut self, kind: ProcessKind, enabled: bool) {
        if enabled && self.procedure_block_reason(kind).is_some() {
            return;
        }
        match kind {
            ProcessKind::FilterFavorites => self.set_filter_favorites(enabled),
            ProcessKind::Compression => {
                self.process_queue
                    .set_kind_enabled(ProcessKind::Compression, enabled);
                self.options.compression.compression_enabled = enabled;
            }
            ProcessKind::Watermark => {
                self.process_queue
                    .set_kind_enabled(ProcessKind::Watermark, enabled);
                self.options.watermark.watermark_enabled = enabled;
            }
            ProcessKind::ExportProcessed
            | ProcessKind::CloneSubdirectory
            | ProcessKind::MoveSubdirectory => {}
        }
    }
}
