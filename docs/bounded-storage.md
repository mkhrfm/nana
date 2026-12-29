# Document storage

## Opening and reading

Nana keeps the source file handle and length. It samples the first 16 KiB to display the line ending style and the last two bytes to handle a trailing newline. Opening a file requires no full text conversion, array of lines, or complete line index.

Nana reads text in 16 KiB pages. Cursor and selection positions track byte offset, line, and grapheme column. Unicode grapheme boundaries can span pages. Each frame materializes at most 256 KiB of visible text, with a 64 KiB limit per line. Nana reads other parts of a long line as the cursor moves.

## Edits and completion

Nana appends edited text to a temporary file and represents the document as ranges in the source and append files. When the range count exceeds 4,096, Nana compacts the representation by streaming the document to a temporary file. This bounds the amount of range metadata as edits accumulate.

Nana stores the copy buffer on disk. For document word completion, the candidates and their index also live on disk. The panel shows a window around the selected candidate. Ctrl+W cycles through the entire set.

In OpenAI-compatible mode, Nana holds the returned candidates in memory. Tab and Shift+Tab cycle through them, and Ctrl+W accepts the selected candidate.

## Saving and disk space

Nana compares the source size and modification time before saving. If the file has changed externally, Nana asks before overwriting it. Nana writes in 16 KiB chunks to a temporary file in the destination directory, syncs it, and replaces the destination. It preserves existing permissions, line endings, and bytes outside the edited region. A write failure leaves the original in place.

On Linux and macOS, Nana creates scratch files with mode `0600`, unlinks them immediately, and releases their storage when the handles close. Document data, copied text, and completion candidates need free disk space. Saving or compacting ranges can require temporary space equal to the entire document.

On local NTFS under Windows 11 x64, Nana restricts access when creating scratch files and deletes them when the last handle closes. The replacement file in the destination directory and the copy in `TEMP` used for continued editing each need space for one document. Undo and redo generations require separate space. See [Windows tests over SSH](windows-testing.md#windows-tests-over-ssh).

## Syntax highlighting

The Rust syntax cache holds up to 128 lines and 1 MiB of color attributes. Nana stores parser states separately from colors.

- At most two active states represent the positions immediately before the viewport and immediately after the last parsed line. Up to 128 sparse checkpoints, spaced 64 document lines apart, share the 1 MiB parser state budget.
- Edits invalidate states after the start of the change. Nana evicts older history first when space runs out. Each undo or redo transition records its first affected line so restoration can reuse colors and states before that line. Without a known boundary, Nana clears the cache.
- Backward movement reuses cached colors and colors from up to 64 preceding lines of replay.
- A bounded, allocation-free counter measures the length of each state's `Debug` representation. The limit is 512 KiB per state and 1 MiB across the state cache. This estimate constrains parser strings and stacks. Actual heap usage can differ. The project pins the Syntect version.

A line longer than 64 KiB or a construct reaching the 512 KiB state limit stops highlighting from that point onward. The info bar shows `Syntax: plain (large construct)`. Editing and saving remain available. An edit at or before that position triggers reevaluation. This lets Nana display the first frame without fully parsing a very long line or deeply nested construct.

## Wrapping and cursor movement

With `wrap true`, Nana generates display rows incrementally without reading to the end of the document line. It retains at most 512 row starts, 64 KiB of text per display row, and 256 KiB of document text per frame. Oversized graphemes and those exceeding the text budget use a placeholder while the document bytes remain intact. The terminal's text width bounds cell metadata. The viewport bounds frame text and row metadata. With wrapping off, movement and rendering use unwrapped lines.

After a resize, locating a position within a line can require a scan from the start of that line or a valid cached row start. The same applies when moving to a previous row outside the cache. Time scales with the distance scanned.

Cursor movement reuses up to 128 unchanged display rows. The layout cache allows 256 KiB of text and 2 MiB of accounted storage including cell arrays, string capacity, `Rc` counters, and deque reservations. Temporary rendering references and frame text have a separate working set. Rendering releases references to evicted entries promptly. Width changes and edits clear the layout cache.

Nana shares up to two Unicode pages of 16 KiB each plus bytes for UTF-8 boundaries. Boundary checks can hold temporary references. A document splice clears the pages. Idle ticks do not rebuild the document layout.

## Operations that scale with input size

The first frame and resident document working set do not require a full file read. The following operations take time proportional to the data they process while keeping memory bounded.

- Saving, compacting ranges, and copying or pasting large selections
- Finding completion candidates throughout the file and checking for duplicates
- Moving to the end of a long line and computing columns
- Reconstructing parser state on the first backward traversal beyond cached colors and sparse checkpoints

The [large-file tests](testing.md#bounded-reads-for-large-files) combine startup tests on sparse files with full-content hash checks after saving files containing real data.
