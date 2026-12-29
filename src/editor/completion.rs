//! Editor completion requests and provisional candidates.
use super::*;

pub(super) fn is_cursor_movement(command: &EditorCommand) -> bool {
    matches!(
        command,
        EditorCommand::MoveLeft
            | EditorCommand::MoveRight
            | EditorCommand::MoveUp
            | EditorCommand::MoveDown
            | EditorCommand::PageUp
            | EditorCommand::PageDown
            | EditorCommand::LineStart
            | EditorCommand::LineHome
            | EditorCommand::LineEnd
            | EditorCommand::FileStart
            | EditorCommand::FileEnd
            | EditorCommand::GoToLine(_)
    )
}
pub(super) fn is_backward_cursor_movement(command: &EditorCommand) -> bool {
    matches!(
        command,
        EditorCommand::MoveLeft
            | EditorCommand::MoveUp
            | EditorCommand::PageUp
            | EditorCommand::LineStart
            | EditorCommand::LineHome
            | EditorCommand::FileStart
    )
}
struct FimWorkerFlag(Arc<AtomicBool>);
impl Drop for FimWorkerFlag {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Editor {
    fn report_fim_error(&mut self, count: Option<usize>, error: FimError) {
        use std::fmt::Write as _;

        let mut details = String::new();
        if let Some(count) = count {
            let _ = writeln!(details, "Requested candidates (n): {count}");
        }
        let summary = match error {
            FimError::Http { status, body } => {
                let _ = write!(details, "HTTP {status}\n\n{body}");
                format!("HTTP {status}")
            }
            FimError::Request(message) => {
                details.push_str(&message);
                message
                    .lines()
                    .next()
                    .unwrap_or("Completion failed")
                    .to_owned()
            }
        };
        self.last_completion_error = Some(error_view::display_text(&details));
        self.command_error = Some((
            format!("{} | Ctrl+R last-error", error_view::display_text(&summary)),
            Instant::now() + COMMAND_ERROR_DURATION,
        ));
    }

    pub(super) fn apply_completion(&mut self, mut completion: Completion) -> io::Result<()> {
        let file = completion.candidates.selected_file(completion.selected)?;
        let length = file.metadata()?.len() as usize;
        let position = TextPosition {
            offset: completion.start,
            row: self.row,
            col: self
                .document
                .count_columns(self.line_start..completion.start)?,
        };
        self.document
            .replace_file(completion.start..completion.end, &file)?;
        self.after_replace(position, completion.end, completion.start + length)?;
        completion.end = self.cursor;
        self.completion = Some(completion);
        Ok(())
    }
    pub(super) fn invalidate_fim(&mut self) {
        self.pending_fim = None;
        self.fim_candidate = None;
    }
    pub(super) fn poll_fim_result(&mut self) -> io::Result<bool> {
        let Some(pending) = self.pending_fim.take() else {
            return Ok(false);
        };
        let result = match pending.receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => {
                self.pending_fim = Some(pending);
                return Ok(false);
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("completion API worker stopped unexpectedly"
                    .to_owned()
                    .into())
            }
        };
        if pending.history_version != self.history_version
            || pending.cursor != self.cursor
            || pending.selection != self.selection.map(|selection| selection.offset)
        {
            return Ok(false);
        }
        match result {
            Ok(text) => {
                self.command_error = None;
                self.fim_candidate = Some(FimCandidate {
                    texts: text,
                    selected: 0,
                    history_version: pending.history_version,
                    cursor: pending.cursor,
                    selection: pending.selection,
                });
            }
            Err(error) => {
                self.fim_candidate = None;
                self.report_fim_error(Some(pending.max_candidates), error);
            }
        }
        Ok(true)
    }
    pub(super) fn start_fim_request(&mut self) -> io::Result<()> {
        if self.pending_fim.is_some() {
            return Ok(());
        }
        self.invalidate_fim();
        if !self.additional_cursors.is_empty() {
            self.report_fim_error(
                None,
                "FIM completion is unavailable with multiple cursors"
                    .to_owned()
                    .into(),
            );
            return Ok(());
        }
        if self.selection.is_some() {
            self.report_fim_error(
                None,
                "FIM completion is unavailable with a selection"
                    .to_owned()
                    .into(),
            );
            return Ok(());
        }
        let Some(config) = self.completion_api.clone() else {
            self.report_fim_error(
                None,
                "OpenAI-compatible completion is not configured"
                    .to_owned()
                    .into(),
            );
            return Ok(());
        };
        let (prefix, suffix) = completion_backend::context(&self.document, self.cursor)?;
        let prompt = completion_backend::fim_prompt(&prefix, &suffix);
        if self
            .fim_worker_active
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            self.report_fim_error(
                None,
                "Previous completion request is still finishing"
                    .to_owned()
                    .into(),
            );
            return Ok(());
        }
        let (sender, receiver) = mpsc::channel();
        let active = Arc::clone(&self.fim_worker_active);
        let max_candidates = config.max_candidates;
        let worker = thread::Builder::new().spawn(move || {
            let _flag = FimWorkerFlag(active);
            let result = completion_backend::fim_request(
                &config.base_url,
                &config.model,
                &prompt,
                max_candidates,
                config.temperature,
            );
            let _ = sender.send(result);
        });
        if let Err(error) = worker {
            self.fim_worker_active.store(false, Ordering::Release);
            self.report_fim_error(
                None,
                format!("could not start completion request: {error}").into(),
            );
            return Ok(());
        }
        self.pending_fim = Some(PendingFim {
            receiver,
            max_candidates,
            history_version: self.history_version,
            cursor: self.cursor,
            selection: self.selection.map(|selection| selection.offset),
        });
        self.command_error = None;
        Ok(())
    }
    pub(super) fn cycle_fim_candidate(&mut self, reverse: bool) {
        if let Some(candidate) = &mut self.fim_candidate {
            let count = candidate.texts.len();
            if count > 1 {
                candidate.selected = if reverse {
                    (candidate.selected + count - 1) % count
                } else {
                    (candidate.selected + 1) % count
                };
            }
        }
    }
    pub(super) fn accept_fim_candidate(&mut self, after: bool) -> io::Result<()> {
        if let Some(candidate) = self.fim_candidate.take()
            && candidate.history_version == self.history_version
            && candidate.cursor == self.cursor
            && candidate.selection == self.selection.map(|selection| selection.offset)
        {
            let start = candidate.cursor;
            self.insert(&candidate.texts[candidate.selected])?;
            if !after {
                let position = self.position_at(start)?;
                self.set_position(position)?;
            }
            return Ok(());
        }
        self.start_fim_request()
    }
    pub(super) fn next_completion(&mut self) -> io::Result<()> {
        if self.completion_mode == completion_backend::Mode::OpenAiCompatible {
            return self.accept_fim_candidate(true);
        }
        if let Some(mut completion) = self.completion.take()
            && self.cursor == completion.end
            && completion.candidates.matches(
                completion.selected,
                &self.document,
                completion.start..completion.end,
            )?
        {
            completion.selected = (completion.selected + 1) % completion.candidates.len();
            return self.apply_completion(completion);
        }
        let mut start = self.cursor;
        while start > self.line_start {
            let previous = self.document.boundary(start, false)?;
            if !self.document.word_grapheme(previous..start)? {
                break;
            }
            start = previous;
        }
        if start == self.cursor {
            return Ok(());
        }
        let prefix = start..self.cursor;
        let mut candidates = Candidates::new()?;
        let mut word_start = 0;
        let mut at = 0;
        while at < self.document.len() {
            let next = self.document.boundary(at, true)?;
            if !self.document.word_grapheme(at..next)? {
                if at - word_start > prefix.len()
                    && self
                        .document
                        .ranges_equal(prefix.clone(), word_start..word_start + prefix.len())?
                {
                    candidates.add(&self.document, word_start..at)?;
                }
                word_start = next;
            }
            at = next;
        }
        if at - word_start > prefix.len()
            && self
                .document
                .ranges_equal(prefix, word_start..word_start + self.cursor - start)?
        {
            candidates.add(&self.document, word_start..at)?;
        }
        if candidates.len() == 0 {
            return Ok(());
        }
        let mut end = self.cursor;
        while end < self.document.len() {
            let next = self.document.boundary(end, true)?;
            if !self.document.word_grapheme(end..next)? {
                break;
            }
            end = next;
        }
        self.apply_completion(Completion {
            start,
            end,
            candidates,
            selected: 0,
        })
    }
}
