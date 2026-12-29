# Nana configuration reference

Nana reads `config.toml` from `$XDG_CONFIG_HOME/nana` or, when
`XDG_CONFIG_HOME` is unset or empty, from `$HOME/.config/nana`. On Windows, if both environment
variables are unset or empty, Nana uses `%APPDATA%\nana`. The first nonempty
variable selects the directory for initialization and loading. If the
automatically discovered file is missing, Nana uses default settings and
still looks for themes with the default names in the configuration directory.
Use `--config PATH` to select a file or `--no-config` to start with built-in
settings and themes.

Run `nana --init-config` to create missing `config.toml` and `AGENTS.md`
files in the default configuration directory. To check the configuration
explicitly, run this command from that directory.

```sh
nana --check-config --config ./config.toml
```

To ask Codex to review or edit the configuration, start it in that directory
so it can read the generated `AGENTS.md`.

```sh
codex -C "${XDG_CONFIG_HOME:-$HOME/.config}/nana"
```

## Editor settings

Put shared settings in `[settings.common]`. For settings available per
language, Nana takes each value from `[settings.<language-mode>]`, then
`[settings.common]`, then its built-in behavior.

Language mode names are `batch`, `c`, `cmake`, `cpp`, `csharp`, `css`,
`diff`, `dockerfile`, `gitignore`,
`go`, `hcl`, `html`, `java`, `javascript`, `json`, `lisp`, `lua`,
`makefile`, `markdown`, `objective-c`, `objective-cpp`, `php`,
`powershell`, `python`, `ruby`, `rust`, `scss`, `shell`, `sql`, `sshconfig`,
`swift`, `text`, `toml`, `typescript`, `wat`, `xml`, `yaml`, and
`zig`. The `shell` table covers Bash, and the `typescript` table covers
TypeScript and TSX.

| Key | Type and allowed values | Default | Scope |
| --- | --- | --- | --- |
| `line-numbers` | Boolean | `true` | Common or language |
| `wrap` | Boolean | `false` | Common or language |
| `indent-style` | String, `"space"` or `"tab"` | Inferred from the document with language defaults as fallback | Common or language |
| `indent-width` | Integer, 1–16 | Inferred from the document with language defaults as fallback | Common or language |
| `osc52` | Boolean, allow SSH clipboard writes via OSC 52 (64 KiB before encoding). Copies and cuts also populate the internal clipboard. No remote reads. | `false` | Common |
| `selection-style` | String, `"reverse"` or `"theme"` | `"reverse"` | Common |
| `search-mode` | String, `"case-sensitive"`, `"case-insensitive"`, `"regex"`, or `"regex-case-insensitive"` | `"case-sensitive"` | Common |
| `last-key` | Boolean, shows the last pressed key in the info bar | `false` | Common |
| `sticky-scroll` | Boolean | `true` | Common |
| `sticky-scroll-lines` | Integer, 1–20 | `5` | Common |
| `highlight-matching-brackets` | Boolean, faintly highlights the matching visible bracket under single-cursor navigation | `true` | Common or language |
| `surround-selection` | Boolean, enables surrounding selected text by typing a trigger | `true` | Common or language |
| `surround-pairs` | Array of tables | Built-in quote and bracket pairs | Common or language |

Matching brackets are independent of `surround-pairs`. The editor checks
`()`, `[]`, `{}`, `（）`, `「」`, `『』`, `【】`, `〈〉`, and `《》` in contiguous
visible text. It skips selections, multiple cursors, incremental search,
and brackets inside recognized strings and comments. A missing match or
incomplete syntax information leaves the display unchanged.

Without configured or detected indentation, Makefiles use tabs with a
display width of 4. JavaScript, TypeScript, JSON, YAML, HTML, CSS, and SCSS
use 2 spaces. Other modes use 4 spaces.

```toml
[settings.common]
line-numbers = false
selection-style = "theme"

[settings.rust]
line-numbers = true
indent-style = "space"
indent-width = 4
```

A `surround-pairs` list replaces the entire inherited list for that scope.
Use `surround-pairs = []` to clear it. The built-ins are double quotes,
single quotes, backticks, `()`, `[]`, `{}`, and `<>`. Both sides of an
asymmetric built-in pair trigger that pair. Double and single quote pairs
use a backslash to escape existing quotes and backslashes.

Each entry requires `triggers` (a single character or a non-empty array of
single-character strings) and non-empty `start` and `end` strings. Each
trigger can appear only once in a list. The optional `escape` is a
non-empty string used to prefix literal occurrences of the delimiters and
the escape string in the selection.

```toml
[[settings.common.surround-pairs]]
triggers = ["{", "}"]
start = "{"
end = "}"
```

## Themes

| Key in `[theme]` | Type | Default | Custom file relative to `config.toml` |
| --- | --- | --- | --- |
| `ui` | Theme name string | `"nana-dark"` | `themes/ui/<name>.toml` |
| `syntax` | Theme name string | `"nana-dark"` | `themes/syntax/<name>.tmTheme` |

Both theme kinds provide `nana-dark` and `nana-light`. Nana checks for a
custom file first. Names may contain ASCII letters, digits, hyphens, and
underscores. The `ui-theme` and `syntax-theme` editor commands list
available names.

```toml
[theme]
ui = "nana-light"
syntax = "nana-light"
```

## Completion

| Key in `[completion]` | Type and allowed values | Default |
| --- | --- | --- |
| `mode` | String, `"file"` or `"openai-compatible"` | `"file"` |
| `base-url` | HTTP URL string without credentials, a query, or a fragment | Required in `openai-compatible` mode |
| `model` | Nonblank model ID string | Required in `openai-compatible` mode |
| `max-candidates` | Integer, 1–10 | `3` |
| `temperature` | Number, 0.0–2.0 | `0.2` |

`file` completes words from the current buffer. `openai-compatible` sends
text around the cursor as a Qwen-style fill-in-the-middle prompt to
`<base-url>/completions`. Set the API root and a model ID supported by the
server.

```toml
[completion]
mode = "openai-compatible"
base-url = "http://127.0.0.1:1234/v1"
model = "Qwen2.5-Coder-7B-Instruct"
```

## Aliases and keybindings

Declare an alias in `[aliases]` as a name and a Nana command string. A
name can contain ASCII letters, digits, and hyphens. Built-in command names
and cyclic aliases are rejected. Aliases can be used in the command prompt
and as keybinding operations. A built-in operation takes precedence over
an alias of the same name in that mode. Arguments typed after an alias
are appended to the command it expands to.

Set bindings in `[keybindings.editor]`, `[keybindings.command]`,
`[keybindings.search]`, or `[keybindings.save-as]`. An entry in
`[keybindings.common]` applies in every mode that supports the operation
or alias. If a common entry and a mode-specific entry claim the same key
in a mode, the mode-specific entry takes precedence.

An operation uses an array of key strings. A configured operation replaces
its built-in bindings. Use an empty array to remove its built-in bindings.
A configured key takes precedence over the built-in binding for that key.
Within a single table a key can be assigned only once per mode.

Use `ctrl` (or `control`), `shift`, `alt`, `super`, `hyper`, and
`meta` as modifiers, joined to the key with `+`. Key names include
`enter`, `esc`, `tab`, `backtab`, `left`, `right`, `up`, `down`,
`pageup`, `pagedown`, `home`, `end`, `backspace`, `delete`, `insert`,
`null`, `space`, `plus`, `minus`, and `f1` through `f24`. A single
Unicode character can also be a key. Named keys and modifiers are
case-insensitive. Character keys preserve case unless Shift is specified,
which normalizes ASCII letters.

Run `keybindings` in Nana to inspect current bindings and operation names
by mode. For defaults, start Nana with `--no-config` before running the
command.

Every mode supports `cancel`, `move-left`, `move-right`, `copy`, `cut`,
`paste`, `clipboard-copy`, `clipboard-cut`, and `clipboard-paste`. The
other operations depend on the mode.

| Mode | Additional operations |
| --- | --- |
| `editor` | `quit`, `save`, `undo`, `redo`, `open-command-line`, `start-search`, `move-up`, `move-down`, `page-up`, `page-down`, `line-home`, `line-end`, `file-start`, `file-end`, `indent`, `unindent`, `backspace`, `delete`, `newline`, `cut-to-line-end`, `toggle-comment`, `next-completion` |
| `command` | `move-home`, `move-end`, `delete-backward`, `delete-forward`, `execute`, `complete`, `history-previous`, `history-next` |
| `search` | `move-home`, `move-end`, `delete-backward`, `delete-forward`, `accept`, `next-match`, `previous-match`, `history-previous`, `history-next`, `cycle-search-mode` |
| `save-as` | `move-home`, `move-end`, `delete-backward`, `delete-forward`, `execute`, `complete` |

```toml
[aliases]
top = "file-start"

[keybindings.editor]
save = ["ctrl+s"]
toggle-comment = []
top = ["ctrl+home"]

[keybindings.search]
next-match = ["ctrl+n"]
```

In the Nana source tree, see `docs/keybindings.md` and `docs/ui-themes.md`
for detailed editing and theme guides.

## Theme editing tools

Use `nana --list-themes --config ./config.toml` for configured selections
and sources. Listing loads the selected themes. If loading fails, check
the indicated file independently. Use `nana --theme-reference ui` or
`nana --theme-reference syntax` for editing instructions. For either kind,
`nana --export-theme ui nana-dark` prints a bundled original and
`nana --check-theme ui ./themes/ui/my-dark.toml` checks a local file without
reading configuration. Substitute `syntax` and a .tmTheme path for syntax.
These commands write no files. Existing AGENTS.md files are preserved by
`--init-config`. Merge the theme instructions from a fresh initialization
in a separate temporary XDG_CONFIG_HOME to update an older copy.

Use `nana --inspect-syntax rust 'let x = 42;' --config ./config.toml`
to inspect scope stacks and configured syntax colors as JSON Lines.
