//! A lazy byte document. Source bytes stay on disk; edits append to a private scratch file.
#[cfg_attr(windows, path = "document/save/windows.rs")]
mod save;

#[cfg(any(windows, test))]
fn only_unnamed_stream(info: &[u8]) -> bool {
    // FILE_STREAM_INFO: NextEntryOffset, StreamNameLength, two 64-bit sizes,
    // then a counted UTF-16 stream name. Reject extra records and unknown names.
    info.starts_with(&[0, 0, 0, 0, 14, 0, 0, 0])
        && info.get(24..38) == Some(b":\0:\0$\0D\0A\0T\0A\0")
}
pub(crate) use crate::platform::scratch;
use crate::platform::{self, PositionedIo};
use save::{FileVersion, Observed, Staging, Target};
pub(crate) use save::{offers_save_as, write_new_file};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    fs::{self, File},
    io::{self, Read, Write},
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
};
use unicode_segmentation::{GraphemeCursor, GraphemeIncomplete};

pub const PAGE_BYTES: usize = 16 * 1024;
pub(crate) const STDIN_LIMIT_MIB: u64 = 64;
const STDIN_LIMIT_BYTES: u64 = STDIN_LIMIT_MIB * 1024 * 1024;
const MAX_PIECES: usize = 4096;
#[cfg(test)]
thread_local! {
    pub(crate) static AFTER_SAVE_PUBLISH: Cell<Option<fn(&Path)>> = const { Cell::new(None) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExternalChange {
    Modified,
    Deleted,
    Created,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaveConflict {
    pub kind: ExternalChange,
    observed: Option<Observed>,
}

#[derive(Clone, Copy)]
struct Piece {
    added: bool,
    offset: u64,
    len: usize,
}
#[derive(Clone, Default)]
struct Page {
    start: usize,
    bytes: Vec<u8>,
}

pub struct Document {
    source: Rc<File>,
    additions: Rc<File>,
    added_len: u64,
    pieces: Rc<Vec<Piece>>,
    len: usize,
    trailing_bytes: usize,
    line_breaks: Cell<Option<usize>>,
    line_scan: Cell<(usize, usize)>,
    line_columns: Cell<Option<(usize, usize, usize, bool)>>,
    utf8_bom: bool,
    page: RefCell<Page>,
    utf8_pages: RefCell<VecDeque<(usize, usize, Rc<str>)>>,
    pub bytes_read: Cell<u64>,
    path: PathBuf,
    original_metadata: Option<FileVersion>,
    pub(crate) mark: Option<usize>,
    revision: u64,
}

fn detect_utf8_bom(source: &File, source_len: usize) -> io::Result<bool> {
    let mut bom = [0; 3];
    if source_len < bom.len() {
        return Ok(false);
    }
    source.read_exact_at(&mut bom, 0)?;
    Ok(bom == [0xEF, 0xBB, 0xBF])
}

impl Document {
    pub fn open(path: &Path) -> io::Result<Self> {
        let opened = platform::open_source(path);
        let (source, metadata, path) = match opened {
            Ok(file) => {
                let metadata = file.metadata()?;
                if !metadata.is_file() {
                    return Err(io::Error::other("Only regular files can be edited"));
                }
                #[cfg(unix)]
                let stamp = Some(FileVersion::of(&metadata));
                #[cfg(windows)]
                let stamp = Some(FileVersion::from_file(&file)?);
                (file, stamp, fs::canonicalize(path)?)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                (scratch()?, None, path.to_owned())
            }
            Err(error) => return Err(error),
        };
        Self::from_source(source, metadata, path)
    }
    pub fn read_from<R: Read>(reader: &mut R, path: &Path) -> io::Result<Self> {
        let mut source = scratch()?;
        let copied = io::copy(&mut reader.by_ref().take(STDIN_LIMIT_BYTES), &mut source)?;
        if copied == STDIN_LIMIT_BYTES && io::copy(&mut reader.take(1), &mut io::sink())? > 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("standard input exceeds the {STDIN_LIMIT_MIB} MiB limit"),
            ));
        }
        Self::from_source(source, None, path.to_owned())
    }
    fn from_source(source: File, metadata: Option<FileVersion>, path: PathBuf) -> io::Result<Self> {
        let source_len = usize::try_from(source.metadata()?.len())
            .map_err(|_| io::Error::other("File exceeds addressable size"))?;
        let has_utf8_bom = detect_utf8_bom(&source, source_len)?;
        let start = if has_utf8_bom { 3 } else { 0 };
        let len = source_len - start;
        let mut tail = [0; 2];
        let tail_len = len.min(2);
        source.read_exact_at(&mut tail[2 - tail_len..], (source_len - tail_len) as u64)?;
        let trailing_bytes = if len > 0 && tail[1] == b'\n' {
            if len > 1 && tail[0] == b'\r' { 2 } else { 1 }
        } else {
            0
        };
        Ok(Self {
            source: Rc::new(source),
            additions: Rc::new(scratch()?),
            added_len: 0,
            pieces: Rc::new(if len == 0 {
                vec![]
            } else {
                vec![Piece {
                    added: false,
                    offset: start as u64,
                    len,
                }]
            }),
            len,
            trailing_bytes,
            line_breaks: Cell::new(None),
            line_scan: Cell::new((0, 0)),
            line_columns: Cell::new(None),
            utf8_bom: has_utf8_bom,
            page: RefCell::new(Page::default()),
            utf8_pages: RefCell::new(VecDeque::new()),
            bytes_read: Cell::new(tail_len as u64),
            path,
            original_metadata: metadata,
            mark: None,
            revision: 0,
        })
    }
    /// Capture the bounded piece table and share its immutable file backing.
    /// Later edits append beyond this snapshot's `added_len`; compaction and
    /// save replace only the live document's file handles.
    pub fn snapshot(&self) -> Self {
        Self {
            source: Rc::clone(&self.source),
            additions: Rc::clone(&self.additions),
            added_len: self.added_len,
            pieces: Rc::clone(&self.pieces),
            len: self.len,
            trailing_bytes: self.trailing_bytes,
            line_breaks: Cell::new(self.line_breaks.get()),
            line_scan: Cell::new(self.line_scan.get()),
            line_columns: Cell::new(None),
            utf8_bom: self.utf8_bom,
            page: RefCell::new(Page::default()),
            utf8_pages: RefCell::new(VecDeque::new()),
            bytes_read: Cell::new(self.bytes_read.get()),
            path: self.path.clone(),
            original_metadata: self.original_metadata,
            mark: self.mark,
            revision: self.revision,
        }
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn inherit_save_target(&mut self, saved: &Self) {
        self.path.clone_from(&saved.path);
        self.original_metadata = saved.original_metadata;
    }
    fn conflict(&self, observed: Option<Observed>) -> Option<SaveConflict> {
        let kind = match (self.original_metadata, observed) {
            (Some(_), None) => ExternalChange::Deleted,
            (None, Some(_)) => ExternalChange::Created,
            (Some(original), Some(current)) if original != current.version => {
                ExternalChange::Modified
            }
            _ => return None,
        };
        Some(SaveConflict { kind, observed })
    }

    pub fn external_change(&self) -> io::Result<Option<SaveConflict>> {
        Ok(self.conflict(Observed::at(&self.path)?))
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn has_utf8_bom(&self) -> bool {
        self.utf8_bom
    }
    pub(crate) fn read_into(&self, offset: usize, output: &mut [u8]) -> io::Result<()> {
        self.bytes_read
            .set(self.bytes_read.get() + output.len() as u64);
        let mut logical = 0;
        let mut written = 0;
        for piece in self.pieces.iter() {
            let end = logical + piece.len;
            if end > offset + written && written < output.len() {
                let within = (offset + written).saturating_sub(logical);
                let count = (piece.len - within).min(output.len() - written);
                let file = if piece.added {
                    &self.additions
                } else {
                    &self.source
                };
                file.read_exact_at(
                    &mut output[written..written + count],
                    piece.offset + within as u64,
                )?;
                written += count;
            }
            logical = end;
            if written == output.len() {
                return Ok(());
            }
        }
        if written == output.len() {
            Ok(())
        } else {
            Err(io::Error::from(io::ErrorKind::UnexpectedEof))
        }
    }
    pub fn byte(&self, offset: usize) -> io::Result<u8> {
        if offset >= self.len {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
        }
        let mut page = self.page.borrow_mut();
        if offset < page.start || offset >= page.start + page.bytes.len() {
            page.start = offset / PAGE_BYTES * PAGE_BYTES;
            let count = PAGE_BYTES.min(self.len - page.start);
            page.bytes.resize(count, 0);
            self.read_into(page.start, &mut page.bytes)?;
        }
        Ok(page.bytes[offset - page.start])
    }
    pub fn text(&self, range: Range<usize>) -> io::Result<String> {
        for (_, start, text) in self.utf8_pages.borrow().iter() {
            if range.start >= *start
                && range.end <= start + text.len()
                && let Some(text) = text.get(range.start - start..range.end - start)
            {
                return Ok(text.to_owned());
            }
        }
        let page = self.page.borrow();
        if range.start >= page.start && range.end <= page.start + page.bytes.len() {
            return std::str::from_utf8(
                &page.bytes[range.start - page.start..range.end - page.start],
            )
            .map(str::to_owned)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error));
        }
        drop(page);
        let mut bytes = vec![0; range.len()];
        self.read_into(range.start, &mut bytes)?;
        String::from_utf8(bytes)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "File is not UTF-8"))
    }
    fn utf8_chunk(&self, at: usize) -> io::Result<(usize, Rc<str>)> {
        let base = at.min(self.len.saturating_sub(1)) / PAGE_BYTES * PAGE_BYTES;
        if let Some((_, start, text)) = self
            .utf8_pages
            .borrow()
            .iter()
            .find(|(key, _, _)| *key == base)
        {
            return Ok((*start, Rc::clone(text)));
        }
        let mut start = base;
        while start > 0 && self.byte(start)? & 0xc0 == 0x80 {
            start -= 1;
        }
        let mut end = (base + PAGE_BYTES).min(self.len);
        while end < self.len && self.byte(end)? & 0xc0 == 0x80 {
            end += 1;
        }
        let text: Rc<str> = self.text(start..end)?.into();
        let mut pages = self.utf8_pages.borrow_mut();
        pages.push_back((base, start, Rc::clone(&text)));
        if pages.len() > 2 {
            pages.pop_front();
        }
        Ok((start, text))
    }
    pub fn boundary(&self, at: usize, forward: bool) -> io::Result<usize> {
        if (forward && at == self.len) || (!forward && at == 0) {
            return Ok(at);
        }
        if forward
            && self.byte(at)?.is_ascii()
            && self.byte(at)? != b'\r'
            && (at + 1 == self.len || self.byte(at + 1)?.is_ascii())
        {
            return Ok(at + 1);
        }
        if !forward
            && self.byte(at - 1)?.is_ascii()
            && self.byte(at - 1)? != b'\n'
            && (at == self.len || self.byte(at)?.is_ascii())
        {
            return Ok(at - 1);
        }
        let mut cursor = GraphemeCursor::new(at, self.len, true);
        let mut chunk = self.utf8_chunk(if forward { at } else { at - 1 })?;
        loop {
            let result = if forward {
                cursor.next_boundary(&chunk.1, chunk.0)
            } else {
                cursor.prev_boundary(&chunk.1, chunk.0)
            };
            match result {
                Ok(Some(value)) => return Ok(value),
                Ok(None) => return Ok(if forward { self.len } else { 0 }),
                Err(GraphemeIncomplete::NextChunk) => {
                    chunk = self.utf8_chunk(chunk.0 + chunk.1.len())?
                }
                Err(GraphemeIncomplete::PrevChunk) => chunk = self.utf8_chunk(chunk.0 - 1)?,
                Err(GraphemeIncomplete::PreContext(end)) => {
                    let (start, context) = self.utf8_chunk(end - 1)?;
                    cursor.provide_context(&context[..end - start], start);
                }
                Err(GraphemeIncomplete::InvalidOffset) => {
                    return Err(io::Error::other("Invalid grapheme offset"));
                }
            }
        }
    }
    /// Read at most `budget` bytes. A missing next offset means EOF or a long line.
    pub fn line_slice(&self, start: usize, budget: usize) -> io::Result<(String, Option<usize>)> {
        let mut end = start;
        let limit = (start.saturating_add(budget)).min(self.len);
        while end < limit && self.byte(end)? != b'\n' {
            end += 1;
        }
        let next = if end < self.len && self.byte(end)? == b'\n' {
            Some(end + 1)
        } else {
            None
        };
        while end > start && end < self.len && self.byte(end)? & 0xc0 == 0x80 {
            end -= 1;
        }
        let text_end = if next.is_some() && end > start && self.byte(end - 1)? == b'\r' {
            end - 1
        } else {
            end
        };
        Ok((self.text(start..text_end)?, next))
    }
    pub fn line_start(&self, at: usize) -> io::Result<usize> {
        let mut end = at.min(self.len);
        let mut buffer = [0; PAGE_BYTES];
        while end > 0 {
            let start = end.saturating_sub(buffer.len());
            let count = end - start;
            self.read_into(start, &mut buffer[..count])?;
            if let Some(index) = buffer[..count].iter().rposition(|byte| *byte == b'\n') {
                return Ok(start + index + 1);
            }
            end = start;
        }
        Ok(0)
    }
    pub fn count_line_breaks(&self, range: Range<usize>) -> io::Result<usize> {
        self.check_range(&range)?;
        let mut buffer = [0; PAGE_BYTES];
        let mut at = range.start;
        let mut count = 0;
        while at < range.end {
            let length = (range.end - at).min(buffer.len());
            self.read_into(at, &mut buffer[..length])?;
            count += buffer[..length]
                .iter()
                .filter(|byte| **byte == b'\n')
                .count();
            at += length;
        }
        Ok(count)
    }
    /// Advance totals in bounded chunks so opening a large file stays lazy.
    pub fn line_columns(&self, start: usize) -> io::Result<Option<usize>> {
        self.scan_line_columns(start, false)
    }
    fn scan_line_columns(&self, start: usize, advance: bool) -> io::Result<Option<usize>> {
        let (mut at, mut count) = match self.line_columns.get() {
            Some((cached, at, count, done)) if cached == start => {
                if done {
                    return Ok(Some(count));
                }
                if !advance {
                    return Ok(None);
                }
                (at, count)
            }
            _ => (start, 0),
        };
        let (text, next) = self.line_slice(at, 8192)?;
        let mut done = next.is_some() || at + text.len() == self.len;
        let mut end = if done {
            at + text.len()
        } else {
            self.boundary(at + text.len(), false)?.max(at)
        };
        // A single grapheme may exceed the chunk size. Finish that grapheme
        // using the document's existing streaming boundary reader to make progress.
        if !done && end == at {
            end = self.boundary(at, true)?;
            done = end == self.len || self.is_line_break(end)?;
        }
        count += self.count_columns(at..end)?;
        at = end;
        self.line_columns.set(Some((start, at, count, done)));
        Ok(done.then_some(count))
    }
    pub fn line_count(&self) -> io::Result<Option<usize>> {
        self.scan_line_count(false)
    }
    fn scan_line_count(&self, advance: bool) -> io::Result<Option<usize>> {
        let breaks = match self.line_breaks.get() {
            Some(count) => count,
            None => {
                let (at, count) = self.line_scan.get();
                if at > 0 && !advance {
                    return Ok(None);
                }
                let end = at.saturating_add(8192).min(self.len);
                let count = count + self.count_line_breaks(at..end)?;
                self.line_scan.set((end, count));
                if end < self.len {
                    return Ok(None);
                }
                self.line_breaks.set(Some(count));
                count
            }
        };
        Ok(Some(
            1 + breaks - self.count_line_breaks(self.editable_end()?..self.len)?,
        ))
    }
    pub fn advance_totals(&self, start: usize) -> io::Result<bool> {
        let had_lines = self.line_breaks.get().is_some();
        let had_columns = self
            .line_columns
            .get()
            .is_some_and(|(cached, _, _, done)| cached == start && done);
        let lines = self.scan_line_count(true)?.is_some();
        let columns = self.scan_line_columns(start, true)?.is_some();
        Ok((!had_lines && lines) || (!had_columns && columns))
    }
    pub fn totals_pending(&self) -> bool {
        self.line_breaks.get().is_none()
            || self.line_columns.get().is_none_or(|(_, _, _, done)| !done)
    }
    pub fn line_end(&self, at: usize) -> io::Result<usize> {
        let mut end = at;
        while end < self.len && self.byte(end)? != b'\n' {
            end += 1;
        }
        if end < self.len && end > at && self.byte(end - 1)? == b'\r' {
            end -= 1;
        }
        Ok(end)
    }
    pub fn next_line(&self, start: usize) -> io::Result<Option<usize>> {
        let end = self.line_end(start)?;
        let next = if end < self.len && self.byte(end)? == b'\r' {
            end + 2
        } else {
            end + 1
        };
        Ok((next <= self.editable_end()?).then_some(next))
    }
    pub fn editable_end(&self) -> io::Result<usize> {
        Ok(self.len.saturating_sub(self.trailing_bytes))
    }

    pub fn is_line_break(&self, at: usize) -> io::Result<bool> {
        Ok(at < self.len
            && (self.byte(at)? == b'\n'
                || (self.byte(at)? == b'\r' && at + 1 < self.len && self.byte(at + 1)? == b'\n')))
    }
    pub fn at_column(&self, start: usize, col: usize) -> io::Result<(usize, usize)> {
        let mut at = start;
        let mut actual = 0;
        while actual < col && at < self.len && !self.is_line_break(at)? {
            at = self.boundary(at, true)?;
            actual += 1;
        }
        Ok((at, actual))
    }
    pub fn count_columns(&self, range: Range<usize>) -> io::Result<usize> {
        let mut probe = range.start;
        let mut buffer = [0; PAGE_BYTES];
        while probe < range.end {
            let count = (range.end - probe).min(buffer.len());
            self.read_into(probe, &mut buffer[..count])?;
            if !buffer[..count].is_ascii() {
                break;
            }
            probe += count;
        }
        if probe == range.end {
            return Ok(range.len());
        }
        let mut at = range.start;
        let mut count = 0;
        while at < range.end {
            at = self.boundary(at, true)?;
            count += 1;
        }
        Ok(count)
    }
    pub fn word_grapheme(&self, range: Range<usize>) -> io::Result<bool> {
        if range.is_empty() {
            return Ok(false);
        }
        let mut at = range.start;
        while at < range.end {
            let first = self.byte(at)?;
            let width = if first < 0x80 {
                1
            } else if first < 0xe0 {
                2
            } else if first < 0xf0 {
                3
            } else {
                4
            };
            let mut bytes = [0; 4];
            for (index, byte) in bytes[..width].iter_mut().enumerate() {
                *byte = self.byte(at + index)?;
            }
            let text = std::str::from_utf8(&bytes[..width])
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "File is not UTF-8"))?;
            let ch = text.chars().next().unwrap();
            if !ch.is_alphanumeric() && ch != '_' {
                return Ok(false);
            }
            at += width;
        }
        Ok(true)
    }
    pub fn ranges_equal(&self, left: Range<usize>, right: Range<usize>) -> io::Result<bool> {
        if left.len() != right.len() {
            return Ok(false);
        }
        let mut first = [0; PAGE_BYTES];
        let mut second = [0; PAGE_BYTES];
        let mut offset = 0;
        while offset < left.len() {
            let count = (left.len() - offset).min(PAGE_BYTES);
            self.read_into(left.start + offset, &mut first[..count])?;
            self.read_into(right.start + offset, &mut second[..count])?;
            if first[..count] != second[..count] {
                return Ok(false);
            }
            offset += count;
        }
        Ok(true)
    }
    pub fn matches_file(&self, range: Range<usize>, file: &File, start: usize) -> io::Result<bool> {
        let mut first = [0; PAGE_BYTES];
        let mut second = [0; PAGE_BYTES];
        let mut offset = 0;
        while offset < range.len() {
            let count = (range.len() - offset).min(PAGE_BYTES);
            self.read_into(range.start + offset, &mut first[..count])?;
            file.read_exact_at(&mut second[..count], (start + offset) as u64)?;
            if first[..count] != second[..count] {
                return Ok(false);
            }
            offset += count;
        }
        Ok(true)
    }
    pub fn copy_to(&self, range: Range<usize>, output: &mut File) -> io::Result<()> {
        let mut buffer = [0; PAGE_BYTES];
        let mut offset = range.start;
        while offset < range.end {
            let count = (range.end - offset).min(buffer.len());
            self.read_into(offset, &mut buffer[..count])?;
            output.write_all(&buffer[..count])?;
            offset += count;
        }
        Ok(())
    }
    // Left affinity at the insertion point. Positions inside removed text
    // collapse to its start, while the suffix follows the new text.
    pub(crate) fn map_mark(mark: usize, range: Range<usize>, inserted: usize) -> usize {
        if mark <= range.start {
            mark
        } else if mark < range.end {
            range.start
        } else {
            mark - range.len() + inserted
        }
    }

    pub fn replace(&mut self, range: Range<usize>, text: &[u8]) -> io::Result<()> {
        self.check_range(&range)?;
        self.added_len = self.additions.metadata()?.len();
        self.additions.write_all_at(text, self.added_len)?;
        self.splice(range, text.len())
    }
    pub fn replace_file(&mut self, range: Range<usize>, input: &File) -> io::Result<()> {
        self.check_range(&range)?;
        let len = usize::try_from(input.metadata()?.len())
            .map_err(|_| io::Error::other("Clipboard is too large"))?;
        let mut buffer = [0; PAGE_BYTES];
        self.added_len = self.additions.metadata()?.len();
        let mut offset = 0;
        while offset < len {
            let count = (len - offset).min(buffer.len());
            input.read_exact_at(&mut buffer[..count], offset as u64)?;
            self.additions
                .write_all_at(&buffer[..count], self.added_len + offset as u64)?;
            offset += count;
        }
        self.splice(range, len)
    }
    /// Replace the complete document by adopting a staged scratch file without
    /// copying it into the additions file. Existing snapshots retain the old
    /// backing files through their shared handles.
    pub fn replace_all_file(&mut self, input: &File) -> io::Result<()> {
        let len = usize::try_from(input.metadata()?.len())
            .map_err(|_| io::Error::other("Replacement is too large"))?;
        let mut tail = [0; 2];
        let tail_len = len.min(2);
        if tail_len > 0 {
            input.read_exact_at(&mut tail[2 - tail_len..], (len - tail_len) as u64)?;
        }
        let source = Rc::new(input.try_clone()?);
        let additions = Rc::new(scratch()?);
        self.line_columns.set(None);
        self.line_scan.set((0, 0));
        self.line_breaks.set(None);
        self.source = source;
        self.additions = additions;
        self.added_len = 0;
        self.pieces = Rc::new(if len == 0 {
            Vec::new()
        } else {
            vec![Piece {
                added: false,
                offset: 0,
                len,
            }]
        });
        self.len = len;
        self.trailing_bytes = if len > 0 && tail[1] == b'\n' {
            if len > 1 && tail[0] == b'\r' { 2 } else { 1 }
        } else {
            0
        };
        self.page = RefCell::new(Page::default());
        self.utf8_pages.get_mut().clear();
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }
    fn check_range(&self, range: &Range<usize>) -> io::Result<()> {
        if range.start > range.end || range.end > self.len {
            Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Edit range is outside the document",
            ))
        } else {
            Ok(())
        }
    }
    fn splice(&mut self, range: Range<usize>, inserted: usize) -> io::Result<()> {
        let line_breaks = if let Some(count) = self.line_breaks.get() {
            let removed = self.count_line_breaks(range.clone())?;
            let mut added = 0;
            let mut buffer = [0; PAGE_BYTES];
            let mut offset = 0;
            while offset < inserted {
                let length = (inserted - offset).min(buffer.len());
                self.additions
                    .read_exact_at(&mut buffer[..length], self.added_len + offset as u64)?;
                added += buffer[..length]
                    .iter()
                    .filter(|byte| **byte == b'\n')
                    .count();
                offset += length;
            }
            Some(count - removed + added)
        } else {
            None
        };
        let mut result = Vec::with_capacity(self.pieces.len() + 2);
        let mut logical = 0;
        for piece in self.pieces.iter() {
            let end = logical + piece.len;
            if logical < range.start {
                let len = piece.len.min(range.start - logical);
                result.push(Piece { len, ..*piece });
            }
            if end > range.end {
                // Insert once, just before the first suffix piece.
                if logical <= range.end && inserted > 0 {
                    result.push(Piece {
                        added: true,
                        offset: self.added_len,
                        len: inserted,
                    });
                }
                let within = range.end.saturating_sub(logical);
                result.push(Piece {
                    offset: piece.offset + within as u64,
                    len: piece.len - within,
                    ..*piece
                });
            }
            logical = end;
        }
        if range.end == self.len && inserted > 0 {
            result.push(Piece {
                added: true,
                offset: self.added_len,
                len: inserted,
            });
        }
        self.line_columns.set(None);
        self.line_scan.set((0, 0));
        self.line_breaks.set(line_breaks);
        if let Some(mark) = self.mark {
            self.mark = Some(Self::map_mark(mark, range.clone(), inserted));
        }
        // Only the original trailing newline is outside the editable range.
        // Once touched (e.g. by select-all), its old width can split a UTF-8 character.
        if range.end > self.len - self.trailing_bytes {
            self.trailing_bytes = 0;
        }
        self.len = self.len - range.len() + inserted;
        self.added_len += inserted as u64;
        let mut pieces: Vec<Piece> = Vec::with_capacity(result.len());
        for piece in result {
            if let Some(last) = pieces.last_mut()
                && last.added == piece.added
                && last.offset + last.len as u64 == piece.offset
            {
                last.len += piece.len;
            } else {
                pieces.push(piece);
            }
        }
        self.pieces = Rc::new(pieces);
        self.page.borrow_mut().bytes.clear();
        self.utf8_pages.borrow_mut().clear();
        if self.pieces.len() > MAX_PIECES {
            self.compact()?;
        }
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }
    fn compact(&mut self) -> io::Result<()> {
        let mut file = scratch()?;
        let additions = scratch()?;
        self.copy_to(0..self.len, &mut file)?;
        self.source = Rc::new(file);
        self.additions = Rc::new(additions);
        self.added_len = 0;
        self.pieces = Rc::new(if self.len == 0 {
            vec![]
        } else {
            vec![Piece {
                added: false,
                offset: 0,
                len: self.len,
            }]
        });
        Ok(())
    }
    pub fn save(&mut self) -> io::Result<()> {
        let observed = Observed::at(&self.path)?;
        if self.conflict(observed).is_some() {
            return Err(save::changed());
        }
        self.save_inner(self.path.clone(), observed)
    }

    pub fn save_confirmed(&mut self, conflict: SaveConflict) -> io::Result<()> {
        self.save_inner(self.path.clone(), conflict.observed)
    }
    pub fn save_emergency(&self, path: &Path) -> io::Result<PathBuf> {
        let file_name = path
            .file_name()
            .ok_or_else(|| io::Error::other("Emergency save path has no filename"))?;
        let mut emergency_name = file_name.to_os_string();
        emergency_name.push(".save");
        let directory = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut suffix = 0_u64;
        loop {
            let candidate_name = if suffix == 0 {
                emergency_name.clone()
            } else {
                let mut name = emergency_name.clone();
                name.push(format!(".{suffix}"));
                name
            };
            let candidate = directory.join(candidate_name);
            let mut output = match platform::create_private(&candidate) {
                Ok(output) => output,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    suffix = suffix
                        .checked_add(1)
                        .ok_or_else(|| io::Error::other("Emergency save names are exhausted"))?;
                    continue;
                }
                Err(error) => return Err(error),
            };
            let result = (|| {
                if self.utf8_bom {
                    output.write_all(&[0xEF, 0xBB, 0xBF])?;
                }
                self.copy_to(0..self.len, &mut output)?;
                output.sync_all()
            })();
            if let Err(error) = result {
                #[cfg(windows)]
                let _ = platform::discard(&output);
                #[cfg(unix)]
                {
                    drop(output);
                    let _ = fs::remove_file(&candidate);
                }
                return Err(error);
            }
            return Ok(candidate);
        }
    }
    fn save_inner(&mut self, path: PathBuf, expected: Option<Observed>) -> io::Result<()> {
        let target = expected
            .map(|observed| Target::open(&path, observed))
            .transpose()?;
        let directory = path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let additions = scratch()?;
        let (mut file, mut staging) = Staging::new(directory, &path, target.is_some())?;
        if self.utf8_bom {
            file.write_all(&[0xEF, 0xBB, 0xBF])?;
        }
        #[cfg(all(windows, test))]
        if save::ntfs_tests::FAIL_WRITE.take() {
            self.copy_to(0..1, &mut file)?;
            file = save::ntfs_tests::read_only_stage(&file);
        }
        self.copy_to(0..self.len, &mut file)?;
        #[cfg(unix)]
        let version = {
            if let Some(target) = &target {
                target.prepare(&file)?;
            }
            file.sync_all()?;
            let version = FileVersion::of(&file.metadata()?);
            staging.publish(target.as_ref(), &path)?;
            version
        };
        #[cfg(windows)]
        let (version, file) = {
            use std::io::Seek;
            #[cfg(test)]
            if save::ntfs_tests::FAIL_SYNC.take() {
                file = save::ntfs_tests::read_only_stage(&file);
            }
            file.sync_all()?;
            // The publication guard excludes readers. Keep the exact saved
            // bytes independently so no reopen can fail after publication.
            let mut snapshot = scratch()?;
            file.rewind()?;
            if io::copy(&mut file, &mut snapshot)? != file.metadata()?.len() {
                return Err(io::Error::other("Incomplete Windows save snapshot"));
            }
            drop(file);
            (staging.publish(target.as_ref(), &path)?, snapshot)
        };
        #[cfg(test)]
        if let Some(after_publish) = AFTER_SAVE_PUBLISH.take() {
            after_publish(&path);
        }
        self.path = path;
        self.source = Rc::new(file);
        self.additions = Rc::new(additions);
        self.added_len = 0;
        self.pieces = Rc::new(if self.len == 0 {
            vec![]
        } else {
            vec![Piece {
                added: false,
                offset: if self.utf8_bom { 3 } else { 0 },
                len: self.len,
            }]
        });
        self.original_metadata = Some(version);
        Ok(())
    }
    pub fn save_as_new(&mut self, path: &Path) -> io::Result<&Path> {
        // Path::file_name normalizes a trailing slash or "/." away.
        let input = path.as_os_str().as_encoded_bytes();
        #[cfg(windows)]
        if input.ends_with(b"\\") || input.ends_with(b"\\.") {
            return Err(io::Error::other("Save As path has no filename"));
        }
        let name = path
            .file_name()
            .filter(|_| !input.ends_with(b"/") && !input.ends_with(b"/."))
            .ok_or_else(|| io::Error::other("Save As path has no filename"))?;
        let directory = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        #[cfg(windows)]
        platform::local_path(path)?;
        let path = directory.canonicalize()?.join(name);
        match fs::symlink_metadata(&path) {
            Ok(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "Destination file already exists",
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        self.save_inner(path, None)?;
        Ok(&self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use crate::platform::{PRIVATE_FILE_MODE, named_scratch};
    #[cfg(unix)]
    use std::{fs::OpenOptions, os::unix::fs::PermissionsExt};

    #[test]
    fn only_a_single_default_ntfs_stream_can_be_replaced() {
        let mut info = vec![0u8; 24];
        let name: Vec<_> = "::$DATA"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        info[4..8].copy_from_slice(&(name.len() as u32).to_le_bytes());
        info.extend(name);
        assert!(only_unnamed_stream(&info));
        for end in 0..info.len() {
            assert!(!only_unnamed_stream(&info[..end]));
        }
        for index in [0, 4, 24, 37] {
            let mut bad = info.clone();
            bad[index] ^= 1;
            assert!(!only_unnamed_stream(&bad));
        }
    }

    #[test]
    fn failed_bom_read_is_not_interpreted_as_plain_utf8() -> io::Result<()> {
        let mut file = scratch()?;
        file.write_all(b"\xef\xbb\xbf")?;
        let observed_len = file.metadata()?.len() as usize;
        file.set_len(2)?;
        assert_eq!(
            detect_utf8_bom(&file, observed_len).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
        assert!(!detect_utf8_bom(&file, 2)?);
        Ok(())
    }

    #[test]
    fn positioned_io_preserves_shared_cursor() -> io::Result<()> {
        use std::io::Seek;
        let mut file = scratch()?;
        file.write_all(b"abcdef")?;
        let other = file.try_clone()?;
        other.write_all_at(b"XY", 2)?;
        assert_eq!(file.stream_position()?, 6);
        let mut bytes = [0; 3];
        other.read_exact_at(&mut bytes, 1)?;
        assert_eq!(&bytes, b"bXY");
        assert_eq!(file.stream_position()?, 6);
        other.write_all_at(&[], 12)?;
        other.read_exact_at(&mut [], 12)?;
        assert_eq!(
            other.read_exact_at(&mut bytes, 5).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
        assert_eq!(file.stream_position()?, 6);
        file.write_all(b"!")?;
        file.rewind()?;
        let mut result = Vec::new();
        file.read_to_end(&mut result)?;
        assert_eq!(result, b"abXYef!");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn scratch_is_private_and_independent() -> io::Result<()> {
        use std::os::unix::fs::MetadataExt;
        let mut first = scratch()?;
        let second = scratch()?;
        let metadata = first.metadata()?;
        assert_eq!(metadata.mode() & 0o077, 0);
        assert_eq!(metadata.nlink(), 0);
        first.write_all(b"private")?;
        let copy = first.try_clone()?;
        drop(first);
        let mut bytes = [0; 7];
        copy.read_exact_at(&mut bytes, 0)?;
        assert_eq!(&bytes, b"private");
        assert_eq!(second.metadata()?.len(), 0);
        Ok(())
    }

    struct Fixture(PathBuf);
    impl Fixture {
        fn new(bytes: &[u8]) -> Self {
            #[cfg(windows)]
            let (mut file, path) =
                platform::named_stage(&std::env::temp_dir(), Path::new("fixture")).unwrap();
            #[cfg(unix)]
            let (mut file, path) =
                named_scratch(&std::env::temp_dir(), None, PRIVATE_FILE_MODE).unwrap();
            file.write_all(bytes).unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    #[test]
    fn streamed_document_accepts_input_up_to_and_including_the_limit() {
        let path = Path::new("stream.txt");
        for size in [STDIN_LIMIT_BYTES - 1, STDIN_LIMIT_BYTES] {
            let mut reader = io::repeat(b'x').take(size);
            let document = Document::read_from(&mut reader, path).unwrap();
            let end = size as usize;
            assert_eq!(document.len(), end);
            assert_eq!(document.byte(end - 1).unwrap(), b'x');
        }
    }

    #[test]
    fn streamed_document_propagates_read_errors_at_and_below_the_limit() {
        #[cfg(unix)]
        const READ_ERROR: i32 = libc::EIO;
        #[cfg(windows)]
        const READ_ERROR: i32 = windows_sys::Win32::Foundation::ERROR_READ_FAULT as i32;
        struct ReadError;
        impl Read for ReadError {
            fn read(&mut self, _buffer: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::from_raw_os_error(READ_ERROR))
            }
        }

        let path = Path::new("stream.txt");
        for size in [1, STDIN_LIMIT_BYTES] {
            let mut reader = io::repeat(b'x').take(size).chain(ReadError);
            let error = Document::read_from(&mut reader, path).err().unwrap();
            assert_eq!(error.raw_os_error(), Some(READ_ERROR));
        }
    }

    #[test]
    fn source_tail_detection_excludes_bom_from_editable_text() {
        for (body, editable_end, lines, next_line) in [
            ("", 0, 1, None),
            ("x", 1, 1, None),
            ("ab", 2, 1, None),
            ("abc", 3, 1, None),
            ("\n", 0, 1, None),
            ("\r\n", 0, 1, None),
            ("x\n", 1, 1, None),
            ("x\r\n", 1, 1, None),
            ("\nabc", 4, 2, Some(1)),
            ("\r\nabc", 5, 2, Some(2)),
            ("a\nb\n", 3, 2, Some(2)),
            ("a\r\nb\r\n", 4, 2, Some(3)),
        ] {
            for has_bom in [false, true] {
                let mut bytes = Vec::new();
                if has_bom {
                    bytes.extend_from_slice(b"\xef\xbb\xbf");
                }
                bytes.extend_from_slice(body.as_bytes());
                let fixture = Fixture::new(&bytes);
                for streamed in [false, true] {
                    let context = format!("body={body:?}, bom={has_bom}, streamed={streamed}");
                    let mut document = if streamed {
                        Document::read_from(&mut bytes.as_slice(), &fixture.0).unwrap()
                    } else {
                        Document::open(&fixture.0).unwrap()
                    };
                    assert_eq!(document.has_utf8_bom(), has_bom, "{context}");
                    assert_eq!(document.len(), body.len(), "{context}");
                    assert_eq!(document.text(0..document.len()).unwrap(), body, "{context}");
                    assert_eq!(document.editable_end().unwrap(), editable_end, "{context}");
                    assert_eq!(document.next_line(0).unwrap(), next_line, "{context}");
                    assert_eq!(document.line_count().unwrap(), Some(lines), "{context}");

                    document.replace(editable_end..editable_end, b"!").unwrap();
                    let expected = format!("{}!{}", &body[..editable_end], &body[editable_end..]);
                    assert_eq!(
                        document.text(0..document.len()).unwrap(),
                        expected,
                        "{context}"
                    );
                    assert_eq!(
                        document.editable_end().unwrap(),
                        editable_end + 1,
                        "{context}"
                    );
                }
            }
        }
    }

    #[test]
    fn column_totals_make_progress_past_a_grapheme_larger_than_the_chunk() {
        let source = format!("e{}x\nlast", "\u{301}".repeat(5000));
        let fixture = Fixture::new(source.as_bytes());
        let document = Document::open(&fixture.0).unwrap();
        assert_eq!(document.line_columns(0).unwrap(), None);
        assert!(document.advance_totals(0).unwrap());
        assert_eq!(document.line_columns(0).unwrap(), Some(2));
    }

    #[test]
    fn totals_progress_with_bounded_reads_and_preserve_grapheme_boundaries() {
        let source = format!("{}e\u{301}日本\t\nlast", "x".repeat(8190));
        let fixture = Fixture::new(source.as_bytes());
        let document = Document::open(&fixture.0).unwrap();
        assert_eq!(document.line_count().unwrap(), None);
        assert_eq!(document.line_columns(0).unwrap(), None);
        assert!(document.totals_pending());
        assert!(document.advance_totals(0).unwrap());
        assert_eq!(document.line_count().unwrap(), Some(2));
        assert_eq!(document.line_columns(0).unwrap(), Some(8194));
        assert!(!document.totals_pending());
        document.bytes_read.set(0);
        assert_eq!(document.line_count().unwrap(), Some(2));
        assert_eq!(document.line_columns(0).unwrap(), Some(8194));
        assert!(document.bytes_read.get() <= 2);
    }

    #[test]
    fn line_totals_follow_edits_snapshots_and_file_replacement() {
        for (source, expected) in [("", 1), ("a", 1), ("a\n", 1), ("a\r\nb\r\n", 2)] {
            let fixture = Fixture::new(source.as_bytes());
            let document = Document::open(&fixture.0).unwrap();
            assert_eq!(document.line_count().unwrap(), Some(expected));
        }
        let fixture = Fixture::new("a\n日本e\u{301}\t\n".as_bytes());
        let mut document = Document::open(&fixture.0).unwrap();
        assert_eq!(document.line_count().unwrap(), Some(2));
        assert_eq!(document.line_columns(2).unwrap(), Some(4));
        let snapshot = document.snapshot();
        document.replace(0..1, b"xx\ny").unwrap();
        assert_eq!(document.line_count().unwrap(), Some(3));
        assert_eq!(document.line_columns(0).unwrap(), Some(2));
        assert_eq!(snapshot.line_count().unwrap(), Some(2));
        document.replace(0..5, b"").unwrap();
        assert_eq!(document.line_count().unwrap(), Some(1));
        assert_eq!(document.line_columns(0).unwrap(), Some(4));
        let mut replacement = scratch().unwrap();
        replacement.write_all(b"x\ny\nz").unwrap();
        document.replace_all_file(&replacement).unwrap();
        assert_eq!(document.line_count().unwrap(), Some(3));
        assert_eq!(document.line_columns(0).unwrap(), Some(1));
    }

    #[test]
    fn streaming_save_preserves_unvisited_bytes_and_repeated_edits() {
        let mut expected = b"alpha\r\nbeta\r\n".repeat(100_000);
        expected.extend_from_slice(b"tail-marker\r\n");
        let fixture = Fixture::new(&expected);
        let mut document = Document::open(&fixture.0).unwrap();
        assert_eq!(document.bytes_read.get(), 2);
        let mut seed = 73_u64;
        for iteration in 0..600 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let start = seed as usize % 1000;
            let end = (start + iteration % 7).min(expected.len());
            let text = format!("[edit{iteration}]\n");
            document.replace(start..end, text.as_bytes()).unwrap();
            expected.splice(start..end, text.bytes());
        }
        document.save().unwrap();
        assert_eq!(fs::read(&fixture.0).unwrap(), expected);
        document.replace(0..0, b"second save\n").unwrap();
        expected.splice(0..0, b"second save\n".iter().copied());
        document.save().unwrap();
        assert_eq!(fs::read(&fixture.0).unwrap(), expected);
    }

    #[test]
    fn disk_clipboard_and_piece_compaction_keep_data_intact() {
        let fixture = Fixture::new(&vec![b'a'; MAX_PIECES * 3]);
        let mut document = Document::open(&fixture.0).unwrap();
        let mut expected = vec![b'a'; MAX_PIECES * 3];
        for offset in (0..MAX_PIECES * 3).step_by(3) {
            document.replace(offset..offset + 1, b"Z").unwrap();
            expected[offset] = b'Z';
            assert!(document.pieces.len() <= MAX_PIECES);
        }
        let mut clipboard = scratch().unwrap();
        document.copy_to(10..8000, &mut clipboard).unwrap();
        document.replace_file(20..30, &clipboard).unwrap();
        let copied = expected[10..8000].to_vec();
        expected.splice(20..30, copied);
        document.save().unwrap();
        assert_eq!(fs::read(&fixture.0).unwrap(), expected);
    }

    #[test]
    fn graphemes_cross_pages_and_pieces_in_both_directions() {
        let mut content = "a".repeat(PAGE_BYTES - 2);
        content.push_str("👩🏽‍💻e\u{301}🇯🇵\r\n");
        content.push_str(&"日".repeat(PAGE_BYTES));
        let fixture = Fixture::new(content.as_bytes());
        let mut document = Document::open(&fixture.0).unwrap();
        document
            .replace(PAGE_BYTES - 2..PAGE_BYTES - 2, "🇫🇷".as_bytes())
            .unwrap();
        content.insert_str(PAGE_BYTES - 2, "🇫🇷");
        use unicode_segmentation::UnicodeSegmentation;
        let boundaries: Vec<usize> = content
            .grapheme_indices(true)
            .map(|(at, _)| at)
            .chain(std::iter::once(content.len()))
            .collect();
        for pair in boundaries.windows(2) {
            assert_eq!(document.boundary(pair[0], true).unwrap(), pair[1]);
            assert_eq!(document.boundary(pair[1], false).unwrap(), pair[0]);
        }
    }

    #[test]
    fn cached_unicode_pages_follow_edits_and_cross_page_context() {
        let prefix = "a".repeat(PAGE_BYTES - 2);
        let fixture = Fixture::new(format!("{prefix}日e\u{301}🇯🇵\n").as_bytes());
        let mut document = Document::open(&fixture.0).unwrap();
        let start = prefix.len();
        assert_eq!(document.boundary(start, true).unwrap(), start + "日".len());
        assert!(!document.utf8_pages.borrow().is_empty());
        document
            .replace(start..start + "日".len(), "👩‍💻".as_bytes())
            .unwrap();
        assert!(document.utf8_pages.borrow().is_empty());
        let end = start + "👩‍💻".len();
        assert_eq!(document.boundary(start, true).unwrap(), end);
        assert_eq!(document.boundary(end, false).unwrap(), start);
        assert_eq!(document.text(start..end).unwrap(), "👩‍💻");
        document.replace(start..end, b"x").unwrap();
        assert_eq!(document.boundary(start, true).unwrap(), start + 1);
        assert_eq!(document.text(start..start + 1).unwrap(), "x");

        let fixture = Fixture::new("🇯🇵".repeat(PAGE_BYTES / 8 * 4).as_bytes());
        let document = Document::open(&fixture.0).unwrap();
        for start in [PAGE_BYTES - 8, PAGE_BYTES, PAGE_BYTES + 8, PAGE_BYTES * 3] {
            assert_eq!(document.boundary(start, true).unwrap(), start + 8);
            assert_eq!(document.boundary(start + 8, false).unwrap(), start);
            assert!(document.utf8_pages.borrow().len() <= 2);
        }
    }
    #[test]
    fn new_final_empty_line_remains_editable() {
        let fixture = Fixture::new(b"a");
        let mut document = Document::open(&fixture.0).unwrap();
        document.replace(1..1, b"\r\n").unwrap();
        assert_eq!(document.editable_end().unwrap(), 3);
        assert_eq!(document.next_line(0).unwrap(), Some(3));
    }

    #[test]
    fn external_change_cancels_save_without_overwriting_it() {
        let fixture = Fixture::new(b"original");
        let mut document = Document::open(&fixture.0).unwrap();
        document.replace(0..0, b"edit").unwrap();
        fs::write(&fixture.0, b"external content").unwrap();
        assert!(document.save().is_err());
        assert_eq!(fs::read(&fixture.0).unwrap(), b"external content");
    }

    #[cfg(unix)]
    #[test]
    fn save_checks_write_access_to_an_existing_file_before_replacement() {
        let fixture = Fixture::new(b"original");
        let mut document = Document::open(&fixture.0).unwrap();
        document.replace(0..0, b"edited ").unwrap();
        fs::set_permissions(&fixture.0, fs::Permissions::from_mode(0o444)).unwrap();
        let can_open_for_write = OpenOptions::new().write(true).open(&fixture.0).is_ok();

        let result = document.save();
        if can_open_for_write {
            result.unwrap();
            assert_eq!(fs::read(&fixture.0).unwrap(), b"edited original");
        } else {
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
            assert_eq!(fs::read(&fixture.0).unwrap(), b"original");
        }
    }

    #[test]
    fn save_as_new_does_not_replace_an_existing_destination() {
        let fixture = Fixture::new(b"source");
        let destination = fixture.0.with_extension("copy");
        fs::write(&destination, b"keep existing").unwrap();
        let mut document = Document::open(&fixture.0).unwrap();
        document.replace(0..0, b"edited ").unwrap();
        assert!(document.save_as_new(&destination).is_err());
        assert_eq!(fs::read(&destination).unwrap(), b"keep existing");
        assert_eq!(document.path, fs::canonicalize(&fixture.0).unwrap());
    }

    #[test]
    fn save_as_new_rejects_paths_ending_in_directory_syntax() {
        let fixture = Fixture::new(b"source");
        let destination = fixture.0.with_extension("draft");
        let mut document = Document::open(&fixture.0).unwrap();
        document.replace(0..0, b"edited ").unwrap();
        for suffix in ["/", "/."] {
            let mut input = destination.as_os_str().to_owned();
            input.push(suffix);
            assert!(document.save_as_new(Path::new(&input)).is_err());
            assert!(!destination.exists());
            assert_eq!(document.path, fs::canonicalize(&fixture.0).unwrap());
            assert_eq!(document.text(0..document.len()).unwrap(), "edited source");
        }
    }

    #[cfg(unix)]
    #[test]
    fn refusal_of_privileged_modes_preserves_original_and_allows_save_as() {
        for bits in [0o4755, 0o2755, 0o6755] {
            let fixture = Fixture::new(b"original");
            fs::set_permissions(&fixture.0, fs::Permissions::from_mode(bits)).unwrap();
            let mut doc = Document::open(&fixture.0).unwrap();
            doc.replace(0..0, b"edit ").unwrap();
            let before = fs::metadata(&fixture.0).unwrap();
            assert!(doc.save().unwrap_err().to_string().contains("set-user-ID"));
            let after = fs::metadata(&fixture.0).unwrap();
            use std::os::unix::fs::MetadataExt;
            assert_eq!((before.ino(), before.mode()), (after.ino(), after.mode()));
            assert_eq!(after.mode() & 0o7777, bits);
            assert_eq!(fs::read(&fixture.0).unwrap(), b"original");

            let other = fixture.0.with_extension("unprivileged");
            doc.save_as_new(&other).unwrap();
            assert_eq!(fs::read(&other).unwrap(), b"edit original");
            assert_eq!(fs::metadata(&other).unwrap().mode() & 0o6000, 0);
            fs::remove_file(other).unwrap();
        }
    }

    #[cfg(unix)]
    #[test]
    fn publication_rechecks_changes_to_the_opened_file_and_protects_new_names() {
        let fixture = Fixture::new(b"before");
        let competing = Fixture::new(b"competing");
        let observed = Observed::at(&fixture.0).unwrap().unwrap();
        let target = Target::open(&fixture.0, observed).unwrap();
        let (candidate, mut stage) =
            Staging::new(fixture.0.parent().unwrap(), &fixture.0, true).unwrap();
        target.prepare(&candidate).unwrap();
        let mode = fs::metadata(&fixture.0).unwrap().permissions().mode() ^ 0o100;
        fs::set_permissions(&fixture.0, fs::Permissions::from_mode(mode)).unwrap();
        assert!(target.publish(&stage.path, &fixture.0).is_err());
        assert_eq!(fs::read(&fixture.0).unwrap(), b"before");
        assert_eq!(fs::metadata(&fixture.0).unwrap().permissions().mode(), mode);
        assert_eq!(
            stage.publish(None, &competing.0).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(&competing.0).unwrap(), b"competing");
        let staged_path = stage.path.clone();
        drop(stage);
        assert!(!staged_path.exists());
    }

    #[cfg(unix)]
    #[test]
    fn ctime_only_metadata_updates_do_not_cancel_save() {
        use std::os::unix::fs::MetadataExt;
        let bump_ctime = |path: &Path| {
            let before = fs::symlink_metadata(path).unwrap();
            let before_ctime = (before.ctime(), before.ctime_nsec());
            let mode = before.permissions().mode() & 0o7777;
            for _ in 0..100 {
                std::thread::sleep(std::time::Duration::from_millis(1));
                fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
                let after = fs::symlink_metadata(path).unwrap();
                if (after.ctime(), after.ctime_nsec()) != before_ctime {
                    assert_eq!(FileVersion::of(&after), FileVersion::of(&before));
                    return;
                }
            }
            panic!("ctime did not advance after updating metadata");
        };

        let fixture = Fixture::new(b"before");
        let observed = Observed::at(&fixture.0).unwrap().unwrap();
        bump_ctime(&fixture.0);
        let target = Target::open(&fixture.0, observed).unwrap();
        let (mut candidate, mut stage) =
            Staging::new(fixture.0.parent().unwrap(), &fixture.0, true).unwrap();
        candidate.write_all(b"after").unwrap();
        target.prepare(&candidate).unwrap();
        candidate.sync_all().unwrap();
        bump_ctime(&fixture.0);
        stage.publish(Some(&target), &fixture.0).unwrap();
        assert_eq!(fs::read(&fixture.0).unwrap(), b"after");
    }

    #[cfg(unix)]
    #[test]
    fn confirmed_overwrite_and_recreation_reject_substituted_files_and_symlinks() {
        use std::os::unix::fs::symlink;
        let fixture = Fixture::new(b"source");
        let alias = fixture.0.with_extension("symlink");
        symlink(&fixture.0, &alias).unwrap();
        let mut doc = Document::open(&alias).unwrap();
        assert_eq!(doc.path, fs::canonicalize(&fixture.0).unwrap());
        doc.replace(0..0, b"edited ").unwrap();

        let outside = Fixture::new(b"outside");
        fs::rename(&outside.0, &fixture.0).unwrap();
        let shown = doc.external_change().unwrap().unwrap();
        let substitute = Fixture::new(b"another");
        let stamp = fs::metadata(&fixture.0).unwrap().modified().unwrap();
        File::open(&substitute.0)
            .unwrap()
            .set_modified(stamp)
            .unwrap();
        fs::rename(&substitute.0, &fixture.0).unwrap();
        assert!(doc.save_confirmed(shown).is_err());
        assert_eq!(fs::read(&fixture.0).unwrap(), b"another");

        fs::remove_file(&fixture.0).unwrap();
        let deleted = doc.external_change().unwrap().unwrap();
        symlink("missing", &fixture.0).unwrap();
        assert!(doc.save_confirmed(deleted).is_err());
        assert_eq!(fs::read_link(&fixture.0).unwrap(), Path::new("missing"));
        fs::remove_file(alias).unwrap();
    }

    #[test]
    fn external_change_classifies_modified_deleted_and_created_files() {
        let fixture = Fixture::new(b"source");
        let document = Document::open(&fixture.0).unwrap();
        assert_eq!(document.external_change().unwrap(), None);
        fs::write(&fixture.0, b"modified outside Nana").unwrap();
        assert_eq!(
            document
                .external_change()
                .unwrap()
                .map(|conflict| conflict.kind),
            Some(ExternalChange::Modified)
        );
        #[cfg(unix)]
        fs::remove_file(&fixture.0).unwrap();
        #[cfg(windows)]
        let _moved = {
            let moved = Fixture(fixture.0.with_extension("moved"));
            fs::rename(&fixture.0, &moved.0).unwrap();
            moved
        };
        assert_eq!(
            document
                .external_change()
                .unwrap()
                .map(|conflict| conflict.kind),
            Some(ExternalChange::Deleted)
        );

        let missing = fixture.0.with_extension("new");
        let document = Document::open(&missing).unwrap();
        fs::write(&missing, b"created outside Nana").unwrap();
        assert_eq!(
            document
                .external_change()
                .unwrap()
                .map(|conflict| conflict.kind),
            Some(ExternalChange::Created)
        );
    }
}
