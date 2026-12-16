//! Pure-Rust built-in text utilities ("batteries included").

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use md5::Md5;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};
use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};
use thiserror::Error;
use time::OffsetDateTime;

#[derive(Debug, Error)]
pub enum TransformError {
    #[error("Invalid Base64 input: {0}")]
    InvalidBase64(#[from] base64::DecodeError),
    #[error("Decoded bytes are not valid UTF-8")]
    InvalidUtf8,
    #[error("Invalid URL percent-encoding at byte {0}")]
    InvalidUrlEncoding(usize),
    #[error("Invalid hex string (expected even count of hex digits)")]
    InvalidHex,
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
    NumericDesc,
    NaturalAsc,
    LengthAsc,
}

/// Cryptographic hash algorithms (Notepad++ `Tools -> Hash`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HashAlgorithm {
    Md5,
    Sha1,
    Sha256,
    Sha512,
}

/// Compute lowercase hex digest for `input`.
pub fn compute_hash(input: &str, algo: HashAlgorithm) -> String {
    let bytes = input.as_bytes();
    match algo {
        HashAlgorithm::Md5 => format_hex_digest(&Md5::digest(bytes)),
        HashAlgorithm::Sha1 => format_hex_digest(&Sha1::digest(bytes)),
        HashAlgorithm::Sha256 => format_hex_digest(&Sha256::digest(bytes)),
        HashAlgorithm::Sha512 => format_hex_digest(&Sha512::digest(bytes)),
    }
}

fn format_hex_digest(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// Format current local date & time (`YYYY-MM-DD HH:MM:SS`) for Notepad++ `F5`.
pub fn current_datetime_string() -> String {
    let dt = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        dt.year(),
        u8::from(dt.month()),
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second(),
    )
}

/// Shuffle lines using a time-seeded xorshift64 Fisher-Yates shuffle.
pub fn shuffle_lines(input: &str) -> String {
    let had_trailing = input.ends_with('\n');
    let mut lines: Vec<&str> = input.lines().collect();
    if lines.len() <= 1 {
        return input.to_owned();
    }
    let mut state = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0x9E37_79B9_7F4A_7C15u64, |d| d.as_nanos() as u64 | 1);
    for i in (1..lines.len()).rev() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let j = (state as usize) % (i + 1);
        lines.swap(i, j);
    }
    join_with_trailing(&lines, had_trailing)
}

/// Case transformation modes (Notepad++ `Edit -> Convert Case to`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaseMode {
    Upper,
    Lower,
    Title,
    Sentence,
    Invert,
}

/// Document statistics for Notepad++ `View -> Summary...`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SummaryStats {
    pub lines: usize,
    pub words: usize,
    pub chars: usize,
    pub chars_no_spaces: usize,
    pub bytes: usize,
}

/// Compute summary metrics over `text`.
pub fn summarize_text(text: &str) -> SummaryStats {
    let lines = if text.is_empty() {
        1
    } else {
        text.bytes().filter(|&b| b == b'\n').count() + 1
    };
    let words = text.split_whitespace().count();
    let chars = text.chars().count();
    let chars_no_spaces = text.chars().filter(|c| !c.is_whitespace()).count();
    SummaryStats {
        lines,
        words,
        chars,
        chars_no_spaces,
        bytes: text.len(),
    }
}

/// Convert text case according to `mode`.
pub fn convert_case(input: &str, mode: CaseMode) -> String {
    match mode {
        CaseMode::Upper => input.to_uppercase(),
        CaseMode::Lower => input.to_lowercase(),
        CaseMode::Title => {
            let mut out = String::with_capacity(input.len());
            let mut at_word_start = true;
            for ch in input.chars() {
                if ch.is_alphanumeric() {
                    if at_word_start {
                        for uc in ch.to_uppercase() {
                            out.push(uc);
                        }
                        at_word_start = false;
                    } else {
                        for lc in ch.to_lowercase() {
                            out.push(lc);
                        }
                    }
                } else {
                    out.push(ch);
                    at_word_start = true;
                }
            }
            out
        }
        CaseMode::Sentence => {
            let mut out = String::with_capacity(input.len());
            let mut capitalize_next = true;
            for ch in input.chars() {
                if capitalize_next && ch.is_alphabetic() {
                    for uc in ch.to_uppercase() {
                        out.push(uc);
                    }
                    capitalize_next = false;
                } else {
                    for lc in ch.to_lowercase() {
                        out.push(lc);
                    }
                    if matches!(ch, '.' | '!' | '?' | '\n') {
                        capitalize_next = true;
                    } else if !ch.is_whitespace() {
                        capitalize_next = false;
                    }
                }
            }
            out
        }
        CaseMode::Invert => {
            let mut out = String::with_capacity(input.len());
            for ch in input.chars() {
                if ch.is_uppercase() {
                    for lc in ch.to_lowercase() {
                        out.push(lc);
                    }
                } else if ch.is_lowercase() {
                    for uc in ch.to_uppercase() {
                        out.push(uc);
                    }
                } else {
                    out.push(ch);
                }
            }
            out
        }
    }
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
        SortMode::NumericAsc | SortMode::NumericDesc => {
            lines.sort_unstable_by(|a, b| {
                let na = parse_leading_f64(a);
                let nb = parse_leading_f64(b);
                let ord = match (na, nb) {
                    (Some(x), Some(y)) => x.total_cmp(&y).then_with(|| a.cmp(b)),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => a.cmp(b),
                };
                if mode == SortMode::NumericDesc {
                    ord.reverse()
                } else {
                    ord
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
        SortMode::NaturalAsc => {
            lines.sort_unstable_by(|a, b| natural_cmp(a, b));
        }
    }

    join_with_trailing(&lines, had_trailing_newline)
}

fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let mut ia = 0usize;
    let mut ib = 0usize;
    let ba = a.as_bytes();
    let bb = b.as_bytes();

    while ia < ba.len() && ib < bb.len() {
        if ba[ia].is_ascii_digit() && bb[ib].is_ascii_digit() {
            let ea = ba[ia..]
                .iter()
                .position(|c| !c.is_ascii_digit())
                .map_or(ba.len(), |r| ia + r);
            let eb = bb[ib..]
                .iter()
                .position(|c| !c.is_ascii_digit())
                .map_or(bb.len(), |r| ib + r);
            let na: u128 = a[ia..ea].parse().unwrap_or(u128::MAX);
            let nb: u128 = b[ib..eb].parse().unwrap_or(u128::MAX);
            let ord = na.cmp(&nb).then_with(|| (ea - ia).cmp(&(eb - ib)));
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
            ia = ea;
            ib = eb;
        } else {
            let ca = a[ia..].chars().next().unwrap();
            let cb = b[ib..].chars().next().unwrap();
            let ord = ca
                .to_lowercase()
                .cmp(cb.to_lowercase())
                .then_with(|| ca.cmp(&cb));
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
            ia += ca.len_utf8();
            ib += cb.len_utf8();
        }
    }
    ba.len().cmp(&bb.len())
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

/// Remove consecutive duplicate lines.
pub fn deduplicate_consecutive_lines(input: &str) -> String {
    let had_trailing_newline = input.ends_with('\n');
    let mut kept: Vec<&str> = Vec::new();
    for line in input.lines() {
        if kept.last().copied() != Some(line) {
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

/// Split lines wherever `delimiter` occurs.
pub fn split_lines(input: &str, delimiter: &str) -> String {
    if delimiter.is_empty() {
        return input.to_owned();
    }
    input.replace(delimiter, "\n")
}

/// Replace all EOL sequences with spaces (Notepad++ `Blank Operations -> EOL to Space`).
pub fn eol_to_space(input: &str) -> String {
    join_lines(input, " ")
}

/// Convert tabs to `tab_width` spaces respecting column alignment.
pub fn tabs_to_spaces(input: &str, tab_width: usize) -> String {
    let tw = tab_width.max(1);
    let mut out = String::with_capacity(input.len());
    let mut col = 0usize;
    for ch in input.chars() {
        if ch == '\t' {
            let n = tw - (col % tw);
            for _ in 0..n {
                out.push(' ');
            }
            col += n;
        } else if ch == '\n' {
            out.push('\n');
            col = 0;
        } else {
            out.push(ch);
            col += 1;
        }
    }
    out
}

/// Convert leading runs of `tab_width` spaces on each line into tabs.
pub fn leading_spaces_to_tabs(input: &str, tab_width: usize) -> String {
    let tw = tab_width.max(1);
    let had_trailing = input.ends_with('\n');
    let converted: Vec<String> = input
        .lines()
        .map(|line| {
            let leading_spaces = line.bytes().take_while(|&b| b == b' ').count();
            let tabs = leading_spaces / tw;
            let rem = leading_spaces % tw;
            let mut s = String::with_capacity(line.len());
            for _ in 0..tabs {
                s.push('\t');
            }
            for _ in 0..rem {
                s.push(' ');
            }
            s.push_str(&line[leading_spaces..]);
            s
        })
        .collect();
    let mut out = converted.join("\n");
    if had_trailing && !out.is_empty() {
        out.push('\n');
    }
    out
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

/// Convert UTF-8 bytes into space-separated uppercase hex bytes (`48 69`).
pub fn ascii_to_hex(input: &str) -> String {
    input
        .as_bytes()
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Convert hex bytes (whitespace/colon/dash tolerant) back to UTF-8 text.
pub fn hex_to_ascii(input: &str) -> Result<String, TransformError> {
    let hex_only: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace() && *b != b':' && *b != b'-')
        .collect();
    if !hex_only.len().is_multiple_of(2) {
        return Err(TransformError::InvalidHex);
    }
    let mut out = Vec::with_capacity(hex_only.len() / 2);
    for &[hi_b, lo_b] in hex_only.as_chunks::<2>().0 {
        let hi = from_hex(hi_b).ok_or(TransformError::InvalidHex)?;
        let lo = from_hex(lo_b).ok_or(TransformError::InvalidHex)?;
        out.push((hi << 4) | lo);
    }
    String::from_utf8(out).map_err(|_| TransformError::InvalidUtf8)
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

/// Pretty-print XML with 2-space tag indentation (pure Rust, preserves inline text).
pub fn xml_pretty(input: &str) -> String {
    let tokens = tokenize_xml(input);
    let mut out = String::with_capacity(input.len() + 64);
    let mut depth = 0usize;
    let mut i = 0;

    while i < tokens.len() {
        match tokens[i].as_str() {
            tok if tok.starts_with("</") => {
                depth = depth.saturating_sub(1);
                push_indent(&mut out, depth);
                out.push_str(tok);
                out.push('\n');
                i += 1;
            }
            tok if tok.starts_with("<?") || tok.starts_with("<!") || tok.ends_with("/>") => {
                push_indent(&mut out, depth);
                out.push_str(tok);
                out.push('\n');
                i += 1;
            }
            tok if tok.starts_with('<') => {
                // Keep `<tag>short text</tag>` compact on one line when immediately closed
                if i + 2 < tokens.len()
                    && !tokens[i + 1].starts_with('<')
                    && tokens[i + 2].starts_with("</")
                {
                    push_indent(&mut out, depth);
                    out.push_str(tok);
                    out.push_str(tokens[i + 1].trim());
                    out.push_str(&tokens[i + 2]);
                    out.push('\n');
                    i += 3;
                } else {
                    push_indent(&mut out, depth);
                    out.push_str(tok);
                    out.push('\n');
                    depth += 1;
                    i += 1;
                }
            }
            text => {
                let t = text.trim();
                if !t.is_empty() {
                    push_indent(&mut out, depth);
                    out.push_str(t);
                    out.push('\n');
                }
                i += 1;
            }
        }
    }

    out.trim_end_matches('\n').to_owned()
}

/// Minify XML by removing inter-tag whitespace.
pub fn xml_minify(input: &str) -> String {
    let tokens = tokenize_xml(input);
    let mut out = String::with_capacity(input.len());
    for tok in tokens {
        if tok.starts_with('<') {
            out.push_str(&tok);
        } else {
            let t = tok.trim();
            if !t.is_empty() {
                out.push_str(t);
            }
        }
    }
    out
}

fn tokenize_xml(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut rest = input;
    while !rest.is_empty() {
        if let Some(lt) = rest.find('<') {
            if lt > 0 {
                let text = &rest[..lt];
                if !text.trim().is_empty() {
                    tokens.push(text.to_owned());
                }
            }
            let after_lt = &rest[lt..];
            if let Some(gt) = after_lt.find('>') {
                tokens.push(after_lt[..=gt].to_owned());
                rest = &after_lt[gt + 1..];
            } else {
                tokens.push(after_lt.to_owned());
                break;
            }
        } else {
            if !rest.trim().is_empty() {
                tokens.push(rest.to_owned());
            }
            break;
        }
    }
    tokens
}

fn push_indent(out: &mut String, depth: usize) {
    for _ in 0..depth {
        out.push_str("  ");
    }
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
