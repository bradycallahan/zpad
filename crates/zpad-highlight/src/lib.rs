//! `zpad-highlight`: Viewport-cached syntax highlighting with large-file safeguards.

use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;
use syntect::highlighting::{Style, Theme, ThemeSet};
use syntect::parsing::{ParseState, ScopeStack, SyntaxReference, SyntaxSet};
use zpad_core::Document;

/// Circuit breaker: disable syntax highlighting above 10 MB to prevent UI/RAM bloat.
pub const MAX_HIGHLIGHT_BYTES: usize = 10 * 1024 * 1024;
/// Circuit breaker: skip highlighting single lines exceeding 4,096 bytes.
pub const MAX_HIGHLIGHT_LINE_BYTES: usize = 4_096;
const CHECKPOINT_STRIDE: usize = 128;

static SYNTAX_SET: OnceLock<SyntaxSet> = OnceLock::new();
static THEME_SET: OnceLock<ThemeSet> = OnceLock::new();

fn syntax_set() -> &'static SyntaxSet {
    SYNTAX_SET.get_or_init(SyntaxSet::load_defaults_newlines)
}

fn theme_set() -> &'static ThemeSet {
    THEME_SET.get_or_init(ThemeSet::load_defaults)
}

/// A colored byte span `[byte_start .. byte_end)` within a single line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HighlightSpan {
    pub byte_start: usize,
    pub byte_end: usize,
    pub rgb: [u8; 3],
}

/// Supported language selection for a tab (`Auto` detects from filename/extension).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SyntaxLanguage {
    #[default]
    Auto,
    PlainText,
    Named(String),
}

impl SyntaxLanguage {
    pub fn label<'a>(&'a self, path: Option<&Path>) -> &'a str {
        match self {
            Self::PlainText => "Plain Text",
            Self::Named(name) => name.as_str(),
            Self::Auto => detect_syntax_for_path(path)
                .map(|s| s.name.as_str())
                .unwrap_or("Plain Text"),
        }
    }
}

/// List curated common syntax names available in `syntect` defaults.
pub fn available_languages() -> Vec<String> {
    let mut names: Vec<String> = syntax_set()
        .syntaxes()
        .iter()
        .map(|s| s.name.clone())
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

pub fn detect_syntax_for_path(path: Option<&Path>) -> Option<&'static SyntaxReference> {
    let p = path?;
    let ss = syntax_set();
    if let Some(ext) = p.extension().and_then(|e| e.to_str())
        && let Some(syn) = ss.find_syntax_by_extension(ext)
    {
        return Some(syn);
    }
    if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
        return ss.find_syntax_by_extension(name);
    }
    None
}

fn resolve_syntax(lang: &SyntaxLanguage, path: Option<&Path>) -> Option<&'static SyntaxReference> {
    let ss = syntax_set();
    match lang {
        SyntaxLanguage::PlainText => None,
        SyntaxLanguage::Named(name) => ss.find_syntax_by_name(name),
        SyntaxLanguage::Auto => detect_syntax_for_path(path),
    }
}

/// List built-in `syntect` syntax theme names.
pub fn available_themes() -> Vec<String> {
    let mut names: Vec<String> = theme_set().themes.keys().cloned().collect();
    names.sort_unstable();
    names
}

fn resolve_theme(theme_name: &str, dark: bool) -> &'static Theme {
    let ts = theme_set();
    if let Some(found) = ts.themes.get(theme_name) {
        return found;
    }
    if dark {
        ts.themes
            .get("base16-ocean.dark")
            .or_else(|| ts.themes.values().next())
            .expect("syntect ships default themes")
    } else {
        ts.themes
            .get("InspiredGitHub")
            .or_else(|| ts.themes.values().next())
            .expect("syntect ships default themes")
    }
}

/// Per-document checkpoint cache for fast viewport syntax highlighting.
#[derive(Debug, Default)]
pub struct HighlightCache {
    cached_doc_id: String,
    cached_revision: u64,
    cached_lang: String,
    cached_theme: String,
    cached_dark: bool,
    /// Checkpoints stored every `CHECKPOINT_STRIDE` lines.
    checkpoints: HashMap<usize, (ParseState, syntect::highlighting::HighlightState)>,
}

impl HighlightCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Highlight only the requested visible lines `[first_line .. first_line + rows.len()]`.
    ///
    /// Respects `MAX_HIGHLIGHT_BYTES` and `MAX_HIGHLIGHT_LINE_BYTES` circuit breakers.
    #[allow(clippy::too_many_arguments)]
    pub fn highlight_viewport(
        &mut self,
        doc: &Document,
        revision: u64,
        lang: &SyntaxLanguage,
        theme_name: &str,
        dark: bool,
        first_line: usize,
        rows: &[(usize, String, bool)],
    ) -> Vec<Vec<HighlightSpan>> {
        let plain_result = Vec::new;
        if doc.byte_len() > MAX_HIGHLIGHT_BYTES || rows.is_empty() {
            return plain_result();
        }
        let Some(syntax) = resolve_syntax(lang, doc.path()) else {
            return plain_result();
        };
        if syntax.name == "Plain Text" {
            return plain_result();
        }

        let lang_key = syntax.name.clone();
        if self.cached_doc_id != doc.id()
            || self.cached_revision != revision
            || self.cached_lang != lang_key
            || self.cached_theme != theme_name
            || self.cached_dark != dark
        {
            self.cached_doc_id = doc.id().to_owned();
            self.cached_revision = revision;
            self.cached_lang = lang_key;
            self.cached_theme = theme_name.to_owned();
            self.cached_dark = dark;
            self.checkpoints.clear();
        }

        let ss = syntax_set();
        let theme = resolve_theme(theme_name, dark);
        let highlighter = syntect::highlighting::Highlighter::new(theme);

        // Find nearest cached checkpoint <= first_line
        let target_cp = (first_line / CHECKPOINT_STRIDE) * CHECKPOINT_STRIDE;
        let mut start_cp = target_cp;
        while start_cp > 0 && !self.checkpoints.contains_key(&start_cp) {
            start_cp = start_cp.saturating_sub(CHECKPOINT_STRIDE);
        }

        let (mut parse_state, mut hl_state) =
            if let Some((ps, hs)) = self.checkpoints.get(&start_cp) {
                (ps.clone(), hs.clone())
            } else {
                start_cp = 0;
                (
                    ParseState::new(syntax),
                    syntect::highlighting::HighlightState::new(&highlighter, ScopeStack::new()),
                )
            };

        // Advance from `start_cp` to `first_line`, recording intermediate checkpoints
        for line_idx in start_cp..first_line {
            if line_idx > 0 && line_idx % CHECKPOINT_STRIDE == 0 {
                self.checkpoints
                    .entry(line_idx)
                    .or_insert_with(|| (parse_state.clone(), hl_state.clone()));
            }
            if let Some(line) = doc.line_text(line_idx)
                && line.len() <= MAX_HIGHLIGHT_LINE_BYTES
            {
                let mut with_nl = String::with_capacity(line.len() + 1);
                with_nl.push_str(&line);
                with_nl.push('\n');
                if let Ok(ops) = parse_state.parse_line(&with_nl, ss) {
                    let _ = syntect::highlighting::HighlightIterator::new(
                        &mut hl_state,
                        &ops,
                        &with_nl,
                        &highlighter,
                    )
                    .count();
                }
            }
        }

        // Now highlight visible rows directly using parse_state & hl_state
        let mut out = Vec::with_capacity(rows.len());

        for (line_idx, line_str, truncated) in rows {
            if *line_idx > 0 && *line_idx % CHECKPOINT_STRIDE == 0 {
                self.checkpoints
                    .entry(*line_idx)
                    .or_insert_with(|| (parse_state.clone(), hl_state.clone()));
            }

            if *truncated || line_str.len() > MAX_HIGHLIGHT_LINE_BYTES {
                out.push(Vec::new());
                continue;
            }

            let mut with_nl = String::with_capacity(line_str.len() + 1);
            with_nl.push_str(line_str);
            with_nl.push('\n');

            match parse_state.parse_line(&with_nl, ss) {
                Ok(ops) => {
                    let mut spans = Vec::new();
                    let mut byte_pos = 0usize;
                    for (style, slice) in syntect::highlighting::HighlightIterator::new(
                        &mut hl_state,
                        &ops,
                        &with_nl,
                        &highlighter,
                    ) {
                        let clean = slice.trim_end_matches('\n');
                        if !clean.is_empty() {
                            let end = (byte_pos + clean.len()).min(line_str.len());
                            if end > byte_pos {
                                spans.push(HighlightSpan {
                                    byte_start: byte_pos,
                                    byte_end: end,
                                    rgb: adjust_rgb(style, dark),
                                });
                            }
                            byte_pos = end;
                        }
                    }
                    out.push(spans);
                }
                Err(_) => out.push(Vec::new()),
            }
        }

        out
    }
}

fn adjust_rgb(style: Style, dark: bool) -> [u8; 3] {
    let fg = style.foreground;
    if dark {
        // Lift very dark tokens slightly so contrast stays crisp on #111520
        let min_luma = 120u8;
        if fg.r < min_luma && fg.g < min_luma && fg.b < min_luma {
            return [148, 163, 184];
        }
    }
    [fg.r, fg.g, fg.b]
}

#[cfg(test)]
mod tests {
    use super::*;
    use zpad_core::{LineEnding, TextEncoding};

    #[test]
    fn highlights_rust_viewport_lines() {
        let doc = Document::from_text(
            "1",
            "main.rs",
            Some(std::path::PathBuf::from("main.rs")),
            "fn main() {\n    let x = 42;\n}\n",
            TextEncoding::Utf8,
            LineEnding::Lf,
        );
        let rows = doc.viewport_lines(0, 10, 4096);
        let mut cache = HighlightCache::new();
        let spans = cache.highlight_viewport(
            &doc,
            1,
            &SyntaxLanguage::Auto,
            "base16-ocean.dark",
            true,
            0,
            &rows,
        );
        assert_eq!(spans.len(), rows.len());
        assert!(!spans[0].is_empty());
    }
}
