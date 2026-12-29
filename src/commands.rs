//! Shared editor command definitions, tokenization, and alias parsing.
use crate::language_mode::{LanguageMode, language_mode_from_command_name};

const MACRO_REPEAT_LIMIT: usize = 1_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum EditorCommand {
    Quit,
    Save,
    Undo,
    Redo,
    MacroRecord,
    MacroStop,
    MacroPlay(usize),
    MacroClear,
    OpenCommandLine,
    ShowKeybindings,
    ShowLastError,
    StartSearch,
    Replace(ReplaceMode, String, String),
    NextCompletion,
    AcceptFim { after: bool },
    Copy,
    Cut,
    CutToLineEnd,
    Paste,
    CopyDocument,
    InputCut,
    InputPaste,
    InputClipboardCut,
    InputClipboardPaste,
    ClipboardCopy,
    ClipboardCut,
    ClipboardPaste,
    TerminalPaste(String),
    ToggleComment,
    Indent,
    Unindent,
    SetIndent(String, usize),
    SetLanguageMode(LanguageMode),
    UiTheme(String),
    SyntaxTheme(String),
    MoveLeft,
    MoveRight,
    MoveUp,
    MoveDown,
    PageUp,
    PageDown,
    LineStart,
    LineHome,
    LineEnd,
    FileStart,
    FileEnd,
    SetMark,
    GotoMark,
    SelectToMark,
    ExchangePointAndMark,
    GoToLine(usize),
    Select(crate::selection_range::SelectionRange),
    Backspace,
    Delete,
    Newline,
    Insert(String),
    InsertText(String),
    CancelCommandLine,
    ExecuteCommandLine,
    CommandInputBackspace,
    CommandInputDelete,
    CommandInputLeft,
    CommandInputRight,
    CommandInputHome,
    CommandInputEnd,
    CommandInputComplete,
    CommandHistoryPrevious,
    CommandHistoryNext,
    CommandInput(String),
    SetLineNumber(bool),
    ToggleLastKeyDisplay,
    SetSyntaxInfo(bool),
    ToggleSyntaxInfo,
    SetWrap(bool),
    ToggleWrap,
    SetStickyScroll(bool),
    ToggleStickyScroll,
    SetStickyScrollLines(usize),
    SetSelectionStyle(crate::config::SelectionStyle),
}

#[derive(Clone, Copy)]
enum CommandArgumentType {
    Boolean,
    String,
}

enum CommandDefault {
    Raw(&'static str),
}

enum CommandArgumentValue {
    Boolean(bool),
    Toggle,
    String(String),
}

#[derive(Clone, Copy)]
enum BuiltinCommand {
    Undo,
    Redo,
    Quit,
    Save,
    ShowKeybindings,
    ShowLastError,
    StartSearch,
    MoveLeft,
    MoveRight,
    MoveUp,
    MoveDown,
    PageUp,
    PageDown,
    LineHome,
    LineEnd,
    Indent,
    Unindent,
    Backspace,
    Delete,
    Newline,
    Cut,
    Paste,
    CopyDocument,
    MacroRecord,
    MacroStop,
    MacroClear,
    SetWrap,
    SetStickyScroll,
    SetStickyScrollLines,
    SetSelectionStyle,
    SetLineNumber,
    ToggleLastKeyDisplay,
    SetSyntaxInfo,
    LineStart,
    FileStart,
    FileEnd,
    SetMark,
    GotoMark,
    SelectToMark,
    ExchangePointAndMark,
    GoToLine,
    Select,
    SelectAll,
    ToggleComment,
    InsertText,
    ClipboardCopy,
    ClipboardCut,
    ClipboardPaste,
    CutToLineEnd,
    SetIndent,
    SetLanguageMode,
    UiTheme,
    SyntaxTheme,
    Search,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReplaceMode {
    Literal,
    Regex,
}

struct CommandArgumentDefinition {
    name: &'static str,
    argument_type: CommandArgumentType,
    default: Option<CommandDefault>,
}

pub(crate) struct CommandDefinition {
    pub(crate) name: &'static str,
    arguments: &'static [CommandArgumentDefinition],
    command: BuiltinCommand,
}

pub(crate) const COMMAND_DEFINITIONS: &[CommandDefinition] = &[
    CommandDefinition {
        name: "quit",
        arguments: &[],
        command: BuiltinCommand::Quit,
    },
    CommandDefinition {
        name: "save",
        arguments: &[],
        command: BuiltinCommand::Save,
    },
    CommandDefinition {
        name: "keybindings",
        arguments: &[],
        command: BuiltinCommand::ShowKeybindings,
    },
    CommandDefinition {
        name: "last-error",
        arguments: &[],
        command: BuiltinCommand::ShowLastError,
    },
    CommandDefinition {
        name: "start-search",
        arguments: &[],
        command: BuiltinCommand::StartSearch,
    },
    CommandDefinition {
        name: "move-left",
        arguments: &[],
        command: BuiltinCommand::MoveLeft,
    },
    CommandDefinition {
        name: "move-right",
        arguments: &[],
        command: BuiltinCommand::MoveRight,
    },
    CommandDefinition {
        name: "move-up",
        arguments: &[],
        command: BuiltinCommand::MoveUp,
    },
    CommandDefinition {
        name: "move-down",
        arguments: &[],
        command: BuiltinCommand::MoveDown,
    },
    CommandDefinition {
        name: "page-up",
        arguments: &[],
        command: BuiltinCommand::PageUp,
    },
    CommandDefinition {
        name: "page-down",
        arguments: &[],
        command: BuiltinCommand::PageDown,
    },
    CommandDefinition {
        name: "indent",
        arguments: &[],
        command: BuiltinCommand::Indent,
    },
    CommandDefinition {
        name: "unindent",
        arguments: &[],
        command: BuiltinCommand::Unindent,
    },
    CommandDefinition {
        name: "backspace",
        arguments: &[],
        command: BuiltinCommand::Backspace,
    },
    CommandDefinition {
        name: "delete",
        arguments: &[],
        command: BuiltinCommand::Delete,
    },
    CommandDefinition {
        name: "newline",
        arguments: &[],
        command: BuiltinCommand::Newline,
    },
    CommandDefinition {
        name: "copy",
        arguments: &[],
        command: BuiltinCommand::CopyDocument,
    },
    CommandDefinition {
        name: "cut",
        arguments: &[],
        command: BuiltinCommand::Cut,
    },
    CommandDefinition {
        name: "paste",
        arguments: &[],
        command: BuiltinCommand::Paste,
    },
    CommandDefinition {
        name: "toggle-comment",
        arguments: &[],
        command: BuiltinCommand::ToggleComment,
    },
    CommandDefinition {
        name: "search",
        arguments: &[],
        command: BuiltinCommand::Search,
    },
    CommandDefinition {
        name: "language-mode",
        arguments: &[CommandArgumentDefinition {
            name: "mode",
            argument_type: CommandArgumentType::String,
            default: None,
        }],
        command: BuiltinCommand::SetLanguageMode,
    },
    CommandDefinition {
        name: "ui-theme",
        arguments: &[CommandArgumentDefinition {
            name: "name",
            argument_type: CommandArgumentType::String,
            default: Some(CommandDefault::Raw("")),
        }],
        command: BuiltinCommand::UiTheme,
    },
    CommandDefinition {
        name: "syntax-theme",
        arguments: &[CommandArgumentDefinition {
            name: "name",
            argument_type: CommandArgumentType::String,
            default: Some(CommandDefault::Raw("")),
        }],
        command: BuiltinCommand::SyntaxTheme,
    },
    CommandDefinition {
        name: "set-indent",
        arguments: &[
            CommandArgumentDefinition {
                name: "character",
                argument_type: CommandArgumentType::String,
                default: None,
            },
            CommandArgumentDefinition {
                name: "width",
                argument_type: CommandArgumentType::String,
                default: None,
            },
        ],
        command: BuiltinCommand::SetIndent,
    },
    CommandDefinition {
        name: "undo",
        arguments: &[],
        command: BuiltinCommand::Undo,
    },
    CommandDefinition {
        name: "redo",
        arguments: &[],
        command: BuiltinCommand::Redo,
    },
    CommandDefinition {
        name: "macro-record",
        arguments: &[],
        command: BuiltinCommand::MacroRecord,
    },
    CommandDefinition {
        name: "macro-stop",
        arguments: &[],
        command: BuiltinCommand::MacroStop,
    },
    CommandDefinition {
        name: "macro-clear",
        arguments: &[],
        command: BuiltinCommand::MacroClear,
    },
    CommandDefinition {
        name: "wrap",
        arguments: &[CommandArgumentDefinition {
            name: "enabled",
            argument_type: CommandArgumentType::Boolean,
            default: Some(CommandDefault::Raw("toggle")),
        }],
        command: BuiltinCommand::SetWrap,
    },
    CommandDefinition {
        name: "sticky-scroll",
        arguments: &[CommandArgumentDefinition {
            name: "enabled",
            argument_type: CommandArgumentType::Boolean,
            default: Some(CommandDefault::Raw("toggle")),
        }],
        command: BuiltinCommand::SetStickyScroll,
    },
    CommandDefinition {
        name: "selection-style",
        arguments: &[CommandArgumentDefinition {
            name: "style",
            argument_type: CommandArgumentType::String,
            default: None,
        }],
        command: BuiltinCommand::SetSelectionStyle,
    },
    CommandDefinition {
        name: "sticky-scroll-lines",
        arguments: &[CommandArgumentDefinition {
            name: "count",
            argument_type: CommandArgumentType::String,
            default: None,
        }],
        command: BuiltinCommand::SetStickyScrollLines,
    },
    CommandDefinition {
        name: "clipboard-copy",
        arguments: &[],
        command: BuiltinCommand::ClipboardCopy,
    },
    CommandDefinition {
        name: "clipboard-cut",
        arguments: &[],
        command: BuiltinCommand::ClipboardCut,
    },
    CommandDefinition {
        name: "clipboard-paste",
        arguments: &[],
        command: BuiltinCommand::ClipboardPaste,
    },
    CommandDefinition {
        name: "cut-to-line-end",
        arguments: &[],
        command: BuiltinCommand::CutToLineEnd,
    },
    CommandDefinition {
        name: "line-number",
        arguments: &[CommandArgumentDefinition {
            name: "enabled",
            argument_type: CommandArgumentType::Boolean,
            default: Some(CommandDefault::Raw("toggle")),
        }],
        command: BuiltinCommand::SetLineNumber,
    },
    CommandDefinition {
        name: "last-key",
        arguments: &[],
        command: BuiltinCommand::ToggleLastKeyDisplay,
    },
    CommandDefinition {
        name: "syntax-info",
        arguments: &[CommandArgumentDefinition {
            name: "enabled",
            argument_type: CommandArgumentType::Boolean,
            default: Some(CommandDefault::Raw("toggle")),
        }],
        command: BuiltinCommand::SetSyntaxInfo,
    },
    CommandDefinition {
        name: "line-start",
        arguments: &[],
        command: BuiltinCommand::LineStart,
    },
    CommandDefinition {
        name: "file-start",
        arguments: &[],
        command: BuiltinCommand::FileStart,
    },
    CommandDefinition {
        name: "file-end",
        arguments: &[],
        command: BuiltinCommand::FileEnd,
    },
    CommandDefinition {
        name: "select",
        arguments: &[CommandArgumentDefinition {
            name: "range",
            argument_type: CommandArgumentType::String,
            default: None,
        }],
        command: BuiltinCommand::Select,
    },
    CommandDefinition {
        name: "select-all",
        arguments: &[],
        command: BuiltinCommand::SelectAll,
    },
    CommandDefinition {
        name: "set-mark",
        arguments: &[],
        command: BuiltinCommand::SetMark,
    },
    CommandDefinition {
        name: "goto-mark",
        arguments: &[],
        command: BuiltinCommand::GotoMark,
    },
    CommandDefinition {
        name: "select-to-mark",
        arguments: &[],
        command: BuiltinCommand::SelectToMark,
    },
    CommandDefinition {
        name: "exchange-point-and-mark",
        arguments: &[],
        command: BuiltinCommand::ExchangePointAndMark,
    },
    CommandDefinition {
        name: "goto-line",
        arguments: &[CommandArgumentDefinition {
            name: "line",
            argument_type: CommandArgumentType::String,
            default: None,
        }],
        command: BuiltinCommand::GoToLine,
    },
    CommandDefinition {
        name: "comment",
        arguments: &[],
        command: BuiltinCommand::ToggleComment,
    },
    CommandDefinition {
        name: "insert-text",
        arguments: &[CommandArgumentDefinition {
            name: "text",
            argument_type: CommandArgumentType::String,
            default: None,
        }],
        command: BuiltinCommand::InsertText,
    },
    CommandDefinition {
        name: "line-home",
        arguments: &[],
        command: BuiltinCommand::LineHome,
    },
    CommandDefinition {
        name: "line-end",
        arguments: &[],
        command: BuiltinCommand::LineEnd,
    },
];

fn tokenize_command_line(input: &str) -> Result<Vec<String>, String> {
    let mut tokens = Vec::new();
    let mut token = String::new();
    let mut quote = None;
    let mut started = false;
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if let Some(quote_char) = quote {
            if ch == quote_char {
                quote = None;
            } else if ch == '\\' {
                if let Some(&next) = chars.peek() {
                    let escaped = match (quote_char, next) {
                        ('"', 't') => Some('\t'),
                        ('"', 'n') => Some('\n'),
                        ('"', 'r') => Some('\r'),
                        ('"', '"') | ('"', '\\') | ('\'', '\\') | ('\'', '\'') => Some(next),
                        _ => None,
                    };
                    if let Some(escaped) = escaped {
                        chars.next();
                        token.push(escaped);
                    } else {
                        token.push(ch);
                    }
                } else {
                    token.push(ch);
                }
            } else {
                token.push(ch);
            }
            started = true;
        } else if ch == '\'' || ch == '"' {
            quote = Some(ch);
            started = true;
        } else if ch.is_whitespace() {
            if started {
                tokens.push(std::mem::take(&mut token));
                started = false;
            }
        } else {
            token.push(ch);
            started = true;
        }
    }
    if let Some(quote_char) = quote {
        return Err(format!("Unclosed {quote_char} quote"));
    }
    if started {
        tokens.push(token);
    }
    Ok(tokens)
}

fn parse_argument(
    definition: &CommandArgumentDefinition,
    raw: &str,
) -> Result<CommandArgumentValue, String> {
    match definition.argument_type {
        CommandArgumentType::Boolean => match raw {
            "true" => Ok(CommandArgumentValue::Boolean(true)),
            "false" => Ok(CommandArgumentValue::Boolean(false)),
            "toggle" => Ok(CommandArgumentValue::Toggle),
            _ => Err(format!(
                "Argument '{}' must be true, false, or toggle",
                definition.name
            )),
        },
        CommandArgumentType::String => Ok(CommandArgumentValue::String(raw.to_owned())),
    }
}

pub(crate) fn parse_command_line(
    input: &str,
    show_line_numbers: bool,
) -> Result<EditorCommand, String> {
    parse_command_line_with_aliases(input, show_line_numbers, &[], 0)
}

pub(crate) fn parse_command_line_with_aliases(
    input: &str,
    show_line_numbers: bool,
    aliases: &[(String, String)],
    depth: usize,
) -> Result<EditorCommand, String> {
    if depth > 32 {
        return Err("Alias expansion exceeded 32 levels".to_owned());
    }
    let mut tokens = tokenize_command_line(input)?;
    if tokens.is_empty() {
        return Err("Enter a command".to_owned());
    }
    if tokens[0] == "replace" || tokens[0] == "replace-regex" {
        let command = tokens[0].clone();
        if tokens.len() != 3 {
            return Err(format!("{command}: expected search and replacement"));
        }
        let mode = if command == "replace-regex" {
            ReplaceMode::Regex
        } else {
            ReplaceMode::Literal
        };
        return Ok(EditorCommand::Replace(
            mode,
            tokens.remove(1),
            tokens.remove(1),
        ));
    }
    if let Some((_, target)) = aliases.iter().find(|(name, _)| name == &tokens[0]) {
        let suffix = input
            .trim_start()
            .strip_prefix(&tokens[0])
            .unwrap_or_default();
        let expanded = format!("{target}{suffix}");
        return parse_command_line_with_aliases(&expanded, show_line_numbers, aliases, depth + 1);
    }
    if tokens[0] == "macro-play" {
        if tokens.len() > 2 {
            return Err("macro-play: accepts at most one argument".to_owned());
        }
        let count = tokens.get(1).map_or(Ok(1), |value| {
            value
                .parse::<usize>()
                .map_err(|_| "macro-play: count must be an integer".to_owned())
        })?;
        if !(1..=MACRO_REPEAT_LIMIT).contains(&count) {
            return Err(format!(
                "macro-play: count must be between 1 and {MACRO_REPEAT_LIMIT}"
            ));
        }
        return Ok(EditorCommand::MacroPlay(count));
    }

    // Keep the original line-number commands working as aliases.
    if tokens.as_slice() == ["set", "number"] {
        tokens = vec!["line-number".to_owned(), "true".to_owned()];
    } else if tokens.as_slice() == ["set", "nonumber"] {
        tokens = vec!["line-number".to_owned(), "false".to_owned()];
    }

    let name = &tokens[0];
    let definition = COMMAND_DEFINITIONS
        .iter()
        .find(|definition| definition.name == name)
        .ok_or_else(|| format!("Unknown command: {name}"))?;
    if tokens.len() > definition.arguments.len() + 1 {
        return Err(format!("{name}: too many arguments"));
    }

    let mut values = Vec::with_capacity(definition.arguments.len());
    for (index, argument) in definition.arguments.iter().enumerate() {
        let value = if let Some(raw) = tokens.get(index + 1) {
            parse_argument(argument, raw)?
        } else if let Some(default) = &argument.default {
            match default {
                CommandDefault::Raw(value) => parse_argument(argument, value)?,
            }
        } else {
            return Err(format!("{name}: missing argument '{}'", argument.name));
        };
        values.push(value);
    }

    match definition.command {
        BuiltinCommand::Undo => Ok(EditorCommand::Undo),
        BuiltinCommand::Quit => Ok(EditorCommand::Quit),
        BuiltinCommand::Save => Ok(EditorCommand::Save),
        BuiltinCommand::ShowKeybindings => Ok(EditorCommand::ShowKeybindings),
        BuiltinCommand::ShowLastError => Ok(EditorCommand::ShowLastError),
        BuiltinCommand::StartSearch => Ok(EditorCommand::StartSearch),
        BuiltinCommand::MoveLeft => Ok(EditorCommand::MoveLeft),
        BuiltinCommand::MoveRight => Ok(EditorCommand::MoveRight),
        BuiltinCommand::MoveUp => Ok(EditorCommand::MoveUp),
        BuiltinCommand::MoveDown => Ok(EditorCommand::MoveDown),
        BuiltinCommand::PageUp => Ok(EditorCommand::PageUp),
        BuiltinCommand::PageDown => Ok(EditorCommand::PageDown),
        BuiltinCommand::LineHome => Ok(EditorCommand::LineHome),
        BuiltinCommand::LineEnd => Ok(EditorCommand::LineEnd),
        BuiltinCommand::Indent => Ok(EditorCommand::Indent),
        BuiltinCommand::Unindent => Ok(EditorCommand::Unindent),
        BuiltinCommand::Backspace => Ok(EditorCommand::Backspace),
        BuiltinCommand::Delete => Ok(EditorCommand::Delete),
        BuiltinCommand::Newline => Ok(EditorCommand::Newline),
        BuiltinCommand::CopyDocument => Ok(EditorCommand::CopyDocument),
        BuiltinCommand::Cut => Ok(EditorCommand::Cut),
        BuiltinCommand::Paste => Ok(EditorCommand::Paste),
        BuiltinCommand::ToggleComment => Ok(EditorCommand::ToggleComment),
        BuiltinCommand::Search => Ok(EditorCommand::StartSearch),
        BuiltinCommand::Redo => Ok(EditorCommand::Redo),
        BuiltinCommand::MacroRecord => Ok(EditorCommand::MacroRecord),
        BuiltinCommand::MacroStop => Ok(EditorCommand::MacroStop),
        BuiltinCommand::MacroClear => Ok(EditorCommand::MacroClear),
        BuiltinCommand::SetWrap => match values.into_iter().next() {
            Some(CommandArgumentValue::Boolean(value)) => Ok(EditorCommand::SetWrap(value)),
            Some(CommandArgumentValue::Toggle) => Ok(EditorCommand::ToggleWrap),
            _ => Err("wrap: expected a boolean argument".to_owned()),
        },
        BuiltinCommand::SetStickyScroll => match values.into_iter().next() {
            Some(CommandArgumentValue::Boolean(value)) => Ok(EditorCommand::SetStickyScroll(value)),
            Some(CommandArgumentValue::Toggle) => Ok(EditorCommand::ToggleStickyScroll),
            _ => Err("sticky-scroll: expected a boolean argument".to_owned()),
        },
        BuiltinCommand::SetSelectionStyle => match values.into_iter().next() {
            Some(CommandArgumentValue::String(value)) if value == "reverse" => Ok(
                EditorCommand::SetSelectionStyle(crate::config::SelectionStyle::Reverse),
            ),
            Some(CommandArgumentValue::String(value)) if value == "theme" => Ok(
                EditorCommand::SetSelectionStyle(crate::config::SelectionStyle::Theme),
            ),
            _ => Err("selection-style: expected 'reverse' or 'theme'".to_owned()),
        },
        BuiltinCommand::SetStickyScrollLines => match values.into_iter().next() {
            Some(CommandArgumentValue::String(value)) => value
                .parse::<usize>()
                .ok()
                .filter(|count| (1..=20).contains(count))
                .map(EditorCommand::SetStickyScrollLines)
                .ok_or_else(|| "sticky-scroll-lines: expected an integer from 1 to 20".to_owned()),
            _ => Err("sticky-scroll-lines: expected an integer from 1 to 20".to_owned()),
        },
        BuiltinCommand::SetLineNumber => match values.into_iter().next() {
            Some(CommandArgumentValue::Boolean(value)) => Ok(EditorCommand::SetLineNumber(value)),
            Some(CommandArgumentValue::Toggle) => {
                Ok(EditorCommand::SetLineNumber(!show_line_numbers))
            }
            _ => Err("line-number: expected a boolean argument".to_owned()),
        },
        BuiltinCommand::ToggleLastKeyDisplay => Ok(EditorCommand::ToggleLastKeyDisplay),
        BuiltinCommand::SetSyntaxInfo => match values.into_iter().next() {
            Some(CommandArgumentValue::Boolean(value)) => Ok(EditorCommand::SetSyntaxInfo(value)),
            Some(CommandArgumentValue::Toggle) => Ok(EditorCommand::ToggleSyntaxInfo),
            _ => Err("syntax-info: expected a boolean argument".to_owned()),
        },
        BuiltinCommand::ClipboardCopy => Ok(EditorCommand::ClipboardCopy),
        BuiltinCommand::ClipboardCut => Ok(EditorCommand::ClipboardCut),
        BuiltinCommand::ClipboardPaste => Ok(EditorCommand::ClipboardPaste),
        BuiltinCommand::CutToLineEnd => Ok(EditorCommand::CutToLineEnd),
        BuiltinCommand::LineStart => Ok(EditorCommand::LineStart),
        BuiltinCommand::FileStart => Ok(EditorCommand::FileStart),
        BuiltinCommand::FileEnd => Ok(EditorCommand::FileEnd),
        BuiltinCommand::Select => match values.into_iter().next() {
            Some(CommandArgumentValue::String(value)) => {
                crate::selection_range::SelectionRange::parse(&value).map(EditorCommand::Select)
            }
            _ => Err("select: expected a range".into()),
        },
        BuiltinCommand::SelectAll => {
            crate::selection_range::SelectionRange::parse("1..end").map(EditorCommand::Select)
        }
        BuiltinCommand::SetMark => Ok(EditorCommand::SetMark),
        BuiltinCommand::GotoMark => Ok(EditorCommand::GotoMark),
        BuiltinCommand::SelectToMark => Ok(EditorCommand::SelectToMark),
        BuiltinCommand::ExchangePointAndMark => Ok(EditorCommand::ExchangePointAndMark),
        BuiltinCommand::GoToLine => match values.into_iter().next() {
            Some(CommandArgumentValue::String(value)) => {
                let line = value
                    .parse::<usize>()
                    .map_err(|_| "goto-line: line must be a positive integer".to_owned())?;
                if line == 0 {
                    return Err("goto-line: line must be a positive integer".to_owned());
                }
                Ok(EditorCommand::GoToLine(line))
            }
            _ => Err("goto-line: expected a line number".to_owned()),
        },
        BuiltinCommand::InsertText => match values.into_iter().next() {
            Some(CommandArgumentValue::String(value)) => Ok(EditorCommand::InsertText(value)),
            _ => Err("insert-text: expected a string argument".to_owned()),
        },
        BuiltinCommand::SetIndent => {
            let mut values = values.into_iter();
            let character = match values.next() {
                Some(CommandArgumentValue::String(value)) if value == "space" || value == "tab" => {
                    value
                }
                _ => return Err("set-indent: expected space or tab".into()),
            };
            let width = match values.next() {
                Some(CommandArgumentValue::String(value)) => value
                    .parse::<usize>()
                    .ok()
                    .filter(|width| (1..=16).contains(width))
                    .ok_or_else(|| "set-indent: width must be between 1 and 16".to_owned())?,
                _ => return Err("set-indent: missing width".into()),
            };
            Ok(EditorCommand::SetIndent(character, width))
        }
        BuiltinCommand::SetLanguageMode => match values.into_iter().next() {
            Some(CommandArgumentValue::String(value)) => {
                let name = match value.as_str() {
                    "js" => "javascript",
                    "objc" => "objective-c",
                    "objc++" => "objective-cpp",
                    name => name,
                };
                language_mode_from_command_name(name)
                    .map(EditorCommand::SetLanguageMode)
                    .ok_or_else(|| {
                        "language-mode: unknown mode (run language-mode without an argument to choose)"
                            .into()
                    })
            }
            _ => Err("language-mode: missing mode".into()),
        },
        BuiltinCommand::UiTheme => match values.into_iter().next() {
            Some(CommandArgumentValue::String(name)) => Ok(EditorCommand::UiTheme(name)),
            _ => Err("ui-theme: expected a theme name".to_owned()),
        },
        BuiltinCommand::SyntaxTheme => match values.into_iter().next() {
            Some(CommandArgumentValue::String(name)) => Ok(EditorCommand::SyntaxTheme(name)),
            _ => Err("syntax-theme: expected a theme name".to_owned()),
        },
    }
}

#[cfg(test)]
mod tests;
