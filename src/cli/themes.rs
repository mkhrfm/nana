//! Read-only theme tools. Listing and inspection depend on the selected configuration.
use super::escape_control_characters;
use crate::{
    config,
    ui_theme::{self, UiTheme},
};
use std::{
    ffi::OsString,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use syntect::highlighting::{Color, ThemeSet};

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Ui,
    Syntax,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Self::Ui => "ui",
            Self::Syntax => "syntax",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Ui => "toml",
            Self::Syntax => "tmTheme",
        }
    }

    fn bundled(self, name: &str) -> Result<&'static [u8], String> {
        match self {
            Self::Ui => UiTheme::bundled(name).map(str::as_bytes),
            Self::Syntax => config::bundled_syntax_theme(name),
        }
    }
}

pub(super) enum Command {
    List,
    Inspect(crate::language_mode::LanguageMode, String),
    Reference(Kind),
    Export(Kind, String),
    Check(Kind, PathBuf),
}

impl Command {
    pub(super) fn parse(
        option: &str,
        args: &mut impl Iterator<Item = OsString>,
    ) -> Result<Self, String> {
        if option == "--list-themes" {
            return Ok(Self::List);
        }
        if option == "--inspect-syntax" {
            let language = args
                .next()
                .and_then(|s| s.into_string().ok())
                .ok_or("--inspect-syntax requires a language mode and code")?;
            let mode = crate::language_mode::language_mode_from_command_name(&language)
                .ok_or_else(|| format!("unknown language mode '{language}'"))?;
            let code = args
                .next()
                .and_then(|s| s.into_string().ok())
                .ok_or("--inspect-syntax requires UTF-8 code")?;
            return Ok(Self::Inspect(mode, code));
        }
        let kind = match args.next().as_deref().and_then(|v| v.to_str()) {
            Some("ui") => Kind::Ui,
            Some("syntax") => Kind::Syntax,
            _ => return Err(format!("{option} requires ui or syntax")),
        };
        match option {
            "--theme-reference" => Ok(Self::Reference(kind)),
            "--export-theme" => args
                .next()
                .and_then(|v| v.into_string().ok())
                .map(|name| Self::Export(kind, name))
                .ok_or_else(|| format!("{option} requires a bundled name")),
            "--check-theme" => args
                .next()
                .map(|path| Self::Check(kind, path.into()))
                .ok_or_else(|| format!("{option} requires a path")),
            _ => unreachable!(),
        }
    }

    pub(super) fn run(self, config_path: Option<PathBuf>) -> Result<(), String> {
        let bytes: &[u8] = match self {
            Self::List => return list(config_path),
            Self::Inspect(mode, code) => return super::inspect::run(mode, &code, config_path),
            Self::Check(kind, path) => {
                return check(kind, &path).map_err(|e| format!("{}: {e}", path.display()));
            }
            Self::Reference(Kind::Ui) => include_bytes!("../../docs/ui-themes.md"),
            Self::Reference(Kind::Syntax) => include_bytes!("../../docs/syntax-themes.md"),
            Self::Export(kind, name) => kind.bundled(&name)?,
        };
        io::stdout()
            .lock()
            .write_all(bytes)
            .map_err(|e| e.to_string())
    }
}

fn list(config_path: Option<PathBuf>) -> Result<(), String> {
    let settings = config::load_settings(config_path)?;
    let dir = settings.ui_theme_dir.as_deref();
    for (kind, selected, mut names) in [
        (
            Kind::Ui,
            settings.ui_theme_name,
            ui_theme::available_names(dir),
        ),
        (
            Kind::Syntax,
            settings.syntax_theme_name,
            config::available_syntax_theme_names(dir),
        ),
    ] {
        println!("{} themes:", kind.label());
        // On case-insensitive volumes the configured spelling can differ.
        if !names.contains(&selected) {
            names.push(selected.clone());
        }
        for name in names {
            let path = dir.map(|d| {
                d.join("themes")
                    .join(kind.label())
                    .join(format!("{name}.{}", kind.extension()))
            });
            let bundled = kind.bundled(&name).is_ok();
            let source = path
                .as_deref()
                .and_then(|p| local_source(p, bundled))
                .or_else(|| bundled.then(|| "bundled".to_owned()));
            let Some(source) = source else {
                continue;
            };
            let marker = if name == selected { '*' } else { ' ' };
            println!("  {marker} {name}  {source}");
        }
    }
    Ok(())
}

fn local_source(path: &Path, bundled: bool) -> Option<String> {
    let display = escape_control_characters(path.display());
    match fs::metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => Some(format!("{display} ({error})")),
        Ok(meta) if !meta.is_file() => Some(format!("{display} (not a regular file)")),
        Ok(_) if bundled => Some(format!("{display} (overrides bundled)")),
        Ok(_) => Some(display),
    }
}

fn check(kind: Kind, path: &Path) -> Result<(), String> {
    if path.extension().and_then(|s| s.to_str()) != Some(kind.extension()) {
        return Err(format!("expected a .{} file", kind.extension()));
    }
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("invalid theme name")?;
    config::validate_theme_name(name, kind.label())?;
    if !path.is_file() {
        return Err("expected an existing regular file".into());
    }
    let warnings = match kind {
        Kind::Ui => {
            let theme =
                UiTheme::parse(name, &fs::read_to_string(path).map_err(|e| e.to_string())?)?;
            // The runtime accepts extra siblings of completion.pending for compatibility.
            if let Some(completion) = theme
                .values
                .get("completion")
                .and_then(toml::Value::as_table)
                && let Some(key) = completion.keys().find(|key| key.as_str() != "pending")
            {
                return Err(format!("unknown key '{key}' in [completion]"));
            }
            Vec::new()
        }
        Kind::Syntax => {
            let bytes = fs::read(path).map_err(|e| e.to_string())?;
            let theme = ThemeSet::load_from_reader(&mut io::Cursor::new(&bytes))
                .map_err(|e| e.to_string())?;
            syntax_warnings(&bytes, theme.scopes.len())?
        }
    };
    println!(
        "Theme: {}\nType: {}",
        escape_control_characters(path.display()),
        kind.label()
    );
    for warning in &warnings {
        eprintln!("Warning: {warning}");
    }
    println!(
        "Status: {}",
        if warnings.is_empty() {
            "valid"
        } else {
            "loaded with warnings"
        }
    );
    Ok(())
}

// Syntect silently discards malformed scope rules and invalid global colors.
fn syntax_warnings(bytes: &[u8], loaded: usize) -> Result<Vec<String>, String> {
    let plist = plist::Value::from_reader(io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let entries = plist
        .as_dictionary()
        .and_then(|d| d.get("settings"))
        .and_then(|v| v.as_array())
        .ok_or("missing settings array")?;
    let first = entries
        .first()
        .and_then(|v| v.as_dictionary())
        .ok_or("missing global settings")?;
    let global = first
        .get("settings")
        .and_then(|v| v.as_dictionary())
        .ok_or("missing global settings")?;
    let mut warnings = Vec::new();
    if first.contains_key("scope") {
        warnings.push("Syntect treats the first entry as global and ignores its scope".to_string());
    }
    if let Some(gutter) = plist
        .as_dictionary()
        .and_then(|root| root.get("gutterSettings"))
        .and_then(|v| v.as_dictionary())
    {
        for key in ["foreground", "background"] {
            if gutter.get(key).is_some_and(invalid_color) {
                warnings.push(format!("invalid gutterSettings.{key} ignored by Syntect"));
            }
        }
    }
    for key in [
        "foreground",
        "background",
        "caret",
        "selection",
        "selectionForeground",
        "lineHighlight",
        "gutter",
        "gutterForeground",
        "findHighlight",
        "findHighlightForeground",
    ] {
        if global.get(key).is_some_and(invalid_color) {
            warnings.push(format!("invalid global color {key} ignored by Syntect"));
        }
    }
    let skipped = entries.len().saturating_sub(1 + loaded);
    if skipped > 0 {
        warnings.push(format!("Syntect ignored {skipped} scope rule(s)"));
    }
    Ok(warnings)
}

fn invalid_color(value: &plist::Value) -> bool {
    value
        .as_string()
        .and_then(|s| s.parse::<Color>().ok())
        .is_none()
}
