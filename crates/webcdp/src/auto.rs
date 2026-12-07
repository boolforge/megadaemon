// ! The automation API: what a Puppeteer does, over the protocol.
//!
// ! WHAT IT OFFERS
//! --------------
//! * `navigate`: open a page.
//! * `wait_for`: wait until an element is there.
//! * `query`: read the elements that match a selector.
//! * `click`: click an element.
//! * `type`: write in an element.
//! * `evaluate`: run JavaScript and read the value.
//! * `screenshot`: the picture of the page.
//! * `network`: the requests and the answers that the page did.
//! * `cookies`: the cookies of the page, WITHOUT their value.
//!
// ! THE RULE OF THE SECRETS
//! -----------------------
// ! A cookie comes back with its name, its size and its fingerprint
//! (`sha16`), never with its value.  A header of the network that carries a
//! secret is shown as `[redacted sha16:....]`.  The body of a request is
// ! NOT shown at all: it may carry the message of the user and a token.

use crate::cdp::{CdpError, Session};
use crate::redact;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

// / The most elements that a query returns.
const MAX_ELEMENTS: usize = 200;

// / The most characters that are read of an element.
const MAX_TEXT: usize = 400;

// / A request from the network that the page did.
#[derive(Clone, Debug)]
pub struct NetworkEntry {
    // /The id of the request.
    pub id: String,
    // /The method of the request.
    pub method: String,
    // /The URL of the request.
    pub url: String,
    // / The status of the answer.
    pub status: Option<u64>,
    // / The type of the answer.
    pub mime_type: String,
    // / The headers of the request, with the secrets already hidden.
    pub request_headers: Vec<(String, String)>,
    // / The headers of the answer, with the secrets already hidden.
    pub response_headers: Vec<(String, String)>,
    /// `true` when the request had a body (its content is never shown).
    pub has_body: bool,
}

// / An attachment that the page loaded (a picture, a file, an audio).
#[derive(Clone, Debug)]
pub struct Attachment {
    // / The id of the request that brought it.
    pub request_id: String,
    // /The name of the file.
    pub name: String,
    // /The URL of the file.
    pub url: String,
    // /The type of the file.
    pub mime_type: String,
}

// / A cookie of the page: its name, never its value.
#[derive(Clone, Debug)]
pub struct CookieInfo {
    // / The name of the cookie.
    pub name: String,
    // /The domain of the cookie.
    pub domain: String,
    // / The path of the cookie.
    pub path: String,
    // / The day it expires (-1 when it is a session cookie).
    pub expires: f64,
    // / It is only for the HTTP.
    pub http_only: bool,
    // / It only travels by HTTPS.
    pub secure: bool,
    // / The size of the value.
    pub value_len: usize,
    // / The fingerprint of the value (sha16).
    pub value_sha16: String,
}

// / The pairs of a JSON object that is a map.
fn header_pairs(value: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Some(map) = value.as_object() {
        for (name, item) in map {
            let text = match item {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            out.push((name.clone(), text));
        }
    }
    out
}

impl Session {
    // / Turns on the domains that the API needs.
    pub fn enable(&self) -> Result<(), CdpError> {
        self.call("Page.enable", json!({}))?;
        self.call("Runtime.enable", json!({}))?;
        self.call("Network.enable", json!({}))?;
        Ok(())
    }

    // / Opens a page.
    pub fn navigate(&self, url: &str) -> Result<Value, CdpError> {
        self.call("Page.navigate", json!({ "url": url }))
    }

    // / Runs JavaScript and returns its value.
    ///
    // / The expression NEVER appears in an error: it may carry a token.
    pub fn evaluate(&self, expression: &str) -> Result<Value, CdpError> {
        let answer = self.call(
            "Runtime.evaluate",
            json!({
                "expression": expression,
                "returnByValue": true,
                "awaitPromise": true,
            }),
        )?;
        if let Some(details) = answer.get("exceptionDetails") {
            let text = details
                .get("exception")
                .and_then(|e| e.get("description"))
                .and_then(|d| d.as_str())
                .or_else(|| details.get("text").and_then(|t| t.as_str()))
                .unwrap_or("the expression failed");
            let mut clean: String = text
                .lines()
                .next()
                .unwrap_or("the expression failed")
                .to_string();
            if clean.len() > 200 {
                clean.truncate(200);
            }
            return Err(CdpError::Protocol(self.client().scrub(&clean)));
        }
        Ok(answer
            .get("result")
            .and_then(|v| v.get("value"))
            .cloned()
            .unwrap_or(Value::Null))
    }

    // / Waits until an element is on the page.
    ///
    /// It answers `true` when the element appeared and `false` when the
    // /time ran out.
    pub fn wait_for(&self, selector: &str, timeout: Duration) -> Result<bool, CdpError> {
        let deadline = Instant::now() + timeout;
        let expression = format!("!!document.querySelector({})", json!(selector));
        loop {
            let found = self
                .evaluate(&expression)
                .ok()
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if found {
                return Ok(true);
            }
            if Instant::now() >= deadline {
                return Ok(false);
            }
            std::thread::sleep(Duration::from_millis(120));
        }
    }

    /// Waits until an element whose text contains `text` is in the page.
    ///
    // / It is the way of waiting for a button whose selector changes with
    // / every deploy of the web (the recipes use it for the buttons of the
    /// login).
    pub fn wait_for_text(&self, text: &str, timeout: Duration) -> Result<bool, CdpError> {
        let deadline = Instant::now() + timeout;
        let expression = format!(
            "(function() {{ var nodes = Array.from(document.querySelectorAll('button, a, [role=\"button\"], div[role=\"button\"]')); var wanted = {}.toLowerCase(); return nodes.some(function(n) {{ return String(n.innerText || n.value || '').trim().toLowerCase().indexOf(wanted) >= 0; }}); }})()",
            json!(text)
        );
        loop {
            let found = self
                .evaluate(&expression)
                .ok()
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if found {
                return Ok(true);
            }
            if Instant::now() >= deadline {
                return Ok(false);
            }
            std::thread::sleep(Duration::from_millis(120));
        }
    }

    // / Reads the elements that match a selector.
    pub fn query(&self, selector: &str) -> Result<Vec<Value>, CdpError> {
        let expression = format!(
            "Array.from(document.querySelectorAll({})).slice(0, {}).map(function(el) {{ return {{ tag: el.tagName, id: el.id || '', cls: String(el.className || ''), text: String(el.innerText || '').slice(0, {}), value: String(el.value || '').slice(0, {}), href: el.href || '', label: el.getAttribute('aria-label') || '', name: el.name || '' }}; }})",
            json!(selector),
            MAX_ELEMENTS,
            MAX_TEXT,
            MAX_TEXT
        );
        let value = self.evaluate(&expression)?;
        Ok(value.as_array().cloned().unwrap_or_default())
    }

    /// Clicks an element.
    pub fn click(&self, selector: &str) -> Result<bool, CdpError> {
        let expression = format!(
            "(function() {{ var el = document.querySelector({}); if (!el) return false; el.scrollIntoView(); el.click(); return true; }})()",
            json!(selector)
        );
        Ok(self.evaluate(&expression)?.as_bool().unwrap_or(false))
    }

    /// Writes in an element.
    ///
    // / The text goes in the box and the page receives the event that says
    /// that the box changed: without it, a page that listens to `input`
    // /does not notice anything.
    pub fn type_text(&self, selector: &str, text: &str) -> Result<bool, CdpError> {
        let focused = self.evaluate(&format!(
            "(function() {{ var el = document.querySelector({}); if (!el) return false; el.focus(); return true; }})()",
            json!(selector)
        ))?;
        if focused.as_bool() != Some(true) {
            return Ok(false);
        }
        self.call("Input.insertText", json!({ "text": text }))?;
        let expression = format!(
            "(function() {{ var el = document.querySelector({}); if (!el) return false; el.dispatchEvent(new Event('input', {{ bubbles: true }})); el.dispatchEvent(new Event('change', {{ bubbles: true }})); return true; }})()",
            json!(selector)
        );
        Ok(self.evaluate(&expression)?.as_bool().unwrap_or(false))
    }

    /// Clicks the first element whose text contains `text`.
    ///
    // / It is the way of clicking a button whose selector changes with every
    // / deploy of the web (the recipes of the services use it for the
    // / buttons of the login).
    pub fn click_text(&self, text: &str) -> Result<bool, CdpError> {
        let expression = format!(
            "(function() {{ var nodes = Array.from(document.querySelectorAll('button, a, [role=\"button\"], input[type=\"submit\"]')); var wanted = {}.toLowerCase(); var el = nodes.find(function(n) {{ return String(n.innerText || n.value || '').trim().toLowerCase().indexOf(wanted) >= 0; }}); if (!el) return false; el.scrollIntoView(); el.click(); return true; }})()",
            json!(text)
        );
        Ok(self.evaluate(&expression)?.as_bool().unwrap_or(false))
    }

    /// Presses a key (`Enter`, `Tab`, `Escape`).
    pub fn press_key(&self, key: &str) -> Result<(), CdpError> {
        let (code, code_number, text) = match key {
            "Enter" => ("Enter", 13u64, "\r"),
            "Tab" => ("Tab", 9, "\t"),
            "Escape" => ("Escape", 27, "\u{1b}"),
            other => {
                return Err(CdpError::Protocol(format!(
                    "the key {} is not known",
                    other
                )))
            }
        };
        self.call(
            "Input.dispatchKeyEvent",
            json!({
                "type": "keyDown",
                "key": key,
                "code": code,
                "windowsVirtualKeyCode": code_number,
                "nativeVirtualKeyCode": code_number,
                "text": text
            }),
        )?;
        self.call(
            "Input.dispatchKeyEvent",
            json!({
                "type": "keyUp",
                "key": key,
                "code": code,
                "windowsVirtualKeyCode": code_number,
                "nativeVirtualKeyCode": code_number
            }),
        )?;
        Ok(())
    }

    // / The picture of the page (PNG).
    pub fn screenshot(&self) -> Result<Vec<u8>, CdpError> {
        let answer = self.call("Page.captureScreenshot", json!({ "format": "png" }))?;
        let data = answer.get("data").and_then(|v| v.as_str()).unwrap_or("");
        crate::ws::base64_decode(data)
            .ok_or_else(|| CdpError::Protocol("the screenshot did not arrive".to_string()))
    }

    // / The requests and the answers that the page gave.
    pub fn network(&self) -> Vec<NetworkEntry> {
        let mut out: Vec<NetworkEntry> = Vec::new();
        for event in self.client().events() {
            match event.method.as_str() {
                "Network.requestWillBeSent" => {
                    let request = &event.params["request"];
                    let id = event.params["requestId"].as_str().unwrap_or("").to_string();
                    let url = request["url"].as_str().unwrap_or("").to_string();
                    let method = request["method"].as_str().unwrap_or("").to_string();
                    let headers = header_pairs(&request["headers"]);
                    let has_body = request
                        .get("postData")
                        .map(|v| !v.as_str().unwrap_or("").is_empty())
                        .unwrap_or(false);
                    let position = out.iter().position(|e| e.id == id);
                    match position {
                        Some(index) => {
                            out[index].method = method;
                            out[index].url = url;
                            out[index].request_headers = redact::describe_headers(&headers);
                            out[index].has_body = has_body;
                        }
                        None => out.push(NetworkEntry {
                            id,
                            method,
                            url,
                            status: None,
                            mime_type: String::new(),
                            request_headers: redact::describe_headers(&headers),
                            response_headers: Vec::new(),
                            has_body,
                        }),
                    }
                }
                "Network.responseReceived" => {
                    let id = event.params["requestId"].as_str().unwrap_or("").to_string();
                    let response = &event.params["response"];
                    let status = response["status"].as_u64();
                    let mime_type = response["mimeType"].as_str().unwrap_or("").to_string();
                    let headers = header_pairs(&response["headers"]);
                    match out.iter().position(|e| e.id == id) {
                        Some(index) => {
                            out[index].status = status;
                            out[index].mime_type = mime_type;
                            out[index].response_headers = redact::describe_headers(&headers);
                        }
                        None => out.push(NetworkEntry {
                            id,
                            method: String::new(),
                            url: response["url"].as_str().unwrap_or("").to_string(),
                            status,
                            mime_type,
                            request_headers: Vec::new(),
                            response_headers: redact::describe_headers(&headers),
                            has_body: false,
                        }),
                    }
                }
                _ => {}
            }
        }
        out
    }

    // / The cookies of the page.
    ///
    // / IMPORTANT: the value of a cookie NEVER comes back: only its name, its
    // / size and its fingerprint.
    pub fn cookies(&self) -> Result<Vec<CookieInfo>, CdpError> {
        let answer = self.call("Network.getCookies", json!({}))?;
        let list = answer
            .get("cookies")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(list
            .iter()
            .map(|cookie| {
                let value = cookie["value"].as_str().unwrap_or("");
                CookieInfo {
                    name: cookie["name"].as_str().unwrap_or("").to_string(),
                    domain: cookie["domain"].as_str().unwrap_or("").to_string(),
                    path: cookie["path"].as_str().unwrap_or("").to_string(),
                    expires: cookie["expires"].as_f64().unwrap_or(-1.0),
                    http_only: cookie["httpOnly"].as_bool().unwrap_or(false),
                    secure: cookie["secure"].as_bool().unwrap_or(false),
                    value_len: value.len(),
                    value_sha16: redact::fingerprint(value),
                }
            })
            .collect())
    }

    /// `true` when the page has a cookie with that name.
    pub fn has_cookie(&self, name: &str) -> Result<bool, CdpError> {
        Ok(self.cookies()?.iter().any(|c| c.name == name))
    }

    // / The body of an answer of the network (the bytes of a file).
    pub fn response_body(&self, request_id: &str) -> Result<Vec<u8>, CdpError> {
        let answer = self.call(
            "Network.getResponseBody",
            json!({ "requestId": request_id }),
        )?;
        let data = answer.get("body").and_then(|v| v.as_str()).unwrap_or("");
        if answer
            .get("base64Encoded")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            return crate::ws::base64_decode(data)
                .ok_or_else(|| CdpError::Protocol("the body did not arrive".to_string()));
        }
        Ok(data.as_bytes().to_vec())
    }

    // / The attachments that the page loaded.
    ///
    // / An attachment is an answer of the network whose type is NOT the one
    // / of a page (the html, the css, the javascript and the json are not
    // / attachments).  The bytes are NOT read here: they are read, one by
    /// one, with `response_body`.
    pub fn attachments(&self) -> Vec<Attachment> {
        self.network()
            .into_iter()
            .filter(|entry| is_attachment(&entry.mime_type) && !entry.url.starts_with("data:"))
            .map(|entry| Attachment {
                request_id: entry.id,
                name: file_name(&entry.url),
                url: entry.url,
                mime_type: entry.mime_type,
            })
            .collect()
    }
}

// / The types that are NOT an attachment.
const PAGE_TYPES: &[&str] = &[
    "text/html",
    "application/xhtml+xml",
    "text/css",
    "application/javascript",
    "text/javascript",
    "application/json",
    "text/plain",
    "image/svg+xml",
];

/// `true` when the type of an answer is the one of an attachment.
fn is_attachment(mime_type: &str) -> bool {
    let mime = mime_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    !mime.is_empty() && !PAGE_TYPES.contains(&mime.as_str())
}

// / The name of a file out of its URL.
fn file_name(url: &str) -> String {
    let without_query = url.split(['?', '#']).next().unwrap_or(url);
    let last = without_query.rsplit('/').next().unwrap_or("");
    if last.is_empty() {
        "file".to_string()
    } else {
        last.to_string()
    }
}
