//! Document edits and clipboard integration.
use super::*;
use crate::platform::PositionedIo;

fn single_character(text: &str) -> Option<char> {
    let mut chars = text.chars();
    let character = chars.next()?;
    chars.next().is_none().then_some(character)
}

fn escape_surround_content(text: &str, escape: &str, delimiters: [&str; 2]) -> String {
    let mut tokens = vec![escape, delimiters[0], delimiters[1]];
    tokens.sort_by_key(|token| std::cmp::Reverse(token.len()));
    tokens.dedup();
    let mut output = String::with_capacity(text.len());
    let mut offset = 0;
    while offset < text.len() {
        let remaining = &text[offset..];
        if let Some(token) = tokens.iter().find(|token| remaining.starts_with(**token)) {
            output.push_str(escape);
            output.push_str(token);
            offset += token.len();
        } else {
            let character = remaining.chars().next().expect("offset is within text");
            output.push(character);
            offset += character.len_utf8();
        }
    }
    output
}

pub(super) fn infer_indent(document: &Document) -> io::Result<Option<(&'static str, usize)>> {
    let limit = document.len().min(document::PAGE_BYTES);
    let mut at = 0;
    let mut spaces = 0usize;
    let mut tabs = 0usize;
    let mut levels = Vec::new();
    while at < limit {
        let mut end = at;
        let mut width = 0usize;
        let mut first = None;
        while end < limit && matches!(document.byte(end)?, b' ' | b'\t') {
            let byte = document.byte(end)?;
            first.get_or_insert(byte);
            width += 1;
            end += 1;
        }
        if end < limit && document.byte(end)? != b'\n' && width > 0 {
            let first = first.unwrap();
            if first == b' ' {
                spaces += 1;
            } else {
                tabs += 1;
            }
            levels.push((first, width));
        }
        while end < limit && document.byte(end)? != b'\n' {
            end += 1;
        }
        at = end.saturating_add(1);
    }
    if spaces == 0 && tabs == 0 {
        return Ok(None);
    }
    let character = if tabs > spaces { "tab" } else { "space" };
    let mut deltas = Vec::new();
    let mut prior = 0usize;
    for (kind, width) in levels {
        if (character == "tab" && kind == b'\t') || (character == "space" && kind == b' ') {
            if width > prior {
                deltas.push(width - prior);
            }
            prior = width;
        }
    }
    let width = if character == "tab" {
        4
    } else {
        deltas.iter().copied().reduce(gcd).unwrap_or(4).clamp(1, 8)
    };
    Ok(Some((character, width)))
}

pub(super) fn default_indent(
    document: &Document,
    language_mode: LanguageMode,
) -> io::Result<(&'static str, usize)> {
    let defaults = match language_mode {
        LanguageMode::Makefile => ("tab", 4),
        LanguageMode::JavaScript
        | LanguageMode::TypeScript
        | LanguageMode::TypeScriptReact
        | LanguageMode::Json
        | LanguageMode::Yaml
        | LanguageMode::Html
        | LanguageMode::Css
        | LanguageMode::Scss => ("space", 2),
        _ => ("space", 4),
    };
    Ok(infer_indent(document)?.unwrap_or(defaults))
}

pub(super) fn gcd(mut left: usize, mut right: usize) -> usize {
    while right != 0 {
        (left, right) = (right, left % right);
    }
    left
}

impl Editor {
    pub(super) fn multi_cursor_line_starts(&self) -> io::Result<Vec<usize>> {
        let mut cursors = vec![(self.position(), self.selection)];
        cursors.extend(
            self.additional_cursors
                .iter()
                .map(|cursor| (cursor.position, cursor.anchor)),
        );
        let mut starts = Vec::new();
        for (position, anchor) in cursors {
            let (first, last) = if let Some(anchor) = anchor.filter(|a| a.offset != position.offset)
            {
                if anchor.offset < position.offset {
                    (anchor, position)
                } else {
                    (position, anchor)
                }
            } else {
                (position, position)
            };
            let last_row = if last.row > first.row && last.col == 0 {
                last.row - 1
            } else {
                last.row
            };
            let mut start = self.document.line_start(first.offset)?;
            for row in first.row..=last_row {
                starts.push(start);
                if row < last_row {
                    let Some(next) = self.document.next_line(start)? else {
                        break;
                    };
                    start = next;
                }
            }
        }
        starts.sort_unstable();
        starts.dedup();
        Ok(starts)
    }
    pub(super) fn shift_multi_offsets(&mut self, start: usize, end: usize, replacement_len: usize) {
        let removed = end.saturating_sub(start);
        let map = |offset: &mut usize| {
            if start == end {
                if *offset >= start {
                    *offset += replacement_len;
                }
            } else if *offset >= end {
                *offset = offset
                    .saturating_sub(removed)
                    .saturating_add(replacement_len);
            } else if *offset > start {
                *offset = start + replacement_len;
            }
        };
        map(&mut self.cursor);
        if let Some(anchor) = &mut self.selection {
            map(&mut anchor.offset);
        }
        for cursor in &mut self.additional_cursors {
            map(&mut cursor.position.offset);
            if let Some(anchor) = &mut cursor.anchor {
                map(&mut anchor.offset);
            }
        }
        map(&mut self.top_offset);
    }
    pub(super) fn refresh_multi_positions(&mut self) -> io::Result<()> {
        self.line_start = self.document.line_start(self.cursor)?;
        self.col = self.document.count_columns(self.line_start..self.cursor)?;
        for cursor in &mut self.additional_cursors {
            let line_start = self.document.line_start(cursor.position.offset)?;
            cursor.position.col = self
                .document
                .count_columns(line_start..cursor.position.offset)?;
            if let Some(anchor) = &mut cursor.anchor {
                let anchor_line_start = self.document.line_start(anchor.offset)?;
                anchor.col = self
                    .document
                    .count_columns(anchor_line_start..anchor.offset)?;
            }
            cursor.goal = None;
        }
        self.normalize_additional_cursors();
        Ok(())
    }
    pub(super) fn indent_multi_lines(&mut self, unindent: bool) -> io::Result<()> {
        let starts = self.multi_cursor_line_starts()?;
        if starts.is_empty() {
            return Ok(());
        }
        let prefix = if self.indent_char == "tab" {
            "\t".to_owned()
        } else {
            " ".repeat(self.indent_width)
        };
        let mut edits = Vec::new();
        for start in starts.into_iter().rev() {
            if unindent {
                let remove = if self.indent_char == "tab" {
                    usize::from(start < self.document.len() && self.document.byte(start)? == b'\t')
                } else {
                    let mut count = 0;
                    while count < self.indent_width
                        && start + count < self.document.len()
                        && self.document.byte(start + count)? == b' '
                    {
                        count += 1;
                    }
                    count
                };
                if remove == 0 {
                    continue;
                }
                edits.push((start, start + remove, Vec::new()));
            } else {
                edits.push((start, start, prefix.as_bytes().to_vec()));
            }
        }
        if !edits.is_empty() {
            let syntax_edits = edits
                .iter()
                .map(|(start, end, replacement)| (*start, *end, replacement.len()))
                .collect::<Vec<_>>();
            let mut candidate = self.document.snapshot();
            for (start, end, replacement) in &edits {
                candidate.replace(*start..*end, replacement)?;
            }
            self.document = candidate;
            self.remap_syntax_cache_after_edits(&syntax_edits)?;
            let mut earliest = usize::MAX;
            for (start, end, replacement) in edits {
                self.shift_multi_offsets(start, end, replacement.len());
                earliest = earliest.min(start);
            }
            self.refresh_multi_positions()?;
            self.wrap.invalidate();
            self.invalidate_syntax_from(self.document.line_start(earliest)?);
            self.dirty = true;
            self.last_edit_group = Some(EditGroup::Other);
        }
        Ok(())
    }
    pub(super) fn indent_lines(&mut self) -> io::Result<()> {
        if !self.additional_cursors.is_empty() {
            return self.indent_multi_lines(false);
        }
        let (first, last) = self
            .selection_range()
            .unwrap_or((self.position(), self.position()));
        let last_row = if last.row > first.row && last.col == 0 {
            last.row - 1
        } else {
            last.row
        };
        let mut starts = Vec::new();
        let mut start = self.document.line_start(first.offset)?;
        for row in first.row..=last_row {
            starts.push(start);
            if row < last_row {
                start = self
                    .document
                    .next_line(start)?
                    .ok_or_else(|| io::Error::other("Missing selected line"))?;
            }
        }
        let prefix = if self.indent_char == "tab" {
            "\t".to_owned()
        } else {
            " ".repeat(self.indent_width)
        };
        let amount = prefix.len();
        let syntax_invalidation = starts.first().copied();
        for start in starts.into_iter().rev() {
            self.document.replace(start..start, prefix.as_bytes())?;
            if start <= self.cursor {
                self.cursor += amount;
            }
            if start < self.top_offset {
                self.top_offset += amount;
            }
            if let Some(anchor) = &mut self.selection
                && start <= anchor.offset
            {
                anchor.offset += amount;
            }
        }
        self.line_start = self.document.line_start(self.cursor)?;
        self.col = self.document.count_columns(self.line_start..self.cursor)?;
        self.wrap.invalidate();
        if let Some(start) = syntax_invalidation {
            self.invalidate_syntax_from(start);
        }
        self.dirty = true;
        self.last_edit_group = Some(EditGroup::Other);
        Ok(())
    }
    pub(super) fn unindent_lines(&mut self) -> io::Result<()> {
        if !self.additional_cursors.is_empty() {
            return self.indent_multi_lines(true);
        }
        let (first, last) = self
            .selection_range()
            .unwrap_or((self.position(), self.position()));
        let last_row = if last.row > first.row && last.col == 0 {
            last.row - 1
        } else {
            last.row
        };
        let mut starts = Vec::new();
        let mut start = self.document.line_start(first.offset)?;
        for row in first.row..=last_row {
            starts.push(start);
            if row < last_row {
                start = self
                    .document
                    .next_line(start)?
                    .ok_or_else(|| io::Error::other("Missing selected line"))?;
            }
        }
        let mut changed = false;
        let mut syntax_invalidation = None;
        for start in starts.into_iter().rev() {
            let remove = if self.indent_char == "tab" {
                usize::from(start < self.document.len() && self.document.byte(start)? == b'\t')
            } else {
                let mut count = 0;
                while count < self.indent_width
                    && start + count < self.document.len()
                    && self.document.byte(start + count)? == b' '
                {
                    count += 1;
                }
                count
            };
            if remove == 0 {
                continue;
            }
            changed = true;
            syntax_invalidation = Some(start);
            self.document.replace(start..start + remove, b"")?;
            if start < self.cursor {
                self.cursor -= remove.min(self.cursor - start);
            }
            if start < self.top_offset {
                self.top_offset -= remove.min(self.top_offset - start);
            }
            if let Some(anchor) = &mut self.selection
                && start < anchor.offset
            {
                anchor.offset -= remove.min(anchor.offset - start);
            }
        }
        if changed {
            self.line_start = self.document.line_start(self.cursor)?;
            self.col = self.document.count_columns(self.line_start..self.cursor)?;
            self.wrap.invalidate();
            if let Some(start) = syntax_invalidation {
                self.invalidate_syntax_from(start);
            }
            self.dirty = true;
            self.last_edit_group = Some(EditGroup::Other);
        }
        Ok(())
    }
    pub(super) fn replace_range(
        &mut self,
        start: TextPosition,
        end: usize,
        text: &str,
    ) -> io::Result<()> {
        self.document.replace(start.offset..end, text.as_bytes())?;
        self.after_replace(start, end, start.offset + text.len())
    }
    pub(super) fn after_replace(
        &mut self,
        start: TextPosition,
        old_end: usize,
        end: usize,
    ) -> io::Result<()> {
        let syntax_start = self.document.line_start(start.offset)?;
        self.after_replace_with_syntax_start(
            start,
            end,
            syntax_start,
            &[(start.offset, old_end, end.saturating_sub(start.offset))],
        )
    }
    pub(super) fn after_replace_with_syntax_start(
        &mut self,
        start: TextPosition,
        end: usize,
        syntax_start: usize,
        syntax_edits: &[(usize, usize, usize)],
    ) -> io::Result<()> {
        self.remap_syntax_cache_after_edits(syntax_edits)?;
        let top = self.wrap.top;
        self.wrap.invalidate();
        if let Some(top) = top {
            // Edits below the viewport anchor leave its coordinates valid.
            // At/before it, reconstruct a canonical start in the new document;
            // a deletion or a combining character can remove the old boundary.
            self.wrap.top = Some(if start.offset > top.offset {
                top
            } else {
                let mut anchor = start;
                if anchor.offset > 0 {
                    // Snap forward if an inserted combining character merged
                    // the old anchor with the preceding grapheme.
                    let previous = self.document.boundary(anchor.offset, false)?;
                    anchor.offset = self.document.boundary(previous, true)?;
                    for at in start.offset..anchor.offset {
                        if self.document.byte(at)? == b'\n' {
                            anchor.row += 1;
                        }
                    }
                }
                let line_start = self.document.line_start(anchor.offset)?;
                self.wrap.locate(&self.document, anchor, line_start)?
            });
        }
        self.cursor = end;
        self.row = start.row;
        self.row += self.document.count_line_breaks(start.offset..end)?;
        self.line_start = self.document.line_start(end)?;
        self.col = self.document.count_columns(self.line_start..end)?;
        // The viewport anchor may have been removed by a selection spanning it.
        if start.row <= self.top_row {
            self.top_row = start.row;
            self.top_offset = self.document.line_start(start.offset)?;
        }
        self.invalidate_syntax_from(syntax_start);
        self.selection = None;
        self.dirty = true;
        Ok(())
    }
    pub(super) fn insert(&mut self, text: &str) -> io::Result<()> {
        if let Some(pair) = self.selection_surround_pair(text).cloned() {
            return self.surround_selection_with(pair);
        }
        if !self.additional_cursors.is_empty() {
            if text.is_empty() {
                return Ok(());
            }
            return self.replace_at_all_cursors(text, false);
        }
        let (start, end) = self
            .selection_range()
            .unwrap_or((self.position(), self.position()));
        self.replace_range(start, end.offset, text)
    }

    pub(super) fn has_selected_text(&self) -> bool {
        self.selection_range().is_some()
            || self.additional_cursors.iter().any(|cursor| {
                cursor
                    .anchor
                    .is_some_and(|anchor| anchor.offset != cursor.position.offset)
            })
    }

    pub(super) fn selection_surround_pair(&self, text: &str) -> Option<&config::SurroundPair> {
        if !self.surround_selection || !self.has_selected_text() {
            return None;
        }
        let trigger = single_character(text)?;
        self.surround_pairs
            .iter()
            .find(|pair| pair.triggers.contains(&trigger))
    }

    fn surround_selection_with(&mut self, pair: config::SurroundPair) -> io::Result<()> {
        let mut positions = vec![(self.position(), self.selection)];
        positions.extend(
            self.additional_cursors
                .iter()
                .map(|cursor| (cursor.position, cursor.anchor)),
        );
        let mut replacements = Vec::with_capacity(positions.len());
        for (position, anchor) in positions {
            let Some(anchor) = anchor.filter(|anchor| anchor.offset != position.offset) else {
                replacements.push(String::new());
                continue;
            };
            let start = anchor.offset.min(position.offset);
            let end = anchor.offset.max(position.offset);
            let selected = self.document.text(start..end)?;
            let selected = pair.escape.as_deref().map_or(selected.clone(), |escape| {
                escape_surround_content(&selected, escape, [&pair.start, &pair.end])
            });
            replacements.push(format!("{}{selected}{}", pair.start, pair.end));
        }
        self.replace_all_cursors_with(replacements, false, true, None)
    }
    pub(super) fn insert_newline(&mut self) -> io::Result<()> {
        if !self.additional_cursors.is_empty() {
            let mut positions = vec![self.position()];
            positions.extend(self.additional_cursors.iter().map(|cursor| cursor.position));
            let mut replacements = Vec::with_capacity(positions.len());
            for position in positions {
                let line_start = self.document.line_start(position.offset)?;
                let line_end = self.document.line_end(line_start)?;
                let mut indent_end = line_start;
                while indent_end < line_end
                    && matches!(self.document.byte(indent_end)?, b' ' | b'\t')
                {
                    indent_end += 1;
                }
                let mut replacement = if self.line_ending == "CRLF" {
                    "\r\n".to_owned()
                } else {
                    "\n".to_owned()
                };
                replacement.push_str(&self.document.text(line_start..indent_end)?);
                replacements.push(replacement);
            }
            return self.replace_all_cursors_with(replacements, false, false, None);
        }
        let mut indent_end = self.line_start;
        while indent_end < self.document.len()
            && matches!(self.document.byte(indent_end)?, b' ' | b'\t')
        {
            indent_end += 1;
        }
        let mut insertion = scratch()?;
        insertion.write_all(if self.line_ending == "CRLF" {
            b"\r\n"
        } else {
            b"\n"
        })?;
        self.document
            .copy_to(self.line_start..indent_end, &mut insertion)?;
        let len = insertion.metadata()?.len() as usize;
        let (start, end) = self
            .selection_range()
            .unwrap_or((self.position(), self.position()));
        self.document
            .replace_file(start.offset..end.offset, &insertion)?;
        self.after_replace(start, end.offset, start.offset + len)
    }
    pub(super) fn write_clipboard(&mut self, mut file: File) -> io::Result<()> {
        if self.settings.common.osc52 && clipboard::ssh() {
            clipboard::osc52::send(&mut file)?;
            self.clipboard = file;
            Ok(())
        } else {
            clipboard::copy(file)
        }
    }

    pub(super) fn system_clipboard(&mut self, command: EditorCommand) -> io::Result<()> {
        if command == EditorCommand::ClipboardPaste {
            let text = clipboard::paste()?;
            if !text.is_empty() {
                self.completion = None;
                self.insert(&text)?;
            }
        } else if let Some(text) = self.input_selection_text() {
            let mut file = scratch()?;
            file.write_all(text.as_bytes())?;
            self.write_clipboard(file)?;
        } else if !self.additional_cursors.is_empty() {
            let ranges = self.cursor_selection_ranges();
            if ranges.is_empty() {
                return Ok(());
            }
            if command == EditorCommand::ClipboardCut
                && ranges.windows(2).any(|pair| pair[0].1 > pair[1].0)
            {
                return Err(io::Error::other(
                    "Overlapping cursor selections cannot be edited together",
                ));
            }
            let total = ranges
                .iter()
                .map(|(start, end)| end - start)
                .sum::<usize>()
                .saturating_add(ranges.len().saturating_sub(1));
            if total > clipboard::MAX_BYTES {
                return Err(io::Error::other("clipboard: 8 MiB limit exceeded"));
            }
            let mut file = scratch()?;
            for (index, (start, end)) in ranges.iter().enumerate() {
                if index > 0 {
                    file.write_all(b"\n")?;
                }
                self.document.copy_to(*start..*end, &mut file)?;
            }
            self.write_clipboard(file)?;
            if command == EditorCommand::ClipboardCut {
                self.replace_selected_cursors()?;
            }
        } else if let Some((start, end)) = self.selection_range() {
            if end.offset - start.offset > clipboard::MAX_BYTES {
                return Err(io::Error::other("clipboard: 8 MiB limit exceeded"));
            }
            let mut file = scratch()?;
            self.document.copy_to(start.offset..end.offset, &mut file)?;
            self.write_clipboard(file)?;
            if command == EditorCommand::ClipboardCut {
                self.replace_range(start, end.offset, "")?;
            }
        }
        Ok(())
    }
    pub(super) fn copy_selection(&mut self) -> io::Result<()> {
        if !self.additional_cursors.is_empty() {
            let ranges = self.cursor_selection_ranges();
            if ranges.is_empty() {
                return Ok(());
            }
            let mut file = scratch()?;
            for (index, (start, end)) in ranges.iter().enumerate() {
                if index > 0 {
                    file.write_all(b"\n")?;
                }
                self.document.copy_to(*start..*end, &mut file)?;
            }
            self.clipboard = file;
            return Ok(());
        }
        if let Some((start, end)) = self.selection_range() {
            let mut file = scratch()?;
            self.document.copy_to(start.offset..end.offset, &mut file)?;
            self.clipboard = file;
        }
        Ok(())
    }
    pub(super) fn cut_to_line_end(&mut self) -> io::Result<()> {
        let original = self.snapshot();
        let original_clipboard = self.clipboard.try_clone()?;
        let mut positions = Vec::with_capacity(self.additional_cursors.len() + 1);
        positions.push(self.position());
        positions.extend(self.additional_cursors.iter().map(|cursor| cursor.position));
        positions.sort_by_key(|position| (position.row, position.offset));
        positions.dedup_by_key(|position| position.row);

        let mut cuts = Vec::with_capacity(positions.len());
        let mut total_bytes = positions.len().saturating_sub(1);
        let mut has_text = false;
        for position in positions {
            let end = self.document.line_end(position.offset)?;
            has_text |= end > position.offset;
            total_bytes = total_bytes.saturating_add(end - position.offset);
            cuts.push((position, end));
        }
        if !has_text {
            return Ok(());
        }
        let use_system_clipboard = self.keybindings.cut_uses_system_clipboard();
        if use_system_clipboard && total_bytes > clipboard::MAX_BYTES {
            return Err(io::Error::other("clipboard: 8 MiB limit exceeded"));
        }

        let mut file = scratch()?;
        for (index, (position, end)) in cuts.iter().enumerate() {
            if index > 0 {
                file.write_all(b"\n")?;
            }
            self.document.copy_to(position.offset..*end, &mut file)?;
        }
        if use_system_clipboard {
            self.write_clipboard(file)?;
        } else {
            self.clipboard = file;
        }

        // Multiple cursors on one logical row share the leftmost cut range.
        // This prevents overlapping edits and keeps one clipboard line per row.
        let result = (|| {
            let primary_row = self.row;
            if let Some((start, _)) = cuts
                .iter()
                .find(|(position, _)| position.row == primary_row)
            {
                self.set_position(*start)?;
            }
            self.selection = None;
            for cursor in &mut self.additional_cursors {
                if let Some((start, _)) = cuts
                    .iter()
                    .find(|(position, _)| position.row == cursor.position.row)
                {
                    cursor.position = *start;
                }
                cursor.anchor = None;
                cursor.goal = None;
            }
            self.normalize_additional_cursors();
            if let Some((_, end)) = cuts.iter().find(|(position, _)| position.row == self.row) {
                self.selection = Some(self.position_at(*end)?);
            }
            let anchors = cuts
                .iter()
                .map(|(position, end)| Ok((position.offset, self.position_at(*end)?)))
                .collect::<io::Result<Vec<_>>>()?;
            for cursor in &mut self.additional_cursors {
                if let Some((_, anchor)) = anchors
                    .iter()
                    .find(|(offset, _)| *offset == cursor.position.offset)
                {
                    cursor.anchor = Some(*anchor);
                }
            }
            self.replace_selected_cursors()
        })();
        if let Err(error) = result {
            self.restore_snapshot(original);
            if !use_system_clipboard || (self.settings.common.osc52 && clipboard::ssh()) {
                self.clipboard = original_clipboard;
            }
            return Err(error);
        }
        Ok(())
    }
    pub(super) fn paste(&mut self) -> io::Result<()> {
        if !self.additional_cursors.is_empty() {
            let count = self.additional_cursors.len() + 1;
            let clipboard = self.clipboard.try_clone()?;
            return self.replace_all_cursors_with(
                vec![String::new(); count],
                false,
                false,
                Some(&clipboard),
            );
        }
        let (start, end) = self
            .selection_range()
            .unwrap_or((self.position(), self.position()));
        let len = self.clipboard.metadata()?.len() as usize;
        self.document
            .replace_file(start.offset..end.offset, &self.clipboard)?;
        self.after_replace(start, end.offset, start.offset + len)
    }
    pub(super) fn backspace(&mut self) -> io::Result<()> {
        if self.rectangular_selection && self.selection.is_some() {
            return self.replace_selected_cursors();
        }
        if !self.additional_cursors.is_empty() {
            return self.replace_at_all_cursors("", true);
        }
        if let Some((start, end)) = self.selection_range() {
            return self.replace_range(start, end.offset, "");
        }
        if self.cursor == 0 {
            return Ok(());
        }
        let end = self.cursor;
        self.move_left()?;
        self.replace_range(self.position(), end, "")
    }
    pub(super) fn delete(&mut self) -> io::Result<()> {
        if self.rectangular_selection && self.selection.is_some() {
            return self.replace_selected_cursors();
        }
        if !self.additional_cursors.is_empty() {
            return self.replace_at_all_cursors("", false);
        }
        if let Some((start, end)) = self.selection_range() {
            return self.replace_range(start, end.offset, "");
        }
        if self.cursor < self.document.editable_end()? {
            let next = self.document.boundary(self.cursor, true)?;
            self.replace_range(self.position(), next, "")?;
        }
        Ok(())
    }
    pub(super) fn cursor_selection_ranges(&self) -> Vec<(usize, usize)> {
        let mut ranges = Vec::new();
        if let Some((start, end)) = self.selection_range() {
            ranges.push((start.offset, end.offset));
        }
        for cursor in &self.additional_cursors {
            if let Some(anchor) = cursor
                .anchor
                .filter(|anchor| anchor.offset != cursor.position.offset)
            {
                ranges.push((
                    anchor.offset.min(cursor.position.offset),
                    anchor.offset.max(cursor.position.offset),
                ));
            }
        }
        ranges.sort_unstable();
        ranges
    }
    pub(super) fn replace_at_all_cursors(&mut self, text: &str, backspace: bool) -> io::Result<()> {
        let count = self.additional_cursors.len() + 1;
        self.replace_all_cursors_with(vec![text.to_owned(); count], backspace, false, None)
    }
    pub(super) fn replace_selected_cursors(&mut self) -> io::Result<()> {
        let count = self.additional_cursors.len() + 1;
        self.replace_all_cursors_with(vec![String::new(); count], false, true, None)
    }
    pub(super) fn replace_all_cursors_with(
        &mut self,
        replacements: Vec<String>,
        backspace: bool,
        selection_only: bool,
        replacement_file: Option<&File>,
    ) -> io::Result<()> {
        let mut positions = Vec::with_capacity(self.additional_cursors.len() + 1);
        positions.push((self.position(), self.selection));
        positions.extend(
            self.additional_cursors
                .iter()
                .map(|cursor| (cursor.position, cursor.anchor)),
        );
        let (file_length, file_line_breaks) = if let Some(file) = replacement_file {
            let length = usize::try_from(file.metadata()?.len())
                .map_err(|_| io::Error::other("Clipboard is too large"))?;
            let mut breaks = 0;
            let mut offset = 0usize;
            let mut buffer = [0u8; document::PAGE_BYTES];
            while offset < length {
                let count = (length - offset).min(buffer.len());
                file.read_exact_at(&mut buffer[..count], offset as u64)?;
                breaks += buffer[..count]
                    .iter()
                    .filter(|byte| **byte == b'\n')
                    .count();
                offset += count;
            }
            (Some(length), breaks)
        } else {
            (None, 0)
        };
        if file_length == Some(0) {
            return Ok(());
        }
        let editable_end = self.document.editable_end()?;
        // (cursor, range, text payload, removed lines, inserted bytes, inserted lines)
        let mut edits = Vec::with_capacity(positions.len());
        for (index, (position, anchor)) in positions.iter().enumerate() {
            let replacement = replacements.get(index).map(String::as_str).unwrap_or("");
            let replacement_len = file_length.unwrap_or(replacement.len());
            let replacement_lines = file_length.map_or_else(
                || replacement.bytes().filter(|byte| *byte == b'\n').count(),
                |_| file_line_breaks,
            );
            let selected = anchor
                .filter(|anchor| anchor.offset != position.offset)
                .map(|anchor| {
                    if anchor.offset < position.offset {
                        (anchor.offset, position.offset)
                    } else {
                        (position.offset, anchor.offset)
                    }
                });
            if selection_only && selected.is_none() {
                continue;
            }
            let (start, end) = if replacement_len > 0 {
                selected.unwrap_or((position.offset, position.offset))
            } else if backspace {
                if let Some(selected) = selected {
                    selected
                } else if position.offset == 0 {
                    continue;
                } else {
                    (
                        self.document.boundary(position.offset, false)?,
                        position.offset,
                    )
                }
            } else {
                if let Some(selected) = selected {
                    selected
                } else if position.offset >= editable_end {
                    continue;
                } else {
                    (
                        position.offset,
                        self.document.boundary(position.offset, true)?,
                    )
                }
            };
            let removed_lines = self.document.count_line_breaks(start..end)?;
            edits.push((
                *position,
                start,
                end,
                replacement.to_owned(),
                removed_lines,
                replacement_len,
                replacement_lines,
            ));
        }
        if edits.is_empty() {
            return Ok(());
        }
        edits.sort_by_key(|(_, start, _, _, _, _, _)| std::cmp::Reverse(*start));
        let mut ascending = edits.iter().collect::<Vec<_>>();
        ascending.sort_by_key(|(_, start, _, _, _, _, _)| *start);
        if ascending.windows(2).any(|pair| pair[0].2 > pair[1].1) {
            self.command_error = Some((
                "Overlapping cursor selections cannot be edited together".into(),
                Instant::now() + COMMAND_ERROR_DURATION,
            ));
            return Ok(());
        }
        let lowest_start = edits
            .iter()
            .map(|(_, start, _, _, _, _, _)| *start)
            .min()
            .unwrap_or(self.cursor);
        let lowest_owner = edits
            .iter()
            .find(|(_, start, _, _, _, _, _)| *start == lowest_start)
            .map(|(position, _, _, _, _, _, _)| *position)
            .unwrap_or(self.position());
        let start_line = self.document.line_start(lowest_start)?;
        let removed_before_start = self
            .document
            .count_line_breaks(lowest_start..lowest_owner.offset)?;
        let start_position = TextPosition {
            offset: lowest_start,
            row: lowest_owner.row.saturating_sub(removed_before_start),
            col: self.document.count_columns(start_line..lowest_start)?,
        };
        let viewport_anchor = if let Some(top) = self.wrap.top {
            TextPosition {
                offset: top.offset,
                row: top.row,
                col: top.col,
            }
        } else {
            TextPosition {
                offset: self.top_offset,
                row: self.top_row,
                col: 0,
            }
        };
        let syntax_start = self.document.line_start(lowest_start)?;
        let mut candidate = self.document.snapshot();
        for (_, start, end, replacement, _, _, _) in &edits {
            if let Some(file) = replacement_file {
                candidate.replace_file(*start..*end, file)?;
            } else {
                candidate.replace(*start..*end, replacement.as_bytes())?;
            }
        }
        self.document = candidate;
        let syntax_edits = edits
            .iter()
            .map(|(_, start, end, _, _, replacement_len, _)| (*start, *end, *replacement_len))
            .collect::<Vec<_>>();
        self.after_replace_with_syntax_start(
            start_position,
            lowest_start,
            syntax_start,
            &syntax_edits,
        )?;

        let map_position = |position: TextPosition| -> io::Result<TextPosition> {
            let mut offset = position.offset as i128;
            let mut row = position.row as i128;
            for (_, start, end, _, removed_lines, replacement_len, replacement_lines) in &edits {
                if *end <= position.offset {
                    offset += *replacement_len as i128 - (*end - *start) as i128;
                    row += *replacement_lines as i128 - *removed_lines as i128;
                }
            }
            let offset = usize::try_from(offset)
                .map_err(|_| io::Error::other("Invalid cursor position after multi-cursor edit"))?;
            let row = usize::try_from(row.max(0))
                .map_err(|_| io::Error::other("Invalid cursor row after multi-cursor edit"))?;
            let line_start = self.document.line_start(offset)?;
            Ok(TextPosition {
                offset,
                row,
                col: self.document.count_columns(line_start..offset)?,
            })
        };
        let viewport_anchor_was_replaced = edits.iter().any(|(_, start, end, ..)| {
            *start <= viewport_anchor.offset && viewport_anchor.offset < *end
        });
        if !viewport_anchor_was_replaced {
            let mapped_anchor = map_position(viewport_anchor)?;
            self.top_offset = self.document.line_start(mapped_anchor.offset)?;
            self.top_row = mapped_anchor.row;
            if self.wrap.enabled {
                self.wrap.top = Some(self.wrap.locate(
                    &self.document,
                    mapped_anchor,
                    self.top_offset,
                )?);
            }
        }
        self.cursor = map_position(positions[0].0)?.offset;
        let main_position = map_position(positions[0].0)?;
        self.row = main_position.row;
        self.line_start = self.document.line_start(main_position.offset)?;
        self.col = main_position.col;
        self.selection = None;
        self.additional_cursors = positions
            .iter()
            .skip(1)
            .map(|(position, _)| {
                map_position(*position).map(|position| AdditionalCursor {
                    position,
                    anchor: None,
                    goal: None,
                })
            })
            .collect::<io::Result<Vec<_>>>()?;
        self.normalize_additional_cursors();
        Ok(())
    }
    pub(super) fn comment_indent(&self, start: usize, comment: &str) -> io::Result<(usize, bool)> {
        let mut at = start;
        while at < self.document.len() && matches!(self.document.byte(at)?, b' ' | b'\t') {
            at += 1;
        }
        let mut commented = at + comment.len() <= self.document.len();
        if commented {
            for (index, byte) in comment.bytes().enumerate() {
                let actual = self.document.byte(at + index)?;
                if actual != byte
                    && (self.language_mode != LanguageMode::BatchFile
                        || !actual.eq_ignore_ascii_case(&byte))
                {
                    commented = false;
                    break;
                }
            }
        }
        if commented && self.language_mode == LanguageMode::BatchFile {
            let end = at + comment.len();
            commented = end == self.document.len()
                || matches!(self.document.byte(end)?, b' ' | b'\t' | b'\r' | b'\n');
        }
        Ok((at, commented))
    }
    pub(super) fn toggle_comment(&mut self) -> io::Result<()> {
        let ranges = self.cursor_selection_ranges();
        if ranges.windows(2).any(|pair| pair[0].1 > pair[1].0) {
            self.comment_error("Overlapping cursor selections cannot be commented together");
            return Ok(());
        }
        if let Some((open, close)) = self.language_mode.block_comment_delimiters() {
            return self.toggle_block_comment(open, close);
        }
        let Some(comment) = self.language_mode.line_comment_prefix() else {
            return Ok(());
        };
        self.wrap.invalidate();
        if !self.additional_cursors.is_empty() {
            return self.toggle_comment_multi(comment);
        }
        let (first, last) = self
            .selection_range()
            .unwrap_or((self.position(), self.position()));
        let last_row = if last.row > first.row && last.col == 0 {
            last.row - 1
        } else {
            last.row
        };
        let first_offset = self.document.line_start(first.offset)?;
        let mut at = first_offset;
        let mut all_commented = true;
        let mut selected_line_starts = Vec::new();
        for row in first.row..=last_row {
            all_commented &= self.comment_indent(at, comment)?.1;
            selected_line_starts.push(at);
            if row < last_row {
                at = self
                    .document
                    .next_line(at)?
                    .ok_or_else(|| io::Error::other("Missing selected line"))?;
            }
        }
        let syntax_edits = selected_line_starts
            .iter()
            .map(|line_start| -> io::Result<Option<(usize, usize, usize)>> {
                let (indent, commented) = self.comment_indent(*line_start, comment)?;
                if all_commented {
                    let mut end = indent + comment.len();
                    if end < self.document.len() && self.document.byte(end)? == b' ' {
                        end += 1;
                    }
                    Ok(Some((indent, end, 0)))
                } else if !commented {
                    Ok(Some((indent, indent, comment.len() + 1)))
                } else {
                    Ok(None)
                }
            })
            .collect::<io::Result<Vec<_>>>()?
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        at = first_offset;
        for row in first.row..=last_row {
            let (indent, commented) = self.comment_indent(at, comment)?;
            let indent_col = self.document.count_columns(at..indent)?;
            if all_commented {
                let mut removed = comment.len();
                if indent + removed < self.document.len()
                    && self.document.byte(indent + removed)? == b' '
                {
                    removed += 1;
                }
                self.document.replace(indent..indent + removed, b"")?;
                if row < self.top_row {
                    self.top_offset -= removed;
                }
                if row < self.row {
                    self.cursor -= removed;
                } else if row == self.row {
                    let delta = self.col.saturating_sub(indent_col).min(removed);
                    self.cursor -= delta;
                    self.col -= delta;
                }
            } else if !commented {
                let prefix = format!("{comment} ");
                self.document.replace(indent..indent, prefix.as_bytes())?;
                if row < self.top_row {
                    self.top_offset += prefix.len();
                }
                if row < self.row {
                    self.cursor += prefix.len();
                } else if row == self.row && self.col > indent_col {
                    self.cursor += prefix.len();
                    self.col += prefix.len();
                }
            }
            if row < last_row {
                at = self
                    .document
                    .next_line(at)?
                    .ok_or_else(|| io::Error::other("Missing selected line"))?;
            }
        }
        self.line_start = self.document.line_start(self.cursor)?;
        self.remap_syntax_cache_after_edits(&syntax_edits)?;
        self.invalidate_syntax_from(first_offset);
        self.selection = None;
        self.dirty = true;
        Ok(())
    }
    pub(super) fn toggle_comment_multi(&mut self, comment: &str) -> io::Result<()> {
        let starts = self.multi_cursor_line_starts()?;
        let all_commented = starts
            .iter()
            .map(|start| {
                self.comment_indent(*start, comment)
                    .map(|(_, commented)| commented)
            })
            .collect::<io::Result<Vec<_>>>()?
            .into_iter()
            .all(|commented| commented);
        let mut edits = Vec::new();
        for start in starts {
            let (indent, commented) = self.comment_indent(start, comment)?;
            if all_commented && commented {
                let mut end = indent + comment.len();
                if end < self.document.len() && self.document.byte(end)? == b' ' {
                    end += 1;
                }
                edits.push((indent, end, Vec::new()));
            } else if !commented {
                edits.push((indent, indent, format!("{comment} ").into_bytes()));
            }
        }
        if edits.is_empty() {
            return Ok(());
        }
        let syntax_edits = edits
            .iter()
            .map(|(start, end, replacement)| (*start, *end, replacement.len()))
            .collect::<Vec<_>>();
        edits.sort_by_key(|(start, _, _)| std::cmp::Reverse(*start));
        let mut candidate = self.document.snapshot();
        for (start, end, replacement) in &edits {
            candidate.replace(*start..*end, replacement)?;
        }
        self.document = candidate;
        self.remap_syntax_cache_after_edits(&syntax_edits)?;
        let mut earliest = usize::MAX;
        for (start, end, replacement) in edits {
            self.shift_multi_offsets(start, end, replacement.len());
            earliest = earliest.min(start);
        }
        self.refresh_multi_positions()?;
        self.wrap.invalidate();
        self.invalidate_syntax_from(self.document.line_start(earliest)?);
        self.selection = None;
        for cursor in &mut self.additional_cursors {
            cursor.anchor = None;
        }
        self.dirty = true;
        self.last_edit_group = Some(EditGroup::Other);
        Ok(())
    }
}
