//! Cursor and selection movement.
use super::*;

impl Editor {
    pub(super) fn position_at(&self, offset: usize) -> io::Result<TextPosition> {
        let offset = offset.min(self.document.editable_end()?);
        let line_start = self.document.line_start(offset)?;
        let mut row = 0;
        let mut at = 0;
        while at < line_start {
            let mut end = (at + 16 * 1024).min(line_start);
            while end > at && end < self.document.len() && self.document.byte(end)? & 0xc0 == 0x80 {
                end -= 1;
            }
            let text = self.document.text(at..end)?;
            row += text.bytes().filter(|byte| *byte == b'\n').count();
            at = end;
        }
        Ok(TextPosition {
            offset,
            row,
            col: self.document.count_columns(line_start..offset)?,
        })
    }
    pub(super) fn set_position(&mut self, position: TextPosition) -> io::Result<()> {
        self.cursor = position.offset;
        self.row = position.row;
        self.col = position.col;
        self.line_start = self.document.line_start(position.offset)?;
        self.wrap.goal = None;
        Ok(())
    }
    pub(super) fn move_visual(&mut self, down: bool) -> io::Result<()> {
        let start = self
            .wrap
            .locate(&self.document, self.position(), self.line_start)?;
        let line = self.wrap.line(&self.document, start)?;
        let goal = *self.wrap.goal.get_or_insert(line.x_at(self.cursor));
        let target = if down {
            line.next
        } else {
            self.wrap.previous(&self.document, start)?
        };
        if let Some(target) = target {
            let line = self.wrap.line(&self.document, target)?;
            let position = line.position_at(goal);
            self.cursor = position.offset;
            self.row = position.row;
            self.col = position.col;
            self.line_start = target.line_start;
        }
        Ok(())
    }
    pub(super) fn move_left(&mut self) -> io::Result<()> {
        if self.cursor == 0 {
            return Ok(());
        }
        self.cursor = self.document.boundary(self.cursor, false)?;
        if self.col > 0 {
            self.col -= 1;
        } else {
            self.row -= 1;
            self.line_start = self.document.line_start(self.cursor)?;
            self.col = self.document.count_columns(self.line_start..self.cursor)?;
        }
        Ok(())
    }
    pub(super) fn move_right(&mut self) -> io::Result<()> {
        if self.cursor >= self.document.editable_end()? {
            return Ok(());
        }
        let newline = self.document.is_line_break(self.cursor)?;
        self.cursor = self.document.boundary(self.cursor, true)?;
        if newline {
            self.row += 1;
            self.col = 0;
            self.line_start = self.cursor;
        } else {
            self.col += 1;
        }
        Ok(())
    }
    pub(super) fn move_all_cursors(&mut self, right: bool) -> io::Result<()> {
        if self.additional_cursors.is_empty() {
            return if right {
                self.move_right()
            } else {
                self.move_left()
            };
        }
        if right {
            self.move_right()?;
        } else {
            self.move_left()?;
        }
        let editable_end = self.document.editable_end()?;
        for cursor in &mut self.additional_cursors {
            let position = &mut cursor.position;
            if right {
                if position.offset >= editable_end {
                    continue;
                }
                let newline = self.document.is_line_break(position.offset)?;
                position.offset = self.document.boundary(position.offset, true)?;
                if newline {
                    position.row += 1;
                    position.col = 0;
                } else {
                    position.col += 1;
                }
            } else {
                if position.offset == 0 {
                    continue;
                }
                position.offset = self.document.boundary(position.offset, false)?;
                if position.col > 0 {
                    position.col -= 1;
                } else {
                    position.row = position.row.saturating_sub(1);
                    let line_start = self.document.line_start(position.offset)?;
                    position.col = self.document.count_columns(line_start..position.offset)?;
                }
            }
            cursor.goal = None;
        }
        self.normalize_additional_cursors();
        Ok(())
    }
    pub(super) fn normalize_additional_cursors(&mut self) {
        self.additional_cursors
            .retain(|cursor| cursor.position.offset != self.cursor);
        self.additional_cursors
            .sort_by_key(|cursor| cursor.position.offset);
        self.additional_cursors
            .dedup_by_key(|cursor| cursor.position.offset);
    }
    pub(super) fn has_additional_cursor(&self, offset: usize) -> bool {
        self.additional_cursors
            .binary_search_by_key(&offset, |cursor| cursor.position.offset)
            .is_ok()
    }
    pub(super) fn move_vertical(&mut self, down: bool) -> io::Result<()> {
        if !self.additional_cursors.is_empty() {
            let wrapped = self.wrap.enabled;
            for cursor in &mut self.additional_cursors {
                Self::move_position_vertical(
                    &self.document,
                    &mut self.wrap,
                    wrapped,
                    &mut cursor.position,
                    &mut cursor.goal,
                    down,
                    self.indent_width,
                )?;
            }
        }
        if self.wrap.enabled {
            self.move_visual(down)?;
            self.normalize_additional_cursors();
            return Ok(());
        }
        let start = if down {
            self.document.next_line(self.line_start)?
        } else if self.line_start == 0 {
            None
        } else {
            Some(self.document.line_start(self.line_start - 1)?)
        };
        if let Some(start) = start {
            let goal = match self.wrap.goal {
                Some(goal) => goal,
                None => Self::display_column(
                    &self.document,
                    self.line_start,
                    self.cursor,
                    self.indent_width,
                )?,
            };
            self.wrap.goal = Some(goal);
            self.line_start = start;
            if down {
                self.row += 1;
            } else {
                self.row -= 1;
            }
            (self.cursor, self.col) =
                Self::at_display_column(&self.document, start, goal, self.indent_width)?;
        }
        self.normalize_additional_cursors();
        Ok(())
    }
    pub(super) fn move_page(&mut self, down: bool) -> io::Result<()> {
        for _ in 0..self.page_rows {
            let offsets = std::iter::once(self.cursor)
                .chain(
                    self.additional_cursors
                        .iter()
                        .map(|cursor| cursor.position.offset),
                )
                .collect::<Vec<_>>();
            self.move_vertical(down)?;
            let moved = self.cursor != offsets[0]
                || self
                    .additional_cursors
                    .iter()
                    .map(|cursor| cursor.position.offset)
                    .ne(offsets.into_iter().skip(1));
            if !moved {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn move_position_vertical(
        document: &Document,
        wrap: &mut wrapping::Wrap,
        wrapped: bool,
        position: &mut TextPosition,
        goal: &mut Option<usize>,
        down: bool,
        tab_width: usize,
    ) -> io::Result<()> {
        if wrapped {
            let line_start = document.line_start(position.offset)?;
            let start = wrap.locate(document, *position, line_start)?;
            let line = wrap.line(document, start)?;
            let goal_x = *goal.get_or_insert_with(|| line.x_at(position.offset));
            let target = if down {
                line.next
            } else {
                wrap.previous(document, start)?
            };
            if let Some(target) = target {
                let line = wrap.line(document, target)?;
                *position = line.position_at(goal_x);
            }
        } else {
            let line_start = document.line_start(position.offset)?;
            let target = if down {
                document.next_line(line_start)?
            } else if line_start == 0 {
                None
            } else {
                Some(document.line_start(line_start - 1)?)
            };
            if let Some(target) = target {
                let row = if down {
                    position.row.saturating_add(1)
                } else {
                    position.row.saturating_sub(1)
                };
                let x = match *goal {
                    Some(x) => x,
                    None => Self::display_column(document, line_start, position.offset, tab_width)?,
                };
                *goal = Some(x);
                let (offset, col) = Self::at_display_column(document, target, x, tab_width)?;
                *position = TextPosition { offset, row, col };
            }
        }
        Ok(())
    }
    fn grapheme_width(
        document: &Document,
        start: usize,
        end: usize,
        x: usize,
        tab_width: usize,
    ) -> io::Result<usize> {
        let text = document.text(start..end)?;
        Ok(if text == "\t" {
            tab_width.max(1) - x % tab_width.max(1)
        } else {
            UnicodeWidthStr::width(text.as_str()).max(1)
        })
    }
    fn display_column(
        document: &Document,
        start: usize,
        offset: usize,
        tab_width: usize,
    ) -> io::Result<usize> {
        let mut at = start;
        let mut x = 0;
        while at < offset {
            let next = document.boundary(at, true)?;
            x += Self::grapheme_width(document, at, next, x, tab_width)?;
            at = next;
        }
        Ok(x)
    }
    fn at_display_column(
        document: &Document,
        start: usize,
        goal: usize,
        tab_width: usize,
    ) -> io::Result<(usize, usize)> {
        let mut at = start;
        let mut col = 0;
        let mut x = 0;
        while x < goal && at < document.editable_end()? && !document.is_line_break(at)? {
            let next = document.boundary(at, true)?;
            let width = Self::grapheme_width(document, at, next, x, tab_width)?;
            if x + width > goal {
                break;
            }
            x += width;
            at = next;
            col += 1;
        }
        Ok((at, col))
    }
    pub(super) fn apply_selection_action(&mut self, action: SelectionAction) -> io::Result<()> {
        match action {
            SelectionAction::Preserve => {}
            SelectionAction::Extend => {
                self.selection.get_or_insert(self.position());
                for cursor in &mut self.additional_cursors {
                    cursor.anchor.get_or_insert(cursor.position);
                }
            }
            SelectionAction::MoveFromEdge { backward } => {
                self.prepare_selection_motion(backward)?
            }
            SelectionAction::Clear => {
                self.selection = None;
                self.rectangular_selection = false;
                for cursor in &mut self.additional_cursors {
                    cursor.anchor = None;
                }
            }
        }
        Ok(())
    }

    // Resolve each selection before moving, independent of its drag/Shift direction.
    fn prepare_selection_motion(&mut self, backward: bool) -> io::Result<()> {
        if let Some((start, end)) = self.selection_range() {
            let mut position = if backward { start } else { end };
            if position.offset > self.document.editable_end()? {
                position = self.position_at(position.offset)?;
            }
            self.set_position(position)?;
        }
        self.selection = None;
        for cursor in &mut self.additional_cursors {
            if let Some(anchor) = cursor.anchor.take() {
                if (backward && anchor.offset < cursor.position.offset)
                    || (!backward && anchor.offset > cursor.position.offset)
                {
                    cursor.position = anchor;
                }
                cursor.goal = None;
            }
        }
        Ok(())
    }
    pub(super) fn selection_range(&self) -> Option<(TextPosition, TextPosition)> {
        let anchor = self.selection?;
        if anchor.offset == self.cursor {
            None
        } else if anchor.offset < self.cursor {
            Some((anchor, self.position()))
        } else {
            Some((self.position(), anchor))
        }
    }
    pub(super) fn additional_selection_contains(&self, offset: usize) -> bool {
        self.additional_cursors.iter().any(|cursor| {
            cursor.anchor.is_some_and(|anchor| {
                let start = anchor.offset.min(cursor.position.offset);
                let end = anchor.offset.max(cursor.position.offset);
                start <= offset && offset < end
            })
        })
    }
}
