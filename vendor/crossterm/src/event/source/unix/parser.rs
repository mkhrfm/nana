//! Bounded Unix input framing for the upstream event decoder.
use std::collections::VecDeque;

#[cfg(feature = "bracketed-paste")]
use crate::event::Event;
use crate::event::{sys::unix::parse::parse_event, InternalEvent};

const MAX_EVENT_BYTES: usize = 4096;
#[cfg(feature = "bracketed-paste")]
const MAX_BYTES: usize = 8 * 1024 * 1024;
#[cfg(feature = "bracketed-paste")]
const START: &[u8] = b"\x1b[200~";
#[cfg(feature = "bracketed-paste")]
const END: &[u8] = b"\x1b[201~";

#[derive(Debug)]
pub(super) struct Parser {
    buffer: Vec<u8>,
    discarding_csi: bool,
    internal_events: VecDeque<InternalEvent>,
    #[cfg(feature = "bracketed-paste")]
    paste: Option<Paste>,
}

impl Default for Parser {
    fn default() -> Self {
        Self {
            buffer: Vec::with_capacity(MAX_EVENT_BYTES),
            discarding_csi: false,
            internal_events: VecDeque::with_capacity(128),
            #[cfg(feature = "bracketed-paste")]
            paste: None,
        }
    }
}

impl Parser {
    pub(super) fn advance(&mut self, buffer: &[u8], more: bool) {
        for (idx, &byte) in buffer.iter().enumerate() {
            #[cfg(feature = "bracketed-paste")]
            if let Some(paste) = &mut self.paste {
                let (finished, event) = paste.advance(byte);
                if let Some(event) = event {
                    self.internal_events.push_back(InternalEvent::Event(event));
                }
                if finished {
                    self.paste = None;
                }
                continue;
            }
            // A cancellation or fresh Esc interrupts a variable-length CSI,
            // even if the new event will cross the old candidate's size limit.
            // Fixed-length X10 mouse reports carry raw bytes in their payload.
            let interrupted = matches!(byte, 0x18 | 0x1a | 0x1b)
                && self.buffer.starts_with(b"\x1b[")
                && matches!(self.buffer.get(2), Some(b'?' | b'<' | b'0'..=b'9'));
            if interrupted || self.discarding_csi || self.buffer.len() == MAX_EVENT_BYTES {
                self.buffer.clear();
                self.discarding_csi = !matches!(byte, 0x18 | 0x1a | 0x1b | 0x40..=0x7e);
                if byte != 0x1b {
                    continue;
                }
            }
            let more = idx + 1 < buffer.len() || more;
            self.buffer.push(byte);
            // At this point the upstream parser has accepted every start-marker
            // prefix under its original `more`/standalone-Esc rules.
            #[cfg(feature = "bracketed-paste")]
            if self.buffer == START {
                self.buffer.clear();
                self.paste = Some(Paste::default());
                continue;
            }
            match parse_event(&self.buffer, more) {
                Ok(Some(event)) => {
                    self.internal_events.push_back(event);
                    self.buffer.clear();
                }
                Ok(None) => {}
                Err(_) => self.buffer.clear(),
            }
        }
    }
}

impl Iterator for Parser {
    type Item = InternalEvent;

    fn next(&mut self) -> Option<Self::Item> {
        self.internal_events.pop_front()
    }
}

#[cfg(feature = "bracketed-paste")]
#[derive(Debug, Default)]
struct Paste {
    raw: Vec<u8>,
    matched: usize,
    discarded: bool,
}

#[cfg(feature = "bracketed-paste")]
impl Paste {
    fn payload(&mut self, byte: u8) -> Option<Event> {
        if self.discarded {
            return None;
        }
        if self.raw.len() == MAX_BYTES {
            // Drop capacity immediately; discard mode has only fixed bookkeeping.
            self.raw = Vec::new();
            self.discarded = true;
            return Some(Event::PasteRejected);
        }
        if self.raw.len() == self.raw.capacity() {
            let capacity = self
                .raw
                .capacity()
                .max(256)
                .saturating_mul(2)
                .min(MAX_BYTES);
            self.raw.reserve_exact(capacity - self.raw.len());
        }
        self.raw.push(byte);
        None
    }

    fn advance(&mut self, byte: u8) -> (bool, Option<Event>) {
        let mut event = None;
        if byte == END[self.matched] {
            self.matched += 1;
            if self.matched == END.len() {
                if !self.discarded {
                    event = Some(match decode(std::mem::take(&mut self.raw)) {
                        Some(text) => Event::Paste(text),
                        None => Event::PasteRejected,
                    });
                }
                return (true, event);
            }
            return (false, None);
        }
        // END contains no ESC except its first byte. On a false prefix only
        // this new byte can begin another match; commit the withheld bytes once.
        for idx in 0..self.matched {
            event = event.or_else(|| self.payload(END[idx]));
        }
        self.matched = 0;
        if byte == END[0] {
            self.matched = 1;
        } else {
            // Always call payload even when the preceding prefix rejected.
            let next = self.payload(byte);
            event = event.or(next);
        }
        (false, event)
    }
}

/// Exact `String::from_utf8_lossy` error grouping without allocating output.
#[cfg(feature = "bracketed-paste")]
fn lossy_len(mut bytes: &[u8]) -> Option<usize> {
    let mut len = 0usize;
    loop {
        match std::str::from_utf8(bytes) {
            Ok(valid) => return len.checked_add(valid.len()).filter(|len| *len <= MAX_BYTES),
            Err(error) => {
                len = len.checked_add(error.valid_up_to())?.checked_add(3)?;
                if len > MAX_BYTES {
                    return None;
                }
                bytes = match error.error_len() {
                    Some(size) => &bytes[error.valid_up_to() + size..],
                    None => return Some(len),
                };
            }
        }
    }
}

#[cfg(feature = "bracketed-paste")]
fn decode(raw: Vec<u8>) -> Option<String> {
    let len = lossy_len(&raw)?;
    match String::from_utf8(raw) {
        Ok(text) => Some(text),
        Err(error) => {
            let raw = error.into_bytes();
            let mut bytes = raw.as_slice();
            let mut text = String::with_capacity(len);
            loop {
                match std::str::from_utf8(bytes) {
                    Ok(valid) => {
                        text.push_str(valid);
                        return Some(text);
                    }
                    Err(error) => {
                        // Safe conversion of the prefix whose validity was just
                        // established, without allocating an intermediate String.
                        text.push_str(std::str::from_utf8(&bytes[..error.valid_up_to()]).unwrap());
                        text.push('\u{fffd}');
                        bytes = match error.error_len() {
                            Some(size) => &bytes[error.valid_up_to() + size..],
                            None => return Some(text),
                        };
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod control_sequence_tests {
    use super::*;
    use crate::event::{
        Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    };

    fn key(code: KeyCode) -> InternalEvent {
        InternalEvent::Event(Event::Key(code.into()))
    }

    // Primary Device Attributes permits a list of numeric parameters. Use it
    // to exercise framing independently of a particular keyboard encoding.
    fn device_report(size: usize) -> Vec<u8> {
        let mut report = b"\x1b[?1".to_vec();
        while report.len() + 2 < size {
            report.extend_from_slice(b";1");
        }
        report.resize(size - 1, b'0');
        report.push(b'c');
        report
    }

    #[test]
    fn complete_report_length_includes_the_final_byte() {
        for size in [4095, 4096, 4097] {
            let mut input = device_report(size);
            input.push(b'!');
            for split in [size - 2, size - 1, size, size + 1] {
                let mut parser = Parser::default();
                parser.advance(&input[..split], true);
                parser.advance(&input[split..], false);
                if size <= 4096 {
                    assert_eq!(parser.next(), Some(InternalEvent::PrimaryDeviceAttributes));
                }
                assert_eq!(parser.next(), Some(key(KeyCode::Char('!'))));
                assert_eq!(parser.next(), None);
            }
        }
    }

    #[test]
    fn oversized_report_drains_across_reads_without_retaining_parameters() {
        let report = device_report(MAX_EVENT_BYTES + 1);
        let mut parser = Parser::default();
        parser.advance(&report[..MAX_EVENT_BYTES], true);
        for _ in 0..64 {
            parser.advance(b";1;2;3;4", false);
            assert!(parser.buffer.is_empty());
            assert!(parser.buffer.capacity() <= MAX_EVENT_BYTES);
            assert_eq!(parser.next(), None);
        }
        parser.advance(b"c\x1b[D", false);
        assert_eq!(parser.collect::<Vec<_>>(), vec![key(KeyCode::Left)]);
    }

    #[test]
    fn cancellation_and_fresh_escape_resume_ordered_input() {
        for size in [4095, 4096, 4097] {
            let report = device_report(size + 1);
            let parameters = &report[..size];
            for cancel in [b'\x18', b'\x1a'] {
                let mut parser = Parser::default();
                parser.advance(parameters, true);
                parser.advance(&[cancel, b'!'], false);
                assert_eq!(parser.collect::<Vec<_>>(), vec![key(KeyCode::Char('!'))]);
            }
            let mut parser = Parser::default();
            parser.advance(parameters, true);
            parser.advance(b"\x1b", true);
            parser.advance(b"[D!", false);
            assert_eq!(
                parser.collect::<Vec<_>>(),
                vec![key(KeyCode::Left), key(KeyCode::Char('!'))]
            );

            let mut parser = Parser::default();
            parser.advance(parameters, true);
            parser.advance(b"\x1b", false);
            assert_eq!(parser.collect::<Vec<_>>(), vec![key(KeyCode::Esc)]);
        }
    }

    #[test]
    fn ordinary_keys_mouse_and_terminal_replies_keep_their_order() {
        let mut parser = Parser::default();
        parser.advance("界".as_bytes(), false);
        parser.advance(b"\x1bx\x1b[97;1u\x1b[<0;9;5M\x1b[1;2R", false);
        assert_eq!(
            parser.collect::<Vec<_>>(),
            vec![
                key(KeyCode::Char('界')),
                InternalEvent::Event(Event::Key(KeyEvent::new(
                    KeyCode::Char('x'),
                    KeyModifiers::ALT
                ))),
                key(KeyCode::Char('a')),
                InternalEvent::Event(Event::Mouse(MouseEvent {
                    kind: MouseEventKind::Down(MouseButton::Left),
                    column: 8,
                    row: 4,
                    modifiers: KeyModifiers::NONE,
                })),
                InternalEvent::CursorPosition(1, 0),
            ]
        );
    }

    #[cfg(feature = "bracketed-paste")]
    #[test]
    fn a_fresh_paste_opener_can_straddle_the_interrupted_reports_limit() {
        for prefix in [b"\x1b[?", b"\x1b[<", b"\x1b[1"] {
            for size in 4090..=4097 {
                let mut parameters = prefix.to_vec();
                parameters.resize(size, b'1');
                for split in 0..=START.len() {
                    let mut parser = Parser::default();
                    parser.advance(&parameters, true);
                    parser.advance(&START[..split], true);
                    parser.advance(&START[split..], false);
                    parser.advance(b"p\nq\x1b[201~!", false);
                    assert_eq!(
                        parser.collect::<Vec<_>>(),
                        vec![
                            InternalEvent::Event(Event::Paste("p\nq".to_owned())),
                            key(KeyCode::Char('!')),
                        ]
                    );
                }
            }
        }
    }
}

#[cfg(all(test, feature = "bracketed-paste"))]
mod tests {
    use super::*;
    use crate::event::{KeyCode, KeyEvent};

    fn events(parser: &mut Parser) -> Vec<Event> {
        parser
            .by_ref()
            .map(|event| match event {
                InternalEvent::Event(event) => event,
                other => panic!("unexpected event {other:?}"),
            })
            .collect()
    }

    #[test]
    fn preserves_upstream_start_and_standalone_esc_rules() {
        let mut parser = Parser::default();
        parser.advance(b"\x1b", false);
        assert_eq!(
            events(&mut parser),
            vec![Event::Key(KeyEvent::from(KeyCode::Esc))]
        );
        for split in 1..=START.len() {
            let mut parser = Parser::default();
            parser.advance(&START[..split], true);
            parser.advance(&START[split..], false);
            parser.advance(b"abc\x1b[201~", false);
            assert_eq!(events(&mut parser), vec![Event::Paste("abc".into())]);
        }
    }

    #[test]
    fn every_payload_end_split_and_false_prefix_is_literal() {
        let payload = b"a\x1b\x1b[2\x1b[20\x1b[201x\n\r\x07\x13\x11\x1b[200~";
        let mut input = payload.to_vec();
        input.extend_from_slice(END);
        input.extend_from_slice(b"\x1b[D!");
        for split in 0..=input.len() {
            let mut parser = Parser::default();
            parser.advance(START, false);
            parser.advance(&input[..split], true);
            parser.advance(&input[split..], false);
            assert_eq!(
                events(&mut parser),
                vec![
                    Event::Paste(String::from_utf8_lossy(payload).into()),
                    Event::Key(KeyCode::Left.into()),
                    Event::Key(KeyCode::Char('!').into())
                ]
            );
        }
        let mut parser = Parser::default();
        parser.advance(START, false);
        for byte in input {
            parser.advance(&[byte], false);
        }
        assert_eq!(
            events(&mut parser)[0],
            Event::Paste(String::from_utf8_lossy(payload).into())
        );
    }

    #[test]
    fn raw_boundaries_and_discard_release_capacity() {
        for size in [MAX_BYTES - 1, MAX_BYTES, MAX_BYTES + 1, MAX_BYTES * 8] {
            let mut parser = Parser::default();
            parser.advance(START, false);
            let chunk = [b'a'; 1024];
            for offset in (0..size).step_by(chunk.len()) {
                parser.advance(&chunk[..(size - offset).min(chunk.len())], true);
                let paste = parser.paste.as_ref().unwrap();
                assert!(paste.raw.capacity() <= MAX_BYTES);
                assert!(paste.matched < END.len());
                if paste.discarded {
                    assert_eq!(paste.raw.capacity(), 0);
                }
            }
            let mut result = events(&mut parser);
            parser.advance(b"\x1b[201~!", false);
            result.extend(events(&mut parser));
            if size <= MAX_BYTES {
                assert_eq!(result.len(), 2);
                let Event::Paste(text) = &result[0] else {
                    panic!("missing paste")
                };
                assert_eq!(text.len(), size);
                assert!(text.bytes().all(|byte| byte == b'a'));
                assert!(text.capacity() <= MAX_BYTES);
            } else {
                assert_eq!(result[0], Event::PasteRejected);
                assert_eq!(result.len(), 2);
            }
            assert_eq!(result.last(), Some(&Event::Key(KeyCode::Char('!').into())));
        }
    }

    #[test]
    fn lossy_utf8_matches_standard_library_for_all_short_inputs_and_splits() {
        let alphabet = [b'a', 0x80, 0xc2, 0xe2, 0xf0, 0x9f, 0x92, 0xa9, 0xff];
        for number in 0usize..alphabet.len().pow(4) {
            let mut index = number;
            let bytes = (0..4)
                .map(|_| {
                    let byte = alphabet[index % alphabet.len()];
                    index /= alphabet.len();
                    byte
                })
                .collect::<Vec<_>>();
            let expected = String::from_utf8_lossy(&bytes).into_owned();
            assert_eq!(lossy_len(&bytes), Some(expected.len()));
            assert_eq!(decode(bytes.clone()), Some(expected.clone()));
            for split in 0..=bytes.len() {
                let mut parser = Parser::default();
                parser.advance(START, false);
                parser.advance(&bytes[..split], false);
                parser.advance(&bytes[split..], false);
                parser.advance(END, false);
                assert_eq!(events(&mut parser), vec![Event::Paste(expected.clone())]);
            }
        }
    }

    #[test]
    fn lossy_expansion_is_rejected_before_output_allocation() {
        let in_limit = vec![0xff; MAX_BYTES / 3];
        let text = decode(in_limit).unwrap();
        assert_eq!(text.len(), MAX_BYTES / 3 * 3);
        assert!(text.capacity() <= MAX_BYTES);
        let raw = vec![0xff; MAX_BYTES / 3 + 1];
        assert!(lossy_len(&raw).is_none());
        assert!(decode(raw).is_none());
        assert_eq!(decode(vec![0xe2, 0x82]), Some("\u{fffd}".into()));
    }
}
