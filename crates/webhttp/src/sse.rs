//! The reader of a stream of events (`text/event-stream`).
//!
// ! MEASURED (2026-12-04): the five services that can answer reply in five
// ! different shapes and four of them in a stream of events.  The parser of
// ! the stream is therefore a piece of its own: it takes the bytes as they
// ! arrive (in any chunking) and give the events one by one.
//!
// ! THE RULES (the ones of the standard)
//! ------------------------------------
//! * a line that starts with `:` is a comment and is ignored;
//! * a line is `field: value` (one space of the value is dropped);
//! * `data`, `event`, `id` and `retry` are the fields that matter;
// ! * a blank line DISPATCHES the event: the data lines are joined with a
// !   newline and, if there is no data, nothing is dispatched.

use crate::{ChunkReader, HttpError, Limits};
use std::collections::VecDeque;

// / One event of a stream.
#[derive(Clone, Debug, Default)]
pub struct SseEvent {
    /// The name of the event (the `event:` field).
    pub event: Option<String>,
    /// The data of the event (the `data:` fields, joined with a newline).
    pub data: String,
    // / The last id of the stream.
    pub id: Option<String>,
    // / The reconnection time the server asks for.
    pub retry: Option<u64>,
}

// / The incremental parser of a stream of events.
#[derive(Clone, Debug, Default)]
pub struct SseParser {
    buf: String,
    data: Vec<String>,
    event: Option<String>,
    id: Option<String>,
    retry: Option<u64>,
}

impl SseParser {
    /// An empty parser.
    pub fn new() -> SseParser {
        SseParser::default()
    }

    // / Feeds bytes and returns the events that are complete.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<SseEvent> {
        self.buf.push_str(&String::from_utf8_lossy(bytes));
        let mut out = Vec::new();
        while let Some(i) = self.buf.find('\n') {
            let line: String = self.buf.drain(..=i).collect();
            let line = line
                .trim_end_matches('\n')
                .trim_end_matches('\r')
                .to_string();
            if let Some(ev) = self.line(&line) {
                out.push(ev);
            }
        }
        out
    }

    // / The events that are left when the stream ends.
    pub fn finish(&mut self) -> Vec<SseEvent> {
        let mut out = Vec::new();
        if !self.buf.is_empty() {
            let line = std::mem::take(&mut self.buf);
            let line = line.trim_end_matches('\r').to_string();
            if let Some(ev) = self.line(&line) {
                out.push(ev);
            }
        }
        if let Some(ev) = self.dispatch() {
            out.push(ev);
        }
        out
    }

    // / One line of the stream.
    fn line(&mut self, line: &str) -> Option<SseEvent> {
        if line.is_empty() {
            return self.dispatch();
        }
        if line.starts_with(':') {
            return None;
        }
        let (field, value) = match line.find(':') {
            Some(i) => (&line[..i], &line[i + 1..]),
            None => (line, ""),
        };
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "data" => self.data.push(value.to_string()),
            "event" => self.event = Some(value.to_string()),
            "id" => {
                if !value.contains('\0') {
                    self.id = Some(value.to_string());
                }
            }
            "retry" => {
                if !value.is_empty() && value.chars().all(|c| c.is_ascii_digit()) {
                    self.retry = value.parse::<u64>().ok();
                }
            }
            _ => {}
        }
        None
    }

    // / The event that a blank line dispatches.
    fn dispatch(&mut self) -> Option<SseEvent> {
        if self.data.is_empty() {
            self.event = None;
            return None;
        }
        let data = self.data.join("\n");
        self.data.clear();
        let event = self.event.take();
        Some(SseEvent {
            event,
            data,
            id: self.id.clone(),
            retry: self.retry,
        })
    }
}

// / The iterator over the events of a stream.
///
// / The cap of the bytes and the deadline belong to the reader that feeds it:
/// when the stream goes over the cap the iterator stops and `error()`
// / explains why.
pub struct SseReader {
    reader: Box<dyn ChunkReader>,
    parser: SseParser,
    limits: Limits,
    pending: VecDeque<SseEvent>,
    error: Option<HttpError>,
    done: bool,
    read: usize,
}

impl SseReader {
    // / An iterator over the events of a stream.
    pub fn new(reader: Box<dyn ChunkReader>, limits: Limits) -> SseReader {
        SseReader {
            reader,
            parser: SseParser::new(),
            limits,
            pending: VecDeque::new(),
            error: None,
            done: false,
            read: 0,
        }
    }

    // / The failure that stopped the stream (if there was one).
    pub fn error(&self) -> Option<&HttpError> {
        self.error.as_ref()
    }

    // / How many bytes have been read from the stream.
    pub fn bytes_read(&self) -> usize {
        self.read
    }
}

impl Iterator for SseReader {
    type Item = SseEvent;

    fn next(&mut self) -> Option<SseEvent> {
        loop {
            if let Some(ev) = self.pending.pop_front() {
                return Some(ev);
            }
            if self.done {
                return None;
            }
            let left = self.limits.max_bytes.saturating_sub(self.read);
            // When the cap is reached, ONE more byte is asked for: that is
            // how the stream that goes over the cap is told apart from the
            // one that ends exactly at the cap.
            let want = if left == 0 { 1 } else { left.min(16 * 1024) };
            match self.reader.read_chunk(want) {
                Ok(Some(chunk)) => {
                    self.read += chunk.len();
                    if self.read > self.limits.max_bytes {
                        self.error = Some(HttpError::TooLarge {
                            limit: self.limits.max_bytes,
                        });
                        self.done = true;
                        return None;
                    }
                    for ev in self.parser.push(&chunk) {
                        self.pending.push_back(ev);
                    }
                }
                Ok(None) => {
                    self.done = true;
                    for ev in self.parser.finish() {
                        self.pending.push_back(ev);
                    }
                }
                Err(e) => {
                    self.error = Some(e);
                    self.done = true;
                    return None;
                }
            }
        }
    }
}

// / The events of a body that is already in memory.
pub fn sse_events(body: &[u8]) -> Vec<SseEvent> {
    let mut parser = SseParser::new();
    let mut out = parser.push(body);
    out.extend(parser.finish());
    out
}
