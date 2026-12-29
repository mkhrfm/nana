//! Shared inclusive range syntax for CLI and editor commands.
use crate::document::Document;
use std::io;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Index {
    Number(usize),
    End,
}
#[derive(Clone, Debug, PartialEq, Eq)]
enum Column {
    Number(usize),
    End,
    Eol,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Endpoint {
    row: Index,
    column: Column,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SelectionRange {
    start: Endpoint,
    end: Endpoint,
    lines: bool,
}

fn number(value: &str) -> Result<usize, String> {
    if value.is_empty() || !value.bytes().all(|c| c.is_ascii_digit()) {
        return Err("select: expected a positive integer".into());
    }
    value
        .parse::<usize>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| "select: expected a positive integer".into())
}
fn row(value: &str) -> Result<Index, String> {
    if value == "end" {
        Ok(Index::End)
    } else {
        number(value).map(Index::Number)
    }
}
fn endpoint(value: &str) -> Result<Endpoint, String> {
    let Some((line, col)) = value.split_once(':') else {
        return Err("select: expected ROW:COLUMN..ROW:COLUMN".into());
    };
    Ok(Endpoint {
        row: row(line)?,
        column: match col {
            "end" => Column::End,
            "eol" => Column::Eol,
            _ => Column::Number(number(col)?),
        },
    })
}
impl SelectionRange {
    pub(crate) fn parse(value: &str) -> Result<Self, String> {
        let (start, end) = value.split_once("..").unwrap_or((value, value));
        if start.contains(':') || end.contains(':') {
            if !value.contains("..") {
                return Err("select: a character range needs two endpoints".into());
            }
            Ok(Self {
                start: endpoint(start)?,
                end: endpoint(end)?,
                lines: false,
            })
        } else {
            Ok(Self {
                start: Endpoint {
                    row: row(start)?,
                    column: Column::Number(1),
                },
                end: Endpoint {
                    row: row(end)?,
                    column: Column::Eol,
                },
                lines: true,
            })
        }
    }
    pub(crate) fn resolve(&self, doc: &Document) -> io::Result<(usize, usize)> {
        let locate = |point: &Endpoint| -> io::Result<(usize, usize, usize)> {
            let mut start = 0;
            let mut line = 1;
            // Include the empty logical line after a final newline, unlike cursor motion.
            loop {
                if matches!(point.row, Index::Number(n) if n == line) {
                    break;
                }
                let end = doc.line_end(start)?;
                if end >= doc.len() {
                    if point.row == Index::End {
                        break;
                    }
                    return Err(io::Error::other("select: line is outside the document"));
                }
                start = doc.boundary(end, true)?;
                line += 1;
            }
            let end = doc.line_end(start)?.min(doc.len());
            let (first, after) = match point.column {
                Column::Eol => (
                    end,
                    if end < doc.len() {
                        doc.boundary(end, true)?
                    } else {
                        end
                    },
                ),
                Column::End => (
                    if end > start {
                        doc.boundary(end, false)?
                    } else {
                        end
                    },
                    end,
                ),
                Column::Number(n) => {
                    let (at, count) = doc.at_column(start, n - 1)?;
                    if count != n - 1 || at > end || at == end && !(n == 1 && start == end) {
                        return Err(io::Error::other("select: column is outside the line"));
                    }
                    (
                        at,
                        if at < end {
                            doc.boundary(at, true)?
                        } else {
                            at
                        },
                    )
                }
            };
            Ok((first, after, line))
        };
        let (a, a_end, a_row) = locate(&self.start)?;
        let (b, b_end, b_row) = locate(&self.end)?;
        if self.lines && a_row > b_row {
            return Err(io::Error::other("select: line range is reversed"));
        }
        Ok((a.min(b), a_end.max(b_end)))
    }
}
