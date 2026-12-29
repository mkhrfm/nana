//! SSH clipboard writes only. The terminal cannot acknowledge delivery.
use base64::prelude::*;
use std::{
    fs::File,
    io::{self, IsTerminal, Read, Seek, Write},
};

pub const MAX_BYTES: usize = 64 * 1024;

pub fn send(file: &mut File) -> io::Result<()> {
    let stdout = io::stdout();
    if !super::ssh() || !stdout.is_terminal() {
        return Err(io::Error::other("OSC 52 requires an SSH terminal"));
    }
    file.rewind()?;
    let mut data = Vec::new();
    file.take((MAX_BYTES + 1) as u64).read_to_end(&mut data)?;
    write_frame(&data, stdout.lock())
}

fn write_frame(data: &[u8], mut output: impl Write) -> io::Result<()> {
    if data.is_empty() {
        return Ok(());
    }
    if data.len() > MAX_BYTES {
        return Err(io::Error::other("OSC 52: 64 KiB limit exceeded"));
    }
    let mut frame = String::from("\x1b]52;c;");
    BASE64_STANDARD.encode_string(data, &mut frame);
    frame.push('\x07');
    output.write_all(frame.as_bytes())?;
    output.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_write_only_frames() {
        let mut out = Vec::new();
        write_frame(&[], &mut out).unwrap();
        assert!(write_frame(&vec![0; MAX_BYTES + 1], &mut out).is_err());
        assert!(out.is_empty());
        write_frame("あ\n\x1b\x07".as_bytes(), &mut out).unwrap();
        assert_eq!(out, b"\x1b]52;c;44GCChsH\x07");
        out.clear();
        write_frame(&vec![0; MAX_BYTES], &mut out).unwrap();
        assert_eq!(out.len(), 8 + MAX_BYTES.div_ceil(3) * 4);
        assert!(write_frame(b"x", &mut [0u8; 3][..]).is_err());
    }
}
