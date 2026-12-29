//! Literal selection matches among the cells drawn in the current frame.
use std::ops::Range;

use unicode_segmentation::GraphemeCursor;

use super::*;

const MAX_QUERY_BYTES: usize = 4 * 1024;
const GRAPHEME_CONTEXT_BYTES: usize = 256;
const UTF8_CHAR_BYTES: usize = 4;

struct VisibleCell {
    offset: usize,
    row: usize,
    span: usize,
}

pub(super) struct SelectionMatches {
    selected: Range<usize>,
    query: String,
    cells: Vec<VisibleCell>,
}

impl SelectionMatches {
    pub(super) fn for_editor(editor: &Editor, selected: Option<&Range<usize>>) -> Option<Self> {
        let selected = selected?;
        if editor.incremental_search.is_some()
            || editor.rectangular_selection
            || !editor.additional_cursors.is_empty()
            || selected.len() > MAX_QUERY_BYTES
        {
            return None;
        }
        let query = editor.document.text(selected.clone()).ok()?;
        (!query.trim().is_empty()).then(|| Self {
            selected: selected.clone(),
            query,
            cells: Vec::new(),
        })
    }

    pub(super) fn include(&mut self, offset: usize, row: usize, span: usize) {
        self.cells.push(VisibleCell { offset, row, span });
    }

    pub(super) fn include_wrapped(&mut self, source: Range<usize>, row: usize, span: usize) {
        // A placeholder may stand for more bytes than the whole query. A match
        // must contain complete graphemes, so this cell needs no search window.
        if source.len() <= self.query.len() {
            self.include(source.start, row, span);
        }
    }

    pub(super) fn apply(self, editor: &Editor, lines: &mut [Line<'_>]) {
        let doc = &editor.document;
        let highlight = faint_match(editor);
        let prefix = literal_prefixes(self.query.as_bytes());
        let before = self.query.len() - 1 + GRAPHEME_CONTEXT_BYTES;
        let after = self.query.len() + UTF8_CHAR_BYTES;
        let mut cells = self.cells.as_slice();
        // The display budget counts neither line endings nor the context on
        // either edge of the viewport. Allow for both in document bytes.
        let mut remaining = VIEW_BYTES + before + after + lines.len() * b"\r\n".len();
        while let Some(first) = cells.first() {
            let start = first.offset.saturating_sub(before);
            let end_limit = doc.len().min(start + remaining);
            let mut end = doc.len().min(first.offset + after);
            if end > end_limit {
                break;
            }
            // Join windows across wrap boundaries and small gaps, leaving distant
            // horizontal slices and oversized replacement glyphs out of the read.
            let mut count = 1;
            for cell in &cells[1..] {
                let next_end = doc.len().min(cell.offset + after);
                if next_end > end_limit || cell.offset.saturating_sub(before) > end {
                    break;
                }
                end = next_end;
                count += 1;
            }
            let (visible, next) = cells.split_at(count);
            cells = next;
            remaining -= end - start;
            let mut bytes = vec![0; end - start];
            if doc.read_into(start, &mut bytes).is_err() {
                continue;
            }
            let skip = bytes.iter().take_while(|byte| *byte & 0xc0 == 0x80).count();
            let Ok(text) = window_text(&bytes[skip..]) else {
                continue;
            };
            self.apply_window(start + skip, doc.len(), text, &prefix, visible, |cell| {
                if cell.offset == editor.cursor {
                    return;
                }
                highlight(&mut lines[cell.row], cell.span);
            });
        }
    }

    fn apply_window(
        &self,
        start: usize,
        document_len: usize,
        text: &str,
        prefix: &[usize],
        visible: &[VisibleCell],
        mut highlight: impl FnMut(&VisibleCell),
    ) {
        let query = self.query.as_bytes();
        let mut matched = 0;
        let mut cells = visible;
        for (index, &byte) in text.as_bytes().iter().enumerate() {
            matched = advance_literal(query, prefix, matched, byte);
            if matched != query.len() {
                continue;
            }
            let end = index + 1;
            let begin = end - matched;
            matched = prefix[matched - 1];
            let absolute = start + begin..start + end;
            if absolute.start < self.selected.end && self.selected.start < absolute.end {
                continue;
            }
            cells = &cells[cells.partition_point(|cell| cell.offset < absolute.start)..];
            let Some(first) = cells.first() else {
                break;
            };
            if first.offset >= absolute.end
                || !is_boundary(text, start, document_len, begin, visible)
                || !is_boundary(text, start, document_len, end, visible)
            {
                continue;
            }
            while let Some((cell, rest)) = cells.split_first() {
                if cell.offset >= absolute.end {
                    break;
                }
                highlight(cell);
                cells = rest;
            }
        }
    }
}

// A bounded read can end between UTF-8 bytes. Interior invalid UTF-8 gives this
// window no highlight and leaves the surrounding editor draw behavior alone.
fn window_text(bytes: &[u8]) -> Result<&str, std::str::Utf8Error> {
    match std::str::from_utf8(bytes) {
        Err(error) if error.error_len().is_none() => {
            std::str::from_utf8(&bytes[..error.valid_up_to()])
        }
        result => result,
    }
}

fn is_boundary(
    text: &str,
    start: usize,
    document_len: usize,
    at: usize,
    visible: &[VisibleCell],
) -> bool {
    let offset = start + at;
    if offset == 0 || offset == document_len {
        return true;
    }
    if !text.is_char_boundary(at) || at == text.len() {
        return false;
    }
    let bytes = text.as_bytes();
    if at > 0 && bytes[at - 1].is_ascii() && bytes[at].is_ascii() {
        return (bytes[at - 1], bytes[at]) != (b'\r', b'\n');
    }
    let mut context = at.saturating_sub(GRAPHEME_CONTEXT_BYTES);
    let earlier = visible.partition_point(|cell| cell.offset <= offset);
    if let Some(cell) = visible[..earlier].last()
        && cell.offset >= start + context
    {
        // Layout starts each displayed cell at a document grapheme boundary.
        // Segmentation can restart here, including the parity of long flag runs.
        let anchor = cell.offset - start;
        return GraphemeCursor::new(at - anchor, document_len - cell.offset, true)
            .is_boundary(&text[anchor..], 0)
            .unwrap_or(false);
    }
    while !text.is_char_boundary(context) {
        context += 1;
    }
    // Use absolute offsets so the left edge of a partial window cannot be
    // mistaken for the start of the document.
    GraphemeCursor::new(offset, document_len, true)
        .is_boundary(&text[context..], start + context)
        .unwrap_or(false)
}

// Failure links let repeated patterns overlap without rescanning their prefix.
fn literal_prefixes(query: &[u8]) -> Vec<usize> {
    let mut prefix = vec![0; query.len()];
    for index in 1..query.len() {
        prefix[index] = advance_literal(query, &prefix, prefix[index - 1], query[index]);
    }
    prefix
}

fn advance_literal(query: &[u8], prefix: &[usize], mut matched: usize, byte: u8) -> usize {
    while matched > 0 && query[matched] != byte {
        matched = prefix[matched - 1];
    }
    matched + usize::from(query[matched] == byte)
}

pub(super) fn faint_match(editor: &Editor) -> impl Fn(&mut Line<'_>, usize) + use<> {
    let syntax = editor.syntax_theme.as_ref().map(|theme| &theme.settings);
    let accent = theme_setting_color(syntax.and_then(|theme| theme.selection))
        .unwrap_or(Color::Rgb(0, 224, 224));
    let background = theme_setting_color(syntax.and_then(|theme| theme.background));
    move |line, index| {
        let span = &mut line.spans[index];
        span.style = match span.style.bg.or(line.style.bg).or(background) {
            Some(color) => span.style.bg(faint_background(color, accent)),
            None => span.style.add_modifier(Modifier::UNDERLINED),
        };
    }
}

fn faint_background(background: Color, accent: Color) -> Color {
    let (Color::Rgb(r, g, b), Color::Rgb(ar, ag, ab)) = (background, accent) else {
        return background;
    };
    let mix = |base, tint| ((u16::from(base) * 4 + u16::from(tint)) / 5) as u8;
    let mixed = Color::Rgb(mix(r, ar), mix(g, ag), mix(b, ab));
    if mixed != background {
        return mixed;
    }
    let tint = if u16::from(r) + u16::from(g) + u16::from(b) < 384 {
        u8::MAX
    } else {
        0
    };
    Color::Rgb(mix(r, tint), mix(g, tint), mix(b, tint))
}
