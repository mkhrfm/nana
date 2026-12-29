# UI themes

Nana UI themes are TOML files separate from Syntect `.tmTheme` syntax themes.
They style the status bar, messages, prompts, and popups. The editor body and
line-number gutter continue to use the Syntect theme.

The bundled UI themes are `nana-dark` and `nana-light`, stored at
`assets/themes/ui/nana-dark.toml` and `assets/themes/ui/nana-light.toml`.
The bundled `nana-dark` and `nana-light` syntax themes are stored at
`assets/themes/syntax/nana-dark.tmTheme` and
`assets/themes/syntax/nana-light.tmTheme`. `nana-dark` remains the default for
editor syntax highlighting. Syntax theme colors use `#RRGGBB` strings.

Select the UI and syntax themes independently in `config.toml`:

```toml
[theme]
ui = "nana-dark"
syntax = "nana-dark"
```

`--check-config` validates both selected themes before starting the terminal
interface. Nana first looks for a UI theme at
`<config-directory>/themes/ui/<name>.toml` and a syntax theme at
`<config-directory>/themes/syntax/<name>.tmTheme`; if no user file exists, it
loads a bundled `nana-dark` or `nana-light` theme. A user file with a bundled
theme name overrides that bundled theme. Theme names may contain ASCII
letters, digits, hyphens, and underscores.

For example, with `config.toml` at `~/.config/nana/config.toml`, place files
at `~/.config/nana/themes/ui/some-theme-dark.toml` and
`~/.config/nana/themes/syntax/some-theme-dark.tmTheme`, then select either or
both names in `[theme]`. With `--config /path/to/config.toml`, the `themes`
directory is `/path/to/themes`.

## Color roles

- `[common]` provides the default foreground/background, selection foreground/
  background, and cursor foreground/background.
- `[status]`, `[status.notice]`, and `[status.error]` style ordinary status,
  notice, and error messages. Each can set `keyword-foreground` to emphasize
  message keywords. A notice/error keyword color falls back to
  `[status].keyword-foreground`, then the state foreground, then
  `[common].foreground`.
- `[prompt]` styles command, search, save-name, and confirmation input. Its
  cursor colors override the common cursor colors. `[prompt.selection]` and
  `[prompt.choices]` style selected input and affirmative/negative/cancel
  choice labels.
- `[popup]` styles popup text and background. `border-foreground` and
  `title-foreground` fall back to `[common].foreground`. `[popup.selection]`
  styles the active popup row. Each section can set `key-foreground` for keys
  in the command list and keybinding browser, and `description-foreground` for
  descriptions in the keybinding browser. Command and operation names use the
  row foreground. Fields with omitted accents also use the row foreground.
- `[info-bar]` styles the information bar and defines its separator text and
  color. `[info-bar.items]` allows a separate foreground color for each status
  item: `file-name`, `language-mode`, `encoding`, `line-ending`, `indent`, `position`,
  `cursor-codepoint`, `cursor-syntax`, `syntax`, `wrap`, `macro`, `read-only`,
  `modified`, and `last-key`.
- `[completion.pending]` sets the foreground color for an unaccepted local FIM
  suggestion. It defaults to gray (`#808080`).
- `[sticky-scroll]` sets the Sticky Scroll background. If omitted, Sticky Scroll
  uses `[common].background`.

For ordinary text/background roles, a missing per-role foreground/background
inherits the nearest parent role, then the corresponding `[common]` color.
Selection colors fall back directly to `[common].selection-foreground` and
`[common].selection-background`; cursor colors fall back to the corresponding
common cursor color. An info-bar item foreground falls back to
`[info-bar].foreground`, then `[common].foreground`. The two bundled files list
established roles explicitly so their palettes are easy to edit and compare.
Both bundled themes explicitly set `[sticky-scroll].background` to the same
color as their information bar.

Loaded UI colors apply to the information bar, status/notice/error messages,
command and search input, prompt selections/cursor cell, command and
language-mode popups, and Sticky Scroll. For example:

```toml
[sticky-scroll]
background = "#20232A"
```

Run `ui-theme` to display the current theme and available names. Run
`ui-theme <name>` to switch themes for the current session; the setting is not
written back to `config.toml`. Run `syntax-theme` to display the current
syntax theme and available names, or `syntax-theme <name>` to change syntax
highlighting for the current session. The command uses
`<config-directory>/themes/syntax/<name>.tmTheme`; switching themes does not
rewrite `config.toml`.

## Text selection display

Set `[settings.common].selection-style` to `"reverse"` (default) or `"theme"`
in `config.toml`. Reverse swaps the foreground and background while retaining
syntax colors. Theme uses the syntax theme selection colors for document text
and UI theme selection colors for command, search, and save-name inputs.
Search result highlights and popup selections retain their theme colors.
The setting is common-only; unknown values and non-string values are errors.

`selection-style reverse` / `selection-style theme` changes text selection display for the current session without writing config.toml. The argument is required.

Selecting a single range in the editor also highlights other exact matches
in the visible document. Matches keep their syntax foreground and use a faint
tint derived from the syntax theme's selection color and the cell's background.
When no background color is available from the themes, matches are underlined.
Changing or clearing the selection updates the highlights. Whitespace-only
selections, selections over 4 KiB, rectangular selections, multiple cursors,
and incremental search suppress this highlight.

## Editing a local copy

Run `nana --list-themes --config ./config.toml` to see the configured
selection (*) and file sources. Run `nana --export-theme ui nana-dark`
or use `nana-light` to see all supported sections and exact keys. Export
always prints the bundled original, even when a local file overrides it.

Copy to a new file such as `themes/ui/my-dark.toml`. Set the optional
top-level `name = "my-dark"` to match the filename stem. Use quoted
`"#RRGGBB"` values for colors. The information bar separator is plain text.
Item keys use the item name followed by `-foreground`. For example:

```toml
name = "my-dark"

[info-bar]
background = "#20232A"
separator = " | "

[info-bar.items]
file-name-foreground = "#B8F34A"
```

Run `nana --check-theme ui ./themes/ui/my-dark.toml` before selecting
`ui = "my-dark"` in `[theme]`. Run `nana --check-config --config ./config.toml`
after applying it. See `nana --theme-reference syntax` for document colors.

The standalone check reports unknown keys, including extra sections under
`[completion]` that the editor ignores for compatibility. Errors exit with 2.
