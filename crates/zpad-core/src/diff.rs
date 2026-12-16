//! Side-by-side line diffing with inline character-level change spans built on `similar`.

use similar::{ChangeTag, TextDiff};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffTag {
    Equal,
    Delete,
    Insert,
    Replace,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffSegment {
    pub text: String,
    pub changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffRow {
    pub left_line: Option<usize>,
    pub left_text: String,
    pub right_line: Option<usize>,
    pub right_text: String,
    pub left_segments: Vec<DiffSegment>,
    pub right_segments: Vec<DiffSegment>,
    pub tag: DiffTag,
}

#[derive(Debug, Clone, Default)]
pub struct DiffReport {
    pub rows: Vec<DiffRow>,
    pub inserted_lines: usize,
    pub deleted_lines: usize,
}

fn inline_segments(left: &str, right: &str) -> (Vec<DiffSegment>, Vec<DiffSegment>) {
    let char_diff = TextDiff::from_chars(left, right);
    let mut left_segs: Vec<DiffSegment> = Vec::new();
    let mut right_segs: Vec<DiffSegment> = Vec::new();
    let push_seg = |segs: &mut Vec<DiffSegment>, s: &str, changed: bool| {
        if let Some(last) = segs.last_mut()
            && last.changed == changed
        {
            last.text.push_str(s);
        } else {
            segs.push(DiffSegment {
                text: s.to_owned(),
                changed,
            });
        }
    };
    for ch in char_diff.iter_all_changes() {
        match ch.tag() {
            ChangeTag::Equal => {
                push_seg(&mut left_segs, ch.value(), false);
                push_seg(&mut right_segs, ch.value(), false);
            }
            ChangeTag::Delete => push_seg(&mut left_segs, ch.value(), true),
            ChangeTag::Insert => push_seg(&mut right_segs, ch.value(), true),
        }
    }
    (left_segs, right_segs)
}

/// Compute side-by-side aligned diff rows between `left` and `right`.
pub fn diff_texts(left: &str, right: &str) -> DiffReport {
    let diff = TextDiff::from_lines(left, right);
    let mut rows = Vec::new();
    let mut left_num = 1usize;
    let mut right_num = 1usize;
    let mut inserted_lines = 0usize;
    let mut deleted_lines = 0usize;

    let mut pending_deletes: Vec<(usize, String)> = Vec::new();
    let mut pending_inserts: Vec<(usize, String)> = Vec::new();

    let flush_pending = |rows: &mut Vec<DiffRow>,
                         dels: &mut Vec<(usize, String)>,
                         ins: &mut Vec<(usize, String)>| {
        let pair_len = dels.len().max(ins.len());
        for i in 0..pair_len {
            let d = dels.get(i);
            let a = ins.get(i);
            let left_text = d.map(|(_, s)| s.clone()).unwrap_or_default();
            let right_text = a.map(|(_, s)| s.clone()).unwrap_or_default();
            let tag = match (d, a) {
                (Some(_), Some(_)) => DiffTag::Replace,
                (Some(_), None) => DiffTag::Delete,
                (None, Some(_)) => DiffTag::Insert,
                (None, None) => DiffTag::Equal,
            };
            let (left_segments, right_segments) = if tag == DiffTag::Replace {
                inline_segments(&left_text, &right_text)
            } else {
                (Vec::new(), Vec::new())
            };
            rows.push(DiffRow {
                left_line: d.map(|(n, _)| *n),
                left_text,
                right_line: a.map(|(n, _)| *n),
                right_text,
                left_segments,
                right_segments,
                tag,
            });
        }
        dels.clear();
        ins.clear();
    };

    for change in diff.iter_all_changes() {
        let line = change.value().trim_end_matches(['\r', '\n']).to_owned();
        match change.tag() {
            ChangeTag::Equal => {
                flush_pending(&mut rows, &mut pending_deletes, &mut pending_inserts);
                rows.push(DiffRow {
                    left_line: Some(left_num),
                    left_text: line.clone(),
                    right_line: Some(right_num),
                    right_text: line,
                    left_segments: Vec::new(),
                    right_segments: Vec::new(),
                    tag: DiffTag::Equal,
                });
                left_num += 1;
                right_num += 1;
            }
            ChangeTag::Delete => {
                pending_deletes.push((left_num, line));
                left_num += 1;
                deleted_lines += 1;
            }
            ChangeTag::Insert => {
                pending_inserts.push((right_num, line));
                right_num += 1;
                inserted_lines += 1;
            }
        }
    }

    flush_pending(&mut rows, &mut pending_deletes, &mut pending_inserts);

    DiffReport {
        rows,
        inserted_lines,
        deleted_lines,
    }
}
