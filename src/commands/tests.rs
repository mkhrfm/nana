use super::*;

#[test]
fn replace_commands_parse_literal_and_regex_modes() {
    assert_eq!(
        parse_command_line("replace 'a+b' 'x y'", false).unwrap(),
        EditorCommand::Replace(ReplaceMode::Literal, "a+b".into(), "x y".into())
    );
    assert_eq!(
        parse_command_line("replace-regex '(?P<n>\\d+)' '${n}'", false).unwrap(),
        EditorCommand::Replace(ReplaceMode::Regex, r"(?P<n>\d+)".into(), "${n}".into())
    );
    assert!(parse_command_line("replace literal x y", false).is_err());
    assert!(parse_command_line("replace-regex x", false).is_err());
}

#[test]
fn editor_keybinding_operations_parse_as_commands() {
    let commands = [
        ("quit", EditorCommand::Quit),
        ("save", EditorCommand::Save),
        ("undo", EditorCommand::Undo),
        ("redo", EditorCommand::Redo),
        ("start-search", EditorCommand::StartSearch),
        ("move-left", EditorCommand::MoveLeft),
        ("move-right", EditorCommand::MoveRight),
        ("move-up", EditorCommand::MoveUp),
        ("move-down", EditorCommand::MoveDown),
        ("page-up", EditorCommand::PageUp),
        ("page-down", EditorCommand::PageDown),
        ("line-home", EditorCommand::LineHome),
        ("line-end", EditorCommand::LineEnd),
        ("file-start", EditorCommand::FileStart),
        ("file-end", EditorCommand::FileEnd),
        ("indent", EditorCommand::Indent),
        ("unindent", EditorCommand::Unindent),
        ("backspace", EditorCommand::Backspace),
        ("delete", EditorCommand::Delete),
        ("newline", EditorCommand::Newline),
        ("copy", EditorCommand::CopyDocument),
        ("cut", EditorCommand::Cut),
        ("cut-to-line-end", EditorCommand::CutToLineEnd),
        ("paste", EditorCommand::Paste),
        ("toggle-comment", EditorCommand::ToggleComment),
    ];
    for (input, expected) in commands {
        assert_eq!(
            parse_command_line(input, false).unwrap(),
            expected,
            "{input}"
        );
    }
    for excluded in ["open-command-line", "next-completion", "cancel"] {
        assert!(parse_command_line(excluded, false).is_err(), "{excluded}");
    }
}

#[test]
fn language_mode_command_accepts_canonical_names_and_command_aliases() {
    for (name, mode) in [
        ("typescript", LanguageMode::TypeScript),
        ("js", LanguageMode::JavaScript),
        ("objc", LanguageMode::ObjectiveC),
        ("objc++", LanguageMode::ObjectiveCpp),
    ] {
        assert_eq!(
            parse_command_line(&format!("language-mode {name}"), false).unwrap(),
            EditorCommand::SetLanguageMode(mode),
            "{name}"
        );
    }
    assert_eq!(
        parse_command_line("language-mode tsx", false).unwrap_err(),
        "language-mode: unknown mode (run language-mode without an argument to choose)"
    );
}

#[test]
fn command_parser_checks_types_and_applies_boolean_defaults() {
    assert_eq!(
        parse_command_line("last-key", false).unwrap(),
        EditorCommand::ToggleLastKeyDisplay
    );
    assert_eq!(
        parse_command_line("syntax-info", false).unwrap(),
        EditorCommand::ToggleSyntaxInfo
    );
    assert_eq!(
        parse_command_line("syntax-info true", false).unwrap(),
        EditorCommand::SetSyntaxInfo(true)
    );
    assert_eq!(
        parse_command_line("syntax-info false", false).unwrap(),
        EditorCommand::SetSyntaxInfo(false)
    );
    assert!(parse_command_line("syntax-info yes", false).is_err());
    assert!(parse_command_line("syntax-info true extra", false).is_err());
    assert!(parse_command_line("last-key true", false).is_err());
    assert_eq!(
        parse_command_line("file-start", false).unwrap(),
        EditorCommand::FileStart
    );
    assert_eq!(
        parse_command_line("file-end", false).unwrap(),
        EditorCommand::FileEnd
    );
    assert!(parse_command_line("file-start extra", false).is_err());
    assert_eq!(
        parse_command_line("goto-line 12", false).unwrap(),
        EditorCommand::GoToLine(12)
    );
    assert!(parse_command_line("goto-line 0", false).is_err());
    assert!(parse_command_line("goto-line nope", false).is_err());
    assert!(parse_command_line("goto-line 1 extra", false).is_err());
    assert_eq!(
        parse_command_line("line-number true", false).unwrap(),
        EditorCommand::SetLineNumber(true)
    );
    assert_eq!(
        parse_command_line("line-number false", true).unwrap(),
        EditorCommand::SetLineNumber(false)
    );
    assert_eq!(
        parse_command_line("line-number", false).unwrap(),
        EditorCommand::SetLineNumber(true)
    );
    assert_eq!(
        parse_command_line("line-number toggle", true).unwrap(),
        EditorCommand::SetLineNumber(false)
    );
    assert!(parse_command_line("line-number yes", false).is_err());
    assert!(parse_command_line("line-number true extra", false).is_err());
    assert_eq!(
        parse_command_line("set-indent tab 4", false).unwrap(),
        EditorCommand::SetIndent("tab".into(), 4)
    );
    assert!(parse_command_line("set-indent spaces 4", false).is_err());
    assert!(parse_command_line("set-indent space 0", false).is_err());
}

#[test]
fn configured_alias_expands_for_command_input_and_rejects_cycles() {
    let aliases = vec![("jump-top".to_owned(), "file-start".to_owned())];
    assert_eq!(
        parse_command_line_with_aliases("jump-top", false, &aliases, 0).unwrap(),
        EditorCommand::FileStart
    );
    let cyclic = vec![("loop".to_owned(), "loop".to_owned())];
    assert!(
        parse_command_line_with_aliases("loop", false, &cyclic, 0)
            .unwrap_err()
            .contains("32 levels")
    );
}

#[test]
fn command_parser_preserves_quoted_string_arguments() {
    assert_eq!(
        parse_command_line("search", false).unwrap(),
        EditorCommand::StartSearch
    );
    assert!(parse_command_line("search extra", false).is_err());
    assert_eq!(
        parse_command_line("insert-text 'hello world'", false).unwrap(),
        EditorCommand::InsertText("hello world".to_owned())
    );
    assert_eq!(
        parse_command_line("insert-text 'it\\'s ready'", false).unwrap(),
        EditorCommand::InsertText("it's ready".to_owned())
    );
    assert_eq!(
        parse_command_line("insert-text \"\\ta bc\"", false).unwrap(),
        EditorCommand::InsertText("\ta bc".to_owned())
    );
    assert_eq!(
        parse_command_line("insert-text '\\sa bc'", false).unwrap(),
        EditorCommand::InsertText("\\sa bc".to_owned())
    );
    assert_eq!(
        parse_command_line("insert-text \"line\\n\\t\\\\\\\"\"", false).unwrap(),
        EditorCommand::InsertText("line\n\t\\\"".to_owned())
    );
    assert!(parse_command_line("insert-text 'unfinished", false).is_err());
    assert!(parse_command_line("insert-text \"unfinished", false).is_err());
    assert_eq!(
        parse_command_line("macro-play", false).unwrap(),
        EditorCommand::MacroPlay(1)
    );
    assert_eq!(
        parse_command_line("macro-play 4", false).unwrap(),
        EditorCommand::MacroPlay(4)
    );
    assert!(parse_command_line("macro-play 0", false).is_err());
    assert!(parse_command_line("macro-play 1001", false).is_err());
}
