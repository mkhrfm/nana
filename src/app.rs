//! Application startup and terminal ownership.
use crate::{
    cli::{self, Options},
    clipboard,
    config::{Settings, load_keybindings, load_settings},
    editor::Editor,
    keybindings::Keybindings,
};
use std::{
    error::Error,
    io::{self, IsTerminal},
    path::Path,
};

pub(crate) fn run() -> Result<(), Box<dyn Error>> {
    #[cfg(windows)]
    if clipboard::worker()? {
        return Ok(());
    }
    let Some(Options {
        file_arg,
        config_arg,
        ignore_config,
        read_only,
        language_mode,
        selection,
    }) = cli::parse()
    else {
        return Ok(());
    };
    let termination_requested = crate::platform::termination_flag()?;
    let keybindings = match if ignore_config {
        Keybindings::load_with_system_clipboard("", "built-in defaults", clipboard::available())
    } else {
        load_keybindings(config_arg.clone())
    } {
        Ok(keybindings) => keybindings,
        Err(error) => {
            cli::print_error(error);
            std::process::exit(2);
        }
    };
    let settings = if ignore_config {
        Settings::default()
    } else {
        match load_settings(config_arg) {
            Ok(settings) => settings,
            Err(error) => {
                cli::print_error(error);
                std::process::exit(2);
            }
        }
    };
    let stdin_is_terminal = io::stdin().is_terminal();
    #[cfg(windows)]
    if let Some(path) = &file_arg {
        crate::platform::local_path(path).map_err(|error| file_open_error(path, error))?;
    }
    #[cfg(windows)]
    let probe_input = crate::platform::open_source;
    #[cfg(unix)]
    let probe_input = |path: &Path| std::fs::metadata(path);
    let mut editor = match file_arg {
        Some(path) if !stdin_is_terminal => match probe_input(&path) {
            Ok(_) => Editor::open(path.clone()).map_err(|error| file_open_error(&path, error))?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                Editor::read_stdin(Some(path))?
            }
            Err(error) => return Err(file_open_error(&path, error).into()),
        },
        Some(path) => Editor::open(path.clone()).map_err(|error| file_open_error(&path, error))?,
        None if stdin_is_terminal => Editor::open_untitled()?,
        None => Editor::read_stdin(None)?,
    };
    editor.configure(keybindings, settings, read_only);
    if let Some(mode) = language_mode {
        editor.set_startup_language_mode(mode)?;
    }
    if let Some(range) = selection
        && let Err(error) = editor.select_range(&range)
    {
        cli::print_error(error);
        std::process::exit(2);
    }
    ratatui::run(|terminal| editor.run(terminal, &termination_requested))?;
    Ok(())
}

fn file_open_error(path: &Path, error: io::Error) -> io::Error {
    let reason = if error.to_string() == "Only regular files can be edited" {
        "only regular files can be edited".to_owned()
    } else if error.kind() == io::ErrorKind::PermissionDenied {
        "permission denied".to_owned()
    } else {
        error.to_string()
    };
    io::Error::new(
        error.kind(),
        format!("cannot open '{}': {reason}", path.display()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn startup_file_errors_are_friendly_and_keep_the_path() {
        let path = Path::new("/restricted/secret.txt");
        let denied = file_open_error(path, io::Error::from(io::ErrorKind::PermissionDenied));
        assert_eq!(
            denied.to_string(),
            "cannot open '/restricted/secret.txt': permission denied"
        );

        let unsupported =
            file_open_error(path, io::Error::other("Only regular files can be edited"));
        assert_eq!(
            unsupported.to_string(),
            "cannot open '/restricted/secret.txt': only regular files can be edited"
        );
    }
}
