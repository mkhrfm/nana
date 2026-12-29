//! Inspect a literal snippet using the configured document theme, without a TTY.
use crate::{
    config,
    editor::syntax_styles,
    language_mode::{LanguageMode, load_syntax_set},
};
use std::{
    io::{self, Write},
    path::PathBuf,
};
use syntect::{
    easy::HighlightLines,
    highlighting::{Color, Highlighter, RangedHighlightIterator},
};
use unicode_segmentation::UnicodeSegmentation;

fn rgb(color: Color) -> String {
    format!("#{:02X}{:02X}{:02X}", color.r, color.g, color.b)
}

pub(super) fn run(
    mode: LanguageMode,
    code: &str,
    config_path: Option<PathBuf>,
) -> Result<(), String> {
    let language = mode.command_name();
    let name = mode
        .syntax_name()
        .ok_or_else(|| format!("language mode '{language}' has no syntax"))?;
    let set = load_syntax_set();
    let syntax = set
        .find_syntax_by_name(name)
        .ok_or_else(|| format!("syntax '{name}' not found"))?;
    let settings = config::load_settings(config_path)?;
    let theme = &settings.syntax_theme;
    let (mut state, mut parser) = HighlightLines::new(syntax, theme).state();
    let highlighter = Highlighter::new(theme);
    let mut out = io::stdout().lock();
    for (row, line) in code.lines().enumerate() {
        let input = format!("{line}\n");
        let ops = parser.parse_line(&input, &set).map_err(|e| e.to_string())?;
        let mut scopes = state.path.clone();
        let tokens = RangedHighlightIterator::new(&mut state, &ops, &input, &highlighter)
            .map(|(style, text, _)| (style, text))
            .collect();
        let styles = syntax_styles(&input, tokens);
        // Advance the scope stack once in byte order. Split at scope or rendered
        // style changes, always keeping complete editor graphemes together.
        let mut changes = ops.iter().peekable();
        let mut cells = line.grapheme_indices(true).zip(styles).peekable();
        while let Some(((start, _), style)) = cells.next() {
            while let Some((_, op)) = changes.next_if(|(offset, _)| *offset <= start) {
                scopes.apply(op).map_err(|e| e.to_string())?;
            }
            let boundary = changes.peek().map_or(line.len(), |(offset, _)| *offset);
            while cells
                .next_if(|((offset, _), next)| *offset < boundary && *next == style)
                .is_some()
            {}
            let end = cells.peek().map_or(line.len(), |((offset, _), _)| *offset);
            let stack: Vec<_> = scopes.as_slice().iter().map(|s| s.build_string()).collect();
            // The renderer leaves Syntect's default white unset when the theme
            // omits its background. The terminal then supplies the actual color.
            let background = (theme.settings.background.is_some()
                || style.background != Color::WHITE)
                .then(|| rgb(style.background));
            let record = serde_json::json!({
                "language": language, "theme": settings.syntax_theme_name,
                "line": row+1, "byte": start, "token": &line[start..end],
                "scopes": stack, "foreground": rgb(style.foreground), "background": background
            });
            // JSON escapes C0, but DEL and C1 must also be safe on a terminal.
            let json = record.to_string();
            for part in json.split_inclusive(char::is_control) {
                if let Some(ch) = part.chars().next_back().filter(|c| c.is_control()) {
                    write!(
                        out,
                        "{}\\u{:04x}",
                        &part[..part.len() - ch.len_utf8()],
                        ch as u32
                    )
                } else {
                    out.write_all(part.as_bytes())
                }
                .map_err(|e| e.to_string())?;
            }
            writeln!(out).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
