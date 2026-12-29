//! Terminal guards, event tracing, and the event loop.
use super::*;

fn poll_event(timeout: Duration) -> io::Result<bool> {
    match event::poll(timeout) {
        Err(error) if error.kind() == io::ErrorKind::Interrupted => Ok(false),
        result => result,
    }
}

fn read_event() -> io::Result<Option<Event>> {
    match event::read() {
        Ok(event) => Ok(Some(event)),
        Err(error) if error.kind() == io::ErrorKind::Interrupted => Ok(None),
        Err(error) => Err(error),
    }
}

struct MouseCaptureGuard;

impl MouseCaptureGuard {
    fn enable() -> io::Result<Self> {
        execute!(io::stdout(), event::EnableMouseCapture)?;
        Ok(Self)
    }
}

impl Drop for MouseCaptureGuard {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), event::DisableMouseCapture);
    }
}

#[cfg(unix)]
struct BracketedPasteGuard;

#[cfg(unix)]
impl BracketedPasteGuard {
    fn enable() -> io::Result<Self> {
        execute!(io::stdout(), event::EnableBracketedPaste)?;
        Ok(Self)
    }
}

#[cfg(unix)]
impl Drop for BracketedPasteGuard {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), event::DisableBracketedPaste);
    }
}

pub(super) struct KeyTrace {
    file: File,
}

impl KeyTrace {
    pub(super) fn from_env() -> io::Result<Option<Self>> {
        let Some(path) = std::env::var_os("NANA_KEY_LOG") else {
            return Ok(None);
        };
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(path)?;
        writeln!(
            file,
            "terminal: TERM={:?} TERM_PROGRAM={:?} COLORTERM={:?}",
            std::env::var_os("TERM"),
            std::env::var_os("TERM_PROGRAM"),
            std::env::var_os("COLORTERM")
        )?;
        file.flush()?;
        Ok(Some(Self { file }))
    }

    fn record(&mut self, key: KeyEvent) -> io::Result<()> {
        writeln!(
            self.file,
            "{:?} code={:?} modifiers={:?} kind={:?} state={:?}",
            std::time::SystemTime::now(),
            key.code,
            key.modifiers,
            key.kind,
            key.state
        )?;
        self.file.flush()?;
        Ok(())
    }

    fn record_mouse(&mut self, mouse: MouseEvent) -> io::Result<()> {
        writeln!(
            self.file,
            "{:?} mouse kind={:?} column={} row={} modifiers={:?}",
            std::time::SystemTime::now(),
            mouse.kind,
            mouse.column,
            mouse.row,
            mouse.modifiers
        )?;
        self.file.flush()?;
        Ok(())
    }
}

impl Editor {
    pub(super) fn reject_terminal_paste(&mut self) {
        self.command_error = Some((
            "terminal paste: 8 MiB limit exceeded".to_owned(),
            Instant::now() + COMMAND_ERROR_DURATION,
        ));
    }

    pub(crate) fn run(
        &mut self,
        terminal: &mut ratatui::DefaultTerminal,
        termination_requested: &std::sync::atomic::AtomicBool,
    ) -> io::Result<()> {
        let _mouse_capture = MouseCaptureGuard::enable()?;
        #[cfg(unix)]
        let _bracketed_paste = BracketedPasteGuard::enable()?;
        let mut redraw = true;
        let mut terminal_size = terminal.size()?;
        loop {
            if termination_requested.load(std::sync::atomic::Ordering::Relaxed) {
                if self.dirty && !self.read_only {
                    let save_path = if self.untitled {
                        self.save_directory.join("nana")
                    } else {
                        self.path.clone()
                    };
                    self.document.save_emergency(&save_path)?;
                }
                return Ok(());
            }
            if self.poll_fim_result()? {
                redraw = true;
            }
            if redraw {
                let mut rendered = Ok(());
                terminal.draw(|frame| rendered = self.draw(frame))?;
                rendered?;
                terminal_size = terminal.size()?;
                redraw = false;
            }
            // Some PTYs do not deliver SIGWINCH. Detect changed dimensions without
            // rebuilding the document layout during idle polling.
            if terminal.size()? != terminal_size {
                redraw = true;
                continue;
            }
            if self.replacement.is_some() {
                self.advance_replacement()?;
                if poll_event(Duration::from_millis(1))?
                    && let Some(input) = read_event()?
                {
                    self.deferred_events.push_back(input);
                }
                redraw = true;
                continue;
            }
            let poll_interval = if self.syntax_replay_pending { 5 } else { 100 };
            if self.deferred_events.is_empty() && !poll_event(Duration::from_millis(poll_interval))?
            {
                if self.document.totals_pending()
                    && self.document.advance_totals(self.line_start)?
                {
                    redraw = true;
                }
                if self
                    .command_error
                    .as_ref()
                    .is_some_and(|(_, expires)| Instant::now() >= *expires)
                {
                    self.command_error = None;
                    redraw = true;
                }
                if self
                    .command_notice
                    .as_ref()
                    .is_some_and(|(_, expires)| Instant::now() >= *expires)
                {
                    self.command_notice = None;
                    redraw = true;
                }
                if self.poll_fim_result()? {
                    redraw = true;
                }
                if self.pending_fim.is_some() {
                    redraw = true;
                }
                if self.syntax_replay_pending {
                    redraw = true;
                }
                continue;
            }
            if terminal.size()? != terminal_size {
                redraw = true;
                continue;
            }
            let started = Instant::now();
            for _ in 0..64 {
                let geometry = (
                    self.wrap.enabled,
                    self.show_line_numbers,
                    self.wrap_gutter(),
                    self.sticky_scroll,
                    self.sticky_scroll_lines,
                    self.error_view.is_some(),
                );
                let next_event = match self.deferred_events.pop_front() {
                    Some(input) => input,
                    None => match read_event()? {
                        Some(input) => input,
                        None => break,
                    },
                };
                if let (Event::Key(key), Some(trace)) = (&next_event, self.key_trace.as_mut()) {
                    trace.record(*key)?;
                }
                if let (Event::Mouse(mouse), Some(trace)) = (&next_event, self.key_trace.as_mut()) {
                    trace.record_mouse(*mouse)?;
                }
                match next_event {
                    Event::Key(key)
                        if matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) =>
                    {
                        self.last_key = Some(keybindings::format_key_event(key));
                        self.mouse_drag = None;
                        let cursor_before = self.cursor;
                        let version_before = self.history_version;
                        let geometry_before = (
                            self.wrap.enabled,
                            self.show_line_numbers,
                            self.wrap_gutter(),
                            self.sticky_scroll,
                            self.sticky_scroll_lines,
                        );
                        if self.handle_key(key)? || self.quit_requested {
                            return Ok(());
                        }
                        if !self.selection_view
                            && (self.cursor != cursor_before
                                || self.history_version != version_before)
                        {
                            self.mouse_scrolled = false;
                            self.horizontal_scroll = None;
                        }
                        if geometry_before
                            != (
                                self.wrap.enabled,
                                self.show_line_numbers,
                                self.wrap_gutter(),
                                self.sticky_scroll,
                                self.sticky_scroll_lines,
                            )
                        {
                            self.mouse_scrolled = false;
                            self.horizontal_scroll = None;
                        }
                        redraw = true;
                    }
                    Event::Mouse(mouse) => {
                        if self.error_view.is_none() {
                            self.selection_view = false;
                        }
                        redraw |= self.handle_mouse(mouse, terminal_size)?;
                    }
                    Event::Paste(text) => {
                        if !self.command_mode
                            || self.active_input_field() == Some(InputField::Search)
                        {
                            self.mouse_scrolled = false;
                            self.horizontal_scroll = None;
                        }
                        self.execute_editor_command(EditorCommand::TerminalPaste(text))?;
                        redraw = true;
                    }
                    Event::PasteRejected => {
                        self.reject_terminal_paste();
                        redraw = true;
                    }
                    Event::Resize(_, _) => {
                        redraw = true;
                        break;
                    }
                    _ => {}
                }
                // Replacement publishes from a snapshot before later input may edit it.
                if self.replacement.is_some() {
                    break;
                }
                // Width/mode changes need a new layout before interpreting movement.
                if geometry
                        != (
                            self.wrap.enabled,
                            self.show_line_numbers,
                            self.wrap_gutter(),
                            self.sticky_scroll,
                            self.sticky_scroll_lines,
                            self.error_view.is_some(),
                        )
                        || started.elapsed() >= Duration::from_millis(8)
                        // The level-triggered tty backend needs a positive timeout
                        // to inspect its buffered events; zero skips that inspection.
                        || (self.deferred_events.is_empty()
                            && !poll_event(Duration::from_millis(1))?)
                {
                    break;
                }
            }
        }
    }
}
