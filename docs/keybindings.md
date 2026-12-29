# Keybindings

Nana loads optional editor settings, keybindings, and aliases from `config.toml` before opening the editor.
By default it checks `$XDG_CONFIG_HOME/nana/config.toml`; when
`XDG_CONFIG_HOME` is unset or empty, it uses `$HOME/.config/nana/config.toml`.
On Windows, if both variables are unset or empty, it uses
`%APPDATA%\nana\config.toml`. A
missing automatically discovered file is ignored. Use `nana --config PATH` to
load a specific file; a missing or invalid explicitly selected file is an
error. `--help` and `--version` do not load the configuration.

Use `nana --init-config` to create a starter configuration and instructions
for AI-assisted edits. Run `nana --config-reference` to view the settings
supported by the installed version. [Configuration reference](config-reference.md)

Startup preferences use `[settings.common]` and optional language mode tables.
Language-mode-specific values override common values; omitted values retain Nana's
defaults, including indentation inferred from the file when no indentation
setting is supplied. The recognized language mode table names match `language-mode`
command names (`typescript` covers both TypeScript language modes).

```toml
[settings.common]
line-numbers = true
wrap = false
selection-style = "reverse" # "theme" uses theme selection colors
indent-style = "space" # or "tab"
indent-width = 4        # integer from 1 to 16
search-mode = "case-sensitive" # case-insensitive, regex, regex-case-insensitive
last-key = false
surround-selection = true

[settings.rust]
line-numbers = false
wrap = true
indent-style = "space"
indent-width = 4
```

`line-numbers`, `wrap`, `indent-style`, and `indent-width` can also be set in
language mode tables. `search-mode` and `last-key` are common settings. Search mode
sets the mode used when a search starts; `Ctrl+G` continues cycling modes.
Regex search modes show `(windowed: 16 KiB overlap)` after the search input.
Search scans in 16 KiB steps with another 16 KiB of look-ahead, adjusted to UTF-8
boundaries, instead of loading the entire document. This overlap is not a
16 KiB match-length limit: short matches can cross scan boundaries, and a match
longer than 16 KiB can fit in a window. A single regex match spanning well beyond
the available window can be incomplete or undetected. Use a narrower pattern
when a long span cannot be found. This note does not appear in literal modes.
`last-key = true` shows key names after key events from startup. The existing
`line-number`, `wrap`, and `last-key` commands remain available for session
changes. Invalid setting names, types, values, or language mode names fail before the
terminal UI starts and are reported by `--check-config` as well.

When a non-empty selection is active, typing a built-in quote or bracket trigger
surrounds it. Both sides of an asymmetric pair work as triggers. This is enabled
by default and can be disabled in `[settings.common]` or overridden in a language mode
table with `surround-selection`. The built-in pairs are `"`, `'`, backtick,
`()`, `[]`, `{}`, and `<>`. The built-in double and single quote pairs use `\\`
to escape existing quote and backslash characters in the selection; other
built-in pairs do not add escaping.

Defining `surround-pairs` replaces the built-in list at that scope. A language mode
table's list replaces the common list; if it has no list, the common list is
used, and if neither is configured, the built-ins are used. `triggers` accepts
one character or an array of characters. `start` and `end` may contain multiple
characters. If `escape` is set, occurrences of the escape string and either
delimiter in the selected text are prefixed with it. Escape handling is literal
and does not infer language syntax.

```toml
[[settings.common.surround-pairs]]
triggers = ["(", ")"]
start = "BEGIN"
end = "END"
escape = "\\"

[[settings.common.surround-pairs]]
triggers = "x"
start = "<<<"
end = ">>>"
```

For rectangular selections, each non-empty row fragment is surrounded
independently. Newlines are preserved, empty rows are skipped, and short rows
are surrounded only through their actual line end without padding. Multiple
selected ranges are edited as one undoable operation. Overlapping ranges show
an error and leave the document unchanged.

Code completion uses `[completion]`. The default mode is `file`, which keeps
the current buffer word completion. `openai-compatible` sends a non-streaming
FIM prompt to `<base-url>/completions`; `base-url` is the API root (for example,
`http://127.0.0.1:1234/v1`), and `model` must match an ID reported by that
server. `max-candidates` sets the requested count (default `3`, range `1`–`10`),
and `temperature` sets generation temperature (default `0.2`, range `0.0`–`2.0`).
This first implementation uses Qwen FIM marker tokens. It includes up
to 128 lines before and 32 lines after the cursor, capped at 32 KiB. The
unaccepted suggestion uses `[completion.pending]` in the selected UI theme.
The info bar shows the selected candidate index and count. While a suggestion is
visible, Tab and Shift+Tab cycle candidates with wraparound. Ctrl+W, Enter, Right,
or Ctrl+F accepts it and leaves the cursor after the inserted text; Left or Ctrl+B
accepts it and leaves the cursor before it. Other cursor movement accepts first,
then moves the cursor. Esc dismisses it. With no visible API suggestion, Tab and
Shift+Tab retain their usual indent/unindent behavior. API errors use the normal
error status message.

```toml
[completion]
mode = "openai-compatible"
base-url = "http://127.0.0.1:1234/v1"
model = "Qwen2.5-Coder-7B-Instruct"
```

Keybindings are grouped by input mode. Command entry, search, and save-as each
have independent modes. Save-as Tab completes a file name from the active save
directory; Enter attempts the save and retains the existing no-overwrite rule.

```toml
[aliases]
top = "file-start"
save-now = "save"

[keybindings.editor]
save = ["ctrl+s"]
start-search = ["ctrl+g"]
toggle-comment = []
top = ["ctrl+home"]

[keybindings.command]
execute = ["enter"]
cancel = ["esc", "ctrl+["]
complete = ["tab"]

[keybindings.search]
accept = ["enter"]
cancel = ["esc", "ctrl+["]
cycle-search-mode = ["ctrl+g"]

[keybindings.save-as]
execute = ["enter"]
cancel = ["esc", "ctrl+["]
complete = ["tab"]
```

By default, Ctrl+C/X/V use the system clipboard on local macOS when `pbcopy`
and `pbpaste` are present, in local interactive Windows sessions, and on local Linux desktops.
Linux prefers Wayland with a nonempty `WAYLAND_DISPLAY` and both
`/usr/bin/wl-copy` and `/usr/bin/wl-paste` (wl-clipboard). Otherwise it uses
X11 CLIPBOARD with a nonempty `DISPLAY` and `/usr/bin/xclip`.
Missing or non-executable tools leave the internal clipboard as the default.
Linux checks each copy by reading it back before deleting a cut selection.
Each command has a two-second timeout. A failed check leaves the selection
intact, although the desktop clipboard may have changed.
SSH uses Nana's internal clipboard by default. Windows exchanges
Unicode text up to 8 MiB in UTF-8 and rejects embedded NUL on copy.
Terminal shortcuts may intercept keys before they reach Nana.
This is an environment eligibility check; an actual system clipboard operation
can still fail and report an error. In editor mode, bind `copy`, `cut`, and
`paste` to force Nana's internal clipboard, or `clipboard-copy`,
`clipboard-cut`, and `clipboard-paste` to force the system clipboard. In
command, search, and save-as modes support `copy`, `cut`, and `paste` plus their
`clipboard-*` counterparts. Ctrl+V in those modes inserts only the first line
from the selected clipboard. For example, to use the internal clipboard on macOS, Linux or Windows:

```toml
[keybindings.editor]
copy = ["ctrl+c"]
cut = ["ctrl+x"]
paste = ["ctrl+v"]

[keybindings.command]
copy = ["ctrl+c"]

[keybindings.search]
copy = ["ctrl+c"]

[keybindings.save-as]
copy = ["ctrl+c"]
```

Ctrl+C copies the selected text in the command, search, or save-as input when
that field has a selection; otherwise it copies the current document selection.
Esc and Ctrl+[ cancel those modes. Ctrl+X copies and removes the selected input
text. Ctrl+V replaces the input selection with the first clipboard line.

An omitted operation keeps its built-in keys. Listing an operation replaces
all of its built-in keys; an empty array unbinds that operation. A configured
key takes precedence over a built-in key assigned to another operation.
Assigning one key to multiple configured operations in the same mode is an
error. The same key may have different actions in different modes.

`cut-to-line-end` uses the editor's selected cut backend: the startup-detected
system clipboard by default, or the internal clipboard when `cut` is explicitly
configured in `[keybindings.editor]` or `[keybindings.common]`. Explicitly
configuring `clipboard-cut` selects the system clipboard.

### SSH clipboard writes

Enable this only in a trusted configuration on the remote host.

```toml
[settings.common]
osc52 = true
```

When `SSH_CONNECTION`, `SSH_CLIENT`, or `SSH_TTY` is present, Ctrl+C and
Ctrl+X now send the selection to the terminal and keep an internal copy.
Ctrl+K follows the cut binding. Explicit `copy` and `cut` keep data internal.
Ctrl+V pastes the internal copy. Use your terminal's paste shortcut for text
from the client. Explicit `clipboard-paste` stays unavailable over SSH.

The limit is 64 KiB of UTF-8 before encoding. An oversized transfer or output
error prevents the cut. A successful write cannot confirm delivery. If the
terminal ignores it, recover the cut with Ctrl+V before the next copy or exit.
Terminal logs can contain the Base64-encoded text. In tmux, forwarding depends
on [set-clipboard and terminal support](https://github.com/tmux/tmux/wiki/Clipboard).
Nana does not change those settings.

Key strings may combine `ctrl`, `shift`, `alt`, `super`, `hyper`, and `meta` with a key name, in any
order. Examples: `ctrl+x`, `shift+left`, `alt+ctrl+f`. Shift-modified
letters are normalized to lowercase, so `shift+a` matches a terminal event
reported as `Shift+A`. Modifier and named-key
names are case-insensitive; printable character keys preserve case. Supported
named keys are `enter` (`return`), `esc`
(`escape`), `tab`, `backtab`, `left`, `right`, `up`, `down`, `pageup`
(`page-up`), `pagedown` (`page-down`), `home`, `end`, `backspace`, `delete`
(`del`), `insert` (`ins`), `null`, `f1` through `f24`, `space`, `plus`, and `minus`. A single Unicode character can also be
used directly, such as `あ` or `[`. Use `plus` for the plus key because `+`
separates modifiers.

When a key does not resolve to an action, ordinary characters are inserted in
the editor, command text, or search query. Modified named keys can fall back
to the corresponding unmodified built-in binding where the current input mode
already treated them as aliases. An exact configured binding takes precedence.

Built-in operations by mode:

Aliases are declared in `[aliases]` as command strings. Alias names may contain
ASCII letters, digits, and hyphens. They work as the first word in command
input and as operation names in any `[keybindings.<mode>]` table. Arguments
typed after an alias are appended to its command. Aliases may refer to other
aliases; expansion is limited to 32 levels.

| Mode | Operations |
|---|---|
| `editor` | `quit`, `save`, `undo`, `redo`, `open-command-line`, `start-search`, `move-left`, `move-right`, `move-up`, `move-down`, `page-up`, `page-down`, `line-home`, `line-end`, `file-start`, `file-end`, `indent`, `unindent`, `backspace`, `delete`, `newline`, `copy`, `cut`, `cut-to-line-end`, `paste`, `clipboard-copy`, `clipboard-cut`, `clipboard-paste`, `toggle-comment`, `next-completion`, `cancel` |
| `command` | `execute`, `cancel`, `copy`, `cut`, `paste`, `clipboard-copy`, `clipboard-cut`, `clipboard-paste`, `move-left`, `move-right`, `move-home`, `move-end`, `delete-backward`, `delete-forward`, `complete`, `history-previous`, `history-next` |
| `search` | `accept`, `cancel`, `copy`, `cut`, `paste`, `clipboard-copy`, `clipboard-cut`, `clipboard-paste`, `move-left`, `move-right`, `move-home`, `move-end`, `delete-backward`, `delete-forward`, `next-match`, `previous-match`, `history-previous`, `history-next`, `cycle-search-mode` |
| `save-as` | `execute`, `cancel`, `copy`, `cut`, `paste`, `clipboard-copy`, `clipboard-cut`, `clipboard-paste`, `move-left`, `move-right`, `move-home`, `move-end`, `delete-backward`, `delete-forward`, `complete` |

The command input accepts editor operations by their operation names: `quit`,
`save`, `undo`, `redo`, `start-search`, `move-left`, `move-right`, `move-up`,
`move-down`, `page-up`, `page-down`, `line-home`, `line-end`, `file-start`,
`file-end`, `indent`, `unindent`, `backspace`, `delete`, `newline`, `copy`,
`cut`, `cut-to-line-end`, `paste`, and `toggle-comment`. Existing command names
such as `line-start` and `comment` remain available. `open-command-line`,
`next-completion`, and `cancel` are input/key actions and are not command-line
commands.

Enter `last-key` in the command line to toggle the last-key indicator in the
information bar. It is hidden at startup. The indicator shows only the key
name, using the same notation as `config.toml`, such as `ctrl+s`, `shift+a`,
`shift+left`, and `enter`; the command itself is included in the recorded input.

Invalid TOML, unknown modes or operations, malformed key names, and duplicate
configured keys stop startup before the terminal UI opens. Nana prints the
configuration path and the problem to standard error and exits with status 2.

## Multiple cursors

In editor mode, Alt+left-click in the document adds an additional cursor.
Alt+clicking an existing additional cursor removes it; clicking the primary
cursor leaves the primary cursor in place. Press Esc to clear all additional
cursors. Ordinary click/drag returns to one cursor. Left/Right, Up/Down,
PageUp/PageDown, Home/End, Ctrl+Home/End, and their Shift-selection forms move
each cursor independently. Vertical movement preserves each cursor's display
column. Text input, Enter, Backspace/Delete, Cut/Paste, Tab/Shift+Tab, and
comment toggling apply at every cursor or distinct affected line. Copy joins
selected ranges in document order with LF; Paste inserts the same text at each
cursor. Completion, search/replace commands, rectangular selection, and macro
playback remain unavailable with additional cursors. The information bar
explains how to clear them. Saving, quitting, undo/redo, and display settings
remain available.

Ctrl+Tab has no built-in binding in editor or command mode. Ctrl+Escape has no
built-in cancellation binding in editor mode. These keys can still be assigned
explicitly in a configuration if the terminal delivers them.

`selection-style reverse` / `selection-style theme` changes text selection display for the current session without writing config.toml. The argument is required.

## Finding a command

Press Ctrl+R, then Enter on an empty prompt to open the command list.
Commands with editor-mode shortcuts show their assigned keys after the name,
using the same spelling as the `keybindings` list. The keys reflect the startup
configuration, including remapping, unbinding, and the choice of clipboard.
For example, `search` and `start-search` both show the keys that start an
incremental search. A shortcut assigned to an alias appears only on that alias's
row, regardless of what the alias runs. On narrow terminals, the command name
comes first and only whole key names that fit are shown. The displayed keys
are editor-mode assignments. Their behavior can depend on the current editor
state and which keys the terminal delivers.

Type part of a built-in command or configured alias name to filter the list.
Use `keybindings` to search by key.
Use Up / Down or Ctrl+P / Ctrl+N to move and Enter to fill the command prompt.
Add any arguments and press Enter again to run the command. Backspace removes
the last filter character, Ctrl+U clears the filter, and Esc or Ctrl+[ cancels.

## Reading a completion error

Press Ctrl+R, enter `last-error`, and press Enter to open the latest
OpenAI-compatible completion error. For an HTTP error, the view shows the
requested candidate count, HTTP status, and the response body. The text wraps
to fit the terminal. Scroll with Up / Down, Page Up / Page Down, or the mouse
wheel. Home / End jumps to the beginning or end. Esc or Ctrl+[ closes the view.
The error stays available for the current Nana session after the status message
expires and after a successful completion.

## Finding a keybinding

Press Ctrl+R, enter `keybindings`, and press Enter to open the read-only list.
It starts with editor bindings. Tab cycles through `editor`, `command`,
`search`, and `save-as`. Shift+Tab cycles in reverse. The filter is kept when
switching modes.

Type a complete key name in `config.toml` notation (such as `ctrl+s`) to match
the configured key. These names follow the same capitalization rules as the
configuration, including the case of printable keys. Partial key names use
substring matching, as do operation names (such as `save`) and descriptions
(such as `Save file`). Substring searches ignore ASCII letter case. Backspace
removes the last filter character, and Ctrl+U clears the filter. Up / Down and
Ctrl+P / Ctrl+N move the highlight. Enter leaves the list open. Press Esc or
Ctrl+[ to return to editing with the cursor, selection, and undo history
preserved.

Each row shows the assigned keys, the operation name, and its description. The
bundled UI themes give them different colors, including on the selected row.
An alias used as an operation shows its configured command. The list reflects the
current configuration, including the startup-selected clipboard bindings. An
operation with no assigned keys is shown as `unbound`, including when an empty
array removes its keys or another operation takes its last key. Keys use
canonical spelling, such as `enter` for `return`. Terminals can report shortcuts
differently, and some keys have state-dependent behavior, such as Tab cycling a
visible completion suggestion.

`keybindings` is reserved as a built-in command name. Rename any existing
`[aliases].keybindings` entry and update references to that alias in your
configuration.

## Marking a position

Press Ctrl+R, enter one of these commands, and press Enter. They take no
arguments and have no default shortcuts. Rename aliases using these names.

| Command | Effect |
| --- | --- |
| `set-mark` | Remember the cursor position, replacing any previous mark. Keep the current selection. |
| `goto-mark` | Move to the mark and clear the selection. |
| `select-to-mark` | Select between the mark and the cursor, leaving the cursor in place. |
| `exchange-point-and-mark` | Swap the cursor and mark and clear the selection. Repeat to jump back. |

For example, run `set-mark`, search for a destination, then run
`select-to-mark`. The character at the later endpoint is excluded. Equal
endpoints clear the selection. Moving or clearing the selection keeps the mark.
The last three commands report an error if no mark is set. Clear additional
cursors before using these commands.

Each buffer has one session-only mark. Inserting at the mark leaves it before
the inserted text. Deleting across it moves it to the start of the deletion.
Undo and redo restore the mark saved with that document version.

## Selecting a range

Press Ctrl+R, type `select-all`, and press Enter to select the entire document,
including any final newline. This takes no arguments and is equivalent to
`select 1..end`. Ctrl+A moves to the start of the line.

The built-in command reserves the name `select-all`. Remove any alias with
that name or rename it and update the corresponding keybinding.

Run `select RANGE` from Ctrl+R, or start with `nana --select RANGE FILE`.
Both use one argument and inclusive endpoints:

| Range | Selection |
|---|---|
| `5` | Line 5, including its newline (`5:1..5:eol`) |
| `5..8` | Lines 5 through 8, including line 8's newline |
| `5..end` | Line 5 through the end of the document |
| `3:2..5:4` | From character 2 on line 3 through character 4 on line 5 |
| `5:1..5:end` | All characters on line 5, excluding its newline |
| `5:1..5:eol` | All characters on line 5 and its newline |
| `1:1..end:eol` | The entire document |

Rows and columns start at 1. Rows are logical lines, independent of wrapping.
Columns count grapheme clusters (one cursor step), including a tab as one column.
In a row, `end` means the last logical line; in a column, `end` means the last
character and `eol` means the newline. CRLF is selected as a single newline.
A final newline is followed by an empty logical line. On an empty line, `end`
selects no character; on a line without a newline, `eol` ends at EOF.
Negative columns and relative offsets are not supported.

Explicit character ranges may run backwards and still include both endpoint
characters. Reversed line-only ranges, zero, out-of-range positions, mixed
line/character endpoints, and malformed ranges are errors. Errors preserve
existing cursors and selections. A successful selection replaces all existing
cursors and selections, placing the cursor at the start of the resulting range.
The document and undo history are unchanged.

If the selection is entirely visible, the viewport stays in place. Otherwise it
scrolls only as far as necessary to show the whole selection. When the selection
is too large, it shows as much as fits starting at the beginning of the selection.
This includes wrapping, sticky headers and horizontal scrolling.

`--select` requires a file and may only occur once. Invalid ranges fail before
the terminal UI starts (exit 2). Nana currently has no other startup position
option to combine with it.
