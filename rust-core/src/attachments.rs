// ! MegaDaemon v15 — the attachments of the conversations.
//!
// ! WHAT THIS IS
//! ------------
// ! MEASURED (2026-12-04, the boss): the thread of a conversation showed the
// ! TEXT and nothing else: the images, the audio and the files of a message
// ! they were dropped on the way to the store.  This module is the other half: it
// ! finds an attachment in the store and reads its bytes from the device.
//!
// ! THE RULE OF THE PATH
//! --------------------
// ! The path NEVER comes from the client: the route receives the service, the
// ! id of the conversation and the number of the attachment, and the daemon
// ! looks the path up in ITS OWN store.  A client can only ask for what the
// ! daemon already knows, and the route cannot be turned into a reader of
//! arbitrary files.
//!
// ! THE RANGE
//! ---------
// ! An audio player asks for the bytes it needs ("Range: bytes=0-1023") and
// ! it seeks with them: the answer is a 206 with the range and the size of
//! the file.  The rules of the range live in `megadaemon_webhttp`.

use megadaemon_webhttp::{parse_range, Rango};
use serde_json::{json, Value};

// / The most bytes that one request may read.
const MAX_BYTES: usize = 8 * 1024 * 1024;

// / What the route of an attachment answers.
pub struct Respuesta {
    // / The status (200 for the whole file, 206 for a range).
    pub status: u16,
    // /The content type of the file.
    pub mime: String,
    // / The bytes of the file (or of the range).
    pub bytes: Vec<u8>,
    // / The headers that go with them (without the final line break).
    pub extra: String,
}

/// The attachment `n` of the conversation `id` of the service `service`.
///
// / The number is the position in the flat list of the attachments of the
// / conversation: the messages in order and, in each one, its attachments in
// /order.  It is the same list that the UI paints.
pub fn busca(service: &str, id: &str, n: usize) -> Option<Value> {
    let guardada = crate::sync::get_conversation(service, id, None);
    let conv = guardada.get("conversation")?;
    let msgs = conv["messages"].as_array()?;
    let mut i = 0usize;
    for m in msgs {
        let Some(lista) = m["attachments"].as_array() else {
            continue;
        };
        for a in lista {
            if i == n {
                return Some(a.clone());
            }
            i += 1;
        }
    }
    None
}

// / The attachments of a conversation, flat, in the order of the thread.
///
// / The number of an attachment is its position in this list: it is the
// / number that the route of the download takes, so a client can ask for
// / the bytes of one of them without knowing anything about the device.
///
/// With a `mensaje` it lists only the attachments of that message (the
// / numbers are still the ones of the conversation).
pub fn lista(service: &str, id: &str, mensaje: &str) -> Value {
    let guardada = crate::sync::get_conversation(service, id, None);
    let Some(conv) = guardada.get("conversation") else {
        return json!({
            "ok": false,
            "error": "not_found",
            "hint": "that conversation does not exist",
        });
    };
    let Some(msgs) = conv["messages"].as_array() else {
        return json!({
            "ok": true,
            "service": service,
            "conversation": id,
            "count": 0,
            "attachments": Vec::<Value>::new(),
        });
    };
    let mut out: Vec<Value> = Vec::new();
    let mut n = 0usize;
    for m in msgs {
        let mid = m["id"].as_str().unwrap_or("").to_string();
        let Some(lista) = m["attachments"].as_array() else {
            continue;
        };
        for a in lista {
            let numero = n;
            n += 1;
            if !mensaje.is_empty() && mid != mensaje {
                continue;
            }
            let mut v = a.clone();
            v["n"] = json!(numero);
            v["message"] = json!(mid);
            v["url"] = json!(url_firmada(service, id, numero));
            out.push(v);
        }
    }
    json!({
        "ok": true,
        "service": service,
        "conversation": id,
        "count": out.len(),
        "attachments": out,
    })
}

// / The state of the vault of the attachments and the ones of a conversation.
///
// / The vault is content addressed: the files are named with their SHA-256
// / and the sidecar of each one says the conversations and the messages it
/// belongs to.
pub fn boveda(service: &str, id: &str) -> Value {
    let estado = crate::attachments_vault::estado();
    let lista = crate::attachments_vault::listar(service, id, "");
    json!({
        "ok": true,
        "vault": estado,
        "count": lista.len(),
        "attachments": lista,
    })
}

/// Serves the attachment `n` of the conversation `id` of the service.
///
/// `rango` is the header "Range" of the request (when there is one).
pub fn sirve(service: &str, id: &str, n: usize, rango: Option<&str>) -> Result<Respuesta, String> {
    let Some(adj) = busca(service, id, n) else {
        return Err("there is no such attachment in that conversation".into());
    };
    let path = adj["path"].as_str().unwrap_or("").trim().to_string();
    if path.is_empty() {
        return Err("the attachment has no file in the device".into());
    }
    let total = tamano(&path)?;
    let rango = rango.and_then(|h| parse_range(h, total as usize));
    let bytes = lee(&path, rango)?;
    let mut extra = String::from("Accept-Ranges: bytes");
    let status = match rango {
        Some(r) => {
            extra.push_str(&format!(
                "\r\nContent-Range: bytes {}-{}/{}",
                r.inicio, r.fin, total
            ));
            206
        }
        None => 200,
    };
    let mime = adj["mime"]
        .as_str()
        .unwrap_or("application/octet-stream")
        .trim()
        .to_string();
    let mime = if mime.is_empty() {
        "application/octet-stream".to_string()
    } else {
        mime
    };
    Ok(Respuesta {
        status,
        mime,
        bytes,
        extra,
    })
}

// / The URL of an attachment, SIGNED so that a player can ask for it
// / WITHOUT the headers of the API.
///
/// An <img> or an <audio> cannot send the X-API-Key nor the token of the
// / session: the browser only sends the cookies.  So the daemon signs the
// /url with its own secret: the signature covers the service, the
// / conversation, the number of the attachment and the hour, and it is
// /useless without the secret of the daemon.
pub fn url_firmada(service: &str, id: &str, n: usize) -> String {
    format!(
        "/api/v2/attachments?service={}&id={}&n={}&s={}",
        url_encode(service),
        url_encode(id),
        n,
        firma(service, id, n)
    )
}

// / The signature of an attachment (16 hex digits).
pub fn firma(service: &str, id: &str, n: usize) -> String {
    firma_de(service, id, n, hora_actual())
}

// / The signature of an attachment for a given hour.
fn firma_de(service: &str, id: &str, n: usize, hora: u64) -> String {
    use ring::hmac;
    let payload = format!("{}|{}|{}|{}", service, id, n, hora);
    let key = hmac::Key::new(
        hmac::HMAC_SHA256,
        crate::cockpit_server::auth_token().as_bytes(),
    );
    let tag = hmac::sign(&key, payload.as_bytes());
    tag.as_ref()
        .iter()
        .take(8)
        .map(|b| format!("{:02x}", b))
        .collect()
}

// / True when the signature of an attachment is good.
///
// / The hour of the request and the one before it are accepted (a clock that
// / jumps does not break the player).
pub fn firma_valida(service: &str, id: &str, n: usize, firma: &str) -> bool {
    if firma.is_empty() {
        return false;
    }
    let ahora = hora_actual();
    for h in [ahora, ahora.saturating_sub(1)] {
        if iguales(&firma_de(service, id, n, h), firma) {
            return true;
        }
    }
    false
}

// / The hour (in hours since the epoch) that the signatures expire with.
fn hora_actual() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() / 3600)
        .unwrap_or(0)
}

// / Compares two strings without leaking how far they are equal.
fn iguales(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut dif = 0u8;
    for (x, y) in a.as_bytes().iter().zip(b.as_bytes()) {
        dif |= x ^ y;
    }
    dif == 0
}

// / Encodes a value for a query string.
fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

// / The size of a file of the device.
fn tamano(path: &str) -> Result<u64, String> {
    let cmd = format!("stat -c %s {}", crate::android::sh_quote(path));
    let r = crate::android::root_exec(&cmd, 15_000, 1024);
    r.stdout
        .trim()
        .parse::<u64>()
        .map_err(|_| format!("the size of {} could not be read", path))
}

// / Reads the bytes of a file of the device (or a range of them).
///
// / The bytes go through base64 because the output of a command is a text: a
// /binary file that goes through a String would be corrupted.
fn lee(path: &str, rango: Option<Rango>) -> Result<Vec<u8>, String> {
    let cmd = match rango {
        Some(r) => format!(
            "tail -c +{} {} | head -c {} | base64 -w 0",
            r.inicio + 1,
            crate::android::sh_quote(path),
            r.len()
        ),
        None => format!(
            "head -c {} {} | base64 -w 0",
            MAX_BYTES,
            crate::android::sh_quote(path)
        ),
    };
    let r = crate::android::root_exec(&cmd, 60_000, MAX_BYTES * 2);
    if r.stdout.trim().is_empty() {
        return Err(format!("the bytes of {} could not be read", path));
    }
    crate::sync_web::base64_decode_bytes(&r.stdout)
        .ok_or_else(|| "the bytes of the file are not valid base64".into())
}
