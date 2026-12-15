use serde::{Deserialize, Serialize};

use crate::domain::options::ExportType;

/// Catalog of procedures that can be queued in the export pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessKind {
    Compression,
    Watermark,
    FilterFavorites,
    ExportProcessed,
    CloneSubdirectory,
    MoveSubdirectory,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProcessCategory {
    Selection,
    ImageProcessing,
    ExportType,
}

impl ProcessCategory {
    pub const ALL: [Self; 3] = [
        Self::Selection,
        Self::ImageProcessing,
        Self::ExportType,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Selection => "Selection",
            Self::ImageProcessing => "Image processing",
            Self::ExportType => "Export Type",
        }
    }
}

impl ProcessKind {
    pub const ALL: [Self; 6] = [
        Self::Compression,
        Self::Watermark,
        Self::FilterFavorites,
        Self::ExportProcessed,
        Self::CloneSubdirectory,
        Self::MoveSubdirectory,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Compression => "Compression",
            Self::Watermark => "Watermark",
            Self::FilterFavorites => "Filter favorites",
            Self::ExportProcessed => "Export processed images",
            Self::CloneSubdirectory => "Clone in subdirectory",
            Self::MoveSubdirectory => "Move to subdirectory",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Compression => {
                "Re-encode JPEGs as JPEG, HEIF, or PNG and optionally limit their longest side."
            }
            Self::Watermark => "Draw a watermark on the exported photos.",
            Self::FilterFavorites => {
                "Export only the photos marked as favorites (press M or click the thumbnail marker)."
            }
            Self::ExportProcessed => {
                "Write the processed images to the configured output subfolder."
            }
            Self::CloneSubdirectory => {
                "Copy the original files byte for byte into their own output subfolder."
            }
            Self::MoveSubdirectory => {
                "Move the original files byte for byte into their own output subfolder."
            }
        }
    }

    pub fn category(self) -> ProcessCategory {
        match self {
            Self::FilterFavorites => ProcessCategory::Selection,
            Self::Compression | Self::Watermark => ProcessCategory::ImageProcessing,
            Self::ExportProcessed | Self::CloneSubdirectory | Self::MoveSubdirectory => {
                ProcessCategory::ExportType
            }
        }
    }

    pub fn is_relocation(self) -> bool {
        matches!(self, Self::CloneSubdirectory | Self::MoveSubdirectory)
    }

    pub fn export_type(self) -> Option<ExportType> {
        match self {
            Self::ExportProcessed => Some(ExportType::ProcessedImages),
            Self::CloneSubdirectory => Some(ExportType::CloneSubdirectory),
            Self::MoveSubdirectory => Some(ExportType::MoveSubdirectory),
            Self::Compression | Self::Watermark | Self::FilterFavorites => None,
        }
    }

    pub fn from_export_type(export_type: ExportType) -> Self {
        match export_type {
            ExportType::ProcessedImages => Self::ExportProcessed,
            ExportType::CloneSubdirectory => Self::CloneSubdirectory,
            ExportType::MoveSubdirectory => Self::MoveSubdirectory,
        }
    }

    /// Relocation export types cannot be combined with image processing.
    pub fn conflicts_with(self, other: Self) -> bool {
        (self.is_relocation() && other.category() == ProcessCategory::ImageProcessing)
            || (other.is_relocation() && self.category() == ProcessCategory::ImageProcessing)
    }

    /// Procedures with editable settings can be collapsed into a summary.
    pub fn has_settings(self) -> bool {
        !matches!(self, Self::FilterFavorites)
    }
}

/// A process placed in the queue, with its own binary enabled/disabled state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueuedProcess {
    pub kind: ProcessKind,
    pub enabled: bool,
}

/// Ordered list of processes queued by the user.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProcessQueue {
    items: Vec<QueuedProcess>,
}

impl ProcessQueue {
    pub fn items(&self) -> &[QueuedProcess] {
        &self.items
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn is_queued(&self, kind: ProcessKind) -> bool {
        self.items.iter().any(|item| item.kind == kind)
    }

    /// Adds a process unless it is already queued.
    pub fn push(&mut self, kind: ProcessKind) -> bool {
        if self.is_queued(kind) {
            return false;
        }
        self.items.push(QueuedProcess {
            kind,
            enabled: true,
        });
        true
    }

    pub fn set_enabled(&mut self, index: usize, enabled: bool) {
        if let Some(item) = self.items.get_mut(index) {
            item.enabled = enabled;
        }
    }

    pub fn index_of(&self, kind: ProcessKind) -> Option<usize> {
        self.items.iter().position(|item| item.kind == kind)
    }

    pub fn set_kind_enabled(&mut self, kind: ProcessKind, enabled: bool) -> bool {
        if let Some(index) = self.index_of(kind) {
            self.items[index].enabled = enabled;
            true
        } else {
            false
        }
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.items.len() {
            self.items.remove(index);
        }
    }

    /// Replaces the single Export Type slot with `kind`.
    pub fn set_export_type_kind(&mut self, kind: ProcessKind) {
        self.items
            .retain(|item| item.kind.category() != ProcessCategory::ExportType);
        self.items.push(QueuedProcess {
            kind,
            enabled: true,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_ignores_duplicates_and_preserves_order() {
        let mut queue = ProcessQueue::default();
        assert!(queue.push(ProcessKind::Watermark));
        assert!(!queue.push(ProcessKind::Watermark));
        assert!(queue.push(ProcessKind::FilterFavorites));

        let kinds: Vec<ProcessKind> = queue.items().iter().map(|item| item.kind).collect();
        assert_eq!(kinds, vec![ProcessKind::Watermark, ProcessKind::FilterFavorites]);
        assert!(queue.items().iter().all(|item| item.enabled));
    }

    #[test]
    fn queued_processes_toggle_their_binary_state() {
        let mut queue = ProcessQueue::default();
        queue.push(ProcessKind::Compression);
        queue.push(ProcessKind::Watermark);

        queue.set_enabled(1, false);
        assert!(queue.items()[0].enabled);
        assert!(!queue.items()[1].enabled);

        queue.set_enabled(99, false);
        assert_eq!(queue.len(), 2);
    }

    #[test]
    fn removing_a_process_updates_the_queue() {
        let mut queue = ProcessQueue::default();
        queue.push(ProcessKind::Compression);
        queue.push(ProcessKind::Watermark);

        queue.remove(0);
        let kinds: Vec<ProcessKind> = queue.items().iter().map(|item| item.kind).collect();
        assert_eq!(kinds, vec![ProcessKind::Watermark]);
        queue.remove(10);
        assert_eq!(queue.len(), 1);
    }

    #[test]
    fn only_processes_with_settings_support_collapsing() {
        assert!(ProcessKind::Compression.has_settings());
        assert!(ProcessKind::Watermark.has_settings());
        assert!(ProcessKind::ExportProcessed.has_settings());
        assert!(ProcessKind::CloneSubdirectory.has_settings());
        assert!(ProcessKind::MoveSubdirectory.has_settings());
        assert!(!ProcessKind::FilterFavorites.has_settings());
    }

    #[test]
    fn processing_and_relocation_export_types_are_mutually_exclusive() {
        assert_eq!(
            ProcessKind::FilterFavorites.category(),
            ProcessCategory::Selection
        );
        assert_eq!(
            ProcessKind::Compression.category(),
            ProcessCategory::ImageProcessing
        );
        assert_eq!(
            ProcessKind::Watermark.category(),
            ProcessCategory::ImageProcessing
        );
        assert_eq!(
            ProcessKind::ExportProcessed.category(),
            ProcessCategory::ExportType
        );

        assert!(ProcessKind::Compression.conflicts_with(ProcessKind::CloneSubdirectory));
        assert!(ProcessKind::MoveSubdirectory.conflicts_with(ProcessKind::Watermark));
        assert!(!ProcessKind::Compression.conflicts_with(ProcessKind::Watermark));
        assert!(!ProcessKind::Compression.conflicts_with(ProcessKind::ExportProcessed));
        assert!(!ProcessKind::FilterFavorites.conflicts_with(ProcessKind::CloneSubdirectory));
    }

    #[test]
    fn export_type_slot_replaces_previous_export_kind() {
        let mut queue = ProcessQueue::default();
        queue.push(ProcessKind::Compression);
        queue.set_export_type_kind(ProcessKind::ExportProcessed);
        queue.set_export_type_kind(ProcessKind::CloneSubdirectory);

        let export_kinds: Vec<ProcessKind> = queue
            .items()
            .iter()
            .map(|item| item.kind)
            .filter(|kind| kind.category() == ProcessCategory::ExportType)
            .collect();
        assert_eq!(export_kinds, vec![ProcessKind::CloneSubdirectory]);
        assert!(queue.is_queued(ProcessKind::Compression));
    }

    #[test]
    fn filter_favorites_can_be_queued_and_toggled_by_kind() {
        let mut queue = ProcessQueue::default();
        assert!(queue.push(ProcessKind::FilterFavorites));
        assert_eq!(queue.index_of(ProcessKind::FilterFavorites), Some(0));
        assert!(queue.set_kind_enabled(ProcessKind::FilterFavorites, false));
        assert!(!queue.items()[0].enabled);
        assert!(!queue.set_kind_enabled(ProcessKind::Compression, true));
    }
}
