use std::{
    fs,
    path::{Path, PathBuf},
};

pub const DEFAULT_THEME: &str = "nana-dark";

#[derive(Clone, Debug)]
pub struct UiTheme {
    #[allow(dead_code)] // Consumed by UI rendering in the next theme implementation step.
    pub name: String,
    #[allow(dead_code)] // Keep validated theme data available for the UI rendering step.
    pub values: toml::Table,
}

impl UiTheme {
    pub fn builtin_default() -> Self {
        Self::parse(
            DEFAULT_THEME,
            include_str!("../assets/themes/ui/nana-dark.toml"),
        )
        .expect("bundled Nana UI theme must be valid")
    }

    pub fn load(name: &str, config_dir: Option<&Path>) -> Result<Self, String> {
        validate_name(name)?;
        if let Some(dir) = config_dir {
            let path = dir.join("themes").join("ui").join(format!("{name}.toml"));
            match fs::read_to_string(&path) {
                Ok(text) => {
                    return Self::parse(name, &text)
                        .map_err(|error| format!("{}: {error}", path.display()));
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(format!("{}: {error}", path.display())),
            }
        }
        Self::parse(name, Self::bundled(name)?)
    }

    pub fn bundled(name: &str) -> Result<&'static str, String> {
        match name {
            "nana-dark" => Ok(include_str!("../assets/themes/ui/nana-dark.toml")),
            "nana-light" => Ok(include_str!("../assets/themes/ui/nana-light.toml")),
            _ => Err(format!("unknown UI theme '{name}'")),
        }
    }

    pub fn parse(name: &str, text: &str) -> Result<Self, String> {
        validate_name(name)?;
        let values = text
            .parse::<toml::Table>()
            .map_err(|error| error.to_string())?;
        validate_theme(&values)?;
        if let Some(declared) = values.get("name").and_then(toml::Value::as_str)
            && declared != name
        {
            return Err(format!(
                "theme name '{declared}' does not match selected name '{name}'"
            ));
        }
        Ok(Self {
            name: name.to_owned(),
            values,
        })
    }
}

pub fn available_names(config_dir: Option<&Path>) -> Vec<String> {
    let mut names = vec!["nana-dark".to_owned(), "nana-light".to_owned()];
    if let Some(dir) = config_dir {
        let theme_dir = dir.join("themes").join("ui");
        if let Ok(entries) = fs::read_dir(theme_dir) {
            names.extend(entries.flatten().filter_map(|entry| {
                let path = entry.path();
                (path.extension().and_then(|extension| extension.to_str()) == Some("toml"))
                    .then(|| path.file_stem()?.to_str().map(str::to_owned))
                    .flatten()
                    .filter(|name| validate_name(name).is_ok())
            }));
        }
    }
    names.sort();
    names.dedup();
    names
}

fn validate_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return Err(format!("invalid UI theme name '{name}'"));
    }
    Ok(())
}

fn validate_theme(root: &toml::Table) -> Result<(), String> {
    let allowed: &[(&str, &[&str])] = &[
        ("", &["name"]),
        (
            "common",
            &[
                "foreground",
                "background",
                "selection-foreground",
                "selection-background",
                "cursor-foreground",
                "cursor-background",
            ],
        ),
        (
            "status",
            &["foreground", "background", "keyword-foreground"],
        ),
        (
            "status.notice",
            &["foreground", "background", "keyword-foreground"],
        ),
        (
            "status.error",
            &["foreground", "background", "keyword-foreground"],
        ),
        (
            "prompt",
            &[
                "foreground",
                "background",
                "cursor-foreground",
                "cursor-background",
            ],
        ),
        ("prompt.selection", &["foreground", "background"]),
        (
            "prompt.choices",
            &[
                "affirmative-foreground",
                "negative-foreground",
                "cancel-foreground",
            ],
        ),
        (
            "popup",
            &[
                "foreground",
                "background",
                "border-foreground",
                "title-foreground",
                "key-foreground",
                "description-foreground",
            ],
        ),
        (
            "popup.selection",
            &[
                "foreground",
                "background",
                "key-foreground",
                "description-foreground",
            ],
        ),
        (
            "info-bar",
            &[
                "foreground",
                "background",
                "separator",
                "separator-foreground",
            ],
        ),
        (
            "info-bar.items",
            &[
                "file-name-foreground",
                "language-mode-foreground",
                "encoding-foreground",
                "line-ending-foreground",
                "indent-foreground",
                "position-foreground",
                "cursor-codepoint-foreground",
                "cursor-syntax-foreground",
                "syntax-foreground",
                "wrap-foreground",
                "macro-foreground",
                "read-only-foreground",
                "modified-foreground",
                "last-key-foreground",
            ],
        ),
        ("completion.pending", &["foreground"]),
        ("sticky-scroll", &["background"]),
    ];
    for (section, keys) in allowed {
        if section.is_empty() {
            if let Some(value) = root.get("name")
                && !value.is_str()
            {
                return Err("name must be a string".into());
            }
            continue;
        }
        let mut table = root;
        let mut missing = false;
        for part in section.split('.').filter(|part| !part.is_empty()) {
            let Some(value) = table.get(part) else {
                missing = true;
                break;
            };
            table = value
                .as_table()
                .ok_or_else(|| format!("[{section}] must be a table"))?;
        }
        if missing {
            continue;
        }
        for (key, value) in table {
            if value.is_table()
                && matches!(
                    (*section, key.as_str()),
                    ("status", "notice" | "error")
                        | ("prompt", "selection" | "choices")
                        | ("popup", "selection")
                        | ("info-bar", "items")
                )
            {
                continue;
            }
            if !keys.contains(&key.as_str()) {
                return Err(format!("unknown key '{key}' in [{section}]"));
            }
            if *section == "info-bar" && key == "separator" {
                if !value.is_str() {
                    return Err("[info-bar].separator must be a string".into());
                }
            } else {
                let color = value
                    .as_str()
                    .ok_or_else(|| format!("[{section}].{key} must be a #RRGGBB color"))?;
                if color.len() != 7
                    || !color.starts_with('#')
                    || !color[1..].bytes().all(|b| b.is_ascii_hexdigit())
                {
                    return Err(format!("[{section}].{key} must be a #RRGGBB color"));
                }
            }
        }
    }
    for key in root.keys() {
        if ![
            "name",
            "common",
            "status",
            "prompt",
            "popup",
            "info-bar",
            "completion",
            "sticky-scroll",
        ]
        .contains(&key.as_str())
        {
            return Err(format!("unknown UI theme section '{key}'"));
        }
    }
    Ok(())
}

pub fn config_theme_dir(config_path: Option<&Path>) -> Option<PathBuf> {
    config_path.and_then(Path::parent).map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_bundled_ui_themes_and_rejects_unknown_or_invalid_themes() {
        assert_eq!(UiTheme::load("nana-dark", None).unwrap().name, "nana-dark");
        assert_eq!(
            UiTheme::load("nana-light", None).unwrap().name,
            "nana-light"
        );
        assert!(UiTheme::load("../nana-dark", None).is_err());
        assert!(UiTheme::load("missing", None).is_err());
        assert!(UiTheme::parse("x", "[common]\nforeground = 'red'\n").is_err());
        assert!(
            UiTheme::parse(
                "x",
                "[common]\nforeground = '#FFFFFF'\nunknown = '#000000'\n"
            )
            .is_err()
        );
    }

    #[test]
    fn completion_pending_color_is_validated_and_available() {
        let theme = UiTheme::parse("x", "[completion.pending]\nforeground = '#777777'\n").unwrap();
        assert_eq!(
            theme.values["completion"]["pending"]["foreground"].as_str(),
            Some("#777777")
        );
        assert!(UiTheme::parse("x", "[completion.pending]\nforeground = 'gray'\n").is_err());
    }

    #[test]
    fn info_bar_uses_language_mode_item_name() {
        let theme = UiTheme::parse(
            "x",
            "[info-bar.items]\nlanguage-mode-foreground = '#123456'\n",
        )
        .unwrap();
        assert_eq!(
            theme.values["info-bar"]["items"]["language-mode-foreground"].as_str(),
            Some("#123456")
        );
        assert!(UiTheme::parse("x", "[info-bar.items]\nformat-foreground = '#123456'\n").is_err());
    }

    #[test]
    fn user_theme_file_overrides_bundled_theme() {
        let dir = std::env::temp_dir().join(format!("nana-ui-theme-{}", std::process::id()));
        let theme_dir = dir.join("themes/ui");
        fs::create_dir_all(&theme_dir).unwrap();
        fs::write(
            theme_dir.join("nana-dark.toml"),
            "[common]\nforeground = '#123456'\n",
        )
        .unwrap();
        let theme = UiTheme::load("nana-dark", Some(&dir)).unwrap();
        assert_eq!(
            theme.values["common"]["foreground"].as_str(),
            Some("#123456")
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
