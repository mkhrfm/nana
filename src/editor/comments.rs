//! Range comments use insertions/deletions, without copying the selected text.
use super::*;

struct CommentRange {
    owner: usize,
    start: usize,
    end: usize,
    selected: bool,
    reversed: bool,
    wrapped: bool,
}

impl Editor {
    pub(super) fn comment_error(&mut self, message: &str) {
        self.command_error = Some((message.into(), Instant::now() + COMMAND_ERROR_DURATION));
    }

    fn comment_matches(&self, start: usize, end: usize, token: &str) -> io::Result<bool> {
        if end.saturating_sub(start) < token.len() {
            return Ok(false);
        }
        for (index, byte) in token.bytes().enumerate() {
            if self.document.byte(start + index)? != byte {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn comment_contains(&self, start: usize, end: usize, token: &str) -> io::Result<bool> {
        for at in start..=end.saturating_sub(token.len()) {
            if self.comment_matches(at, end, token)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(super) fn toggle_block_comment(&mut self, open: &str, close: &str) -> io::Result<()> {
        let mut cursors = vec![(self.position(), self.selection)];
        cursors.extend(
            self.additional_cursors
                .iter()
                .map(|c| (c.position, c.anchor)),
        );
        let mut ranges = Vec::new();
        for (owner, (position, anchor)) in cursors.into_iter().enumerate() {
            let selected = anchor.is_some_and(|a| a.offset != position.offset);
            let (mut start, mut end) = if let Some(anchor) = anchor.filter(|_| selected) {
                (
                    anchor.offset.min(position.offset),
                    anchor.offset.max(position.offset),
                )
            } else {
                let start = self.document.line_start(position.offset)?;
                (start, self.document.line_end(start)?)
            };
            // Without a selection, keep the current line's indentation and trailing space.
            if !selected {
                while start < end && matches!(self.document.byte(start)?, b' ' | b'\t') {
                    start += 1;
                }
                while end > start && matches!(self.document.byte(end - 1)?, b' ' | b'\t') {
                    end -= 1;
                }
            }
            let wrapped = end - start >= open.len() + close.len()
                && self.comment_matches(start, end, open)?
                && self.comment_matches(end - close.len(), end, close)?;
            ranges.push(CommentRange {
                owner,
                start,
                end,
                selected,
                reversed: anchor.is_some_and(|a| a.offset > position.offset),
                wrapped,
            });
        }
        ranges.sort_by_key(|range| (range.start, range.end));
        if ranges
            .windows(2)
            .any(|pair| pair[0].end > pair[1].start || pair[0].start == pair[1].start)
        {
            self.comment_error("Overlapping comment ranges cannot be edited together");
            return Ok(());
        }
        let unwrap = ranges.iter().all(|range| range.wrapped);
        let mut edits = Vec::new();
        let mut selections = Vec::new();
        let mut delta = 0isize;
        for range in &ranges {
            let (inner_start, inner_end) = if range.wrapped {
                (range.start + open.len(), range.end - close.len())
            } else {
                (range.start, range.end)
            };
            // Conservative rejection also catches partial/nested comments.
            if self.comment_contains(inner_start, inner_end, open)?
                || self.comment_contains(inner_start, inner_end, close)?
                || (open == "<!--" && self.comment_contains(inner_start, inner_end, "--")?)
            {
                self.comment_error("Comment range contains an unsafe comment delimiter");
                return Ok(());
            }
            let new_start = range
                .start
                .checked_add_signed(delta)
                .ok_or_else(|| io::Error::other("Comment offset overflow"))?;
            let mut new_len = range.end - range.start;
            if unwrap {
                let mut left = inner_start;
                let mut right = inner_end;
                if left < right && self.document.byte(left)? == b' ' {
                    left += 1;
                }
                if right > left && self.document.byte(right - 1)? == b' ' {
                    right -= 1;
                }
                edits.push((range.start, left, String::new()));
                edits.push((right, range.end, String::new()));
                let removed = left - range.start + range.end - right;
                new_len -= removed;
                delta -= removed as isize;
            } else if !range.wrapped {
                edits.push((range.start, range.start, format!("{open} ")));
                edits.push((range.end, range.end, format!(" {close}")));
                let added = open.len() + close.len() + 2;
                new_len += added;
                delta += added as isize;
            }
            if range.selected {
                selections.push((range.owner, new_start, new_start + new_len, range.reversed));
            }
        }
        let syntax_edits = edits
            .iter()
            .map(|(s, e, text)| (*s, *e, text.len()))
            .collect::<Vec<_>>();
        edits.sort_by_key(|(start, _, _)| *start);
        let mut candidate = self.document.snapshot();
        for (start, end, text) in edits.iter().rev() {
            candidate.replace(*start..*end, text.as_bytes())?;
        }
        self.document = candidate;
        self.remap_syntax_cache_after_edits(&syntax_edits)?;
        for (start, end, text) in edits.iter().rev() {
            self.shift_multi_offsets(*start, *end, text.len());
        }
        // Preserve selected ranges, including wrappers, so a second toggle unwraps them.
        for (owner, start, end, reversed) in selections {
            let (position, anchor) = if reversed { (start, end) } else { (end, start) };
            let position = self.position_at(position)?;
            let anchor = self.position_at(anchor)?;
            if owner == 0 {
                self.set_position(position)?;
                self.selection = Some(anchor);
            } else {
                let cursor = &mut self.additional_cursors[owner - 1];
                cursor.position = position;
                cursor.anchor = Some(anchor);
            }
        }
        // Adjacent selections may share a cursor offset with different anchors.
        // Keep both; the general cursor normalizer deduplicates by offset alone.
        self.set_position(self.position_at(self.cursor)?)?;
        if let Some(anchor) = self.selection {
            self.selection = Some(self.position_at(anchor.offset)?);
        }
        let positions = self
            .additional_cursors
            .iter()
            .map(|cursor| {
                Ok((
                    self.position_at(cursor.position.offset)?,
                    cursor
                        .anchor
                        .map(|a| self.position_at(a.offset))
                        .transpose()?,
                ))
            })
            .collect::<io::Result<Vec<_>>>()?;
        for (cursor, (position, anchor)) in self.additional_cursors.iter_mut().zip(positions) {
            cursor.position = position;
            cursor.anchor = anchor;
            cursor.goal = None;
        }
        self.wrap.invalidate();
        self.invalidate_syntax_from(self.document.line_start(ranges[0].start)?);
        self.dirty = true;
        self.last_edit_group = Some(EditGroup::Other);
        Ok(())
    }
}
