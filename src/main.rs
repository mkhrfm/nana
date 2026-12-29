mod app;
mod cli;
mod clipboard;
mod commands;
mod completion;
mod config;
mod document;
mod editor;
mod keybindings;
mod language_mode;
mod platform;
mod selection_range;
mod text_input;
mod ui_theme;

fn main() {
    if let Err(error) = app::run() {
        cli::print_error(error);
        std::process::exit(1);
    }
}
