use super::*;

mod window;

#[test]
fn regex_replacement_uses_selection_as_its_search_boundary() {
    let path = std::env::temp_dir().join(format!(
        "nana-replace-selection-regex-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "xcaty cat-12 cat-34 z").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.selection = Some(TextPosition {
        offset: 6,
        row: 0,
        col: 6,
    });
    editor.cursor = 19;
    editor
        .execute_editor_command(EditorCommand::Replace(
            ReplaceMode::Regex,
            r"cat-(\d+)".into(),
            "<$1>".into(),
        ))
        .unwrap();
    finish_replacement(&mut editor);
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "xcaty <12> <34> z"
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn incremental_search_updates_and_escape_restores_cursor_and_selection() {
    let path = std::env::temp_dir().join(format!(
        "nana-incremental-search-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "alpha\n猫と犬\nlast alpha\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    let origin = editor.position();
    editor
        .execute_editor_command(EditorCommand::StartSearch)
        .unwrap();
    for ch in "猫".chars() {
        editor
            .handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE))
            .unwrap();
    }
    assert_eq!(editor.cursor, "alpha\n".len());
    assert_eq!(editor.selection.unwrap().offset, "alpha\n猫".len());
    editor
        .handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))
        .unwrap();
    assert_eq!(editor.cursor, origin.offset);
    assert_eq!(editor.row, origin.row);
    assert!(editor.incremental_search.is_none());

    editor.cursor = editor.document.len();
    editor.line_start = editor.document.line_start(editor.cursor).unwrap();
    editor.row = 3;
    editor.col = 0;
    editor
        .execute_editor_command(EditorCommand::StartSearch)
        .unwrap();
    for ch in "alpha".chars() {
        editor
            .handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE))
            .unwrap();
    }
    assert_eq!(editor.cursor, 0);
    editor.finish_incremental_search().unwrap();
    fs::remove_file(path).unwrap();
}

#[test]
fn terminal_paste_replaces_search_input_and_preserves_document_history() {
    let (mut editor, _) = wrap_fixture("search-terminal-paste", "alpha\n猫と犬\n", 40, 4);
    for text in ["!", "?"] {
        editor
            .execute_editor_command(EditorCommand::TerminalPaste(text.into()))
            .unwrap();
    }
    editor.execute_editor_command(EditorCommand::Undo).unwrap();
    editor.read_only = true;

    let revision = editor.document.revision();
    let version = editor.history_version;
    let history = (editor.undo.len(), editor.redo.len());
    assert_eq!(history, (1, 1));
    assert!(editor.dirty);

    editor.search_history.push("alpha".into());
    editor
        .execute_editor_command(EditorCommand::StartSearch)
        .unwrap();
    editor.navigate_search_history(true).unwrap();
    let search = editor.incremental_search.as_mut().unwrap();
    assert_eq!(search.matched, Some((1, 6)));
    search.input.home(true);

    editor
        .execute_editor_command(EditorCommand::TerminalPaste("\n猫".into()))
        .unwrap();
    editor
        .execute_editor_command(EditorCommand::TerminalPaste("a".repeat(LINE_BYTES + 1)))
        .unwrap();
    let search = editor.incremental_search.as_ref().unwrap();
    assert_eq!(search.input.as_str(), "alpha");
    assert_eq!(search.input.selection(), Some((0, 5)));
    assert_eq!(search.matched, Some((1, 6)));
    assert!(editor.search_history_navigation.is_some());
    assert_eq!(
        editor.command_error.take().unwrap().0,
        "clipboard: input line limit exceeded"
    );

    editor
        .execute_editor_command(EditorCommand::TerminalPaste("猫\r\n犬".into()))
        .unwrap();
    let search = editor.incremental_search.as_ref().unwrap();
    assert_eq!(search.input.as_str(), "猫");
    assert_eq!(search.input.selection(), None);
    assert_eq!(search.matched, Some((7, 10)));
    assert!(editor.search_history_navigation.is_none());
    assert_eq!(editor.search_history, ["alpha"]);
    assert_eq!(editor.document.revision(), revision);
    assert_eq!(editor.history_version, version);
    assert_eq!((editor.undo.len(), editor.redo.len()), history);
    assert!(editor.dirty);
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "!alpha\n猫と犬\n"
    );
}

#[test]
fn incremental_search_cycles_matches_and_ctrl_bracket_cancels_to_origin() {
    let path = std::env::temp_dir().join(format!(
        "nana-incremental-search-nav-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "aa xx aa yy aa\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    let origin = editor.position_at(3).unwrap();
    editor.set_position(origin).unwrap();

    for cancel in [KeyCode::Char('[')] {
        editor
            .execute_editor_command(EditorCommand::StartSearch)
            .unwrap();
        for ch in "aa".chars() {
            editor
                .handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE))
                .unwrap();
        }
        assert_eq!(editor.cursor, 6);
        editor
            .handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE))
            .unwrap();
        assert_eq!(editor.cursor, 12);
        editor
            .handle_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::CONTROL))
            .unwrap();
        assert_eq!(editor.cursor, 0);
        editor
            .handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE))
            .unwrap();
        assert_eq!(editor.cursor, 12);
        editor
            .handle_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL))
            .unwrap();
        assert_eq!(editor.cursor, 6);
        editor
            .handle_key(KeyEvent::new(cancel, KeyModifiers::CONTROL))
            .unwrap();
        assert_eq!(editor.cursor, origin.offset);
        assert!(editor.incremental_search.is_none());
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn incremental_search_input_cursor_moves_and_edits_at_its_position() {
    let path = std::env::temp_dir().join(format!(
        "nana-incremental-search-input-cursor-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "abc\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor
        .execute_editor_command(EditorCommand::StartSearch)
        .unwrap();
    for ch in ['a', 'c'] {
        editor
            .handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE))
            .unwrap();
    }
    editor
        .handle_key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE))
        .unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::NONE))
        .unwrap();
    assert_eq!(
        editor.incremental_search.as_ref().unwrap().input.as_str(),
        "abc"
    );
    assert_eq!(
        editor.incremental_search.as_ref().unwrap().input.cursor(),
        2
    );

    for key in [
        KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL),
        KeyEvent::new(KeyCode::Home, KeyModifiers::NONE),
    ] {
        editor.handle_key(key).unwrap();
        assert_eq!(
            editor.incremental_search.as_ref().unwrap().input.cursor(),
            0
        );
    }
    for key in [
        KeyEvent::new(KeyCode::Char('e'), KeyModifiers::CONTROL),
        KeyEvent::new(KeyCode::End, KeyModifiers::NONE),
    ] {
        editor.handle_key(key).unwrap();
        assert_eq!(
            editor.incremental_search.as_ref().unwrap().input.cursor(),
            3
        );
    }
    editor
        .handle_key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE))
        .unwrap();

    editor
        .handle_key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::CONTROL))
        .unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::CONTROL))
        .unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::Delete, KeyModifiers::NONE))
        .unwrap();
    assert_eq!(
        editor.incremental_search.as_ref().unwrap().input.as_str(),
        "ab"
    );
    editor
        .handle_key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE))
        .unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('h'), KeyModifiers::CONTROL))
        .unwrap();
    assert_eq!(
        editor.incremental_search.as_ref().unwrap().input.as_str(),
        "b"
    );
    for ch in ['x', 'y'] {
        editor
            .handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE))
            .unwrap();
    }
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::CONTROL))
        .unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL))
        .unwrap();
    assert_eq!(
        editor.incremental_search.as_ref().unwrap().input.as_str(),
        "xb"
    );
    editor.cancel_incremental_search().unwrap();
    fs::remove_file(path).unwrap();
}

#[test]
fn regex_search_navigation_starts_after_the_current_match() {
    let path = std::env::temp_dir().join(format!(
        "nana-incremental-search-regex-nav-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "ab ab\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor
        .execute_editor_command(EditorCommand::StartSearch)
        .unwrap();
    editor.cycle_incremental_search_mode().unwrap();
    editor.cycle_incremental_search_mode().unwrap();
    if let Some(search) = &mut editor.incremental_search {
        search.input.set_text("a.|b".to_owned());
    }
    editor.update_incremental_search().unwrap();
    assert_eq!(
        editor.incremental_search.as_ref().unwrap().matched,
        Some((0, 2))
    );
    editor.navigate_incremental_search(true).unwrap();
    assert_eq!(
        editor.incremental_search.as_ref().unwrap().matched,
        Some((3, 5))
    );

    if let Some(search) = &mut editor.incremental_search {
        search.input.set_text("(?:)".to_owned());
    }
    editor.update_incremental_search().unwrap();
    assert_eq!(
        editor.incremental_search.as_ref().unwrap().matched,
        Some((0, 0))
    );
    editor.navigate_incremental_search(true).unwrap();
    assert_eq!(
        editor.incremental_search.as_ref().unwrap().matched,
        Some((1, 1))
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn incremental_search_modes_match_case_and_regex_patterns() {
    let path = std::env::temp_dir().join(format!(
        "nana-incremental-search-modes-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "foo FOO\nbar42\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor
        .execute_editor_command(EditorCommand::StartSearch)
        .unwrap();
    for ch in "FOO".chars() {
        editor
            .handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE))
            .unwrap();
    }
    assert_eq!(editor.cursor, 4);
    editor.cycle_incremental_search_mode().unwrap();
    assert_eq!(editor.cursor, 0);
    editor.cycle_incremental_search_mode().unwrap();
    assert_eq!(editor.cursor, 4);

    if let Some(search) = &mut editor.incremental_search {
        search.input.set_text(r"BAR\d+".to_owned());
    }
    editor.update_incremental_search().unwrap();
    assert_eq!(editor.cursor, 0);
    assert!(
        editor
            .incremental_search
            .as_ref()
            .unwrap()
            .matched
            .is_none()
    );
    editor.cycle_incremental_search_mode().unwrap();
    assert_eq!(editor.cursor, 8);

    if let Some(search) = &mut editor.incremental_search {
        search.input.set_text("[".to_owned());
    }
    editor.update_incremental_search().unwrap();
    assert!(editor.incremental_search.as_ref().unwrap().invalid_pattern);
    assert_eq!(editor.cursor, 0);
    fs::remove_file(path).unwrap();
}

#[test]
fn incremental_search_mode_is_remembered_until_editor_exit() {
    let path = std::env::temp_dir().join(format!(
        "nana-incremental-search-remember-mode-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "alpha ALPHA\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor
        .execute_editor_command(EditorCommand::StartSearch)
        .unwrap();
    editor.cycle_incremental_search_mode().unwrap();
    editor.cycle_incremental_search_mode().unwrap();
    editor.cycle_incremental_search_mode().unwrap();
    assert_eq!(
        editor.incremental_search.as_ref().unwrap().mode,
        SearchMode::RegexCaseInsensitive
    );
    editor.finish_incremental_search().unwrap();

    editor
        .execute_editor_command(EditorCommand::StartSearch)
        .unwrap();
    assert_eq!(
        editor.incremental_search.as_ref().unwrap().mode,
        SearchMode::RegexCaseInsensitive
    );
    editor.cycle_incremental_search_mode().unwrap();
    editor.cancel_incremental_search().unwrap();
    editor
        .execute_editor_command(EditorCommand::StartSearch)
        .unwrap();
    assert_eq!(
        editor.incremental_search.as_ref().unwrap().mode,
        SearchMode::CaseSensitive
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn incremental_search_history_keeps_entered_queries_and_restores_draft() {
    let path = std::env::temp_dir().join(format!(
        "nana-incremental-search-history-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "alpha beta\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor
        .execute_editor_command(EditorCommand::StartSearch)
        .unwrap();
    for ch in "alpha".chars() {
        editor
            .handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE))
            .unwrap();
    }
    editor.finish_incremental_search().unwrap();
    assert_eq!(editor.search_history, ["alpha"]);

    editor
        .execute_editor_command(EditorCommand::StartSearch)
        .unwrap();
    for ch in "draft".chars() {
        editor
            .handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE))
            .unwrap();
    }
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL))
        .unwrap();
    assert_eq!(
        editor.incremental_search.as_ref().unwrap().input.as_str(),
        "alpha"
    );
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::CONTROL))
        .unwrap();
    assert_eq!(
        editor.incremental_search.as_ref().unwrap().input.as_str(),
        "draft"
    );
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL))
        .unwrap();
    assert_eq!(
        editor.incremental_search.as_ref().unwrap().input.as_str(),
        "draft"
    );
    editor
        .handle_key(KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE))
        .unwrap();
    assert_eq!(
        editor.incremental_search.as_ref().unwrap().input.as_str(),
        "alpha"
    );
    editor
        .handle_key(KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE))
        .unwrap();
    assert_eq!(
        editor.incremental_search.as_ref().unwrap().input.as_str(),
        "draft"
    );
    editor.cancel_incremental_search().unwrap();

    editor
        .execute_editor_command(EditorCommand::StartSearch)
        .unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE))
        .unwrap();
    assert_eq!(
        editor.incremental_search.as_ref().unwrap().input.as_str(),
        "alpha"
    );
    editor.cancel_incremental_search().unwrap();
    assert_eq!(editor.search_history, ["alpha"]);
    fs::remove_file(path).unwrap();
}

#[test]
fn incremental_search_cursor_tracks_mode_prompt_width() {
    let (mut editor, mut terminal) = wrap_fixture("search-cursor", "needle\n", 40, 4);
    editor
        .execute_editor_command(EditorCommand::StartSearch)
        .unwrap();
    if let Some(search) = &mut editor.incremental_search {
        search.input.set_text("x".to_owned());
        search.input.end(false);
    }
    for label in ["Search", "Search[i]", "Search[*]", "Search[*i]"] {
        terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
        assert_eq!(
            terminal.get_cursor_position().unwrap().x as usize,
            UnicodeWidthStr::width(format!(" {label}: x").as_str()),
            "cursor position for {label}"
        );
        editor.cycle_incremental_search_mode().unwrap();
    }
}

#[test]
fn search_terminal_paste_error_is_visible_alongside_a_wide_query() {
    let (mut editor, mut terminal) = wrap_fixture("search-paste-error", "needle\n", 60, 4);
    editor
        .execute_editor_command(EditorCommand::StartSearch)
        .unwrap();
    let query = "猫".repeat(40);
    editor
        .execute_editor_command(EditorCommand::TerminalPaste(query.clone()))
        .unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::Home, KeyModifiers::NONE))
        .unwrap();
    editor
        .execute_editor_command(EditorCommand::TerminalPaste("a".repeat(LINE_BYTES + 1)))
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert!(buffer_line(&terminal, 2).contains("clipboard: input line limit exceeded"));
    assert!(buffer_line(&terminal, 3).starts_with(" Search: 猫"));
    assert_eq!(terminal.get_cursor_position().unwrap(), Position::new(9, 3));

    let click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 11,
        row: 3,
        modifiers: KeyModifiers::NONE,
    };
    let size = terminal.size().unwrap();
    assert!(
        !editor
            .handle_mouse(MouseEvent { row: 2, ..click }, size)
            .unwrap()
    );
    assert!(editor.handle_mouse(click, size).unwrap());
    let search = editor.incremental_search.as_ref().unwrap();
    assert_eq!(search.input.as_str(), query);
    assert_eq!(search.input.cursor(), "猫".len());
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(
        terminal.get_cursor_position().unwrap(),
        Position::new(11, 3)
    );
}

#[test]
fn regex_search_does_not_treat_a_scan_window_as_the_document_start() {
    let path = std::env::temp_dir().join(format!(
        "nana-incremental-search-anchor-{}.txt",
        std::process::id()
    ));
    fs::write(&path, format!("{}needle", "x".repeat(16 * 1024))).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor
        .execute_editor_command(EditorCommand::StartSearch)
        .unwrap();
    editor.cycle_incremental_search_mode().unwrap();
    editor.cycle_incremental_search_mode().unwrap();
    if let Some(search) = &mut editor.incremental_search {
        search.input.set_text("^needle".to_owned());
    }
    editor.update_incremental_search().unwrap();
    assert!(
        editor
            .incremental_search
            .as_ref()
            .unwrap()
            .matched
            .is_none()
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn search_input_shift_selection_replaces_query_and_updates_search() {
    let path = std::env::temp_dir().join(format!(
        "nana-search-input-selection-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "abc\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor
        .execute_editor_command(EditorCommand::StartSearch)
        .unwrap();
    for ch in ['a', 'b', 'c'] {
        editor
            .handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE))
            .unwrap();
    }
    editor
        .handle_key(KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT))
        .unwrap();
    assert_eq!(
        editor
            .incremental_search
            .as_ref()
            .unwrap()
            .input
            .selection(),
        Some((2, 3))
    );
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE))
        .unwrap();
    let search = editor.incremental_search.as_ref().unwrap();
    assert_eq!(search.input.as_str(), "abx");
    assert!(search.matched.is_none());
    fs::remove_file(path).unwrap();
}
