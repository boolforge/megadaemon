// ! The fake CDP server: the tests of the crate NEVER open a browser
// ! and NEVER touch the network.
//!
// ! WHAT IT IS
//! ----------
// ! A server that speaks the DevTools protocol on a Unix socket of the
//! workspace: it answers `Target.*`, `Page.navigate`, `Runtime.evaluate`
//! and `Network.*`, and it pushes the events that a browser pushes.
//!
// ! WHY THE SERVER HAS ITS OWN FRAMING
//! -----------------------------------
// ! The client of the crate MASKS the frames that it sends (the client of
// ! RFC 6455 always masks) and the server does NOT mask the ones that it
// ! sends.  If the fake used the framing of the client, the test would
// ! prove nothing: the server side of the protocol is written here, on its
// ! own, and the two have to agree.

use megadaemon_webcdp::cdp::CdpError;
use megadaemon_webcdp::recipes::{recipe, RECIPES};
use megadaemon_webcdp::ws::{base64_encode, sha1};
use megadaemon_webcdp::{Browser, CdpClient, Session};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

// /The GUID of RFC 6455.
const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

// / The secret that the fake puts in a cookie and in an error.
const SECRET: &str = "SUPER_SECRET_TOKEN";

// / The second secret: the one of the cookie that identifies the account.
const OTHER_SECRET: &str = "ANOTHER_SECRET_VALUE";

// / The WebSocket of the server: it reads the masked frames of the client
// / and it writes the unmasked ones.
struct ServerWs<S: Read + Write> {
    inner: S,
}

impl<S: Read + Write> ServerWs<S> {
    fn new(inner: S) -> ServerWs<S> {
        ServerWs { inner }
    }

    // / The handshake of the server: it answers the key of the client.
    fn handshake(&mut self) -> std::io::Result<String> {
        let mut buf: Vec<u8> = Vec::new();
        let mut byte = [0u8; 1];
        loop {
            let read = self.inner.read(&mut byte)?;
            if read == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "the client closed the handshake",
                ));
            }
            buf.push(byte[0]);
            if buf.len() >= 4 && buf[buf.len() - 4..] == *b"\r\n\r\n" {
                break;
            }
        }
        let head = String::from_utf8_lossy(&buf).to_string();
        let mut key = String::new();
        let mut path = String::new();
        let mut lines = head.split("\r\n");
        let first = lines.next().unwrap_or("");
        let parts: Vec<&str> = first.split(' ').collect();
        if parts.len() >= 2 {
            path = parts[1].to_string();
        }
        for line in lines {
            if let Some((name, value)) = line.split_once(':') {
                if name.trim().eq_ignore_ascii_case("sec-websocket-key") {
                    key = value.trim().to_string();
                }
            }
        }
        let accept = base64_encode(&sha1(format!("{}{}", key, GUID).as_bytes()));
        let answer = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
            accept
        );
        self.inner.write_all(answer.as_bytes())?;
        self.inner.flush()?;
        Ok(path)
    }

    // / Reads one message from the client (the frames arrive masked).
    fn read_message(&mut self) -> std::io::Result<String> {
        let mut payload: Vec<u8> = Vec::new();
        loop {
            let mut head = [0u8; 2];
            self.inner.read_exact(&mut head)?;
            let fin = head[0] & 0x80 != 0;
            let opcode = head[0] & 0x0f;
            let masked = head[1] & 0x80 != 0;
            let mut len = (head[1] & 0x7f) as usize;
            if len == 126 {
                let mut ext = [0u8; 2];
                self.inner.read_exact(&mut ext)?;
                len = u16::from_be_bytes(ext) as usize;
            } else if len == 127 {
                let mut ext = [0u8; 8];
                self.inner.read_exact(&mut ext)?;
                len = u64::from_be_bytes(ext) as usize;
            }
            let mut key = [0u8; 4];
            if masked {
                self.inner.read_exact(&mut key)?;
            }
            let mut body = vec![0u8; len];
            if len > 0 {
                self.inner.read_exact(&mut body)?;
            }
            if masked {
                for (i, byte) in body.iter_mut().enumerate() {
                    *byte ^= key[i % 4];
                }
            }
            if opcode == 0x8 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "the client closed the connection",
                ));
            }
            if opcode & 0x08 != 0 {
                continue;
            }
            payload.extend_from_slice(&body);
            if fin {
                return Ok(String::from_utf8_lossy(&payload).to_string());
            }
        }
    }

    // / Sends a text message (the server does NOT mask).
    fn send_text(&mut self, text: &str) -> std::io::Result<()> {
        let body = text.as_bytes();
        let mut head: Vec<u8> = vec![0x81];
        if body.len() < 126 {
            head.push(body.len() as u8);
        } else if body.len() <= u16::MAX as usize {
            head.push(126);
            head.extend_from_slice(&(body.len() as u16).to_be_bytes());
        } else {
            head.push(127);
            head.extend_from_slice(&(body.len() as u64).to_be_bytes());
        }
        self.inner.write_all(&head)?;
        self.inner.write_all(body)?;
        self.inner.flush()?;
        Ok(())
    }

    /// Sends an event.
    fn send_event(&mut self, method: &str, params: Value, session: &str) -> std::io::Result<()> {
        let event = json!({ "method": method, "params": params, "sessionId": session });
        self.send_text(&event.to_string())
    }
}

// /The fake server.
struct FakeCdp {
    dir: PathBuf,
    path: PathBuf,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    // / Every request that the fake received (the raw text).
    seen: Arc<Mutex<Vec<String>>>,
    // / The number of calls of the expression of the wait.
    polls: Arc<AtomicU32>,
}

impl FakeCdp {
    fn start() -> FakeCdp {
        let dir = temp_dir();
        std::fs::create_dir_all(&dir).expect("the directory of the test");
        let path = dir.join("cdp.sock");
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path).expect("the socket of the test");
        let stop = Arc::new(AtomicBool::new(false));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let polls = Arc::new(AtomicU32::new(0));
        let stop_thread = stop.clone();
        let seen_thread = seen.clone();
        let polls_thread = polls.clone();
        let handle = std::thread::spawn(move || {
            for stream in listener.incoming() {
                if stop_thread.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = stream else { break };
                let _ = serve(stream, seen_thread.clone(), polls_thread.clone());
            }
        });
        FakeCdp {
            dir,
            path,
            stop,
            handle: Some(handle),
            seen,
            polls,
        }
    }

    // / The requests that the fake received.
    fn requests(&self) -> Vec<String> {
        self.seen.lock().unwrap().clone()
    }
}

impl Drop for FakeCdp {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Unblocks the acceptance of the thread.
        let _ = UnixStream::connect(&self.path);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

// / The directory of the test: it is inside the target of the build, so the
// /test never writes outside of the workspace.
fn temp_dir() -> PathBuf {
    let base = std::env::var("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir().join("megadaemon-webcdp"));
    let unique = format!(
        "test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    base.join(unique)
}

// / Answers one connection.
fn serve(
    stream: UnixStream,
    seen: Arc<Mutex<Vec<String>>>,
    polls: Arc<AtomicU32>,
) -> std::io::Result<()> {
    let mut ws = ServerWs::new(stream);
    ws.handshake()?;
    loop {
        let text = match ws.read_message() {
            Ok(text) => text,
            Err(_) => break,
        };
        seen.lock().unwrap().push(text.clone());
        let request: Value = match serde_json::from_str(&text) {
            Ok(value) => value,
            Err(_) => continue,
        };
        let id = request.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
        let method = request
            .get("method")
            .and_then(|m| m.as_str())
            .unwrap_or("")
            .to_string();
        let params = request.get("params").cloned().unwrap_or(json!({}));
        let expression = params
            .get("expression")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        let mut event: Option<(&str, Value)> = None;
        let answer = match method.as_str() {
            "Target.getTargets" => json!({
                "targetInfos": [{
                    "targetId": "T1",
                    "type": "page",
                    "url": "https://example.test/",
                    "title": "Example",
                    "attached": false
                }]
            }),
            "Target.createTarget" => json!({ "targetId": "T2" }),
            "Target.attachToTarget" => {
                if params.get("flatten").and_then(|v| v.as_bool()) == Some(true) {
                    json!({ "sessionId": "S1" })
                } else {
                    json!({
                        "error": {
                            "code": -32000,
                            "message": format!("only the flat mode is spoken here: the token {} is not valid", SECRET)
                        }
                    })
                }
            }
            "Target.setDiscoverTargets" => json!({}),
            "Page.enable" | "Runtime.enable" => json!({}),
            "Network.enable" => {
                event = Some((
                    "Network.requestWillBeSent",
                    json!({
                        "requestId": "R1",
                        "request": {
                            "method": "POST",
                            "url": "https://example.test/api/chat",
                            "headers": {
                                "Cookie": format!("session={}", SECRET),
                                "Content-Type": "application/json"
                            },
                            "postData": "{\"prompt\":\"hello\"}"
                        }
                    }),
                ));
                json!({})
            }
            "Page.navigate" => {
                event = Some(("Page.loadEventFired", json!({})));
                json!({ "frameId": "F1", "loaderId": "L1" })
            }
            "Runtime.evaluate" => {
                if expression.contains("throw") {
                    json!({
                        "result": { "type": "object" },
                        "exceptionDetails": {
                            "text": "Uncaught",
                            "exception": {
                                "description": format!("Error: the token {} expired", SECRET)
                            }
                        }
                    })
                } else if expression.starts_with("!!document.querySelector") {
                    // The element appears at the fourth poll: the wait has
                    // to POLL and the deadline has to be respected.
                    let count = polls.fetch_add(1, Ordering::SeqCst);
                    json!({
                        "result": { "type": "boolean", "value": count >= 3 }
                    })
                } else {
                    json!({ "result": { "type": "object", "value": { "ok": true } } })
                }
            }
            "Network.getCookies" => json!({
                "cookies": [
                    {
                        "name": "session",
                        "value": SECRET,
                        "domain": "example.test",
                        "path": "/",
                        "expires": -1,
                        "httpOnly": true,
                        "secure": true
                    },
                    {
                        "name": "sessionKey",
                        "value": OTHER_SECRET,
                        "domain": "example.test",
                        "path": "/",
                        "expires": -1,
                        "httpOnly": true,
                        "secure": true
                    }
                ]
            }),
            "Page.captureScreenshot" => json!({ "data": base64_encode(b"PNG-OF-THE-TEST") }),
            "Input.insertText" | "Input.dispatchKeyEvent" => json!({}),
            _ => json!({}),
        };

        if answer.get("error").is_none() {
            let reply = json!({ "id": id, "result": answer });
            ws.send_text(&reply.to_string())?;
        } else {
            let reply = json!({ "id": id, "error": answer["error"] });
            ws.send_text(&reply.to_string())?;
        }
        if let Some((name, params_event)) = event {
            ws.send_event(name, params_event, "S1")?;
        }
    }
    Ok(())
}

// / A client over the fake.
fn client(fake: &FakeCdp) -> CdpClient {
    CdpClient::connect_unix(&fake.path).expect("the connection to the fake")
}

# [test]
fn the_handshake_and_the_framing_work() {
    let fake = FakeCdp::start();
    let client = client(&fake);
    let browser = Browser::new(Arc::new(client));
    let targets = browser.targets().expect("the targets of the fake");
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].id, "T1");
    assert_eq!(targets[0].kind, "page");
    // The path of the request is the one of the endpoint of the browser.
    let requests = fake.requests();
    assert!(requests
        .iter()
        .any(|r| r.contains("\"method\":\"Target.getTargets\"")));
}

# [test]
fn the_session_travels_with_the_request() {
    let fake = FakeCdp::start();
    let client = client(&fake);
    let browser = Browser::new(Arc::new(client));
    let session = browser.attach("T1").expect("the session");
    assert_eq!(session.id, "S1");
    session.call("Page.enable", json!({})).expect("the call");
    let requests = fake.requests();
    assert!(requests.iter().any(|r| r.contains("\"sessionId\":\"S1\"")));
}

# [test]
fn the_wait_polls_until_the_element_is_there() {
    let fake = FakeCdp::start();
    let client = client(&fake);
    let browser = Browser::new(Arc::new(client));
    let session = browser.attach("T1").expect("the session");
    let found = session
        .wait_for("#the-box", Duration::from_secs(5))
        .expect("the wait");
    assert!(found);
    // The first polls say that it is not there: the waiting POLLS.
    assert!(fake.polls.load(Ordering::SeqCst) >= 4);
}

# [test]
fn the_wait_gives_up_when_the_time_runs_out() {
    let fake = FakeCdp::start();
    let client = client(&fake);
    let browser = Browser::new(Arc::new(client));
    let session = browser.attach("T1").expect("the session");
    // The fake says "not there" for the first poll and "there" after: with a
    // deadline of zero the waiting answers that it did not find it.
    let found = session
        .wait_for("#the-box", Duration::from_millis(1))
        .expect("the wait");
    assert!(!found);
}

# [test]
fn the_navigate_and_the_events_work() {
    let fake = FakeCdp::start();
    let client = client(&fake);
    let browser = Browser::new(Arc::new(client));
    let session = browser.attach("T1").expect("the session");
    session
        .navigate("https://example.test/chat")
        .expect("the navigation");
    let event = browser
        .client()
        .wait_event("Page.loadEventFired", Duration::from_secs(5))
        .expect("the event of the load");
    assert_eq!(event.method, "Page.loadEventFired");
    assert_eq!(event.session_id.as_deref(), Some("S1"));
}

// / MEASURED (2026-12-04, the sandbox, a Chromium 159): the traffic of
// / the page has to be readable MORE THAN ONCE: the attachments of the page
// / are the answers of the network and the daemon reads them after the text
// / of the page.  With a queue that is emptied by the first read, the
// / attachments of the page were EMPTY.
# [test]
fn the_traffic_of_the_page_can_be_read_twice() {
    let fake = FakeCdp::start();
    let client = client(&fake);
    let browser = Browser::new(Arc::new(client));
    let session = browser.attach("T1").expect("the session");
    session.enable().expect("the domains were turned on");
    // The fake sends the traffic ASYNCHRONOUSLY: the test waits for it.
    //
    // MEASURED (2026-12-04, CI run 47438094390): without the wait the first
    // read was EMPTY in the CI (the reader of the sandbox was faster).
    let mut first = session.network();
    for _ in 0..150 {
        if !first.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
        first = session.network();
    }
    let second = session.network();
    assert_eq!(first.len(), second.len());
    assert!(!first.is_empty(), "the fake sent no traffic");
    assert_eq!(first[0].url, "https://example.test/api/chat");
}

// / MEASURED (2026-12-04, the sandbox, a Chromium 159): the path of the
// / endpoint of a Chromium over TCP carries the id of the browser and the
// / client has to ASK for it with /json/version: the handshake with a fixed
/// path is refused.
# [test]
fn the_path_of_the_endpoint_is_discovered_with_the_version() {
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").expect("the port of the test");
    let address = listener
        .local_addr()
        .expect("the address of the test")
        .to_string();
    let handle = std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf);
            let body = "{\"Browser\":\"Chrome/159.0\",\"webSocketDebuggerUrl\":\"ws://127.0.0.1:9222/devtools/browser/abc-123\"}";
            let answer = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(answer.as_bytes());
        }
    });
    let path = megadaemon_webcdp::cdp::tcp_endpoint_path(&address).expect("the path was discovered");
    assert_eq!(path, "/devtools/browser/abc-123");
    drop(handle);
}

# [test]
fn the_cookies_never_show_their_value() {
    let fake = FakeCdp::start();
    let client = client(&fake);
    let browser = Browser::new(Arc::new(client));
    let session = browser.attach("T1").expect("the session");
    let cookies = session.cookies().expect("the cookies");
    assert_eq!(cookies.len(), 2);
    assert_eq!(cookies[0].name, "session");
    assert!(cookies[0].http_only);
    assert_eq!(cookies[0].value_len, SECRET.len());
    assert_eq!(cookies[0].value_sha16.len(), 16);
    assert_eq!(cookies[1].name, "sessionKey");
    // The value is NOT there: not in the name, not in the fingerprint.
    let shown = format!("{:?}", cookies);
    assert!(!shown.contains(SECRET));
    assert!(!shown.contains(OTHER_SECRET));
}

# [test]
fn the_network_hides_the_secret_headers() {
    let fake = FakeCdp::start();
    let client = client(&fake);
    let browser = Browser::new(Arc::new(client));
    let session = browser.attach("T1").expect("the session");
    session
        .call("Network.enable", json!({}))
        .expect("the network");
    std::thread::sleep(Duration::from_millis(120));
    let entries = session.network();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].url, "https://example.test/api/chat");
    assert!(entries[0].has_body);
    let shown = format!("{:?}", entries[0]);
    assert!(!shown.contains(SECRET));
    let cookie = entries[0]
        .request_headers
        .iter()
        .find(|(name, _)| name == "Cookie")
        .expect("the header of the cookie");
    assert!(cookie.1.starts_with("[redacted sha16:"));
}

# [test]
fn no_secret_reaches_an_error() {
    let fake = FakeCdp::start();
    let client = client(&fake);
    client.register_secret(SECRET);
    let browser = Browser::new(Arc::new(client));
    let session = browser.attach("T1").expect("the session");
    let error = session
        .evaluate("throw new Error('the token')")
        .expect_err("the expression fails");
    let message = error.to_string();
    assert!(!message.contains(SECRET), "the secret leaked: {}", message);
    assert!(message.contains("[redacted]"));
}

# [test]
fn the_error_of_the_browser_is_scrubbed() {
    let fake = FakeCdp::start();
    let client = client(&fake);
    client.register_secret(SECRET);
    let browser = Browser::new(Arc::new(client));
    // The fake refuses the attach that is NOT in the flat mode: the answer
    // is an error of the browser.
    let error = browser
        .client()
        .call(
            "Target.attachToTarget",
            json!({ "targetId": "T1", "flatten": false }),
        )
        .expect_err("the fake refuses the call");
    match error {
        CdpError::Rpc { message, .. } => {
            assert!(!message.contains(SECRET));
            assert!(message.contains("[redacted]"));
        }
        other => panic!("the error is not the one of the browser: {:?}", other),
    }
}

# [test]
fn the_screenshot_comes_back_as_bytes() {
    let fake = FakeCdp::start();
    let client = client(&fake);
    let browser = Browser::new(Arc::new(client));
    let session = browser.attach("T1").expect("the session");
    let picture = session.screenshot().expect("the picture");
    assert_eq!(picture, b"PNG-OF-THE-TEST");
}

# [test]
fn the_account_is_the_fingerprint_of_its_cookie() {
    let fake = FakeCdp::start();
    let client = client(&fake);
    let browser = Browser::new(Arc::new(client));
    let session = browser.attach("T1").expect("the session");
    // Claude is identified by its cookie "sessionKey": the id of the
    // account is the FINGERPRINT of that cookie and never the cookie.
    let account = session.account("claude").expect("the account");
    assert_eq!(account.service, "claude");
    assert_eq!(account.kind, "session");
    assert!(account.id.starts_with("session:"));
    assert_eq!(account.id.len(), "session:".len() + 16);
    assert!(!account.id.contains(OTHER_SECRET));
    // The id is stable: the same account has the same id.
    let again = session.account("claude").expect("the account");
    assert_eq!(account.id, again.id);
    // A service whose identity cookie is NOT here falls back to the
    // fingerprint of the whole set of cookies: it is still an account and
    // never a secret.
    let other = session.account("chatgpt").expect("the account");
    assert_eq!(other.kind, "cookie_set");
    assert!(other.id.starts_with("cookie_set:"));
    assert!(!other.id.contains(SECRET));
}

# [test]
fn the_recipes_are_data_and_none_of_them_is_verified() {
    // MEASURED (2026-12-04, the boss): the owner named EIGHT services
    // for the web versions: claude, chatgpt, gemini, grok, deepseek, kimi,
    // minimax and manus.  The table has exactly those eight.
    assert_eq!(RECIPES.len(), 8);
    for recipe in RECIPES {
        assert!(!recipe.verified);
        assert!(recipe.web_url.starts_with("https://"));
        assert!(!recipe.send.is_empty());
    }
    assert!(recipe("chatgpt").is_some());
    assert!(recipe("manus").is_some());
    assert!(recipe("does-not-exist").is_none());
}

# [test]
fn the_client_of_the_fake_never_writes_the_secret() {
    let fake = FakeCdp::start();
    let client = client(&fake);
    let browser = Browser::new(Arc::new(client));
    let session = browser.attach("T1").expect("the session");
    session
        .call("Network.enable", json!({}))
        .expect("the network");
    std::thread::sleep(Duration::from_millis(120));
    // The requests that the fake received are the ones of the daemon: none
    // of them carries the secret (the daemon never sends it).
    for request in fake.requests() {
        assert!(!request.contains(SECRET));
    }
}

// / The session is used in the tests that need it.
# [allow(dead_code)]
fn unused(_session: &Session) {}
