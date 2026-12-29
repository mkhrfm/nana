use super::*;
use ratatui::{Terminal, backend::TestBackend, buffer::Buffer};

fn draw(e: &mut Editor, t: &mut Terminal<TestBackend>) -> Buffer {
    t.draw(|frame| e.draw(frame).unwrap()).unwrap();
    t.backend().buffer().clone()
}

fn check(e: &mut Editor, t: &mut Terminal<TestBackend>, offset: usize, target: Option<(u16, u16)>) {
    e.set_position(e.position_at(offset).unwrap()).unwrap();
    draw(e, t);
    e.highlight_matching_brackets = false;
    draw(e, t);
    e.document.bytes_read.set(0);
    let before = draw(e, t);
    let reads = e.document.bytes_read.get();
    let parsed = e.syntax_lines_parsed;
    e.highlight_matching_brackets = true;
    e.document.bytes_read.set(0);
    let after = draw(e, t);
    assert_eq!(e.document.bytes_read.get(), reads);
    assert_eq!(e.syntax_lines_parsed, parsed);
    if let Some(xy) = target {
        assert_ne!(
            before[xy].bg, after[xy].bg,
            "offset {offset}, target {xy:?}"
        );
        assert_eq!(before[xy].fg, after[xy].fg);
    } else {
        assert_eq!(before, after, "offset {offset}");
    }
}

#[test]
fn bracket_matches_nested_in_both_directions_and_layouts() {
    let text = "「a([x])\r\n\r\n日」z\n([)]\n(\u{301})\n";
    let (mut e, mut t) = wrap_fixture("pairs-nested", text, 22, 9);
    e.show_line_numbers = false;
    assert!(e.highlight_matching_brackets);
    for wrap in [true, false] {
        e.execute_editor_command(EditorCommand::SetWrap(wrap))
            .unwrap();
        check(&mut e, &mut t, 0, Some((2, 2)));
        check(&mut e, &mut t, text.find('」').unwrap(), Some((0, 0)));
        check(&mut e, &mut t, 4, Some((7, 0)));
        check(&mut e, &mut t, 7, Some((4, 0)));
        for ch in ["z", "([)]", ")]", "(\u{301}"] {
            check(&mut e, &mut t, text.find(ch).unwrap(), None);
        }
    }
}

#[test]
fn bracket_matches_clear_on_multiple_cursors_selection_search_and_movement() {
    let (mut e, mut t) = wrap_fixture("pairs-disabled", "(a) [b]\n", 20, 5);
    e.show_line_numbers = false;
    let on = draw(&mut e, &mut t);
    e.additional_cursors
        .push(AdditionalCursor::at(e.position_at(4).unwrap()));
    assert!(crate::editor::bracket_matches::Brackets::for_editor(&e).is_none());
    let off = draw(&mut e, &mut t);
    assert_ne!(on[(2, 0)].bg, off[(2, 0)].bg);
    assert_eq!(on[(6, 0)], off[(6, 0)]);
    e.additional_cursors.clear();
    assert_eq!(draw(&mut e, &mut t)[(2, 0)], on[(2, 0)]);
    e.set_position(e.position_at(1).unwrap()).unwrap();
    assert_eq!(draw(&mut e, &mut t)[(2, 0)], off[(2, 0)]);
    e.set_position(e.position_at(0).unwrap()).unwrap();
    e.selection = Some(e.position_at(1).unwrap());
    assert_eq!(draw(&mut e, &mut t)[(2, 0)], off[(2, 0)]);
    e.selection = Some(e.position_at(0).unwrap());
    assert_eq!(draw(&mut e, &mut t)[(2, 0)], on[(2, 0)]);
    e.selection = None;
    e.execute_editor_command(EditorCommand::StartSearch)
        .unwrap();
    assert_eq!(draw(&mut e, &mut t)[(2, 0)], off[(2, 0)]);
}

#[test]
fn bracket_matches_skip_rust_comments_and_strings_and_follow_language_settings() {
    let text = "{\n  let s = \"日}\"; // }\n  /* {\n   } */\n}\n";
    let (mut e, mut t) = wrap_fixture("pairs-scopes", text, 32, 9);
    let settings = Settings::parse("[settings.common]\nhighlight-matching-brackets=false\n[settings.rust]\nhighlight-matching-brackets=true", "test").unwrap();
    e.apply_settings(&settings);
    e.settings = settings;
    assert!(!e.highlight_matching_brackets);
    e.execute_editor_command(EditorCommand::SetLanguageMode(LanguageMode::Rust))
        .unwrap();
    assert!(e.highlight_matching_brackets);
    assert!(Settings::parse("[settings.common]\nhighlight-matching-brackets=1", "test").is_err());
    e.show_line_numbers = false;
    for wrap in [true, false] {
        e.execute_editor_command(EditorCommand::SetWrap(wrap))
            .unwrap();
        check(&mut e, &mut t, 0, Some((0, 4)));
        check(&mut e, &mut t, text.rfind('}').unwrap(), Some((0, 0)));
        check(&mut e, &mut t, text.find('}').unwrap(), None);
        check(&mut e, &mut t, text.find("{\n   }").unwrap(), None);
    }
}

#[test]
fn bracket_matches_cross_wrap_but_never_clipped_text() {
    let text = "(abcdefghijk)\n)\n";
    let (mut e, mut t) = wrap_fixture("pairs-clip", text, 10, 6);
    e.show_line_numbers = false;
    check(&mut e, &mut t, 0, Some((2, 1)));
    check(&mut e, &mut t, 12, Some((0, 0)));
    e.execute_editor_command(EditorCommand::SetWrap(false))
        .unwrap();
    check(&mut e, &mut t, 0, None);
    check(&mut e, &mut t, 14, None);
    let (mut e, mut t) = wrap_fixture("pairs-narrow", "(\n「\n)\n", 1, 10);
    e.show_line_numbers = false;
    check(&mut e, &mut t, 0, None);
    check(&mut e, &mut t, 6, None);
}

#[test]
fn bracket_matches_survive_many_exclusions_and_color_cache_eviction() {
    let text = format!(
        "() // {}\n{}\n{}\n",
        ")".repeat(200),
        "a".repeat(60000),
        "b".repeat(60000)
    );
    let (mut e, mut t) = wrap_fixture("pairs-eviction", &text, 32, 6);
    e.execute_editor_command(EditorCommand::SetWrap(false))
        .unwrap();
    e.execute_editor_command(EditorCommand::SetLanguageMode(LanguageMode::Rust))
        .unwrap();
    e.show_line_numbers = false;
    let b = draw(&mut e, &mut t);
    assert!(!e.syntax_cache.iter().any(|line| line.start == 0));
    assert_ne!(b[(1, 0)].bg, b[(2, 0)].bg);
}

#[test]
fn bracket_matches_require_current_syntax_information() {
    let (mut e, mut t) = wrap_fixture("pairs-unknown", "()\n", 20, 5);
    e.execute_editor_command(EditorCommand::SetLanguageMode(LanguageMode::Rust))
        .unwrap();
    e.show_line_numbers = false;
    check(&mut e, &mut t, 0, Some((1, 0)));
    e.syntax_plain_from = Some(0);
    check(&mut e, &mut t, 0, None);
}

#[test]
fn bracket_matches_limit_work_and_fall_back_to_underline() {
    for (count, visible) in [(4094, true), (4095, false)] {
        let text = format!("({})", "a".repeat(count));
        let (mut e, mut t) = wrap_fixture("pairs-limit", &text, 4100, 4);
        e.show_line_numbers = false;
        e.execute_editor_command(EditorCommand::SetWrap(false))
            .unwrap();
        check(
            &mut e,
            &mut t,
            0,
            visible.then_some(((count + 1) as u16, 0)),
        );
    }
    let (mut e, mut t) = wrap_fixture("pairs-underline", "(\n)\n", 20, 5);
    e.show_line_numbers = false;
    e.syntax_theme.as_mut().unwrap().settings.background = None;
    assert!(
        draw(&mut e, &mut t)[(0, 1)]
            .modifier
            .contains(Modifier::UNDERLINED)
    );
}

#[test]
#[ignore = "manual release drawing benchmark"]
fn bracket_matches_benchmark() {
    for (name, text, wrap) in [
        (
            "source",
            "fn main() { let x = foo(1); }\n".repeat(60),
            false,
        ),
        ("scroll", "{ let x = (1, 2); /* } */ }\n".repeat(300), false),
        ("dense", "()[]{}".repeat(1000), true),
        (
            "nested",
            format!("{}{}", "(".repeat(1800), ")".repeat(1800)),
            true,
        ),
        ("long", format!("({})", "x".repeat(100000)), false),
        ("wrapped", format!("({})", "x".repeat(5000)), true),
        ("large", "(some text)\n".repeat(700000), false),
    ] {
        let mut cases = [false, true].map(|enabled| {
            let (mut e, t) = wrap_fixture(name, &text, 120, 40);
            if matches!(name, "source" | "scroll") {
                e.execute_editor_command(EditorCommand::SetLanguageMode(LanguageMode::Rust))
                    .unwrap();
            }
            e.execute_editor_command(EditorCommand::SetWrap(wrap))
                .unwrap();
            e.highlight_matching_brackets = enabled;
            (e, t)
        });
        let mut samples = [vec![], vec![]];
        let mut deltas = vec![];
        for i in 0..220 {
            let pos = if name == "source" {
                [7, 8, 9, 10][i % 4]
            } else {
                i % 2
            };
            let mut elapsed = [0i64; 2];
            for enabled in [i % 2 == 0, i % 2 != 0] {
                let (e, t) = &mut cases[enabled as usize];
                let start = Instant::now();
                if name == "scroll" {
                    e.move_vertical(true).unwrap();
                } else {
                    e.set_position(e.position_at(pos).unwrap()).unwrap();
                }
                t.draw(|frame| e.draw(frame).unwrap()).unwrap();
                elapsed[enabled as usize] = start.elapsed().as_nanos() as i64;
            }
            if i >= 20 {
                for k in 0..2 {
                    samples[k].push(elapsed[k]);
                }
                deltas.push(elapsed[1] - elapsed[0]);
            }
        }
        if name == "scroll" {
            assert!(cases[0].0.syntax_lines_parsed >= 220);
            assert_eq!(
                cases[0].0.syntax_lines_parsed,
                cases[1].0.syntax_lines_parsed
            );
            assert_eq!(
                cases[0].0.document.bytes_read.get(),
                cases[1].0.document.bytes_read.get()
            );
        }
        for set in &mut samples {
            set.sort_unstable();
        }
        deltas.sort_unstable();
        eprintln!(
            "{name}: off/on median {} / {} ns, p95 {} / {} ns, paired median {} ns p95 {} ns",
            samples[0][99],
            samples[1][99],
            samples[0][189],
            samples[1][189],
            deltas[99],
            deltas[189]
        );
    }
}
