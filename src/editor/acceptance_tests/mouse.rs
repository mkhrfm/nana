use super::*;
use crate::editor::mouse::word_range;

#[test]
fn mouse_wheel_scrolls_viewport_without_moving_cursor() {
    let (mut editor, _) = wrap_fixture("mouse-wheel", &"a".repeat(200), 10, 6);
    let size = ratatui::layout::Size {
        width: 10,
        height: 6,
    };
    let wheel = |kind| MouseEvent {
        kind,
        column: 0,
        row: 0,
        modifiers: KeyModifiers::NONE,
    };
    editor
        .handle_mouse(wheel(MouseEventKind::ScrollDown), size)
        .unwrap();
    assert_eq!(editor.cursor, 0);
    assert_eq!(editor.wrap.top.unwrap().offset, 30);
    editor
        .handle_mouse(wheel(MouseEventKind::ScrollUp), size)
        .unwrap();
    assert_eq!(editor.cursor, 0);
    assert_eq!(editor.wrap.top.unwrap().offset, 0);
}

#[test]
fn double_click_selects_unicode_word_in_document() {
    let path =
        std::env::temp_dir().join(format!("nana-double-click-word-{}.txt", std::process::id()));
    fs::write(&path, "hello 世界!\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.show_line_numbers = false;
    let size = ratatui::layout::Size {
        width: 40,
        height: 10,
    };
    let click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 7,
        row: 0,
        modifiers: KeyModifiers::NONE,
    };
    for kind in [
        click.kind,
        MouseEventKind::Up(MouseButton::Left),
        MouseEventKind::Down(MouseButton::Left),
    ] {
        editor
            .handle_mouse(MouseEvent { kind, ..click }, size)
            .unwrap();
    }
    assert_eq!(
        editor
            .selection_range()
            .map(|(start, end)| (start.offset, end.offset)),
        Some((6, 12))
    );
    assert_eq!(editor.document.text(6..12).unwrap(), "世界");
    fs::remove_file(path).unwrap();
}

#[test]
fn word_boundaries_group_japanese_scripts_and_split_symbols() {
    assert_eq!(word_range("形態素解析を学ぶ。", 3), Some((0, 24)));
    assert_eq!(word_range("hello 世界!", 6), Some((6, 12)));
    assert_eq!(word_range("前「猫カフェ」後", 12), Some((6, 18)));
    assert_eq!(word_range("スーパーで買う。", 3), Some((0, 21)));
    assert_eq!(word_range("self.abc", 1), Some((0, 4)));
    assert_eq!(word_range("self.abc", 6), Some((5, 8)));
    assert_eq!(word_range("self.abc", 4), None);
}

#[test]
fn double_click_selects_word_in_command_input_but_not_with_shift() {
    let path = std::env::temp_dir().join(format!(
        "nana-double-click-input-word-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "text\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.command_mode = true;
    editor.command.set_text("alpha beta".to_owned());
    let size = ratatui::layout::Size {
        width: 40,
        height: 10,
    };
    let click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 8,
        row: 9,
        modifiers: KeyModifiers::NONE,
    };
    editor.handle_mouse(click, size).unwrap();
    editor
        .handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Up(MouseButton::Left),
                ..click
            },
            size,
        )
        .unwrap();
    editor.handle_mouse(click, size).unwrap();
    assert_eq!(editor.command.selection(), Some((6, 10)));

    let shifted = MouseEvent {
        modifiers: KeyModifiers::SHIFT,
        ..click
    };
    editor.handle_mouse(shifted, size).unwrap();
    editor.handle_mouse(shifted, size).unwrap();
    assert_eq!(editor.command.selection(), None);
    fs::remove_file(path).unwrap();
}

#[test]
fn alt_click_toggles_additional_cursor_and_escape_clears_it() {
    let path = std::env::temp_dir().join(format!(
        "nana-multi-cursor-mouse-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "abcd\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    let size = ratatui::layout::Size {
        width: 40,
        height: 10,
    };
    let click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 2,
        row: 0,
        modifiers: KeyModifiers::ALT,
    };
    editor.handle_mouse(click, size).unwrap();
    assert!(editor.additional_cursors.is_empty());
    editor
        .handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Up(MouseButton::Left),
                ..click
            },
            size,
        )
        .unwrap();
    assert_eq!(editor.additional_cursors[0].position.offset, 2);
    editor.handle_mouse(click, size).unwrap();
    editor
        .handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Up(MouseButton::Left),
                ..click
            },
            size,
        )
        .unwrap();
    assert!(editor.additional_cursors.is_empty());
    editor.handle_mouse(click, size).unwrap();
    editor
        .handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Up(MouseButton::Left),
                ..click
            },
            size,
        )
        .unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))
        .unwrap();
    assert!(editor.additional_cursors.is_empty());
    assert_eq!(editor.cursor, 0);
    fs::remove_file(path).unwrap();
}

#[test]
fn ordinary_click_returns_from_multiple_to_single_cursor() {
    let path = std::env::temp_dir().join(format!(
        "nana-multi-cursor-ordinary-click-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "abcd\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.show_line_numbers = false;
    let size = ratatui::layout::Size {
        width: 40,
        height: 10,
    };
    editor
        .handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 2,
                row: 0,
                modifiers: KeyModifiers::ALT,
            },
            size,
        )
        .unwrap();
    editor
        .handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Up(MouseButton::Left),
                column: 2,
                row: 0,
                modifiers: KeyModifiers::NONE,
            },
            size,
        )
        .unwrap();
    assert_eq!(editor.additional_cursors.len(), 1);
    editor
        .handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 3,
                row: 9,
                modifiers: KeyModifiers::NONE,
            },
            size,
        )
        .unwrap();
    assert_eq!(editor.additional_cursors.len(), 1);
    editor
        .handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 3,
                row: 0,
                modifiers: KeyModifiers::NONE,
            },
            size,
        )
        .unwrap();
    assert!(editor.additional_cursors.is_empty());
    assert_eq!(editor.cursor, 3);
    fs::remove_file(path).unwrap();
}

#[test]
fn option_drag_selects_and_replaces_a_rectangle_across_lines() {
    let path = std::env::temp_dir().join(format!(
        "nana-rectangular-selection-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "abcd\nefgh\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.show_line_numbers = false;
    editor.set_position(editor.position_at(1).unwrap()).unwrap();
    let size = ratatui::layout::Size {
        width: 40,
        height: 10,
    };
    editor
        .handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 1,
                row: 0,
                modifiers: KeyModifiers::ALT,
            },
            size,
        )
        .unwrap();
    assert_eq!(editor.cursor, 1);
    assert!(editor.additional_cursors.is_empty());
    editor
        .handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Drag(MouseButton::Left),
                column: 1,
                row: 1,
                modifiers: KeyModifiers::ALT,
            },
            size,
        )
        .unwrap();
    assert!(editor.cursor_selection_ranges().is_empty());
    assert_eq!(editor.cursor, 6);
    assert_eq!(editor.additional_cursors.len(), 1);
    assert_eq!(editor.additional_cursors[0].position.offset, 1);
    assert_eq!(editor.additional_cursors[0].anchor.unwrap().offset, 1);

    editor
        .handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Drag(MouseButton::Left),
                column: 2,
                row: 1,
                modifiers: KeyModifiers::ALT,
            },
            size,
        )
        .unwrap();
    assert_eq!(editor.cursor, 7);
    assert_eq!(editor.additional_cursors.len(), 1);
    assert_eq!(editor.additional_cursors[0].position.offset, 2);
    editor
        .handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Up(MouseButton::Left),
                column: 2,
                row: 1,
                modifiers: KeyModifiers::NONE,
            },
            size,
        )
        .unwrap();

    assert_eq!(editor.cursor_selection_ranges(), vec![(1, 2), (6, 7)]);
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('X'), KeyModifiers::NONE))
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "aXcd\neXgh\n"
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn rectangular_edits_preserve_line_breaks_on_short_rows() {
    let size = ratatui::layout::Size {
        width: 12,
        height: 6,
    };
    for line_break in ["\n", "\r\n"] {
        for wrap in [false, true] {
            let source = ["abcdef", "x", "abc界ef", "", ""].join(line_break);
            let (mut editor, _) =
                wrap_fixture("rectangle-short-rows", &source, size.width, size.height);
            editor.wrap.enabled = wrap;
            editor.show_line_numbers = false;

            for (kind, column, row) in [
                (MouseEventKind::Down(MouseButton::Left), 3, 0),
                (MouseEventKind::Drag(MouseButton::Left), 4, 3),
                (MouseEventKind::Up(MouseButton::Left), 4, 3),
            ] {
                editor
                    .handle_mouse(
                        MouseEvent {
                            kind,
                            column,
                            row,
                            modifiers: KeyModifiers::ALT,
                        },
                        size,
                    )
                    .unwrap();
            }
            assert_eq!(editor.row, 3);
            assert!(editor.selection_range().is_none());
            let selected = editor
                .cursor_selection_ranges()
                .iter()
                .map(|&(start, end)| editor.document.text(start..end).unwrap())
                .collect::<Vec<_>>();
            assert_eq!(selected, ["d", "界"]);

            for command in [
                EditorCommand::Backspace,
                EditorCommand::Delete,
                EditorCommand::Cut,
            ] {
                editor.execute_editor_command(command).unwrap();
                assert_eq!(
                    editor.document.text(0..editor.document.len()).unwrap(),
                    ["abcef", "x", "abcef", "", ""].join(line_break)
                );
                editor.execute_editor_command(EditorCommand::Undo).unwrap();
            }
            editor
                .handle_key(KeyEvent::new(KeyCode::Char('X'), KeyModifiers::NONE))
                .unwrap();
            assert_eq!(
                editor.document.text(0..editor.document.len()).unwrap(),
                ["abcXef", "xX", "abcXef", "X", ""].join(line_break)
            );
        }
    }
}

#[test]
fn empty_rectangular_range_and_zero_width_drag_delete_differently() {
    let size = ratatui::layout::Size {
        width: 12,
        height: 6,
    };
    let source = "x\ny\n";
    let (mut editor, _) = wrap_fixture("rectangle-empty-range", source, size.width, size.height);
    editor.show_line_numbers = false;
    editor.set_rectangular_selection(3, 0, 4, 0, size).unwrap();
    assert!(editor.additional_cursors.is_empty());
    for key in [KeyCode::Backspace, KeyCode::Delete] {
        editor
            .handle_key(KeyEvent::new(key, KeyModifiers::NONE))
            .unwrap();
        assert_eq!(
            editor.document.text(0..editor.document.len()).unwrap(),
            source
        );
    }

    editor
        .handle_key(KeyEvent::new(KeyCode::End, KeyModifiers::SHIFT))
        .unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::Delete, KeyModifiers::NONE))
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "xy\n"
    );
    editor.execute_editor_command(EditorCommand::Undo).unwrap();

    editor.set_rectangular_selection(3, 0, 3, 1, size).unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE))
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "\n\n"
    );
}

#[test]
fn cancel_clears_a_single_row_rectangular_drag() {
    let size = ratatui::layout::Size {
        width: 12,
        height: 6,
    };
    for cancel in [
        KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
        KeyEvent::new(KeyCode::Char('['), KeyModifiers::CONTROL),
    ] {
        let (mut editor, _) = wrap_fixture("rectangle-cancel", "abcd\n", size.width, size.height);
        let event = |kind, column| MouseEvent {
            kind,
            column,
            row: 0,
            modifiers: KeyModifiers::ALT,
        };
        editor
            .handle_mouse(event(MouseEventKind::Down(MouseButton::Left), 1), size)
            .unwrap();
        editor
            .handle_mouse(event(MouseEventKind::Drag(MouseButton::Left), 2), size)
            .unwrap();
        assert!(editor.additional_cursors.is_empty());
        assert_eq!(editor.cursor_selection_ranges(), vec![(1, 2)]);

        editor.handle_key(cancel).unwrap();
        editor
            .handle_mouse(event(MouseEventKind::Up(MouseButton::Left), 2), size)
            .unwrap();
        assert!(editor.cursor_selection_ranges().is_empty());
        editor
            .handle_key(KeyEvent::new(KeyCode::Delete, KeyModifiers::NONE))
            .unwrap();
        assert_eq!(
            editor.document.text(0..editor.document.len()).unwrap(),
            "abd\n"
        );
    }
}

#[test]
fn rectangular_selection_stops_at_the_end_of_a_wrapped_display_row() {
    let size = ratatui::layout::Size {
        width: 7,
        height: 6,
    };
    let (mut editor, _) = wrap_fixture("rectangle-wrap-gap", "abcd\tZ\n", size.width, size.height);
    editor.wrap.set_tab_width(4);
    editor.set_rectangular_selection(4, 0, 5, 1, size).unwrap();

    // The tab starts the second display row and leaves three blank cells on the first.
    assert_eq!(editor.cursor_selection_ranges(), vec![(5, 6)]);
    editor.execute_editor_command(EditorCommand::Cut).unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "abcd\t\n"
    );
}

#[test]
fn rectangular_selection_skips_an_unwrapped_glyph_clipped_by_the_viewport() {
    let size = ratatui::layout::Size {
        width: 6,
        height: 6,
    };
    let source = "abcd\tZ\n";
    let (mut editor, mut terminal) =
        wrap_fixture("rectangle-unwrapped-gap", source, size.width, size.height);
    editor.wrap.enabled = false;
    editor.indent_width = 4;
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(buffer_line(&terminal, 0), "abcd  ");

    editor.set_rectangular_selection(4, 0, 5, 0, size).unwrap();
    assert!(editor.cursor_selection_ranges().is_empty());
    editor
        .execute_editor_command(EditorCommand::Delete)
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        source
    );
}

#[test]
fn rectangular_selection_matches_the_drawn_long_line_slice() {
    let size = ratatui::layout::Size {
        width: 8,
        height: 6,
    };
    let source = format!("{}0123456789\n", "a".repeat(LINE_BYTES));
    let (mut editor, mut terminal) = wrap_fixture(
        "rectangle-long-line-slice",
        &source,
        size.width,
        size.height,
    );
    editor.wrap.enabled = false;
    editor.mouse_scrolled = true;
    editor.horizontal_scroll = Some(LINE_BYTES - 2);
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(buffer_line(&terminal, 0), "aa      ");

    editor.set_rectangular_selection(2, 0, 3, 0, size).unwrap();
    assert!(editor.cursor_selection_ranges().is_empty());
    editor
        .execute_editor_command(EditorCommand::Delete)
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        source
    );

    editor.horizontal_scroll = Some(LINE_BYTES);
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(buffer_line(&terminal, 0), "01234567");
    editor.set_rectangular_selection(0, 0, 2, 0, size).unwrap();
    assert_eq!(
        editor.cursor_selection_ranges(),
        vec![(LINE_BYTES, LINE_BYTES + 2)]
    );
}

#[test]
fn rectangular_selection_keeps_text_at_a_shared_wrapped_row_boundary() {
    let size = ratatui::layout::Size {
        width: 7,
        height: 6,
    };
    let (mut editor, _) = wrap_fixture(
        "rectangle-wrap-boundary",
        "abcde界\nnext\n",
        size.width,
        size.height,
    );
    editor.set_rectangular_selection(5, 0, 6, 1, size).unwrap();

    assert_eq!(editor.cursor_selection_ranges(), vec![(5, 8)]);
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('X'), KeyModifiers::NONE))
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "abcdeX\nnext\n"
    );
}

#[test]
fn horizontal_wheel_preserves_selection_and_maps_unicode_clicks() {
    let (mut editor, mut terminal) =
        wrap_fixture("horizontal-wheel", "abc界defghijklmnop\n", 10, 6);
    editor.wrap.enabled = false;
    editor.show_line_numbers = false;
    let size = ratatui::layout::Size {
        width: 10,
        height: 6,
    };
    let mut event = MouseEvent {
        kind: MouseEventKind::ScrollRight,
        column: 0,
        row: 0,
        modifiers: KeyModifiers::NONE,
    };
    editor.selection = Some(TextPosition {
        offset: 1,
        row: 0,
        col: 1,
    });
    let selection = editor
        .selection_range()
        .map(|(start, end)| (start.offset, end.offset));
    editor.handle_mouse(event, size).unwrap();
    assert_eq!(editor.cursor, 0);
    assert_eq!(
        editor
            .selection_range()
            .map(|(start, end)| (start.offset, end.offset)),
        selection
    );
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert!(buffer_line(&terminal, 0).starts_with("界"));
    assert_eq!(
        editor.mouse_position(2, 0, size).unwrap().unwrap().offset,
        6
    );
    event.kind = MouseEventKind::ScrollLeft;
    editor.handle_mouse(event, size).unwrap();
    editor.handle_mouse(event, size).unwrap();
    assert_eq!(editor.horizontal_scroll_column(10).unwrap(), 0);
    event.kind = MouseEventKind::ScrollDown;
    event.modifiers = KeyModifiers::SHIFT;
    editor.handle_mouse(event, size).unwrap();
    assert_eq!(editor.horizontal_scroll_column(10).unwrap(), 3);
    assert_eq!(editor.top_offset, 0);
    event.kind = MouseEventKind::ScrollUp;
    editor.handle_mouse(event, size).unwrap();
    assert_eq!(editor.horizontal_scroll_column(10).unwrap(), 0);
    event.kind = MouseEventKind::ScrollRight;
    event.modifiers = KeyModifiers::NONE;
    for _ in 0..20 {
        editor.handle_mouse(event, size).unwrap();
    }
    assert_eq!(editor.horizontal_scroll_column(10).unwrap(), 17);
    editor.command_mode = true;
    event.kind = MouseEventKind::ScrollLeft;
    assert!(!editor.handle_mouse(event, size).unwrap());
    assert_eq!(editor.horizontal_scroll_column(10).unwrap(), 17);
    editor.command_mode = false;
    editor.wrap.enabled = true;
    assert!(!editor.handle_mouse(event, size).unwrap());
}

#[test]
fn horizontal_wheel_and_mouse_rows_keep_long_line_reads_bounded() {
    use ratatui::{Terminal, backend::TestBackend};
    for length in [8 * 1024 * 1024u64, 8 * 1024 * 1024 * 1024u64] {
        let path = std::env::temp_dir().join(format!(
            "nana-horizontal-wheel-budget-{}-{length}.txt",
            std::process::id()
        ));
        let mut file = File::create(&path).unwrap();
        file.write_all(b"abcdefghijklmnopqrstuvwxyz").unwrap();
        file.set_len(length).unwrap();
        let mut editor = Editor::open(path.clone()).unwrap();
        editor.show_line_numbers = true;
        editor.sticky_scroll = false;
        let size = ratatui::layout::Size {
            width: 80,
            height: 24,
        };
        let mut terminal = Terminal::new(TestBackend::new(size.width, size.height)).unwrap();
        for (kind, modifiers, expected_column) in [
            (MouseEventKind::ScrollRight, KeyModifiers::NONE, 3),
            (MouseEventKind::ScrollDown, KeyModifiers::SHIFT, 6),
            (MouseEventKind::ScrollLeft, KeyModifiers::NONE, 3),
            (MouseEventKind::ScrollUp, KeyModifiers::SHIFT, 0),
        ] {
            editor.document.bytes_read.set(0);
            editor
                .handle_mouse(
                    MouseEvent {
                        kind,
                        column: 10,
                        row: 1,
                        modifiers,
                    },
                    size,
                )
                .unwrap();
            assert!(
                editor.document.bytes_read.get() <= 512 * 1024,
                "length={length}, event={kind:?}, reads={}",
                editor.document.bytes_read.get()
            );
            assert_eq!(
                editor.horizontal_scroll_column(77).unwrap(),
                expected_column
            );
            assert_eq!(editor.cursor, 0);
            assert_eq!(editor.top_offset, 0);
            terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
            assert!(
                editor.document.bytes_read.get() <= 512 * 1024,
                "length={length}, event+draw={kind:?}, reads={}",
                editor.document.bytes_read.get()
            );
        }
        editor.document.bytes_read.set(0);
        assert_eq!(
            editor.mouse_position(6, 0, size).unwrap().unwrap().offset,
            3
        );
        // The renderer stops at the truncated first line; later screen rows are empty.
        assert!(editor.mouse_position(6, 1, size).unwrap().is_none());
        assert!(editor.document.bytes_read.get() <= 512 * 1024);
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn mouse_row_admission_matches_render_budget_and_gutter() {
    let path =
        std::env::temp_dir().join(format!("nana-mouse-row-budget-{}.txt", std::process::id()));
    // Eight rows fit the total budget. Rows after them must not affect the gutter
    // or the horizontal right limit, even though the terminal has room for them.
    let row = format!("{}\n", "a".repeat(LINE_BYTES / 2 - 1));
    fs::write(
        &path,
        format!("skip\n{}{}\n", row.repeat(8), "z".repeat(100)),
    )
    .unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.show_line_numbers = true;
    editor.top_row = 1;
    editor.top_offset = 5;
    editor.mouse_scrolled = true;
    editor.sticky_scroll = false;
    let size = ratatui::layout::Size {
        width: 80,
        height: 24,
    };
    editor.document.bytes_read.set(0);
    let first = editor.mouse_row(0, size).unwrap().unwrap();
    assert_eq!(first.body_offset, 3); // Last admitted row is line 9, not line 10.
    assert!(editor.mouse_row(8, size).unwrap().is_none());
    assert!(editor.document.bytes_read.get() <= 2 * 512 * 1024);
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(size.width, size.height))
            .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert!(buffer_line(&terminal, 7).starts_with("9  "));
    assert!(buffer_line(&terminal, 8).trim().is_empty());
    fs::remove_file(path).unwrap();
}
