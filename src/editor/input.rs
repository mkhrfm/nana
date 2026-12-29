//! Key routing and prompt input.
use super::*;

impl PickerKind {
    pub(super) fn label(&self) -> Cow<'static, str> {
        match self {
            Self::Command { .. } => Cow::Borrowed("command"),
            Self::LanguageMode => Cow::Borrowed("language-mode"),
            Self::Keybindings(mode) => Cow::Owned(format!("keybindings [{}]", mode.name())),
        }
    }
}

impl PromptPicker {
    pub(super) fn new(kind: PickerKind) -> Self {
        Self {
            kind,
            query: String::new(),
            selected: 0,
        }
    }

    pub(super) fn move_selection(&mut self, count: usize, up: bool) {
        self.selected = if up {
            self.selected.saturating_sub(1)
        } else {
            (self.selected + 1).min(count.saturating_sub(1))
        };
    }

    pub(super) fn status_prefix(&self, width: u16) -> String {
        let prefix = format!(":{} ", self.kind.label());
        if let PickerKind::Keybindings(mode) = self.kind
            && prefix.len().saturating_add(self.query.width()) >= usize::from(width)
        {
            return format!("{}: ", mode.name());
        }
        prefix
    }
}

pub(super) fn is_cancel_key(key: KeyEvent) -> bool {
    key.code == KeyCode::Esc
        || (key.code == KeyCode::Char('[') && key.modifiers.contains(KeyModifiers::CONTROL))
}

impl Editor {
    pub(super) fn active_input_field(&self) -> Option<InputField> {
        if self.error_view.is_some() {
            None
        } else if self.incremental_search.is_some() {
            Some(InputField::Search)
        } else if self.command_mode
            && self.prompt_picker.is_none()
            && !self.quit_save_prompt
            && self.save_conflict_prompt.is_none()
        {
            Some(self.command_input_field())
        } else {
            None
        }
    }

    fn command_input_field(&self) -> InputField {
        if self.save_as_prompt {
            InputField::SaveAs
        } else {
            InputField::Command
        }
    }

    pub(super) fn input_field_mut(&mut self, field: InputField) -> &mut TextInput {
        match field {
            InputField::Command => &mut self.command,
            InputField::SaveAs => &mut self.save_as_input,
            InputField::Search => {
                &mut self
                    .incremental_search
                    .as_mut()
                    .expect("active search")
                    .input
            }
        }
    }

    pub(super) fn reset_input_navigation(&mut self, field: InputField) {
        match field {
            InputField::Command => {
                self.command_name_completion = None;
                self.command_history_navigation = None;
            }
            InputField::SaveAs => self.save_as_completion = None,
            InputField::Search => self.search_history_navigation = None,
        }
    }

    pub(super) fn handle_key(&mut self, key: KeyEvent) -> io::Result<bool> {
        if let Some(view) = &mut self.error_view {
            if is_cancel_key(key) {
                self.error_view = None;
                self.command_mode = false;
            } else {
                view.scroll(key.code);
            }
            return Ok(false);
        }
        let input_field = self.active_input_field();
        let editor_mode = !self.command_mode && input_field.is_none();
        let editor_action = if editor_mode {
            self.keybindings.action(KeyMode::Editor, key)
        } else {
            None
        };
        let candidate_visible = self.completion_mode == completion_backend::Mode::OpenAiCompatible
            && editor_mode
            && self.fim_candidate.is_some();
        if candidate_visible {
            if key.code == KeyCode::Tab && !key.modifiers.contains(KeyModifiers::SHIFT)
                || key.code == KeyCode::BackTab
                || key.code == KeyCode::Tab && key.modifiers.contains(KeyModifiers::SHIFT)
            {
                self.cycle_fim_candidate(
                    key.code != KeyCode::Tab || key.modifiers.contains(KeyModifiers::SHIFT),
                );
                return Ok(false);
            }
            if key.code == KeyCode::Char('w') && key.modifiers.contains(KeyModifiers::CONTROL)
                || key.code == KeyCode::Enter
                || key.code == KeyCode::Right && key.modifiers == KeyModifiers::NONE
                || key.code == KeyCode::Char('f') && key.modifiers.contains(KeyModifiers::CONTROL)
            {
                return self.execute_editor_command(EditorCommand::AcceptFim { after: true });
            }
            if key.code == KeyCode::Left && key.modifiers == KeyModifiers::NONE
                || key.code == KeyCode::Char('b') && key.modifiers.contains(KeyModifiers::CONTROL)
            {
                return self.execute_editor_command(EditorCommand::AcceptFim { after: false });
            }
            if is_cancel_key(key) {
                self.invalidate_fim();
            } else if let Some(command) = Self::command_for_binding(KeyMode::Editor, editor_action)
                && is_cursor_movement(&command)
            {
                self.execute_editor_command(EditorCommand::AcceptFim {
                    after: !is_backward_cursor_movement(&command),
                })?;
            }
        }
        let is_completion_key = editor_mode
            && key.code == KeyCode::Char('w')
            && key.modifiers.contains(KeyModifiers::CONTROL);
        if self.completion_mode == completion_backend::Mode::OpenAiCompatible && !is_completion_key
        {
            self.invalidate_fim();
        }
        if input_field == Some(InputField::Search) {
            let selecting = key.modifiers.contains(KeyModifiers::SHIFT);
            match self.keybindings.action(KeyMode::Search, key) {
                Some(KeyAction::MoveLeft) => self.move_incremental_search_cursor(false, selecting),
                Some(KeyAction::MoveRight) => self.move_incremental_search_cursor(true, selecting),
                Some(KeyAction::LineHome) => {
                    if let Some(search) = &mut self.incremental_search {
                        search.input.home(selecting);
                    }
                    self.search_history_navigation = None;
                }
                Some(KeyAction::LineEnd) => {
                    if let Some(search) = &mut self.incremental_search {
                        search.input.end(selecting);
                    }
                    self.search_history_navigation = None;
                }
                Some(KeyAction::Backspace) => self.edit_incremental_search(KeyCode::Backspace)?,
                Some(KeyAction::Delete) => self.edit_incremental_search(KeyCode::Delete)?,
                Some(KeyAction::NextMatch) => self.navigate_incremental_search(true)?,
                Some(KeyAction::PreviousMatch) => self.navigate_incremental_search(false)?,
                Some(KeyAction::HistoryPrevious) => self.navigate_search_history(true)?,
                Some(KeyAction::HistoryNext) => self.navigate_search_history(false)?,
                Some(KeyAction::CycleSearchMode) => self.cycle_incremental_search_mode()?,
                Some(KeyAction::Copy) => {
                    self.execute_editor_command(EditorCommand::Copy)?;
                }
                Some(KeyAction::ClipboardCopy) => {
                    self.execute_editor_command(EditorCommand::ClipboardCopy)?;
                }
                Some(KeyAction::Cut) => {
                    self.execute_editor_command(EditorCommand::InputCut)?;
                }
                Some(KeyAction::ClipboardCut) => {
                    self.execute_editor_command(EditorCommand::InputClipboardCut)?;
                }
                Some(KeyAction::Paste) => {
                    self.execute_editor_command(EditorCommand::InputPaste)?;
                }
                Some(KeyAction::ClipboardPaste) => {
                    self.execute_editor_command(EditorCommand::InputClipboardPaste)?;
                }
                Some(KeyAction::Alias(index)) => {
                    self.cancel_incremental_search()?;
                    if let Some(command) = self.resolve_key_alias(index) {
                        self.execute_editor_command(command)?;
                    }
                }
                Some(KeyAction::Cancel) => self.cancel_incremental_search()?,
                Some(KeyAction::Accept) => self.finish_incremental_search()?,
                _ if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                    && matches!(key.code, KeyCode::Char(_)) =>
                {
                    self.edit_incremental_search(key.code)?;
                }
                _ => {}
            }
            return Ok(false);
        }
        if self.command_mode {
            if let Some(picker) = self.prompt_picker.take() {
                return self.handle_picker_key(picker, key);
            }
            if self.quit_save_prompt {
                if self.handle_prompt_copy(key)? {
                    return Ok(false);
                }
                match key.code {
                    KeyCode::Char('y') | KeyCode::Char('Y') => {
                        self.quit_save_prompt = false;
                        self.quit_after_save = true;
                        return self.execute_editor_command(EditorCommand::Save);
                    }
                    KeyCode::Char('n') | KeyCode::Char('N') => {
                        self.quit_save_prompt = false;
                        self.command_mode = false;
                        return Ok(true);
                    }
                    _ if is_cancel_key(key) => {
                        self.quit_save_prompt = false;
                        self.command_mode = false;
                        self.quit_after_save = false;
                        return Ok(false);
                    }
                    _ => return Ok(false),
                }
            }
            if let Some(change) = self.save_conflict_prompt {
                if self.handle_prompt_copy(key)? {
                    return Ok(false);
                }
                if self.read_only {
                    self.save_conflict_prompt = None;
                    self.command_mode = false;
                    self.command_error = Some((
                        "Cannot save in read-only mode".into(),
                        Instant::now() + COMMAND_ERROR_DURATION,
                    ));
                    return Ok(false);
                }
                match key.code {
                    KeyCode::Char(choice)
                        if match choice.to_ascii_lowercase() {
                            'o' => change.kind != ExternalChange::Deleted,
                            'r' => change.kind == ExternalChange::Deleted,
                            _ => false,
                        } =>
                    {
                        self.save_conflict_prompt = None;
                        self.command_mode = false;
                        match self.document.save_confirmed(change) {
                            Ok(()) => self.finish_save(),
                            Err(error) => {
                                if error.kind() == io::ErrorKind::AlreadyExists {
                                    self.save_conflict_prompt =
                                        self.document.external_change().ok().flatten();
                                }
                                self.command_mode = self.save_conflict_prompt.is_some();
                                if !self.command_mode {
                                    self.report_save_error(error);
                                }
                            }
                        }
                        return Ok(false);
                    }
                    KeyCode::Char('a') | KeyCode::Char('A') => {
                        self.begin_conflict_save_as();
                        return Ok(false);
                    }
                    _ if is_cancel_key(key) => {
                        self.save_conflict_prompt = None;
                        self.command_mode = false;
                        self.save_as_directory = None;
                        self.quit_after_save = false;
                        return Ok(false);
                    }
                    _ => return Ok(false),
                }
            }
            let input_mode = match input_field {
                Some(InputField::Command) => KeyMode::Command,
                Some(InputField::SaveAs) => KeyMode::SaveAs,
                _ => return Ok(false),
            };
            if key.code != KeyCode::Tab {
                self.command_name_completion = None;
                self.save_as_completion = None;
            }
            let action = self.keybindings.action(input_mode, key);
            let selecting = key.modifiers.contains(KeyModifiers::SHIFT);
            if selecting && matches!(action, Some(KeyAction::MoveLeft | KeyAction::MoveRight)) {
                self.active_prompt_input()
                    .move_by_grapheme(action == Some(KeyAction::MoveRight), true);
                if input_mode == KeyMode::Command {
                    self.command_history_navigation = None;
                }
                return Ok(false);
            }
            if selecting && matches!(action, Some(KeyAction::LineHome | KeyAction::LineEnd)) {
                if action == Some(KeyAction::LineHome) {
                    self.active_prompt_input().home(true);
                } else {
                    self.active_prompt_input().end(true);
                }
                if input_mode == KeyMode::Command {
                    self.command_history_navigation = None;
                }
                return Ok(false);
            }
            if let Some(command) = self.resolve_key_command(input_mode, action, key) {
                let history_navigation = matches!(
                    command,
                    EditorCommand::CommandHistoryPrevious | EditorCommand::CommandHistoryNext
                );
                if input_mode == KeyMode::SaveAs && history_navigation {
                    return Ok(false);
                }
                if !history_navigation && input_mode == KeyMode::Command {
                    self.command_history_navigation = None;
                }
                return self.execute_editor_command(command);
            }
            return Ok(false);
        }
        if (!self.additional_cursors.is_empty() || self.rectangular_selection) && is_cancel_key(key)
        {
            self.additional_cursors.clear();
            self.selection = None;
            self.rectangular_selection = false;
            self.mouse_drag = None;
            self.last_edit_group = None;
            self.command_error = None;
            return Ok(false);
        }
        let command = self.resolve_key_command(KeyMode::Editor, editor_action, key);
        if !self.additional_cursors.is_empty()
            && command
                .as_ref()
                .is_some_and(|command| !Self::multi_cursor_supported(command))
        {
            return self.execute_editor_command(command.unwrap());
        }
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        if !control && !matches!(command, Some(EditorCommand::NextCompletion)) {
            self.completion = None;
        }
        let movement = command
            .as_ref()
            .filter(|command| is_cursor_movement(command));
        let typing =
            matches!(key.code, KeyCode::Char(_)) && !key.modifiers.contains(KeyModifiers::ALT);
        let selection = if movement.is_some() && key.modifiers.contains(KeyModifiers::SHIFT) {
            SelectionAction::Extend
        } else if let Some(movement) = movement
            && (control || !typing)
        {
            if control {
                self.completion = None;
            }
            SelectionAction::MoveFromEdge {
                backward: is_backward_cursor_movement(movement),
            }
        } else if control
            || typing
            || matches!(
                command,
                Some(
                    EditorCommand::OpenCommandLine
                        | EditorCommand::SetMark
                        | EditorCommand::GotoMark
                        | EditorCommand::SelectToMark
                        | EditorCommand::ExchangePointAndMark
                        | EditorCommand::ShowKeybindings
                        | EditorCommand::ShowLastError
                        | EditorCommand::Indent
                        | EditorCommand::Unindent
                        | EditorCommand::Insert(_)
                        | EditorCommand::InsertText(_)
                        | EditorCommand::Backspace
                        | EditorCommand::Delete
                        | EditorCommand::Newline
                        | EditorCommand::Copy
                        | EditorCommand::CopyDocument
                        | EditorCommand::Cut
                        | EditorCommand::Paste
                        | EditorCommand::ClipboardCopy
                        | EditorCommand::ClipboardCut
                        | EditorCommand::ClipboardPaste
                        | EditorCommand::TerminalPaste(_)
                )
            )
        {
            SelectionAction::Preserve
        } else {
            SelectionAction::Clear
        };
        if let Some(command) = command {
            return self.execute_with_selection(command, selection);
        }
        self.apply_selection_action(selection)?;
        Ok(false)
    }

    pub(super) fn active_prompt_input(&mut self) -> &mut TextInput {
        self.input_field_mut(self.command_input_field())
    }

    pub(super) fn active_prompt_input_ref(&self) -> &TextInput {
        if self.save_as_prompt {
            &self.save_as_input
        } else {
            &self.command
        }
    }

    pub(super) fn handle_prompt_copy(&mut self, key: KeyEvent) -> io::Result<bool> {
        let action = self.keybindings.action(KeyMode::Command, key);
        if matches!(action, Some(KeyAction::Copy | KeyAction::ClipboardCopy)) {
            let command = Self::command_for_binding(KeyMode::Command, action)
                .expect("copy binding resolves to a command");
            self.execute_editor_command(command)?;
            return Ok(true);
        }
        Ok(false)
    }

    pub(super) fn input_selection_text(&self) -> Option<String> {
        if let Some(search) = &self.incremental_search
            && let Some((start, end)) = search.input.selection()
        {
            return Some(search.input.as_str()[start..end].to_owned());
        }
        if self.command_mode
            && let Some((start, end)) = self.active_prompt_input_ref().selection()
        {
            return Some(self.active_prompt_input_ref().as_str()[start..end].to_owned());
        }
        None
    }

    pub(super) fn copy_input_selection(&mut self, text: &str) -> io::Result<()> {
        let mut file = scratch()?;
        file.write_all(text.as_bytes())?;
        self.clipboard = file;
        Ok(())
    }

    pub(super) fn cut_input_selection(&mut self, system: bool) -> io::Result<()> {
        let (search, range) = if let Some(search) = &self.incremental_search {
            (true, search.input.selection())
        } else if self.command_mode {
            (false, self.active_prompt_input_ref().selection())
        } else {
            return Ok(());
        };
        let Some((start, end)) = range else {
            return Ok(());
        };
        let text = if search {
            let input = &self.incremental_search.as_ref().unwrap().input;
            input.as_str()[start..end].to_owned()
        } else {
            self.active_prompt_input_ref().as_str()[start..end].to_owned()
        };
        let mut file = scratch()?;
        file.write_all(text.as_bytes())?;
        if system {
            self.write_clipboard(file)?;
        } else {
            self.clipboard = file;
        }
        if search {
            self.incremental_search
                .as_mut()
                .unwrap()
                .input
                .replace_range(start, end, "");
            self.search_history_navigation = None;
            self.update_incremental_search()?;
        } else {
            self.active_prompt_input().replace_range(start, end, "");
            if self.save_as_prompt {
                self.save_as_completion = None;
            } else {
                self.command_history_navigation = None;
            }
        }
        Ok(())
    }

    pub(super) fn paste_input_selection(&mut self, system: bool) -> io::Result<()> {
        let Some(field) = self.active_input_field() else {
            return Ok(());
        };
        let text = if system {
            clipboard::paste()?
        } else {
            let mut file = self.clipboard.try_clone()?;
            file.rewind()?;
            let mut bytes = Vec::new();
            file.take((LINE_BYTES + 1) as u64).read_to_end(&mut bytes)?;
            let end = bytes
                .iter()
                .position(|byte| matches!(byte, b'\n' | b'\r'))
                .unwrap_or(bytes.len());
            bytes.truncate(end);
            String::from_utf8(bytes)
                .map_err(|_| io::Error::other("clipboard: invalid UTF-8 or input line too long"))?
        };
        let line = text.split(['\r', '\n']).next().unwrap_or_default();
        self.insert_prompt_text(field, line)
    }

    pub(super) fn paste_terminal_input(&mut self, field: InputField, text: &str) -> io::Result<()> {
        clipboard::validate(text)?;
        let line = text.split(['\r', '\n']).next().unwrap_or_default();
        if line.len() != text.len() {
            match field {
                InputField::Command => {
                    return Err(io::Error::other(
                        "clipboard: multiline command input rejected",
                    ));
                }
                InputField::SaveAs => {
                    return Err(io::Error::other("clipboard: multiline filename rejected"));
                }
                InputField::Search => {}
            }
        }
        self.insert_prompt_text(field, line)
    }

    fn insert_prompt_text(&mut self, field: InputField, text: &str) -> io::Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        if !self.input_field_mut(field).insert(text, LINE_BYTES) {
            return Err(io::Error::other(match field {
                InputField::Command => "clipboard: command input limit exceeded",
                _ => "clipboard: input line limit exceeded",
            }));
        }
        self.reset_input_navigation(field);
        if field == InputField::Search {
            self.update_incremental_search()?;
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn command_line_command_for_key(key: KeyEvent) -> Option<EditorCommand> {
        let bindings = Keybindings::default();
        let action = bindings.action(KeyMode::Command, key);
        Self::command_for_key_action(KeyMode::Command, action, key)
    }

    #[cfg(test)]
    pub(super) fn command_for_key(key: KeyEvent) -> Option<EditorCommand> {
        let bindings = Keybindings::default();
        let action = bindings.action(KeyMode::Editor, key);
        Self::command_for_key_action(KeyMode::Editor, action, key)
    }

    fn resolve_key_alias(&mut self, index: usize) -> Option<EditorCommand> {
        let text = self.keybindings.alias_command(index)?;
        match parse_command_line_with_aliases(
            text,
            self.show_line_numbers,
            self.keybindings.aliases(),
            0,
        ) {
            Ok(command) => Some(command),
            Err(error) => {
                self.command_error = Some((error, Instant::now() + COMMAND_ERROR_DURATION));
                None
            }
        }
    }

    fn resolve_key_command(
        &mut self,
        mode: KeyMode,
        action: Option<KeyAction>,
        key: KeyEvent,
    ) -> Option<EditorCommand> {
        match action {
            Some(KeyAction::Alias(index)) => self.resolve_key_alias(index),
            _ => Self::command_for_key_action(mode, action, key),
        }
    }

    fn command_for_key_action(
        mode: KeyMode,
        action: Option<KeyAction>,
        key: KeyEvent,
    ) -> Option<EditorCommand> {
        Self::command_for_binding(mode, action).or_else(|| {
            if key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
            {
                return None;
            }
            let KeyCode::Char(ch) = key.code else {
                return None;
            };
            match mode {
                KeyMode::Editor => Some(EditorCommand::Insert(ch.to_string())),
                KeyMode::Command | KeyMode::SaveAs => {
                    Some(EditorCommand::CommandInput(ch.to_string()))
                }
                KeyMode::Search => None,
            }
        })
    }

    pub(super) fn command_for_binding(
        mode: KeyMode,
        action: Option<KeyAction>,
    ) -> Option<EditorCommand> {
        Some(match (mode, action?) {
            (_, KeyAction::Quit) => EditorCommand::Quit,
            (_, KeyAction::Save) => EditorCommand::Save,
            (_, KeyAction::Undo) => EditorCommand::Undo,
            (_, KeyAction::Redo) => EditorCommand::Redo,
            (_, KeyAction::OpenCommand) => EditorCommand::OpenCommandLine,
            (_, KeyAction::StartSearch) => EditorCommand::StartSearch,
            (_, KeyAction::Copy) => EditorCommand::Copy,
            (_, KeyAction::ClipboardCopy) => EditorCommand::ClipboardCopy,
            (KeyMode::Editor, KeyAction::ClipboardCut) => EditorCommand::ClipboardCut,
            (KeyMode::Editor, KeyAction::ClipboardPaste) => EditorCommand::ClipboardPaste,
            (KeyMode::Command | KeyMode::Search | KeyMode::SaveAs, KeyAction::Cut) => {
                EditorCommand::InputCut
            }
            (KeyMode::Command | KeyMode::Search | KeyMode::SaveAs, KeyAction::Paste) => {
                EditorCommand::InputPaste
            }
            (KeyMode::Command | KeyMode::Search | KeyMode::SaveAs, KeyAction::ClipboardCut) => {
                EditorCommand::InputClipboardCut
            }
            (KeyMode::Command | KeyMode::Search | KeyMode::SaveAs, KeyAction::ClipboardPaste) => {
                EditorCommand::InputClipboardPaste
            }
            (KeyMode::Editor, KeyAction::Cancel) => EditorCommand::CancelCommandLine,
            (KeyMode::Editor, KeyAction::MoveLeft) => EditorCommand::MoveLeft,
            (KeyMode::Editor, KeyAction::MoveRight) => EditorCommand::MoveRight,
            (KeyMode::Editor, KeyAction::MoveUp) => EditorCommand::MoveUp,
            (KeyMode::Editor, KeyAction::MoveDown) => EditorCommand::MoveDown,
            (_, KeyAction::PageUp) => EditorCommand::PageUp,
            (_, KeyAction::PageDown) => EditorCommand::PageDown,
            (KeyMode::Editor, KeyAction::LineHome) => EditorCommand::LineHome,
            (KeyMode::Editor, KeyAction::LineEnd) => EditorCommand::LineEnd,
            (KeyMode::Editor, KeyAction::FileStart) => EditorCommand::FileStart,
            (KeyMode::Editor, KeyAction::FileEnd) => EditorCommand::FileEnd,
            (KeyMode::Editor, KeyAction::Indent) => EditorCommand::Indent,
            (KeyMode::Editor, KeyAction::Unindent) => EditorCommand::Unindent,
            (KeyMode::Editor, KeyAction::Backspace) => EditorCommand::Backspace,
            (KeyMode::Editor, KeyAction::Delete) => EditorCommand::Delete,
            (KeyMode::Editor, KeyAction::Newline) => EditorCommand::Newline,
            (KeyMode::Editor, KeyAction::Cut) => EditorCommand::Cut,
            (KeyMode::Editor, KeyAction::CutToLineEnd) => EditorCommand::CutToLineEnd,
            (KeyMode::Editor, KeyAction::Paste) => EditorCommand::Paste,
            (KeyMode::Editor, KeyAction::ToggleComment) => EditorCommand::ToggleComment,
            (KeyMode::Editor, KeyAction::Complete) => EditorCommand::NextCompletion,
            (KeyMode::Command, KeyAction::Execute) => EditorCommand::ExecuteCommandLine,
            (KeyMode::Command, KeyAction::Cancel) => EditorCommand::CancelCommandLine,
            (KeyMode::Command, KeyAction::MoveLeft) => EditorCommand::CommandInputLeft,
            (KeyMode::Command, KeyAction::MoveRight) => EditorCommand::CommandInputRight,
            (KeyMode::Command, KeyAction::LineHome) => EditorCommand::CommandInputHome,
            (KeyMode::Command, KeyAction::LineEnd) => EditorCommand::CommandInputEnd,
            (KeyMode::Command, KeyAction::Backspace) => EditorCommand::CommandInputBackspace,
            (KeyMode::Command, KeyAction::Delete) => EditorCommand::CommandInputDelete,
            (KeyMode::Command, KeyAction::Complete) => EditorCommand::CommandInputComplete,
            (KeyMode::Command, KeyAction::HistoryPrevious) => EditorCommand::CommandHistoryPrevious,
            (KeyMode::Command, KeyAction::HistoryNext) => EditorCommand::CommandHistoryNext,
            (KeyMode::SaveAs, KeyAction::Execute) => EditorCommand::ExecuteCommandLine,
            (KeyMode::SaveAs, KeyAction::Cancel) => EditorCommand::CancelCommandLine,
            (KeyMode::SaveAs, KeyAction::MoveLeft) => EditorCommand::CommandInputLeft,
            (KeyMode::SaveAs, KeyAction::MoveRight) => EditorCommand::CommandInputRight,
            (KeyMode::SaveAs, KeyAction::LineHome) => EditorCommand::CommandInputHome,
            (KeyMode::SaveAs, KeyAction::LineEnd) => EditorCommand::CommandInputEnd,
            (KeyMode::SaveAs, KeyAction::Backspace) => EditorCommand::CommandInputBackspace,
            (KeyMode::SaveAs, KeyAction::Delete) => EditorCommand::CommandInputDelete,
            (KeyMode::SaveAs, KeyAction::Complete) => EditorCommand::CommandInputComplete,
            _ => return None,
        })
    }

    fn command_picker_shortcuts(&self) -> HashMap<String, Vec<String>> {
        let mut shortcuts = HashMap::new();
        let mut bindings = Vec::new();
        for (action, keys) in self.keybindings.assigned_keys(KeyMode::Editor) {
            if let KeyAction::Alias(index) = action {
                if let Some((name, _)) = self.keybindings.aliases().get(index) {
                    shortcuts.insert(name.clone(), keys);
                }
            } else if let Some(command) = Self::command_for_binding(KeyMode::Editor, Some(action)) {
                let command = match command {
                    // Editor-mode Copy uses the document selection, just like `copy`.
                    EditorCommand::Copy => EditorCommand::CopyDocument,
                    command => command,
                };
                bindings.push((command, keys));
            }
        }

        for definition in COMMAND_DEFINITIONS {
            let Ok(command) = parse_command_line(definition.name, self.show_line_numbers) else {
                continue;
            };
            let mut keys: Vec<_> = bindings
                .iter()
                .filter(|(bound, _)| *bound == command)
                .flat_map(|(_, keys)| keys.iter().cloned())
                .collect();
            if !keys.is_empty() {
                keys.sort_unstable();
                shortcuts.insert(definition.name.to_owned(), keys);
            }
        }
        shortcuts
    }

    pub(super) fn picker_items<'a>(&'a self, picker: &'a PromptPicker) -> Vec<PickerItem<'a>> {
        match &picker.kind {
            PickerKind::Command { shortcuts } => {
                let query = picker.query.to_ascii_lowercase();
                let mut names: Vec<_> = self
                    .command_names()
                    .filter(|name| name.to_ascii_lowercase().contains(&query))
                    .collect();
                names.sort_unstable();
                names.dedup();
                names
                    .into_iter()
                    .map(|name| PickerItem::Command {
                        name,
                        keys: shortcuts.get(name).map_or(&[], Vec::as_slice),
                    })
                    .collect()
            }
            PickerKind::LanguageMode => matching_language_modes(&picker.query)
                .into_iter()
                .map(PickerItem::LanguageMode)
                .collect(),
            PickerKind::Keybindings(mode) => self
                .keybindings
                .matching_rows(*mode, &picker.query)
                .into_iter()
                .map(PickerItem::Keybinding)
                .collect(),
        }
    }

    fn handle_picker_key(&mut self, mut picker: PromptPicker, key: KeyEvent) -> io::Result<bool> {
        if is_cancel_key(key) {
            self.command_mode = false;
            self.command.clear();
            return Ok(false);
        }

        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Enter if !matches!(picker.kind, PickerKind::Keybindings(_)) => {
                if let Some(item) = self.picker_items(&picker).into_iter().nth(picker.selected) {
                    match item {
                        PickerItem::Command { name, .. } => {
                            self.command.set_text(format!("{name} "));
                        }
                        PickerItem::LanguageMode(mode) => {
                            self.command_mode = false;
                            self.command.clear();
                            return self
                                .execute_editor_command(EditorCommand::SetLanguageMode(mode));
                        }
                        PickerItem::Keybinding(_) => unreachable!("keybindings are read-only"),
                    }
                    return Ok(false);
                }
            }
            KeyCode::Tab | KeyCode::Char('\t') | KeyCode::BackTab
                if matches!(picker.kind, PickerKind::Keybindings(_)) =>
            {
                if let PickerKind::Keybindings(mode) = picker.kind
                    && (key.modifiers - KeyModifiers::SHIFT).is_empty()
                {
                    let reverse =
                        key.code == KeyCode::BackTab || key.modifiers.contains(KeyModifiers::SHIFT);
                    picker.kind = PickerKind::Keybindings(mode.cycle(reverse));
                    picker.selected = 0;
                }
            }
            KeyCode::Up | KeyCode::Down => {
                picker.move_selection(self.picker_items(&picker).len(), key.code == KeyCode::Up);
            }
            KeyCode::Char('p' | 'n') if control => {
                picker.move_selection(
                    self.picker_items(&picker).len(),
                    key.code == KeyCode::Char('p'),
                );
            }
            KeyCode::Backspace => {
                picker.query.pop();
                picker.selected = 0;
            }
            KeyCode::Char('u') if control => {
                picker.query.clear();
                picker.selected = 0;
            }
            KeyCode::Char(character) if !control && !key.modifiers.contains(KeyModifiers::ALT) => {
                picker.query.push(character);
                picker.selected = 0;
            }
            _ => {}
        }
        self.prompt_picker = Some(picker);
        Ok(false)
    }

    pub(super) fn execute_command(&mut self) -> io::Result<bool> {
        if self.save_as_prompt {
            let name = self.save_as_input.as_str().to_owned();
            match self.save_as(&name) {
                Ok(()) => {
                    self.command_mode = false;
                    self.save_as_prompt = false;
                    self.save_as_directory = None;
                    self.command.clear();
                    self.save_as_input.clear();
                    self.command.set_cursor(0, false);
                }
                Err(error) => {
                    self.quit_after_save = false;
                    self.command_error =
                        Some((error.to_string(), Instant::now() + COMMAND_ERROR_DURATION));
                    self.command_mode = false;
                    self.save_as_prompt = false;
                    self.save_as_directory = None;
                    self.command.clear();
                    self.save_as_input.clear();
                    self.command.set_cursor(0, false);
                }
            }
            return Ok(false);
        }
        self.reset_input_navigation(InputField::Command);
        if self.command.trim().is_empty() {
            self.command.clear();
            self.prompt_picker = Some(PromptPicker::new(PickerKind::Command {
                shortcuts: self.command_picker_shortcuts(),
            }));
            return Ok(false);
        }
        if self.command_history.len() == COMMAND_HISTORY_LIMIT {
            self.command_history.remove(0);
        }
        self.command_history.push(self.command.to_string());
        if self.command.trim() == "language-mode" {
            if self.macro_recording {
                self.command_error = Some((
                    "This operation cannot be recorded".into(),
                    Instant::now() + COMMAND_ERROR_DURATION,
                ));
                self.command_mode = false;
                self.command.clear();
                self.command.set_cursor(0, false);
                return Ok(false);
            }
            self.prompt_picker = Some(PromptPicker::new(PickerKind::LanguageMode));
            self.command.clear();
            self.command.set_cursor(0, false);
            return Ok(false);
        }
        let command = parse_command_line_with_aliases(
            &self.command,
            self.show_line_numbers,
            self.keybindings.aliases(),
            0,
        );
        self.command_mode = false;
        self.command.clear();
        match command {
            Ok(command) => {
                if self.macro_recording
                    && !self.macro_supported(&command)
                    && !matches!(
                        command,
                        EditorCommand::MacroStop | EditorCommand::Save | EditorCommand::Quit
                    )
                {
                    self.command_error = Some((
                        "This operation cannot be recorded".into(),
                        Instant::now() + COMMAND_ERROR_DURATION,
                    ));
                } else {
                    self.command_depth -= 1;
                    let result = self.execute_editor_command(command);
                    self.command_depth += 1;
                    return result;
                }
            }
            Err(message) => {
                self.command_error = Some((message, Instant::now() + COMMAND_ERROR_DURATION));
            }
        }
        Ok(false)
    }
    pub(super) fn navigate_command_history(&mut self, previous: bool) {
        if self.command_history.is_empty() {
            return;
        }
        if self.command_history_navigation.is_none() {
            if !previous {
                return;
            }
            self.command_history_navigation = Some(CommandHistoryNavigation {
                draft: self.command.to_string(),
                index: self.command_history.len(),
            });
        }
        let navigation = self
            .command_history_navigation
            .as_mut()
            .expect("history navigation initialized");
        if previous {
            navigation.index = navigation.index.saturating_sub(1);
            self.command
                .set_text(self.command_history[navigation.index].clone());
        } else if navigation.index + 1 < self.command_history.len() {
            navigation.index += 1;
            self.command
                .set_text(self.command_history[navigation.index].clone());
        } else {
            self.command.set_text(navigation.draft.clone());
            self.command_history_navigation = None;
        }
        self.command.end(false);
    }
    fn command_names(&self) -> impl Iterator<Item = &str> {
        COMMAND_DEFINITIONS
            .iter()
            .map(|definition| definition.name)
            .chain(std::iter::once("replace"))
            .chain(std::iter::once("replace-regex"))
            .chain(std::iter::once("macro-play"))
            .chain(
                self.keybindings
                    .aliases()
                    .iter()
                    .map(|(name, _)| name.as_str()),
            )
    }

    pub(super) fn complete_command_name(&mut self) {
        if self.save_as_prompt {
            self.complete_save_as_name();
            return;
        }
        self.command.clear_selection();
        if self.command[..self.command.cursor()]
            .chars()
            .any(char::is_whitespace)
        {
            return;
        }
        let word_end = self.command[self.command.cursor()..]
            .find(char::is_whitespace)
            .map_or(self.command.len(), |offset| self.command.cursor() + offset);
        if self.command.cursor() != word_end || self.command.cursor() == 0 {
            return;
        }
        let typed = &self.command[..self.command.cursor()];
        if let Some(completion) = self.command_name_completion.as_mut()
            && completion.current == typed
        {
            let selected = completion
                .selected
                .map_or(0, |selected| (selected + 1) % completion.candidates.len());
            let candidate = completion.candidates[selected].clone();
            self.command.replace_range(0, word_end, &candidate);
            self.command.set_cursor(candidate.len(), false);
            completion.current = candidate;
            completion.selected = Some(selected);
            return;
        }
        let names: Vec<_> = self
            .command_names()
            .filter(|name| name.starts_with(typed))
            .collect();
        let unique_candidate = names.len() == 1;
        let Some(first) = names.first() else {
            return;
        };
        let candidates = names
            .iter()
            .map(|name| (*name).to_owned())
            .collect::<Vec<_>>();
        let mut completed = first.to_string();
        for name in names.iter().skip(1) {
            let shared = completed
                .chars()
                .zip(name.chars())
                .take_while(|(left, right)| left == right)
                .map(|(ch, _)| ch.len_utf8())
                .sum::<usize>();
            completed.truncate(shared);
        }
        let mut selected = None;
        if names.len() > 1 {
            if completed.len() == typed.len() {
                completed = first.to_string();
                selected = Some(0);
            }
            self.command_name_completion = Some(CommandNameCompletion {
                candidates,
                current: completed.clone(),
                selected,
            });
        } else {
            self.command_name_completion = None;
        }
        if unique_candidate && word_end == self.command.len() {
            completed.push(' ');
        }
        self.command.replace_range(0, word_end, &completed);
        self.command.set_cursor(completed.len(), false);
    }

    pub(super) fn complete_save_as_name(&mut self) {
        let input = &self.save_as_input;
        if input.cursor() != input.len() || input.as_str().contains(['/', '\\']) {
            self.save_as_completion = None;
            return;
        }
        let typed = input.as_str().to_owned();
        if let Some(completion) = self.save_as_completion.as_mut()
            && completion.current == typed
            && !completion.candidates.is_empty()
        {
            let selected = completion
                .selected
                .map_or(0, |index| (index + 1) % completion.candidates.len());
            let candidate = completion.candidates[selected].clone();
            self.save_as_input.set_text(candidate.clone());
            completion.current = candidate;
            completion.selected = Some(selected);
            return;
        }
        let directory = self
            .save_as_directory
            .as_deref()
            .unwrap_or(&self.save_directory);
        let mut names = match fs::read_dir(directory) {
            Ok(entries) => entries
                .filter_map(Result::ok)
                .filter_map(|entry| {
                    let is_file = entry.file_type().ok()?.is_file();
                    let name = entry.file_name().into_string().ok()?;
                    (is_file && name.starts_with(&typed)).then_some(name)
                })
                .collect::<Vec<_>>(),
            Err(error) => {
                self.command_error = Some((
                    format!("Cannot list save directory: {error}"),
                    Instant::now() + COMMAND_ERROR_DURATION,
                ));
                return;
            }
        };
        names.sort();
        let Some(first) = names.first().cloned() else {
            self.save_as_completion = None;
            return;
        };
        self.save_as_input.set_text(first.clone());
        self.save_as_completion = Some(CommandNameCompletion {
            candidates: names,
            current: first,
            selected: Some(0),
        });
    }
}
