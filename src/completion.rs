//! Candidate text and its index both live on disk, including duplicate checks.
use crate::document::{Document, PAGE_BYTES, scratch};
use crate::platform::PositionedIo;
use std::{
    collections::HashSet,
    fs::File,
    io::{self, BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream, ToSocketAddrs},
    ops::Range,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

pub const FIM_PREFIX_LINES: usize = 128;
pub const FIM_SUFFIX_LINES: usize = 32;
pub const FIM_CONTEXT_BYTES: usize = 32 * 1024;
pub const DEFAULT_FIM_CANDIDATE_COUNT: usize = 3;
pub const MAX_FIM_CANDIDATE_COUNT: usize = 10;
pub const DEFAULT_FIM_TEMPERATURE: f64 = 0.2;
const FIM_PREFIX_BYTES: usize = 24 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const MAX_HTTP_METADATA_BYTES: usize = 64 * 1024;
const REQUEST_TIMEOUT_MESSAGE: &str = "completion API timed out";

#[derive(Clone, Copy)]
struct RequestDeadline(Instant);

impl RequestDeadline {
    fn after(timeout: Duration) -> Self {
        Self(Instant::now() + timeout)
    }

    fn remaining(self) -> io::Result<Duration> {
        self.0
            .checked_duration_since(Instant::now())
            .filter(|remaining| !remaining.is_zero())
            .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, REQUEST_TIMEOUT_MESSAGE))
    }

    fn check(self) -> Result<(), String> {
        self.remaining()
            .map(|_| ())
            .map_err(|_| REQUEST_TIMEOUT_MESSAGE.to_owned())
    }

    fn finish<T>(self, result: Result<T, String>) -> Result<T, String> {
        self.check()?;
        result
    }
}

#[derive(Default)]
struct AddressResolver {
    active: Arc<AtomicBool>,
}

struct ResolverPermit(Arc<AtomicBool>);

impl Drop for ResolverPermit {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl AddressResolver {
    fn resolve(&self, address: &str, deadline: RequestDeadline) -> Result<Vec<SocketAddr>, String> {
        deadline.check()?;
        if let Ok(address) = address.parse::<SocketAddr>() {
            return Ok(vec![address]);
        }
        self.resolve_with(
            address.to_owned(),
            deadline,
            |address| address.to_socket_addrs().map(Iterator::collect),
            |work| {
                thread::Builder::new()
                    .name("completion-dns".to_owned())
                    .spawn(work)
                    .map(|_| ())
            },
        )
    }

    fn resolve_with(
        &self,
        address: String,
        deadline: RequestDeadline,
        resolve: impl FnOnce(String) -> io::Result<Vec<SocketAddr>> + Send + 'static,
        spawn: impl FnOnce(Box<dyn FnOnce() + Send>) -> io::Result<()>,
    ) -> Result<Vec<SocketAddr>, String> {
        deadline.check()?;
        self.active
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| "completion API address resolution is still finishing".to_owned())?;
        let permit = ResolverPermit(Arc::clone(&self.active));
        let (sender, receiver) = mpsc::sync_channel(1);
        // Only this closure owns the permit. Spawn failure and unwinding drop it too.
        let work = Box::new(move || {
            let _permit = permit;
            let result = resolve(address);
            let _ = sender.send(result);
        });
        spawn(work).map_err(|error| {
            format!("could not start completion API address resolution: {error}")
        })?;
        let result = receiver.recv_timeout(
            deadline
                .remaining()
                .map_err(|_| REQUEST_TIMEOUT_MESSAGE.to_owned())?,
        );
        classify_resolution_result(deadline, result)
    }
}

fn classify_resolution_result(
    deadline: RequestDeadline,
    result: Result<io::Result<Vec<SocketAddr>>, mpsc::RecvTimeoutError>,
) -> Result<Vec<SocketAddr>, String> {
    // A received result can race the deadline. It must never start a late connect.
    deadline.check()?;
    match result {
        Ok(result) => result.map_err(|error| format!("invalid completion API address: {error}")),
        Err(mpsc::RecvTimeoutError::Timeout) => Err(REQUEST_TIMEOUT_MESSAGE.to_owned()),
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            Err("completion API address resolution worker stopped unexpectedly".to_owned())
        }
    }
}

fn connect_addresses<T>(
    addresses: impl IntoIterator<Item = SocketAddr>,
    deadline: RequestDeadline,
    mut connect: impl FnMut(&SocketAddr, Duration) -> io::Result<T>,
) -> Result<T, String> {
    for address in addresses {
        let remaining = deadline
            .remaining()
            .map_err(|_| REQUEST_TIMEOUT_MESSAGE.to_owned())?;
        let result = connect(&address, remaining);
        deadline.check()?;
        if let Ok(stream) = result {
            return Ok(stream);
        }
    }
    deadline.finish(Err("completion API connection failed".to_owned()))
}

fn deadline_io<T>(
    deadline: RequestDeadline,
    mut operation: impl FnMut(Duration) -> io::Result<T>,
) -> io::Result<T> {
    loop {
        let result = operation(deadline.remaining()?);
        deadline.remaining()?;
        match result {
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::Interrupted
                        | io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                ) => {}
            result => return result,
        }
    }
}

struct DeadlineStream {
    stream: TcpStream,
    deadline: RequestDeadline,
}

impl Read for DeadlineStream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        deadline_io(self.deadline, |remaining| {
            self.stream.set_read_timeout(Some(remaining))?;
            self.stream.read(buffer)
        })
    }
}

impl Write for DeadlineStream {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        deadline_io(self.deadline, |remaining| {
            self.stream.set_write_timeout(Some(remaining))?;
            self.stream.write(buffer)
        })
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    File,
    OpenAiCompatible,
}

#[derive(Clone, Debug)]
pub struct ApiConfig {
    pub base_url: String,
    pub model: String,
    pub max_candidates: usize,
    pub temperature: f64,
}

#[derive(Debug)]
pub(crate) enum FimError {
    Http { status: u16, body: String },
    Request(String),
}

impl From<String> for FimError {
    fn from(message: String) -> Self {
        Self::Request(message)
    }
}

impl std::fmt::Display for FimError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Http { status, body } => {
                write!(f, "completion API returned HTTP {status}: {body}")
            }
            Self::Request(message) => f.write_str(message),
        }
    }
}

pub fn fim_prompt(prefix: &str, suffix: &str) -> String {
    format!("<|fim_prefix|>{prefix}<|fim_suffix|>{suffix}<|fim_middle|>")
}

pub fn validate_base_url(base_url: &str) -> Result<(), String> {
    parse_http_url(base_url).map(|_| ())
}

pub(crate) fn fim_request(
    base_url: &str,
    model: &str,
    prompt: &str,
    max_candidates: usize,
    temperature: f64,
) -> Result<Vec<String>, FimError> {
    let deadline = RequestDeadline::after(REQUEST_TIMEOUT);
    static RESOLVER: OnceLock<AddressResolver> = OnceLock::new();
    fim_request_with_deadline(
        base_url,
        model,
        prompt,
        max_candidates,
        temperature,
        deadline,
        RESOLVER.get_or_init(AddressResolver::default),
    )
}

fn fim_request_with_deadline(
    base_url: &str,
    model: &str,
    prompt: &str,
    max_candidates: usize,
    temperature: f64,
    deadline: RequestDeadline,
    resolver: &AddressResolver,
) -> Result<Vec<String>, FimError> {
    let result = (|| {
        deadline.check()?;
        let (host_header, address, path) = parse_http_url(base_url)?;
        let path = format!("{}/completions", path.trim_end_matches('/'));
        let body = serde_json::json!({
            "model": model,
            "prompt": prompt,
            "stream": false,
            "n": max_candidates,
            "max_tokens": 256,
            "temperature": temperature,
        })
        .to_string();
        deadline.check()?;
        let addresses = resolver.resolve(&address, deadline)?;
        let stream = connect_addresses(addresses, deadline, TcpStream::connect_timeout)?;
        let mut stream = DeadlineStream { stream, deadline };
        write!(
        stream,
        "POST {path} HTTP/1.1\r\nHost: {host_header}\r\nContent-Type: application/json\r\nAccept: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .map_err(|error| format!("completion API request failed: {error}"))?;
        deadline.check()?;
        let mut reader = BufReader::new(stream);
        let mut metadata_remaining = MAX_HTTP_METADATA_BYTES;
        let status = read_http_metadata_line(&mut reader, &mut metadata_remaining, "response")?;
        let status_code = status
            .split_whitespace()
            .nth(1)
            .and_then(|status| status.parse::<u16>().ok())
            .ok_or_else(|| "completion API returned an invalid HTTP status".to_owned())?;
        let mut content_length = None;
        let mut chunked = false;
        loop {
            deadline.check()?;
            let line = read_http_metadata_line(&mut reader, &mut metadata_remaining, "headers")?;
            if line == "\r\n" || line == "\n" {
                break;
            }
            if line.is_empty() {
                return Err("completion API response ended before headers completed"
                    .to_owned()
                    .into());
            }
            if let Some((name, value)) = line.split_once(':') {
                if name.eq_ignore_ascii_case("content-length") {
                    content_length = value.trim().parse::<usize>().ok();
                }
                if name.eq_ignore_ascii_case("transfer-encoding")
                    && value.to_ascii_lowercase().contains("chunked")
                {
                    chunked = true;
                }
            }
        }
        deadline.check()?;
        let bytes = if chunked {
            read_chunked(&mut reader, &mut metadata_remaining, deadline)?
        } else if let Some(length) = content_length {
            if length > MAX_RESPONSE_BYTES {
                return Err("completion API response exceeds 2 MiB".to_owned().into());
            }
            let mut bytes = vec![0; length];
            reader
                .read_exact(&mut bytes)
                .map_err(|error| format!("completion API response body failed: {error}"))?;
            bytes
        } else {
            let mut bytes = Vec::new();
            reader
                .take((MAX_RESPONSE_BYTES + 1) as u64)
                .read_to_end(&mut bytes)
                .map_err(|error| format!("completion API response body failed: {error}"))?;
            if bytes.len() > MAX_RESPONSE_BYTES {
                return Err("completion API response exceeds 2 MiB".to_owned().into());
            }
            bytes
        };
        deadline.check()?;
        if !(200..300).contains(&status_code) {
            return Err(FimError::Http {
                status: status_code,
                body: String::from_utf8_lossy(&bytes).into_owned(),
            });
        }
        let response: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|error| format!("completion API returned invalid JSON: {error}"))?;
        let choices = response
            .get("choices")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| "completion API response is missing choices".to_owned())?;
        let mut seen = HashSet::new();
        let candidates = choices
            .iter()
            .filter_map(|choice| choice.get("text").and_then(serde_json::Value::as_str))
            .map(strip_fim_end_marker)
            .filter(|text| !text.trim().is_empty())
            .filter(|text| seen.insert((*text).to_owned()))
            .map(str::to_owned)
            .collect::<Vec<_>>();
        if candidates.is_empty() {
            return Err("completion API returned an empty completion"
                .to_owned()
                .into());
        }
        Ok(candidates)
    })();
    // The backend return is the deadline boundary; channel/UI delivery comes later.
    deadline.check()?;
    result
}

#[cfg(test)]
pub(crate) fn fim_request_with_timeout(
    config: &ApiConfig,
    prompt: &str,
    timeout: Duration,
) -> Result<Vec<String>, String> {
    fim_request_with_deadline(
        &config.base_url,
        &config.model,
        prompt,
        config.max_candidates,
        config.temperature,
        RequestDeadline::after(timeout),
        &AddressResolver::default(),
    )
    .map_err(|error| error.to_string())
}

pub fn context(document: &Document, cursor: usize) -> io::Result<(String, String)> {
    let mut prefix_start = cursor;
    let mut line_breaks = 0;
    let prefix_floor = cursor.saturating_sub(FIM_PREFIX_BYTES);
    while prefix_start > prefix_floor {
        prefix_start -= 1;
        if document.byte(prefix_start)? == b'\n' {
            line_breaks += 1;
            if line_breaks > FIM_PREFIX_LINES {
                prefix_start += 1;
                break;
            }
        }
    }
    while prefix_start < cursor && document.byte(prefix_start)? & 0xc0 == 0x80 {
        prefix_start += 1;
    }

    let mut suffix_end = cursor;
    let suffix_limit = document
        .len()
        .min(cursor.saturating_add(FIM_CONTEXT_BYTES - FIM_PREFIX_BYTES));
    line_breaks = 0;
    while suffix_end < suffix_limit {
        if document.byte(suffix_end)? == b'\n' {
            line_breaks += 1;
            if line_breaks > FIM_SUFFIX_LINES {
                break;
            }
        }
        suffix_end += 1;
    }
    if suffix_end < document.len() {
        while suffix_end > cursor && document.byte(suffix_end)? & 0xc0 == 0x80 {
            suffix_end -= 1;
        }
    }
    Ok((
        document.text(prefix_start..cursor)?,
        document.text(cursor..suffix_end)?,
    ))
}

fn strip_fim_end_marker(text: &str) -> &str {
    [
        "<|fim_suffix|>",
        "<|fim_middle|>",
        "<|fim_pad|>",
        "<|endoftext|>",
        "<|im_end|>",
    ]
    .into_iter()
    .find_map(|marker| text.strip_suffix(marker))
    .unwrap_or(text)
}

fn read_http_metadata_line(
    reader: &mut impl BufRead,
    remaining: &mut usize,
    stage: &str,
) -> Result<String, String> {
    let mut bytes = Vec::new();
    reader
        .take((*remaining + 1) as u64)
        .read_until(b'\n', &mut bytes)
        .map_err(|error| format!("completion API {stage} failed: {error}"))?;
    if bytes.len() > *remaining {
        return Err("completion API HTTP metadata exceeds 64 KiB".to_owned());
    }
    *remaining -= bytes.len();
    String::from_utf8(bytes).map_err(|error| format!("completion API {stage} failed: {error}"))
}

fn read_chunked(
    reader: &mut impl BufRead,
    metadata_remaining: &mut usize,
    deadline: RequestDeadline,
) -> Result<Vec<u8>, String> {
    let mut output = Vec::new();
    loop {
        deadline.check()?;
        let line = read_http_metadata_line(reader, metadata_remaining, "chunk header")?;
        let size = usize::from_str_radix(line.trim().split(';').next().unwrap_or(""), 16)
            .map_err(|_| "completion API returned invalid chunked data".to_owned())?;
        if size == 0 {
            break;
        }
        if output.len().saturating_add(size) > MAX_RESPONSE_BYTES {
            return Err("completion API response exceeds 2 MiB".to_owned());
        }
        let old_len = output.len();
        output.resize(old_len + size, 0);
        reader
            .read_exact(&mut output[old_len..])
            .map_err(|error| format!("completion API chunk body failed: {error}"))?;
        let mut ending = [0; 2];
        reader
            .read_exact(&mut ending)
            .map_err(|error| format!("completion API chunk ending failed: {error}"))?;
        if ending != *b"\r\n" {
            return Err("completion API returned invalid chunk ending".to_owned());
        }
    }
    Ok(output)
}

#[cfg(test)]
pub(crate) mod deadline_tests;

fn parse_http_url(base_url: &str) -> Result<(String, String, String), String> {
    let remainder = base_url
        .strip_prefix("http://")
        .ok_or_else(|| "completion API base-url must use http://".to_owned())?;
    if remainder.contains(['?', '#', '@']) {
        return Err(
            "completion API base-url must not contain query, fragment, or credentials".to_owned(),
        );
    }
    let (authority, path) = remainder
        .split_once('/')
        .map_or((remainder, ""), |(authority, path)| (authority, path));
    if authority.is_empty() {
        return Err("completion API base-url is missing a host".to_owned());
    }
    let (host, port) = if authority.starts_with('[') {
        let end = authority
            .find(']')
            .ok_or_else(|| "completion API base-url has an invalid IPv6 host".to_owned())?;
        let host = &authority[..=end];
        let port = authority[end + 1..]
            .strip_prefix(':')
            .unwrap_or("80")
            .parse::<u16>()
            .map_err(|_| "completion API base-url has an invalid port".to_owned())?;
        (host, port)
    } else if let Some((host, port)) = authority.rsplit_once(':') {
        if host.contains(':') {
            return Err("IPv6 completion API hosts must be enclosed in brackets".to_owned());
        }
        (
            host,
            port.parse::<u16>()
                .map_err(|_| "completion API base-url has an invalid port".to_owned())?,
        )
    } else {
        (authority, 80)
    };
    if host.is_empty() {
        return Err("completion API base-url is missing a host".to_owned());
    }
    let host_header = if authority.ends_with(":80") || !authority.contains(':') {
        host.to_owned()
    } else {
        format!("{host}:{port}")
    };
    Ok((host_header, format!("{host}:{port}"), format!("/{path}")))
}

pub struct Candidates {
    data: File,
    index: File,
    count: usize,
    bytes_len: usize,
}
impl Candidates {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            data: scratch()?,
            index: scratch()?,
            count: 0,
            bytes_len: 0,
        })
    }
    pub fn len(&self) -> usize {
        self.count
    }
    pub fn range(&self, index: usize) -> io::Result<Range<usize>> {
        let mut bytes = [0; 16];
        self.index.read_exact_at(&mut bytes, (index * 16) as u64)?;
        let start = u64::from_le_bytes(bytes[..8].try_into().unwrap()) as usize;
        let end = u64::from_le_bytes(bytes[8..].try_into().unwrap()) as usize;
        Ok(start..end)
    }
    pub fn matches(
        &self,
        index: usize,
        document: &Document,
        range: Range<usize>,
    ) -> io::Result<bool> {
        let stored = self.range(index)?;
        if stored.len() != range.len() {
            return Ok(false);
        }
        document.matches_file(range, &self.data, stored.start)
    }
    pub fn add(&mut self, document: &Document, range: Range<usize>) -> io::Result<()> {
        for index in 0..self.count {
            if self.matches(index, document, range.clone())? {
                return Ok(());
            }
        }
        document.copy_to(range.clone(), &mut self.data)?;
        self.index
            .write_all(&(self.bytes_len as u64).to_le_bytes())?;
        self.bytes_len += range.len();
        self.index
            .write_all(&(self.bytes_len as u64).to_le_bytes())?;
        self.count += 1;
        Ok(())
    }
    pub fn selected_file(&self, index: usize) -> io::Result<File> {
        let range = self.range(index)?;
        let mut output = scratch()?;
        let mut buffer = [0; PAGE_BYTES];
        let mut at = range.start;
        while at < range.end {
            let count = (range.end - at).min(buffer.len());
            self.data.read_exact_at(&mut buffer[..count], at as u64)?;
            output.write_all(&buffer[..count])?;
            at += count;
        }
        Ok(output)
    }
    pub fn preview(&self, selected: usize) -> io::Result<String> {
        let mut result = Vec::new();
        // The popup is a window; Tab still visits every stored candidate.
        for index in selected.saturating_sub(2)..self.count.min(selected + 6) {
            let range = self.range(index)?;
            let mut bytes = vec![0; range.len().min(80)];
            self.data.read_exact_at(&mut bytes, range.start as u64)?;
            let valid = match std::str::from_utf8(&bytes) {
                Ok(text) => text.len(),
                Err(error) => error.valid_up_to(),
            };
            let text = String::from_utf8_lossy(&bytes[..valid]);
            let suffix = if valid < range.len() { "…" } else { "" };
            result.push(if index == selected {
                format!("[{text}{suffix}]")
            } else {
                format!("{text}{suffix}")
            });
        }
        Ok(result.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Cursor, net::TcpListener, thread};

    fn document(text: &str) -> Document {
        Document::read_from(
            &mut Cursor::new(text.as_bytes()),
            std::path::Path::new("completion-context.txt"),
        )
        .unwrap()
    }

    #[test]
    fn duplicate_lookups_preserve_candidate_and_index_append_positions() -> io::Result<()> {
        use std::io::Seek;
        let doc = document("aaBBBaa日本");
        let mut candidates = Candidates::new()?;
        candidates.add(&doc, 0..2)?;
        candidates.add(&doc, 2..5)?;
        candidates.add(&doc, 5..7)?;
        assert_eq!(candidates.len(), 2);
        // Another scan during add() would hide a displaced index cursor.
        assert_eq!(candidates.index.stream_position()?, 32);
        assert_eq!(candidates.data.stream_position()?, 5);
        assert_eq!(candidates.range(0)?, 0..2);
        candidates.add(&doc, 7..13)?;
        assert_eq!(candidates.len(), 3);
        for (index, (range, text)) in [(0..2, "aa"), (2..5, "BBB"), (5..11, "日本")]
            .into_iter()
            .enumerate()
        {
            assert_eq!(candidates.range(index)?, range);
            let mut file = candidates.selected_file(index)?;
            file.rewind()?;
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)?;
            assert_eq!(bytes, text.as_bytes());
        }
        Ok(())
    }

    #[test]
    fn fim_prompt_uses_prefix_suffix_middle_order() {
        assert_eq!(
            fim_prompt("before", "after"),
            "<|fim_prefix|>before<|fim_suffix|>after<|fim_middle|>"
        );
    }

    #[test]
    fn context_splits_at_cursor_and_preserves_utf8() {
        let doc = document("前行\r\n関数🙂終わり\n次行");
        let cursor = "前行\r\n関数".len();
        let (prefix, suffix) = context(&doc, cursor).unwrap();
        assert_eq!(prefix, "前行\r\n関数");
        assert_eq!(suffix, "🙂終わり\n次行");
    }

    #[test]
    fn context_is_bounded_and_cuts_at_utf8_boundaries() {
        let text = format!("{}🙂{}", "x".repeat(FIM_PREFIX_BYTES), "y".repeat(9000));
        let doc = document(&text);
        let cursor = FIM_PREFIX_BYTES;
        let (prefix, suffix) = context(&doc, cursor).unwrap();
        assert!(prefix.len() <= FIM_PREFIX_BYTES);
        assert!(prefix.is_char_boundary(prefix.len()));
        assert!(suffix.len() <= FIM_CONTEXT_BYTES - FIM_PREFIX_BYTES);
        assert!(suffix.is_char_boundary(suffix.len()));
        assert!(prefix.len() + suffix.len() <= FIM_CONTEXT_BYTES);
    }

    #[test]
    fn base_url_requires_http_and_rejects_credentials_and_query() {
        assert!(validate_base_url("http://127.0.0.1:8888/v1").is_ok());
        assert!(validate_base_url("https://127.0.0.1/v1").is_err());
        assert!(validate_base_url("http://user@127.0.0.1/v1").is_err());
        assert!(validate_base_url("http://127.0.0.1/v1?token=x").is_err());
    }

    fn completion_with_response(response: String) -> Result<Vec<String>, String> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            stream
                .set_write_timeout(Some(Duration::from_secs(5)))
                .unwrap();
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
            // Oversized responses may be rejected before the server finishes writing.
            let _ = stream.write_all(response.as_bytes());
        });
        let result = fim_request(
            &format!("http://{address}/v1"),
            "local-coder",
            "prompt",
            DEFAULT_FIM_CANDIDATE_COUNT,
            DEFAULT_FIM_TEMPERATURE,
        );
        server.join().unwrap();
        result.map_err(|error| error.to_string())
    }

    #[test]
    fn http_metadata_reader_stops_at_the_budget_without_a_newline() {
        let mut reader = Cursor::new(vec![b'x'; MAX_HTTP_METADATA_BYTES * 2]);
        let mut remaining = MAX_HTTP_METADATA_BYTES;
        let error = read_http_metadata_line(&mut reader, &mut remaining, "headers").unwrap_err();
        assert!(error.contains("HTTP metadata exceeds 64 KiB"), "{error}");
        assert_eq!(reader.position(), (MAX_HTTP_METADATA_BYTES + 1) as u64);
    }

    #[test]
    fn completion_request_rejects_oversized_metadata_lines_without_newlines() {
        let padding = "x".repeat(MAX_HTTP_METADATA_BYTES + 1);
        for prefix in [
            "HTTP/1.1 200 ",
            "HTTP/1.1 200 OK\r\nX-Padding: ",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n0;padding=",
        ] {
            let error = completion_with_response(format!("{prefix}{padding}")).unwrap_err();
            assert!(error.contains("HTTP metadata exceeds 64 KiB"), "{error}");
        }
    }

    #[test]
    fn completion_request_accepts_the_metadata_limit_and_rejects_one_more_byte() {
        let body = r#"{"choices":[{"text":"ok"}]}"#;
        let headers = format!("Content-Length: {}\r\n", body.len());
        for field in ["status", "header", "chunk"] {
            for extra in 0..=1 {
                let response = match field {
                    "status" => {
                        let base = format!("HTTP/1.1 200 \r\n{headers}\r\n");
                        let padding = "x".repeat(MAX_HTTP_METADATA_BYTES - base.len() + extra);
                        format!("HTTP/1.1 200 {padding}\r\n{headers}\r\n{body}")
                    }
                    "header" => {
                        let base = format!("HTTP/1.1 200 OK\r\n{headers}X-Padding: \r\n\r\n");
                        let padding = "x".repeat(MAX_HTTP_METADATA_BYTES - base.len() + extra);
                        format!("HTTP/1.1 200 OK\r\n{headers}X-Padding: {padding}\r\n\r\n{body}")
                    }
                    _ => {
                        let head = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";
                        let base = format!("{head}{:x};padding=\r\n0\r\n", body.len());
                        let padding = "x".repeat(MAX_HTTP_METADATA_BYTES - base.len() + extra);
                        format!(
                            "{head}{:x};padding={padding}\r\n{body}\r\n0\r\n\r\n",
                            body.len()
                        )
                    }
                };
                let result = completion_with_response(response);
                if extra == 0 {
                    assert_eq!(result.unwrap(), ["ok"], "{field}");
                } else {
                    let error = result.unwrap_err();
                    assert!(
                        error.contains("HTTP metadata exceeds 64 KiB"),
                        "{field}: {error}"
                    );
                }
            }
        }
    }

    #[test]
    fn completion_request_counts_all_header_lines_toward_the_metadata_limit() {
        let body = r#"{"choices":[{"text":"ok"}]}"#;
        let mut response = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n", body.len());
        while response.len() <= MAX_HTTP_METADATA_BYTES {
            response.push_str("X:a\r\n");
        }
        response.push_str(&format!("\r\n{body}"));
        let error = completion_with_response(response).unwrap_err();
        assert!(error.contains("HTTP metadata exceeds 64 KiB"), "{error}");
    }

    #[test]
    fn completion_request_limits_tiny_chunk_metadata_below_the_body_limit() {
        let json = r#"{"choices":[{"text":"ok"}]}"#;
        let chunk_count = MAX_HTTP_METADATA_BYTES / 3 + 1;
        let body = format!("{}{json}", " ".repeat(chunk_count - json.len()));
        assert!(body.len() < MAX_RESPONSE_BYTES);
        let mut response = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_owned();
        for byte in body.bytes() {
            response.push_str("1\r\n");
            response.push(char::from(byte));
            response.push_str("\r\n");
        }
        response.push_str("0\r\n\r\n");
        let error = completion_with_response(response).unwrap_err();
        assert!(error.contains("HTTP metadata exceeds 64 KiB"), "{error}");
    }

    #[test]
    fn completion_request_preserves_the_body_limit_for_all_response_framing() {
        let prefix = r#"{"choices":[{"text":""#;
        let suffix = r#""}]}"#;
        for extra in 0..=1 {
            let text = "x".repeat(MAX_RESPONSE_BYTES - prefix.len() - suffix.len() + extra);
            let body = format!("{prefix}{text}{suffix}");
            for framing in ["length", "chunked", "eof"] {
                let response = match framing {
                    "length" => format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                        body.len()
                    ),
                    "chunked" => format!(
                        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{body}\r\n0\r\n\r\n",
                        body.len()
                    ),
                    _ => format!("HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{body}"),
                };
                let result = completion_with_response(response);
                if extra == 0 {
                    assert_eq!(result.unwrap(), [text.as_str()], "{framing}");
                } else {
                    let error = result.unwrap_err();
                    assert!(
                        error.contains("response exceeds 2 MiB"),
                        "{framing}: {error}"
                    );
                }
            }
        }
    }

    #[test]
    fn completion_request_posts_model_and_fim_prompt_to_completions() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request_line = String::new();
            reader.read_line(&mut request_line).unwrap();
            assert_eq!(request_line.trim(), "POST /v1/completions HTTP/1.1");
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                if line.to_ascii_lowercase().starts_with("content-length:") {
                    length = line.split(':').nth(1).unwrap().trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(body["model"], "local-coder");
            assert_eq!(body["stream"], false);
            assert_eq!(body["n"], 5);
            assert_eq!(body["temperature"], 0.7);
            assert_eq!(
                body["prompt"],
                "<|fim_prefix|>a<|fim_suffix|>b<|fim_middle|>"
            );
            let response = r#"{"choices":[{"index":0,"text":"c<|fim_suffix|>"},{"index":1,"text":"c<|fim_middle|>"},{"index":2,"text":"d<|fim_suffix|>"}]}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",
                response.len()
            )
            .unwrap();
        });
        let result = fim_request(
            &format!("http://{address}/v1"),
            "local-coder",
            &fim_prompt("a", "b"),
            5,
            0.7,
        )
        .unwrap();
        server.join().unwrap();
        assert_eq!(result, ["c", "d"]);
    }

    #[test]
    fn completion_request_reports_http_json_and_empty_response_errors() {
        for (status, body, expected) in [
            ("500 Error", "oops", "HTTP 500"),
            ("200 OK", "not-json", "invalid JSON"),
            (
                "200 OK",
                r#"{"choices":[{"text":"  "}]}"#,
                "empty completion",
            ),
        ] {
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let error = completion_with_response(response).unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
    }
}
