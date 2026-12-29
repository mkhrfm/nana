use super::*;
use crate::selection_range::SelectionRange;

fn select(editor: &mut Editor, value: &str) {
    editor
        .execute_editor_command(parse_command_line(&format!("select {value}"), false).unwrap())
        .unwrap();
    assert!(editor.command_error.is_none(), "{:?}", editor.command_error);
}
fn selected(editor: &Editor) -> String {
    let (a, b) = editor.selection_range().unwrap();
    editor.document.text(a.offset..b.offset).unwrap()
}

#[test]
fn select_all_takes_no_arguments_and_selects_the_entire_document() {
    let command = parse_command_line("select-all", false).unwrap();
    assert_eq!(command, parse_command_line("select 1..end", false).unwrap());
    assert!(parse_command_line("select-all 2", false).is_err());

    for (name, text) in [
        ("select-all-empty", ""),
        ("select-all-crlf", "abc\r\n日本語\r\n"),
        ("select-all-tail", "abc\n👩‍💻"),
    ] {
        let (mut editor, _) = wrap_fixture(name, text, 30, 8);
        editor.execute_editor_command(command.clone()).unwrap();
        assert!(editor.command_error.is_none());
        if text.is_empty() {
            assert!(editor.selection_range().is_none());
        } else {
            assert_eq!(selected(&editor), text);
        }
    }
}

#[test]
fn inclusive_range_selects_graphemes_lines_and_crlf() {
    let (mut e, _) = wrap_fixture("select-unicode", "ab\r\n日e\u{301}👩‍💻\tZ\r\ntail\r\n", 30, 8);
    for (range, expected) in [
        ("1", "ab\r\n"),
        ("1:1..1:end", "ab"),
        ("2:2..2:3", "e\u{301}👩‍💻"),
        ("2:3..2:2", "e\u{301}👩‍💻"),
        ("2:4..2:4", "\t"),
        ("2..3", "日e\u{301}👩‍💻\tZ\r\ntail\r\n"),
        ("3:1..end:eol", "tail\r\n"),
    ] {
        select(&mut e, range);
        assert_eq!(selected(&e), expected, "{range}");
    }
    select(&mut e, "end");
    assert!(e.selection_range().is_none());
}

#[test]
fn range_errors_preserve_selection_and_multiple_cursors() {
    let (mut e, _) = wrap_fixture("select-atomic", "abc\nxyz", 20, 5);
    select(&mut e, "1:2..1:end");
    e.additional_cursors.push(AdditionalCursor {
        position: TextPosition {
            offset: 4,
            row: 1,
            col: 0,
        },
        anchor: None,
        goal: None,
    });
    let cursor = e.cursor;
    let anchor = e.selection;
    for bad in [
        "0",
        "-1",
        "1-2",
        "1..",
        "1:1",
        "1:0..1:2",
        "1:1..1:end-2",
        "1..2..3",
        "184467440737095516160",
    ] {
        assert!(SelectionRange::parse(bad).is_err(), "{bad}");
    }
    for bad in ["99", "1:99..2:1", "2..1"] {
        assert!(
            e.select_range(&SelectionRange::parse(bad).unwrap())
                .is_err()
        );
        assert_eq!(e.cursor, cursor);
        assert_eq!(
            e.selection.map(|p| (p.offset, p.row, p.col)),
            anchor.map(|p| (p.offset, p.row, p.col))
        );
        assert_eq!(e.additional_cursors.len(), 1);
    }
    select(&mut e, "2");
    assert!(e.additional_cursors.is_empty());
    assert_eq!(selected(&e), "xyz");
    e.execute_editor_command(EditorCommand::Backspace).unwrap();
    assert_eq!(e.document.text(0..e.document.len()).unwrap(), "abc\n");
}

#[test]
fn empty_lines_and_empty_document_have_defined_ranges() {
    for (name, source, range, expected) in [
        ("select-empty", "", "1", ""),
        ("select-empty-end", "", "1:1..1:end", ""),
        ("select-blank", "\n\nx", "2", "\n"),
        ("select-no-newline", "abc", "1", "abc"),
    ] {
        let (mut e, _) = wrap_fixture(name, source, 20, 5);
        select(&mut e, range);
        assert_eq!(
            e.selection_range()
                .map(|_| selected(&e))
                .unwrap_or_default(),
            expected
        );
    }
}

#[test]
fn range_viewport_shows_whole_selection_or_its_start() {
    let source = (1..=30).map(|n| format!("row{n:02}\n")).collect::<String>();
    for wrap in [false, true] {
        let (mut e, mut terminal) = wrap_fixture(
            if wrap { "select-wrap" } else { "select-flat" },
            &source,
            20,
            6,
        );
        e.wrap.enabled = wrap;
        select(&mut e, "2..3");
        terminal.draw(|f| e.draw(f).unwrap()).unwrap();
        assert_eq!(e.top_row, 0);
        select(&mut e, "8..10");
        terminal.draw(|f| e.draw(f).unwrap()).unwrap();
        assert_eq!(e.top_row, 5);
        assert!(buffer_line(&terminal, 4).contains("row10"));
        let top = e.top_row;
        terminal.draw(|f| e.draw(f).unwrap()).unwrap();
        assert_eq!(e.top_row, top);
        select(&mut e, "12..25");
        terminal.draw(|f| e.draw(f).unwrap()).unwrap();
        assert_eq!(e.top_row, 11);
        assert!(buffer_line(&terminal, 0).contains("row12"));
    }
}

#[test]
fn wrapped_and_horizontal_ranges_use_visible_character_extent() {
    let (mut e, mut t) = wrap_fixture("select-width", "abcdefghijklmnopqrstuvwxyz\n", 10, 4);
    e.show_line_numbers = false;
    select(&mut e, "1:9..1:22");
    t.draw(|f| e.draw(f).unwrap()).unwrap();
    assert_eq!(e.wrap.top.unwrap().col, 0);
    select(&mut e, "1");
    // Three visual rows fit exactly; the final newline does not add a row.
    t.draw(|f| e.draw(f).unwrap()).unwrap();
    assert_eq!(e.wrap.top.unwrap().col, 0);
    e.wrap.enabled = false;
    e.horizontal_scroll = Some(0);
    select(&mut e, "1:12..1:16");
    t.draw(|f| e.draw(f).unwrap()).unwrap();
    assert_eq!(e.horizontal_scroll, Some(6));
    select(&mut e, "1:13..1:14");
    t.draw(|f| e.draw(f).unwrap()).unwrap();
    assert_eq!(e.horizontal_scroll, Some(6));
    select(&mut e, "1:4..1:25");
    t.draw(|f| e.draw(f).unwrap()).unwrap();
    assert_eq!(e.horizontal_scroll, Some(3));
}

#[test]
fn selected_trailing_empty_line_can_be_rendered_and_edited() {
    for wrap in [false, true] {
        let (mut e, mut t) = wrap_fixture(
            if wrap {
                "select-eof-wrap"
            } else {
                "select-eof-flat"
            },
            "abc\n",
            15,
            4,
        );
        e.wrap.enabled = wrap;
        select(&mut e, "end");
        t.draw(|f| e.draw(f).unwrap()).unwrap();
        e.execute_editor_command(EditorCommand::Insert("x".into()))
            .unwrap();
        assert_eq!(e.document.text(0..e.document.len()).unwrap(), "abc\nx");
        t.draw(|f| e.draw(f).unwrap()).unwrap();
    }
}

#[test]
fn fully_visible_tabs_and_partial_last_line_do_not_scroll() {
    for (name, source, range) in [
        ("select-tabs", "X\tabc\tZ", "1:2..1:7"),
        ("select-partial", "1234567890\na日本語日本語", "1:1..2:1"),
    ] {
        let (mut e, mut t) = wrap_fixture(name, source, 10, 4);
        e.wrap.enabled = false;
        e.show_line_numbers = false;
        e.indent_width = 4;
        e.horizontal_scroll = Some(0);
        select(&mut e, range);
        t.draw(|f| e.draw(f).unwrap()).unwrap();
        assert_eq!(e.horizontal_scroll, Some(0));
    }
}

#[test]
fn wrapped_exact_width_selected_newline_does_not_scroll_visible_text() {
    let (mut e, mut t) = wrap_fixture("select-exact", "FIRST\nabcdefghijklmnopqrst\nEND\n", 10, 4);
    e.show_line_numbers = false;
    e.wrap.invalidate();
    e.top_row = 0;
    e.top_offset = 0;
    t.draw(|f| e.draw(f).unwrap()).unwrap();
    select(&mut e, "2");
    t.draw(|f| e.draw(f).unwrap()).unwrap();
    assert!(buffer_line(&t, 0).contains("FIRST"));
    assert_eq!(e.top_row, 0);
}

#[test]
fn far_column_selection_remains_responsive() {
    let (mut e, mut t) = wrap_fixture("select-far", &"A".repeat(10_100), 80, 4);
    e.wrap.enabled = false;
    e.show_line_numbers = false;
    e.horizontal_scroll = Some(0);
    let start = Instant::now();
    select(&mut e, "1:10000..1:10010");
    t.draw(|f| e.draw(f).unwrap()).unwrap();
    assert_eq!(e.horizontal_scroll, Some(9930));
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "10 KB line selection must remain interactive"
    );
}

#[test]
fn selection_viewport_accounts_for_sticky_headers_and_upward_scroll() {
    let source = format!("root\n    middle\n{}", "        leaf\n".repeat(40));
    for wrap in [false, true] {
        let (mut e, mut t) = wrap_fixture(
            if wrap {
                "select-sticky-wrap"
            } else {
                "select-sticky-flat"
            },
            &source,
            40,
            6,
        );
        e.wrap.enabled = wrap;
        e.show_line_numbers = false;
        select(&mut e, "20..22");
        t.draw(|f| e.draw(f).unwrap()).unwrap();
        assert_eq!(e.sticky_visible_rows, 2);
        assert_eq!(e.top_row, 19);
        assert!(buffer_line(&t, 4).contains("leaf"));
        select(&mut e, "4..5");
        t.draw(|f| e.draw(f).unwrap()).unwrap();
        assert_eq!(e.top_row, 3);
    }
}

fn run_mark(e: &mut Editor, name: &str) {
    e.execute_editor_command(parse_command_line(name, false).unwrap())
        .unwrap();
    assert!(e.command_error.is_none(), "{:?}", e.command_error);
}

#[test]
fn mark_commands_preserve_point_for_selection_and_swap_both_ways() {
    let (mut e, _) = wrap_fixture("mark-commands", "日a\r\n本b", 30, 8);
    for name in [
        "goto-mark",
        "exchange-point-and-mark",
        "select-to-mark",
        "set-mark",
    ] {
        assert!(parse_command_line(&format!("{name} x"), false).is_err());
        if name != "set-mark" {
            select(&mut e, "1:1..1:1");
            e.execute_editor_command(parse_command_line(name, false).unwrap())
                .unwrap();
            assert_eq!(e.command_error.take().unwrap().0, "Mark is not set");
            assert_eq!(selected(&e), "日");
        }
    }
    e.selection = None;
    run_mark(&mut e, "set-mark");
    e.execute_editor_command(EditorCommand::FileEnd).unwrap();
    assert!(e.selection.is_none());
    run_mark(&mut e, "select-to-mark");
    assert_eq!(selected(&e), "日a\r\n本b");
    assert_eq!(e.cursor, e.document.len());
    run_mark(&mut e, "exchange-point-and-mark");
    assert_eq!(e.cursor, 0);
    assert!(e.selection.is_none());
    run_mark(&mut e, "select-to-mark");
    assert_eq!(selected(&e), "日a\r\n本b");
    run_mark(&mut e, "exchange-point-and-mark");
    assert_eq!((e.row, e.col), (1, 2));
    run_mark(&mut e, "set-mark");
    run_mark(&mut e, "goto-mark");
    run_mark(&mut e, "select-to-mark");
    assert!(e.selection.is_none());
    assert!(!e.dirty && e.undo.is_empty());
}

#[test]
fn mark_tracks_edits_history_and_combining_characters() {
    let (mut e, _) = wrap_fixture("mark-history", "abcd", 30, 8);
    for cmd in [
        EditorCommand::MoveRight,
        EditorCommand::MoveRight,
        EditorCommand::SetMark,
        EditorCommand::FileStart,
        EditorCommand::Insert("日".into()),
    ] {
        e.execute_editor_command(cmd).unwrap();
    }
    run_mark(&mut e, "goto-mark");
    assert_eq!(e.cursor, 5);
    select(&mut e, "1:3..1:4");
    e.execute_editor_command(EditorCommand::Delete).unwrap();
    run_mark(&mut e, "goto-mark");
    assert_eq!(e.cursor, 4);
    e.execute_editor_command(EditorCommand::Undo).unwrap();
    run_mark(&mut e, "goto-mark");
    assert_eq!(e.cursor, 5);
    e.execute_editor_command(EditorCommand::Redo).unwrap();
    run_mark(&mut e, "goto-mark");
    assert_eq!(e.cursor, 4);
    e.execute_editor_command(EditorCommand::Insert("\u{301}".into()))
        .unwrap();
    run_mark(&mut e, "goto-mark");
    assert_eq!(e.cursor, 3);
}

#[test]
fn mark_tracks_staged_matches_only_on_publication() {
    let (mut e, _) = wrap_fixture("mark-replace", "aba!", 30, 8);
    e.execute_editor_command(EditorCommand::FileEnd).unwrap();
    run_mark(&mut e, "set-mark");
    e.execute_editor_command(EditorCommand::Replace(
        ReplaceMode::Literal,
        "a".into(),
        "日本".into(),
    ))
    .unwrap();
    assert_eq!(e.document.mark, Some(4));
    finish_replacement(&mut e);
    e.execute_editor_command(EditorCommand::FileStart).unwrap();
    run_mark(&mut e, "goto-mark");
    assert_eq!(e.cursor, "日本b日本!".len());
}

#[test]
fn mark_after_replacing_the_final_newline_is_a_valid_boundary() {
    for text in ["x\n", "x\r\n"] {
        let (mut e, _) = wrap_fixture("mark-tail", text, 30, 8);
        run_mark(&mut e, "select-all");
        run_mark(&mut e, "insert-text 日");
        run_mark(&mut e, "set-mark");
        run_mark(&mut e, "goto-mark");
        assert_eq!(e.cursor, "日".len());
    }
}

#[test]
fn mark_alias_preserves_selection_and_insertion_stays_after_mark() {
    let (mut e, _) = wrap_fixture("mark-alias", "abc", 30, 8);
    e.keybindings = Keybindings::load(
        "[aliases]\nremember = 'set-mark'\n[keybindings.editor]\nremember = ['f2']\n",
        "config.toml",
    )
    .unwrap();
    select(&mut e, "1:2..1:2");
    e.handle_key(KeyEvent::new(KeyCode::F(2), KeyModifiers::NONE))
        .unwrap();
    assert_eq!(selected(&e), "b");
    run_mark(&mut e, "goto-mark");
    run_mark(&mut e, "insert-text xyz");
    run_mark(&mut e, "select-to-mark");
    assert_eq!(selected(&e), "xyz");
}
