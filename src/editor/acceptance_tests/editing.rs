use super::*;

#[test]
fn settings_apply_language_mode_override_over_common_and_keep_explicit_false() {
    let path = std::env::temp_dir().join(format!("nana-settings-{}.rs", std::process::id()));
    fs::write(&path, "fn main() {}").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    let settings = Settings::parse(
        "[settings.common]\nline-numbers = false\nwrap = true\nindent-style = 'space'\nindent-width = 3\nsearch-mode = 'regex'\nlast-key = true\nsurround-selection = false\n[[settings.common.surround-pairs]]\ntriggers = 'x'\nstart = '<<'\nend = '>>'\n[settings.rust]\nline-numbers = true\nwrap = false\nindent-style = 'tab'\nindent-width = 2\nsurround-selection = true\n[[settings.rust.surround-pairs]]\ntriggers = 'y'\nstart = 'BEGIN'\nend = 'END'\n",
        "test.toml",
    )
    .unwrap();
    editor.apply_settings(&settings);
    assert!(editor.show_line_numbers);
    assert!(!editor.wrap.enabled);
    assert_eq!((editor.indent_char, editor.indent_width), ("tab", 2));
    assert_eq!(editor.last_search_mode, SearchMode::Regex);
    assert!(editor.show_last_key);
    assert!(editor.surround_selection);
    assert_eq!(editor.surround_pairs[0].triggers, ['y']);
    editor.settings = settings;
    editor
        .execute_editor_command(EditorCommand::SetLanguageMode(LanguageMode::Python))
        .unwrap();
    assert!(!editor.show_line_numbers);
    assert!(editor.wrap.enabled);
    assert_eq!((editor.indent_char, editor.indent_width), ("space", 3));
    assert!(!editor.surround_selection);
    assert_eq!(editor.surround_pairs[0].triggers, ['x']);
    fs::remove_file(path).unwrap();
}

#[test]
fn indentation_is_inferred_and_configured_for_the_session() {
    let path = std::env::temp_dir().join(format!("nana-indent-{}.rs", std::process::id()));
    fs::write(
        &path,
        "fn main() {\n    let x = 1;\n        let y = 2;\n}\n",
    )
    .unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    assert_eq!((editor.indent_char, editor.indent_width), ("space", 4));
    editor
        .execute_editor_command(EditorCommand::SetIndent("tab".into(), 2))
        .unwrap();
    assert_eq!((editor.indent_char, editor.indent_width), ("tab", 2));
    editor.move_right().unwrap();
    editor
        .execute_editor_command(EditorCommand::Indent)
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "\tfn main() {\n    let x = 1;\n        let y = 2;\n}\n"
    );
    editor.execute_editor_command(EditorCommand::Undo).unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "fn main() {\n    let x = 1;\n        let y = 2;\n}\n"
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn unindent_removes_one_configured_level_and_undo_restores_it() {
    let path = std::env::temp_dir().join(format!("nana-unindent-{}.go", std::process::id()));
    fs::write(&path, "    first\n\tsecond\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor
        .execute_editor_command(EditorCommand::SetIndent("space".into(), 4))
        .unwrap();
    editor
        .execute_editor_command(EditorCommand::Unindent)
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "first\n\tsecond\n"
    );
    editor.execute_editor_command(EditorCommand::Undo).unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "    first\n\tsecond\n"
    );
    editor
        .execute_editor_command(EditorCommand::SetIndent("tab".into(), 4))
        .unwrap();
    editor.cursor = editor.document.next_line(0).unwrap().unwrap();
    editor.line_start = editor.cursor;
    editor.row = 1;
    editor.col = 0;
    editor
        .execute_editor_command(EditorCommand::Unindent)
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "    first\nsecond\n"
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn indentation_defaults_follow_language_mode_and_inferred_content() {
    let test_dir = std::env::temp_dir().join(format!("nana-indent-{}", std::process::id()));
    fs::create_dir_all(&test_dir).unwrap();
    for (name, source, expected) in [
        ("plain.txt", "plain\n", ("space", 4)),
        ("plain.py", "plain\n", ("space", 4)),
        ("plain.go", "plain\n", ("space", 4)),
        ("plain.js", "const x = 1;\n", ("space", 2)),
        ("plain.ts", "const x = 1;\n", ("space", 2)),
        ("plain.tsx", "const x = 1;\n", ("space", 2)),
        ("plain.json", "{\"x\": 1}\n", ("space", 2)),
        ("plain.yaml", "x: 1\n", ("space", 2)),
        ("plain.html", "<p>x</p>\n", ("space", 2)),
        ("plain.css", "p { color: red; }\n", ("space", 2)),
        ("plain.scss", "p { color: red; }\n", ("space", 2)),
        (
            "inferred.js",
            "function f() {\n    work();\n}\n",
            ("space", 4),
        ),
        ("plain.mk", "all:\n", ("tab", 4)),
        ("Makefile", "all:\n", ("tab", 4)),
        ("spaces.mk", "all:\n    echo done\n", ("space", 4)),
        ("tabs.go", "func f() {\n\twork()\n}\n", ("tab", 4)),
        ("spaces.go", "func f() {\n    work()\n}\n", ("space", 4)),
    ] {
        let path = test_dir.join(name);
        fs::write(&path, source).unwrap();
        let editor = Editor::open(path.clone()).unwrap();
        assert_eq!(
            (editor.indent_char, editor.indent_width),
            expected,
            "{name}"
        );
        fs::remove_file(path).unwrap();
    }
    fs::remove_dir(test_dir).unwrap();
}

#[test]
fn unwrapped_tabs_follow_the_configured_width() {
    let path = std::env::temp_dir().join(format!("nana-tab-render-{}.go", std::process::id()));
    fs::write(&path, "\tfoo\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(20, 4)).unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(buffer_line(&terminal, 0).find("foo"), Some(4));
    editor
        .execute_editor_command(EditorCommand::SetIndent("tab".into(), 2))
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(buffer_line(&terminal, 0).find("foo"), Some(2));
    fs::remove_file(path).unwrap();
}

#[test]
fn indent_on_first_line_is_visible_in_the_next_frame() {
    let path = std::env::temp_dir().join(format!("nana-first-indent-{}.txt", std::process::id()));
    fs::write(&path, "alpha\nbeta\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.show_line_numbers = true;
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(20, 4)).unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();

    editor
        .execute_editor_command(EditorCommand::Indent)
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();

    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "    alpha\nbeta\n"
    );
    assert_eq!(buffer_line(&terminal, 0).trim_end(), "1      alpha");
    assert_eq!(editor.col, 4);
    fs::remove_file(path).unwrap();
}

#[test]
fn wrap_boundaries_unicode_tabs_and_empty_rows() {
    let (mut editor, mut terminal) = wrap_fixture("boundaries", "abc\nabcde\nabcdef\n\n", 5, 8);
    assert_eq!(buffer_line(&terminal, 0), "abc  ");
    assert_eq!(buffer_line(&terminal, 1), "abcde");
    assert_eq!(buffer_line(&terminal, 2), "     ");
    assert_eq!(buffer_line(&terminal, 3), "abcde");
    assert_eq!(buffer_line(&terminal, 4), "f    ");
    editor
        .execute_editor_command(EditorCommand::LineEnd)
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    let (mut editor, _) = wrap_fixture("wide", "abc界x", 4, 5);
    for _ in 0..3 {
        editor.move_right().unwrap();
    }
    editor.move_vertical(false).unwrap();
    assert_eq!(editor.cursor, 0); // boundary after c canonically belongs to next visual row
    editor
        .execute_editor_command(EditorCommand::LineEnd)
        .unwrap();
    editor.move_vertical(false).unwrap();
    assert_eq!(editor.cursor, 2); // preserve cell column 3, clamp to last owning boundary
    editor.move_vertical(true).unwrap();
    assert_eq!(editor.cursor, "abc界x".len());
    let (_, terminal) = wrap_fixture("unicode", "日e\u{301}👩‍💻x", 4, 5);
    assert!(buffer_line(&terminal, 0).contains("e\u{301}"));
    assert!(buffer_line(&terminal, 1).contains("👩‍💻"));
    let (_, terminal) = wrap_fixture("tabs", "a\tb", 8, 5);
    assert_eq!(buffer_line(&terminal, 0), "a   b   ");
    assert_eq!(buffer_line(&terminal, 1), "        ");
    let (mut editor, _) = wrap_fixture("tiny", "界\tx", 1, 5);
    editor.move_vertical(true).unwrap();
    assert_eq!(editor.cursor, "界".len());
    editor.move_vertical(true).unwrap();
    assert_eq!(editor.cursor, "界\t".len());
}
#[test]
fn wrap_upward_scroll_moves_only_one_visual_row_at_the_top() {
    let (mut editor, mut terminal) = wrap_fixture("scroll-up-anchor", &"a".repeat(200), 10, 6);
    for _ in 0..8 {
        editor.move_vertical(true).unwrap();
    }
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    for _ in 0..4 {
        editor.move_vertical(false).unwrap();
    }
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(terminal.get_cursor_position().unwrap().y, 0);
    let old_top = editor.wrap.top.unwrap().offset;

    editor.move_vertical(false).unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();

    assert_eq!(editor.wrap.top.unwrap().offset, old_top - 10);
    assert_eq!(terminal.get_cursor_position().unwrap().y, 0);
}
#[test]
fn wrap_resize_numbers_edit_and_eof_reflow() {
    let (mut editor, mut terminal) = wrap_fixture("resize", "abcdefghijklmnopqrst\r\n", 10, 5);
    editor
        .execute_editor_command(EditorCommand::LineEnd)
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(terminal.get_cursor_position().unwrap(), Position::new(0, 2));
    editor.selection = Some(TextPosition {
        offset: 0,
        row: 0,
        col: 0,
    });
    let end = editor.cursor;
    terminal.backend_mut().resize(8, 6);
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(editor.cursor, end);
    assert_eq!(editor.selection_range().unwrap().0.offset, 0);
    editor
        .execute_editor_command(EditorCommand::SetLineNumber(true))
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert!(buffer_line(&terminal, 0).starts_with("1  "));
    assert!(buffer_line(&terminal, 1).starts_with("   "));
    editor
        .execute_editor_command(EditorCommand::MoveDown)
        .unwrap();
    assert_eq!(editor.cursor, end); // never enter trailing CRLF
    editor.insert("日").unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "日\r\n"
    );
    assert_eq!(editor.cursor, 3);
}
#[test]
fn wrap_pathological_graphemes_keep_a_bounded_visible_row() {
    let grapheme = format!("a{}", "\u{301}".repeat(30_000));
    let source = grapheme.repeat(10);
    let (mut editor, mut terminal) = wrap_fixture("combining", &source, 10, 4);
    let start = editor
        .wrap
        .locate(&editor.document, editor.position(), editor.line_start)
        .unwrap();
    let line = editor.wrap.line(&editor.document, start).unwrap();
    assert_eq!(line.cells.len(), 10);
    assert!(line.cells.iter().map(|cell| cell.text.len()).sum::<usize>() <= LINE_BYTES);
    assert_eq!(line.width, 10);
    assert_eq!(terminal.get_cursor_position().unwrap(), Position::new(0, 0));
    assert!(!buffer_line(&terminal, 0).trim().is_empty());
    editor
        .execute_editor_command(EditorCommand::MoveDown)
        .unwrap();
    assert_eq!(editor.cursor, source.len());
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(terminal.get_cursor_position().unwrap(), Position::new(0, 1));
    editor
        .execute_editor_command(EditorCommand::MoveUp)
        .unwrap();
    assert_eq!(editor.cursor, 0);
    assert_eq!(editor.document.text(0..source.len()).unwrap(), source);
    assert!(!editor.dirty);
}
#[test]
fn wrap_number_digit_boundaries_and_bounded_checkpoints() {
    let source = "abcdefghijklmnop\n".repeat(120);
    let (mut editor, mut terminal) = wrap_fixture("digits", &source, 12, 5);
    editor
        .execute_editor_command(EditorCommand::SetLineNumber(true))
        .unwrap();
    for target in [9, 10, 99, 100] {
        while editor.row + 1 < target {
            editor
                .execute_editor_command(EditorCommand::MoveDown)
                .unwrap();
            terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
        }
        terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
        assert_eq!(editor.row + 1, target);
        assert!(editor.wrap.columns >= 1);
        let before = editor.cursor;
        editor
            .execute_editor_command(EditorCommand::SetLineNumber(false))
            .unwrap();
        terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
        editor
            .execute_editor_command(EditorCommand::SetLineNumber(true))
            .unwrap();
        terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
        assert_eq!(editor.cursor, before);
        let position = terminal.get_cursor_position().unwrap();
        assert!(position.x < 12 && position.y < 4);
    }
    // Sequential traversal also exercises eviction and regeneration of visual starts.
    let (mut editor, _) = wrap_fixture("eviction", &"x".repeat(6000), 8, 4);
    for _ in 0..700 {
        editor
            .execute_editor_command(EditorCommand::MoveDown)
            .unwrap();
    }
    assert!(editor.wrap.checkpoint_count() <= 512);
    let (lines, bytes, strings) = editor.wrap.cache_usage();
    assert!(lines <= 128 && bytes <= 2 * 1024 * 1024 && strings <= VIEW_BYTES);
    for _ in 0..700 {
        editor
            .execute_editor_command(EditorCommand::MoveUp)
            .unwrap();
    }
    assert_eq!(editor.cursor, 0);
}
#[test]
fn first_frame_and_edit_read_a_fixed_budget_even_for_eight_gibibytes() {
    use ratatui::{Terminal, backend::TestBackend};
    use std::io::Write;
    for extension in ["txt", "rs"] {
        let path =
            std::env::temp_dir().join(format!("nana-large-{}.{extension}", std::process::id()));
        let mut file = fs::File::create(&path).unwrap();
        file.write_all(b"READY ").unwrap();
        file.write_all(&vec![b'x'; LINE_BYTES * 2]).unwrap();
        file.set_len(8 * 1024 * 1024 * 1024).unwrap();
        let mut editor = Editor::open(path.clone()).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
        assert!(editor.document.bytes_read.get() <= (VIEW_BYTES * 2) as u64);
        assert!(editor.syntax_cache.len() <= SYNTAX_ROWS);
        editor.document.bytes_read.set(0);
        editor.insert("!").unwrap();
        terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
        assert!(editor.document.bytes_read.get() <= (VIEW_BYTES * 2) as u64);
        assert_eq!(editor.document.text(0..7).unwrap(), "!READY ");
        assert_eq!(fs::metadata(&path).unwrap().len(), 8 * 1024 * 1024 * 1024);
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn wrapped_eight_gibibyte_first_frame_edit_and_scroll_have_bounded_reads() {
    use ratatui::{Terminal, backend::TestBackend};
    for extension in ["txt", "rs"] {
        let path = std::env::temp_dir().join(format!(
            "nana-wrap-large-{}.{extension}",
            std::process::id()
        ));
        let mut file = fs::File::create(&path).unwrap();
        file.write_all(b"READY ").unwrap();
        file.write_all(&vec![b'x'; LINE_BYTES * 2]).unwrap();
        file.set_len(8 * 1024 * 1024 * 1024).unwrap();
        let mut editor = Editor::open(path.clone()).unwrap();
        editor
            .execute_editor_command(EditorCommand::SetWrap(true))
            .unwrap();
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
        assert!(editor.document.bytes_read.get() <= (VIEW_BYTES * 2) as u64);
        editor.document.bytes_read.set(0);
        editor.insert("!").unwrap();
        terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
        assert!(editor.document.bytes_read.get() <= (VIEW_BYTES * 2) as u64);
        for _ in 0..40 {
            editor
                .execute_editor_command(EditorCommand::MoveDown)
                .unwrap();
            terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
        }
        assert_eq!((editor.row, editor.col), (0, 4001));
        assert!(editor.wrap.top.unwrap().offset > 0);
        for _ in 0..40 {
            editor
                .execute_editor_command(EditorCommand::MoveUp)
                .unwrap();
        }
        assert_eq!(editor.cursor, 1);
        assert_eq!(editor.document.text(0..7).unwrap(), "!READY ");
        fs::remove_file(path).unwrap();
    }
}
#[test]
fn editing_and_disk_clipboard_work_beyond_the_initial_read_window() {
    use ratatui::{Terminal, backend::TestBackend};
    let path = std::env::temp_dir().join(format!("nana-distant-edit-{}.txt", std::process::id()));
    let mut rows: Vec<String> = (0..2000)
        .map(|row| format!("row{row:04} 日本語 {}", "text ".repeat(40)))
        .collect();
    fs::write(&path, format!("{}\n", rows.join("\n"))).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    for _ in 0..1500 {
        editor
            .handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE))
            .unwrap();
    }
    editor.insert("!").unwrap();
    editor
        .execute_editor_command(EditorCommand::LineHome)
        .unwrap();
    for _ in 0..2 {
        editor
            .handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT))
            .unwrap();
    }
    editor.execute_editor_command(EditorCommand::Cut).unwrap();
    editor.move_vertical(false).unwrap();
    editor.execute_editor_command(EditorCommand::Paste).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    editor.execute_editor_command(EditorCommand::Save).unwrap();
    rows[1500].insert(0, '!');
    let moved: Vec<_> = rows.drain(1500..1502).collect();
    rows.splice(1499..1499, moved);
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        format!("{}\n", rows.join("\n"))
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn comment_toggle_handles_unicode_at_the_first_character() {
    let path = std::env::temp_dir().join(format!("nana-unicode-comment-{}.rs", std::process::id()));
    fs::write(&path, "日本語\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.toggle_comment().unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "// 日本語\n"
    );
    editor.toggle_comment().unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "日本語\n"
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn cut_to_line_end_cuts_each_cursor_row_into_newline_joined_clipboard() {
    let path = std::env::temp_dir().join(format!(
        "nana-multi-cursor-cut-to-eol-{}.txt",
        std::process::id()
    ));
    let original = "first alpha\nsecond beta\nthird gamma\n";
    fs::write(&path, original).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.set_position(editor.position_at(2).unwrap()).unwrap();
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(6).unwrap()));
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(19).unwrap()));

    editor
        .execute_editor_command(EditorCommand::CutToLineEnd)
        .unwrap();
    assert!(editor.command_error.is_none(), "{:?}", editor.command_error);
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "fi\nsecond \nthird gamma\n"
    );
    editor.clipboard.seek(io::SeekFrom::Start(0)).unwrap();
    let mut copied = String::new();
    editor.clipboard.read_to_string(&mut copied).unwrap();
    assert_eq!(copied, "rst alpha\nbeta");
    assert_eq!(editor.additional_cursors.len(), 1);
    assert_eq!(editor.additional_cursors[0].position.row, 1);

    editor.execute_editor_command(EditorCommand::Undo).unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        original
    );
    assert_eq!(editor.cursor, 2);
    assert_eq!(editor.additional_cursors.len(), 2);
    assert_eq!(editor.additional_cursors[0].position.offset, 6);
    assert_eq!(editor.additional_cursors[1].position.offset, 19);
    fs::remove_file(path).unwrap();
}

#[test]
fn unwrapped_edit_scrolls_to_the_nearest_cursor_when_none_are_visible() {
    let source = (0..12)
        .map(|row| format!("row{row:02}\n"))
        .collect::<String>();
    let path = std::env::temp_dir().join(format!(
        "nana-multi-cursor-edit-scroll-{}.txt",
        std::process::id()
    ));
    fs::write(&path, source).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor
        .set_position(editor.position_at(48).unwrap())
        .unwrap();
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(0).unwrap()));
    editor.top_row = 5;
    editor.top_offset = 30;
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(20, 4)).unwrap();

    editor
        .execute_editor_command(EditorCommand::Insert("X".into()))
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();

    assert_eq!(editor.top_row, 6);
    assert!(buffer_line(&terminal, 2).starts_with("Xrow08"));
    fs::remove_file(path).unwrap();
}

#[test]
fn wrapped_edit_scrolls_to_the_nearest_cursor_when_none_are_visible() {
    let source = (0..12)
        .map(|row| format!("row{row:02}\n"))
        .collect::<String>();
    let (mut editor, mut terminal) = wrap_fixture("multi-cursor-edit-scroll", &source, 20, 4);
    editor
        .set_position(editor.position_at(48).unwrap())
        .unwrap();
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(0).unwrap()));
    editor.wrap.set_columns(20);
    editor.wrap.top = Some(
        editor
            .wrap
            .locate(&editor.document, editor.position_at(30).unwrap(), 30)
            .unwrap(),
    );

    editor
        .execute_editor_command(EditorCommand::Insert("X".into()))
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();

    assert_eq!(editor.wrap.top.unwrap().row, 6);
    assert!(buffer_line(&terminal, 2).starts_with("Xrow08"));
}

#[test]
fn failed_candidate_multi_edit_keeps_live_document_unchanged() {
    let path = std::env::temp_dir().join(format!(
        "nana-multi-cursor-atomic-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "stable\n").unwrap();
    let editor = Editor::open(path.clone()).unwrap();
    let mut candidate = editor.document.snapshot();
    candidate.replace(0..0, b"staged ").unwrap();
    assert!(
        candidate
            .replace(usize::MAX..usize::MAX, b"failure")
            .is_err()
    );
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "stable\n"
    );
    fs::remove_file(path).unwrap();
}
