//! Undo, Redo, and macro recording and playback.
use super::*;

impl Editor {
    pub(super) fn snapshot(&self) -> EditorSnapshot {
        EditorSnapshot {
            document: self.document.snapshot(),
            cursor: self.cursor,
            additional_cursors: self.additional_cursors.clone(),
            line_start: self.line_start,
            row: self.row,
            col: self.col,
            top_offset: self.top_offset,
            top_row: self.top_row,
            wrap_top: self.wrap.top,
            selection: self.selection,
            rectangular_selection: self.rectangular_selection,
            history_version: self.history_version,
            syntax_change_start: None,
        }
    }
    pub(super) fn restore_snapshot(&mut self, snapshot: EditorSnapshot) {
        let syntax_change_start = snapshot.syntax_change_start;
        self.document = snapshot.document;
        self.cursor = snapshot.cursor.min(self.document.len());
        self.additional_cursors = snapshot
            .additional_cursors
            .into_iter()
            .filter_map(|mut cursor| {
                if cursor.position.offset > self.document.len() {
                    return None;
                }
                cursor.position.offset = cursor.position.offset.min(self.document.len());
                cursor.anchor = cursor
                    .anchor
                    .filter(|anchor| anchor.offset <= self.document.len());
                Some(cursor)
            })
            .collect();
        self.line_start = snapshot.line_start.min(self.cursor);
        self.row = snapshot.row;
        self.col = snapshot.col;
        self.top_offset = snapshot.top_offset.min(self.document.len());
        self.top_row = snapshot.top_row;
        self.selection = snapshot.selection;
        self.rectangular_selection = snapshot.rectangular_selection;
        self.history_version = snapshot.history_version;
        self.wrap.invalidate();
        self.wrap.top = snapshot.wrap_top;
        self.prune_syntax_from(syntax_change_start.unwrap_or(0));
        self.dirty = self.history_version != self.saved_version;
    }
    fn push_undo(&mut self, snapshot: EditorSnapshot) {
        self.undo.push(snapshot);
        if self.undo.len() > HISTORY_LIMIT {
            self.undo.remove(0);
        }
    }

    pub(super) fn commit_edit_history(
        &mut self,
        mut before: EditorSnapshot,
        syntax_change_start: usize,
        merge: bool,
    ) {
        if merge && let Some(previous) = self.undo.last_mut() {
            previous.syntax_change_start = Some(
                previous
                    .syntax_change_start
                    .map_or(syntax_change_start, |start| start.min(syntax_change_start)),
            );
        } else {
            before.syntax_change_start = Some(syntax_change_start);
            self.push_undo(before);
        }
        self.redo.clear();
        self.history_version = self.next_version;
        self.next_version = self.next_version.wrapping_add(1).max(1);
        self.dirty = self.history_version != self.saved_version;
    }

    pub(super) fn undo_edit(&mut self) -> io::Result<()> {
        self.last_edit_group = None;
        let Some(snapshot) = self.undo.pop() else {
            self.command_error = Some((
                "Nothing to undo".into(),
                Instant::now() + COMMAND_ERROR_DURATION,
            ));
            return Ok(());
        };
        let syntax_change_start = snapshot.syntax_change_start;
        let mut current = self.snapshot();
        current.syntax_change_start = syntax_change_start;
        self.redo.push(current);
        self.restore_snapshot(snapshot);
        Ok(())
    }
    pub(super) fn redo_edit(&mut self) -> io::Result<()> {
        self.last_edit_group = None;
        let Some(snapshot) = self.redo.pop() else {
            self.command_error = Some((
                "Nothing to redo".into(),
                Instant::now() + COMMAND_ERROR_DURATION,
            ));
            return Ok(());
        };
        let syntax_change_start = snapshot.syntax_change_start;
        let mut current = self.snapshot();
        current.syntax_change_start = syntax_change_start;
        self.push_undo(current);
        self.restore_snapshot(snapshot);
        Ok(())
    }
    pub(super) fn play_macro(&mut self, count: usize) -> io::Result<()> {
        if self.macro_recording || self.replaying {
            return Err(io::Error::other(
                "Cannot play a macro while recording or playing",
            ));
        }
        if self.macro_commands.is_empty() {
            return Err(io::Error::other("No macro to play"));
        }
        let total = self
            .macro_commands
            .len()
            .checked_mul(count)
            .ok_or_else(|| io::Error::other("macro-play: operation count is too large"))?;
        if total > MACRO_REPLAY_COMMAND_LIMIT {
            return Err(io::Error::other(
                "macro-play: replay operation limit exceeded",
            ));
        }
        let baseline = self.snapshot();
        let clipboard = self.clipboard.try_clone()?;
        self.replaying = true;
        self.last_edit_group = None;
        let actions = self.macro_commands.clone();
        let result = (|| {
            let mut processed = 0usize;
            for _ in 0..count {
                for action in &actions {
                    processed += 1;
                    if processed.is_multiple_of(64) && event::poll(Duration::from_millis(1))? {
                        let input = event::read()?;
                        match input {
                            Event::Key(key)
                                if key.kind == KeyEventKind::Press
                                    && key.modifiers.contains(KeyModifiers::CONTROL)
                                    && matches!(key.code, KeyCode::Char('g' | 'G')) =>
                            {
                                return Err(io::Error::new(
                                    io::ErrorKind::Interrupted,
                                    "cancelled",
                                ));
                            }
                            Event::Key(key)
                                if key.kind == KeyEventKind::Press
                                    && key.modifiers.contains(KeyModifiers::CONTROL)
                                    && key.code == KeyCode::Char('q') =>
                            {
                                self.quit_requested = true;
                                return Err(io::Error::new(io::ErrorKind::Interrupted, "quit"));
                            }
                            other if self.deferred_events.len() < 256 => {
                                self.deferred_events.push_back(other)
                            }
                            _ => {
                                self.command_error = Some((
                                    "Input queue limit reached during macro playback".into(),
                                    Instant::now() + COMMAND_ERROR_DURATION,
                                ));
                            }
                        }
                    }
                    self.execute_with_selection(action.command.clone(), action.selection)?;
                }
            }
            Ok::<(), io::Error>(())
        })();
        self.replaying = false;
        if let Err(error) = result {
            self.clipboard = clipboard;
            self.restore_snapshot(baseline);
            self.syntax_edit_start = None;
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
            return Ok(());
        }
        if self.document.revision() != baseline.document.revision() {
            let syntax_change_start = self.syntax_edit_start.take().unwrap_or(0);
            self.commit_edit_history(baseline, syntax_change_start, false);
        }
        self.syntax_edit_start = None;
        self.last_edit_group = None;
        Ok(())
    }
    pub(super) fn edit_group(&self, command: &EditorCommand) -> Option<EditGroup> {
        match command {
            EditorCommand::Insert(text) if self.selection_surround_pair(text).is_some() => {
                Some(EditGroup::Other)
            }
            EditorCommand::Insert(_) => Some(EditGroup::Insert),
            EditorCommand::InsertText(_) => Some(EditGroup::Other),
            EditorCommand::Backspace | EditorCommand::Delete if self.has_selected_text() => {
                Some(EditGroup::Other)
            }
            EditorCommand::Indent => Some(EditGroup::Other),
            EditorCommand::Unindent => Some(EditGroup::Other),
            EditorCommand::Backspace => Some(EditGroup::Backspace),
            EditorCommand::Delete => Some(EditGroup::Delete),
            EditorCommand::Cut
            | EditorCommand::CutToLineEnd
            | EditorCommand::Paste
            | EditorCommand::TerminalPaste(_)
            | EditorCommand::ClipboardCut
            | EditorCommand::ClipboardPaste
            | EditorCommand::ToggleComment
            | EditorCommand::Newline => Some(EditGroup::Other),
            EditorCommand::NextCompletion
                if self.completion_mode == completion_backend::Mode::File =>
            {
                Some(EditGroup::Completion)
            }
            EditorCommand::NextCompletion | EditorCommand::AcceptFim { .. } => {
                Some(EditGroup::Other)
            }
            _ => None,
        }
    }
    pub(super) fn macro_literal_bytes(command: &EditorCommand) -> usize {
        match command {
            EditorCommand::Insert(text)
            | EditorCommand::InsertText(text)
            | EditorCommand::TerminalPaste(text) => text.len(),
            _ => 0,
        }
    }
    pub(super) fn macro_supported(&self, command: &EditorCommand) -> bool {
        if matches!(command, EditorCommand::CutToLineEnd) {
            return !self.keybindings.cut_uses_system_clipboard();
        }
        matches!(
            command,
            EditorCommand::Insert(_)
                | EditorCommand::InsertText(_)
                | EditorCommand::TerminalPaste(_)
                | EditorCommand::MoveLeft
                | EditorCommand::MoveRight
                | EditorCommand::MoveUp
                | EditorCommand::MoveDown
                | EditorCommand::PageUp
                | EditorCommand::PageDown
                | EditorCommand::LineStart
                | EditorCommand::LineHome
                | EditorCommand::LineEnd
                | EditorCommand::Backspace
                | EditorCommand::Delete
                | EditorCommand::Newline
                | EditorCommand::ToggleComment
                | EditorCommand::Copy
                | EditorCommand::CopyDocument
                | EditorCommand::Cut
                | EditorCommand::Paste
        )
    }
}
