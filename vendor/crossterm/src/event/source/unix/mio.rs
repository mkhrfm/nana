use super::parser::Parser;
use std::{io, time::Duration};

use mio::{unix::SourceFd, Events, Interest, Poll, Token};
use signal_hook_mio::v1_0::Signals;

#[cfg(feature = "event-stream")]
use crate::event::sys::Waker;
use crate::event::{source::EventSource, timeout::PollTimeout, Event, InternalEvent};
use crate::terminal::sys::file_descriptor::{tty_fd, FileDesc};

// Tokens to identify file descriptor
const TTY_TOKEN: Token = Token(0);
const SIGNAL_TOKEN: Token = Token(1);
#[cfg(feature = "event-stream")]
const WAKE_TOKEN: Token = Token(2);

// I (@zrzka) wasn't able to read more than 1_022 bytes when testing
// reading on macOS/Linux -> we don't need bigger buffer and 1k of bytes
// is enough.
const TTY_BUFFER_SIZE: usize = 1_024;

pub(crate) struct UnixInternalEventSource {
    poll: Poll,
    events: Events,
    parser: Parser,
    tty_buffer: [u8; TTY_BUFFER_SIZE],
    tty_fd: FileDesc<'static>,
    signals: Signals,
    tty_pending: bool,
    resize_pending: bool,
    #[cfg(feature = "event-stream")]
    wake_pending: bool,
    #[cfg(feature = "event-stream")]
    waker: Waker,
}

impl UnixInternalEventSource {
    pub fn new() -> io::Result<Self> {
        UnixInternalEventSource::from_file_descriptor(tty_fd()?)
    }

    pub(crate) fn from_file_descriptor(input_fd: FileDesc<'static>) -> io::Result<Self> {
        let poll = Poll::new()?;
        let registry = poll.registry();

        let tty_raw_fd = input_fd.raw_fd();
        let mut tty_ev = SourceFd(&tty_raw_fd);
        registry.register(&mut tty_ev, TTY_TOKEN, Interest::READABLE)?;

        let mut signals = Signals::new([signal_hook::consts::SIGWINCH])?;
        registry.register(&mut signals, SIGNAL_TOKEN, Interest::READABLE)?;

        #[cfg(feature = "event-stream")]
        let waker = Waker::new(registry, WAKE_TOKEN)?;

        Ok(UnixInternalEventSource {
            poll,
            events: Events::with_capacity(3),
            parser: Parser::default(),
            tty_buffer: [0u8; TTY_BUFFER_SIZE],
            tty_fd: input_fd,
            signals,
            tty_pending: false,
            resize_pending: false,
            #[cfg(feature = "event-stream")]
            wake_pending: false,
            #[cfg(feature = "event-stream")]
            waker,
        })
    }
}

impl UnixInternalEventSource {
    // Mio readiness is edge-triggered. An old edge permits resuming unread
    // data, but does not prove a blocking tty still has data after the last read.
    // Recheck the level before every read without changing stdin O_NONBLOCK.
    fn tty_readable(&self) -> io::Result<bool> {
        use filedescriptor::{poll, pollfd, POLLIN};
        let mut fds = [pollfd {
            fd: self.tty_fd.raw_fd(),
            events: POLLIN,
            revents: 0,
        }];
        match poll(&mut fds, Some(Duration::ZERO)) {
            Ok(_) => Ok(fds[0].revents & POLLIN != 0),
            Err(filedescriptor::Error::Poll(error)) | Err(filedescriptor::Error::Io(error)) => {
                Err(error)
            }
            Err(error) => Err(io::Error::other(format!(
                "got unexpected error while polling: {error:?}"
            ))),
        }
    }

    fn try_read_with(
        &mut self,
        timeout: Option<Duration>,
        mut after_read: impl FnMut(&mut PollTimeout),
        mut terminal_size: impl FnMut() -> io::Result<(u16, u16)>,
    ) -> io::Result<Option<InternalEvent>> {
        let mut timeout = PollTimeout::new(timeout);
        loop {
            if let Some(event) = self.parser.next() {
                return Ok(Some(event));
            }
            // Returning before WouldBlock consumes no new readiness edge. Keep
            // the old tty readiness and inspect other descriptors without waiting.
            let wait = if self.tty_pending || self.resize_pending {
                Some(Duration::ZERO)
            } else {
                timeout.leftover()
            };
            #[cfg(feature = "event-stream")]
            let wait = if self.wake_pending {
                Some(Duration::ZERO)
            } else {
                wait
            };
            match self.poll.poll(&mut self.events, wait) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {
                    if timeout.elapsed() {
                        return Ok(None);
                    }
                    continue;
                }
                Err(e) => return Err(e),
                Ok(()) => (),
            }
            // Capture all edges before returning any event, so none are lost.
            for token in self.events.iter().map(|event| event.token()) {
                match token {
                    TTY_TOKEN => self.tty_pending = true,
                    SIGNAL_TOKEN => self.resize_pending = true,
                    #[cfg(feature = "event-stream")]
                    WAKE_TOKEN => self.wake_pending = true,
                    _ => unreachable!("Synchronize Evented handle registration & token handling"),
                }
            }
            if self.resize_pending {
                self.resize_pending = false;
                if self
                    .signals
                    .pending()
                    .any(|signal| signal == signal_hook::consts::SIGWINCH)
                {
                    let (columns, rows) = terminal_size()?;
                    return Ok(Some(InternalEvent::Event(Event::Resize(columns, rows))));
                }
            }
            #[cfg(feature = "event-stream")]
            if self.wake_pending {
                self.wake_pending = false;
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "Poll operation was woken up by `Waker::wake`",
                ));
            }
            if self.tty_pending {
                match self.tty_readable() {
                    Ok(true) => (),
                    Ok(false) => {
                        self.tty_pending = false;
                        if timeout.elapsed() {
                            return Ok(None);
                        }
                        continue;
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                        if timeout.elapsed() {
                            return Ok(None);
                        }
                        continue;
                    }
                    Err(error) => return Err(error),
                }
                match self.tty_fd.read(&mut self.tty_buffer) {
                    Ok(0) => self.tty_pending = false,
                    Ok(count) => self
                        .parser
                        .advance(&self.tty_buffer[..count], count == TTY_BUFFER_SIZE),
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => self.tty_pending = false,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => (),
                    Err(e) => return Err(e),
                }
                if let Some(event) = self.parser.next() {
                    return Ok(Some(event));
                }
                after_read(&mut timeout);
            }
            if timeout.elapsed() {
                return Ok(None);
            }
        }
    }
}

impl EventSource for UnixInternalEventSource {
    fn try_read(&mut self, timeout: Option<Duration>) -> io::Result<Option<InternalEvent>> {
        self.try_read_with(timeout, |_| {}, crate::terminal::size)
    }

    #[cfg(feature = "event-stream")]
    fn waker(&self) -> Waker {
        self.waker.clone()
    }
}

#[cfg(all(test, feature = "bracketed-paste"))]
#[path = "source_tests.rs"]
mod bounded_source_tests;
