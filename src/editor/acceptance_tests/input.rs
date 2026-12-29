use super::*;

#[test]
fn function_key_edit_aliases_use_the_current_selection() {
    for (command, expected) in [("cut", "ad\n"), ("insert-text X", "aXd\n")] {
        let (mut editor, _) = wrap_fixture("alias-edit-selection", "abcd\n", 20, 4);
        editor.keybindings = Keybindings::load(
            &format!("[aliases]\nedit = '{command}'\n[keybindings.editor]\nedit = ['f1']\n"),
            "config.toml",
        )
        .unwrap();
        editor
            .handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE))
            .unwrap();
        for _ in 0..2 {
            editor
                .handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT))
                .unwrap();
        }
        editor
            .handle_key(KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE))
            .unwrap();
        assert_eq!(
            editor.document.text(0..editor.document.len()).unwrap(),
            expected
        );
        editor
            .handle_key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL))
            .unwrap();
        assert_eq!(
            editor.document.text(0..editor.document.len()).unwrap(),
            "abcd\n"
        );
    }
}

#[test]
fn key_aliases_keep_command_drafts_and_cancel_incremental_search() {
    let (mut editor, _) = wrap_fixture("alias-prompts", "abc\n", 20, 4);
    editor.keybindings = Keybindings::load(
        "[aliases]\nmark = 'insert-text X'\n\
         [keybindings.command]\nmark = ['f1']\n\
         [keybindings.search]\nmark = ['f1']\n",
        "config.toml",
    )
    .unwrap();
    let mark = KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE);

    editor
        .handle_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL))
        .unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE))
        .unwrap();
    editor.handle_key(mark).unwrap();
    assert!(editor.command_mode);
    assert_eq!(editor.command.as_str(), "q");
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "Xabc\n"
    );
    editor
        .handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))
        .unwrap();

    editor
        .handle_key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL))
        .unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE))
        .unwrap();
    assert!(editor.incremental_search.is_some());
    editor.handle_key(mark).unwrap();
    assert!(editor.incremental_search.is_none());
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "XXabc\n"
    );
}

#[test]
fn wrap_commands_validate_and_toggle_without_editing() {
    assert_eq!(
        parse_command_line("wrap true", false).unwrap(),
        EditorCommand::SetWrap(true)
    );
    assert_eq!(
        parse_command_line("wrap false", false).unwrap(),
        EditorCommand::SetWrap(false)
    );
    for command in ["wrap", "wrap toggle"] {
        assert_eq!(
            parse_command_line(command, false).unwrap(),
            EditorCommand::ToggleWrap
        );
    }
    assert!(parse_command_line("wrap yes", false).is_err());
    assert!(parse_command_line("wrap true extra", false).is_err());
    let (mut editor, _) = wrap_fixture("commands", "abcdefghij\r\n", 5, 4);
    editor.selection = Some(TextPosition {
        offset: 0,
        row: 0,
        col: 0,
    });
    editor.move_right().unwrap();
    editor
        .execute_editor_command(EditorCommand::ToggleWrap)
        .unwrap();
    assert!(!editor.wrap.enabled);
    assert_eq!(editor.selection_range().unwrap().1.offset, 1);
    assert!(!editor.dirty);
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "abcdefghij\r\n"
    );
}

#[test]
fn language_mode_command_selects_supported_modes_and_rejects_unknown_values() {
    for (name, mode) in [
        ("text", LanguageMode::Text),
        ("rust", LanguageMode::Rust),
        ("python", LanguageMode::Python),
        ("go", LanguageMode::Go),
        ("typescript", LanguageMode::TypeScript),
        ("swift", LanguageMode::Swift),
        ("zig", LanguageMode::Zig),
        ("makefile", LanguageMode::Makefile),
        ("sshconfig", LanguageMode::SshConfig),
        ("html", LanguageMode::Html),
        ("css", LanguageMode::Css),
        ("xml", LanguageMode::Xml),
        ("toml", LanguageMode::Toml),
        ("hcl", LanguageMode::Hcl),
        ("dockerfile", LanguageMode::Dockerfile),
        ("powershell", LanguageMode::PowerShell),
        ("wat", LanguageMode::Wat),
        ("gitignore", LanguageMode::GitIgnore),
        ("cmake", LanguageMode::CMake),
        ("scss", LanguageMode::Scss),
        ("markdown", LanguageMode::MultiMarkdown),
        ("batch", LanguageMode::BatchFile),
        ("csharp", LanguageMode::CSharp),
        ("cpp", LanguageMode::Cpp),
        ("c", LanguageMode::C),
        ("javascript", LanguageMode::JavaScript),
        ("java", LanguageMode::Java),
        ("lisp", LanguageMode::Lisp),
        ("lua", LanguageMode::Lua),
        ("ruby", LanguageMode::Ruby),
        ("objective-cpp", LanguageMode::ObjectiveCpp),
        ("objective-c", LanguageMode::ObjectiveC),
        ("php", LanguageMode::Php),
        ("sql", LanguageMode::Sql),
        ("json", LanguageMode::Json),
        ("yaml", LanguageMode::Yaml),
        ("diff", LanguageMode::Diff),
        ("shell", LanguageMode::Bash),
    ] {
        assert_eq!(
            parse_command_line(&format!("language-mode {name}"), false).unwrap(),
            EditorCommand::SetLanguageMode(mode)
        );
    }
    assert!(parse_command_line("language-mode", false).is_err());
    assert!(parse_command_line("file-format rust", false).is_err());
    assert!(parse_command_line("language-mode multimarkdown", false).is_err());
    assert!(parse_command_line("language-mode bash", false).is_err());
    assert!(parse_command_line("language-mode rust extra", false).is_err());
}

#[test]
fn ui_theme_command_lists_and_selects_themes() {
    assert_eq!(
        parse_command_line("ui-theme", false).unwrap(),
        EditorCommand::UiTheme(String::new())
    );
    assert_eq!(
        parse_command_line("ui-theme nana-light", false).unwrap(),
        EditorCommand::UiTheme("nana-light".to_owned())
    );
    assert!(parse_command_line("ui-theme nana-light extra", false).is_err());
}

#[test]
fn language_mode_picker_filters_names_and_command_aliases() {
    assert_eq!(matching_language_modes("json"), [LanguageMode::Json]);
    assert_eq!(
        matching_language_modes("objective-cpp"),
        [LanguageMode::ObjectiveCpp]
    );
    assert!(matching_language_modes("java").contains(&LanguageMode::Java));
    assert_eq!(matching_language_modes("ruby"), [LanguageMode::Ruby]);
    assert_eq!(matching_language_modes("lua"), [LanguageMode::Lua]);
    assert!(matching_language_modes("no-such-mode").is_empty());
}

#[test]
fn command_picker_shows_default_editor_shortcuts_and_inserts_only_the_name() {
    let (mut editor, _) = super::wrap_fixture("command-shortcuts", "body", 80, 10);
    let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
    for system_clipboard in [false, true] {
        editor.keybindings =
            Keybindings::load_with_system_clipboard("", "test.toml", system_clipboard).unwrap();
        editor
            .handle_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL))
            .unwrap();
        editor.handle_key(enter).unwrap();
        let picker = editor.prompt_picker.as_ref().unwrap();
        let items = editor.picker_items(picker);
        let keys = |name| {
            items
                .iter()
                .find_map(|item| match item {
                    PickerItem::Command { name: found, keys } if *found == name => Some(*keys),
                    _ => None,
                })
                .unwrap()
        };
        assert_eq!(keys("save"), ["ctrl+s"]);
        assert_eq!(keys("search"), ["ctrl+g"]);
        assert_eq!(keys("start-search"), ["ctrl+g"]);
        assert_eq!(keys("unindent"), ["shift+tab"]);
        assert_eq!(keys("move-left"), ["ctrl+b", "left", "shift+left"]);
        assert!(keys("keybindings").is_empty());
        for (internal, system, key) in [
            ("copy", "clipboard-copy", "ctrl+c"),
            ("cut", "clipboard-cut", "ctrl+x"),
            ("paste", "clipboard-paste", "ctrl+v"),
        ] {
            let (active, inactive) = if system_clipboard {
                (system, internal)
            } else {
                (internal, system)
            };
            assert_eq!(keys(active), [key]);
            assert!(keys(inactive).is_empty());
        }

        editor.prompt_picker.as_mut().unwrap().query = "start-search".into();
        editor.handle_key(enter).unwrap();
        assert_eq!(editor.command.as_str(), "start-search ");
        assert!(editor.command_mode && editor.prompt_picker.is_none());
        assert!(editor.incremental_search.is_none());
        editor
            .handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))
            .unwrap();
    }
}

#[test]
fn command_picker_colors_keys_in_bundled_and_custom_themes() {
    use crate::editor::render::{theme_color, theme_role_style, theme_selection_style};

    let (mut editor, mut terminal) = super::wrap_fixture("command-key-colors", "body", 80, 10);
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL))
        .unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
        .unwrap();
    editor.prompt_picker.as_mut().unwrap().query = "search".into();
    let custom = ui_theme::UiTheme::parse(
        "custom",
        "[common]\nforeground = '#101010'\nbackground = '#EEEEEE'\n\
         selection-foreground = '#112233'\nselection-background = '#DDEEFF'\n\
         [popup]\nkey-foreground = '#AA5522'\n",
    )
    .unwrap();
    for (name, theme) in [
        (
            "nana-dark",
            ui_theme::UiTheme::load("nana-dark", None).unwrap(),
        ),
        (
            "nana-light",
            ui_theme::UiTheme::load("nana-light", None).unwrap(),
        ),
        ("custom", custom),
    ] {
        editor.settings.ui_theme = theme.clone();
        terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
        for (command, selected) in [("search", true), ("start-search", false)] {
            let (section, style) = if selected {
                (
                    &["popup", "selection"][..],
                    theme_selection_style(&theme, &["popup", "selection"]),
                )
            } else {
                (&["popup"][..], theme_role_style(&theme, &["popup"]))
            };
            let foreground = style.fg.unwrap();
            let background = style.bg.unwrap();
            let key_color = theme_color(&theme, section, "key-foreground").unwrap_or(foreground);
            if name == "custom" && selected {
                assert_eq!(key_color, foreground);
            } else {
                assert_ne!(key_color, foreground, "{name} {section:?}");
            }
            let y = (0..9)
                .find(|&y| {
                    super::buffer_line(&terminal, y)
                        .trim_start()
                        .strip_prefix('│')
                        .is_some_and(|row| row.starts_with(&format!("{command}  ctrl+g")))
                })
                .unwrap();
            assert_picker_field_colors(&terminal, y, command, foreground, background);
            assert_picker_field_colors(&terminal, y, "ctrl+g", key_color, background);
        }
    }
}

#[test]
fn command_picker_keeps_long_names_and_only_shows_complete_keys_at_narrow_widths() {
    let name = "long-binding-name";
    for (width, expected) in [(24, "long-binding-name  f10"), (20, name)] {
        let (mut editor, mut terminal) = super::wrap_fixture("command-key-width", "body", width, 5);
        editor.keybindings = Keybindings::load(
            &format!(
                "[aliases]\n{name} = 'file-start'\n[keybindings.editor]\n{name} = ['f9', 'f10']\n"
            ),
            "test.toml",
        )
        .unwrap();
        editor
            .handle_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL))
            .unwrap();
        editor
            .handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
            .unwrap();
        editor.prompt_picker.as_mut().unwrap().query = "long-binding".into();
        terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
        assert!((0..4).any(|y| {
            let line = super::buffer_line(&terminal, y);
            line.trim().trim_matches('│').trim_end() == expected
        }));
    }
}

#[test]
fn keybindings_picker_navigates_without_dispatching_or_editing() {
    let path =
        std::env::temp_dir().join(format!("nana-bindings-picker-{}.txt", std::process::id()));
    fs::write(&path, "body").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.keybindings = Keybindings::load(
        "[keybindings.editor]\nopen-command-line = ['f2']\n",
        "test.toml",
    )
    .unwrap();
    editor
        .execute_editor_command(EditorCommand::Insert("!".into()))
        .unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT))
        .unwrap();
    let selection = editor.selection.unwrap();
    let cursor = editor.cursor;
    let undo = editor.undo.len();

    let plain = |code| KeyEvent::new(code, KeyModifiers::NONE);
    let ctrl = |ch| KeyEvent::new(KeyCode::Char(ch), KeyModifiers::CONTROL);
    editor.handle_key(plain(KeyCode::F(2))).unwrap();
    editor.command.set_text("keybindings".into());
    editor.handle_key(plain(KeyCode::Enter)).unwrap();
    for (key, selected) in [
        (plain(KeyCode::Down), 1),
        (ctrl('n'), 2),
        (plain(KeyCode::Up), 1),
        (ctrl('p'), 0),
        (ctrl('p'), 0),
    ] {
        editor.handle_key(key).unwrap();
        assert_eq!(editor.prompt_picker.as_ref().unwrap().selected, selected);
    }
    for ch in "SAVE FILE".chars() {
        editor.handle_key(plain(KeyCode::Char(ch))).unwrap();
    }
    for (key, mode) in [
        (plain(KeyCode::Tab), KeyMode::Command),
        (plain(KeyCode::Tab), KeyMode::Search),
        (plain(KeyCode::Tab), KeyMode::SaveAs),
        (plain(KeyCode::Tab), KeyMode::Editor),
        (
            KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT),
            KeyMode::SaveAs,
        ),
        (
            KeyEvent::new(KeyCode::Tab, KeyModifiers::SHIFT),
            KeyMode::Search,
        ),
    ] {
        editor.handle_key(key).unwrap();
        let picker = editor.prompt_picker.as_ref().unwrap();
        assert!(matches!(picker.kind, PickerKind::Keybindings(actual) if actual == mode));
        assert_eq!(picker.query, "SAVE FILE");
        assert_eq!(picker.selected, 0);
    }
    editor.handle_key(plain(KeyCode::Enter)).unwrap();
    assert!(editor.prompt_picker.is_some());
    editor.handle_key(ctrl('[')).unwrap();
    assert!(editor.prompt_picker.is_none());
    assert!(!editor.command_mode);
    assert_eq!(editor.cursor, cursor);
    assert!(
        editor
            .selection
            .is_some_and(|current| current.offset == selection.offset)
    );
    assert_eq!(editor.undo.len(), undo);
    assert!(editor.dirty);
    assert_eq!(fs::read_to_string(&path).unwrap(), "body");
    fs::remove_file(path).unwrap();
}

#[test]
fn keybindings_picker_colors_keys_operations_and_descriptions_in_bundled_themes() {
    use crate::editor::render::{theme_color, theme_role_style, theme_selection_style};

    let (mut editor, mut terminal) = super::wrap_fixture("keybinding-colors", "body", 80, 10);
    editor.keybindings = Keybindings::load(
        "[aliases]\nstyle-probe-first = 'file-start'\nstyle-probe-second = 'file-end'\n\
         [keybindings.editor]\nstyle-probe-first = ['f9']\nstyle-probe-second = ['f10']\n",
        "config.toml",
    )
    .unwrap();
    editor
        .execute_editor_command(EditorCommand::ShowKeybindings)
        .unwrap();
    editor.prompt_picker.as_mut().unwrap().query = "style-probe".into();
    for name in ["nana-dark", "nana-light"] {
        let theme = ui_theme::UiTheme::load(name, None).unwrap();
        editor.settings.ui_theme = theme.clone();
        terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
        for (index, (key, operation, description)) in [
            ("f9", "style-probe-first", "file-start"),
            ("f10", "style-probe-second", "file-end"),
        ]
        .into_iter()
        .enumerate()
        {
            let (section, row_style) = if index == 0 {
                (
                    &["popup", "selection"][..],
                    theme_selection_style(&theme, &["popup", "selection"]),
                )
            } else {
                (&["popup"][..], theme_role_style(&theme, &["popup"]))
            };
            let key_color = theme_color(&theme, section, "key-foreground").unwrap();
            let operation_color = row_style.fg.unwrap();
            let description_color = theme_color(&theme, section, "description-foreground").unwrap();
            assert!(
                key_color != operation_color
                    && key_color != description_color
                    && operation_color != description_color,
                "{name} {section:?}"
            );
            let y = (0..9)
                .find(|&y| super::buffer_line(&terminal, y).contains(operation))
                .unwrap();
            for (field, color) in [
                (key, key_color),
                (operation, operation_color),
                (description, description_color),
            ] {
                assert_picker_field_colors(&terminal, y, field, color, row_style.bg.unwrap());
            }
        }
    }
}

fn assert_picker_field_colors(
    terminal: &ratatui::Terminal<ratatui::backend::TestBackend>,
    y: u16,
    field: &str,
    foreground: Color,
    background: Color,
) {
    let line = super::buffer_line(terminal, y);
    let mut x = line[..line.find(field).unwrap()].width() as u16;
    let buffer = terminal.backend().buffer();
    for grapheme in field.graphemes(true) {
        let cell = &buffer[(x, y)];
        assert_eq!((cell.fg, cell.bg), (foreground, background), "{field}");
        x += grapheme.width() as u16;
    }
}

#[test]
fn keybindings_picker_keeps_the_matching_key_and_operation_visible_on_a_narrow_terminal() {
    use crate::editor::render::{theme_color, theme_selection_style};

    let (mut editor, _) = super::wrap_fixture("keybindings-picker", "body", 30, 10);
    editor
        .execute_editor_command(EditorCommand::ShowKeybindings)
        .unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE))
        .unwrap();
    for ch in "ctrl+backspace".chars() {
        editor
            .handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE))
            .unwrap();
    }
    for height in [4, 10] {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(30, height)).unwrap();
        terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
        let key_y = (0..height - 1)
            .find(|&y| {
                super::buffer_line(&terminal, y)
                    .trim_start_matches('│')
                    .starts_with("ctrl+backspace")
            })
            .expect("the matching key should start the first wrapped content line");
        let theme = &editor.settings.ui_theme;
        let section = &["popup", "selection"];
        let row_style = theme_selection_style(theme, section);
        let background = row_style.bg.unwrap();
        assert_picker_field_colors(
            &terminal,
            key_y,
            "ctrl+backspace",
            theme_color(theme, section, "key-foreground").unwrap(),
            background,
        );
        assert_picker_field_colors(
            &terminal,
            key_y + 1,
            "delete-backward",
            row_style.fg.unwrap(),
            background,
        );
        assert!(super::buffer_line(&terminal, height - 1).starts_with("command: ctrl+backspace"));
    }
}

#[test]
fn keybindings_picker_uses_the_selected_foreground_when_theme_accents_are_omitted() {
    let (mut editor, mut terminal) =
        super::wrap_fixture("keybinding-custom-colors", "body", 14, 10);
    editor.settings.ui_theme = ui_theme::UiTheme::parse(
        "custom",
        "[common]\nselection-foreground = '#112233'\nselection-background = '#DDEEFF'\n\
         [popup]\nkey-foreground = '#AA5522'\ndescription-foreground = '#446677'\n",
    )
    .unwrap();
    editor.keybindings = Keybindings::load(
        "[aliases]\npaint-probe = 'insert-text 界界界'\n\
         [keybindings.editor]\npaint-probe = ['f9']\n",
        "config.toml",
    )
    .unwrap();
    editor
        .execute_editor_command(EditorCommand::ShowKeybindings)
        .unwrap();
    editor.prompt_picker.as_mut().unwrap().query = "paint-probe".into();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    for field in ["f9", "paint-probe", "insert-text", "界"] {
        let y = (0..9)
            .find(|&y| {
                super::buffer_line(&terminal, y)
                    .trim_start_matches('│')
                    .starts_with(field)
            })
            .unwrap_or_else(|| panic!("wrapped field {field:?} should be visible"));
        assert_picker_field_colors(
            &terminal,
            y,
            field,
            Color::Rgb(0x11, 0x22, 0x33),
            Color::Rgb(0xDD, 0xEE, 0xFF),
        );
    }
}

#[test]
fn language_mode_picker_ctrl_bracket_cancels_and_preserves_mode() {
    let path = std::env::temp_dir().join(format!(
        "nana-mode-picker-cancel-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "plain text\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    let mode = editor.language_mode;
    editor.command_mode = true;
    editor.prompt_picker = Some(PromptPicker {
        kind: PickerKind::LanguageMode,
        query: "json".to_owned(),
        selected: 0,
    });
    editor.command.set_text("language-mode".to_owned());

    editor
        .handle_key(KeyEvent::new(KeyCode::Char('['), KeyModifiers::CONTROL))
        .unwrap();

    assert!(editor.prompt_picker.is_none());
    assert!(!editor.command_mode);
    assert!(editor.command.is_empty());
    assert_eq!(editor.language_mode, mode);
    fs::remove_file(path).unwrap();
}

#[test]
fn language_mode_picker_control_p_and_n_selection_stays_within_matches() {
    let mut picker = PromptPicker {
        kind: PickerKind::LanguageMode,
        query: "java".to_owned(),
        selected: 0,
    };
    assert_eq!(
        matching_language_modes("java"),
        [LanguageMode::JavaScript, LanguageMode::Java]
    );
    picker.move_selection(matching_language_modes(&picker.query).len(), false);
    assert_eq!(picker.selected, 1);
    picker.move_selection(matching_language_modes(&picker.query).len(), false);
    assert_eq!(picker.selected, 1);
    picker.move_selection(matching_language_modes(&picker.query).len(), true);
    assert_eq!(picker.selected, 0);
    picker.move_selection(matching_language_modes(&picker.query).len(), true);
    assert_eq!(picker.selected, 0);
    picker.query = "no-such-mode".to_owned();
    picker.move_selection(matching_language_modes(&picker.query).len(), false);
    assert_eq!(picker.selected, 0);
}
#[test]
fn last_key_indicator_is_hidden_by_default_and_command_toggles_it() {
    let path = std::env::temp_dir().join(format!("nana-last-key-{}.txt", std::process::id()));
    fs::write(&path, "text\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    assert!(!editor.show_last_key);
    assert_eq!(editor.last_key, None);

    editor
        .execute_editor_command(EditorCommand::ToggleLastKeyDisplay)
        .unwrap();
    assert!(editor.show_last_key);
    editor
        .execute_editor_command(EditorCommand::ToggleLastKeyDisplay)
        .unwrap();
    assert!(!editor.show_last_key);
    fs::remove_file(path).unwrap();
}

#[test]
fn ctrl_c_copies_without_cancelling_search_or_command_input() {
    let path =
        std::env::temp_dir().join(format!("nana-copy-cancel-modes-{}.txt", std::process::id()));
    fs::write(&path, "alpha\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.cursor = 2;
    editor.col = 2;
    editor.selection = Some(TextPosition {
        offset: 0,
        row: 0,
        col: 0,
    });

    editor
        .execute_editor_command(EditorCommand::StartSearch)
        .unwrap();
    for ch in "alpha".chars() {
        editor
            .handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE))
            .unwrap();
    }
    editor
        .handle_key(KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT))
        .unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL))
        .unwrap();
    assert!(editor.incremental_search.is_some());
    assert_eq!(editor.clipboard.metadata().unwrap().len(), 1);
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('['), KeyModifiers::CONTROL))
        .unwrap();
    assert!(editor.incremental_search.is_none());

    editor
        .execute_editor_command(EditorCommand::OpenCommandLine)
        .unwrap();
    editor.command.set_text("command".into());
    editor.command.end(false);
    editor.command.move_by_grapheme(false, true);
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL))
        .unwrap();
    assert!(editor.command_mode);
    assert_eq!(editor.clipboard.metadata().unwrap().len(), 1);

    editor.quit_save_prompt = true;
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL))
        .unwrap();
    assert!(editor.quit_save_prompt);
    assert_eq!(editor.clipboard.metadata().unwrap().len(), 1);
    editor
        .handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))
        .unwrap();
    assert!(!editor.quit_save_prompt);
    fs::remove_file(path).unwrap();
}

#[test]
fn command_and_search_cut_and_paste_only_the_first_clipboard_line() {
    let path = std::env::temp_dir().join(format!(
        "nana-input-clipboard-cut-paste-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "alpha beta\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();

    editor
        .execute_editor_command(EditorCommand::OpenCommandLine)
        .unwrap();
    editor.command.set_text("alpha beta".into());
    editor.command.home(false);
    for _ in 0..5 {
        editor.command.move_by_grapheme(true, true);
    }
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL))
        .unwrap();
    assert_eq!(editor.command.as_str(), " beta");
    editor.copy_input_selection("first\nsecond").unwrap();
    editor.command.home(false);
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL))
        .unwrap();
    assert_eq!(editor.command.as_str(), "first beta");

    editor.command_mode = false;
    editor
        .execute_editor_command(EditorCommand::StartSearch)
        .unwrap();
    for ch in "alpha beta".chars() {
        editor
            .handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE))
            .unwrap();
    }
    let search = &mut editor.incremental_search.as_mut().unwrap().input;
    search.home(false);
    for _ in 0..5 {
        search.move_by_grapheme(true, true);
    }
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL))
        .unwrap();
    assert_eq!(
        editor.incremental_search.as_ref().unwrap().input.as_str(),
        " beta"
    );
    editor.copy_input_selection("first\nsecond").unwrap();
    editor
        .incremental_search
        .as_mut()
        .unwrap()
        .input
        .home(false);
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL))
        .unwrap();
    assert_eq!(
        editor.incremental_search.as_ref().unwrap().input.as_str(),
        "first beta"
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn unique_command_name_completion_appends_a_space() {
    let path = std::env::temp_dir().join(format!(
        "nana-command-completion-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "text\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();

    editor.command.set_text("goto-l".to_owned());
    editor.command.end(false);
    editor.complete_command_name();
    assert_eq!(editor.command.as_str(), "goto-line ");
    assert_eq!(editor.command.cursor(), editor.command.len());

    editor.command_name_completion = None;
    editor.command.set_text("line-sta".to_owned());
    editor.command.end(false);
    editor.complete_command_name();
    assert_eq!(editor.command.as_str(), "line-start ");

    editor.command_name_completion = None;
    editor.command.set_text("repl".to_owned());
    editor.command.end(false);
    editor.complete_command_name();
    assert_eq!(editor.command.as_str(), "replace");

    editor.command_name_completion = None;
    editor.command.set_text("replace-r".to_owned());
    editor.command.end(false);
    editor.complete_command_name();
    assert_eq!(editor.command.as_str(), "replace-regex ");

    editor.command_name_completion = None;
    editor.command.set_text("line-".to_owned());
    editor.command.end(false);
    editor.complete_command_name();
    assert_eq!(editor.command.as_str(), "line-number");
    fs::remove_file(path).unwrap();
}

#[test]
fn page_commands_move_by_the_visible_text_height() {
    use ratatui::{Terminal, backend::TestBackend};

    let path = std::env::temp_dir().join(format!("nana-page-move-{}.txt", std::process::id()));
    fs::write(
        &path,
        (0..80)
            .map(|row| format!("row{row:02}\n"))
            .collect::<String>(),
    )
    .unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(80, 12)).unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(editor.page_rows, 11);

    for _ in 0..20 {
        editor.move_vertical(true).unwrap();
    }
    editor
        .execute_editor_command(EditorCommand::PageDown)
        .unwrap();
    assert_eq!(editor.row, 31);
    editor
        .execute_editor_command(EditorCommand::PageUp)
        .unwrap();
    assert_eq!(editor.row, 20);
    fs::remove_file(path).unwrap();
}

#[test]
fn keybindings_resolve_to_editor_commands() {
    let cases = [
        (
            KeyCode::Char('q'),
            KeyModifiers::CONTROL,
            EditorCommand::Quit,
        ),
        (
            KeyCode::Char('s'),
            KeyModifiers::CONTROL,
            EditorCommand::Save,
        ),
        (
            KeyCode::Char('z'),
            KeyModifiers::CONTROL,
            EditorCommand::Undo,
        ),
        (
            KeyCode::Char('y'),
            KeyModifiers::CONTROL,
            EditorCommand::Redo,
        ),
        (
            KeyCode::Char('r'),
            KeyModifiers::CONTROL,
            EditorCommand::OpenCommandLine,
        ),
        (
            KeyCode::Char('g'),
            KeyModifiers::CONTROL,
            EditorCommand::StartSearch,
        ),
        (
            KeyCode::Char('n'),
            KeyModifiers::CONTROL,
            EditorCommand::MoveDown,
        ),
        (
            KeyCode::Char('j'),
            KeyModifiers::CONTROL,
            EditorCommand::PageDown,
        ),
        (
            KeyCode::PageDown,
            KeyModifiers::NONE,
            EditorCommand::PageDown,
        ),
        (
            KeyCode::Char('p'),
            KeyModifiers::CONTROL,
            EditorCommand::MoveUp,
        ),
        (
            KeyCode::Char('u'),
            KeyModifiers::CONTROL,
            EditorCommand::PageUp,
        ),
        (KeyCode::PageUp, KeyModifiers::NONE, EditorCommand::PageUp),
        (
            KeyCode::Char('f'),
            KeyModifiers::CONTROL,
            EditorCommand::MoveRight,
        ),
        (
            KeyCode::Char('b'),
            KeyModifiers::CONTROL,
            EditorCommand::MoveLeft,
        ),
        (
            KeyCode::Char('['),
            KeyModifiers::CONTROL,
            EditorCommand::CancelCommandLine,
        ),
        (
            KeyCode::Char('e'),
            KeyModifiers::CONTROL,
            EditorCommand::LineEnd,
        ),
        (
            KeyCode::Char('a'),
            KeyModifiers::CONTROL,
            EditorCommand::LineHome,
        ),
        (
            KeyCode::Char('h'),
            KeyModifiers::CONTROL,
            EditorCommand::Backspace,
        ),
        (
            KeyCode::Char('d'),
            KeyModifiers::CONTROL,
            EditorCommand::Delete,
        ),
        (
            KeyCode::Char('c'),
            KeyModifiers::CONTROL,
            EditorCommand::Copy,
        ),
        (
            KeyCode::Char('x'),
            KeyModifiers::CONTROL,
            EditorCommand::Cut,
        ),
        (
            KeyCode::Char('k'),
            KeyModifiers::CONTROL,
            EditorCommand::CutToLineEnd,
        ),
        (
            KeyCode::Char('v'),
            KeyModifiers::CONTROL,
            EditorCommand::Paste,
        ),
        (
            KeyCode::Char('l'),
            KeyModifiers::CONTROL,
            EditorCommand::ToggleComment,
        ),
        (
            KeyCode::Char('w'),
            KeyModifiers::CONTROL,
            EditorCommand::NextCompletion,
        ),
        (KeyCode::Left, KeyModifiers::NONE, EditorCommand::MoveLeft),
        (KeyCode::Right, KeyModifiers::NONE, EditorCommand::MoveRight),
        (KeyCode::Up, KeyModifiers::NONE, EditorCommand::MoveUp),
        (KeyCode::Down, KeyModifiers::NONE, EditorCommand::MoveDown),
        (KeyCode::Tab, KeyModifiers::NONE, EditorCommand::Indent),
        (
            KeyCode::BackTab,
            KeyModifiers::SHIFT,
            EditorCommand::Unindent,
        ),
        (KeyCode::Tab, KeyModifiers::SHIFT, EditorCommand::Unindent),
        (
            KeyCode::Char('\t'),
            KeyModifiers::NONE,
            EditorCommand::Indent,
        ),
        (KeyCode::Home, KeyModifiers::NONE, EditorCommand::LineHome),
        (KeyCode::End, KeyModifiers::NONE, EditorCommand::LineEnd),
        (
            KeyCode::Backspace,
            KeyModifiers::NONE,
            EditorCommand::Backspace,
        ),
        (KeyCode::Delete, KeyModifiers::NONE, EditorCommand::Delete),
        (KeyCode::Enter, KeyModifiers::NONE, EditorCommand::Newline),
        (
            KeyCode::Char('あ'),
            KeyModifiers::NONE,
            EditorCommand::Insert("あ".into()),
        ),
    ];

    for (code, modifiers, expected) in cases {
        assert_eq!(
            Editor::command_for_key(KeyEvent::new(code, modifiers)),
            Some(expected)
        );
    }
    assert_eq!(
        Editor::command_for_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::CONTROL)),
        None
    );
    assert_eq!(
        Editor::command_for_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::CONTROL)),
        None
    );
    assert_eq!(
        Editor::command_for_key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL)),
        Some(EditorCommand::CutToLineEnd)
    );
}

#[test]
fn command_line_keys_resolve_to_editor_commands() {
    let cases = [
        (
            KeyCode::Enter,
            KeyModifiers::NONE,
            EditorCommand::ExecuteCommandLine,
        ),
        (
            KeyCode::Esc,
            KeyModifiers::NONE,
            EditorCommand::CancelCommandLine,
        ),
        (
            KeyCode::Backspace,
            KeyModifiers::NONE,
            EditorCommand::CommandInputBackspace,
        ),
        (
            KeyCode::Delete,
            KeyModifiers::NONE,
            EditorCommand::CommandInputDelete,
        ),
        (
            KeyCode::Char('d'),
            KeyModifiers::CONTROL,
            EditorCommand::CommandInputDelete,
        ),
        (
            KeyCode::Up,
            KeyModifiers::NONE,
            EditorCommand::CommandHistoryPrevious,
        ),
        (
            KeyCode::Down,
            KeyModifiers::NONE,
            EditorCommand::CommandHistoryNext,
        ),
        (
            KeyCode::Char('p'),
            KeyModifiers::CONTROL,
            EditorCommand::CommandHistoryPrevious,
        ),
        (
            KeyCode::Char('n'),
            KeyModifiers::CONTROL,
            EditorCommand::CommandHistoryNext,
        ),
        (
            KeyCode::Char('あ'),
            KeyModifiers::NONE,
            EditorCommand::CommandInput("あ".into()),
        ),
    ];

    for (code, modifiers, expected) in cases {
        assert_eq!(
            Editor::command_line_command_for_key(KeyEvent::new(code, modifiers)),
            Some(expected)
        );
    }
    assert_eq!(
        Editor::command_line_command_for_key(KeyEvent::new(
            KeyCode::Char('x'),
            KeyModifiers::CONTROL
        )),
        Some(EditorCommand::InputCut)
    );
    assert_eq!(
        Editor::command_line_command_for_key(KeyEvent::new(
            KeyCode::Char('v'),
            KeyModifiers::CONTROL
        )),
        Some(EditorCommand::InputPaste)
    );
    assert_eq!(
        Editor::command_line_command_for_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::CONTROL)),
        None
    );
}

#[test]
fn command_input_shift_arrows_select_and_replace() {
    let path = std::env::temp_dir().join(format!(
        "nana-command-input-selection-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "text\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.command_mode = true;
    editor.command.set_text("abc".to_owned());
    editor.command.home(false);
    editor
        .handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT))
        .unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT))
        .unwrap();
    assert_eq!(editor.command.selection(), Some((0, 2)));
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE))
        .unwrap();
    assert_eq!(editor.command.as_str(), "xc");
    editor.command.set_text("abc".to_owned());
    editor.command.home(false);
    editor
        .handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE))
        .unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::End, KeyModifiers::SHIFT))
        .unwrap();
    assert_eq!(editor.command.selection(), Some((1, 3)));
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE))
        .unwrap();
    assert_eq!(editor.command.as_str(), "ax");
    editor.save_as_input.set_text("abc".to_owned());
    editor.save_as_input.end(false);
    editor.save_as_prompt = true;
    editor
        .handle_key(KeyEvent::new(KeyCode::Home, KeyModifiers::SHIFT))
        .unwrap();
    assert_eq!(editor.save_as_input.selection(), Some((0, 3)));
    assert_eq!(editor.command.as_str(), "ax");
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE))
        .unwrap();
    assert_eq!(editor.save_as_input.as_str(), "x");
    fs::remove_file(path).unwrap();
}

#[test]
fn save_as_terminal_paste_edits_only_the_filename() {
    let (mut editor, _) = wrap_fixture("save-as-terminal-paste", "body", 40, 4);
    editor
        .execute_editor_command(EditorCommand::Insert("!".into()))
        .unwrap();
    editor.execute_editor_command(EditorCommand::Undo).unwrap();
    editor
        .execute_editor_command(EditorCommand::MacroRecord)
        .unwrap();
    editor.begin_conflict_save_as();
    editor.command.set_text("command draft".into());
    editor.save_as_input.set_text("type-仮".into());
    editor.save_as_input.move_by_grapheme(false, true);
    editor.save_as_completion = Some(CommandNameCompletion {
        candidates: vec!["type-仮".into()],
        current: "type-仮".into(),
        selected: Some(0),
    });

    for text in ["new\rname".into(), "a".repeat(LINE_BYTES)] {
        editor
            .execute_editor_command(EditorCommand::TerminalPaste(text))
            .unwrap();
        assert!(editor.command_error.take().is_some());
        assert_eq!(editor.save_as_input.as_str(), "type-仮");
        assert_eq!(editor.save_as_input.selection(), Some((5, "type-仮".len())));
        assert!(editor.save_as_completion.is_some());
    }
    editor
        .execute_editor_command(EditorCommand::TerminalPaste("本".into()))
        .unwrap();
    assert_eq!(editor.save_as_input.as_str(), "type-本");
    assert!(editor.save_as_input.selection().is_none());
    assert!(editor.save_as_completion.is_none());
    assert_eq!(editor.command.as_str(), "command draft");
    assert!(editor.macro_recording && editor.macro_pending.is_empty());
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "body"
    );
    assert!(!editor.dirty);
    assert!(editor.undo.is_empty());
    assert_eq!(editor.redo.len(), 1);
}

#[test]
fn terminal_paste_leaves_confirmations_and_language_picker_unchanged() {
    let path = std::env::temp_dir().join(format!("nana-modal-paste-{}.txt", std::process::id()));
    fs::write(&path, "body").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor
        .execute_editor_command(EditorCommand::Insert("!".into()))
        .unwrap();
    editor.execute_editor_command(EditorCommand::Quit).unwrap();
    editor
        .execute_editor_command(EditorCommand::TerminalPaste("y".into()))
        .unwrap();
    assert!(editor.quit_save_prompt);
    assert!(editor.command.is_empty());

    let escape = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
    editor.handle_key(escape).unwrap();
    fs::remove_file(path).unwrap();
    editor.execute_editor_command(EditorCommand::Save).unwrap();
    editor
        .execute_editor_command(EditorCommand::TerminalPaste("a".into()))
        .unwrap();
    assert!(editor.save_conflict_prompt.is_some());
    assert!(!editor.save_as_prompt);
    assert!(editor.command.is_empty());

    editor.handle_key(escape).unwrap();
    editor
        .execute_editor_command(EditorCommand::OpenCommandLine)
        .unwrap();
    editor.command.set_text("language-mode".into());
    editor
        .execute_editor_command(EditorCommand::ExecuteCommandLine)
        .unwrap();
    editor
        .execute_editor_command(EditorCommand::TerminalPaste("Rust".into()))
        .unwrap();
    assert!(editor.prompt_picker.as_ref().unwrap().query.is_empty());
    assert!(editor.command.is_empty());
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "!body"
    );
}

#[test]
fn mouse_drag_selects_text_in_command_and_search_fields() {
    let path = std::env::temp_dir().join(format!(
        "nana-input-mouse-selection-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "text\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    let size = ratatui::layout::Size {
        width: 80,
        height: 24,
    };

    editor.command_mode = true;
    editor.command.set_text("a界b".to_owned());
    editor
        .handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 1,
                row: 23,
                modifiers: KeyModifiers::NONE,
            },
            size,
        )
        .unwrap();
    editor
        .handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Drag(MouseButton::Left),
                column: 4,
                row: 23,
                modifiers: KeyModifiers::NONE,
            },
            size,
        )
        .unwrap();
    editor
        .handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Up(MouseButton::Left),
                column: 4,
                row: 23,
                modifiers: KeyModifiers::NONE,
            },
            size,
        )
        .unwrap();
    assert_eq!(editor.command.selection(), Some((0, 4)));

    editor.command_mode = false;
    editor.command.clear();
    editor
        .execute_editor_command(EditorCommand::StartSearch)
        .unwrap();
    editor
        .incremental_search
        .as_mut()
        .unwrap()
        .input
        .set_text("a界b".to_owned());
    editor
        .handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 9,
                row: 23,
                modifiers: KeyModifiers::NONE,
            },
            size,
        )
        .unwrap();
    editor
        .handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Drag(MouseButton::Left),
                column: 12,
                row: 23,
                modifiers: KeyModifiers::NONE,
            },
            size,
        )
        .unwrap();
    assert_eq!(
        editor
            .incremental_search
            .as_ref()
            .unwrap()
            .input
            .selection(),
        Some((0, 4))
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn multi_cursor_global_command_is_rejected_without_losing_cursors() {
    let path = std::env::temp_dir().join(format!(
        "nana-multi-cursor-reject-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "a\nb\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(2).unwrap()));
    editor
        .execute_editor_command(EditorCommand::StartSearch)
        .unwrap();
    assert_eq!(editor.cursor, 0);
    assert_eq!(editor.additional_cursors[0].position.offset, 2);
    assert!(
        editor
            .command_error
            .as_ref()
            .unwrap()
            .0
            .contains("unavailable")
    );
    fs::remove_file(path).unwrap();
}
