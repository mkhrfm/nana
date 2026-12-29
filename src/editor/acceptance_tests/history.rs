use super::*;

#[test]
fn undo_redo_restores_shared_document_snapshots_across_save() {
    let path = std::env::temp_dir().join(format!("nana-undo-redo-{}.txt", std::process::id()));
    fs::write(&path, "base\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    for text in ["x", "y", "z"] {
        editor
            .execute_editor_command(EditorCommand::Insert(text.into()))
            .unwrap();
    }
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "xyzbase\n"
    );
    editor.execute_editor_command(EditorCommand::Save).unwrap();
    editor.execute_editor_command(EditorCommand::Undo).unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "base\n"
    );
    assert!(editor.dirty);
    assert_eq!(editor.redo.len(), 1);
    assert_eq!(
        editor.redo[0]
            .document
            .text(0..editor.redo[0].document.len())
            .unwrap(),
        "xyzbase\n"
    );
    editor.execute_editor_command(EditorCommand::Redo).unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "xyzbase\n"
    );
    assert!(!editor.dirty);
    editor.execute_editor_command(EditorCommand::Save).unwrap();
    fs::remove_file(path).unwrap();
}

#[test]
fn terminal_pastes_are_separate_undo_groups_between_typing_runs() {
    let mut editor = Editor::open_untitled().unwrap();
    for command in [
        EditorCommand::Insert("a".into()),
        EditorCommand::Insert("b".into()),
        EditorCommand::TerminalPaste("日本".into()),
        EditorCommand::TerminalPaste("語".into()),
        EditorCommand::Insert("c".into()),
        EditorCommand::Insert("d".into()),
    ] {
        editor.execute_editor_command(command).unwrap();
    }

    for expected in ["ab日本語", "ab日本", "ab", ""] {
        editor.execute_editor_command(EditorCommand::Undo).unwrap();
        assert_eq!(
            editor.document.text(0..editor.document.len()).unwrap(),
            expected
        );
    }
    for expected in ["ab", "ab日本", "ab日本語", "ab日本語cd"] {
        editor.execute_editor_command(EditorCommand::Redo).unwrap();
        assert_eq!(
            editor.document.text(0..editor.document.len()).unwrap(),
            expected
        );
    }
}

#[test]
fn ordinary_macro_and_staged_edits_branch_from_a_saved_undo_point() {
    let path = std::env::temp_dir().join(format!("nana-history-branch-{}.txt", std::process::id()));
    let prefix = format!("prefix\n{}", ".".repeat(HISTORY_LIMIT - 1));
    for (edit, expected_suffix) in [
        (EditorCommand::TerminalPaste("p".into()), "ppa"),
        (EditorCommand::MacroPlay(2), "mmmma"),
        (
            EditorCommand::Replace(ReplaceMode::Literal, "a".into(), "aa".into()),
            "aaaa",
        ),
    ] {
        fs::write(&path, "prefix\na").unwrap();
        let mut editor = Editor::open(path.clone()).unwrap();
        for command in [
            EditorCommand::MoveDown,
            EditorCommand::MacroRecord,
            EditorCommand::Insert("m".into()),
            EditorCommand::MacroStop,
            EditorCommand::Undo,
        ] {
            editor.execute_editor_command(command).unwrap();
        }
        for _ in 0..HISTORY_LIMIT {
            editor
                .execute_editor_command(EditorCommand::TerminalPaste(".".into()))
                .unwrap();
        }
        editor.execute_editor_command(EditorCommand::Undo).unwrap();
        editor.execute_editor_command(EditorCommand::Save).unwrap();
        assert_eq!(editor.redo.len(), 1);
        assert!(!editor.dirty);

        for _ in 0..2 {
            editor.execute_editor_command(edit.clone()).unwrap();
            finish_replacement(&mut editor);
            assert!(editor.dirty);
            assert!(editor.redo.is_empty());
            assert_eq!(editor.undo.len(), HISTORY_LIMIT);
            assert_eq!(
                editor.undo.last().unwrap().syntax_change_start,
                Some("prefix\n".len())
            );
        }
        let changed = format!("{prefix}{expected_suffix}");
        assert_eq!(
            editor.document.text(0..editor.document.len()).unwrap(),
            changed
        );

        editor.execute_editor_command(EditorCommand::Undo).unwrap();
        assert!(editor.dirty);
        editor.execute_editor_command(EditorCommand::Undo).unwrap();
        assert!(!editor.dirty);
        assert_eq!(
            editor.document.text(0..editor.document.len()).unwrap(),
            format!("{prefix}a")
        );
        for _ in 0..2 {
            editor.execute_editor_command(EditorCommand::Redo).unwrap();
        }
        assert!(editor.dirty);
        assert_eq!(
            editor.document.text(0..editor.document.len()).unwrap(),
            changed
        );
    }
    fs::remove_file(path).unwrap();
}

fn save_as_fixture(name: &str) -> (Editor, PathBuf) {
    let root = std::env::temp_dir().join(format!("nana-save-as-{name}-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let original = root.join("original");
    fs::write(&original, "base").unwrap();
    let mut editor = Editor::open(original).unwrap();
    editor.save_as_directory = Some(root.clone());
    for command in [
        EditorCommand::Insert("x".into()),
        EditorCommand::Newline,
        EditorCommand::Undo,
    ] {
        editor.execute_editor_command(command).unwrap();
    }
    assert_eq!((editor.undo.len(), editor.redo.len()), (1, 1));
    (editor, root)
}

#[test]
fn save_as_keeps_the_published_version_across_undo_and_redo() {
    #[cfg(unix)]
    use std::os::unix::fs::symlink;

    let (mut editor, root) = save_as_fixture("publication");
    let external = root.join("external");
    fs::write(&external, "other").unwrap();

    for name in [
        "replaced",
        "deleted",
        #[cfg(unix)]
        "symlink",
        "edited",
    ] {
        crate::document::AFTER_SAVE_PUBLISH.set(Some(match name {
            "replaced" => |path| fs::rename(path.with_file_name("incoming"), path).unwrap(),
            #[cfg(unix)]
            "deleted" => |path| fs::remove_file(path).unwrap(),
            #[cfg(windows)]
            "deleted" => |path| fs::rename(path, path.with_file_name("moved")).unwrap(),
            "edited" => |path| fs::write(path, "external edit").unwrap(),
            #[cfg(windows)]
            _ => unreachable!(),
            #[cfg(unix)]
            _ => |path| {
                fs::remove_file(path).unwrap();
                symlink(path.with_file_name("external"), path).unwrap();
            },
        }));
        if name == "replaced" {
            fs::copy(&external, root.join("incoming")).unwrap();
        }
        editor.save_as(name).unwrap();
        assert_eq!(editor.path, root.join(name));
        assert!(!editor.dirty);

        for movement in [
            None,
            Some(EditorCommand::Undo),
            Some(EditorCommand::Redo),
            Some(EditorCommand::Redo),
        ] {
            if let Some(command) = movement {
                editor.execute_editor_command(command).unwrap();
            }
            assert!(editor.save_document().is_err());
            let conflict = editor.document.external_change();
            match name {
                "replaced" | "edited" => {
                    assert_eq!(conflict.unwrap().unwrap().kind, ExternalChange::Modified)
                }
                "deleted" => assert_eq!(conflict.unwrap().unwrap().kind, ExternalChange::Deleted),
                _ => assert!(conflict.is_err()),
            }
        }
        editor.execute_editor_command(EditorCommand::Undo).unwrap();
        assert!(!editor.dirty);
        match name {
            "deleted" => assert!(!editor.path.exists()),
            "edited" => assert_eq!(fs::read(&editor.path).unwrap(), b"external edit"),
            _ => assert_eq!(fs::read(&editor.path).unwrap(), b"other"),
        }
    }
    assert_eq!(fs::read(&external).unwrap(), b"other");
    assert_eq!(fs::read(root.join("original")).unwrap(), b"base");
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn save_as_collision_and_success_preserve_the_history_in_a_symlinked_directory() {
    let (mut editor, root) = save_as_fixture("directory");
    let alias = root.join("alias");
    std::os::unix::fs::symlink(&root, &alias).unwrap();
    editor.save_as_directory = Some(alias.clone());
    fs::write(root.join("occupied"), "other").unwrap();
    assert_eq!(
        editor.save_as("occupied").unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(root.join("occupied")).unwrap(), b"other");
    assert_eq!(editor.path, root.join("original"));
    assert!(editor.dirty);

    editor.save_as("copy").unwrap();
    fs::remove_file(alias).unwrap();
    let copy = root.join("copy");
    assert_eq!(editor.path, copy);
    assert_eq!(fs::read(&copy).unwrap(), b"xbase");
    editor.execute_editor_command(EditorCommand::Redo).unwrap();
    editor.save_document().unwrap();
    assert_eq!(fs::read(&copy).unwrap(), b"x\nbase");
    editor.execute_editor_command(EditorCommand::Undo).unwrap();
    editor.execute_editor_command(EditorCommand::Undo).unwrap();
    editor.save_document().unwrap();
    assert_eq!(fs::read(&copy).unwrap(), b"base");
    assert_eq!(fs::read(root.join("original")).unwrap(), b"base");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn save_as_rejects_names_ending_in_directory_syntax() {
    let (mut editor, root) = save_as_fixture("invalid-name");
    for name in ["draft/", "draft/."] {
        assert!(editor.save_as(name).is_err());
        assert!(!root.join("draft").exists());
        assert_eq!(editor.path, root.join("original"));
        assert!(editor.dirty);
        assert_eq!((editor.undo.len(), editor.redo.len()), (1, 1));
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn key_bound_edit_alias_updates_dirty_state_and_history() {
    let mut editor = Editor::open_untitled().unwrap();
    editor.keybindings = Keybindings::load(
        "[aliases]\nstamp = 'mark'\nmark = 'insert-text X'\n\
         [keybindings.editor]\nstamp = ['ctrl+x']\n",
        "config.toml",
    )
    .unwrap();
    let stamp = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL);
    let undo = KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL);
    let redo = KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL);

    editor.handle_key(stamp).unwrap();
    assert_eq!(editor.document.text(0..editor.document.len()).unwrap(), "X");
    assert!(editor.dirty);

    editor.handle_key(undo).unwrap();
    assert_eq!(editor.document.len(), 0);
    assert!(!editor.dirty);

    editor.handle_key(redo).unwrap();
    assert_eq!(editor.document.text(0..editor.document.len()).unwrap(), "X");
    assert!(editor.dirty);

    editor.handle_key(undo).unwrap();
    editor.handle_key(stamp).unwrap();
    editor.handle_key(redo).unwrap();
    assert_eq!(editor.document.text(0..editor.document.len()).unwrap(), "X");
    assert_eq!(editor.command_error.as_ref().unwrap().0, "Nothing to redo");

    let quit = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL);
    assert!(!editor.handle_key(quit).unwrap());
    assert!(editor.quit_save_prompt);
}

#[test]
fn key_bound_aliases_control_and_record_a_macro() {
    let mut editor = Editor::open_untitled().unwrap();
    editor.keybindings = Keybindings::load(
        "[aliases]\nbegin-recording = 'macro-record'\nmark = 'insert-text X'\n\
         end-recording = 'macro-stop'\nreplay = 'macro-play 2'\n\
         [keybindings.editor]\nbegin-recording = ['f1']\nmark = ['f2']\n\
         end-recording = ['f3']\nreplay = ['f4']\n",
        "config.toml",
    )
    .unwrap();
    for number in 1..=4 {
        editor
            .handle_key(KeyEvent::new(KeyCode::F(number), KeyModifiers::NONE))
            .unwrap();
    }
    assert!(!editor.macro_recording);
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "XXX"
    );

    let undo = KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL);
    editor.handle_key(undo).unwrap();
    assert_eq!(editor.document.text(0..editor.document.len()).unwrap(), "X");
}

#[test]
fn shifted_movement_key_alias_replays_selection_in_a_macro() {
    for (binding, key) in [
        (
            "ctrl+shift+x",
            KeyEvent::new(
                KeyCode::Char('x'),
                KeyModifiers::CONTROL | KeyModifiers::SHIFT,
            ),
        ),
        (
            "shift+f1",
            KeyEvent::new(KeyCode::F(1), KeyModifiers::SHIFT),
        ),
    ] {
        let (mut editor, _) = wrap_fixture("alias-shift-macro", "ab\ncd\n", 20, 4);
        editor.keybindings = Keybindings::load(
            &format!(
                "[aliases]\nstart = 'line-start'\n[keybindings.editor]\nstart = ['{binding}']\n"
            ),
            "config.toml",
        )
        .unwrap();
        editor.set_position(editor.position_at(1).unwrap()).unwrap();
        editor
            .execute_editor_command(EditorCommand::MacroRecord)
            .unwrap();
        editor.handle_key(key).unwrap();
        editor
            .handle_key(KeyEvent::new(KeyCode::Char('X'), KeyModifiers::SHIFT))
            .unwrap();
        assert_eq!(
            editor.document.text(0..editor.document.len()).unwrap(),
            "Xb\ncd\n",
            "{binding}"
        );
        editor
            .execute_editor_command(EditorCommand::MacroStop)
            .unwrap();

        editor.set_position(editor.position_at(4).unwrap()).unwrap();
        editor
            .execute_editor_command(EditorCommand::MacroPlay(1))
            .unwrap();
        assert_eq!(
            editor.document.text(0..editor.document.len()).unwrap(),
            "Xb\nXd\n",
            "{binding}"
        );
    }
}

#[test]
fn copy_alias_records_and_replays_against_the_current_selection() {
    let (mut editor, _) = wrap_fixture("macro-copy-selection", "abcdef", 20, 4);
    editor.keybindings = Keybindings::load(
        "[aliases]\nyank = 'copy'\n[keybindings.editor]\nyank = ['ctrl+x', 'f1']\n",
        "config.toml",
    )
    .unwrap();
    for key in [
        KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL),
        KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE),
    ] {
        editor
            .execute_editor_command(EditorCommand::MacroRecord)
            .unwrap();
        editor.selection = Some(editor.position_at(0).unwrap());
        editor.set_position(editor.position_at(2).unwrap()).unwrap();
        editor.handle_key(key).unwrap();
        let mut copied = String::new();
        editor.clipboard.rewind().unwrap();
        editor.clipboard.read_to_string(&mut copied).unwrap();
        assert_eq!(copied, "ab");
        assert_eq!(editor.selection.map(|p| p.offset), Some(0));
        editor
            .execute_editor_command(EditorCommand::MacroStop)
            .unwrap();

        editor.selection = Some(editor.position_at(2).unwrap());
        editor.set_position(editor.position_at(4).unwrap()).unwrap();
        editor
            .execute_editor_command(EditorCommand::MacroPlay(1))
            .unwrap();
        copied.clear();
        editor.clipboard.rewind().unwrap();
        editor.clipboard.read_to_string(&mut copied).unwrap();
        assert_eq!(copied, "cd");
        assert_eq!(editor.selection.map(|p| p.offset), Some(2));
    }
}

fn check_undo_steps(editor: &mut Editor, states: &[&str]) {
    let check = |editor: &Editor, expected: &str| {
        assert_eq!(
            editor.document.text(0..editor.document.len()).unwrap(),
            expected
        );
    };
    check(editor, states.last().unwrap());
    for state in states.iter().rev().skip(1) {
        editor
            .handle_key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL))
            .unwrap();
        check(editor, state);
    }
    for state in states.iter().skip(1) {
        editor
            .handle_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL))
            .unwrap();
        check(editor, state);
    }
}

#[test]
fn undo_boundaries_for_insert_text_aliases() {
    let mut editor = Editor::open_untitled().unwrap();
    editor.keybindings = Keybindings::load(
        "[aliases]\nstamp = 'insert-text X'\n[keybindings.editor]\nstamp = ['f2']\n",
        "config.toml",
    )
    .unwrap();
    for key in [
        KeyCode::Char('a'),
        KeyCode::F(2),
        KeyCode::F(2),
        KeyCode::Char('b'),
        KeyCode::Char('c'),
    ] {
        editor
            .handle_key(KeyEvent::new(key, KeyModifiers::NONE))
            .unwrap();
    }
    check_undo_steps(&mut editor, &["", "a", "aX", "aXX", "aXXbc"]);
}

#[test]
fn undo_boundaries_for_selection_surround_and_ordinary_typing() {
    for (key, states) in [
        ('(', &["base\n", "(ba)se\n", "(ba)xse\n"][..]),
        ('a', &["base\n", "axse\n"][..]),
    ] {
        let (mut editor, _) = wrap_fixture("undo-surround-group", "base\n", 20, 4);
        for _ in 0..2 {
            editor
                .handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT))
                .unwrap();
        }
        for ch in [key, 'x'] {
            editor
                .handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE))
                .unwrap();
        }
        check_undo_steps(&mut editor, states);
    }
}

#[test]
fn undo_boundaries_for_selection_deletion_and_repeated_deletes() {
    for key in [KeyCode::Delete, KeyCode::Backspace] {
        let (mut editor, _) = wrap_fixture("undo-selection-delete", "abcdef\n", 20, 4);
        for _ in 0..2 {
            editor
                .handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE))
                .unwrap();
        }
        for _ in 0..2 {
            editor
                .handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT))
                .unwrap();
        }
        for _ in 0..3 {
            editor
                .handle_key(KeyEvent::new(key, KeyModifiers::NONE))
                .unwrap();
        }
        let end = if key == KeyCode::Delete {
            "ab\n"
        } else {
            "ef\n"
        };
        check_undo_steps(&mut editor, &["abcdef\n", "abef\n", end]);
    }
}

#[cfg(windows)]
#[test]
fn ntfs_alternate_stream_refusal_keeps_edits_and_offers_save_as() {
    let (editor, root) = save_as_fixture("streams");
    drop(editor);
    let original = root.join("original");
    let stream = root.join("original:private");
    fs::write(&stream, b"keep").unwrap();
    let mut editor = Editor::open(original.clone()).unwrap();
    editor
        .execute_editor_command(EditorCommand::Insert("edit-".into()))
        .unwrap();
    let before = editor.document.text(0..editor.document.len()).unwrap();
    editor.execute_editor_command(EditorCommand::Save).unwrap();
    assert!(editor.dirty && editor.save_as_prompt && editor.command_mode);
    assert!(
        editor
            .command_error
            .as_ref()
            .unwrap()
            .0
            .contains("alternate data streams")
    );
    assert_eq!(fs::read(&original).unwrap(), b"base");
    assert_eq!(fs::read(&stream).unwrap(), b"keep");
    editor
        .handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))
        .unwrap();
    assert!(editor.dirty && !editor.save_as_prompt && !editor.command_mode);
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        before
    );
    editor.execute_editor_command(EditorCommand::Save).unwrap();
    assert!(editor.save_as_prompt);
    assert!(editor.save_as("original:other").is_err());
    editor.save_as("copy.txt").unwrap();
    assert!(!editor.dirty);
    assert_eq!(fs::read(root.join("copy.txt")).unwrap(), before.as_bytes());
    assert_eq!(fs::read(&stream).unwrap(), b"keep");
    drop(editor);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn macro_recording_only_accepts_internal_line_cuts() {
    for system in [true, false] {
        let (mut editor, _) = wrap_fixture("macro-line-clipboard", "one\ntwo\n", 20, 4);
        editor.keybindings = Keybindings::load_with_system_clipboard("", "test", system).unwrap();
        editor
            .execute_editor_command(EditorCommand::MacroRecord)
            .unwrap();
        for command in [
            EditorCommand::InputClipboardCut,
            EditorCommand::InputClipboardPaste,
        ] {
            editor.command_error = None;
            editor.execute_editor_command(command).unwrap();
            assert_eq!(
                editor.command_error.as_ref().unwrap().0,
                "This operation cannot be recorded"
            );
        }
        editor.command_error = None;
        editor
            .execute_editor_command(EditorCommand::CutToLineEnd)
            .unwrap();
        assert_eq!(editor.command_error.is_some(), system);
        assert_eq!(editor.macro_pending.len(), usize::from(!system));
    }
}

#[test]
fn overlapping_external_cut_is_rejected_before_transfer() {
    let (mut editor, _) = wrap_fixture("overlap-clipboard", "abcdef", 20, 4);
    editor.selection = Some(editor.position_at(3).unwrap());
    editor.additional_cursors.push(AdditionalCursor {
        position: editor.position_at(5).unwrap(),
        anchor: Some(editor.position_at(2).unwrap()),
        goal: None,
    });
    editor
        .execute_editor_command(EditorCommand::ClipboardCut)
        .unwrap();
    assert!(
        editor
            .command_error
            .unwrap()
            .0
            .contains("Overlapping cursor selections")
    );
    assert!(!editor.dirty);
}
