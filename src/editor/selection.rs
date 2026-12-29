//! Explicit range selection and viewport placement.
use super::*;
use crate::selection_range::SelectionRange;

impl Editor {
    pub(crate) fn select_range(&mut self, range: &SelectionRange) -> io::Result<()> {
        let (start, end) = range.resolve(&self.document)?;
        let first = self.range_position(start)?;
        let after = self.range_position(end)?;
        // Keep the real cursor within the editor's editable range. The anchor may
        // include a final newline, which normal cursor motion intentionally skips.
        let horizontal = self.horizontal_scroll_column(self.selection_columns)?;
        self.set_position(first)?;
        self.selection = (start != end).then_some(after);
        self.rectangular_selection = false;
        self.additional_cursors.clear();
        self.mouse_drag = None;
        self.previous_mouse_click = None;
        self.completion = None;
        self.invalidate_fim();
        self.selection_view = true;
        self.horizontal_scroll = Some(horizontal);
        self.mouse_scrolled = true;
        Ok(())
    }

    pub(super) fn mark_position(&self, mark: usize) -> io::Result<TextPosition> {
        let mut offset = mark.min(self.document.editable_end()?);
        // An edit may have joined two graphemes or formed a CRLF across the mark.
        if offset > 0 {
            let previous = self.document.boundary(offset, false)?;
            if self.document.boundary(previous, true)? > offset {
                offset = previous;
            }
        }
        self.position_at(offset)
    }

    fn range_position(&self, offset: usize) -> io::Result<TextPosition> {
        if offset <= self.document.editable_end()? {
            return self.position_at(offset);
        }
        let mut position = self.position_at(self.document.editable_end()?)?;
        if offset == self.document.len() && offset > 0 && self.document.byte(offset - 1)? == b'\n' {
            position.row += 1;
            position.col = 0;
        }
        position.offset = offset;
        Ok(position)
    }

    fn selected_last(&self) -> io::Result<TextPosition> {
        let last = self
            .selection_range()
            .map_or(self.cursor, |(_, end)| end.offset);
        let start = self
            .selection_range()
            .map_or(self.cursor, |(start, _)| start.offset);
        let mut offset = if last > start {
            self.document.boundary(last, false)?
        } else {
            start
        };
        // A selected newline belongs to its logical line, rather than the
        // extra insertion row that wrapping may create at an exact width.
        if self.document.is_line_break(offset)? && offset > self.document.line_start(offset)? {
            offset = self.document.boundary(offset, false)?;
        }
        self.range_position(offset)
    }

    pub(super) fn place_selection_rows(&mut self, height: usize) -> io::Result<()> {
        let first = self.position();
        let last = self.selected_last()?;
        let height = height.max(1);
        let top = if last.row - first.row >= height || first.row < self.top_row {
            first.row
        } else if last.row >= self.top_row.saturating_add(height) {
            last.row + 1 - height
        } else {
            self.top_row
        };
        if top != self.top_row {
            let mut at = self.document.line_start(first.offset)?;
            let mut row = first.row;
            while row > top {
                at = self.document.line_start(at - 1)?;
                row -= 1;
            }
            self.top_row = top;
            self.top_offset = at;
        }
        Ok(())
    }

    pub(super) fn place_selection_wrap(
        &mut self,
        area: ratatui::layout::Rect,
    ) -> io::Result<wrapping::Start> {
        let height = area.height.max(1) as usize;
        self.page_rows = height;
        self.wrap
            .set_columns((area.width as usize).saturating_sub(self.wrap_gutter()));
        let first = self
            .wrap
            .locate(&self.document, self.position(), self.line_start)?;
        let last_pos = self.selected_last()?;
        let last = self.wrap.locate(
            &self.document,
            last_pos,
            self.document.line_start(last_pos.offset)?,
        )?;
        let mut bottom = first;
        let mut fits = true;
        for _ in 1..height {
            if bottom.offset >= last.offset {
                break;
            }
            match self.wrap.line(&self.document, bottom)?.next {
                Some(next) => bottom = next,
                None => break,
            }
        }
        if bottom.offset < last.offset {
            fits = false;
        }
        let old = self.wrap.top.unwrap_or(wrapping::Start {
            offset: self.top_offset,
            row: self.top_row,
            col: 0,
            line_start: self.top_offset,
        });
        let mut old_bottom = old;
        for _ in 1..height {
            match self.wrap.line(&self.document, old_bottom)?.next {
                Some(next) => old_bottom = next,
                None => break,
            }
        }
        let top = if !fits || first.offset < old.offset {
            first
        } else if last.offset <= old_bottom.offset {
            old
        } else {
            let mut top = last;
            for _ in 1..height {
                match self.wrap.previous(&self.document, top)? {
                    Some(previous) => top = previous,
                    None => break,
                }
            }
            top
        };
        self.wrap.top = Some(top);
        self.top_row = top.row;
        self.top_offset = top.line_start;
        Ok(first)
    }

    pub(super) fn place_selection_columns(&mut self, columns: usize) -> io::Result<()> {
        self.selection_columns = columns;
        if !self.selection_view {
            return Ok(());
        }
        let (first, after) = self
            .selection_range()
            .unwrap_or((self.position(), self.position()));
        let last = self.selected_last()?;
        let mut at = self.document.line_start(first.offset)?;
        let mut min_col = first.col;
        let mut max_col = first.col;
        // A tall selection is anchored at its first visible fragment.
        for row in (first.row..).take(self.page_rows) {
            if row > last.row {
                break;
            }
            let line_end = self.document.line_end(at)?;
            let begin = if row == first.row { first.offset } else { at };
            let end = line_end.min(after.offset);
            let begin_col = self.document.count_columns(at..begin)?;
            min_col = min_col.min(begin_col);
            max_col = max_col.max(self.document.count_columns(at..end)?);
            let Some(next) = self.document.next_line(at)? else {
                break;
            };
            at = next;
        }
        let old = self.horizontal_scroll.unwrap_or(0);
        let fits = |left: usize, right: usize| -> io::Result<bool> {
            let mut at = self.document.line_start(first.offset)?;
            for _ in 0..self.page_rows {
                let (begin, _) = self.document.at_column(at, left)?;
                let (end, _) = self.document.at_column(at, right)?;
                let end = end.min(after.offset);
                let mut used = 0;
                let mut col = left;
                let mut pos = begin;
                while pos < end {
                    let next = self.document.boundary(pos, true)?;
                    let text = self.document.text(pos..next)?;
                    let cell_width = if text == "\t" {
                        self.indent_width - col % self.indent_width
                    } else {
                        UnicodeWidthStr::width(text.as_str()).max(1)
                    };
                    used += cell_width;
                    if used > columns {
                        return Ok(false);
                    }
                    pos = next;
                    col += cell_width;
                }
                let Some(next) = self.document.next_line(at)? else {
                    break;
                };
                if next > last.offset {
                    break;
                }
                at = next;
            }
            Ok(true)
        };
        let mut left = old.min(min_col);
        if !fits(min_col, max_col)? {
            left = first.col;
        } else {
            // Width is monotonic as the left edge advances. Avoid rescanning
            // the prefix once per column when selecting far into a long line.
            let mut high = min_col;
            while left < high {
                let middle = left + (high - left) / 2;
                if fits(middle, max_col)? {
                    high = middle;
                } else {
                    left = middle + 1;
                }
            }
        }
        self.horizontal_scroll = Some(left);
        Ok(())
    }
}
