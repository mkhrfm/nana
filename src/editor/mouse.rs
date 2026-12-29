//! Mouse input and document coordinate mapping.
use super::*;
use std::ops::Range;

impl Editor {
    pub(super) fn handle_mouse(
        &mut self,
        mouse: MouseEvent,
        terminal: ratatui::layout::Size,
    ) -> io::Result<bool> {
        if let Some(view) = &mut self.error_view {
            match mouse.kind {
                MouseEventKind::ScrollUp => view.scroll(KeyCode::Up),
                MouseEventKind::ScrollDown => view.scroll(KeyCode::Down),
                _ => return Ok(false),
            }
            return Ok(true);
        }
        if self.completion_mode == completion_backend::Mode::OpenAiCompatible
            && self.fim_candidate.is_some()
            && matches!(
                mouse.kind,
                MouseEventKind::Down(MouseButton::Left) | MouseEventKind::Drag(MouseButton::Left)
            )
        {
            self.execute_editor_command(EditorCommand::AcceptFim { after: true })?;
        }
        if self.completion_mode == completion_backend::Mode::OpenAiCompatible
            && !matches!(
                mouse.kind,
                MouseEventKind::ScrollUp
                    | MouseEventKind::ScrollDown
                    | MouseEventKind::ScrollLeft
                    | MouseEventKind::ScrollRight
            )
        {
            self.invalidate_fim();
        }
        if let Some(field) = self.active_input_field() {
            let status_row = terminal.height.saturating_sub(1);
            let prefix_width = match field {
                InputField::Search => UnicodeWidthStr::width(
                    format!(
                        " {}: ",
                        self.incremental_search.as_ref().unwrap().mode.label()
                    )
                    .as_str(),
                ),
                InputField::SaveAs => UnicodeWidthStr::width(if self.save_as_directory.is_some() {
                    "Save as (same directory): "
                } else {
                    "Save as (current directory): "
                }),
                InputField::Command => 1,
            };
            let byte = |x: u16, text: &TextInput| {
                text.byte_at_cell(usize::from(x).saturating_sub(prefix_width))
            };
            match mouse.kind {
                MouseEventKind::Down(MouseButton::Left) if mouse.row == status_row => {
                    let double_click = self.is_double_click(mouse, MouseClickTarget::Input(field));
                    self.reset_input_navigation(field);
                    let text = self.input_field_mut(field);
                    let clicked_byte = byte(mouse.column, text);
                    if double_click {
                        if let Some((start, end)) = word_range(text.as_str(), clicked_byte) {
                            text.set_cursor(start, false);
                            text.set_cursor(end, true);
                        } else {
                            text.set_cursor(clicked_byte, false);
                        }
                        self.mouse_drag = None;
                    } else {
                        text.set_cursor(clicked_byte, false);
                        self.mouse_drag = Some(MouseDrag::Input(field));
                    }
                    return Ok(true);
                }
                MouseEventKind::Drag(MouseButton::Left)
                    if self.mouse_drag.is_some_and(
                        |drag| matches!(drag, MouseDrag::Input(active) if active == field),
                    ) =>
                {
                    self.reset_input_navigation(field);
                    let text = self.input_field_mut(field);
                    text.set_cursor(byte(mouse.column, text), true);
                    return Ok(true);
                }
                MouseEventKind::Up(MouseButton::Left)
                    if self.mouse_drag.is_some_and(
                        |drag| matches!(drag, MouseDrag::Input(active) if active == field),
                    ) =>
                {
                    self.mouse_drag = None;
                    return Ok(true);
                }
                _ => return Ok(false),
            }
        }
        if self.command_mode || self.completion.is_some() {
            return Ok(false);
        }
        if mouse.kind == MouseEventKind::Down(MouseButton::Left)
            && mouse.modifiers.contains(KeyModifiers::ALT)
        {
            self.previous_mouse_click = None;
            let Some(_) = self.mouse_position(mouse.column, mouse.row, terminal)? else {
                return Ok(false);
            };
            self.mouse_drag = Some(MouseDrag::Rectangle {
                column: mouse.column,
                row: mouse.row,
                moved: false,
            });
            self.completion = None;
            self.last_edit_group = None;
            self.command_error = None;
            return Ok(true);
        }
        if !self.additional_cursors.is_empty()
            && mouse.kind == MouseEventKind::Down(MouseButton::Left)
        {
            let in_document = self
                .mouse_gutter_position(mouse.column, mouse.row, terminal)?
                .is_some()
                || self
                    .mouse_position(mouse.column, mouse.row, terminal)?
                    .is_some();
            if in_document {
                self.additional_cursors.clear();
                self.command_error = None;
            }
        }
        let horizontal = match mouse.kind {
            MouseEventKind::ScrollLeft => Some(false),
            MouseEventKind::ScrollRight => Some(true),
            MouseEventKind::ScrollUp if mouse.modifiers.contains(KeyModifiers::SHIFT) => {
                Some(false)
            }
            MouseEventKind::ScrollDown if mouse.modifiers.contains(KeyModifiers::SHIFT) => {
                Some(true)
            }
            _ => None,
        };
        if let Some(right) = horizontal {
            if self.wrap.enabled {
                return Ok(false);
            }
            let height = (terminal.height.saturating_sub(1) as usize)
                .saturating_sub(self.sticky_visible_rows);
            if terminal.width == 0 || height == 0 {
                return Ok(false);
            }
            let visible = self.unwrapped_visible_rows(height)?;
            let Some((last_row, _)) = visible.last() else {
                return Ok(false);
            };
            let body_offset = if self.show_line_numbers {
                (last_row + 1).to_string().len() + 2
            } else {
                0
            };
            let columns = (terminal.width as usize).saturating_sub(body_offset).max(1);
            let current = self.horizontal_scroll_column(columns)?;
            let target = if right {
                current.saturating_add(3)
            } else {
                current.saturating_sub(3)
            };
            // Probe only as far as the requested column, over the visible rows.
            let mut maximum = 0;
            for (_, slice) in visible {
                maximum = maximum.max(self.document.at_column(slice.start, target)?.1);
            }
            self.horizontal_scroll = Some(target.min(maximum));
            self.mouse_scrolled = true;
            return Ok(true);
        }
        self.last_edit_group = None;
        match mouse.kind {
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let down = mouse.kind == MouseEventKind::ScrollDown;
                if self.wrap.enabled {
                    self.wrap
                        .set_columns((terminal.width as usize).saturating_sub(self.wrap_gutter()));
                    let mut top = match self.wrap.top {
                        Some(top) => top,
                        None => {
                            self.wrap
                                .locate(&self.document, self.position(), self.line_start)?
                        }
                    };
                    for _ in 0..3 {
                        let next = if down {
                            self.wrap.line(&self.document, top)?.next
                        } else {
                            self.wrap.previous(&self.document, top)?
                        };
                        let Some(next) = next else { break };
                        top = next;
                    }
                    self.wrap.top = Some(top);
                    self.top_row = top.row;
                    self.top_offset = top.line_start;
                } else {
                    for _ in 0..3 {
                        if down {
                            let Some(next) = self.document.next_line(self.top_offset)? else {
                                break;
                            };
                            if next > self.document.editable_end()? {
                                break;
                            }
                            self.top_offset = next;
                            self.top_row += 1;
                        } else {
                            if self.top_offset == 0 {
                                break;
                            }
                            self.top_offset = self.document.line_start(self.top_offset - 1)?;
                            self.top_row = self.top_row.saturating_sub(1);
                        }
                    }
                }
                self.mouse_scrolled = true;
                Ok(true)
            }
            MouseEventKind::Down(MouseButton::Left) => {
                self.mouse_drag = None;
                if mouse.modifiers.contains(KeyModifiers::SHIFT)
                    || mouse.modifiers.contains(KeyModifiers::ALT)
                {
                    self.previous_mouse_click = None;
                }
                if mouse.modifiers.contains(KeyModifiers::SHIFT) {
                    let Some(position) = self.mouse_position(mouse.column, mouse.row, terminal)?
                    else {
                        return Ok(false);
                    };
                    self.mouse_scrolled = false;
                    let anchor = match self.selection_range() {
                        Some((start, _)) => start,
                        None => self.position_at(self.cursor)?,
                    };
                    self.selection = (anchor.offset != position.offset).then_some(anchor);
                    self.set_mouse_cursor(position)?;
                    return Ok(true);
                }
                if let Some(position) =
                    self.mouse_gutter_position(mouse.column, mouse.row, terminal)?
                {
                    self.is_double_click(mouse, MouseClickTarget::Gutter);
                    self.mouse_scrolled = false;
                    self.mouse_drag = Some(MouseDrag::Lines(position));
                    self.select_logical_lines(position, position)?;
                    return Ok(true);
                }
                let Some(position) = self.mouse_position(mouse.column, mouse.row, terminal)? else {
                    return Ok(false);
                };
                self.mouse_scrolled = false;
                let double_click = self.is_double_click(mouse, MouseClickTarget::Document);
                if double_click {
                    if let Some((start, end)) = self.document_word_range(position.offset)? {
                        self.selection = Some(TextPosition {
                            offset: start,
                            ..position
                        });
                        let end_position = self.position_at(end)?;
                        self.set_mouse_cursor(end_position)?;
                        self.mouse_drag = None;
                    } else {
                        self.selection = None;
                        self.mouse_drag = Some(MouseDrag::Text(position));
                        self.set_mouse_cursor(position)?;
                    }
                } else {
                    self.selection = None;
                    self.mouse_drag = Some(MouseDrag::Text(position));
                    self.set_mouse_cursor(position)?;
                }
                Ok(true)
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                let Some(drag) = self.mouse_drag else {
                    return Ok(false);
                };
                match drag {
                    MouseDrag::Text(anchor) => {
                        let Some(position) =
                            self.mouse_position(mouse.column, mouse.row, terminal)?
                        else {
                            return Ok(false);
                        };
                        self.selection = Some(anchor);
                        self.set_mouse_cursor(position)?;
                        Ok(true)
                    }
                    MouseDrag::Rectangle { column, row, .. } => {
                        self.set_rectangular_selection(
                            column,
                            row,
                            mouse.column,
                            mouse.row,
                            terminal,
                        )?;
                        self.mouse_drag = Some(MouseDrag::Rectangle {
                            column,
                            row,
                            moved: true,
                        });
                        Ok(true)
                    }
                    MouseDrag::Lines(anchor) => {
                        let Some(position) = self
                            .mouse_row(mouse.row, terminal)?
                            .map(|row| row.line_start)
                        else {
                            return Ok(false);
                        };
                        self.select_logical_lines(anchor, position)?;
                        Ok(true)
                    }
                    MouseDrag::Input(_) => Ok(false),
                }
            }
            MouseEventKind::Up(MouseButton::Left) => {
                let Some(drag) = self.mouse_drag.take() else {
                    return Ok(false);
                };
                match drag {
                    MouseDrag::Text(anchor) => {
                        if let Some(position) =
                            self.mouse_position(mouse.column, mouse.row, terminal)?
                        {
                            self.set_mouse_cursor(position)?;
                        }
                        self.selection = (anchor.offset != self.cursor).then_some(anchor);
                    }
                    MouseDrag::Rectangle { column, row, moved } => {
                        if moved {
                            self.set_rectangular_selection(
                                column,
                                row,
                                mouse.column,
                                mouse.row,
                                terminal,
                            )?;
                        } else {
                            let Some(position) = self.mouse_position(column, row, terminal)? else {
                                return Ok(false);
                            };
                            self.selection = None;
                            self.rectangular_selection = false;
                            for cursor in &mut self.additional_cursors {
                                cursor.anchor = None;
                            }
                            if position.offset != self.cursor {
                                if let Some(index) = self
                                    .additional_cursors
                                    .iter()
                                    .position(|cursor| cursor.position.offset == position.offset)
                                {
                                    self.additional_cursors.remove(index);
                                } else {
                                    self.additional_cursors.push(AdditionalCursor::at(position));
                                    self.additional_cursors
                                        .sort_by_key(|cursor| cursor.position.offset);
                                }
                            }
                        }
                    }
                    MouseDrag::Lines(anchor) => {
                        if let Some(row) = self.mouse_row(mouse.row, terminal)? {
                            self.select_logical_lines(anchor, row.line_start)?;
                        }
                    }
                    MouseDrag::Input(_) => {}
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }
    pub(super) fn select_logical_lines(
        &mut self,
        anchor: TextPosition,
        target: TextPosition,
    ) -> io::Result<()> {
        let anchor_end = self.line_after_position(anchor)?;
        if target.offset >= anchor.offset {
            let target_end = self.line_after_position(target)?;
            self.selection = Some(anchor);
            self.set_mouse_cursor(target_end)?;
        } else {
            self.selection = Some(anchor_end);
            self.set_mouse_cursor(target)?;
        }
        Ok(())
    }

    fn is_double_click(&mut self, mouse: MouseEvent, target: MouseClickTarget) -> bool {
        if !mouse.modifiers.is_empty() {
            self.previous_mouse_click = None;
            return false;
        }
        let now = Instant::now();
        let double = self.previous_mouse_click.is_some_and(|previous| {
            previous.column == mouse.column
                && previous.row == mouse.row
                && previous.target == target
                && now.duration_since(previous.at) <= DOUBLE_CLICK_INTERVAL
        });
        self.previous_mouse_click = if double {
            None
        } else {
            Some(PreviousMouseClick {
                column: mouse.column,
                row: mouse.row,
                target,
                at: now,
            })
        };
        double
    }

    fn document_word_range(&self, offset: usize) -> io::Result<Option<(usize, usize)>> {
        let line_start = self.document.line_start(offset)?;
        let line = self.document.line_slice(line_start, LINE_BYTES)?.0;
        let local = offset.saturating_sub(line_start).min(line.len());
        Ok(word_range(&line, local).map(|(start, end)| (line_start + start, line_start + end)))
    }
    pub(super) fn line_after_position(&self, line: TextPosition) -> io::Result<TextPosition> {
        if let Some(next) = self.document.next_line(line.offset)? {
            Ok(TextPosition {
                offset: next,
                row: line.row + 1,
                col: 0,
            })
        } else {
            let end = self.document.editable_end()?;
            Ok(TextPosition {
                offset: end,
                row: line.row,
                col: self.document.count_columns(line.offset..end)?,
            })
        }
    }
    pub(super) fn set_mouse_cursor(&mut self, position: TextPosition) -> io::Result<()> {
        self.cursor = position.offset;
        self.row = position.row;
        self.col = position.col;
        self.line_start = self.document.line_start(position.offset)?;
        self.rectangular_selection = false;
        self.wrap.goal = None;
        self.completion = None;
        Ok(())
    }
    pub(super) fn set_rectangular_selection(
        &mut self,
        anchor_column: u16,
        anchor_row: u16,
        active_column: u16,
        active_row: u16,
        terminal: ratatui::layout::Size,
    ) -> io::Result<()> {
        let first_row = anchor_row.min(active_row);
        let last_row = anchor_row.max(active_row);
        let left_column = anchor_column.min(active_column);
        let right_column = anchor_column.max(active_column);
        let has_width = right_column > left_column;
        let mut row_ranges = Vec::new();
        for row in first_row..=last_row {
            let Some(mouse_row) = self.mouse_row(row, terminal)? else {
                continue;
            };
            let Some((start, _)) =
                self.mouse_position_on_row(left_column, &mouse_row, terminal.width, has_width)?
            else {
                continue;
            };
            let Some((mut end, on_text)) =
                self.mouse_position_on_row(right_column, &mouse_row, terminal.width, has_width)?
            else {
                continue;
            };
            // Both cells can land inside one wide grapheme or beyond the line's text.
            if has_width
                && end.offset == start.offset
                && on_text
                && !self.document.is_line_break(end.offset)?
            {
                end.offset = self.document.boundary(start.offset, true)?;
                end.col = end.col.saturating_add(1);
            }
            row_ranges.push((start, end));
        }
        if row_ranges.is_empty() {
            self.selection = None;
            self.rectangular_selection = false;
            self.additional_cursors.clear();
            return Ok(());
        }

        let primary_index = if active_row >= anchor_row {
            row_ranges.len() - 1
        } else {
            0
        };
        let primary_offset = row_ranges[primary_index].1.offset;
        // A wrapped row and its continuation can share an endpoint. Keep the
        // selected text when that endpoint also has an empty range.
        row_ranges.sort_by_key(|(start, end)| (end.offset, start.offset));
        row_ranges.dedup_by_key(|(_, end)| end.offset);
        let primary_index = row_ranges.partition_point(|(_, end)| end.offset < primary_offset);
        let (primary_start, primary_end) = row_ranges.remove(primary_index);
        self.set_mouse_cursor(primary_end)?;
        self.selection = Some(primary_start);
        self.rectangular_selection = has_width;
        self.additional_cursors = row_ranges
            .into_iter()
            .map(|(start, end)| AdditionalCursor {
                position: end,
                anchor: Some(start),
                goal: None,
            })
            .collect();
        Ok(())
    }
    pub(super) fn horizontal_scroll_column(&self, columns: usize) -> io::Result<usize> {
        if let Some(column) = self.horizontal_scroll {
            return Ok(column);
        }
        let available = columns.saturating_sub(1);
        let mut start = self.cursor;
        let mut used = 0;
        let mut skipped = 0;
        while start > self.line_start {
            let previous = self.document.boundary(start, false)?;
            let grapheme = self.document.text(previous..start)?;
            let logical_column = self.col.saturating_sub(skipped + 1);
            let width = if grapheme == "\t" {
                self.indent_width - logical_column % self.indent_width
            } else {
                UnicodeWidthStr::width(grapheme.as_str())
            };
            if used + width > available {
                break;
            }
            used += width;
            skipped += 1;
            start = previous;
        }
        Ok(self.col.saturating_sub(skipped))
    }
    pub(super) fn mouse_position(
        &mut self,
        column: u16,
        row: u16,
        terminal: ratatui::layout::Size,
    ) -> io::Result<Option<TextPosition>> {
        let Some(mouse_row) = self.mouse_row(row, terminal)? else {
            return Ok(None);
        };
        Ok(self
            .mouse_position_on_row(column, &mouse_row, terminal.width, false)?
            .map(|(position, _)| position))
    }

    fn mouse_position_on_row(
        &mut self,
        column: u16,
        mouse_row: &MouseRow,
        terminal_width: u16,
        clamp_to_visible_text: bool,
    ) -> io::Result<Option<(TextPosition, bool)>> {
        let x = column as usize;
        if x < mouse_row.line_number_gutter {
            return Ok(None);
        }
        let target_x = x.saturating_sub(mouse_row.body_offset);
        let slice_end = match mouse_row.layout {
            MouseRowLayout::Wrapped(start) => {
                let line = self.wrap.line(&self.document, start)?;
                let on_text = target_x < line.width;
                let position = if clamp_to_visible_text && !on_text {
                    TextPosition {
                        offset: line.end,
                        row: start.row,
                        col: start.col + line.cells.len(),
                    }
                } else {
                    line.position_at(target_x)
                };
                return Ok(Some((position, on_text)));
            }
            MouseRowLayout::Unwrapped { slice_end } => slice_end,
        };

        let line_start = mouse_row.line_start;
        let columns = (terminal_width as usize)
            .saturating_sub(mouse_row.body_offset)
            .max(1);
        let horizontal = self.horizontal_scroll_column(columns)?;
        let (display_start, skipped) = self.document.at_column(line_start.offset, horizontal)?;
        // The renderer uses the suffix of its admitted slice while the display
        // starts inside it, and reads a fresh slice once the start reaches its end.
        let budget = if clamp_to_visible_text && display_start < slice_end {
            slice_end - display_start
        } else {
            LINE_BYTES
        };
        let text = self.document.line_slice(display_start, budget)?.0;
        let mut cell_x = 0usize;
        let mut visual_column = skipped;
        let mut last_visible = None;
        for (index, (byte, grapheme)) in text.grapheme_indices(true).enumerate() {
            let cell_width = if grapheme == "\t" {
                self.indent_width - visual_column % self.indent_width
            } else {
                UnicodeWidthStr::width(grapheme).max(1)
            };
            // The unwrapped renderer omits graphemes that cannot fit in the row.
            if clamp_to_visible_text && cell_x + cell_width > columns {
                break;
            }
            let position = TextPosition {
                offset: display_start + byte,
                row: line_start.row,
                col: skipped + index,
            };
            if target_x < cell_x + cell_width {
                return Ok(Some((position, true)));
            }
            last_visible = Some(position);
            cell_x += cell_width;
            visual_column += cell_width;
            if cell_x >= columns {
                break;
            }
        }
        let (end, col) = if clamp_to_visible_text {
            if let Some(last) = last_visible {
                (self.document.boundary(last.offset, true)?, last.col + 1)
            } else {
                (display_start, skipped)
            }
        } else {
            let end = self.document.line_end(line_start.offset)?;
            (end, self.document.count_columns(line_start.offset..end)?)
        };
        Ok(Some((
            TextPosition {
                offset: end,
                row: line_start.row,
                col,
            },
            false,
        )))
    }
    pub(super) fn mouse_gutter_position(
        &mut self,
        column: u16,
        row: u16,
        terminal: ratatui::layout::Size,
    ) -> io::Result<Option<TextPosition>> {
        if !self.show_line_numbers {
            return Ok(None);
        }
        let Some(mouse_row) = self.mouse_row(row, terminal)? else {
            return Ok(None);
        };
        Ok(((column as usize) < mouse_row.line_number_gutter).then_some(mouse_row.line_start))
    }
    /// Match the unwrapped renderer's row admission and byte budgets. In particular,
    /// a missing next offset may be a truncated long line, not just EOF.
    fn unwrapped_visible_rows(&self, height: usize) -> io::Result<Vec<(usize, Range<usize>)>> {
        let mut rows = Vec::new();
        let mut start = self.top_offset;
        let mut remaining = VIEW_BYTES;
        for row in self.top_row..self.top_row.saturating_add(height) {
            let (text, next) = self.document.line_slice(start, LINE_BYTES)?;
            let cost = text.len().max(1);
            if cost > remaining {
                break;
            }
            remaining -= cost;
            rows.push((row, start..start + text.len()));
            if remaining == 0 {
                break;
            }
            match next {
                Some(next) if next <= self.document.editable_end()? => start = next,
                _ => break,
            }
        }
        Ok(rows)
    }

    pub(super) fn mouse_row(
        &mut self,
        row: u16,
        terminal: ratatui::layout::Size,
    ) -> io::Result<Option<MouseRow>> {
        let height =
            (terminal.height.saturating_sub(1) as usize).saturating_sub(self.sticky_visible_rows);
        let width = terminal.width as usize;
        let y = (row as usize).saturating_sub(self.sticky_visible_rows);
        if (row as usize) < self.sticky_visible_rows || y >= height || height == 0 || width == 0 {
            return Ok(None);
        }
        if self.wrap.enabled {
            let gutter = self.wrap_gutter();
            self.wrap.set_columns(width.saturating_sub(gutter));
            let mut start = match self.wrap.top {
                Some(top) => top,
                None => self
                    .wrap
                    .locate(&self.document, self.position(), self.line_start)?,
            };
            for _ in 0..y {
                let Some(next) = self.wrap.line(&self.document, start)?.next else {
                    return Ok(None);
                };
                start = next;
            }
            return Ok(Some(MouseRow {
                line_start: TextPosition {
                    offset: start.line_start,
                    row: start.row,
                    col: 0,
                },
                layout: MouseRowLayout::Wrapped(start),
                line_number_gutter: if self.show_line_numbers {
                    gutter - 1
                } else {
                    0
                },
                body_offset: gutter,
            }));
        }

        let visible = self.unwrapped_visible_rows(height)?;
        let Some((target_row, slice)) = visible.get(y) else {
            return Ok(None);
        };
        let gutter_digits = visible
            .last()
            .map_or(1, |(row, _)| (row + 1).to_string().len());
        let line_number_gutter = if self.show_line_numbers {
            gutter_digits + 1
        } else {
            0
        };
        let body_left_padding = usize::from(self.show_line_numbers);
        let body_offset = line_number_gutter + body_left_padding;
        Ok(Some(MouseRow {
            line_start: TextPosition {
                offset: slice.start,
                row: *target_row,
                col: 0,
            },
            layout: MouseRowLayout::Unwrapped {
                slice_end: slice.end,
            },
            line_number_gutter,
            body_offset,
        }))
    }
}

pub(super) fn word_range(text: &str, offset: usize) -> Option<(usize, usize)> {
    let offset = offset.min(text.len());
    let probe = if offset == text.len() && offset > 0 {
        text[..offset]
            .grapheme_indices(true)
            .next_back()
            .map(|(start, _)| start)?
    } else {
        offset
    };
    if let Some(range) = japanese_run_range(text, probe) {
        return Some(range);
    }

    let (base_start, base_end) = text
        .split_word_bound_indices()
        .find_map(|(start, segment)| {
            let end = start + segment.len();
            (start <= probe && probe < end && segment.unicode_words().next().is_some())
                .then_some((start, end))
        })?;
    let mut start = base_start;
    let mut end = base_end;
    for (relative, grapheme) in text[base_start..base_end].grapheme_indices(true) {
        let grapheme_start = base_start + relative;
        let grapheme_end = grapheme_start + grapheme.len();
        if grapheme.chars().any(is_extra_word_separator) {
            if grapheme_start <= probe && probe < grapheme_end {
                return None;
            }
            if grapheme_end <= probe {
                start = grapheme_end;
            } else if grapheme_start > probe {
                end = grapheme_start;
                break;
            }
        }
    }
    (start <= probe && probe < end && text[start..end].unicode_words().next().is_some())
        .then_some((start, end))
}

fn japanese_run_range(text: &str, probe: usize) -> Option<(usize, usize)> {
    let graphemes = text.grapheme_indices(true).collect::<Vec<_>>();
    let clicked = graphemes.iter().position(|(start, grapheme)| {
        let end = *start + grapheme.len();
        *start <= probe && probe < end
    })?;
    let (_, clicked_grapheme) = graphemes[clicked];
    if clicked_grapheme.chars().any(is_extra_word_separator)
        || !grapheme_is_japanese(clicked_grapheme)
    {
        return None;
    }

    let mut first = clicked;
    while first > 0 {
        let previous = graphemes[first - 1].1;
        if previous.chars().any(is_extra_word_separator) || !grapheme_is_japanese(previous) {
            break;
        }
        first -= 1;
    }
    let mut last = clicked + 1;
    while last < graphemes.len() {
        let next = graphemes[last].1;
        if next.chars().any(is_extra_word_separator) || !grapheme_is_japanese(next) {
            break;
        }
        last += 1;
    }
    Some((
        graphemes[first].0,
        graphemes[last - 1].0 + graphemes[last - 1].1.len(),
    ))
}

fn grapheme_is_japanese(grapheme: &str) -> bool {
    grapheme.chars().any(|character| {
        let is_japanese_script =
            |script| matches!(script, Script::Han | Script::Hiragana | Script::Katakana);
        if is_japanese_script(character.script()) {
            return true;
        }
        matches!(
            get_general_category(character),
            GeneralCategory::ModifierLetter
                | GeneralCategory::NonspacingMark
                | GeneralCategory::SpacingMark
                | GeneralCategory::EnclosingMark
        ) && [Script::Han, Script::Hiragana, Script::Katakana]
            .into_iter()
            .any(|script| character.script_extension().contains_script(script))
    })
}

fn is_extra_word_separator(character: char) -> bool {
    use GeneralCategory::*;

    matches!(
        get_general_category(character),
        DashPunctuation
            | OpenPunctuation
            | ClosePunctuation
            | InitialPunctuation
            | FinalPunctuation
            | OtherPunctuation
            | MathSymbol
            | CurrencySymbol
            | ModifierSymbol
            | OtherSymbol
    )
}
