//! Character encoding and line-ending detection, decoding, and serialization.

use encoding_rs::{UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252};
use memchr::memchr;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

/// Supported file text encodings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TextEncoding {
    #[default]
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Windows1252,
}

impl TextEncoding {
    /// Short label for the status bar.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 BOM",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
            Self::Windows1252 => "Windows-1252",
        }
    }

    /// Cycle through common encodings for quick status-bar switching.
    pub const fn all() -> &'static [Self] {
        &[
            Self::Utf8,
            Self::Utf8Bom,
            Self::Utf16Le,
            Self::Utf16Be,
            Self::Windows1252,
        ]
    }
}

/// Line ending convention tracked per document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LineEnding {
    Lf,
    Crlf,
    Cr,
    Mixed,
}

impl Default for LineEnding {
    fn default() -> Self {
        if cfg!(windows) { Self::Crlf } else { Self::Lf }
    }
}

impl LineEnding {
    /// Short label for the status bar.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::Crlf => "CRLF",
            Self::Cr => "CR",
            Self::Mixed => "Mixed",
        }
    }

    /// Canonical newline string used when writing or inserting newlines.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Lf | Self::Mixed => "\n",
            Self::Crlf => "\r\n",
            Self::Cr => "\r",
        }
    }
}

/// Result of decoding raw file bytes into internal UTF-8 text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodeReport {
    pub text: String,
    pub encoding: TextEncoding,
    pub line_ending: LineEnding,
    pub had_lossy_bytes: bool,
}

/// Detect the dominant line ending in UTF-8 text.
pub fn detect_line_ending(text: &str) -> LineEnding {
    let bytes = text.as_bytes();
    let mut has_lf = false;
    let mut has_crlf = false;
    let mut has_cr = false;

    let mut i = 0;
    while i < bytes.len() {
        match memchr(b'\r', &bytes[i..]) {
            Some(rel) => {
                let pos = i + rel;
                if pos + 1 < bytes.len() && bytes[pos + 1] == b'\n' {
                    has_crlf = true;
                    i = pos + 2;
                } else {
                    has_cr = true;
                    i = pos + 1;
                }
            }
            None => break,
        }
        if has_crlf && has_cr {
            break;
        }
    }

    // Check for standalone LF (not preceded by CR)
    let mut j = 0;
    while j < bytes.len() {
        match memchr(b'\n', &bytes[j..]) {
            Some(rel) => {
                let pos = j + rel;
                if pos == 0 || bytes[pos - 1] != b'\r' {
                    has_lf = true;
                    break;
                }
                j = pos + 1;
            }
            None => break,
        }
    }

    match (has_crlf, has_lf, has_cr) {
        (false, false, false) => LineEnding::default(),
        (true, false, false) => LineEnding::Crlf,
        (false, true, false) => LineEnding::Lf,
        (false, false, true) => LineEnding::Cr,
        _ => LineEnding::Mixed,
    }
}

/// Normalize line endings inside a UTF-8 string to `\n` for internal buffer consistency.
pub fn normalize_to_lf(text: &str) -> Cow<'_, str> {
    if !text.contains('\r') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(c);
        }
    }
    Cow::Owned(out)
}

/// Convert internal LF text to the target `LineEnding`.
pub fn apply_line_ending(text: &str, eol: LineEnding) -> Cow<'_, str> {
    match eol {
        LineEnding::Lf | LineEnding::Mixed => Cow::Borrowed(text),
        LineEnding::Crlf => {
            if !text.contains('\n') {
                return Cow::Borrowed(text);
            }
            let mut out = String::with_capacity(text.len() + text.len() / 16);
            let bytes = text.as_bytes();
            let mut start = 0;
            for pos in memchr::memchr_iter(b'\n', bytes) {
                if pos > 0 && bytes[pos - 1] == b'\r' {
                    out.push_str(&text[start..=pos]);
                } else {
                    out.push_str(&text[start..pos]);
                    out.push_str("\r\n");
                }
                start = pos + 1;
            }
            out.push_str(&text[start..]);
            Cow::Owned(out)
        }
        LineEnding::Cr => {
            if !text.contains('\n') {
                return Cow::Borrowed(text);
            }
            Cow::Owned(text.replace('\n', "\r"))
        }
    }
}

/// Decode raw file bytes into normalized LF UTF-8 text while recording detected encoding & EOL.
pub fn decode_bytes(raw: &[u8]) -> DecodeReport {
    let (encoding, slice, had_bom) = if raw.starts_with(&[0xEF, 0xBB, 0xBF]) {
        (TextEncoding::Utf8Bom, &raw[3..], true)
    } else if raw.starts_with(&[0xFF, 0xFE]) {
        (TextEncoding::Utf16Le, &raw[2..], true)
    } else if raw.starts_with(&[0xFE, 0xFF]) {
        (TextEncoding::Utf16Be, &raw[2..], true)
    } else {
        (TextEncoding::Utf8, raw, false)
    };

    let (detected_enc, decoded, had_lossy) = match encoding {
        TextEncoding::Utf16Le => {
            let (cow, _, had_err) = UTF_16LE.decode(slice);
            (TextEncoding::Utf16Le, cow.into_owned(), had_err)
        }
        TextEncoding::Utf16Be => {
            let (cow, _, had_err) = UTF_16BE.decode(slice);
            (TextEncoding::Utf16Be, cow.into_owned(), had_err)
        }
        TextEncoding::Utf8Bom => {
            let (cow, _, had_err) = UTF_8.decode(slice);
            (TextEncoding::Utf8Bom, cow.into_owned(), had_err)
        }
        _ => {
            if let Ok(s) = std::str::from_utf8(slice) {
                (TextEncoding::Utf8, s.to_owned(), false)
            } else {
                let mut detector =
                    chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
                detector.feed(&slice[..slice.len().min(65_536)], slice.len() <= 65_536);
                let enc = detector.guess(None, chardetng::Utf8Detection::Allow);
                let (cow, _, had_err) = enc.decode(slice);
                let mapped = if enc == WINDOWS_1252 || !had_bom {
                    if enc == UTF_8 {
                        TextEncoding::Utf8
                    } else {
                        TextEncoding::Windows1252
                    }
                } else {
                    TextEncoding::Utf8
                };
                (mapped, cow.into_owned(), had_err)
            }
        }
    };

    let line_ending = detect_line_ending(&decoded);
    let normalized = normalize_to_lf(&decoded).into_owned();
    DecodeReport {
        text: normalized,
        encoding: detected_enc,
        line_ending,
        had_lossy_bytes: had_lossy,
    }
}

/// Encode internal LF UTF-8 text into disk bytes using the selected `TextEncoding` and `LineEnding`.
pub fn encode_text(text_lf: &str, encoding: TextEncoding, eol: LineEnding) -> Vec<u8> {
    let with_eol = apply_line_ending(text_lf, eol);
    let s = with_eol.as_ref();

    match encoding {
        TextEncoding::Utf8 => s.as_bytes().to_vec(),
        TextEncoding::Utf8Bom => {
            let mut out = Vec::with_capacity(3 + s.len());
            out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            out.extend_from_slice(s.as_bytes());
            out
        }
        TextEncoding::Utf16Le => {
            let mut out = Vec::with_capacity(2 + s.len() * 2);
            out.extend_from_slice(&[0xFF, 0xFE]);
            for u in s.encode_utf16() {
                out.extend_from_slice(&u.to_le_bytes());
            }
            out
        }
        TextEncoding::Utf16Be => {
            let mut out = Vec::with_capacity(2 + s.len() * 2);
            out.extend_from_slice(&[0xFE, 0xFF]);
            for u in s.encode_utf16() {
                out.extend_from_slice(&u.to_be_bytes());
            }
            out
        }
        TextEncoding::Windows1252 => {
            let (cow, _, _) = WINDOWS_1252.encode(s);
            cow.into_owned()
        }
    }
}
