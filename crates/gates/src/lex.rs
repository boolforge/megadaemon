// ! The Rust lexer: what is CODE and what is TEXT.
//!
// ! WHY (measured 2026-11-30)
//! -------------------------
//! The meters of the `unsafe` directive counted the word `unsafe` in the
//! WHOLE TEXT of the file: a comment like "// the `unsafe fn` is 0" counted
//! as code.  MEASURED: 12 of the 133 `unsafe` points of the repository were
//! COMMENT text, and the ratchet came out RED in `main`.
//!
//! A regular expression is not enough: the naive fix (`//.*$` with `re.M`)
//! also erases the `//` INSIDE a string, and with it the rest of the line:
//!
//!     let url = "http://x"; Self::comprobar(url);   // <- Self::comprobar is gone
//!
// ! That produces false NEGATIVES (real code that is not counted).  So this is
// ! a STATE MACHINE that walks the file and knows where everything is.
//!
// ! WHAT IT UNDERSTANDS
//! -------------------
//! * line comments `// …` and block comments `/* … */` (NESTED, as in Rust);
//! * normal strings `"…"` with escapes;
//! * strings that CONTINUE on the next line (`"… \` + newline);
//! * raw strings `r"…"`, `r#"…"#`, `br#"…"#` (the `#"` closes with the same
//!   number of `#`; in a raw string the backslash is NOT an escape);
//! * character literals `'a'`, `'\n'` versus LIFETIMES `'a`, `'static`.
//!
// ! The result preserves the line breaks (comments and strings become
// ! spaces), so the LINE NUMBERS of the result are the ones of the original.
//!
//! USED BY
//! -------
//! `unsafe_gate.rs`, `medir.rs` and the self-test of the gate: ONE
// ! definition of "what is code" for the whole repository.
//!
//! This module used to be `tools/lex_rust.py` (269 lines).

// /Blanks every byte that is not a newline.
fn enmascara(destino: &mut Vec<u8>, trozo: &[u8]) {
    for &b in trozo {
        destino.push(if b == b'\n' { b'\n' } else { b' ' });
    }
}

/// Finds `aguja` inside `pajar` starting at `desde`.
fn busca(pajar: &[u8], aguja: &[u8], desde: usize) -> Option<usize> {
    if aguja.is_empty() || desde >= pajar.len() {
        return None;
    }
    pajar[desde..]
        .windows(aguja.len())
        .position(|w| w == aguja)
        .map(|p| p + desde)
}

/// A word character for the purposes of a word boundary (`\w`).
pub fn es_palabra(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// The length of a character literal at the start of `b` (`'x'`, `'\n'`).
///
/// A LIFETIME (`'a`) is not a literal: it is not blanked.
fn literal_caracter(b: &[u8]) -> Option<usize> {
    if b.len() >= 4 && b[0] == b'\'' && b[1] == b'\\' && b[2] != b'\n' && b[3] == b'\'' {
        return Some(4);
    }
    if b.len() >= 3
        && b[0] == b'\''
        && b[1] != b'\\'
        && b[1] != b'\''
        && b[1] != b'\n'
        && b[2] == b'\''
    {
        return Some(3);
    }
    None
}

/// The length of the prefix of a RAW string (`r"`, `r#"`, `r##"`) and its
/// number of `#`.
fn prefijo_crudo(b: &[u8]) -> Option<(usize, usize)> {
    if b.first() != Some(&b'r') {
        return None;
    }
    let mut hashes = 0usize;
    let mut i = 1usize;
    while b.get(i) == Some(&b'#') {
        hashes += 1;
        i += 1;
    }
    if b.get(i) != Some(&b'"') {
        return None;
    }
    Some((i + 1, hashes))
}

// / The text of a Rust file without its comments and without the CONTENT of
/// its strings.
///
// / The comments and the strings become SPACES (the line breaks are kept), so
// / the positions and the line numbers do not change.
pub fn sin_comentarios(texto: &str) -> String {
    let b = texto.as_bytes();
    let n = b.len();
    let mut out: Vec<u8> = Vec::with_capacity(n);
    let mut i = 0usize;

    let mut prof = 0usize; // depth of the block comments
    let mut en_cadena = false;
    let mut cruda = false;
    let mut hashes = 0usize;

    while i < n {
        // ---- inside a block comment ---------------------------------------
        if prof > 0 {
            let abre = busca(b, b"/*", i);
            let cierra = busca(b, b"*/", i);
            match (abre, cierra) {
                (None, None) => {
                    enmascara(&mut out, &b[i..]);
                    break;
                }
                (Some(x), Some(y)) if x <= y => {
                    enmascara(&mut out, &b[i..x]);
                    enmascara(&mut out, &b[x..x + 2]);
                    prof += 1;
                    i = x + 2;
                }
                (_, Some(y)) => {
                    enmascara(&mut out, &b[i..y]);
                    enmascara(&mut out, &b[y..y + 2]);
                    prof -= 1;
                    i = y + 2;
                }
                (Some(x), None) => {
                    enmascara(&mut out, &b[i..x]);
                    enmascara(&mut out, &b[x..x + 2]);
                    prof += 1;
                    i = x + 2;
                }
            }
            continue;
        }

        // ---- inside a string ----------------------------------------------
        if en_cadena {
            if cruda {
                // The closing is `"` plus the same number of `#`.
                let mut terminador = Vec::with_capacity(hashes + 1);
                terminador.push(b'"');
                terminador.extend(std::iter::repeat(b'#').take(hashes));
                match busca(b, &terminador, i) {
                    Some(k) => {
                        enmascara(&mut out, &b[i..k]);
                        enmascara(&mut out, &b[k..k + terminador.len()]);
                        i = k + terminador.len();
                        en_cadena = false;
                        cruda = false;
                    }
                    None => {
                        enmascara(&mut out, &b[i..]);
                        i = n;
                        en_cadena = false;
                    }
                }
                continue;
            }
            // A normal string ends in `\`, `"` or a newline.
            let mut k = i;
            while k < n && !matches!(b[k], b'\\' | b'"' | b'\n') {
                k += 1;
            }
            if k >= n {
                enmascara(&mut out, &b[i..]);
                i = n;
                en_cadena = false;
                continue;
            }
            enmascara(&mut out, &b[i..k]);
            i = k;
            match b[i] {
                b'\\' => {
                    // A line continuation (`"… \` + newline) keeps the string
                    // open in the NEXT line.
                    out.push(b' ');
                    if i + 1 < n {
                        out.push(if b[i + 1] == b'\n' { b'\n' } else { b' ' });
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                b'"' => {
                    out.push(b' ');
                    en_cadena = false;
                    i += 1;
                }
                _ => {
                    // A newline inside a string does not compile: the string
                    // is closed here so the rest of the file is not eaten.
                    out.push(b'\n');
                    en_cadena = false;
                    i += 1;
                }
            }
            continue;
        }

        // ---- normal code ------------------------------------------------------------------
        let mut j = i;
        while j < n && !matches!(b[j], b'/' | b'"' | b'\'' | b'r') {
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
                    match busca(b, b"\n", i) {
                        Some(k) => {
                            enmascara(&mut out, &b[i..k]);
                            i = k;
                        }
                        None => {
                            enmascara(&mut out, &b[i..]);
                            i = n;
                        }
                    }
                } else if b[i..].starts_with(b"/*") {
                    prof = 1;
                    i += 2;
                } else {
                    out.push(b'/');
                    i += 1;
                }
            }
            b'"' => {
                out.push(b' ');
                en_cadena = true;
                cruda = false;
                hashes = 0;
                i += 1;
            }
            b'\'' => match literal_caracter(&b[i..]) {
                Some(len) => {
                    enmascara(&mut out, &b[i..i + len]);
                    i += len;
                }
                None => {
                    // A lifetime: it is not a string and it is not touched.
                    out.push(b'\'');
                    i += 1;
                }
            },
            b'r' => match prefijo_crudo(&b[i..]) {
                Some((len, h)) => {
                    enmascara(&mut out, &b[i..i + len]);
                    en_cadena = true;
                    cruda = true;
                    hashes = h;
                    i += len;
                }
                None => {
                    out.push(b'r');
                    i += 1;
                }
            },
            _ => unreachable!("el escaner solo se para en estos cuatro"),
        }
    }

    String::from_utf8_lossy(&out).into_owned()
}

// / The brace balance of the CODE (without comments and without strings).
///
// / In a Rust file that compiles it has to be 0. MEASURED (2026-11-30):
// /351/351 files of the repository comply with this scanner.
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

/// Counts the occurrences of `aguja` that start a WORD (the character
// / before is not a word character).
///
/// This is the Rust equivalent of the `\baguja\b` of the regular
/// expressions: `unsafe` does not match inside `unsafe_fn`.
pub fn cuenta_palabra(texto: &str, aguja: &str) -> usize {
    let b = texto.as_bytes();
    let n = b.len();
    let a = aguja.as_bytes();
    let mut c = 0usize;
    let mut i = 0usize;
    while i + a.len() <= n {
        if &b[i..i + a.len()] == a {
            let antes = i == 0 || !es_palabra(b[i - 1]);
            let despues = i + a.len() >= n || !es_palabra(b[i + a.len()]);
            if antes && despues {
                c += 1;
            }
            i += a.len();
        } else {
            i += 1;
        }
    }
    c
}

/// Counts the occurrences with a literal `aguja` (no word boundaries).
pub fn cuenta_literal(texto: &str, aguja: &str) -> usize {
    let b = texto.as_bytes();
    let a = aguja.as_bytes();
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

/// The positions of `aguja` that start a word, with the position AFTER it.
pub fn posiciones_palabra(texto: &str, aguja: &str) -> Vec<usize> {
    let b = texto.as_bytes();
    let n = b.len();
    let a = aguja.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + a.len() <= n {
        if &b[i..i + a.len()] == a {
            let antes = i == 0 || !es_palabra(b[i - 1]);
            let despues = i + a.len() >= n || !es_palabra(b[i + a.len()]);
            if antes && despues {
                out.push(i + a.len());
            }
            i += a.len();
        } else {
            i += 1;
        }
    }
    out
}

/// Counts `unsafe` followed by whitespace and `{` (`\bunsafe\s*\{`).
pub fn cuenta_bloques_unsafe(codigo: &str) -> usize {
    let b = codigo.as_bytes();
    let mut c = 0usize;
    for despues in posiciones_palabra(codigo, "unsafe") {
        let mut k = despues;
        while k < b.len() && b[k].is_ascii_whitespace() {
            k += 1;
        }
        if b.get(k) == Some(&b'{') {
            c += 1;
        }
    }
    c
}

/// Counts `unsafe fn` (`\bunsafe\s+fn\b`).
pub fn cuenta_unsafe_fn(codigo: &str) -> usize {
    let b = codigo.as_bytes();
    let mut c = 0usize;
    for despues in posiciones_palabra(codigo, "unsafe") {
        let mut k = despues;
        while k < b.len() && b[k].is_ascii_whitespace() {
            k += 1;
        }
        if k == despues {
            continue; // \s+ needs at least one space
        }
        if b[k..].starts_with(b"fn") && (k + 2 >= b.len() || !es_palabra(b[k + 2])) {
            c += 1;
        }
    }
    c
}

/// Counts `unsafe impl` (`\bunsafe\s+impl\b`).
pub fn cuenta_unsafe_impl(codigo: &str) -> usize {
    let b = codigo.as_bytes();
    let mut c = 0usize;
    for despues in posiciones_palabra(codigo, "unsafe") {
        let mut k = despues;
        while k < b.len() && b[k].is_ascii_whitespace() {
            k += 1;
        }
        if k == despues {
            continue;
        }
        if b[k..].starts_with(b"impl") && (k + 4 >= b.len() || !es_palabra(b[k + 4])) {
            c += 1;
        }
    }
    c
}

/// Counts `transmute` / `transmute_copy` followed by `(`, with the
/// optional turbofish (`::<…>`).
pub fn cuenta_transmute(codigo: &str) -> usize {
    let b = codigo.as_bytes();
    let mut c = 0usize;
    for aguja in ["transmute", "transmute_copy"] {
        for despues in posiciones_palabra(codigo, aguja) {
            let mut k = despues;
            while k < b.len() && b[k].is_ascii_whitespace() {
                k += 1;
            }
            if b[k..].starts_with(b"::<") {
                match b[k..].iter().position(|c| *c == b'>') {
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

/// Counts the macros that are followed by `(` or `{` (`panic!(`, `todo!(`…).
pub fn cuenta_macro(codigo: &str, nombre: &str) -> usize {
    let b = codigo.as_bytes();
    let mut c = 0usize;
    for despues in posiciones_palabra(codigo, nombre) {
        let mut k = despues;
        while k < b.len() && b[k].is_ascii_whitespace() {
            k += 1;
        }
        if matches!(b.get(k), Some(b'(') | Some(b'{')) {
            c += 1;
        }
    }
    c
}

// / Counts the macros WITH their bang: §panic!§, §todo!§, §unreachable!§…
// / (the bang is part of the name in Rust: §panic§ alone is a variable).
pub fn cuenta_macro_bang(codigo: &str, nombre: &str) -> usize {
    let b = codigo.as_bytes();
    let mut c = 0usize;
    for despues in posiciones_palabra(codigo, nombre) {
        if b.get(despues) != Some(&b'!') {
            continue;
        }
        let mut k = despues + 1;
        while k < b.len() && b[k].is_ascii_whitespace() {
            k += 1;
        }
        if matches!(b.get(k), Some(b'(') | Some(b'{')) {
            c += 1;
        }
    }
    c
}

// / The line number (1-based) of a byte offset.
pub fn linea_de(texto: &str, offset: usize) -> usize {
    texto[..offset.min(texto.len())].matches('\n').count() + 1
}

// / The self-test of the gate: a gate that always passes is a broken gate.
///
// / It proves that the scanner really sees the difference between code and
// / text, and that the line numbers survive the cleaning.
pub fn self_test() -> bool {
    // 1) A comment is not code.
    let t = "fn a() { /* unsafe { */ let x = 1; }";
    if sin_comentarios(t).contains("unsafe") {
        return false;
    }
    // 2) The content of a string is not code.
    let t2 = "fn b() { let s = \"unsafe {\"; }";
    if sin_comentarios(t2).contains("unsafe") {
        return false;
    }
    // 3) A raw string is not code either (and the # of the closing matches).
    let t3 = "fn c() { let s = r#\"unsafe { \"#; let t = 1; }";
    let l3 = sin_comentarios(t3);
    if l3.contains("unsafe") || !l3.contains("let t = 1;") {
        return false;
    }
    // 4) The line numbers survive.
    let t4 = "// one\n// two\nfn d() {}\n";
    let l4 = sin_comentarios(t4);
    if linea_de(&l4, l4.find("fn d").unwrap()) != 3 {
        return false;
    }
    // 5) A lifetime is not a character literal.
    let t5 = "fn e<'a>(x: &'a str) -> &'a str { x }";
    if !sin_comentarios(t5).contains("'a") {
        return false;
    }
    // 6) The braces balance.
    if balance_llaves("fn f() { let s = \"}\"; }") != 0 {
        return false;
    }
    // 7) The counters of the `unsafe` directive.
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

// / The CLI of the lexer: §md-gates lex [--check] [directory…]§.
///
// / It checks that the brace balance of the CODE of every file of Rust is 0
// / (the hardest test of the scanner: if it gets a string wrong, the balance
// / comes out crooked and it is seen).
pub fn cmd(args: &[String], raiz: &std::path::Path) -> std::process::ExitCode {
    let volcar = args.iter().any(|a| a == "--dump");
    let comprobar = args.iter().any(|a| a == "--check");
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
    let mut ficheros: Vec<std::path::PathBuf> = Vec::new();
    for d in &dirs {
        if d.is_file() {
            ficheros.push(d.clone());
        } else {
            recoge(d, &mut ficheros);
        }
    }
    ficheros.sort();
    let mut malos = 0usize;
    for f in &ficheros {
        let Ok(texto) = std::fs::read_to_string(f) else {
            continue;
        };
        if volcar {
            println!("{}", sin_comentarios(&texto));
            continue;
        }
        if !comprobar {
            println!("{}", sin_comentarios(&texto));
            continue;
        }
        let d = balance_llaves(&texto);
        if d != 0 {
            println!("DESCUADRE {:+}  {}", d, f.display());
            malos += 1;
        }
    }
    if comprobar {
        println!(
            "{} ficheros comprobados @ {} descuadrados",
            ficheros.len(),
            malos
        );
        if malos > 0 {
            return std::process::ExitCode::from(1);
        }
    }
    std::process::ExitCode::SUCCESS
}

// / Walks a directory looking for §.rs§ files.
fn recoge(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entradas) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entradas.flatten() {
        let p = e.path();
        if p.is_dir() {
            let nombre = e.file_name().to_string_lossy().to_string();
            if nombre == "target" || nombre == ".git" {
                continue;
            }
            recoge(&p, out);
        } else if p.extension().and_then(|x| x.to_str()) == Some("rs") {
            out.push(p);
        }
    }
}
