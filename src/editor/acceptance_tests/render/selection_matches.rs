use super::*;
use ratatui::{
    Terminal,
    backend::TestBackend,
    buffer::{Buffer, Cell},
};
use std::ops::Range;

fn draw(editor: &mut Editor, terminal: &mut Terminal<TestBackend>) -> Buffer {
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    terminal.backend().buffer().clone()
}

fn select(editor: &mut Editor, range: Range<usize>) {
    editor
        .set_position(editor.position_at(range.start).unwrap())
        .unwrap();
    editor.selection = Some(editor.position_at(range.end).unwrap());
}

fn assert_highlighted(before: &Cell, after: &Cell) {
    assert_ne!(after.bg, before.bg, "{}", after.symbol());
    let mut expected = before.clone();
    expected.bg = after.bg;
    assert_eq!(after, &expected);
}

#[test]
fn selection_matches_preserve_syntax_and_follow_the_selection_in_both_layouts() {
    let path = std::env::temp_dir().join(format!("nana-match-syntax-{}.rs", std::process::id()));
    let source = "let foobar = foo;\nlet Foo = bar;\n";
    fs::write(&path, source).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    fs::remove_file(path).unwrap();
    editor.show_line_numbers = false;
    let mut terminal = Terminal::new(TestBackend::new(40, 5)).unwrap();

    for wrap in [false, true] {
        editor
            .execute_editor_command(EditorCommand::SetWrap(wrap))
            .unwrap();
        editor.set_position(editor.position_at(4).unwrap()).unwrap();
        editor.selection = None;
        let before = draw(&mut editor, &mut terminal);
        editor
            .execute_editor_command(parse_command_line("select 1:5..1:7", false).unwrap())
            .unwrap();
        let after = draw(&mut editor, &mut terminal);
        assert_eq!(after[(4, 0)].bg, before[(4, 0)].bg, "cursor background");
        assert!(after[(5, 0)].modifier.contains(Modifier::REVERSED));
        assert_eq!(after[(5, 0)].fg, before[(5, 0)].fg);
        for x in 13..16 {
            assert_highlighted(&before[(x, 0)], &after[(x, 0)]);
        }
        assert_eq!(after[(16, 0)], before[(16, 0)]);
        assert_eq!(after[(4, 1)], before[(4, 1)]);

        editor
            .execute_editor_command(parse_command_line("select 1:5..1:10", false).unwrap())
            .unwrap();
        let extended = draw(&mut editor, &mut terminal);
        assert_eq!(extended[(13, 0)], before[(13, 0)]);
        editor
            .handle_key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE))
            .unwrap();
        let cleared = draw(&mut editor, &mut terminal);
        assert_eq!(cleared[(5, 0)], before[(5, 0)]);
        assert_eq!(cleared[(13, 0)], before[(13, 0)]);

        assert_ne!(before[(0, 1)].fg, before[(3, 1)].fg, "keyword color");
        select(&mut editor, 0..3);
        let keyword = draw(&mut editor, &mut terminal);
        assert_highlighted(&before[(0, 1)], &keyword[(0, 1)]);
    }
}

#[test]
fn selection_matches_respect_document_graphemes_and_exact_unicode() {
    let source = "日e 日e\u{301} 日e\n👩 👩‍💻 👩\né e\u{301} é\n";
    let (mut editor, mut terminal) = wrap_fixture("match-graphemes", source, 25, 6);
    editor.show_line_numbers = false;
    for (selected, matching, other) in [
        ("日e", (8, 0), (4, 0)),
        ("👩", (6, 1), (3, 1)),
        ("é", (4, 2), (2, 2)),
    ] {
        let start = source.find(selected).unwrap();
        editor
            .set_position(editor.position_at(start).unwrap())
            .unwrap();
        editor.selection = None;
        let before = draw(&mut editor, &mut terminal);
        select(&mut editor, start..start + selected.len());
        let after = draw(&mut editor, &mut terminal);
        assert_highlighted(&before[matching], &after[matching]);
        assert_eq!(after[other], before[other], "{selected}");
    }
}

#[test]
fn selection_matches_use_grapheme_boundaries_in_long_flag_runs() {
    let flag = "🇯🇵";
    let source = format!("{}\n", flag.repeat(54));
    // The 41st flag is more than 256 bytes into a single run of regional
    // indicators. Pairing needs the run's prior context or a known boundary.
    for (wrap, width, position) in [(false, 120, (80, 0)), (true, 26, (2, 3))] {
        let (mut editor, mut terminal) =
            wrap_fixture("match-regional-indicators", &source, width, 6);
        editor.wrap.enabled = wrap;
        editor.show_line_numbers = false;
        let before = draw(&mut editor, &mut terminal);
        assert_eq!(before[position].symbol(), flag);
        select(&mut editor, 0..flag.len());
        let after = draw(&mut editor, &mut terminal);
        assert_highlighted(&before[position], &after[position]);
    }
}

#[test]
fn selection_matches_use_an_underline_with_the_terminal_default_background() {
    let (mut editor, mut terminal) =
        wrap_fixture("match-terminal-background", "word\nword\n", 20, 4);
    editor.show_line_numbers = false;
    editor.syntax_theme.as_mut().unwrap().settings.background = None;
    for ui_background in [None, Some("#FFFFFF")] {
        let common = editor
            .settings
            .ui_theme
            .values
            .get_mut("common")
            .unwrap()
            .as_table_mut()
            .unwrap();
        if let Some(color) = ui_background {
            common.insert("background".into(), toml::Value::String(color.into()));
        } else {
            common.remove("background");
        }
        editor.selection = None;
        let before = draw(&mut editor, &mut terminal);
        let mut expected = before[(0, 1)].clone();
        assert_eq!(expected.bg, Color::Reset);
        expected.modifier.insert(Modifier::UNDERLINED);
        select(&mut editor, 0..4);
        let after = draw(&mut editor, &mut terminal);
        assert_eq!(after[(0, 1)], expected, "UI background {ui_background:?}");
        assert_eq!(after[(4, 1)], before[(4, 1)]);
    }
}

#[test]
fn selection_matches_distinguish_crlf_and_allow_multiple_lines() {
    let source = "ab\r\ncd\r\n-\r\nab\ncd\n-\nab\r\ncd\r\n";
    let (mut editor, mut terminal) = wrap_fixture("match-line-endings", source, 16, 10);
    editor.show_line_numbers = false;
    for wrap in [false, true] {
        editor.wrap.enabled = wrap;
        editor.selection = None;
        let before = draw(&mut editor, &mut terminal);
        select(&mut editor, 0.."ab\r\ncd".len());
        let after = draw(&mut editor, &mut terminal);
        for y in [6, 7] {
            assert_highlighted(&before[(0, y)], &after[(0, y)]);
            assert_highlighted(&before[(1, y)], &after[(1, y)]);
        }
        for y in [3, 4] {
            assert_eq!(after[(0, y)], before[(0, y)]);
            assert_eq!(after[(1, y)], before[(1, y)]);
        }
    }
}

#[test]
fn selection_matches_paint_clipped_occurrences_after_scrolling() {
    let source = "needle\n____needle!\n";
    let (mut editor, mut terminal) = wrap_fixture("match-scroll", source, 5, 4);
    editor.show_line_numbers = false;
    editor.mouse_scrolled = true;
    let line_start = "needle\n".len();
    editor.wrap.enabled = false;
    editor.top_row = 1;
    editor.top_offset = line_start;
    for (horizontal, visible, highlighted) in [(1, "___ne", 3..5), (6, "edle!", 0..4)] {
        editor.horizontal_scroll = Some(horizontal);
        editor.selection = None;
        let before = draw(&mut editor, &mut terminal);
        assert_eq!(buffer_line(&terminal, 0), visible);
        select(&mut editor, 0..6);
        let after = draw(&mut editor, &mut terminal);
        for x in 0..5 {
            if highlighted.contains(&x) {
                assert_highlighted(&before[(x, 0)], &after[(x, 0)]);
            } else {
                assert_eq!(after[(x, 0)], before[(x, 0)]);
            }
        }
    }

    editor.wrap.enabled = true;
    editor.wrap.set_columns(5);
    editor.wrap.top = Some(
        editor
            .wrap
            .locate(
                &editor.document,
                editor.position_at(line_start + 5).unwrap(),
                line_start,
            )
            .unwrap(),
    );
    editor.selection = None;
    let before = draw(&mut editor, &mut terminal);
    assert_eq!(buffer_line(&terminal, 0), "eedle");
    select(&mut editor, 0..6);
    let after = draw(&mut editor, &mut terminal);
    for x in 0..5 {
        assert_highlighted(&before[(x, 0)], &after[(x, 0)]);
    }
    assert_eq!(after[(0, 1)], before[(0, 1)]);
}

#[test]
fn selection_matches_ignore_the_selected_overlap_and_keep_other_overlaps() {
    let source = "aaaaa aaaaa\n";
    let (mut editor, mut terminal) = wrap_fixture("match-overlap", source, 20, 4);
    editor.show_line_numbers = false;
    let before = draw(&mut editor, &mut terminal);
    select(&mut editor, 0..3);
    let after = draw(&mut editor, &mut terminal);
    for x in 3..6 {
        assert_eq!(after[(x, 0)], before[(x, 0)]);
    }
    for x in 6..11 {
        assert_highlighted(&before[(x, 0)], &after[(x, 0)]);
    }
}

#[test]
fn selection_matches_are_hidden_for_whitespace_rectangles_multiple_cursors_and_search() {
    let source = "  cat\n  cat\n";
    let (mut editor, mut terminal) = wrap_fixture("match-disabled", source, 20, 5);
    editor.show_line_numbers = false;
    let before = draw(&mut editor, &mut terminal);
    select(&mut editor, 0..2);
    let whitespace = draw(&mut editor, &mut terminal);
    assert_eq!(whitespace[(0, 1)], before[(0, 1)]);

    select(&mut editor, 2..5);
    editor.rectangular_selection = true;
    let rectangle = draw(&mut editor, &mut terminal);
    assert_eq!(rectangle[(2, 1)], before[(2, 1)]);
    editor.rectangular_selection = false;
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(7).unwrap()));
    let multicursor = draw(&mut editor, &mut terminal);
    assert_eq!(multicursor[(2, 1)], before[(2, 1)]);
    editor.additional_cursors.clear();

    editor
        .execute_editor_command(EditorCommand::StartSearch)
        .unwrap();
    for ch in "cat".chars() {
        editor
            .handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE))
            .unwrap();
    }
    let searching = draw(&mut editor, &mut terminal);
    assert!(searching[(3, 0)].modifier.contains(Modifier::BOLD));
    assert_eq!(searching[(2, 1)], before[(2, 1)]);
}

#[test]
fn selection_matches_enforce_the_selection_byte_limit() {
    let pattern = format!("X{}", "a".repeat(4095));
    let source = format!("{pattern}a\n{pattern}a\n");
    let (mut editor, mut terminal) = wrap_fixture("match-limit", &source, 20, 4);
    editor.wrap.enabled = false;
    editor.show_line_numbers = false;
    let before = draw(&mut editor, &mut terminal);
    select(&mut editor, 0..4096);
    let at_limit = draw(&mut editor, &mut terminal);
    assert_highlighted(&before[(0, 1)], &at_limit[(0, 1)]);
    select(&mut editor, 0..4097);
    let over_limit = draw(&mut editor, &mut terminal);
    assert_eq!(over_limit[(0, 1)], before[(0, 1)]);
}

#[test]
fn selection_matches_include_the_last_visible_row_at_the_draw_budget() {
    let line = format!("{}\r\n", "a".repeat(4096));
    let source = line.repeat(64);
    let (mut editor, mut terminal) = wrap_fixture("match-full-budget", &source, 80, 65);
    editor.wrap.enabled = false;
    editor.show_line_numbers = false;
    let before = draw(&mut editor, &mut terminal);
    assert_eq!(before[(0, 63)].symbol(), "a");
    select(&mut editor, 0..4096);
    let after = draw(&mut editor, &mut terminal);
    for y in [1, 63] {
        assert_highlighted(&before[(0, y)], &after[(0, y)]);
    }
}

#[test]
fn selection_matches_continue_after_oversized_wrapped_graphemes() {
    let query = format!("Q{}Z", "\u{301}".repeat(2047));
    let giant_grapheme = format!("b{}", "\u{301}".repeat(4500));
    let source = format!("{query}\n{query}\n{}\n{query}\n", giant_grapheme.repeat(40));
    let (mut editor, mut terminal) = wrap_fixture("match-wide-graphemes", &source, 80, 6);
    editor.show_line_numbers = false;
    let before = draw(&mut editor, &mut terminal);
    assert!(buffer_line(&terminal, 2).contains('?'));
    editor
        .execute_editor_command(parse_command_line("select 1:1..1:2", false).unwrap())
        .unwrap();
    let after = draw(&mut editor, &mut terminal);
    for y in [1, 3] {
        assert_eq!(after[(1, y)].symbol(), "Z");
        assert_highlighted(&before[(1, y)], &after[(1, y)]);
    }
}

#[test]
fn selection_matches_keep_drawing_reads_independent_of_file_size() {
    for size in [8 * 1024 * 1024u64, 8 * 1024 * 1024 * 1024u64] {
        let path = std::env::temp_dir().join(format!(
            "nana-match-reads-{}-{size}.txt",
            std::process::id()
        ));
        let mut file = File::create(&path).unwrap();
        file.set_len(size).unwrap();
        file.write_all(b"word\nword\nthird\nfourth\n").unwrap();
        drop(file);
        let mut editor = Editor::open(path.clone()).unwrap();
        fs::remove_file(path).unwrap();
        editor.show_line_numbers = false;
        let mut terminal = Terminal::new(TestBackend::new(20, 4)).unwrap();
        let before = draw(&mut editor, &mut terminal);
        select(&mut editor, 0..4);
        editor.document.bytes_read.set(0);
        let after = draw(&mut editor, &mut terminal);
        assert_highlighted(&before[(0, 1)], &after[(0, 1)]);
        let bytes = editor.document.bytes_read.get();
        assert!(
            bytes <= VIEW_BYTES as u64,
            "file size {size}, bytes read {bytes}"
        );
    }
}
