use super::*;

#[test]
fn sticky_settings_and_commands_validate_defaults_and_limits() {
    let settings = Settings::parse(
        "[settings.common]\nsticky-scroll = false\nsticky-scroll-lines = 20\n",
        "test.toml",
    )
    .unwrap();
    let path =
        std::env::temp_dir().join(format!("nana-sticky-settings-{}.txt", std::process::id()));
    fs::write(&path, "text\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    assert!(editor.sticky_scroll);
    assert_eq!(editor.sticky_scroll_lines, 5);
    editor.apply_settings(&settings);
    assert!(!editor.sticky_scroll);
    assert_eq!(editor.sticky_scroll_lines, 20);
    fs::remove_file(path).unwrap();

    assert_eq!(
        parse_command_line("sticky-scroll false", false).unwrap(),
        EditorCommand::SetStickyScroll(false)
    );
    assert_eq!(
        parse_command_line("sticky-scroll", false).unwrap(),
        EditorCommand::ToggleStickyScroll
    );
    assert_eq!(
        parse_command_line("sticky-scroll-lines 1", false).unwrap(),
        EditorCommand::SetStickyScrollLines(1)
    );
    assert_eq!(
        parse_command_line("sticky-scroll-lines 20", false).unwrap(),
        EditorCommand::SetStickyScrollLines(20)
    );
    for invalid in [
        "[settings.common]\nsticky-scroll-lines = 0\n",
        "[settings.common]\nsticky-scroll-lines = 21\n",
        "[settings.rust]\nsticky-scroll = false\n",
    ] {
        assert!(Settings::parse(invalid, "test.toml").is_err(), "{invalid}");
    }
    for invalid in ["sticky-scroll-lines 0", "sticky-scroll-lines 21"] {
        assert!(parse_command_line(invalid, false).is_err(), "{invalid}");
    }
}

#[test]
fn sticky_context_updates_after_cursor_follow_with_and_without_wrap() {
    use ratatui::{Terminal, backend::TestBackend};
    let source = format!("root\n    middle\n{}", "        leaf\n".repeat(120));
    for wrapped in [false, true] {
        let path = std::env::temp_dir().join(format!(
            "nana-sticky-jump-{wrapped}-{}.txt",
            std::process::id()
        ));
        fs::write(&path, &source).unwrap();
        let mut editor = Editor::open(path.clone()).unwrap();
        editor.show_line_numbers = false;
        editor.wrap.enabled = wrapped;
        editor
            .set_position(editor.position_at(source.rfind("leaf").unwrap()).unwrap())
            .unwrap();
        let mut terminal = Terminal::new(TestBackend::new(40, 6)).unwrap();

        terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();

        assert_eq!(editor.sticky_visible_rows, 2, "wrap={wrapped}");
        assert!(
            buffer_line(&terminal, 0).starts_with("root"),
            "wrap={wrapped}"
        );
        assert!(
            buffer_line(&terminal, 2).starts_with("        leaf"),
            "wrap={wrapped}"
        );
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn markdown_sticky_context_tracks_heading_hierarchy_and_setext_headings() {
    let source = "# Root\nintro\n```rust\n# Fake heading\n```\n## Child\ntext\n### Grandchild\nbody\n## Sibling\nend\nSetext title\n==========\nsetext body\n";
    let path = std::env::temp_dir().join(format!("nana-sticky-markdown-{}.md", std::process::id()));
    fs::write(&path, source).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.show_line_numbers = false;

    let body = source.find("body\n").unwrap();
    editor.top_offset = body;
    editor.top_row = 8;
    editor.syntax_replay_remaining = SYNTAX_REPLAY_ROWS_PER_FRAME;
    let headings = editor.sticky_context_rows().unwrap();
    assert_eq!(
        headings
            .iter()
            .map(|(_, _, text)| text.as_str())
            .collect::<Vec<_>>(),
        ["# Root", "## Child", "### Grandchild"]
    );

    let end = source.find("end\n").unwrap();
    editor.top_offset = end;
    editor.top_row = 10;
    editor.syntax_replay_remaining = SYNTAX_REPLAY_ROWS_PER_FRAME;
    let headings = editor.sticky_context_rows().unwrap();
    assert_eq!(
        headings
            .iter()
            .map(|(_, _, text)| text.as_str())
            .collect::<Vec<_>>(),
        ["# Root", "## Sibling"]
    );

    let setext_body = source.find("setext body").unwrap();
    editor.top_offset = setext_body;
    editor.top_row = 13;
    editor.syntax_replay_remaining = SYNTAX_REPLAY_ROWS_PER_FRAME;
    let headings = editor.sticky_context_rows().unwrap();
    assert_eq!(
        headings
            .iter()
            .map(|(_, _, text)| text.as_str())
            .collect::<Vec<_>>(),
        ["Setext title"]
    );

    editor.top_offset = body;
    let headings = editor.sticky_context_rows().unwrap();
    assert_eq!(
        headings
            .iter()
            .map(|(_, _, text)| text.as_str())
            .collect::<Vec<_>>(),
        ["# Root", "## Child", "### Grandchild"]
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn markdown_sticky_replay_is_bounded_and_restarts_after_edits() {
    let source = format!(
        "# Root\n{}## Child\n{}",
        "paragraph\n".repeat(100),
        "leaf\n".repeat(100)
    );
    let path = std::env::temp_dir().join(format!(
        "nana-sticky-markdown-replay-{}.md",
        std::process::id()
    ));
    fs::write(&path, &source).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.top_offset = source.len();
    editor.top_row = 202;
    editor.syntax_replay_remaining = SYNTAX_REPLAY_ROWS_PER_FRAME;

    assert!(
        editor
            .markdown_sticky_context_rows()
            .unwrap()
            .unwrap()
            .is_empty()
    );
    assert!(editor.syntax_replay_pending);
    let first_frontier = editor.sticky_markdown_state.as_ref().unwrap().next;
    assert!(first_frontier > 0);
    assert!(first_frontier < source.len());

    for _ in 0..8 {
        editor.syntax_replay_remaining = SYNTAX_REPLAY_ROWS_PER_FRAME;
        editor.syntax_replay_pending = false;
        let headings = editor.markdown_sticky_context_rows().unwrap().unwrap();
        if !editor.syntax_replay_pending {
            assert_eq!(
                headings
                    .iter()
                    .map(|(_, _, text)| text.as_str())
                    .collect::<Vec<_>>(),
                ["# Root", "## Child"]
            );
            break;
        }
    }
    assert!(editor.sticky_markdown_state.as_ref().unwrap().next >= source.len());

    editor.invalidate_syntax_from(source.find("## Child").unwrap());
    assert!(editor.sticky_markdown_state.is_none());
    fs::remove_file(path).unwrap();
}

#[test]
fn toml_sticky_context_tracks_tables_arrays_and_quoted_paths() {
    let source = "title = \"root\"\n[package]\nname = \"nana\"\ndescription = \"\"\"\n[not-a-table]\n\"\"\"\n[package.metadata]\nvalue = true\ninline = { nested = { enabled = true } }\narray = [\"[also-not-a-table]\"]\n[dependencies]\nsyntect = \"5.3\"\n[[products]]\nname = \"first\"\n[products.physical]\ncolor = \"red\"\n[[products.variants]]\nname = \"v1\"\n[[products.variants]]\nname = \"v2\"\n[[products]]\nname = \"second\"\n[\"a.b\"]\n[\"a.b\".sub]\nvalue = 1\n";
    let path = std::env::temp_dir().join(format!("nana-sticky-toml-{}.toml", std::process::id()));
    fs::write(&path, source).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();

    fn rows_at(editor: &mut Editor, source: &str, marker: &str, nth: usize) -> Vec<String> {
        let start = source.match_indices(marker).nth(nth).unwrap().0;
        editor.top_offset = start;
        editor.syntax_replay_remaining = SYNTAX_REPLAY_ROWS_PER_FRAME;
        editor
            .sticky_context_rows()
            .unwrap()
            .into_iter()
            .map(|(_, _, line)| line)
            .collect()
    }

    assert!(rows_at(&mut editor, source, "title =", 0).is_empty());
    assert_eq!(
        rows_at(&mut editor, source, "name = \"nana\"", 0),
        ["[package]"]
    );
    assert_eq!(
        rows_at(&mut editor, source, "value = true", 0),
        ["[package]", "[package.metadata]"]
    );
    assert_eq!(
        rows_at(&mut editor, source, "inline =", 0),
        ["[package]", "[package.metadata]"]
    );
    assert_eq!(
        rows_at(&mut editor, source, "array =", 0),
        ["[package]", "[package.metadata]"]
    );
    assert_eq!(
        rows_at(&mut editor, source, "color = \"red\"", 0),
        ["[[products]]", "[products.physical]"]
    );
    assert_eq!(
        rows_at(&mut editor, source, "name = \"v1\"", 0),
        ["[[products]]", "[[products.variants]]"]
    );
    assert_eq!(
        rows_at(&mut editor, source, "name = \"v2\"", 0),
        ["[[products]]", "[[products.variants]]"]
    );
    assert_eq!(
        rows_at(&mut editor, source, "name = \"second\"", 0),
        ["[[products]]"]
    );
    assert_eq!(
        rows_at(&mut editor, source, "value = 1", 0),
        ["[\"a.b\"]", "[\"a.b\".sub]"]
    );
    editor.sticky_scroll_lines = 1;
    assert_eq!(rows_at(&mut editor, source, "value = 1", 0), ["[\"a.b\"]"]);
    fs::remove_file(path).unwrap();
}

#[test]
fn toml_sticky_replay_is_bounded_and_invalidates_after_edits() {
    let source = format!(
        "[root]\n{}[root.child]\n{}",
        "value = 1\n".repeat(100),
        "leaf = 2\n".repeat(100)
    );
    let path = std::env::temp_dir().join(format!(
        "nana-sticky-toml-replay-{}.toml",
        std::process::id()
    ));
    fs::write(&path, &source).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.top_offset = source.len();
    editor.syntax_replay_remaining = SYNTAX_REPLAY_ROWS_PER_FRAME;
    assert!(
        editor
            .toml_sticky_context_rows()
            .unwrap()
            .unwrap()
            .is_empty()
    );
    assert!(editor.syntax_replay_pending);
    let first_frontier = editor.sticky_toml_state.as_ref().unwrap().next;
    assert!(first_frontier > 0 && first_frontier < source.len());

    for _ in 0..8 {
        editor.syntax_replay_remaining = SYNTAX_REPLAY_ROWS_PER_FRAME;
        editor.syntax_replay_pending = false;
        let rows = editor.toml_sticky_context_rows().unwrap().unwrap();
        if !editor.syntax_replay_pending {
            assert_eq!(
                rows.into_iter()
                    .map(|(_, _, line)| line)
                    .collect::<Vec<_>>(),
                ["[root]", "[root.child]"]
            );
            break;
        }
    }
    assert!(editor.sticky_toml_state.as_ref().unwrap().next >= source.len());
    editor.invalidate_syntax_from(source.find("[root.child]").unwrap());
    assert!(editor.sticky_toml_state.is_none());
    fs::remove_file(path).unwrap();
}

#[test]
fn toml_sticky_history_is_bounded_and_can_replay_older_tables() {
    let mut source = String::new();
    for index in 0..140 {
        source.push_str(&format!("[table{index}]\nvalue = {index}\n"));
    }
    let path = std::env::temp_dir().join(format!(
        "nana-sticky-toml-history-{}.toml",
        std::process::id()
    ));
    fs::write(&path, &source).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.top_offset = source.len();

    let mut latest = Vec::new();
    for _ in 0..8 {
        editor.syntax_replay_remaining = SYNTAX_REPLAY_ROWS_PER_FRAME;
        editor.syntax_replay_pending = false;
        latest = editor.toml_sticky_context_rows().unwrap().unwrap();
        if !editor.syntax_replay_pending {
            break;
        }
    }
    let state = editor.sticky_toml_state.as_ref().unwrap();
    assert_eq!(state.contexts.len(), SYNTAX_ROWS);
    assert!(state.history_floor.is_some());
    assert_eq!(latest.last().unwrap().2, "[table139]");

    let older_table = source.find("value = 20").unwrap();
    editor.top_offset = older_table;
    editor.syntax_replay_remaining = SYNTAX_REPLAY_ROWS_PER_FRAME;
    editor.syntax_replay_pending = false;
    let older = editor.toml_sticky_context_rows().unwrap().unwrap();
    assert_eq!(older.last().unwrap().2, "[table20]");
    fs::remove_file(path).unwrap();
}

#[test]
fn sticky_context_survives_a_blank_top_row() {
    use ratatui::{Terminal, backend::TestBackend};
    let source = "root\n    middle\n        leaf\n\n        leaf\n";
    let blank_start = source.match_indices('\n').nth(2).unwrap().0 + 1;
    for wrapped in [false, true] {
        let path = std::env::temp_dir().join(format!(
            "nana-sticky-blank-top-{wrapped}-{}.txt",
            std::process::id()
        ));
        fs::write(&path, source).unwrap();
        let mut editor = Editor::open(path.clone()).unwrap();
        editor.show_line_numbers = false;
        editor.wrap.enabled = wrapped;
        let position = editor.position_at(blank_start).unwrap();
        editor.set_position(position).unwrap();
        editor.top_row = position.row;
        editor.top_offset = blank_start;
        editor.mouse_scrolled = true;
        if wrapped {
            editor.wrap.set_columns(40);
            editor.wrap.top = Some(
                editor
                    .wrap
                    .locate(&editor.document, position, blank_start)
                    .unwrap(),
            );
        }
        let mut terminal = Terminal::new(TestBackend::new(40, 6)).unwrap();

        terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();

        assert_eq!(editor.sticky_visible_rows, 2, "wrap={wrapped}");
        assert!(
            buffer_line(&terminal, 0).starts_with("root"),
            "wrap={wrapped}"
        );
        assert!(
            buffer_line(&terminal, 1).starts_with("    middle"),
            "wrap={wrapped}"
        );
        assert!(
            buffer_line(&terminal, 2).trim().is_empty(),
            "wrap={wrapped}"
        );
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn sticky_syntax_replay_advances_across_frames_and_completes() {
    use ratatui::{Terminal, backend::TestBackend};
    let path = std::env::temp_dir().join(format!("nana-sticky-replay-{}.rs", std::process::id()));
    let source = format!(
        "{}fn scope() {{\n{}}}\n",
        "// prelude\n".repeat(200),
        "    let leaf = 1;\n".repeat(100)
    );
    fs::write(&path, &source).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    let start = source.match_indices('\n').nth(249).unwrap().0 + 1;
    editor
        .set_position(editor.position_at(start).unwrap())
        .unwrap();
    editor.top_row = 250;
    editor.top_offset = start;
    editor.mouse_scrolled = true;
    let mut terminal = Terminal::new(TestBackend::new(40, 8)).unwrap();
    let mut previous_frontier = 0;

    for _ in 0..12 {
        terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
        let frontier = editor
            .syntax_frontier
            .as_ref()
            .map_or(0, |state| state.next);
        assert!(
            frontier >= previous_frontier,
            "syntax replay moved backward"
        );
        previous_frontier = frontier;
        if !editor.syntax_replay_pending {
            break;
        }
    }

    assert!(!editor.syntax_replay_pending);
    assert!(
        editor
            .syntax_frontier
            .as_ref()
            .is_some_and(|state| state.next >= start)
    );
    assert!(
        editor
            .syntax_cache
            .iter()
            .any(|line| { line.start == source.find("fn scope").unwrap() && !line.stale })
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn sticky_line_numbers_align_and_plain_text_uses_editor_foreground() {
    use ratatui::{Terminal, backend::TestBackend};
    let source = format!("root\n    middle\n{}", "        leaf\n".repeat(120));
    let path = std::env::temp_dir().join(format!("nana-sticky-gutter-{}.txt", std::process::id()));
    fs::write(&path, &source).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.settings.ui_theme = ui_theme::UiTheme::parse(
        "audit",
        "[common]\nforeground='#00FF00'\nbackground='#101010'\n[status]\nbackground='#404040'\n[info-bar]\nbackground='#202020'\n",
    )
    .unwrap();
    editor.syntax_theme.as_mut().unwrap().settings.foreground =
        Some(syntect::highlighting::Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        });
    let start = source.match_indices('\n').nth(88).unwrap().0 + 1;
    editor
        .set_position(editor.position_at(start).unwrap())
        .unwrap();
    editor.top_row = 89;
    editor.top_offset = start;
    editor.mouse_scrolled = true;
    let mut terminal = Terminal::new(TestBackend::new(40, 12)).unwrap();

    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();

    let sticky = buffer_line(&terminal, 0);
    let body = buffer_line(&terminal, editor.sticky_visible_rows as u16);
    assert_eq!(
        sticky.find("root"),
        body.find("leaf").map(|column| column - 8)
    );
    let buffer = terminal.backend().buffer();
    assert_eq!(
        buffer[(sticky.find("root").unwrap() as u16, 0)].fg,
        Color::Rgb(255, 0, 0)
    );
    assert_eq!(buffer[(0, 0)].bg, Color::Rgb(16, 16, 16));

    editor.settings.ui_theme = ui_theme::UiTheme::parse(
        "common-only",
        "[common]\nforeground='#00FF00'\nbackground='#101010'\n[status]\nbackground='#404040'\n",
    )
    .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(
        terminal.backend().buffer()[(0, 0)].bg,
        Color::Rgb(16, 16, 16)
    );

    editor.settings.ui_theme = ui_theme::UiTheme::parse(
        "sticky-override",
        "[common]\nforeground='#00FF00'\nbackground='#101010'\n[info-bar]\nbackground='#202020'\n[sticky-scroll]\nbackground='#303030'\n",
    )
    .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(
        terminal.backend().buffer()[(0, 0)].bg,
        Color::Rgb(48, 48, 48)
    );
    for (name, expected) in [
        ("nana-dark", Color::Rgb(36, 39, 46)),
        ("nana-light", Color::Rgb(187, 181, 197)),
    ] {
        editor.settings.ui_theme = ui_theme::UiTheme::load(name, None).unwrap();
        terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
        assert_eq!(terminal.backend().buffer()[(0, 0)].bg, expected, "{name}");
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn sticky_rows_preserve_mouse_mapping_and_shrink_with_the_terminal() {
    use ratatui::{Terminal, backend::TestBackend};
    let source = format!("root\n    middle\n{}", "        leaf\n".repeat(20));
    for wrapped in [false, true] {
        let path = std::env::temp_dir().join(format!(
            "nana-sticky-mouse-{wrapped}-{}.txt",
            std::process::id()
        ));
        fs::write(&path, &source).unwrap();
        let mut editor = Editor::open(path.clone()).unwrap();
        editor.show_line_numbers = false;
        editor.wrap.enabled = wrapped;
        let start = source.match_indices('\n').nth(9).unwrap().0 + 1;
        editor
            .set_position(editor.position_at(start).unwrap())
            .unwrap();
        editor.top_row = 10;
        editor.top_offset = start;
        if wrapped {
            editor.wrap.set_columns(40);
            editor.wrap.top = Some(
                editor
                    .wrap
                    .locate(&editor.document, editor.position(), editor.line_start)
                    .unwrap(),
            );
        }
        editor.mouse_scrolled = true;
        let mut terminal = Terminal::new(TestBackend::new(40, 8)).unwrap();
        terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
        assert_eq!(editor.sticky_visible_rows, 2, "wrap={wrapped}");

        let size = ratatui::layout::Size::new(40, 8);
        assert!(
            !editor
                .handle_mouse(
                    MouseEvent {
                        kind: MouseEventKind::Down(MouseButton::Left),
                        column: 0,
                        row: 0,
                        modifiers: KeyModifiers::NONE,
                    },
                    size,
                )
                .unwrap()
        );
        assert!(editor.mouse_scrolled);
        editor
            .handle_mouse(
                MouseEvent {
                    kind: MouseEventKind::Down(MouseButton::Left),
                    column: 9,
                    row: 2,
                    modifiers: KeyModifiers::NONE,
                },
                size,
            )
            .unwrap();
        assert_eq!(
            (editor.row, editor.cursor),
            (10, start + 9),
            "wrap={wrapped}"
        );
        editor
            .handle_mouse(
                MouseEvent {
                    kind: MouseEventKind::Down(MouseButton::Left),
                    column: 10,
                    row: 3,
                    modifiers: KeyModifiers::SHIFT,
                },
                size,
            )
            .unwrap();
        assert_eq!(editor.row, 11, "wrap={wrapped}");
        assert_eq!(editor.selection.unwrap().offset, start + 9);

        terminal.backend_mut().resize(40, 2);
        terminal
            .resize(ratatui::layout::Rect::new(0, 0, 40, 2))
            .unwrap();
        terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
        assert_eq!(editor.sticky_visible_rows, 0, "wrap={wrapped}");
        assert_eq!(editor.page_rows, 1, "wrap={wrapped}");
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn sticky_limit_keeps_outer_context_and_does_not_wrap() {
    use ratatui::{Terminal, backend::TestBackend};
    let source = format!("root\n    middle\n{}", "        leaf\n".repeat(20));
    let path = std::env::temp_dir().join(format!("nana-sticky-limit-{}.txt", std::process::id()));
    fs::write(&path, &source).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.show_line_numbers = false;
    editor.wrap.enabled = true;
    editor.sticky_scroll_lines = 1;
    let start = source.match_indices('\n').nth(9).unwrap().0 + 1;
    editor
        .set_position(editor.position_at(start).unwrap())
        .unwrap();
    editor.top_row = 10;
    editor.top_offset = start;
    editor.mouse_scrolled = true;
    let mut terminal = Terminal::new(TestBackend::new(10, 6)).unwrap();

    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();

    assert_eq!(editor.sticky_visible_rows, 1);
    assert!(buffer_line(&terminal, 0).starts_with("root"));
    assert!(!buffer_line(&terminal, 0).contains("middle"));
    assert!((1..5).any(|row| buffer_line(&terminal, row).contains("le")));
    assert_eq!(editor.page_rows, 4);
    fs::remove_file(path).unwrap();
}
