//! Terminal rendering and UI styles.
use super::selection_matches::SelectionMatches;
use super::*;
use ratatui::buffer::{Buffer, CellWidth};
use ratatui::layout::Rect;

// A terminal displays a wide glyph's style on every cell it occupies. Keep the
// hidden buffer cells consistent with that display so a later overlapping glyph
// cannot hide the old leading cell from Ratatui's diff and leave its final cell
// with a stale background. Do this after all widgets and overlays have rendered.
pub(super) fn normalize_wide_cell_styles(buffer: &mut Buffer) {
    for y in buffer.area.top()..buffer.area.bottom() {
        let mut x = buffer.area.left();
        while x < buffer.area.right() {
            let cell = &buffer[(x, y)];
            let width = cell.cell_width().max(1).min(buffer.area.right() - x);
            let style = Style::reset().patch(cell.style());
            for trailing in x + 1..x + width {
                let cell = &mut buffer[(trailing, y)];
                // A later overlay may have drawn a border over this position.
                // VS16 diffing can emit that symbol, so preserve its own style.
                if cell.symbol() == " " {
                    cell.set_style(style);
                }
            }
            x += width;
        }
    }
}

fn search_status_suffix(search: &IncrementalSearch) -> String {
    let result = if search.invalid_pattern {
        " (invalid regex)"
    } else if search.matched.is_none() && !search.input.as_str().is_empty() {
        " (no match)"
    } else {
        ""
    };
    let window = if search.mode.is_regex() {
        " (windowed: 16 KiB overlap)"
    } else {
        ""
    };
    format!("{result}{window}")
}

pub(super) fn syntax_color(style: SyntaxStyle, theme: Option<&Theme>) -> Style {
    let mut result = Style::default().fg(syntect_color(style.foreground));
    let theme_background = theme
        .and_then(|theme| theme.settings.background)
        .unwrap_or(syntect::highlighting::Color::WHITE);
    if style.background != theme_background {
        result = result.bg(syntect_color(style.background));
    }
    result
}

pub(super) fn syntect_color(color: syntect::highlighting::Color) -> Color {
    Color::Rgb(color.r, color.g, color.b)
}

pub(super) fn theme_setting_color(color: Option<syntect::highlighting::Color>) -> Option<Color> {
    color.map(syntect_color)
}

fn selected_text_style(base: Style, themed: Style, mode: crate::config::SelectionStyle) -> Style {
    match mode {
        crate::config::SelectionStyle::Reverse => base.add_modifier(Modifier::REVERSED),
        crate::config::SelectionStyle::Theme => themed,
    }
}

pub(super) fn selection_style(theme: Option<&Theme>, search_match: bool) -> Style {
    let settings = theme.map(|theme| &theme.settings);
    let background = settings.and_then(|settings| {
        if search_match {
            settings.find_highlight.or(settings.selection)
        } else {
            settings.selection
        }
    });
    let foreground = settings.and_then(|settings| {
        if search_match {
            settings
                .find_highlight_foreground
                .or(settings.selection_foreground)
        } else {
            settings.selection_foreground
        }
    });
    Style::default()
        .fg(theme_setting_color(foreground).unwrap_or(Color::Black))
        .bg(theme_setting_color(background).unwrap_or(Color::Cyan))
}

pub(super) fn editor_theme_style(theme: Option<&Theme>) -> Style {
    let Some(settings) = theme.map(|theme| &theme.settings) else {
        return Style::default();
    };
    Style::default()
        .fg(theme_setting_color(settings.foreground).unwrap_or(Color::Reset))
        .bg(theme_setting_color(settings.background).unwrap_or(Color::Reset))
}

pub(super) fn ui_theme_color(theme: &ui_theme::UiTheme, section: &str, key: &str) -> Option<Color> {
    let value = theme.values.get(section)?.as_table()?.get(key)?.as_str()?;
    let value = value.strip_prefix('#')?;
    if value.len() != 6 {
        return None;
    }
    Some(Color::Rgb(
        u8::from_str_radix(&value[0..2], 16).ok()?,
        u8::from_str_radix(&value[2..4], 16).ok()?,
        u8::from_str_radix(&value[4..6], 16).ok()?,
    ))
}

pub(super) fn body_span(text: String, style: Style) -> Span<'static> {
    if style == Style::default() {
        Span::raw(text)
    } else {
        Span::styled(text, style)
    }
}

pub(crate) fn syntax_styles(line: &str, tokens: Vec<(SyntaxStyle, &str)>) -> Vec<SyntaxStyle> {
    syntax_styles_with(line, tokens, |_, _, _| {})
}

pub(super) fn syntax_styles_with(
    line: &str,
    tokens: Vec<(SyntaxStyle, &str)>,
    mut visit: impl FnMut(usize, usize, &str),
) -> Vec<SyntaxStyle> {
    // A syntax boundary can split a grapheme. Use the style at its first
    // byte so combining marks never shift the rest of the line.
    let mut graphemes = Vec::new();
    let mut styles = Vec::new();
    let mut tokens = tokens.into_iter();
    let mut end = 0;
    let mut style = SyntaxStyle::default();
    for (offset, grapheme) in line.grapheme_indices(true) {
        if grapheme == "\n" {
            continue;
        }
        while offset >= end {
            let Some((next, text)) = tokens.next() else {
                style = SyntaxStyle::default();
                break;
            };
            end += text.len();
            style = next;
        }
        visit(styles.len(), offset, grapheme);
        graphemes.push(grapheme);
        styles.push(style);
    }

    let mut opening_quote: Option<usize> = None;
    let mut escaped = false;
    for index in 0..graphemes.len() {
        if graphemes[index] == "\\" && !escaped {
            escaped = true;
            continue;
        }
        if graphemes[index] == "\"" && !escaped {
            if let Some(open) = opening_quote.take() {
                if let Some(interior) =
                    (open + 1..index).find(|&inner| styles[inner] != styles[open])
                {
                    styles[open] = styles[interior];
                    styles[index] = styles[interior];
                }
            } else {
                opening_quote = Some(index);
            }
        }
        escaped = false;
    }
    styles
}

pub(super) fn theme_value<'a>(
    theme: &'a ui_theme::UiTheme,
    section: &[&str],
    key: &str,
) -> Option<&'a toml::Value> {
    let mut value = &theme.values;
    for part in section {
        value = value.get(*part)?.as_table()?;
    }
    value.get(key)
}

pub(super) fn theme_color(theme: &ui_theme::UiTheme, section: &[&str], key: &str) -> Option<Color> {
    let value = theme_value(theme, section, key)?.as_str()?;
    let hex = value.strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    Some(Color::Rgb(
        u8::from_str_radix(&hex[0..2], 16).ok()?,
        u8::from_str_radix(&hex[2..4], 16).ok()?,
        u8::from_str_radix(&hex[4..6], 16).ok()?,
    ))
}

pub(super) fn theme_role_color(
    theme: &ui_theme::UiTheme,
    section: &[&str],
    key: &str,
) -> Option<Color> {
    theme_color(theme, section, key).or_else(|| theme_color(theme, &["common"], key))
}

pub(super) fn maybe_fg(style: Style, color: Option<Color>) -> Style {
    color.map_or(style, |color| style.fg(color))
}

pub(super) fn maybe_bg(style: Style, color: Option<Color>) -> Style {
    color.map_or(style, |color| style.bg(color))
}

pub(super) fn theme_role_style(theme: &ui_theme::UiTheme, section: &[&str]) -> Style {
    maybe_bg(
        maybe_fg(
            Style::default(),
            theme_role_color(theme, section, "foreground"),
        ),
        theme_role_color(theme, section, "background"),
    )
}

pub(super) fn theme_selection_style(theme: &ui_theme::UiTheme, section: &[&str]) -> Style {
    maybe_bg(
        maybe_fg(
            Style::default(),
            theme_color(theme, section, "foreground")
                .or_else(|| theme_color(theme, &["common"], "selection-foreground")),
        ),
        theme_color(theme, section, "background")
            .or_else(|| theme_color(theme, &["common"], "selection-background")),
    )
}

pub(super) fn theme_cursor_style(theme: &ui_theme::UiTheme, section: &[&str]) -> Style {
    maybe_bg(
        maybe_fg(
            Style::default(),
            theme_color(theme, section, "cursor-foreground")
                .or_else(|| theme_color(theme, &["common"], "cursor-foreground")),
        ),
        theme_color(theme, section, "cursor-background")
            .or_else(|| theme_color(theme, &["common"], "cursor-background")),
    )
}

pub(super) fn theme_status_style(theme: &ui_theme::UiTheme, state: Option<&str>) -> Style {
    let section: &[&str] = match state {
        Some("notice") => &["status", "notice"],
        Some("error") => &["status", "error"],
        _ => &["status"],
    };
    let parent = &["status"];
    let foreground = theme_color(theme, section, "foreground")
        .or_else(|| {
            (section != parent)
                .then(|| theme_color(theme, parent, "foreground"))
                .flatten()
        })
        .or_else(|| theme_color(theme, &["common"], "foreground"));
    let background = theme_color(theme, section, "background")
        .or_else(|| {
            (section != parent)
                .then(|| theme_color(theme, parent, "background"))
                .flatten()
        })
        .or_else(|| theme_color(theme, &["common"], "background"));
    maybe_bg(maybe_fg(Style::default(), foreground), background)
}

pub(super) fn status_keyword_color(theme: &ui_theme::UiTheme, state: &str) -> Option<Color> {
    theme_color(theme, &["status", state], "keyword-foreground")
        .or_else(|| theme_color(theme, &["status"], "keyword-foreground"))
        .or_else(|| theme_color(theme, &["status", state], "foreground"))
        .or_else(|| theme_color(theme, &["status"], "foreground"))
        .or_else(|| theme_color(theme, &["common"], "foreground"))
}

pub(super) fn info_bar_line(theme: &ui_theme::UiTheme, items: &[(&str, String)]) -> Line<'static> {
    let base = theme_role_style(theme, &["info-bar"]);
    let separator = theme_value(theme, &["info-bar"], "separator")
        .and_then(toml::Value::as_str)
        .unwrap_or(" | ");
    let separator_style = maybe_fg(
        base,
        theme_color(theme, &["info-bar"], "separator-foreground")
            .or_else(|| theme_color(theme, &["info-bar"], "foreground"))
            .or_else(|| theme_color(theme, &["common"], "foreground")),
    );
    let mut spans = vec![Span::styled(" ", base)];
    let mut emitted = false;
    let mut previous_item = None;
    for (item, text) in items.iter().filter(|(_, text)| !text.is_empty()) {
        if !emitted && matches!(*item, "read-only" | "modified") {
            let key = format!("{item}-foreground");
            let color = theme_color(theme, &["info-bar", "items"], &key)
                .or_else(|| theme_color(theme, &["info-bar"], "foreground"))
                .or_else(|| theme_color(theme, &["common"], "foreground"));
            spans.push(Span::styled(format!("{text} "), maybe_fg(base, color)));
            continue;
        }
        if emitted {
            let gap = if *item == "cursor-codepoint" && previous_item == Some("position") {
                " "
            } else {
                separator
            };
            spans.push(Span::styled(gap.to_owned(), separator_style));
        }
        let key = format!("{item}-foreground");
        let color = theme_color(theme, &["info-bar", "items"], &key)
            .or_else(|| theme_color(theme, &["info-bar"], "foreground"))
            .or_else(|| theme_color(theme, &["common"], "foreground"));
        spans.push(Span::styled(text.clone(), maybe_fg(base, color)));
        emitted = true;
        previous_item = Some(*item);
    }
    spans.push(Span::styled(" ", base));
    Line::from(spans)
}

fn loader_frame() -> &'static str {
    // This conventional ten-step spinner forms a continuous clockwise cycle,
    // including the transition from the last frame back to the first.
    const FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as usize);
    FRAMES[(millis / 100) % FRAMES.len()]
}

#[derive(Clone, Copy)]
struct KeybindingPickerStyles {
    row: Style,
    key: Style,
    description: Style,
}

impl KeybindingPickerStyles {
    fn new(theme: &ui_theme::UiTheme, section: &[&str], row: Style) -> Self {
        Self {
            row,
            key: maybe_fg(
                Style::default(),
                theme_color(theme, section, "key-foreground"),
            ),
            description: maybe_fg(
                Style::default(),
                theme_color(theme, section, "description-foreground"),
            ),
        }
    }
}

fn command_picker_item<'a>(
    name: &'a str,
    keys: &[String],
    width: usize,
    styles: KeybindingPickerStyles,
) -> ListItem<'a> {
    let mut remaining = width.saturating_sub(name.width());
    let mut labels = String::new();
    for key in keys {
        let needed = 2 + key.width();
        if needed > remaining {
            break;
        }
        if !labels.is_empty() {
            labels.push_str(", ");
        }
        labels.push_str(key);
        remaining -= needed;
    }
    let item = if labels.is_empty() {
        ListItem::new(name)
    } else {
        ListItem::new(Line::from(vec![
            Span::raw(name),
            Span::raw("  "),
            Span::styled(labels, styles.key),
        ]))
    };
    item.style(styles.row)
}

fn keybinding_picker_item(
    row: &BindingRow<'_>,
    width: usize,
    height: usize,
    styles: KeybindingPickerStyles,
) -> ListItem<'static> {
    let keys = if row.keys.is_empty() {
        "unbound".to_owned()
    } else {
        row.keys.join(", ")
    };
    let operation = Span::raw(row.name.to_owned());
    let description = Span::styled(row.description.to_string(), styles.description);
    let width_with_all_keys = keys.width() + operation.width() + description.width() + 4;
    if width_with_all_keys <= width || width == 0 || height == 0 {
        return ListItem::new(Line::from(vec![
            Span::styled(keys, styles.key),
            Span::raw("  "),
            operation,
            Span::raw("  "),
            description,
        ]))
        .style(styles.row);
    }
    let index = row.matching_key.unwrap_or(0);
    let key = row.keys.get(index).map_or("unbound", String::as_str);
    let other_keys = row
        .keys
        .iter()
        .enumerate()
        .filter_map(|(i, key)| (i != index).then_some(key.as_str()))
        .collect::<Vec<_>>()
        .join(", ");
    let spans = [
        Span::styled(key, styles.key),
        Span::raw("  "),
        operation,
        Span::raw("  "),
        Span::styled(other_keys, styles.key),
        Span::raw("  "),
        description,
    ];
    let compact: String = spans.iter().map(|span| span.content.as_ref()).collect();
    let mut remaining = compact.as_str();
    let mut lines = Vec::new();
    for _ in 0..height {
        if remaining.is_empty() {
            break;
        }
        let mut cells = 0;
        let mut end = 0;
        let mut last_space = 0;
        for (offset, grapheme) in remaining.grapheme_indices(true) {
            if grapheme == " " {
                last_space = offset;
            }
            cells += grapheme.width();
            if cells > width && offset > 0 {
                break;
            }
            end = offset + grapheme.len();
        }
        if end < remaining.len() && last_space > 0 {
            end = last_space;
        }
        let line_start = compact.len() - remaining.len();
        let line_end = line_start + remaining[..end].trim_end().len();
        let mut span_start = 0;
        let mut line_spans = Vec::new();
        for span in &spans {
            let span_end = span_start + span.content.len();
            let start = line_start.max(span_start);
            let end = line_end.min(span_end);
            if start < end {
                line_spans.push(Span::styled(compact[start..end].to_owned(), span.style));
            }
            span_start = span_end;
        }
        lines.push(Line::from(line_spans));
        remaining = remaining[end..].trim_start();
    }
    ListItem::new(lines).style(styles.row)
}

pub(super) fn input_status_line(
    prefix: String,
    input: &TextInput,
    suffix: String,
    base: Style,
    selection_style: Style,
    cursor: Style,
) -> Line<'static> {
    let text = input.as_str();
    let cursor_at = input.cursor().min(text.len());
    let selected_range = input.selection();
    let mut spans = vec![Span::styled(prefix, base)];
    let mut offset = 0;
    for grapheme in text.graphemes(true) {
        let end = offset + grapheme.len();
        let style = if offset == cursor_at {
            cursor
        } else if selected_range.is_some_and(|(start, finish)| start <= offset && end <= finish) {
            selection_style
        } else {
            base
        };
        spans.push(Span::styled(grapheme.to_owned(), style));
        offset = end;
    }
    if cursor_at == text.len() {
        spans.push(Span::styled(" ", cursor));
    }
    spans.push(Span::styled(suffix, base));
    Line::from(spans)
}

pub(super) fn status_keyword_line(
    text: &str,
    style: Style,
    keyword: Option<Color>,
) -> Line<'static> {
    let trimmed = text.trim_start();
    let lead = text.len() - trimmed.len();
    let end = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
    if let Some(color) = keyword.filter(|_| end > 0) {
        Line::from(vec![
            Span::styled(text[..lead].to_owned(), style),
            Span::styled(
                trimmed[..end].to_owned(),
                style.fg(color).add_modifier(Modifier::BOLD),
            ),
            Span::styled(trimmed[end..].to_owned(), style),
        ])
    } else {
        Line::from(Span::styled(text.to_owned(), style))
    }
}

pub(super) fn prompt_choice_line(
    text: &str,
    theme: &ui_theme::UiTheme,
    base: Style,
) -> Line<'static> {
    const CHOICES: &[(&str, &str)] = &[
        ("[y] yes", "affirmative-foreground"),
        ("[o] overwrite", "affirmative-foreground"),
        ("[r] recreate", "affirmative-foreground"),
        ("[a] save as", "affirmative-foreground"),
        ("[n] no", "negative-foreground"),
        ("Esc (or Ctrl+[) to cancel", "cancel-foreground"),
    ];
    let mut matches = CHOICES
        .iter()
        .filter_map(|(needle, key)| {
            text.find(needle).and_then(|start| {
                theme_color(theme, &["prompt", "choices"], key)
                    .map(|color| (start, start + needle.len(), color))
            })
        })
        .collect::<Vec<_>>();
    matches.sort_by_key(|(start, _, _)| *start);
    let mut spans = Vec::new();
    let mut offset = 0;
    for (start, end, color) in matches {
        if start < offset {
            continue;
        }
        if start > offset {
            spans.push(Span::styled(text[offset..start].to_owned(), base));
        }
        spans.push(Span::styled(text[start..end].to_owned(), base.fg(color)));
        offset = end;
    }
    if offset < text.len() {
        spans.push(Span::styled(text[offset..].to_owned(), base));
    }
    Line::from(spans)
}

impl Editor {
    pub(super) fn cursor_codepoint(&self) -> io::Result<String> {
        if self.cursor >= self.document.len() || self.document.is_line_break(self.cursor)? {
            return Ok("EOL".to_owned());
        }
        let end = self.document.boundary(self.cursor, true)?;
        let text = self.document.text(self.cursor..end)?;
        Ok(text
            .chars()
            .next()
            .map(|character| format!("U+{:04X}", character as u32))
            .unwrap_or_else(|| "EOL".to_owned()))
    }
    pub(super) fn position_unwrapped_viewport(
        &mut self,
        height: usize,
    ) -> io::Result<(usize, usize, bool)> {
        let height = height.max(1);
        if self.selection_view {
            self.place_selection_rows(height)?;
        }
        self.page_rows = height;
        let positions = self
            .additional_cursors
            .iter()
            .map(|cursor| (cursor.position.row, cursor.position.offset))
            .chain(std::iter::once((self.row, self.cursor)))
            .collect::<Vec<_>>();
        let viewport_end = self.top_row + height;
        let any_cursor_visible = positions
            .iter()
            .any(|(row, _)| *row >= self.top_row && *row < viewport_end);
        let nearest = positions
            .iter()
            .min_by_key(|(row, _)| {
                if *row < self.top_row {
                    self.top_row - row
                } else if *row >= viewport_end {
                    row - (viewport_end - 1)
                } else {
                    0
                }
            })
            .copied()
            .unwrap();
        let (focus_row, focus_offset) = if any_cursor_visible {
            (self.row, self.cursor)
        } else {
            nearest
        };
        if !self.mouse_scrolled && !any_cursor_visible && focus_row < self.top_row {
            self.top_row = focus_row;
            self.top_offset = self.document.line_start(focus_offset)?;
        }
        while !self.mouse_scrolled && !any_cursor_visible && focus_row >= self.top_row + height {
            if let Some(next) = self.document.next_line(self.top_offset)? {
                self.top_offset = next;
                self.top_row += 1;
            } else {
                break;
            }
        }
        Ok((focus_row, focus_offset, any_cursor_visible))
    }

    pub(super) fn position_wrapped_viewport(
        &mut self,
        area: ratatui::layout::Rect,
    ) -> io::Result<wrapping::Start> {
        if self.selection_view {
            return self.place_selection_wrap(area);
        }
        self.page_rows = area.height.max(1) as usize;
        let gutter = self.wrap_gutter();
        self.wrap
            .set_columns((area.width as usize).saturating_sub(gutter));
        let primary_start = self
            .wrap
            .locate(&self.document, self.position(), self.line_start)?;
        let mut cursor_starts = vec![primary_start];
        for cursor in &self.additional_cursors {
            let line_start = self.document.line_start(cursor.position.offset)?;
            cursor_starts.push(
                self.wrap
                    .locate(&self.document, cursor.position, line_start)?,
            );
        }
        let previous_top = self.wrap.top;
        let mut focus_start = if self.mouse_scrolled {
            previous_top.unwrap_or(primary_start)
        } else {
            primary_start
        };
        if !self.mouse_scrolled
            && let Some(previous_top) = previous_top
        {
            let mut previous_bottom = previous_top;
            for _ in 1..self.page_rows {
                match self.wrap.line(&self.document, previous_bottom)?.next {
                    Some(next) => previous_bottom = next,
                    None => break,
                }
            }
            let any_cursor_visible = cursor_starts.iter().any(|start| {
                (start.row, start.col) >= (previous_top.row, previous_top.col)
                    && (start.row, start.col) <= (previous_bottom.row, previous_bottom.col)
            });
            if any_cursor_visible {
                focus_start = previous_top;
            } else if let Some(nearest) = cursor_starts.iter().min_by_key(|start| {
                if (start.row, start.col) < (previous_top.row, previous_top.col) {
                    previous_top.offset - start.offset
                } else {
                    start.offset.saturating_sub(previous_bottom.offset)
                }
            }) {
                focus_start = *nearest;
            }
        }
        let mut top = if let Some(top) = previous_top.filter(|top| top.offset <= focus_start.offset)
        {
            top
        } else if previous_top.is_some() {
            focus_start
        } else {
            let mut top = focus_start;
            for _ in 1..self.page_rows {
                match self.wrap.previous(&self.document, top)? {
                    Some(previous) => top = previous,
                    None => break,
                }
            }
            top
        };
        let mut last = top;
        for _ in 1..self.page_rows {
            match self.wrap.line(&self.document, last)?.next {
                Some(next) => last = next,
                None => break,
            }
        }
        if !self.mouse_scrolled && last.offset < focus_start.offset {
            top = focus_start;
            for _ in 1..self.page_rows {
                match self.wrap.previous(&self.document, top)? {
                    Some(previous) => top = previous,
                    None => break,
                }
            }
        }
        self.wrap.top = Some(top);
        self.top_row = top.row;
        self.top_offset = top.line_start;
        Ok(focus_start)
    }

    pub(super) fn draw(&mut self, frame: &mut Frame) -> io::Result<()> {
        if let (Some(view), Some(text)) = (&mut self.error_view, &self.last_completion_error) {
            view.draw(frame, text, &self.settings.ui_theme);
            return Ok(());
        }
        self.syntax_frame_first = true;
        self.syntax_replay_remaining = SYNTAX_REPLAY_ROWS_PER_FRAME;
        self.syntax_replay_pending = false;
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(1), Constraint::Length(1)])
            .split(frame.area());
        let status_time = Instant::now();
        let mut body_area = chunks[0];
        let search_error_area = if self.incremental_search.is_some()
            && self
                .command_error
                .as_ref()
                .is_some_and(|(_, expires)| status_time < *expires)
            && body_area.height > 0
        {
            body_area.height -= 1;
            Some(Rect::new(
                body_area.x,
                body_area.bottom(),
                body_area.width,
                1,
            ))
        } else {
            None
        };
        let mut sticky_rows = Vec::new();
        let mut sticky_height = 0u16;
        let mut settled = false;
        for _ in 0..42 {
            let rows = self.sticky_context_rows()?;
            let height = rows.len().min(body_area.height.saturating_sub(1) as usize) as u16;
            let mut candidate_body = body_area;
            candidate_body.y += height;
            candidate_body.height -= height;
            if self.wrap.enabled {
                self.position_wrapped_viewport(candidate_body)?;
            } else {
                self.position_unwrapped_viewport(candidate_body.height as usize)?;
            }
            let updated_rows = self.sticky_context_rows()?;
            let updated_height = updated_rows
                .len()
                .min(body_area.height.saturating_sub(1) as usize)
                as u16;
            if rows == updated_rows && height == updated_height {
                sticky_rows = rows;
                sticky_height = height;
                settled = true;
                break;
            }
        }
        if !settled {
            sticky_rows.clear();
            sticky_height = 0;
            if self.wrap.enabled {
                self.position_wrapped_viewport(body_area)?;
            } else {
                self.position_unwrapped_viewport(body_area.height as usize)?;
            }
        }
        self.sticky_visible_rows = sticky_height as usize;
        let mut area = body_area;
        if sticky_height > 0 {
            area.y += sticky_height;
            area.height -= sticky_height;
        }
        let (cursor_x, y, gutter_digits) = if self.wrap.enabled {
            let cursor = self.draw_wrapped(frame, area)?;
            (cursor.0, cursor.1, self.wrap_gutter().saturating_sub(2))
        } else {
            let height = area.height.max(1) as usize;
            self.page_rows = height;
            let (focus_row, focus_offset, any_cursor_visible) =
                self.position_unwrapped_viewport(height)?;
            let mut rows = Vec::new();
            let mut at = self.top_offset;
            let mut remaining = VIEW_BYTES;
            for row in self.top_row..self.top_row + height {
                let (text, next) = self.document.line_slice(at, LINE_BYTES)?;
                if text.len().max(1) > remaining {
                    if !self.mouse_scrolled && !any_cursor_visible && row <= focus_row {
                        self.top_row = focus_row;
                        self.top_offset = self.document.line_start(focus_offset)?;
                        return self.draw(frame);
                    }
                    break;
                }
                remaining -= text.len().max(1);
                if !self.mouse_scrolled
                    && !any_cursor_visible
                    && next.is_none()
                    && at + text.len() < self.document.len()
                    && row < focus_row
                {
                    self.top_row = focus_row;
                    self.top_offset = self.document.line_start(focus_offset)?;
                    return self.draw(frame);
                }
                rows.push((row, at, text, next));
                if remaining == 0 {
                    if !self.mouse_scrolled && !any_cursor_visible && row < focus_row {
                        self.top_row = focus_row;
                        self.top_offset = self.document.line_start(focus_offset)?;
                        return self.draw(frame);
                    }
                    break;
                }
                match next {
                    Some(next) if next <= self.document.editable_end()? => at = next,
                    _ => break,
                }
            }
            let body_gutter_digits = rows
                .last()
                .map_or(1, |(row, _, _, _)| (row + 1).to_string().len());
            let gutter_digits = body_gutter_digits;
            let gutter = if self.show_line_numbers {
                gutter_digits + 1
            } else {
                0
            };
            let body_left_padding = usize::from(self.show_line_numbers);
            let body_offset = gutter + body_left_padding;
            let columns = (area.width as usize).saturating_sub(body_offset).max(1);
            self.place_selection_columns(columns)?;
            let horizontal = self.horizontal_scroll_column(columns)?;
            let selected = self
                .selection_range()
                .map(|(start, end)| start.offset..end.offset);
            let mut brackets = bracket_matches::Brackets::for_editor(self);
            let mut selection_matches = SelectionMatches::for_editor(self, selected.as_ref());
            let mut content = Vec::new();
            let mut cursor_x = if self.col == horizontal {
                body_offset
            } else {
                area.width as usize
            };
            for (row, start, text, next) in rows {
                let styles = self.highlight(start, &text, next)?;
                let mut spans = Vec::new();
                if self.show_line_numbers {
                    spans.push(Span::styled(
                        format!("{:>gutter_digits$} ", row + 1),
                        Style::default()
                            .fg(self
                                .syntax_theme
                                .as_ref()
                                .and_then(|theme| {
                                    theme_setting_color(theme.settings.gutter_foreground)
                                })
                                .unwrap_or(Color::DarkGray))
                            .bg(self
                                .syntax_theme
                                .as_ref()
                                .and_then(|theme| theme_setting_color(theme.settings.gutter))
                                .unwrap_or(Color::Reset)),
                    ));
                }
                if body_left_padding > 0 {
                    spans.push(Span::raw(" "));
                }
                let (display_start, skipped) = self.document.at_column(start, horizontal)?;
                // Read a new bounded slice when the cursor is beyond the beginning of a long line.
                let extra;
                let display =
                    if display_start >= start + text.len() && display_start < self.document.len() {
                        extra = self.document.line_slice(display_start, LINE_BYTES)?.0;
                        extra.as_str()
                    } else {
                        &text[display_start - start..]
                    };
                let mut width = 0;
                let first_span = spans.len();
                let mut clipped = false;
                let mut visual_column = skipped;
                for (index, (byte, grapheme)) in display.grapheme_indices(true).enumerate() {
                    let cell_width = if grapheme == "\t" {
                        self.indent_width - visual_column % self.indent_width
                    } else {
                        UnicodeWidthStr::width(grapheme).max(1)
                    };
                    if width + cell_width > columns {
                        clipped = true;
                        break;
                    }
                    if row == self.row && index + skipped == self.col {
                        cursor_x = body_offset + width;
                        if let Some(b) = &mut brackets {
                            b.cursor = Some((content.len(), spans.len()));
                        }
                    }
                    let offset = display_start + byte;
                    let base_style = styles
                        .get(index + skipped)
                        .copied()
                        .map(|style| syntax_color(style, self.syntax_theme.as_ref()))
                        .unwrap_or_default();
                    let mut style = if selected
                        .as_ref()
                        .is_some_and(|range| range.contains(&offset))
                        || self.additional_selection_contains(offset)
                    {
                        let themed = selection_style(
                            self.syntax_theme.as_ref(),
                            self.incremental_search.is_some(),
                        )
                        .add_modifier(Modifier::BOLD);
                        if self.incremental_search.is_some() {
                            themed
                        } else {
                            selected_text_style(
                                base_style,
                                themed,
                                self.settings.common.selection_style.unwrap_or_default(),
                            )
                        }
                    } else {
                        base_style
                    };
                    if offset == self.cursor
                        && let Some(caret) = self
                            .syntax_theme
                            .as_ref()
                            .and_then(|theme| theme_setting_color(theme.settings.caret))
                    {
                        style = style.bg(caret);
                    }
                    if self.has_additional_cursor(offset) {
                        style = style.add_modifier(Modifier::REVERSED);
                    }
                    if let Some(matches) = selection_matches.as_mut() {
                        matches.include(offset, content.len(), spans.len());
                    }
                    spans.push(body_span(
                        if grapheme == "\t" {
                            " ".repeat(cell_width)
                        } else {
                            grapheme.to_owned()
                        },
                        style,
                    ));
                    width += cell_width;
                    visual_column += cell_width;
                    if row == self.row && index + skipped + 1 == self.col {
                        cursor_x = body_offset + width;
                    }
                }
                if let Some(b) = &mut brackets {
                    if display_start != start
                        && let Some(previous) = b.rows.last_mut()
                    {
                        previous.joins_next = false;
                    }
                    b.rows.push(bracket_matches::Row {
                        ignored: bracket_matches::exclusions(self, start),
                        col: skipped,
                        spans: first_span..spans.len(),
                        has_placeholder: false,
                        joins_next: next.is_some()
                            && !clipped
                            && display_start + display.len() == start + text.len(),
                    });
                }
                let line_end = start + text.len();
                if width < columns
                    && skipped >= horizontal
                    && (self.has_additional_cursor(line_end) || self.cursor == line_end)
                {
                    let mut style = Style::default();
                    if self.cursor == line_end
                        && let Some(caret) = self
                            .syntax_theme
                            .as_ref()
                            .and_then(|theme| theme_setting_color(theme.settings.caret))
                    {
                        style = style.bg(caret);
                    }
                    if self.has_additional_cursor(line_end) {
                        style = style.add_modifier(Modifier::REVERSED);
                    }
                    spans.push(body_span(" ".to_owned(), style));
                }
                let mut line = Line::from(spans);
                if row == self.row
                    && let Some(color) = self
                        .syntax_theme
                        .as_ref()
                        .and_then(|theme| theme_setting_color(theme.settings.line_highlight))
                {
                    line = line.bg(color);
                }
                content.push(line);
            }
            if let Some(brackets) = brackets {
                brackets.apply(self, &mut content);
            }
            if let Some(matches) = selection_matches {
                matches.apply(self, &mut content);
            }
            frame.render_widget(
                Paragraph::new(content).style(editor_theme_style(self.syntax_theme.as_ref())),
                area,
            );
            let cursor_y = if self.row >= self.top_row && self.row < self.top_row + height {
                (self.row - self.top_row) as u16
            } else {
                area.height
            };
            (cursor_x, cursor_y, gutter_digits)
        };
        if sticky_height > 0 {
            let sticky_area = ratatui::layout::Rect {
                height: sticky_height,
                ..body_area
            };
            self.draw_sticky_context(frame, sticky_area, &sticky_rows, gutter_digits)?;
        }
        self.draw_fim_candidate(frame, area, cursor_x, y);
        if let Some(picker) = &self.prompt_picker {
            let matches = self.picker_items(picker);
            let selected = matches
                .len()
                .checked_sub(1)
                .map(|last| picker.selected.min(last));
            let keybindings = matches!(picker.kind, PickerKind::Keybindings(_));
            let min_border_height = if keybindings { 4 } else { 3 };
            let bordered = area.height >= min_border_height && area.width >= 3;
            let border_cells = if bordered { 2 } else { 0 };
            let theme = &self.settings.ui_theme;
            let popup_style = theme_role_style(theme, &["popup"]);
            let selection_style =
                theme_selection_style(theme, &["popup", "selection"]).add_modifier(Modifier::BOLD);
            let binding_styles = KeybindingPickerStyles::new(theme, &["popup"], popup_style);
            let selected_binding_styles =
                KeybindingPickerStyles::new(theme, &["popup", "selection"], selection_style);
            let items: Vec<_> = if matches.is_empty() {
                let message = match picker.kind {
                    PickerKind::Command { .. } => "No matching commands",
                    PickerKind::LanguageMode => "No matching language modes",
                    PickerKind::Keybindings(_) => "No matching keybindings",
                };
                vec![ListItem::new(message)]
            } else {
                matches
                    .iter()
                    .enumerate()
                    .map(|(index, item)| {
                        let styles = if selected == Some(index) {
                            selected_binding_styles
                        } else {
                            binding_styles
                        };
                        let width = area.width as usize - border_cells;
                        match item {
                            PickerItem::Command { name, keys } => {
                                command_picker_item(name, keys, width, styles)
                            }
                            PickerItem::LanguageMode(mode) => {
                                ListItem::new(format!("{}  ({})", mode.name(), mode.command_name()))
                            }
                            PickerItem::Keybinding(row) => keybinding_picker_item(
                                row,
                                width,
                                area.height as usize - border_cells,
                                styles,
                            ),
                        }
                    })
                    .collect()
            };
            let height = (items.iter().map(ListItem::height).sum::<usize>() + border_cells)
                .min(area.height as usize) as u16;
            let width = items
                .iter()
                .map(|item| item.width() + border_cells)
                .max()
                .unwrap_or(0)
                .max(52)
                .min(area.width as usize) as u16;
            let popup = ratatui::layout::Rect {
                x: area.x + area.width.saturating_sub(width) / 2,
                y: area.y + area.height.saturating_sub(height) / 2,
                width,
                height,
            };
            frame.render_widget(Clear, popup);
            let list = List::new(items).style(popup_style);
            // List applies its highlight after rendering the spans. Items with
            // key labels carry their own selection style to preserve field colors.
            let list = if matches!(picker.kind, PickerKind::LanguageMode) {
                list.highlight_style(selection_style)
            } else {
                list
            };
            let list = if bordered {
                list.block(
                    Block::default()
                        .title(format!(" {}: {} ", picker.kind.label(), picker.query))
                        .title_style(maybe_fg(
                            Style::default(),
                            theme_color(&self.settings.ui_theme, &["popup"], "title-foreground")
                                .or_else(|| {
                                    theme_color(&self.settings.ui_theme, &["common"], "foreground")
                                }),
                        ))
                        .border_style(maybe_fg(
                            Style::default(),
                            theme_color(&self.settings.ui_theme, &["popup"], "border-foreground")
                                .or_else(|| {
                                    theme_color(&self.settings.ui_theme, &["common"], "foreground")
                                }),
                        ))
                        .borders(Borders::ALL),
                )
            } else {
                list
            };
            let mut state = ListState::default();
            state.select(selected);
            frame.render_stateful_widget(list, popup, &mut state);
        }
        let name = if self.untitled {
            "[untitled]"
        } else {
            self.path
                .file_name()
                .and_then(|v| v.to_str())
                .unwrap_or("[untitled]")
        };
        let mode = self.language_mode.name();
        let encoding = if self.document.has_utf8_bom() {
            "UTF-8 BOM"
        } else {
            "UTF-8"
        };
        let cursor_codepoint = self.cursor_codepoint()?;
        let cursor_syntax = if self.show_syntax_info {
            self.cursor_syntax_info()?.unwrap_or_default()
        } else {
            String::new()
        };
        let dirty = if self.dirty { "[+] " } else { "" };
        let read_only_note = if self.read_only { "[RO] " } else { "" };
        let syntax_note = if self.syntax_plain_from.is_some() {
            " | Syntax: plain (large construct)"
        } else {
            ""
        };
        let wrap_note = if self.wrap.enabled { " | Wrap" } else { "" };
        let macro_note = if self.macro_recording { " | [REC]" } else { "" };
        let last_key_note = if self.show_last_key {
            self.last_key
                .as_ref()
                .map(|key| format!(" | {key}"))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let (mut status, status_style) = if let Some((message, _)) = self
            .command_error
            .as_ref()
            .filter(|(_, expires)| status_time < *expires)
        {
            (
                format!(" Error: {message}"),
                theme_status_style(&self.settings.ui_theme, Some("error")),
            )
        } else if let Some((message, expires)) = self
            .command_notice
            .as_ref()
            .filter(|(_, expires)| Instant::now() < *expires)
        {
            let _ = expires;
            (
                format!(" {message}"),
                theme_status_style(&self.settings.ui_theme, Some("notice")),
            )
        } else if let Some(search) = &self.incremental_search {
            let result_note = search_status_suffix(search);
            (
                format!(
                    " {}: {}{}",
                    search.mode.label(),
                    search.input.as_str(),
                    result_note
                ),
                theme_role_style(&self.settings.ui_theme, &["prompt"]),
            )
        } else if let Some(task) = &self.replacement {
            let percent = task
                .scan_at
                .saturating_mul(100)
                .checked_div(task.source_len)
                .unwrap_or(100);
            (
                format!(" Replacing… {percent}%"),
                theme_role_style(&self.settings.ui_theme, &["info-bar"]),
            )
        } else if self.command_mode {
            (
                if self.save_as_prompt {
                    format!(
                        "Save as ({}): {}",
                        if self.save_as_directory.is_some() {
                            "same directory"
                        } else {
                            "current directory"
                        },
                        self.save_as_input
                    )
                } else if let Some(change) = self.save_conflict_prompt {
                    match change.kind {
                        ExternalChange::Deleted => {
                            "File deleted: [r] recreate, [a] save as, Esc (or Ctrl+[) to cancel"
                                .to_owned()
                        }
                        ExternalChange::Modified | ExternalChange::Created => {
                            "File changed: [o] overwrite, [a] save as, Esc (or Ctrl+[) to cancel"
                                .to_owned()
                        }
                    }
                } else if self.quit_save_prompt {
                    "Save changes? [y] yes, [n] no, Esc (or Ctrl+[) to cancel".to_owned()
                } else if let Some(picker) = &self.prompt_picker {
                    format!("{}{}", picker.status_prefix(chunks[1].width), picker.query)
                } else {
                    format!(":{}", self.command)
                },
                theme_role_style(&self.settings.ui_theme, &["prompt"]),
            )
        } else if let Some(completion) = &self.fim_candidate {
            (
                format!(
                    " {name} | {mode} | {encoding} | {} | {} {} | {}:{} {cursor_codepoint} | Completion {}/{}{wrap_note}{macro_note} ",
                    self.line_ending,
                    self.indent_char,
                    self.indent_width,
                    self.row + 1,
                    self.col + 1,
                    completion.selected + 1,
                    completion.texts.len()
                ),
                theme_role_style(&self.settings.ui_theme, &["info-bar"]),
            )
        } else if let Some(completion) = &self.completion {
            let candidates = completion.candidates.preview(completion.selected)?;
            (
                format!(
                    " {name} | {mode} | {encoding} | {} | {} {} | {}:{} {cursor_codepoint} | Candidates: {candidates}{wrap_note}{macro_note} ",
                    self.line_ending,
                    self.indent_char,
                    self.indent_width,
                    self.row + 1,
                    self.col + 1
                ),
                theme_role_style(&self.settings.ui_theme, &["info-bar"]),
            )
        } else {
            (
                format!(
                    " {read_only_note}{dirty}{name} | {mode} | {encoding} | {} | {} {} | {}:{} {cursor_codepoint}{syntax_note}{wrap_note}{macro_note} ",
                    self.line_ending,
                    self.indent_char,
                    self.indent_width,
                    self.row + 1,
                    self.col + 1
                ),
                theme_role_style(&self.settings.ui_theme, &["info-bar"]),
            )
        };
        status.push_str(&last_key_note);
        let input_style = if self.incremental_search.is_some() {
            theme_role_style(&self.settings.ui_theme, &["prompt"])
        } else {
            status_style
        };
        let input_line = if let Some(search) = &self.incremental_search {
            let suffix = search_status_suffix(search);
            Some(input_status_line(
                format!(" {}: ", search.mode.label()),
                &search.input,
                format!("{suffix}{last_key_note}"),
                input_style,
                selected_text_style(
                    input_style,
                    theme_selection_style(&self.settings.ui_theme, &["prompt", "selection"]),
                    self.settings.common.selection_style.unwrap_or_default(),
                ),
                theme_cursor_style(&self.settings.ui_theme, &["prompt"]),
            ))
        } else if self.command_mode
            && self.prompt_picker.is_none()
            && !self.quit_save_prompt
            && self.save_conflict_prompt.is_none()
        {
            let prefix = if self.save_as_prompt {
                if self.save_as_directory.is_some() {
                    "Save as (same directory): "
                } else {
                    "Save as (current directory): "
                }
            } else {
                ":"
            };
            let suffix = if self.save_as_prompt
                && self
                    .command_error
                    .as_ref()
                    .is_some_and(|(_, until)| Instant::now() < *until)
            {
                format!(" |{status}")
            } else {
                last_key_note.clone()
            };
            Some(input_status_line(
                prefix.to_owned(),
                if self.save_as_prompt {
                    &self.save_as_input
                } else {
                    &self.command
                },
                suffix,
                status_style,
                selected_text_style(
                    status_style,
                    theme_selection_style(&self.settings.ui_theme, &["prompt", "selection"]),
                    self.settings.common.selection_style.unwrap_or_default(),
                ),
                theme_cursor_style(&self.settings.ui_theme, &["prompt"]),
            ))
        } else {
            None
        };
        let error_widget = || {
            Paragraph::new(status_keyword_line(
                &status,
                status_style,
                status_keyword_color(&self.settings.ui_theme, "error"),
            ))
            .style(status_style)
        };
        if let Some(error_area) = search_error_area {
            frame.render_widget(error_widget(), error_area);
        }
        if let Some(line) = input_line {
            frame.render_widget(Paragraph::new(line).style(input_style), chunks[1]);
        } else if self
            .command_error
            .as_ref()
            .is_some_and(|(_, expires)| status_time < *expires)
        {
            frame.render_widget(error_widget(), chunks[1]);
        } else if self
            .command_notice
            .as_ref()
            .is_some_and(|(_, expires)| Instant::now() < *expires)
        {
            frame.render_widget(
                Paragraph::new(status_keyword_line(
                    &status,
                    status_style,
                    status_keyword_color(&self.settings.ui_theme, "notice"),
                ))
                .style(status_style),
                chunks[1],
            );
        } else if self.command_mode {
            frame.render_widget(
                Paragraph::new(prompt_choice_line(
                    &status,
                    &self.settings.ui_theme,
                    status_style,
                ))
                .style(status_style),
                chunks[1],
            );
        } else if self.replacement.is_some() {
            frame.render_widget(Paragraph::new(status).style(status_style), chunks[1]);
        } else {
            let mut items = vec![
                (
                    "loader",
                    if self.pending_fim.is_some() {
                        loader_frame().to_owned()
                    } else {
                        String::new()
                    },
                ),
                ("read-only", read_only_note.trim().to_owned()),
                ("modified", dirty.trim().to_owned()),
                ("file-name", name.to_owned()),
                ("cursor-syntax", cursor_syntax),
                ("language-mode", mode.to_owned()),
                ("encoding", encoding.to_owned()),
                ("line-ending", self.line_ending.to_owned()),
                (
                    "indent",
                    format!("{} {}", self.indent_char, self.indent_width),
                ),
                (
                    "position",
                    format!(
                        "{}/{}:{}/{}",
                        self.row + 1,
                        self.document
                            .line_count()?
                            .map_or_else(|| "…".to_owned(), |n| n.to_string()),
                        self.col + 1,
                        self.document
                            .line_columns(self.line_start)?
                            .map_or_else(|| "…".to_owned(), |n| n.to_string())
                    ),
                ),
                ("cursor-codepoint", cursor_codepoint.to_owned()),
                (
                    "syntax",
                    syntax_note.trim().trim_matches('|').trim().to_owned(),
                ),
            ];
            if let Some(completion) = &self.completion {
                items.push((
                    "completion",
                    format!(
                        "Candidates: {}",
                        completion.candidates.preview(completion.selected)?
                    ),
                ));
            }
            if let Some(completion) = &self.fim_candidate {
                items.push((
                    "completion",
                    format!(
                        "Completion {}/{}",
                        completion.selected + 1,
                        completion.texts.len()
                    ),
                ));
            }
            items.push(("wrap", wrap_note.trim().trim_matches('|').trim().to_owned()));
            items.push((
                "macro",
                macro_note.trim().trim_matches('|').trim().to_owned(),
            ));
            if self.show_last_key
                && let Some(key) = &self.last_key
            {
                items.push(("last-key", key.clone()));
            }
            frame.render_widget(
                Paragraph::new(info_bar_line(&self.settings.ui_theme, &items)).style(status_style),
                chunks[1],
            );
        }
        if let Some(search) = &self.incremental_search {
            let cursor_x = UnicodeWidthStr::width(format!(" {}: ", search.mode.label()).as_str())
                .saturating_add(search.input.cursor_cell());
            if cursor_x < chunks[1].width as usize {
                frame
                    .set_cursor_position(Position::new(chunks[1].x + cursor_x as u16, chunks[1].y));
            }
        } else if self.command_mode {
            let prompt = if self.save_as_prompt {
                if self.save_as_directory.is_some() {
                    "Save as (same directory): "
                } else {
                    "Save as (current directory): "
                }
            } else if let Some(change) = self.save_conflict_prompt {
                match change.kind {
                    ExternalChange::Deleted => {
                        "File deleted: [r] recreate, [a] save as, Esc (or Ctrl+[) to cancel"
                    }
                    ExternalChange::Modified | ExternalChange::Created => {
                        "File changed: [o] overwrite, [a] save as, Esc (or Ctrl+[) to cancel"
                    }
                }
            } else if self.quit_save_prompt {
                "Save changes? [y] yes, [n] no, Esc (or Ctrl+[) to cancel"
            } else {
                ":"
            };
            let command_cursor_x = if let Some(picker) = &self.prompt_picker {
                picker
                    .status_prefix(chunks[1].width)
                    .len()
                    .saturating_add(UnicodeWidthStr::width(picker.query.as_str()))
            } else {
                UnicodeWidthStr::width(prompt).saturating_add(UnicodeWidthStr::width(
                    &self.active_prompt_input_ref()[..self
                        .active_prompt_input_ref()
                        .cursor()
                        .min(self.active_prompt_input_ref().len())],
                ))
            };
            let status_area = chunks[1];
            if command_cursor_x < status_area.width as usize {
                frame.set_cursor_position(Position::new(
                    status_area.x + command_cursor_x as u16,
                    status_area.y,
                ));
            }
        } else if cursor_x < area.width as usize && y < area.height {
            frame.set_cursor_position(Position::new(area.x + cursor_x as u16, area.y + y));
        }
        normalize_wide_cell_styles(frame.buffer_mut());
        Ok(())
    }
    pub(super) fn wrap_gutter(&self) -> usize {
        if self.show_line_numbers {
            (self.row.max(self.top_row) + self.page_rows + 1)
                .to_string()
                .len()
                + 1
                + 1
        } else {
            0
        }
    }
    pub(super) fn draw_wrapped(
        &mut self,
        frame: &mut Frame,
        area: ratatui::layout::Rect,
    ) -> io::Result<(usize, u16)> {
        let focus_start = self.position_wrapped_viewport(area)?;
        let top = self.wrap.top.expect("wrapped viewport was positioned");
        let gutter = self.wrap_gutter();
        let selected = self.selection_range().map(|(a, b)| a.offset..b.offset);
        let mut brackets = bracket_matches::Brackets::for_editor(self);
        let mut selection_matches = SelectionMatches::for_editor(self, selected.as_ref());
        let mut content = Vec::new();
        let mut at = top;
        let mut cursor = (area.width as usize, area.height);
        let mut style_start = None;
        let mut styles = Vec::new();
        let mut bytes = 0;
        for y in 0..area.height {
            let line = self.wrap.line(&self.document, at)?;
            let weight: usize = line.cells.iter().map(|cell| cell.text.len()).sum();
            if bytes + weight > VIEW_BYTES {
                if focus_start.offset >= at.offset && top != focus_start {
                    self.wrap.top = Some(focus_start);
                    return self.draw_wrapped(frame, area);
                }
                break;
            }
            bytes += weight;
            if self.syntax_set.is_some() && style_start != Some(at.line_start) {
                let (text, next) = self.document.line_slice(at.line_start, LINE_BYTES)?;
                styles = self.highlight(at.line_start, &text, next)?;
                style_start = Some(at.line_start);
            }
            let mut spans = Vec::new();
            if self.show_line_numbers {
                let digits = gutter - 2;
                spans.push(Span::styled(
                    if at.col == 0 {
                        format!("{:>digits$} ", at.row + 1)
                    } else {
                        " ".repeat(gutter - 1)
                    },
                    Style::default()
                        .fg(self
                            .syntax_theme
                            .as_ref()
                            .and_then(|theme| theme_setting_color(theme.settings.gutter_foreground))
                            .unwrap_or(Color::DarkGray))
                        .bg(self
                            .syntax_theme
                            .as_ref()
                            .and_then(|theme| theme_setting_color(theme.settings.gutter))
                            .unwrap_or(Color::Reset)),
                ));
                spans.push(Span::raw(" "));
            }
            if let Some(b) = &mut brackets {
                let first = spans.len();
                b.rows.push(bracket_matches::Row {
                    ignored: bracket_matches::exclusions(self, at.line_start),
                    col: at.col,
                    spans: first..first + line.cells.len(),
                    joins_next: true,
                    has_placeholder: line.has_placeholder,
                });
            }
            if line.contains(self.cursor) {
                cursor = (gutter + line.x_at(self.cursor), y);
            }
            for (index, cell) in line.cells.iter().enumerate() {
                let base_style = styles
                    .get(cell.col)
                    .copied()
                    .map(|style| syntax_color(style, self.syntax_theme.as_ref()))
                    .unwrap_or_default();
                let mut style = if selected
                    .as_ref()
                    .is_some_and(|range| range.contains(&cell.offset))
                    || self.additional_selection_contains(cell.offset)
                {
                    let themed = selection_style(
                        self.syntax_theme.as_ref(),
                        self.incremental_search.is_some(),
                    )
                    .add_modifier(Modifier::BOLD);
                    if self.incremental_search.is_some() {
                        themed
                    } else {
                        selected_text_style(
                            base_style,
                            themed,
                            self.settings.common.selection_style.unwrap_or_default(),
                        )
                    }
                } else {
                    base_style
                };
                if cell.offset == self.cursor
                    && let Some(b) = &mut brackets
                {
                    b.cursor = Some((content.len(), spans.len()));
                }
                if cell.offset == self.cursor
                    && let Some(caret) = self
                        .syntax_theme
                        .as_ref()
                        .and_then(|theme| theme_setting_color(theme.settings.caret))
                {
                    style = style.bg(caret);
                }
                if self.has_additional_cursor(cell.offset) {
                    style = style.add_modifier(Modifier::REVERSED);
                }
                if let Some(matches) = selection_matches.as_mut() {
                    let end = line
                        .cells
                        .get(index + 1)
                        .map_or(line.end, |next| next.offset);
                    matches.include_wrapped(cell.offset..end, content.len(), spans.len());
                }
                spans.push(body_span(cell.text.clone(), style));
            }
            if !line.continued
                && line.width < (area.width as usize).saturating_sub(gutter)
                && (self.has_additional_cursor(line.end) || self.cursor == line.end)
            {
                let mut style = Style::default();
                if self.cursor == line.end
                    && let Some(caret) = self
                        .syntax_theme
                        .as_ref()
                        .and_then(|theme| theme_setting_color(theme.settings.caret))
                {
                    style = style.bg(caret);
                }
                if self.has_additional_cursor(line.end) {
                    style = style.add_modifier(Modifier::REVERSED);
                }
                spans.push(body_span(" ".to_owned(), style));
            }
            let mut rendered_line = Line::from(spans);
            if line.contains(self.cursor)
                && let Some(color) = self
                    .syntax_theme
                    .as_ref()
                    .and_then(|theme| theme_setting_color(theme.settings.line_highlight))
            {
                rendered_line = rendered_line.bg(color);
            }
            content.push(rendered_line);
            match line.next {
                Some(next) => at = next,
                None => break,
            }
        }
        if let Some(brackets) = brackets {
            brackets.apply(self, &mut content);
        }
        if let Some(matches) = selection_matches {
            matches.apply(self, &mut content);
        }
        frame.render_widget(
            Paragraph::new(content).style(editor_theme_style(self.syntax_theme.as_ref())),
            area,
        );
        Ok(cursor)
    }
    pub(super) fn draw_fim_candidate(
        &mut self,
        frame: &mut Frame,
        area: ratatui::layout::Rect,
        x: usize,
        y: u16,
    ) {
        let Some(candidate) = &self.fim_candidate else {
            return;
        };
        if candidate.cursor != self.cursor
            || candidate.history_version != self.history_version
            || candidate.selection != self.selection.map(|selection| selection.offset)
            || x >= area.width as usize
            || y >= area.height
        {
            return;
        }
        let color = theme_color(
            &self.settings.ui_theme,
            &["completion", "pending"],
            "foreground",
        )
        .unwrap_or(Color::Gray);
        let continuation_x = if self.wrap.enabled {
            self.wrap_gutter()
        } else if self.show_line_numbers {
            (self.top_row + area.height as usize + 1).to_string().len() + 2
        } else {
            0
        };
        let text = &candidate.texts[candidate.selected];
        let line_breaks = text.matches('\n').count();
        let can_shift_document_rows = if self.wrap.enabled {
            let start = self
                .wrap
                .locate(&self.document, self.position(), self.line_start)
                .ok();
            start.is_some_and(|start| {
                self.wrap
                    .line(&self.document, start)
                    .is_ok_and(|line| !line.continued)
            })
        } else {
            true
        };
        let suffix = if line_breaks > 0 && can_shift_document_rows {
            Some(
                (x..area.width as usize)
                    .map(|column| frame.buffer_mut()[(area.x + column as u16, area.y + y)].clone())
                    .collect::<Vec<_>>(),
            )
        } else {
            None
        };
        if line_breaks > 0 && can_shift_document_rows {
            let shift = line_breaks.min((area.height - y - 1) as usize);
            for source_row in ((y as usize + 1)..(area.height as usize - shift)).rev() {
                let source = (0..area.width)
                    .map(|column| {
                        frame.buffer_mut()[(area.x + column, area.y + source_row as u16)].clone()
                    })
                    .collect::<Vec<_>>();
                let destination_row = source_row + shift;
                for (column, cell) in source.into_iter().enumerate() {
                    frame.buffer_mut()[(area.x + column as u16, area.y + destination_row as u16)] =
                        cell;
                }
            }
            frame.buffer_mut().set_string(
                area.x + x as u16,
                area.y + y,
                " ".repeat(area.width.saturating_sub(x as u16) as usize),
                Style::default(),
            );
        }
        let mut column = x;
        let mut row = y;
        let mut final_row = y;
        let mut final_column = x;
        let style = Style::default().fg(color);
        for grapheme in text.graphemes(true) {
            if grapheme == "\n" || grapheme == "\r\n" {
                row = row.saturating_add(1);
                if row >= area.height {
                    break;
                }
                frame.buffer_mut().set_string(
                    area.x,
                    area.y.saturating_add(row),
                    " ".repeat(area.width as usize),
                    Style::default(),
                );
                column = continuation_x;
                final_row = row;
                final_column = column;
                continue;
            }
            let text = if grapheme == "\t" {
                " ".repeat(
                    self.indent_width
                        .saturating_sub(column % self.indent_width.max(1)),
                )
            } else {
                grapheme.to_owned()
            };
            let width = UnicodeWidthStr::width(text.as_str()).max(1);
            if column.saturating_add(width) > area.width as usize {
                if !self.wrap.enabled {
                    break;
                }
                row = row.saturating_add(1);
                column = continuation_x;
            }
            if row >= area.height {
                break;
            }
            if column == continuation_x && row > y {
                frame.buffer_mut().set_string(
                    area.x,
                    area.y.saturating_add(row),
                    " ".repeat(area.width as usize),
                    Style::default(),
                );
            }
            frame.buffer_mut().set_string(
                area.x.saturating_add(column as u16),
                area.y.saturating_add(row),
                text,
                style,
            );
            column = column.saturating_add(width);
            final_row = row;
            final_column = column;
        }
        if let Some(suffix) = suffix
            && final_row < area.height
        {
            let suffix_at = final_column.min(area.width as usize);
            for (offset, cell) in suffix.into_iter().enumerate() {
                let destination_column = suffix_at + offset;
                if destination_column >= area.width as usize {
                    break;
                }
                frame.buffer_mut()[(area.x + destination_column as u16, area.y + final_row)] = cell;
            }
        }
    }
}
