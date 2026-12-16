//! Core headless document model combining `crop::Rope`, encoding, EOL, and undo/redo.

use crate::encoding::{LineEnding, TextEncoding, decode_bytes, encode_text};
use crate::history::{CoalesceKind, History, TextEdit, Transaction};
use crate::search::{SearchError, SearchMatch, SearchOptions, find_all};
use crop::Rope;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use thiserror::Error;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, Error)]
pub enum DocumentError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("Search error: {0}")]
    Search(#[from] SearchError),
}

/// 1-based line and column coordinates for status display.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorPosition {
    pub line: usize,
    pub column: usize,
    pub byte_offset: usize,
}

/// Headless text document backing a Zpad tab.
#[derive(Debug)]
pub struct Document {
    id: String,
    title: String,
    path: Option<PathBuf>,
    rope: Rope,
    encoding: TextEncoding,
    line_ending: LineEnding,
    had_lossy_bytes: bool,
    cursor_byte: usize,
    selection_anchor: Option<usize>,
    history: History,
}

impl Document {
    /// Create a new empty scratchpad document with the given untitled label.
    pub fn new_untitled(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            path: None,
            rope: Rope::new(),
            encoding: TextEncoding::Utf8,
            line_ending: LineEnding::default(),
            had_lossy_bytes: false,
            cursor_byte: 0,
            selection_anchor: None,
            history: History::new(),
        }
    }

    /// Create a document from decoded UTF-8 text (normalized to LF internally).
    pub fn from_text(
        id: impl Into<String>,
        title: impl Into<String>,
        path: Option<PathBuf>,
        text_lf: &str,
        encoding: TextEncoding,
        line_ending: LineEnding,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            path,
            rope: Rope::from(text_lf),
            encoding,
            line_ending,
            had_lossy_bytes: false,
            cursor_byte: 0,
            selection_anchor: None,
            history: History::new(),
        }
    }

    /// Decode raw file bytes into a new `Document`.
    pub fn from_bytes(
        id: impl Into<String>,
        title: impl Into<String>,
        path: Option<PathBuf>,
        raw: &[u8],
    ) -> Self {
        let report = decode_bytes(raw);
        let mut doc = Self::from_text(
            id,
            title,
            path,
            &report.text,
            report.encoding,
            report.line_ending,
        );
        doc.had_lossy_bytes = report.had_lossy_bytes;
        doc
    }

    /// Load a file from disk into a `Document`.
    pub fn load_from_path(
        id: impl Into<String>,
        path: impl AsRef<Path>,
    ) -> Result<Self, DocumentError> {
        let path_ref = path.as_ref();
        let bytes = fs::read(path_ref)?;
        let title = path_ref
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Untitled".to_owned());
        Ok(Self::from_bytes(
            id,
            title,
            Some(path_ref.to_path_buf()),
            &bytes,
        ))
    }

    /// Serialize the document bytes using its active encoding and line-ending style.
    pub fn to_bytes(&self) -> Vec<u8> {
        encode_text(&self.rope.to_string(), self.encoding, self.line_ending)
    }

    /// Save the document to `target_path` (updating path, title, and clean state).
    pub fn save_to_path(&mut self, target_path: impl AsRef<Path>) -> Result<(), DocumentError> {
        let path_ref = target_path.as_ref();
        let encoded = self.to_bytes();
        fs::write(path_ref, encoded)?;
        self.path = Some(path_ref.to_path_buf());
        if let Some(name) = path_ref.file_name() {
            self.title = name.to_string_lossy().into_owned();
        }
        self.had_lossy_bytes = false;
        self.history.mark_saved();
        Ok(())
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn rope(&self) -> &Rope {
        &self.rope
    }

    pub fn encoding(&self) -> TextEncoding {
        self.encoding
    }

    pub fn set_encoding(&mut self, encoding: TextEncoding) {
        self.encoding = encoding;
    }

    pub fn line_ending(&self) -> LineEnding {
        self.line_ending
    }

    pub fn set_line_ending(&mut self, line_ending: LineEnding) {
        self.line_ending = line_ending;
    }

    pub fn had_lossy_bytes(&self) -> bool {
        self.had_lossy_bytes
    }

    pub fn is_dirty(&self) -> bool {
        !self.history.is_clean()
    }

    pub fn mark_saved(&mut self) {
        self.history.mark_saved();
    }

    pub fn byte_len(&self) -> usize {
        self.rope.byte_len()
    }

    /// Total logical line count (always at least 1, even for an empty buffer).
    pub fn line_count(&self) -> usize {
        self.rope.line_len().max(1)
    }

    /// Extract a single line without trailing `\n` (0-based `line_idx`).
    pub fn line_text(&self, line_idx: usize) -> Option<String> {
        if line_idx >= self.line_count() {
            return None;
        }
        Some(self.rope.line(line_idx).to_string())
    }

    /// Extract a bounded viewport window of lines `[start_line .. start_line + max_lines]`,
    /// truncating individual ultra-long lines to `max_line_bytes` on a UTF-8 boundary.
    pub fn viewport_lines(
        &self,
        start_line: usize,
        max_lines: usize,
        max_line_bytes: usize,
    ) -> Vec<(usize, String, bool)> {
        let total = self.line_count();
        let end = start_line.saturating_add(max_lines).min(total);
        let mut out = Vec::with_capacity(end.saturating_sub(start_line));
        for idx in start_line..end {
            let line = self.rope.line(idx);
            let blen = line.byte_len();
            if blen <= max_line_bytes {
                out.push((idx, line.to_string(), false));
            } else {
                let mut prefix = String::new();
                for ch in line.chars() {
                    if prefix.len() + ch.len_utf8() > max_line_bytes {
                        break;
                    }
                    prefix.push(ch);
                }
                out.push((idx, prefix, true));
            }
        }
        out
    }

    pub fn text(&self) -> String {
        self.rope.to_string()
    }

    /// Replace full buffer text (recording a single undoable transaction).
    pub fn replace_all_text(&mut self, new_text_lf: &str) {
        let old = self.rope.to_string();
        if old == new_text_lf {
            return;
        }
        let cursor_before = self.cursor_byte;
        let cursor_after = new_text_lf.len().min(self.cursor_byte);
        self.rope.replace(0..self.rope.byte_len(), new_text_lf);
        self.cursor_byte = cursor_after;
        self.selection_anchor = None;
        self.history.push(Transaction {
            edits: vec![TextEdit {
                offset: 0,
                deleted: old,
                inserted: new_text_lf.to_owned(),
            }],
            cursor_before,
            cursor_after,
            coalesce_kind: CoalesceKind::None,
        });
    }

    pub fn cursor_byte(&self) -> usize {
        self.cursor_byte
    }

    pub fn set_cursor_byte(&mut self, byte: usize, extend_selection: bool) {
        let clamped = self.clamp_to_char_boundary(byte);
        if extend_selection {
            if self.selection_anchor.is_none() {
                self.selection_anchor = Some(self.cursor_byte);
            }
        } else {
            self.selection_anchor = None;
        }
        self.cursor_byte = clamped;
    }

    pub fn selection_range(&self) -> Option<(usize, usize)> {
        self.selection_anchor.and_then(|a| {
            if a == self.cursor_byte {
                None
            } else {
                Some((a.min(self.cursor_byte), a.max(self.cursor_byte)))
            }
        })
    }

    pub fn selected_text(&self) -> Option<String> {
        let (a, b) = self.selection_range()?;
        Some(self.rope.byte_slice(a..b).to_string())
    }

    /// 1-based cursor line and grapheme column.
    pub fn cursor_position(&self) -> CursorPosition {
        let line_idx = self.rope.line_of_byte(self.cursor_byte);
        let line_start = self.rope.byte_of_line(line_idx);
        let prefix = self
            .rope
            .byte_slice(line_start..self.cursor_byte)
            .to_string();
        let col = prefix.graphemes(true).count() + 1;
        CursorPosition {
            line: line_idx + 1,
            column: col,
            byte_offset: self.cursor_byte,
        }
    }

    /// Insert text at cursor (replacing active selection if present).
    pub fn insert_text(&mut self, text: &str) {
        let (start, end) = self
            .selection_range()
            .unwrap_or((self.cursor_byte, self.cursor_byte));
        let coalesce = if start == end && text.chars().count() == 1 && !text.contains('\n') {
            CoalesceKind::InsertWord
        } else {
            CoalesceKind::None
        };
        self.apply_replace(start, end, text, coalesce);
    }

    /// Delete one grapheme (or active selection) backward from the cursor.
    pub fn backspace(&mut self) {
        if let Some((start, end)) = self.selection_range() {
            self.apply_replace(start, end, "", CoalesceKind::None);
            return;
        }
        if self.cursor_byte == 0 {
            return;
        }
        let line_idx = self.rope.line_of_byte(self.cursor_byte);
        let line_start = self.rope.byte_of_line(line_idx);
        let prev_byte = if self.cursor_byte == line_start {
            self.cursor_byte - 1 // cross `\n`
        } else {
            let prefix = self
                .rope
                .byte_slice(line_start..self.cursor_byte)
                .to_string();
            let last_g_len = prefix.graphemes(true).next_back().map_or(1, str::len);
            self.cursor_byte - last_g_len
        };
        self.apply_replace(
            prev_byte,
            self.cursor_byte,
            "",
            CoalesceKind::DeleteBackward,
        );
    }

    /// Delete one grapheme (or active selection) forward from the cursor.
    pub fn delete_forward(&mut self) {
        if let Some((start, end)) = self.selection_range() {
            self.apply_replace(start, end, "", CoalesceKind::None);
            return;
        }
        let total = self.rope.byte_len();
        if self.cursor_byte >= total {
            return;
        }
        let next_nl = self.rope.byte_slice(self.cursor_byte..total);
        let first_line = next_nl
            .lines()
            .next()
            .map(|s| s.to_string())
            .unwrap_or_default();
        let next_byte = if first_line.is_empty() {
            self.cursor_byte + 1
        } else {
            let g_len = first_line.graphemes(true).next().map_or(1, str::len);
            self.cursor_byte + g_len
        };
        self.apply_replace(self.cursor_byte, next_byte, "", CoalesceKind::None);
    }

    /// Undo the latest transaction.
    pub fn undo(&mut self) -> bool {
        let Some(tx) = self.history.pop_undo() else {
            return false;
        };
        self.apply_transaction_raw(&tx);
        true
    }

    /// Redo the latest undone transaction.
    pub fn redo(&mut self) -> bool {
        let Some(tx) = self.history.pop_redo() else {
            return false;
        };
        self.apply_transaction_raw(&tx);
        true
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    /// Search the entire rope for `query`.
    pub fn find_all(
        &self,
        query: &str,
        opts: &SearchOptions,
    ) -> Result<Vec<SearchMatch>, DocumentError> {
        Ok(find_all(&self.rope, query, opts)?)
    }

    /// Atomically replace all matches of `query` with `replacement` as a single undo step.
    pub fn replace_all(
        &mut self,
        query: &str,
        replacement: &str,
        opts: &SearchOptions,
    ) -> Result<usize, DocumentError> {
        let matches = find_all(&self.rope, query, opts)?;
        if matches.is_empty() {
            return Ok(0);
        }
        let count = matches.len();
        let cursor_before = self.cursor_byte;

        // Build edits in reverse order so earlier offsets stay valid when applied sequentially,
        // or compute resulting string in one O(N) pass for maximum speed on thousands of matches.
        let src = self.rope.to_string();
        let mut out = String::with_capacity(src.len());
        let mut last = 0usize;
        for m in &matches {
            out.push_str(&src[last..m.start]);
            out.push_str(replacement);
            last = m.end;
        }
        out.push_str(&src[last..]);

        self.rope.replace(0..self.rope.byte_len(), &out);
        let cursor_after = cursor_before.min(self.rope.byte_len());
        self.cursor_byte = cursor_after;
        self.selection_anchor = None;
        self.history.push(Transaction {
            edits: vec![TextEdit {
                offset: 0,
                deleted: src,
                inserted: out,
            }],
            cursor_before,
            cursor_after,
            coalesce_kind: CoalesceKind::None,
        });
        Ok(count)
    }

    fn apply_replace(
        &mut self,
        start: usize,
        end: usize,
        inserted: &str,
        coalesce_kind: CoalesceKind,
    ) {
        let cursor_before = self.cursor_byte;
        let deleted = self.rope.byte_slice(start..end).to_string();
        self.rope.replace(start..end, inserted);
        let cursor_after = start + inserted.len();
        self.cursor_byte = cursor_after;
        self.selection_anchor = None;
        self.history.push(Transaction {
            edits: vec![TextEdit {
                offset: start,
                deleted,
                inserted: inserted.to_owned(),
            }],
            cursor_before,
            cursor_after,
            coalesce_kind,
        });
    }

    fn apply_transaction_raw(&mut self, tx: &Transaction) {
        for edit in &tx.edits {
            let end = edit.offset + edit.deleted.len();
            self.rope.replace(edit.offset..end, &edit.inserted);
        }
        self.cursor_byte = self.clamp_to_char_boundary(tx.cursor_after);
        self.selection_anchor = None;
    }

    fn clamp_to_char_boundary(&self, byte: usize) -> usize {
        let mut b = byte.min(self.rope.byte_len());
        while b > 0 && !self.rope.is_char_boundary(b) {
            b -= 1;
        }
        b
    }
}
