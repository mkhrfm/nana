# Syntax themes

Run `nana --export-theme syntax nana-dark` or use `nana-light` for a complete
XML property list. Copy it to `themes/syntax/<name>.tmTheme` next to the
configuration file. Use ASCII letters, digits, hyphens and underscores.
The filename stem selects the theme. Update the top-level display name too.
A local file takes precedence over a bundled theme with the same name.

The root dictionary contains a settings array. Its first dictionary contains
a settings dictionary for document colors. Use #RRGGBB strings. Nana renders
RGB without alpha. Missing colors use editor or terminal fallbacks.

| Key | Where it appears |
| --- | --- |
| foreground, background | Default text and document background |
| caret | Primary cursor cell |
| lineHighlight | Cursor line |
| gutter, gutterForeground | Line number background and text |
| selection, selectionForeground | Document selection background and text |
| findHighlight, findHighlightForeground | Search match background and text |

With the default `[settings.common]` option `selection-style = "reverse"`,
selection swaps colors. Set it to `"theme"` to use selection colors. This
also affects prompt selection, whose colors come from the UI theme.

Later dictionaries in the array assign styles to syntax scopes. For example:

```xml
<dict>
  <key>scope</key><string>comment, punctuation.definition.comment</string>
  <key>settings</key><dict>
    <key>foreground</key><string>#AABBDD</string>
  </dict>
</dict>
```

Syntect matches selectors against the language's scope stack. More specific
matches such as keyword.control can override keyword. Inspect overlapping
rules before editing. Scope settings support foreground and background.
Syntect parses fontStyle (bold, italic, underline or an empty string), but
Nana's text renderer uses the colors only. Preserve existing style fields.

Run `nana --check-theme syntax ./themes/syntax/my-dark.tmTheme` before
selecting `syntax = "my-dark"` in `[theme]`. Loading errors exit with 2.
Warnings (exit 0) flag invalid document colors (including top-level
gutterSettings foreground and background), a scope on the global entry,
and skipped rules.
Unknown keys and selectors that never match can still pass. Review the
diff and test representative code in the editor. Run
`nana --check-config --config ./config.toml` after applying the theme.
The editor command `syntax-theme my-dark` only changes the current session.

## Inspect syntax scopes and colors

Run `nana --inspect-syntax rust 'let x = 42;' --config ./config.toml`.
Use a language-mode command name with syntax support and one quoted UTF-8
snippet. Pass literal code as a single argument, never a filename or shell
command. Use small non-sensitive samples since arguments can appear in
process listings or shell history. Omitting --config uses normal discovery.

Each JSON line describes a contiguous span, including whitespace. The token
field contains its exact text. Lines start at 1 and byte offsets at 0 within
each line. LF and CRLF delimit lines and are omitted. Empty lines yield no
rows. Parser state carries across lines. Scopes run from outermost to
innermost. The language, theme, foreground and background describe the
configured syntax highlighting, including Nana's quote styling, before
cursor, selection, search or terminal effects. A null background means
the terminal supplies the color.

For Rust decimal 42, look for source.rust and a constant.numeric scope.
To affect only Rust numbers, try the selector `source.rust constant.numeric`.
Compare the same sample before and after, plus `nana --inspect-syntax python
'x = 42'` with the same configuration to catch accidental cross-language edits.
