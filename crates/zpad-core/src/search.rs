//! Search and replace engine over rope buffers.

use crop::Rope;
use memchr::memmem;
use regex::RegexBuilder;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchOptions {
    pub case_sensitive: bool,
    pub regex: bool,
    pub whole_word: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchMatch {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Error)]
pub enum SearchError {
    #[error("Invalid regular expression: {0}")]
    InvalidRegex(#[from] regex::Error),
}

/// Find all matches of `query` inside `rope`.
///
/// Uses SIMD `memchr::memmem` for literal case-sensitive queries on contiguous slices,
/// and regex matching for regex/case-insensitive/whole-word modes.
pub fn find_all(
    rope: &Rope,
    query: &str,
    opts: &SearchOptions,
) -> Result<Vec<SearchMatch>, SearchError> {
    if query.is_empty() {
        return Ok(Vec::new());
    }

    // Fast path: literal case-sensitive line-by-line scan avoiding whole-buffer allocation
    if !opts.regex && opts.case_sensitive && !opts.whole_word && !query.contains('\n') {
        let finder = memmem::Finder::new(query.as_bytes());
        let mut matches = Vec::new();
        let mut byte_offset = 0usize;
        for line in rope.raw_lines() {
            let line_str = line.to_string();
            let hay = line_str.as_bytes();
            let mut pos = 0;
            while let Some(rel) = finder.find(&hay[pos..]) {
                let start = byte_offset + pos + rel;
                let end = start + query.len();
                matches.push(SearchMatch { start, end });
                pos += rel + query.len().max(1);
            }
            byte_offset += line.byte_len();
        }
        return Ok(matches);
    }

    let pattern = if opts.regex {
        if opts.whole_word {
            format!(r"\b(?:{query})\b")
        } else {
            query.to_owned()
        }
    } else {
        let escaped = regex::escape(query);
        if opts.whole_word {
            format!(r"\b{escaped}\b")
        } else {
            escaped
        }
    };

    let re = RegexBuilder::new(&pattern)
        .case_insensitive(!opts.case_sensitive)
        .multi_line(true)
        .build()?;

    let full = rope.to_string();
    let matches = re
        .find_iter(&full)
        .map(|m| SearchMatch {
            start: m.start(),
            end: m.end(),
        })
        .collect();
    Ok(matches)
}

/// Find the next match at or after `from_byte` (wrapping around to index 0).
pub fn find_next(matches: &[SearchMatch], from_byte: usize) -> Option<(usize, SearchMatch)> {
    if matches.is_empty() {
        return None;
    }
    match matches.iter().position(|m| m.start >= from_byte) {
        Some(idx) => Some((idx, matches[idx])),
        None => Some((0, matches[0])),
    }
}

/// Find the previous match strictly before `from_byte` (wrapping around to last).
pub fn find_prev(matches: &[SearchMatch], from_byte: usize) -> Option<(usize, SearchMatch)> {
    if matches.is_empty() {
        return None;
    }
    match matches.iter().rposition(|m| m.start < from_byte) {
        Some(idx) => Some((idx, matches[idx])),
        None => {
            let last = matches.len() - 1;
            Some((last, matches[last]))
        }
    }
}
