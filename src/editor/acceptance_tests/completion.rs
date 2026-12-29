use super::*;

#[test]
fn fim_candidate_is_provisional_until_ctrl_w_and_undo_restores_it() {
    let (mut editor, mut terminal) = wrap_fixture("fim-provisional", "abc\n", 20, 4);
    editor.completion_mode = completion_backend::Mode::OpenAiCompatible;
    editor.fim_candidate = Some(FimCandidate {
        texts: vec!["X".to_owned(), "Y".to_owned(), "Z".to_owned()],
        selected: 0,
        history_version: editor.history_version,
        cursor: editor.cursor,
        selection: None,
    });
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "abc\n"
    );
    let suggestion = &terminal.backend().buffer()[(0, 0)];
    assert_eq!(suggestion.symbol(), "X");
    assert_eq!(suggestion.fg, Color::Rgb(128, 128, 128));
    editor
        .execute_editor_command(EditorCommand::NextCompletion)
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "Xabc\n"
    );
    assert!(editor.dirty);
    editor.undo_edit().unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "abc\n"
    );
}

#[test]
fn multiline_fim_preview_shows_candidate_only_rows_without_line_numbers() {
    let (mut editor, mut terminal) = wrap_fixture("fim-multiline", "abc\ndef\n", 30, 5);
    editor.completion_mode = completion_backend::Mode::OpenAiCompatible;
    editor.show_line_numbers = true;
    let position = editor.position_at(3).unwrap();
    editor.set_position(position).unwrap();
    editor.fim_candidate = Some(FimCandidate {
        texts: vec!["\nY".to_owned()],
        selected: 0,
        history_version: editor.history_version,
        cursor: editor.cursor,
        selection: None,
    });
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(terminal.backend().buffer()[(0, 1)].symbol(), " ");
    assert_eq!(terminal.backend().buffer()[(1, 1)].symbol(), " ");
    assert_eq!(terminal.backend().buffer()[(2, 1)].symbol(), " ");
    assert_eq!(terminal.backend().buffer()[(3, 1)].symbol(), "Y");
    assert_eq!(terminal.backend().buffer()[(0, 2)].symbol(), "2");
    assert_eq!(terminal.backend().buffer()[(3, 2)].symbol(), "d");
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "abc\ndef\n"
    );
}

#[test]
fn multiline_fim_preview_preserves_document_numbers_until_acceptance() {
    for wrap in [false, true] {
        for key in [KeyCode::Esc, KeyCode::Enter] {
            let (mut editor, mut terminal) = wrap_fixture("fim-numbers", "abc\ndef\nghi", 30, 7);
            editor
                .execute_editor_command(EditorCommand::SetWrap(wrap))
                .unwrap();
            editor.completion_mode = completion_backend::Mode::OpenAiCompatible;
            editor.show_line_numbers = true;
            let position = editor.position_at(1).unwrap();
            editor.set_position(position).unwrap();
            editor.fim_candidate = Some(FimCandidate {
                texts: vec!["X\nY\nZ".to_owned()],
                selected: 0,
                history_version: editor.history_version,
                cursor: editor.cursor,
                selection: None,
            });
            terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
            for (row, expected) in ["1  aX", "   Y", "   Zbc", "2  def", "3  ghi"]
                .iter()
                .enumerate()
            {
                assert_eq!(buffer_line(&terminal, row as u16).trim_end(), *expected);
            }

            editor
                .handle_key(KeyEvent::new(key, KeyModifiers::NONE))
                .unwrap();
            terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
            let expected: &[&str] = match key {
                KeyCode::Esc => &["1  abc", "2  def", "3  ghi"],
                _ => &["1  aX", "2  Y", "3  Zbc", "4  def", "5  ghi"],
            };
            for (row, line) in expected.iter().enumerate() {
                assert_eq!(buffer_line(&terminal, row as u16).trim_end(), *line);
            }
        }
    }
}

#[test]
fn fim_candidates_cycle_and_info_bar_shows_selected_count() {
    let (mut editor, mut terminal) = wrap_fixture("fim-cycle", "abc\n", 100, 4);
    editor.completion_mode = completion_backend::Mode::OpenAiCompatible;
    editor.fim_candidate = Some(FimCandidate {
        texts: vec!["X".to_owned(), "Y".to_owned(), "Z".to_owned()],
        selected: 0,
        history_version: editor.history_version,
        cursor: editor.cursor,
        selection: None,
    });
    editor
        .handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE))
        .unwrap();
    assert_eq!(editor.fim_candidate.as_ref().unwrap().selected, 1);
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    let area = terminal.backend().buffer().area;
    let status = (0..area.width)
        .map(|x| terminal.backend().buffer()[(x, area.height - 1)].symbol())
        .collect::<String>();
    assert!(status.contains("Completion 2/3"), "{status}");
    editor
        .handle_key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT))
        .unwrap();
    assert_eq!(editor.fim_candidate.as_ref().unwrap().selected, 0);
    editor.cycle_fim_candidate(true);
    assert_eq!(editor.fim_candidate.as_ref().unwrap().selected, 2);
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "abc\n"
    );
}

#[test]
fn fim_info_bar_shows_loader_while_waiting_and_removes_it_for_candidates() {
    let (mut editor, mut terminal) = wrap_fixture("fim-loader", "abc\n", 100, 4);
    editor.completion_mode = completion_backend::Mode::OpenAiCompatible;
    let (sender, receiver) = mpsc::channel();
    editor.pending_fim = Some(PendingFim {
        receiver,
        max_candidates: 3,
        history_version: editor.history_version,
        cursor: editor.cursor,
        selection: None,
    });

    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    let area = terminal.backend().buffer().area;
    let waiting = (0..area.width)
        .map(|x| terminal.backend().buffer()[(x, area.height - 1)].symbol())
        .collect::<String>();
    assert!(
        waiting
            .chars()
            .any(|character| "⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏".contains(character)),
        "{waiting}"
    );

    sender.send(Ok(vec!["X".to_owned()])).unwrap();
    assert!(editor.poll_fim_result().unwrap());
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    let ready = (0..area.width)
        .map(|x| terminal.backend().buffer()[(x, area.height - 1)].symbol())
        .collect::<String>();
    assert!(ready.contains("Completion 1/1"), "{ready}");
    assert!(
        !ready
            .chars()
            .any(|character| "⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏".contains(character)),
        "{ready}"
    );
}

#[test]
fn escape_dismisses_fim_candidate_without_editing_document() {
    let (mut editor, _) = wrap_fixture("fim-dismiss", "abc\n", 20, 4);
    editor.completion_mode = completion_backend::Mode::OpenAiCompatible;
    editor.fim_candidate = Some(FimCandidate {
        texts: vec!["X".to_owned()],
        selected: 0,
        history_version: editor.history_version,
        cursor: editor.cursor,
        selection: None,
    });
    let before = editor.document.text(0..editor.document.len()).unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))
        .unwrap();
    assert!(editor.fim_candidate.is_none());
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        before
    );
    assert!(!editor.dirty);
    assert_eq!(editor.history_version, 0);
}

#[test]
fn fim_accept_keys_choose_cursor_side_and_other_motion_runs_after_acceptance() {
    for (key, expected_cursor) in [
        (KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL), 1),
        (KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), 1),
        (KeyEvent::new(KeyCode::Right, KeyModifiers::NONE), 1),
        (KeyEvent::new(KeyCode::Char('f'), KeyModifiers::CONTROL), 1),
        (KeyEvent::new(KeyCode::Left, KeyModifiers::NONE), 0),
        (KeyEvent::new(KeyCode::Char('b'), KeyModifiers::CONTROL), 0),
    ] {
        let (mut editor, _) = wrap_fixture("fim-accept-position", "abc\n", 20, 4);
        editor.completion_mode = completion_backend::Mode::OpenAiCompatible;
        editor.fim_candidate = Some(FimCandidate {
            texts: vec!["X".to_owned()],
            selected: 0,
            history_version: editor.history_version,
            cursor: editor.cursor,
            selection: None,
        });
        editor.handle_key(key).unwrap();
        assert_eq!(
            editor.document.text(0..editor.document.len()).unwrap(),
            "Xabc\n"
        );
        assert_eq!(editor.cursor, expected_cursor);
        assert!(editor.fim_candidate.is_none());
        assert_fim_undo_redo(&mut editor);
    }

    let (mut editor, _) = wrap_fixture("fim-accept-move", "abc\n", 20, 4);
    editor.completion_mode = completion_backend::Mode::OpenAiCompatible;
    editor.fim_candidate = Some(FimCandidate {
        texts: vec!["X".to_owned()],
        selected: 0,
        history_version: editor.history_version,
        cursor: editor.cursor,
        selection: None,
    });
    editor
        .handle_key(KeyEvent::new(KeyCode::Home, KeyModifiers::CONTROL))
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "Xabc\n"
    );
    assert_eq!(editor.cursor, 0);
    assert!(editor.fim_candidate.is_none());
    assert_fim_undo_redo(&mut editor);
}

fn assert_fim_undo_redo(editor: &mut Editor) {
    let cursor = editor.cursor;
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL))
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "abc\n"
    );
    assert_eq!(editor.cursor, 0);
    assert!(!editor.dirty);
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL))
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "Xabc\n"
    );
    assert_eq!(editor.cursor, cursor);
    assert!(editor.dirty);
}

#[test]
fn mouse_accepts_fim_as_one_undoable_edit() {
    let (mut editor, _) = wrap_fixture("fim-mouse-undo", "abc\n", 20, 4);
    editor.completion_mode = completion_backend::Mode::OpenAiCompatible;
    editor.fim_candidate = Some(FimCandidate {
        texts: vec!["X".into()],
        selected: 0,
        history_version: editor.history_version,
        cursor: editor.cursor,
        selection: None,
    });
    editor
        .handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 2,
                row: 0,
                modifiers: KeyModifiers::NONE,
            },
            ratatui::layout::Size::new(20, 4),
        )
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "Xabc\n"
    );
    assert_fim_undo_redo(&mut editor);
}

#[test]
fn consecutive_fim_acceptances_undo_separately_from_typing() {
    let (mut editor, _) = wrap_fixture("fim-undo-group", "abc\n", 20, 4);
    editor.completion_mode = completion_backend::Mode::OpenAiCompatible;
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE))
        .unwrap();
    for text in ["X\nY", "Z"] {
        editor.fim_candidate = Some(FimCandidate {
            texts: vec![text.into()],
            selected: 0,
            history_version: editor.history_version,
            cursor: editor.cursor,
            selection: None,
        });
        editor
            .handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
            .unwrap();
    }
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "aX\nYZabc\n"
    );
    for expected in ["aX\nYabc\n", "aabc\n", "abc\n"] {
        editor
            .handle_key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL))
            .unwrap();
        assert_eq!(
            editor.document.text(0..editor.document.len()).unwrap(),
            expected
        );
    }
}

#[test]
fn movement_key_alias_dismisses_fim_candidate_before_moving() {
    let (mut editor, _) = wrap_fixture("fim-alias-move", "abc\n", 20, 4);
    editor.keybindings = Keybindings::load(
        "[aliases]\nstart = 'file-start'\n[keybindings.editor]\nstart = ['f1']\n",
        "config.toml",
    )
    .unwrap();
    editor.completion_mode = completion_backend::Mode::OpenAiCompatible;
    editor.set_position(editor.position_at(1).unwrap()).unwrap();
    editor.fim_candidate = Some(FimCandidate {
        texts: vec!["X".to_owned()],
        selected: 0,
        history_version: editor.history_version,
        cursor: editor.cursor,
        selection: None,
    });
    editor
        .handle_key(KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE))
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "abc\n"
    );
    assert_eq!(editor.cursor, 0);
    assert!(editor.fim_candidate.is_none());
    assert!(!editor.dirty);
}

#[test]
fn backward_cursor_motion_uses_fim_candidate_start_as_its_origin() {
    let (mut editor, _) = wrap_fixture("fim-backward-motion", "a\nb\nc\n", 20, 5);
    editor.completion_mode = completion_backend::Mode::OpenAiCompatible;
    editor.set_position(editor.position_at(4).unwrap()).unwrap();
    editor.fim_candidate = Some(FimCandidate {
        texts: vec!["\nX".to_owned()],
        selected: 0,
        history_version: editor.history_version,
        cursor: editor.cursor,
        selection: None,
    });

    editor
        .handle_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL))
        .unwrap();

    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "a\nb\n\nXc\n"
    );
    assert_eq!(editor.cursor, 2);
    assert!(editor.fim_candidate.is_none());
}

#[test]
fn stale_fim_response_is_discarded_after_cursor_moves() {
    let path = std::env::temp_dir().join(format!("nana-fim-stale-{}.txt", std::process::id()));
    fs::write(&path, "abc\n").unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    let (sender, receiver) = mpsc::channel();
    editor.pending_fim = Some(PendingFim {
        receiver,
        max_candidates: 3,
        history_version: editor.history_version,
        cursor: editor.cursor,
        selection: None,
    });
    editor.move_right().unwrap();
    sender.send(Ok(vec!["stale".to_owned()])).unwrap();
    assert!(!editor.poll_fim_result().unwrap());
    assert!(editor.fim_candidate.is_none());
    fs::remove_file(path).unwrap();
}

#[test]
fn disk_backed_completion_can_cycle_beyond_a_memory_sized_candidate_window() {
    let path = std::env::temp_dir().join(format!("nana-completions-{}.txt", std::process::id()));
    let source = format!(
        "word\n{}\n",
        (0..300)
            .map(|index| format!("word{index:03}"))
            .collect::<Vec<_>>()
            .join(" ")
    );
    fs::write(&path, &source).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor
        .execute_editor_command(EditorCommand::LineEnd)
        .unwrap();
    for _ in 0..300 {
        editor
            .execute_editor_command(EditorCommand::NextCompletion)
            .unwrap();
    }
    assert_eq!(editor.document.text(0..7).unwrap(), "word299");
    assert_eq!(editor.completion.as_ref().unwrap().candidates.len(), 300);
    editor
        .execute_editor_command(EditorCommand::NextCompletion)
        .unwrap();
    assert_eq!(editor.document.text(0..7).unwrap(), "word000");
    editor.execute_editor_command(EditorCommand::Undo).unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        source
    );
    fs::remove_file(path).unwrap();
}

// Synchronization holds the response until the editor has handled input.
struct ControlledFimServer {
    config: completion_backend::ApiConfig,
    received: mpsc::Receiver<()>,
    response: mpsc::Sender<(String, String)>,
    worker: Option<thread::JoinHandle<()>>,
}

impl ControlledFimServer {
    fn start() -> Self {
        use std::{
            io::{BufRead, BufReader},
            net::TcpListener,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let (received_sender, received) = mpsc::channel();
        let (response, response_receiver) = mpsc::channel::<(String, String)>();
        let worker = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        if Instant::now() >= deadline {
                            return;
                        }
                        thread::sleep(Duration::from_millis(1));
                    }
                    Err(error) => panic!("accept failed: {error}"),
                }
            };
            // Windows can inherit the listener's nonblocking mode on accept.
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line.trim(), "POST /v1/completions HTTP/1.1");
            let mut length = 0;
            loop {
                line.clear();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                if line.to_ascii_lowercase().starts_with("content-length:") {
                    length = line.split_once(':').unwrap().1.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            received_sender.send(()).unwrap();
            if let Ok((status, body)) = response_receiver.recv_timeout(Duration::from_secs(5)) {
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        Self {
            config: completion_backend::ApiConfig {
                base_url: format!("http://{address}/v1"),
                model: "controlled-model".into(),
                max_candidates: 3,
                temperature: 0.2,
            },
            received,
            response,
            worker: Some(worker),
        }
    }

    fn request_received(&self) {
        self.received.recv_timeout(Duration::from_secs(5)).unwrap();
    }

    fn respond(&mut self, status: &str, body: &str) {
        self.response.send((status.into(), body.into())).unwrap();
        self.worker.take().unwrap().join().unwrap();
    }
}

impl Drop for ControlledFimServer {
    fn drop(&mut self) {
        let _ = self.response.send(("500 Error".into(), "cleanup".into()));
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn wait_for_fim_worker(editor: &Editor) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while editor.fim_worker_active.load(Ordering::Acquire) {
        assert!(Instant::now() < deadline, "FIM worker did not finish");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn pending_fim_allows_input_and_discards_the_delayed_response_after_editing() {
    let (mut editor, _) = wrap_fixture("fim-delayed-edit", "abc\n", 30, 5);
    let mut server = ControlledFimServer::start();
    editor.completion_mode = completion_backend::Mode::OpenAiCompatible;
    editor.completion_api = Some(server.config.clone());
    editor.start_fim_request().unwrap();
    server.request_received();
    assert!(editor.pending_fim.is_some());
    assert!(!editor.poll_fim_result().unwrap());
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE))
        .unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "xabc\n"
    );
    assert!(editor.pending_fim.is_none());
    let version = editor.history_version;
    editor.start_fim_request().unwrap();
    assert!(editor.pending_fim.is_none());
    assert!(
        editor
            .command_error
            .as_ref()
            .unwrap()
            .0
            .contains("still finishing")
    );
    server.respond("200 OK", r#"{"choices":[{"text":"late"}]}"#);
    wait_for_fim_worker(&editor);
    assert!(!editor.poll_fim_result().unwrap());
    assert!(editor.fim_candidate.is_none());
    assert_eq!(editor.history_version, version);
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "xabc\n"
    );
    editor.undo_edit().unwrap();
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "abc\n"
    );
}

#[test]
fn fim_http_error_preserves_editor_state_and_uses_the_error_status() {
    let (mut editor, mut terminal) = wrap_fixture("fim-http-error-state", "abc\n", 44, 8);
    let mut server = ControlledFimServer::start();
    editor.completion_mode = completion_backend::Mode::OpenAiCompatible;
    editor.completion_api = Some(server.config.clone());
    let before = (
        editor.cursor,
        editor.dirty,
        editor.history_version,
        editor.undo.len(),
        editor.redo.len(),
    );
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL))
        .unwrap();
    server.request_received();
    let first = "A".repeat(30) + &"界".repeat(12);
    let reply = format!("{first}\r\n\nmiddle\n\nmore\r\nlast line with \x1b[31m");
    server.respond("400 Bad Request", &reply);
    wait_for_fim_worker(&editor);
    assert!(editor.poll_fim_result().unwrap());
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert!(buffer_line(&terminal, 7).contains("HTTP 400 | Ctrl+R last-error"));
    editor.command_error.as_mut().unwrap().1 = Instant::now();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert!(!buffer_line(&terminal, 7).contains("HTTP 400"));

    let mut retry = ControlledFimServer::start();
    editor.completion_api = Some(retry.config.clone());
    editor.start_fim_request().unwrap();
    retry.request_received();
    retry.respond("200 OK", r#"{"choices":[{"text":"candidate"}]}"#);
    wait_for_fim_worker(&editor);
    assert!(editor.poll_fim_result().unwrap());
    assert!(editor.fim_candidate.is_some());
    assert!(editor.command_error.is_none());

    editor
        .handle_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL))
        .unwrap();
    for character in "last-error".chars() {
        editor
            .handle_key(KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE))
            .unwrap();
    }
    editor
        .handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(
        buffer_line(&terminal, 0).trim_end(),
        "Last completion error"
    );
    assert_eq!(
        buffer_line(&terminal, 1).trim_end(),
        "Requested candidates (n): 3"
    );
    assert_eq!(buffer_line(&terminal, 2).trim_end(), "HTTP 400");
    assert!(buffer_line(&terminal, 4).starts_with(&"A".repeat(30)));
    assert_eq!(buffer_line(&terminal, 4).matches('界').count(), 7);
    assert_eq!(buffer_line(&terminal, 5).matches('界').count(), 5);
    assert!(buffer_line(&terminal, 6).trim_end().is_empty());
    editor
        .handle_key(KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE))
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(
        buffer_line(&terminal, 6).trim_end(),
        r"last line with \u{1b}[31m"
    );
    editor
        .handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE))
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(buffer_line(&terminal, 6).trim_end(), "more");
    terminal.backend_mut().resize(20, 6);
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))
        .unwrap();
    assert!(editor.error_view.is_none());
    assert!(editor.pending_fim.is_none());
    assert!(editor.fim_candidate.is_none());
    assert!(editor.selection.is_none());
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "abc\n"
    );
    assert_eq!(
        (
            editor.cursor,
            editor.dirty,
            editor.history_version,
            editor.undo.len(),
            editor.redo.len()
        ),
        before
    );
}

#[test]
fn last_error_wrap_retains_wide_graphemes_at_the_right_edge() {
    let (mut editor, mut terminal) = wrap_fixture("last-error-cell-width", "abc\n", 10, 5);
    editor.last_completion_error = Some("123456789ｶﾞX".into());
    editor
        .execute_editor_command(EditorCommand::ShowLastError)
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(buffer_line(&terminal, 1).trim_end(), "123456789");
    assert!(buffer_line(&terminal, 2).contains("ｶﾞ"));
    assert!(buffer_line(&terminal, 2).contains('X'));

    terminal.backend_mut().resize(1, 30);
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    let body = (1..29)
        .map(|row| buffer_line(&terminal, row))
        .collect::<String>();
    assert_eq!(body.trim_end(), r"123456789\u{ff76}\u{ff9e}X");
}

#[test]
fn last_error_resize_keeps_the_visible_row_when_text_has_zero_width_characters() {
    let (mut editor, mut terminal) = wrap_fixture("last-error-resize", "abc\n", 30, 5);
    editor.last_completion_error = Some("top\u{200b}\nsecond\nthird\nfourth\nfifth\nlast".into());
    editor
        .execute_editor_command(EditorCommand::ShowLastError)
        .unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE))
        .unwrap();
    terminal.backend_mut().resize(31, 5);
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    assert_eq!(buffer_line(&terminal, 3).trim_end(), "last");
}

#[test]
fn last_error_alias_from_save_as_returns_to_editing() {
    let (mut editor, _) = wrap_fixture("last-error-save-as", "abc\n", 40, 8);
    editor.untitled = true;
    editor.keybindings = Keybindings::load(
        "[aliases]\nerr = 'last-error'\n[keybindings.save-as]\nerr = ['f9']\n",
        "test.toml",
    )
    .unwrap();
    editor
        .execute_editor_command(EditorCommand::ShowLastError)
        .unwrap();
    assert!(editor.error_view.is_none());
    assert_eq!(
        editor.command_notice.as_ref().unwrap().0,
        "No completion error in this session"
    );

    editor.last_completion_error = Some("HTTP 400".into());
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
        .unwrap();
    assert!(editor.active_input_field() == Some(InputField::SaveAs));
    editor
        .handle_key(KeyEvent::new(KeyCode::F(9), KeyModifiers::NONE))
        .unwrap();
    assert!(editor.error_view.is_some());
    editor
        .handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))
        .unwrap();
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL))
        .unwrap();
    assert!(editor.active_input_field() == Some(InputField::Command));
    assert!(editor.untitled);
}

#[test]
fn fim_timeout_and_disconnected_worker_errors_preserve_the_document_and_history() {
    // Inject the worker result; this checks UI recovery, not the socket timeout duration.
    for message in [Some("completion API timed out"), None] {
        let (mut editor, _) = wrap_fixture("fim-worker-error-state", "abc\n", 30, 5);
        editor.completion_mode = completion_backend::Mode::OpenAiCompatible;
        let (sender, receiver) = mpsc::channel();
        editor.pending_fim = Some(PendingFim {
            receiver,
            max_candidates: 3,
            history_version: editor.history_version,
            cursor: editor.cursor,
            selection: None,
        });
        if let Some(message) = message {
            sender.send(Err(message.to_owned().into())).unwrap();
        }
        drop(sender);
        let version = editor.history_version;
        assert!(editor.poll_fim_result().unwrap());
        let error = &editor.command_error.as_ref().unwrap().0;
        assert!(
            error.contains(message.unwrap_or("worker stopped unexpectedly")),
            "{error}"
        );
        assert_eq!(
            editor.document.text(0..editor.document.len()).unwrap(),
            "abc\n"
        );
        assert_eq!(editor.history_version, version);
        assert!(!editor.dirty);
        assert!(editor.undo.is_empty());
        assert!(editor.redo.is_empty());
        assert_eq!(editor.cursor, 0);
        assert!(editor.selection.is_none());
        assert!(editor.pending_fim.is_none());
        assert!(editor.fim_candidate.is_none());
    }
}

#[test]
fn production_fim_deadline_preserves_editor_state_and_allows_retry() {
    use completion_backend::deadline_tests::TestServer;
    let (mut editor, _) = wrap_fixture("fim-production-deadline", "abc\n", 30, 5);
    let server = TestServer::trickling();
    editor.completion_mode = completion_backend::Mode::OpenAiCompatible;
    editor.completion_api = Some(server.config());
    let before = (
        editor.cursor,
        editor
            .selection
            .map(|position| (position.offset, position.row, position.col)),
        editor.dirty,
        editor.history_version,
        editor.undo.len(),
        editor.redo.len(),
    );
    // This uses the production editor worker and public fim_request's actual 30 seconds.
    let started = Instant::now();
    editor.start_fim_request().unwrap();
    while editor.fim_worker_active.load(Ordering::Acquire) {
        assert!(
            started.elapsed() < Duration::from_secs(40),
            "production request did not time out"
        );
        thread::sleep(Duration::from_millis(2));
    }
    let elapsed = started.elapsed();
    assert!(
        elapsed >= Duration::from_secs(30),
        "early timeout: {elapsed:?}"
    );
    assert!(
        elapsed < Duration::from_secs(40),
        "late timeout: {elapsed:?}"
    );
    assert!(editor.poll_fim_result().unwrap());
    assert_eq!(
        editor.command_error.as_ref().unwrap().0,
        "completion API timed out | Ctrl+R last-error"
    );
    assert_eq!(
        editor.last_completion_error.as_deref(),
        Some("Requested candidates (n): 3\ncompletion API timed out")
    );
    assert!(editor.pending_fim.is_none());
    assert!(editor.fim_candidate.is_none());
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "abc\n"
    );
    assert_eq!(
        before,
        (
            editor.cursor,
            editor
                .selection
                .map(|position| (position.offset, position.row, position.col)),
            editor.dirty,
            editor.history_version,
            editor.undo.len(),
            editor.redo.len(),
        )
    );
    drop(server);
    let retry = TestServer::complete();
    editor.completion_api = Some(retry.config());
    editor.start_fim_request().unwrap();
    wait_for_fim_worker(&editor);
    assert!(editor.poll_fim_result().unwrap());
    assert_eq!(editor.fim_candidate.as_ref().unwrap().texts, ["ok"]);
    assert!(editor.command_error.is_none());
}

#[test]
fn an_invalidated_request_discards_a_real_backend_timeout() {
    use completion_backend::deadline_tests::TestServer;
    let (mut editor, _) = wrap_fixture("fim-stale-real-timeout", "abc\n", 30, 5);
    let server = TestServer::trickling();
    let config = server.config();
    let (sender, receiver) = mpsc::channel();
    editor.completion_mode = completion_backend::Mode::OpenAiCompatible;
    editor.pending_fim = Some(PendingFim {
        receiver,
        max_candidates: 3,
        history_version: editor.history_version,
        cursor: editor.cursor,
        selection: None,
    });
    let worker = thread::spawn(move || {
        let result = completion_backend::fim_request_with_timeout(
            &config,
            "prompt",
            Duration::from_millis(200),
        );
        assert_eq!(result.as_ref().unwrap_err(), "completion API timed out");
        let _ = sender.send(result.map_err(FimError::from));
    });
    editor
        .handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE))
        .unwrap();
    let version = editor.history_version;
    worker.join().unwrap();
    assert!(!editor.poll_fim_result().unwrap());
    assert!(editor.command_error.is_none());
    assert!(editor.fim_candidate.is_none());
    assert_eq!(editor.history_version, version);
    assert_eq!(
        editor.document.text(0..editor.document.len()).unwrap(),
        "xabc\n"
    );
}
