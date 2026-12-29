//! Shared command execution and edit transactions.
use super::*;

impl Editor {
    pub(super) fn execute_editor_command(&mut self, command: EditorCommand) -> io::Result<bool> {
        self.execute_with_selection(command, SelectionAction::Preserve)
    }

    pub(super) fn execute_with_selection(
        &mut self,
        command: EditorCommand,
        selection: SelectionAction,
    ) -> io::Result<bool> {
        if let EditorCommand::TerminalPaste(text) = &command {
            if let Some(field) = self.active_input_field() {
                if let Err(error) = self.paste_terminal_input(field, text) {
                    self.command_error =
                        Some((error.to_string(), Instant::now() + COMMAND_ERROR_DURATION));
                }
                return Ok(false);
            }
            if self.command_mode {
                // A confirmation or picker has no editable text field.
                return Ok(false);
            }
        }
        if !self.additional_cursors.is_empty() && !Self::multi_cursor_supported(&command) {
            self.command_error = Some((
                "This operation is unavailable with additional cursors; press Esc to clear them"
                    .into(),
                Instant::now() + COMMAND_ERROR_DURATION,
            ));
            return Ok(false);
        }
        self.apply_selection_action(selection)?;
        let edit_group = self.edit_group(&command);
        if self.selection_view
            && (is_cursor_movement(&command)
                || edit_group.is_some()
                || matches!(command, EditorCommand::Undo | EditorCommand::Redo))
        {
            self.selection_view = false;
            self.mouse_scrolled = false;
            self.horizontal_scroll = None;
        }
        if is_cursor_movement(&command) {
            self.rectangular_selection = false;
        }
        let outermost = self.command_depth == 0;
        if outermost && !self.replaying {
            self.syntax_edit_start = None;
        }
        let before_revision = self.document.revision();
        let before = (outermost && edit_group.is_some()).then(|| self.snapshot());
        let before_clipboard = if outermost
            && matches!(
                command,
                EditorCommand::Cut | EditorCommand::CutToLineEnd | EditorCommand::ClipboardCut
            ) {
            Some(self.clipboard.try_clone()?)
        } else {
            None
        };
        let track_macro_command = outermost
            && !self.replaying
            && match &command {
                EditorCommand::MacroStop
                | EditorCommand::Save
                | EditorCommand::Quit
                | EditorCommand::OpenCommandLine
                | EditorCommand::CommandInput(_)
                | EditorCommand::CommandInputBackspace
                | EditorCommand::CommandInputDelete
                | EditorCommand::CommandInputLeft
                | EditorCommand::CommandInputRight
                | EditorCommand::CommandInputHome
                | EditorCommand::CommandInputEnd
                | EditorCommand::CommandInputComplete
                | EditorCommand::CommandHistoryPrevious
                | EditorCommand::CommandHistoryNext
                | EditorCommand::InputCut
                | EditorCommand::InputPaste
                | EditorCommand::CancelCommandLine
                | EditorCommand::ExecuteCommandLine => false,
                EditorCommand::Copy if self.command_mode => {
                    self.active_prompt_input_ref().selection().is_none()
                }
                _ => true,
            };
        if track_macro_command && self.macro_recording {
            if !self.macro_supported(&command) {
                self.command_error = Some((
                    "This operation cannot be recorded".into(),
                    Instant::now() + COMMAND_ERROR_DURATION,
                ));
                return Ok(false);
            }
            let size = Self::macro_literal_bytes(&command);
            let total = self
                .macro_pending
                .iter()
                .map(|action| Self::macro_literal_bytes(&action.command))
                .sum::<usize>();
            if self.macro_pending.len() >= MACRO_COMMAND_LIMIT
                || total.saturating_add(size) > MACRO_LITERAL_LIMIT
            {
                self.macro_recording = false;
                self.macro_pending.clear();
                self.command_error = Some((
                    "Macro recording limit exceeded".into(),
                    Instant::now() + COMMAND_ERROR_DURATION,
                ));
            }
        }
        self.command_depth += 1;
        let result = self.execute_editor_command_inner(command.clone());
        self.command_depth -= 1;
        let after_revision = self.document.revision();
        if let Err(error) = result {
            if let Some(clipboard) = before_clipboard {
                self.clipboard = clipboard;
            }
            if outermost && let Some(mut before) = before {
                before.syntax_change_start = self.syntax_edit_start.take();
                self.restore_snapshot(before);
            }
            if outermost && !self.replaying {
                self.syntax_edit_start = None;
            }
            return Err(error);
        }
        let quit = result?;
        if outermost {
            if after_revision != before_revision && self.selection.is_none() {
                self.rectangular_selection = false;
            }
            if after_revision != before_revision
                && !self.replaying
                && let (Some(group), Some(before)) = (edit_group, before)
            {
                let syntax_change_start = self.syntax_edit_start.take().unwrap_or(0);
                let merge = self.last_edit_group == Some(group)
                    && matches!(
                        group,
                        EditGroup::Insert
                            | EditGroup::Backspace
                            | EditGroup::Delete
                            | EditGroup::Completion
                    );
                self.commit_edit_history(before, syntax_change_start, merge);
                self.last_edit_group = Some(group);
            } else if edit_group.is_none() {
                self.last_edit_group = None;
            }
            if track_macro_command
                && self.macro_recording
                && !matches!(command, EditorCommand::MacroRecord)
            {
                self.macro_pending.push(MacroAction { command, selection });
            }
        }
        if outermost && !self.replaying {
            self.syntax_edit_start = None;
        }
        Ok(quit)
    }

    pub(super) fn multi_cursor_supported(command: &EditorCommand) -> bool {
        matches!(
            command,
            EditorCommand::Select(_)
                | EditorCommand::MoveLeft
                | EditorCommand::MoveRight
                | EditorCommand::MoveUp
                | EditorCommand::MoveDown
                | EditorCommand::PageUp
                | EditorCommand::PageDown
                | EditorCommand::LineHome
                | EditorCommand::LineEnd
                | EditorCommand::LineStart
                | EditorCommand::FileStart
                | EditorCommand::FileEnd
                | EditorCommand::Backspace
                | EditorCommand::Delete
                | EditorCommand::Newline
                | EditorCommand::Copy
                | EditorCommand::CopyDocument
                | EditorCommand::Cut
                | EditorCommand::CutToLineEnd
                | EditorCommand::Paste
                | EditorCommand::ClipboardCopy
                | EditorCommand::ClipboardCut
                | EditorCommand::ClipboardPaste
                | EditorCommand::Indent
                | EditorCommand::Unindent
                | EditorCommand::ToggleComment
                | EditorCommand::TerminalPaste(_)
                | EditorCommand::Undo
                | EditorCommand::Redo
                | EditorCommand::Save
                | EditorCommand::Quit
                | EditorCommand::ToggleWrap
                | EditorCommand::SetWrap(_)
                | EditorCommand::SetStickyScroll(_)
                | EditorCommand::ToggleStickyScroll
                | EditorCommand::SetSelectionStyle(_)
                | EditorCommand::SetStickyScrollLines(_)
                | EditorCommand::SetLineNumber(_)
                | EditorCommand::ToggleLastKeyDisplay
                | EditorCommand::SetSyntaxInfo(_)
                | EditorCommand::ToggleSyntaxInfo
                | EditorCommand::OpenCommandLine
                | EditorCommand::ShowKeybindings
                | EditorCommand::ShowLastError
                | EditorCommand::CancelCommandLine
                | EditorCommand::CommandInput(_)
                | EditorCommand::CommandInputBackspace
                | EditorCommand::CommandInputDelete
                | EditorCommand::CommandInputLeft
                | EditorCommand::CommandInputRight
                | EditorCommand::CommandInputHome
                | EditorCommand::CommandInputEnd
                | EditorCommand::CommandInputComplete
                | EditorCommand::CommandHistoryPrevious
                | EditorCommand::CommandHistoryNext
                | EditorCommand::ExecuteCommandLine
                | EditorCommand::Insert(_)
                | EditorCommand::InsertText(_)
        )
    }
    pub(super) fn execute_editor_command_inner(
        &mut self,
        command: EditorCommand,
    ) -> io::Result<bool> {
        if !matches!(
            command,
            EditorCommand::MoveUp
                | EditorCommand::MoveDown
                | EditorCommand::PageUp
                | EditorCommand::PageDown
        ) {
            self.wrap.goal = None;
        }
        match command {
            EditorCommand::Quit => {
                if self.dirty {
                    self.command_mode = true;
                    self.quit_save_prompt = true;
                    self.command.clear();
                    self.command.set_cursor(0, false);
                    self.command_error = None;
                    return Ok(false);
                }
                return Ok(true);
            }
            EditorCommand::Save => {
                if self.read_only {
                    self.command_mode = false;
                    self.quit_save_prompt = false;
                    self.quit_after_save = false;
                    self.command_error = Some((
                        "Cannot save in read-only mode".into(),
                        Instant::now() + COMMAND_ERROR_DURATION,
                    ));
                } else if self.untitled {
                    self.command_mode = true;
                    self.save_as_prompt = true;
                    self.save_as_completion = None;
                    self.save_as_directory = None;
                    self.save_conflict_prompt = None;
                    self.save_as_input.clear();
                    self.save_as_input.set_cursor(0, false);
                    self.command_error = None;
                } else if let Err(error) = self.save_document() {
                    if error.kind() == io::ErrorKind::AlreadyExists
                        && let Ok(Some(change)) = self.document.external_change()
                    {
                        self.command_mode = true;
                        self.save_conflict_prompt = Some(change);
                        self.save_as_prompt = false;
                        self.command.clear();
                        self.command.set_cursor(0, false);
                        self.command_error = None;
                    } else {
                        self.report_save_error(error);
                    }
                }
            }
            EditorCommand::Undo => self.undo_edit()?,
            EditorCommand::Redo => self.redo_edit()?,
            EditorCommand::MacroRecord => {
                if self.macro_recording || self.replaying {
                    self.command_error = Some((
                        "Cannot record a macro in the current state".into(),
                        Instant::now() + COMMAND_ERROR_DURATION,
                    ));
                } else {
                    self.macro_pending.clear();
                    self.macro_recording = true;
                }
            }
            EditorCommand::MacroStop => {
                if !self.macro_recording {
                    self.command_error = Some((
                        "No macro is being recorded".into(),
                        Instant::now() + COMMAND_ERROR_DURATION,
                    ));
                } else {
                    self.macro_recording = false;
                    if self.macro_pending.is_empty() {
                        self.command_error = Some((
                            "Cannot save an empty macro".into(),
                            Instant::now() + COMMAND_ERROR_DURATION,
                        ));
                    } else {
                        self.macro_commands = std::mem::take(&mut self.macro_pending);
                    }
                }
                self.last_edit_group = None;
            }
            EditorCommand::MacroClear => {
                if self.macro_recording || self.replaying {
                    self.command_error = Some((
                        "Cannot clear a macro while recording or playing".into(),
                        Instant::now() + COMMAND_ERROR_DURATION,
                    ));
                } else {
                    self.macro_commands.clear();
                }
            }
            EditorCommand::MacroPlay(count) => {
                if let Err(error) = self.play_macro(count) {
                    self.command_error =
                        Some((error.to_string(), Instant::now() + COMMAND_ERROR_DURATION));
                }
            }
            EditorCommand::OpenCommandLine => {
                self.command_mode = true;
                self.command.clear();
                self.command.set_cursor(0, false);
                self.command_error = None;
            }
            EditorCommand::ShowKeybindings => {
                if self.save_as_prompt {
                    self.execute_editor_command_inner(EditorCommand::CancelCommandLine)?;
                }
                self.command_mode = true;
                self.command.clear();
                self.command_error = None;
                self.command_notice = None;
                self.prompt_picker =
                    Some(PromptPicker::new(PickerKind::Keybindings(KeyMode::Editor)));
            }
            EditorCommand::ShowLastError => {
                if self.last_completion_error.is_some() {
                    if self.save_as_prompt {
                        self.execute_editor_command_inner(EditorCommand::CancelCommandLine)?;
                    }
                    self.invalidate_fim();
                    self.command_mode = true;
                    self.command_error = None;
                    self.error_view = Some(ErrorView::default());
                } else {
                    self.command_notice = Some((
                        "No completion error in this session".into(),
                        Instant::now() + COMMAND_ERROR_DURATION,
                    ));
                }
            }
            EditorCommand::StartSearch => {
                self.last_edit_group = None;
                self.completion = None;
                self.command_error = None;
                self.search_history_navigation = None;
                self.incremental_search = Some(IncrementalSearch {
                    input: TextInput::default(),
                    origin: self.position(),
                    previous_selection: self.selection,
                    matched: None,
                    mode: self.last_search_mode,
                    invalid_pattern: false,
                });
            }
            EditorCommand::Replace(mode, search, replacement) => {
                self.start_replacement(mode, search, replacement)?;
            }
            EditorCommand::NextCompletion => self.next_completion()?,
            EditorCommand::AcceptFim { after } => self.accept_fim_candidate(after)?,
            EditorCommand::Copy => {
                if let Some(text) = self.input_selection_text() {
                    self.copy_input_selection(&text)?;
                } else {
                    self.copy_selection()?;
                }
            }
            EditorCommand::CopyDocument => self.copy_selection()?,
            EditorCommand::InputCut => self.cut_input_selection(false)?,
            EditorCommand::InputPaste => self.paste_input_selection(false)?,
            EditorCommand::InputClipboardCut => {
                if let Err(error) = self.cut_input_selection(true) {
                    self.command_error =
                        Some((error.to_string(), Instant::now() + COMMAND_ERROR_DURATION));
                }
            }
            EditorCommand::InputClipboardPaste => {
                if let Err(error) = self.paste_input_selection(true) {
                    self.command_error =
                        Some((error.to_string(), Instant::now() + COMMAND_ERROR_DURATION));
                }
            }
            EditorCommand::Cut => {
                self.copy_selection()?;
                if !self.additional_cursors.is_empty() {
                    self.replace_selected_cursors()?;
                } else if let Some((start, end)) = self.selection_range() {
                    self.replace_range(start, end.offset, "")?;
                }
            }
            EditorCommand::CutToLineEnd => {
                if let Err(error) = self.cut_to_line_end() {
                    self.command_error =
                        Some((error.to_string(), Instant::now() + COMMAND_ERROR_DURATION));
                }
            }
            EditorCommand::Paste => self.paste()?,
            EditorCommand::ClipboardCopy
            | EditorCommand::ClipboardCut
            | EditorCommand::ClipboardPaste => {
                let result = self.system_clipboard(command);
                if let Err(error) = result {
                    self.command_error =
                        Some((error.to_string(), Instant::now() + COMMAND_ERROR_DURATION));
                }
            }
            EditorCommand::TerminalPaste(text) => {
                let result = clipboard::validate(&text).and_then(|()| {
                    if text.is_empty() {
                        return Ok(());
                    }
                    self.completion = None;
                    self.insert(&text)
                });
                if let Err(error) = result {
                    self.command_error =
                        Some((error.to_string(), Instant::now() + COMMAND_ERROR_DURATION));
                }
            }
            EditorCommand::ToggleComment => self.toggle_comment()?,
            EditorCommand::Indent => self.indent_lines()?,
            EditorCommand::Unindent => self.unindent_lines()?,
            EditorCommand::SetIndent(character, width) => {
                self.indent_char = if character == "tab" { "tab" } else { "space" };
                self.indent_width = width;
                self.wrap.set_tab_width(width);
                for cursor in &mut self.additional_cursors {
                    cursor.goal = None;
                }
            }
            EditorCommand::SetLanguageMode(mode) => {
                self.language_mode = mode;
                self.sticky_markdown_state = None;
                self.sticky_toml_state = None;
                (self.indent_char, self.indent_width) = default_indent(&self.document, mode)?;
                let settings = self.settings.clone();
                self.apply_language_mode_settings(&settings);
                let enabled = mode.syntax_name().is_some();
                self.syntax_set = enabled.then(load_syntax_set);
                self.syntax_theme = Some(self.settings.syntax_theme.clone());
                self.syntax_cache.clear();
                self.syntax_viewport = None;
                self.syntax_frontier = None;
                self.syntax_checkpoints.clear();
                self.syntax_last_view_start = None;
                self.syntax_plain_from = None;
                self.syntax_frame_first = true;
            }
            EditorCommand::UiTheme(name) => {
                if name.is_empty() {
                    let available =
                        ui_theme::available_names(self.settings.ui_theme_dir.as_deref());
                    self.command_notice = Some((
                        format!(
                            "UI theme: {}. Available: {}",
                            self.settings.ui_theme_name,
                            available.join(", ")
                        ),
                        Instant::now() + COMMAND_ERROR_DURATION,
                    ));
                } else {
                    match ui_theme::UiTheme::load(&name, self.settings.ui_theme_dir.as_deref()) {
                        Ok(theme) => {
                            self.settings.ui_theme_name = name.clone();
                            self.settings.ui_theme = theme;
                            self.command_notice = Some((
                                format!("UI theme changed to '{name}'"),
                                Instant::now() + COMMAND_ERROR_DURATION,
                            ));
                        }
                        Err(error) => {
                            self.command_error =
                                Some((error, Instant::now() + COMMAND_ERROR_DURATION));
                        }
                    }
                }
            }
            EditorCommand::SyntaxTheme(name) => {
                if name.is_empty() {
                    let available =
                        available_syntax_theme_names(self.settings.ui_theme_dir.as_deref());
                    self.command_notice = Some((
                        format!(
                            "Syntax theme: {}. Available: {}",
                            self.settings.syntax_theme_name,
                            available.join(", ")
                        ),
                        Instant::now() + COMMAND_ERROR_DURATION,
                    ));
                } else {
                    match load_syntax_theme(&name, self.settings.ui_theme_dir.as_deref()) {
                        Ok(theme) => {
                            self.settings.syntax_theme_name = name.clone();
                            self.settings.syntax_theme = theme.clone();
                            self.syntax_theme = Some(theme);
                            self.syntax_cache.clear();
                            self.syntax_viewport = None;
                            self.syntax_frontier = None;
                            self.syntax_checkpoints.clear();
                            self.syntax_last_view_start = None;
                            self.syntax_plain_from = None;
                            self.syntax_frame_first = true;
                            self.command_notice = Some((
                                format!("Syntax theme changed to '{name}'"),
                                Instant::now() + COMMAND_ERROR_DURATION,
                            ));
                        }
                        Err(error) => {
                            self.command_error =
                                Some((error, Instant::now() + COMMAND_ERROR_DURATION))
                        }
                    }
                }
            }
            EditorCommand::MoveLeft => self.move_all_cursors(false)?,
            EditorCommand::MoveRight => self.move_all_cursors(true)?,
            EditorCommand::MoveUp => self.move_vertical(false)?,
            EditorCommand::MoveDown => self.move_vertical(true)?,
            EditorCommand::PageUp => self.move_page(false)?,
            EditorCommand::PageDown => self.move_page(true)?,
            EditorCommand::LineStart => {
                self.cursor = self.line_start;
                self.col = 0;
                for cursor in &mut self.additional_cursors {
                    cursor.position.offset = self.document.line_start(cursor.position.offset)?;
                    cursor.position.col = 0;
                    cursor.goal = None;
                }
            }
            EditorCommand::FileStart => {
                self.cursor = 0;
                self.line_start = 0;
                self.row = 0;
                self.col = 0;
                for cursor in &mut self.additional_cursors {
                    cursor.position = TextPosition {
                        offset: 0,
                        row: 0,
                        col: 0,
                    };
                    cursor.goal = None;
                }
                self.normalize_additional_cursors();
            }
            EditorCommand::FileEnd => {
                self.cursor = self.document.editable_end()?;
                self.line_start = self.document.line_start(self.cursor)?;
                self.col = self.document.count_columns(self.line_start..self.cursor)?;
                self.row = 0;
                let mut start = 0;
                while let Some(next) = self.document.next_line(start)? {
                    if next > self.line_start {
                        break;
                    }
                    self.row += 1;
                    start = next;
                }
                let end = self.position();
                for cursor in &mut self.additional_cursors {
                    cursor.position = end;
                    cursor.goal = None;
                }
                self.normalize_additional_cursors();
            }
            EditorCommand::SetMark => {
                self.document.mark = Some(self.cursor);
                self.command_notice = Some((
                    format!("Mark {}:{}", self.row + 1, self.col + 1),
                    Instant::now() + COMMAND_ERROR_DURATION,
                ));
            }
            EditorCommand::GotoMark
            | EditorCommand::SelectToMark
            | EditorCommand::ExchangePointAndMark => {
                let Some(mark) = self.document.mark else {
                    self.command_error = Some((
                        "Mark is not set".into(),
                        Instant::now() + COMMAND_ERROR_DURATION,
                    ));
                    return Ok(false);
                };
                let target = self.mark_position(mark)?;
                let origin = self.cursor;
                if command == EditorCommand::SelectToMark {
                    self.selection = (origin != target.offset).then_some(target);
                } else {
                    self.set_position(target)?;
                    self.selection = None;
                    if command == EditorCommand::ExchangePointAndMark {
                        self.document.mark = Some(origin);
                    }
                }
                self.rectangular_selection = false;
                self.selection_view = false;
                self.mouse_scrolled = false;
                self.horizontal_scroll = None;
                self.completion = None;
                self.invalidate_fim();
            }
            EditorCommand::Select(range) => {
                if let Err(error) = self.select_range(&range) {
                    self.command_error =
                        Some((error.to_string(), Instant::now() + COMMAND_ERROR_DURATION));
                }
            }
            EditorCommand::GoToLine(line) => {
                let mut start = 0;
                for _ in 1..line {
                    let Some(next) = self.document.next_line(start)? else {
                        self.command_error = Some((
                            format!("Line {line} is outside the document"),
                            Instant::now() + COMMAND_ERROR_DURATION,
                        ));
                        return Ok(false);
                    };
                    start = next;
                }
                if start > self.document.editable_end()? {
                    self.command_error = Some((
                        format!("Line {line} is outside the document"),
                        Instant::now() + COMMAND_ERROR_DURATION,
                    ));
                    return Ok(false);
                }
                self.cursor = start;
                self.line_start = start;
                self.row = line - 1;
                self.col = 0;
            }
            EditorCommand::LineHome => {
                let start = self.line_start;
                let end = self.document.line_end(start)?;
                let mut first_non_whitespace = start;
                while first_non_whitespace < end {
                    let next = self.document.boundary(first_non_whitespace, true)?;
                    let grapheme = self.document.text(first_non_whitespace..next)?;
                    if !grapheme.chars().next().is_some_and(char::is_whitespace) {
                        break;
                    }
                    first_non_whitespace = next;
                }
                self.cursor = if self.cursor == first_non_whitespace {
                    start
                } else {
                    first_non_whitespace
                };
                self.col = self.document.count_columns(start..self.cursor)?;
                for cursor in &mut self.additional_cursors {
                    let start = self.document.line_start(cursor.position.offset)?;
                    let end = self.document.line_end(start)?;
                    let mut first_non_whitespace = start;
                    while first_non_whitespace < end {
                        let next = self.document.boundary(first_non_whitespace, true)?;
                        let grapheme = self.document.text(first_non_whitespace..next)?;
                        if !grapheme.chars().next().is_some_and(char::is_whitespace) {
                            break;
                        }
                        first_non_whitespace = next;
                    }
                    cursor.position.offset = if cursor.position.offset == first_non_whitespace {
                        start
                    } else {
                        first_non_whitespace
                    };
                    cursor.position.col =
                        self.document.count_columns(start..cursor.position.offset)?;
                    cursor.goal = None;
                }
                self.normalize_additional_cursors();
            }
            EditorCommand::LineEnd => {
                self.cursor = self.document.line_end(self.cursor)?;
                self.col = self.document.count_columns(self.line_start..self.cursor)?;
                for cursor in &mut self.additional_cursors {
                    let start = self.document.line_start(cursor.position.offset)?;
                    cursor.position.offset = self.document.line_end(cursor.position.offset)?;
                    cursor.position.col =
                        self.document.count_columns(start..cursor.position.offset)?;
                    cursor.goal = None;
                }
                self.normalize_additional_cursors();
            }
            EditorCommand::Backspace => self.backspace()?,
            EditorCommand::Delete => self.delete()?,
            EditorCommand::Newline => self.insert_newline()?,
            EditorCommand::Insert(text) | EditorCommand::InsertText(text) => self.insert(&text)?,
            EditorCommand::CancelCommandLine => {
                self.command_mode = false;
                self.save_as_prompt = false;
                self.save_as_directory = None;
                self.save_as_input.clear();
                self.save_as_completion = None;
                self.save_conflict_prompt = None;
                self.quit_save_prompt = false;
                self.quit_after_save = false;
            }
            EditorCommand::ExecuteCommandLine => return self.execute_command(),
            EditorCommand::CommandInputBackspace => {
                self.active_prompt_input().backspace();
            }
            EditorCommand::CommandInputDelete => {
                self.active_prompt_input().delete();
            }
            EditorCommand::CommandInputLeft => {
                self.active_prompt_input().move_by_grapheme(false, false);
            }
            EditorCommand::CommandInputRight => {
                self.active_prompt_input().move_by_grapheme(true, false);
            }
            EditorCommand::CommandInputHome => self.active_prompt_input().home(false),
            EditorCommand::CommandInputEnd => self.active_prompt_input().end(false),
            EditorCommand::CommandInputComplete => self.complete_command_name(),
            EditorCommand::CommandHistoryPrevious => self.navigate_command_history(true),
            EditorCommand::CommandHistoryNext => self.navigate_command_history(false),
            EditorCommand::CommandInput(text) => {
                if self.active_prompt_input().insert(&text, LINE_BYTES) && self.save_as_prompt {
                    self.save_as_completion = None;
                }
            }
            EditorCommand::SetLineNumber(show) => {
                self.show_line_numbers = show;
                self.wrap.invalidate();
            }
            EditorCommand::ToggleLastKeyDisplay => {
                self.show_last_key = !self.show_last_key;
            }
            EditorCommand::SetSyntaxInfo(show) => {
                self.show_syntax_info = show;
            }
            EditorCommand::ToggleSyntaxInfo => {
                self.show_syntax_info = !self.show_syntax_info;
            }
            EditorCommand::SetWrap(enabled) => {
                self.wrap.enabled = enabled;
                self.wrap.invalidate();
                for cursor in &mut self.additional_cursors {
                    cursor.goal = None;
                }
            }
            EditorCommand::ToggleWrap => {
                self.wrap.enabled = !self.wrap.enabled;
                self.wrap.invalidate();
                for cursor in &mut self.additional_cursors {
                    cursor.goal = None;
                }
            }
            EditorCommand::SetStickyScroll(enabled) => self.sticky_scroll = enabled,
            EditorCommand::ToggleStickyScroll => self.sticky_scroll = !self.sticky_scroll,
            EditorCommand::SetSelectionStyle(style) => {
                self.settings.common.selection_style = Some(style);
            }
            EditorCommand::SetStickyScrollLines(lines) => self.sticky_scroll_lines = lines,
        }
        Ok(false)
    }
}
