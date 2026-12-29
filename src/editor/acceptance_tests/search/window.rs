use super::*;

const STEP: usize = 16 * 1024;

fn fixture(name: &str, text: &str) -> Editor {
    let path = std::env::temp_dir().join(format!(
        "nana-search-window-{name}-{}.txt",
        std::process::id()
    ));
    fs::write(&path, text).unwrap();
    let editor = Editor::open(path.clone()).unwrap();
    fs::remove_file(path).unwrap();
    editor
}

fn assert_range(
    editor: &Editor,
    pattern: &str,
    start: usize,
    end: usize,
    expected: Option<(usize, usize)>,
) {
    let regex = regex::Regex::new(pattern).unwrap();
    assert_eq!(
        editor.find_incremental_match(start, end, &regex).unwrap(),
        expected,
        "forward {pattern:?} in {start}..{end}"
    );
    assert_eq!(
        editor
            .find_incremental_match_backward(start, end, &regex, true)
            .unwrap(),
        expected,
        "backward {pattern:?} in {start}..{end}"
    );
}

#[test]
fn regex_window_short_matches_cross_core_and_lookahead_boundaries() {
    for offset in [
        STEP - 1,
        STEP,
        STEP + 1,
        STEP * 2 - 1,
        STEP * 2,
        STEP * 2 + 1,
    ] {
        let source = format!("{}needle{}", "x".repeat(offset), "y".repeat(STEP * 2));
        let editor = fixture(&format!("ascii-{offset}"), &source);
        assert_range(
            &editor,
            "needle",
            0,
            source.len(),
            Some((offset, offset + 6)),
        );
    }
}

#[test]
fn regex_window_keeps_utf8_context_and_match_boundaries() {
    for glyph in ["¢", "界", "🙂"] {
        for offset in [STEP - 1, STEP * 2 - 1] {
            let needle = format!("{glyph}needle{glyph}");
            let source = format!("{}{needle}{}", "x".repeat(offset), "y".repeat(STEP * 2));
            let editor = fixture(&format!("utf8-{glyph}-{offset}"), &source);
            assert_range(
                &editor,
                &regex::escape(&needle),
                0,
                source.len(),
                Some((offset, offset + needle.len())),
            );
        }
    }
}

#[test]
fn regex_window_overlap_is_not_a_match_length_limit() {
    let source = "a".repeat(STEP + 1);
    let editor = fixture("long-match", &source);
    assert_range(&editor, r"\Aa+\z", 0, source.len(), Some((0, source.len())));
}

#[test]
fn regex_window_context_keeps_early_search_reads_bounded() {
    for length in [8 * 1024 * 1024u64, 8 * 1024 * 1024 * 1024u64] {
        let path = std::env::temp_dir().join(format!(
            "nana-search-read-budget-{}-{length}.txt",
            std::process::id()
        ));
        let mut file = File::create(&path).unwrap();
        file.set_len(length).unwrap();
        file.seek(std::io::SeekFrom::Start((STEP * 2 - 1) as u64))
            .unwrap();
        file.write_all(b"needle").unwrap();
        let editor = Editor::open(path.clone()).unwrap();
        for mode in [SearchMode::CaseSensitive, SearchMode::Regex] {
            editor.document.bytes_read.set(0);
            let regex = Editor::compile_search_regex("needle", mode).unwrap();
            assert_eq!(
                editor
                    .find_incremental_match(0, editor.document.len(), &regex)
                    .unwrap(),
                Some((STEP * 2 - 1, STEP * 2 + 5))
            );
            // Two bounded text windows plus UTF-8 context probes through
            // Document::byte's whole 16 KiB page cache remain size-independent.
            assert!(
                editor.document.bytes_read.get() <= 256 * 1024,
                "length={length}, mode={mode:?}, reads={}",
                editor.document.bytes_read.get()
            );
        }
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn regex_anchors_use_document_and_line_boundaries_not_search_regions() {
    let source = "prefixneedle suffix\nneedle\r\nend";
    let editor = fixture("anchors", source);
    for pattern in ["^needle", r"\Aneedle"] {
        assert_range(&editor, pattern, 6, source.len(), None);
    }
    for pattern in ["prefix$", r"prefix\z"] {
        assert_range(&editor, pattern, 0, 6, None);
    }
    assert_range(&editor, "^prefix", 0, source.len(), Some((0, 6)));
    assert_range(&editor, r"\Aprefix", 0, source.len(), Some((0, 6)));
    assert_range(
        &editor,
        "end$",
        0,
        source.len(),
        Some((source.len() - 3, source.len())),
    );
    assert_range(
        &editor,
        r"end\z",
        0,
        source.len(),
        Some((source.len() - 3, source.len())),
    );
    assert_range(&editor, "(?m)^needle", 6, source.len(), Some((20, 26)));
    assert_range(&editor, "(?mR)^needle$", 6, source.len(), Some((20, 26)));
    assert_range(&editor, "(?m)prefix$", 0, 6, None);
    assert_range(&editor, "(?m)needle$", 6, 12, None);
}

#[test]
fn regex_word_boundaries_keep_adjacent_unicode_context() {
    let source = "界needle界 needle!";
    let editor = fixture("word-boundary", source);
    assert_range(
        &editor,
        r"\bneedle",
        "界".len(),
        source.len(),
        Some((13, 19)),
    );
    assert_range(&editor, r"needle\b", 0, "界needle".len(), None);
}

#[test]
fn regex_empty_eof_anchors_and_empty_document_are_searchable() {
    for source in ["", "界🙂"] {
        let editor = fixture(&format!("eof-{}", source.len()), source);
        for pattern in ["$", r"\z"] {
            assert_range(
                &editor,
                pattern,
                0,
                source.len(),
                Some((source.len(), source.len())),
            );
        }
    }
}

#[test]
fn regex_window_anchors_keep_real_line_edges_across_scan_boundaries() {
    for offset in [
        STEP - 1,
        STEP,
        STEP + 1,
        STEP * 2 - 1,
        STEP * 2,
        STEP * 2 + 1,
    ] {
        let source = format!("{}\nneedle\n{}", "x".repeat(offset - 1), "y".repeat(STEP));
        let editor = fixture(&format!("line-anchor-{offset}"), &source);
        assert_range(
            &editor,
            "(?m)^needle$",
            0,
            source.len(),
            Some((offset, offset + 6)),
        );
        for pattern in ["^needle", r"\Aneedle", "needle$", r"needle\z"] {
            assert_range(&editor, pattern, 0, source.len(), None);
        }
    }
    let source = format!("{}\r\nneedle\r\nend", "x".repeat(STEP - 1));
    let editor = fixture("crlf-line-anchor", &source);
    assert_range(
        &editor,
        "(?mR)^needle$",
        0,
        source.len(),
        Some((STEP + 1, STEP + 7)),
    );
}

#[test]
fn regex_navigation_from_mid_line_uses_real_anchors_and_wraps() {
    let mut editor = fixture("anchor-navigation", "skip\nneedle\nskip\nneedle\nend");
    editor.set_position(editor.position_at(7).unwrap()).unwrap();
    editor
        .execute_editor_command(EditorCommand::StartSearch)
        .unwrap();
    let search = editor.incremental_search.as_mut().unwrap();
    search.mode = SearchMode::Regex;
    search.input.set_text("(?m)^needle$".to_owned());
    editor.update_incremental_search().unwrap();
    assert_eq!(
        editor.incremental_search.as_ref().unwrap().matched,
        Some((17, 23))
    );
    editor.navigate_incremental_search(true).unwrap();
    assert_eq!(
        editor.incremental_search.as_ref().unwrap().matched,
        Some((5, 11))
    );
    editor.navigate_incremental_search(false).unwrap();
    assert_eq!(
        editor.incremental_search.as_ref().unwrap().matched,
        Some((17, 23))
    );
    editor.cancel_incremental_search().unwrap();
    assert_eq!(editor.cursor, 7);
}

#[test]
fn regex_search_start_and_wrap_do_not_create_document_anchors() {
    for (case, (query, expected)) in [
        ("^needle", None),
        (r"\Aneedle", None),
        ("prefix$", None),
        (r"prefix\z", None),
        (r"\Aprefix", Some((0, 6))),
    ]
    .into_iter()
    .enumerate()
    {
        let mut editor = fixture(&format!("origin-{case}"), "prefixneedle suffix");
        editor.set_position(editor.position_at(6).unwrap()).unwrap();
        editor
            .execute_editor_command(EditorCommand::StartSearch)
            .unwrap();
        let search = editor.incremental_search.as_mut().unwrap();
        search.mode = SearchMode::Regex;
        search.input.set_text(query.to_owned());
        editor.update_incremental_search().unwrap();
        assert_eq!(
            editor.incremental_search.as_ref().unwrap().matched,
            expected,
            "{query}"
        );
    }
}

#[test]
fn regex_empty_match_navigation_reaches_eof_and_wraps_in_both_directions() {
    let mut editor = fixture("empty-navigation", "a界");
    editor
        .execute_editor_command(EditorCommand::StartSearch)
        .unwrap();
    let search = editor.incremental_search.as_mut().unwrap();
    search.mode = SearchMode::Regex;
    search.input.set_text("(?:)".to_owned());
    editor.update_incremental_search().unwrap();
    for expected in [1, 4, 0] {
        editor.navigate_incremental_search(true).unwrap();
        assert_eq!(
            editor.incremental_search.as_ref().unwrap().matched,
            Some((expected, expected))
        );
    }
    for expected in [4, 1, 0] {
        editor.navigate_incremental_search(false).unwrap();
        assert_eq!(
            editor.incremental_search.as_ref().unwrap().matched,
            Some((expected, expected))
        );
    }
}

#[test]
fn regex_backward_iteration_keeps_nonempty_empty_adjacency_semantics() {
    let source = "abc";
    let editor = fixture("adjacent-empty", source);
    let regex = regex::Regex::new("a*").unwrap();
    let expected = regex
        .find_iter(source)
        .last()
        .map(|found| (found.start(), found.end()));
    assert_eq!(
        editor
            .find_incremental_match_backward(0, source.len(), &regex, true)
            .unwrap(),
        expected
    );
}

#[test]
fn regex_window_notice_is_limited_to_regex_modes_and_keeps_input_state() {
    let (mut editor, mut terminal) = wrap_fixture("search-window-notice", "needle\n", 100, 4);
    editor
        .execute_editor_command(EditorCommand::StartSearch)
        .unwrap();
    for mode in [
        SearchMode::CaseSensitive,
        SearchMode::CaseInsensitive,
        SearchMode::Regex,
        SearchMode::RegexCaseInsensitive,
    ] {
        let search = editor.incremental_search.as_mut().unwrap();
        search.mode = mode;
        search.input.set_text("needle".to_owned());
        search.input.end(false);
        editor.update_incremental_search().unwrap();
        let matched = editor.incremental_search.as_ref().unwrap().matched;
        let cursor = editor.cursor;
        terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
        let line = buffer_line(&terminal, 3);
        assert_eq!(line.contains("(windowed: 16 KiB overlap)"), mode.is_regex());
        assert_eq!(editor.incremental_search.as_ref().unwrap().matched, matched);
        assert_eq!(editor.cursor, cursor);
        assert_eq!(
            terminal.get_cursor_position().unwrap().x as usize,
            format!(" {}: needle", mode.label()).len()
        );
    }
    for query in ["(", "absent"] {
        let search = editor.incremental_search.as_mut().unwrap();
        search.mode = SearchMode::Regex;
        search.input.set_text(query.to_owned());
        editor.update_incremental_search().unwrap();
        terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
        let line = buffer_line(&terminal, 3);
        assert!(line.contains("(windowed: 16 KiB overlap)"));
        assert!(line.contains(if query == "(" {
            "(invalid regex)"
        } else {
            "(no match)"
        }));
        assert_eq!(
            editor.document.text(0..editor.document.len()).unwrap(),
            "needle\n"
        );
    }
}
