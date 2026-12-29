use super::*;

mod bracket_matches;
mod selection_matches;
mod wide_cells;

#[test]
fn wrap_edits_keep_the_viewport_until_the_cursor_leaves_it() {
    let source = (0..30)
        .map(|i| format!("row{i:02} text\n"))
        .collect::<String>();
    let (mut editor, mut terminal) = wrap_fixture("edit-anchor", &source, 20, 8);
    for _ in 0..3 {
        editor.move_vertical(true).unwrap();
    }
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    editor.insert("日").unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(buffer_line(&terminal, 0).trim_end(), "row00 text");
    assert_eq!(terminal.get_cursor_position().unwrap().y, 3);
    editor.backspace().unwrap();
    editor.insert_newline().unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(buffer_line(&terminal, 0).trim_end(), "row00 text");
    assert_eq!(terminal.get_cursor_position().unwrap().y, 4);

    let (mut editor, mut terminal) = wrap_fixture("continuation-anchor", &"a".repeat(200), 10, 6);
    for _ in 0..8 {
        editor.move_vertical(true).unwrap();
    }
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    editor.move_vertical(false).unwrap();
    editor.move_vertical(false).unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    let top = editor.wrap.top.unwrap().offset;
    assert_eq!(terminal.get_cursor_position().unwrap().y, 2);
    editor.insert("!").unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(editor.wrap.top.unwrap().offset, top);
    assert_eq!(terminal.get_cursor_position().unwrap().y, 2);
    // Replacing a selection that contains the old anchor must not reuse it.
    editor.selection = Some(TextPosition {
        offset: 0,
        row: 0,
        col: 0,
    });
    editor.insert("new").unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(editor.wrap.top.unwrap().offset, 0);
    assert_eq!(terminal.get_cursor_position().unwrap().y, 0);
    // Inserting at a scrolled top also retains its screen row.
    let (mut editor, mut terminal) = wrap_fixture("top-anchor", &"a".repeat(200), 10, 6);
    for _ in 0..8 {
        editor.move_vertical(true).unwrap();
    }
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    for _ in 0..4 {
        editor.move_vertical(false).unwrap();
    }
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(terminal.get_cursor_position().unwrap().y, 0);
    // This combines with the previous row's final glyph, changing the old
    // anchor boundary. The new anchor must be a real visual row start.
    editor.insert("\u{301}").unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(terminal.get_cursor_position().unwrap().y, 0);
    assert_eq!(editor.wrap.top.unwrap().offset, 42);
    editor.clipboard.write_all(b"paste").unwrap();
    editor.paste().unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(terminal.get_cursor_position().unwrap().y, 0);
    // A CR + inserted LF merges into one grapheme across a document row.
    let (mut editor, mut terminal) = wrap_fixture("crlf-anchor", "a\rb\n", 2, 5);
    editor.move_right().unwrap();
    editor.move_right().unwrap();
    let top = editor
        .wrap
        .locate(&editor.document, editor.position(), editor.line_start)
        .unwrap();
    editor.wrap.top = Some(top);
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    editor.insert("\n").unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(editor.wrap.top.unwrap().row, 1);
    assert_eq!(terminal.get_cursor_position().unwrap().y, 0);
    editor.move_vertical(false).unwrap();
    assert_eq!(editor.row, 0);
    // Only overflow below the viewport scrolls during an edit.
    let (mut editor, mut terminal) = wrap_fixture("bottom-anchor", &source, 20, 8);
    for _ in 0..6 {
        editor.move_vertical(true).unwrap();
    }
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    editor.insert_newline().unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(buffer_line(&terminal, 0).trim_end(), "row01 text");
    assert_eq!(terminal.get_cursor_position().unwrap().y, 6);
}
#[test]
fn syntect_editor_colors_reach_body_selection_gutter_and_cursor_line() {
    use ratatui::{Terminal, backend::TestBackend};
    let path = std::env::temp_dir().join(format!("nana-theme-colors-{}.rs", std::process::id()));
    fs::write(&path, "fn x() {}\nlet y = 1;\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.settings.common.selection_style = Some(crate::config::SelectionStyle::Theme);
    let theme = editor.syntax_theme.as_mut().unwrap();
    theme.settings.background = Some(syntect::highlighting::Color {
        r: 16,
        g: 17,
        b: 18,
        a: 255,
    });
    theme.settings.foreground = Some(syntect::highlighting::Color {
        r: 240,
        g: 241,
        b: 242,
        a: 255,
    });
    theme.settings.selection = Some(syntect::highlighting::Color {
        r: 32,
        g: 33,
        b: 34,
        a: 255,
    });
    theme.settings.selection_foreground = Some(syntect::highlighting::Color {
        r: 48,
        g: 49,
        b: 50,
        a: 255,
    });
    theme.settings.line_highlight = Some(syntect::highlighting::Color {
        r: 64,
        g: 65,
        b: 66,
        a: 255,
    });
    theme.settings.caret = Some(syntect::highlighting::Color {
        r: 80,
        g: 81,
        b: 82,
        a: 255,
    });
    theme.settings.gutter = Some(syntect::highlighting::Color {
        r: 96,
        g: 97,
        b: 98,
        a: 255,
    });
    theme.settings.gutter_foreground = Some(syntect::highlighting::Color {
        r: 112,
        g: 113,
        b: 114,
        a: 255,
    });
    editor
        .execute_editor_command(EditorCommand::SetLineNumber(true))
        .unwrap();
    editor.selection = Some(TextPosition {
        offset: 2,
        row: 0,
        col: 2,
    });
    let mut terminal = Terminal::new(TestBackend::new(32, 4)).unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();

    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(0, 0)].bg, Color::Rgb(96, 97, 98));
    assert_eq!(buffer[(0, 0)].fg, Color::Rgb(112, 113, 114));
    assert_eq!(buffer[(1, 0)].bg, Color::Rgb(96, 97, 98));
    assert_eq!(buffer[(2, 1)].bg, Color::Rgb(16, 17, 18));
    assert_eq!(buffer[(3, 0)].bg, Color::Rgb(80, 81, 82));
    assert_eq!(buffer[(4, 0)].bg, Color::Rgb(32, 33, 34));
    assert_eq!(buffer[(4, 0)].fg, Color::Rgb(48, 49, 50));
    assert_eq!(buffer[(4, 1)].bg, Color::Rgb(16, 17, 18));

    editor
        .execute_editor_command(EditorCommand::SetWrap(true))
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(0, 0)].bg, Color::Rgb(96, 97, 98));
    assert_eq!(buffer[(1, 0)].bg, Color::Rgb(96, 97, 98));
    assert_eq!(buffer[(2, 1)].bg, Color::Rgb(16, 17, 18));
    assert_eq!(buffer[(3, 0)].bg, Color::Rgb(80, 81, 82));
    assert_eq!(buffer[(4, 0)].bg, Color::Rgb(32, 33, 34));
    fs::remove_file(path).unwrap();
}

#[test]
fn syntect_theme_background_applies_to_plain_text_documents() {
    use ratatui::{Terminal, backend::TestBackend};
    let path = std::env::temp_dir().join(format!("nana-theme-plain-{}.txt", std::process::id()));
    fs::write(&path, "plain text\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    assert!(editor.syntax_set.is_none());
    editor.syntax_theme.as_mut().unwrap().settings.background =
        Some(syntect::highlighting::Color {
            r: 21,
            g: 22,
            b: 23,
            a: 255,
        });
    editor.show_line_numbers = false;
    let mut terminal = Terminal::new(TestBackend::new(24, 4)).unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(
        terminal.backend().buffer()[(1, 1)].bg,
        Color::Rgb(21, 22, 23)
    );
    fs::remove_file(path).unwrap();
}
#[test]
fn toml_table_context_is_rendered_above_the_viewport() {
    use ratatui::{Terminal, backend::TestBackend};
    let source = "[package]\nname = \"nana\"\nversion = \"0.1\"\nauthors = []\nedition = \"2024\"\ndescription = \"editor\"\nlicense = \"MIT\"\nreadme = \"README.md\"\n[package.metadata]\nkey = \"value\"\n";
    let path = std::env::temp_dir().join(format!(
        "nana-sticky-toml-render-{}.toml",
        std::process::id()
    ));
    fs::write(&path, source).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.show_line_numbers = false;
    editor.top_offset = source.find("key =").unwrap();
    editor.top_row = 9;
    editor.mouse_scrolled = true;
    let mut terminal = Terminal::new(TestBackend::new(40, 7)).unwrap();

    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();

    assert_eq!(editor.sticky_visible_rows, 2);
    assert!(buffer_line(&terminal, 0).starts_with("[package]"));
    assert!(buffer_line(&terminal, 1).starts_with("[package.metadata]"));
    fs::remove_file(path).unwrap();
}

#[test]
fn unwrapped_viewport_stays_put_while_any_cursor_is_visible() {
    let path = std::env::temp_dir().join(format!(
        "nana-multi-cursor-scroll-{}.txt",
        std::process::id()
    ));
    fs::write(
        &path,
        (0..12)
            .map(|row| format!("row{row:02}\n"))
            .collect::<String>(),
    )
    .unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.set_position(editor.position_at(0).unwrap()).unwrap();
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(12).unwrap()));
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(20, 4)).unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();

    editor
        .execute_editor_command(EditorCommand::MoveDown)
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();

    assert_eq!(editor.row, 1);
    assert_eq!(editor.additional_cursors[0].position.row, 3);
    assert_eq!(editor.top_row, 0);
    assert!(buffer_line(&terminal, 2).starts_with("row02"));

    editor
        .execute_editor_command(EditorCommand::MoveUp)
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(editor.top_row, 0);
    assert!(buffer_line(&terminal, 0).starts_with("row00"));
    fs::remove_file(path).unwrap();
}

#[test]
fn wrapped_viewport_stays_put_while_any_cursor_is_visible() {
    let source = (0..12)
        .map(|row| format!("row{row:02}\n"))
        .collect::<String>();
    let (mut editor, mut terminal) = wrap_fixture("multi-cursor-scroll", &source, 20, 4);
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(12).unwrap()));

    editor
        .execute_editor_command(EditorCommand::MoveDown)
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();

    assert_eq!(editor.row, 1);
    assert_eq!(editor.additional_cursors[0].position.row, 3);
    assert_eq!(editor.wrap.top.unwrap().row, 0);
    assert!(buffer_line(&terminal, 2).starts_with("row02"));

    editor
        .execute_editor_command(EditorCommand::MoveUp)
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(editor.wrap.top.unwrap().row, 0);
    assert!(buffer_line(&terminal, 0).starts_with("row00"));
}

#[test]
fn unwrapped_viewport_scrolls_to_the_nearest_cursor_when_all_are_offscreen() {
    let source = (0..12)
        .map(|row| format!("row{row:02}\n"))
        .collect::<String>();
    let path = std::env::temp_dir().join(format!(
        "nana-multi-cursor-nearest-{}.txt",
        std::process::id()
    ));
    fs::write(&path, source).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor
        .set_position(editor.position_at(60).unwrap())
        .unwrap();
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(24).unwrap()));
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(20, 4)).unwrap();

    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();

    assert_eq!(editor.top_row, 2);
    assert!(buffer_line(&terminal, 0).starts_with("row02"));
    assert!(buffer_line(&terminal, 2).starts_with("row04"));
    fs::remove_file(path).unwrap();
}

#[test]
fn wrapped_viewport_scrolls_to_the_nearest_cursor_when_all_are_offscreen() {
    let source = (0..12)
        .map(|row| format!("row{row:02}\n"))
        .collect::<String>();
    let (mut editor, mut terminal) = wrap_fixture("multi-cursor-nearest", &source, 20, 4);
    editor
        .set_position(editor.position_at(60).unwrap())
        .unwrap();
    editor
        .additional_cursors
        .push(AdditionalCursor::at(editor.position_at(24).unwrap()));

    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();

    assert_eq!(editor.wrap.top.unwrap().row, 2);
    assert!(buffer_line(&terminal, 0).starts_with("row02"));
    assert!(buffer_line(&terminal, 2).starts_with("row04"));
}

#[test]
fn selection_reverse_preserves_syntax_colors_in_both_layouts() {
    use ratatui::{Terminal, backend::TestBackend};
    let path = std::env::temp_dir().join(format!("nana-selection-style-{}.rs", std::process::id()));
    fs::write(&path, "fn main() { let x = 42; }\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.show_line_numbers = false;
    let mut terminal = Terminal::new(TestBackend::new(40, 6)).unwrap();
    for wrap in [false, true] {
        editor
            .execute_editor_command(EditorCommand::SetWrap(wrap))
            .unwrap();
        editor.selection = None;
        terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
        let original = terminal.backend().buffer()[(1, 0)].clone();
        editor.selection = Some(editor.position_at(2).unwrap());
        terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
        let selected = &terminal.backend().buffer()[(1, 0)];
        assert!(selected.modifier.contains(Modifier::REVERSED));
        assert_eq!(selected.fg, original.fg);
        assert_eq!(selected.bg, original.bg);
        assert!(
            !terminal.backend().buffer()[(3, 0)]
                .modifier
                .contains(Modifier::REVERSED)
        );
    }
    editor.command_mode = true;
    editor.command.set_text("abc".to_owned());
    editor.command.home(true);
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert!(
        terminal.backend().buffer()[(2, 5)]
            .modifier
            .contains(Modifier::REVERSED)
    );
    editor
        .execute_editor_command(parse_command_line("selection-style theme", false).unwrap())
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert!(
        !terminal.backend().buffer()[(2, 5)]
            .modifier
            .contains(Modifier::REVERSED)
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn selection_style_command_validates_arguments_and_preserves_selection() {
    use crate::config::SelectionStyle;
    let path =
        std::env::temp_dir().join(format!("nana-selection-command-{}.txt", std::process::id()));
    fs::write(&path, "abc").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.selection = Some(editor.position_at(2).unwrap());
    for (value, expected) in [
        ("theme", SelectionStyle::Theme),
        ("reverse", SelectionStyle::Reverse),
    ] {
        let command = parse_command_line(&format!("selection-style {value}"), false).unwrap();
        assert_eq!(command, EditorCommand::SetSelectionStyle(expected));
        editor.execute_editor_command(command).unwrap();
        assert_eq!(editor.settings.common.selection_style, Some(expected));
        assert_eq!(editor.selection.unwrap().offset, 2);
    }
    for invalid in [
        "selection-style",
        "selection-style invalid",
        "selection-style true",
        "selection-style reverse theme",
    ] {
        assert!(parse_command_line(invalid, false).is_err(), "{invalid}");
    }
    fs::remove_file(path).unwrap();
}
