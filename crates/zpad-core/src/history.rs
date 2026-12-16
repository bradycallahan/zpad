//! Undo/redo transaction history with typing coalescing.

use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

const COALESCE_WINDOW: Duration = Duration::from_millis(650);

/// A single contiguous byte-range replacement in the rope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextEdit {
    /// Start byte offset in the buffer prior to applying this edit.
    pub offset: usize,
    /// Exact text removed at `offset` (empty for pure insert).
    pub deleted: String,
    /// Exact text inserted at `offset` (empty for pure delete).
    pub inserted: String,
}

impl TextEdit {
    /// Invert this edit for undo/redo traversal.
    pub fn invert(&self) -> Self {
        Self {
            offset: self.offset,
            deleted: self.inserted.clone(),
            inserted: self.deleted.clone(),
        }
    }
}

/// An atomic undoable/redoable group of edits (e.g. typing burst, multi-cursor edit, or Replace All).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transaction {
    pub edits: Vec<TextEdit>,
    pub cursor_before: usize,
    pub cursor_after: usize,
    pub coalesce_kind: CoalesceKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoalesceKind {
    None,
    InsertWord,
    DeleteBackward,
}

/// Linear undo/redo stack with optional single-step coalescing.
#[derive(Debug, Default)]
pub struct History {
    undo_stack: Vec<Transaction>,
    redo_stack: Vec<Transaction>,
    last_edit_at: Option<Instant>,
    saved_revision: usize,
    current_revision: usize,
}

impl History {
    pub fn new() -> Self {
        Self::default()
    }

    /// True if the document matches the last marked clean revision.
    pub fn is_clean(&self) -> bool {
        self.current_revision == self.saved_revision
    }

    /// Mark the current state as saved/clean.
    pub fn mark_saved(&mut self) {
        self.saved_revision = self.current_revision;
    }

    /// Reset revision tracking (e.g., when loading a file).
    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.last_edit_at = None;
        self.saved_revision = 0;
        self.current_revision = 0;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Record a new transaction, coalescing adjacent single-character typing when appropriate.
    pub fn push(&mut self, tx: Transaction) {
        self.redo_stack.clear();
        let now = Instant::now();
        let within_window = self
            .last_edit_at
            .is_some_and(|prev| now.duration_since(prev) <= COALESCE_WINDOW);
        self.last_edit_at = Some(now);

        if within_window
            && tx.edits.len() == 1
            && let Some(last) = self.undo_stack.last_mut()
            && last.edits.len() == 1
            && can_coalesce(last, &tx)
        {
            let new_edit = &tx.edits[0];
            let prev_edit = &mut last.edits[0];
            match tx.coalesce_kind {
                CoalesceKind::InsertWord => {
                    prev_edit.inserted.push_str(&new_edit.inserted);
                    last.cursor_after = tx.cursor_after;
                    return;
                }
                CoalesceKind::DeleteBackward => {
                    // Prepend newly deleted prefix before previously deleted text
                    let mut combined = new_edit.deleted.clone();
                    combined.push_str(&prev_edit.deleted);
                    prev_edit.offset = new_edit.offset;
                    prev_edit.deleted = combined;
                    last.cursor_after = tx.cursor_after;
                    return;
                }
                CoalesceKind::None => {}
            }
        }

        self.current_revision += 1;
        self.undo_stack.push(tx);
    }

    /// Pop the next transaction to undo, returning the inverse edits to apply.
    pub fn pop_undo(&mut self) -> Option<Transaction> {
        let tx = self.undo_stack.pop()?;
        self.last_edit_at = None;
        self.current_revision = self.current_revision.saturating_sub(1);
        let inverse = Transaction {
            edits: tx.edits.iter().rev().map(TextEdit::invert).collect(),
            cursor_before: tx.cursor_after,
            cursor_after: tx.cursor_before,
            coalesce_kind: CoalesceKind::None,
        };
        self.redo_stack.push(tx);
        Some(inverse)
    }

    /// Pop the next transaction to redo, returning the edits to re-apply.
    pub fn pop_redo(&mut self) -> Option<Transaction> {
        let tx = self.redo_stack.pop()?;
        self.last_edit_at = None;
        self.current_revision += 1;
        let forward = tx.clone();
        self.undo_stack.push(tx);
        Some(forward)
    }
}

fn can_coalesce(prev: &Transaction, next: &Transaction) -> bool {
    if prev.coalesce_kind == CoalesceKind::None || prev.coalesce_kind != next.coalesce_kind {
        return false;
    }
    let pe = &prev.edits[0];
    let ne = &next.edits[0];
    match next.coalesce_kind {
        CoalesceKind::InsertWord => {
            pe.deleted.is_empty()
                && ne.deleted.is_empty()
                && !ne.inserted.contains('\n')
                && !ne.inserted.chars().all(char::is_whitespace)
                && ne.offset == pe.offset + pe.inserted.len()
        }
        CoalesceKind::DeleteBackward => {
            pe.inserted.is_empty()
                && ne.inserted.is_empty()
                && !ne.deleted.contains('\n')
                && ne.offset + ne.deleted.len() == pe.offset
        }
        CoalesceKind::None => false,
    }
}
