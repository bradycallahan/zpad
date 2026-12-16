//! Side-by-side line diffing built on `similar`.

use similar::{ChangeTag, TextDiff};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffTag {
    Equal,
    Delete,
    Insert,
    Replace,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffRow {
    pub left_line: Option<usize>,
    pub left_text: String,
    pub right_line: Option<usize>,
    pub right_text: String,
    pub tag: DiffTag,
}

#[derive(Debug, Clone, Default)]
pub struct DiffReport {
    pub rows: Vec<DiffRow>,
    pub inserted_lines: usize,
    pub deleted_lines: usize,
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
            let tag = match (d, a) {
                (Some(_), Some(_)) => DiffTag::Replace,
                (Some(_), None) => DiffTag::Delete,
                (None, Some(_)) => DiffTag::Insert,
                (None, None) => DiffTag::Equal,
            };
            rows.push(DiffRow {
                left_line: d.map(|(n, _)| *n),
                left_text: d.map(|(_, s)| s.clone()).unwrap_or_default(),
                right_line: a.map(|(n, _)| *n),
                right_text: a.map(|(_, s)| s.clone()).unwrap_or_default(),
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
