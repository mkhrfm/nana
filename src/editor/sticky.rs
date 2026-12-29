//! Sticky Scroll context and rendering.
use super::*;

impl Editor {
    pub(super) fn sticky_syntax_styles(
        &mut self,
        start: usize,
        text: &str,
        max_replay_rows: usize,
    ) -> io::Result<(Option<SyntaxLine>, usize)> {
        let (Some(set), Some(theme), Some(syntax_name)) = (
            self.syntax_set.as_ref(),
            self.syntax_theme.as_ref(),
            self.language_mode.syntax_name(),
        ) else {
            return Ok((None, 0));
        };
        let Some(syntax) = set.find_syntax_by_name(syntax_name) else {
            return Ok((None, 0));
        };
        let state = self
            .syntax_viewport
            .iter()
            .chain(self.syntax_frontier.iter())
            .chain(self.syntax_checkpoints.iter())
            .filter(|state| state.next <= start)
            .max_by_key(|state| state.next);
        let highlighter = Highlighter::new(theme);
        let (mut at, mut row, mut highlight_state, mut parse_state) = if let Some(state) = state {
            (
                state.next,
                state.row,
                state.highlight_state.clone(),
                state.parse_state.clone(),
            )
        } else {
            (
                0,
                0,
                HighlightState::new(&highlighter, Default::default()),
                ParseState::new(syntax),
            )
        };
        let mut replayed = 0;
        while at < start {
            if replayed == max_replay_rows {
                break;
            }
            let (line, next) = self.document.line_slice(at, LINE_BYTES)?;
            let Some(next) = next else {
                return Ok((None, replayed));
            };
            let input = format!("{line}\n");
            #[cfg(test)]
            {
                self.syntax_lines_parsed += 1;
            }
            let Ok(ops) = parse_state.parse_line(&input, set) else {
                return Ok((None, replayed));
            };
            RangedHighlightIterator::new(&mut highlight_state, &ops, &input, &highlighter)
                .for_each(drop);
            at = next;
            row += 1;
            replayed += 1;
        }
        if at < start {
            let Some(state_weight) = syntax_state_weight(&highlight_state, &parse_state) else {
                return Ok((None, replayed));
            };
            let state = SyntaxState {
                state_weight,
                next: at,
                row,
                highlight_state,
                parse_state,
            };
            if self
                .syntax_frontier
                .as_ref()
                .is_none_or(|frontier| frontier.next <= at)
            {
                self.syntax_frontier = Some(state.clone());
            }
            self.syntax_checkpoints
                .retain(|checkpoint| checkpoint.next != at);
            self.syntax_checkpoints.push_back(state);
            self.syntax_replay_pending = true;
            let reserved = self
                .syntax_viewport
                .iter()
                .chain(self.syntax_frontier.iter())
                .map(|checkpoint| checkpoint.state_weight)
                .sum();
            trim_syntax_checkpoints(&mut self.syntax_checkpoints, reserved);
            return Ok((None, replayed));
        }
        let input = format!("{text}\n");
        Ok((
            SyntaxLine::parse(
                start,
                &input,
                set,
                &highlighter,
                &mut highlight_state,
                &mut parse_state,
                // Sticky context may be a UTF-8-trimmed prefix of a long line.
                self.highlight_matching_brackets
                    && (text.len() < LINE_BYTES - 3 || start + text.len() == self.document.len()),
            ),
            replayed,
        ))
    }

    pub(super) fn markdown_sticky_context_rows(
        &mut self,
    ) -> io::Result<Option<Vec<(usize, usize, String)>>> {
        let Some(set) = self.syntax_set.as_ref() else {
            return Ok(None);
        };
        let Some(syntax) = set.find_syntax_by_name("MultiMarkdown") else {
            return Ok(None);
        };
        if self.top_offset == 0 {
            return Ok(Some(Vec::new()));
        }
        if self.sticky_markdown_state.as_ref().is_some_and(|state| {
            self.top_offset < state.next
                && state
                    .history_floor
                    .is_some_and(|floor| self.top_offset < floor)
        }) {
            self.sticky_markdown_state = None;
        }
        if self.sticky_markdown_state.is_none() {
            self.sticky_markdown_state = Some(MarkdownStickyState {
                next: 0,
                row: 0,
                parse_state: ParseState::new(syntax),
                headings: std::array::from_fn(|_| None),
                base_headings: std::array::from_fn(|_| None),
                heading_events: VecDeque::new(),
                history_floor: None,
                previous_line: None,
            });
        }

        let mut exhausted = false;
        while self
            .sticky_markdown_state
            .as_ref()
            .is_some_and(|state| state.next < self.top_offset)
        {
            if self.syntax_replay_remaining == 0 {
                exhausted = true;
                break;
            }
            let (at, row) = self
                .sticky_markdown_state
                .as_ref()
                .map(|state| (state.next, state.row))
                .expect("Markdown sticky state initialized above");
            let (line, next) = self.document.line_slice(at, LINE_BYTES)?;
            let input = format!("{line}\n");
            let (ops, previous_line) = {
                let state = self
                    .sticky_markdown_state
                    .as_mut()
                    .expect("Markdown sticky state initialized above");
                let ops = state
                    .parse_state
                    .parse_line(&input, set)
                    .unwrap_or_default();
                (ops, state.previous_line)
            };
            let mut heading_level = None;
            let mut atx_begin = false;
            let mut setext = false;
            let mut heading_scope = false;
            for (_, op) in &ops {
                if let ScopeStackOp::Push(scope) = op {
                    let name = scope.build_string();
                    if name == "punctuation.definition.heading.begin.markdown" {
                        atx_begin = true;
                    }
                    if name == "punctuation.definition.heading.setext.markdown" {
                        setext = true;
                    }
                    if name.starts_with("markup.heading.") && name.ends_with(".markdown") {
                        heading_scope = true;
                    }
                }
            }
            if heading_scope && atx_begin {
                let marker_count = line
                    .trim_start_matches(' ')
                    .chars()
                    .take_while(|ch| *ch == '#')
                    .count();
                if (1..=6).contains(&marker_count) {
                    heading_level = Some(marker_count);
                }
            } else if heading_scope && setext {
                let underline = line.trim();
                if underline.starts_with('=') {
                    heading_level = Some(1);
                } else if underline.starts_with('-') {
                    heading_level = Some(2);
                }
            }
            let state = self
                .sticky_markdown_state
                .as_mut()
                .expect("Markdown sticky state initialized above");
            if let Some(level) = heading_level {
                if atx_begin {
                    Self::set_markdown_sticky_heading(state, level, row, at);
                } else if setext && let Some((previous_row, previous_at)) = previous_line {
                    Self::set_markdown_sticky_heading(state, level, previous_row, previous_at);
                }
            }
            state.previous_line = Some((row, at));
            state.row += 1;
            state.next = next.unwrap_or(self.document.len());
            self.syntax_replay_remaining -= 1;
        }
        if exhausted {
            self.syntax_replay_pending = true;
            return Ok(Some(Vec::new()));
        }
        let Some(state) = self.sticky_markdown_state.as_ref() else {
            return Ok(Some(Vec::new()));
        };
        let mut active = state.base_headings;
        for (row, level, start) in state
            .heading_events
            .iter()
            .filter(|(_, _, start)| *start < self.top_offset)
        {
            Self::apply_markdown_heading(&mut active, *level, *row, *start);
        }
        let mut rows = Vec::new();
        for (row, start) in active.into_iter().flatten() {
            let (text, _) = self.document.line_slice(start, LINE_BYTES)?;
            rows.push((row, start, text));
        }
        if rows.len() > self.sticky_scroll_lines {
            rows.truncate(self.sticky_scroll_lines);
        }
        Ok(Some(rows))
    }

    pub(super) fn set_markdown_sticky_heading(
        state: &mut MarkdownStickyState,
        level: usize,
        row: usize,
        start: usize,
    ) {
        Self::apply_markdown_heading(&mut state.headings, level, row, start);
        state.heading_events.push_back((row, level, start));
        if state.heading_events.len() > SYNTAX_ROWS
            && let Some((old_row, old_level, old_start)) = state.heading_events.pop_front()
        {
            Self::apply_markdown_heading(&mut state.base_headings, old_level, old_row, old_start);
            state.history_floor = Some(old_start);
        }
    }

    pub(super) fn apply_markdown_heading(
        headings: &mut [Option<(usize, usize)>; 6],
        level: usize,
        row: usize,
        start: usize,
    ) {
        let index = level - 1;
        headings[index] = Some((row, start));
        for deeper in headings.iter_mut().skip(level) {
            *deeper = None;
        }
    }

    pub(super) fn toml_sticky_context_rows(
        &mut self,
    ) -> io::Result<Option<Vec<(usize, usize, String)>>> {
        let Some(set) = self.syntax_set.as_ref() else {
            return Ok(None);
        };
        let Some(syntax) = set.find_syntax_by_name("TOML") else {
            return Ok(None);
        };
        if self.top_offset == 0 {
            return Ok(Some(Vec::new()));
        }
        if self.sticky_toml_state.as_ref().is_some_and(|state| {
            self.top_offset < state.next
                && state
                    .history_floor
                    .is_some_and(|floor| self.top_offset <= floor)
        }) {
            self.sticky_toml_state = None;
        }
        if self.sticky_toml_state.is_none() {
            self.sticky_toml_state = Some(TomlStickyState {
                next: 0,
                row: 0,
                parse_state: ParseState::new(syntax),
                contexts: VecDeque::new(),
                base_contexts: Vec::new(),
                history_floor: None,
            });
        }

        let mut exhausted = false;
        while self
            .sticky_toml_state
            .as_ref()
            .is_some_and(|state| state.next < self.top_offset)
        {
            if self.syntax_replay_remaining == 0 {
                exhausted = true;
                break;
            }
            let (at, row) = self
                .sticky_toml_state
                .as_ref()
                .map(|state| (state.next, state.row))
                .expect("TOML sticky state initialized above");
            let (line, next) = self.document.line_slice(at, LINE_BYTES)?;
            let input = format!("{line}\n");
            let ops = {
                let state = self
                    .sticky_toml_state
                    .as_mut()
                    .expect("TOML sticky state initialized above");
                state
                    .parse_state
                    .parse_line(&input, set)
                    .unwrap_or_default()
            };
            let mut table_begin = false;
            let mut table_end = false;
            let mut array_begin = false;
            let mut array_end = false;
            for (_, op) in &ops {
                if let ScopeStackOp::Push(scope) = op {
                    match scope.build_string().as_str() {
                        "punctuation.definition.table.begin.toml" => table_begin = true,
                        "punctuation.definition.table.end.toml" => table_end = true,
                        "punctuation.definition.table.array.begin.toml" => array_begin = true,
                        "punctuation.definition.table.array.end.toml" => array_end = true,
                        _ => {}
                    }
                }
            }
            let is_array = array_begin && array_end;
            if (table_begin && table_end) || is_array {
                let path = Self::toml_header_path(&input, is_array);
                let context = TomlTableContext {
                    row,
                    start: at,
                    path,
                };
                let state = self
                    .sticky_toml_state
                    .as_mut()
                    .expect("TOML sticky state initialized above");
                state.contexts.push_back(context);
                if state.contexts.len() > SYNTAX_ROWS
                    && let Some(older) = state.contexts.pop_front()
                {
                    Self::apply_toml_table_context(&mut state.base_contexts, older.clone());
                    state.history_floor = Some(older.start);
                }
            }
            let state = self
                .sticky_toml_state
                .as_mut()
                .expect("TOML sticky state initialized above");
            state.row += 1;
            state.next = next.unwrap_or(self.document.len());
            self.syntax_replay_remaining -= 1;
        }
        if exhausted {
            self.syntax_replay_pending = true;
            return Ok(Some(Vec::new()));
        }
        let Some(state) = self.sticky_toml_state.as_ref() else {
            return Ok(Some(Vec::new()));
        };
        let mut active = state.base_contexts.clone();
        for context in state
            .contexts
            .iter()
            .filter(|context| context.start < self.top_offset)
        {
            Self::apply_toml_table_context(&mut active, context.clone());
        }
        let mut rows = Vec::new();
        for context in active {
            let (text, _) = self.document.line_slice(context.start, LINE_BYTES)?;
            rows.push((context.row, context.start, text));
        }
        if rows.len() > self.sticky_scroll_lines {
            rows.truncate(self.sticky_scroll_lines);
        }
        Ok(Some(rows))
    }

    pub(super) fn toml_header_path(input: &str, is_array: bool) -> Option<Vec<String>> {
        const MAX_STORED_PATH_BYTES: usize = 1024;
        const MAX_STORED_PATH_DEPTH: usize = 64;
        let root: toml::Table = toml::from_str(input).ok()?;
        let mut current = &root;
        let mut path = Vec::new();
        let mut path_bytes = 0usize;
        let mut ended_in_array = false;
        loop {
            if current.is_empty() {
                break;
            }
            if current.len() != 1 {
                return None;
            }
            let (key, value) = current.iter().next()?;
            path_bytes = path_bytes.saturating_add(key.len());
            if path_bytes > MAX_STORED_PATH_BYTES || path.len() >= MAX_STORED_PATH_DEPTH {
                return None;
            }
            path.push(key.clone());
            match value {
                toml::Value::Table(table) => current = table,
                toml::Value::Array(_) => {
                    ended_in_array = true;
                    break;
                }
                _ => return None,
            }
        }
        if path.is_empty() || ended_in_array != is_array {
            return None;
        }
        Some(path)
    }

    pub(super) fn apply_toml_table_context(
        active: &mut Vec<TomlTableContext>,
        context: TomlTableContext,
    ) {
        let Some(path) = context.path.as_ref() else {
            active.clear();
            active.push(context);
            return;
        };
        active.retain(|ancestor| {
            ancestor.path.as_ref().is_some_and(|ancestor_path| {
                ancestor_path.len() < path.len() && path.starts_with(ancestor_path)
            })
        });
        active.push(context);
    }

    pub(super) fn sticky_context_rows(&mut self) -> io::Result<Vec<(usize, usize, String)>> {
        const LOOKBACK_BYTES: usize = 128 * 1024;
        if !self.sticky_scroll || self.sticky_scroll_lines == 0 || self.top_offset == 0 {
            return Ok(Vec::new());
        }
        if self.language_mode == LanguageMode::MultiMarkdown
            && let Some(rows) = self.markdown_sticky_context_rows()?
        {
            return Ok(rows);
        }
        if self.language_mode == LanguageMode::Toml
            && let Some(rows) = self.toml_sticky_context_rows()?
        {
            return Ok(rows);
        }
        let (top_line, _) = self.document.line_slice(self.top_offset, LINE_BYTES)?;
        let indent = |line: &str| -> Option<usize> {
            let mut columns = 0usize;
            for ch in line.chars() {
                match ch {
                    ' ' => {
                        columns += 1;
                    }
                    '\t' => {
                        columns += self.indent_width - columns % self.indent_width;
                    }
                    '\r' => {}
                    _ if ch.is_whitespace() => {}
                    _ => return Some(columns),
                }
            }
            None
        };
        let mut threshold = indent(&top_line);
        if threshold.is_none() {
            // Empty viewport rows do not carry a useful indentation level.
            // Prefer the next non-empty line, which describes the code entering
            // the viewport, then fall back to the nearest preceding code line
            // for blank rows at end of file.
            let mut next = self.top_offset;
            let mut scanned = 0usize;
            while next < self.document.len() && scanned < LOOKBACK_BYTES {
                let search_end = next.saturating_add(LOOKBACK_BYTES - scanned);
                let mut next_line = None;
                for offset in next..search_end.min(self.document.len()) {
                    if self.document.byte(offset)? == b'\n' {
                        next_line = Some(offset + 1);
                        break;
                    }
                }
                let Some(next_line) = next_line else {
                    break;
                };
                scanned = scanned.saturating_add(next_line.saturating_sub(next));
                let (line, _) = self.document.line_slice(next_line, LINE_BYTES)?;
                if let Some(columns) = indent(&line) {
                    threshold = Some(columns);
                    break;
                }
                next = next_line;
            }
        }
        if threshold.is_none() {
            let mut previous = self.top_offset;
            let mut scanned = 0usize;
            while previous > 0 && scanned < LOOKBACK_BYTES {
                let search_end = previous - 1;
                let chunk_start = search_end.saturating_sub(LOOKBACK_BYTES - scanned);
                let mut start = None;
                for offset in (chunk_start..search_end).rev() {
                    if self.document.byte(offset)? == b'\n' {
                        start = Some(offset + 1);
                        break;
                    }
                }
                let Some(start) = start.or_else(|| (chunk_start == 0).then_some(0)) else {
                    break;
                };
                let (line, _) = self.document.line_slice(start, LINE_BYTES)?;
                scanned = scanned.saturating_add(previous - start);
                if let Some(columns) = indent(&line) {
                    threshold = Some(columns);
                    break;
                }
                previous = start;
            }
        }
        let Some(mut threshold) = threshold else {
            return Ok(Vec::new());
        };
        let mut result = Vec::new();
        let mut at = self.top_offset;
        let mut row = self.top_row;
        let mut scanned = 0usize;
        while at > 0 && scanned < LOOKBACK_BYTES && threshold > 0 {
            // `at - 1` is the newline immediately before the current line.
            // Exclude it so the search finds the delimiter before the parent line.
            let search_end = at - 1;
            let chunk_start = search_end.saturating_sub(LOOKBACK_BYTES - scanned);
            let mut start = None;
            for offset in (chunk_start..search_end).rev() {
                if self.document.byte(offset)? == b'\n' {
                    start = Some(offset + 1);
                    break;
                }
            }
            let Some(start) = start.or_else(|| (chunk_start == 0).then_some(0)) else {
                break;
            };
            let (line, _) = self.document.line_slice(start, LINE_BYTES)?;
            scanned = scanned.saturating_add(at - start);
            row = row.saturating_sub(1);
            at = start;
            if let Some(columns) = indent(&line)
                && columns < threshold
            {
                result.push((row, start, line));
                threshold = columns;
            }
        }
        result.reverse();
        if result.len() > self.sticky_scroll_lines {
            result.truncate(self.sticky_scroll_lines);
        }
        Ok(result)
    }

    pub(super) fn draw_sticky_context(
        &mut self,
        frame: &mut Frame,
        area: ratatui::layout::Rect,
        rows: &[(usize, usize, String)],
        digits: usize,
    ) -> io::Result<()> {
        let background = ui_theme_color(&self.settings.ui_theme, "sticky-scroll", "background")
            .or_else(|| ui_theme_color(&self.settings.ui_theme, "common", "background"))
            .unwrap_or(Color::Reset);
        let foreground = self
            .syntax_theme
            .as_ref()
            .and_then(|theme| theme_setting_color(theme.settings.foreground))
            .or_else(|| ui_theme_color(&self.settings.ui_theme, "common", "foreground"))
            .unwrap_or(Color::Reset);
        let gutter = if self.show_line_numbers {
            digits + 1
        } else {
            0
        };
        let body_left_padding = usize::from(self.show_line_numbers);
        let mut lines = Vec::new();
        for (row, start, text) in rows.iter().take(area.height as usize) {
            let mut spans = Vec::new();
            if self.show_line_numbers {
                let gutter_foreground = self
                    .syntax_theme
                    .as_ref()
                    .and_then(|theme| theme_setting_color(theme.settings.gutter_foreground))
                    .unwrap_or(Color::DarkGray);
                spans.push(Span::styled(
                    format!("{:>digits$} ", row + 1),
                    Style::default().fg(gutter_foreground).bg(background),
                ));
                spans.push(Span::styled(" ", Style::default().bg(background)));
            }
            let available = (area.width as usize).saturating_sub(gutter + body_left_padding);
            let mut used = 0usize;
            let mut col = 0usize;
            let cached_styles = self
                .syntax_cache
                .iter()
                .find(|line| line.start == *start && !line.stale)
                .map(|line| line.styles.clone());
            let computed_styles = if cached_styles.is_none() {
                let (styles, replayed) =
                    self.sticky_syntax_styles(*start, text, self.syntax_replay_remaining)?;
                self.syntax_replay_remaining -= replayed;
                styles
            } else {
                None
            };
            let styles = cached_styles.or_else(|| {
                computed_styles.map(|line| {
                    let styles = line.styles.clone();
                    cache_syntax_line(&mut self.syntax_cache, line, self.syntax_rewinding);
                    styles
                })
            });
            let styles = styles.as_deref();
            for (index, grapheme) in text.graphemes(true).enumerate() {
                let width = if grapheme == "\t" {
                    self.indent_width - col % self.indent_width
                } else {
                    UnicodeWidthStr::width(grapheme).max(1)
                };
                if used + width > available {
                    break;
                }
                let style = styles
                    .and_then(|styles| styles.get(index).copied())
                    .map(|style| syntax_color(style, self.syntax_theme.as_ref()))
                    .unwrap_or_else(|| Style::default().fg(foreground))
                    .bg(background);
                spans.push(Span::styled(
                    if grapheme == "\t" {
                        " ".repeat(width)
                    } else {
                        grapheme.to_owned()
                    },
                    style,
                ));
                used += width;
                col += width;
            }
            lines.push(Line::from(spans).style(Style::default().bg(background)));
        }
        frame.render_widget(
            Paragraph::new(lines).style(Style::default().bg(background)),
            area,
        );
        Ok(())
    }
}
