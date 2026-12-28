//! The screen rows with a mark on every row that may have changed since the marks were cleared.

use super::types::Cell;
use std::ops::{Deref, Index, IndexMut};

pub(crate) struct Grid {
    rows: Vec<Vec<Cell>>,
    dirty: Vec<bool>,
}

impl Grid {
    /// Every row starts marked.
    pub(crate) fn new(rows: Vec<Vec<Cell>>) -> Self {
        let dirty = vec![true; rows.len()];
        Self { rows, dirty }
    }

    /// Rows move, so every row is marked.
    pub(crate) fn remove(&mut self, at: usize) -> Vec<Cell> {
        self.dirty.fill(true);
        self.dirty.pop();
        self.rows.remove(at)
    }

    /// Rows move, so every row is marked.
    pub(crate) fn insert(&mut self, at: usize, row: Vec<Cell>) {
        self.dirty.fill(true);
        self.dirty.push(true);
        self.rows.insert(at, row);
    }

    /// Whether the row may differ from how it was when the marks were last cleared.
    pub(crate) fn is_dirty(&self, row: usize) -> bool {
        self.dirty.get(row).copied().unwrap_or(true)
    }

    pub(crate) fn clear_marks(&mut self) {
        self.dirty.fill(false);
    }
}

impl Deref for Grid {
    type Target = Vec<Vec<Cell>>;
    fn deref(&self) -> &Self::Target {
        &self.rows
    }
}

impl Index<usize> for Grid {
    type Output = Vec<Cell>;
    fn index(&self, row: usize) -> &Self::Output {
        &self.rows[row]
    }
}

/// Every write goes through here, so the row is marked.
impl IndexMut<usize> for Grid {
    fn index_mut(&mut self, row: usize) -> &mut Self::Output {
        self.dirty[row] = true;
        &mut self.rows[row]
    }
}
