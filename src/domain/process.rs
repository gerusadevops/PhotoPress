use serde::{Deserialize, Serialize};

/// Catalog of procedures that can be queued in the export pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessKind {
    Compression,
    Watermark,
    FilterFavorites,
    CloneSubdirectory,
    MoveToSubdirectory,
}

impl ProcessKind {
    pub const ALL: [Self; 5] = [
        Self::Compression,
        Self::Watermark,
        Self::FilterFavorites,
        Self::CloneSubdirectory,
        Self::MoveToSubdirectory,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Compression => "Compression",
            Self::Watermark => "Watermark",
            Self::FilterFavorites => "Filter favorites",
            Self::CloneSubdirectory => "Clone in subdirectory",
            Self::MoveToSubdirectory => "Move to subdirectory",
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
            Self::CloneSubdirectory => {
                "Copy the original files byte for byte into the Output subfolder with their original names. Disables Compression and Watermark."
            }
            Self::MoveToSubdirectory => {
                "Move the original files byte for byte into the Output subfolder with their original names, removing them from the source folder. Disables Compression, Watermark and Clone in subdirectory."
            }
        }
    }

    /// Only procedures with editable settings can be collapsed into a summary.
    pub fn has_settings(self) -> bool {
        matches!(self, Self::Compression | Self::Watermark)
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
        assert!(!ProcessKind::FilterFavorites.has_settings());
        assert!(!ProcessKind::CloneSubdirectory.has_settings());
        assert!(!ProcessKind::MoveToSubdirectory.has_settings());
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
