use super::*;

fn select(editor: &mut Editor, start: usize, end: usize) {
    editor.selection = Some(editor.position_at(start).unwrap());
    editor
        .set_position(editor.position_at(end).unwrap())
        .unwrap();
}

fn surround_editor(name: &str, source: &str) -> (Editor, PathBuf) {
    let path =
        std::env::temp_dir().join(format!("nana-surround-{name}-{}.txt", std::process::id()));
    fs::write(&path, source).unwrap();
    (Editor::open(path.clone()).unwrap(), path)
}

fn text(editor: &Editor) -> String {
    editor.document.text(0..editor.document.len()).unwrap()
}

fn type_character(editor: &mut Editor, character: &str) {
    editor
        .execute_editor_command(EditorCommand::Insert(character.to_owned()))
        .unwrap();
}

#[test]
fn built_in_pairs_surround_from_opening_and_closing_triggers_and_undo() {
    let (mut editor, path) = surround_editor("built-in", "abc def");
    select(&mut editor, 0, 3);
    type_character(&mut editor, ")");
    assert_eq!(text(&editor), "(abc) def");
    editor.undo_edit().unwrap();
    assert_eq!(text(&editor), "abc def");
    select(&mut editor, 4, 7);
    type_character(&mut editor, "'");
    assert_eq!(text(&editor), "abc 'def'");
    fs::remove_file(path).unwrap();
}

#[test]
fn built_in_quotes_escape_existing_quote_and_backslash_characters() {
    let (mut editor, path) = surround_editor("quote-escape", "a\"b\\c a'b\\c");
    select(&mut editor, 0, 5);
    type_character(&mut editor, "\"");
    assert_eq!(text(&editor), "\"a\\\"b\\\\c\" a'b\\c");
    editor.undo_edit().unwrap();
    select(&mut editor, 6, 11);
    type_character(&mut editor, "'");
    assert_eq!(text(&editor), "a\"b\\c 'a\\'b\\\\c'");
    fs::remove_file(path).unwrap();
}

#[test]
fn custom_multi_character_pair_escapes_escape_and_delimiters() {
    let (mut editor, path) = surround_editor("custom", "a\\bBEGINxEND");
    let settings = Settings::parse(
        "[[settings.common.surround-pairs]]\ntriggers = ['x', 'y']\nstart = 'BEGIN'\nend = 'END'\nescape = \"\\\\\"\n",
        "test.toml",
    )
    .unwrap();
    editor.apply_settings(&settings);
    select(&mut editor, 0, 12);
    type_character(&mut editor, "y");
    assert_eq!(text(&editor), "BEGINa\\\\b\\BEGINx\\ENDEND");
    editor.undo_edit().unwrap();
    assert_eq!(text(&editor), "a\\bBEGINxEND");
    fs::remove_file(path).unwrap();
}

#[test]
fn rectangle_surrounds_nonempty_rows_preserving_newlines_and_short_lines() {
    let (mut editor, path) = surround_editor("rectangle", "abcd\n\nwxyz\n");
    select(&mut editor, 1, 3);
    let second_start = editor.document.next_line(5).unwrap().unwrap();
    editor.additional_cursors.push(AdditionalCursor {
        position: editor.position_at(second_start + 3).unwrap(),
        anchor: Some(editor.position_at(second_start + 1).unwrap()),
        goal: None,
    });
    type_character(&mut editor, "(");
    assert_eq!(text(&editor), "a(bc)d\n\nw(xy)z\n");
    editor.undo_edit().unwrap();
    assert_eq!(text(&editor), "abcd\n\nwxyz\n");
    fs::remove_file(path).unwrap();
}

#[test]
fn overlapping_surround_ranges_report_error_without_editing() {
    let (mut editor, path) = surround_editor("overlap", "abcdef");
    select(&mut editor, 0, 3);
    editor.additional_cursors.push(AdditionalCursor {
        position: editor.position_at(5).unwrap(),
        anchor: Some(editor.position_at(2).unwrap()),
        goal: None,
    });
    type_character(&mut editor, "(");
    assert_eq!(text(&editor), "abcdef");
    assert!(editor.command_error.is_some());
    assert!(!editor.dirty);
    fs::remove_file(path).unwrap();
}

#[test]
fn disabled_or_empty_selection_keeps_normal_character_insertion() {
    let (mut editor, path) = surround_editor("disabled", "abc");
    let settings = Settings::parse(
        "[settings.common]\nsurround-selection = false\n",
        "test.toml",
    )
    .unwrap();
    editor.apply_settings(&settings);
    select(&mut editor, 0, 3);
    type_character(&mut editor, "(");
    assert_eq!(text(&editor), "(");
    fs::remove_file(path).unwrap();
}

#[test]
fn empty_selection_uses_normal_trigger_insertion() {
    let (mut editor, path) = surround_editor("empty", "abc");
    editor.set_position(editor.position_at(1).unwrap()).unwrap();
    type_character(&mut editor, "(");
    assert_eq!(text(&editor), "a(bc");
    fs::remove_file(path).unwrap();
}
