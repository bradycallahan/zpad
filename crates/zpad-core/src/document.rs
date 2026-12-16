//! Core headless document model combining `crop::Rope`, encoding, EOL, and undo/redo.

use crate::encoding::{LineEnding, TextEncoding, decode_bytes, encode_text};
use crate::history::{CoalesceKind, History, TextEdit, Transaction};
use crate::search::{SearchError, SearchMatch, SearchOptions, find_all};
use crop::Rope;
use std::collections::BTreeSet;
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
    preferred_col: Option<usize>,
    bookmarks: BTreeSet<usize>,
    revision: u64,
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
            preferred_col: None,
            bookmarks: BTreeSet::new(),
            revision: 0,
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
            preferred_col: None,
            bookmarks: BTreeSet::new(),
            revision: 0,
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

    /// Monotonic edit counter incremented on every buffer change (used by caches).
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Check whether 0-based `line_idx` is bookmarked.
    pub fn is_bookmarked(&self, line_idx: usize) -> bool {
        self.bookmarks.contains(&line_idx)
    }

    pub fn bookmark_count(&self) -> usize {
        self.bookmarks.len()
    }

    /// Toggle bookmark on 0-based `line_idx`.
    pub fn toggle_bookmark(&mut self, line_idx: usize) {
        let idx = line_idx.min(self.line_count().saturating_sub(1));
        if !self.bookmarks.remove(&idx) {
            self.bookmarks.insert(idx);
        }
    }

    /// Toggle bookmark on the cursor's current line (`Ctrl+F2`).
    pub fn toggle_bookmark_at_cursor(&mut self) {
        let line_idx = self.line_of_byte(self.cursor_byte);
        self.toggle_bookmark(line_idx);
    }

    /// Jump to the next/previous bookmarked line (`F2` / `Shift+F2`).
    pub fn jump_bookmark(&mut self, forward: bool) -> bool {
        if self.bookmarks.is_empty() {
            return false;
        }
        let cur = self.line_of_byte(self.cursor_byte);
        let target = if forward {
            self.bookmarks
                .range((cur + 1)..)
                .next()
                .or_else(|| self.bookmarks.iter().next())
                .copied()
        } else {
            self.bookmarks
                .range(..cur)
                .next_back()
                .or_else(|| self.bookmarks.iter().next_back())
                .copied()
        };
        if let Some(line) = target {
            self.goto_line(line + 1);
            return true;
        }
        false
    }

    pub fn clear_bookmarks(&mut self) {
        self.bookmarks.clear();
    }

    /// Invert bookmark state across every line in the document.
    pub fn inverse_bookmarks(&mut self) {
        let total = self.line_count();
        let mut next = BTreeSet::new();
        for idx in 0..total {
            if !self.bookmarks.contains(&idx) {
                next.insert(idx);
            }
        }
        self.bookmarks = next;
    }

    /// Reload contents from `self.path` on disk, resetting history.
    pub fn reload_from_disk(&mut self) -> Result<bool, DocumentError> {
        let Some(ref path) = self.path else {
            return Ok(false);
        };
        let bytes = fs::read(path)?;
        let report = decode_bytes(&bytes);
        self.rope = Rope::from(report.text.as_str());
        self.encoding = report.encoding;
        self.line_ending = report.line_ending;
        self.had_lossy_bytes = report.had_lossy_bytes;
        self.cursor_byte = self.clamp_to_char_boundary(self.cursor_byte);
        self.selection_anchor = None;
        self.preferred_col = None;
        self.bookmarks.clear();
        self.history.clear();
        self.revision += 1;
        Ok(true)
    }

    /// Find matching brace `() [] {}` for the delimiter at or immediately before `cursor_byte` (`Ctrl+B`).
    pub fn matching_brace_byte(&self) -> Option<usize> {
        let src = self.rope.to_string();
        let bytes = src.as_bytes();
        if bytes.is_empty() {
            return None;
        }
        let probe = if self.cursor_byte < bytes.len()
            && matches!(
                bytes[self.cursor_byte],
                b'(' | b')' | b'[' | b']' | b'{' | b'}'
            ) {
            self.cursor_byte
        } else if self.cursor_byte > 0
            && matches!(
                bytes[self.cursor_byte - 1],
                b'(' | b')' | b'[' | b']' | b'{' | b'}'
            )
        {
            self.cursor_byte - 1
        } else {
            return None;
        };

        let ch = bytes[probe];
        let (target, forward) = match ch {
            b'(' => (b')', true),
            b'[' => (b']', true),
            b'{' => (b'}', true),
            b')' => (b'(', false),
            b']' => (b'[', false),
            b'}' => (b'{', false),
            _ => return None,
        };

        let mut depth = 0isize;
        if forward {
            for (i, &b) in bytes.iter().enumerate().skip(probe) {
                if b == ch {
                    depth += 1;
                } else if b == target {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
            }
        } else {
            for i in (0..=probe).rev() {
                let b = bytes[i];
                if b == ch {
                    depth += 1;
                } else if b == target {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
            }
        }
        None
    }

    /// Toggle line comment prefix (e.g. `// `) across current line or selected lines (`Ctrl+Q`).
    pub fn toggle_line_comment(&mut self, prefix: &str) {
        let (sel_start, sel_end) = self
            .selection_range()
            .unwrap_or((self.cursor_byte, self.cursor_byte));
        let first_line = self.line_of_byte(sel_start);
        let last_line = self.line_of_byte(sel_end);
        let (block_start, _) = self.line_content_range(first_line);
        let (_, block_end) = self.line_content_range(last_line);
        let block = self.rope.byte_slice(block_start..block_end).to_string();
        let trimmed_prefix = prefix.trim_end();
        let all_commented = block
            .split('\n')
            .filter(|l| !l.trim().is_empty())
            .all(|l| l.trim_start().starts_with(trimmed_prefix));

        let updated: Vec<String> = block
            .split('\n')
            .map(|line| {
                if all_commented {
                    if let Some(pos) = line.find(prefix) {
                        format!("{}{}", &line[..pos], &line[pos + prefix.len()..])
                    } else if let Some(pos) = line.find(trimmed_prefix) {
                        format!("{}{}", &line[..pos], &line[pos + trimmed_prefix.len()..])
                    } else {
                        line.to_owned()
                    }
                } else if line.trim().is_empty() {
                    line.to_owned()
                } else {
                    format!("{prefix}{line}")
                }
            })
            .collect();
        let joined = updated.join("\n");
        self.apply_replace(block_start, block_end, &joined, CoalesceKind::None);
        if first_line != last_line {
            self.set_selection(block_start, block_start + joined.len());
        }
    }

    /// Extract all bookmarked lines joined by `\n`.
    pub fn copy_bookmarked_lines(&self) -> String {
        self.bookmarks
            .iter()
            .filter_map(|&idx| self.line_text(idx))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Delete all bookmarked lines (or keep only bookmarked lines when `keep_only_bookmarked` is true).
    pub fn filter_bookmarked_lines(&mut self, keep_only_bookmarked: bool) -> usize {
        let total = self.line_count();
        let mut kept = Vec::new();
        let mut removed = 0usize;
        for idx in 0..total {
            let marked = self.bookmarks.contains(&idx);
            let keep = if keep_only_bookmarked {
                marked
            } else {
                !marked
            };
            if keep {
                kept.push(self.line_text(idx).unwrap_or_default());
            } else {
                removed += 1;
            }
        }
        if removed > 0 {
            self.bookmarks.clear();
            self.replace_all_text(&kept.join("\n"));
        }
        removed
    }

    /// Total logical line count (always at least 1, even for an empty buffer).
    pub fn line_count(&self) -> usize {
        let len = self.rope.byte_len();
        if len == 0 {
            return 1;
        }
        let n = self.rope.line_len();
        if self.ends_with_newline() {
            n + 1
        } else {
            n.max(1)
        }
    }

    fn ends_with_newline(&self) -> bool {
        let len = self.rope.byte_len();
        len > 0 && self.rope.is_char_boundary(len - 1) && self.rope.byte_slice(len - 1..len) == "\n"
    }

    /// Start byte offset of 0-based `line_idx`.
    pub fn line_start_byte(&self, line_idx: usize) -> usize {
        let count = self.line_count();
        if line_idx >= count || line_idx >= self.rope.line_len() {
            return self.rope.byte_len();
        }
        self.rope.byte_of_line(line_idx)
    }

    /// Byte range `[start, end)` (excluding trailing `\n`) of 0-based `line_idx`.
    pub fn line_content_range(&self, line_idx: usize) -> (usize, usize) {
        let total = self.line_count();
        let idx = line_idx.min(total.saturating_sub(1));
        let start = self.line_start_byte(idx);
        let next_start = if idx + 1 < total {
            self.line_start_byte(idx + 1)
        } else {
            self.rope.byte_len()
        };
        let mut end = next_start;
        if end > start
            && self.rope.is_char_boundary(end - 1)
            && self.rope.byte_slice(end - 1..end) == "\n"
        {
            end -= 1;
        }
        (start, end)
    }

    /// 0-based line index containing `byte_offset`.
    pub fn line_of_byte(&self, byte_offset: usize) -> usize {
        let clamped = self.clamp_to_char_boundary(byte_offset);
        if clamped == self.rope.byte_len() && self.ends_with_newline() {
            return self.line_count() - 1;
        }
        self.rope.line_of_byte(clamped)
    }

    /// Extract a single line without trailing `\n` (0-based `line_idx`).
    pub fn line_text(&self, line_idx: usize) -> Option<String> {
        if line_idx >= self.line_count() {
            return None;
        }
        let (a, b) = self.line_content_range(line_idx);
        Some(self.rope.byte_slice(a..b).to_string())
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
            let (a, b) = self.line_content_range(idx);
            let blen = b - a;
            if blen <= max_line_bytes {
                out.push((idx, self.rope.byte_slice(a..b).to_string(), false));
            } else {
                let slice = self.rope.byte_slice(a..a + max_line_bytes.min(blen));
                let mut prefix = String::new();
                for ch in slice.chars() {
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
        self.revision += 1;
        let total_lines = self.line_count();
        self.bookmarks.retain(|&b| b < total_lines);
        self.cursor_byte = self.clamp_to_char_boundary(cursor_after);
        self.selection_anchor = None;
        self.preferred_col = None;
        self.history.push(Transaction {
            edits: vec![TextEdit {
                offset: 0,
                deleted: old,
                inserted: new_text_lf.to_owned(),
            }],
            cursor_before,
            cursor_after: self.cursor_byte,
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
        self.preferred_col = None;
    }

    pub fn set_selection(&mut self, anchor: usize, head: usize) {
        self.selection_anchor = if anchor == head {
            None
        } else {
            Some(self.clamp_to_char_boundary(anchor))
        };
        self.cursor_byte = self.clamp_to_char_boundary(head);
        self.preferred_col = None;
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

    pub fn selection_char_len(&self) -> usize {
        self.selected_text()
            .map_or(0, |s| s.graphemes(true).count())
    }

    pub fn selected_text(&self) -> Option<String> {
        let (a, b) = self.selection_range()?;
        Some(self.rope.byte_slice(a..b).to_string())
    }

    pub fn select_all(&mut self) {
        self.selection_anchor = Some(0);
        self.cursor_byte = self.rope.byte_len();
        self.preferred_col = None;
    }

    /// 1-based cursor line and grapheme column.
    pub fn cursor_position(&self) -> CursorPosition {
        let line_idx = self.line_of_byte(self.cursor_byte);
        let line_start = self.line_start_byte(line_idx);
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

    /// Convert `(line_idx, grapheme_col)` (0-based) to a valid UTF-8 byte offset.
    pub fn byte_at_line_col(&self, line_idx: usize, grapheme_col: usize) -> usize {
        let (a, b) = self.line_content_range(line_idx);
        let text = self.rope.byte_slice(a..b).to_string();
        let mut rel = 0usize;
        for (idx, g) in text.graphemes(true).enumerate() {
            if idx == grapheme_col {
                return a + rel;
            }
            rel += g.len();
        }
        b
    }

    /// Jump to 1-based line number (Notepad++ `Ctrl+G`).
    pub fn goto_line(&mut self, line_1based: usize) {
        let idx = line_1based
            .saturating_sub(1)
            .min(self.line_count().saturating_sub(1));
        let start = self.line_start_byte(idx);
        self.set_cursor_byte(start, false);
    }

    // --- Cursor Motions ---

    pub fn move_left(&mut self, extend: bool) {
        if !extend && let Some((a, _)) = self.selection_range() {
            self.set_cursor_byte(a, false);
            return;
        }
        if self.cursor_byte == 0 {
            if !extend {
                self.selection_anchor = None;
            }
            return;
        }
        let line_idx = self.line_of_byte(self.cursor_byte);
        let line_start = self.line_start_byte(line_idx);
        let target = if self.cursor_byte == line_start {
            self.cursor_byte - 1
        } else {
            let prefix = self
                .rope
                .byte_slice(line_start..self.cursor_byte)
                .to_string();
            let g_len = prefix.graphemes(true).next_back().map_or(1, str::len);
            self.cursor_byte - g_len
        };
        self.set_cursor_byte(target, extend);
    }

    pub fn move_right(&mut self, extend: bool) {
        if !extend && let Some((_, b)) = self.selection_range() {
            self.set_cursor_byte(b, false);
            return;
        }
        let total = self.rope.byte_len();
        if self.cursor_byte >= total {
            if !extend {
                self.selection_anchor = None;
            }
            return;
        }
        let line_idx = self.line_of_byte(self.cursor_byte);
        let (_, line_end) = self.line_content_range(line_idx);
        let target = if self.cursor_byte >= line_end {
            (self.cursor_byte + 1).min(total)
        } else {
            let rest = self.rope.byte_slice(self.cursor_byte..line_end).to_string();
            let g_len = rest.graphemes(true).next().map_or(1, str::len);
            self.cursor_byte + g_len
        };
        self.set_cursor_byte(target, extend);
    }

    pub fn move_word_left(&mut self, extend: bool) {
        if self.cursor_byte == 0 {
            if !extend {
                self.selection_anchor = None;
            }
            return;
        }
        let line_idx = self.line_of_byte(self.cursor_byte);
        let line_start = self.line_start_byte(line_idx);
        if self.cursor_byte == line_start {
            self.set_cursor_byte(self.cursor_byte - 1, extend);
            return;
        }
        let prefix = self
            .rope
            .byte_slice(line_start..self.cursor_byte)
            .to_string();
        let bytes = prefix.as_bytes();
        let mut idx = bytes.len();
        while idx > 0 && bytes[idx - 1].is_ascii_whitespace() {
            idx -= 1;
        }
        if idx > 0 {
            let is_word = is_word_byte(bytes[idx - 1]);
            while idx > 0
                && !bytes[idx - 1].is_ascii_whitespace()
                && is_word_byte(bytes[idx - 1]) == is_word
            {
                idx -= 1;
            }
        }
        let target = self.clamp_to_char_boundary(line_start + idx);
        self.set_cursor_byte(target, extend);
    }

    pub fn move_word_right(&mut self, extend: bool) {
        let total = self.rope.byte_len();
        if self.cursor_byte >= total {
            if !extend {
                self.selection_anchor = None;
            }
            return;
        }
        let line_idx = self.line_of_byte(self.cursor_byte);
        let (_, line_end) = self.line_content_range(line_idx);
        if self.cursor_byte >= line_end {
            self.set_cursor_byte((self.cursor_byte + 1).min(total), extend);
            return;
        }
        let rest = self.rope.byte_slice(self.cursor_byte..line_end).to_string();
        let bytes = rest.as_bytes();
        let mut idx = 0;
        if idx < bytes.len() && !bytes[idx].is_ascii_whitespace() {
            let is_word = is_word_byte(bytes[idx]);
            while idx < bytes.len()
                && !bytes[idx].is_ascii_whitespace()
                && is_word_byte(bytes[idx]) == is_word
            {
                idx += 1;
            }
        }
        while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
            idx += 1;
        }
        let target = self.clamp_to_char_boundary(self.cursor_byte + idx);
        self.set_cursor_byte(target, extend);
    }

    /// Smart Home (Notepad++ behavior): toggles between first non-whitespace char and col 0.
    pub fn move_line_home(&mut self, extend: bool) {
        let line_idx = self.line_of_byte(self.cursor_byte);
        let (a, b) = self.line_content_range(line_idx);
        let line = self.rope.byte_slice(a..b).to_string();
        let first_non_ws = line
            .char_indices()
            .find(|(_, c)| !c.is_whitespace())
            .map_or(0, |(idx, _)| idx);
        let target = if self.cursor_byte == a + first_non_ws || first_non_ws == 0 {
            a
        } else {
            a + first_non_ws
        };
        self.set_cursor_byte(target, extend);
    }

    pub fn move_line_end(&mut self, extend: bool) {
        let line_idx = self.line_of_byte(self.cursor_byte);
        let (_, b) = self.line_content_range(line_idx);
        self.set_cursor_byte(b, extend);
    }

    pub fn move_vertical(&mut self, delta_lines: isize, extend: bool) {
        let pos = self.cursor_position();
        let cur_line = pos.line - 1;
        let col = self.preferred_col.unwrap_or(pos.column - 1);
        let target_line = if delta_lines < 0 {
            cur_line.saturating_sub(delta_lines.unsigned_abs())
        } else {
            (cur_line + delta_lines as usize).min(self.line_count().saturating_sub(1))
        };
        let target = self.byte_at_line_col(target_line, col);
        if extend {
            if self.selection_anchor.is_none() {
                self.selection_anchor = Some(self.cursor_byte);
            }
        } else {
            self.selection_anchor = None;
        }
        self.cursor_byte = target;
        self.preferred_col = Some(col);
    }

    pub fn move_doc_start(&mut self, extend: bool) {
        self.set_cursor_byte(0, extend);
    }

    pub fn move_doc_end(&mut self, extend: bool) {
        self.set_cursor_byte(self.rope.byte_len(), extend);
    }

    /// Select the word under `byte_offset` (double-click).
    pub fn select_word_at(&mut self, byte_offset: usize) {
        let b = self.clamp_to_char_boundary(byte_offset);
        let line_idx = self.line_of_byte(b);
        let (la, lb) = self.line_content_range(line_idx);
        let line = self.rope.byte_slice(la..lb).to_string();
        let rel = b.saturating_sub(la).min(line.len());
        let bytes = line.as_bytes();
        if bytes.is_empty() {
            self.set_cursor_byte(la, false);
            return;
        }
        let probe = rel.min(bytes.len().saturating_sub(1));
        let target_is_word = is_word_byte(bytes[probe]);
        let mut s = probe;
        while s > 0
            && is_word_byte(bytes[s - 1]) == target_is_word
            && !bytes[s - 1].is_ascii_whitespace()
        {
            s -= 1;
        }
        let mut e = probe + 1;
        while e < bytes.len()
            && is_word_byte(bytes[e]) == target_is_word
            && !bytes[e].is_ascii_whitespace()
        {
            e += 1;
        }
        self.set_selection(
            self.clamp_to_char_boundary(la + s),
            self.clamp_to_char_boundary(la + e),
        );
    }

    /// Select the full line at `byte_offset` (triple-click).
    pub fn select_line_at(&mut self, byte_offset: usize) {
        let line_idx = self.line_of_byte(byte_offset);
        let a = self.line_start_byte(line_idx);
        let next = if line_idx + 1 < self.line_count() {
            self.line_start_byte(line_idx + 1)
        } else {
            self.rope.byte_len()
        };
        self.set_selection(a, next);
    }

    // --- Edits ---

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

    /// Insert newline preserving current line's leading indentation.
    pub fn insert_newline_auto_indent(&mut self) {
        let line_idx = self.line_of_byte(self.cursor_byte);
        let (a, b) = self.line_content_range(line_idx);
        let line = self.rope.byte_slice(a..b).to_string();
        let indent: String = line
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        let mut insertion = String::with_capacity(1 + indent.len());
        insertion.push('\n');
        insertion.push_str(&indent);
        self.insert_text(&insertion);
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
        let line_idx = self.line_of_byte(self.cursor_byte);
        let line_start = self.line_start_byte(line_idx);
        let prev_byte = if self.cursor_byte == line_start {
            self.cursor_byte - 1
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

    pub fn delete_word_backward(&mut self) {
        if let Some((start, end)) = self.selection_range() {
            self.apply_replace(start, end, "", CoalesceKind::None);
            return;
        }
        let end = self.cursor_byte;
        self.move_word_left(false);
        let start = self.cursor_byte;
        if start < end {
            self.apply_replace(start, end, "", CoalesceKind::None);
        }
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
        let line_idx = self.line_of_byte(self.cursor_byte);
        let (_, line_end) = self.line_content_range(line_idx);
        let next_byte = if self.cursor_byte >= line_end {
            (self.cursor_byte + 1).min(total)
        } else {
            let rest = self.rope.byte_slice(self.cursor_byte..line_end).to_string();
            let g_len = rest.graphemes(true).next().map_or(1, str::len);
            self.cursor_byte + g_len
        };
        self.apply_replace(self.cursor_byte, next_byte, "", CoalesceKind::None);
    }

    pub fn delete_word_forward(&mut self) {
        if let Some((start, end)) = self.selection_range() {
            self.apply_replace(start, end, "", CoalesceKind::None);
            return;
        }
        let start = self.cursor_byte;
        self.move_word_right(false);
        let end = self.cursor_byte;
        if start < end {
            self.apply_replace(start, end, "", CoalesceKind::None);
        }
    }

    /// Notepad++ `Ctrl+D`: duplicate current selection, or duplicate current line below.
    pub fn duplicate_line_or_selection(&mut self) {
        if let Some((a, b)) = self.selection_range() {
            let sel = self.rope.byte_slice(a..b).to_string();
            self.apply_replace(b, b, &sel, CoalesceKind::None);
            self.set_selection(b, b + sel.len());
            return;
        }
        let line_idx = self.line_of_byte(self.cursor_byte);
        let (a, b) = self.line_content_range(line_idx);
        let line_str = self.rope.byte_slice(a..b).to_string();
        let insert_text = format!("\n{line_str}");
        self.apply_replace(b, b, &insert_text, CoalesceKind::None);
    }

    /// Notepad++ `Ctrl+L`: delete the entire current line.
    pub fn delete_current_line(&mut self) {
        let line_idx = self.line_of_byte(self.cursor_byte);
        let total = self.line_count();
        let a = self.line_start_byte(line_idx);
        let b = if line_idx + 1 < total {
            self.line_start_byte(line_idx + 1)
        } else {
            self.rope.byte_len()
        };
        let del_start = if line_idx + 1 == total && a > 0 {
            a - 1
        } else {
            a
        };
        if del_start < b {
            self.apply_replace(del_start, b, "", CoalesceKind::None);
        }
    }

    /// Move current line up (`false`) or down (`true`) (`Ctrl+Shift+Up` / `Ctrl+Shift+Down`).
    pub fn move_current_line(&mut self, down: bool) {
        let line_idx = self.line_of_byte(self.cursor_byte);
        let total = self.line_count();
        if (!down && line_idx == 0) || (down && line_idx + 1 >= total) {
            return;
        }
        let other_idx = if down { line_idx + 1 } else { line_idx - 1 };
        let top_idx = line_idx.min(other_idx);
        let bot_idx = line_idx.max(other_idx);
        let (ta, tb) = self.line_content_range(top_idx);
        let (ba, bb) = self.line_content_range(bot_idx);
        let top_text = self.rope.byte_slice(ta..tb).to_string();
        let bot_text = self.rope.byte_slice(ba..bb).to_string();
        let col_offset = self
            .cursor_byte
            .saturating_sub(self.line_start_byte(line_idx));
        let swapped = format!("{bot_text}\n{top_text}");
        self.apply_replace(ta, bb, &swapped, CoalesceKind::None);
        let target_line = if down { line_idx + 1 } else { line_idx - 1 };
        let (na, nb) = self.line_content_range(target_line);
        let clamped = (na + col_offset).min(nb);
        self.set_cursor_byte(self.clamp_to_char_boundary(clamped), false);
    }

    /// Indent or unindent (`Shift+Tab`) current line or selected lines by 4 spaces.
    pub fn indent_selection(&mut self, unindent: bool) {
        let (sel_start, sel_end) = self
            .selection_range()
            .unwrap_or((self.cursor_byte, self.cursor_byte));
        if !unindent && sel_start == sel_end {
            self.insert_text("    ");
            return;
        }
        let first_line = self.line_of_byte(sel_start);
        let last_line = self.line_of_byte(sel_end);
        let (block_start, _) = self.line_content_range(first_line);
        let (_, block_end) = self.line_content_range(last_line);
        let block = self.rope.byte_slice(block_start..block_end).to_string();
        let updated: Vec<String> = block
            .split('\n')
            .map(|line| {
                if unindent {
                    if let Some(rest) = line.strip_prefix("    ") {
                        rest.to_owned()
                    } else if let Some(rest) = line.strip_prefix('\t') {
                        rest.to_owned()
                    } else {
                        line.trim_start_matches(' ').to_owned()
                    }
                } else {
                    format!("    {line}")
                }
            })
            .collect();
        let joined = updated.join("\n");
        self.apply_replace(block_start, block_end, &joined, CoalesceKind::None);
        if first_line != last_line {
            self.set_selection(block_start, block_start + joined.len());
        }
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
        self.revision += 1;
        let total_lines = self.line_count();
        self.bookmarks.retain(|&b| b < total_lines);
        let cursor_after = self.clamp_to_char_boundary(cursor_before.min(self.rope.byte_len()));
        self.cursor_byte = cursor_after;
        self.selection_anchor = None;
        self.preferred_col = None;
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
        self.revision += 1;
        let total_lines = self.line_count();
        self.bookmarks.retain(|&b| b < total_lines);
        let cursor_after = start + inserted.len();
        self.cursor_byte = cursor_after;
        self.selection_anchor = None;
        self.preferred_col = None;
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
        self.revision += 1;
        let total_lines = self.line_count();
        self.bookmarks.retain(|&b| b < total_lines);
        self.cursor_byte = self.clamp_to_char_boundary(tx.cursor_after);
        self.selection_anchor = None;
        self.preferred_col = None;
    }

    fn clamp_to_char_boundary(&self, byte: usize) -> usize {
        let mut b = byte.min(self.rope.byte_len());
        while b > 0 && !self.rope.is_char_boundary(b) {
            b -= 1;
        }
        b
    }
}

const fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}
