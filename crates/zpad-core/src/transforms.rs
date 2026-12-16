//! Pure-Rust built-in text utilities ("batteries included").

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use std::collections::HashSet;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum TransformError {
    #[error("Invalid Base64 input: {0}")]
    InvalidBase64(#[from] base64::DecodeError),
    #[error("Decoded Base64 bytes are not valid UTF-8")]
    InvalidUtf8,
    #[error("Invalid URL percent-encoding at byte {0}")]
    InvalidUrlEncoding(usize),
    #[error("Invalid JSON: {0}")]
    InvalidJson(#[from] serde_json::Error),
}

/// Line sorting modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortMode {
    LexAsc,
    LexDesc,
    CaseInsensitiveAsc,
    NumericAsc,
    LengthAsc,
}

/// Sort lines while preserving the line separator style (`\n`).
pub fn sort_lines(input: &str, mode: SortMode) -> String {
    let had_trailing_newline = input.ends_with('\n');
    let mut lines: Vec<&str> = input.lines().collect();

    match mode {
        SortMode::LexAsc => lines.sort_unstable(),
        SortMode::LexDesc => lines.sort_unstable_by(|a, b| b.cmp(a)),
        SortMode::CaseInsensitiveAsc => {
            lines.sort_unstable_by_key(|a| a.to_lowercase());
        }
        SortMode::NumericAsc => {
            lines.sort_unstable_by(|a, b| {
                let na = parse_leading_f64(a);
                let nb = parse_leading_f64(b);
                match (na, nb) {
                    (Some(x), Some(y)) => x.total_cmp(&y).then_with(|| a.cmp(b)),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => a.cmp(b),
                }
            });
        }
        SortMode::LengthAsc => {
            lines.sort_unstable_by(|a, b| {
                a.chars()
                    .count()
                    .cmp(&b.chars().count())
                    .then_with(|| a.cmp(b))
            });
        }
    }

    join_with_trailing(&lines, had_trailing_newline)
}

/// Deduplicate lines while preserving first-seen order.
pub fn deduplicate_lines(input: &str) -> String {
    let had_trailing_newline = input.ends_with('\n');
    let mut seen = HashSet::new();
    let mut kept = Vec::new();
    for line in input.lines() {
        if seen.insert(line) {
            kept.push(line);
        }
    }
    join_with_trailing(&kept, had_trailing_newline)
}

/// Remove empty lines (or whitespace-only lines when `ignore_whitespace` is true).
pub fn remove_empty_lines(input: &str, ignore_whitespace: bool) -> String {
    let had_trailing_newline = input.ends_with('\n');
    let kept: Vec<&str> = input
        .lines()
        .filter(|line| {
            if ignore_whitespace {
                !line.trim().is_empty()
            } else {
                !line.is_empty()
            }
        })
        .collect();
    join_with_trailing(&kept, had_trailing_newline)
}

/// Trim leading/trailing whitespace on every line.
pub fn trim_lines(input: &str, leading: bool, trailing: bool) -> String {
    let had_trailing_newline = input.ends_with('\n');
    let trimmed: Vec<&str> = input
        .lines()
        .map(|line| match (leading, trailing) {
            (true, true) => line.trim(),
            (true, false) => line.trim_start(),
            (false, true) => line.trim_end(),
            (false, false) => line,
        })
        .collect();
    join_with_trailing(&trimmed, had_trailing_newline)
}

/// Reverse line order.
pub fn reverse_lines(input: &str) -> String {
    let had_trailing_newline = input.ends_with('\n');
    let mut lines: Vec<&str> = input.lines().collect();
    lines.reverse();
    join_with_trailing(&lines, had_trailing_newline)
}

/// Join all lines with a separator (collapsing line breaks).
pub fn join_lines(input: &str, separator: &str) -> String {
    let lines: Vec<&str> = input.lines().collect();
    lines.join(separator)
}

/// Encode UTF-8 text to Base64 (standard padding).
pub fn base64_encode(input: &str) -> String {
    BASE64.encode(input.as_bytes())
}

/// Decode Base64 text (ignoring surrounding whitespace) to UTF-8.
pub fn base64_decode(input: &str) -> Result<String, TransformError> {
    let cleaned: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = BASE64.decode(cleaned.as_bytes())?;
    String::from_utf8(bytes).map_err(|_| TransformError::InvalidUtf8)
}

/// Percent-encode a string (RFC 3986 unreserved characters kept literal).
pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(hex_upper(b >> 4));
            out.push(hex_upper(b & 0x0F));
        }
    }
    out
}

/// Percent-decode a URL-encoded string.
pub fn url_decode(input: &str) -> Result<String, TransformError> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                if i + 2 >= bytes.len() {
                    return Err(TransformError::InvalidUrlEncoding(i));
                }
                let hi = from_hex(bytes[i + 1]).ok_or(TransformError::InvalidUrlEncoding(i))?;
                let lo = from_hex(bytes[i + 2]).ok_or(TransformError::InvalidUrlEncoding(i))?;
                out.push((hi << 4) | lo);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| TransformError::InvalidUtf8)
}

/// Pretty-print JSON (2-space indentation).
pub fn json_pretty(input: &str) -> Result<String, TransformError> {
    let val: serde_json::Value = serde_json::from_str(input)?;
    Ok(serde_json::to_string_pretty(&val)?)
}

/// Minify JSON onto a single compact line.
pub fn json_minify(input: &str) -> Result<String, TransformError> {
    let val: serde_json::Value = serde_json::from_str(input)?;
    Ok(serde_json::to_string(&val)?)
}

fn parse_leading_f64(s: &str) -> Option<f64> {
    let trimmed = s.trim_start();
    let end = trimmed
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+')))
        .unwrap_or(trimmed.len());
    if end == 0 {
        return None;
    }
    trimmed[..end].parse::<f64>().ok()
}

fn join_with_trailing(lines: &[&str], trailing_newline: bool) -> String {
    let mut out = lines.join("\n");
    if trailing_newline && !out.is_empty() {
        out.push('\n');
    }
    out
}

const fn hex_upper(nibble: u8) -> char {
    match nibble {
        0..=9 => (b'0' + nibble) as char,
        10..=15 => (b'A' + (nibble - 10)) as char,
        _ => '0',
    }
}

const fn from_hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
