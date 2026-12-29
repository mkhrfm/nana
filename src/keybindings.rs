use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Editor,
    Command,
    Search,
    SaveAs,
}

impl Mode {
    const ALL: [Self; 4] = [Self::Editor, Self::Command, Self::Search, Self::SaveAs];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Editor => "editor",
            Self::Command => "command",
            Self::Search => "search",
            Self::SaveAs => "save-as",
        }
    }

    pub(crate) fn cycle(self, reverse: bool) -> Self {
        let index = Self::ALL.iter().position(|mode| *mode == self).unwrap();
        let step = if reverse { Self::ALL.len() - 1 } else { 1 };
        Self::ALL[(index + step) % Self::ALL.len()]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Quit,
    Save,
    Undo,
    Redo,
    OpenCommand,
    StartSearch,
    MoveLeft,
    MoveRight,
    MoveUp,
    MoveDown,
    PageUp,
    PageDown,
    LineHome,
    LineEnd,
    FileStart,
    FileEnd,
    Indent,
    Unindent,
    Backspace,
    Delete,
    Newline,
    Copy,
    Cut,
    CutToLineEnd,
    Paste,
    ClipboardCopy,
    ClipboardCut,
    ClipboardPaste,
    ToggleComment,
    Complete,
    Execute,
    Cancel,
    Accept,
    NextMatch,
    PreviousMatch,
    HistoryPrevious,
    HistoryNext,
    CycleSearchMode,
    Alias(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Stroke {
    code: KeyCode,
    modifiers: KeyModifiers,
}

impl Stroke {
    fn new(code: KeyCode, modifiers: KeyModifiers) -> Self {
        let code = match code {
            KeyCode::Char(ch) if modifiers.contains(KeyModifiers::SHIFT) => {
                KeyCode::Char(ch.to_ascii_lowercase())
            }
            code => code,
        };
        Self { code, modifiers }
    }

    fn from_event(mode: Mode, key: KeyEvent) -> Self {
        Self::new(key.code, key.modifiers).normalized_for(mode)
    }

    fn normalized_for(self, mode: Mode) -> Self {
        match (mode, self.code) {
            (Mode::Editor, KeyCode::Char('\t')) => Self::new(KeyCode::Tab, self.modifiers),
            (Mode::Editor, KeyCode::BackTab) => {
                Self::new(KeyCode::Tab, self.modifiers | KeyModifiers::SHIFT)
            }
            _ => self,
        }
    }

    fn parse(value: &str) -> Result<Self, String> {
        let mut parts = value.split('+').collect::<Vec<_>>();
        let key_name = parts.pop().unwrap_or_default();
        if key_name.is_empty() {
            return Err("missing key name".into());
        }
        let mut modifiers = KeyModifiers::NONE;
        for part in parts {
            let modifier = match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => KeyModifiers::CONTROL,
                "shift" => KeyModifiers::SHIFT,
                "alt" => KeyModifiers::ALT,
                "super" => KeyModifiers::SUPER,
                "hyper" => KeyModifiers::HYPER,
                "meta" => KeyModifiers::META,
                _ => return Err(format!("unknown modifier '{part}'")),
            };
            if modifiers.contains(modifier) {
                return Err(format!("duplicate modifier '{part}'"));
            }
            modifiers |= modifier;
        }
        let lowered = key_name.to_ascii_lowercase();
        let code = match lowered.as_str() {
            "enter" | "return" => KeyCode::Enter,
            "esc" | "escape" => KeyCode::Esc,
            "tab" => KeyCode::Tab,
            "backtab" => KeyCode::BackTab,
            "left" => KeyCode::Left,
            "right" => KeyCode::Right,
            "up" => KeyCode::Up,
            "down" => KeyCode::Down,
            "pageup" | "page-up" => KeyCode::PageUp,
            "pagedown" | "page-down" => KeyCode::PageDown,
            "home" => KeyCode::Home,
            "end" => KeyCode::End,
            "backspace" => KeyCode::Backspace,
            "delete" | "del" => KeyCode::Delete,
            "insert" | "ins" => KeyCode::Insert,
            "null" => KeyCode::Null,
            "space" => KeyCode::Char(' '),
            "plus" => KeyCode::Char('+'),
            "minus" => KeyCode::Char('-'),
            _ if lowered
                .strip_prefix('f')
                .and_then(|number| number.parse::<u8>().ok())
                .is_some_and(|number| (1..=24).contains(&number)) =>
            {
                lowered[1..]
                    .parse::<u8>()
                    .ok()
                    .filter(|number| (1..=24).contains(number))
                    .map(KeyCode::F)
                    .ok_or_else(|| format!("unknown key '{key_name}'"))?
            }
            _ => {
                let mut chars = key_name.chars();
                match (chars.next(), chars.next()) {
                    (Some(ch), None) => KeyCode::Char(ch),
                    _ => return Err(format!("unknown key '{key_name}'")),
                }
            }
        };
        Ok(Self::new(code, modifiers))
    }

    fn label(self) -> String {
        let mut parts = Vec::new();
        if self.modifiers.contains(KeyModifiers::CONTROL) {
            parts.push("ctrl".to_owned());
        }
        if self.modifiers.contains(KeyModifiers::SHIFT) {
            parts.push("shift".to_owned());
        }
        if self.modifiers.contains(KeyModifiers::ALT) {
            parts.push("alt".to_owned());
        }
        if self.modifiers.contains(KeyModifiers::SUPER) {
            parts.push("super".to_owned());
        }
        if self.modifiers.contains(KeyModifiers::HYPER) {
            parts.push("hyper".to_owned());
        }
        if self.modifiers.contains(KeyModifiers::META) {
            parts.push("meta".to_owned());
        }
        let name = match self.code {
            KeyCode::Enter => "enter".into(),
            KeyCode::Esc => "esc".into(),
            KeyCode::Tab => "tab".into(),
            KeyCode::BackTab => "backtab".into(),
            KeyCode::Left => "left".into(),
            KeyCode::Right => "right".into(),
            KeyCode::Up => "up".into(),
            KeyCode::Down => "down".into(),
            KeyCode::PageUp => "pageup".into(),
            KeyCode::PageDown => "pagedown".into(),
            KeyCode::Home => "home".into(),
            KeyCode::End => "end".into(),
            KeyCode::Backspace => "backspace".into(),
            KeyCode::Delete => "delete".into(),
            KeyCode::Insert => "insert".into(),
            KeyCode::Null => "null".into(),
            KeyCode::F(number) => format!("f{number}"),
            KeyCode::Char(' ') => "space".into(),
            KeyCode::Char('+') => "plus".into(),
            KeyCode::Char(ch) => ch.to_string(),
            other => format!("{other:?}").to_ascii_lowercase(),
        };
        parts.push(name);
        parts.join("+")
    }
}

/// Formats a terminal key event using the same notation accepted by config.toml.
pub fn format_key_event(key: KeyEvent) -> String {
    Stroke::new(key.code, key.modifiers).label()
}

#[derive(Clone, Debug)]
pub struct Keybindings {
    maps: HashMap<Mode, HashMap<Stroke, Action>>,
    aliases: Vec<(String, String)>,
    configured_aliases: HashSet<(Mode, usize)>,
    cut_uses_system_clipboard: bool,
}

pub(crate) struct BindingRow<'a> {
    pub name: &'a str,
    pub description: Cow<'a, str>,
    pub keys: Vec<String>,
    pub matching_key: Option<usize>,
}

impl Default for Keybindings {
    fn default() -> Self {
        Self::with_system_clipboard(false)
    }
}

impl Keybindings {
    fn with_system_clipboard(system_clipboard: bool) -> Self {
        Self::clipboard_defaults(system_clipboard, false)
    }

    fn clipboard_defaults(system_clipboard: bool, osc52: bool) -> Self {
        let mut result = Self {
            maps: HashMap::from([
                (Mode::Editor, HashMap::new()),
                (Mode::Command, HashMap::new()),
                (Mode::Search, HashMap::new()),
                (Mode::SaveAs, HashMap::new()),
            ]),
            aliases: Vec::new(),
            configured_aliases: HashSet::new(),
            cut_uses_system_clipboard: system_clipboard || osc52,
        };
        use Action::*;
        use KeyCode::*;
        let (copy_action, cut_action) = if system_clipboard || osc52 {
            (ClipboardCopy, ClipboardCut)
        } else {
            (Copy, Cut)
        };
        let paste_action = if system_clipboard {
            ClipboardPaste
        } else {
            Paste
        };
        let (ctrl, none, shift) = (
            KeyModifiers::CONTROL,
            KeyModifiers::NONE,
            KeyModifiers::SHIFT,
        );
        let mut bind = |mode, code, modifiers, action| {
            let stroke = if mode == Mode::Editor && code == BackTab {
                Stroke::new(Tab, modifiers | KeyModifiers::SHIFT)
            } else {
                Stroke::new(code, modifiers)
            };
            result.maps.get_mut(&mode).unwrap().insert(stroke, action);
        };

        for (ch, action) in [
            ('q', Quit),
            ('s', Save),
            ('z', Undo),
            ('y', Redo),
            ('r', OpenCommand),
            ('g', StartSearch),
            ('j', Action::PageDown),
            ('u', Action::PageUp),
            ('n', MoveDown),
            ('p', MoveUp),
            ('f', MoveRight),
            ('b', MoveLeft),
            ('c', copy_action),
            ('x', cut_action),
            ('k', CutToLineEnd),
            ('v', paste_action),
            ('l', ToggleComment),
            ('w', Complete),
            ('e', LineEnd),
            ('a', LineHome),
            ('h', Action::Backspace),
            ('d', Action::Delete),
        ] {
            bind(Mode::Editor, Char(ch), ctrl, action);
        }
        bind(Mode::Editor, Char('['), ctrl, Cancel);
        bind(Mode::Editor, Esc, none, Cancel);
        bind(Mode::Editor, Home, ctrl, FileStart);
        bind(Mode::Editor, End, ctrl, FileEnd);
        for (code, action) in [
            (Left, MoveLeft),
            (Right, MoveRight),
            (Up, MoveUp),
            (Down, MoveDown),
            (KeyCode::PageUp, Action::PageUp),
            (KeyCode::PageDown, Action::PageDown),
            (Home, LineHome),
            (End, LineEnd),
            (KeyCode::Backspace, Action::Backspace),
            (KeyCode::Delete, Action::Delete),
            (Enter, Newline),
        ] {
            bind(Mode::Editor, code, none, action);
        }
        bind(Mode::Editor, KeyCode::Backspace, ctrl, Action::Backspace);
        bind(Mode::Editor, Tab, none, Indent);
        bind(Mode::Editor, Tab, shift, Unindent);
        bind(Mode::Editor, Left, shift, MoveLeft);
        bind(Mode::Editor, Right, shift, MoveRight);
        bind(Mode::Editor, Up, shift, MoveUp);
        bind(Mode::Editor, Down, shift, MoveDown);
        bind(Mode::Editor, KeyCode::PageUp, shift, Action::PageUp);
        bind(Mode::Editor, KeyCode::PageDown, shift, Action::PageDown);
        bind(Mode::Editor, Home, shift, LineHome);
        bind(Mode::Editor, End, shift, LineEnd);
        bind(Mode::Editor, Home, ctrl | shift, FileStart);
        bind(Mode::Editor, End, ctrl | shift, FileEnd);

        bind(Mode::Command, Enter, none, Execute);
        for (code, modifiers) in [(Esc, none), (Esc, ctrl), (Char('['), ctrl)] {
            bind(Mode::Command, code, modifiers, Cancel);
        }
        bind(Mode::Command, Char('c'), ctrl, copy_action);
        bind(Mode::Command, Char('x'), ctrl, cut_action);
        bind(Mode::Command, Char('v'), ctrl, paste_action);
        for (code, modifiers, action) in [
            (KeyCode::Backspace, none, Action::Backspace),
            (KeyCode::Backspace, ctrl, Action::Backspace),
            (KeyCode::Delete, none, Action::Delete),
            (KeyCode::Delete, ctrl, Action::Delete),
            (Char('h'), ctrl, Action::Backspace),
            (Char('d'), ctrl, Action::Delete),
            (Tab, none, Complete),
            (Up, none, HistoryPrevious),
            (Up, ctrl, HistoryPrevious),
            (Char('p'), ctrl, HistoryPrevious),
            (Down, none, HistoryNext),
            (Down, ctrl, HistoryNext),
            (Char('n'), ctrl, HistoryNext),
            (Left, none, MoveLeft),
            (Left, ctrl, MoveLeft),
            (Char('b'), ctrl, MoveLeft),
            (Right, none, MoveRight),
            (Right, ctrl, MoveRight),
            (Char('f'), ctrl, MoveRight),
            (Home, none, LineHome),
            (Home, ctrl, LineHome),
            (Char('a'), ctrl, LineHome),
            (End, none, LineEnd),
            (End, ctrl, LineEnd),
            (Char('e'), ctrl, LineEnd),
        ] {
            bind(Mode::Command, code, modifiers, action);
        }
        bind(Mode::Command, Left, shift, MoveLeft);
        bind(Mode::Command, Right, shift, MoveRight);
        bind(Mode::Command, Home, shift, LineHome);
        bind(Mode::Command, End, shift, LineEnd);

        bind(Mode::SaveAs, Enter, none, Execute);
        for (code, modifiers) in [(Esc, none), (Esc, ctrl), (Char('['), ctrl)] {
            bind(Mode::SaveAs, code, modifiers, Cancel);
        }
        bind(Mode::SaveAs, Char('c'), ctrl, copy_action);
        bind(Mode::SaveAs, Char('x'), ctrl, cut_action);
        bind(Mode::SaveAs, Char('v'), ctrl, paste_action);
        for (code, modifiers, action) in [
            (KeyCode::Backspace, none, Action::Backspace),
            (KeyCode::Backspace, ctrl, Action::Backspace),
            (KeyCode::Delete, none, Action::Delete),
            (KeyCode::Delete, ctrl, Action::Delete),
            (Char('h'), ctrl, Action::Backspace),
            (Char('d'), ctrl, Action::Delete),
            (Tab, none, Complete),
            (Left, none, MoveLeft),
            (Left, ctrl, MoveLeft),
            (Char('b'), ctrl, MoveLeft),
            (Right, none, MoveRight),
            (Right, ctrl, MoveRight),
            (Char('f'), ctrl, MoveRight),
            (Home, none, LineHome),
            (Home, ctrl, LineHome),
            (Char('a'), ctrl, LineHome),
            (End, none, LineEnd),
            (End, ctrl, LineEnd),
            (Char('e'), ctrl, LineEnd),
        ] {
            bind(Mode::SaveAs, code, modifiers, action);
        }
        bind(Mode::SaveAs, Left, shift, MoveLeft);
        bind(Mode::SaveAs, Right, shift, MoveRight);
        bind(Mode::SaveAs, Home, shift, LineHome);
        bind(Mode::SaveAs, End, shift, LineEnd);

        bind(Mode::Search, Enter, none, Accept);
        for (code, modifiers) in [(Esc, none), (Esc, ctrl), (Char('['), ctrl)] {
            bind(Mode::Search, code, modifiers, Cancel);
        }
        bind(Mode::Search, Char('c'), ctrl, copy_action);
        bind(Mode::Search, Char('x'), ctrl, cut_action);
        bind(Mode::Search, Char('v'), ctrl, paste_action);
        for (code, modifiers, action) in [
            (Left, none, MoveLeft),
            (Left, shift, MoveLeft),
            (Right, none, MoveRight),
            (Right, shift, MoveRight),
            (Home, none, LineHome),
            (Home, shift, LineHome),
            (End, none, LineEnd),
            (End, shift, LineEnd),
            (Char('b'), ctrl, MoveLeft),
            (Char('f'), ctrl, MoveRight),
            (Char('a'), ctrl, LineHome),
            (Char('e'), ctrl, LineEnd),
            (KeyCode::Backspace, none, Action::Backspace),
            (KeyCode::Backspace, ctrl, Action::Backspace),
            (Char('h'), ctrl, Action::Backspace),
            (KeyCode::Delete, none, Action::Delete),
            (KeyCode::Delete, ctrl, Action::Delete),
            (Char('d'), ctrl, Action::Delete),
            (Up, none, NextMatch),
            (Char('n'), ctrl, NextMatch),
            (Down, none, PreviousMatch),
            (Char('p'), ctrl, PreviousMatch),
            (KeyCode::PageUp, none, HistoryPrevious),
            (Char('u'), ctrl, HistoryPrevious),
            (KeyCode::PageDown, none, HistoryNext),
            (Char('j'), ctrl, HistoryNext),
            (Char('g'), ctrl, CycleSearchMode),
        ] {
            bind(Mode::Search, code, modifiers, action);
        }
        result
    }
}

impl Keybindings {
    pub fn action(&self, mode: Mode, key: KeyEvent) -> Option<Action> {
        let map = self.maps.get(&mode)?;
        let stroke = Stroke::from_event(mode, key);
        if let Some(action) = map.get(&stroke) {
            return Some(*action);
        }
        if matches!(mode, Mode::Command | Mode::SaveAs)
            && stroke.code == KeyCode::Tab
            && key.modifiers.contains(KeyModifiers::CONTROL)
        {
            return None;
        }
        let char_key = matches!(stroke.code, KeyCode::Char(_));
        let fallbacks = match mode {
            Mode::Editor if key.modifiers.contains(KeyModifiers::CONTROL) => {
                vec![KeyModifiers::CONTROL]
            }
            Mode::Editor => vec![key.modifiers & KeyModifiers::SHIFT],
            Mode::Command | Mode::Search | Mode::SaveAs
                if char_key && key.modifiers.contains(KeyModifiers::CONTROL) =>
            {
                vec![KeyModifiers::CONTROL]
            }
            Mode::Command | Mode::Search | Mode::SaveAs if char_key => Vec::new(),
            Mode::Command | Mode::Search | Mode::SaveAs
                if key.modifiers.contains(KeyModifiers::SHIFT) =>
            {
                vec![KeyModifiers::SHIFT, KeyModifiers::NONE]
            }
            Mode::Command | Mode::Search | Mode::SaveAs => vec![KeyModifiers::NONE],
        };
        fallbacks
            .into_iter()
            .find_map(|fallback| map.get(&Stroke::new(stroke.code, fallback)).copied())
    }

    #[cfg(test)]
    pub fn load(text: &str, path: &str) -> Result<Self, String> {
        Self::load_with_system_clipboard(text, path, false)
    }

    pub fn load_with_system_clipboard(
        text: &str,
        path: &str,
        system_clipboard: bool,
    ) -> Result<Self, String> {
        let root: toml::Table = text.parse::<toml::Table>().map_err(|error| {
            let (line, column) = error.span().map_or((1, 1), |span| {
                let prefix = &text[..span.start.min(text.len())];
                (
                    prefix.matches('\n').count() + 1,
                    prefix
                        .rsplit('\n')
                        .next()
                        .unwrap_or_default()
                        .chars()
                        .count()
                        + 1,
                )
            });
            format!("{path}:{line}:{column}: {error}")
        })?;
        let aliases = root
            .get("aliases")
            .map(|value| {
                value
                    .as_table()
                    .ok_or_else(|| format!("{path}: aliases must be a table"))
            })
            .transpose()?
            .cloned()
            .unwrap_or_default();
        let mut alias_values = Vec::new();
        for (name, command) in &aliases {
            if name.is_empty()
                || !name
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
            {
                return Err(format!(
                    "{path}: invalid alias name '{name}' (use ASCII letters, digits, and '-')"
                ));
            }
            let command = command
                .as_str()
                .ok_or_else(|| format!("{path}: alias '{name}' must be a command string"))?;
            alias_values.push((name.clone(), command.to_owned()));
        }
        for name in root.keys() {
            if name != "keybindings"
                && name != "aliases"
                && name != "settings"
                && name != "theme"
                && name != "completion"
            {
                return Err(format!("{path}: unknown top-level key '{name}'"));
            }
        }
        let osc52 = root
            .get("settings")
            .and_then(|v| v.get("common"))
            .and_then(|v| v.get("osc52"))
            .and_then(toml::Value::as_bool)
            == Some(true)
            && crate::clipboard::ssh();
        let mut result = Self::clipboard_defaults(system_clipboard, osc52);
        result.aliases = alias_values;
        let Some(config) = root.get("keybindings") else {
            return Ok(result);
        };
        let config = config
            .as_table()
            .ok_or_else(|| format!("{path}: keybindings must be a table"))?;

        let mut custom = HashMap::<(Mode, Stroke), Action>::new();
        let mut overrides = Vec::<(Mode, Action, Vec<Stroke>)>::new();
        let mut tables = Vec::new();
        if let Some(table) = config.get("common") {
            tables.push(("common", table, true));
        }
        for (mode_name, table) in config {
            if mode_name != "common" {
                tables.push((mode_name.as_str(), table, false));
            }
        }
        let mut common_done = false;
        for (mode_name, table, common) in tables {
            if common {
                let table = table
                    .as_table()
                    .ok_or_else(|| format!("{path}: [keybindings.common] must be a table"))?;
                for (operation, keys) in table {
                    let modes = Mode::ALL
                        .into_iter()
                        .filter(|mode| {
                            parse_action(*mode, operation).is_some()
                                || result.aliases.iter().any(|(name, _)| name == operation)
                        })
                        .collect::<Vec<_>>();
                    if modes.contains(&Mode::Editor) {
                        match operation.as_str() {
                            "cut" => result.cut_uses_system_clipboard = false,
                            "clipboard-cut" => result.cut_uses_system_clipboard = true,
                            _ => {}
                        }
                    }
                    if modes.is_empty() {
                        return Err(format!(
                            "{path}: unknown common operation '{operation}' in [keybindings.common]"
                        ));
                    }
                    let keys = keys.as_array().ok_or_else(|| {
                        format!("{path}: [keybindings.common].{operation} must be an array of key strings")
                    })?;
                    let parsed = keys.iter().map(|key| -> Result<Stroke, String> {
                        let key = key.as_str().ok_or_else(|| format!("{path}: key in [keybindings.common].{operation} must be a string"))?;
                        Stroke::parse(key).map_err(|error| format!("{path}: invalid key '{key}' in [keybindings.common].{operation}: {error}"))
                    }).collect::<Result<Vec<_>, _>>()?;
                    for mode in modes {
                        let action = parse_action(mode, operation)
                            .or_else(|| {
                                result
                                    .aliases
                                    .iter()
                                    .position(|(name, _)| name == operation)
                                    .map(Action::Alias)
                            })
                            .unwrap();
                        let mode_keys = parsed
                            .iter()
                            .map(|stroke| {
                                if mode == Mode::Editor && stroke.code == KeyCode::BackTab {
                                    Stroke::new(
                                        KeyCode::Tab,
                                        stroke.modifiers | KeyModifiers::SHIFT,
                                    )
                                } else {
                                    *stroke
                                }
                            })
                            .collect::<Vec<_>>();
                        for stroke in &mode_keys {
                            if let Some(previous) = custom.insert((mode, *stroke), action) {
                                return Err(format!(
                                    "{path}: {} is assigned to both '{}' and '{}' in [keybindings.common] for mode '{}'",
                                    stroke.label(),
                                    action_name(mode, previous),
                                    operation,
                                    mode.name()
                                ));
                            }
                        }
                        overrides.push((mode, action, mode_keys));
                    }
                }
                continue;
            }
            if !common_done {
                custom.clear();
                common_done = true;
            }
            let mode = match mode_name {
                "editor" => Mode::Editor,
                "command" => Mode::Command,
                "search" => Mode::Search,
                "save-as" => Mode::SaveAs,
                _ => return Err(format!("{path}: unknown keybindings mode '{mode_name}'")),
            };
            let table = table
                .as_table()
                .ok_or_else(|| format!("{path}: [keybindings.{mode_name}] must be a table"))?;
            for (operation, keys) in table {
                if mode == Mode::Editor {
                    match operation.as_str() {
                        "cut" => result.cut_uses_system_clipboard = false,
                        "clipboard-cut" => result.cut_uses_system_clipboard = true,
                        _ => {}
                    }
                }
                let action = parse_action(mode, operation)
                    .or_else(|| {
                        result
                            .aliases
                            .iter()
                            .position(|(name, _)| name == operation)
                            .map(Action::Alias)
                    })
                    .ok_or_else(|| {
                        format!(
                            "{path}: unknown operation '{operation}' in [keybindings.{mode_name}]"
                        )
                    })?;
                let keys = keys.as_array().ok_or_else(|| {
                    format!("{path}: [keybindings.{mode_name}].{operation} must be an array of key strings")
                })?;
                let parsed = keys.iter().map(|key| -> Result<Stroke, String> {
                    let key = key.as_str().ok_or_else(|| format!("{path}: key in [keybindings.{mode_name}].{operation} must be a string"))?;
                    let stroke = Stroke::parse(key).map_err(|error| format!("{path}: invalid key '{key}' in [keybindings.{mode_name}].{operation}: {error}"))?;
                    Ok(if mode == Mode::Editor && stroke.code == KeyCode::BackTab {
                        Stroke::new(KeyCode::Tab, stroke.modifiers | KeyModifiers::SHIFT)
                    } else {
                        stroke
                    })
                }).collect::<Result<Vec<_>, _>>()?;
                for stroke in &parsed {
                    if let Some(previous) = custom.insert((mode, *stroke), action) {
                        return Err(format!(
                            "{path}: {} is assigned to both '{}' and '{}' in [keybindings.{}]",
                            stroke.label(),
                            action_name(mode, previous),
                            operation,
                            mode.name()
                        ));
                    }
                }
                overrides.push((mode, action, parsed));
            }
        }
        for (mode, action, _) in &overrides {
            result
                .maps
                .get_mut(mode)
                .unwrap()
                .retain(|_, existing| existing != action);
        }
        for (mode, _, strokes) in &overrides {
            let map = result.maps.get_mut(mode).unwrap();
            for stroke in strokes {
                map.remove(stroke);
            }
        }
        for (mode, action, strokes) in overrides {
            if let Action::Alias(index) = action {
                result.configured_aliases.insert((mode, index));
            }
            let map = result.maps.get_mut(&mode).unwrap();
            for stroke in strokes {
                map.insert(stroke, action);
            }
        }
        Ok(result)
    }

    pub fn alias_command(&self, index: usize) -> Option<&str> {
        self.aliases.get(index).map(|(_, command)| command.as_str())
    }

    pub fn aliases(&self) -> &[(String, String)] {
        &self.aliases
    }

    pub fn cut_uses_system_clipboard(&self) -> bool {
        self.cut_uses_system_clipboard
    }

    pub(crate) fn assigned_keys(&self, mode: Mode) -> HashMap<Action, Vec<String>> {
        let mut keys_by_action = HashMap::<Action, Vec<String>>::new();
        for (&stroke, &action) in &self.maps[&mode] {
            if stroke.normalized_for(mode) == stroke {
                keys_by_action
                    .entry(action)
                    .or_default()
                    .push(stroke.label());
            }
        }
        for keys in keys_by_action.values_mut() {
            keys.sort_unstable();
        }
        keys_by_action
    }

    pub(crate) fn matching_rows(&self, mode: Mode, query: &str) -> Vec<BindingRow<'_>> {
        let query = query.trim();
        let normalized_key = Stroke::parse(query)
            .ok()
            .map(|stroke| stroke.normalized_for(mode).label());
        let query = query.to_lowercase();
        let mut keys_by_action = self.assigned_keys(mode);
        let operations = Action::BUILTINS.into_iter().filter_map(|action| {
            let name = action.name_in(mode)?;
            Some((action, name, Cow::Borrowed(action.description_in(mode))))
        });
        let aliases = self
            .aliases
            .iter()
            .enumerate()
            .filter(|(index, _)| self.configured_aliases.contains(&(mode, *index)))
            .map(|(index, (name, command))| {
                let command = if command.chars().any(char::is_control) {
                    Cow::Owned(
                        command
                            .chars()
                            .map(|ch| if ch.is_control() { ' ' } else { ch })
                            .collect(),
                    )
                } else {
                    Cow::Borrowed(command.as_str())
                };
                (Action::Alias(index), name.as_str(), command)
            });

        let mut rows: Vec<_> = operations
            .chain(aliases)
            .filter_map(|(action, name, description)| {
                let keys = keys_by_action.remove(&action).unwrap_or_default();
                let matching_key = keys.iter().position(|key| {
                    if let Some(normalized_key) = &normalized_key {
                        key == normalized_key
                    } else {
                        key.to_lowercase().contains(&query)
                    }
                });
                if matching_key.is_none()
                    && !name.to_lowercase().contains(&query)
                    && !description.to_lowercase().contains(&query)
                {
                    return None;
                }
                Some(BindingRow {
                    name,
                    description,
                    keys,
                    matching_key,
                })
            })
            .collect();
        rows.sort_unstable_by(|left, right| left.name.cmp(right.name));
        rows
    }
}

fn parse_action(mode: Mode, name: &str) -> Option<Action> {
    Action::BUILTINS
        .into_iter()
        .find(|action| action.name_in(mode) == Some(name))
}

fn action_name(mode: Mode, action: Action) -> &'static str {
    action.name_in(mode).unwrap_or("unknown")
}

impl Action {
    const BUILTINS: [Self; 38] = [
        Self::Quit,
        Self::Save,
        Self::Undo,
        Self::Redo,
        Self::OpenCommand,
        Self::StartSearch,
        Self::MoveLeft,
        Self::MoveRight,
        Self::MoveUp,
        Self::MoveDown,
        Self::PageUp,
        Self::PageDown,
        Self::LineHome,
        Self::LineEnd,
        Self::FileStart,
        Self::FileEnd,
        Self::Indent,
        Self::Unindent,
        Self::Backspace,
        Self::Delete,
        Self::Newline,
        Self::Copy,
        Self::Cut,
        Self::CutToLineEnd,
        Self::Paste,
        Self::ClipboardCopy,
        Self::ClipboardCut,
        Self::ClipboardPaste,
        Self::ToggleComment,
        Self::Complete,
        Self::Execute,
        Self::Cancel,
        Self::Accept,
        Self::NextMatch,
        Self::PreviousMatch,
        Self::HistoryPrevious,
        Self::HistoryNext,
        Self::CycleSearchMode,
    ];

    fn name_in(self, mode: Mode) -> Option<&'static str> {
        use Action::*;
        use Mode::*;
        Some(match (mode, self) {
            (Editor, Quit) => "quit",
            (Editor, Save) => "save",
            (Editor, Undo) => "undo",
            (Editor, Redo) => "redo",
            (Editor, OpenCommand) => "open-command-line",
            (Editor, StartSearch) => "start-search",
            (_, MoveLeft) => "move-left",
            (_, MoveRight) => "move-right",
            (Editor, MoveUp) => "move-up",
            (Editor, MoveDown) => "move-down",
            (Editor, PageUp) => "page-up",
            (Editor, PageDown) => "page-down",
            (Editor, LineHome) => "line-home",
            (Editor, LineEnd) => "line-end",
            (_, LineHome) => "move-home",
            (_, LineEnd) => "move-end",
            (Editor, FileStart) => "file-start",
            (Editor, FileEnd) => "file-end",
            (Editor, Indent) => "indent",
            (Editor, Unindent) => "unindent",
            (Editor, Backspace) => "backspace",
            (Editor, Delete) => "delete",
            (_, Backspace) => "delete-backward",
            (_, Delete) => "delete-forward",
            (Editor, Newline) => "newline",
            (_, Copy) => "copy",
            (_, Cut) => "cut",
            (Editor, CutToLineEnd) => "cut-to-line-end",
            (_, Paste) => "paste",
            (_, ClipboardCopy) => "clipboard-copy",
            (_, ClipboardCut) => "clipboard-cut",
            (_, ClipboardPaste) => "clipboard-paste",
            (Editor, ToggleComment) => "toggle-comment",
            (Editor, Complete) => "next-completion",
            (Command | SaveAs, Complete) => "complete",
            (Command | SaveAs, Execute) => "execute",
            (_, Cancel) => "cancel",
            (Search, Accept) => "accept",
            (Search, NextMatch) => "next-match",
            (Search, PreviousMatch) => "previous-match",
            (Command | Search, HistoryPrevious) => "history-previous",
            (Command | Search, HistoryNext) => "history-next",
            (Search, CycleSearchMode) => "cycle-search-mode",
            _ => return None,
        })
    }

    fn description_in(self, mode: Mode) -> &'static str {
        use Action::*;
        use Mode::*;
        match (mode, self) {
            (_, Quit) => "Quit Nana",
            (_, Save) => "Save file",
            (_, Undo) => "Undo edit",
            (_, Redo) => "Redo edit",
            (_, OpenCommand) => "Open command line",
            (_, StartSearch) => "Start incremental search",
            (_, MoveLeft) => "Move cursor left",
            (_, MoveRight) => "Move cursor right",
            (_, MoveUp) => "Move cursor up",
            (_, MoveDown) => "Move cursor down",
            (_, PageUp) => "Move one page up",
            (_, PageDown) => "Move one page down",
            (Editor, LineHome) => "Move to line start",
            (Editor, LineEnd) => "Move to line end",
            (_, LineHome) => "Move to start of input",
            (_, LineEnd) => "Move to end of input",
            (_, FileStart) => "Move to file start",
            (_, FileEnd) => "Move to file end",
            (_, Indent) => "Increase indentation",
            (_, Unindent) => "Decrease indentation",
            (_, Backspace) => "Delete backward",
            (_, Delete) => "Delete forward",
            (_, Newline) => "Insert a newline",
            (_, Copy) => "Copy to Nana clipboard",
            (_, Cut) => "Cut selection",
            (_, CutToLineEnd) => "Cut to line end",
            (_, Paste) => "Paste from Nana clipboard",
            (_, ClipboardCopy) => "Copy to system clipboard",
            (_, ClipboardCut) => "Cut to system clipboard",
            (_, ClipboardPaste) => "Paste from system clipboard",
            (_, ToggleComment) => "Toggle comments",
            (Editor, Complete) => "Show next completion",
            (SaveAs, Complete) => "Complete filename",
            (_, Complete) => "Complete command name",
            (SaveAs, Execute) => "Save using the entered filename",
            (_, Execute) => "Run command",
            (Editor, Cancel) => "Dismiss current editor state",
            (Search, Cancel) => "Cancel search",
            (SaveAs, Cancel) => "Cancel save as",
            (_, Cancel) => "Close command prompt",
            (_, Accept) => "Accept search result",
            (_, NextMatch) => "Go to next match",
            (_, PreviousMatch) => "Go to previous match",
            (_, HistoryPrevious) => "Previous history entry",
            (_, HistoryNext) => "Next history entry",
            (_, CycleSearchMode) => "Cycle search mode",
            (_, Alias(_)) => unreachable!("alias descriptions come from configuration"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Keybindings, Mode, format_key_event};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    fn key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    #[test]
    fn key_event_labels_use_config_binding_syntax() {
        assert_eq!(
            format_key_event(key(KeyCode::Char('s'), KeyModifiers::CONTROL)),
            "ctrl+s"
        );
        assert_eq!(
            format_key_event(key(KeyCode::Left, KeyModifiers::SHIFT)),
            "shift+left"
        );
        assert_eq!(
            format_key_event(key(KeyCode::Char('A'), KeyModifiers::SHIFT)),
            "shift+a"
        );
        assert_eq!(
            format_key_event(key(KeyCode::Char('L'), KeyModifiers::SHIFT)),
            "shift+l"
        );
    }

    #[test]
    fn keybindings_browser_reports_the_effective_keys_and_unbound_operations() {
        let bindings = Keybindings::load(
            "[aliases]\njump = 'file-start'\nempty = 'file-end'\n\
             [keybindings.common]\njump = ['ctrl+l']\n\
             [keybindings.editor]\nempty = []\nsave = ['CTRL+x', 'alt+return']\n\
             [keybindings.command]\ncomplete = ['ctrl+l']\n",
            "test.toml",
        )
        .unwrap();
        let rows = bindings.matching_rows(Mode::Editor, "");
        assert!(rows.windows(2).all(|pair| pair[0].name < pair[1].name));
        let row = |name| rows.iter().find(|row| row.name == name).unwrap();
        assert_eq!(row("save").keys, ["alt+enter", "ctrl+x"]);
        assert_eq!(row("jump").keys, ["ctrl+l"]);
        assert_eq!(row("jump").description, "file-start");
        for name in ["empty", "toggle-comment", "cut"] {
            assert!(row(name).keys.is_empty(), "{name}");
        }
        assert!(bindings.matching_rows(Mode::Editor, "ctrl+s").is_empty());
        for query in ["SAVE", "SAVE FILE", "control+x", "alt+return"] {
            let matching = bindings.matching_rows(Mode::Editor, query);
            assert_eq!(matching.len(), 1, "{query}");
            assert_eq!(matching[0].name, "save");
        }
        let rows = bindings.matching_rows(Mode::Command, "jump");
        assert_eq!(rows.len(), 1);
        assert!(rows[0].keys.is_empty());
    }

    #[test]
    fn keybindings_browser_normalizes_editor_backtab_like_dispatch() {
        let bindings = Keybindings::load(
            "[keybindings.editor]\nundo = ['backtab']\n\
             [keybindings.command]\ncomplete = ['backtab']\n",
            "test.toml",
        )
        .unwrap();
        let terminal_backtab = key(KeyCode::BackTab, KeyModifiers::SHIFT);
        assert_eq!(
            bindings.action(Mode::Editor, terminal_backtab),
            Some(Action::Undo)
        );
        assert_eq!(
            bindings.action(Mode::Command, terminal_backtab),
            Some(Action::Complete)
        );
        for query in ["backtab", "shift+tab"] {
            let rows = bindings.matching_rows(Mode::Editor, query);
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].name, "undo");
            assert_eq!(rows[0].keys, ["shift+tab"]);
        }
        assert!(
            bindings
                .matching_rows(Mode::Command, "shift+tab")
                .is_empty()
        );
        assert_eq!(
            bindings.matching_rows(Mode::Command, "backtab")[0].keys,
            ["backtab"]
        );
    }

    #[test]
    fn keybindings_browser_preserves_printable_case_in_exact_key_queries() {
        let bindings = Keybindings::load(
            "[keybindings.editor]\nundo = ['alt+x']\nredo = ['alt+X']\n",
            "test.toml",
        )
        .unwrap();
        for (query, name) in [("ALT+x", "undo"), ("alt+X", "redo")] {
            let rows = bindings.matching_rows(Mode::Editor, query);
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].name, name);
        }
    }

    #[test]
    fn save_as_has_independent_configurable_completion_binding() {
        let bindings = Keybindings::load(
            "[keybindings.command]\ncomplete = ['ctrl+t']\n[keybindings.save-as]\ncomplete = ['ctrl+f']\n",
            "test.toml",
        ).unwrap();
        assert_eq!(
            bindings.action(Mode::SaveAs, key(KeyCode::Char('f'), KeyModifiers::CONTROL)),
            Some(Action::Complete)
        );
        assert_eq!(
            bindings.action(Mode::SaveAs, key(KeyCode::Tab, KeyModifiers::NONE)),
            None
        );
        assert_eq!(
            bindings.action(
                Mode::Command,
                key(KeyCode::Char('t'), KeyModifiers::CONTROL)
            ),
            Some(Action::Complete)
        );
        assert_eq!(
            bindings.action(Mode::Command, key(KeyCode::Tab, KeyModifiers::NONE)),
            None
        );
    }

    #[test]
    fn lowercase_shift_binding_matches_uppercase_terminal_character() {
        let bindings =
            Keybindings::load("[keybindings.editor]\nsave = ['shift+a']\n", "test.toml").unwrap();
        assert_eq!(
            bindings.action(Mode::Editor, key(KeyCode::Char('A'), KeyModifiers::SHIFT)),
            Some(Action::Save)
        );
    }

    #[test]
    fn editor_shift_page_and_control_shift_home_end_bindings_are_available() {
        let bindings = Keybindings::default();
        assert_eq!(
            bindings.action(Mode::Editor, key(KeyCode::PageUp, KeyModifiers::SHIFT)),
            Some(Action::PageUp)
        );
        assert_eq!(
            bindings.action(Mode::Editor, key(KeyCode::PageDown, KeyModifiers::SHIFT)),
            Some(Action::PageDown)
        );
        assert_eq!(
            bindings.action(
                Mode::Editor,
                key(KeyCode::Home, KeyModifiers::CONTROL | KeyModifiers::SHIFT)
            ),
            Some(Action::FileStart)
        );
        assert_eq!(
            bindings.action(
                Mode::Editor,
                key(KeyCode::End, KeyModifiers::CONTROL | KeyModifiers::SHIFT)
            ),
            Some(Action::FileEnd)
        );
    }

    #[test]
    fn built_in_bindings_keep_modes_independent_and_exclude_removed_keys() {
        let bindings = Keybindings::default();
        assert_eq!(
            bindings.action(Mode::Editor, key(KeyCode::Char('g'), KeyModifiers::CONTROL)),
            Some(Action::StartSearch)
        );
        assert_eq!(
            bindings.action(Mode::Editor, key(KeyCode::Tab, KeyModifiers::CONTROL)),
            None
        );
        assert_eq!(
            bindings.action(Mode::Command, key(KeyCode::Tab, KeyModifiers::CONTROL)),
            None
        );
        assert_eq!(
            bindings.action(Mode::Editor, key(KeyCode::Esc, KeyModifiers::CONTROL)),
            None
        );
        assert_eq!(
            bindings.action(Mode::Search, key(KeyCode::Char('g'), KeyModifiers::CONTROL)),
            Some(Action::CycleSearchMode)
        );
        assert_eq!(
            bindings.action(Mode::Search, key(KeyCode::Up, KeyModifiers::SHIFT)),
            Some(Action::NextMatch)
        );
        assert_eq!(
            bindings.action(Mode::Search, key(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            Some(Action::Copy)
        );
        assert_eq!(
            bindings.action(Mode::Search, key(KeyCode::Char('['), KeyModifiers::CONTROL)),
            Some(Action::Cancel)
        );
        assert_eq!(
            bindings.action(
                Mode::Command,
                key(KeyCode::Char('c'), KeyModifiers::CONTROL)
            ),
            Some(Action::Copy)
        );
        assert_eq!(
            bindings.action(
                Mode::Command,
                key(KeyCode::Char('x'), KeyModifiers::CONTROL)
            ),
            Some(Action::Cut)
        );
        assert_eq!(
            bindings.action(
                Mode::Command,
                key(KeyCode::Char('v'), KeyModifiers::CONTROL)
            ),
            Some(Action::Paste)
        );
        assert_eq!(
            bindings.action(
                Mode::Command,
                key(KeyCode::Char('['), KeyModifiers::CONTROL)
            ),
            Some(Action::Cancel)
        );
        assert_eq!(
            bindings.action(Mode::Search, key(KeyCode::Char('x'), KeyModifiers::CONTROL)),
            Some(Action::Cut)
        );
        assert_eq!(
            bindings.action(Mode::Search, key(KeyCode::Char('v'), KeyModifiers::CONTROL)),
            Some(Action::Paste)
        );
    }

    #[test]
    fn clipboard_defaults_follow_backend_and_user_bindings_override_them() {
        let system = Keybindings::with_system_clipboard(true);
        assert!(system.cut_uses_system_clipboard());
        assert_eq!(
            system.action(Mode::Editor, key(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            Some(Action::ClipboardCopy)
        );
        assert_eq!(
            system.action(Mode::Editor, key(KeyCode::Char('x'), KeyModifiers::CONTROL)),
            Some(Action::ClipboardCut)
        );
        assert_eq!(
            system.action(Mode::Editor, key(KeyCode::Char('v'), KeyModifiers::CONTROL)),
            Some(Action::ClipboardPaste)
        );
        assert_eq!(
            system.action(Mode::Search, key(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            Some(Action::ClipboardCopy)
        );
        assert_eq!(
            system.action(
                Mode::Command,
                key(KeyCode::Char('c'), KeyModifiers::CONTROL)
            ),
            Some(Action::ClipboardCopy)
        );
        assert_eq!(
            system.action(
                Mode::Command,
                key(KeyCode::Char('x'), KeyModifiers::CONTROL)
            ),
            Some(Action::ClipboardCut)
        );
        assert_eq!(
            system.action(
                Mode::Command,
                key(KeyCode::Char('v'), KeyModifiers::CONTROL)
            ),
            Some(Action::ClipboardPaste)
        );
        assert_eq!(
            system.action(Mode::Search, key(KeyCode::Char('x'), KeyModifiers::CONTROL)),
            Some(Action::ClipboardCut)
        );
        assert_eq!(
            system.action(Mode::Search, key(KeyCode::Char('v'), KeyModifiers::CONTROL)),
            Some(Action::ClipboardPaste)
        );

        let configured = Keybindings::load_with_system_clipboard(
            "[keybindings.editor]\ncopy = ['ctrl+c']\ncut = ['ctrl+x']\npaste = ['ctrl+v']\n",
            "test.toml",
            true,
        )
        .unwrap();
        assert_eq!(
            configured.action(Mode::Editor, key(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            Some(Action::Copy)
        );
        assert_eq!(
            configured.action(Mode::Editor, key(KeyCode::Char('x'), KeyModifiers::CONTROL)),
            Some(Action::Cut)
        );
        assert_eq!(
            configured.action(Mode::Editor, key(KeyCode::Char('v'), KeyModifiers::CONTROL)),
            Some(Action::Paste)
        );
        assert!(!configured.cut_uses_system_clipboard());

        let configured_system = Keybindings::load_with_system_clipboard(
            "[keybindings.editor]\nclipboard-cut = ['ctrl+x']\n",
            "test.toml",
            false,
        )
        .unwrap();
        assert!(configured_system.cut_uses_system_clipboard());
    }

    #[test]
    fn user_bindings_replace_defaults_and_allow_swapping_default_keys() {
        let bindings = Keybindings::load(
            "[keybindings.editor]\nsave = ['ctrl+x']\ncut = ['ctrl+s']\n",
            "test.toml",
        )
        .unwrap();
        assert_eq!(
            bindings.action(Mode::Editor, key(KeyCode::Char('x'), KeyModifiers::CONTROL)),
            Some(Action::Save)
        );
        assert_eq!(
            bindings.action(Mode::Editor, key(KeyCode::Char('s'), KeyModifiers::CONTROL)),
            Some(Action::Cut)
        );
        assert_eq!(
            bindings.action(Mode::Editor, key(KeyCode::Char('q'), KeyModifiers::CONTROL)),
            Some(Action::Quit)
        );
    }

    #[test]
    fn empty_binding_list_unbinds_and_same_key_is_allowed_in_other_modes() {
        let bindings = Keybindings::load(
            "[keybindings.editor]\nsave = []\nstart-search = ['ctrl+f']\n\
             [keybindings.search]\ncycle-search-mode = ['ctrl+f']\n",
            "test.toml",
        )
        .unwrap();
        assert_eq!(
            bindings.action(Mode::Editor, key(KeyCode::Char('s'), KeyModifiers::CONTROL)),
            None
        );
        assert_eq!(
            bindings.action(Mode::Editor, key(KeyCode::Char('f'), KeyModifiers::CONTROL)),
            Some(Action::StartSearch)
        );
        assert_eq!(
            bindings.action(Mode::Search, key(KeyCode::Char('f'), KeyModifiers::CONTROL)),
            Some(Action::CycleSearchMode)
        );
    }

    #[test]
    fn aliases_are_valid_operations_and_names_are_restricted() {
        let bindings = Keybindings::load("[aliases]\nmove-top = \"file-start\"\n[keybindings.editor]\nmove-top = [\"ctrl+home\"]\n", "test.toml").unwrap();
        assert_eq!(
            bindings.action(Mode::Editor, key(KeyCode::Home, KeyModifiers::CONTROL)),
            Some(Action::Alias(0))
        );
        assert_eq!(
            bindings.aliases()[0],
            ("move-top".to_owned(), "file-start".to_owned())
        );
        assert!(Keybindings::load("[aliases]\n\"bad name\" = \"undo\"\n", "test.toml").is_err());
        assert!(Keybindings::load("[aliases]\nfoo = true\n", "test.toml").is_err());
    }

    #[test]
    fn unrelated_completion_settings_are_accepted_by_keybinding_loader() {
        assert!(Keybindings::load(
            "[completion]\nmode = 'openai-compatible'\nbase-url = 'http://localhost/v1'\nmodel = 'coder'\n",
            "test.toml"
        )
        .is_ok());
    }

    #[test]
    fn duplicate_custom_keys_and_unknown_operations_are_errors() {
        let duplicate = Keybindings::load(
            "[keybindings.editor]\nsave = ['ctrl+x']\nquit = ['ctrl+x']\n",
            "test.toml",
        )
        .unwrap_err();
        assert!(duplicate.contains("assigned to both"));
        let unknown = Keybindings::load(
            "[keybindings.editor]\nnot-a-command = ['ctrl+x']\n",
            "test.toml",
        )
        .unwrap_err();
        assert!(unknown.contains("unknown operation"));
    }
}
