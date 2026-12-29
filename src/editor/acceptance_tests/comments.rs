use super::*;

fn fixture(name: &str, mode: LanguageMode, source: &str) -> (Editor, PathBuf) {
    let name = name.replace('/', "_");
    let path =
        std::env::temp_dir().join(format!("nana-comments-{name}-{}.txt", std::process::id()));
    fs::write(&path, source).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor
        .execute_editor_command(EditorCommand::SetLanguageMode(mode))
        .unwrap();
    (editor, path)
}

fn text(editor: &Editor) -> String {
    editor.document.text(0..editor.document.len()).unwrap()
}

fn select(editor: &mut Editor, anchor: usize, cursor: usize) {
    editor.selection = Some(editor.position_at(anchor).unwrap());
    editor
        .set_position(editor.position_at(cursor).unwrap())
        .unwrap();
}

fn extra(editor: &mut Editor, anchor: usize, cursor: usize) {
    editor.additional_cursors.push(AdditionalCursor {
        position: editor.position_at(cursor).unwrap(),
        anchor: Some(editor.position_at(anchor).unwrap()),
        goal: None,
    });
}

fn toggle(editor: &mut Editor) {
    editor
        .execute_editor_command(EditorCommand::ToggleComment)
        .unwrap();
}

#[test]
fn every_line_comment_mode_edits_and_undoes_unicode() {
    let groups: &[(&str, &[LanguageMode])] = &[
        (
            "//",
            &[
                LanguageMode::Rust,
                LanguageMode::Go,
                LanguageMode::TypeScript,
                LanguageMode::TypeScriptReact,
                LanguageMode::Swift,
                LanguageMode::Zig,
                LanguageMode::Scss,
                LanguageMode::CSharp,
                LanguageMode::Cpp,
                LanguageMode::C,
                LanguageMode::JavaScript,
                LanguageMode::Java,
                LanguageMode::ObjectiveCpp,
                LanguageMode::ObjectiveC,
                LanguageMode::Php,
            ],
        ),
        (
            "#",
            &[
                LanguageMode::Python,
                LanguageMode::Makefile,
                LanguageMode::SshConfig,
                LanguageMode::Toml,
                LanguageMode::Hcl,
                LanguageMode::Dockerfile,
                LanguageMode::PowerShell,
                LanguageMode::GitIgnore,
                LanguageMode::CMake,
                LanguageMode::Ruby,
                LanguageMode::Yaml,
                LanguageMode::Bash,
            ],
        ),
        ("--", &[LanguageMode::Lua, LanguageMode::Sql]),
        (";", &[LanguageMode::Lisp]),
        (";;", &[LanguageMode::Wat]),
        ("REM", &[LanguageMode::BatchFile]),
    ];
    for (prefix, modes) in groups {
        for mode in *modes {
            let original = "\t日本語";
            let (mut editor, path) = fixture(&format!("line-{mode:?}"), *mode, original);
            toggle(&mut editor);
            assert_eq!(text(&editor), format!("\t{prefix} 日本語"), "{mode:?}");
            editor.execute_editor_command(EditorCommand::Undo).unwrap();
            assert_eq!(text(&editor), original);
            editor.execute_editor_command(EditorCommand::Redo).unwrap();
            toggle(&mut editor);
            assert_eq!(text(&editor), original);
            fs::remove_file(path).unwrap();
        }
    }
}

#[test]
fn unsupported_modes_are_unchanged() {
    for mode in [LanguageMode::Text, LanguageMode::Json, LanguageMode::Diff] {
        let (mut editor, path) = fixture(&format!("unsupported-{mode:?}"), mode, "hello\n");
        let revision = editor.document.revision();
        toggle(&mut editor);
        assert_eq!(text(&editor), "hello\n");
        assert_eq!(editor.document.revision(), revision);
        assert!(editor.undo.is_empty());
        assert!(!editor.dirty);
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn batch_comment_recognition_requires_a_complete_case_insensitive_word() {
    for (name, original, expected) in [
        ("lower", "rem hello", "hello"),
        ("mixed", "rEm hello", "hello"),
        ("bare", "REM", ""),
        ("word", "remember", "REM remember"),
        ("near", "rEX hello", "REM rEX hello"),
    ] {
        let (mut editor, path) = fixture(name, LanguageMode::BatchFile, original);
        toggle(&mut editor);
        assert_eq!(text(&editor), expected);
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn line_comment_mixed_selection_excludes_next_line_and_preserves_crlf() {
    let (mut editor, path) = fixture(
        "mixed-lines",
        LanguageMode::Lua,
        "-- one\r\n\ttwo\r\nthree\r\n",
    );
    select(&mut editor, 0, "-- one\r\n\ttwo\r\n".len());
    toggle(&mut editor);
    assert_eq!(text(&editor), "-- one\r\n\t-- two\r\nthree\r\n");
    select(&mut editor, 0, "-- one\r\n\t-- two\r\n".len());
    toggle(&mut editor);
    assert_eq!(text(&editor), "one\r\n\ttwo\r\nthree\r\n");
    fs::remove_file(path).unwrap();
}

#[test]
fn block_comments_wrap_exact_multiline_selection_and_preserve_direction() {
    for (mode, open, close) in [
        (LanguageMode::Css, "/*", "*/"),
        (LanguageMode::Html, "<!--", "-->"),
        (LanguageMode::Xml, "<!--", "-->"),
        (LanguageMode::MultiMarkdown, "<!--", "-->"),
    ] {
        for reversed in [false, true] {
            let source = "before 日本\r\n語 after";
            let start = "before ".len();
            let end = "before 日本\r\n語".len();
            let (mut editor, path) = fixture(&format!("block-{mode:?}-{reversed}"), mode, source);
            let (anchor, cursor) = if reversed { (end, start) } else { (start, end) };
            select(&mut editor, anchor, cursor);
            toggle(&mut editor);
            let commented = format!("before {open} 日本\r\n語 {close} after");
            assert_eq!(text(&editor), commented);
            assert_eq!(editor.cursor < editor.selection.unwrap().offset, reversed);
            editor.execute_editor_command(EditorCommand::Undo).unwrap();
            assert_eq!(text(&editor), source);
            assert_eq!(editor.cursor, cursor);
            assert_eq!(editor.selection.unwrap().offset, anchor);
            editor.execute_editor_command(EditorCommand::Redo).unwrap();
            assert_eq!(text(&editor), commented);
            toggle(&mut editor);
            assert_eq!(text(&editor), source);
            fs::remove_file(path).unwrap();
        }
    }
}

#[test]
fn block_comments_without_selection_preserve_indent_whitespace_and_newlines() {
    for (name, source, expected) in [
        ("space", "\t日本  \r\n", "\t/* 日本 */  \r\n"),
        ("empty", "", "/*  */"),
        ("blank", "  \n", "  /*  */\n"),
        ("unterminated", "x", "/* x */"),
    ] {
        let (mut editor, path) = fixture(name, LanguageMode::Css, source);
        toggle(&mut editor);
        assert_eq!(text(&editor), expected);
        toggle(&mut editor);
        assert_eq!(text(&editor), source);
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn adjacent_block_selections_are_independent_and_undo_as_one_operation() {
    let (mut editor, path) = fixture("adjacent", LanguageMode::Css, "abcd");
    select(&mut editor, 0, 2);
    extra(&mut editor, 4, 2);
    toggle(&mut editor);
    assert_eq!(text(&editor), "/* ab *//* cd */");
    assert_eq!(editor.additional_cursors.len(), 1);
    editor.execute_editor_command(EditorCommand::Undo).unwrap();
    assert_eq!(text(&editor), "abcd");
    editor.execute_editor_command(EditorCommand::Redo).unwrap();
    toggle(&mut editor);
    assert_eq!(text(&editor), "abcd");
    fs::remove_file(path).unwrap();
}

#[test]
fn overlapping_selections_reject_every_edit_and_preserve_redo() {
    for mode in [LanguageMode::Css, LanguageMode::Python] {
        for (name, first, second) in [
            ("partial", (0, 3), (2, 5)),
            ("same", (0, 3), (0, 3)),
            ("contained", (0, 5), (2, 3)),
            ("reversed", (3, 0), (5, 2)),
        ] {
            let (mut editor, path) = fixture(&format!("overlap-{mode:?}-{name}"), mode, "abcdef");
            editor
                .execute_editor_command(EditorCommand::Insert("!".into()))
                .unwrap();
            editor.execute_editor_command(EditorCommand::Undo).unwrap();
            select(&mut editor, first.0, first.1);
            extra(&mut editor, second.0, second.1);
            let revision = editor.document.revision();
            let cursor = editor.cursor;
            let anchor = editor.selection.unwrap().offset;
            toggle(&mut editor);
            assert_eq!(text(&editor), "abcdef");
            assert_eq!(editor.document.revision(), revision);
            assert_eq!(editor.cursor, cursor);
            assert_eq!(editor.selection.unwrap().offset, anchor);
            assert_eq!(editor.additional_cursors[0].position.offset, second.1);
            assert_eq!(
                editor.additional_cursors[0].anchor.unwrap().offset,
                second.0
            );
            assert!(editor.undo.is_empty());
            assert_eq!(editor.redo.len(), 1);
            assert!(!editor.dirty);
            assert!(
                editor
                    .command_error
                    .as_ref()
                    .unwrap()
                    .0
                    .contains("Overlapping")
            );
            fs::remove_file(path).unwrap();
        }
    }
}

#[test]
fn unsafe_delimiters_reject_all_ranges_without_changing_history() {
    for (case, (mode, source)) in [
        (LanguageMode::Css, "ok\n*/ bad"),
        (LanguageMode::Css, "ok\n/* bad"),
        (LanguageMode::Xml, "ok\na--b"),
        (LanguageMode::Html, "ok\n--> bad"),
        (LanguageMode::MultiMarkdown, "ok\n<!-- bad"),
    ]
    .into_iter()
    .enumerate()
    {
        let (mut editor, path) = fixture(&format!("unsafe-{mode:?}-{case}"), mode, source);
        select(&mut editor, 0, 2);
        extra(&mut editor, 3, source.len());
        let revision = editor.document.revision();
        toggle(&mut editor);
        assert_eq!(text(&editor), source);
        assert_eq!(editor.document.revision(), revision);
        assert_eq!(editor.cursor, 2);
        assert_eq!(editor.selection.unwrap().offset, 0);
        assert!(editor.undo.is_empty());
        assert!(!editor.dirty);
        assert!(editor.command_error.is_some());
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn disjoint_line_selections_on_the_same_row_comment_it_once() {
    let (mut editor, path) = fixture("same-row", LanguageMode::Sql, "abcdef\n");
    select(&mut editor, 0, 2);
    extra(&mut editor, 3, 5);
    toggle(&mut editor);
    assert_eq!(text(&editor), "-- abcdef\n");
    editor.execute_editor_command(EditorCommand::Undo).unwrap();
    assert_eq!(text(&editor), "abcdef\n");
    fs::remove_file(path).unwrap();
}

#[test]
fn mixed_block_ranges_only_wrap_the_uncommented_range_then_unwrap_together() {
    let (mut editor, path) = fixture("mixed-blocks", LanguageMode::Css, "/* one */ two");
    select(&mut editor, 0, 9);
    extra(&mut editor, 10, 13);
    toggle(&mut editor);
    assert_eq!(text(&editor), "/* one */ /* two */");
    toggle(&mut editor);
    assert_eq!(text(&editor), "one two");
    fs::remove_file(path).unwrap();
}

#[test]
fn block_selection_including_a_newline_is_wrapped_exactly() {
    let (mut editor, path) = fixture("selected-newline", LanguageMode::Css, "one\ntwo\n");
    select(&mut editor, 0, 4);
    toggle(&mut editor);
    assert_eq!(text(&editor), "/* one\n */two\n");
    toggle(&mut editor);
    assert_eq!(text(&editor), "one\ntwo\n");
    fs::remove_file(path).unwrap();
}

#[test]
fn unselected_block_cursor_conflicting_with_a_selected_range_is_rejected() {
    let (mut editor, path) = fixture("cursor-collision", LanguageMode::Css, "abcdef");
    select(&mut editor, 0, 2);
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(4).unwrap()));
    toggle(&mut editor);
    assert_eq!(text(&editor), "abcdef");
    assert_eq!(editor.additional_cursors.len(), 1);
    assert!(editor.command_error.is_some());
    assert!(editor.undo.is_empty());
    fs::remove_file(path).unwrap();
}

#[test]
fn block_delimiter_crossing_a_document_page_is_rejected() {
    let source = format!("{}*/tail", "x".repeat(document::PAGE_BYTES - 1));
    let (mut editor, path) = fixture("page-boundary", LanguageMode::Css, &source);
    select(&mut editor, 0, source.len());
    toggle(&mut editor);
    assert_eq!(text(&editor), source);
    assert!(editor.command_error.is_some());
    assert!(editor.undo.is_empty());
    fs::remove_file(path).unwrap();
}
