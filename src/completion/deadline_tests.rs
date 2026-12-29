use super::*;
use std::net::TcpListener;

pub(crate) struct TestServer {
    address: SocketAddr,
    stop: mpsc::Sender<()>,
    worker: Option<thread::JoinHandle<()>>,
}

impl TestServer {
    fn start(handler: impl FnOnce(TcpStream, mpsc::Receiver<()>) + Send + 'static) -> Self {
        Self::listen(TcpListener::bind("127.0.0.1:0").unwrap(), handler)
    }

    fn listen(
        listener: TcpListener,
        handler: impl FnOnce(TcpStream, mpsc::Receiver<()>) + Send + 'static,
    ) -> Self {
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, receiver) = mpsc::channel();
        let worker = thread::spawn(move || {
            let until = Instant::now() + Duration::from_secs(5);
            loop {
                if receiver.try_recv().is_ok() || Instant::now() >= until {
                    return;
                }
                match listener.accept() {
                    Ok((stream, _)) => {
                        // BSD accept can inherit the listener's nonblocking flag.
                        stream.set_nonblocking(false).unwrap();
                        stream
                            .set_read_timeout(Some(Duration::from_secs(3)))
                            .unwrap();
                        stream
                            .set_write_timeout(Some(Duration::from_secs(3)))
                            .unwrap();
                        handler(stream, receiver);
                        return;
                    }
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(1));
                    }
                    Err(error) => panic!("accept failed: {error}"),
                }
            }
        });
        Self {
            address,
            stop,
            worker: Some(worker),
        }
    }

    fn read_request(stream: &TcpStream) {
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut length = 0;
        loop {
            let mut line = String::new();
            assert_ne!(reader.read_line(&mut line).unwrap(), 0);
            if line == "\r\n" {
                break;
            }
            if let Some(value) = line.strip_prefix("Content-Length: ") {
                length = value.trim().parse().unwrap();
            }
        }
        reader.read_exact(&mut vec![0; length]).unwrap();
    }

    fn paused(prefix: &str) -> Self {
        let prefix = prefix.to_owned();
        Self::start(move |mut stream, stop| {
            Self::read_request(&stream);
            let _ = stream.write_all(prefix.as_bytes());
            let _ = stop.recv_timeout(Duration::from_secs(3));
        })
    }

    pub(crate) fn complete() -> Self {
        Self::complete_on(TcpListener::bind("127.0.0.1:0").unwrap())
    }

    fn complete_on(listener: TcpListener) -> Self {
        Self::listen(listener, |mut stream, _| {
            Self::read_request(&stream);
            let body = r#"{"choices":[{"text":"ok"}]}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        })
    }

    pub(crate) fn trickling() -> Self {
        Self::start(|mut stream, stop| {
            Self::read_request(&stream);
            if write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {MAX_RESPONSE_BYTES}\r\n\r\n"
            )
            .is_err()
            {
                return;
            }
            let until = Instant::now() + Duration::from_secs(45);
            while Instant::now() < until {
                if stop.recv_timeout(Duration::from_millis(20)).is_ok()
                    || stream.write_all(b" ").is_err()
                {
                    return;
                }
            }
        })
    }

    pub(crate) fn config(&self) -> ApiConfig {
        ApiConfig {
            base_url: format!("http://{}/v1", self.address),
            model: "deadline-test".to_owned(),
            max_candidates: 3,
            temperature: 0.2,
        }
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn short_request(server: &TestServer) -> Result<Vec<String>, String> {
    fim_request_with_timeout(&server.config(), "prompt", Duration::from_millis(200))
}

fn spawn(work: Box<dyn FnOnce() + Send>) -> io::Result<()> {
    thread::Builder::new().spawn(work).map(|_| ())
}

#[derive(Default)]
struct HelperGuard {
    release: Option<mpsc::Sender<()>>,
    handle: Option<thread::JoinHandle<()>>,
}

impl Drop for HelperGuard {
    fn drop(&mut self) {
        if let Some(release) = self.release.take() {
            let _ = release.send(());
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[test]
fn a_normal_response_completes_before_the_shared_deadline() {
    assert_eq!(short_request(&TestServer::complete()).unwrap(), ["ok"]);
}

#[test]
fn a_hostname_uses_the_os_resolver_and_connects_to_the_local_server() {
    // Match the resolver's preferred family. A refused IPv6 connection can
    // otherwise spend the entire budget before the IPv4 listener is tried.
    let address = ("localhost", 0).to_socket_addrs().unwrap().next().unwrap();
    assert!(address.ip().is_loopback());
    let server = TestServer::complete_on(TcpListener::bind(address).unwrap());
    let mut config = server.config();
    config.base_url = format!("http://localhost:{}/v1", server.address.port());
    assert_eq!(
        fim_request_with_timeout(&config, "prompt", Duration::from_secs(2)).unwrap(),
        ["ok"]
    );
}

#[test]
fn every_response_phase_uses_the_same_deadline() {
    for prefix in [
        "",
        "HTTP/1.1 200 OK\r\nX-Partial: ",
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1;partial=",
        "HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\n{",
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n32\r\n{",
        "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{",
    ] {
        let server = TestServer::paused(prefix);
        let started = Instant::now();
        assert_eq!(
            short_request(&server).unwrap_err(),
            REQUEST_TIMEOUT_MESSAGE,
            "{prefix}"
        );
        assert!(started.elapsed() >= Duration::from_millis(200));
        assert!(started.elapsed() < Duration::from_secs(3));
    }
}

#[test]
fn response_progress_does_not_renew_the_deadline() {
    let server = TestServer::trickling();
    let started = Instant::now();
    assert_eq!(short_request(&server).unwrap_err(), REQUEST_TIMEOUT_MESSAGE);
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn blocked_write_all_uses_the_shared_deadline() {
    let server = TestServer::start(|_stream, stop| {
        let _ = stop.recv_timeout(Duration::from_secs(3));
    });
    let mut stream = TcpStream::connect(server.address).unwrap();
    // A single large send can be accepted in full even when the peer never
    // reads. Establish backpressure before timing the real blocking write.
    stream.set_nonblocking(true).unwrap();
    let chunk = [0u8; 16 * 1024];
    let until = Instant::now() + Duration::from_secs(1);
    loop {
        assert!(Instant::now() < until, "loopback send queue did not fill");
        match stream.write(&chunk) {
            Ok(0) => panic!("loopback closed while filling the send queue"),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => panic!("loopback write failed: {error}"),
        }
    }
    stream.set_nonblocking(false).unwrap();
    let payload = vec![0; 32 * 1024 * 1024];
    let deadline = RequestDeadline::after(Duration::from_millis(200));
    let mut stream = DeadlineStream { stream, deadline };
    let error = payload
        .chunks(chunk.len())
        .try_for_each(|bytes| stream.write_all(bytes))
        .unwrap_err();
    assert!(Instant::now() >= deadline.0);
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert!(deadline.0.elapsed() < Duration::from_secs(3));
}

#[test]
fn later_addresses_keep_resolver_order_and_only_the_remaining_budget() {
    let addresses = [
        "127.0.0.1:1".parse().unwrap(),
        "127.0.0.1:2".parse().unwrap(),
    ];
    let deadline = RequestDeadline::after(Duration::from_millis(300));
    let mut attempts = Vec::new();
    let result = connect_addresses(addresses, deadline, |address, remaining| {
        attempts.push((*address, remaining));
        if attempts.len() == 1 {
            thread::sleep(Duration::from_millis(80));
            Err(io::ErrorKind::ConnectionRefused.into())
        } else {
            Ok(*address)
        }
    })
    .unwrap();
    assert_eq!(result, addresses[1]);
    assert_eq!(
        attempts
            .iter()
            .map(|(address, _)| *address)
            .collect::<Vec<_>>(),
        addresses
    );
    assert!(attempts[1].1 + Duration::from_millis(60) < attempts[0].1);
}

#[test]
fn expired_connect_does_not_try_another_address() {
    let addresses = [
        "127.0.0.1:1".parse().unwrap(),
        "127.0.0.1:2".parse().unwrap(),
    ];
    let deadline = RequestDeadline::after(Duration::from_millis(100));
    let mut attempts = 0;
    let result: Result<(), _> = connect_addresses(addresses, deadline, |_, remaining| {
        attempts += 1;
        thread::sleep(remaining + Duration::from_millis(5));
        Err(io::ErrorKind::ConnectionRefused.into())
    });
    assert_eq!(result.unwrap_err(), REQUEST_TIMEOUT_MESSAGE);
    assert_eq!(attempts, 1);
}

#[test]
fn empty_and_failed_address_lists_keep_the_connection_failure_category() {
    for addresses in [
        vec![],
        vec![
            "127.0.0.1:1".parse().unwrap(),
            "127.0.0.1:2".parse().unwrap(),
        ],
    ] {
        let mut attempted = Vec::new();
        let result: Result<(), _> = connect_addresses(
            addresses.clone(),
            RequestDeadline::after(Duration::from_secs(1)),
            |address, _| {
                attempted.push(*address);
                Err(io::ErrorKind::ConnectionRefused.into())
            },
        );
        assert_eq!(result.unwrap_err(), "completion API connection failed");
        assert_eq!(attempted, addresses);
    }
}

#[test]
fn resolver_results_and_errors_keep_their_order_and_release_the_slot() {
    let resolver = AddressResolver::default();
    let addresses = vec![
        "127.0.0.1:2".parse().unwrap(),
        "127.0.0.1:1".parse().unwrap(),
    ];
    let expected = addresses.clone();
    let mut helper = HelperGuard::default();
    let result = resolver
        .resolve_with(
            "test:1".to_owned(),
            RequestDeadline::after(Duration::from_secs(1)),
            move |_| Ok(addresses),
            |work| {
                helper.handle = Some(thread::spawn(work));
                Ok(())
            },
        )
        .unwrap();
    drop(helper);
    assert_eq!(result, expected);
    assert!(!resolver.active.load(Ordering::Acquire));
    let result = resolver.resolve_with(
        "test:1".to_owned(),
        RequestDeadline::after(Duration::from_secs(1)),
        |_| Err(io::ErrorKind::AddrNotAvailable.into()),
        spawn,
    );
    assert!(
        result
            .unwrap_err()
            .contains("invalid completion API address")
    );
}

#[test]
fn timed_out_dns_stays_bounded_discards_its_late_result_and_allows_literals() {
    let resolver = AddressResolver::default();
    let (release, held) = mpsc::channel();
    let mut helper = HelperGuard {
        release: Some(release),
        handle: None,
    };
    let result = resolver.resolve_with(
        "held:1".to_owned(),
        RequestDeadline::after(Duration::from_millis(100)),
        move |_| {
            held.recv_timeout(Duration::from_secs(3)).unwrap();
            Ok(vec!["127.0.0.1:1".parse().unwrap()])
        },
        |work| {
            helper.handle = Some(thread::spawn(work));
            Ok(())
        },
    );
    assert_eq!(result.unwrap_err(), REQUEST_TIMEOUT_MESSAGE);
    assert!(resolver.active.load(Ordering::Acquire));
    let busy = resolver.resolve_with(
        "held:2".to_owned(),
        RequestDeadline::after(Duration::from_secs(1)),
        |_| panic!("second resolver must not run"),
        |_| panic!("second helper must not spawn"),
    );
    assert!(busy.unwrap_err().contains("still finishing"));
    let server = TestServer::complete();
    let config = server.config();
    assert_eq!(
        fim_request_with_deadline(
            &config.base_url,
            &config.model,
            "prompt",
            3,
            0.2,
            RequestDeadline::after(Duration::from_secs(1)),
            &resolver
        )
        .unwrap(),
        ["ok"]
    );
    drop(helper); // Releases and joins the late DNS result, whose caller is already gone.
    assert!(!resolver.active.load(Ordering::Acquire));
    assert_eq!(
        resolver
            .resolve_with(
                "next:1".to_owned(),
                RequestDeadline::after(Duration::from_secs(1)),
                |_| Ok(vec![]),
                spawn
            )
            .unwrap(),
        []
    );
}

#[test]
fn spawn_failure_drops_one_permit_without_clearing_a_new_owner() {
    let resolver = AddressResolver::default();
    let mut next_owner = None;
    let error = resolver
        .resolve_with(
            "test:1".to_owned(),
            RequestDeadline::after(Duration::from_secs(1)),
            |_| panic!("not spawned"),
            |work| {
                drop(work);
                assert!(!resolver.active.swap(true, Ordering::AcqRel));
                next_owner = Some(ResolverPermit(Arc::clone(&resolver.active)));
                Err(io::ErrorKind::WouldBlock.into())
            },
        )
        .unwrap_err();
    assert!(error.contains("could not start"));
    assert!(resolver.active.load(Ordering::Acquire));
    drop(next_owner);
    assert!(!resolver.active.load(Ordering::Acquire));
    assert!(
        resolver
            .resolve_with(
                "retry:1".to_owned(),
                RequestDeadline::after(Duration::from_secs(1)),
                |_| Ok(vec![]),
                spawn
            )
            .is_ok()
    );
}

#[test]
fn resolver_panic_disconnects_and_releases_its_permit() {
    let resolver = AddressResolver::default();
    let mut helper = HelperGuard::default();
    let error = resolver
        .resolve_with(
            "test:1".to_owned(),
            RequestDeadline::after(Duration::from_secs(1)),
            |_| panic!("injected resolver panic"),
            |work| {
                helper.handle = Some(thread::spawn(work));
                Ok(())
            },
        )
        .unwrap_err();
    drop(helper);
    assert!(error.contains("worker stopped unexpectedly"));
    assert!(!resolver.active.load(Ordering::Acquire));
    assert!(
        resolver
            .resolve_with(
                "retry:1".to_owned(),
                RequestDeadline::after(Duration::from_secs(1)),
                |_| Ok(vec![]),
                spawn
            )
            .is_ok()
    );
}

#[test]
fn received_dns_success_is_accepted_only_before_the_deadline() {
    for expire_after_receive in [false, true] {
        let deadline = RequestDeadline::after(Duration::from_millis(100));
        let expected = vec!["127.0.0.1:1".parse().unwrap()];
        let (sender, receiver) = mpsc::sync_channel(1);
        sender.send(Ok(expected.clone())).unwrap();
        let received = receiver.recv_timeout(deadline.remaining().unwrap());
        assert!(received.as_ref().unwrap().is_ok());
        // Reception succeeded before expiry. Force the scheduler-pause ordering next.
        let remaining = deadline.remaining().unwrap();
        if expire_after_receive {
            thread::sleep(remaining + Duration::from_millis(5));
        }
        let classified = classify_resolution_result(deadline, received);
        if expire_after_receive {
            assert_eq!(classified.unwrap_err(), REQUEST_TIMEOUT_MESSAGE);
        } else {
            assert_eq!(classified.unwrap(), expected);
        }
    }
}

#[test]
fn received_dns_errors_racing_expiry_are_classified_as_timeouts() {
    for expire_after_receive in [false, true] {
        let deadline = RequestDeadline::after(Duration::from_millis(100));
        let (sender, receiver) = mpsc::sync_channel(1);
        sender
            .send(Err(io::ErrorKind::AddrNotAvailable.into()))
            .unwrap();
        let received = receiver.recv_timeout(deadline.remaining().unwrap());
        assert!(received.as_ref().unwrap().is_err());
        let remaining = deadline.remaining().unwrap();
        if expire_after_receive {
            thread::sleep(remaining + Duration::from_millis(5));
        }
        let error = classify_resolution_result(deadline, received).unwrap_err();
        if expire_after_receive {
            assert_eq!(error, REQUEST_TIMEOUT_MESSAGE);
        } else {
            assert!(error.contains("invalid completion API address"));
        }
    }
}

#[test]
fn a_buffered_dns_result_cannot_start_a_connection_after_expiry() {
    let resolver = AddressResolver::default();
    let deadline = RequestDeadline::after(Duration::from_millis(100));
    let result = resolver.resolve_with(
        "test:1".to_owned(),
        deadline,
        |_| Ok(vec!["127.0.0.1:1".parse().unwrap()]),
        |work| {
            thread::spawn(work).join().unwrap();
            thread::sleep(deadline.remaining().unwrap_or_default() + Duration::from_millis(5));
            Ok(())
        },
    );
    assert_eq!(result.unwrap_err(), REQUEST_TIMEOUT_MESSAGE);
    assert!(!resolver.active.load(Ordering::Acquire));
}

#[test]
fn expired_deadlines_reject_io_and_backend_success_without_blocking() {
    let deadline = RequestDeadline(Instant::now() - Duration::from_millis(1));
    assert_eq!(
        deadline.finish(Ok(vec!["late"])).unwrap_err(),
        REQUEST_TIMEOUT_MESSAGE
    );
    let result = deadline_io(deadline, |_| -> io::Result<()> {
        panic!("expired I/O must not run")
    });
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
    let server = TestServer::start(|_, _| {});
    let mut stream = DeadlineStream {
        stream: TcpStream::connect(server.address).unwrap(),
        deadline,
    };
    assert_eq!(
        stream.read(&mut [0]).unwrap_err().kind(),
        io::ErrorKind::TimedOut
    );
    assert_eq!(
        stream.write(b"x").unwrap_err().kind(),
        io::ErrorKind::TimedOut
    );
    assert_eq!(stream.read(&mut []).unwrap(), 0);
    assert_eq!(stream.write(b"").unwrap(), 0);
}

#[test]
fn early_socket_timeouts_and_interrupts_retry_under_the_same_deadline() {
    let deadline = RequestDeadline::after(Duration::from_secs(1));
    let mut budgets = Vec::new();
    let result = deadline_io(deadline, |remaining| {
        budgets.push(remaining);
        match budgets.len() {
            1 => Err(io::ErrorKind::Interrupted.into()),
            2 => Err(io::ErrorKind::WouldBlock.into()),
            3 => Err(io::ErrorKind::TimedOut.into()),
            _ => Ok(42),
        }
    })
    .unwrap();
    assert_eq!(result, 42);
    assert!(budgets.windows(2).all(|pair| pair[1] <= pair[0]));
    let error = deadline_io(deadline, |_| -> io::Result<()> {
        Err(io::ErrorKind::ConnectionReset.into())
    })
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::ConnectionReset);
    let deadline = RequestDeadline::after(Duration::from_millis(50));
    let error = deadline_io(deadline, |remaining| {
        thread::sleep(remaining + Duration::from_millis(5));
        Ok(42)
    })
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
}
