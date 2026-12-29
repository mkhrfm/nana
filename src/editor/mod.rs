//! Editor state and construction; behavior is implemented by private child modules.
mod bracket_matches;
mod comments;
mod completion;
mod dispatch;
mod editing;
mod error_view;
mod history;
mod input;
mod mouse;
mod movement;
mod render;
mod replace;
mod runtime;
mod save;
mod search;
mod selection;
mod selection_matches;
mod sticky;
mod syntax;
mod wrapping;

use crate::completion as completion_backend;
use crate::completion::{Candidates, FimError};
use crate::{
    clipboard, commands, config, document, keybindings, language_mode, text_input, ui_theme,
};
use commands::{
    COMMAND_DEFINITIONS, EditorCommand, ReplaceMode, parse_command_line,
    parse_command_line_with_aliases,
};
use completion::{is_backward_cursor_movement, is_cursor_movement};
use config::{
    IndentStyle, SearchMode, Settings, available_syntax_theme_names, default_syntax_theme,
    load_syntax_theme, setting_value,
};
use crossterm::event::{
    self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent,
    MouseEventKind,
};
use crossterm::execute;
use document::{Document, ExternalChange, SaveConflict, scratch};
use editing::default_indent;
use error_view::ErrorView;
use keybindings::{Action as KeyAction, BindingRow, Keybindings, Mode as KeyMode};
use language_mode::{LanguageMode, load_syntax_set, matching_language_modes};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Position},
    style::{Color, Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph},
};
pub(crate) use render::syntax_styles;
use render::*;
use runtime::KeyTrace;
use std::{
    borrow::Cow,
    collections::{HashMap, VecDeque},
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, Write},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use syntax::{cache_syntax_line, syntax_state_weight, trim_syntax_checkpoints};
use syntect::{
    easy::HighlightLines,
    highlighting::{
        HighlightState, Highlighter, RangedHighlightIterator, Style as SyntaxStyle, Theme,
    },
    parsing::{ParseState, ScopeStackOp, SyntaxSet},
};
use text_input::TextInput;
use unicode_general_category::{GeneralCategory, get_general_category};
use unicode_script::{Script, UnicodeScript};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

const VIEW_BYTES: usize = 256 * 1024;
const LINE_BYTES: usize = 64 * 1024;
const SYNTAX_ROWS: usize = 128;
const SYNTAX_CHECKPOINT_ROWS: usize = 64;
const SYNTAX_REPLAY_ROWS_PER_FRAME: usize = SYNTAX_CHECKPOINT_ROWS;
const SYNTAX_CHECKPOINT_HORIZON_ROWS: usize = SYNTAX_ROWS * SYNTAX_CHECKPOINT_ROWS;
const SYNTAX_BYTES: usize = 1024 * 1024;
const SYNTAX_STATE_BYTES: usize = 1024 * 1024;
const REPLACE_CHUNK_BYTES: usize = 128 * 1024;
const REPLACE_LOOKAHEAD_BYTES: usize = 16 * 1024;
const COMMAND_ERROR_DURATION: Duration = Duration::from_secs(3);
const DOUBLE_CLICK_INTERVAL: Duration = Duration::from_millis(500);

#[derive(Clone, Copy)]
struct TextPosition {
    offset: usize,
    row: usize,
    col: usize,
}
#[derive(Clone, Copy)]
struct AdditionalCursor {
    position: TextPosition,
    anchor: Option<TextPosition>,
    goal: Option<usize>,
}
impl AdditionalCursor {
    fn at(position: TextPosition) -> Self {
        Self {
            position,
            anchor: None,
            goal: None,
        }
    }
}
#[derive(Clone, Copy)]
enum MouseDrag {
    Text(TextPosition),
    Rectangle { column: u16, row: u16, moved: bool },
    Lines(TextPosition),
    Input(InputField),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum MouseClickTarget {
    Document,
    Gutter,
    Input(InputField),
}
#[derive(Clone, Copy)]
struct PreviousMouseClick {
    column: u16,
    row: u16,
    target: MouseClickTarget,
    at: Instant,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum InputField {
    Command,
    Search,
    SaveAs,
}
struct MouseRow {
    line_start: TextPosition,
    layout: MouseRowLayout,
    line_number_gutter: usize,
    body_offset: usize,
}
enum MouseRowLayout {
    Wrapped(wrapping::Start),
    Unwrapped { slice_end: usize },
}
pub(crate) struct Editor {
    keybindings: Keybindings,
    settings: Settings,
    completion_mode: completion_backend::Mode,
    completion_api: Option<completion_backend::ApiConfig>,
    highlight_matching_brackets: bool,
    surround_selection: bool,
    surround_pairs: Vec<config::SurroundPair>,
    read_only: bool,
    path: PathBuf,
    save_directory: PathBuf,
    untitled: bool,
    save_as_prompt: bool,
    save_as_directory: Option<PathBuf>,
    save_as_input: TextInput,
    save_as_completion: Option<CommandNameCompletion>,
    save_conflict_prompt: Option<SaveConflict>,
    quit_save_prompt: bool,
    quit_after_save: bool,
    document: Document,
    cursor: usize,
    additional_cursors: Vec<AdditionalCursor>,
    line_start: usize,
    row: usize,
    col: usize,
    page_rows: usize,
    top_offset: usize,
    top_row: usize,
    mouse_scrolled: bool,
    selection_view: bool,
    selection_columns: usize,
    horizontal_scroll: Option<usize>,
    selection: Option<TextPosition>,
    rectangular_selection: bool,
    mouse_drag: Option<MouseDrag>,
    previous_mouse_click: Option<PreviousMouseClick>,
    wrap: wrapping::Wrap,
    clipboard: File,
    show_line_numbers: bool,
    sticky_scroll: bool,
    sticky_scroll_lines: usize,
    sticky_visible_rows: usize,
    sticky_markdown_state: Option<MarkdownStickyState>,
    sticky_toml_state: Option<TomlStickyState>,
    show_last_key: bool,
    show_syntax_info: bool,
    last_key: Option<String>,
    command_mode: bool,
    command: TextInput,
    command_name_completion: Option<CommandNameCompletion>,
    prompt_picker: Option<PromptPicker>,
    incremental_search: Option<IncrementalSearch>,
    last_search_mode: SearchMode,
    search_history: Vec<String>,
    search_history_navigation: Option<SearchHistoryNavigation>,
    command_history: Vec<String>,
    command_history_navigation: Option<CommandHistoryNavigation>,
    command_error: Option<(String, Instant)>,
    command_notice: Option<(String, Instant)>,
    last_completion_error: Option<String>,
    error_view: Option<ErrorView>,
    replacement: Option<ReplacementTask>,
    line_ending: &'static str,
    language_mode: LanguageMode,
    indent_char: &'static str,
    indent_width: usize,
    dirty: bool,
    syntax_set: Option<Arc<SyntaxSet>>,
    syntax_theme: Option<Theme>,
    syntax_cache: VecDeque<SyntaxLine>,
    syntax_viewport: Option<SyntaxState>,
    syntax_frontier: Option<SyntaxState>,
    syntax_frame_first: bool,
    syntax_checkpoints: VecDeque<SyntaxState>,
    syntax_last_view_start: Option<usize>,
    syntax_rewinding: bool,
    syntax_plain_from: Option<usize>,
    // Earliest syntax line invalidated by the active edit transaction.
    syntax_edit_start: Option<usize>,
    syntax_replay_remaining: usize,
    syntax_replay_pending: bool,
    #[cfg(test)]
    syntax_lines_parsed: usize,
    completion: Option<Completion>,
    pending_fim: Option<PendingFim>,
    fim_candidate: Option<FimCandidate>,
    fim_worker_active: Arc<AtomicBool>,
    undo: Vec<EditorSnapshot>,
    redo: Vec<EditorSnapshot>,
    history_version: u64,
    saved_version: u64,
    next_version: u64,
    last_edit_group: Option<EditGroup>,
    command_depth: usize,
    macro_commands: Vec<MacroAction>,
    macro_pending: Vec<MacroAction>,
    macro_recording: bool,
    replaying: bool,
    quit_requested: bool,
    deferred_events: VecDeque<Event>,
    key_trace: Option<KeyTrace>,
}

const HISTORY_LIMIT: usize = 64;
const COMMAND_HISTORY_LIMIT: usize = 64;
const MACRO_COMMAND_LIMIT: usize = 4_096;
const MACRO_LITERAL_LIMIT: usize = 256 * 1024;
const MACRO_REPLAY_COMMAND_LIMIT: usize = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EditGroup {
    Insert,
    Backspace,
    Delete,
    Completion,
    Other,
}

struct EditorSnapshot {
    document: Document,
    cursor: usize,
    additional_cursors: Vec<AdditionalCursor>,
    line_start: usize,
    row: usize,
    col: usize,
    top_offset: usize,
    top_row: usize,
    wrap_top: Option<wrapping::Start>,
    selection: Option<TextPosition>,
    rectangular_selection: bool,
    history_version: u64,
    // Boundary for the transition from this document version to the next.
    syntax_change_start: Option<usize>,
}
#[derive(Clone)]
struct MacroAction {
    command: EditorCommand,
    selection: SelectionAction,
}

#[derive(Clone, Copy)]
enum SelectionAction {
    Preserve,
    Extend,
    MoveFromEdge { backward: bool },
    Clear,
}

struct Completion {
    start: usize,
    end: usize,
    candidates: Candidates,
    selected: usize,
}
struct PendingFim {
    receiver: mpsc::Receiver<Result<Vec<String>, FimError>>,
    max_candidates: usize,
    history_version: u64,
    cursor: usize,
    selection: Option<usize>,
}
struct FimCandidate {
    texts: Vec<String>,
    selected: usize,
    history_version: u64,
    cursor: usize,
    selection: Option<usize>,
}
struct CommandNameCompletion {
    candidates: Vec<String>,
    current: String,
    selected: Option<usize>,
}
enum PickerKind {
    Command {
        shortcuts: HashMap<String, Vec<String>>,
    },
    LanguageMode,
    Keybindings(KeyMode),
}
enum PickerItem<'a> {
    Command { name: &'a str, keys: &'a [String] },
    LanguageMode(LanguageMode),
    Keybinding(BindingRow<'a>),
}
struct PromptPicker {
    kind: PickerKind,
    query: String,
    selected: usize,
}
struct IncrementalSearch {
    input: TextInput,
    origin: TextPosition,
    previous_selection: Option<TextPosition>,
    matched: Option<(usize, usize)>,
    mode: SearchMode,
    invalid_pattern: bool,
}
struct CommandHistoryNavigation {
    draft: String,
    index: usize,
}
struct SearchHistoryNavigation {
    draft: String,
    index: usize,
}
struct SyntaxLine {
    // One bit per grapheme up to the last excluded bracket. None means unknown.
    ignored_brackets: Option<Arc<[u64]>>,
    start: usize,
    styles: Vec<SyntaxStyle>,
    stale: bool,
}
#[derive(Clone)]
struct SyntaxState {
    state_weight: usize,
    next: usize,
    row: usize,
    highlight_state: HighlightState,
    parse_state: ParseState,
}

struct MarkdownStickyState {
    next: usize,
    row: usize,
    parse_state: ParseState,
    headings: [Option<(usize, usize)>; 6],
    base_headings: [Option<(usize, usize)>; 6],
    heading_events: VecDeque<(usize, usize, usize)>,
    history_floor: Option<usize>,
    previous_line: Option<(usize, usize)>,
}

#[derive(Clone)]
struct TomlTableContext {
    row: usize,
    start: usize,
    path: Option<Vec<String>>,
}

struct TomlStickyState {
    next: usize,
    row: usize,
    parse_state: ParseState,
    contexts: VecDeque<TomlTableContext>,
    base_contexts: Vec<TomlTableContext>,
    history_floor: Option<usize>,
}

struct ReplacementTask {
    source: Document,
    before: EditorSnapshot,
    output: File,
    regex: regex::Regex,
    replacement: String,
    expand_captures: bool,
    source_len: usize,
    search_range: std::ops::Range<usize>,
    scan_at: usize,
    output_at: usize,
    staged_len: usize,
    replacements: usize,
    first_changed: Option<usize>,
    cursor: usize,
    mapped_cursor: Option<usize>,
    mapped_mark: Option<usize>,
}

impl Editor {
    pub(crate) fn open(path: PathBuf) -> io::Result<Self> {
        let document = Document::open(&path)?;
        Self::from_document(path, document, false)
    }
    pub(crate) fn read_stdin(path: Option<PathBuf>) -> io::Result<Self> {
        let directory = std::env::current_dir()?;
        let untitled = path.is_none();
        let path = path
            .unwrap_or_else(|| directory.join(format!(".nana-untitled-{}", std::process::id())));
        let mut stdin = crate::platform::unbuffered_stdin()?;
        let document = Document::read_from(&mut stdin, &path)?;
        let mut editor = Self::from_document(path, document, untitled)?;
        editor.save_directory = directory;
        Ok(editor)
    }
    fn from_document(path: PathBuf, document: Document, untitled: bool) -> io::Result<Self> {
        // Detection inspects a fixed prefix; untouched bytes retain their original line endings.
        let sample_end = document.len().min(document::PAGE_BYTES);
        let mut crlf = false;
        for offset in 1..sample_end {
            if document.byte(offset - 1)? == b'\r' && document.byte(offset)? == b'\n' {
                crlf = true;
                break;
            }
        }
        let sample_end = document.len().min(16 * 1024);
        let mode_sample = document.text(0..sample_end).unwrap_or_default();
        let language_mode = LanguageMode::from_path(&path, &mode_sample);
        let has_syntax = language_mode.syntax_name().is_some();
        let (indent_char, indent_width) = default_indent(&document, language_mode)?;
        let mut wrap = wrapping::Wrap::default();
        wrap.set_tab_width(indent_width);
        Ok(Self {
            keybindings: Keybindings::default(),
            settings: Settings::default(),
            completion_mode: completion_backend::Mode::File,
            completion_api: None,
            highlight_matching_brackets: true,
            surround_selection: true,
            surround_pairs: config::default_surround_pairs(),
            read_only: false,
            path,
            save_directory: std::env::current_dir()?,
            untitled,
            save_as_prompt: false,
            save_as_directory: None,
            save_as_input: TextInput::default(),
            save_as_completion: None,
            save_conflict_prompt: None,
            quit_save_prompt: false,
            quit_after_save: false,
            document,
            cursor: 0,
            additional_cursors: Vec::new(),
            line_start: 0,
            row: 0,
            col: 0,
            page_rows: 1,
            top_offset: 0,
            top_row: 0,
            mouse_scrolled: false,
            selection_view: false,
            selection_columns: 80,
            horizontal_scroll: None,
            selection: None,
            rectangular_selection: false,
            mouse_drag: None,
            previous_mouse_click: None,
            wrap,
            clipboard: scratch()?,
            show_line_numbers: false,
            sticky_scroll: true,
            sticky_scroll_lines: 5,
            sticky_visible_rows: 0,
            sticky_markdown_state: None,
            sticky_toml_state: None,
            show_last_key: false,
            show_syntax_info: false,
            last_key: None,
            command_mode: false,
            command: TextInput::default(),
            command_name_completion: None,
            prompt_picker: None,
            incremental_search: None,
            last_search_mode: SearchMode::CaseSensitive,
            search_history: Vec::new(),
            search_history_navigation: None,
            command_history: Vec::new(),
            command_history_navigation: None,
            command_error: None,
            command_notice: None,
            last_completion_error: None,
            error_view: None,
            replacement: None,
            line_ending: if crlf { "CRLF" } else { "LF" },
            language_mode,
            indent_char,
            indent_width,
            dirty: false,
            syntax_set: has_syntax.then(load_syntax_set),
            syntax_theme: Some(default_syntax_theme()),
            syntax_cache: VecDeque::new(),
            syntax_viewport: None,
            syntax_frontier: None,
            syntax_frame_first: false,
            syntax_checkpoints: VecDeque::new(),
            syntax_last_view_start: None,
            syntax_rewinding: false,
            syntax_plain_from: None,
            syntax_edit_start: None,
            syntax_replay_remaining: SYNTAX_REPLAY_ROWS_PER_FRAME,
            syntax_replay_pending: false,
            #[cfg(test)]
            syntax_lines_parsed: 0,
            completion: None,
            pending_fim: None,
            fim_candidate: None,
            fim_worker_active: Arc::new(AtomicBool::new(false)),
            undo: Vec::new(),
            redo: Vec::new(),
            history_version: 0,
            saved_version: 0,
            next_version: 1,
            last_edit_group: None,
            command_depth: 0,
            macro_commands: Vec::new(),
            macro_pending: Vec::new(),
            macro_recording: false,
            replaying: false,
            quit_requested: false,
            deferred_events: VecDeque::new(),
            key_trace: KeyTrace::from_env()?,
        })
    }
    pub(crate) fn open_untitled() -> io::Result<Self> {
        let directory = std::env::current_dir()?;
        let path = directory.join(format!(".nana-untitled-{}", std::process::id()));
        let mut editor = Self::open(path)?;
        editor.save_directory = directory;
        editor.untitled = true;
        Ok(editor)
    }
    fn position(&self) -> TextPosition {
        TextPosition {
            offset: self.cursor,
            row: self.row,
            col: self.col,
        }
    }
}
impl Editor {
    fn apply_settings(&mut self, settings: &Settings) {
        self.syntax_theme = Some(settings.syntax_theme.clone());
        self.show_last_key = setting_value(settings.common.last_key, None, false);
        self.sticky_scroll = setting_value(settings.common.sticky_scroll, None, true);
        self.sticky_scroll_lines = setting_value(settings.common.sticky_scroll_lines, None, 5);
        self.last_search_mode =
            setting_value(settings.common.search_mode, None, SearchMode::CaseSensitive);
        self.completion_mode = settings.completion_mode;
        self.completion_api = settings.completion_api.clone();
        self.apply_language_mode_settings(settings);
    }

    fn apply_language_mode_settings(&mut self, settings: &Settings) {
        let mode = self.language_mode.command_name();
        let specific = settings
            .language_modes
            .get(mode)
            .cloned()
            .unwrap_or_default();
        self.show_line_numbers =
            setting_value(specific.line_numbers, settings.common.line_numbers, true);
        self.wrap.enabled = setting_value(specific.wrap, settings.common.wrap, false);
        self.indent_char = match setting_value(
            specific.indent_style,
            settings.common.indent_style,
            if self.indent_char == "tab" {
                IndentStyle::Tab
            } else {
                IndentStyle::Space
            },
        ) {
            IndentStyle::Space => "space",
            IndentStyle::Tab => "tab",
        };
        self.indent_width = setting_value(
            specific.indent_width,
            settings.common.indent_width,
            self.indent_width,
        );
        self.highlight_matching_brackets = setting_value(
            specific.highlight_matching_brackets,
            settings.common.highlight_matching_brackets,
            true,
        );
        self.surround_selection = setting_value(
            specific.surround_selection,
            settings.common.surround_selection,
            true,
        );
        self.surround_pairs = specific
            .surround_pairs
            .or_else(|| settings.common.surround_pairs.clone())
            .unwrap_or_else(config::default_surround_pairs);
        self.wrap.set_tab_width(self.indent_width);
    }
}

#[cfg(test)]
mod acceptance_tests;

impl Editor {
    pub(crate) fn set_startup_language_mode(&mut self, mode: LanguageMode) -> io::Result<()> {
        self.execute_editor_command(EditorCommand::SetLanguageMode(mode))?;
        Ok(())
    }

    pub(crate) fn configure(
        &mut self,
        keybindings: Keybindings,
        settings: Settings,
        read_only: bool,
    ) {
        self.keybindings = keybindings;
        self.settings = settings;
        self.read_only = read_only;
        let settings = self.settings.clone();
        self.apply_settings(&settings);
    }
}
