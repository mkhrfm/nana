use super::*;
use syntect::highlighting::ThemeSet;

mod comments;
mod completion;
mod editing;
mod history;
mod input;
mod mouse;
mod movement;
mod multi_cursor;
mod render;
mod replace;
mod search;
mod selection;
mod sticky;
mod surround;
mod syntax;

fn wrap_fixture(
    name: &str,
    source: &str,
    width: u16,
    height: u16,
) -> (Editor, ratatui::Terminal<ratatui::backend::TestBackend>) {
    let path = std::env::temp_dir().join(format!("nana-wrap-{name}-{}.txt", std::process::id()));
    fs::write(&path, source).unwrap();
    let mut editor = Editor::open(path.clone()).unwrap();
    editor
        .execute_editor_command(EditorCommand::SetWrap(true))
        .unwrap();
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| editor.draw(frame).unwrap()).unwrap();
    fs::remove_file(path).unwrap();
    (editor, terminal)
}
fn buffer_line(terminal: &ratatui::Terminal<ratatui::backend::TestBackend>, y: u16) -> String {
    let buffer = terminal.backend().buffer();
    (0..buffer.area.width)
        .map(|x| buffer[(x, y)].symbol())
        .collect::<String>()
}

fn finish_replacement(editor: &mut Editor) {
    let mut steps = 0;
    while editor.replacement.is_some() {
        editor.advance_replacement().unwrap();
        steps += 1;
        assert!(steps < 10_000, "replacement did not finish");
    }
}

fn highlight_until_complete(
    editor: &mut Editor,
    start: usize,
    text: &str,
    next: Option<usize>,
) -> io::Result<Vec<SyntaxStyle>> {
    loop {
        editor.syntax_frame_first = true;
        editor.syntax_replay_remaining = SYNTAX_REPLAY_ROWS_PER_FRAME;
        editor.syntax_replay_pending = false;
        let styles = editor.highlight(start, text, next)?;
        if !editor.syntax_replay_pending {
            return Ok(styles);
        }
    }
}
