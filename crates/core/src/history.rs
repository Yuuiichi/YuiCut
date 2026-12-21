use crate::model::Project;
use std::collections::VecDeque;

#[derive(Debug, Clone)]
pub struct HistoryStack {
    undo_stack: VecDeque<Project>,
    redo_stack: Vec<Project>,
    max_entries: usize,
}

impl HistoryStack {
    pub fn new(max_entries: usize) -> Self {
        Self {
            undo_stack: VecDeque::new(),
            redo_stack: Vec::new(),
            max_entries: max_entries.max(10),
        }
    }

    pub fn push(&mut self, snapshot: Project) {
        self.redo_stack.clear();
        if self.undo_stack.back() == Some(&snapshot) {
            return;
        }
        self.undo_stack.push_back(snapshot);
        if self.undo_stack.len() > self.max_entries {
            self.undo_stack.pop_front();
        }
    }

    pub fn undo(&mut self, current: Project) -> Option<Project> {
        let prev = self.undo_stack.pop_back()?;
        self.redo_stack.push(current);
        Some(prev)
    }

    pub fn redo(&mut self, current: Project) -> Option<Project> {
        let next = self.redo_stack.pop()?;
        self.undo_stack.push_back(current);
        if self.undo_stack.len() > self.max_entries {
            self.undo_stack.pop_front();
        }
        Some(next)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_undo_redo_cycle() {
        let mut hist = HistoryStack::new(20);
        let mut p = Project::new_default("v1");
        hist.push(p.clone());
        p.name = "v2".into();

        p = hist.undo(p).unwrap();
        assert_eq!(p.name, "v1");
        assert!(hist.can_redo());

        p = hist.redo(p).unwrap();
        assert_eq!(p.name, "v2");
        assert!(hist.can_undo());
    }

    #[test]
    fn test_history_dedup_and_bounded_eviction() {
        let mut hist = HistoryStack::new(10);
        let base = Project::new_default("v0");

        // Duplicate consecutive snapshots are ignored.
        hist.push(base.clone());
        hist.push(base.clone());
        assert_eq!(hist.undo_stack.len(), 1);

        // Push distinct snapshots past max_entries (10) using the same base IDs.
        for i in 1..=12 {
            let mut p = base.clone();
            p.name = format!("v{i}");
            hist.push(p);
            hist.push({
                let mut dup = base.clone();
                dup.name = format!("v{i}");
                dup
            });
        }
        assert_eq!(hist.undo_stack.len(), 10);

        // Verify oldest entries (v0, v1, v2) were evicted from the front.
        let mut current = base.clone();
        current.name = "current".into();
        let mut popped = Vec::new();
        while let Some(prev) = hist.undo(current) {
            popped.push(prev.name.clone());
            current = prev;
        }
        let expected: Vec<String> = (3..=12).rev().map(|i| format!("v{i}")).collect();
        assert_eq!(popped, expected);
        assert!(!hist.can_undo());
    }
}
