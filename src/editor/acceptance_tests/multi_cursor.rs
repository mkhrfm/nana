use super::*;

#[test]
fn multi_cursor_edits_apply_together_and_undo_redo_restore_positions() {
    let path =
        std::env::temp_dir().join(format!("nana-multi-cursor-edit-{}.txt", std::process::id()));
    fs::write(&path, "alpha beta\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.set_position(editor.position_at(0).unwrap()).unwrap();
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(6).unwrap()));

    editor
        .execute_editor_command(EditorCommand::Insert("X".into()))
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "Xalpha Xbeta\n"
    );
    assert_eq!(editor.cursor, 1);
    assert_eq!(editor.additional_cursors[0].position.offset, 8);

    editor.execute_editor_command(EditorCommand::Undo).unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "alpha beta\n"
    );
    assert_eq!(editor.cursor, 0);
    assert_eq!(editor.additional_cursors[0].position.offset, 6);
    editor.execute_editor_command(EditorCommand::Redo).unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "Xalpha Xbeta\n"
    );
    assert_eq!(editor.additional_cursors[0].position.offset, 8);

    editor
        .execute_editor_command(EditorCommand::Backspace)
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "alpha beta\n"
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn multi_cursor_horizontal_motion_deduplicates_at_document_start() {
    let path = std::env::temp_dir().join(format!(
        "nana-multi-cursor-motion-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "ab\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.set_position(editor.position_at(1).unwrap()).unwrap();
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(0).unwrap()));
    editor
        .execute_editor_command(EditorCommand::MoveLeft)
        .unwrap();
    assert_eq!(editor.cursor, 0);
    assert!(editor.additional_cursors.is_empty());
    fs::remove_file(path).unwrap();
}

#[test]
fn multi_cursor_vertical_motion_keeps_each_column_goal() {
    let path = std::env::temp_dir().join(format!(
        "nana-multi-cursor-vertical-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "abcdef\nxy\nabcdef\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.set_position(editor.position_at(3).unwrap()).unwrap();
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(1).unwrap()));
    editor
        .execute_editor_command(EditorCommand::MoveDown)
        .unwrap();
    assert_eq!(editor.cursor, 9);
    assert_eq!(editor.additional_cursors[0].position.offset, 8);
    editor
        .execute_editor_command(EditorCommand::MoveDown)
        .unwrap();
    assert_eq!(editor.cursor, 13);
    assert_eq!(editor.additional_cursors[0].position.offset, 11);
    editor
        .execute_editor_command(EditorCommand::PageUp)
        .unwrap();
    assert_eq!(editor.cursor, 9);
    assert_eq!(editor.additional_cursors[0].position.offset, 8);
    fs::remove_file(path).unwrap();
}

#[test]
fn multi_cursor_page_motion_completes_when_primary_is_at_document_boundary() {
    let path = std::env::temp_dir().join(format!(
        "nana-multi-cursor-page-boundaries-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "x\n".repeat(10)).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.page_rows = 4;
    editor.set_position(editor.position_at(0).unwrap()).unwrap();
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(16).unwrap()));

    editor
        .execute_editor_command(EditorCommand::PageUp)
        .unwrap();
    assert_eq!(editor.cursor, 0);
    assert_eq!(editor.additional_cursors[0].position.offset, 8);

    editor
        .set_position(editor.position_at(18).unwrap())
        .unwrap();
    editor.additional_cursors = vec![AdditionalCursor::at(editor.position_at(2).unwrap())];
    editor
        .execute_editor_command(EditorCommand::PageDown)
        .unwrap();
    assert_eq!(editor.cursor, 18);
    assert_eq!(editor.additional_cursors[0].position.offset, 10);
    fs::remove_file(path).unwrap();
}

#[test]
fn multi_cursor_wrapped_vertical_motion_keeps_display_cell_goals() {
    let (mut editor, _) = wrap_fixture("multi-cursor-vertical-wrap", "abcdef\n", 12, 5);
    editor.wrap.set_columns(3);
    editor.set_position(editor.position_at(0).unwrap()).unwrap();
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(1).unwrap()));
    editor
        .execute_editor_command(EditorCommand::SetWrap(true))
        .unwrap();
    editor
        .execute_editor_command(EditorCommand::MoveDown)
        .unwrap();
    assert_eq!(editor.cursor, 3);
    assert_eq!(editor.additional_cursors[0].position.offset, 4);
    editor
        .execute_editor_command(EditorCommand::MoveUp)
        .unwrap();
    assert_eq!(editor.cursor, 0);
    assert_eq!(editor.additional_cursors[0].position.offset, 1);
}

#[test]
fn multi_cursor_line_and_file_boundaries_merge_colliding_cursors() {
    let path = std::env::temp_dir().join(format!(
        "nana-multi-cursor-boundaries-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "abc\nxy\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.set_position(editor.position_at(1).unwrap()).unwrap();
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(2).unwrap()));
    editor
        .execute_editor_command(EditorCommand::LineEnd)
        .unwrap();
    assert_eq!(editor.cursor, 3);
    assert!(editor.additional_cursors.is_empty());
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(5).unwrap()));
    editor
        .execute_editor_command(EditorCommand::FileStart)
        .unwrap();
    assert_eq!(editor.cursor, 0);
    assert!(editor.additional_cursors.is_empty());
    fs::remove_file(path).unwrap();
}

#[test]
fn multi_cursor_shift_selection_replaces_each_selected_range() {
    let path = std::env::temp_dir().join(format!(
        "nana-multi-cursor-selection-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "abcdef\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.set_position(editor.position_at(1).unwrap()).unwrap();
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(4).unwrap()));
    editor
        .handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT))
        .unwrap();
    assert_eq!(editor.selection.unwrap().offset, 1);
    assert_eq!(editor.additional_cursors[0].anchor.unwrap().offset, 4);
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('X'), KeyModifiers::NONE))
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "aXcdXf\n"
    );
    assert!(editor.additional_cursors[0].anchor.is_none());
    editor.execute_editor_command(EditorCommand::Undo).unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "abcdef\n"
    );
    assert_eq!(editor.selection.unwrap().offset, 1);
    assert_eq!(editor.additional_cursors[0].anchor.unwrap().offset, 4);
    editor.execute_editor_command(EditorCommand::Redo).unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "aXcdXf\n"
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn multi_cursor_cut_and_paste_apply_to_every_selection_and_caret() {
    let path = std::env::temp_dir().join(format!(
        "nana-multi-cursor-clipboard-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "abcdef\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.set_position(editor.position_at(2).unwrap()).unwrap();
    editor.selection = Some(editor.position_at(1).unwrap());
    editor.additional_cursors.push(AdditionalCursor {
        position: editor.position_at(5).unwrap(),
        anchor: Some(editor.position_at(4).unwrap()),
        goal: None,
    });
    assert_eq!(editor.cursor_selection_ranges(), vec![(1, 2), (4, 5)]);
    editor.execute_editor_command(EditorCommand::Copy).unwrap();
    assert!(editor.command_error.is_none(), "{:?}", editor.command_error);
    assert_eq!(editor.clipboard.metadata().unwrap().len(), 3);
    editor.clipboard.seek(io::SeekFrom::Start(0)).unwrap();
    let mut copied = String::new();
    editor.clipboard.read_to_string(&mut copied).unwrap();
    assert_eq!(copied, "b\ne");
    editor.execute_editor_command(EditorCommand::Cut).unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "acdf\n"
    );
    editor.execute_editor_command(EditorCommand::Paste).unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "ab\necdb\nef\n"
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn multi_cursor_terminal_paste_inserts_multiline_payload_everywhere() {
    let path = std::env::temp_dir().join(format!(
        "nana-multi-cursor-terminal-paste-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "ab\ncd\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.set_position(editor.position_at(0).unwrap()).unwrap();
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(3).unwrap()));
    editor
        .execute_editor_command(EditorCommand::TerminalPaste("X\nY".into()))
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "X\nYab\nX\nYcd\n"
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn multi_cursor_newline_uses_each_lines_indentation() {
    let path = std::env::temp_dir().join(format!(
        "nana-multi-cursor-newline-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "  one\n    two\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.set_position(editor.position_at(5).unwrap()).unwrap();
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(13).unwrap()));
    editor
        .execute_editor_command(EditorCommand::Newline)
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "  one\n  \n    two\n    \n"
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn multi_cursor_indent_and_comment_apply_once_per_target_line() {
    let path =
        std::env::temp_dir().join(format!("nana-multi-cursor-lines-{}.rs", std::process::id()));
    fs::write(&path, "a\nb\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(2).unwrap()));
    editor
        .execute_editor_command(EditorCommand::Indent)
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "    a\n    b\n"
    );
    editor.execute_editor_command(EditorCommand::Undo).unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "a\nb\n"
    );
    editor.execute_editor_command(EditorCommand::Redo).unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "    a\n    b\n"
    );
    editor
        .execute_editor_command(EditorCommand::Unindent)
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "a\nb\n"
    );
    editor
        .execute_editor_command(EditorCommand::ToggleComment)
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "// a\n// b\n"
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn multi_cursor_delete_preserves_unicode_and_crlf_boundaries() {
    let path = std::env::temp_dir().join(format!(
        "nana-multi-cursor-unicode-{}.txt",
        std::process::id()
    ));
    fs::write(&path, b"a\xe7\x95\x8cb\r\nc\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.set_position(editor.position_at(1).unwrap()).unwrap();
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(4).unwrap()));
    editor
        .execute_editor_command(EditorCommand::Insert("x".into()))
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "ax界xb\r\nc\n"
    );
    editor
        .execute_editor_command(EditorCommand::Delete)
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "axx\r\nc\n"
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn additional_cursor_is_drawn_with_reverse_video() {
    let (mut editor, mut terminal) = wrap_fixture("multi-cursor-style", "abc\n", 20, 4);
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(1).unwrap()));
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    let cell = &terminal.backend().buffer()[(1, 0)];
    assert!(cell.modifier.contains(Modifier::REVERSED));
}

#[test]
fn additional_cursors_render_at_wide_text_and_line_end_with_gutter() {
    let path =
        std::env::temp_dir().join(format!("nana-multi-cursor-wide-{}.txt", std::process::id()));
    fs::write(&path, "界x\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.show_line_numbers = true;
    editor.additional_cursors = vec![
        AdditionalCursor::at(editor.position_at(3).unwrap()),
        AdditionalCursor::at(editor.position_at(4).unwrap()),
    ];
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(20, 4)).unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    let buffer = terminal.backend().buffer();
    assert!(buffer[(5, 0)].modifier.contains(Modifier::REVERSED));
    assert!(buffer[(6, 0)].modifier.contains(Modifier::REVERSED));
    fs::remove_file(path).unwrap();
}
