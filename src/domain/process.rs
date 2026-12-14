use serde::{Deserialize, Serialize};

/// Mock process catalog. These entries are placeholders for future pipeline
/// stages and are only queued in the UI for now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessKind {
    AutoEnhance,
    Sharpen,
    Denoise,
    ColorProfile,
}

impl ProcessKind {
    pub const ALL: [Self; 4] = [
        Self::AutoEnhance,
        Self::Sharpen,
        Self::Denoise,
        Self::ColorProfile,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::AutoEnhance => "Auto enhance",
            Self::Sharpen => "Sharpen",
            Self::Denoise => "Denoise",
            Self::ColorProfile => "Color profile",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::AutoEnhance => "Balance exposure and contrast automatically.",
            Self::Sharpen => "Apply a subtle sharpening pass.",
            Self::Denoise => "Reduce high-ISO noise.",
            Self::ColorProfile => "Convert to a target color profile.",
        }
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
        assert!(queue.push(ProcessKind::Sharpen));
        assert!(!queue.push(ProcessKind::Sharpen));
        assert!(queue.push(ProcessKind::Denoise));

        let kinds: Vec<ProcessKind> = queue.items().iter().map(|item| item.kind).collect();
        assert_eq!(kinds, vec![ProcessKind::Sharpen, ProcessKind::Denoise]);
        assert!(queue.items().iter().all(|item| item.enabled));
    }

    #[test]
    fn queued_processes_toggle_their_binary_state() {
        let mut queue = ProcessQueue::default();
        queue.push(ProcessKind::AutoEnhance);
        queue.push(ProcessKind::ColorProfile);

        queue.set_enabled(1, false);
        assert!(queue.items()[0].enabled);
        assert!(!queue.items()[1].enabled);

        queue.set_enabled(99, false);
        assert_eq!(queue.len(), 2);
    }

    #[test]
    fn removing_a_process_updates_the_queue() {
        let mut queue = ProcessQueue::default();
        queue.push(ProcessKind::AutoEnhance);
        queue.push(ProcessKind::Sharpen);

        queue.remove(0);
        let kinds: Vec<ProcessKind> = queue.items().iter().map(|item| item.kind).collect();
        assert_eq!(kinds, vec![ProcessKind::Sharpen]);
        queue.remove(10);
        assert_eq!(queue.len(), 1);
    }
}
