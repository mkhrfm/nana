# Testing

Check observable behavior through terminal input and output or saved file contents. Use the specified tests for internal state, resource limits, and platform behavior. Consult the [acceptance criteria](acceptance.md) when comparing results with expected behavior.

## Running tests locally

From the repository root, run `make test` for the Rust tests or `make verify` for the full local checks. Use the Python runner to select a single acceptance test file.

```sh
python3 scripts/run_acceptance.py --files tests/acceptance/test_cli.py
```

Use temporary directories and mock servers to keep tests independent of personal settings and external models. Record local, CI, pseudoterminal (PTY), and physical terminal results separately. See [Contributing](../CONTRIBUTING.md), [CI](ci.md), and [Windows testing](windows-testing.md).

- [Files and recovery](#files-and-recovery)
- [Commands and keybindings](#commands-and-keybindings)
- [Editing and search](#editing-and-search)
- [Selections and clipboard](#selections-and-clipboard)
- [Navigation and layout](#navigation-and-layout)
- [Language modes and highlighting](#language-modes-and-highlighting)
- [Themes and selection colors](#themes-and-selection-colors)
- [Performance verification](#performance-verification)

## Files and recovery

### Diagnostics, help, and version

[CLI acceptance tests](../tests/acceptance/test_cli.py) check non-regular files, and a Rust unit test checks the text of the permission error.

The CLI acceptance tests check the FIFO specified directly and through a symlink with a 5-second timeout.

For control character escaping, the CLI acceptance tests check both standard error and standard output.

The CLI acceptance tests check the exit status and both output streams for help and version, and exercise unsupported options before and after the file argument.

### Opening a document and reading standard input

The [edit and save acceptance tests](../tests/acceptance/test_edit_save.py) cover saving an untitled document and creating a named file.

Rust tests cover redirected input at the size boundary and on read errors. The CLI acceptance tests check the overflow diagnostic, the amount of data read, and protection of the save destination.

### Read-only sessions

The CLI and edit and save acceptance tests cover the read-only option and terminal operations.

### Save and quit prompts

The edit and save acceptance tests cover saving, discarding, canceling, and invoking these actions from the command prompt.

### External changes and file permissions

The edit and save acceptance tests verify the choices and resulting contents after external changes.

The edit and save acceptance tests verify that an unwritable file produces an error and stays intact. They skip that case if the user running the tests can open the file for writing.

On local NTFS, verify that `Esc` returns to editing, saving to a new name succeeds, and existing names are protected. See [Windows testing](windows-testing.md#ntfs).

### Recovery on termination

The edit and save acceptance tests cover `SIGTERM` and `SIGHUP`, untitled documents, name collisions, unchanged documents, read-only sessions, and contents with a BOM.

The ConPTY tests cover `CTRL_BREAK_EVENT` recovery.

### Editing and document encoding

Open a text file, move with the arrow keys or `Home` and `End`, insert and delete text, and save with `Ctrl+S`. Quit with `Ctrl+Q`, reopen the file, and verify the saved contents. Verify Japanese text and emoji by entering them through the terminal, selecting and editing them, then saving and reopening the file and comparing the UTF-8 contents.

The [document unit tests](../src/document.rs) cover loading files and streams. The edit and save acceptance tests verify editing and saving after moving to the document end.

## Commands and keybindings

### Shortcut hints in the command list

The PTY tests in [`test_keybinding_commands.py`](../tests/acceptance/test_keybinding_commands.py) check shortcut hints, filtering, and command entry and execution after selection. Rust tests cover different default clipboard bindings, narrow terminals, colors in the bundled light and dark themes, and fallback colors when a theme omits the key color.

### Command-based key handling

Run `cargo test --locked` to verify editor-mode and command-prompt mappings in `keybindings_resolve_to_editor_commands` and `command_line_keys_resolve_to_editor_commands`. The terminal acceptance tests exercise the arrow keys, End, typing, saving, and quitting, then compare the saved file contents. The line-number acceptance tests also exercise command entry and execution. The resolved commands must match the expected mappings, and the saved contents must reflect the terminal operations.

### Emacs-style key aliases

Run `cargo test --locked` to verify that every alias resolves to the expected command. [`test_keybinding_commands.py`](../tests/acceptance/test_keybinding_commands.py) exercises ordinary Page Up and Page Down and checks page movement distances and saved contents after command execution. [`test_inline_completion.py`](../tests/acceptance/test_inline_completion.py) verifies Ctrl+W completion. Each alias must produce the same editing result as the corresponding default key.

### Configurable keybindings

Check per-mode assignments, replacement of default keys, empty-array unbinding, collisions with defaults, use of the same key in separate modes, collisions between user assignments, printable key input, TOML errors, invalid keys and operation names, missing explicit paths, and missing automatically discovered files. Valid configuration must apply the specified operations as assigned. Invalid configuration must be diagnosable before the editor screen opens.

### Keybindings list

The PTY tests in [`test_keybinding_commands.py`](../tests/acceptance/test_keybinding_commands.py) check remapped defaults, unbinding and collisions, aliases, mode switching, and filters for key names, operations, and descriptions. Searching for `Save file` must find the `save` row and demonstrate that descriptions can match independently of operation names. With unsaved edits and the save row visible, Enter and Ctrl+S must leave the file on disk as it was. After closing the list, the tests check selection replacement, undo and redo, and the saved contents.

### Selection in command and search prompts

Rust tests check the shared input state, Shift selection, and full-width coordinate mapping. [`test_mouse_selection.py`](../tests/acceptance/test_mouse_selection.py) checks command execution after terminal input, then editing and saved contents after accepting a search result. Both prompts must support selecting, replacing, and deleting text while preserving their existing prompt-specific behavior.

## Editing and search

### Indentation

Press `Tab` at the start, middle, and end of a line, then verify that each indent was inserted at the start by inspecting the saved file. Verify removal of one level of space and tab indentation with `Shift+Tab`. Cover multiline selections, language defaults, inference of indent character and width, fallback when inference fails, validation of the command's argument type and width range, info-bar updates, undo and redo, and automatic indentation.

### Undo and redo

Rust tests check shared document snapshots, saved states, and repeated saves. [`test_undo_redo_macro.py`](../tests/acceptance/test_undo_redo_macro.py) drives the key bindings and compares the saved file with the expected bytes. Undo and redo must meet the requirements for large files, Unicode, and line endings.

### Macro recording and playback

[`test_undo_redo_macro.py`](../tests/acceptance/test_undo_redo_macro.py) records typing and movement, plays the macro at another position, exercises undo and redo of repeated playback, and checks the saved bytes after Ctrl+G interrupts repeated playback. Rust tests check undo and redo across saves.

### Incremental search

Rust tests check Unicode matches, case modes, regular expressions, invalid patterns, next and previous match navigation, wraparound, restoration for each cancellation key, command and key mappings, and selection replacement, limits, and edit-history preservation during terminal paste. [`test_incremental_search.py`](../tests/acceptance/test_incremental_search.py) uses terminal input to check Ctrl+G, the mode display, navigation with the arrow keys and Ctrl+N or Ctrl+P, match positions after paste, and editing and saved contents after accepting a match. Rust boundary tests and PTY tests also check the regex window notice. Each query change must find the expected position, editing after Enter must start at the accepted match, and Esc must restore the pre-search state.

### Document word completion

Seed a file with candidate words, enter a candidate prefix, invoke completion, and verify the preview and saved contents.

## Selections and clipboard

### Selection and internal clipboard

Verify character selection with `Shift` plus cursor movement and with a mouse drag. Copy with `Ctrl+C` and paste elsewhere with `Ctrl+V` when using the internal clipboard bindings. Repeat with click and drag selections in the line-number gutter and paste on another line. Use `Ctrl+X` and verify that only the selected lines are cut by saving and comparing files that include blank lines, a final line, and wrapped continuation rows. Also check wrapping and line numbers in combination.

### Shift+click selection

Verify forward and backward selection and the fixed anchor of an existing selection by comparing the cut text in [test_mouse_selection.py](../tests/acceptance/test_mouse_selection.py).

### Selecting a range by position

Verify Unicode, empty lines, state preservation on errors, and viewport position in Rust tests. In PTY tests, verify selection replacement through the CLI and command prompt and check saved contents, including CRLF and final newlines.

### Surrounding a selection

- Verify configuration types and precedence, both delimiter triggers, multi-character pairs, escaping, rectangular rows, duplicate or overlapping ranges, and undo and redo in [config/tests.rs](../src/config/tests.rs) and [surround.rs](../src/editor/acceptance_tests/surround.rs). Check the saved contents after terminal input in PTY acceptance tests.

### Multiple cursors

- Verify multiple-cursor operations with Rust unit tests and PTY acceptance tests. Record physical terminal delivery of Alt+click and Alt+drag separately from PTY coverage.

### Clipboard on macOS, Linux, and Windows

- In PTY tests, explicitly configure the internal clipboard and verify the saved file contents. Check a round trip through the macOS pasteboard on macOS. A skipped macOS integration test in Linux CI provides no macOS runtime verification.
- Rust tests cover transfer failures and size limits. Verify that input is discarded through the closing marker after an oversized terminal paste and that the next key works.
- In [`test_edit_save.py`](../tests/acceptance/test_edit_save.py), combine ordinary input with terminal paste in the save name field, then verify the resulting filename and saved contents.

## Navigation and layout

### Display columns during vertical movement

- Verify movement between Japanese and ASCII text, short lines, target cells inside tabs, combining characters and ZWJ emoji, CRLF, direction reversals, target-column updates after horizontal movement, and Shift-selection with multiple cursors in Rust acceptance tests.

### Horizontal scrolling

- Rust tests cover Unicode rendering, mouse coordinates, selection preservation, both scroll limits, Shift input, input fields, and wrapping. PTY tests check the display after SGR horizontal wheel and Shift+wheel events and compare the file contents after editing and saving.
- `mouse_row_admission_matches_render_budget_and_gutter` checks that the screen budget determines where rendering stops and that the line-number digit count, mouse row coordinates, and rendering agree.
- Physical mouse and trackpad gestures depend on the terminal delivering the corresponding events. PTY verification covers the delivered events.

### Vertical mouse wheel scrolling

- Rust tests check the three-display-row movement in both directions and confirm that the cursor stays in place. Terminal acceptance tests check that editing after scrolling occurs at the cursor and verify the ensuing cursor movement.
- Wheel events delivered by a supported terminal scroll the document in both directions and leave input fields unaffected.

### Line wrapping

- Rust wrapping tests cover wrap boundaries, display cells, cursor positions, and read volume. [`test_wrap.py`](../tests/acceptance/test_wrap.py) verifies PTY input and saved contents. [`test_large_files.py`](../tests/acceptance/test_large_files.py) checks huge files with wrapping on and off.
- Check the cursor position and wrapping on lines containing tabs, at very narrow widths, and at the end of a line that exactly fills the display width.
- Use the Rust test `wrap_edits_keep_the_viewport_until_the_cursor_leaves_it` and the PTY test `test_typing_preserves_the_visible_top_and_cursor_row` to verify the viewport top, cursor row, and saved contents.

### Sticky Scroll

- Check setting and command defaults and ranges, outer context priority at the row limit, line numbers, single-row rendering, wrapping on and off, context updates after scrolling and editing, blank lines at the top, and both fallback and overridden UI theme backgrounds.

### Line numbers

Open a multiline file under the default settings and verify that the numbers appear immediately. Verify that configuration can hide the numbers and that `set nonumber` and `set number` toggle visibility during a session.

### Info bar

Open Rust and plain-text files with UTF-8/LF and UTF-8/CRLF. Verify each field while moving and editing, including the code points for an ASCII character and whitespace, the end-of-line indicator, and changes to indent settings.

### Line and column counts in the info bar

Verify terminal output and updates after editing in [test_status_bar.py](../tests/acceptance/test_status_bar.py). Verify counts for empty documents, LF and CRLF, Unicode, edits, snapshots, and full replacements in the Document tests.

## Language modes and highlighting

### Detection and mode selection

The CLI and [keybinding command acceptance tests](../tests/acceptance/test_keybinding_commands.py) cover startup mode selection.

Unit tests verify automatic detection using known extensions and names for each mode, along with Syntect grammar resolution for all registered modes. PTY acceptance tests verify the picker, filtering, the mode indicator and highlighting after selection, and both cancellation keys.

### Comment toggling

In [the comment toggling acceptance tests](../tests/acceptance/test_comment_toggle.py), use `Ctrl+L` to verify adding and removing the language's comment markers.

### HCL syntax highlighting

- Verify detection and syntax scopes in `language_mode::tests`, and reparsing and resource budgets in the HCL editing regression tests. Verify terminal colors with dark and light themes, mode selection, CLI overrides, new paths, and configuration application in [test_syntax_highlight.py](../tests/acceptance/test_syntax_highlight.py).

### Syntax information at the cursor

- Verify the startup default, toggling, scope name, and theme color with the Rust test `cursor_syntax_info_reports_scope_and_theme_color` and the PTY test `test_syntax_info_command_shows_and_hides_cursor_scope_and_color` in [test_status_bar.py](../tests/acceptance/test_status_bar.py).

### Highlighting matches for selected text

Verify matching rules, cell attributes, viewport boundaries, and cleared selections in Rust tests.

## Themes and selection colors

### Theme selection and rendering

- Verify the default dark background and explicitly selected light background by comparing ANSI color codes in PTY acceptance tests. Verify fallbacks, custom themes, invalid types, colors and names in Rust and `--check-config` acceptance tests.

### Session switching

Verify listing, switching from dark to light, and preserving the current theme on an unknown name in command parser unit tests and PTY acceptance tests.

### Syntect colors in the document area

- `syntect_editor_colors_reach_body_selection_gutter_and_cursor_line` checks TestBackend cell attributes for the document background, selection, cursor line, line numbers, and caret. Keep the tests for wrapped syntax coloring and selection and the PTY syntax color test passing.

### Selection display style

- Verify the default, both styles in wrapped and unwrapped text and input fields, and rejection of invalid values, types, and language-specific settings in Rust tests.

## Performance verification

### Bounded reads for large files

- [`test_large_files.py`](../tests/acceptance/test_large_files.py) opens 8 MiB, 512 MiB, and 8 GiB sparse files in plain text and Rust modes in a terminal and checks that the first frame and first edit complete. Each process must stay below 192 MiB RSS, and the RSS difference across file sizes must stay below 32 MiB. The first frame for every size must appear in less than `max(2 seconds, the 8 MiB time + 1 second)`. The sparse files contain extremely long single lines to catch increases caused by reading entire lines.
- `first_frame_and_edit_read_a_fixed_budget_even_for_eight_gibibytes` checks that the first frame and first edit for an 8 GiB file each read at most 512 KiB of document data.
- From the terminal, edit, save, and reopen a file with offscreen content. Compare the SHA-256 of the entire file and verify the end of the file. Rust tests check editing, cutting, and pasting outside the initial read range, Unicode page boundaries, repeated saves, compaction of edited regions, and 300 completion candidates.

### Horizontal scrolling on long lines

- `horizontal_wheel_and_mouse_rows_keep_long_line_reads_bounded` sends horizontal and Shift+vertical wheel events near the start of 8 MiB and 8 GiB single-line documents. Check that each input and redraw read at most 512 KiB of document data and preserve the cursor.

### Wrapped cursor responsiveness

- `wrap_cursor_motion_reuses_layout_instead_of_rereading_unicode` checks that 100 left and right movements within the viewport and their redraws read at most 128 KiB of document data in total.
- In [`test_wrap.py`](../tests/acceptance/test_wrap.py), send 200 Right movements for ASCII and Japanese text, and 400 directional movements in Japanese Markdown at 80×60. Each run must process the input, subsequent edit, save, and exit within two seconds. Compare saved contents to verify the position at which the edit landed.

### Matching bracket highlighting

- Verify position, colors, mode changes, bytes read, and parse counts in rendering tests. Compare performance with `cargo test --release --locked bracket_matches_benchmark -- --ignored --nocapture`.

### Rendering responsiveness for large files

- `syntax_highlighting_cache_is_visible_range_scoped_and_invalidated_by_edits` uses a 200-line Rust fixture to check that the syntax cache stays within the requested visible range and that line edits preserve earlier cache entries while recomputing subsequent ones.
- `stale_visible_syntax_colors_remain_until_multicursor_replay_catches_up` edits with multiple cursors at the viewport top and within the visible range. Check that unreparsed visible lines retain their earlier colors and receive new colors as parsing reaches them.
- `file_end_syntax_replay_is_bounded_per_frame_and_completes` uses a 2,000-line Rust fixture to check that `file-end` and indentation at the end of the file parse at most 64 lines per frame, subsequent redraws finish parsing through the end, and reprocessing from a checkpoint stays within 64 lines plus the screen's row count.
- Run the [syntax highlighting acceptance tests](../tests/acceptance/test_syntax_highlight.py) to verify color attributes.

### Continuous scrolling with Rust syntax highlighting

- In a nested Rust document at 80×60, 600 downward movements and redraws parse at most 1,800 lines.
- Compare colors after reversing direction or editing with an independent Syntect parse, including multiline syntax context. In PTY tests, verify the movement and saved edit positions for Ctrl+N and Ctrl+J. Also check the reparse range and rendering when scrolling upward past the cached range.

### Upward movement with Rust syntax highlighting

- At 80×60 with wrapping on and off, move down 1,200 lines, then issue 600 Up movements with redraws. The upward pass must parse at most 856 lines. Reversing direction within the previously displayed range must parse zero lines.
- At 80×60 with wrapping on and off, move down 4,000 lines, then issue 68 PageUp movements with redraws. Reparse at most 512 document lines per page.
- Compare colors for multiline syntax and after edits with an independent Syntect parse. In PTY tests, check Ctrl+P and Ctrl+U movement and the saved edit positions. Keep the tests for downward movement and exceeded cache budgets passing.

## Shell installer and Linux archives

Run `python3 scripts/run_acceptance.py --files tests/acceptance/test_install.py`
to pipe the installer to sh with temporary homes, simulated OS commands
and an offline curl stub. Uninstall tests verify repeated removal, custom
prefixes, unchanged settings and refusal of links, unmanaged executables and
modified binaries. This suite runs under `make verify`.
The manual Release archives workflow runs locked Rust tests on both Linux
architectures with glibc and musl, checks musl binaries for ELF interpreter
and dynamic library dependencies, and runs their version command in Alpine.
These checks do not exercise interactive terminal behavior on Alpine.
