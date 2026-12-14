//! Rust lexer: distinguishes real CODE from COMMENTS and STRING/CHAR literals.
//!
//! WHY (measured 2026-11-30)
//! -------------------------
//! Counting keywords like `unsafe` on raw file text counted comments such as
//! `// the unsafe fn count is 0` as real code, while naive regex comment
//! stripping (`//.*$`) erased `//` inside string literals like `"http://x"`.
//!
//! WHAT IT UNDERSTANDS
//! -------------------
//! * Line comments `// ...`, doc comments `/// ...`, `//! ...`, and NESTED
//!   block comments `/* ... /* ... */ ... */`.
//! * Normal, byte, and C strings (`"..."`, `b"..."`, `c"..."`) including
//!   multi-line literals and `\` escapes (LF and CRLF line continuations).
//! * Raw strings `r"..."`, `r#"..."#`, `br#"..."#`, `cr#"..."#` (closing on
//!   `"` followed by the matching count of `#`; backslashes are literal;
//!   raw identifiers like `r#type` are NOT treated as strings).
//! * Character and byte-character literals (`'a'`, `'\n'`, `'\''`, `'\x7f'`,
//!   `'\u{60}'`, `'é'`) versus lifetimes (`'a`, `'static`, `'_`) and loop
//!   labels (`'outer:`).
//!
//! Masking preserves every `\n` byte and exact byte length, so 1-based line
//! numbers and byte offsets in the masked output match the original source 1:1.

use crate::walk::{self, WalkOptions};

/// Blanks every non-newline byte with ASCII space, preserving exact line
/// numbers and byte offsets.
fn mask_non_newlines(dst: &mut Vec<u8>, chunk: &[u8]) {
    for &b in chunk {
        dst.push(if b == b'\n' { b'\n' } else { b' ' });
    }
}

/// Finds `needle` inside `haystack` starting at byte index `from`.
fn find_bytes(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || from >= haystack.len() {
        return None;
    }
    haystack[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| p + from)
}

/// Returns `true` if `b` is an ASCII identifier/word byte (`[A-Za-z0-9_]`).
pub fn es_palabra(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Returns the byte length of a Rust character literal starting at `b[0] == b'\''`.
///
/// Handles single ASCII and multi-byte UTF-8 scalars (`'a'`, `'é'`), simple
/// escapes (`'\n'`, `'\''`, `'\\'`), hex escapes (`'\x7f'`), and Unicode
/// escapes (`'\u{1F600}'`). Returns `None` for lifetimes (`'a`, `'static`)
/// and loop labels (`'outer:`).
pub fn char_literal_len(b: &[u8]) -> Option<usize> {
    if b.first() != Some(&b'\'') || b.len() < 3 {
        return None;
    }
    if b[1] == b'\\' {
        // Simple escape: '\n', '\r', '\t', '\\', '\'', '\"', '\0'
        if b.len() >= 4
            && matches!(b[2], b'n' | b'r' | b't' | b'\\' | b'\'' | b'"' | b'0')
            && b[3] == b'\''
        {
            return Some(4);
        }
        // Hex escape: '\xHH'
        if b.len() >= 6
            && b[2] == b'x'
            && b[3].is_ascii_hexdigit()
            && b[4].is_ascii_hexdigit()
            && b[5] == b'\''
        {
            return Some(6);
        }
        // Unicode escape: '\u{H...}'
        if b.len() >= 7 && b[2] == b'u' && b[3] == b'{' {
            let mut k = 4usize;
            let mut hex_digits = 0usize;
            while k < b.len() && (b[k].is_ascii_hexdigit() || b[k] == b'_') {
                if b[k].is_ascii_hexdigit() {
                    hex_digits += 1;
                }
                k += 1;
            }
            if hex_digits >= 1
                && hex_digits <= 6
                && b.get(k) == Some(&b'}')
                && b.get(k + 1) == Some(&b'\'')
            {
                return Some(k + 2);
            }
        }
        return None;
    }

    // Unescaped single UTF-8 scalar value (cannot be '\'' or newline).
    if matches!(b[1], b'\'' | b'\n' | b'\r') {
        return None;
    }
    let rest = std::str::from_utf8(&b[1..]).ok()?;
    let ch = rest.chars().next()?;
    let close_idx = 1 + ch.len_utf8();
    if b.get(close_idx) == Some(&b'\'') {
        Some(close_idx + 1)
    } else {
        None
    }
}

/// Returns `(prefix_len, hash_count)` if `b[i..]` starts a Rust raw string
/// (`r"`, `r#"`, `br"`, `br#"`, `cr"`, `cr#"`).
///
/// Requires a word boundary before `i` so identifiers ending in `r`/`b`/`c`
/// are never misread, and rejects raw identifiers like `r#type`.
pub fn raw_string_prefix(b: &[u8], i: usize) -> Option<(usize, usize)> {
    if i > 0 && es_palabra(b[i - 1]) {
        return None;
    }
    let start_r = match b.get(i) {
        Some(b'r') => i,
        Some(b'b' | b'c') if b.get(i + 1) == Some(&b'r') => i + 1,
        _ => return None,
    };
    let mut hashes = 0usize;
    let mut k = start_r + 1;
    while b.get(k) == Some(&b'#') {
        hashes += 1;
        k += 1;
    }
    if b.get(k) != Some(&b'"') {
        return None;
    }
    Some((k + 1 - i, hashes))
}

/// Returns `true` if `b[i..]` starts a byte or C normal string (`b"` or `c"`).
fn is_prefixed_normal_string(b: &[u8], i: usize) -> bool {
    if i > 0 && es_palabra(b[i - 1]) {
        return false;
    }
    matches!(b.get(i), Some(b'b' | b'c')) && b.get(i + 1) == Some(&b'"')
}

/// Returns `true` if `b[i..]` starts a byte char literal (`b'x'`).
fn byte_char_literal_len(b: &[u8], i: usize) -> Option<usize> {
    if i > 0 && es_palabra(b[i - 1]) {
        return None;
    }
    if b.get(i) != Some(&b'b') || b.get(i + 1) != Some(&b'\'') {
        return None;
    }
    char_literal_len(&b[i + 1..]).map(|len| len + 1)
}

/// Returns the Rust source with all comments, strings, and char literals
/// replaced by ASCII spaces while preserving every `\n` and exact byte offsets.
pub fn sin_comentarios(texto: &str) -> String {
    let b = texto.as_bytes();
    let n = b.len();
    let mut out: Vec<u8> = Vec::with_capacity(n);
    let mut i = 0usize;

    let mut depth = 0usize; // Nested block comment depth
    let mut in_string = false;
    let mut is_raw = false;
    let mut hashes = 0usize;

    while i < n {
        // ---- Inside a block comment (supports Rust nesting) ----------------
        if depth > 0 {
            let open = find_bytes(b, b"/*", i);
            let close = find_bytes(b, b"*/", i);
            match (open, close) {
                (None, None) => {
                    mask_non_newlines(&mut out, &b[i..]);
                    break;
                }
                (Some(x), Some(y)) if x < y => {
                    mask_non_newlines(&mut out, &b[i..x + 2]);
                    depth += 1;
                    i = x + 2;
                }
                (_, Some(y)) => {
                    mask_non_newlines(&mut out, &b[i..y + 2]);
                    depth -= 1;
                    i = y + 2;
                }
                (Some(x), None) => {
                    mask_non_newlines(&mut out, &b[i..x + 2]);
                    depth += 1;
                    i = x + 2;
                }
            }
            continue;
        }

        // ---- Inside a string literal ---------------------------------------
        if in_string {
            if is_raw {
                let mut term = Vec::with_capacity(hashes + 1);
                term.push(b'"');
                term.extend(std::iter::repeat(b'#').take(hashes));
                match find_bytes(b, &term, i) {
                    Some(k) => {
                        mask_non_newlines(&mut out, &b[i..k + term.len()]);
                        i = k + term.len();
                        in_string = false;
                        is_raw = false;
                    }
                    None => {
                        mask_non_newlines(&mut out, &b[i..]);
                        i = n;
                        in_string = false;
                        is_raw = false;
                    }
                }
                continue;
            }
            let mut k = i;
            while k < n && !matches!(b[k], b'\\' | b'"' | b'\n') {
                k += 1;
            }
            mask_non_newlines(&mut out, &b[i..k]);
            i = k;
            if i >= n {
                break;
            }
            match b[i] {
                b'\\' => {
                    out.push(b' ');
                    if i + 1 < n {
                        if b[i + 1] == b'\r' && b.get(i + 2) == Some(&b'\n') {
                            out.push(b' ');
                            out.push(b'\n');
                            i += 3;
                        } else if b[i + 1] == b'\n' {
                            out.push(b'\n');
                            i += 2;
                        } else {
                            out.push(b' ');
                            i += 2;
                        }
                    } else {
                        i += 1;
                    }
                }
                b'"' => {
                    out.push(b' ');
                    in_string = false;
                    i += 1;
                }
                b'\n' => {
                    // Multi-line string literals are valid Rust; stay in string.
                    out.push(b'\n');
                    i += 1;
                }
                _ => unreachable!(),
            }
            continue;
        }

        // ---- Normal code ---------------------------------------------------
        let mut j = i;
        while j < n && !matches!(b[j], b'/' | b'"' | b'\'' | b'r' | b'b' | b'c') {
            j += 1;
        }
        out.extend_from_slice(&b[i..j]);
        i = j;
        if i >= n {
            break;
        }

        match b[i] {
            b'/' => {
                if b[i..].starts_with(b"//") {
                    match find_bytes(b, b"\n", i) {
                        Some(k) => {
                            mask_non_newlines(&mut out, &b[i..k]);
                            i = k;
                        }
                        None => {
                            mask_non_newlines(&mut out, &b[i..]);
                            i = n;
                        }
                    }
                } else if b[i..].starts_with(b"/*") {
                    out.push(b' ');
                    out.push(b' ');
                    depth = 1;
                    i += 2;
                } else {
                    out.push(b'/');
                    i += 1;
                }
            }
            b'"' => {
                out.push(b' ');
                in_string = true;
                is_raw = false;
                hashes = 0;
                i += 1;
            }
            b'\'' => match char_literal_len(&b[i..]) {
                Some(len) => {
                    mask_non_newlines(&mut out, &b[i..i + len]);
                    i += len;
                }
                None => {
                    // Lifetime or loop label: leave intact.
                    out.push(b'\'');
                    i += 1;
                }
            },
            b'r' | b'b' | b'c' => {
                if let Some((len, h)) = raw_string_prefix(b, i) {
                    mask_non_newlines(&mut out, &b[i..i + len]);
                    in_string = true;
                    is_raw = true;
                    hashes = h;
                    i += len;
                } else if is_prefixed_normal_string(b, i) {
                    out.push(b' ');
                    out.push(b' ');
                    in_string = true;
                    is_raw = false;
                    hashes = 0;
                    i += 2;
                } else if let Some(len) = byte_char_literal_len(b, i) {
                    mask_non_newlines(&mut out, &b[i..i + len]);
                    i += len;
                } else {
                    out.push(b[i]);
                    i += 1;
                }
            }
            _ => unreachable!(),
        }
    }

    String::from_utf8_lossy(&out).into_owned()
}

/// Kind of Rust comment extracted by [`extract_rust_comments`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentKind {
    /// Regular `// ...` line comment (including decorative `////...`).
    Line,
    /// Outer doc comment `/// ...`.
    OuterDoc,
    /// Inner doc comment `//! ...`.
    InnerDoc,
    /// Regular `/* ... */` block comment.
    Block,
    /// Outer block doc comment `/** ... */`.
    BlockOuterDoc,
    /// Inner block doc comment `/*! ... */`.
    BlockInnerDoc,
}

/// A Rust comment with exact 1-based line and column coordinates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RustComment {
    /// 1-based starting line number in the source file.
    pub line: usize,
    /// 1-based starting column (UTF-8 char offset on the line).
    pub col: usize,
    /// Classification of the comment marker.
    pub kind: CommentKind,
    /// Trimmed comment text with only its canonical marker removed (`///`, `//!`,
    /// `//`, `/**`, `/*!`, `/*`). Never strips characters from `// /path` or
    /// `// !important`.
    pub text: String,
}

/// Extracts all Rust line, doc, and block comments with exact 1-based line and
/// column numbers.
///
/// Properly skips normal multi-line strings, raw strings (`r#"..."#`,
/// `br#"..."#`, `cr#"..."#`), byte/C strings, character literals, and lifetimes
/// (`'static`, `'a`) without losing track of newlines.
pub fn extract_rust_comments(source: &str) -> Vec<RustComment> {
    let b = source.as_bytes();
    let n = b.len();
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut line_start = 0usize;

    while i < n {
        // Track newlines cleanly on every path.
        if b[i] == b'\n' {
            line += 1;
            i += 1;
            line_start = i;
            continue;
        }

        // Line / doc comments: //, ///, //!
        if b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
            let col = source[line_start..i].chars().count() + 1;
            let (kind, body_start) = match (b.get(i + 2), b.get(i + 3)) {
                (Some(b'!'), _) => (CommentKind::InnerDoc, i + 3),
                // `///` is an outer doc comment unless followed by another `/` (`////`).
                (Some(b'/'), next) if next != Some(&b'/') => (CommentKind::OuterDoc, i + 3),
                _ => (CommentKind::Line, i + 2),
            };
            let end = find_bytes(b, b"\n", body_start).unwrap_or(n);
            let raw_slice = &source[body_start..end];
            let text = raw_slice.trim_end_matches('\r').trim().to_string();
            out.push(RustComment {
                line,
                col,
                kind,
                text,
            });
            i = end;
            continue;
        }

        // Block comments (nested): /* ... */, /** ... */, /*! ... */
        if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
            let start_line = line;
            let col = source[line_start..i].chars().count() + 1;
            let (kind, body_start) = match (b.get(i + 2), b.get(i + 3)) {
                (Some(b'!'), _) => (CommentKind::BlockInnerDoc, i + 3),
                (Some(b'*'), Some(c)) if *c != b'*' && *c != b'/' => {
                    (CommentKind::BlockOuterDoc, i + 3)
                }
                _ => (CommentKind::Block, i + 2),
            };
            let mut depth = 1usize;
            let mut k = i + 2;
            let mut body_end = n;
            while k < n && depth > 0 {
                if b[k] == b'\n' {
                    line += 1;
                    k += 1;
                    line_start = k;
                } else if b[k] == b'/' && b.get(k + 1) == Some(&b'*') {
                    depth += 1;
                    k += 2;
                } else if b[k] == b'*' && b.get(k + 1) == Some(&b'/') {
                    depth -= 1;
                    if depth == 0 {
                        body_end = k;
                    }
                    k += 2;
                } else {
                    k += 1;
                }
            }
            let body = if body_start <= body_end {
                &source[body_start..body_end]
            } else {
                ""
            };
            out.push(RustComment {
                line: start_line,
                col,
                kind,
                text: body.trim().to_string(),
            });
            i = k;
            continue;
        }

        // Raw strings: r"...", r#"..."#, br#"..."#, cr#"..."#
        if matches!(b[i], b'r' | b'b' | b'c') {
            if let Some((prefix_len, hashes)) = raw_string_prefix(b, i) {
                i += prefix_len;
                let mut term = Vec::with_capacity(hashes + 1);
                term.push(b'"');
                term.extend(std::iter::repeat(b'#').take(hashes));
                let end = match find_bytes(b, &term, i) {
                    Some(pos) => pos + term.len(),
                    None => n,
                };
                for pos in i..end {
                    if b[pos] == b'\n' {
                        line += 1;
                        line_start = pos + 1;
                    }
                }
                i = end;
                continue;
            }
            if is_prefixed_normal_string(b, i) {
                i += 2;
                skip_normal_string(b, &mut i, &mut line, &mut line_start);
                continue;
            }
            if let Some(len) = byte_char_literal_len(b, i) {
                i += len;
                continue;
            }
        }

        // Normal strings: "..."
        if b[i] == b'"' {
            i += 1;
            skip_normal_string(b, &mut i, &mut line, &mut line_start);
            continue;
        }

        // Character literals vs lifetimes ('a, 'static)
        if b[i] == b'\'' {
            if let Some(len) = char_literal_len(&b[i..]) {
                i += len;
            } else {
                i += 1;
            }
            continue;
        }

        i += 1;
    }

    out
}

/// Advances `i` past the body and closing quote of a normal Rust string literal,
/// accurately counting every `\n` (including LF and CRLF line continuations).
fn skip_normal_string(b: &[u8], i: &mut usize, line: &mut usize, line_start: &mut usize) {
    let n = b.len();
    while *i < n {
        match b[*i] {
            b'\\' => {
                *i += 1;
                if *i < n {
                    if b[*i] == b'\r' && b.get(*i + 1) == Some(&b'\n') {
                        *line += 1;
                        *i += 2;
                        *line_start = *i;
                    } else if b[*i] == b'\n' {
                        *line += 1;
                        *i += 1;
                        *line_start = *i;
                    } else {
                        *i += 1;
                    }
                }
            }
            b'"' => {
                *i += 1;
                return;
            }
            b'\n' => {
                *line += 1;
                *i += 1;
                *line_start = *i;
            }
            _ => {
                *i += 1;
            }
        }
    }
}

/// A Rust string literal extracted with exact 1-based line and column numbers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RustStringLit {
    /// 1-based starting line number.
    pub line: usize,
    /// 1-based starting column.
    pub col: usize,
    /// Unquoted literal content (raw bytes decoded as UTF-8).
    pub text: String,
    /// Whether this was a raw string literal (`r#"..."#`).
    pub is_raw: bool,
}

/// Extracts all string literals from Rust source while skipping comments and
/// char literals/lifetimes, preserving exact 1-based line numbers.
pub fn extract_rust_strings(source: &str) -> Vec<RustStringLit> {
    let b = source.as_bytes();
    let n = b.len();
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut line_start = 0usize;

    while i < n {
        if b[i] == b'\n' {
            line += 1;
            i += 1;
            line_start = i;
            continue;
        }
        if b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
            i = find_bytes(b, b"\n", i + 2).unwrap_or(n);
            continue;
        }
        if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
            let mut depth = 1usize;
            i += 2;
            while i < n && depth > 0 {
                if b[i] == b'\n' {
                    line += 1;
                    i += 1;
                    line_start = i;
                } else if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
                    depth += 1;
                    i += 2;
                } else if b[i] == b'*' && b.get(i + 1) == Some(&b'/') {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            continue;
        }
        if matches!(b[i], b'r' | b'b' | b'c') {
            if let Some((prefix_len, hashes)) = raw_string_prefix(b, i) {
                let start_line = line;
                let col = source[line_start..i].chars().count() + 1;
                let body_start = i + prefix_len;
                let mut term = Vec::with_capacity(hashes + 1);
                term.push(b'"');
                term.extend(std::iter::repeat(b'#').take(hashes));
                let (body_end, next_i) = match find_bytes(b, &term, body_start) {
                    Some(pos) => (pos, pos + term.len()),
                    None => (n, n),
                };
                for pos in body_start..next_i {
                    if b[pos] == b'\n' {
                        line += 1;
                        line_start = pos + 1;
                    }
                }
                out.push(RustStringLit {
                    line: start_line,
                    col,
                    text: source[body_start..body_end].to_string(),
                    is_raw: true,
                });
                i = next_i;
                continue;
            }
            if is_prefixed_normal_string(b, i) {
                let start_line = line;
                let col = source[line_start..i].chars().count() + 1;
                let body_start = i + 2;
                i = body_start;
                skip_normal_string(b, &mut i, &mut line, &mut line_start);
                let body_end = if i > body_start && b.get(i - 1) == Some(&b'"') {
                    i - 1
                } else {
                    i
                };
                out.push(RustStringLit {
                    line: start_line,
                    col,
                    text: source[body_start..body_end].to_string(),
                    is_raw: false,
                });
                continue;
            }
            if let Some(len) = byte_char_literal_len(b, i) {
                i += len;
                continue;
            }
        }
        if b[i] == b'"' {
            let start_line = line;
            let col = source[line_start..i].chars().count() + 1;
            let body_start = i + 1;
            i = body_start;
            skip_normal_string(b, &mut i, &mut line, &mut line_start);
            let body_end = if i > body_start && b.get(i - 1) == Some(&b'"') {
                i - 1
            } else {
                i
            };
            out.push(RustStringLit {
                line: start_line,
                col,
                text: source[body_start..body_end].to_string(),
                is_raw: false,
            });
            continue;
        }
        if b[i] == b'\'' {
            if let Some(len) = char_literal_len(&b[i..]) {
                i += len;
            } else {
                i += 1;
            }
            continue;
        }
        i += 1;
    }

    out
}

/// An identifier occurrence in real Rust code (outside comments and strings).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentSpan {
    /// Start byte offset in the original source.
    pub start: usize,
    /// End byte offset (exclusive) in the original source.
    pub end: usize,
    /// 1-based line number.
    pub line: usize,
    /// 1-based column number (UTF-8 char offset on the line).
    pub col: usize,
    /// Identifier text.
    pub name: String,
}

/// Extracts every ASCII identifier occurring in real Rust code (excluding
/// comments, string literals, and char literals) with exact byte spans and
/// 1-based line/column positions.
pub fn extract_rust_code_idents(source: &str) -> Vec<IdentSpan> {
    let masked = sin_comentarios(source);
    let b = masked.as_bytes();
    let n = b.len();
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut line_start = 0usize;

    while i < n {
        if b[i] == b'\n' {
            line += 1;
            i += 1;
            line_start = i;
            continue;
        }
        // Skip lifetime names (`'static`, `'a`) so they are not reported as
        // regular value/type identifiers.
        if b[i] == b'\'' {
            i += 1;
            while i < n && es_palabra(b[i]) {
                i += 1;
            }
            continue;
        }
        if b[i].is_ascii_alphabetic() || b[i] == b'_' {
            let start = i;
            i += 1;
            while i < n && es_palabra(b[i]) {
                i += 1;
            }
            let end = i;
            let name = &masked[start..end];
            // Ignore numeric suffix or standalone underscore `_`.
            if name != "_" {
                let col = source
                    .get(line_start..start)
                    .map(|s| s.chars().count() + 1)
                    .unwrap_or(1);
                out.push(IdentSpan {
                    start,
                    end,
                    line,
                    col,
                    name: name.to_string(),
                });
            }
            continue;
        }
        i += 1;
    }

    out
}

/// Brace balance of CODE (without comments or strings).
///
/// Must be 0 for every syntactically valid Rust file.
pub fn balance_llaves(texto: &str) -> i32 {
    let limpio = sin_comentarios(texto);
    let mut bal = 0i32;
    for b in limpio.bytes() {
        match b {
            b'{' => bal += 1,
            b'}' => bal -= 1,
            _ => {}
        }
    }
    bal
}

/// Counts occurrences of `aguja` on whole-word boundaries (`\baguja\b`).
pub fn cuenta_palabra(texto: &str, aguja: &str) -> usize {
    let b = texto.as_bytes();
    let n = b.len();
    let a = aguja.as_bytes();
    if a.is_empty() {
        return 0;
    }
    let mut c = 0usize;
    let mut i = 0usize;
    while i + a.len() <= n {
        if &b[i..i + a.len()] == a {
            let before = i == 0 || !es_palabra(b[i - 1]);
            let after = i + a.len() >= n || !es_palabra(b[i + a.len()]);
            if before && after {
                c += 1;
            }
            i += a.len();
        } else {
            i += 1;
        }
    }
    c
}

/// Counts literal occurrences of `aguja` (no word boundaries).
pub fn cuenta_literal(texto: &str, aguja: &str) -> usize {
    let b = texto.as_bytes();
    let a = aguja.as_bytes();
    if a.is_empty() {
        return 0;
    }
    let mut c = 0usize;
    let mut i = 0usize;
    while i + a.len() <= b.len() {
        if &b[i..i + a.len()] == a {
            c += 1;
            i += a.len();
        } else {
            i += 1;
        }
    }
    c
}

/// Returns the byte positions immediately AFTER every whole-word occurrence of
/// `aguja`.
pub fn posiciones_palabra(texto: &str, aguja: &str) -> Vec<usize> {
    let b = texto.as_bytes();
    let n = b.len();
    let a = aguja.as_bytes();
    if a.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + a.len() <= n {
        if &b[i..i + a.len()] == a {
            let before = i == 0 || !es_palabra(b[i - 1]);
            let after = i + a.len() >= n || !es_palabra(b[i + a.len()]);
            if before && after {
                out.push(i + a.len());
            }
            i += a.len();
        } else {
            i += 1;
        }
    }
    out
}

/// Counts `unsafe` blocks (`\bunsafe\s*\{`).
pub fn cuenta_bloques_unsafe(codigo: &str) -> usize {
    let b = codigo.as_bytes();
    let mut c = 0usize;
    for after in posiciones_palabra(codigo, "unsafe") {
        let mut k = after;
        while k < b.len() && b[k].is_ascii_whitespace() {
            k += 1;
        }
        if b.get(k) == Some(&b'{') {
            c += 1;
        }
    }
    c
}

/// Counts `unsafe fn` declarations (`\bunsafe\s+fn\b`).
pub fn cuenta_unsafe_fn(codigo: &str) -> usize {
    let b = codigo.as_bytes();
    let mut c = 0usize;
    for after in posiciones_palabra(codigo, "unsafe") {
        let mut k = after;
        while k < b.len() && b[k].is_ascii_whitespace() {
            k += 1;
        }
        if k == after {
            continue;
        }
        if b[k..].starts_with(b"fn") && (k + 2 >= b.len() || !es_palabra(b[k + 2])) {
            c += 1;
        }
    }
    c
}

/// Counts `unsafe impl` declarations (`\bunsafe\s+impl\b`).
pub fn cuenta_unsafe_impl(codigo: &str) -> usize {
    let b = codigo.as_bytes();
    let mut c = 0usize;
    for after in posiciones_palabra(codigo, "unsafe") {
        let mut k = after;
        while k < b.len() && b[k].is_ascii_whitespace() {
            k += 1;
        }
        if k == after {
            continue;
        }
        if b[k..].starts_with(b"impl") && (k + 4 >= b.len() || !es_palabra(b[k + 4])) {
            c += 1;
        }
    }
    c
}

/// Counts `transmute` / `transmute_copy` calls with optional turbofish
/// (`::<...>`).
pub fn cuenta_transmute(codigo: &str) -> usize {
    let b = codigo.as_bytes();
    let mut c = 0usize;
    for needle in ["transmute", "transmute_copy"] {
        for after in posiciones_palabra(codigo, needle) {
            let mut k = after;
            while k < b.len() && b[k].is_ascii_whitespace() {
                k += 1;
            }
            if b[k..].starts_with(b"::<") {
                match b[k..].iter().position(|ch| *ch == b'>') {
                    Some(p) => k += p + 1,
                    None => continue,
                }
                while k < b.len() && b[k].is_ascii_whitespace() {
                    k += 1;
                }
            }
            if b.get(k) == Some(&b'(') {
                c += 1;
            }
        }
    }
    c
}

/// Counts identifiers followed by `(` or `{`.
pub fn cuenta_macro(codigo: &str, nombre: &str) -> usize {
    let b = codigo.as_bytes();
    let mut c = 0usize;
    for after in posiciones_palabra(codigo, nombre) {
        let mut k = after;
        while k < b.len() && b[k].is_ascii_whitespace() {
            k += 1;
        }
        if matches!(b.get(k), Some(b'(') | Some(b'{')) {
            c += 1;
        }
    }
    c
}

/// Counts macro invocations WITH their `!` (`panic!(`, `todo!(`, ...).
pub fn cuenta_macro_bang(codigo: &str, nombre: &str) -> usize {
    let b = codigo.as_bytes();
    let mut c = 0usize;
    for after in posiciones_palabra(codigo, nombre) {
        if b.get(after) != Some(&b'!') {
            continue;
        }
        let mut k = after + 1;
        while k < b.len() && b[k].is_ascii_whitespace() {
            k += 1;
        }
        if matches!(b.get(k), Some(b'(') | Some(b'{')) {
            c += 1;
        }
    }
    c
}

/// Returns the 1-based line number of a byte offset in `texto`.
pub fn linea_de(texto: &str, offset: usize) -> usize {
    texto[..offset.min(texto.len())].matches('\n').count() + 1
}

/// Self-test verifying that the lexer separates code from comments/strings and
/// preserves exact 1-based line numbers.
pub fn self_test() -> bool {
    // 1) A block comment is not code.
    let t = "fn a() { /* unsafe { */ let x = 1; }";
    if sin_comentarios(t).contains("unsafe") {
        return false;
    }
    // 2) String contents are not code.
    let t2 = "fn b() { let s = \"unsafe {\"; }";
    if sin_comentarios(t2).contains("unsafe") {
        return false;
    }
    // 3) Raw and byte-raw strings are not code, and matching `#` closes them.
    let t3 = "fn c() { let s = r#\"unsafe { \"#; let b = br#\"unsafe {\"#; let t = 1; }";
    let l3 = sin_comentarios(t3);
    if l3.contains("unsafe") || !l3.contains("let t = 1;") {
        return false;
    }
    // 4) Line numbers survive masking across comments and multiline strings.
    let t4 = "// one\nlet s = \"line 2\nline 3\";\nfn d() {}\n";
    let l4 = sin_comentarios(t4);
    if linea_de(&l4, l4.find("fn d").unwrap()) != 4 {
        return false;
    }
    // 5) Lifetimes are not character literals; Unicode & escaped chars are.
    let t5 = "fn e<'a>(x: &'a str) -> &'static str { let _ = '\\''; let _ = '\\u{60}'; x }";
    let l5 = sin_comentarios(t5);
    if !l5.contains("'a") || !l5.contains("'static") {
        return false;
    }
    // 6) Braces balance across strings, chars, and nested block comments.
    if balance_llaves("fn f() { let s = \"}\"; let c = '}'; /* { /* { */ */ }") != 0 {
        return false;
    }
    // 7) Unsafe counters.
    let codigo =
        sin_comentarios("unsafe { } unsafe fn f() {} unsafe impl T {} x.transmute::<u8>(y)");
    if cuenta_bloques_unsafe(&codigo) != 1
        || cuenta_unsafe_fn(&codigo) != 1
        || cuenta_unsafe_impl(&codigo) != 1
        || cuenta_transmute(&codigo) != 1
    {
        return false;
    }
    true
}

/// CLI entrypoint: `md-gates lex [--check|--dump] [path...]`.
pub fn cmd(args: &[String], raiz: &std::path::Path) -> std::process::ExitCode {
    let dump = args.iter().any(|a| a == "--dump");
    let check = args.iter().any(|a| a == "--check");
    let dirs: Vec<std::path::PathBuf> = args
        .iter()
        .filter(|a| !a.starts_with("--"))
        .map(std::path::PathBuf::from)
        .collect();
    let dirs = if dirs.is_empty() {
        vec![raiz.join("rust-core/src"), raiz.join("crates")]
    } else {
        dirs
    };
    let opts = WalkOptions {
        extensions: &["rs"],
        excluded_dirs: &["target", "target-test", ".git"],
        ..WalkOptions::default()
    };
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    for d in &dirs {
        files.extend(walk::discover_files(d, &opts));
    }
    files.sort();
    files.dedup();
    let mut bad = 0usize;
    for f in &files {
        let Ok(text) = std::fs::read_to_string(f) else {
            continue;
        };
        if dump || !check {
            println!("{}", sin_comentarios(&text));
            continue;
        }
        let d = balance_llaves(&text);
        if d != 0 {
            println!("DESCUADRE {:+}  {}", d, f.display());
            bad += 1;
        }
    }
    if check {
        println!(
            "{} ficheros comprobados @ {} descuadrados",
            files.len(),
            bad
        );
        if bad > 0 {
            return std::process::ExitCode::from(1);
        }
    }
    std::process::ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifetimes_do_not_swallow_comments_or_drift_lines() {
        let src = "\
// line 1
fn mapa() -> &'static str {
    // line 3 inside function
    \"hello\"
}
struct S {
    field: &'static str,
}
// line 9 after second lifetime
";
        let comments = extract_rust_comments(src);
        assert_eq!(comments.len(), 3);
        assert_eq!(comments[0].line, 1);
        assert_eq!(comments[0].text, "line 1");
        assert_eq!(comments[1].line, 3);
        assert_eq!(comments[1].text, "line 3 inside function");
        assert_eq!(comments[2].line, 9);
        assert_eq!(comments[2].text, "line 9 after second lifetime");
    }

    #[test]
    fn raw_strings_multiline_strings_and_crlf_preserve_exact_lines() {
        let src = concat!(
            "let a = r#\"\r\n",
            "// not a comment inside raw string\r\n",
            "\\\" still raw\r\n",
            "\"#;\r\n",
            "let b = \"multiline \\\r\n",
            "  string // not a comment\r\n",
            "  end\";\r\n",
            "let c = '/';\r\n",
            "/// outer doc on line 9\r\n",
            "//! inner doc on line 10\r\n",
            "// / slash-prefixed on line 11\r\n",
            "// ! bang-prefixed on line 12\r\n",
        );
        let comments = extract_rust_comments(src);
        assert_eq!(comments.len(), 4, "{comments:?}");
        assert_eq!(comments[0].line, 9);
        assert_eq!(comments[0].kind, CommentKind::OuterDoc);
        assert_eq!(comments[0].text, "outer doc on line 9");

        assert_eq!(comments[1].line, 10);
        assert_eq!(comments[1].kind, CommentKind::InnerDoc);
        assert_eq!(comments[1].text, "inner doc on line 10");

        assert_eq!(comments[2].line, 11);
        assert_eq!(comments[2].kind, CommentKind::Line);
        assert_eq!(comments[2].text, "/ slash-prefixed on line 11");

        assert_eq!(comments[3].line, 12);
        assert_eq!(comments[3].kind, CommentKind::Line);
        assert_eq!(comments[3].text, "! bang-prefixed on line 12");
    }

    #[test]
    fn nested_block_comments_and_byte_strings_keep_exact_lines() {
        let src = "\
let x = br#\" /* fake */ \"#;
/* outer line 2
   /* inner line 3 */
   still outer line 4 */
let y = b'\\x22';
// real comment on line 6
";
        let comments = extract_rust_comments(src);
        assert_eq!(comments.len(), 2, "{comments:?}");
        assert_eq!(comments[0].line, 2);
        assert_eq!(comments[0].kind, CommentKind::Block);
        assert!(comments[0].text.contains("still outer line 4"));
        assert_eq!(comments[1].line, 6);
        assert_eq!(comments[1].text, "real comment on line 6");
    }

    #[test]
    fn char_literal_parser_handles_unicode_escapes_and_rejects_lifetimes() {
        assert_eq!(char_literal_len(b"'a'"), Some(3));
        assert_eq!(char_literal_len(b"'/'"), Some(3));
        assert_eq!(char_literal_len(b"'\\''"), Some(4));
        assert_eq!(char_literal_len(b"'\\x7f'"), Some(6));
        assert_eq!(char_literal_len(b"'\\u{60}'"), Some(8));
        assert_eq!(char_literal_len("'é'".as_bytes()), Some(4));
        assert_eq!(char_literal_len(b"'static str"), None);
        assert_eq!(char_literal_len(b"'a, 'b>"), None);
    }

    #[test]
    fn raw_identifier_is_not_raw_string() {
        let src = "fn f(r#type: &str) { let x = 1; // comment line 1\n}\n";
        assert_eq!(balance_llaves(src), 0);
        let c = extract_rust_comments(src);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].line, 1);
        assert_eq!(c[0].text, "comment line 1");
    }
}
