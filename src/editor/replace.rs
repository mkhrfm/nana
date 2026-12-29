//! Staged replacement and atomic publication.
use super::*;

impl ReplacementTask {
    fn flush_pending(&mut self, pending: &mut Vec<u8>) -> io::Result<()> {
        if pending.is_empty() {
            return Ok(());
        }
        self.output.write_all(pending)?;
        self.staged_len += pending.len();
        pending.clear();
        Ok(())
    }

    fn append_source_until(
        &mut self,
        end: usize,
        window_start: usize,
        text: &str,
        pending: &mut Vec<u8>,
    ) -> io::Result<()> {
        if self.output_at >= end {
            return Ok(());
        }
        let output_start = self.staged_len + pending.len();
        if self.mapped_cursor.is_none() && self.cursor >= self.output_at && self.cursor <= end {
            self.mapped_cursor = Some(output_start + self.cursor - self.output_at);
        }
        pending
            .extend_from_slice(&text.as_bytes()[self.output_at - window_start..end - window_start]);
        self.output_at = end;
        if pending.len() >= REPLACE_CHUNK_BYTES {
            self.flush_pending(pending)?;
        }
        Ok(())
    }

    fn advance(&mut self) -> io::Result<bool> {
        if self.scan_at >= self.source_len {
            return Ok(true);
        }
        let mut core_end = self
            .scan_at
            .saturating_add(REPLACE_CHUNK_BYTES)
            .min(self.source_len);
        while core_end > self.scan_at
            && core_end < self.source_len
            && self.source.byte(core_end)? & 0xc0 == 0x80
        {
            core_end -= 1;
        }
        if core_end == self.scan_at {
            core_end = self.source.boundary(core_end, true)?;
        }
        let mut window_start = self.scan_at.saturating_sub(REPLACE_LOOKAHEAD_BYTES);
        while window_start > 0 && self.source.byte(window_start)? & 0xc0 == 0x80 {
            window_start -= 1;
        }
        let mut window_end = core_end
            .saturating_add(REPLACE_LOOKAHEAD_BYTES)
            .min(self.source_len);
        while window_end < self.source_len && self.source.byte(window_end)? & 0xc0 == 0x80 {
            window_end += 1;
        }
        let text = self.source.text(window_start..window_end)?;
        let mut pending = Vec::with_capacity(REPLACE_CHUNK_BYTES * 2);
        let regex = self.regex.clone();
        let search_start = window_start.max(self.search_range.start);
        let search_end = window_end.min(self.search_range.end);
        if self.scan_at < self.search_range.end && search_start <= search_end {
            let search_text = &text[search_start - window_start..search_end - window_start];
            for captures in regex.captures_iter(search_text) {
                let found = captures.get(0).expect("capture zero is always present");
                let start = search_start + found.start();
                let end = search_start + found.end();
                if start > core_end || (start == core_end && core_end < self.search_range.end) {
                    break;
                }
                if start < self.output_at {
                    continue;
                }
                if self.first_changed.is_none() {
                    self.first_changed = Some(start);
                }
                self.append_source_until(start, window_start, &text, &mut pending)?;
                let output_start = self.staged_len + pending.len();
                let replacement_len = if self.expand_captures {
                    let mut expanded = String::new();
                    captures.expand(&self.replacement, &mut expanded);
                    let length = expanded.len();
                    pending.extend_from_slice(expanded.as_bytes());
                    length
                } else {
                    pending.extend_from_slice(self.replacement.as_bytes());
                    self.replacement.len()
                };
                if self.mapped_cursor.is_none() && self.cursor >= start && self.cursor <= end {
                    self.mapped_cursor = Some(
                        output_start
                            + if self.cursor == start {
                                0
                            } else {
                                replacement_len
                            },
                    );
                }
                // Earlier matches have already shifted the mark into output coordinates.
                self.mapped_mark = self.mapped_mark.map(|mark| {
                    Document::map_mark(
                        mark,
                        output_start..output_start + (end - start),
                        replacement_len,
                    )
                });
                self.output_at = end;
                self.replacements += 1;
                if pending.len() >= REPLACE_CHUNK_BYTES {
                    self.flush_pending(&mut pending)?;
                }
            }
        }
        self.append_source_until(core_end, window_start, &text, &mut pending)?;
        self.flush_pending(&mut pending)?;
        self.scan_at = core_end;
        Ok(self.scan_at >= self.source_len)
    }
}

impl Editor {
    pub(super) fn start_replacement(
        &mut self,
        mode: ReplaceMode,
        search: String,
        replacement: String,
    ) -> io::Result<()> {
        if search.is_empty() {
            self.command_error = Some((
                "replace: search pattern cannot be empty".into(),
                Instant::now() + COMMAND_ERROR_DURATION,
            ));
            return Ok(());
        }
        let pattern = match mode {
            ReplaceMode::Literal => regex::escape(&search),
            ReplaceMode::Regex => search,
        };
        let regex = match regex::Regex::new(&pattern) {
            Ok(regex) => regex,
            Err(error) => {
                self.command_error = Some((
                    format!("replace: {error}"),
                    Instant::now() + COMMAND_ERROR_DURATION,
                ));
                return Ok(());
            }
        };
        let source = self.document.snapshot();
        let source_len = source.len();
        let search_range = self
            .selection_range()
            .map(|(start, end)| start.offset..end.offset)
            .unwrap_or(0..source_len);
        let output = match scratch() {
            Ok(output) => output,
            Err(error) => {
                self.command_error = Some((
                    format!("replace: {error}"),
                    Instant::now() + COMMAND_ERROR_DURATION,
                ));
                return Ok(());
            }
        };
        self.replacement = Some(ReplacementTask {
            source,
            before: self.snapshot(),
            output,
            regex,
            replacement,
            expand_captures: mode == ReplaceMode::Regex,
            source_len,
            search_range,
            scan_at: 0,
            output_at: 0,
            staged_len: 0,
            replacements: 0,
            first_changed: None,
            cursor: self.cursor,
            mapped_cursor: None,
            mapped_mark: self.document.mark,
        });
        self.command_error = None;
        self.command_notice = None;
        self.last_edit_group = None;
        Ok(())
    }

    pub(super) fn advance_replacement(&mut self) -> io::Result<()> {
        let Some(mut task) = self.replacement.take() else {
            return Ok(());
        };
        match task.advance() {
            Err(error) => {
                self.command_error = Some((
                    format!("replace: {error}"),
                    Instant::now() + COMMAND_ERROR_DURATION,
                ));
                return Ok(());
            }
            Ok(false) => {
                self.replacement = Some(task);
                return Ok(());
            }
            Ok(true) => {}
        }
        if task.replacements == 0 {
            self.command_notice = Some((
                "Replace: no matches".into(),
                Instant::now() + COMMAND_ERROR_DURATION,
            ));
            return Ok(());
        }
        let output_len = match task.output.flush().and_then(|()| task.output.metadata()) {
            Ok(metadata) => metadata.len() as usize,
            Err(error) => {
                self.command_error = Some((
                    format!("replace: {error}"),
                    Instant::now() + COMMAND_ERROR_DURATION,
                ));
                return Ok(());
            }
        };
        let cursor = task.mapped_cursor.unwrap_or(output_len).min(output_len);
        let mut before = task.before;
        let syntax_change_start = task
            .first_changed
            .map(|offset| task.source.line_start(offset))
            .transpose()?
            .unwrap_or(0);
        let publish = self.document.replace_all_file(&task.output).and_then(|()| {
            self.document.mark = task.mapped_mark;
            self.after_replace_with_syntax_start(
                TextPosition {
                    offset: 0,
                    row: 0,
                    col: 0,
                },
                cursor,
                syntax_change_start,
                &[],
            )
        });
        if let Err(error) = publish {
            before.syntax_change_start = self.syntax_edit_start.take();
            self.restore_snapshot(before);
            self.command_error = Some((
                format!("replace: {error}"),
                Instant::now() + COMMAND_ERROR_DURATION,
            ));
            return Ok(());
        }
        let syntax_change_start = self.syntax_edit_start.take().unwrap_or(syntax_change_start);
        self.commit_edit_history(before, syntax_change_start, false);
        self.last_edit_group = Some(EditGroup::Other);
        self.command_notice = Some((
            format!("Replaced {} occurrence(s)", task.replacements),
            Instant::now() + COMMAND_ERROR_DURATION,
        ));
        Ok(())
    }
}
