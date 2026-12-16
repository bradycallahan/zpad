//! Search and replace engine over rope buffers and disk directories.

use crate::encoding::{decode_bytes, encode_text};
use crop::Rope;
use memchr::memmem;
use regex::RegexBuilder;
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchOptions {
    pub case_sensitive: bool,
    pub regex: bool,
    pub extended: bool,
    pub whole_word: bool,
}

/// Expand Notepad++ Extended-mode escapes (`\n`, `\r`, `\t`, `\0`, `\\`, `\xHH`).
pub fn decode_extended_escapes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('0') => out.push('\0'),
            Some('\\') => out.push('\\'),
            Some('x') => {
                let h1 = chars.peek().copied();
                if let Some(d1) = h1.and_then(|d| d.to_digit(16)) {
                    chars.next();
                    let d2 = chars.peek().copied().and_then(|d| d.to_digit(16));
                    if let Some(d2) = d2 {
                        chars.next();
                        let val = ((d1 << 4) | d2) as u8;
                        out.push(val as char);
                    } else {
                        out.push((d1 as u8) as char);
                    }
                } else {
                    out.push_str("\\x");
                }
            }
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchMatch {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskSearchHit {
    pub path: PathBuf,
    pub line_1based: usize,
    pub start_byte: usize,
    pub end_byte: usize,
    pub preview: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplaceInFilesReport {
    pub files_modified: usize,
    pub replacements: usize,
    pub modified_paths: Vec<PathBuf>,
}

#[derive(Debug, Error)]
pub enum SearchError {
    #[error("Invalid regular expression: {0}")]
    InvalidRegex(#[from] regex::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// Find all matches of `query` inside `rope`.
pub fn find_all(
    rope: &Rope,
    query: &str,
    opts: &SearchOptions,
) -> Result<Vec<SearchMatch>, SearchError> {
    if query.is_empty() {
        return Ok(Vec::new());
    }

    if !opts.regex
        && !opts.extended
        && opts.case_sensitive
        && !opts.whole_word
        && !query.contains('\n')
    {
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

    let re = build_regex(query, opts)?;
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

/// Search files recursively under `dir`, skipping `.git`, `target`, `node_modules`, and binary files.
pub fn find_in_files(
    dir: &Path,
    query: &str,
    ext_filter: Option<&str>,
    opts: &SearchOptions,
    max_hits: usize,
) -> Result<Vec<DiskSearchHit>, SearchError> {
    if query.is_empty() || !dir.is_dir() {
        return Ok(Vec::new());
    }
    let re = build_regex(query, opts)?;
    let exts: Vec<String> = ext_filter
        .unwrap_or("")
        .split([',', ';', ' '])
        .map(|s| {
            s.trim()
                .trim_start_matches('.')
                .trim_start_matches("*.")
                .to_lowercase()
        })
        .filter(|s| !s.is_empty())
        .collect();

    let mut hits = Vec::new();
    let mut stack = vec![dir.to_path_buf()];

    while let Some(cur) = stack.pop() {
        if hits.len() >= max_hits {
            break;
        }
        let Ok(entries) = fs::read_dir(&cur) else {
            continue;
        };
        for entry in entries.flatten() {
            if hits.len() >= max_hits {
                break;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if matches!(
                    name.as_str(),
                    ".git" | "target" | "node_modules" | ".hg" | ".svn"
                ) {
                    continue;
                }
                stack.push(path);
                continue;
            }
            if !exts.is_empty() {
                let matches_ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| exts.iter().any(|want| want == &e.to_lowercase()));
                if !matches_ext {
                    continue;
                }
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.len() > 25 * 1024 * 1024 {
                continue;
            }
            let Ok(bytes) = fs::read(&path) else {
                continue;
            };
            if bytes[..bytes.len().min(4096)].contains(&0) {
                continue; // skip binary files
            }
            let decoded = decode_bytes(&bytes);
            let mut line_start = 0usize;
            for (line_idx, line) in decoded.text.split('\n').enumerate() {
                for m in re.find_iter(line) {
                    hits.push(DiskSearchHit {
                        path: path.clone(),
                        line_1based: line_idx + 1,
                        start_byte: line_start + m.start(),
                        end_byte: line_start + m.end(),
                        preview: line.trim().chars().take(120).collect(),
                    });
                    if hits.len() >= max_hits {
                        break;
                    }
                }
                line_start += line.len() + 1;
                if hits.len() >= max_hits {
                    break;
                }
            }
        }
    }

    Ok(hits)
}

/// Preview or execute search-and-replace across matching text files under `dir`.
///
/// When `dry_run` is `true`, counts files and replacements without modifying disk files.
/// Preserves each file's detected encoding and line ending when writing replacements.
pub fn replace_in_files(
    dir: &Path,
    query: &str,
    replacement: &str,
    ext_filter: Option<&str>,
    opts: &SearchOptions,
    dry_run: bool,
) -> Result<ReplaceInFilesReport, SearchError> {
    if query.is_empty() || !dir.is_dir() {
        return Ok(ReplaceInFilesReport {
            files_modified: 0,
            replacements: 0,
            modified_paths: Vec::new(),
        });
    }
    let re = build_regex(query, opts)?;
    let exts: Vec<String> = ext_filter
        .unwrap_or("")
        .split([',', ';', ' '])
        .map(|s| {
            s.trim()
                .trim_start_matches('.')
                .trim_start_matches("*.")
                .to_lowercase()
        })
        .filter(|s| !s.is_empty())
        .collect();

    let mut files_modified = 0usize;
    let mut replacements = 0usize;
    let mut modified_paths = Vec::new();
    let mut stack = vec![dir.to_path_buf()];

    while let Some(cur) = stack.pop() {
        let Ok(entries) = fs::read_dir(&cur) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if matches!(
                    name.as_str(),
                    ".git" | "target" | "node_modules" | ".hg" | ".svn"
                ) {
                    continue;
                }
                stack.push(path);
                continue;
            }
            if !exts.is_empty() {
                let matches_ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| exts.iter().any(|want| want == &e.to_lowercase()));
                if !matches_ext {
                    continue;
                }
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.len() > 25 * 1024 * 1024 {
                continue;
            }
            let Ok(bytes) = fs::read(&path) else {
                continue;
            };
            if bytes[..bytes.len().min(4096)].contains(&0) {
                continue;
            }
            let decoded = decode_bytes(&bytes);
            let count = re.find_iter(&decoded.text).count();
            if count == 0 {
                continue;
            }
            replacements += count;
            files_modified += 1;
            modified_paths.push(path.clone());
            if !dry_run {
                let effective_rep = if opts.extended && !opts.regex {
                    decode_extended_escapes(replacement)
                } else {
                    replacement.to_owned()
                };
                let updated = if opts.regex {
                    re.replace_all(&decoded.text, replacement).into_owned()
                } else {
                    re.replace_all(&decoded.text, regex::NoExpand(&effective_rep))
                        .into_owned()
                };
                let encoded = encode_text(&updated, decoded.encoding, decoded.line_ending);
                fs::write(&path, encoded)?;
            }
        }
    }

    Ok(ReplaceInFilesReport {
        files_modified,
        replacements,
        modified_paths,
    })
}

/// Extract the identifier/word around `byte_offset` (used by `Ctrl+F3` Volatile Find).
pub fn word_at_byte(rope: &Rope, byte_offset: usize) -> Option<String> {
    let total = rope.byte_len();
    if total == 0 {
        return None;
    }
    let line_idx = rope.line_of_byte(byte_offset.min(total));
    let line_start = rope.byte_of_line(line_idx);
    let line = rope.line(line_idx).to_string();
    let bytes = line.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let rel = byte_offset
        .saturating_sub(line_start)
        .min(bytes.len().saturating_sub(1));
    let is_w = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let probe = if is_w(bytes[rel]) {
        rel
    } else if rel > 0 && is_w(bytes[rel - 1]) {
        rel - 1
    } else {
        return None;
    };
    let mut s = probe;
    while s > 0 && is_w(bytes[s - 1]) {
        s -= 1;
    }
    let mut e = probe + 1;
    while e < bytes.len() && is_w(bytes[e]) {
        e += 1;
    }
    Some(line[s..e].to_owned())
}

fn build_regex(query: &str, opts: &SearchOptions) -> Result<regex::Regex, SearchError> {
    let pattern = if opts.regex {
        if opts.whole_word {
            format!(r"\b(?:{query})\b")
        } else {
            query.to_owned()
        }
    } else {
        let raw = if opts.extended {
            decode_extended_escapes(query)
        } else {
            query.to_owned()
        };
        let escaped = regex::escape(&raw);
        if opts.whole_word {
            format!(r"\b{escaped}\b")
        } else {
            escaped
        }
    };

    Ok(RegexBuilder::new(&pattern)
        .case_insensitive(!opts.case_sensitive)
        .multi_line(true)
        .build()?)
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
