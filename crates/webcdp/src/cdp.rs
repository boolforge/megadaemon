//! The JSON-RPC of the Chrome DevTools Protocol: the targets, the
//! sessions and the events.
//!
//! WHY THE FLAT MODE
//! -----------------
//! The protocol has two modes: the old one, where every message of a
//! session is wrapped in `Target.sendMessageToTarget`, and the flat one,
//! where the message carries the `sessionId`.  Chrome and the WebViews of
//! Android speak the flat one, so this client speaks the flat one too.
//!
//! THE THREADS
//! -----------
//! One thread reads and one writes: the socket is cloned (the two halves are
//! the same socket) so the reader NEVER blocks the writer and the writer
//! NEVER blocks the reader.

use crate::redact;
use crate::ws::{Message, Ws, WsError, OP_CLOSE, OP_PONG};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::TcpStream;
#[cfg(unix)]
use std::os::unix::net::{SocketAddr, UnixStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender, SyncSender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// The path of the endpoint of the browser.
///
/// MEASURED (2026-12-04, the phone, the Chromium of `org.chromium.thorium`):
/// the handshake of the WebSocket at `/devtools/browser` answers
/// `101 WebSocket Protocol Handshake` and `Target.getTargets` answers
/// after it.  The path of the TCP (the one of the PC) is NOT this one: it
/// carries the id of the browser and it is discovered with
/// `/json/version` (see `tcp_endpoint_path`).
pub const DEFAULT_PATH: &str = "/devtools/browser";

/// The value of the header `Host` of the handshake.
pub const DEFAULT_HOST: &str = "localhost";

/// The most events that are kept in the queue.
const MAX_EVENTS: usize = 4096;

/// The time that the handshake of the WebSocket waits.
///
/// MEASURED (2026-12-04, the phone): the DevTools of the Chromium of
/// Android serves ONE client at a time.  When that client is busy, the
/// handshake does not answer at all: without a timeout the daemon would
/// hang there forever.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);

/// The failures of the client.
#[derive(Clone, Debug)]
pub enum CdpError {
    /// The socket failed.
    Io(String),
    /// The protocol was broken.
    Protocol(String),
    /// The answer did not arrive in time.
    Timeout,
    /// The connection is closed.
    Closed,
    /// The browser answered with an error.
    Rpc {
        /// The code of the error.
        code: i64,
        /// What the browser said.
        message: String,
    },
}

impl std::fmt::Display for CdpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CdpError::Io(m) => write!(f, "socket error: {}", m),
            CdpError::Protocol(m) => write!(f, "protocol error: {}", m),
            CdpError::Timeout => write!(f, "the answer did not arrive in time"),
            CdpError::Closed => write!(f, "the connection is closed"),
            CdpError::Rpc { code, message } => {
                write!(
                    f,
                    "the browser answered with the error {}: {}",
                    code, message
                )
            }
        }
    }
}

impl std::error::Error for CdpError {}

impl From<WsError> for CdpError {
    fn from(e: WsError) -> CdpError {
        match e {
            WsError::Io(m) => CdpError::Io(m),
            WsError::Protocol(m) => CdpError::Protocol(m),
            WsError::Closed => CdpError::Closed,
            WsError::TooLarge(n) => {
                CdpError::Protocol(format!("the frame of {} bytes is too big", n))
            }
        }
    }
}

/// An event of the protocol.
#[derive(Clone, Debug)]
pub struct CdpEvent {
    /// The name of the method (`Page.loadEventFired`, ...).
    pub method: String,
    /// The payload of the event.
    pub params: Value,
    /// The session that sent it (when it comes from a page).
    pub session_id: Option<String>,
}

/// A byte stream that both threads can use.
trait Sock: Read + Write + Send {
    /// Removes the timeout of the socket.
    ///
    /// The timeout is set BEFORE the handshake (the handshake of a browser
    /// that does not answer would hang the daemon forever: MEASURED on the
    /// phone, where the DevTools of the Chromium of Android serves one
    /// client at a time and a client that is busy does not answer).  It is
    /// removed AFTER it: the thread that reads has to be able to wait for
    /// a page that takes its time.
    fn clear_timeouts(&self) {}
}

impl Sock for UnixStream {
    fn clear_timeouts(&self) {
        let _ = self.set_read_timeout(None);
        let _ = self.set_write_timeout(None);
    }
}

impl Sock for TcpStream {
    fn clear_timeouts(&self) {
        let _ = self.set_read_timeout(None);
        let _ = self.set_write_timeout(None);
    }
}

/// What the writer thread receives.
enum Out {
    /// A text message (the JSON of the protocol).
    Text(String),
    /// A frame with its opcode.
    Frame(u8, Vec<u8>),
    /// The end of the connection.
    Close,
}

/// The state that the two threads share.
struct Inner {
    /// The calls that are waiting for their answer.
    pending: Mutex<HashMap<u64, SyncSender<Result<Value, CdpError>>>>,
    /// The events that arrived.
    events: Mutex<VecDeque<CdpEvent>>,
    /// The signal of the events.
    signal: Condvar,
    /// The connection is closed.
    closed: AtomicBool,
    /// The next id of a call.
    next_id: AtomicU64,
    /// The secrets that never reach a log nor an error.
    secrets: Mutex<Vec<String>>,
}

impl Inner {
    /// Hides the secrets that are known inside a text.
    fn scrub(&self, text: &str) -> String {
        let secrets = self.secrets.lock().unwrap_or_else(|p| p.into_inner());
        redact::scrub(text, &secrets)
    }
}

/// The client of the protocol.
pub struct CdpClient {
    inner: Arc<Inner>,
    out: Mutex<Sender<Out>>,
    timeout: Duration,
    writer: Option<std::thread::JoinHandle<()>>,
    reader: Option<std::thread::JoinHandle<()>>,
}

impl CdpClient {
    /// Connects to a DevTools socket of the filesystem.
    #[cfg(unix)]
    pub fn connect_unix(path: &Path) -> Result<CdpClient, CdpError> {
        let stream = UnixStream::connect(path).map_err(|e| CdpError::Io(e.to_string()))?;
        let _ = stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT));
        let _ = stream.set_write_timeout(Some(HANDSHAKE_TIMEOUT));
        let read_half = stream
            .try_clone()
            .map_err(|e| CdpError::Io(e.to_string()))?;
        Self::start(Box::new(read_half), Box::new(stream), DEFAULT_PATH)
    }

    /// The sockets of the filesystem only exist in Unix.
    # [cfg(not(unix))]
    pub fn connect_unix(_path: &Path) -> Result<CdpClient, CdpError> {
        Err(CdpError::Protocol(
            "the sockets of the filesystem only exist in Unix".to_string(),
        ))
    }

    /// Connects to a DevTools socket of the ABSTRACT namespace.
    ///
    /// This is the one of Chrome on Android (`chrome_devtools_remote`) and
    /// the one of a WebView (`webview_devtools_remote_<pid>`): they are
    /// abstract, so they have no file and no permission of the filesystem.
    #[cfg(target_os = "linux")]
    pub fn connect_abstract(name: &str) -> Result<CdpClient, CdpError> {
        use std::os::linux::net::SocketAddrExt;
        let address = SocketAddr::from_abstract_name(name.as_bytes())
            .map_err(|_| CdpError::Io(format!("the abstract socket {} is not valid", name)))?;
        let stream = UnixStream::connect_addr(&address).map_err(|e| CdpError::Io(e.to_string()))?;
        let _ = stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT));
        let _ = stream.set_write_timeout(Some(HANDSHAKE_TIMEOUT));
        let read_half = stream
            .try_clone()
            .map_err(|e| CdpError::Io(e.to_string()))?;
        Self::start(Box::new(read_half), Box::new(stream), DEFAULT_PATH)
    }

    /// The abstract namespace of Unix only exists in Linux.
    #[cfg(not(target_os = "linux"))]
    pub fn connect_abstract(_name: &str) -> Result<CdpClient, CdpError> {
        Err(CdpError::Protocol(
            "the abstract namespace of Unix only exists in Linux".to_string(),
        ))
    }

    /// Connects to a Chromium that listens over TCP (the one of the PC).
    ///
    /// MEASURED (2026-12-04, the sandbox, a Chromium 143): the endpoint of
    /// a Chromium over TCP is NOT a fixed path: it carries the id of the
    /// browser (`/devtools/browser/<uuid>`) and the handshake with the
    /// default path is REFUSED.  So the client asks the HTTP endpoint
    /// `/json/version` for the path BEFORE the handshake.
    pub fn connect_tcp(address: &str) -> Result<CdpClient, CdpError> {
        let path = tcp_endpoint_path(address).unwrap_or_else(|_| DEFAULT_PATH.to_string());
        let stream = TcpStream::connect(address).map_err(|e| CdpError::Io(e.to_string()))?;
        let _ = stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT));
        let _ = stream.set_write_timeout(Some(HANDSHAKE_TIMEOUT));
        let read_half = stream
            .try_clone()
            .map_err(|e| CdpError::Io(e.to_string()))?;
        Self::start(Box::new(read_half), Box::new(stream), &path)
    }

    /// Connects with a path of the endpoint that is not the default one.
    #[cfg(unix)]
    pub fn connect_unix_with_path(path: &Path, endpoint_path: &str) -> Result<CdpClient, CdpError> {
        let stream = UnixStream::connect(path).map_err(|e| CdpError::Io(e.to_string()))?;
        let read_half = stream
            .try_clone()
            .map_err(|e| CdpError::Io(e.to_string()))?;
        Self::start(Box::new(read_half), Box::new(stream), endpoint_path)
    }

    /// The handshake and the two threads.
    fn start(
        read_half: Box<dyn Sock>,
        write_half: Box<dyn Sock>,
        endpoint_path: &str,
    ) -> Result<CdpClient, CdpError> {
        let mut socket = Ws::new(write_half);
        socket
            .handshake(endpoint_path, DEFAULT_HOST)
            .map_err(CdpError::from)?;
        // The handshake answered: the thread that reads has to be able to
        // wait for a page that takes its time.
        read_half.clear_timeouts();
        let inner = Arc::new(Inner {
            pending: Mutex::new(HashMap::new()),
            events: Mutex::new(VecDeque::new()),
            signal: Condvar::new(),
            closed: AtomicBool::new(false),
            next_id: AtomicU64::new(1),
            secrets: Mutex::new(Vec::new()),
        });
        let (out_tx, out_rx) = channel::<Out>();
        let writer_inner = inner.clone();
        let writer = std::thread::spawn(move || writer_loop(socket, out_rx, writer_inner));
        let reader_inner = inner.clone();
        let reader_out = out_tx.clone();
        let reader =
            std::thread::spawn(move || reader_loop(ReadOnly(read_half), reader_inner, reader_out));
        Ok(CdpClient {
            inner,
            out: Mutex::new(out_tx),
            timeout: Duration::from_secs(30),
            writer: Some(writer),
            reader: Some(reader),
        })
    }

    /// The time that a call waits for its answer.
    pub fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }

    /// The time that a call waits for its answer.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Remembers a secret so that it never reaches a log nor an error.
    pub fn register_secret(&self, value: &str) {
        if value.len() < 6 {
            return;
        }
        let mut secrets = self.inner.secrets.lock().unwrap_or_else(|p| p.into_inner());
        if !secrets.iter().any(|s| s == value) {
            secrets.push(value.to_string());
        }
    }

    /// Hides the secrets that are known inside a text.
    pub fn scrub(&self, text: &str) -> String {
        self.inner.scrub(text)
    }

    /// Calls a method of the browser (without session).
    pub fn call(&self, method: &str, params: Value) -> Result<Value, CdpError> {
        self.call_on(None, method, params)
    }

    /// Calls a method, with or without session.
    pub fn call_on(
        &self,
        session_id: Option<&str>,
        method: &str,
        params: Value,
    ) -> Result<Value, CdpError> {
        if self.inner.closed.load(Ordering::SeqCst) {
            return Err(CdpError::Closed);
        }
        let id = self.inner.next_id.fetch_add(1, Ordering::SeqCst);
        let mut request = json!({ "id": id, "method": method, "params": params });
        if let Some(sid) = session_id {
            request["sessionId"] = Value::String(sid.to_string());
        }
        let text = serde_json::to_string(&request)
            .map_err(|e| CdpError::Protocol(self.inner.scrub(&e.to_string())))?;
        let (tx, rx) = sync_channel(1);
        self.inner.pending.lock().unwrap_or_else(|p| p.into_inner()).insert(id, tx);
        {
            let out = self.out.lock().unwrap_or_else(|p| p.into_inner());
            if out.send(Out::Text(text)).is_err() {
                self.inner.pending.lock().unwrap_or_else(|p| p.into_inner()).remove(&id);
                return Err(CdpError::Closed);
            }
        }
        match rx.recv_timeout(self.timeout) {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(err)) => Err(match err {
                CdpError::Rpc { code, message } => CdpError::Rpc {
                    code,
                    message: self.inner.scrub(&message),
                },
                other => other,
            }),
            Err(_) => {
                self.inner.pending.lock().unwrap_or_else(|p| p.into_inner()).remove(&id);
                Err(CdpError::Timeout)
            }
        }
    }

    /// Waits for an event of a method.
    pub fn wait_event(&self, method: &str, timeout: Duration) -> Result<CdpEvent, CdpError> {
        let deadline = std::time::Instant::now() + timeout;
        let mut events = self.inner.events.lock().unwrap_or_else(|p| p.into_inner());
        loop {
            if let Some(pos) = events.iter().position(|e| e.method == method) {
                let event = events.remove(pos).unwrap();
                return Ok(event);
            }
            if self.inner.closed.load(Ordering::SeqCst) {
                return Err(CdpError::Closed);
            }
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return Err(CdpError::Timeout);
            }
            let (guard, _) = self
                .inner
                .signal
                .wait_timeout(events, left)
                .map_err(|_| CdpError::Closed)?;
            events = guard;
        }
    }

    /// Every event that arrived (a SNAPSHOT: the queue is not emptied).
    ///
    /// MEASURED (2026-12-04, the sandbox, un Chromium 159): this emptied
    /// the queue and the traffic of the page was LOST the second time it
    /// was read: the attachments of the page were empty because the
    /// `Network.*` events had already been drained by the first read.
    /// The queue is bounded (`MAX_EVENTS`) and the reader drops the
    /// oldest, so a snapshot is safe.
    pub fn events(&self) -> Vec<CdpEvent> {
        let events = self.inner.events.lock().unwrap_or_else(|p| p.into_inner());
        events.iter().cloned().collect()
    }
}

impl Drop for CdpClient {
    fn drop(&mut self) {
        {
            let out = self.out.lock().unwrap_or_else(|p| p.into_inner());
            let _ = out.send(Out::Close);
        }
        if let Some(handle) = self.writer.take() {
            let _ = handle.join();
        }
        // The reader is detached on purpose: it is blocked reading the
        // socket and the socket is closed when the writer ends.
        self.reader.take();
    }
}

/// A stream that can only be read.
///
/// The thread that reads NEVER writes: the pongs go through the thread that
/// writes, so the frames of the two threads never get interleaved.
struct ReadOnly<T>(T);

impl<T: Read> Read for ReadOnly<T> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(buf)
    }
}

impl<T> Write for ReadOnly<T> {
    fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Other,
            "the half that reads cannot write",
        ))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The thread that writes.
fn writer_loop(mut socket: Ws<Box<dyn Sock>>, rx: Receiver<Out>, inner: Arc<Inner>) {
    while let Ok(out) = rx.recv() {
        let result = match out {
            Out::Text(text) => socket.send_text(&text),
            Out::Frame(opcode, payload) => socket.send_frame(opcode, &payload),
            Out::Close => {
                let _ = socket.send_frame(OP_CLOSE, &[]);
                break;
            }
        };
        if result.is_err() {
            break;
        }
    }
    inner.closed.store(true, Ordering::SeqCst);
    inner.signal.notify_all();
}

/// The thread that reads.
fn reader_loop(read_half: ReadOnly<Box<dyn Sock>>, inner: Arc<Inner>, out: Sender<Out>) {
    let mut socket = Ws::new(read_half);
    loop {
        match socket.read_message() {
            Ok(Message::Text(text)) => handle_text(&inner, &text),
            Ok(Message::Binary(_)) => {}
            Ok(Message::Close) => break,
            Ok(Message::Ping(payload)) => {
                let _ = out.send(Out::Frame(OP_PONG, payload));
            }
            Ok(Message::Pong(_)) => {}
            Err(_) => break,
        }
        while let Some(control) = socket.take_control() {
            if let Message::Ping(payload) = control {
                let _ = out.send(Out::Frame(OP_PONG, payload));
            }
        }
    }
    inner.closed.store(true, Ordering::SeqCst);
    let mut pending = inner.pending.lock().unwrap_or_else(|p| p.into_inner());
    for (_, tx) in pending.drain() {
        let _ = tx.send(Err(CdpError::Closed));
    }
    drop(pending);
    inner.signal.notify_all();
}

/// Routes one message of the protocol.
fn handle_text(inner: &Arc<Inner>, text: &str) {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return;
    };
    if let Some(id) = value.get("id").and_then(|v| v.as_u64()) {
        let result = match value.get("error") {
            Some(error) => Err(CdpError::Rpc {
                code: error.get("code").and_then(|c| c.as_i64()).unwrap_or(0),
                message: error
                    .get("message")
                    .and_then(|m| m.as_str())
                    .unwrap_or("unknown error")
                    .to_string(),
            }),
            None => Ok(value.get("result").cloned().unwrap_or(Value::Null)),
        };
        let mut pending = inner.pending.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(tx) = pending.remove(&id) {
            let _ = tx.send(result);
        }
        return;
    }
    let Some(method) = value.get("method").and_then(|m| m.as_str()) else {
        return;
    };
    let event = CdpEvent {
        method: method.to_string(),
        params: value.get("params").cloned().unwrap_or(Value::Null),
        session_id: value
            .get("sessionId")
            .and_then(|s| s.as_str())
            .map(|s| s.to_string()),
    };
    let mut events = inner.events.lock().unwrap_or_else(|p| p.into_inner());
    events.push_back(event);
    while events.len() > MAX_EVENTS {
        events.pop_front();
    }
    drop(events);
    inner.signal.notify_all();
}

/// The path of the WebSocket of a Chromium that listens over TCP.
///
/// MEASURED (2026-12-04, the sandbox, a Chromium 143 over
/// `--remote-debugging-port`): the path of the endpoint carries the id of
/// the browser (`/devtools/browser/<uuid>`), so the handshake with a
/// fixed path is refused with a 404.  The HTTP endpoint `/json/version`
/// answers the url of the WebSocket, and that url carries the path.
///
/// The answer of a Chromium is JSON; the one of a proxy is not: anything
/// that is not a JSON with a `webSocketDebuggerUrl` is an error and the
/// caller falls back to the default path.
pub fn tcp_endpoint_path(address: &str) -> Result<String, CdpError> {
    let body = http_get(address, "/json/version", Duration::from_secs(5))?;
    let answer: Value = serde_json::from_str(&body)
        .map_err(|e| CdpError::Protocol(format!("the answer of /json/version is not JSON: {}", e)))?;
    let url = answer
        .get("webSocketDebuggerUrl")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if url.is_empty() {
        return Err(CdpError::Protocol(
            "the answer of /json/version has no webSocketDebuggerUrl".to_string(),
        ));
    }
    let path = match url.split_once("://") {
        Some((_, rest)) => match rest.find('/') {
            Some(i) => rest[i..].to_string(),
            None => "/".to_string(),
        },
        None => url.clone(),
    };
    // The query of the url does not belong to the path of the handshake.
    let path = path.split('?').next().unwrap_or("/").to_string();
    if path.is_empty() {
        return Err(CdpError::Protocol("the url of the endpoint is empty".to_string()));
    }
    Ok(path)
}

/// A plain HTTP GET (the one that learns the path of the endpoint).
///
/// It is the ONLY HTTP of the crate and it is here for that: the answer
/// of `/json/version` is small and the connection is closed right after.
fn http_get(address: &str, path: &str, timeout: Duration) -> Result<String, CdpError> {
    let mut stream = TcpStream::connect(address).map_err(|e| CdpError::Io(e.to_string()))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let request = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
        path, DEFAULT_HOST
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|e| CdpError::Io(e.to_string()))?;
    let mut raw: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                raw.extend_from_slice(&chunk[..n]);
                if raw.len() > 256 * 1024 {
                    break;
                }
                // The answer is complete when the body arrived.
                if let Some(head_end) = find_head_end(&raw) {
                    let head = String::from_utf8_lossy(&raw[..head_end]).to_string();
                    let length: usize = head
                        .lines()
                        .find(|l| l.to_ascii_lowercase().starts_with("content-length:"))
                        .and_then(|l| l.split(':').nth(1))
                        .and_then(|v| v.trim().parse().ok())
                        .unwrap_or(0);
                    if raw.len() >= head_end + length {
                        break;
                    }
                }
            }
            Err(e) => {
                // A timeout means that the body did not arrive: what was
                // read is still worth parsing.
                if raw.is_empty() {
                    return Err(CdpError::Io(e.to_string()));
                }
                break;
            }
        }
    }
    let text = String::from_utf8_lossy(&raw).to_string();
    let Some(head_end) = find_head_end(raw.as_slice()) else {
        return Err(CdpError::Protocol(
            "the answer of the HTTP GET has no end of the headers".to_string(),
        ));
    };
    Ok(text[head_end..].to_string())
}

/// The end of the headers of an HTTP answer (the bytes of \r\n\r\n).
fn find_head_end(raw: &[u8]) -> Option<usize> {
    raw.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4)
}

/// A target of the browser (a page, a worker, ...).
#[derive(Clone, Debug)]
pub struct Target {
    /// The id of the target.
    pub id: String,
    /// The kind (`page`, `iframe`, `worker`, ...).
    pub kind: String,
    /// The URL that it shows.
    pub url: String,
    /// The title of the page.
    pub title: String,
    /// The session is already attached.
    pub attached: bool,
}

/// The browser: the level without session.
pub struct Browser {
    client: Arc<CdpClient>,
}

impl Browser {
    /// A browser over a client.
    pub fn new(client: Arc<CdpClient>) -> Browser {
        Browser { client }
    }

    /// The client under it.
    pub fn client(&self) -> &Arc<CdpClient> {
        &self.client
    }

    /// Every target of the browser.
    pub fn targets(&self) -> Result<Vec<Target>, CdpError> {
        let answer = self.client.call("Target.getTargets", json!({}))?;
        let list = answer
            .get("targetInfos")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(list
            .iter()
            .map(|t| Target {
                id: t["targetId"].as_str().unwrap_or("").to_string(),
                kind: t["type"].as_str().unwrap_or("").to_string(),
                url: t["url"].as_str().unwrap_or("").to_string(),
                title: t["title"].as_str().unwrap_or("").to_string(),
                attached: t["attached"].as_bool().unwrap_or(false),
            })
            .collect())
    }

    /// Attaches to a target and opens a session.
    pub fn attach(&self, target_id: &str) -> Result<Session, CdpError> {
        let answer = self.client.call(
            "Target.attachToTarget",
            json!({ "targetId": target_id, "flatten": true }),
        )?;
        let session_id = answer
            .get("sessionId")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if session_id.is_empty() {
            return Err(CdpError::Protocol(
                "the browser did not give a session".to_string(),
            ));
        }
        Ok(Session {
            client: self.client.clone(),
            id: session_id,
            target_id: target_id.to_string(),
        })
    }

    /// Opens a new page and attaches to it.
    pub fn new_page(&self, url: &str) -> Result<Session, CdpError> {
        let answer = self
            .client
            .call("Target.createTarget", json!({ "url": url }))?;
        let target_id = answer
            .get("targetId")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if target_id.is_empty() {
            return Err(CdpError::Protocol(
                "the browser did not give a target".to_string(),
            ));
        }
        self.attach(&target_id)
    }
}

/// A session: a page with its own channel.
pub struct Session {
    client: Arc<CdpClient>,
    /// The id of the session.
    pub id: String,
    /// The target of the session.
    pub target_id: String,
}

impl Session {
    /// The client under it.
    pub fn client(&self) -> &Arc<CdpClient> {
        &self.client
    }

    /// Calls a method of the session.
    pub fn call(&self, method: &str, params: Value) -> Result<Value, CdpError> {
        self.client.call_on(Some(&self.id), method, params)
    }

    /// The events of this session.
    pub fn events(&self) -> Vec<CdpEvent> {
        self.client
            .events()
            .into_iter()
            .filter(|e| e.session_id.as_deref() == Some(self.id.as_str()))
            .collect()
    }
}
