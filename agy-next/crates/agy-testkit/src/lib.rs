//! The property harness of `agy-next`.
//!
//! WHY: the workspace has ZERO external dependencies (that is the design: it
//! has to build on Android/ARM64 with nothing but `std`), and a suite of
//! hand-written examples does not find the bugs that a generator does.
//!
//! WHAT IT IS: a seeded PRNG (xorshift64*), the generators that produce the
//! inputs that break parsers (quotes, backslashes, control characters,
//! unicode, emoji, random bytes), a runner that checks a property over
//! thousands of cases and reports the SEED of the first failure (the case is
//! reproducible: the same seed, the same counterexample) and the counters
//! that make the size of the suite measurable.
//!
//! HOW IT IS USED: every property test calls `check` with a closure that
//! returns `Err` (with the reason) when the invariant is broken.  A panic
//! inside the property is caught and reported with its seed.

use std::sync::atomic::{AtomicU64, Ordering};

/// The number of property cases that the suite has run (measured, printed).
pub static CASES: AtomicU64 = AtomicU64::new(0);

/// The counter of the temporary directories (one per process).
static DIRS: AtomicU64 = AtomicU64::new(0);

/// The base of the seeds: the cases are reproducible from the index alone.
pub const SEED_BASE: u64 = 0xA5A5_0000;

/// The PRNG: xorshift64* (deterministic, seeded, reproducible).
#[derive(Clone, Debug)]
pub struct Rng {
    state: u64,
}

impl Rng {
    /// A generator with a seed (the same seed always gives the same cases).
    pub fn new(seed: u64) -> Self {
        Rng {
            state: if seed == 0 {
                0x9E37_79B9_7F4A_7C15
            } else {
                seed
            },
        }
    }

    /// The next 64 bits.
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A number below `n` (zero when `n` is zero).
    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next_u64() % n as u64) as usize
        }
    }

    /// True with the given percentage.
    pub fn chance(&mut self, percent: u64) -> bool {
        self.next_u64() % 100 < percent
    }

    /// A random byte.
    pub fn byte(&mut self) -> u8 {
        (self.next_u64() & 0xff) as u8
    }

    /// A string with the characters that break the parsers: the quotes, the
    /// backslashes, the control characters, the unicode and the emoji.
    pub fn string(&mut self, max_len: usize) -> String {
        let len = self.below(max_len + 1);
        let mut s = String::new();
        for _ in 0..len {
            match self.below(8) {
                0 => s.push(ch(0x22)),
                1 => s.push(ch(0x5c)),
                2 => s.push(ch(0x0a)),
                3 => s.push(ch(0x09)),
                4 => s.push(ch(self.below(0x20) as u32)),
                5 => s.push(char::from_u32(0x1F600 + self.below(0x40) as u32).unwrap_or(ch(0x78))),
                6 => s.push(char::from_u32(0x400 + self.below(0x100) as u32).unwrap_or(ch(0x79))),
                _ => s.push(ch(0x61 + self.below(26) as u32)),
            }
        }
        s
    }

    /// A string of ASCII letters (the "boring" case: the control).
    pub fn plain(&mut self, max_len: usize) -> String {
        let len = self.below(max_len + 1);
        (0..len).map(|_| ch(0x61 + self.below(26) as u32)).collect()
    }

    /// Random bytes (the corpus of the fuzzers).
    pub fn bytes(&mut self, max_len: usize) -> Vec<u8> {
        (0..self.below(max_len + 1)).map(|_| self.byte()).collect()
    }

    /// A JSON-ish line: a flat object whose values are of every kind, with
    /// the keys in a random order (the parser must not depend on the order).
    pub fn json_line(&mut self) -> String {
        self.json_line_with_expected().0
    }

    /// The same line, with the pairs that it carries: the test compares what
    /// the parser returns with what the generator wrote (the generator is not
    /// the parser: the expectation is independent).
    pub fn json_line_with_expected(&mut self) -> (String, Vec<(String, String)>) {
        let mut parts: Vec<String> = Vec::new();
        let mut expected: Vec<(String, String)> = Vec::new();
        for i in 0..self.below(6) {
            let key = format!("k{}", i);
            let (value, inner) = match self.below(7) {
                0 => {
                    let e = escape_string(&self.plain(8));
                    (format!("\"{}\"", e), e)
                }
                1 => {
                    let e = escape_string(&self.string(8));
                    (format!("\"{}\"", e), e)
                }
                2 => {
                    let t = self.below(1000).to_string();
                    (t.clone(), t)
                }
                3 => {
                    let t = format!("-{}", self.below(1000));
                    (t.clone(), t)
                }
                4 => ("true".to_string(), "true".to_string()),
                5 => ("null".to_string(), "null".to_string()),
                _ => {
                    let t = format!("{{\"n\":{}}}", self.below(100));
                    (t.clone(), t)
                }
            };
            parts.push(format!("\"{}\":{}", key, value));
            expected.push((key, inner));
        }
        (format!("{{{}}}", parts.join(",")), expected)
    }
}

/// A char from a code point (never the surrogate range).
pub fn ch(cp: u32) -> char {
    char::from_u32(cp).unwrap_or('x')
}

/// The JSON escaping of a text (without the quotes).
///
/// The harness has its OWN escaper (and not the one of the library): the
/// generator must not share the code with the thing that it checks.
pub fn escape_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// The runner of a property.
///
/// It runs `cases` cases with the seeds `SEED_BASE + i`, it catches the
/// panics of the property and it reports the SEED (the case is reproducible:
/// `Rng::new(SEED_BASE + i)` gives the same inputs).
pub fn check<F>(cases: usize, mut prop: F)
where
    F: FnMut(&mut Rng, usize) -> Result<(), String>,
{
    for i in 0..cases {
        let seed = SEED_BASE + i as u64;
        let mut rng = Rng::new(seed);
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| prop(&mut rng, i)));
        match outcome {
            Ok(Ok(())) => {}
            Ok(Err(reason)) => {
                panic!("the property broke at the case {i} (the seed is {seed:#x}): {reason}");
            }
            Err(panic) => {
                let message = panic.downcast_ref::<String>().cloned().unwrap_or_else(|| {
                    panic
                        .downcast_ref::<&str>()
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| "a panic that is not a string".to_string())
                });
                panic!("the property PANICKED at the case {i} (the seed is {seed:#x}): {message}");
            }
        }
    }
    CASES.fetch_add(cases as u64, Ordering::Relaxed);
}

/// The number of cases that the suite has run so far.
pub fn cases_run() -> u64 {
    CASES.load(Ordering::Relaxed)
}

/// Decodes a JSON string literal (without the quotes) into its characters.
///
/// It is the inverse of `json_escape` and it is written here (and not taken
/// from a crate) so that the round trip is a REAL check of the escaping and
/// not a check of the same code twice.
pub fn unescape(literal: &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = literal.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return None,
            '\\' => {
                let e = chars.next()?;
                match e {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    '/' => out.push('/'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'b' => out.push('\u{8}'),
                    'f' => out.push('\u{c}'),
                    'u' => {
                        let mut code = 0u32;
                        for _ in 0..4 {
                            let d = chars.next()?;
                            code = code * 16 + d.to_digit(16)?;
                        }
                        out.push(char::from_u32(code)?);
                    }
                    _ => return None,
                }
            }
            c => out.push(c),
        }
    }
    Some(out)
}

/// Whether the text is a VALID JSON (a strict reader: a recursive descent
/// over the bytes).
///
/// It is the independent judge of the responses of the server: the parser of
/// the workspace is not the judge of the parser of the workspace.
pub fn json_valid(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    let ok = read_value(bytes, &mut i);
    ok && skip_space(bytes, &mut i) == bytes.len()
}

/// The end of a value (the reader of the JSON).
fn read_value(b: &[u8], i: &mut usize) -> bool {
    skip_space(b, i);
    if *i >= b.len() {
        return false;
    }
    match b[*i] {
        b'{' => {
            *i += 1;
            skip_space(b, i);
            if *i < b.len() && b[*i] == b'}' {
                *i += 1;
                return true;
            }
            loop {
                skip_space(b, i);
                if *i >= b.len() || b[*i] != b'"' {
                    return false;
                }
                if !read_string(b, i) {
                    return false;
                }
                skip_space(b, i);
                if *i >= b.len() || b[*i] != b':' {
                    return false;
                }
                *i += 1;
                if !read_value(b, i) {
                    return false;
                }
                skip_space(b, i);
                if *i < b.len() && b[*i] == b',' {
                    *i += 1;
                    continue;
                }
                if *i < b.len() && b[*i] == b'}' {
                    *i += 1;
                    return true;
                }
                return false;
            }
        }
        b'[' => {
            *i += 1;
            skip_space(b, i);
            if *i < b.len() && b[*i] == b']' {
                *i += 1;
                return true;
            }
            loop {
                if !read_value(b, i) {
                    return false;
                }
                skip_space(b, i);
                if *i < b.len() && b[*i] == b',' {
                    *i += 1;
                    continue;
                }
                if *i < b.len() && b[*i] == b']' {
                    *i += 1;
                    return true;
                }
                return false;
            }
        }
        b'"' => read_string(b, i),
        b't' => read_literal(b, i, b"true"),
        b'f' => read_literal(b, i, b"false"),
        b'n' => read_literal(b, i, b"null"),
        _ => read_number(b, i),
    }
}

/// The end of a string (with its quotes).
fn read_string(b: &[u8], i: &mut usize) -> bool {
    if *i >= b.len() || b[*i] != b'"' {
        return false;
    }
    *i += 1;
    while *i < b.len() {
        match b[*i] {
            b'\\' => {
                *i += 2;
            }
            b'"' => {
                *i += 1;
                return true;
            }
            c if c < 0x20 => return false,
            _ => *i += 1,
        }
    }
    false
}

/// The end of a literal (true, false, null).
fn read_literal(b: &[u8], i: &mut usize, word: &[u8]) -> bool {
    if b.len() >= *i + word.len() && &b[*i..*i + word.len()] == word {
        *i += word.len();
        true
    } else {
        false
    }
}

/// The end of a number.
fn read_number(b: &[u8], i: &mut usize) -> bool {
    let start = *i;
    if *i < b.len() && (b[*i] == b'-' || b[*i] == b'+') {
        *i += 1;
    }
    let digits = *i;
    while *i < b.len() && b[*i].is_ascii_digit() {
        *i += 1;
    }
    if *i == digits {
        *i = start;
        return false;
    }
    if *i < b.len() && b[*i] == b'.' {
        *i += 1;
        let frac = *i;
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
        if *i == frac {
            *i = start;
            return false;
        }
    }
    if *i < b.len() && (b[*i] == b'e' || b[*i] == b'E') {
        *i += 1;
        if *i < b.len() && (b[*i] == b'-' || b[*i] == b'+') {
            *i += 1;
        }
        let exp = *i;
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
        if *i == exp {
            *i = start;
            return false;
        }
    }
    true
}

/// The end of the spaces.
fn skip_space(b: &[u8], i: &mut usize) -> usize {
    while *i < b.len() && (b[*i] == b' ' || b[*i] == b'\t' || b[*i] == b'\n' || b[*i] == b'\r') {
        *i += 1;
    }
    *i
}

/// A temporary directory for a test (it is NOT removed: the sandbox of the
/// CI is ephemeral and the evidence of a failure is worth more than the disk).
pub fn temp_dir(tag: &str) -> std::path::PathBuf {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let path =
        std::env::temp_dir().join(format!("agy-next-test-{tag}-{}-{}", std::process::id(), n));
    std::fs::create_dir_all(&path).expect("the temporary directory must be created");
    path
}

/// Writes a file (creating the parent directories) and returns its path.
pub fn write(path: &std::path::Path, content: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("the parent directory must be created");
    }
    std::fs::write(path, content).expect("the file must be written");
}
