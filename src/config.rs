//! Configuration discovery, validation, and session defaults.
use crate::{
    clipboard,
    commands::{COMMAND_DEFINITIONS, parse_command_line_with_aliases},
    completion,
    document::write_new_file,
    keybindings::Keybindings,
    language_mode::language_mode_from_command_name,
    ui_theme,
};
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::OnceLock,
};
use syntect::highlighting::{Theme, ThemeSet};

pub(crate) fn default_syntax_theme() -> Theme {
    static SYNTAX_THEME: OnceLock<Theme> = OnceLock::new();
    SYNTAX_THEME
        .get_or_init(|| {
            let bytes = include_bytes!("../assets/themes/syntax/nana-dark.tmTheme");
            let mut reader = io::Cursor::new(bytes.as_slice());
            ThemeSet::load_from_reader(&mut reader)
                .expect("bundled Nana dark syntax theme must be valid")
        })
        .clone()
}

pub(crate) fn load_syntax_theme(name: &str, config_dir: Option<&Path>) -> Result<Theme, String> {
    validate_theme_name(name, "syntax")?;
    if let Some(dir) = config_dir {
        let path = dir
            .join("themes")
            .join("syntax")
            .join(format!("{name}.tmTheme"));
        match fs::read(&path) {
            Ok(bytes) => {
                let mut reader = io::Cursor::new(bytes);
                return ThemeSet::load_from_reader(&mut reader)
                    .map_err(|error| format!("{}: {error}", path.display()));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{}: {error}", path.display())),
        }
    }
    let mut reader = io::Cursor::new(bundled_syntax_theme(name)?);
    ThemeSet::load_from_reader(&mut reader)
        .map_err(|error| format!("bundled syntax theme '{name}': {error}"))
}

pub(crate) fn bundled_syntax_theme(name: &str) -> Result<&'static [u8], String> {
    Ok(match name {
        "nana-dark" => include_bytes!("../assets/themes/syntax/nana-dark.tmTheme"),
        "nana-light" => include_bytes!("../assets/themes/syntax/nana-light.tmTheme"),
        _ => return Err(format!("unknown syntax theme '{name}'")),
    })
}

pub(crate) fn available_syntax_theme_names(config_dir: Option<&Path>) -> Vec<String> {
    let mut names = vec!["nana-dark".to_owned(), "nana-light".to_owned()];
    if let Some(dir) = config_dir {
        let theme_dir = dir.join("themes").join("syntax");
        if let Ok(entries) = fs::read_dir(theme_dir) {
            names.extend(entries.flatten().filter_map(|entry| {
                let path = entry.path();
                (path.extension().and_then(|extension| extension.to_str()) == Some("tmTheme"))
                    .then(|| path.file_stem()?.to_str().map(str::to_owned))
                    .flatten()
                    .filter(|name| validate_theme_name(name, "syntax").is_ok())
            }));
        }
    }
    names.sort();
    names.dedup();
    names
}

pub(crate) fn validate_theme_name(name: &str, kind: &str) -> Result<(), String> {
    if name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return Err(format!("invalid {kind} theme name '{name}'"));
    }
    Ok(())
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SearchMode {
    CaseSensitive,
    CaseInsensitive,
    Regex,
    RegexCaseInsensitive,
}

impl SearchMode {
    pub(crate) fn next(self) -> Self {
        match self {
            Self::CaseSensitive => Self::CaseInsensitive,
            Self::CaseInsensitive => Self::Regex,
            Self::Regex => Self::RegexCaseInsensitive,
            Self::RegexCaseInsensitive => Self::CaseSensitive,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::CaseSensitive => "Search",
            Self::CaseInsensitive => "Search[i]",
            Self::Regex => "Search[*]",
            Self::RegexCaseInsensitive => "Search[*i]",
        }
    }

    pub(crate) fn case_insensitive(self) -> bool {
        matches!(self, Self::CaseInsensitive | Self::RegexCaseInsensitive)
    }

    pub(crate) fn is_regex(self) -> bool {
        matches!(self, Self::Regex | Self::RegexCaseInsensitive)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SurroundPair {
    pub(crate) triggers: Vec<char>,
    pub(crate) start: String,
    pub(crate) end: String,
    pub(crate) escape: Option<String>,
}

pub(crate) fn default_surround_pairs() -> Vec<SurroundPair> {
    [
        ('"', '"'),
        ('\'', '\''),
        ('`', '`'),
        ('(', ')'),
        ('[', ']'),
        ('{', '}'),
        ('<', '>'),
    ]
    .into_iter()
    .map(|(start, end)| SurroundPair {
        triggers: if start == end {
            vec![start]
        } else {
            vec![start, end]
        },
        start: start.to_string(),
        end: end.to_string(),
        escape: matches!(start, '"' | '\'').then(|| "\\".to_owned()),
    })
    .collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SelectionStyle {
    #[default]
    Reverse,
    Theme,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct EditorSettings {
    pub(crate) osc52: bool,
    pub(crate) line_numbers: Option<bool>,
    pub(crate) wrap: Option<bool>,
    pub(crate) selection_style: Option<SelectionStyle>,
    pub(crate) indent_style: Option<IndentStyle>,
    pub(crate) indent_width: Option<usize>,
    pub(crate) search_mode: Option<SearchMode>,
    pub(crate) last_key: Option<bool>,
    pub(crate) sticky_scroll: Option<bool>,
    pub(crate) sticky_scroll_lines: Option<usize>,
    pub(crate) highlight_matching_brackets: Option<bool>,
    pub(crate) surround_selection: Option<bool>,
    pub(crate) surround_pairs: Option<Vec<SurroundPair>>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum IndentStyle {
    Space,
    Tab,
}

#[derive(Clone, Debug)]
pub(crate) struct Settings {
    pub(crate) common: EditorSettings,
    pub(crate) language_modes: HashMap<String, EditorSettings>,
    pub(crate) syntax_theme_name: String,
    pub(crate) syntax_theme: Theme,
    pub(crate) ui_theme_name: String,
    pub(crate) ui_theme: ui_theme::UiTheme,
    pub(crate) ui_theme_dir: Option<PathBuf>,
    pub(crate) completion_mode: completion::Mode,
    pub(crate) completion_api: Option<completion::ApiConfig>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            common: EditorSettings::default(),
            language_modes: HashMap::new(),
            syntax_theme_name: "nana-dark".to_owned(),
            syntax_theme: default_syntax_theme(),
            ui_theme_name: ui_theme::DEFAULT_THEME.to_owned(),
            ui_theme: ui_theme::UiTheme::builtin_default(),
            ui_theme_dir: None,
            completion_mode: completion::Mode::File,
            completion_api: None,
        }
    }
}

impl Settings {
    pub(crate) fn parse(text: &str, path: &str) -> Result<Self, String> {
        let root = text
            .parse::<toml::Table>()
            .map_err(|error| format!("{path}: {error}"))?;
        for key in root.keys() {
            if !matches!(
                key.as_str(),
                "settings" | "theme" | "keybindings" | "aliases" | "completion"
            ) {
                return Err(format!("{path}: unknown top-level key '{key}'"));
            }
        }
        let mut settings = Self::default();
        if let Some(value) = root.get("settings") {
            let table = value
                .as_table()
                .ok_or_else(|| format!("{path}: settings must be a table"))?;
            for (name, value) in table {
                let values = value
                    .as_table()
                    .ok_or_else(|| format!("{path}: [settings.{name}] must be a table"))?;
                if name == "common" {
                    settings.common = parse_settings_table(values, path, name, true)?;
                } else {
                    if language_mode_from_command_name(name).is_none() {
                        return Err(format!(
                            "{path}: unknown language mode '{name}' in [settings]"
                        ));
                    }
                    settings.language_modes.insert(
                        name.clone(),
                        parse_settings_table(values, path, name, false)?,
                    );
                }
            }
        }
        if let Some(value) = root.get("theme") {
            let table = value
                .as_table()
                .ok_or_else(|| format!("{path}: [theme] must be a table"))?;
            for (key, value) in table {
                let (name, kind) = match key.as_str() {
                    "ui" => ("ui", "UI"),
                    "syntax" => ("syntax", "syntax"),
                    _ => return Err(format!("{path}: unknown setting '{key}' in [theme]")),
                };
                let selected = value
                    .as_str()
                    .ok_or_else(|| format!("{path}: [theme].{name} must be a string"))?;
                validate_theme_name(selected, kind).map_err(|error| format!("{path}: {error}"))?;
                if name == "ui" {
                    settings.ui_theme_name = selected.to_owned();
                } else {
                    settings.syntax_theme_name = selected.to_owned();
                }
            }
        }
        if let Some(value) = root.get("completion") {
            let table = value
                .as_table()
                .ok_or_else(|| format!("{path}: [completion] must be a table"))?;
            let mut mode = completion::Mode::File;
            let mut base_url = None;
            let mut model = None;
            let mut max_candidates = completion::DEFAULT_FIM_CANDIDATE_COUNT;
            let mut temperature = completion::DEFAULT_FIM_TEMPERATURE;
            for (key, value) in table {
                match key.as_str() {
                    "mode" => {
                        mode = match value.as_str() {
                            Some("file") => completion::Mode::File,
                            Some("openai-compatible") => completion::Mode::OpenAiCompatible,
                            _ => {
                                return Err(format!(
                                    "{path}: [completion].mode must be 'file' or 'openai-compatible'"
                                ));
                            }
                        }
                    }
                    "base-url" => {
                        let value = value.as_str().ok_or_else(|| {
                            format!("{path}: [completion].base-url must be a string")
                        })?;
                        completion::validate_base_url(value)
                            .map_err(|error| format!("{path}: {error}"))?;
                        base_url = Some(value.to_owned());
                    }
                    "model" => {
                        let value = value.as_str().ok_or_else(|| {
                            format!("{path}: [completion].model must be a string")
                        })?;
                        if value.trim().is_empty() {
                            return Err(format!("{path}: [completion].model must not be empty"));
                        }
                        model = Some(value.to_owned());
                    }
                    "max-candidates" => {
                        let value = value.as_integer().ok_or_else(|| {
                            format!("{path}: [completion].max-candidates must be an integer")
                        })?;
                        let value = usize::try_from(value).map_err(|_| {
                            format!(
                                "{path}: [completion].max-candidates must be between 1 and {}",
                                completion::MAX_FIM_CANDIDATE_COUNT
                            )
                        })?;
                        if !(1..=completion::MAX_FIM_CANDIDATE_COUNT).contains(&value) {
                            return Err(format!(
                                "{path}: [completion].max-candidates must be between 1 and {}",
                                completion::MAX_FIM_CANDIDATE_COUNT
                            ));
                        }
                        max_candidates = value;
                    }
                    "temperature" => {
                        let value = value
                            .as_float()
                            .or_else(|| value.as_integer().map(|n| n as f64))
                            .ok_or_else(|| {
                                format!("{path}: [completion].temperature must be a number")
                            })?;
                        if !(0.0..=2.0).contains(&value) {
                            return Err(format!(
                                "{path}: [completion].temperature must be between 0.0 and 2.0"
                            ));
                        }
                        temperature = value;
                    }
                    _ => return Err(format!("{path}: unknown setting '{key}' in [completion]")),
                }
            }
            if mode == completion::Mode::OpenAiCompatible {
                let base_url = base_url.ok_or_else(|| {
                    format!("{path}: [completion].base-url is required for openai-compatible mode")
                })?;
                let model = model.ok_or_else(|| {
                    format!("{path}: [completion].model is required for openai-compatible mode")
                })?;
                settings.completion_api = Some(completion::ApiConfig {
                    base_url,
                    model,
                    max_candidates,
                    temperature,
                });
            }
            settings.completion_mode = mode;
        }
        Ok(settings)
    }
}

pub(crate) fn setting_value<T: Copy>(specific: Option<T>, common: Option<T>, fallback: T) -> T {
    specific.or(common).unwrap_or(fallback)
}

fn parse_settings_table(
    table: &toml::Table,
    path: &str,
    name: &str,
    common: bool,
) -> Result<EditorSettings, String> {
    let mut settings = EditorSettings::default();
    for (key, value) in table {
        match key.as_str() {
            "line-numbers" => {
                settings.line_numbers = Some(value.as_bool().ok_or_else(|| {
                    format!("{path}: [settings.{name}].line-numbers must be a boolean")
                })?)
            }
            "osc52" if common => {
                settings.osc52 = value
                    .as_bool()
                    .ok_or_else(|| format!("{path}: [settings.common].osc52 must be a boolean"))?;
            }
            "selection-style" if common => {
                settings.selection_style = Some(match value.as_str() {
                    Some("reverse") => SelectionStyle::Reverse,
                    Some("theme") => SelectionStyle::Theme,
                    _ => {
                        return Err(format!(
                            "{path}: [settings.{name}].selection-style must be 'reverse' or 'theme'"
                        ));
                    }
                });
            }
            "wrap" => {
                settings.wrap =
                    Some(value.as_bool().ok_or_else(|| {
                        format!("{path}: [settings.{name}].wrap must be a boolean")
                    })?)
            }
            "indent-style" => {
                settings.indent_style = Some(match value.as_str() {
                    Some("space") => IndentStyle::Space,
                    Some("tab") => IndentStyle::Tab,
                    _ => {
                        return Err(format!(
                            "{path}: [settings.{name}].indent-style must be 'space' or 'tab'"
                        ));
                    }
                })
            }
            "indent-width" => {
                let width = value
                    .as_integer()
                    .filter(|width| (1..=16).contains(width))
                    .ok_or_else(|| {
                        format!(
                            "{path}: [settings.{name}].indent-width must be an integer from 1 to 16"
                        )
                    })?;
                settings.indent_width = Some(width as usize);
            }
            "search-mode" if common => {
                settings.search_mode = Some(match value.as_str() {
                    Some("case-sensitive") => SearchMode::CaseSensitive,
                    Some("case-insensitive") => SearchMode::CaseInsensitive,
                    Some("regex") => SearchMode::Regex,
                    Some("regex-case-insensitive") => SearchMode::RegexCaseInsensitive,
                    _ => {
                        return Err(format!(
                            "{path}: [settings.{name}].search-mode must be case-sensitive, case-insensitive, regex, or regex-case-insensitive"
                        ));
                    }
                })
            }
            "last-key" if common => {
                settings.last_key = Some(value.as_bool().ok_or_else(|| {
                    format!("{path}: [settings.{name}].last-key must be a boolean")
                })?)
            }
            "sticky-scroll" if common => {
                settings.sticky_scroll = Some(value.as_bool().ok_or_else(|| {
                    format!("{path}: [settings.{name}].sticky-scroll must be a boolean")
                })?);
            }
            "sticky-scroll-lines" if common => {
                let lines = value.as_integer().filter(|lines| (1..=20).contains(lines)).ok_or_else(|| {
                    format!("{path}: [settings.{name}].sticky-scroll-lines must be an integer from 1 to 20")
                })?;
                settings.sticky_scroll_lines = Some(lines as usize);
            }
            "highlight-matching-brackets" => {
                settings.highlight_matching_brackets = Some(value.as_bool().ok_or_else(|| {
                    format!(
                        "{path}: [settings.{name}].highlight-matching-brackets must be a boolean"
                    )
                })?);
            }
            "surround-selection" => {
                settings.surround_selection = Some(value.as_bool().ok_or_else(|| {
                    format!("{path}: [settings.{name}].surround-selection must be a boolean")
                })?);
            }
            "surround-pairs" => {
                let pairs = value.as_array().ok_or_else(|| {
                    format!("{path}: [settings.{name}].surround-pairs must be an array of tables")
                })?;
                let parsed = pairs
                    .iter()
                    .enumerate()
                    .map(|(index, value)| {
                        let table = value.as_table().ok_or_else(|| {
                            format!(
                                "{path}: [settings.{name}].surround-pairs[{index}] must be a table"
                            )
                        })?;
                        parse_surround_pair(table, path, name, index)
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                let mut seen = std::collections::HashSet::new();
                for pair in &parsed {
                    for trigger in &pair.triggers {
                        if !seen.insert(*trigger) {
                            return Err(format!(
                                "{path}: duplicate surround trigger '{trigger}' in [settings.{name}]"
                            ));
                        }
                    }
                }
                settings.surround_pairs = Some(parsed);
            }
            "search-mode" | "last-key" | "selection-style" | "osc52" => {
                return Err(format!(
                    "{path}: '{key}' is only supported in [settings.common]"
                ));
            }
            _ => {
                return Err(format!(
                    "{path}: unknown setting '{key}' in [settings.{name}]"
                ));
            }
        }
    }
    Ok(settings)
}

fn parse_surround_pair(
    table: &toml::Table,
    path: &str,
    name: &str,
    index: usize,
) -> Result<SurroundPair, String> {
    let prefix = format!("[settings.{name}].surround-pairs[{index}]");
    for key in table.keys() {
        if !matches!(key.as_str(), "triggers" | "start" | "end" | "escape") {
            return Err(format!("{path}: unknown setting '{key}' in {prefix}"));
        }
    }
    let triggers_value = table
        .get("triggers")
        .ok_or_else(|| format!("{path}: {prefix}.triggers is required"))?;
    let trigger_strings = if let Some(trigger) = triggers_value.as_str() {
        vec![trigger]
    } else if let Some(triggers) = triggers_value.as_array() {
        triggers
            .iter()
            .map(|trigger| {
                trigger
                    .as_str()
                    .ok_or_else(|| format!("{path}: {prefix}.triggers entries must be strings"))
            })
            .collect::<Result<Vec<_>, _>>()?
    } else {
        return Err(format!(
            "{path}: {prefix}.triggers must be a string or an array of strings"
        ));
    };
    if trigger_strings.is_empty() {
        return Err(format!("{path}: {prefix}.triggers must not be empty"));
    }
    let mut triggers = Vec::with_capacity(trigger_strings.len());
    for trigger in trigger_strings {
        let mut chars = trigger.chars();
        let Some(character) = chars.next().filter(|_| chars.next().is_none()) else {
            return Err(format!(
                "{path}: {prefix}.triggers entries must contain exactly one character"
            ));
        };
        if triggers.contains(&character) {
            return Err(format!(
                "{path}: duplicate trigger '{character}' in {prefix}"
            ));
        }
        triggers.push(character);
    }
    let required_string = |key: &str| -> Result<String, String> {
        let value = table
            .get(key)
            .and_then(toml::Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| format!("{path}: {prefix}.{key} must be a non-empty string"))?;
        Ok(value.to_owned())
    };
    let start = required_string("start")?;
    let end = required_string("end")?;
    let escape = match table.get("escape") {
        Some(value) => Some(
            value
                .as_str()
                .filter(|value| !value.is_empty())
                .ok_or_else(|| format!("{path}: {prefix}.escape must be a non-empty string"))?
                .to_owned(),
        ),
        None => None,
    };
    Ok(SurroundPair {
        triggers,
        start,
        end,
        escape,
    })
}
pub(crate) fn load_keybindings(explicit_path: Option<PathBuf>) -> Result<Keybindings, String> {
    let (path, explicit) = config_path(explicit_path);
    let Some(path) = path else {
        return Keybindings::load_with_system_clipboard("", "config.toml", clipboard::available());
    };
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if !explicit && error.kind() == io::ErrorKind::NotFound => {
            return Keybindings::load_with_system_clipboard(
                "",
                &path.display().to_string(),
                clipboard::available(),
            );
        }
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let bindings = Keybindings::load_with_system_clipboard(
        &text,
        &path.display().to_string(),
        clipboard::available(),
    )?;
    for (name, command) in bindings.aliases() {
        if name == "macro-play"
            || name == "replace"
            || name == "replace-regex"
            || COMMAND_DEFINITIONS
                .iter()
                .any(|definition| definition.name == name)
        {
            return Err(format!(
                "{}: alias '{name}' conflicts with a built-in command",
                path.display()
            ));
        }
        parse_command_line_with_aliases(command, false, bindings.aliases(), 0).map_err(
            |error| {
                format!(
                    "{}: invalid command for alias '{name}': {error}",
                    path.display()
                )
            },
        )?;
    }
    Ok(bindings)
}

pub(crate) fn load_settings(explicit_path: Option<PathBuf>) -> Result<Settings, String> {
    let (path, explicit) = config_path(explicit_path);
    let Some(path) = path else {
        return Ok(Settings::default());
    };
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if !explicit && error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let mut settings = Settings::parse(&text, &path.display().to_string())?;
    let theme_dir = ui_theme::config_theme_dir(Some(&path));
    settings.syntax_theme = load_syntax_theme(&settings.syntax_theme_name, theme_dir.as_deref())
        .map_err(|error| format!("{}: {error}", path.display()))?;
    settings.ui_theme = ui_theme::UiTheme::load(&settings.ui_theme_name, theme_dir.as_deref())
        .map_err(|error| format!("{}: {error}", path.display()))?;
    settings.ui_theme_dir = theme_dir;
    Ok(settings)
}

pub(crate) fn config_path(explicit_path: Option<PathBuf>) -> (Option<PathBuf>, bool) {
    if let Some(path) = explicit_path {
        return (Some(path), true);
    }
    (
        default_config_path(|key| std::env::var_os(key), cfg!(windows)),
        false,
    )
}

fn default_config_path(
    env: impl Fn(&str) -> Option<std::ffi::OsString>,
    windows: bool,
) -> Option<PathBuf> {
    let directory = |key| {
        env(key)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    let base = directory("XDG_CONFIG_HOME")
        .or_else(|| directory("HOME").map(|home| home.join(".config")))
        .or_else(|| if windows { directory("APPDATA") } else { None })?;
    Some(base.join("nana").join("config.toml"))
}

pub(crate) enum ConfigFileStatus {
    Created,
    Kept,
}

pub(crate) fn initialize_config(
    mut report: impl FnMut(&Path, ConfigFileStatus),
) -> Result<(), String> {
    let (path, _) = config_path(None);
    let path = path.ok_or_else(|| {
        if cfg!(windows) {
            "cannot determine config path: set XDG_CONFIG_HOME, HOME or APPDATA".to_owned()
        } else {
            "cannot determine config path: set XDG_CONFIG_HOME or HOME".to_owned()
        }
    })?;
    let parent = path
        .parent()
        .ok_or_else(|| format!("{}: missing parent directory", path.display()))?;
    fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    for (path, contents) in [
        (
            path.as_path(),
            include_bytes!("../assets/config/default.toml").as_slice(),
        ),
        (
            &parent.join("AGENTS.md"),
            include_bytes!("../assets/config/agent-instructions.md").as_slice(),
        ),
    ] {
        let status = initialize_config_file(parent, path, contents)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        report(path, status);
    }
    Ok(())
}

fn initialize_config_file(
    directory: &Path,
    path: &Path,
    contents: &[u8],
) -> io::Result<ConfigFileStatus> {
    if config_file_exists(path)? {
        return Ok(ConfigFileStatus::Kept);
    }
    match write_new_file(directory, path, contents) {
        Ok(()) => Ok(ConfigFileStatus::Created),
        // Another initializer may have published this file after our first check.
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists && config_file_exists(path)? => {
            Ok(ConfigFileStatus::Kept)
        }
        Err(error) => Err(error),
    }
}

fn config_file_exists(path: &Path) -> io::Result<bool> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    let metadata = if metadata.is_symlink() {
        fs::metadata(path).map_err(|error| {
            io::Error::new(
                error.kind(),
                format!("cannot resolve symbolic link: {error}"),
            )
        })?
    } else {
        metadata
    };
    if metadata.is_file() {
        Ok(true)
    } else {
        Err(io::Error::other("expected a regular file"))
    }
}

#[cfg(test)]
mod tests;
