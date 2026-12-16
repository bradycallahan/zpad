//! `zpad-core`: Headless text buffer, encoding, history, search, and transforms for Zpad.
//!
//! Zero GUI dependencies. Every operation is unit-testable headlessly.

pub mod diff;
pub mod document;
pub mod encoding;
pub mod history;
pub mod search;
pub mod transforms;

pub use diff::{DiffReport, DiffRow, DiffSegment, DiffTag, diff_texts};
pub use document::{
    ColumnEditorMode, ColumnNumberFormat, CursorPosition, Document, DocumentError, OutlineSymbol,
};
pub use encoding::{LineEnding, TextEncoding};
pub use search::{
    DiskSearchHit, ReplaceInFilesReport, SearchError, SearchMatch, SearchOptions,
    decode_extended_escapes, find_in_files, replace_in_files, word_at_byte,
};
pub use transforms::{
    CaseMode, HashAlgorithm, SortMode, SummaryStats, TransformError, compute_hash,
    current_datetime_string, shuffle_lines, summarize_text,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoding::{decode_bytes, encode_text};
    use crate::transforms::*;

    #[test]
    fn encoding_roundtrip_utf16le_and_win1252() {
        let src = "Hello — café\nLine 2\n";
        let utf16 = encode_text(src, TextEncoding::Utf16Le, LineEnding::Crlf);
        assert!(utf16.starts_with(&[0xFF, 0xFE]));
        let decoded = decode_bytes(&utf16);
        assert_eq!(decoded.encoding, TextEncoding::Utf16Le);
        assert_eq!(decoded.line_ending, LineEnding::Crlf);
        assert_eq!(decoded.text, src);
        assert!(!decoded.had_lossy_bytes);

        // Windows-1252 smart quote + euro sign (invalid UTF-8 triggers chardetng/Win1252)
        let win1252_bytes = b"Price: \x8050 \x93hello\x94\r\n";
        let dec_1252 = decode_bytes(win1252_bytes);
        assert_eq!(dec_1252.encoding, TextEncoding::Windows1252);
        assert_eq!(dec_1252.line_ending, LineEnding::Crlf);
        assert_eq!(dec_1252.text, "Price: €50 “hello”\n");
    }

    #[test]
    fn undo_redo_coalesces_typing_and_reverses_cleanly() {
        let mut doc = Document::new_untitled("1", "Untitled 1");
        assert!(!doc.is_dirty());
        for ch in ["H", "e", "l", "l", "o"] {
            doc.insert_text(ch);
        }
        assert_eq!(doc.text(), "Hello");
        assert!(doc.is_dirty());

        // Coalesced into a single undo step
        assert!(doc.undo());
        assert_eq!(doc.text(), "");
        assert!(!doc.is_dirty());

        assert!(doc.redo());
        assert_eq!(doc.text(), "Hello");
        assert!(doc.is_dirty());
    }

    #[test]
    fn grapheme_backspace_handles_emoji() {
        let mut doc = Document::new_untitled("1", "Untitled 1");
        doc.insert_text("hi 👋🏽!");
        doc.backspace(); // removes '!'
        doc.backspace(); // removes entire multi-codepoint emoji cluster
        assert_eq!(doc.text(), "hi ");
    }

    #[test]
    fn search_and_atomic_replace_all() {
        let mut doc = Document::from_text(
            "1",
            "log.txt",
            None,
            "INFO start\nWARN low disk\nwarn retry\n",
            TextEncoding::Utf8,
            LineEnding::Lf,
        );
        let opts = SearchOptions {
            case_sensitive: false,
            regex: false,
            extended: false,
            whole_word: true,
        };
        let hits = doc.find_all("warn", &opts).unwrap();
        assert_eq!(hits.len(), 2);

        let replaced = doc.replace_all("warn", "ERROR", &opts).unwrap();
        assert_eq!(replaced, 2);
        assert_eq!(doc.text(), "INFO start\nERROR low disk\nERROR retry\n");

        // Single undo restores both replacements atomically
        assert!(doc.undo());
        assert_eq!(doc.text(), "INFO start\nWARN low disk\nwarn retry\n");
    }

    #[test]
    fn transforms_cover_lines_base64_url_json() {
        assert_eq!(sort_lines("10\n2\n1\n", SortMode::NumericAsc), "1\n2\n10\n");
        assert_eq!(deduplicate_lines("b\na\nb\nc\na\n"), "b\na\nc\n");
        assert_eq!(remove_empty_lines("a\n\n  \nb\n", true), "a\nb\n");
        assert_eq!(trim_lines("  hi \n\tworld\t\n", true, true), "hi\nworld\n");

        let b64 = base64_encode("zpad rocks!");
        assert_eq!(base64_decode(&b64).unwrap(), "zpad rocks!");

        let enc = url_encode("hello world/100%");
        assert_eq!(enc, "hello%20world%2F100%25");
        assert_eq!(url_decode(&enc).unwrap(), "hello world/100%");

        let pretty = json_pretty(r#"{"z":1,"a":[true,false]}"#).unwrap();
        assert!(pretty.contains('\n'));
        assert_eq!(json_minify(&pretty).unwrap(), r#"{"a":[true,false],"z":1}"#);
    }

    #[test]
    fn viewport_bounds_ultra_long_lines() {
        let long_line = "x".repeat(50_000);
        let doc = Document::from_text(
            "1",
            "min.json",
            None,
            &long_line,
            TextEncoding::Utf8,
            LineEnding::Lf,
        );
        let rows = doc.viewport_lines(0, 10, 512);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].1.len(), 512);
        assert!(rows[0].2);
    }

    #[test]
    fn notepad_pp_line_ops_and_motions() {
        let mut doc = Document::from_text(
            "1",
            "test.txt",
            None,
            "  alpha\nbeta\ngamma\n",
            TextEncoding::Utf8,
            LineEnding::Lf,
        );
        assert_eq!(doc.line_count(), 4); // trailing empty line after final \n
        doc.move_line_home(false);
        assert_eq!(
            doc.cursor_position(),
            CursorPosition {
                line: 1,
                column: 3,
                byte_offset: 2
            }
        );
        doc.move_line_home(false);
        assert_eq!(
            doc.cursor_position(),
            CursorPosition {
                line: 1,
                column: 1,
                byte_offset: 0
            }
        );

        doc.duplicate_line_or_selection();
        assert_eq!(doc.text(), "  alpha\n  alpha\nbeta\ngamma\n");

        doc.delete_current_line();
        assert_eq!(doc.text(), "  alpha\nbeta\ngamma\n");

        doc.goto_line(2);
        assert_eq!(doc.cursor_position().line, 2);
        doc.move_current_line(true);
        assert_eq!(doc.text(), "  alpha\ngamma\nbeta\n");

        // Bookmarks & triage
        doc.goto_line(1);
        doc.toggle_bookmark_at_cursor();
        doc.goto_line(3);
        doc.toggle_bookmark_at_cursor();
        assert_eq!(doc.copy_bookmarked_lines(), "  alpha\nbeta");
        assert!(doc.jump_bookmark(true));
        assert_eq!(doc.cursor_position().line, 1);

        // Diff
        let rep = diff_texts("a\nb\nc\n", "a\nx\nc\nd\n");
        assert_eq!(rep.deleted_lines, 1);
        assert_eq!(rep.inserted_lines, 2);

        // Brace matching, comment toggle, inverse bookmark
        let mut code = Document::from_text(
            "2",
            "main.rs",
            None,
            "fn f() {\n    let x = 1;\n}\n",
            TextEncoding::Utf8,
            LineEnding::Lf,
        );
        code.set_cursor_byte(7, false); // at '{'
        let close = code.matching_brace_byte().unwrap();
        assert_eq!(close, 24);
        code.goto_line(2);
        code.toggle_line_comment("// ");
        assert!(code.line_text(1).unwrap().starts_with("// "));
        code.toggle_line_comment("// ");
        assert!(!code.line_text(1).unwrap().starts_with("// "));
        code.inverse_bookmarks();
        assert_eq!(code.bookmark_count(), code.line_count());
    }

    #[test]
    fn wave3_transforms_case_hex_xml_and_summary() {
        assert_eq!(convert_case("hello world", CaseMode::Title), "Hello World");
        assert_eq!(convert_case("AbC", CaseMode::Invert), "aBc");
        assert_eq!(ascii_to_hex("Hi!"), "48 69 21");
        assert_eq!(hex_to_ascii("48 69 21").unwrap(), "Hi!");
        assert_eq!(tabs_to_spaces("\tHi", 4), "    Hi");
        assert_eq!(leading_spaces_to_tabs("    Hi", 4), "\tHi");

        let xml = xml_pretty("<root><item>ok</item></root>");
        assert!(xml.contains("\n  <item>ok</item>\n"));
        assert_eq!(xml_minify(&xml), "<root><item>ok</item></root>");

        let stats = summarize_text("one two\nthree");
        assert_eq!(stats.lines, 2);
        assert_eq!(stats.words, 3);
        assert_eq!(stats.chars_no_spaces, 11);

        assert_eq!(
            sort_lines("log10\nlog2\nlog1\n", SortMode::NaturalAsc),
            "log1\nlog2\nlog10\n"
        );
        assert_eq!(
            compute_hash("abc", HashAlgorithm::Sha256),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            compute_hash("abc", HashAlgorithm::Md5),
            "900150983cd24fb0d6963f7d28e17f72"
        );
        assert!(current_datetime_string().len() >= 19);
    }

    #[test]
    fn multicursor_and_column_block_atomic_undo() {
        let mut doc = Document::from_text(
            "3",
            "cols.txt",
            None,
            "foo=1\nbar=2\nbaz=3\n",
            TextEncoding::Utf8,
            LineEnding::Lf,
        );
        doc.select_column_block(0, 0, 2, 3);
        assert_eq!(doc.cursor_count(), 3);
        doc.insert_text("var");
        assert_eq!(doc.text(), "var=1\nvar=2\nvar=3\n");
        assert!(doc.undo());
        assert_eq!(doc.text(), "foo=1\nbar=2\nbaz=3\n");
        assert!(doc.redo());
        assert_eq!(doc.text(), "var=1\nvar=2\nvar=3\n");
    }

    #[test]
    fn detects_external_disk_changes() {
        let p = std::env::temp_dir().join(format!("zpad-watch-{}.txt", std::process::id()));
        std::fs::write(&p, b"initial").unwrap();
        let mut doc = Document::load_from_path("w1", &p).unwrap();
        assert!(!doc.has_changed_on_disk());
        std::fs::write(&p, b"modified externally").unwrap();
        assert!(doc.has_changed_on_disk());
        doc.acknowledge_disk_state();
        assert!(!doc.has_changed_on_disk());
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn column_editor_inserts_padded_sequence_atomically() {
        let mut doc = Document::from_text(
            "c1",
            "seq.txt",
            None,
            "a\nb\nc\nd\n",
            TextEncoding::Utf8,
            LineEnding::Lf,
        );
        doc.select_column_block(0, 0, 3, 0);
        doc.apply_column_editor(&ColumnEditorMode::Numbers {
            initial: 8,
            step: 2,
            repeat: 1,
            leading_zeros: true,
            format: ColumnNumberFormat::Decimal,
        });
        assert_eq!(doc.text(), "08a\n10b\n12c\n14d\n");
        assert!(doc.undo());
        assert_eq!(doc.text(), "a\nb\nc\nd\n");
    }

    #[test]
    fn inline_diff_and_replace_in_files() {
        let rep = diff_texts("let x = 1;\n", "let x = 42;\n");
        assert_eq!(rep.rows.len(), 1);
        assert_eq!(rep.rows[0].tag, DiffTag::Replace);
        assert!(
            rep.rows[0]
                .left_segments
                .iter()
                .any(|s| s.changed && s.text == "1")
        );
        assert!(
            rep.rows[0]
                .right_segments
                .iter()
                .any(|s| s.changed && s.text == "42")
        );

        let dir = std::env::temp_dir().join(format!("zpad-rif-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("sample.rs");
        std::fs::write(&f, b"fn old_name() {}\r\n").unwrap();

        let opts = SearchOptions {
            case_sensitive: true,
            regex: false,
            extended: false,
            whole_word: true,
        };
        let dry = replace_in_files(&dir, "old_name", "new_name", Some("rs"), &opts, true).unwrap();
        assert_eq!(dry.files_modified, 1);
        assert_eq!(dry.replacements, 1);
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "fn old_name() {}\r\n");

        let wet = replace_in_files(&dir, "old_name", "new_name", Some("rs"), &opts, false).unwrap();
        assert_eq!(wet.replacements, 1);
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "fn new_name() {}\r\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn folding_outline_readonly_extended_and_completion() {
        let src =
            "fn alpha_one() {\n    let val = 1;\n}\nfn alpha_two() {\n    let other = 2;\n}\n";
        let mut doc =
            Document::from_text("x", "lib.rs", None, src, TextEncoding::Utf8, LineEnding::Lf);

        // Fold block
        assert_eq!(doc.fold_end_line(0), Some(2));
        assert!(doc.toggle_fold(0));
        assert!(doc.is_line_hidden_by_fold(1));
        assert!(doc.is_line_hidden_by_fold(2));
        assert!(!doc.is_line_hidden_by_fold(3));
        assert!(doc.toggle_fold(0));
        assert!(!doc.is_line_hidden_by_fold(1));

        // Outline symbols
        let syms = doc.extract_outline();
        assert_eq!(syms.len(), 2);
        assert_eq!(syms[0].name, "alpha_one");
        assert_eq!(syms[1].line_1based, 4);

        // Word completion
        let hits = doc.complete_word_candidates("alpha_", 10);
        assert_eq!(hits, vec!["alpha_one".to_owned(), "alpha_two".to_owned()]);

        // Extended search (\n)
        let ext_opts = SearchOptions {
            extended: true,
            ..Default::default()
        };
        let found = doc.find_all("}\nfn", &ext_opts).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(decode_extended_escapes(r"a\tb\nc"), "a\tb\nc");

        // Read-only guard
        doc.set_read_only(true);
        doc.insert_text("MUTATE");
        assert_eq!(doc.text(), src);
        assert_eq!(doc.replace_all("let", "var", &ext_opts).unwrap(), 0);
        assert_eq!(doc.text(), src);
    }
}
