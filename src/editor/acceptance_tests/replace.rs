use super::*;

#[test]
fn regex_replacement_expands_captures_and_is_one_undo_step() {
    let path = std::env::temp_dir().join(format!("nana-replace-regex-{}.txt", std::process::id()));
    fs::write(&path, "cat-123 cat-456\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor
        .execute_editor_command(EditorCommand::Replace(
            ReplaceMode::Regex,
            r"cat-(\d+)".into(),
            "$0:${1}:$$".into(),
        ))
        .unwrap();
    finish_replacement(&mut editor);
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "cat-123:123:$ cat-456:456:$\n"
    );
    assert_eq!(editor.undo.len(), 1);
    editor.execute_editor_command(EditorCommand::Undo).unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "cat-123 cat-456\n"
    );
    editor.execute_editor_command(EditorCommand::Redo).unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "cat-123:123:$ cat-456:456:$\n"
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn literal_replacement_only_changes_matches_inside_selection() {
    let path = std::env::temp_dir().join(format!(
        "nana-replace-selection-literal-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "cat outside cat inside cat").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.cursor = 11;
    editor.selection = Some(TextPosition {
        offset: 11,
        row: 0,
        col: 11,
    });
    editor.cursor = 21;
    editor
        .execute_editor_command(EditorCommand::Replace(
            ReplaceMode::Literal,
            "cat".into(),
            "dog".into(),
        ))
        .unwrap();
    finish_replacement(&mut editor);
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "cat outside dog inside cat"
    );
    assert!(editor.selection_range().is_none());
    assert_eq!(editor.undo.len(), 1);
    fs::remove_file(path).unwrap();
}

#[test]
fn regex_replacement_does_not_match_across_selection_boundary() {
    let path = std::env::temp_dir().join(format!(
        "nana-replace-selection-boundary-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "xcaty").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.selection = Some(TextPosition {
        offset: 1,
        row: 0,
        col: 1,
    });
    editor.cursor = 4;
    editor
        .execute_editor_command(EditorCommand::Replace(
            ReplaceMode::Regex,
            "xcaty".into(),
            "changed".into(),
        ))
        .unwrap();
    finish_replacement(&mut editor);
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "xcaty"
    );
    assert_eq!(
        editor
            .selection_range()
            .map(|(start, end)| (start.offset, end.offset)),
        Some((1, 4))
    );
    assert!(editor.undo.is_empty());
    fs::remove_file(path).unwrap();
}

#[test]
fn regex_start_anchor_is_relative_to_selected_range() {
    let path = std::env::temp_dir().join(format!(
        "nana-replace-selection-anchor-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "xxcat-12yy").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.selection = Some(TextPosition {
        offset: 2,
        row: 0,
        col: 2,
    });
    editor.cursor = 8;
    editor
        .execute_editor_command(EditorCommand::Replace(
            ReplaceMode::Regex,
            r"^cat-(\d+)".into(),
            "$1".into(),
        ))
        .unwrap();
    finish_replacement(&mut editor);
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "xx12yy"
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn zero_width_regex_is_limited_to_selected_range_boundaries() {
    let path = std::env::temp_dir().join(format!(
        "nana-replace-selection-zero-width-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "abc").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.selection = Some(TextPosition {
        offset: 1,
        row: 0,
        col: 1,
    });
    editor.cursor = 2;
    editor
        .execute_editor_command(EditorCommand::Replace(
            ReplaceMode::Regex,
            "(?:)".into(),
            "!".into(),
        ))
        .unwrap();
    finish_replacement(&mut editor);
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "a!b!c"
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn no_matches_preserve_selection_and_document_state() {
    let path = std::env::temp_dir().join(format!(
        "nana-replace-selection-no-match-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "outside selected outside").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.selection = Some(TextPosition {
        offset: 8,
        row: 0,
        col: 8,
    });
    editor.cursor = 16;
    let selection = editor.selection_range();
    let original = editor.document.text(0..editor.document.len()).unwrap();
    editor
        .execute_editor_command(EditorCommand::Replace(
            ReplaceMode::Literal,
            "outside".into(),
            "changed".into(),
        ))
        .unwrap();
    finish_replacement(&mut editor);
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        original
    );
    assert_eq!(
        editor
            .selection_range()
            .map(|(start, end)| (start.offset, end.offset)),
        selection.map(|(start, end)| (start.offset, end.offset))
    );
    assert!(editor.undo.is_empty());
    fs::remove_file(path).unwrap();
}

#[test]
fn zero_width_regex_replacement_finishes_and_includes_eof_match() {
    let path = std::env::temp_dir().join(format!(
        "nana-replace-zero-width-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "ab").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor
        .execute_editor_command(EditorCommand::Replace(
            ReplaceMode::Regex,
            r"\b".into(),
            "!".into(),
        ))
        .unwrap();
    finish_replacement(&mut editor);
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "!ab!"
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn literal_replacement_keeps_dollar_text_and_crosses_chunk_boundary() {
    let path =
        std::env::temp_dir().join(format!("nana-replace-boundary-{}.txt", std::process::id()));
    let mut original = "a".repeat(REPLACE_CHUNK_BYTES - 2);
    original.push_str("needle needle\n");
    fs::write(&path, &original).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor
        .execute_editor_command(EditorCommand::Replace(
            ReplaceMode::Literal,
            "needle".into(),
            "$1$$".into(),
        ))
        .unwrap();
    finish_replacement(&mut editor);
    let replaced = editor.document.text(0..editor.document.len()).unwrap();
    assert!(replaced.ends_with("$1$$ $1$$\n"));
    assert!(replaced.starts_with(&"a".repeat(REPLACE_CHUNK_BYTES - 2)));
    fs::remove_file(path).unwrap();
}

#[test]
fn literal_replacement_reads_multichunk_japanese_text() {
    let path = std::env::temp_dir().join(format!(
        "nana-replace-japanese-boundary-{}.txt",
        std::process::id()
    ));
    // The second window's look-behind starts inside a UTF-8 character.
    let line = "日本語。\n";
    let line_count = REPLACE_CHUNK_BYTES * 3 / line.len();
    fs::write(&path, line.repeat(line_count)).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor
        .execute_editor_command(EditorCommand::Replace(
            ReplaceMode::Literal,
            "日本語".into(),
            "英語".into(),
        ))
        .unwrap();
    finish_replacement(&mut editor);
    assert!(editor.command_error.is_none(), "{:?}", editor.command_error);
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "英語。\n".repeat(line_count)
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn replacement_progress_is_rendered_before_document_publication() {
    let path =
        std::env::temp_dir().join(format!("nana-replace-progress-{}.txt", std::process::id()));
    let original = "a".repeat(REPLACE_CHUNK_BYTES * 3);
    fs::write(&path, &original).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 4)).unwrap();
    editor
        .execute_editor_command(EditorCommand::Replace(
            ReplaceMode::Literal,
            "a".into(),
            "b".into(),
        ))
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert!(buffer_line(&terminal, 3).contains("Replacing"));
    editor.advance_replacement().unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        original
    );
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert!(buffer_line(&terminal, 3).contains("Replacing… 33%"));
    finish_replacement(&mut editor);
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "b".repeat(REPLACE_CHUNK_BYTES * 3)
    );
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert!(!buffer_line(&terminal, 3).contains("Replacing"));
    assert!(buffer_line(&terminal, 3).contains(&format!(
        "Replaced {} occurrence(s)",
        REPLACE_CHUNK_BYTES * 3
    )));
    fs::remove_file(path).unwrap();
}

#[test]
fn replacement_failure_after_progress_keeps_original_document() {
    let path =
        std::env::temp_dir().join(format!("nana-replace-failure-{}.txt", std::process::id()));
    let mut original = vec![b'a'; REPLACE_CHUNK_BYTES * 2];
    original.push(0xff);
    fs::write(&path, &original).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor
        .execute_editor_command(EditorCommand::Replace(
            ReplaceMode::Literal,
            "a".into(),
            "b".into(),
        ))
        .unwrap();
    editor.advance_replacement().unwrap();
    assert!(editor.replacement.is_some());
    editor.advance_replacement().unwrap();
    assert!(editor.replacement.is_none());
    assert!(editor.command_error.is_some());
    assert_eq!(fs::read(&path).unwrap(), original);
    assert!(editor.undo.is_empty());
    fs::remove_file(path).unwrap();
}
