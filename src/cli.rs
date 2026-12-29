//! Command-line options and early-exit commands.
mod inspect;
mod themes;
use crate::config::{
    ConfigFileStatus, config_path, initialize_config, load_keybindings, load_settings,
};
use crate::document::STDIN_LIMIT_MIB;
use crate::language_mode::{LanguageMode, language_mode_from_command_name};
use std::fmt::Display;
use std::path::PathBuf;

fn escape_control_characters(value: impl Display) -> String {
    let text = value.to_string();
    if !text.chars().any(char::is_control) {
        return text;
    }
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if character.is_control() {
            escaped.extend(character.escape_debug());
        } else {
            escaped.push(character);
        }
    }
    escaped
}

pub(crate) fn print_error(error: impl Display) {
    eprintln!("nana: {}", escape_control_characters(error));
}

pub(crate) struct Options {
    pub(crate) file_arg: Option<PathBuf>,
    pub(crate) config_arg: Option<PathBuf>,
    pub(crate) ignore_config: bool,
    pub(crate) read_only: bool,
    pub(crate) selection: Option<crate::selection_range::SelectionRange>,
    pub(crate) language_mode: Option<LanguageMode>,
}

pub(crate) fn parse() -> Option<Options> {
    let mut file_arg = None;
    let mut config_arg = None;
    let mut show_version = false;
    let mut show_help = false;
    let mut show_license = false;
    let mut show_third_party_notices = false;
    let mut show_config_reference = false;
    let mut theme_command = None;
    let mut init_config = false;
    let mut check_config = false;
    let mut ignore_config = false;
    let mut read_only = false;
    let mut language_mode = None;
    let mut selection = None;
    let mut options_enabled = true;
    let mut args = std::env::args_os().skip(1).peekable();
    while let Some(arg) = args.next() {
        if options_enabled && arg == "--" {
            options_enabled = false;
            continue;
        }
        if options_enabled
            && let Some(option) = arg
                .to_str()
                .filter(|value| value.starts_with('-') && *value != "-")
        {
            match option {
                "--version" | "-V" => show_version = true,
                "--help" | "-h" => show_help = true,
                "--license" => show_license = true,
                "--third-party-notices" => show_third_party_notices = true,
                "--config-reference" => show_config_reference = true,
                "--inspect-syntax" | "--theme-reference" | "--list-themes" | "--export-theme"
                | "--check-theme" => {
                    if theme_command.is_some() {
                        print_error("specify only one theme command");
                        std::process::exit(2);
                    }
                    theme_command = Some(themes::Command::parse(option, &mut args).unwrap_or_else(
                        |error| {
                            print_error(error);
                            std::process::exit(2);
                        },
                    ));
                }
                "--init-config" => init_config = true,
                "--check-config" => check_config = true,
                "--no-config" => ignore_config = true,
                "--read-only" => read_only = true,
                "--select" => {
                    let value = args.next().and_then(|value| value.into_string().ok());
                    let range = value
                        .as_deref()
                        .ok_or_else(|| "--select requires a range".to_owned())
                        .and_then(crate::selection_range::SelectionRange::parse);
                    let range = range.unwrap_or_else(|error| {
                        print_error(error);
                        std::process::exit(2);
                    });
                    if selection.replace(range).is_some() {
                        eprintln!("nana: --select may only be specified once");
                        std::process::exit(2);
                    }
                }
                "--language-mode" => {
                    let Some(name) = args.next().and_then(|value| value.into_string().ok()) else {
                        eprintln!("nana: --language-mode requires a language mode name");
                        std::process::exit(2);
                    };
                    let Some(mode) = language_mode_from_command_name(&name) else {
                        print_error(format_args!("unknown language mode '{name}'"));
                        std::process::exit(2);
                    };
                    if language_mode.replace(mode).is_some() {
                        eprintln!("nana: --language-mode may only be specified once");
                        std::process::exit(2);
                    }
                }
                "--config" => {
                    let Some(path) = args.next() else {
                        eprintln!("nana: --config requires a path");
                        std::process::exit(2);
                    };
                    if config_arg.replace(PathBuf::from(path)).is_some() {
                        eprintln!("nana: --config may only be specified once");
                        std::process::exit(2);
                    }
                }
                value if value.starts_with("--config=") => {
                    let path = &value["--config=".len()..];
                    if path.is_empty() {
                        eprintln!("nana: --config requires a path");
                        std::process::exit(2);
                    }
                    if config_arg.replace(PathBuf::from(path)).is_some() {
                        eprintln!("nana: --config may only be specified once");
                        std::process::exit(2);
                    }
                }
                _ => {
                    eprintln!(
                        "nana: unknown option: {}\nTry 'nana --help' for usage.",
                        escape_control_characters(option)
                    );
                    std::process::exit(2);
                }
            }
            continue;
        }
        if file_arg.is_none() {
            file_arg = Some(arg);
        }
    }
    if let Some(command) = theme_command {
        if show_version
            || show_license
            || show_third_party_notices
            || show_config_reference
            || init_config
            || check_config
            || show_help
            || ignore_config
            || read_only
            || language_mode.is_some()
            || selection.is_some()
            || file_arg.is_some()
            || (config_arg.is_some()
                && !matches!(
                    command,
                    themes::Command::List | themes::Command::Inspect(..)
                ))
        {
            print_error(
                "theme commands run alone; only --list-themes and --inspect-syntax accept --config PATH",
            );
            std::process::exit(2);
        }
        if let Err(error) = command.run(config_arg) {
            print_error(error);
            std::process::exit(2);
        }
        return None;
    }
    if show_version {
        println!("nana {}", env!("CARGO_PKG_VERSION"));
        return None;
    }
    if show_license {
        print!("{}", include_str!("../LICENSE"));
        return None;
    }
    if show_third_party_notices {
        print!("{}", include_str!("../THIRD-PARTY-NOTICES"));
        return None;
    }
    if show_config_reference {
        print!("{}", include_str!("../docs/config-reference.md"));
        return None;
    }
    if init_config {
        if config_arg.is_some() {
            eprintln!("nana: --init-config cannot be combined with --config");
            std::process::exit(2);
        }
        if let Err(error) = initialize_config(|path, status| {
            let verb = match status {
                ConfigFileStatus::Created => "Created",
                ConfigFileStatus::Kept => "Kept",
            };
            println!("{verb} {}", escape_control_characters(path.display()));
        }) {
            print_error(error);
            std::process::exit(2);
        }
        return None;
    }
    if check_config {
        match load_keybindings(config_arg.clone())
            .and_then(|_| load_settings(config_arg.clone()).map(|_| ()))
        {
            Ok(()) => {
                let (path, explicit) = config_path(config_arg);
                match path {
                    Some(path) => println!(
                        "Configuration: {}\nSource: {}\nStatus: valid",
                        escape_control_characters(path.display()),
                        if explicit {
                            "explicit"
                        } else {
                            "auto-discovery"
                        }
                    ),
                    None => println!("Configuration: none (built-in defaults)\nStatus: valid"),
                }
            }
            Err(error) => {
                print_error(error);
                std::process::exit(2);
            }
        }
        return None;
    }
    if show_help {
        println!(
            "nana {}\n\
             \n\
             Usage: nana [OPTIONS] [FILE]\n\
             \n\
             Open FILE for editing. With no FILE, open an untitled document.\n\
             When FILE is omitted or does not exist, import up to {STDIN_LIMIT_MIB} MiB\n\
             from redirected standard input.\n\
             \n\
             Options:\n\
             -h, --help     Print this help and exit\n\
             -V, --version  Print version information and exit\n\
             --read-only    Disable saving for this session\n\
             --select RANGE  Select an inclusive range (5, 5..8, 3:1..5:eol)\n\
             --language-mode NAME  Select the language mode at startup\n\
             --config PATH  Read configuration from PATH\n\
             --no-config    Ignore config.toml and use built-in defaults\n\
             --init-config  Create missing config.toml and AGENTS.md files\n\
             --config-reference  Print the configuration reference in Markdown and exit\n\
             --check-config Diagnose the selected configuration and exit\n\
             --inspect-syntax LANGUAGE CODE  Print scopes and colors as JSON Lines\n\
             --theme-reference ui|syntax  Print theme editing instructions\n\
             --list-themes  List configured themes and sources (* selected)\n\
             --export-theme ui|syntax NAME  Print a bundled theme unchanged\n\
             --check-theme ui|syntax PATH  Check one theme file independently\n\
             --license      Print the Nana license and exit\n\
             --third-party-notices  Print third-party notices and exit\n\
             \n\
             Editing keys: Ctrl+S save, Ctrl+Q quit, Ctrl+R open the command line, Ctrl+G search.",
            env!("CARGO_PKG_VERSION")
        );
        return None;
    }
    if ignore_config && config_arg.is_some() {
        eprintln!("nana: --no-config cannot be combined with --config");
        std::process::exit(2);
    }
    if selection.is_some() && file_arg.is_none() {
        eprintln!("nana: --select requires a file");
        std::process::exit(2);
    }
    Some(Options {
        file_arg: file_arg.map(PathBuf::from),
        config_arg,
        ignore_config,
        read_only,
        language_mode,
        selection,
    })
}
