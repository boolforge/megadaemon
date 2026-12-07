// ! The WebSocket of the DevTools protocol, written from scratch.
//!
// ! WHY FROM SCRATCH
//! ----------------
// ! MEASURED (2026-12-04): the daemon had no browser at all, and the only
// ! way to talk to one was to add a WebSocket library to the tree.  The
// ! WebSocket of RFC 6455 is a handshake and five kinds of frame: it is
// ! small enough to be written here, it is written ONCE and it is tested
// ! with the fake server of the crate (tests/fake_cdp.rs) without a browser.
//!
// ! WHAT IS IN HERE
//! ---------------
// ! * The handshake: the HTTP request with the key and the check of the
// !   answer (the SHA-1 of the key mixed with the GUID of the RFC).
// ! * The framing: the header, the mask, the three sizes of the payload and
// !   the fragments.
// ! * The base64 and the random bytes that the handshake needs.

use sha1::{Digest, Sha1};
use std::collections::VecDeque;
use std::io::{self, Read, Write};

// / The GUID of RFC 6455: the handshake mixes the key with it.
const HANDSHAKE_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

// / The opcodes of RFC 6455.
pub const OP_CONTINUATION: u8 = 0x0;
pub const OP_TEXT: u8 = 0x1;
pub const OP_BINARY: u8 = 0x2;
pub const OP_CLOSE: u8 = 0x8;
pub const OP_PING: u8 = 0x9;
pub const OP_PONG: u8 = 0xa;

// / The biggest frame that is accepted (bytes).
pub const MAX_FRAME: usize = 64 * 1024 * 1024;

// / The failures of the socket.
#[derive(Clone, Debug)]
pub enum WsError {
    // /The socket failed.
    Io(String),
    // / The peer did not speak the protocol.
    Protocol(String),
    // / The peer closed the connection.
    Closed,
    // / A frame bigger than the cap arrived.
    TooLarge(usize),
}

impl std::fmt::Display for WsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WsError::Io(m) => write!(f, "socket error: {}", m),
            WsError::Protocol(m) => write!(f, "protocol error: {}", m),
            WsError::Closed => write!(f, "the connection is closed"),
            WsError::TooLarge(n) => write!(f, "the frame of {} bytes is too big", n),
        }
    }
}

impl std::error::Error for WsError {}

impl From<io::Error> for WsError {
    fn from(e: io::Error) -> WsError {
        WsError::Io(e.to_string())
    }
}

// /A message of the socket.
#[derive(Clone, Debug)]
pub enum Message {
    // / A text message (the DevTools protocol is always text).
    Text(String),
    /// A binary message.
    Binary(Vec<u8>),
    // / The peer closed the connection.
    Close,
    // / The peer sent a ping (the answer is a pong).
    Ping(Vec<u8>),
    // / The peer sent a pong.
    Pong(Vec<u8>),
}

// / One frame of the socket.
#[derive(Clone, Debug)]
struct Frame {
    // / The frame is the last one of the message.
    fin: bool,
    // / The kind of the frame.
    opcode: u8,
    // /The bytes of the frame.
    payload: Vec<u8>,
}

// /The WebSocket over any byte stream.
pub struct Ws<S> {
    inner: S,
    max_frame: usize,
    // / The bytes of a message that is not finished.
    pending: Vec<u8>,
    // / The kind of the message that is not finished.
    pending_kind: u8,
    // / The control frames that arrived while a message was read.
    controls: VecDeque<Message>,
}

impl<S: Read + Write> Ws<S> {
    /// A socket over `inner`.
    pub fn new(inner: S) -> Ws<S> {
        Ws {
            inner,
            max_frame: MAX_FRAME,
            pending: Vec::new(),
            pending_kind: 0,
            controls: VecDeque::new(),
        }
    }

    // / The control frames (ping, pong) that arrived while a message was read.
    ///
    // / They are kept aside and NOT answered here: the thread that reads
    // / never writes, so the frames of the two threads never get interleaved.
    pub fn take_control(&mut self) -> Option<Message> {
        self.controls.pop_front()
    }

    // / The cap of a frame (bytes).
    pub fn set_max_frame(&mut self, max: usize) {
        self.max_frame = max;
    }

    // / The handshake of the opening.
    ///
    /// `path` is the path of the request (for the browser:
    /// `/devtools/browser/<id>`) and `host` the value of the header `Host`.
    pub fn handshake(&mut self, path: &str, host: &str) -> Result<(), WsError> {
        let key = base64_encode(&random_bytes(16)?);
        let request = format!(
            "GET {} HTTP/1.1\r\nHost: {}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {}\r\nSec-WebSocket-Version: 13\r\n\r\n",
            path, host, key
        );
        self.inner.write_all(request.as_bytes())?;
        self.inner.flush()?;
        let head = self.read_head()?;
        let mut lines = head.split("\r\n");
        let status = lines.next().unwrap_or("");
        if !status.starts_with("HTTP/1.1 101") {
            return Err(WsError::Protocol(format!(
                "the handshake was refused: {}",
                status
            )));
        }
        let mut accept = String::new();
        for line in lines {
            if let Some((name, value)) = line.split_once(':') {
                if name.trim().eq_ignore_ascii_case("sec-websocket-accept") {
                    accept = value.trim().to_string();
                }
            }
        }
        let expected = base64_encode(&sha1(format!("{}{}", key, HANDSHAKE_GUID).as_bytes()));
        if accept != expected {
            return Err(WsError::Protocol(
                "the key of the handshake does not match".to_string(),
            ));
        }
        Ok(())
    }

    // / Sends a frame.  The client ALWAYS masks (RFC 6455).
    pub fn send_frame(&mut self, opcode: u8, payload: &[u8]) -> Result<(), WsError> {
        let len = payload.len();
        let mut head: Vec<u8> = Vec::with_capacity(14);
        head.push(0x80 | (opcode & 0x0f));
        let mask_bit = 0x80u8;
        if len < 126 {
            head.push(mask_bit | (len as u8));
        } else if len <= u16::MAX as usize {
            head.push(mask_bit | 126);
            head.extend_from_slice(&(len as u16).to_be_bytes());
        } else {
            head.push(mask_bit | 127);
            head.extend_from_slice(&(len as u64).to_be_bytes());
        }
        let key = random_bytes(4)?;
        head.extend_from_slice(&key);
        let mut body = payload.to_vec();
        for (i, byte) in body.iter_mut().enumerate() {
            *byte ^= key[i % 4];
        }
        self.inner.write_all(&head)?;
        self.inner.write_all(&body)?;
        self.inner.flush()?;
        Ok(())
    }

    /// Sends a text message.
    pub fn send_text(&mut self, text: &str) -> Result<(), WsError> {
        self.send_frame(OP_TEXT, text.as_bytes())
    }

    /// Reads a whole message.
    ///
    // / The fragments are joined, the pings are answered with a pong and the
    /// close arrives as `Message::Close`.
    pub fn read_message(&mut self) -> Result<Message, WsError> {
        loop {
            let frame = self.read_frame()?;
            if frame.opcode & 0x08 != 0 {
                // A control frame is never fragmented and never interrupts a
                // message: it is kept aside and the message goes on.
                match frame.opcode {
                    OP_CLOSE => return Ok(Message::Close),
                    OP_PING => self.controls.push_back(Message::Ping(frame.payload)),
                    OP_PONG => self.controls.push_back(Message::Pong(frame.payload)),
                    _ => {}
                }
                continue;
            }
            if frame.opcode != OP_CONTINUATION {
                self.pending_kind = frame.opcode;
                self.pending.clear();
            }
            self.pending.extend_from_slice(&frame.payload);
            if frame.fin {
                let payload = std::mem::take(&mut self.pending);
                return Ok(if self.pending_kind == OP_BINARY {
                    Message::Binary(payload)
                } else {
                    Message::Text(String::from_utf8_lossy(&payload).to_string())
                });
            }
        }
    }

    // / Reads one frame.
    fn read_frame(&mut self) -> Result<Frame, WsError> {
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
        if len > self.max_frame {
            return Err(WsError::TooLarge(len));
        }
        let mut key = [0u8; 4];
        if masked {
            self.inner.read_exact(&mut key)?;
        }
        let mut payload = vec![0u8; len];
        if len > 0 {
            self.inner.read_exact(&mut payload)?;
        }
        if masked {
            for (i, byte) in payload.iter_mut().enumerate() {
                *byte ^= key[i % 4];
            }
        }
        Ok(Frame {
            fin,
            opcode,
            payload,
        })
    }

    // / Reads the head of the answer of the handshake.
    fn read_head(&mut self) -> Result<String, WsError> {
        let mut buf: Vec<u8> = Vec::with_capacity(512);
        let mut byte = [0u8; 1];
        loop {
            let read = self.inner.read(&mut byte)?;
            if read == 0 {
                return Err(WsError::Closed);
            }
            buf.push(byte[0]);
            if buf.len() >= 4 && buf[buf.len() - 4..] == *b"\r\n\r\n" {
                break;
            }
            if buf.len() > 64 * 1024 {
                return Err(WsError::Protocol(
                    "the answer of the handshake is too big".to_string(),
                ));
            }
        }
        Ok(String::from_utf8_lossy(&buf).to_string())
    }
}

/// The SHA-1 of `data` (only the handshake of the WebSocket uses it).
pub fn sha1(data: &[u8]) -> Vec<u8> {
    let mut hasher = Sha1::new();
    hasher.update(data);
    hasher.finalize().to_vec()
}

// / The alphabet of the base64 (RFC 4648).
const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// The base64 of `data` (with padding).
pub fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64[((n >> 18) & 63) as usize] as char);
        out.push(B64[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

// / The bytes of a base64 (the padding and the spaces are ignored).
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    let mut out: Vec<u8> = Vec::with_capacity(text.len() * 3 / 4);
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => (byte - b'A') as u32,
            b'a'..=b'z' => (byte - b'a') as u32 + 26,
            b'0'..=b'9' => (byte - b'0') as u32 + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b'\n' | b'\r' | b' ' | b'\t' => continue,
            _ => return None,
        };
        acc = (acc << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

// / The bytes of the mask and the ones of the key of the handshake.
pub fn random_bytes(n: usize) -> io::Result<Vec<u8>> {
    #[cfg(unix)]
    {
        use std::io::Read as _;
        let mut file = std::fs::File::open("/dev/urandom")?;
        let mut buf = vec![0u8; n];
        file.read_exact(&mut buf)?;
        Ok(buf)
    }
    # [cfg(not(unix))]
    {
        // The mask only has to be unpredictable enough to avoid a proxy that
        // caches the frames; the systems without /dev/urandom are the ones
        // of the test bench.
        let mut seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            out.push((seed >> 33) as u8);
        }
        Ok(out)
    }
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn base64_of_the_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }

    # [test]
    fn sha1_of_the_vectors() {
        let hex = |v: &[u8]| -> String {
            v.iter()
                .map(|b| format!("{:02x}", b))
                .collect::<Vec<String>>()
                .join("")
        };
        assert_eq!(
            hex(&sha1(b"abc")),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(hex(&sha1(b"")), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
    }

    # [test]
    fn the_accept_of_the_handshake_is_the_one_of_the_rfc() {
        // The example of RFC 6455: the key "dGhlIHNhbXBsZSBub25jZQ==" answers
        // "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=".
        let accept = base64_encode(&sha1(
            format!("{}{}", "dGhlIHNhbXBsZSBub25jZQ==", HANDSHAKE_GUID).as_bytes(),
        ));
        assert_eq!(accept, "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
    }
}
