// ! The parsing of the output of cargo.
//!
// ! WHY THIS EXISTS
//! ---------------
//! MEASURED (2026-11-22): the runner had `CARGO_TERM_COLOR=always`, so the
//! log of cargo carried the ANSI escapes => the `grep '^error'` and the
//! `awk '/^test result: FAILED/'` of the gate NEVER matched => the job said
// ! "the suite failed but the binary could not be identified" EVEN when the
// ! tests had run and failed (and the end of log came without a single
// ! error, which is what confused everyone).
//!
// ! The rules of the shell script are reproduced EXACTLY here:
//!
//! * a binary is named by the first `[a-z0-9_]+\.rs` of a line that
//!   starts with "Running" (the same leftmost-longest match of `awk`);
// ! * a binary is red when its "test result: FAILED" appears, or when loaded
//!   reports that it died (`error: signal: 9`, `error: test failed`, ...);
// ! * a failure with non-binary at all is, almost always, a COMPILATION error.

use std::collections::BTreeSet;

// / The analysis of the log of a test run.
#[derive(Debug, Default, Clone)]
pub struct Analisis {
    // / The test binaries that are red (sorted, without duplicates: the
    /// `sort -u` of the shell).
    pub binarios_rojos: Vec<String>,
    // / The lines "test result: ..." of the run (the summary).
    pub resultados: Vec<String>,
    // / The lines of cargo that start with "error:".
    pub errores: Vec<String>,
}

// / The errors of cargo that mean "the binary of tests died".
///
/// The `?` is any single character (the `.` of the regular expressions
// / of awk): "process didn't exit" and "can't find crate".
const ERRORES_DE_BINARIO: [&str; 5] = [
    "error: test failed",
    "error: signal:",
    "error: process didn?t exit",
    "error: linking with",
    "error: can?t find crate",
];

// / Removes the ANSI escapes of a text.
///
/// The shell did `sed -i` with the escape, the bracket, digits and
// / semicolons, and one letter.
pub fn quitar_ansi(texto: &str) -> String {
    let chars: Vec<char> = texto.chars().collect();
    let mut out = String::with_capacity(texto.len());
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '\u{1b}' && i + 1 < chars.len() && chars[i + 1] == '[' {
            let mut j = i + 2;
            while j < chars.len() && (chars[j].is_ascii_digit() || chars[j] == ';') {
                j += 1;
            }
            if j < chars.len() && chars[j].is_ascii_alphabetic() {
                i = j + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// The name of the test binary of a line "Running <something>.rs".
///
/// The shell: `/^ *Running /` with `match($0, /[a-z0-9_]+\.rs/)` and
/// `substr($0, RSTART, RLENGTH - 3)`.
///
// / The match is the LEFTMOST one (the first name that ends in ".rs"), and
// / the name is what is before the ".rs": "tests/audit_scout_ui.rs" is
// / "audit_scout_ui" and "unittests src/lib.rs" is "lib".
pub fn nombre_de_running(linea: &str) -> Option<String> {
    let t = linea.trim_start_matches(' ');
    let resto = t.strip_prefix("Running ")?;
    let bytes = resto.as_bytes();
    for i in 0..bytes.len() {
        if !es_nombre(bytes[i]) {
            continue;
        }
        let mut j = i;
        while j < bytes.len() && es_nombre(bytes[j]) {
            j += 1;
        }
        if j + 3 <= bytes.len() && &bytes[j..j + 3] == b".rs" {
            return Some(resto[i..j].to_string());
        }
    }
    None
}

/// A byte of the name of a file: `[a-z0-9_]`.
fn es_nombre(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'
}

// / Is this line one of the cargo errors that mean "the binary died"?
pub fn es_error_de_binario(linea: &str) -> bool {
    ERRORES_DE_BINARIO.iter().any(|p| coincide(linea, p))
}

/// Matches a pattern where `?` is any single character.
fn coincide(linea: &str, patron: &str) -> bool {
    let l = linea.as_bytes();
    let p = patron.as_bytes();
    if l.len() < p.len() {
        return false;
    }
    for i in 0..p.len() {
        if p[i] != b'?' && p[i] != l[i] {
            return false;
        }
    }
    true
}

// / The analysis of the log of a test run.
pub fn analizar(log: &str) -> Analisis {
    let limpio = quitar_ansi(log);
    let mut analisis = Analisis::default();
    let mut binario: Option<String> = None;
    let mut rojos: BTreeSet<String> = BTreeSet::new();
    for linea in limpio.lines() {
        if let Some(nombre) = nombre_de_running(linea) {
            binario = Some(nombre);
            continue;
        }
        let es_resultado = linea.starts_with("test result:");
        if es_resultado {
            analisis.resultados.push(linea.to_string());
        }
        if linea.starts_with("error") {
            analisis.errores.push(linea.to_string());
        }
        if es_resultado && linea.starts_with("test result: FAILED") {
            if let Some(b) = &binario {
                rojos.insert(b.clone());
            }
            continue;
        }
        if es_error_de_binario(linea) {
            if let Some(b) = &binario {
                rojos.insert(b.clone());
            }
        }
    }
    analisis.binarios_rojos = rojos.into_iter().collect();
    analisis
}

// / The lines "test result: ..." of the log (the summary of the run).
pub fn resultados_de_test(log: &str) -> Vec<String> {
    quitar_ansi(log)
        .lines()
        .filter(|l| l.starts_with("test result:"))
        .map(|l| l.to_string())
        .collect()
}

/// The output of ONE test binary: from the line "Running <name>.rs" to its
// /line "test result:..." (both included).
///
// /The shell:
/// ```
/// $0 ~ ("^ *Running .*" target "\\.rs") { on = 1 }
/// on { print }
/// on && /^test result:/ { exit }
/// ```
pub fn salida_de_binario(log: &str, binario: &str) -> Vec<String> {
    let limpio = quitar_ansi(log);
    let lineas: Vec<&str> = limpio.lines().collect();
    let mut inicio = None;
    for (n, linea) in lineas.iter().enumerate() {
        let t = linea.trim_start_matches(' ');
        if let Some(resto) = t.strip_prefix("Running ") {
            if resto.contains(&format!("{}.rs", binario)) {
                inicio = Some(n);
                break;
            }
        }
    }
    let Some(inicio) = inicio else {
        return Vec::new();
    };
    let mut fin = lineas.len();
    for (n, linea) in lineas.iter().enumerate().skip(inicio) {
        if linea.starts_with("test result:") {
            fin = n + 1;
            break;
        }
    }
    lineas[inicio..fin].iter().map(|l| l.to_string()).collect()
}

/// The first `n` lines of the log that begin with "error", "note: " or
// / "warning: unused manifest key", with the number of the line.
///
/// The shell: `grep -nE '^(error|warning: unused manifest key|note: )'`.
pub fn lineas_de_error(log: &str, n: usize) -> Vec<String> {
    let limpio = quitar_ansi(log);
    let mut out = Vec::new();
    for (i, linea) in limpio.lines().enumerate() {
        if linea.starts_with("error")
            || linea.starts_with("warning: unused manifest key")
            || linea.starts_with("note: ")
        {
            out.push(format!("{}:{}", i + 1, linea));
            if out.len() >= n {
                break;
            }
        }
    }
    out
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn el_nombre_de_running_es_el_primero_que_termina_en_rs() {
        assert_eq!(
            nombre_de_running("     Running tests/audit_scout_ui.rs"),
            Some("audit_scout_ui".to_string())
        );
        assert_eq!(
            nombre_de_running(
                "   Running unittests src/lib.rs (target/release/deps/megadaemon_core-1a2b)"
            ),
            Some("lib".to_string())
        );
        assert_eq!(
            nombre_de_running("   Running unittests src/main.rs (target/release/deps/x-1)"),
            Some("main".to_string())
        );
        // The leftmost match wins: "a.rs.rs" is "a".
        assert_eq!(nombre_de_running(" Running a.rs.rs"), Some("a".to_string()));
        // A line that is not a "Running" line has no binary.
        assert_eq!(nombre_de_running("   Compiling foo v0.1.0"), None);
        assert_eq!(nombre_de_running("     Running"), None);
    }

    # [test]
    fn quita_los_ansi() {
        let sucio = "\u{1b}[1m\u{1b}[32mtest result: ok.\u{1b}[0m";
        assert_eq!(quitar_ansi(sucio), "test result: ok.");
        // An escape that is not a sequence stays.
        assert_eq!(quitar_ansi("a\u{1b}b"), "a\u{1b}b");
    }

    # [test]
    fn los_errores_de_cargo_que_matan_al_binario() {
        assert!(es_error_de_binario(
            "error: test failed, to rerun pass --test x"
        ));
        assert!(es_error_de_binario("error: signal: 9"));
        assert!(es_error_de_binario(
            "error: process didn't exit successfully"
        ));
        assert!(es_error_de_binario("error: linking with cc failed"));
        assert!(es_error_de_binario("error: can't find crate foo"));
        assert!(!es_error_de_binario("error: could not compile foo"));
        assert!(!es_error_de_binario("warning: unused manifest key"));
    }

    # [test]
    fn un_binario_rojo_es_el_que_sigue_a_su_running() {
        let log = "     Running tests/ok.rs\ntest result: ok. 3 passed; 0 failed;\n     Running tests/malo.rs\ntest result: FAILED. 1 passed; 1 failed;\n";
        let a = analizar(log);
        assert_eq!(a.binarios_rojos, vec!["malo".to_string()]);
        assert_eq!(a.resultados.len(), 2);
    }

    # [test]
    fn un_binario_muerto_tambien_es_rojo() {
        let log = "     Running tests/muerto.rs\nerror: signal: 9\n";
        let a = analizar(log);
        assert_eq!(a.binarios_rojos, vec!["muerto".to_string()]);
    }

    # [test]
    fn un_error_de_compilacion_no_tiene_binario() {
        let log = "error[E0433]: failed to resolve\n --> src/lib.rs:1:1\n";
        let a = analizar(log);
        assert!(a.binarios_rojos.is_empty());
        assert_eq!(a.errores.len(), 1);
    }

    # [test]
    fn la_salida_de_un_binario_va_desde_su_running_hasta_su_resultado() {
        let log = "     Running tests/a.rs\nrunning 2 tests\ntest a ... ok\ntest result: FAILED. 1 passed; 1 failed;\n     Running tests/b.rs\ntest result: ok. 2 passed; 0 failed;\n";
        let salida = salida_de_binario(log, "a");
        assert_eq!(salida.len(), 4);
        assert!(salida[0].contains("Running tests/a.rs"));
        assert!(salida[3].starts_with("test result: FAILED"));
        let b = salida_de_binario(log, "b");
        assert_eq!(b.len(), 2);
    }

    # [test]
    fn las_lineas_de_error_llevan_el_numero_de_linea() {
        let log = "hello\nerror: could not compile\nnote: something\n";
        let e = lineas_de_error(log, 25);
        assert_eq!(e, vec!["2:error: could not compile", "3:note: something"]);
    }
}
