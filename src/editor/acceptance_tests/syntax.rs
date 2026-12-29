use super::*;

#[test]
fn file_end_syntax_replay_is_bounded_per_frame_and_completes() {
    use ratatui::{Terminal, backend::TestBackend};
    let path = std::env::temp_dir().join(format!("nana-file-end-replay-{}.rs", std::process::id()));
    fs::write(&path, "fn item() { let value = 42; }\n".repeat(2_000)).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();

    editor.syntax_lines_parsed = 0;
    editor
        .execute_editor_command(EditorCommand::FileEnd)
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert!(editor.syntax_replay_pending);
    assert!(editor.syntax_lines_parsed <= SYNTAX_REPLAY_ROWS_PER_FRAME);

    editor.syntax_lines_parsed = 0;
    editor
        .execute_editor_command(EditorCommand::Indent)
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert!(editor.syntax_replay_pending);
    assert!(editor.syntax_lines_parsed <= SYNTAX_REPLAY_ROWS_PER_FRAME);

    let mut frames = 0;
    while editor.syntax_replay_pending {
        terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
        assert!(editor.syntax_state_bytes() <= SYNTAX_STATE_BYTES);
        frames += 1;
        assert!(frames < 100, "syntax catch-up did not complete");
    }
    assert!(editor.syntax_lines_parsed >= 1_900);

    editor.syntax_lines_parsed = 0;
    editor
        .execute_editor_command(EditorCommand::Indent)
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert!(!editor.syntax_replay_pending);
    assert!(
        editor.syntax_lines_parsed <= SYNTAX_CHECKPOINT_ROWS + 2 * editor.page_rows,
        "indent replayed {} lines after reaching EOF",
        editor.syntax_lines_parsed
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn wrap_syntax_and_selection_styles_follow_document_offsets() {
    use ratatui::{Terminal, backend::TestBackend};
    let path = std::env::temp_dir().join(format!("nana-wrap-syntax-{}.rs", std::process::id()));
    fs::write(&path, "fn main() { let value = \"text\"; }\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.settings.common.selection_style = Some(crate::config::SelectionStyle::Theme);
    editor
        .execute_editor_command(EditorCommand::SetWrap(true))
        .unwrap();
    let mut terminal = Terminal::new(TestBackend::new(12, 6)).unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    let color = terminal.backend().buffer()[(0, 1)].fg;
    assert_ne!(color, Color::Reset);
    editor.selection = Some(TextPosition {
        offset: 0,
        row: 0,
        col: 0,
    });
    editor
        .execute_editor_command(EditorCommand::MoveDown)
        .unwrap();
    editor
        .execute_editor_command(EditorCommand::MoveDown)
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(
        terminal.backend().buffer()[(0, 1)].bg,
        theme_setting_color(
            editor
                .syntax_theme
                .as_ref()
                .and_then(|theme| theme.settings.selection)
        )
        .unwrap_or(Color::Cyan)
    );
    editor
        .execute_editor_command(EditorCommand::ToggleComment)
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(editor.document.text(0..3).unwrap(), "// ");
    fs::remove_file(path).unwrap();
}

#[test]
fn cursor_syntax_color_stays_aligned_after_a_split_grapheme() {
    let path = std::env::temp_dir().join(format!("nana-split-grapheme-{}.rs", std::process::id()));
    let prefix = "let x = 42;\u{301} ";
    fs::write(&path, format!("{prefix}42")).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor.cursor = prefix.len();
    assert_eq!(
        editor.cursor_syntax_info().unwrap().as_deref(),
        Some("constant.numeric.integer.decimal.rust #FF9B54")
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn cursor_syntax_info_reports_scope_and_theme_color() {
    let path =
        std::env::temp_dir().join(format!("nana-cursor-syntax-info-{}.rs", std::process::id()));
    fs::write(&path, "fn main() {}\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    assert!(!editor.show_syntax_info);
    editor.cursor = 0;
    assert_eq!(
        editor.cursor_syntax_info().unwrap().as_deref(),
        Some("storage.type.function.rust #C792EA")
    );
    editor.cursor = 3;
    assert_eq!(
        editor.cursor_syntax_info().unwrap().as_deref(),
        Some("entity.name.function.rust #42E8E0")
    );
    editor.cursor = 12;
    assert_eq!(
        editor.cursor_syntax_info().unwrap().as_deref(),
        Some("EOL (no character)")
    );
    fs::remove_file(path).unwrap();

    let plain_path = std::env::temp_dir().join(format!(
        "nana-cursor-syntax-plain-{}.txt",
        std::process::id()
    ));
    fs::write(&plain_path, "plain text").unwrap();
    let editor = Editor::open(plain_path.clone()).unwrap();
    assert_eq!(editor.cursor_syntax_info().unwrap(), None);
    fs::remove_file(plain_path).unwrap();

    let distant_path = std::env::temp_dir().join(format!(
        "nana-cursor-syntax-distant-{}.rs",
        std::process::id()
    ));
    let distant_source = "fn item() {}\n".repeat(SYNTAX_REPLAY_ROWS_PER_FRAME + 2);
    fs::write(&distant_path, &distant_source).unwrap();
    let mut editor = Editor::open(distant_path.clone()).unwrap();
    editor.line_start = distant_source.rfind('\n').unwrap() + 1;
    editor.cursor = editor.line_start;
    assert_eq!(editor.cursor_syntax_info().unwrap(), None);
    fs::remove_file(distant_path).unwrap();
}

#[test]
fn syntax_highlighting_cache_is_visible_range_scoped_and_invalidated_by_edits() {
    let path = std::env::temp_dir().join(format!("nana-syntax-cache-{}.rs", std::process::id()));
    let source = (0..200)
        .map(|row| format!("fn line_{row}() {{ let value = \"text\"; }}"))
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&path, source).unwrap();

    let mut editor = Editor::open(path.clone()).unwrap();
    let mut offset = 0;
    for _ in 0..24 {
        let (text, next) = editor.document.line_slice(offset, LINE_BYTES).unwrap();
        editor.highlight(offset, &text, next).unwrap();
        offset = next.unwrap();
    }
    assert_eq!(editor.syntax_cache.len(), 24);
    let first_styles = editor.syntax_cache[0].styles.clone();
    editor.move_vertical(true).unwrap();
    editor.insert("// ").unwrap();
    assert_eq!(editor.syntax_cache.len(), 24);
    assert_eq!(editor.syntax_cache[0].styles, first_styles);
    assert!(editor.syntax_cache.iter().skip(1).all(|line| line.stale));
    let (text, next) = editor
        .document
        .line_slice(editor.line_start, LINE_BYTES)
        .unwrap();
    let comment_styles = editor.highlight(editor.line_start, &text, next).unwrap();
    assert_ne!(comment_styles[0], first_styles[0]);
    let mut offset = next.unwrap();
    for _ in 2..24 {
        let (text, next) = editor.document.line_slice(offset, LINE_BYTES).unwrap();
        editor.highlight(offset, &text, next).unwrap();
        offset = next.unwrap();
    }
    assert_eq!(editor.syntax_cache.len(), 24);

    fs::remove_file(path).unwrap();
}

#[test]
fn stale_visible_syntax_colors_remain_until_multicursor_replay_catches_up() {
    let path = std::env::temp_dir().join(format!(
        "nana-syntax-stale-visible-{}.rs",
        std::process::id()
    ));
    let source = (0..180)
        .map(|row| format!("fn line_{row:03}() {{ let value = {row}; }}"))
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&path, source).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    let visible_row = 120;
    let mut offsets = Vec::with_capacity(180);
    let mut at = 0;
    for _ in 0..180 {
        offsets.push(at);
        at = editor.document.next_line(at).unwrap().unwrap_or(at);
    }
    for offset in offsets.iter().skip(visible_row).take(12) {
        let (text, next) = editor.document.line_slice(*offset, LINE_BYTES).unwrap();
        highlight_until_complete(&mut editor, *offset, &text, next).unwrap();
    }
    let old_visible_styles = editor
        .syntax_cache
        .iter()
        .find(|line| line.start == offsets[visible_row])
        .unwrap()
        .styles
        .clone();

    let top_position = TextPosition {
        offset: offsets[0] + 4,
        row: 0,
        col: 4,
    };
    editor.cursor = top_position.offset;
    editor.row = top_position.row;
    editor.line_start = offsets[0];
    editor.col = top_position.col;
    let visible_position = TextPosition {
        offset: offsets[visible_row] + 4,
        row: visible_row,
        col: 4,
    };
    editor.additional_cursors.push(AdditionalCursor {
        position: visible_position,
        anchor: None,
        goal: None,
    });
    editor.insert("/*").unwrap();

    let mapped_visible_start = offsets[visible_row] + 2;
    let stale = editor
        .syntax_cache
        .iter()
        .find(|line| line.start == mapped_visible_start)
        .unwrap();
    assert!(stale.stale);
    editor.syntax_frame_first = true;
    editor.syntax_replay_remaining = 0;
    editor.syntax_replay_pending = false;
    let (text, next) = editor
        .document
        .line_slice(mapped_visible_start, LINE_BYTES)
        .unwrap();
    let displayed = editor.highlight(mapped_visible_start, &text, next).unwrap();
    assert!(editor.syntax_replay_pending);
    assert_eq!(displayed, old_visible_styles);

    let current = highlight_until_complete(&mut editor, mapped_visible_start, &text, next).unwrap();
    assert_ne!(current, old_visible_styles);
    assert!(
        !editor
            .syntax_cache
            .iter()
            .find(|line| line.start == mapped_visible_start)
            .unwrap()
            .stale
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn undo_redo_preserve_syntax_cache_and_checkpoints_before_the_edit() {
    let path =
        std::env::temp_dir().join(format!("nana-undo-syntax-prefix-{}.rs", std::process::id()));
    let source = (0..240)
        .map(|row| format!("fn line_{row}() {{ let value = {row}; }}"))
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&path, &source).unwrap();

    let mut editor = Editor::open(path.clone()).unwrap();
    let mut offsets = Vec::new();
    let mut offset = 0;
    while offset < editor.document.len() {
        offsets.push(offset);
        let (text, next) = editor.document.line_slice(offset, LINE_BYTES).unwrap();
        editor.highlight(offset, &text, next).unwrap();
        offset = next.unwrap_or(editor.document.len());
    }
    let changed_row = 180;
    let preserved_row = 120;
    let changed_start = offsets[changed_row];
    let preserved_start = offsets[preserved_row];
    let original_styles = editor
        .syntax_cache
        .iter()
        .find(|line| line.start == preserved_start)
        .unwrap()
        .styles
        .clone();
    assert!(
        editor
            .syntax_checkpoints
            .iter()
            .any(|state| state.next <= changed_start)
    );
    assert!(
        editor
            .syntax_checkpoints
            .iter()
            .any(|state| state.next > changed_start)
    );

    editor.cursor = changed_start;
    editor.line_start = changed_start;
    editor.row = changed_row;
    editor.col = 0;
    editor
        .execute_editor_command(EditorCommand::Insert("/*".into()))
        .unwrap();
    assert!(
        editor
            .syntax_cache
            .iter()
            .any(|line| line.start == preserved_start && line.styles == original_styles)
    );
    assert!(
        editor
            .syntax_checkpoints
            .iter()
            .all(|state| state.next <= changed_start)
    );

    editor.execute_editor_command(EditorCommand::Undo).unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        source
    );
    assert!(
        editor
            .syntax_cache
            .iter()
            .any(|line| line.start == preserved_start && line.styles == original_styles)
    );
    assert!(
        editor
            .syntax_checkpoints
            .iter()
            .all(|state| state.next <= changed_start)
    );

    editor.execute_editor_command(EditorCommand::Redo).unwrap();
    assert_eq!(
        editor
            .document
            .text(changed_start..changed_start + 2)
            .unwrap(),
        "/*"
    );
    assert!(
        editor
            .syntax_cache
            .iter()
            .any(|line| line.start == preserved_start && line.styles == original_styles)
    );
    assert!(
        editor
            .syntax_checkpoints
            .iter()
            .all(|state| state.next <= changed_start)
    );
    fs::remove_file(path).unwrap();
}
#[test]
fn rust_scroll_parses_new_rows_without_replaying_the_file_prefix() {
    use ratatui::{Terminal, backend::TestBackend};
    for wrapped in [false, true] {
        let path = std::env::temp_dir().join(format!(
            "nana-syntax-scroll-{wrapped}-{}.rs",
            std::process::id()
        ));
        let block = "impl Foo {\n    fn example() {\n        if true {\n            let text = \"日本語の説明文です\";\n        }\n    }\n}\n";
        fs::write(&path, block.repeat(1200)).unwrap();
        let mut editor = Editor::open(path.clone()).unwrap();
        editor.wrap.enabled = wrapped;
        let mut terminal = Terminal::new(TestBackend::new(80, 60)).unwrap();
        terminal.draw(|f| editor.draw(f).unwrap()).unwrap();
        editor.syntax_lines_parsed = 0;
        for _ in 0..600 {
            editor
                .execute_editor_command(EditorCommand::MoveDown)
                .unwrap();
            terminal.draw(|f| editor.draw(f).unwrap()).unwrap();
        }
        eprintln!(
            "wrap={wrapped} 600 down moves: parsed {} lines",
            editor.syntax_lines_parsed
        );
        assert!(
            editor.syntax_lines_parsed <= 1800,
            "wrap={wrapped} parsed={}",
            editor.syntax_lines_parsed
        );
        let before = editor.syntax_lines_parsed;
        editor
            .execute_editor_command(EditorCommand::PageDown)
            .unwrap();
        terminal.draw(|f| editor.draw(f).unwrap()).unwrap();
        assert!(editor.syntax_lines_parsed - before <= 118);
        fs::remove_file(path).unwrap();
    }
}
#[test]
fn rust_up_scroll_reuses_colors_and_restarts_before_the_viewport() {
    use ratatui::{Terminal, backend::TestBackend};
    for wrapped in [false, true] {
        let path = std::env::temp_dir().join(format!(
            "nana-up-scroll-{wrapped}-{}.rs",
            std::process::id()
        ));
        let block = "impl Foo {\n    fn example() {\n        if true {\n            let text = \"日本語の説明文です\";\n        }\n    }\n}\n";
        fs::write(&path, block.repeat(600)).unwrap();
        let mut editor = Editor::open(path.clone()).unwrap();
        editor.sticky_scroll = false;
        editor.wrap.enabled = wrapped;
        let mut terminal = Terminal::new(TestBackend::new(80, 60)).unwrap();
        terminal.draw(|f| editor.draw(f).unwrap()).unwrap();
        for _ in 0..1200 {
            editor.move_vertical(true).unwrap();
            terminal.draw(|f| editor.draw(f).unwrap()).unwrap();
        }
        editor.syntax_lines_parsed = 0;
        for _ in 0..600 {
            editor.move_vertical(false).unwrap();
            terminal.draw(|f| editor.draw(f).unwrap()).unwrap();
            assert!(editor.syntax_state_bytes() <= SYNTAX_STATE_BYTES);
            assert!(
                editor.syntax_lines_parsed <= 856,
                "wrap={wrapped} parsed={}",
                editor.syntax_lines_parsed
            );
        }
        eprintln!(
            "wrap={wrapped} 600 up moves: parsed {} lines",
            editor.syntax_lines_parsed
        );
        assert!(
            editor.syntax_lines_parsed <= 856,
            "wrap={wrapped} parsed={}",
            editor.syntax_lines_parsed
        );
        editor.syntax_lines_parsed = 0;
        for _ in 0..5 {
            editor.move_vertical(true).unwrap();
            terminal.draw(|f| editor.draw(f).unwrap()).unwrap();
            editor.move_vertical(false).unwrap();
            terminal.draw(|f| editor.draw(f).unwrap()).unwrap();
        }
        assert_eq!(editor.syntax_lines_parsed, 0);
        fs::remove_file(path).unwrap();
    }
}
#[test]
fn rust_page_up_keeps_checkpoint_replay_bounded_after_long_descent() {
    use ratatui::{Terminal, backend::TestBackend};
    for wrapped in [false, true] {
        let path = std::env::temp_dir().join(format!(
            "nana-page-up-checkpoints-{wrapped}-{}.rs",
            std::process::id()
        ));
        let block = "impl Foo {\n    fn example() {\n        if true {\n            let text = \"日本語の説明文です\";\n        }\n    }\n}\n";
        fs::write(&path, block.repeat(600)).unwrap();
        let mut editor = Editor::open(path.clone()).unwrap();
        editor.wrap.enabled = wrapped;
        let mut terminal = Terminal::new(TestBackend::new(80, 60)).unwrap();
        terminal.draw(|f| editor.draw(f).unwrap()).unwrap();
        for _ in 0..4000 {
            editor.move_vertical(true).unwrap();
            terminal.draw(|f| editor.draw(f).unwrap()).unwrap();
        }
        assert_eq!(editor.row, 4000, "wrap={wrapped}");

        editor.syntax_lines_parsed = 0;
        let mut max_parsed_per_page = 0;
        let max_page_ups = 4000usize.div_ceil(editor.page_rows) + 4;
        for _ in 0..max_page_ups {
            if editor.row == 0 {
                break;
            }
            let before = editor.syntax_lines_parsed;
            editor
                .execute_editor_command(EditorCommand::PageUp)
                .unwrap();
            terminal.draw(|f| editor.draw(f).unwrap()).unwrap();
            let parsed = editor.syntax_lines_parsed - before;
            max_parsed_per_page = max_parsed_per_page.max(parsed);
            assert!(editor.syntax_state_bytes() <= SYNTAX_STATE_BYTES);
        }
        assert_eq!(editor.row, 0, "wrap={wrapped}");
        eprintln!("wrap={wrapped} 4000-row PageUp max replay: {max_parsed_per_page} lines");
        assert!(
            max_parsed_per_page <= 512,
            "wrap={wrapped} max PageUp replay={max_parsed_per_page} lines"
        );
        fs::remove_file(path).unwrap();
    }
}
#[test]
fn syntax_backward_prefetch_keeps_multiline_context_and_edit_invalidation() {
    use ratatui::{Terminal, backend::TestBackend};
    let path = std::env::temp_dir().join(format!("nana-back-context-{}.rs", std::process::id()));
    let source = format!(
        "/* open\n{}*/\nfn outside() {{}}\n",
        "inside comment\n".repeat(30)
    )
    .repeat(16);
    fs::write(&path, &source).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    let set = SyntaxSet::load_defaults_newlines();
    let theme = ThemeSet::load_defaults().themes["base16-ocean.dark"].clone();
    editor.syntax_theme = Some(theme.clone());
    let mut reference = HighlightLines::new(set.find_syntax_by_extension("rs").unwrap(), &theme);
    let mut expected = Vec::new();
    for text in source.lines() {
        let line = format!("{text}\n");
        expected.push(syntax_styles(
            &line,
            reference.highlight_line(&line, &set).unwrap(),
        ));
    }
    let mut terminal = Terminal::new(TestBackend::new(80, 60)).unwrap();
    terminal.draw(|f| editor.draw(f).unwrap()).unwrap();
    for _ in 0..450 {
        editor.move_vertical(true).unwrap();
        terminal.draw(|f| editor.draw(f).unwrap()).unwrap();
    }
    for _ in 0..200 {
        editor.move_vertical(false).unwrap();
        terminal.draw(|f| editor.draw(f).unwrap()).unwrap();
        let (text, next) = editor
            .document
            .line_slice(editor.top_offset, LINE_BYTES)
            .unwrap();
        assert_eq!(
            editor.highlight(editor.top_offset, &text, next).unwrap(),
            expected[editor.top_row],
            "row={}",
            editor.top_row
        );
    }
    for _ in 0..3 {
        editor
            .execute_editor_command(EditorCommand::PageUp)
            .unwrap();
        terminal.draw(|f| editor.draw(f).unwrap()).unwrap();
        let (text, next) = editor
            .document
            .line_slice(editor.top_offset, LINE_BYTES)
            .unwrap();
        assert_eq!(
            editor.highlight(editor.top_offset, &text, next).unwrap(),
            expected[editor.top_row]
        );
    }
    let edit_start = editor.line_start;
    editor.insert("/* nested ").unwrap();
    assert!(
        editor
            .syntax_checkpoints
            .iter()
            .all(|state| state.next <= edit_start)
    );
    let mut reference = HighlightLines::new(set.find_syntax_by_extension("rs").unwrap(), &theme);
    let mut at = 0;
    for row in 0..=editor.row + 70 {
        let (text, next) = editor.document.line_slice(at, LINE_BYTES).unwrap();
        let line = format!("{text}\n");
        let styles = syntax_styles(&line, reference.highlight_line(&line, &set).unwrap());
        if row >= editor.row {
            assert_eq!(
                editor.highlight(at, &text, next).unwrap(),
                styles,
                "after edit row={row}"
            );
        }
        at = next.unwrap();
    }
    fs::remove_file(path).unwrap();
}
#[test]
fn syntax_scroll_stays_bounded_when_the_view_exceeds_the_color_cache() {
    use ratatui::{Terminal, backend::TestBackend};
    for (height, long_rows) in [(160u16, false), (60u16, true)] {
        let path = std::env::temp_dir().join(format!(
            "nana-syntax-budget-{height}-{}.rs",
            std::process::id()
        ));
        let row = if long_rows {
            format!("//{}\n", " ".repeat(2400))
        } else {
            "fn main() {}\n".into()
        };
        fs::write(&path, row.repeat(3000)).unwrap();
        let mut editor = Editor::open(path.clone()).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(80, height)).unwrap();
        terminal.draw(|f| editor.draw(f).unwrap()).unwrap();
        if long_rows {
            assert!(editor.syntax_cache.len() < editor.page_rows);
        }
        editor.syntax_lines_parsed = 0;
        for _ in 0..10 {
            editor
                .execute_editor_command(EditorCommand::MoveDown)
                .unwrap();
            terminal.draw(|f| editor.draw(f).unwrap()).unwrap();
        }
        assert!(
            editor.syntax_lines_parsed <= 10 * usize::from(height) * 2,
            "steady height={height} parsed={}",
            editor.syntax_lines_parsed
        );
        editor.syntax_lines_parsed = 0;
        for _ in 0..10 {
            editor
                .execute_editor_command(EditorCommand::PageDown)
                .unwrap();
            terminal.draw(|f| editor.draw(f).unwrap()).unwrap();
            assert!(editor.syntax_state_bytes() <= SYNTAX_STATE_BYTES);
            assert!(editor.syntax_cache.len() <= SYNTAX_ROWS);
            assert!(
                editor
                    .syntax_cache
                    .iter()
                    .map(|line| line.styles.len() * std::mem::size_of::<SyntaxStyle>())
                    .sum::<usize>()
                    <= SYNTAX_BYTES
            );
        }
        assert!(editor.syntax_lines_parsed <= 10 * usize::from(height) * 2);
        if !long_rows {
            editor.line_start = editor
                .document
                .line_start(editor.document.editable_end().unwrap())
                .unwrap();
            editor.cursor = editor.line_start;
            editor.row = 2999;
            editor.col = 0;
            terminal.draw(|f| editor.draw(f).unwrap()).unwrap();
            editor.syntax_lines_parsed = 0;
            for command in [EditorCommand::MoveDown, EditorCommand::PageDown] {
                editor.execute_editor_command(command).unwrap();
                terminal.draw(|f| editor.draw(f).unwrap()).unwrap();
            }
            assert_eq!(editor.row, 2999);
            assert!(editor.syntax_lines_parsed <= usize::from(height) * 4);
        }
        fs::remove_file(path).unwrap();
    }
}
#[test]
fn syntax_scroll_preserves_context_and_invalidates_colors_after_reverse_and_edit() {
    let path = std::env::temp_dir().join(format!("nana-syntax-context-{}.rs", std::process::id()));
    let source = format!(
        "fn before() {{}}\n/* comment\n{}*/\nfn after() {{}}\n",
        "inside\n".repeat(200)
    );
    fs::write(&path, &source).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    let theme = ThemeSet::load_defaults().themes["base16-ocean.dark"].clone();
    editor.syntax_theme = Some(theme.clone());
    let mut offsets = Vec::new();
    let mut at = 0;
    for _ in 0..204 {
        offsets.push(at);
        let (text, next) = editor.document.line_slice(at, LINE_BYTES).unwrap();
        editor.highlight(at, &text, next).unwrap();
        at = next.unwrap();
    }
    // A backwards request mixes the color cache's insertion order.
    editor.syntax_frame_first = true;
    let (text, next) = editor.document.line_slice(offsets[20], LINE_BYTES).unwrap();
    editor.highlight(offsets[20], &text, next).unwrap();
    editor.cursor = offsets[1];
    editor.row = 1;
    editor.col = 0;
    editor.line_start = offsets[1];
    editor
        .replace_range(editor.position(), offsets[2], "// comment\n")
        .unwrap();
    assert!(editor.syntax_frontier.is_none());
    assert!(editor.syntax_viewport.is_none());
    let set = SyntaxSet::load_defaults_newlines();
    let mut reference = HighlightLines::new(set.find_syntax_by_extension("rs").unwrap(), &theme);
    at = 0;
    for row in 0..204 {
        let (text, next) = editor.document.line_slice(at, LINE_BYTES).unwrap();
        let line = format!("{text}\n");
        let expected = syntax_styles(&line, reference.highlight_line(&line, &set).unwrap());
        if [0, 20, 150, 202, 203].contains(&row) {
            assert_eq!(
                highlight_until_complete(&mut editor, at, &text, next).unwrap(),
                expected,
                "row={row}"
            );
        }
        at = next.unwrap();
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn syntax_cache_stays_bounded_after_scrolling_and_reparses_multiline_context() {
    let path = std::env::temp_dir().join(format!("nana-syntax-window-{}.rs", std::process::id()));
    let source = format!(
        "/* start\n{}*/\nfn after() {{}}\n",
        "inside comment\n".repeat(600)
    );
    fs::write(&path, &source).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    let mut offset = 0;
    let mut first_comment = None;
    for row in 0..603 {
        let (text, next) = editor.document.line_slice(offset, LINE_BYTES).unwrap();
        let styles = editor.highlight(offset, &text, next).unwrap();
        if row == 1 {
            first_comment = Some(styles[0]);
        }
        if row == 590 {
            assert_eq!(Some(styles[0]), first_comment);
        }
        if row == 602 {
            assert_ne!(Some(styles[0]), first_comment);
        }
        assert!(editor.syntax_cache.len() <= SYNTAX_ROWS);
        assert!(
            editor
                .syntax_cache
                .iter()
                .map(|cached| cached.styles.len() * std::mem::size_of::<SyntaxStyle>())
                .sum::<usize>()
                <= SYNTAX_BYTES
        );
        offset = next.unwrap();
    }
    let offset = editor.document.next_line(0).unwrap().unwrap();
    let (text, next) = editor.document.line_slice(offset, LINE_BYTES).unwrap();
    assert_eq!(
        Some(editor.highlight(offset, &text, next).unwrap()[0]),
        first_comment
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn deeply_nested_syntax_uses_the_larger_bounded_state_and_keeps_text_editable() {
    let path = std::env::temp_dir().join(format!("nana-deep-syntax-{}.rs", std::process::id()));
    fs::write(&path, "/* nested \n".repeat(30000)).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    let mut at = 0;
    for _ in 0..30000 {
        let (text, next) = editor.document.line_slice(at, LINE_BYTES).unwrap();
        editor.highlight(at, &text, next).unwrap();
        assert!(editor.syntax_state_bytes() <= SYNTAX_STATE_BYTES);
        if editor.syntax_plain_from.is_some() {
            break;
        }
        at = next.unwrap();
    }
    assert!(editor.syntax_plain_from.is_none());
    assert_eq!(editor.syntax_lines_parsed, 30000);
    editor.insert("// edit\n").unwrap();
    editor.document.save().unwrap();
    assert!(
        fs::read_to_string(&path)
            .unwrap()
            .starts_with("// edit\n/* nested ")
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn hcl_multiline_edits_undo_redo_and_replay_remain_bounded() {
    for (kind, opening, closing) in [("heredoc", "text = <<END", "END"), ("comment", "/*", "*/")] {
        let path =
            std::env::temp_dir().join(format!("nana-hcl-replay-{kind}-{}.tf", std::process::id()));
        let source = format!(
            "{opening}\n{}{closing}\nenabled = true\n",
            "inside ${false}\n".repeat(200)
        );
        fs::write(&path, &source).unwrap();
        let mut editor = Editor::open(path.clone()).unwrap();
        // Commenting out the multiline opener changes subsequent lexical context.
        // Compare incremental results with a fresh parser after each history step.
        let mut previous_body_styles = None;
        for step in 0..4 {
            match step {
                1 => {
                    editor
                        .execute_editor_command(EditorCommand::Insert("# ".into()))
                        .unwrap();
                }
                2 => {
                    editor.execute_editor_command(EditorCommand::Undo).unwrap();
                }
                3 => {
                    editor.execute_editor_command(EditorCommand::Redo).unwrap();
                }
                _ => {}
            }
            let set = load_syntax_set();
            let theme = editor.syntax_theme.clone().unwrap();
            let mut reference =
                HighlightLines::new(set.find_syntax_by_name("HCL").unwrap(), &theme);
            let mut offset = 0;
            let mut row = 0;
            while offset < editor.document.len() {
                let (text, next) = editor.document.line_slice(offset, LINE_BYTES).unwrap();
                let line = format!("{text}\n");
                let expected = syntax_styles(&line, reference.highlight_line(&line, &set).unwrap());
                // A distant request must catch up without exceeding the frame budget.
                let last_line = next.is_none_or(|next| next >= editor.document.len());
                let inside_line = row == 1;
                if offset == 0 || inside_line || last_line {
                    let mut frames = 0;
                    let styles = loop {
                        frames += 1;
                        assert!(frames < 100, "HCL replay did not finish");
                        editor.syntax_frame_first = true;
                        editor.syntax_replay_remaining = SYNTAX_REPLAY_ROWS_PER_FRAME;
                        editor.syntax_replay_pending = false;
                        editor.syntax_lines_parsed = 0;
                        let styles = editor.highlight(offset, &text, next).unwrap();
                        assert!(editor.syntax_lines_parsed <= SYNTAX_REPLAY_ROWS_PER_FRAME);
                        assert!(editor.syntax_state_bytes() <= SYNTAX_STATE_BYTES);
                        if !editor.syntax_replay_pending {
                            break styles;
                        }
                    };
                    assert_eq!(styles, expected, "step={step}, offset={offset}");
                    if inside_line
                        && let Some(previous) = previous_body_styles.replace(styles.clone())
                    {
                        assert_ne!(
                            previous, styles,
                            "changing multiline context must change the body's colors"
                        );
                    }
                }
                offset = next.unwrap_or(editor.document.len());
                row += 1;
            }
            let actual = editor.document.text(0..editor.document.len()).unwrap();
            assert_eq!(
                actual,
                if step == 0 || step == 2 {
                    source.clone()
                } else {
                    format!("# {source}")
                }
            );
        }
        fs::remove_file(path).unwrap();
    }
}
