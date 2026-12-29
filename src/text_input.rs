use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Debug, Default)]
pub(crate) struct TextInput {
    text: String,
    cursor: usize,
    anchor: Option<usize>,
}

impl std::ops::Deref for TextInput {
    type Target = str;
    fn deref(&self) -> &Self::Target {
        &self.text
    }
}
impl std::fmt::Display for TextInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.text.fmt(f)
    }
}

impl TextInput {
    pub(crate) fn as_str(&self) -> &str {
        &self.text
    }
    pub(crate) fn cursor(&self) -> usize {
        self.cursor
    }
    pub(crate) fn replace_range(&mut self, start: usize, end: usize, replacement: &str) {
        self.text.replace_range(start..end, replacement);
        self.cursor = start + replacement.len();
        self.anchor = None;
    }
    pub(crate) fn selection(&self) -> Option<(usize, usize)> {
        self.anchor
            .and_then(|a| (a != self.cursor).then_some((a.min(self.cursor), a.max(self.cursor))))
    }
    pub(crate) fn clear_selection(&mut self) {
        self.anchor = None;
    }
    pub(crate) fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.anchor = None;
    }
    pub(crate) fn set_text(&mut self, text: String) {
        self.text = text;
        self.cursor = self.text.len();
        self.anchor = None;
    }
    pub(crate) fn set_cursor(&mut self, cursor: usize, selecting: bool) {
        let cursor = cursor.min(self.text.len());
        if selecting {
            self.anchor.get_or_insert(self.cursor);
        } else {
            self.anchor = None;
        }
        self.cursor = cursor;
    }
    pub(crate) fn move_by_grapheme(&mut self, forward: bool, selecting: bool) {
        let target = if !selecting {
            if let Some((a, b)) = self.selection() {
                if forward { b } else { a }
            } else {
                self.adjacent(forward)
            }
        } else {
            self.adjacent(forward)
        };
        self.set_cursor(target, selecting);
    }
    fn adjacent(&self, forward: bool) -> usize {
        if forward {
            self.text[self.cursor..]
                .graphemes(true)
                .next()
                .map_or(self.text.len(), |g| self.cursor + g.len())
        } else {
            self.text[..self.cursor]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i)
        }
    }
    pub(crate) fn home(&mut self, selecting: bool) {
        self.set_cursor(0, selecting);
    }
    pub(crate) fn end(&mut self, selecting: bool) {
        self.set_cursor(self.text.len(), selecting);
    }
    pub(crate) fn insert(&mut self, value: &str, limit: usize) -> bool {
        if value.is_empty() {
            return false;
        }
        let range = self.selection().unwrap_or((self.cursor, self.cursor));
        if self
            .text
            .len()
            .saturating_sub(range.1 - range.0)
            .saturating_add(value.len())
            > limit
        {
            return false;
        }
        self.text.replace_range(range.0..range.1, value);
        self.cursor = range.0 + value.len();
        self.anchor = None;
        true
    }
    pub(crate) fn backspace(&mut self) -> bool {
        let range = self
            .selection()
            .or_else(|| (self.cursor > 0).then(|| (self.adjacent(false), self.cursor)));
        self.delete_range(range)
    }
    pub(crate) fn delete(&mut self) -> bool {
        let range = self.selection().or_else(|| {
            (self.cursor < self.text.len()).then(|| (self.cursor, self.adjacent(true)))
        });
        self.delete_range(range)
    }
    fn delete_range(&mut self, range: Option<(usize, usize)>) -> bool {
        let Some((a, b)) = range else {
            self.anchor = None;
            return false;
        };
        self.text.drain(a..b);
        self.cursor = a;
        self.anchor = None;
        true
    }
    pub(crate) fn cursor_cell(&self) -> usize {
        UnicodeWidthStr::width(&self.text[..self.cursor])
    }
    pub(crate) fn byte_at_cell(&self, cell: usize) -> usize {
        let mut width = 0;
        for (index, grapheme) in self.text.grapheme_indices(true) {
            let grapheme_width = UnicodeWidthStr::width(grapheme);
            let next = width + grapheme_width;
            if cell < next {
                return if (cell - width) * 2 < grapheme_width {
                    index
                } else {
                    index + grapheme.len()
                };
            }
            width = next;
        }
        self.text.len()
    }
}

#[cfg(test)]
mod tests {
    use super::TextInput;

    #[test]
    fn grapheme_selection_replaces_and_deletes() {
        let mut input = TextInput::default();
        assert!(input.insert("a界e\u{301}", 32));
        input.home(false);
        input.move_by_grapheme(true, false);
        input.move_by_grapheme(true, true);
        assert_eq!(
            input.selection().map(|(a, b)| &input.text[a..b]),
            Some("界")
        );
        assert!(input.insert("x", 32));
        assert_eq!(input.text.as_str(), "axe\u{301}");
        input.end(false);
        input.move_by_grapheme(false, true);
        assert!(input.backspace());
        assert_eq!(input.text.as_str(), "ax");
    }

    #[test]
    fn wide_cell_hit_testing_returns_grapheme_boundaries() {
        let mut input = TextInput::default();
        input.insert("a界b", 32);
        assert_eq!(input.byte_at_cell(0), 0);
        assert_eq!(input.byte_at_cell(1), 1);
        assert_eq!(input.byte_at_cell(2), 4);
        assert_eq!(input.byte_at_cell(3), 4);
        assert_eq!(input.byte_at_cell(4), 5);
    }
}
