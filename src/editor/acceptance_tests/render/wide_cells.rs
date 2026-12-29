use super::*;
use ratatui::{
    backend::{Backend, CrosstermBackend},
    buffer::{Buffer, CellWidth},
    layout::Rect,
    widgets::Widget,
};

const BACKGROUND: Color = Color::Rgb(29, 30, 31);
const HIGHLIGHT: Color = Color::Rgb(48, 52, 60);
const FOREGROUND: Color = Color::Rgb(200, 201, 202);

// This deliberately tracks terminal occupancy, rather than Ratatui's hidden
// trailing cells. Printing over the start of an old wide glyph does not repaint
// the old glyph's remaining background. Independent tmux capture-pane -e probes
// confirmed the left-overlap and edge cases represented here.
struct AnsiBackgrounds {
    cells: Vec<Color>,
    width: usize,
    x: usize,
    y: usize,
    fg: Color,
    bg: Color,
    reversed: bool,
}

impl AnsiBackgrounds {
    fn new(width: usize, height: usize) -> Self {
        Self {
            cells: vec![Color::Reset; width * height],
            width,
            x: 0,
            y: 0,
            fg: Color::Reset,
            bg: Color::Reset,
            reversed: false,
        }
    }

    fn feed(&mut self, ansi: &[u8]) {
        let mut at = 0;
        while at < ansi.len() {
            if ansi[at] == 0x1b {
                assert_eq!(ansi[at + 1], b'[');
                let end = (at + 2..ansi.len())
                    .find(|&i| (0x40..=0x7e).contains(&ansi[i]))
                    .unwrap();
                let params: Vec<usize> = std::str::from_utf8(&ansi[at + 2..end])
                    .unwrap()
                    .split(';')
                    .map(|part| part.parse().unwrap_or(0))
                    .collect();
                match ansi[end] {
                    b'H' => {
                        self.y = params[0].saturating_sub(1);
                        self.x = params[1].saturating_sub(1);
                    }
                    b'm' => self.sgr(&params),
                    other => panic!("unexpected ANSI command {other}"),
                }
                at = end + 1;
            } else {
                let end = (at..ansi.len())
                    .find(|&i| ansi[i] == 0x1b)
                    .unwrap_or(ansi.len());
                for grapheme in std::str::from_utf8(&ansi[at..end]).unwrap().graphemes(true) {
                    let width = UnicodeWidthStr::width(grapheme).max(1);
                    // Terminals defer wrapping until the next printable glyph.
                    // VS16 trailing-cell updates can reach this right margin.
                    if self.x == self.width {
                        self.x = 0;
                        self.y += 1;
                    }
                    assert!(
                        self.x + width <= self.width,
                        "{grapheme:?} at ({}, {}) in {:?}",
                        self.x,
                        self.y,
                        String::from_utf8_lossy(ansi)
                    );
                    let bg = if self.reversed { self.fg } else { self.bg };
                    for x in self.x..self.x + width {
                        self.cells[self.y * self.width + x] = bg;
                    }
                    self.x += width;
                }
                at = end;
            }
        }
    }

    fn sgr(&mut self, params: &[usize]) {
        let mut at = 0;
        while at < params.len() {
            match params[at] {
                0 => {
                    self.fg = Color::Reset;
                    self.bg = Color::Reset;
                    self.reversed = false;
                }
                7 => self.reversed = true,
                27 => self.reversed = false,
                39 => self.fg = Color::Reset,
                49 => self.bg = Color::Reset,
                59 => {} // Underline color does not change a cell's background.
                channel @ (38 | 48) => {
                    assert_eq!(params[at + 1], 2);
                    let color = Color::Rgb(
                        params[at + 2] as u8,
                        params[at + 3] as u8,
                        params[at + 4] as u8,
                    );
                    if channel == 38 {
                        self.fg = color;
                    } else {
                        self.bg = color;
                    }
                    at += 4;
                }
                other => panic!("unexpected SGR parameter {other}"),
            }
            at += 1;
        }
    }
}

fn glyph_frame(x: u16, y: u16, glyph: &str, highlight: bool, reversed: bool) -> Buffer {
    let mut buffer = Buffer::empty(Rect::new(0, 0, 8, 2));
    buffer.set_style(buffer.area, Style::default().fg(FOREGROUND).bg(BACKGROUND));
    let mut style =
        Style::default()
            .fg(FOREGROUND)
            .bg(if highlight { HIGHLIGHT } else { BACKGROUND });
    if reversed {
        style = style.add_modifier(Modifier::REVERSED);
    }
    Paragraph::new(Line::from(Span::styled(glyph, style)))
        .render(Rect::new(x, y, 8 - x, 1), &mut buffer);
    buffer
}

fn replay_frames(previous: &Buffer, next: &Buffer) -> Vec<Color> {
    // The renderer test must exercise RGB output even in NO_COLOR environments.
    crossterm::style::force_color_output(true);
    let mut ansi = Vec::new();
    let mut backend = CrosstermBackend::new(&mut ansi);
    let empty = Buffer::empty(previous.area);
    backend.draw(empty.diff_iter(previous)).unwrap();
    backend.draw(previous.diff_iter(next)).unwrap();
    let mut screen =
        AnsiBackgrounds::new(previous.area.width as usize, previous.area.height as usize);
    screen.feed(&ansi);
    screen.cells
}

#[test]
fn wide_cell_ansi_output_clears_old_occupied_backgrounds() {
    for (name, from, to, reversed) in [
        ("left overlap", (2, 0), (1, 0), false),
        ("right overlap", (1, 0), (2, 0), false),
        ("down", (2, 0), (2, 1), false),
        ("up", (2, 1), (2, 0), false),
        ("same position", (2, 0), (2, 0), false),
        ("reverse left", (2, 0), (1, 0), true),
        ("reverse right", (1, 0), (2, 0), true),
        ("reverse same position", (2, 0), (2, 0), true),
        ("right edge left", (6, 0), (5, 0), false),
        ("right edge right", (5, 0), (6, 0), false),
        ("left edge left", (1, 0), (0, 0), false),
        ("left edge right", (0, 0), (1, 0), false),
    ] {
        for glyph in ["界", "🙂", "♥\u{fe0f}", "e\u{301}"] {
            let mut previous = glyph_frame(from.0, from.1, glyph, true, reversed);
            let mut next = glyph_frame(to.0, to.1, glyph, false, false);
            normalize_wide_cell_styles(&mut previous);
            normalize_wide_cell_styles(&mut next);
            assert_eq!(
                replay_frames(&previous, &next),
                vec![BACKGROUND; 16],
                "{name}: {glyph}"
            );
        }
    }
}

#[test]
fn wide_cell_ansi_regression_detects_the_unrepaired_overlap() {
    let mut previous = glyph_frame(2, 0, "界", true, false);
    let mut next = glyph_frame(1, 0, "界", false, false);
    assert_eq!(replay_frames(&previous, &next)[3], HIGHLIGHT);
    normalize_wide_cell_styles(&mut previous);
    normalize_wide_cell_styles(&mut next);
    assert_eq!(replay_frames(&previous, &next)[3], BACKGROUND);
}

#[test]
fn wide_cell_styles_preserve_a_later_popup_border() {
    let mut buffer = Buffer::empty(Rect::new(0, 0, 8, 3));
    buffer.set_style(buffer.area, Style::default().bg(BACKGROUND));
    Paragraph::new(Span::styled(
        "♥\u{fe0f}",
        Style::default().fg(FOREGROUND).bg(HIGHLIGHT),
    ))
    .render(Rect::new(1, 1, 2, 1), &mut buffer);
    let border_style = Style::default()
        .fg(Color::Rgb(0, 255, 0))
        .bg(Color::Rgb(0, 0, 0));
    Block::bordered()
        .style(border_style)
        .render(Rect::new(2, 0, 6, 3), &mut buffer);
    assert_eq!(buffer[(2, 1)].symbol(), "│");
    let border = buffer[(2, 1)].clone();

    normalize_wide_cell_styles(&mut buffer);

    assert_eq!(buffer[(2, 1)], border);
    let empty = Buffer::empty(buffer.area);
    let backgrounds = replay_frames(&empty, &buffer);
    // The old backend can place a VS16 trailing update one cell to the right.
    // Its explicit popup-border output must still retain the popup background.
    assert_eq!(backgrounds[8 + 3], Color::Rgb(0, 0, 0));
}

#[test]
fn editor_final_frame_preserves_wide_styles_in_body_and_input() {
    let (mut editor, mut terminal) = wrap_fixture("wide-styles", "ab界🙂♥️e\u{301}\n", 24, 4);
    editor.show_line_numbers = false;
    for wrap in [false, true] {
        editor.wrap.enabled = wrap;
        for command_mode in [false, true] {
            editor.command_mode = command_mode;
            editor.command.set_text("界🙂".to_owned());
            editor.selection = Some(editor.position_at("ab界".len()).unwrap());
            let rendered = terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
            let buffer = rendered.buffer;
            let mut wide_count = 0;
            for y in buffer.area.top()..buffer.area.bottom() {
                let mut x = buffer.area.left();
                while x < buffer.area.right() {
                    let head = &buffer[(x, y)];
                    let width = head.cell_width().max(1).min(buffer.area.right() - x);
                    for trailing in x + 1..x + width {
                        assert_eq!(buffer[(trailing, y)].style(), head.style());
                        assert_eq!(buffer[(trailing, y)].symbol(), " ");
                        wide_count += 1;
                    }
                    x += width;
                }
            }
            assert!(wide_count >= 3);
        }
    }
}
