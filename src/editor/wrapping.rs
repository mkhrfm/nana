//! Bounded visual-line layout. All offsets refer to the unmodified document.
use super::{LINE_BYTES, TextPosition, VIEW_BYTES};
use crate::document::Document;
use std::{collections::VecDeque, io, rc::Rc};
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Start {
    pub offset: usize,
    pub row: usize,
    pub col: usize,
    pub line_start: usize,
}
pub struct Cell {
    pub offset: usize,
    pub col: usize,
    pub x: usize,
    pub width: usize,
    pub text: String,
}
pub struct VisualLine {
    pub start: Start,
    pub end: usize,
    pub width: usize,
    pub cells: Vec<Cell>,
    pub next: Option<Start>,
    pub continued: bool,
    pub has_placeholder: bool,
}
impl VisualLine {
    pub fn contains(&self, offset: usize) -> bool {
        offset >= self.start.offset && (offset < self.end || offset == self.end && !self.continued)
    }
    pub fn x_at(&self, offset: usize) -> usize {
        self.cells
            .iter()
            .find(|cell| cell.offset == offset)
            .map_or_else(
                || self.cells.last().map_or(0, |cell| cell.x + cell.width),
                |cell| cell.x,
            )
    }
    pub fn position_at(&self, x: usize) -> TextPosition {
        let cell = self.cells.iter().rev().find(|cell| cell.x <= x);
        let (offset, col) = if x >= self.width && !self.continued {
            (self.end, self.start.col + self.cells.len())
        } else if let Some(cell) = cell {
            (cell.offset, cell.col)
        } else {
            (self.start.offset, self.start.col)
        };
        TextPosition {
            offset,
            row: self.start.row,
            col,
        }
    }
}
pub struct Wrap {
    pub enabled: bool,
    pub columns: usize,
    tab_width: usize,
    pub top: Option<Start>,
    pub goal: Option<usize>,
    checkpoints: VecDeque<Start>,
    lines: VecDeque<(Rc<VisualLine>, usize, usize)>,
    line_bytes: usize,
    string_bytes: usize,
}
impl Default for Wrap {
    fn default() -> Self {
        Self {
            enabled: false,
            columns: 1,
            tab_width: 8,
            top: None,
            goal: None,
            checkpoints: VecDeque::new(),
            lines: VecDeque::new(),
            line_bytes: 0,
            string_bytes: 0,
        }
    }
}
impl Wrap {
    #[cfg(test)]
    pub fn checkpoint_count(&self) -> usize {
        self.checkpoints.len()
    }
    #[cfg(test)]
    pub fn cache_usage(&self) -> (usize, usize, usize) {
        (self.lines.len(), self.line_bytes, self.string_bytes)
    }
    pub fn invalidate(&mut self) {
        self.top = None;
        self.goal = None;
        self.checkpoints.clear();
        self.lines.clear();
        self.line_bytes = 0;
        self.string_bytes = 0;
    }
    pub fn set_columns(&mut self, columns: usize) {
        let columns = columns.max(1);
        if self.columns != columns {
            self.invalidate();
            self.columns = columns;
        }
    }
    pub fn set_tab_width(&mut self, tab_width: usize) {
        let tab_width = tab_width.max(1);
        if self.tab_width != tab_width {
            self.invalidate();
            self.tab_width = tab_width;
        }
    }
    fn remember(&mut self, start: Start) {
        if !self.checkpoints.contains(&start) {
            self.checkpoints.push_back(start);
            if self.checkpoints.len() > 512 {
                self.checkpoints.pop_front();
            }
        }
    }
    pub fn line(&mut self, doc: &Document, start: Start) -> io::Result<Rc<VisualLine>> {
        if let Some((line, _, _)) = self.lines.iter().find(|(line, _, _)| line.start == start) {
            return Ok(Rc::clone(line));
        }
        self.remember(start);
        let mut at = start.offset;
        let mut width = 0;
        let mut cells = Vec::new();
        let end = doc.editable_end()?;
        let mut col = start.col;
        let mut retained = 0;
        let mut has_placeholder = false;
        while at < end && !doc.is_line_break(at)? {
            let next = doc.boundary(at, true)?;
            // A pathological grapheme may span many pages: never materialize it in full.
            let raw = if next - at <= LINE_BYTES {
                doc.text(at..next)?
            } else {
                has_placeholder = true;
                "?".into()
            };
            let mut cell_width = if raw == "\t" {
                self.tab_width - width % self.tab_width
            } else {
                UnicodeWidthStr::width(raw.as_str())
            };
            let mut text = raw;
            if cell_width == 0 || cell_width > self.columns && width == 0 {
                has_placeholder = true;
                text = "?".into();
                cell_width = 1;
            }
            if width + cell_width > self.columns {
                break;
            }
            if text == "\t" {
                text = " ".repeat(cell_width);
            }
            // Reserve one byte for each remaining cell. Geometry remains unchanged
            // when exceptionally large glyph strings would exhaust the row budget.
            let available = LINE_BYTES.saturating_sub(retained + self.columns - width - cell_width);
            if text.len() > available {
                has_placeholder = true;
                text = "?".repeat(cell_width);
            }
            retained += text.len();
            cells.push(Cell {
                offset: at,
                col,
                x: width,
                width: cell_width,
                text,
            });
            width += cell_width;
            col += 1;
            at = next;
            if width == self.columns {
                break;
            }
        }
        let at_end = at >= end || doc.is_line_break(at)?;
        // Full rows have a continuation even at EOL, making the insertion point visible.
        let continued = !at_end || width == self.columns;
        let next = if continued {
            Some(Start {
                offset: at,
                col,
                ..start
            })
        } else if at < end {
            let offset = doc.boundary(at, true)?;
            Some(Start {
                offset,
                row: start.row + 1,
                col: 0,
                line_start: offset,
            })
        } else {
            None
        };
        if let Some(next) = next {
            self.remember(next);
        }
        let strings: usize = cells.iter().map(|cell| cell.text.capacity()).sum();
        // Reserve the bounded deque slots separately and account for Rc's two counters.
        let cache_budget =
            2 * 1024 * 1024 - 128 * std::mem::size_of::<(Rc<VisualLine>, usize, usize)>();
        let weight = std::mem::size_of::<VisualLine>()
            + 2 * std::mem::size_of::<usize>()
            + cells.capacity() * std::mem::size_of::<Cell>()
            + strings;
        let line = Rc::new(VisualLine {
            start,
            end: at,
            width,
            cells,
            next,
            continued,
            has_placeholder,
        });
        if weight <= cache_budget && strings <= VIEW_BYTES {
            while self.lines.len() >= 128
                || self.line_bytes + weight > cache_budget
                || self.string_bytes + strings > VIEW_BYTES
            {
                if let Some((_, weight, strings)) = self.lines.pop_front() {
                    self.line_bytes -= weight;
                    self.string_bytes -= strings;
                } else {
                    break;
                }
            }
            self.lines.push_back((Rc::clone(&line), weight, strings));
            self.line_bytes += weight;
            self.string_bytes += strings;
        }
        Ok(line)
    }
    pub fn locate(
        &mut self,
        doc: &Document,
        position: TextPosition,
        line_start: usize,
    ) -> io::Result<Start> {
        let mut start = self
            .checkpoints
            .iter()
            .filter(|s| s.line_start == line_start && s.offset <= position.offset)
            .max_by_key(|s| s.offset)
            .copied()
            .unwrap_or(Start {
                offset: line_start,
                row: position.row,
                col: 0,
                line_start,
            });
        loop {
            let line = self.line(doc, start)?;
            if line.contains(position.offset) {
                return Ok(start);
            }
            match line.next {
                Some(next) => start = next,
                None => return Ok(start),
            }
        }
    }
    pub fn previous(&mut self, doc: &Document, start: Start) -> io::Result<Option<Start>> {
        if start.offset == 0 {
            return Ok(None);
        }
        let (line_start, row) = if start.col == 0 {
            (doc.line_start(start.offset - 1)?, start.row - 1)
        } else {
            (start.line_start, start.row)
        };
        let mut at = self
            .checkpoints
            .iter()
            .filter(|s| s.line_start == line_start && s.offset < start.offset)
            .max_by_key(|s| s.offset)
            .copied()
            .unwrap_or(Start {
                offset: line_start,
                row,
                col: 0,
                line_start,
            });
        loop {
            let line = self.line(doc, at)?;
            match line.next {
                Some(next) if next.offset < start.offset => at = next,
                _ => return Ok(Some(at)),
            }
        }
    }
}
