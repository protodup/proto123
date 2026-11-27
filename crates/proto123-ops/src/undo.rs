use crate::delta::Step;
use std::collections::VecDeque;

/// Default undo stack depth (SC-006 requires at least 100 steps).
pub const DEFAULT_CAPACITY: usize = 1_000;

/// Bounded undo/redo history of reversible [`Step`]s.
#[derive(Clone, Debug)]
pub struct UndoStack {
    undo: VecDeque<Step>,
    redo: Vec<Step>,
    capacity: usize,
}

impl Default for UndoStack {
    fn default() -> Self {
        Self::new()
    }
}

impl UndoStack {
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_CAPACITY)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            undo: VecDeque::new(),
            redo: Vec::new(),
            capacity,
        }
    }

    /// Records a new mutating step and discards any redo history (FR-018).
    /// Empty steps are ignored so no-op commands create no undo step.
    pub fn push(&mut self, step: Step) {
        if step.is_empty() {
            return;
        }
        self.redo.clear();
        if self.capacity == 0 {
            return;
        }
        if self.undo.len() == self.capacity {
            self.undo.pop_front();
        }
        self.undo.push_back(step);
    }

    /// Pops the most recent step for undoing and moves it to the redo stack.
    pub fn undo(&mut self) -> Option<Step> {
        let step = self.undo.pop_back()?;
        self.redo.push(step.clone());
        Some(step)
    }

    /// Pops the most recently undone step for redoing and moves it back to the undo stack.
    pub fn redo(&mut self) -> Option<Step> {
        let step = self.redo.pop()?;
        if self.capacity > 0 {
            if self.undo.len() == self.capacity {
                self.undo.pop_front();
            }
            self.undo.push_back(step.clone());
        }
        Some(step)
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }
}
