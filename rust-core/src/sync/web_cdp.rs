//! The web versions of the services: the browser, the recipes, the
//! accounts and the tools.
//!
//! WHY
//! ---
//! MEASURED (2026-12-04, the boss): "all the services have a web version and
//! I want them automated: get, send and even configure, some kind of
//! Puppeteer for the web stuff".
//!
//! The daemon could READ the cloud of four services (the module `sync_web`
//! only had a `http_get`) but it could not OPEN a page: there was no
//! browser, no DOM, no way to log in and no way to configure anything.
//!
//! THE ENDPOINT OF THE BROWSER
//! ---------------------------
//! Chrome on Android publishes its DevTools socket in the ABSTRACT namespace
//! of Unix: `@chrome_devtools_remote`.  A WebView publishes
//! `@webview_devtools_remote_<pid>`.  The daemon runs as root (the Magisk
//! module starts it as uid 0), so it opens those sockets DIRECTLY: no adb
//! and no `adb forward`.  A Chromium of the PC is reached over TCP.
//!
//! MEASURED (2026-12-04, the phone): the socket `@chrome_devtools_remote`
//! EXISTS in `/proc/net/unix` of the phone while a Chromium runs (the
//! browser of the phone published it and it disappeared when the browser
//! was closed).  The connection to it is what `NO-VERIFICADO.md` of this
//! lane says: it was REFUSED in the window that was measured (the browser
//! had been closed).  See `REPORT.md`.
//!
//! THE ACCOUNTS
//! -------------
//! MEASURED (2026-12-04, the boss): "every synced account must be
//! distinguished by its identifier (user, phone, id of the Google account,
//! email).  There can be several accounts of every service and without that
//! the store is chaos."
//!
//! Every answer of this module carries the account: the service, the kind
//! of the identifier, the id (a fingerprint, never the secret) and the label
//! that the owner sees.  NOTHING is merged across accounts: the key of a
//! conversation of the hub is the account AND the conversation, never the
//! conversation alone.
//!
//! THE GUARD OF THE SEND
//! ----------------------
//! A SEND needs an explicit confirmation, exactly like the answer of a
//! conversation (`antigravity_endpoint.rs`): the first call answers WHAT
//! WOULD BE SENT and NOTHING leaves the device until the second one says
//! `confirm: true`.
//!
//! THE ATTACHMENTS
//! ----------------
//! MEASURED (2026-12-04, the boss): "any attachment of any conversation (his
//! and the other party's) has to be extracted and saved, and everything has
//! to be processable by an LLM".
//!
//! The browser already downloads the attachments of the page that it shows:
//! the daemon captures them from the traffic (`Network.getResponseBody`),
//! saves them in the state of the instance and answers them with the path,
//! the type, the size and (for the text ones) the text, so that a language
//! model can read them.  The documents that the web source of the hub
//! writes carry them, so the route of the attachments
//! (`attachments.rs`) serves them like the ones of a message of WhatsApp.

use megadaemon_webcdp::{
    recipe, service_of_url, services, AccountRef, Action, Browser, CdpClient, Recipe, Session, Step,
};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// The characters of the text that a page answer carries.
const PAGE_TEXT_CHARS: usize = 8000;

/// The characters of a text attachment that are answered.
const ATTACHMENT_TEXT_CHARS: usize = 4000;

/// The mode of the files of the attachments (they are the content of the
/// owner: nobody else reads them).
const ATTACHMENT_MODE: u32 = 0o600;

/// The lock of the browser.
///
/// MEASURED (2026-12-04, the phone): the DevTools of the Chromium of
/// Android serves ONE connection at a time: the second one waits until the
/// first is closed (the connections of the probe timed out one after the
/// other).  Two tools that run at the same time would hang, so the work of
/// the browser is serialized here and every call closes its connection when
/// it is done.
static BROWSER_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The lock of the browser (a poisoned lock does not stop the daemon: the
/// data of the browser is not a state that can be corrupted).
fn browser_guard() -> std::sync::MutexGuard<'static, ()> {
    match BROWSER_LOCK.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// The endpoint of the browser.
#[derive(Clone, Debug)]
pub enum Endpoint {
    /// An abstract socket of the phone (Chrome or a WebView).
    Abstract(String),
    /// A TCP address (the Chromium of the PC).
    Tcp(String),
}

/// The abstract sockets of the DevTools that the phone has open.
///
/// The list comes from `/proc/net/unix`: the sockets of the abstract
/// namespace have no file and they are listed there with a `@` in front of
/// the name.
///
/// MEASURED (2026-12-04, the phone): the socket of the DevTools of the
/// browser of the phone is there (`@chrome_devtools_remote`) while a
/// Chromium runs.  It is NOT there when no browser runs: the daemon
/// answers `no_browser` and nothing is invented.
pub fn devtools_sockets() -> Vec<String> {
    let Ok(text) = std::fs::read_to_string("/proc/net/unix") else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        // The name of the socket is the LAST column of the line.
        let Some(name) = line.split_whitespace().last() else {
            continue;
        };
        let Some(name) = name.strip_prefix('@') else {
            continue;
        };
        let is_devtools =
            name == "chrome_devtools_remote" || name.starts_with("webview_devtools_remote_");
        if is_devtools && !out.iter().any(|n| n == name) {
            out.push(name.to_string());
        }
    }
    out
}

/// The endpoint that the daemon uses.
///
/// The knob `conversations.web_cdp_endpoint` wins: `tcp:host:port` for
/// the Chromium of the PC and the name of the abstract socket for the
/// phone.  Without it, the first socket of the DevTools that the phone has
/// open is the one that is used.
pub fn endpoint() -> Option<Endpoint> {
    let configured = crate::effective_config::string_de("conversations.web_cdp_endpoint", "");
    if !configured.trim().is_empty() {
        let configured = configured.trim();
        if let Some(address) = configured.strip_prefix("tcp:") {
            return Some(Endpoint::Tcp(address.to_string()));
        }
        return Some(Endpoint::Abstract(configured.to_string()));
    }
    devtools_sockets()
        .first()
        .map(|name| Endpoint::Abstract(name.clone()))
}

/// Connects to the browser of the device.
///
/// MEASURED (2026-12-04, the phone): the socket of the DevTools of the
/// browser is REFUSED while the browser is starting and while the previous
/// connection is still open (the DevTools of Android serves one client at
/// a time).  The connection is therefore tried three times before the
/// answer `no_browser` is given: the daemon does not invent a browser.
pub fn browser() -> Result<Browser, String> {
    let endpoint = endpoint().ok_or_else(|| {
        "there is no browser of the device: no DevTools socket is open".to_string()
    })?;
    let mut last = String::new();
    for attempt in 1..=3u32 {
        let connected = match &endpoint {
            Endpoint::Abstract(name) => {
                CdpClient::connect_abstract(name).map_err(|e| e.to_string())
            }
            Endpoint::Tcp(address) => CdpClient::connect_tcp(address).map_err(|e| e.to_string()),
        };
        match connected {
            Ok(mut client) => {
                client.set_timeout(call_timeout());
                return Ok(Browser::new(Arc::new(client)));
            }
            Err(e) => {
                last = e;
                if attempt < 3 {
                    std::thread::sleep(Duration::from_millis(500));
                }
            }
        }
    }
    Err(last)
}

/// The time that a call of the browser waits.
fn call_timeout() -> Duration {
    Duration::from_millis(crate::effective_config::u64_de(
        "conversations.web_cdp_timeout_ms",
        30_000,
    ))
}

/// The time that the wait of an element waits.
fn wait_timeout() -> Duration {
    Duration::from_millis(crate::effective_config::u64_de(
        "conversations.web_cdp_wait_ms",
        15_000,
    ))
}

/// Turns on the domains of the protocol that a session needs.
///
/// MEASURED (2026-12-04, the sandbox, a Chromium 159): without
/// `Network.enable` the browser does NOT push the events of the traffic,
/// so the attachments of the page are EMPTY.  The error is ignored: a
/// browser that refuses one of the three domains still serves the other
/// two.
fn enable(session: &Session) {
    let _ = session.enable();
}

/// The page of the browser that shows the web of a service.
///
/// It NEVER takes a page away from the owner: it looks for a page that
/// ALREADY shows the service and, when there is none, it opens a new one.
pub fn page_for(browser: &Browser, service: &str) -> Result<Session, String> {
    let Some(recipe) = recipe(service) else {
        return Err(format!("{} is not a service of the web versions", service));
    };
    let host = megadaemon_webcdp::host_of(recipe.web_url);
    let targets = browser.targets().map_err(|e| e.to_string())?;
    for target in targets.iter().filter(|t| t.kind == "page") {
        if megadaemon_webcdp::host_of(&target.url) == host {
            if let Ok(session) = browser.attach(&target.id) {
                enable(&session);
                return Ok(session);
            }
        }
    }
    let session = browser
        .new_page(recipe.web_url)
        .map_err(|e| e.to_string())?;
    enable(&session);
    Ok(session)
}

/// The page that a call of the daemon works on.
///
/// When the service is known, it is the page that shows it (or a new one);
/// when it is not, it is the first page that the browser has open (the
/// one of the owner): the call never takes a page away.
fn page_any(browser: &Browser, service: &str) -> Result<Session, String> {
    if !service.is_empty() {
        return page_for(browser, service);
    }
    let targets = browser.targets().map_err(|e| e.to_string())?;
    for target in targets.iter().filter(|t| t.kind == "page") {
        if let Ok(session) = browser.attach(&target.id) {
            enable(&session);
            return Ok(session);
        }
    }
    let session = browser.new_page("about:blank").map_err(|e| e.to_string())?;
    enable(&session);
    Ok(session)
}

/// The values that a recipe can use inside its steps.
pub struct Vars {
    /// The email of the account (the login).
    pub email: String,
    /// The message (the send).
    pub text: String,
    /// The id of the conversation (the read).
    pub id: String,
}

impl Vars {
    /// Fills the placeholders of a value of a step.
    fn fill(&self, value: &str) -> String {
        value
            .replace("{email}", &self.email)
            .replace("{text}", &self.text)
            .replace("{id}", &self.id)
    }
}

/// What went wrong in a step of a recipe.
#[derive(Clone, Debug)]
pub enum StepError {
    /// The step needs a HUMAN (a password, a challenge, a consent).
    NeedsHuman(String),
    /// The step failed.
    Failed(String),
}

impl StepError {
    /// The text of the failure.
    fn detail(&self) -> &str {
        match self {
            StepError::NeedsHuman(text) => text,
            StepError::Failed(text) => text,
        }
    }
}

/// Runs the steps of a recipe and answers what it did.
pub fn run_steps(session: &Session, steps: &[Step], vars: &Vars) -> Result<Vec<Value>, StepError> {
    let mut trace: Vec<Value> = Vec::new();
    for step in steps {
        let value = vars.fill(step.value);
        match step.action {
            Action::Navigate => {
                session
                    .navigate(&value)
                    .map_err(|e| StepError::Failed(e.to_string()))?;
                trace.push(json!({ "action": "navigate", "url": value, "note": step.note }));
            }
            Action::WaitFor => {
                // A step without a selector waits for a TEXT (the buttons of
                // the login change their class with every deploy).
                let there = if step.selector.is_empty() {
                    session
                        .wait_for_text(&value, wait_timeout())
                        .map_err(|e| StepError::Failed(e.to_string()))?
                } else {
                    session
                        .wait_for(step.selector, wait_timeout())
                        .map_err(|e| StepError::Failed(e.to_string()))?
                };
                if !there {
                    return Err(StepError::Failed(format!(
                        "the element {} did not appear: {}",
                        step.selector, step.note
                    )));
                }
                trace.push(
                    json!({ "action": "wait_for", "selector": step.selector, "note": step.note }),
                );
            }
            Action::Type => {
                let there = session
                    .type_text(step.selector, &value)
                    .map_err(|e| StepError::Failed(e.to_string()))?;
                if !there {
                    return Err(StepError::Failed(format!(
                        "the element {} is not there: {}",
                        step.selector, step.note
                    )));
                }
                trace.push(
                    json!({ "action": "type", "selector": step.selector, "note": step.note }),
                );
            }
            Action::Click => {
                let there = if step.selector.is_empty() {
                    session
                        .click_text(&value)
                        .map_err(|e| StepError::Failed(e.to_string()))?
                } else {
                    session
                        .click(step.selector)
                        .map_err(|e| StepError::Failed(e.to_string()))?
                };
                if !there {
                    return Err(StepError::Failed(format!(
                        "the element {} is not there: {}",
                        step.selector, step.note
                    )));
                }
                trace.push(json!({
                    "action": "click",
                    "selector": step.selector,
                    "text": value,
                    "note": step.note
                }));
            }
            Action::PressKey => {
                session
                    .press_key(&value)
                    .map_err(|e| StepError::Failed(e.to_string()))?;
                trace.push(json!({ "action": "press_key", "key": value, "note": step.note }));
            }
            Action::Read => {
                let items = session
                    .query(step.selector)
                    .map_err(|e| StepError::Failed(e.to_string()))?;
                trace.push(json!({
                    "action": "read",
                    "selector": step.selector,
                    "items": items,
                    "note": step.note
                }));
            }
            Action::Human => {
                return Err(StepError::NeedsHuman(step.note.to_string()));
            }
        }
    }
    Ok(trace)
}

/// A name that can be a file.
fn safe_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if clean.is_empty() {
        "file".to_string()
    } else {
        clean
    }
}

/// `true` when the type of a file is one that a language model can read.
fn is_text(mime_type: &str) -> bool {
    let mime = mime_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    mime.starts_with("text/")
        || mime == "application/json"
        || mime == "application/xml"
        || mime.ends_with("+json")
        || mime.ends_with("+xml")
        || mime == "application/javascript"
}

/// The directory of the attachments of a service and of an account.
fn attachments_dir(service: &str, account: &AccountRef) -> PathBuf {
    PathBuf::from(crate::cockpit_server::state_dir())
        .join("web")
        .join(safe_name(service))
        .join(safe_name(&account.id))
        .join("attachments")
}

/// Saves the attachments that the page loaded and answers them.
///
/// The bytes come from the traffic of the page (`Network.getResponseBody`):
/// the browser already downloaded them, the daemon only keeps them.
///
/// The entries carry the shape that the route of the attachments reads
/// (`attachments.rs`): `path` and `mime`.
pub fn save_attachments(session: &Session, service: &str, account: &AccountRef) -> Vec<Value> {
    let max = crate::effective_config::u64_de("conversations.web_cdp_attachments_max", 20) as usize;
    let dir = attachments_dir(service, account);
    let _ = std::fs::create_dir_all(&dir);
    let mut out: Vec<Value> = Vec::new();
    for attachment in session.attachments().into_iter().take(max) {
        let Ok(bytes) = session.response_body(&attachment.request_id) else {
            continue;
        };
        if bytes.is_empty() {
            continue;
        }
        let path = dir.join(safe_name(&attachment.name));
        if crate::util_fs::write_atomic(&path, &bytes, ATTACHMENT_MODE).is_err() {
            continue;
        }
        let text = if is_text(&attachment.mime_type) {
            Some(
                String::from_utf8_lossy(&bytes)
                    .chars()
                    .take(ATTACHMENT_TEXT_CHARS)
                    .collect::<String>(),
            )
        } else {
            None
        };
        out.push(json!({
            "kind": kind_of(&attachment.mime_type),
            "name": attachment.name,
            "mime": attachment.mime_type,
            "size": bytes.len(),
            "path": path.to_string_lossy(),
            "url": attachment.url,
            "text": text,
        }));
    }
    out
}

/// The kind of an attachment (the one that the store uses).
fn kind_of(mime_type: &str) -> &'static str {
    let mime = mime_type.to_ascii_lowercase();
    if mime.starts_with("image/") {
        "image"
    } else if mime.starts_with("audio/") {
        "audio"
    } else {
        "file"
    }
}

/// The text of a page (the first characters of it).
fn page_text(session: &Session) -> String {
    session
        .evaluate(&format!(
            "document.body ? String(document.body.innerText || '').slice(0, {}) : ''",
            PAGE_TEXT_CHARS
        ))
        .ok()
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_default()
}

/// The title of a page.
fn page_title(session: &Session) -> String {
    session
        .evaluate("document.title || ''")
        .ok()
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_default()
}

/// The now (Unix seconds).
fn now_epoch() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// The conversations that the browser has OPEN.
///
/// It READS the pages that are already open: it never navigates (that would
/// take the page of the owner away) and it never sends anything.
///
/// THE ACCOUNT IS PART OF THE KEY: the id of the conversation is
/// "<id of the account>@<id of the target>", so two accounts of the same
/// service NEVER merge into one conversation.
pub fn open_pages(max: usize) -> Vec<Value> {
    let _guard = browser_guard();
    let Ok(browser) = browser() else {
        return Vec::new();
    };
    let Ok(targets) = browser.targets() else {
        return Vec::new();
    };
    let mut out: Vec<Value> = Vec::new();
    for target in targets.iter().filter(|t| t.kind == "page").take(max) {
        let Some(service) = service_of_url(&target.url) else {
            continue;
        };
        let Ok(session) = browser.attach(&target.id) else {
            continue;
        };
        enable(&session);
        let Ok(account) = session.account(service) else {
            continue;
        };
        let text = page_text(&session);
        let title = page_title(&session);
        let attachments = save_attachments(&session, service, &account);
        // A page with no text but with attachments is not empty: the
        // attachments of the page are part of the conversation.
        let messages = if text.trim().is_empty() && attachments.is_empty() {
            Vec::new()
        } else {
            vec![json!({
                "id": format!("{}:body", target.id),
                "role": "page",
                "content": text,
                "ts": now_epoch(),
                "kind": "text",
                "verified": true,
                "attachments": attachments,
            })]
        };
        out.push(json!({
            "service": service,
            "id": format!("{}@{}", account.id, target.id),
            "title": title,
            "updated_at": now_epoch(),
            "model": "",
            "messages": messages,
            "source": target.url,
            "origin": "web_api",
            "access": if messages.is_empty() { "metadatos" } else { "completo" },
            "hub_source": "web_versions",
            "note": format!("{} | the page that the browser has open", account.line()),
            "peer_phone": "",
            "account": account.to_json(),
        }));
    }
    out
}

/// Opens the web of a service and answers what the page shows.
pub fn open(args: &Value) -> Value {
    let _guard = browser_guard();
    let asked = args
        .get("url")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let mut service = args
        .get("service")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if service.is_empty() {
        service = service_of_url(&asked).unwrap_or("").to_string();
    }
    let url = if !asked.is_empty() {
        asked
    } else {
        match recipe(&service) {
            Some(r) => r.web_url.to_string(),
            None => {
                return json!({
                    "ok": false,
                    "error": "unknown_service",
                    "services": services()
                })
            }
        }
    };
    let browser = match browser() {
        Ok(browser) => browser,
        Err(e) => return json!({ "ok": false, "error": "no_browser", "detail": e }),
    };
    let session = match page_any(&browser, &service) {
        Ok(session) => session,
        Err(e) => return json!({ "ok": false, "error": "no_page", "detail": e }),
    };
    if session.navigate(&url).is_err() {
        return json!({ "ok": false, "error": "navigate_failed", "url": url });
    }
    std::thread::sleep(wait_timeout().min(Duration::from_millis(2500)));
    let title = page_title(&session);
    let text = page_text(&session);
    let account = session.account(&service).unwrap_or_default();
    let attachments = save_attachments(&session, &service, &account);
    json!({
        "ok": true,
        "service": service,
        "url": url,
        "title": title,
        "text": text,
        "account": account.to_json(),
        "attachments": attachments,
        "note": "the selectors of the recipes are NOT VERIFIED: this is the first run against the real page"
    })
}

/// Evaluates JavaScript in the page and answers the value.
pub fn eval(args: &Value) -> Value {
    let _guard = browser_guard();
    let expression = args
        .get("expression")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if expression.is_empty() {
        return json!({ "ok": false, "error": "empty_expression" });
    }
    let service = args
        .get("service")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let browser = match browser() {
        Ok(browser) => browser,
        Err(e) => return json!({ "ok": false, "error": "no_browser", "detail": e }),
    };
    let session = match page_any(&browser, &service) {
        Ok(session) => session,
        Err(e) => return json!({ "ok": false, "error": "no_page", "detail": e }),
    };
    match session.evaluate(&expression) {
        Ok(value) => {
            let account = session.account(&service).unwrap_or_default();
            json!({
                "ok": true,
                "service": service,
                "value": value,
                "account": account.to_json()
            })
        }
        Err(e) => json!({ "ok": false, "error": "evaluate_failed", "detail": e.to_string() }),
    }
}

/// WHAT WOULD BE SENT (the preview of the send).
fn preview(recipe: &Recipe, text: &str) -> Value {
    let steps: Vec<Value> = recipe
        .send
        .iter()
        .map(|step| {
            let mut value = step.value.to_string();
            if value.contains("{text}") {
                value = value.replace("{text}", text);
            }
            json!({
                "action": format!("{:?}", step.action),
                "selector": step.selector,
                "value": value,
                "note": step.note
            })
        })
        .collect();
    json!({
        "service": recipe.service,
        "web_url": recipe.web_url,
        "steps": steps,
        "verified": recipe.verified,
        "note": recipe.note
    })
}

/// Sends a message in the web of a service (with the confirmation).
pub fn send(args: &Value) -> Value {
    let _guard = browser_guard();
    let service = args
        .get("service")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let text = args
        .get("text")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let confirm = args
        .get("confirm")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let Some(recipe) = recipe(&service) else {
        return json!({ "ok": false, "error": "unknown_service", "services": services() });
    };
    if text.trim().is_empty() {
        return json!({ "ok": false, "error": "empty_text" });
    }
    if !confirm {
        return json!({
            "ok": false,
            "error": "confirm_required",
            "message": "nothing is sent until you confirm it: call it again with confirm=true",
            "preview": preview(recipe, &text)
        });
    }
    let browser = match browser() {
        Ok(browser) => browser,
        Err(e) => return json!({ "ok": false, "error": "no_browser", "detail": e }),
    };
    let session = match page_for(&browser, &service) {
        Ok(session) => session,
        Err(e) => return json!({ "ok": false, "error": "no_page", "detail": e }),
    };
    let account = session.account(&service).unwrap_or_default();
    let vars = Vars {
        email: String::new(),
        text: text.clone(),
        id: String::new(),
    };
    match run_steps(&session, recipe.send, &vars) {
        Ok(steps) => json!({
            "ok": true,
            "service": service,
            "account": account.to_json(),
            "steps": steps,
            "attachments": save_attachments(&session, &service, &account)
        }),
        Err(e) => json!({
            "ok": false,
            "error": "send_failed",
            "detail": e.detail(),
            "service": service,
            "account": account.to_json()
        }),
    }
}

/// Runs a flow of the recipe of a service.
///
/// The flows are `list` (the conversations of the sidebar), `read` (the
/// messages of one conversation), `send` (the message, WITH the
/// confirmation) and `settings` (the settings of the account).
pub fn flow(args: &Value) -> Value {
    let _guard = browser_guard();
    let service = args
        .get("service")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let which = args
        .get("flow")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let text = args
        .get("text")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let id = args
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let confirm = args
        .get("confirm")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let Some(recipe) = recipe(&service) else {
        return json!({ "ok": false, "error": "unknown_service", "services": services() });
    };
    let steps: &[Step] = match which.as_str() {
        "list" => recipe.list,
        "read" => recipe.read,
        "send" => recipe.send,
        "settings" => recipe.settings,
        _ => {
            return json!({
                "ok": false,
                "error": "unknown_flow",
                "flows": ["list", "read", "send", "settings"]
            })
        }
    };
    if which == "send" && !confirm {
        return json!({
            "ok": false,
            "error": "confirm_required",
            "message": "nothing is sent until you confirm it: call it again with confirm=true",
            "preview": preview(recipe, &text)
        });
    }
    let browser = match browser() {
        Ok(browser) => browser,
        Err(e) => return json!({ "ok": false, "error": "no_browser", "detail": e }),
    };
    let session = match page_for(&browser, &service) {
        Ok(session) => session,
        Err(e) => return json!({ "ok": false, "error": "no_page", "detail": e }),
    };
    let account = session.account(&service).unwrap_or_default();
    let vars = Vars {
        email: String::new(),
        text: text.clone(),
        id: id.clone(),
    };
    match run_steps(&session, steps, &vars) {
        Ok(done) => json!({
            "ok": true,
            "service": service,
            "flow": which,
            "account": account.to_json(),
            "steps": done,
            "attachments": save_attachments(&session, &service, &account)
        }),
        Err(e) => json!({
            "ok": false,
            "error": "flow_failed",
            "detail": e.detail(),
            "service": service,
            "flow": which,
            "account": account.to_json()
        }),
    }
}

/// Runs the login of a service until it needs a human.
///
/// The daemon NEVER types a password: the recipe stops at the step of the
/// human and the answer says so.
pub fn login(args: &Value) -> Value {
    let _guard = browser_guard();
    let service = args
        .get("service")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let email = args
        .get("email")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let Some(recipe) = recipe(&service) else {
        return json!({ "ok": false, "error": "unknown_service", "services": services() });
    };
    let browser = match browser() {
        Ok(browser) => browser,
        Err(e) => return json!({ "ok": false, "error": "no_browser", "detail": e }),
    };
    let session = match page_for(&browser, &service) {
        Ok(session) => session,
        Err(e) => return json!({ "ok": false, "error": "no_page", "detail": e }),
    };
    let account = session.account(&service).unwrap_or_default();
    let vars = Vars {
        email: email.clone(),
        text: String::new(),
        id: String::new(),
    };
    // The login of the service: it opens the page of the provider and it
    // stops at the step of the password, which is of the human.
    let steps: Vec<Step> = recipe.login_steps.to_vec();
    match run_steps(&session, &steps, &vars) {
        Ok(done) => json!({
            "ok": true,
            "service": service,
            "provider": recipe.login_provider,
            "account": account.to_json(),
            "steps": done
        }),
        Err(StepError::NeedsHuman(note)) => json!({
            "ok": false,
            "error": "login_needs_a_human",
            "detail": note,
            "service": service,
            "provider": recipe.login_provider,
            "account": account.to_json(),
            "hint": "the password and the second factor are typed by the human on the screen of the phone"
        }),
        Err(e) => json!({
            "ok": false,
            "error": "login_failed",
            "detail": e.detail(),
            "service": service,
            "provider": recipe.login_provider,
            "account": account.to_json(),
            "hint": "the texts of the buttons of the login change with the locale: check the recipe"
        }),
    }
}

/// The recipes of every service (the table).
pub fn recipes_json() -> Value {
    let list: Vec<Value> = services()
        .into_iter()
        .filter_map(megadaemon_webcdp::recipe_json)
        .collect();
    json!({
        "ok": true,
        "count": list.len(),
        "recipes": list,
        "note": "the selectors are NOT VERIFIED: nobody has run them against the real pages"
    })
}

/// The state of the browser and of the recipes.
pub fn status() -> Value {
    let _guard = browser_guard();
    let sockets = devtools_sockets();
    let endpoint = endpoint();
    let browser = browser();
    let (targets, version) = match &browser {
        Ok(browser) => {
            let targets = match browser.targets() {
                Ok(targets) => targets
                    .iter()
                    .map(|t| {
                        json!({
                            "id": t.id,
                            "kind": t.kind,
                            "url": t.url,
                            "title": t.title,
                            "service": service_of_url(&t.url),
                        })
                    })
                    .collect::<Vec<Value>>(),
                Err(e) => vec![json!({ "error": e.to_string() })],
            };
            let version = browser
                .client()
                .call("Browser.getVersion", json!({}))
                .ok()
                .and_then(|v| {
                    v.get("product")
                        .and_then(|p| p.as_str())
                        .map(|s| s.to_string())
                })
                .unwrap_or_default();
            (targets, version)
        }
        Err(e) => (vec![json!({ "error": e })], String::new()),
    };
    json!({
        "ok": true,
        "sockets": sockets,
        "endpoint": match endpoint {
            Some(Endpoint::Abstract(name)) => json!({ "kind": "abstract", "name": name }),
            Some(Endpoint::Tcp(address)) => json!({ "kind": "tcp", "address": address }),
            None => Value::Null,
        },
        "reachable": browser.is_ok(),
        "browser": version,
        "targets": targets,
        "recipes": services(),
        "verified_recipes": 0,
        "note": "the selectors of the recipes are NOT VERIFIED: nobody has run them against the real pages"
    })
}

/// The tools of the web versions.
pub fn tool_definitions() -> Value {
    json!([
        {
            "name": "web_open",
            "description": "Opens the web version of a service in the browser of the phone (the DevTools socket of Chrome or of a WebView; no adb needed) and answers the title, the text of the page, the account that is signed in and the attachments that the page loaded (saved in the state of the instance).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "service": { "type": "string", "description": "The service (claude, chatgpt, gemini, grok, deepseek, kimi, minimax, manus). Its recipe says the URL." },
                    "url": { "type": "string", "description": "The URL to open; it wins over the service." },
                    "wait_ms": { "type": "integer", "description": "How long it waits for the page (milliseconds)." }
                }
            }
        },
        {
            "name": "web_eval",
            "description": "Runs JavaScript in the page of the browser of the phone and answers the value. The account that is signed in comes with the answer.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "expression": { "type": "string", "description": "The JavaScript to run." },
                    "service": { "type": "string", "description": "The service, to say which account is signed in." }
                },
                "required": ["expression"]
            }
        },
        {
            "name": "web_send",
            "description": "Sends a message in the web version of a service. It ALWAYS asks first: the first call answers what WOULD be sent and nothing leaves the device until the second call says confirm=true.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "service": { "type": "string", "description": "The service." },
                    "text": { "type": "string", "description": "The message to send." },
                    "confirm": { "type": "boolean", "default": false, "description": "Required to send: the first call only shows what would be sent." }
                },
                "required": ["service", "text"]
            }
        },
        {
            "name": "web_login",
            "description": "Runs the login of a service with the Google account of the owner (or with its email) until the step that needs a human: the daemon NEVER types a password, the human does that part on the screen of the phone.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "service": { "type": "string", "description": "The service." },
                    "email": { "type": "string", "description": "The email of the account (the Google one when the service signs in with Google)." }
                },
                "required": ["service"]
            }
        },
        {
            "name": "web_flow",
            "description": "Runs one flow of the recipe of a service in the browser of the phone: the list of the conversations, the reading of one conversation, the settings of the account or the send of a message (the send ALWAYS asks first).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "service": { "type": "string", "description": "The service." },
                    "flow": { "type": "string", "enum": ["list", "read", "send", "settings"], "description": "The flow of the recipe." },
                    "id": { "type": "string", "description": "The id of the conversation (the flow read)." },
                    "text": { "type": "string", "description": "The message (the flow send)." },
                    "confirm": { "type": "boolean", "default": false, "description": "Required by the flow send: the first call only shows what would be sent." }
                },
                "required": ["service", "flow"]
            }
        },
        {
            "name": "web_recipes",
            "description": "The recipes of every service as data: the URLs, the selectors, the endpoints that the research measured and the steps of the login with Google. The selectors are NOT VERIFIED.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "web_status",
            "description": "The state of the browser of the phone: the DevTools sockets that are open, the pages that are open and the recipes that there are.",
            "inputSchema": { "type": "object", "properties": {} }
        }
    ])
}

/// The dispatcher of the tools of the web versions.
pub fn dispatch(name: &str, args: &Value) -> Option<Value> {
    match name {
        "web_open" => Some(open(args)),
        "web_eval" => Some(eval(args)),
        "web_send" => Some(send(args)),
        "web_login" => Some(login(args)),
        "web_flow" => Some(flow(args)),
        "web_recipes" => Some(recipes_json()),
        "web_status" => Some(status()),
        _ => None,
    }
}

/// The routes of the web versions.
///
/// GET  /api/web/status    -> the state of the browser
/// GET  /api/web/recipes   -> the table of the recipes
/// POST /api/web/open      -> opens a page
/// POST /api/web/eval      -> runs JavaScript
/// POST /api/web/send      -> sends a message (it asks first)
/// POST /api/web/login     -> runs the login until it needs a human
/// POST /api/web/flow      -> runs a flow of the recipe
pub fn route(path: &str, body: &Value) -> Option<Value> {
    match path {
        "/api/web/status" => Some(status()),
        "/api/web/recipes" => Some(recipes_json()),
        "/api/web/open" => Some(open(body)),
        "/api/web/eval" => Some(eval(body)),
        "/api/web/send" => Some(send(body)),
        "/api/web/login" => Some(login(body)),
        "/api/web/flow" => Some(flow(body)),
        _ => None,
    }
}
