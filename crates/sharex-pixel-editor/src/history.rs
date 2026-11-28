//! Undo history made of whole-sprite states that share their unchanged buffers (`History` in `Core/Sprite.cs`).
//!
//! The C# history holds its sprite and restores it itself; here the sprite owns the history, so the calls that change
//! the sprite are on [`crate::Sprite`] (`init_history`, `push_history`, `undo`, `redo`, `jump_to`, `revert`). The C#
//! `Changed` event is [`History::revision`], which grows wherever C# raises the event.

use std::collections::HashSet;
use std::sync::Arc;

use crate::sprite::SpriteState;

#[derive(Debug)]
pub struct History {
    entries: Vec<(String, Arc<SpriteState>)>,
    index: i32,
    saved: Option<Arc<SpriteState>>,
    max_states: i32,
    memory_budget: i64,
    revision: u64,
}

impl Default for History {
    fn default() -> Self {
        Self::new()
    }
}

impl History {
    pub fn new() -> Self {
        Self { entries: Vec::new(), index: -1, saved: None, max_states: 100, memory_budget: 768 * 1024 * 1024, revision: 0 }
    }

    /// How many states are kept (at least 2).
    pub fn max_states(&self) -> i32 {
        self.max_states
    }

    pub fn set_max_states(&mut self, value: i32) {
        self.max_states = value;
    }

    /// Memory the buffers of all states may use before the oldest states are dropped.
    pub fn memory_budget(&self) -> i64 {
        self.memory_budget
    }

    pub fn set_memory_budget(&mut self, value: i64) {
        self.memory_budget = value;
    }

    /// The entry the sprite is at, or -1 before the history is started.
    pub fn index(&self) -> i32 {
        self.index
    }

    pub fn count(&self) -> usize {
        self.entries.len()
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(name, _)| name.as_str())
    }

    pub fn can_undo(&self) -> bool {
        self.index > 0
    }

    pub fn can_redo(&self) -> bool {
        self.index < self.entries.len() as i32 - 1
    }

    pub fn undo_name(&self) -> Option<&str> {
        self.can_undo().then(|| self.entries[self.index as usize].0.as_str())
    }

    pub fn redo_name(&self) -> Option<&str> {
        self.can_redo().then(|| self.entries[(self.index + 1) as usize].0.as_str())
    }

    pub fn is_modified(&self) -> bool {
        self.index >= 0 && !self.saved.as_ref().is_some_and(|s| Arc::ptr_eq(s, &self.entries[self.index as usize].1))
    }

    /// The state the sprite is at; a different `Arc` after every change, undo or redo.
    pub fn current_state(&self) -> Option<&Arc<SpriteState>> {
        (self.index >= 0).then(|| &self.entries[self.index as usize].1)
    }

    /// Grows wherever the C# history raises `Changed`.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn changed(&mut self) {
        self.revision += 1;
    }

    pub(crate) fn initialize(&mut self, name: &str, state: Arc<SpriteState>) {
        self.entries.clear();
        self.saved = Some(state.clone());
        self.entries.push((name.to_owned(), state));
        self.index = 0;
        self.changed();
    }

    pub fn mark_saved(&mut self) {
        if self.index >= 0 {
            self.saved = Some(self.entries[self.index as usize].1.clone());
        }
        self.changed();
    }

    /// Marks the sprite as changed even when it is back at the saved state (for example after importing).
    pub fn mark_modified(&mut self) {
        self.saved = None;
    }

    pub(crate) fn push(&mut self, name: &str, state: Arc<SpriteState>) {
        let keep = (self.index + 1).max(0) as usize;
        self.entries.truncate(keep);
        self.entries.push((name.to_owned(), state));
        self.index = self.entries.len() as i32 - 1;
        self.trim();
        self.changed();
    }

    fn trim(&mut self) {
        while self.entries.len() as i32 > self.max_states.max(2) {
            self.entries.remove(0);
            self.index -= 1;
        }
        while self.entries.len() > 2 && self.memory_use() > self.memory_budget {
            self.entries.remove(0);
            self.index -= 1;
        }
    }

    /// The bytes of the distinct buffers all states use.
    pub fn memory_use(&self) -> i64 {
        let mut seen = HashSet::new();
        let mut total = 0;
        for (_, state) in &self.entries {
            for buffer in state.buffers() {
                if seen.insert(Arc::as_ptr(buffer)) {
                    total += buffer.byte_size();
                }
            }
        }
        total
    }

    /// Moves to an entry and gives its state for the sprite to restore, or `None` when the index is out of range or
    /// already current.
    pub(crate) fn move_to(&mut self, index: i32) -> Option<Arc<SpriteState>> {
        if index < 0 || index >= self.entries.len() as i32 || index == self.index {
            return None;
        }
        self.index = index;
        self.changed();
        Some(self.entries[index as usize].1.clone())
    }
}
