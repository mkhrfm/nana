use super::*;

#[test]
fn wrap_visual_pages_goal_column_and_reverse_selection() {
    let (mut editor, mut terminal) = wrap_fixture(
        "pages",
        "abcdefghijklmnopqrstuvwx\nZ\nabcdefghijklmnopqrstuvwx",
        8,
        4,
    );
    editor.move_right().unwrap();
    editor.move_right().unwrap();
    editor
        .execute_editor_command(EditorCommand::PageDown)
        .unwrap();
    assert_eq!((editor.row, editor.col), (0, 24)); // full-row synthetic EOL clamps to 0 cells
    editor
        .execute_editor_command(EditorCommand::MoveDown)
        .unwrap();
    assert_eq!((editor.row, editor.col), (1, 1));
    editor
        .execute_editor_command(EditorCommand::MoveDown)
        .unwrap();
    assert_eq!((editor.row, editor.col), (2, 2)); // original goal survives the short row
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    editor
        .execute_editor_command(EditorCommand::PageUp)
        .unwrap();
    assert_eq!((editor.row, editor.col), (0, 18));
    editor.selection = Some(editor.position());
    editor
        .execute_editor_command(EditorCommand::MoveUp)
        .unwrap();
    assert_eq!((editor.row, editor.col), (0, 10));
    editor.execute_editor_command(EditorCommand::Cut).unwrap();
    assert_eq!(
        editor.document.text(0..24).unwrap(),
        "abcdefghij stuvwx\nZ\nabcde".replace(" ", "")
    );
}
#[test]
fn wrap_cursor_motion_reuses_layout_instead_of_rereading_unicode() {
    let source = format!("{}\n", "日本語e\u{301}👩‍💻abcdefghijklmnop".repeat(60)).repeat(60);
    let (mut editor, mut terminal) = wrap_fixture("motion-work", &source, 120, 40);
    editor.document.bytes_read.set(0);
    let started = Instant::now();
    for _ in 0..100 {
        editor
            .execute_editor_command(EditorCommand::MoveRight)
            .unwrap();
        terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    }
    let read = editor.document.bytes_read.get();
    println!(
        "wrapped Unicode 100 moves: {:?}, document bytes read={read}",
        started.elapsed()
    );
    assert!(
        read <= 128 * 1024,
        "cached visible cursor motion reread {read} bytes"
    );
}
#[test]
fn oversized_terminal_paste_preserves_document_selection_and_internal_clipboard() {
    let path = std::env::temp_dir().join(format!("nana-paste-limit-{}.txt", std::process::id()));
    fs::write(&path, "alpha\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT))
        .unwrap();
    editor.execute_editor_command(EditorCommand::Copy).unwrap();
    let selection = editor.selection_range().unwrap();
    editor
        .execute_editor_command(EditorCommand::TerminalPaste(
            "a".repeat(clipboard::MAX_BYTES + 1),
        ))
        .unwrap();
    assert_eq!(
        editor.selection_range().unwrap().0.offset,
        selection.0.offset
    );
    assert_eq!(
        editor.selection_range().unwrap().1.offset,
        selection.1.offset
    );
    assert!(!editor.dirty);
    assert!(editor.command_error.is_some());
    editor
        .execute_editor_command(EditorCommand::LineEnd)
        .unwrap();
    editor.selection = None;
    editor.execute_editor_command(EditorCommand::Paste).unwrap();
    editor.execute_editor_command(EditorCommand::Save).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "alphaa\n");
    fs::remove_file(path).unwrap();
}

#[test]
fn control_cursor_motion_clears_selection_before_moving() {
    let path =
        std::env::temp_dir().join(format!("nana-control-selection-{}.txt", std::process::id()));
    fs::write(&path, "abcd\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT))
        .unwrap();
    assert!(editor.selection_range().is_some());

    editor
        .handle_key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::CONTROL))
        .unwrap();

    assert!(editor.selection_range().is_none());
    assert_eq!(editor.position().offset, 2);
    fs::remove_file(path).unwrap();
}

#[test]
fn shift_vertical_selects_and_reverses_for_single_and_multiple_cursors() {
    let path = std::env::temp_dir().join(format!(
        "nana-shift-vertical-selection-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "abcd\nXY\n1234\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.set_position(editor.position_at(1).unwrap()).unwrap();

    editor
        .handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT))
        .unwrap();
    assert_eq!(editor.selection.unwrap().offset, 1);
    assert_eq!(editor.cursor, 6);
    assert_eq!(editor.selection_range().unwrap().0.offset, 1);
    assert_eq!(editor.selection_range().unwrap().1.offset, 6);
    editor
        .handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT))
        .unwrap();
    assert_eq!(editor.cursor, 1);
    assert!(editor.selection_range().is_none());

    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(3).unwrap()));
    editor
        .handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT))
        .unwrap();
    assert_eq!(editor.cursor, 6);
    assert_eq!(editor.selection.unwrap().offset, 1);
    assert_eq!(editor.additional_cursors[0].position.offset, 7);
    assert_eq!(editor.additional_cursors[0].anchor.unwrap().offset, 3);

    editor
        .handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT))
        .unwrap();
    assert_eq!(editor.cursor, 9);
    assert_eq!(editor.additional_cursors[0].position.offset, 11);
    editor
        .handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT))
        .unwrap();
    assert_eq!(editor.cursor, 6);
    assert_eq!(editor.additional_cursors[0].position.offset, 7);
    editor
        .handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT))
        .unwrap();
    assert_eq!(editor.cursor, 1);
    assert_eq!(editor.additional_cursors[0].position.offset, 3);
    assert!(editor.selection_range().is_none());
    assert!(editor.additional_cursors[0].anchor.is_some());
    fs::remove_file(path).unwrap();
}

#[test]
fn wrapped_shift_vertical_selects_independently_for_multiple_cursors() {
    let (mut editor, _) = wrap_fixture(
        "shift-vertical-multi-selection",
        "abcdefgh\nXYZ\n12345678\n",
        6,
        8,
    );
    editor.set_position(editor.position_at(1).unwrap()).unwrap();
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(4).unwrap()));

    editor
        .handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT))
        .unwrap();
    assert_eq!(editor.selection.unwrap().offset, 1);
    assert_eq!(editor.additional_cursors[0].anchor.unwrap().offset, 4);
    assert_ne!(editor.cursor, 1);
    assert_ne!(editor.additional_cursors[0].position.offset, 4);
    assert!(editor.selection_range().is_some());

    editor
        .handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT))
        .unwrap();
    assert_eq!(editor.cursor, 1);
    assert_eq!(editor.additional_cursors[0].position.offset, 4);
    assert!(editor.selection_range().is_none());
}

#[test]
fn shift_vertical_selection_is_visible_in_rendered_cells() {
    let (mut editor, mut terminal) = wrap_fixture("shift-selection-render", "abcd\nWXYZ\n", 20, 5);
    editor.settings.common.selection_style = Some(crate::config::SelectionStyle::Theme);
    editor.set_position(editor.position_at(1).unwrap()).unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT))
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    let selection_background = Some(
        editor
            .syntax_theme
            .as_ref()
            .and_then(|theme| theme_setting_color(theme.settings.selection))
            .unwrap_or(Color::Cyan),
    );
    assert_eq!(
        terminal.backend().buffer()[(1, 0)].style().bg,
        selection_background,
        "Shift+Down selection must be visible on the original line"
    );

    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(3).unwrap()));
    editor
        .handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT))
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(
        terminal.backend().buffer()[(3, 0)].style().bg,
        selection_background,
        "additional-cursor selection must be visible"
    );
}

#[test]
fn unwrapped_vertical_motion_preserves_display_cells_and_grapheme_boundaries() {
    for (name, source, start, expected) in [
        (
            "japanese",
            "日本ab\nabcdef\nx\n日本ab",
            6,
            vec![(1, 4), (2, 1), (3, 2)],
        ),
        (
            "inside-wide",
            "abcde\n日本語\nabcde",
            3,
            vec![(1, 1), (2, 3)],
        ),
        ("tab", "abcdX\n\tX\nabcdX", 4, vec![(1, 1), (2, 4)]),
        ("inside-tab", "abcX\n\tX\nabcX", 3, vec![(1, 0), (2, 3)]),
        (
            "graphemes",
            "e\u{301}👩‍💻X\nabcX\ne\u{301}👩‍💻X",
            "e\u{301}👩‍💻".len(),
            vec![(1, 3), (2, 2)],
        ),
        (
            "crlf",
            "日本ab\r\nabcdef\r\n日本ab",
            6,
            vec![(1, 4), (2, 2)],
        ),
    ] {
        let (mut editor, _) = wrap_fixture(name, source, 40, 8);
        editor.wrap.enabled = false;
        editor.indent_width = 4;
        editor
            .set_position(editor.position_at(start).unwrap())
            .unwrap();
        for &(row, col) in &expected {
            editor
                .execute_editor_command(EditorCommand::MoveDown)
                .unwrap();
            assert_eq!((editor.row, editor.col), (row, col), "{name}");
        }
        for _ in 0..expected.len() {
            editor
                .execute_editor_command(EditorCommand::MoveUp)
                .unwrap();
        }
        assert_eq!(editor.cursor, start, "{name}: reverse restores goal");
    }
}

#[test]
fn unwrapped_multiple_cursors_keep_independent_display_goals_with_shift_selection() {
    let (mut editor, _) = wrap_fixture("display-goal-multi", "日本ab\nabcdef\n日本ab", 40, 8);
    editor.wrap.enabled = false;
    editor.set_position(editor.position_at(6).unwrap()).unwrap();
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(3).unwrap()));
    editor
        .handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT))
        .unwrap();
    assert_eq!((editor.row, editor.col), (1, 4));
    assert_eq!(editor.additional_cursors[0].position.col, 2);
    assert_eq!(editor.selection.unwrap().offset, 6);
    assert_eq!(editor.additional_cursors[0].anchor.unwrap().offset, 3);
    editor
        .handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT))
        .unwrap();
    assert_eq!(editor.cursor, 6);
    assert_eq!(editor.additional_cursors[0].position.offset, 3);
}

#[test]
fn unwrapped_horizontal_motion_resets_display_goal() {
    let (mut editor, _) = wrap_fixture("display-goal-reset", "日本ab\nabcdef\nabcdef", 40, 8);
    editor.wrap.enabled = false;
    editor.set_position(editor.position_at(6).unwrap()).unwrap();
    editor
        .execute_editor_command(EditorCommand::MoveDown)
        .unwrap();
    editor
        .execute_editor_command(EditorCommand::MoveLeft)
        .unwrap();
    editor
        .execute_editor_command(EditorCommand::MoveDown)
        .unwrap();
    assert_eq!((editor.row, editor.col), (2, 3));
}

#[test]
fn unwrapped_vertical_cursor_is_drawn_at_the_same_screen_x() {
    let (mut editor, mut terminal) = wrap_fixture(
        "display-goal-screen",
        "日本ab\nabcdefgh\n\tX\n日本ab",
        40,
        8,
    );
    editor.wrap.enabled = false;
    editor.indent_width = 4;
    editor.set_position(editor.position_at(6).unwrap()).unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    let origin = terminal.get_cursor_position().unwrap();
    for row in 1..=3 {
        editor
            .execute_editor_command(EditorCommand::MoveDown)
            .unwrap();
        terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
        let cursor = terminal.get_cursor_position().unwrap();
        assert_eq!(cursor.x, origin.x);
        assert_eq!(cursor.y, origin.y + row);
    }
    editor.page_rows = 3;
    editor
        .execute_editor_command(EditorCommand::PageUp)
        .unwrap();
    assert_eq!(editor.cursor, 6);
    editor
        .execute_editor_command(EditorCommand::PageDown)
        .unwrap();
    assert_eq!((editor.row, editor.col), (3, 2));
}

#[test]
fn selected_motion_uses_directional_edge_for_both_selection_directions() {
    let (mut editor, _) = wrap_fixture("selection-motion-edge", "abcd\nefgh\nijkl\nmnop", 40, 8);
    editor.wrap.enabled = false;
    for reverse in [false, true] {
        for (code, modifiers, expected) in [
            (KeyCode::Char('f'), KeyModifiers::CONTROL, 8),
            (KeyCode::Char('b'), KeyModifiers::CONTROL, 0),
            (KeyCode::Char('n'), KeyModifiers::CONTROL, 12),
            (KeyCode::Char('p'), KeyModifiers::CONTROL, 1),
            (KeyCode::Right, KeyModifiers::NONE, 8),
            (KeyCode::Left, KeyModifiers::NONE, 0),
            (KeyCode::Down, KeyModifiers::NONE, 12),
            (KeyCode::Up, KeyModifiers::NONE, 1),
            (KeyCode::Home, KeyModifiers::NONE, 0),
            (KeyCode::End, KeyModifiers::NONE, 9),
        ] {
            let (anchor, active) = if reverse { (7, 1) } else { (1, 7) };
            editor
                .set_position(editor.position_at(active).unwrap())
                .unwrap();
            editor.selection = Some(editor.position_at(anchor).unwrap());
            // A stale vertical goal must not override the selected endpoint column.
            editor.wrap.goal = Some(30);
            editor.handle_key(KeyEvent::new(code, modifiers)).unwrap();
            assert_eq!(editor.cursor, expected, "{code:?}, reverse={reverse}");
            assert!(editor.selection.is_none());
        }
    }
}

#[test]
fn selected_motion_resolves_each_additional_cursor_and_document_edges() {
    let (mut editor, _) = wrap_fixture("selection-motion-multi", "abcd\nefgh\nijkl", 40, 8);
    for (code, expected, extra) in [('f', 4, 14), ('b', 0, 9)] {
        editor.set_position(editor.position_at(1).unwrap()).unwrap();
        editor.selection = Some(editor.position_at(3).unwrap());
        let mut cursor = AdditionalCursor::at(editor.position_at(14).unwrap());
        cursor.anchor = Some(editor.position_at(10).unwrap());
        editor.additional_cursors = vec![cursor];
        editor
            .handle_key(KeyEvent::new(KeyCode::Char(code), KeyModifiers::CONTROL))
            .unwrap();
        assert_eq!(editor.cursor, expected);
        assert_eq!(editor.additional_cursors[0].position.offset, extra);
        assert!(editor.additional_cursors[0].anchor.is_none());
    }
}

#[test]
fn selected_motion_clamps_final_newline_and_macro_replay_uses_same_edge() {
    let (mut editor, _) = wrap_fixture("selection-motion-final", "abcd\n", 40, 8);
    editor
        .execute_editor_command(parse_command_line("select 1", false).unwrap())
        .unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE))
        .unwrap();
    assert_eq!(editor.cursor, 4);
    assert_eq!((editor.row, editor.col), (0, 4));

    editor.set_position(editor.position_at(1).unwrap()).unwrap();
    editor
        .execute_editor_command(EditorCommand::MacroRecord)
        .unwrap();
    for _ in 0..2 {
        editor
            .handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT))
            .unwrap();
    }
    editor
        .handle_key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE))
        .unwrap();
    assert_eq!(editor.cursor, 0);
    editor
        .execute_editor_command(EditorCommand::MacroStop)
        .unwrap();
    editor.set_position(editor.position_at(1).unwrap()).unwrap();
    editor
        .execute_editor_command(EditorCommand::MacroPlay(1))
        .unwrap();
    assert_eq!(editor.cursor, 0);
    assert!(editor.selection.is_none());
}

#[test]
fn receive_rejection_preserves_edit_history_selection_clipboard_and_prompt_inputs() {
    let path = std::env::temp_dir().join(format!(
        "nana-paste-reject-event-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "alpha\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor
        .execute_editor_command(EditorCommand::Insert("!".into()))
        .unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT))
        .unwrap();
    editor.execute_editor_command(EditorCommand::Copy).unwrap();
    let before = (
        editor.document.revision(),
        editor.cursor,
        editor.selection.map(|p| (p.offset, p.row, p.col)),
        editor.dirty,
        editor.history_version,
        editor.saved_version,
        editor.undo.len(),
        editor.redo.len(),
    );
    editor.reject_terminal_paste();
    assert_eq!(
        before,
        (
            editor.document.revision(),
            editor.cursor,
            editor.selection.map(|p| (p.offset, p.row, p.col)),
            editor.dirty,
            editor.history_version,
            editor.saved_version,
            editor.undo.len(),
            editor.redo.len(),
        )
    );
    assert!(editor.command_error.as_ref().unwrap().0.contains("8 MiB"));
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "!alpha\n"
    );
    editor
        .execute_editor_command(EditorCommand::LineEnd)
        .unwrap();
    editor.selection = None;
    editor.execute_editor_command(EditorCommand::Paste).unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "!alphaa\n"
    );
    editor.execute_editor_command(EditorCommand::Undo).unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "!alpha\n"
    );

    editor.command_mode = true;
    editor.command.set_text("insert-text safe".to_owned());
    editor.command.set_cursor(4, true);
    let input = (
        editor.command.as_str().to_owned(),
        editor.command.cursor(),
        editor.command.selection(),
    );
    editor.reject_terminal_paste();
    assert_eq!(
        input,
        (
            editor.command.as_str().to_owned(),
            editor.command.cursor(),
            editor.command.selection()
        )
    );
    editor.save_as_prompt = true;
    editor.save_as_input.set_text("safe-name".to_owned());
    editor.save_as_input.set_cursor(3, true);
    let input = (
        editor.save_as_input.as_str().to_owned(),
        editor.save_as_input.cursor(),
        editor.save_as_input.selection(),
    );
    editor.reject_terminal_paste();
    assert_eq!(
        input,
        (
            editor.save_as_input.as_str().to_owned(),
            editor.save_as_input.cursor(),
            editor.save_as_input.selection()
        )
    );
    editor.save_as_prompt = false;
    editor.command_mode = false;
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL))
        .unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE))
        .unwrap();
    let search = editor.incremental_search.as_ref().unwrap();
    let input = (
        search.input.as_str().to_owned(),
        search.input.cursor(),
        search.input.selection(),
    );
    editor.reject_terminal_paste();
    let search = editor.incremental_search.as_ref().unwrap();
    assert_eq!(
        input,
        (
            search.input.as_str().to_owned(),
            search.input.cursor(),
            search.input.selection()
        )
    );
    fs::remove_file(path).unwrap();
}
