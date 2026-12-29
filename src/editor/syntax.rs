//! Bounded syntax parsing and cache invalidation.
use super::*;

pub(super) fn trim_syntax_checkpoints(checkpoints: &mut VecDeque<SyntaxState>, reserved: usize) {
    checkpoints.make_contiguous().sort_by_key(|state| state.row);
    let newest = checkpoints.iter().map(|state| state.row).max().unwrap_or(0);
    checkpoints.retain(|state| newest.saturating_sub(state.row) <= SYNTAX_CHECKPOINT_HORIZON_ROWS);
    while checkpoints.len() > SYNTAX_ROWS
        || checkpoints
            .iter()
            .map(|state| state.state_weight)
            .sum::<usize>()
            + reserved
            > SYNTAX_STATE_BYTES
    {
        if checkpoints.len() <= 2 {
            checkpoints.pop_front();
            continue;
        }
        // Remove the checkpoint whose neighbors are closest together. This
        // preserves broad coverage instead of repeatedly thinning only the
        // oldest half as new checkpoints arrive.
        let index = (1..checkpoints.len() - 1)
            .min_by_key(|&index| {
                checkpoints[index + 1]
                    .row
                    .saturating_sub(checkpoints[index - 1].row)
            })
            .unwrap();
        checkpoints.remove(index);
    }
}
pub(super) fn cache_syntax_line(
    cache: &mut VecDeque<SyntaxLine>,
    line: SyntaxLine,
    rewinding: bool,
) {
    cache.retain(|cached| cached.start != line.start);
    cache.push_back(line);
    while cache.len() > SYNTAX_ROWS
        || cache
            .iter()
            .map(|line| line.styles.len() * std::mem::size_of::<SyntaxStyle>())
            .sum::<usize>()
            > SYNTAX_BYTES
    {
        if rewinding {
            // Keep the earlier lookback and imminent viewport, not the rows
            // farther below it that a preceding downward pass happened to cache.
            let index = cache
                .iter()
                .enumerate()
                .max_by_key(|(_, line)| line.start)
                .unwrap()
                .0;
            cache.remove(index);
        } else {
            cache.pop_front();
        }
    }
}
// Debug walks all parser-owned strings and vectors without retaining a serialized copy.
// Its bounded writer also stops a parser state from growing with document nesting.
pub(super) fn syntax_state_weight(highlight: &HighlightState, parse: &ParseState) -> Option<usize> {
    struct Budget(usize);
    impl std::fmt::Write for Budget {
        fn write_str(&mut self, text: &str) -> std::fmt::Result {
            self.0 = self.0.saturating_add(text.len());
            if self.0 > SYNTAX_STATE_BYTES / 2 {
                Err(std::fmt::Error)
            } else {
                Ok(())
            }
        }
    }
    let mut budget = Budget(0);
    std::fmt::write(&mut budget, format_args!("{highlight:?}{parse:?}")).ok()?;
    Some(budget.0)
}

impl SyntaxLine {
    // Use the same parse operations for colors and bracket exclusions. No
    // parser is run by the matcher, even after a cache miss.
    pub(super) fn parse(
        start: usize,
        input: &str,
        set: &SyntaxSet,
        highlighter: &Highlighter<'_>,
        state: &mut HighlightState,
        parser: &mut ParseState,
        track_brackets: bool,
    ) -> Option<Self> {
        use syntect::parsing::Scope;
        static EXCLUDED: std::sync::LazyLock<[Scope; 2]> = std::sync::LazyLock::new(|| {
            [
                Scope::new("string").unwrap(),
                Scope::new("comment").unwrap(),
            ]
        });
        let ops = parser.parse_line(input, set).ok()?;
        let path = track_brackets.then(|| state.path.clone());
        let tokens = syntect::highlighting::HighlightIterator::new(state, &ops, input, highlighter)
            .collect();
        let Some(mut path) = path else {
            return Some(Self {
                start,
                styles: syntax_styles(input, tokens),
                stale: false,
                ignored_brackets: None,
            });
        };
        let mut changes = ops.iter().peekable();
        let mut ignored = Some(Vec::new());
        let mut excluded = None;
        let styles = syntax_styles_with(input, tokens, |col, offset, text| {
            if ignored.is_none() || bracket_matches::pair(text).is_none() {
                return;
            }
            while let Some((_, op)) = changes.next_if(|(at, _)| *at <= offset) {
                if path.apply(op).is_err() {
                    ignored = None;
                    return;
                }
                excluded = None;
            }
            if *excluded.get_or_insert_with(|| {
                path.as_slice()
                    .iter()
                    .any(|s| EXCLUDED.iter().any(|prefix| prefix.is_prefix_of(*s)))
            }) && let Some(bits) = &mut ignored
            {
                bits.resize(col / 64 + 1, 0u64);
                bits[col / 64] |= 1 << (col % 64);
            }
        });
        Some(Self {
            start,
            styles,
            stale: false,
            ignored_brackets: ignored.map(Arc::from),
        })
    }
}

impl Editor {
    pub(super) fn highlight(
        &mut self,
        start: usize,
        text: &str,
        next: Option<usize>,
    ) -> io::Result<Vec<SyntaxStyle>> {
        if self.syntax_plain_from.is_some_and(|offset| start >= offset) {
            return Ok(vec![]);
        }
        let (Some(set), Some(theme)) = (&self.syntax_set, &self.syntax_theme) else {
            return Ok(vec![]);
        };
        let first = std::mem::take(&mut self.syntax_frame_first);
        if first {
            if let Some(previous) = self.syntax_last_view_start
                && previous != start
            {
                self.syntax_rewinding = start < previous;
            }
            self.syntax_last_view_start = Some(start);
        }
        let cached = self.syntax_cache.iter().find(|line| line.start == start);
        let stale_styles = cached
            .filter(|line| line.stale)
            .map(|line| line.styles.clone());
        let earlier = self
            .syntax_viewport
            .as_ref()
            .is_some_and(|state| start < state.next);
        if (!first || earlier)
            && let Some(cached) = cached.filter(|line| !line.stale)
        {
            return Ok(cached.styles.clone());
        }
        // A line exceeding the work budget is rendered as text without allocating its remainder.
        if next.is_none() && start + text.len() < self.document.len() {
            self.syntax_plain_from = Some(start);
            return Ok(vec![]);
        }
        let syntax_name = self
            .language_mode
            .syntax_name()
            .expect("Syntax highlighting is enabled for this mode");
        let syntax = set
            .find_syntax_by_name(syntax_name)
            .expect("Bundled syntax for the selected language mode");
        // Color eviction must not discard our position in the parser. Choose
        // the nearest valid input state, independent of the color cache order.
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
        while at < start {
            if self.syntax_replay_remaining == 0 {
                let Some(state_weight) = syntax_state_weight(&highlight_state, &parse_state) else {
                    self.syntax_plain_from = Some(at);
                    return Ok(vec![]);
                };
                self.syntax_frontier = Some(SyntaxState {
                    state_weight,
                    next: at,
                    row,
                    highlight_state,
                    parse_state,
                });
                let reserved = self
                    .syntax_viewport
                    .iter()
                    .chain(self.syntax_frontier.iter())
                    .map(|state| state.state_weight)
                    .sum();
                trim_syntax_checkpoints(&mut self.syntax_checkpoints, reserved);
                self.syntax_replay_pending = true;
                return Ok(stale_styles.unwrap_or_default());
            }
            let (line, next) = self.document.line_slice(at, LINE_BYTES)?;
            if let Some(next) = next {
                #[cfg(test)]
                {
                    self.syntax_lines_parsed += 1;
                }
                let input = format!("{line}\n");
                self.syntax_replay_remaining -= 1;
                if self.syntax_rewinding && row + SYNTAX_CHECKPOINT_ROWS >= self.top_row {
                    if let Some(cached) = SyntaxLine::parse(
                        at,
                        &input,
                        set,
                        &highlighter,
                        &mut highlight_state,
                        &mut parse_state,
                        self.highlight_matching_brackets,
                    ) {
                        cache_syntax_line(&mut self.syntax_cache, cached, true);
                    }
                } else if let Ok(ops) = parse_state.parse_line(&input, set) {
                    RangedHighlightIterator::new(&mut highlight_state, &ops, &input, &highlighter)
                        .for_each(drop);
                }
                row += 1;
                if row % SYNTAX_CHECKPOINT_ROWS == 0 {
                    let Some(state_weight) = syntax_state_weight(&highlight_state, &parse_state)
                    else {
                        self.syntax_plain_from = Some(at);
                        return Ok(vec![]);
                    };
                    self.syntax_checkpoints.retain(|state| state.next != next);
                    self.syntax_checkpoints.push_back(SyntaxState {
                        state_weight,
                        next,
                        row,
                        highlight_state: highlight_state.clone(),
                        parse_state: parse_state.clone(),
                    });
                    let reserved = self
                        .syntax_viewport
                        .iter()
                        .chain(self.syntax_frontier.iter())
                        .map(|state| state.state_weight)
                        .sum();
                    trim_syntax_checkpoints(&mut self.syntax_checkpoints, reserved);
                }
                at = next;
            } else {
                self.syntax_plain_from = Some(at);
                return Ok(vec![]);
            }
        }
        if first {
            // Even a cached first visible line must advance the viewport state:
            // otherwise the next frame would replay from an ever older offset.

            let Some(state_weight) = syntax_state_weight(&highlight_state, &parse_state) else {
                self.syntax_plain_from = Some(start);
                return Ok(vec![]);
            };
            self.syntax_viewport = Some(SyntaxState {
                state_weight,
                next: start,
                row,
                highlight_state: highlight_state.clone(),
                parse_state: parse_state.clone(),
            });
        }
        let reserved = self
            .syntax_viewport
            .iter()
            .chain(self.syntax_frontier.iter())
            .map(|state| state.state_weight)
            .sum();
        trim_syntax_checkpoints(&mut self.syntax_checkpoints, reserved);
        if let Some(cached) = self
            .syntax_cache
            .iter()
            .find(|line| line.start == start && !line.stale)
        {
            return Ok(cached.styles.clone());
        }
        let line = format!("{text}\n");
        #[cfg(test)]
        {
            self.syntax_lines_parsed += 1;
        }
        let cached = SyntaxLine::parse(
            start,
            &line,
            set,
            &highlighter,
            &mut highlight_state,
            &mut parse_state,
            self.highlight_matching_brackets,
        )
        .unwrap_or_else(|| SyntaxLine {
            start,
            styles: vec![],
            stale: false,
            ignored_brackets: None,
        });
        let styles = cached.styles.clone();
        let Some(state_weight) = syntax_state_weight(&highlight_state, &parse_state) else {
            self.syntax_plain_from = Some(start);
            return Ok(vec![]);
        };
        let next = next.unwrap_or(self.document.len());
        // Follow newly parsed rows even when repainting an older region. If
        // its colors were evicted, retaining a later frontier would force each
        // miss to replay from the viewport start instead of this previous row.
        self.syntax_frontier = Some(SyntaxState {
            state_weight,
            next,
            row: row + 1,
            highlight_state,
            parse_state,
        });
        if (row + 1) % SYNTAX_CHECKPOINT_ROWS == 0 {
            self.syntax_checkpoints.retain(|state| state.next != next);
            self.syntax_checkpoints
                .push_back(self.syntax_frontier.as_ref().unwrap().clone());
        }
        let reserved = self
            .syntax_viewport
            .iter()
            .chain(self.syntax_frontier.iter())
            .map(|state| state.state_weight)
            .sum();
        trim_syntax_checkpoints(&mut self.syntax_checkpoints, reserved);
        debug_assert!(self.syntax_state_bytes() <= SYNTAX_STATE_BYTES);
        cache_syntax_line(&mut self.syntax_cache, cached, self.syntax_rewinding);
        Ok(styles)
    }
    pub(super) fn cursor_syntax_info(&self) -> io::Result<Option<String>> {
        let (Some(set), Some(syntax_name), Some(theme)) = (
            self.syntax_set.as_ref(),
            self.language_mode.syntax_name(),
            self.syntax_theme.as_ref(),
        ) else {
            return Ok(None);
        };
        let Some(syntax) = set.find_syntax_by_name(syntax_name) else {
            return Ok(None);
        };
        let line_start = self.line_start;
        if self
            .syntax_plain_from
            .is_some_and(|plain_from| line_start >= plain_from)
        {
            return Ok(None);
        }
        let state = self
            .syntax_viewport
            .iter()
            .chain(self.syntax_frontier.iter())
            .chain(self.syntax_checkpoints.iter())
            .filter(|state| state.next <= line_start)
            .max_by_key(|state| state.next)
            .cloned();
        let (mut at, mut parse_state, mut highlight_state) = if let Some(state) = state {
            (state.next, state.parse_state, state.highlight_state)
        } else {
            let initial = HighlightLines::new(syntax, theme);
            let (highlight_state, parse_state) = initial.state();
            (0, parse_state, highlight_state)
        };
        let highlighter = Highlighter::new(theme);
        let mut replayed = 0;
        while at < line_start {
            if replayed >= SYNTAX_REPLAY_ROWS_PER_FRAME {
                return Ok(None);
            }
            let (line, next) = self.document.line_slice(at, LINE_BYTES)?;
            let Some(next) = next else {
                return Ok(None);
            };
            let input = format!("{line}\n");
            let Ok(ops) = parse_state.parse_line(&input, set) else {
                return Ok(None);
            };
            let _ = RangedHighlightIterator::new(&mut highlight_state, &ops, &input, &highlighter)
                .count();
            at = next;
            replayed += 1;
        }
        let (line, _) = self.document.line_slice(line_start, LINE_BYTES)?;
        let cursor_byte = self.cursor.saturating_sub(line_start);
        if cursor_byte >= line.len() {
            return Ok(Some("EOL (no character)".to_owned()));
        }
        let input = format!("{line}\n");
        let Ok(ops) = parse_state.parse_line(&input, set) else {
            return Ok(None);
        };
        let mut scopes = highlight_state.path.clone();
        for (_, op) in ops.iter().take_while(|(offset, _)| *offset <= cursor_byte) {
            if scopes.apply(op).is_err() {
                return Ok(None);
            }
        }
        let Some(scope) = scopes.as_slice().last().copied() else {
            return Ok(None);
        };
        let highlighter = Highlighter::new(theme);
        let tokens = RangedHighlightIterator::new(&mut highlight_state, &ops, &input, &highlighter)
            .collect::<Vec<_>>();
        let token_color = tokens
            .iter()
            .find_map(|(style, _, range)| range.contains(&cursor_byte).then_some(style.foreground));
        let style_tokens = tokens
            .iter()
            .map(|(style, token, _)| (*style, *token))
            .collect();
        let styles = syntax_styles(&input, style_tokens);
        let grapheme_index = line[..cursor_byte].graphemes(true).count();
        let color = styles
            .get(grapheme_index)
            .map(|style| style.foreground)
            .or(token_color);
        let Some(color) = color else {
            return Ok(None);
        };
        Ok(Some(format!(
            "{} #{:02X}{:02X}{:02X}",
            scope.build_string(),
            color.r,
            color.g,
            color.b
        )))
    }
    pub(super) fn invalidate_syntax_from(&mut self, start: usize) {
        self.syntax_edit_start = Some(
            self.syntax_edit_start
                .map_or(start, |previous| previous.min(start)),
        );
        self.prune_syntax_from(start);
    }
    pub(super) fn remap_syntax_cache_after_edits(
        &mut self,
        edits: &[(usize, usize, usize)],
    ) -> io::Result<()> {
        let mut edits = edits.to_vec();
        edits.sort_by_key(|(start, _, _)| *start);
        for line in &mut self.syntax_cache {
            let original = line.start;
            let mut shift = 0i128;
            let mut mapped = original as i128;
            for (start, end, replacement_len) in &edits {
                if *end <= original {
                    shift += *replacement_len as i128 - (*end - *start) as i128;
                } else if *start <= original && original < *end {
                    mapped = *start as i128 + shift;
                    break;
                }
            }
            if mapped == original as i128 {
                mapped += shift;
            }
            let Ok(mapped) = usize::try_from(mapped) else {
                line.stale = true;
                continue;
            };
            if mapped > self.document.len() {
                line.stale = true;
                continue;
            }
            line.start = self.document.line_start(mapped)?;
        }
        let mut deduplicated = VecDeque::new();
        for line in self.syntax_cache.drain(..) {
            if let Some(existing) = deduplicated
                .iter_mut()
                .find(|existing: &&mut SyntaxLine| existing.start == line.start)
            {
                if line.stale || !existing.stale {
                    *existing = line;
                }
            } else {
                deduplicated.push_back(line);
            }
        }
        self.syntax_cache = deduplicated;
        Ok(())
    }
    pub(super) fn prune_syntax_from(&mut self, start: usize) {
        self.sticky_markdown_state = None;
        self.sticky_toml_state = None;
        self.syntax_replay_pending = false;
        if self.syntax_plain_from.is_some_and(|offset| start <= offset) {
            self.syntax_plain_from = None;
        }
        for line in &mut self.syntax_cache {
            if line.start >= start {
                line.stale = true;
            }
        }
        self.syntax_checkpoints.retain(|state| state.next <= start);
        self.syntax_last_view_start = None;
        self.syntax_rewinding = false;
        if self
            .syntax_viewport
            .as_ref()
            .is_some_and(|state| state.next > start)
        {
            self.syntax_viewport = None;
        }
        if self
            .syntax_frontier
            .as_ref()
            .is_some_and(|state| state.next > start)
        {
            self.syntax_frontier = None;
        }
    }
    pub(super) fn syntax_state_bytes(&self) -> usize {
        self.syntax_viewport
            .iter()
            .chain(self.syntax_frontier.iter())
            .chain(self.syntax_checkpoints.iter())
            .map(|state| state.state_weight)
            .sum()
    }
}
