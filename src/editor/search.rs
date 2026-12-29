//! Incremental search and search history.
use super::*;

const SEARCH_STEP_BYTES: usize = 16 * 1024;

struct SearchWindow {
    text: String,
    start: usize,
    core_end: usize,
    end: usize,
}

impl Editor {
    pub(super) fn cancel_incremental_search(&mut self) -> io::Result<()> {
        if let Some(search) = self.incremental_search.take() {
            self.set_position(search.origin)?;
            self.selection = search.previous_selection;
        }
        self.search_history_navigation = None;
        Ok(())
    }
    pub(super) fn finish_incremental_search(&mut self) -> io::Result<()> {
        if let Some(search) = self.incremental_search.take() {
            if !search.input.as_str().is_empty() {
                if self.search_history.len() == COMMAND_HISTORY_LIMIT {
                    self.search_history.remove(0);
                }
                self.search_history.push(search.input.as_str().to_owned());
            }
            self.search_history_navigation = None;
            self.selection = None;
            self.rectangular_selection = false;
        }
        Ok(())
    }
    pub(super) fn update_incremental_search(&mut self) -> io::Result<()> {
        let Some(search) = self.incremental_search.as_ref() else {
            return Ok(());
        };
        if search.input.as_str().is_empty() {
            let origin = search.origin;
            self.set_position(origin)?;
            self.selection = None;
            if let Some(search) = &mut self.incremental_search {
                search.matched = None;
            }
            return Ok(());
        }
        let query = search.input.as_str().to_owned();
        let origin = search.origin.offset;
        let mode = search.mode;
        let regex = match Self::compile_search_regex(&query, mode) {
            Ok(regex) => regex,
            Err(_) => {
                let origin = search.origin;
                self.set_position(origin)?;
                self.selection = None;
                if let Some(search) = &mut self.incremental_search {
                    search.matched = None;
                    search.invalid_pattern = true;
                }
                return Ok(());
            }
        };
        let found = match self.find_incremental_match(origin, self.document.len(), &regex)? {
            Some(found) => Some(found),
            None => self.find_incremental_match(0, origin, &regex)?,
        };
        if let Some(range) = found {
            self.show_incremental_match(range)?;
        } else {
            let origin = self
                .incremental_search
                .as_ref()
                .expect("search state exists")
                .origin;
            self.set_position(origin)?;
            self.selection = None;
            if let Some(search) = &mut self.incremental_search {
                search.matched = None;
                search.invalid_pattern = false;
            }
        }
        Ok(())
    }
    pub(super) fn cycle_incremental_search_mode(&mut self) -> io::Result<()> {
        let Some(search) = &mut self.incremental_search else {
            return Ok(());
        };
        search.mode = search.mode.next();
        self.last_search_mode = search.mode;
        search.invalid_pattern = false;
        self.update_incremental_search()
    }
    pub(super) fn move_incremental_search_cursor(&mut self, forward: bool, selecting: bool) {
        let Some(search) = &mut self.incremental_search else {
            return;
        };
        search.input.move_by_grapheme(forward, selecting);
    }
    pub(super) fn edit_incremental_search(&mut self, key: KeyCode) -> io::Result<()> {
        let Some(search) = &mut self.incremental_search else {
            return Ok(());
        };
        let changed = match key {
            KeyCode::Backspace => search.input.backspace(),
            KeyCode::Delete => search.input.delete(),
            KeyCode::Char(ch) => search.input.insert(&ch.to_string(), LINE_BYTES),
            _ => return Ok(()),
        };
        if !changed {
            return Ok(());
        }
        self.search_history_navigation = None;
        self.update_incremental_search()
    }
    pub(super) fn navigate_search_history(&mut self, previous: bool) -> io::Result<()> {
        if self.search_history.is_empty() {
            return Ok(());
        }
        let Some(search) = self.incremental_search.as_ref() else {
            return Ok(());
        };
        if self.search_history_navigation.is_none() {
            if !previous {
                return Ok(());
            }
            self.search_history_navigation = Some(SearchHistoryNavigation {
                draft: search.input.as_str().to_owned(),
                index: self.search_history.len(),
            });
        }
        let navigation = self
            .search_history_navigation
            .as_mut()
            .expect("search history navigation initialized");
        let query = if previous {
            navigation.index = navigation.index.saturating_sub(1);
            self.search_history[navigation.index].clone()
        } else if navigation.index + 1 < self.search_history.len() {
            navigation.index += 1;
            self.search_history[navigation.index].clone()
        } else {
            let draft = navigation.draft.clone();
            self.search_history_navigation = None;
            draft
        };
        if let Some(search) = &mut self.incremental_search {
            search.input.set_text(query);
        }
        self.update_incremental_search()
    }
    pub(super) fn show_incremental_match(&mut self, range: (usize, usize)) -> io::Result<()> {
        let start = self.position_at(range.0)?;
        let end = self.position_at(range.1)?;
        self.set_position(start)?;
        self.selection = Some(end);
        if let Some(search) = &mut self.incremental_search {
            search.matched = Some(range);
            search.invalid_pattern = false;
        }
        Ok(())
    }
    pub(super) fn navigate_incremental_search(&mut self, forward: bool) -> io::Result<()> {
        let Some(search) = &self.incremental_search else {
            return Ok(());
        };
        if search.input.as_str().is_empty() {
            return Ok(());
        }
        let query = search.input.as_str().to_owned();
        let Some(current_match) = search.matched else {
            return Ok(());
        };
        let next = if forward {
            let start = if current_match.0 == current_match.1 {
                self.document.boundary(current_match.0, true)?
            } else {
                current_match.1
            };
            let regex = Self::compile_search_regex(&query, search.mode);
            let Ok(regex) = regex else {
                return Ok(());
            };
            let after_current =
                if current_match.0 == current_match.1 && current_match.1 == self.document.len() {
                    None
                } else {
                    self.find_incremental_match(start, self.document.len(), &regex)?
                };
            match after_current {
                Some(found) => Some(found),
                None => self.find_incremental_match(0, start, &regex)?,
            }
        } else {
            let regex = Self::compile_search_regex(&query, search.mode);
            let Ok(regex) = regex else {
                return Ok(());
            };
            match self.find_incremental_match_backward(0, current_match.0, &regex, false)? {
                Some(found) => Some(found),
                None => match self.find_incremental_match_backward(
                    self.document.boundary(current_match.0, true)?,
                    self.document.len(),
                    &regex,
                    true,
                )? {
                    Some(found) => Some(found),
                    None => Some(current_match),
                },
            }
        };
        if let Some(range) = next {
            self.show_incremental_match(range)?;
        }
        Ok(())
    }
    pub(super) fn compile_search_regex(
        query: &str,
        mode: SearchMode,
    ) -> Result<regex::Regex, regex::Error> {
        let pattern = if mode.is_regex() {
            query.to_owned()
        } else {
            regex::escape(query)
        };
        regex::RegexBuilder::new(&pattern)
            .case_insensitive(mode.case_insensitive())
            .build()
    }
    fn search_window(&self, at: usize, end: usize) -> io::Result<SearchWindow> {
        let mut core_end = at.saturating_add(SEARCH_STEP_BYTES).min(end);
        while core_end > at
            && core_end < self.document.len()
            && self.document.byte(core_end)? & 0xc0 == 0x80
        {
            core_end -= 1;
        }
        let mut window_end = core_end.saturating_add(SEARCH_STEP_BYTES).min(end);
        while window_end < self.document.len() && self.document.byte(window_end)? & 0xc0 == 0x80 {
            window_end += 1;
        }
        // Keep one adjacent Unicode scalar on each side for anchors and word
        // boundaries. find_at excludes the prefix from possible match starts.
        let mut context_start = at.saturating_sub(1);
        while context_start > 0 && self.document.byte(context_start)? & 0xc0 == 0x80 {
            context_start -= 1;
        }
        let mut context_end = window_end;
        if context_end < self.document.len() {
            context_end += 1;
            while context_end < self.document.len()
                && self.document.byte(context_end)? & 0xc0 == 0x80
            {
                context_end += 1;
            }
        }
        Ok(SearchWindow {
            text: self.document.text(context_start..context_end)?,
            start: context_start,
            core_end,
            end: window_end,
        })
    }

    pub(super) fn find_incremental_match(
        &self,
        start: usize,
        end: usize,
        regex: &regex::Regex,
    ) -> io::Result<Option<(usize, usize)>> {
        if start > end || (start == end && end != self.document.len()) {
            return Ok(None);
        }
        let mut at = start;
        loop {
            let window = self.search_window(at, end)?;
            if let Some(found) = regex.find_at(&window.text, at - window.start) {
                let range = (window.start + found.start(), window.start + found.end());
                if (at == start || range.0 > at)
                    && range.1 <= window.end
                    && (range.0 < end || (range == (end, end) && end == self.document.len()))
                {
                    return Ok(Some(range));
                }
            }
            if window.core_end == end || window.core_end == at {
                break;
            }
            at = window.core_end;
        }
        Ok(None)
    }

    pub(super) fn find_incremental_match_backward(
        &self,
        start: usize,
        end: usize,
        regex: &regex::Regex,
        include_eof: bool,
    ) -> io::Result<Option<(usize, usize)>> {
        if start > end || (start == end && !(include_eof && end == self.document.len())) {
            return Ok(None);
        }
        let mut at = start;
        let mut last = None;
        loop {
            let window = self.search_window(at, end)?;
            let mut search_at = at - window.start;
            let mut previous_end = None;
            while let Some(found) = regex.find_at(&window.text, search_at) {
                let range = (window.start + found.start(), window.start + found.end());
                // Match find_iter's rule: do not yield an empty match immediately
                // after a nonempty match ending at the same byte.
                let adjacent_empty = found.is_empty() && previous_end == Some(found.end());
                if !adjacent_empty
                    && (at == start || range.0 > at)
                    && range.1 <= window.end
                    && (range.0 < end
                        || (include_eof && range == (end, end) && end == self.document.len()))
                {
                    last = Some(range);
                }
                previous_end = Some(found.end());
                search_at = if found.is_empty() {
                    let Some(next) = window.text[found.end()..].chars().next() else {
                        break;
                    };
                    found.end() + next.len_utf8()
                } else {
                    found.end()
                };
            }
            if window.core_end == end || window.core_end == at {
                break;
            }
            at = window.core_end;
        }
        Ok(last)
    }
}
