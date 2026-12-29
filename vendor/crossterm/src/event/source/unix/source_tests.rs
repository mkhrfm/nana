use super::*;
use crate::event::KeyCode;
use std::io::Write;
use std::os::unix::net::UnixStream;

fn source_pair() -> (UnixInternalEventSource, UnixStream) {
    let (reader, writer) = UnixStream::pair().unwrap();
    // Match tty_fd(): the production terminal descriptor remains blocking.
    // Every source test must therefore avoid a read based only on a stale edge.
    reader.set_nonblocking(false).unwrap();
    #[cfg(not(feature = "libc"))]
    let fd = FileDesc::Owned(reader.into());
    #[cfg(feature = "libc")]
    let fd = {
        use std::os::fd::IntoRawFd;
        FileDesc::new(reader.into_raw_fd(), true)
    };
    (
        UnixInternalEventSource::from_file_descriptor(fd).unwrap(),
        writer,
    )
}

#[test]
#[serial_test::serial]
fn timeout_with_unread_data_resumes_without_new_readiness() {
    let (mut source, mut writer) = source_pair();
    let mut input = b"\x1b[200~".to_vec();
    input.extend(std::iter::repeat_n(b'a', 2048));
    input.extend_from_slice(b"\x1b[201~!");
    writer.write_all(&input).unwrap();
    // Force the timeout branch after exactly one fixed-size read; there is
    // already an end marker and key in the descriptor and no future writes.
    assert_eq!(
        source
            .try_read_with(
                Some(Duration::from_secs(1)),
                |timeout| timeout.expire(),
                || Ok((80, 24))
            )
            .unwrap(),
        None
    );
    assert_eq!(
        source.try_read(Some(Duration::from_secs(1))).unwrap(),
        Some(InternalEvent::Event(Event::Paste("a".repeat(2048))))
    );
    assert_eq!(
        source.try_read(Some(Duration::from_secs(1))).unwrap(),
        Some(InternalEvent::Event(Event::Key(KeyCode::Char('!').into())))
    );
    assert_eq!(source.try_read(Some(Duration::ZERO)).unwrap(), None);
}

#[test]
#[serial_test::serial]
fn unterminated_paste_preserves_state_across_idle_timeout() {
    let (mut source, mut writer) = source_pair();
    writer.write_all(b"\x1b[200~literal\x1b[20").unwrap();
    assert_eq!(
        source.try_read(Some(Duration::from_millis(5))).unwrap(),
        None
    );
    writer.write_all(b"1~!").unwrap();
    assert_eq!(
        source.try_read(Some(Duration::from_secs(1))).unwrap(),
        Some(InternalEvent::Event(Event::Paste("literal".into())))
    );
    assert_eq!(
        source.try_read(Some(Duration::from_secs(1))).unwrap(),
        Some(InternalEvent::Event(Event::Key(KeyCode::Char('!').into())))
    );
}

#[cfg(feature = "event-stream")]
#[test]
#[serial_test::serial]
fn wake_is_serviced_with_unread_paste_data() {
    let (mut source, mut writer) = source_pair();
    let mut input = b"\x1b[200~".to_vec();
    input.extend(std::iter::repeat_n(b'a', 2048));
    input.extend_from_slice(b"\x1b[201~");
    writer.write_all(&input).unwrap();
    assert_eq!(
        source
            .try_read_with(
                Some(Duration::from_secs(1)),
                |timeout| timeout.expire(),
                || Ok((80, 24))
            )
            .unwrap(),
        None
    );
    source.waker().wake().unwrap();
    assert_eq!(
        source
            .try_read(Some(Duration::from_secs(1)))
            .unwrap_err()
            .kind(),
        io::ErrorKind::Interrupted
    );
    assert_eq!(
        source.try_read(Some(Duration::from_secs(1))).unwrap(),
        Some(InternalEvent::Event(Event::Paste("a".repeat(2048))))
    );
}

#[test]
#[serial_test::serial]
fn resize_is_serviced_between_reads_and_preserves_paste() {
    let (mut source, mut writer) = source_pair();
    let mut input = b"\x1b[200~".to_vec();
    input.extend(std::iter::repeat_n(b'a', 2048));
    input.extend_from_slice(b"\x1b[201~");
    writer.write_all(&input).unwrap();
    let mut reads = 0;
    let event = source
        .try_read_with(
            Some(Duration::from_secs(1)),
            |_| {
                reads += 1;
                if reads == 1 {
                    signal_hook::low_level::raise(signal_hook::consts::SIGWINCH).unwrap();
                }
            },
            || Ok((80, 24)),
        )
        .unwrap();
    assert_eq!(
        reads, 1,
        "resize must be serviced before a second tty batch"
    );
    assert_eq!(event, Some(InternalEvent::Event(Event::Resize(80, 24))));
    assert_eq!(
        source.try_read(Some(Duration::from_secs(1))).unwrap(),
        Some(InternalEvent::Event(Event::Paste("a".repeat(2048))))
    );
}

#[test]
#[serial_test::serial]
fn discarded_paste_timeout_resumes_end_and_key_without_new_readiness() {
    let (mut source, mut writer) = source_pair();
    source.parser.advance(b"\x1b[200~", false);
    for _ in 0..8193 {
        source.parser.advance(&[b'a'; 1024], true);
    }
    assert_eq!(
        source.parser.next(),
        Some(InternalEvent::Event(Event::PasteRejected))
    );
    let mut input = vec![b'a'; 2048];
    input.extend_from_slice(b"\x1b[201~!");
    writer.write_all(&input).unwrap();
    assert_eq!(
        source
            .try_read_with(
                Some(Duration::from_secs(1)),
                |timeout| timeout.expire(),
                || Ok((80, 24))
            )
            .unwrap(),
        None
    );
    assert_eq!(
        source.try_read(Some(Duration::from_secs(1))).unwrap(),
        Some(InternalEvent::Event(Event::Key(KeyCode::Char('!').into())))
    );
    assert_eq!(source.try_read(Some(Duration::ZERO)).unwrap(), None);
}
