//! Core headless document model combining `crop::Rope`, encoding, EOL, and undo/redo.

use crate::encoding::{LineEnding, TextEncoding, decode_bytes, encode_text};
use crate::history::{CoalesceKind, History, TextEdit, Transaction};
use crate::search::{SearchError, SearchMatch, SearchOptions, find_all, find_next, word_at_byte};
use crop::Rope;
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use thiserror::Error;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, Error)]
pub enum DocumentError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("Search error: {0}")]
    Search(#[from] SearchError),
}

/// Code outline symbol extracted by [`Document::extract_outline`] (Function List).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineSymbol {
    pub name: String,
    pub kind: &'static str,
    pub line_1based: usize,
}

/// Numeric base for sequential insertion in the Column Editor (`Alt+C`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnNumberFormat {
    Decimal,
    Hexadecimal,
}

/// Operation mode for [`Document::apply_column_editor`].
#[derive(Debug, Clone)]
pub enum ColumnEditorMode {
    Text(String),
    Numbers {
        initial: isize,
        step: isize,
        repeat: usize,
        leading_zeros: bool,
        format: ColumnNumberFormat,
    },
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
    extra_cursors: Vec<(usize, Option<usize>)>,
    preferred_col: Option<usize>,
    bookmarks: BTreeSet<usize>,
    folded_starts: BTreeSet<usize>,
    read_only: bool,
    revision: u64,
    disk_stamp: Option<(u64, SystemTime)>,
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
            extra_cursors: Vec::new(),
            preferred_col: None,
            bookmarks: BTreeSet::new(),
            folded_starts: BTreeSet::new(),
            read_only: false,
            revision: 0,
            disk_stamp: None,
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
            extra_cursors: Vec::new(),
            preferred_col: None,
            bookmarks: BTreeSet::new(),
            folded_starts: BTreeSet::new(),
            read_only: false,
            revision: 0,
            disk_stamp: None,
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
        let mut doc = Self::from_bytes(id, title, Some(path_ref.to_path_buf()), &bytes);
        doc.disk_stamp = read_disk_stamp(path_ref);
        Ok(doc)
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
        self.disk_stamp = read_disk_stamp(path_ref);
        self.history.mark_saved();
        Ok(())
    }

    /// Update `path`, `title`, and disk timestamp after renaming the file on disk.
    pub fn set_path_on_rename(&mut self, new_path: impl AsRef<Path>) {
        let path_ref = new_path.as_ref();
        self.path = Some(path_ref.to_path_buf());
        if let Some(name) = path_ref.file_name() {
            self.title = name.to_string_lossy().into_owned();
        }
        self.disk_stamp = read_disk_stamp(path_ref);
    }

    /// Detach the backing disk path after moving the file to Trash / Recycle Bin.
    pub fn detach_deleted_path(&mut self) {
        self.path = None;
        self.disk_stamp = None;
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

    /// Return `true` if the backing file on disk changed outside this document.
    pub fn has_changed_on_disk(&self) -> bool {
        let (Some(path), Some(expected)) = (self.path.as_deref(), self.disk_stamp) else {
            return false;
        };
        read_disk_stamp(path).is_some_and(|cur| cur != expected)
    }

    /// Record the current on-disk `(len, mtime)` as acknowledged so stale alerts stop firing.
    pub fn acknowledge_disk_state(&mut self) {
        self.disk_stamp = self.path.as_deref().and_then(read_disk_stamp);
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

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    pub fn set_read_only(&mut self, ro: bool) {
        self.read_only = ro;
    }

    /// Return the inclusive 0-based closing line of a foldable brace or indent block at `line_idx`.
    pub fn fold_end_line(&self, line_idx: usize) -> Option<usize> {
        let total = self.rope.line_len();
        if line_idx + 1 >= total {
            return None;
        }
        let cur = self.rope.line(line_idx).to_string();
        let trimmed = cur.trim_end();
        if trimmed.ends_with('{') || trimmed.ends_with('[') || trimmed.ends_with('(') {
            let (open_ch, close_ch) = if trimmed.ends_with('{') {
                ('{', '}')
            } else if trimmed.ends_with('[') {
                ('[', ']')
            } else {
                ('(', ')')
            };
            let mut depth = 0isize;
            let scan_end = total.min(line_idx + 4_000);
            for li in line_idx..scan_end {
                let s = self.rope.line(li).to_string();
                for ch in s.chars() {
                    if ch == open_ch {
                        depth += 1;
                    } else if ch == close_ch {
                        depth -= 1;
                        if depth <= 0 && li > line_idx {
                            return Some(li);
                        }
                    }
                }
            }
        }
        if trimmed.ends_with(':') {
            let base_indent = cur.chars().take_while(|c| *c == ' ' || *c == '\t').count();
            let scan_end = total.min(line_idx + 1_000);
            let mut last_body = line_idx;
            for li in (line_idx + 1)..scan_end {
                let s = self.rope.line(li).to_string();
                if s.trim().is_empty() {
                    continue;
                }
                let ind = s.chars().take_while(|c| *c == ' ' || *c == '\t').count();
                if ind > base_indent {
                    last_body = li;
                } else {
                    break;
                }
            }
            if last_body > line_idx {
                return Some(last_body);
            }
        }
        None
    }

    pub fn is_folded(&self, line_idx: usize) -> bool {
        self.folded_starts.contains(&line_idx)
    }

    /// Return `true` if `line_idx` is hidden inside an ancestor folded block.
    pub fn is_line_hidden_by_fold(&self, line_idx: usize) -> bool {
        for &start in &self.folded_starts {
            if start >= line_idx {
                break;
            }
            if let Some(end) = self.fold_end_line(start)
                && line_idx <= end
            {
                return true;
            }
        }
        false
    }

    /// Toggle code folding on 0-based `line_idx`. Returns `true` if foldable.
    pub fn toggle_fold(&mut self, line_idx: usize) -> bool {
        if self.folded_starts.remove(&line_idx) {
            return true;
        }
        if self.fold_end_line(line_idx).is_some() {
            self.folded_starts.insert(line_idx);
            return true;
        }
        false
    }

    pub fn fold_all(&mut self) {
        let total = self.rope.line_len().min(20_000);
        self.folded_starts.clear();
        for li in 0..total {
            if self.fold_end_line(li).is_some() {
                self.folded_starts.insert(li);
            }
        }
    }

    pub fn unfold_all(&mut self) {
        self.folded_starts.clear();
    }

    pub fn folded_line_count_under(&self, start_line: usize) -> Option<usize> {
        if !self.folded_starts.contains(&start_line) {
            return None;
        }
        self.fold_end_line(start_line)
            .map(|end| end.saturating_sub(start_line))
    }

    /// Extract code/heading symbols for the Function List panel.
    pub fn extract_outline(&self) -> Vec<OutlineSymbol> {
        let mut out = Vec::new();
        let total = self.rope.line_len().min(25_000);
        for li in 0..total {
            let line = self.rope.line(li).to_string();
            let tr = line.trim();
            if tr.is_empty() {
                continue;
            }
            if let Some(rest) = tr
                .strip_prefix("# ")
                .or_else(|| tr.strip_prefix("## "))
                .or_else(|| tr.strip_prefix("### "))
                && !rest.trim().is_empty()
            {
                out.push(OutlineSymbol {
                    name: rest.trim().to_owned(),
                    kind: "Heading",
                    line_1based: li + 1,
                });
                continue;
            }
            let stripped = tr
                .strip_prefix("pub(crate) ")
                .or_else(|| tr.strip_prefix("pub "))
                .or_else(|| tr.strip_prefix("export default "))
                .or_else(|| tr.strip_prefix("export "))
                .or_else(|| tr.strip_prefix("async "))
                .unwrap_or(tr);
            let matched = [
                ("fn ", "fn"),
                ("def ", "def"),
                ("function ", "fn"),
                ("func ", "fn"),
                ("struct ", "struct"),
                ("enum ", "enum"),
                ("trait ", "trait"),
                ("class ", "class"),
                ("interface ", "iface"),
                ("impl ", "impl"),
                ("mod ", "mod"),
            ]
            .into_iter()
            .find_map(|(kw, kind)| stripped.strip_prefix(kw).map(|rest| (kind, rest)));

            if let Some((kind, rest)) = matched {
                let ident: String = rest
                    .trim_start()
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == ':' || *c == '<')
                    .collect();
                if !ident.is_empty() {
                    out.push(OutlineSymbol {
                        name: ident,
                        kind,
                        line_1based: li + 1,
                    });
                }
            }
        }
        out
    }

    /// Return `(prefix_start_byte, prefix)` for the word immediately before the caret.
    pub fn word_prefix_at_cursor(&self) -> (usize, String) {
        let line_idx = self.line_of_byte(self.cursor_byte);
        let la = self.line_start_byte(line_idx);
        let prefix = self.rope.byte_slice(la..self.cursor_byte).to_string();
        let bytes = prefix.as_bytes();
        let mut s = bytes.len();
        while s > 0 && (bytes[s - 1].is_ascii_alphanumeric() || bytes[s - 1] == b'_') {
            s -= 1;
        }
        (la + s, prefix[s..].to_owned())
    }

    /// Collect matching identifier completions from words across the active buffer (`Ctrl+Space`).
    pub fn complete_word_candidates(&self, prefix: &str, limit: usize) -> Vec<String> {
        let mut seen = BTreeSet::new();
        let scan_lines = self.rope.line_len().min(10_000);
        for li in 0..scan_lines {
            let s = self.rope.line(li).to_string();
            let mut cur = String::new();
            for ch in s.chars() {
                if ch.is_ascii_alphanumeric() || ch == '_' {
                    cur.push(ch);
                } else if !cur.is_empty() {
                    if cur.len() >= 2 && cur != prefix && cur.starts_with(prefix) {
                        seen.insert(cur.clone());
                    }
                    cur.clear();
                }
            }
            if !cur.is_empty() && cur.len() >= 2 && cur != prefix && cur.starts_with(prefix) {
                seen.insert(cur);
            }
            if seen.len() >= limit * 4 {
                break;
            }
        }
        seen.into_iter().take(limit).collect()
    }

    /// Render a standalone, print-ready HTML document preserving line numbers and monospace layout.
    pub fn to_printable_html(&self, bg_hex: &str, fg_hex: &str) -> String {
        let esc = |s: &str| {
            s.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        };
        let mut body = String::new();
        for (i, line) in self.text().split('\n').enumerate() {
            body.push_str(&format!(
                "<tr><td class=\"ln\">{}</td><td class=\"code\">{}</td></tr>\n",
                i + 1,
                esc(line)
            ));
        }
        format!(
            "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>{}</title>\
            <style>body{{background:{bg_hex};color:{fg_hex};font-family:'Cascadia Mono',Consolas,monospace;font-size:13px;margin:24px;}}\
            h2{{font-family:'Segoe UI',sans-serif;font-size:15px;margin-bottom:12px;}}\
            table{{border-collapse:collapse;width:100%;}}td{{padding:1px 8px;vertical-align:top;white-space:pre-wrap;}}\
            .ln{{color:#78859b;text-align:right;user-select:none;width:48px;border-right:1px solid #334;}}\
            @media print{{body{{background:#fff;color:#000;}}button{{display:none;}}}}</style></head>\
            <body><h2>{}</h2><table>{body}</table><script>window.onload=()=>setTimeout(()=>window.print(),150);</script></body></html>",
            esc(&self.title),
            esc(&self.title),
        )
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
        self.disk_stamp = read_disk_stamp(path);
        self.revision += 1;
        Ok(true)
    }

    /// Find the `(brace_byte, matching_brace_byte)` pair for `() [] {}` adjacent to `cursor_byte`.
    ///
    /// Returns `None` in $O(1)$ when the cursor is not beside a bracket delimiter.
    pub fn matching_brace_pair(&self) -> Option<(usize, usize)> {
        const MAX_BRACE_SCAN: usize = 256 * 1024;
        let total = self.rope.byte_len();
        if total == 0 {
            return None;
        }
        let win_lo = self.cursor_byte.saturating_sub(1);
        let win_hi = (self.cursor_byte + 1).min(total);
        let adj = self.rope.byte_slice(win_lo..win_hi).to_string();
        let adj_bytes = adj.as_bytes();
        let at_cursor = self.cursor_byte - win_lo;

        let is_brace = |b: u8| matches!(b, b'(' | b')' | b'[' | b']' | b'{' | b'}');
        let probe = if at_cursor < adj_bytes.len() && is_brace(adj_bytes[at_cursor]) {
            self.cursor_byte
        } else if at_cursor > 0 && is_brace(adj_bytes[at_cursor - 1]) {
            self.cursor_byte - 1
        } else {
            return None;
        };

        let ch = adj_bytes[probe - win_lo];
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
            let scan_hi = (probe + MAX_BRACE_SCAN).min(total);
            let slice = self.rope.byte_slice(probe..scan_hi).to_string();
            for (rel, &b) in slice.as_bytes().iter().enumerate() {
                if b == ch {
                    depth += 1;
                } else if b == target {
                    depth -= 1;
                    if depth == 0 {
                        return Some((probe, probe + rel));
                    }
                }
            }
        } else {
            let scan_lo = probe.saturating_sub(MAX_BRACE_SCAN);
            let slice = self.rope.byte_slice(scan_lo..=probe).to_string();
            let bytes = slice.as_bytes();
            for rel in (0..bytes.len()).rev() {
                let b = bytes[rel];
                if b == ch {
                    depth += 1;
                } else if b == target {
                    depth -= 1;
                    if depth == 0 {
                        return Some((probe, scan_lo + rel));
                    }
                }
            }
        }
        None
    }

    /// Find matching brace `() [] {}` for the delimiter at or immediately before `cursor_byte` (`Ctrl+B`).
    pub fn matching_brace_byte(&self) -> Option<usize> {
        self.matching_brace_pair().map(|(_, mate)| mate)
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
        if self.read_only {
            return;
        }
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
        self.extra_cursors.clear();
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
        self.extra_cursors.clear();
        self.preferred_col = None;
    }

    pub fn set_selection(&mut self, anchor: usize, head: usize) {
        self.selection_anchor = if anchor == head {
            None
        } else {
            Some(self.clamp_to_char_boundary(anchor))
        };
        self.cursor_byte = self.clamp_to_char_boundary(head);
        self.extra_cursors.clear();
        self.preferred_col = None;
    }

    /// Number of active cursors (1 primary + extra cursors).
    pub fn cursor_count(&self) -> usize {
        1 + self.extra_cursors.len()
    }

    /// Collapse multi-cursors back down to the primary cursor (`Escape`).
    pub fn clear_extra_cursors(&mut self) {
        self.extra_cursors.clear();
    }

    /// Add an independent cursor at `byte` (`Ctrl+Click`).
    pub fn add_cursor_at(&mut self, byte: usize) {
        let clamped = self.clamp_to_char_boundary(byte);
        if clamped == self.cursor_byte && self.selection_anchor.is_none() {
            return;
        }
        if !self.extra_cursors.iter().any(|&(h, _)| h == clamped) {
            self.extra_cursors.push((clamped, None));
        }
        self.normalize_cursors();
    }

    /// Add a cursor directly above or below each active cursor (`Ctrl+Alt+Up/Down`).
    pub fn add_cursor_vertical(&mut self, down: bool) {
        let mut added = Vec::new();
        for &(head, _) in std::iter::once(&(self.cursor_byte, self.selection_anchor))
            .chain(self.extra_cursors.iter())
        {
            let line_idx = self.line_of_byte(head);
            let line_start = self.line_start_byte(line_idx);
            let col = self
                .rope
                .byte_slice(line_start..head)
                .to_string()
                .graphemes(true)
                .count();
            let total = self.line_count();
            let target_line = if down {
                if line_idx + 1 >= total {
                    continue;
                }
                line_idx + 1
            } else {
                if line_idx == 0 {
                    continue;
                }
                line_idx - 1
            };
            let next_byte = self.byte_at_line_col(target_line, col);
            added.push((next_byte, None));
        }
        self.extra_cursors.extend(added);
        self.normalize_cursors();
    }

    /// Add a selection at the next occurrence of current selection/word (`Ctrl+Shift+D`).
    pub fn add_next_occurrence(&mut self) -> bool {
        let needle = if let Some(sel) = self.selected_text() {
            if sel.is_empty() || sel.contains('\n') {
                return false;
            }
            sel
        } else if let Some(word) = word_at_byte(&self.rope, self.cursor_byte) {
            // Select word at primary cursor first
            let line_idx = self.line_of_byte(self.cursor_byte);
            let (la, _) = self.line_content_range(line_idx);
            let line = self.line_text(line_idx).unwrap_or_default();
            if let Some(rel) = line.find(&word) {
                let a = la + rel;
                let b = a + word.len();
                if self.cursor_byte >= a && self.cursor_byte <= b {
                    self.selection_anchor = Some(a);
                    self.cursor_byte = b;
                    return true;
                }
            }
            word
        } else {
            return false;
        };

        let opts = SearchOptions {
            case_sensitive: true,
            regex: false,
            extended: false,
            whole_word: false,
        };
        let Ok(hits) = find_all(&self.rope, &needle, &opts) else {
            return false;
        };
        if hits.is_empty() {
            return false;
        }
        let max_end = std::iter::once((self.cursor_byte, self.selection_anchor))
            .chain(self.extra_cursors.iter().copied())
            .map(|(h, a)| a.map_or(h, |anc| h.max(anc)))
            .max()
            .unwrap_or(0);
        if let Some((_, m)) = find_next(&hits, max_end) {
            let already = std::iter::once((self.cursor_byte, self.selection_anchor))
                .chain(self.extra_cursors.iter().copied())
                .any(|(h, a)| {
                    let (sa, sb) = a.map_or((h, h), |x| (x.min(h), x.max(h)));
                    sa == m.start && sb == m.end
                });
            if !already {
                self.extra_cursors.push((m.end, Some(m.start)));
                self.normalize_cursors();
                return true;
            }
        }
        false
    }

    /// Materialize a rectangular column selection (`Alt+Drag` / `Alt+Shift+Arrows`).
    pub fn select_column_block(
        &mut self,
        start_line: usize,
        start_col: usize,
        end_line: usize,
        end_col: usize,
    ) {
        let total = self.line_count();
        let l0 = start_line.min(end_line).min(total.saturating_sub(1));
        let l1 = start_line.max(end_line).min(total.saturating_sub(1));
        let c0 = start_col.min(end_col);
        let c1 = start_col.max(end_col);

        let mut pairs = Vec::with_capacity(l1 - l0 + 1);
        for line in l0..=l1 {
            let a = self.byte_at_line_col(line, c0);
            let b = self.byte_at_line_col(line, c1);
            let anchor = if a == b { None } else { Some(a) };
            pairs.push((b, anchor));
        }
        if let Some((first_h, first_a)) = pairs.first().copied() {
            self.cursor_byte = first_h;
            self.selection_anchor = first_a;
            self.extra_cursors = pairs.into_iter().skip(1).collect();
            self.preferred_col = None;
        }
    }

    /// Insert text or sequential numbers across active multi-cursors, selected lines,
    /// or from the cursor line through the end of the document (`Alt+C`).
    pub fn apply_column_editor(&mut self, mode: &ColumnEditorMode) {
        let targets: Vec<(usize, usize)> = if !self.extra_cursors.is_empty() {
            self.sorted_cursor_spans()
        } else if let Some((sa, sb)) = self.selection_range()
            && self.line_of_byte(sa) != self.line_of_byte(sb)
        {
            let l0 = self.line_of_byte(sa);
            let l1 = self.line_of_byte(sb);
            let col = self.cursor_position().column.saturating_sub(1);
            (l0..=l1)
                .map(|l| {
                    let b = self.byte_at_line_col(l, col);
                    (b, b)
                })
                .collect()
        } else {
            let pos = self.cursor_position();
            let l0 = pos.line.saturating_sub(1);
            let l1 = self.line_count().saturating_sub(1);
            let col = pos.column.saturating_sub(1);
            (l0..=l1)
                .map(|l| {
                    let b = self.byte_at_line_col(l, col);
                    (b, b)
                })
                .collect()
        };

        if targets.is_empty() {
            return;
        }

        let ops: Vec<(usize, usize, String)> = match mode {
            ColumnEditorMode::Text(txt) => {
                if txt.is_empty() {
                    return;
                }
                targets
                    .into_iter()
                    .map(|(a, b)| (a, b, txt.clone()))
                    .collect()
            }
            ColumnEditorMode::Numbers {
                initial,
                step,
                repeat,
                leading_zeros,
                format,
            } => {
                let rep = (*repeat).max(1);
                let raw_nums: Vec<isize> = (0..targets.len())
                    .map(|i| initial.saturating_add(((i / rep) as isize).saturating_mul(*step)))
                    .collect();
                let formatted: Vec<String> = raw_nums
                    .iter()
                    .map(|&v| match format {
                        ColumnNumberFormat::Decimal => format!("{v}"),
                        ColumnNumberFormat::Hexadecimal => {
                            if v < 0 {
                                format!("-{:X}", v.unsigned_abs())
                            } else {
                                format!("{v:X}")
                            }
                        }
                    })
                    .collect();
                let max_w = if *leading_zeros {
                    formatted.iter().map(String::len).max().unwrap_or(1)
                } else {
                    0
                };
                targets
                    .into_iter()
                    .zip(formatted)
                    .map(|((a, b), s)| {
                        let padded = if *leading_zeros && s.len() < max_w && !s.starts_with('-') {
                            format!("{:0>width$}", s, width = max_w)
                        } else {
                            s
                        };
                        (a, b, padded)
                    })
                    .collect()
            }
        };
        self.apply_multi_edits(ops);
    }

    /// All active caret byte offsets (primary + extra cursors).
    pub fn all_carets(&self) -> Vec<usize> {
        let mut out = Vec::with_capacity(1 + self.extra_cursors.len());
        out.push(self.cursor_byte);
        for &(h, _) in &self.extra_cursors {
            out.push(h);
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// All non-empty selection ranges across primary + extra cursors.
    pub fn all_selection_ranges(&self) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for &(h, a) in std::iter::once(&(self.cursor_byte, self.selection_anchor))
            .chain(self.extra_cursors.iter())
        {
            if let Some(anc) = a
                && anc != h
            {
                out.push((anc.min(h), anc.max(h)));
            }
        }
        out.sort_unstable();
        out
    }

    fn normalize_cursors(&mut self) {
        self.extra_cursors
            .retain(|&(h, a)| !(h == self.cursor_byte && a == self.selection_anchor));
        self.extra_cursors.sort_unstable_by_key(|&(h, a)| (h, a));
        self.extra_cursors.dedup();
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
        let ranges = self.all_selection_ranges();
        if ranges.is_empty() {
            return None;
        }
        let parts: Vec<String> = ranges
            .into_iter()
            .map(|(a, b)| self.rope.byte_slice(a..b).to_string())
            .collect();
        Some(parts.join("\n"))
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

    fn prev_grapheme_byte(&self, byte: usize) -> usize {
        if byte == 0 {
            return 0;
        }
        let line_idx = self.line_of_byte(byte);
        let line_start = self.line_start_byte(line_idx);
        if byte == line_start {
            byte - 1
        } else {
            let prefix = self.rope.byte_slice(line_start..byte).to_string();
            let g_len = prefix.graphemes(true).next_back().map_or(1, str::len);
            byte - g_len
        }
    }

    fn next_grapheme_byte(&self, byte: usize) -> usize {
        let total = self.rope.byte_len();
        if byte >= total {
            return total;
        }
        let line_idx = self.line_of_byte(byte);
        let (_, line_end) = self.line_content_range(line_idx);
        if byte >= line_end {
            (byte + 1).min(total)
        } else {
            let rest = self.rope.byte_slice(byte..line_end).to_string();
            let g_len = rest.graphemes(true).next().map_or(1, str::len);
            byte + g_len
        }
    }

    fn smart_home_byte(&self, byte: usize) -> usize {
        let line_idx = self.line_of_byte(byte);
        let (a, b) = self.line_content_range(line_idx);
        let line = self.rope.byte_slice(a..b).to_string();
        let first_non_ws = line
            .char_indices()
            .find(|(_, c)| !c.is_whitespace())
            .map_or(0, |(idx, _)| idx);
        if byte == a + first_non_ws || first_non_ws == 0 {
            a
        } else {
            a + first_non_ws
        }
    }

    fn line_end_byte(&self, byte: usize) -> usize {
        let line_idx = self.line_of_byte(byte);
        let (_, b) = self.line_content_range(line_idx);
        b
    }

    fn map_all_cursors(&mut self, extend: bool, f: impl Fn(&Self, usize, Option<usize>) -> usize) {
        let mut all = Vec::with_capacity(1 + self.extra_cursors.len());
        all.push((self.cursor_byte, self.selection_anchor));
        all.extend(self.extra_cursors.iter().copied());
        for (head, anchor) in &mut all {
            let new_head = f(self, *head, *anchor);
            if extend {
                if anchor.is_none() {
                    *anchor = Some(*head);
                }
            } else {
                *anchor = None;
            }
            *head = new_head;
        }
        self.cursor_byte = all[0].0;
        self.selection_anchor = all[0].1;
        self.extra_cursors = all.into_iter().skip(1).collect();
        self.preferred_col = None;
        self.normalize_cursors();
    }

    pub fn move_left(&mut self, extend: bool) {
        if !self.extra_cursors.is_empty() {
            self.map_all_cursors(extend, |doc, h, a| {
                if !extend
                    && let Some(anc) = a
                    && anc != h
                {
                    anc.min(h)
                } else {
                    doc.prev_grapheme_byte(h)
                }
            });
            return;
        }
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
        let target = self.prev_grapheme_byte(self.cursor_byte);
        self.set_cursor_byte(target, extend);
    }

    pub fn move_right(&mut self, extend: bool) {
        if !self.extra_cursors.is_empty() {
            self.map_all_cursors(extend, |doc, h, a| {
                if !extend
                    && let Some(anc) = a
                    && anc != h
                {
                    anc.max(h)
                } else {
                    doc.next_grapheme_byte(h)
                }
            });
            return;
        }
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
        let target = self.next_grapheme_byte(self.cursor_byte);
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
        if !self.extra_cursors.is_empty() {
            self.map_all_cursors(extend, |doc, h, _| doc.smart_home_byte(h));
            return;
        }
        let target = self.smart_home_byte(self.cursor_byte);
        self.set_cursor_byte(target, extend);
    }

    pub fn move_line_end(&mut self, extend: bool) {
        if !self.extra_cursors.is_empty() {
            self.map_all_cursors(extend, |doc, h, _| doc.line_end_byte(h));
            return;
        }
        let b = self.line_end_byte(self.cursor_byte);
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

    /// Insert text at cursor (or across all active cursors atomically).
    pub fn insert_text(&mut self, text: &str) {
        if self.read_only {
            return;
        }
        if !self.extra_cursors.is_empty() {
            let mut cursors = self.sorted_cursor_spans();
            let line_parts: Option<Vec<&str>> = if text.contains('\n') {
                let parts: Vec<&str> = text.split('\n').collect();
                if parts.len() == cursors.len() {
                    Some(parts)
                } else {
                    None
                }
            } else {
                None
            };
            let ops: Vec<(usize, usize, String)> = cursors
                .iter()
                .enumerate()
                .map(|(i, &(start, end))| {
                    let ins = line_parts
                        .as_ref()
                        .map_or(text, |parts| parts[i])
                        .to_owned();
                    (start, end, ins)
                })
                .collect();
            self.apply_multi_edits(ops);
            // Recompute updated cursor offsets forward
            let mut shift = 0isize;
            let mut updated = Vec::with_capacity(cursors.len());
            for (i, &(start, end)) in cursors.iter().enumerate() {
                let ins_len = line_parts.as_ref().map_or(text.len(), |p| p[i].len());
                let new_pos = (start as isize + shift) as usize + ins_len;
                updated.push((new_pos, None));
                shift += ins_len as isize - (end - start) as isize;
            }
            cursors.clear();
            self.cursor_byte = updated[0].0;
            self.selection_anchor = None;
            self.extra_cursors = updated.into_iter().skip(1).collect();
            self.preferred_col = None;
            return;
        }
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

    /// Delete one grapheme (or active selection) backward from each cursor.
    pub fn backspace(&mut self) {
        if self.read_only {
            return;
        }
        if !self.extra_cursors.is_empty() {
            let spans = self.sorted_cursor_spans();
            let ops: Vec<(usize, usize, String)> = spans
                .iter()
                .filter_map(|&(a, b)| {
                    if a < b {
                        Some((a, b, String::new()))
                    } else if a > 0 {
                        Some((self.prev_grapheme_byte(a), a, String::new()))
                    } else {
                        None
                    }
                })
                .collect();
            if ops.is_empty() {
                return;
            }
            self.apply_multi_edits(ops.clone());
            let mut shift = 0isize;
            let mut updated = Vec::with_capacity(spans.len());
            for &(a, b) in &spans {
                let (del_s, del_e) = if a < b {
                    (a, b)
                } else if a > 0 {
                    (self.prev_grapheme_byte_in_delta(a, b - a), a)
                } else {
                    (0, 0)
                };
                let _ = del_e;
                let matched_op = ops
                    .iter()
                    .find(|&&(os, oe, _)| oe == a || (os == a && oe == b));
                if let Some(&(os, oe, _)) = matched_op {
                    let pos = (os as isize + shift) as usize;
                    updated.push((pos, None));
                    shift -= (oe - os) as isize;
                } else {
                    let _ = del_s;
                    let pos = (a as isize + shift) as usize;
                    updated.push((pos, None));
                }
            }
            self.cursor_byte = updated[0].0;
            self.selection_anchor = None;
            self.extra_cursors = updated.into_iter().skip(1).collect();
            self.normalize_cursors();
            return;
        }
        if let Some((start, end)) = self.selection_range() {
            self.apply_replace(start, end, "", CoalesceKind::None);
            return;
        }
        if self.cursor_byte == 0 {
            return;
        }
        let prev_byte = self.prev_grapheme_byte(self.cursor_byte);
        self.apply_replace(
            prev_byte,
            self.cursor_byte,
            "",
            CoalesceKind::DeleteBackward,
        );
    }

    fn prev_grapheme_byte_in_delta(&self, a: usize, _delta: usize) -> usize {
        a
    }

    fn sorted_cursor_spans(&self) -> Vec<(usize, usize)> {
        let mut raw: Vec<(usize, usize)> =
            std::iter::once((self.cursor_byte, self.selection_anchor))
                .chain(self.extra_cursors.iter().copied())
                .map(|(h, a)| a.map_or((h, h), |anc| (anc.min(h), anc.max(h))))
                .collect();
        raw.sort_unstable();
        let mut merged: Vec<(usize, usize)> = Vec::with_capacity(raw.len());
        for (s, e) in raw {
            if let Some(last) = merged.last_mut()
                && s <= last.1
            {
                last.1 = last.1.max(e);
                continue;
            }
            merged.push((s, e));
        }
        merged
    }

    fn apply_multi_edits(&mut self, mut ops_asc: Vec<(usize, usize, String)>) {
        if self.read_only || ops_asc.is_empty() {
            return;
        }
        let cursor_before = self.cursor_byte;
        ops_asc.sort_unstable_by_key(|a| std::cmp::Reverse(a.0));
        let mut edits = Vec::with_capacity(ops_asc.len());
        for (start, end, inserted) in ops_asc {
            let deleted = self.rope.byte_slice(start..end).to_string();
            self.rope.replace(start..end, &inserted);
            edits.push(TextEdit {
                offset: start,
                deleted,
                inserted,
            });
        }
        self.revision += 1;
        let total_lines = self.line_count();
        self.bookmarks.retain(|&b| b < total_lines);
        self.history.push(Transaction {
            edits,
            cursor_before,
            cursor_after: self.cursor_byte,
            coalesce_kind: CoalesceKind::None,
        });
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

    /// Delete one grapheme (or active selection) forward from each cursor.
    pub fn delete_forward(&mut self) {
        if !self.extra_cursors.is_empty() {
            let spans = self.sorted_cursor_spans();
            let total = self.rope.byte_len();
            let ops: Vec<(usize, usize, String)> = spans
                .iter()
                .filter_map(|&(a, b)| {
                    if a < b {
                        Some((a, b, String::new()))
                    } else if a < total {
                        Some((a, self.next_grapheme_byte(a), String::new()))
                    } else {
                        None
                    }
                })
                .collect();
            if ops.is_empty() {
                return;
            }
            self.apply_multi_edits(ops.clone());
            let mut shift = 0isize;
            let mut updated = Vec::with_capacity(spans.len());
            for &(a, b) in &spans {
                let matched_op = ops
                    .iter()
                    .find(|&&(os, oe, _)| os == a && (oe == b || a == b));
                let pos = (a as isize + shift) as usize;
                updated.push((pos, None));
                if let Some(&(os, oe, _)) = matched_op {
                    shift -= (oe - os) as isize;
                }
            }
            self.cursor_byte = updated[0].0;
            self.selection_anchor = None;
            self.extra_cursors = updated.into_iter().skip(1).collect();
            self.normalize_cursors();
            return;
        }
        if let Some((start, end)) = self.selection_range() {
            self.apply_replace(start, end, "", CoalesceKind::None);
            return;
        }
        let total = self.rope.byte_len();
        if self.cursor_byte >= total {
            return;
        }
        let next_byte = self.next_grapheme_byte(self.cursor_byte);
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
        if self.read_only {
            return false;
        }
        let Some(tx) = self.history.pop_undo() else {
            return false;
        };
        self.apply_transaction_raw(&tx);
        true
    }

    /// Redo the latest undone transaction.
    pub fn redo(&mut self) -> bool {
        if self.read_only {
            return false;
        }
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
        if self.read_only {
            return Ok(0);
        }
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
        if self.read_only {
            return;
        }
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

fn read_disk_stamp(path: &Path) -> Option<(u64, SystemTime)> {
    let meta = fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?;
    Some((meta.len(), modified))
}
