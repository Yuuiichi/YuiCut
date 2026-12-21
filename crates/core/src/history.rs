use crate::model::Project;

#[derive(Debug, Clone)]
pub struct HistoryStack {
    undo_stack: Vec<Project>,
    redo_stack: Vec<Project>,
    max_entries: usize,
}

impl HistoryStack {
    pub fn new(max_entries: usize) -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            max_entries: max_entries.max(10),
        }
    }

    pub fn push(&mut self, snapshot: Project) {
        self.undo_stack.push(snapshot);
        if self.undo_stack.len() > self.max_entries {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    pub fn undo(&mut self, current: Project) -> Option<Project> {
        let prev = self.undo_stack.pop()?;
        self.redo_stack.push(current);
        Some(prev)
    }

    pub fn redo(&mut self, current: Project) -> Option<Project> {
        let next = self.redo_stack.pop()?;
        self.undo_stack.push(current);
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
}
