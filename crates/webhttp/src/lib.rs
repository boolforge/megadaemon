// ! MegaDaemon - the HTTP and SSE core of the conversations.
//!
// ! WHY A CRATE OF ITS OWN
//! ----------------------
// ! MEASURED (2026-12-04): the module that talks to the cloud only had a GET:
// ! without a POST and without a reader of streams NOTHING could be sent to
// ! any service.  The rules that decide how a request is built, how much of
// ! the answer may be read and how a secret is shown live in a layer that
// ! does NOT need the device: this crate is that layer, and it is tested
//! with a local server (`tests/local_server.rs`) that never touches the
//! network.
//!
// ! WHAT IT OFFERS
//! --------------
//! * `Request`: a method, a URL, headers, cookies and a body.
//! * `Transport`: where the bytes come from.  `TcpTransport` speaks plain
// !   HTTP/1.1 (the tests use it); the daemon plugs its own transport (the
//!   `curl` of the device, whose TLS fingerprint Cloudflare accepts).
//! * `SseReader`: an iterator over the events of a `text/event-stream`.
//! * `describe_headers`: the names of the headers and, for the secrets,
//!   only their fingerprint (`sha16`).  A cookie never reaches a log.

pub mod sse;

pub use sse::{SseEvent, SseParser, SseReader};

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

// / The limits of a request: how long it can take and how much it can read.
#[derive(Clone, Debug)]
pub struct Limits {
    // / The deadline of the whole request, in milliseconds.
    pub timeout_ms: u64,
    // / The cap of the bytes that may be read from the answer.
    pub max_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            timeout_ms: 30_000,
            max_bytes: 4 * 1024 * 1024,
        }
    }
}

impl Limits {
    // / The limits of a request.
    pub fn new(timeout_ms: u64, max_bytes: usize) -> Limits {
        Limits {
            timeout_ms,
            max_bytes,
        }
    }
}

// / The failures of a request.
///
// /IMPORTANT: no variant of this error ever carries the request.  The
// / message of a failure names the host and the reason; a cookie, a token or
// / a key never reach a log through it.
#[derive(Clone, Debug)]
pub enum HttpError {
    // / The deadline passed before the answer arrived.
    Timeout,
    // / The answer was bigger than the cap.
    TooLarge {
        // / The cap that was exceeded.
        limit: usize,
    },
    // /The connection failed.
    Io(String),
    // / The URL cannot be used.
    BadUrl(String),
    // / The answer is not an HTTP answer.
    BadResponse(String),
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HttpError::Timeout => write!(f, "timeout"),
            HttpError::TooLarge { limit } => {
                write!(f, "the answer is bigger than the cap of {} bytes", limit)
            }
            HttpError::Io(m) => write!(f, "network error: {}", m),
            HttpError::BadUrl(m) => write!(f, "bad url: {}", m),
            HttpError::BadResponse(m) => write!(f, "bad answer: {}", m),
        }
    }
}

impl std::error::Error for HttpError {}

// / A request: a method, a URL, headers, cookies and a body.
#[derive(Clone, Debug, Default)]
pub struct Request {
    // /The method (POST, GET, ...).
    pub method: String,
    // /The URL.
    pub url: String,
    // / The headers, in the order they are sent.
    pub headers: Vec<(String, String)>,
    // / The body.
    pub body: Vec<u8>,
}

impl Request {
    // / A POST with no body.
    pub fn post(url: &str) -> Request {
        Request {
            method: "POST".to_string(),
            url: url.to_string(),
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    // / A GET with no body.
    pub fn get(url: &str) -> Request {
        Request {
            method: "GET".to_string(),
            url: url.to_string(),
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    /// Adds a header (the same name may be repeated: `Cookie` does not).
    pub fn header(mut self, name: &str, value: &str) -> Request {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    // / Adds a JSON body (and the content type that goes with it).
    pub fn json(mut self, body: &str) -> Request {
        self.body = body.as_bytes().to_vec();
        self.header("Content-Type", "application/json")
    }

    /// Adds a raw body.
    pub fn bytes(mut self, body: Vec<u8>) -> Request {
        self.body = body;
        self
    }

    // / The name of a header (case does not matter).
    pub fn has_header(&self, name: &str) -> bool {
        self.headers
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case(name))
    }

    // / The request in the wire format (HTTP/1.1).
    pub fn render(&self) -> Vec<u8> {
        let (host, port, path) =
            partir_url(&self.url).unwrap_or((String::new(), 80, "/".to_string()));
        let mut out = Vec::new();
        out.extend_from_slice(format!("{} {} HTTP/1.1\r\n", self.method, path).as_bytes());
        if !self.has_header("Host") && !host.is_empty() {
            let default_port = if self.url.starts_with("https://") {
                443
            } else {
                80
            };
            let host_header = if port == default_port {
                host.clone()
            } else {
                format!("{}:{}", host, port)
            };
            out.extend_from_slice(format!("Host: {}\r\n", host_header).as_bytes());
        }
        for (n, v) in &self.headers {
            out.extend_from_slice(format!("{}: {}\r\n", n, v).as_bytes());
        }
        if !self.has_header("Content-Length") {
            out.extend_from_slice(format!("Content-Length: {}\r\n", self.body.len()).as_bytes());
        }
        out.extend_from_slice(b"Connection: close\r\n\r\n");
        out.extend_from_slice(&self.body);
        out
    }
}

// / Splits a URL into (host, port, path).
///
// / The reason of a failure NEVER carries the URL itself: a URL may hold a
/// token in its query.
pub fn partir_url(url: &str) -> Result<(String, u16, String), HttpError> {
    let rest = if let Some(r) = url.strip_prefix("http://") {
        r
    } else if let Some(r) = url.strip_prefix("https://") {
        r
    } else {
        return Err(HttpError::BadUrl(
            "the url must start with http:// or https://".to_string(),
        ));
    };
    let (host_port, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let default_port: u16 = if url.starts_with("https://") { 443 } else { 80 };
    let (host, port) = match host_port.rfind(':') {
        Some(i) => {
            let tail = &host_port[i + 1..];
            if !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit()) {
                (
                    host_port[..i].to_string(),
                    tail.parse::<u16>().unwrap_or(default_port),
                )
            } else {
                (host_port.to_string(), default_port)
            }
        }
        None => (host_port.to_string(), default_port),
    };
    if host.is_empty() {
        return Err(HttpError::BadUrl("the url has no host".to_string()));
    }
    Ok((host, port, path.to_string()))
}

// / The head of an answer: the status and the headers.
#[derive(Clone, Debug, Default)]
pub struct Head {
    // / The status code.
    pub status: u16,
    // / The headers of the answer.
    pub headers: Vec<(String, String)>,
}

impl Head {
    // / The value of a header (case does not matter).
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

// / A whole answer: the status, the headers and the body.
#[derive(Clone, Debug, Default)]
pub struct Response {
    // / The status code.
    pub status: u16,
    // / The headers of the answer.
    pub headers: Vec<(String, String)>,
    // / The body.
    pub body: Vec<u8>,
}

impl Response {
    // / The body as text.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    // / The value of a header (case does not matter).
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

// / A source of bytes: the body of an answer, chunk by chunk.
pub trait ChunkReader {
    /// The next chunk of the body.  `Ok(None)`: the body ended.
    fn read_chunk(&mut self, max: usize) -> Result<Option<Vec<u8>>, HttpError>;
}

// /Where the bytes of a request come from.
///
/// The daemon plugs here its own transport (the `curl` of the device: the
// / fingerprint of its TLS is the one Cloudflare accepts).  The tests use
/// `TcpTransport`, which speaks plain HTTP/1.1 against a local server.
pub trait Transport {
    // / Opens the request and returns the head of the answer and the stream of
    /// its body.
    fn open(
        &self,
        req: &Request,
        limits: &Limits,
    ) -> Result<(Head, Box<dyn ChunkReader>), HttpError>;
}

// / The transport of plain HTTP/1.1 over TCP.
pub struct TcpTransport;

impl Transport for TcpTransport {
    fn open(
        &self,
        req: &Request,
        limits: &Limits,
    ) -> Result<(Head, Box<dyn ChunkReader>), HttpError> {
        let (host, port, _) = partir_url(&req.url)?;
        let addr = format!("{}:{}", host, port);
        let mut stream = TcpStream::connect(&addr).map_err(|e| HttpError::Io(e.to_string()))?;
        let t = Duration::from_millis(limits.timeout_ms.max(1));
        let _ = stream.set_read_timeout(Some(t));
        let _ = stream.set_write_timeout(Some(t));
        let _ = stream.set_nodelay(true);
        stream
            .write_all(&req.render())
            .map_err(|e| HttpError::Io(e.to_string()))?;
        let mut pending = Vec::new();
        let head = read_head(&mut stream, &mut pending, limits)?;
        let chunked = head
            .header("Transfer-Encoding")
            .map(|v| v.to_ascii_lowercase().contains("chunked"))
            .unwrap_or(false);
        let remaining = head
            .header("Content-Length")
            .and_then(|v| v.trim().parse::<usize>().ok());
        let reader = TcpChunkReader {
            stream,
            pending,
            remaining: if chunked { None } else { remaining },
            chunked,
            chunk_left: 0,
            done: false,
            max: limits.max_bytes,
            read: 0,
        };
        Ok((head, Box::new(reader)))
    }
}

/// Reads the head of the answer (the bytes that were read go to `pending`).
fn read_head(
    stream: &mut TcpStream,
    pending: &mut Vec<u8>,
    limits: &Limits,
) -> Result<Head, HttpError> {
    const MAX_HEAD: usize = 64 * 1024;
    let mut raw: Vec<u8> = Vec::new();
    let deadline = Instant::now() + Duration::from_millis(limits.timeout_ms.max(1));
    loop {
        if let Some(pos) = find_head_end(&raw) {
            let head_bytes: Vec<u8> = raw[..pos].to_vec();
            *pending = raw[pos + 4..].to_vec();
            return parse_head(&head_bytes);
        }
        if raw.len() > MAX_HEAD {
            return Err(HttpError::BadResponse(
                "the head of the answer is too big".to_string(),
            ));
        }
        if Instant::now() > deadline {
            return Err(HttpError::Timeout);
        }
        let mut chunk = [0u8; 4096];
        let n = stream.read(&mut chunk).map_err(io_error)?;
        if n == 0 {
            return Err(HttpError::BadResponse(
                "the connection closed before the head".to_string(),
            ));
        }
        raw.extend_from_slice(&chunk[..n]);
    }
}

/// The position of the end of the head (`\r\n\r\n`).
pub fn find_head_end(raw: &[u8]) -> Option<usize> {
    raw.windows(4).position(|w| w == b"\r\n\r\n")
}

// / Parses the head of an answer (the bytes up to the blank line).
pub fn parse_head(raw: &[u8]) -> Result<Head, HttpError> {
    let text = String::from_utf8_lossy(raw).into_owned();
    let mut lines = text.split("\r\n");
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let _version = parts.next();
    let status = parts
        .next()
        .and_then(|c| c.parse::<u16>().ok())
        .ok_or_else(|| HttpError::BadResponse("the answer has no status".to_string()))?;
    let mut headers = Vec::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let Some(i) = line.find(':') else {
            continue;
        };
        let name = line[..i].trim().to_string();
        let value = line[i + 1..].trim().to_string();
        headers.push((name, value));
    }
    Ok(Head { status, headers })
}

// / The body of an answer, over TCP.
struct TcpChunkReader {
    stream: TcpStream,
    pending: Vec<u8>,
    remaining: Option<usize>,
    chunked: bool,
    chunk_left: usize,
    done: bool,
    max: usize,
    read: usize,
}

impl TcpChunkReader {
    // / Reads one line (without the end of line) from the body.
    fn read_line(&mut self) -> Result<String, HttpError> {
        loop {
            if let Some(i) = self.pending.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = self.pending.drain(..=i).collect();
                let mut s = String::from_utf8_lossy(&line).into_owned();
                while s.ends_with('\n') || s.ends_with('\r') {
                    s.pop();
                }
                return Ok(s);
            }
            if self.pending.len() > 16 * 1024 {
                return Err(HttpError::BadResponse(
                    "a line of the body is too big".to_string(),
                ));
            }
            let mut chunk = [0u8; 4096];
            let n = self.stream.read(&mut chunk).map_err(io_error)?;
            if n == 0 {
                let out = String::from_utf8_lossy(&self.pending).into_owned();
                self.pending.clear();
                return Ok(out);
            }
            self.pending.extend_from_slice(&chunk[..n]);
        }
    }

    /// Reads exactly `n` bytes (or less if the connection ends).
    fn read_exact_bytes(&mut self, n: usize) -> Result<Vec<u8>, HttpError> {
        let mut out = Vec::new();
        while out.len() < n {
            if !self.pending.is_empty() {
                let take = (n - out.len()).min(self.pending.len());
                out.extend_from_slice(&self.pending[..take]);
                self.pending.drain(..take);
                continue;
            }
            let mut chunk = vec![0u8; (n - out.len()).min(8192)];
            let read = self.stream.read(&mut chunk).map_err(io_error)?;
            if read == 0 {
                break;
            }
            chunk.truncate(read);
            out.extend_from_slice(&chunk);
        }
        Ok(out)
    }
}

impl ChunkReader for TcpChunkReader {
    fn read_chunk(&mut self, max: usize) -> Result<Option<Vec<u8>>, HttpError> {
        if self.done || max == 0 {
            return Ok(None);
        }
        let mut out: Vec<u8> = Vec::new();
        while out.len() < max {
            if !self.pending.is_empty() {
                let take = (max - out.len()).min(self.pending.len());
                out.extend_from_slice(&self.pending[..take]);
                self.pending.drain(..take);
                continue;
            }
            if self.chunked {
                if self.chunk_left == 0 {
                    let line = self.read_line()?;
                    let size =
                        usize::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16)
                            .map_err(|_| {
                                HttpError::BadResponse("the chunked body is broken".to_string())
                            })?;
                    if size == 0 {
                        self.done = true;
                        break;
                    }
                    self.chunk_left = size;
                }
                let take = (max - out.len()).min(self.chunk_left);
                let data = self.read_exact_bytes(take)?;
                if data.is_empty() {
                    self.done = true;
                    break;
                }
                self.chunk_left -= data.len();
                out.extend_from_slice(&data);
                continue;
            }
            if let Some(rem) = self.remaining {
                if rem == 0 {
                    self.done = true;
                    break;
                }
                let take = (max - out.len()).min(rem);
                let data = self.read_exact_bytes(take)?;
                if data.is_empty() {
                    self.done = true;
                    break;
                }
                self.remaining = Some(rem - data.len());
                out.extend_from_slice(&data);
                continue;
            }
            let mut chunk = vec![0u8; (max - out.len()).min(8192)];
            let read = self.stream.read(&mut chunk).map_err(io_error)?;
            if read == 0 {
                self.done = true;
                break;
            }
            chunk.truncate(read);
            out.extend_from_slice(&chunk);
        }
        self.read += out.len();
        if self.read > self.max {
            return Err(HttpError::TooLarge { limit: self.max });
        }
        if out.is_empty() {
            Ok(None)
        } else {
            Ok(Some(out))
        }
    }
}

// / A body that is already in memory.
pub struct MemoryChunkReader {
    data: Vec<u8>,
    pos: usize,
}

impl MemoryChunkReader {
    // / A reader over a body that is already in memory.
    pub fn new(data: Vec<u8>) -> MemoryChunkReader {
        MemoryChunkReader { data, pos: 0 }
    }
}

impl ChunkReader for MemoryChunkReader {
    fn read_chunk(&mut self, max: usize) -> Result<Option<Vec<u8>>, HttpError> {
        if self.pos >= self.data.len() {
            return Ok(None);
        }
        let end = (self.pos + max.max(1)).min(self.data.len());
        let out = self.data[self.pos..end].to_vec();
        self.pos = end;
        Ok(Some(out))
    }
}

// / Turns an IO error into the error of the crate.
///
// / A read that runs out of time is a timeout and nothing else.
fn io_error(e: std::io::Error) -> HttpError {
    match e.kind() {
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => HttpError::Timeout,
        _ => HttpError::Io(e.to_string()),
    }
}

// / Sends a request and reads the whole answer.
pub fn post(t: &dyn Transport, req: &Request, limits: &Limits) -> Result<Response, HttpError> {
    let (head, mut body) = t.open(req, limits)?;
    let mut buf: Vec<u8> = Vec::new();
    loop {
        let chunk = body.read_chunk(16 * 1024)?;
        let Some(chunk) = chunk else {
            break;
        };
        if buf.len() + chunk.len() > limits.max_bytes {
            return Err(HttpError::TooLarge {
                limit: limits.max_bytes,
            });
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(Response {
        status: head.status,
        headers: head.headers,
        body: buf,
    })
}

// / Sends a request and returns the head of the answer plus the iterator of
// / the events of its stream.
pub fn post_sse(
    t: &dyn Transport,
    req: &Request,
    limits: &Limits,
) -> Result<(Head, SseReader), HttpError> {
    let (head, body) = t.open(req, limits)?;
    Ok((head, SseReader::new(body, limits.clone())))
}

// / The headers that carry a secret: their value is NEVER printed.
pub const CABECERAS_SECRETAS: &[&str] = &[
    "cookie",
    "set-cookie",
    "authorization",
    "proxy-authorization",
    "x-api-key",
    "x-auth-token",
    "x-ds-pow-response",
    "x-csrf-token",
];

// / True when a header carries a secret.
pub fn es_secreta(name: &str) -> bool {
    CABECERAS_SECRETAS
        .iter()
        .any(|s| name.eq_ignore_ascii_case(s))
}

// / The fingerprint of a secret: the first 16 hex digits of its SHA-256.
///
// / It tells one secret from another without showing any of them.
pub fn sha16(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(data);
    let full = h.finalize();
    let mut out = String::with_capacity(16);
    for byte in full.iter().take(8) {
        out.push_str(&format!("{:02x}", byte));
    }
    out
}

// / A safe rendering of the headers: the name of each header and, for the
// / secrets, only their fingerprint.
///
// / This is what a log may show: the NAME of the cookie and its
/// `sha16`, never its value.
pub fn describe_headers(headers: &[(String, String)]) -> Vec<(String, String)> {
    headers
        .iter()
        .map(|(n, v)| {
            if es_secreta(n) {
                (
                    n.clone(),
                    format!("[redacted sha16:{}]", sha16(v.as_bytes())),
                )
            } else {
                (n.clone(), v.clone())
            }
        })
        .collect()
}

// / Removes the secrets of a text.
///
// / It is the last line of defense: a body of an error, a message of the
// /server, to log.  A secret shorter than four characters is left alone (it
// / would empty half the text and it is not a secret).
pub fn redact(text: &str, secrets: &[&str]) -> String {
    let mut out = text.to_string();
    for secret in secrets {
        if secret.len() < 4 {
            continue;
        }
        if out.contains(secret) {
            out = out.replace(secret, "[redacted]");
        }
    }
    out
}

// / A range of bytes of a file (the answer of a "Range: bytes=..." header).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rango {
    // / The first byte of the range (included).
    pub inicio: usize,
    // / The last byte of the range (included).
    pub fin: usize,
}

impl Rango {
    // /How many bytes the range has.
    pub fn len(&self) -> usize {
        self.fin - self.inicio + 1
    }

    // / True when the range is empty (it never is: it is born with two ends).
    pub fn is_empty(&self) -> bool {
        false
    }
}

// / Parses the header "Range" of a request and returns the bytes to response.
///
// / The rules are the ones of the RFC 9110: "bytes=0-1023" (a range), "bytes=1024-"
// / (up to the end) and "bytes=-500" (the last 500 bytes).  A range that does
// / not make sense is None: the caller answers the whole file.
pub fn parse_range(header: &str, total: usize) -> Option<Rango> {
    let spec = header.trim().strip_prefix("bytes=")?;
    // A multipart range is not supported: the whole file is answered.
    if spec.contains(',') {
        return None;
    }
    let (ini, fin) = spec.split_once('-')?;
    let ini = ini.trim();
    let fin = fin.trim();
    if total == 0 {
        return None;
    }
    if ini.is_empty() {
        // The last N bytes.
        let n: usize = fin.parse().ok()?;
        if n == 0 {
            return None;
        }
        let n = n.min(total);
        return Some(Rango {
            inicio: total - n,
            fin: total - 1,
        });
    }
    let inicio: usize = ini.parse().ok()?;
    if inicio >= total {
        return None;
    }
    let fin = if fin.is_empty() {
        total - 1
    } else {
        fin.parse::<usize>().ok()?.min(total - 1)
    };
    if fin < inicio {
        return None;
    }
    Some(Rango { inicio, fin })
}

// / The safe rendering of a request: the method, the URL, the headers (with
// / the secrets redacted) and the size of the body.
pub fn describe_request(req: &Request) -> String {
    let headers = describe_headers(&req.headers)
        .iter()
        .map(|(n, v)| format!("{}: {}", n, v))
        .collect::<Vec<String>>()
        .join("\n");
    format!(
        "{} {}\n{}\n(body: {} bytes)",
        req.method,
        req.url,
        headers,
        req.body.len()
    )
}
