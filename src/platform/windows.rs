//! Windows file operations and redirected input.
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
};

#[cfg(windows)]
pub(crate) fn unbuffered_stdin() -> io::Result<File> {
    use std::os::windows::io::AsHandle;
    Ok(File::from(io::stdin().as_handle().try_clone_to_owned()?))
}

pub(crate) trait PositionedIo {
    fn read_exact_at(&self, bytes: &mut [u8], offset: u64) -> io::Result<()>;
    fn write_all_at(&self, bytes: &[u8], offset: u64) -> io::Result<()>;
}

// Windows seek_read/seek_write also move the cursor shared by cloned handles.
// The editor owns the entire sequence: no concurrent access through another clone.
fn at_offset<T: Seek>(
    stream: &mut T,
    offset: u64,
    operation: impl FnOnce(&mut T) -> io::Result<()>,
) -> io::Result<()> {
    let original = stream.stream_position()?;
    let result = stream
        .seek(SeekFrom::Start(offset))
        .and_then(|_| operation(stream));
    stream.seek(SeekFrom::Start(original))?;
    result
}

impl PositionedIo for File {
    fn read_exact_at(mut self: &File, bytes: &mut [u8], offset: u64) -> io::Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        at_offset(&mut self, offset, |file| file.read_exact(bytes))
    }

    fn write_all_at(mut self: &File, bytes: &[u8], offset: u64) -> io::Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        at_offset(&mut self, offset, |file| file.write_all(bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn cloned_handle_keeps_nonterminal_position_after_eof_and_overwrite() -> io::Result<()> {
        let mut file = crate::platform::scratch()?;
        file.write_all(b"prefix-tail")?;
        file.seek(SeekFrom::Start(7))?;
        let clone = file.try_clone()?;
        clone.write_all_at(b"XY", 2)?;
        assert_eq!(file.stream_position()?, 7);
        let mut bytes = [0; 3];
        clone.read_exact_at(&mut bytes, 1)?;
        assert_eq!(&bytes, b"rXY");
        assert_eq!(file.stream_position()?, 7);
        clone.write_all_at(&[], u64::MAX)?;
        clone.read_exact_at(&mut [], u64::MAX)?;
        assert_eq!(
            clone.read_exact_at(&mut bytes, 10).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
        assert_eq!(file.stream_position()?, 7);
        file.write_all(b"end!")?;
        file.rewind()?;
        let mut result = Vec::new();
        file.read_to_end(&mut result)?;
        assert_eq!(result, b"prXYix-end!");
        Ok(())
    }

    #[test]
    fn short_io_and_zero_progress_restore_the_original_position() -> io::Result<()> {
        let mut stream = Cursor::new([0u8; 4]);
        stream.set_position(1);
        let error = at_offset(&mut stream, 3, |s| s.write_all(b"xy")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::WriteZero);
        assert_eq!(stream.position(), 1);
        assert_eq!(stream.get_ref(), b"\0\0\0x");
        let error = at_offset(&mut stream, 3, |s| s.read_exact(&mut [0; 2])).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
        assert_eq!(stream.position(), 1);
        Ok(())
    }

    #[test]
    fn failed_restore_is_reported() {
        struct FailRestore(Cursor<Vec<u8>>);
        impl Seek for FailRestore {
            fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
                match pos {
                    SeekFrom::Start(0) => Err(io::Error::other("restore failed")),
                    _ => self.0.seek(pos),
                }
            }
        }
        let mut stream = FailRestore(Cursor::default());
        let error = at_offset(&mut stream, 1, |_| Ok(())).unwrap_err();
        assert_eq!(error.to_string(), "restore failed");
    }
}
