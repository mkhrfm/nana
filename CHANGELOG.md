# Changelog

Nana uses calendar versions in the form `YYYY.MMDD.N`. The middle number is the release month times 100 plus the day, without leading zeros. The release counter starts at 1 each day. For example, `2027.105.2` is the second release on January 5, 2027. Git tags use a `v` prefix.

## 2026.1231.1 (2026-12-31)

- Ignore `ctime`-only metadata updates (such as macOS `com.apple.provenance` or other extended attribute changes) during Unix save verification so saving does not fail with a false external-change error while still detecting content, identity, and permission changes.

## 2026.1230.2 (2026-12-30)

- Add Linux ARM64 glibc and Linux x86-64 and ARM64 musl release archives.
- Install or update Nana on Apple Silicon macOS and Linux with the shell installer. It checks SHA-256 and the executable version before replacing an existing installation.

## 2026.1230.1 (2026-12-30)

- Edit UTF-8 files and piped input with bounded memory, undo and redo, and recovery files.
- Navigate with marks, multiple cursors, rectangular selections, and incremental search.
- Customize syntax highlighting, UI themes, keyboard shortcuts, and command aliases.
- Complete words from the current document or opt into an OpenAI-compatible completion server.
