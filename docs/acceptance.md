# Acceptance criteria

These criteria describe Nana's expected behavior. See [Testing](testing.md) for verification procedures and performance thresholds, and [Windows testing](windows-testing.md) for Windows-specific procedures.

- [Files and recovery](#files-and-recovery)
- [Commands and keybindings](#commands-and-keybindings)
- [Editing and search](#editing-and-search)
- [Selections and clipboard](#selections-and-clipboard)
- [Navigation and layout](#navigation-and-layout)
- [Language modes and highlighting](#language-modes-and-highlighting)
- [Themes and selection colors](#themes-and-selection-colors)
- [Rendering and platform limits](#rendering-and-platform-limits)
- [Shell installer](#shell-installer)
- [Windows installation](#windows-installation)
- [Standalone uninstall](#standalone-uninstall)

## Files and recovery

### Startup and command-line interface

#### Diagnostics, help, and version

Format startup errors as readable diagnostics prefixed with `nana:`. Keep Rust’s structured `Debug` representation out of user-facing output, write the diagnostic to standard error, and retain the failure exit status. An error opening a file includes the path and reason. For a directory or other non-regular file, the message explains that only regular files can be edited. For insufficient permissions, it reports that the file cannot be read.

A named pipe (FIFO) with no writer produces an error immediately, whether specified directly or through a symlink. The diagnostic identifies the supplied path and says that only regular files can be edited. The exit status is 1. On Linux, when an existing write lease prevents Nana from opening a file, Nana returns a startup error without waiting for the lease to be released.

Escape control characters in dynamic text printed for file-opening, configuration, and argument errors and in the output of `--init-config` and `--check-config`. Display ESC, BEL, CR, and LF as `\u{1b}`, `\u{7}`, `\r`, and `\n`, respectively. Preserve ordinary characters, including Japanese, and the fixed line breaks in help, usage, and configuration output.

- `nana --version` and `nana -V` print the package version to standard output and exit successfully.
- `nana -h` and `nana --help` print usage and the main key bindings to standard output and exit successfully.
- Unsupported options produce a standard-error diagnostic and a nonzero exit status.

#### Opening a document and reading standard input

With no file argument and no redirected input, Nana opens an empty untitled document. `Ctrl+S` prompts for a filename and saves it directly in the startup working directory. If the named file does not exist but its parent directory does, Nana opens a document under that name and creates the file on `Ctrl+S`. Save failures appear in the info bar.

When standard input is redirected from a non-terminal source, Nana loads it as the document. A specified existing file takes precedence. With no file argument, the document is untitled and `Ctrl+S` prompts for a filename. If the supplied file path does not exist, `Ctrl+S` saves the input to that path. Editing keys still come from the terminal after Nana finishes reading standard input.

Redirected input is limited to 64 MiB (67,108,864 bytes). Nana reads at most one extra byte to detect overflow and keeps that byte out of the working file. On overflow, Nana reports the limit to standard error before opening a document, exits with status 1, and leaves any specified destination untouched. Opening an existing file by path is exempt from this limit.

#### Read-only sessions

`nana --read-only [FILE]` allows edits using temporary storage and blocks all document saves, including `Ctrl+S`, Save As, and saving on exit. The info bar reports rejected saves. The screen shows `[RO]`, and `[+]` marks unsaved changes. `--read-only` appears in `--help` and is accepted before or after the file argument. Attempting to save and then exiting leaves the original file intact.

### Saving and quitting

#### Save and quit prompts

`Ctrl+S` saves the current document. `Ctrl+Q` exits immediately if there are no unsaved changes. Otherwise, it offers to save, discard, or cancel. Choosing save follows the same flow as `Ctrl+S`, including the filename prompt for an untitled document and any external-change prompt, and quits only after a successful save. Choosing discard exits without saving. Canceling or encountering a save error returns to editing.

In the command prompt, `save` and `quit` use the same flows as `Ctrl+S` and `Ctrl+Q`, including interactive prompts for the save name, external changes, and unsaved changes on exit. Save and external-change confirmations show distinct word choices and display `Esc (or `Ctrl+[`) to cancel`. Both cancellation keys work.

#### External changes and file permissions

When a file changes externally after it is loaded, saving offers to overwrite, save as, or cancel. If the file was deleted, the choices are to recreate it, save as, or cancel. Saving the current edits to the original path requires an explicit choice. Save As creates a new file in the original file's directory. A name that matches the current filename or an existing file produces an error and preserves existing files. Canceling preserves both the original file and unsaved edits.

When saving an existing file, Nana checks that it can open the original for writing. If permissions or an ACL prevent this, including when permissions are lost before saving, Nana reports an error and leaves the original in place. Creating a file follows the parent directory's permissions. For both creation and recreation, Nana protects a destination another process creates just before the save. If the destination changes identity after confirmation, Nana asks for confirmation again.

On file systems with macOS extended ACLs or Linux POSIX access ACLs, saving an existing file preserves its owner, group, mode, and ACL. For a setuid or setgid file, or when reading, restoring, or verifying metadata fails, Nana preserves the original and offers a filename prompt for Save As. `Esc` returns to editing. On other Unix systems, Nana preserves the file mode, and ACL preservation is outside the guarantee.

#### Windows file metadata

The Windows storage criteria cover Windows 11 x64, Windows Terminal, and local NTFS. When a normal save or an overwrite confirmed after a conflict cannot preserve the owner, access permissions, or alternate data streams, or when metadata verification fails, Nana preserves the original file and unsaved edits and offers Save As. `Esc` returns to editing. Save As succeeds with a new name and protects existing files.

### Recovery on termination

On `SIGTERM` or `SIGHUP`, Nana saves unsaved edits to `<filename>.save` alongside a regular file or to `nana.save` for an untitled document, restores the terminal, and exits. When the recovery name is taken, it uses the first available numbered suffix, starting with `.save.1`. It creates no recovery file for an unchanged document or a read-only session and preserves the original file. Recovery requires the signal handler to run. `SIGKILL` and power loss are outside its scope.

On Windows, `CTRL_BREAK_EVENT` saves unsaved edits to a `.save` file alongside the original or to `nana.save` in the working directory for an untitled document, then exits. Existing names are protected by adding a numbered suffix. An unchanged document or read-only session produces no recovery file. A recovery failure is reported as an error and a nonzero exit status.

### Editing and document encoding

Nana supports selecting, inserting, and deleting Unicode text, including Japanese text and emoji. Saving and reopening the document preserves the edited text.

Nana supports UTF-8 and preserves whether the input had a UTF-8 BOM when it saves. The info bar identifies UTF-8 with a BOM, and the BOM is kept separate from editable text. With or without a BOM, a trailing LF or CRLF present on load is preserved outside the range of ordinary end-of-document movement. Appending at the document end inserts text before that line ending. The same rules apply to empty text, BOM-only documents, and documents containing only LF or CRLF.

### Bounded reads for large files

- Reads before the first frame and editor resident memory must stay within fixed bounds as file size grows. Skip full-file line indexing at startup.
- Cursor movement, editing, and saving preserve the entire document, including offscreen content, without loading the whole file into memory. Use temporary disk for the internal clipboard, completion candidates, and the candidate indexes. Retain every candidate.

See the [large-file tests](testing.md#bounded-reads-for-large-files) for time, memory, and read limits. The [storage design](bounded-storage.md) describes the working set and the time required for operations such as saving and completion.

## Commands and keybindings

### Default controls

| Action | Key or command |
|---|---|
| Save | `Ctrl+S`, `save` |
| Quit | `Ctrl+Q`, `quit` |
| Start searching | `start-search` |
| Edit text | `backspace`, `delete`, `newline`, `indent`, `unindent` |
| Undo / redo | `Ctrl+Z` / `Ctrl+Y`, `undo` / `redo` |
| Record, stop, play, or clear a macro | `macro-record` / `macro-stop` / `macro-play [count]` / `macro-clear` |
| Move the cursor | Arrow keys, `Home`, `End`, `move-left`, `move-right`, `move-up`, `move-down`, `line-home`, `line-end` |
| Move up or down one screen | `PageUp` / `PageDown`, `Ctrl+U` / `Ctrl+J`, `page-up` / `page-down` |
| Select a range | `Shift` with cursor movement |
| Copy, cut, or paste using the internal clipboard | `copy` / `cut` / `paste`. The default clipboard for `Ctrl+C` / `Ctrl+X` / `Ctrl+V` depends on the platform and session. |
| Cut from the cursor to the end of the line | `Ctrl+K`, `cut-to-line-end` |
| Invoke completion | `Ctrl+W` |
| Open the command prompt | `Ctrl+R` |
| Run a command | `Enter` after entering the command |
| Open the keybinding list | `keybindings` |
| Set or toggle line numbers | `line-number [true / false / toggle]` (omitting the argument toggles), `set number` / `set nonumber` |
| Go to the start of the line | `line-start` (first non-whitespace character), `line-home` (`Home` action) |
| Go to the beginning or end of the file | `file-start` / `file-end`, `Ctrl+Home` / `Ctrl+End` |
| Go to a specific line | `goto-line <line>` (numbering starts at 1, and a line outside the document produces an error without moving the cursor) |
| Insert text | `insert-text 'text'` |
| Replace literal text or a regular expression | `replace 'search' 'replacement'`, `replace-regex 'pattern' 'replacement'` |
| Toggle comments | `Ctrl+L`, `comment` / `toggle-comment` |
| Indent or unindent | `Tab` / `Shift+Tab`, `indent` / `unindent` |
| Set indentation for the session | `set-indent space\|tab width` |
| Set the language mode for the session | `language-mode [mode]` (omitting the argument opens the searchable picker) |

See [Key bindings](keybindings.md) for the command reference.

### Command prompt

#### Command discovery and execution

`Ctrl+R` opens the command prompt. Pressing `Enter` with an empty or whitespace-only prompt lists built-in commands and configured aliases. Typing part of a name filters the list without regard to ASCII letter case. Select with the up and down arrows or `Ctrl+P` and `Ctrl+N`, then press `Enter` to fill the prompt with the name and a trailing space. Add any required arguments and press `Enter` to run the command. If there are no matches, `Enter` keeps the list open. `Esc` and `Ctrl+[` return to the editor.

`line-start` moves to the first non-whitespace character on the line, `file-start` and `file-end` move to the beginning and end of the document, and `goto-line <line>` moves to the requested line. Command-name completion appends a space once the match is unique. `insert-text 'hello world'` inserts the quoted text as one argument, including the space. The prompt also supports toggling line numbers and key display, selecting a language mode, and toggling comments using the selected language's syntax.

#### Command history

The prompt keeps the 64 most recent executed entries for the session. The up arrow or `Ctrl+P` moves back through history, and the down arrow or `Ctrl+N` moves forward. Moving past the newest entry restores the draft from before history navigation. History clears on restart.

### Shortcut hints in the command list

- A command with an effective editor-mode binding shows its keys after its name in configuration notation. Hints reflect defaults, remapping, unbinding, and overridden assignments. On narrow screens, the command name takes priority and only complete key names that fit are shown.
- `search` and `start-search` show the same search-start shortcuts. Internal copy and system clipboard shortcuts appear on the rows for their respective commands. A shortcut assigned directly to an alias appears only on that alias's row.

### Command-based key handling

- Editor-mode and command-prompt keystrokes resolve to the corresponding `EditorCommand` and run through the shared command executor. The key handlers delegate document edits and changes to prompt state to the executor.

### Emacs-style key aliases

- Ctrl+P, Ctrl+N, Ctrl+F, and Ctrl+B run the same commands as Up, Down, Right, and Left, respectively. Ctrl+E and Ctrl+A run the same commands as End and Home, and Ctrl+H and Ctrl+D run the same commands as Backspace and Delete.
- Ctrl+U and Ctrl+J run the same commands as Page Up and Page Down. Nana uses keys it can recognize without enabling an extended keyboard protocol. Each page movement covers the number of visible content rows, excluding the status bar.
- In editor mode, Ctrl+W invokes completion and Ctrl+N moves down. Tab and Shift+Tab run indent and unindent, respectively. These bindings do not insert literal tab characters.
- Ctrl+G starts search in editor mode. Tab invokes completion in the command and Save As prompts. Ctrl+Tab has no default search or prompt completion action.
- Esc and `Ctrl+[` cancel in editor mode. `Ctrl+[` also runs the Esc command in the command prompt. Ctrl+Escape has no default cancellation action in editor mode.
- In the command and Save As prompts, Shift+Left, Shift+Right, Shift+Home, and Shift+End select text. Typing replaces the selection. Plain Home and End move to the start and end, respectively, without selecting text.

### Configurable keybindings

#### Configuration discovery and CLI

- Nana automatically looks for `$XDG_CONFIG_HOME/nana/config.toml`. If `XDG_CONFIG_HOME` is unset or empty, it uses `$HOME/.config/nana/config.toml`. On Windows, if both variables are unset or empty, it uses `%APPDATA%\nana\config.toml`. `--init-config`, `--check-config`, and normal startup follow the same discovery rules. Nana uses built-in defaults when the automatically discovered file is absent.
- `--config PATH` and `--config=PATH` load the named TOML file. If the file is missing, unreadable, or invalid, Nana reports the path and reason on standard error and exits with status 2 before opening the terminal UI. `--help` and `--version` respond without reading the configuration.
- `--no-config` ignores the entire automatically discovered `config.toml`, including invalid settings, and starts with built-in defaults. Combining it with `--config PATH` produces a configuration error.
- `--init-config` prepares the default configuration directory. It creates a commented `config.toml` and an `AGENTS.md` guide to checking and editing the configuration, skipping either file if present. It preserves existing regular files and symlinks to regular files. It reports each path as created or preserved and succeeds when both files already exist. If a path is a directory, a symlink cannot be resolved, or file creation fails, it reports the path and reason and exits with status 2. Rerunning after partial creation fills in any missing file.
- `--check-config` checks the same automatically discovered file as startup or the path supplied with `--config PATH`, reports the path, configuration source, and validity, then exits. An invalid or missing explicit configuration produces a reason on standard error and exit status 2. If automatic discovery finds no file, the command reports the built-in defaults as valid.
- `--config-reference` prints the bundled Markdown reference to standard output regardless of whether a valid configuration file exists. It leaves the configuration directory untouched.
- `--init-config`, `--check-config`, and `--config-reference` run without opening the editor UI.

#### Mode-specific bindings and aliases

- `[keybindings.editor]`, `[keybindings.command]`, `[keybindings.search]`, and `[keybindings.save-as]` are independent. The Save As prompt has its own input state and bindings. Tab completes regular filenames in the target directory without saving, and Enter confirms the save. Saving to an existing file is refused. Command history is unavailable in the Save As prompt.
- A `[keybindings.common]` operation applies to every mode that defines it. Mode-specific entries take precedence over common entries. A common operation that no mode defines is a configuration error.
- An operation without a configuration entry keeps its default bindings. A configured entry replaces the defaults for that operation, and an empty array unbinds it. A configured key also takes precedence over another operation's default binding.
- Assigning the same key to several operations in a mode produces a startup error when the assignments come from the same mode-specific table or when common bindings conflict within a mode. A mode-specific assignment can override a common assignment in that mode. The same key may be used in different modes.
- Unknown modes, operation names, or key representations, and bindings specified as values other than arrays, produce startup errors. An unbound printable key inserts its character.
- With no configuration, each mode uses its default bindings. Ctrl+Tab is unassigned by default in editor mode and in the command and Save As prompts.
- Define aliases in `[aliases]` using names made up of letters, digits, and hyphens. An alias can be the first word of a command line or a binding operation in any mode. Arguments are appended to the configured command. Nana rejects alias cycles and collisions with built-in command names. When a key invokes an alias, selection handling, undo and redo, and macro recording follow the expanded command's rules.

#### Startup settings

- `[settings.common]` supports `line-numbers`, `wrap`, `indent-style` (`space` or `tab`), `indent-width` (1–16), `search-mode` (`case-sensitive`, `case-insensitive`, `regex`, or `regex-case-insensitive`), `last-key`, `sticky-scroll`, and `sticky-scroll-lines` (1–20). Sticky Scroll is enabled by default and shows up to 5 lines by default. `[settings.<language-mode>]` supports line numbers, wrapping, indentation style, and indentation width.
- Resolve each setting independently from its language-mode table, then the common table, then Nana's defaults. An explicit `false` is valid. With no indentation setting at any level, use the existing language-mode defaults and infer indentation from document contents. Language-mode table names match `language-mode` command names. `typescript` applies to TypeScript and TSX.
- `search-mode` sets the initial search mode after startup. Ctrl+G cycles modes during a search. `last-key = true` enables key display at startup. The `line-number`, `wrap`, and `last-key` commands change their settings during the session, as do `sticky-scroll [true / false / toggle]` and `sticky-scroll-lines <1..20>` for Sticky Scroll.
- Unknown setting or language-mode names, invalid types or values, and `search-mode` or `last-key` in a language-mode table are configuration errors detected before editor startup and by `--check-config`.

### Keybindings list

- Open the command prompt with Ctrl+R and run `keybindings` without arguments to open the read-only list in `editor` mode. Tab cycles through `editor`, `command`, `search`, and `save-as`. Shift+Tab cycles in reverse. Switching modes keeps the filter text.
- Filter by key name in `config.toml` notation, by operation name, or by English description such as `Save file`. A complete key name follows configuration matching rules, including the case of printable keys. Partial key names, operation names, and descriptions match substrings without regard to ASCII letter case. Backspace removes the final filter character and Ctrl+U clears the filter.
- Up, Down, Ctrl+P, and Ctrl+N move the highlight. Enter leaves the list open without running the selected operation. Esc or `Ctrl+[` closes the list and preserves the cursor position, selection, document, and undo and redo history.
- The list reflects the assignments resolved at startup for each mode, including the selected default clipboard bindings and aliases. It displays `unbound` if an empty array removed all keys from an operation or if other operations took all its keys. The list describes keys in the binding table. Key delivery remains subject to the terminal, and behavior can depend on the current input state.
- `keybindings` is a reserved built-in command name. An alias with that name causes a startup configuration error.

### Selection in command and search prompts

- The command and incremental search prompts share a text input state that keeps the cursor and selection on grapheme boundaries. Shift+Left and Shift+Right select prompt text. Typing or pasting replaces the selection, and Backspace or Delete removes it.
- Clicking prompt text in the status row moves the cursor. Dragging selects a range. Terminal cell coordinates for full-width characters map to the correct grapheme boundary.
- Edits to the search prompt update incremental search. The command prompt keeps completion, history, and command execution available while supporting selection edits.

## Editing and search

### Indentation

`Tab` inserts an indent unit at the start of the current or selected lines. `Shift+Tab` removes one unit based on the configured character and width. File-content inference takes precedence over the language defaults when it yields a result.

| Language mode | Default indent |
|---|---|
| Makefile | Tab, width 4 |
| JavaScript, TypeScript, JSON, YAML, HTML, CSS, SCSS | Spaces, width 2 |
| All other modes | Spaces, width 4 |

Use `set-indent space|tab width` from `Ctrl+R` to change the indent character and width for the current session. The info bar shows the current values. Entering a newline carries forward the current line's leading spaces and tabs.

### Undo and redo

- Undo and redo restore edits made by insertion, deletion, selection replacement, newline insertion, auto-indent, internal paste, comment toggling, and terminal paste.
- Adjacent typing is grouped into one undo step. Each terminal paste is a separate step, even when pastes are consecutive. Each `insert-text` invocation, including through a key-bound alias, each operation that surrounds a selection with a pair, and each selection deletion with Delete or Backspace is also a separate step. Consecutive Delete presses or consecutive Backspace presses without a selection are grouped by key.
- Undo and redo work across saves. Returning to the saved state clears `[+]`, and a new edit clears redo history. Undo history retains the latest 64 steps for the current session.
- Use Ctrl+Z and Ctrl+Y in editor mode or `undo` and `redo` in the command prompt. Ctrl+R opens the command prompt.

### Macro recording and playback

- Open the command prompt with Ctrl+R and run `macro-record` to start recording, then run `macro-stop` to commit the recording. The info bar displays `[REC]` during recording.
- Recording captures movement, Shift selection, insertion, deletion, newline insertion, comment toggling, and internal copy, cut, and paste. Terminal pastes into the document are recorded as literal text. Commands executed from the command prompt are recorded when they edit the document, while typing and editing in the prompt are omitted. Nana rejects system clipboard operations, completion, mouse operations, undo and redo, and display settings changes during recording.
- `macro-play [count]` plays the macro 1–1000 times from the current cursor position. One Undo reverses the entire playback. Ctrl+G cancels playback and restores the document to its state at the start of playback. Other terminal events received during playback are processed afterward in their original order.
- Each session holds one macro with up to 4096 operations and 256 KiB of literal text. The previous macro stays available until a new recording is committed. `macro-clear` clears the macro. Nana rejects recording or playback that exceeds the limits.
- Playback runs synchronously in a single event loop without progress updates. Nana checks for cancellation every 64 operations. There is no time guarantee for an individual operation.

### Incremental search

#### Search modes and matching

- Start search with Ctrl+G or the `search` command. As the query changes, search forward from the position where the search began. If no match occurs before the end of the document, wrap to its start and search up to the starting position. Select the first match. If there is no match, preserve the starting position and report the result in the info bar.
- During a search, Ctrl+G cycles through case-sensitive (`Search: `), case-insensitive (`Search[i]: `), regular expression (`Search[*]: `), and case-insensitive regular expression (`Search[*i]: `) modes and reruns the search. Regular expressions use Rust regex syntax. An invalid pattern is reported in the info bar and preserves the starting position.
- Regex anchors `^`, `$`, `\A`, and `\z` use the actual document boundaries. In multiline mode, `^` and `$` use the actual logical line boundaries. Search origins, scan windows, forward and backward search ranges, and wraparound boundaries never act as document edges. Unicode word boundaries consider the surrounding characters in the document. Zero-width matches are supported at the end of a document and in an empty document.
- Nana remembers the last search mode during the current session. After accepting or canceling a search, starting it again with Ctrl+G uses that mode. The mode is discarded when Nana exits.

#### Query and match navigation

- Left or Ctrl+B moves the query cursor left, and Right or Ctrl+F moves it right. Home or Ctrl+A moves to the beginning, and End or Ctrl+E moves to the end. Typing inserts at the query cursor. Backspace or Ctrl+H deletes the preceding grapheme and Delete or Ctrl+D deletes the following grapheme. Changes to the query rerun the search.
- Enter accepts the match position and saves a nonempty query to session history. Searches that end any other way leave history unchanged. Page Up or Ctrl+U recalls older entries and Page Down or Ctrl+J recalls newer entries. Moving forward past the newest entry restores the query present before history navigation.
- A terminal bracketed paste inserts the first line at the query cursor, replaces any selection in the query, and reruns the search. A paste whose first line is empty has no effect. A paste that would exceed the 64 KiB query limit displays an error above the search prompt and preserves the query and match range. Paste works in read-only sessions and preserves the document, unsaved state, and undo and redo history.
- Up or Ctrl+N finds the next match starting from the end of the current match. Down or Ctrl+P finds a match before the start of the current match. Forward navigation skips overlapping regex matches and advances to the next grapheme boundary after a zero-width match. Navigation wraps at the document boundaries, including after a zero-width match at the end of the document.
- Esc or `Ctrl+[` cancels the search and restores the cursor and selection from before the search started. When the search prompt has no selection, Ctrl+C copies the document selection to the clipboard and keeps the search open.

#### Search window

- Nana searches without loading the entire document into memory. It scans in 16 KiB steps with 16 KiB of overlapping look-ahead, adjusted to UTF-8 boundaries. Short matches can cross scan boundaries, and a match longer than 16 KiB can be found if it fits in the window. A regex match that substantially exceeds the window can be truncated or missed.
- Regex modes show `(windowed: 16 KiB overlap)` in the search prompt. Literal search keeps its regular display and cursor position.

### Text replacement

`replace 'search' 'replacement'` replaces literal matches. `replace-regex 'pattern' 'replacement'` replaces regular expression matches and supports `$0`, `$1`, `${name}`, and `$$` in the replacement string.

Replacement operates within the selection, if present, or throughout the document. A regular expression match must fit within the selection, and anchors use the selection boundaries as the search boundaries. After a successful replacement, the selection collapses to the resulting cursor position. When there are no matches or an error occurs, the selection stays in place. An empty search term, invalid regular expression, or no matches leaves the document intact. Large documents show a progress percentage, and the changes are applied to the document only after staging completes. One undo reverses the replacement.

### Inline completion

#### Document words

Nana offers words from the open document as candidates and inserts the chosen candidate into the word being edited.

#### OpenAI-compatible requests and previews

In OpenAI-compatible mode, Nana uses the base URL and model in `[completion]` to send a fill-in-the-middle (FIM) request to `/completions`. It requests 3 candidates by default, with a configurable range of 1–10. Temperature defaults to 0.2 and accepts values from 0.0 to 2.0. Context is limited to 128 lines before and 32 lines after the cursor, up to 32 KiB total.

A loading indicator appears at the beginning of the info bar until candidates arrive. Nana removes end markers and deduplicates the resulting candidates. The remaining candidates appear as gray previews, with the selected index and total count in the info bar. Customize the preview color with `[completion.pending].foreground` in the UI theme.

While previewing a multiline candidate, leave the line-number gutter blank for rows added by the candidate's line breaks, including a row that contains original text to the right of the cursor. The original document lines shifted downward keep their original line numbers. Nana updates numbering when the candidate is accepted.

- `Tab` and `Shift+Tab` cycle through candidates.
- `Ctrl+W`, `Enter`, the right arrow, and `Ctrl+F` accept the candidate and place the cursor after it.
- The left arrow and `Ctrl+B` accept the candidate and place the cursor before it.
- Other cursor movements accept the candidate before proceeding. Movement toward the beginning, such as `Ctrl+P`, starts from the insertion point.
- `Esc` discards the preview.

One acceptance by keyboard or mouse is one independent edit. One undo restores the pre-acceptance text and cursor position while preserving prior typing and earlier completions. One redo restores the accepted insertion.

#### Response limits and errors

The HTTP response body is limited to 2 MiB. The status line, all header lines, and all chunk-size lines share a cumulative limit of 64 KiB, including line breaks. Reads are bounded even for a very long line without a line break. Exceeding either limit is a communication error. Enough small headers or tiny chunks can reach the metadata limit even when the body is under 2 MiB.

The completion backend uses a shared 30-second deadline for DNS resolution, all connection attempts, request transmission, and response processing. It checks the deadline immediately before returning success. Subsequent channel delivery and UI polling are outside the deadline. Stale responses are discarded. Since OS name resolution cannot be canceled, Nana allows at most one resolver helper thread across the process and returns an error for another hostname request while resolution is still pending. IP literals bypass DNS resolution.

A communication failure produces a completion error in the info bar and preserves the document. Run `last-error` from `Ctrl+R` to open the latest error. HTTP error details include the requested candidate count, HTTP status, and response body. The viewer wraps to fit the display and supports scrolling to the end with the up and down arrows or `Page Up` and `Page Down`. `Esc` returns to editing. The latest error remains available for the session after the notice disappears or a later completion succeeds.

## Selections and clipboard

### Selection and internal clipboard

Use keyboard or mouse gestures to select character or line ranges and copy, cut, and paste them within Nana. `Backspace` and `Delete`, including `Ctrl+H` and `Ctrl+D`, delete the entire selection.

- Left-clicking in the document moves the cursor, and dragging with the left button selects a range at grapheme boundaries. Two successive left-clicks on the same document cell within 500 ms select the word at that position using Unicode word boundaries. A run of Han, Hiragana, or Katakana characters is selected as one range bounded by punctuation, brackets, or symbols. Clicks with `Shift` or `Alt` do not trigger word selection.
- Clicking in the line-number gutter selects an entire logical line. Dragging from the gutter selects multiple logical lines.
- Double-clicking the same cell in the command, search, or save-name field selects a Unicode word.

Nana keeps the internal clipboard in a temporary file and provides separate commands for the OS clipboard.

### Shift+click selection

- Shift+left-click in the document moves the cursor to the clicked position and selects up to that point. Start from the current cursor when there is no selection, or use the existing selection's start as the fixed anchor. Use the anchor when extending, shrinking, or clearing the selection.
- Preserve ordinary click, drag, and Alt+click behavior.

### Selecting a range by position

#### Range commands

- The argument-free built-in command `select-all` selects the entire document, equivalent to `select 1..end`. Leave an empty document unselected. Reject extra arguments.
- `select RANGE` and `nana --select RANGE FILE` select the same range. Both endpoints are inclusive. Logical lines and grapheme columns start at 1. `5` expands to `5:1..5:eol` and `5..8` to `5:1..8:eol`.
- In a line position, `end` means the last logical line. In a column position, `end` means the last character and `eol` includes the entire line ending, including CRLF. A range can address the empty line after a final newline. On a line without a newline, `eol` reaches the end of the document. See [Selecting a range](keybindings.md#selecting-a-range).
- On success, replace the existing selection and any additional cursors with one range. On error, preserve the current selection and cursors. Keep the viewport in place if the entire range is visible. If it fits, scroll only as far as needed. If it is larger than the viewport, show it from its start.
- At startup, a missing value, repeated `--select`, missing file argument, or out-of-bounds range exits with status 2 before opening the UI.

#### Cursor movement from a selection

- Ordinary cursor movement starts from the selection's end for forward operations such as Ctrl+F, Ctrl+N, Right, Down, End, and PageDown. Backward operations such as Ctrl+B, Ctrl+P, Left, Up, Home, and PageUp start from its beginning. This clears the selection in either case. Apply the same rules to selections in both directions and to each additional cursor's own range. Shift-selection continues from the current cursor.

### Surrounding a selection

- Typing a built-in quote, parenthesis, square bracket, brace, or angle bracket surrounds a nonempty selection with the matching pair. Either delimiter triggers an asymmetric pair. The feature is enabled by default and can be controlled with `surround-selection` in common and language-specific settings. Typing behaves normally when the feature is disabled or the selection is empty.
- For the built-in double and single quotes, prefix occurrences of the corresponding quote and backslash with a backslash. The other built-in pairs leave the contents intact.
- `surround-pairs` replaces the list for the specified scope. `triggers` accepts a single character or an array of single-character strings. `start` and `end` can contain multiple characters. If `escape` is configured, use it to escape occurrences of itself and both delimiter strings in the selection.
- Surround each rectangular or multiple-cursor selection range separately. Skip empty line ranges, leave line breaks outside the delimiters, and stop at the actual end of short lines without padding. Reject duplicate or overlapping ranges with an error and leave the document intact. One undo step restores all ranges.

### Multiple cursors

#### Placement and movement

- Alt+left-click in the document toggles an additional cursor at the clicked grapheme boundary when the button is released. A click at the primary cursor leaves it in place. Esc clears all additional cursors, keeping the primary cursor. With one cursor, Esc retains its usual behavior.
- An ordinary click or drag clears additional cursors and resumes single-cursor operation. An Alt+drag with zero column width places only a cursor on each affected line. Dragging to the next column creates a half-open selection on each line, with each cursor at the ending column. Nana draws and edits each range independently. Option+drag works when the terminal delivers the event. Orca Terminal configurations that intercept it for local selection are outside the test scope.
- Left/Right, Up/Down, PageUp/PageDown, Home/End, Ctrl+Home/Ctrl+End, and Shift-selection apply at every cursor. Vertical movement preserves an independent target display column for each cursor and stays on grapheme boundaries, including at wrap boundaries. When cursors converge, merge them and give the primary cursor priority.
- With one or more cursors, Shift+Up/Down preserves each selection anchor. Reversing direction can shrink or clear the selection.
- Draw additional cursors distinctly from the primary cursor at the correct visible positions with wrapping, line numbers, wide characters, and large files. Scroll to keep the lowest cursor in view even when the primary cursor is still visible.

#### Editing

- Text input, Backspace, and Delete apply at every cursor. Cut deletes the selected ranges and puts their contents on the clipboard in document order, separated by LF. Paste inserts the same text at each cursor or replaces each selection, including when the pasted text spans multiple lines.
- Tab, Shift+Tab, and line-comment toggling apply once per affected line. Block-comment toggling surrounds each entire selection with one pair of delimiters. Reject the whole comment operation if any selected ranges overlap. Insert newlines and automatic indentation in one operation, deriving the indentation from each cursor's line.
- `cut-to-line-end` (`Ctrl+K`) cuts from each cursor to the end of its line and writes the pieces to the configured clipboard backend in document order, separated by LF. On a line with multiple cursors, cut once from the leftmost cursor. A clipboard failure leaves the document intact. Undo restores the text and cursor positions.
- With additional cursors, reject completion, search and replace commands, and macro playback. Display the reason and preserve the document and the full cursor set. Allow operations that leave document positions and contents intact, including saving, quitting, and changing display settings.
- Treat each edit at multiple positions as one undo step. Undo and redo restore the document and the positions of all cursors together. A failed edit leaves the entire document intact.

### Marks

- Run mark commands without arguments through Ctrl+R. They have no default shortcuts. Reject the commands when additional cursors are present.
- `set-mark` stores one mark per document at the current cursor position, keeps the selection, and briefly displays the saved position.
- `goto-mark` moves to the mark. `exchange-point-and-mark` swaps the cursor and the mark. Both clear the selection.
- `select-to-mark` creates a regular selection between the cursor and the mark without moving the cursor. Exclude the later endpoint. Equal endpoints clear the selection.
- When no mark is set, attempting to move to it, swap with it, or select to it reports an error and preserves the cursor and selection. Ordinary movement and clearing the selection preserve the mark.
- Adjust the mark for edits before it. An insertion at the mark leaves it before the inserted text. A deletion covering it moves it to the start of that deletion. Undo and redo restore the mark with the document version. The mark lasts for the current session.

### Clipboard on macOS, Linux, and Windows

#### Backend selection

- Outside SSH, Ctrl+C, Ctrl+X, and Ctrl+V use the OS clipboard by default on local macOS when `pbcopy` and `pbpaste` are available, on Linux with the tools described below, and in interactive Windows sessions. Other sessions default to the internal clipboard. Override a mode's defaults in its `[keybindings.<mode>]` section of `config.toml` with `copy`, `cut`, and `paste` or `clipboard-copy`, `clipboard-cut`, and `clipboard-paste`.
- On Linux, use Wayland when `WAYLAND_DISPLAY` is nonempty and `/usr/bin/wl-copy` and `/usr/bin/wl-paste` are executable. Otherwise, use the X11 `CLIPBOARD` selection when `DISPLAY` is nonempty and `/usr/bin/xclip` is executable. If neither tool set is available, default to the internal clipboard. Verify writes by reading back and comparing the contents, apply a two-second deadline to each command, and keep the selected backend if a transfer fails.
- Over SSH, enable OSC 52 for Ctrl+C, Ctrl+X, and Ctrl+K with `[settings.common].osc52 = true`. The default is off. Nana keeps a copy in the internal clipboard for Ctrl+V. If standard output is a terminal, the UTF-8 payload is at most 64 KiB, and the write succeeds, a cut proceeds after sending even if the terminal ignores OSC 52. Otherwise, preserve the document, selection, and internal clipboard.

#### Copy, cut, and paste

- Copy the selection to the OS clipboard and remove text on cut only after a successful OS write. Pasting replaces the selection. Copy or cut with an empty selection and paste with an empty payload do nothing.
- In command and search input, Ctrl+C and Ctrl+X first use the selected text in the field, and Ctrl+X also deletes that text. With no selection in the field, Ctrl+C copies the document selection and Ctrl+X does nothing. Ctrl+V pastes only the first line from the clipboard and replaces any selection in the field. Esc and `Ctrl+[` cancel the mode.
- Preserve UTF-8, line endings, and trailing newlines. Show an error and preserve the document, selection, and internal clipboard when the transfer exceeds 8 MiB, times out after two seconds, or fails. On macOS, reject copies with RTF or EPS headers. On Windows, use `CF_UNICODETEXT`, reject copies containing embedded NULs, and reject pastes containing invalid UTF-16.

#### Terminal bracketed paste

- Limit both raw input and decoded UTF-8 to 8 MiB. An oversized paste reports one error, discards input through the exact closing marker, and resumes handling subsequent keys. Preserve the document, selection, history, internal clipboard, and input fields on rejection. Continue responding to poll timeouts and termination signals while receiving paste input.
- Insert pasted text literally, with neither key interpretation nor automatic indentation. Reject multiline pastes in the command field. Pasting into that field leaves execution to the user.
- In the save name field, insert at the cursor or replace the selected text and dismiss filename completion. Reject pastes containing line breaks or leaving a save name longer than 64 KiB while preserving the field contents and selection. Ignore terminal paste during save confirmation, conflict confirmation, and language selection.

## Navigation and layout

### Display columns during vertical movement

- Preserve the target terminal display column during vertical movement. Use the renderer's widths for Japanese characters, emoji, combining sequences, and tabs at their configured width. If the target cell falls inside a wide character or tab, move to the start of its grapheme. On a short line, move to the end of the line.
- Retain the original target column across consecutive vertical moves, including reversals. Reset it after horizontal movement. The same behavior applies to Shift-selection, each cursor independently, and PageUp/PageDown. The info bar reports grapheme columns.

### Horizontal scrolling

- With wrapping off, a horizontal wheel event or Shift with a vertical wheel event moves the viewport three graphemes left or right. The cursor, selection, and document contents stay in place.
- The leftmost offset is zero. The rightmost offset is the end of the longest visible document line. Nana determines this limit from the viewport without scanning the entire document. Vertical scrolling preserves the horizontal offset.
- Horizontal scrolling is disabled with wrapping on and while entering a command, search query, or save path. Editing, moving the cursor with the keyboard, or changing a display setting resumes cursor following. Clicking and dragging preserve the horizontal offset.
- Mouse coordinates correspond to the scrolled viewport, and a cursor outside the viewport is hidden.
- Visible lines, line numbers, and mouse row coordinates use the rendering budgets of 64 KiB per line and 256 KiB per screen. If a long line contains no newline within the budget, Nana stops without scanning to the end of that line to find subsequent lines.

### Vertical mouse wheel scrolling

- One wheel notch over the document scrolls the viewport three display rows down or up and preserves the cursor and selection. Wrapped rows each count as one display row.
- After scrolling, cursor movement and editing keep the viewport in place whenever at least one cursor is visible. If all cursors are offscreen, either action scrolls just far enough to reveal the nearest cursor.
- While entering a command, search query, or save path, wheel input leaves the document and input cursor in place and preserves existing input field behavior.

### Line wrapping

- Wrapping defaults to off. Open the command prompt with Ctrl+R and use `wrap [true / false / toggle]` to change the display setting. With no argument, the command toggles wrapping.
- With wrapping on, wrap at grapheme boundaries within the document area's width excluding line numbers. Show the line number on the first display row of each document line.
- Up, Down, Ctrl+P, and Ctrl+N move by display row and retain the target cell column. PageUp, PageDown, and their aliases move by one document viewport height in display rows. Wrapping does not change how Left, Right, Home, or End move the cursor.
- Preserve selection, copy, cut, paste, and syntax colors. The info bar shows document coordinates and other editor state, with `Wrap` indicating that wrapping is on. Resizing, toggling line numbers, or toggling wrapping preserves document positions and selections.
- Save the original line breaks without adding display wraps. Preserve UTF-8 and LF or CRLF line endings. Wrapping must meet the same time, RSS, and read limits as unwrapped rendering. See [large-file tests](testing.md#bounded-reads-for-large-files).

#### Cursor responsiveness

- Reuse the layout and Unicode pages for the displayed range when document contents and viewport width stay the same.
- Avoid repeatedly redrawing the document while idle. Movements in the same input batch as a setting change or resize use the updated document width.

#### Editing and viewport position

- When typing, deleting, inserting a newline, or pasting recomputes the layout, preserve the viewport's top position while the cursor remains visible.
- If an edit deletes or replaces content at or before the top, realign the viewport to a valid display row. If a combining character puts the viewport's top inside a grapheme, advance to the next grapheme boundary.
- If the cursor moves offscreen, scroll the minimum distance needed to reveal it.

### Sticky Scroll

- Sticky Scroll defaults to enabled and displays up to five rows. Change the settings with `sticky-scroll` and `sticky-scroll-lines` or the commands `sticky-scroll [true / false / toggle]` and `sticky-scroll-lines <1..20>`.
- Show each Sticky Scroll line on a single display row. Keep the document's `wrap` behavior and reduce its viewport height by the number of sticky rows. Sticky line numbers follow the document's line-number setting.
- Use the UI theme's `[common].background` by default, with an override in `[sticky-scroll].background`. The built-in nana-dark and nana-light themes explicitly give Sticky Scroll the same background color as the info bar. Sticky Scroll resolves its background independently of `[info-bar]`.

#### Context

- Outside Markdown, show context lines inferred from indentation at the top of the document area, except when TOML semantic context applies. When the row limit is reached, keep outer context and omit inner rows. The indentation scan extends at most 128 KiB back from the top of the viewport.
- Keep Sticky Scroll visible when the first viewport line is empty or contains only whitespace. Infer indentation from the next nonblank line, or use the preceding nonblank line if there is no subsequent one.
- In Markdown, use Syntect heading scopes and heading syntax to determine the hierarchy. An ATX heading stays sticky until the next heading at the same or a shallower level. For Setext headings, start the sticky context at the heading text line and keep it until the next heading at the same or a shallower level. Exclude heading-like text inside fenced code blocks. Heading analysis shares the per-frame syntax parsing budget.
- In TOML, use table and array-of-tables declaration lines with the matching standard Syntect start and end scopes. Stack explicit declarations with parent and child paths. A declaration with the same path or a sibling path replaces the inner context. Redeclaring the same array-of-tables path starts a new element and discards the previous child table context. Table context extends to the next declaration. Inline tables and array values are excluded, and only explicit declaration lines are displayed.
- Indentation only approximates syntactic nesting. The fallback can only find context lines within 128 KiB before the top of the first viewport.

### Line numbers

Nana shows line numbers at startup by default. Set them in the common or language-specific settings in `config.toml`. During a session, `set number` shows them and `set nonumber` hides them.

From `Ctrl+R`, `line-number true` and `line-number false` set visibility explicitly. `line-number toggle` or omitting the argument reverses the current state. A value of the wrong type, such as `line-number yes`, produces an info-bar error for 3 seconds.

### Info bar

The bottom row shows the filename, language mode, encoding, line-ending format, indent character and width, cursor line and column, Unicode code point at the cursor, and whether the document has unsaved changes. The code point appears next to the line and column as `U+XXXX`, and the end of a line is shown as `EOL`. `[+]` appears to the left of the filename when edits are unsaved.

`last-key` toggles the key indicator, which starts hidden by default. It shows only the key name, such as `ctrl+s`, in `config.toml` notation. Shifted letters are normalized for settings and display. An event received as `Shift+A` appears as `shift+a`.

### Line and column counts in the info bar

- Show the position as `current line/total lines:current column/columns on the current line`. Current line and column numbers start at 1. Count tabs, wide characters, and combining sequences by grapheme, excluding line breaks. Show `1/1:1/0` for an empty document. At the end of a line, the current column equals the column count plus 1.
- Count logical document lines. Exclude wrapped screen rows and the empty line after a final newline, as in ordinary document navigation. Refresh the counts after edits, undo, and redo. Count large documents and long lines in smaller batches to keep editing responsive. Show `…` for pending values and update them automatically.
- Place completion candidate information before the Wrap and macro indicators.

## Language modes and highlighting

### Language modes and syntax highlighting

Nana highlights Rust, Python, Go, TypeScript, Swift, Zig, Java, Ruby, Makefile, SSH config, HTML, CSS, SCSS, XML, TOML, HCL, Dockerfile, PowerShell, CMake, Markdown, Batch File, C#, C++, C, JavaScript, Lisp, Lua, Objective-C++, Objective-C, PHP, SQL, JSON, YAML, Diff, Shell, WebAssembly Text, and Gitignore.

#### Detection and mode selection

Nana detects the language mode from known file extensions and names. Some examples are listed below.

| Language mode | Extensions or names |
|---|---|
| Dockerfile | `Dockerfile`, `Containerfile` |
| CMake | `CMakeLists.txt`, `.cmake` |
| Gitignore | `.gitignore` |
| Java | `.java` |
| Ruby | `.rb`, `.rake`, `.gemspec`, `Gemfile`, `Rakefile` |
| Lua | `.lua` |
| JSON | `.json`, `.jsonc` |
| Swift | `.swift` |
| WebAssembly Text | `.wat`, `.wast` |
| SCSS | `.scss` |
| Shell | `.sh` uses the Bash grammar |

For `.h` files, Nana examines the first 16 KiB for unambiguous C++ or Objective-C identifiers and falls back to C if it finds none.

`nana --language-mode <mode> [FILE]` overrides detection at startup and applies the specified mode's configuration, indentation, and highlighting. The option is accepted before or after the file argument and uses the same mode names as the `language-mode` command. A missing value, unknown mode, or repeated option produces an error and exit status 2 before the terminal UI starts.

During a session, run `language-mode <mode>` to switch modes. The command without an argument opens a searchable list. Type to filter, use the up and down arrows or `Ctrl+P` and `Ctrl+N` to navigate, and press `Enter` to select. `Esc` and `Ctrl+[` cancel.

#### Comment toggling

In a supported language mode, `Ctrl+L` toggles commenting for the current line or selection.

| Line comment marker | Language modes |
|---|---|
| `//` | Rust, Zig, Go, C, C++, C#, Java, JavaScript, TypeScript (including TSX), Swift, Objective-C, Objective-C++, PHP, SCSS |
| `#` | Python, Makefile, SSH config, TOML, HCL, Dockerfile, PowerShell, Gitignore, CMake, Ruby, YAML, Shell |
| `--` | Lua, SQL |
| `;` | Lisp |
| `;;` | WebAssembly Text (WAT) |
| `REM ` | Batch File |

When all targeted lines are already commented, remove the comment markers. For a mix of commented and uncommented lines, comment only the uncommented lines. For Batch files, uncomment `REM` case-insensitively only when it is followed by whitespace or the end of the line.

CSS uses `/* … */` block comments. HTML, XML, and Markdown use `<!-- … -->`. Nana encloses the entire selection in one pair of delimiters. Without a selection, it encloses the current line's content, excluding indentation and trailing whitespace. Adding a comment inserts one space just inside each delimiter. Removing it deletes the delimiters and at most one adjacent space on each side. The selection includes the delimiters while the block comment is present.

With multiple cursors, Nana handles each block comment range independently. It removes all delimiters if every range is already enclosed. In a mix, it encloses only ranges without delimiters. If a target range contains an opening or closing delimiter, or contains `--` in HTML, XML, or Markdown, Nana reports an error and preserves the entire document. Overlapping multicursor ranges also produce an error and preserve the document, cursors, selections, and undo and redo history. Adjacent half-open intervals are valid. For block comments, overlap checks include the current line of each cursor without a selection.

Comment syntax follows the language mode for the whole document. The toggle operates without parsing embedded JSX in TSX, HTML within PHP, strings, context outside existing comments, SQL dialects, Makefile recipes, shell here-documents, or Batch control syntax. Comment toggling is unavailable in Text, JSON, and Diff.

### Zig syntax highlighting

- Open files with the case-insensitive `.zig` extension in Zig mode. Offer that mode through `language-mode zig` and the language-mode picker. Apply `[settings.zig]`.
- Highlight reserved words, primitive types, built-in functions such as `@import`, function declaration names, numbers, character and string literals, and `//`, `///`, and `//!` comments. Distinguish multiline string lines introduced by `\\` from quoted identifiers such as `@"name"`. String and line-comment colors end at the line boundary.
- Follow the lexical rules in the [Zig Language Reference](https://ziglang.org/documentation/master/). The scope is lexical highlighting, excluding semantic analysis and type checking.

### HCL syntax highlighting

- Support native HCL2 syntax. Open `.hcl`, `.tf`, and `.tfvars` in HCL mode, regardless of extension case, including paths that do not yet exist. Open `.tf.json` and `.tfvars.json` in JSON mode.
- Support `language-mode hcl`, `--language-mode hcl`, the language-mode picker, and `[settings.hcl]`. Show `HCL` in the info bar. Apply the existing content-based indentation detection and setting precedence.
- Highlight block and attribute names, function calls, numbers, `true`, `false`, `null`, operators, strings, and `#`, `//`, and `/* … */` comments. Line-comment toggling in HCL mode always uses `#`.
- Handle nested `${…}` interpolation, `%{…}` directives, and `$${` and `%%{` escapes. Close `<<MARKER` and `<<-MARKER` heredocs only on a complete matching terminator line. Only `<<-MARKER` allows indentation on the terminator. Support LF and CRLF. A line that starts with the marker and contains other text leaves the heredoc open.
- Recover highlighting at the end of a line for an unterminated quoted string. Carry the syntax state of an unterminated heredoc or block comment into later lines and reparse after edits, undo, and redo. Keep the existing per-render parsing, parser state, and cache bounds.
- Follow the [HCL native syntax specification](https://github.com/hashicorp/hcl/blob/main/hclsyntax/spec.md). The scope is syntax highlighting, excluding HCL1 compatibility, semantic analysis, completion, diagnostics, formatting, and Terraform-specific schema recognition.

### Syntax information at the cursor

- `syntax-info` toggles the indicator in the info bar. `syntax-info true` and `syntax-info false` set it explicitly. The indicator is hidden at startup.
- Show the innermost Syntect scope and the syntax theme's foreground color for the character under the primary cursor as `<name> #RRGGBB`, immediately after the file name. Prioritize it on narrow terminals. Display `EOL (no character)` at the end of a line. Omit the scope when it is unavailable, including for plain text.
- Use valid syntax checkpoints for the current language mode. Exclude provisional colors and invalidated parser states. Omit the value if the nearest valid state is more than 64 lines away.

### Matching bracket highlighting

- When the document's single cursor is on one of `()`, `[]`, `{}`, `（）`, `「」`, `『』`, `【】`, `〈〉`, or `《》`, highlight only the matching bracket. Account for nesting and match from either delimiter. Matching requires the cursor to be on the bracket itself. Use a faint background and retain the syntax foreground color. Fall back to an underline when a background color is unavailable.
- The Boolean `highlight-matching-brackets` setting is enabled by default and can be set in `[settings.common]` or per language. Omit the highlight when disabled, when a selection is active, during incremental search, or when multiple cursors are present. Resume on the next render once a single eligible cursor remains.
- In wrapped and unwrapped views, use only contiguous document text already rendered, with no additional document reads or syntax parsing. Omit the highlight if the match is offscreen, text is missing because of horizontal scrolling or other clipping, nesting is invalid, or the search limit is exceeded. When syntax parsing is enabled, exclude brackets in Syntect string and comment scopes and omit the highlight if the required syntax information is unavailable.

### Highlighting matches for selected text

- Highlight visible occurrences of a single regular selection elsewhere in the same document with a faint background. Match within words and across lines. Match case, Unicode representation, and line endings exactly, distinguishing LF from CRLF. Both endpoints must be grapheme boundaries. Exclude matches that overlap the source selection.
- Reflect a changed or cleared selection on the next render. Show the visible portion of a match that crosses a viewport edge during wrapping or scrolling. Keep showing matches when the source selection is offscreen.
- Omit highlighting for whitespace-only selections, selections over 4 KiB, rectangular selections, multiple cursors, and incremental search. Preserve syntax foreground colors and selection, search-result, and cursor styling. Use an underline wherever the theme supplies no background color.
- Restrict matching during rendering to the visible text and nearby viewport edges. Skip candidates whose grapheme boundaries cannot be determined within the read window. If many oversized graphemes rendered as placeholders exhaust the matching read budget, skip subsequent highlights.

## Themes and selection colors

### UI and syntax themes

#### Theme selection and rendering

- `[theme].ui` and `[theme].syntax` both default to `nana-dark`. Both offer bundled `nana-dark` and `nana-light` themes. A matching file in the configuration directory takes precedence, using `themes/ui/<name>.toml` for UI themes and `themes/syntax/<name>.tmTheme` for syntax themes.
- Apply the UI theme to the info bar's common colors, separators, individual items, notice and error messages and their keywords, input prompts, selections and cursor cells, confirmation choices, and the body, selection, border, and title of the language-mode popup.
- When a color is unspecified, use the common color or parent role specified by the theme format. Popup borders and titles fall back to the common foreground color.
- `--check-config` loads the selected UI and syntax themes and validates language modes, color values, and item names. Diagnose invalid themes before opening the terminal UI.

#### Session switching

- `ui-theme` and `syntax-theme` report the current theme and list bundled and valid custom theme names in the corresponding `themes/ui` or `themes/syntax` directory next to the configuration file.
- `ui-theme <name>` applies the loaded theme on the next render. `syntax-theme <name>` applies it immediately to syntax highlighting. Both switches apply only to the current session and leave the configuration file intact.
- An unknown or invalid name reports an error and preserves the active theme.

### Syntect colors in the document area

- Apply the Syntect theme's base foreground and background, selection foreground and background, cursor line, line-number gutter, and search match colors in the document area alongside syntax colors. Unspecified colors fall back to Nana colors or the terminal defaults.
- Render the primary cursor cell with the theme's `caret` color, including at the end of a line. Additional cursors retain the `REVERSED` attribute without a separate cursor color setting.
- Use one cell of right padding in the line-number gutter and one blank cell at the left edge of the document area. Both widths and the starting column of the text are consistent with wrapping on and off.
- Use the same theme settings with wrapping on and off. The info bar, input fields, language mode selector, and other UI outside the document use their own styling.
- The rendered cell indicates the caret. The terminal controls the shape, blink, and configured color of its own cursor.

### Selection display style

- `[settings.common].selection-style` accepts `reverse` (the default) or `theme`. This setting is valid only in the common settings table. Apply it to normal selections, multiple selections, rectangular selections, and the command, search, and save-name prompts.
- `reverse` preserves the syntax colors and reverses foreground and background. `theme` uses the theme's selection colors. Preserve search-result and candidate-list highlighting. Cursor styling takes priority on the cursor cell in input fields.
- `selection-style reverse` and `selection-style theme` change the style for the current session and leave the configuration file intact. Reject missing, unknown, or extra arguments while preserving the document and selection.

### AI-assisted theme inspection and editing

- Make the format specifications, selected themes, sources, and same-name overrides discoverable from the configuration directory. Theme reference, listing, export, and standalone validation commands leave files intact.
- For both formats, dark and light exports match the bundled originals. Export and standalone validation work even when the configuration is invalid.
- A custom theme can be copied under a new name and checked independently before selection. A UI theme name mismatch, unknown key, invalid color, or syntax theme load failure returns exit status 2. Warn about invalid core color values and skipped rules that Syntect ignores.
- The generated `AGENTS.md` includes inspection and editing instructions. Reinitializing preserves existing files.
- `--inspect-syntax LANGUAGE CODE [--config PATH]` returns JSON Lines without opening the terminal UI. Include the configured theme name, language, line, byte offset within the line, span text, scope stack, foreground color, and background color. Preserve multiline parser state and grapheme boundaries, and escape control characters.
- A Rust-only number color override leaves Python numbers unchanged. Return exit status 2 for an unknown language, `text` mode without syntax support, or missing arguments.

## Rendering and platform limits

### Rendering responsiveness for large files

- Moving the cursor or editing a large file renders the viewport without converting offscreen lines into display data on each redraw.
- For Rust documents, cache syntax colors for the lines needed for display and reuse valid parser state from before the edited line. Keep the previous colors of invalidated lines visible until the parser reaches those lines and produces updated colors. Store provisional colors separately from parser state and resume parsing from valid checkpoints only.
- When navigating to a distant unparsed line, parse at most 64 lines per frame to catch up. Keep handling input and rendering while parsing proceeds, then show the correct syntax colors. Indent and unindent invalidate only the first changed line and the lines after it.
- The first visit to a distant unparsed region still requires time for parsing to reach it. Provisional colors may be temporarily out of date when an edit changes syntax context.
- Cached results retain the correct syntax state and display colors while limiting highlighting work to the lines rendering needs.

See [rendering responsiveness tests](testing.md#rendering-responsiveness-for-large-files).

#### Continuous scrolling with Rust syntax highlighting

- With wrapping on or off, evicting syntax colors from the cache must allow downward cursor movement to continue without reparsing from the start of the document on every move.
- The amount of parsing for page movements scales with the distance moved and the screen's row count.
- Avoid repeated parsing from the beginning of the visible range even when the screen exceeds 128 rows or the colors exceed the 1 MiB cache budget. Keep the accounted size of parser state within 1 MiB and the color cache within 128 lines and 1 MiB.

#### Upward movement with Rust syntax highlighting

- When the viewport moves up, reuse cached colors without reparsing those lines from the start of the document. Keep sparse parser checkpoints within the same 1 MiB accounted budget and prefetch colors for up to 64 document lines immediately above the reparsed viewport. The color cache remains limited to 128 lines and 1 MiB.
- Regions farther back than the most recent 8,192 document lines may require reparsing. Deep syntax nesting can also require reparsing when there is insufficient room to retain parser state.

### Terminal libraries

Nana uses `ratatui` for rendering and `crossterm` for terminal input and control.

### Scope exclusions

- Reading the operating system clipboard over SSH
- Running arbitrary shell commands
- External formatter and linter integration
- Displaying active IME composition
- Syntax highlighting and comment toggling for unsupported language modes

## Shell installer

- Select the matching Apple Silicon macOS or Linux x86-64/ARM64 glibc/musl archive from the latest or explicitly requested release. Reject unknown platforms and missing or ambiguous checksums.
- Verify SHA-256 before extracting the executable. Check its version before replacing the destination in the same filesystem. A failed download, checksum, extraction or version check preserves the installed binary.
- Respect an absolute prefix, default to `~/.local/bin/nana`, refuse symlink destinations and leave user configuration and shell profiles untouched.

## Windows installation

- The Scoop bucket references a published x64 MSVC archive, its SHA-256 and the directory containing `nana.exe`.
- The standalone PowerShell installer accepts Windows x64 and an absolute local installation directory. Default to `%LOCALAPPDATA%\Programs\Nana\bin`.
- Resolve the latest or requested version from one Windows x64 checksum entry. Verify the ZIP before extracting only the expected executable. Reject a mismatched executable version before replacement.
- Preserve existing installations on download or validation failure, refuse directory and reparse-point destinations, remove staging files and leave PATH, profiles and Nana settings unchanged.

## Standalone uninstall

- Both standalone installers record the executable SHA-256 in an adjacent `.nana-install.sha256` on install and update.
- Honor the original prefix or installation directory. Reject version selection during uninstall. Do not download assets, execute the target, create directories or modify PATH.
- Reject links and reparse points along the path, non-regular targets and missing, invalid or mismatched records. A missing executable succeeds without changing anything.
- Delete only the matching executable and its record. Preserve adjacent files, settings, themes, recovery files and package-manager installations.
