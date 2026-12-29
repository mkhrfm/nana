//! Read-only view of the last completion failure.
use super::*;
use ratatui::buffer::CellWidth;
use ratatui::layout::Rect;

pub(super) fn display_text(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '\r' if characters.peek() == Some(&'\n') => {}
            '\n' => result.push('\n'),
            _ if character.is_control() => result.extend(character.escape_debug()),
            _ => result.push(character),
        }
    }
    result
}

#[derive(Default)]
pub(super) struct ErrorView {
    width: usize,
    escaped: Option<String>,
    starts: Vec<usize>,
    top: usize,
    page: usize,
}

impl ErrorView {
    pub(super) fn scroll(&mut self, key: KeyCode) {
        let last = self.starts.len().saturating_sub(self.page.max(1));
        self.top = match key {
            KeyCode::Up => self.top.saturating_sub(1),
            KeyCode::Down => (self.top + 1).min(last),
            KeyCode::PageUp => self.top.saturating_sub(self.page),
            KeyCode::PageDown => (self.top + self.page).min(last),
            KeyCode::Home => 0,
            KeyCode::End => last,
            _ => self.top,
        };
    }

    fn layout(&mut self, text: &str, width: usize, page: usize) {
        if self.width != width {
            let escaped = escape_unfittable_graphemes(text, width);
            let top_byte = if escaped == self.escaped {
                self.starts.get(self.top).copied().unwrap_or(0)
            } else {
                0
            };
            self.escaped = escaped;
            let text = self.escaped.as_deref().unwrap_or(text);
            self.starts.clear();
            self.starts.push(0);
            let mut column = 0;
            for (byte, grapheme) in text.grapheme_indices(true) {
                if grapheme == "\n" {
                    self.starts.push(byte + 1);
                    column = 0;
                    continue;
                }
                let cells = usize::from(grapheme.cell_width());
                if column + cells > width {
                    self.starts.push(byte);
                    column = 0;
                }
                column += cells;
            }
            self.top = self.starts.partition_point(|&start| start <= top_byte) - 1;
            self.width = width;
        }
        self.page = page;
        self.top = self.top.min(self.starts.len().saturating_sub(page));
    }

    pub(super) fn draw(&mut self, frame: &mut Frame, text: &str, theme: &ui_theme::UiTheme) {
        let area = frame.area();
        if area.is_empty() {
            return;
        }
        let style = theme_role_style(theme, &["popup"]);
        let mut body = area;
        if area.height >= 3 {
            let title =
                Paragraph::new("Last completion error").style(style.add_modifier(Modifier::BOLD));
            frame.render_widget(title, Rect { height: 1, ..area });
            let help = Paragraph::new("Esc Close | ↑/↓ PgUp/PgDn Scroll")
                .style(theme_status_style(theme, None));
            frame.render_widget(
                help,
                Rect {
                    y: area.bottom() - 1,
                    height: 1,
                    ..area
                },
            );
            body.y += 1;
            body.height -= 2;
        }
        self.layout(text, usize::from(body.width), usize::from(body.height));
        let text = self.escaped.as_deref().unwrap_or(text);
        let lines = (self.top..(self.top + self.page).min(self.starts.len()))
            .map(|index| {
                let end = self.starts.get(index + 1).copied().unwrap_or(text.len());
                Line::from(text[self.starts[index]..end].trim_end_matches('\n'))
            })
            .collect::<Vec<_>>();
        frame.render_widget(Paragraph::new(lines).style(style), body);
        normalize_wide_cell_styles(frame.buffer_mut());
    }
}

fn escape_unfittable_graphemes(text: &str, width: usize) -> Option<String> {
    let mut escaped = String::new();
    let mut consumed = 0;
    for (byte, grapheme) in text.grapheme_indices(true) {
        if grapheme == "\n" || (1..=width).contains(&usize::from(grapheme.cell_width())) {
            continue;
        }
        escaped.push_str(&text[consumed..byte]);
        escaped.extend(grapheme.chars().flat_map(char::escape_unicode));
        consumed = byte + grapheme.len();
    }
    if consumed == 0 {
        None
    } else {
        escaped.push_str(&text[consumed..]);
        Some(escaped)
    }
}
