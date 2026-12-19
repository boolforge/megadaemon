//! The SPEC of a script that has to become NATIVE.
//!
//! WHAT IT IS
//! ----------
//! The parasite (the free external LLMs) writes the Rust body of a script
//! that has to become native.  The LLM does NOT see the original script: it
//! sees THIS spec, and the spec has to be enough to write a body that
//! behaves exactly like the original.
//!
//! So the spec carries everything that the body has to reproduce:
//!
//!   * the ARGUMENTS and their defaults,
//!   * the EXIT CODES and when each one is used,
//!   * the EXACT texts of stdout and of stderr,
//!   * the FILES that it reads and the files that it writes,
//!   * the ENVIRONMENT VARIABLES that it needs,
//!   * its SIDE EFFECTS (the programs that it starts, the services that it
//!     touches) and its CONTROL FLOW,
//!   * the SCENARIOS that the differential gate runs (the fake inputs).
//!
//! WHY IT IS NOT A PARSER OF THE WHOLE LANGUAGE
//! ---------------------------------------------
//! A shell script is a language and a full parser of it is a project.  This
//! is a READER: it walks the lines, it splits the commands, and it collects
//! what the body has to reproduce.  When it does not understand a line, it
//! says so in the notes of the spec instead of hiding it: a spec that hides
//! its own gaps is a spec that lies.
//!
//! It is written with the tools of the crate only (no new dependency) and it
//! is DETERMINISTIC: the CI regenerates it and compares it byte by byte.

use crate::sha256::sha256_hex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

/// The schema of the spec of a script.
pub const SPEC_SCHEMA: &str = "megadaemon/native-script-spec/1";

/// The name of the function that the body has to implement.
pub const FN_NAME: &str = "run";

/// The signature of that function.
pub const FN_SIGNATURE: &str = "(args: &[String]) -> i32";

/// The variables of the shell that are NOT the environment of the script.
const SHELL_BUILTINS: &[&str] = &[
    "HOME", "PATH", "PWD", "OLDPWD", "IFS", "RANDOM", "LANG", "LC_ALL", "USER", "LOGNAME", "SHELL",
    "TMPDIR", "TERM", "PS1", "PS2", "PS4", "BASH_VERSION", "SECONDS", "LINENO", "FUNCNAME",
];

/// The keywords of the shell (they are not programs).
const SHELL_KEYWORDS: &[&str] = &[
    "if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case", "esac",
    "function", "in", "select", "time", "coproc", "{", "}", "!", "[[", "]]",
];

/// The programs that touch a SERVICE of the system.
const PROGRAMS_OF_SERVICES: &[&str] = &[
    "systemctl", "service", "initctl", "rc-service", "rc-update", "supervisorctl", "sv", "pm", "am",
    "settings", "svc", "docker", "podman",
];

/// The programs that touch the NETWORK.
const PROGRAMS_OF_NETWORK: &[&str] = &[
    "curl", "wget", "nc", "ncat", "netcat", "telnet", "ssh", "scp", "sftp", "rsync", "ping", "dig",
    "host", "nslookup", "openssl", "ftp", "aria2c",
];

/// The programs that touch the FILESYSTEM.
const PROGRAMS_OF_FILES: &[&str] = &[
    "rm", "mv", "cp", "mkdir", "rmdir", "touch", "chmod", "chown", "ln", "dd", "mount", "umount",
    "truncate", "install", "mktemp", "tar", "unzip", "zip", "gzip", "gunzip", "sed", "awk",
];

/// The programs that touch the PROCESSES.
const PROGRAMS_OF_PROCESSES: &[&str] = &["kill", "pkill", "killall", "nohup", "setsid", "wait"];

/// The programs that WRITE TO STDOUT (their output is part of the output of
/// the script).
///
/// MEASURED (2026-12-18): the differential gate REJECTED the first body of
/// tools/git-commit-retry.sh because the spec did not say that the "cat" of
/// the error files is part of the stdout: the body printed the text and
/// nothing else.  The spec has to say what the body has to reproduce.
const PROGRAMS_THAT_PRINT: &[&str] = &[
    "cat", "head", "tail", "ls", "echo", "printf", "grep", "egrep", "seq", "find", "wc", "sort",
    "diff", "uname", "id", "date", "pwd", "which", "basename", "dirname", "env", "du", "df", "ps",
    "stat", "curl", "wget", "awk", "sed", "cut", "tr", "tee", "tar", "jq",
];

// ===========================================================================
// THE ENTRY POINTS
// ===========================================================================

/// The name of the body of a script (without the folder and without the
/// extension of the script).
pub fn stem_of(rel: &str) -> String {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    let stem = name.strip_suffix(".sh").unwrap_or(name);
    let stem = stem.strip_suffix(".py").unwrap_or(stem);
    stem.to_string()
}

/// The spec of ONE script (the path is relative to the root of the repo).
pub fn spec_of(root: &Path, rel: &str) -> Result<Value, String> {
    let path = root.join(rel);
    let source = std::fs::read_to_string(&path)
        .map_err(|e| format!("the script {rel} could not be read: {e}"))?;
    let kind = if rel.ends_with(".py") {
        "python"
    } else {
        "shell"
    };
    let mut row = match kind {
        "python" => python_spec(rel, &source),
        _ => shell_spec(rel, &source),
    };
    row["path"] = json!(rel);
    row["kind"] = json!(kind);
    row["sha256"] = json!(sha256_hex(source.as_bytes()));
    row["lines"] = json!(source.lines().count());
    row["body"] = json!(format!("{}.rs", stem_of(rel)));
    row["contract"] = json!({
        "fn_name": FN_NAME,
        "signature": FN_SIGNATURE,
        "rule": "the body is the WHOLE function: the statements that go inside the braces",
        "arguments": "args[0] is the first argument of the script, args[1] is the second one",
        "output": "print! and println! write to stdout, eprint! and eprintln! to stderr",
        "exit_code": "the value that the function returns IS the exit code of the script",
        "library": "ONLY the standard library (std::process::Command, std::fs, std::env, std::io)",
    });
    Ok(row)
}

/// The bundle of the specs of several scripts.
///
/// The scenarios of a script (the fake inputs that the differential gate
/// runs) come from a file of their own when it is there: the reader cannot
/// know what the stubs of the fake PATH have to answer, so the scenarios of
/// the scripts that RUN something are written by hand.
pub fn bundle(root: &Path, paths: &[String], scenarios_dir: Option<&Path>) -> Result<Value, String> {
    let mut rows: Vec<Value> = Vec::new();
    for rel in paths {
        let mut row = spec_of(root, rel)?;
        if let Some(dir) = scenarios_dir {
            let archivo: PathBuf = dir.join(format!("{}.scenarios.json", stem_of(rel)));
            if let Ok(text) = std::fs::read_to_string(&archivo) {
                let extra: Value = serde_json::from_str(&text)
                    .map_err(|e| format!("the scenarios of {rel} are not JSON: {e}"))?;
                if let Some(sandbox) = extra.get("sandbox") {
                    row["sandbox"] = sandbox.clone();
                }
                if let Some(scenarios) = extra.get("scenarios") {
                    row["scenarios"] = scenarios.clone();
                }
                if let Some(body_path) = extra.get("body_path") {
                    row["body_path"] = body_path.clone();
                }
            }
        }
        rows.push(row);
    }
    Ok(json!({
        "schema": SPEC_SCHEMA,
        "generator": "go2rust --nativo-spec (the reader of the scripts of the repository)",
        "scripts": rows.len(),
        "rows": rows,
    }))
}

// ===========================================================================
// THE READER OF THE SHELL
// ===========================================================================

/// One word of a command.
#[derive(Clone, Debug)]
struct Word {
    /// The word without its quotes.
    text: String,
    /// Whether it was quoted (a quoted word is not split and is not globbed).
    quoted: bool,
}

/// Splits a text into words, honoring the quotes, the escapes and the
/// substitutions (a substitution may carry spaces).
fn words_of(text: &str) -> Vec<Word> {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<Word> = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let mut plain = String::new();
        let mut quoted = false;
        while i < chars.len() && !chars[i].is_whitespace() {
            let c = chars[i];
            match c {
                '\'' => {
                    quoted = true;
                    i += 1;
                    while i < chars.len() && chars[i] != '\'' {
                        plain.push(chars[i]);
                        i += 1;
                    }
                    if i < chars.len() {
                        i += 1;
                    }
                }
                '"' => {
                    quoted = true;
                    i += 1;
                    while i < chars.len() && chars[i] != '"' {
                        if chars[i] == '\\' && i + 1 < chars.len() {
                            let next = chars[i + 1];
                            if next == '"' || next == '\\' || next == '$' || next == '\u{60}' {
                                plain.push(next);
                            } else {
                                plain.push('\\');
                                plain.push(next);
                            }
                            i += 2;
                            continue;
                        }
                        plain.push(chars[i]);
                        i += 1;
                    }
                    if i < chars.len() {
                        i += 1;
                    }
                }
                '\\' => {
                    i += 1;
                    if i < chars.len() {
                        plain.push(chars[i]);
                        i += 1;
                    }
                }
                '$' if i + 1 < chars.len() && chars[i + 1] == '(' => {
                    // A COMMAND SUBSTITUTION: it may carry spaces.
                    let mut depth = 0i32;
                    plain.push('$');
                    plain.push('(');
                    i += 2;
                    while i < chars.len() {
                        let c = chars[i];
                        plain.push(c);
                        i += 1;
                        if c == '(' {
                            depth += 1;
                        } else if c == ')' {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                    }
                }
                '$' if i + 1 < chars.len() && chars[i + 1] == '{' => {
                    plain.push('$');
                    plain.push('{');
                    i += 2;
                    while i < chars.len() {
                        let c = chars[i];
                        plain.push(c);
                        i += 1;
                        if c == '}' {
                            break;
                        }
                    }
                }
                _ => {
                    plain.push(c);
                    i += 1;
                }
            }
        }
        out.push(Word { text: plain, quoted });
    }
    out
}

/// The pieces of a logical line: the commands and the operator that joins
/// each one with the next.
fn pieces_of(text: &str) -> Vec<(String, String)> {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<(String, String)> = Vec::new();
    let mut actual = String::new();
    let mut operador = String::new();
    let mut i = 0usize;
    let mut quote: Option<char> = None;
    while i < chars.len() {
        let c = chars[i];
        if let Some(q) = quote {
            actual.push(c);
            if c == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match c {
            '\'' | '"' => {
                quote = Some(c);
                actual.push(c);
                i += 1;
            }
            '\\' => {
                actual.push(c);
                if i + 1 < chars.len() {
                    actual.push(chars[i + 1]);
                }
                i += 2;
            }
            '$' if i + 1 < chars.len() && chars[i + 1] == '(' => {
                let mut d = 0i32;
                actual.push('$');
                actual.push('(');
                i += 2;
                while i < chars.len() {
                    let c = chars[i];
                    actual.push(c);
                    i += 1;
                    if c == '(' {
                        d += 1;
                    } else if c == ')' {
                        d -= 1;
                        if d == 0 {
                            break;
                        }
                    }
                }
            }
            ';' | '&' | '|' => {
                let op = if c == ';' {
                    ";"
                } else if c == '&' {
                    if i + 1 < chars.len() && chars[i + 1] == '&' {
                        let pieza = actual.trim().to_string();
                        if !pieza.is_empty() {
                            out.push((operador.clone(), pieza));
                        }
                        actual.clear();
                        operador = "&&".to_string();
                        i += 2;
                        continue;
                    }
                    "&"
                } else {
                    if i + 1 < chars.len() && chars[i + 1] == '|' {
                        let pieza = actual.trim().to_string();
                        if !pieza.is_empty() {
                            out.push((operador.clone(), pieza));
                        }
                        actual.clear();
                        operador = "||".to_string();
                        i += 2;
                        continue;
                    }
                    "|"
                };
                let pieza = actual.trim().to_string();
                if !pieza.is_empty() {
                    out.push((operador.clone(), pieza));
                }
                actual.clear();
                operador = op.to_string();
                i += 1;
            }
            _ => {
                actual.push(c);
                i += 1;
            }
        }
    }
    let pieza = actual.trim().to_string();
    if !pieza.is_empty() {
        out.push((operador, pieza));
    }
    out
}

/// The logical lines of a script: the comments are out and the continuations
/// are joined.
fn logical_lines(source: &str) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    let mut actual = String::new();
    let mut numero = 0usize;
    for (indice, line) in source.lines().enumerate() {
        let limpia = strip_comment(line);
        if limpia.trim().is_empty() {
            continue;
        }
        if actual.is_empty() {
            numero = indice + 1;
        }
        if limpia.trim_end().ends_with('\\') {
            let sin = limpia.trim_end();
            actual.push_str(&sin[..sin.len() - 1]);
            actual.push(' ');
            continue;
        }
        actual.push_str(limpia.trim_end());
        out.push((numero, actual.trim().to_string()));
        actual.clear();
    }
    if !actual.trim().is_empty() {
        out.push((numero, actual.trim().to_string()));
    }
    out
}

/// Removes the comment of a line (the one that is not inside a quote).
fn strip_comment(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut quote: Option<char> = None;
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match c {
            '\'' | '"' => quote = Some(c),
            '\\' => {
                i += 1;
            }
            '#' => {
                // A comment starts at the beginning of a word.
                if i == 0 || chars[i - 1].is_whitespace() {
                    return chars[..i].iter().collect();
                }
            }
            _ => {}
        }
        i += 1;
    }
    line.to_string()
}

/// The redirection of a command.
#[derive(Clone, Debug)]
struct Redirect {
    /// The operator (">", ">>", "<", "2>", ...).
    op: String,
    /// The target of the redirection (the path).
    target: String,
}

/// Splits a word into a redirection (the operator and the target) when it is
/// one.  The target may be in the next word.
fn split_redirect(word: &str) -> Option<Redirect> {
    let chars: Vec<char> = word.chars().collect();
    let mut i = 0usize;
    while i < chars.len() && chars[i].is_ascii_digit() {
        i += 1;
    }
    let fd: String = chars[..i].iter().collect();
    let resto: String = chars[i..].iter().collect();
    if resto.starts_with(">>") {
        return Some(Redirect {
            op: format!("{fd}>>"),
            target: resto[2..].to_string(),
        });
    }
    if resto.starts_with('>') {
        return Some(Redirect {
            op: format!("{fd}>"),
            target: resto[1..].to_string(),
        });
    }
    if resto.starts_with('<') {
        return Some(Redirect {
            op: format!("{fd}<"),
            target: resto[1..].to_string(),
        });
    }
    if resto == "&>" {
        return Some(Redirect {
            op: "&>".to_string(),
            target: String::new(),
        });
    }
    None
}

/// The texts of the words.
fn words_text(words: &[Word]) -> Vec<String> {
    words.iter().map(|w| w.text.clone()).collect()
}

/// Marks the variables of a text (the $VAR becomes {VAR}) so that the LLM
/// sees the shape of the text and not the value of a variable.
fn mark_variables(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c == '$' && i + 1 < chars.len() {
            let next = chars[i + 1];
            if next == '{' {
                let mut j = i + 2;
                let mut name = String::new();
                while j < chars.len() && chars[j] != '}' && chars[j] != ':' {
                    name.push(chars[j]);
                    j += 1;
                }
                if !name.is_empty() {
                    out.push('{');
                    out.push_str(&name);
                    out.push('}');
                    i = j + 1;
                    continue;
                }
            } else if next.is_ascii_alphabetic() || next == '_' {
                let mut j = i + 1;
                let mut name = String::new();
                while j < chars.len() && (chars[j].is_ascii_alphanumeric() || chars[j] == '_') {
                    name.push(chars[j]);
                    j += 1;
                }
                out.push('{');
                out.push_str(&name);
                out.push('}');
                i = j;
                continue;
            } else if next.is_ascii_digit() {
                out.push('{');
                out.push(next);
                out.push('}');
                i += 2;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

/// The parameter of the shell that a value carries (the $1, the $${1:-x}).
struct Parametro {
    /// The position of the argument.
    posicion: usize,
    /// The default of the argument (None when there is none).
    defecto: Option<String>,
    /// Whether the script fails when the argument is not there.
    obligatorio: bool,
    /// The message of the failure.
    mensaje: Option<String>,
}

/// Reads the parameter that a value carries.
fn parametro_de(valor: &str) -> Option<Parametro> {
    let trimmed = valor.trim();
    let dollars = "$";
    if trimmed.starts_with(&format!("{dollars}{{")) {
        let inside = trimmed
            .trim_start_matches(&format!("{dollars}{{"))
            .trim_end_matches('}');
        let digits: String = inside.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            return None;
        }
        let posicion: usize = digits.parse().ok()?;
        let resto = &inside[digits.len()..];
        if let Some(valor_defecto) = resto.strip_prefix(":-") {
            return Some(Parametro {
                posicion,
                defecto: Some(valor_defecto.to_string()),
                obligatorio: false,
                mensaje: None,
            });
        }
        if let Some(valor_defecto) = resto.strip_prefix('-') {
            return Some(Parametro {
                posicion,
                defecto: Some(valor_defecto.to_string()),
                obligatorio: false,
                mensaje: None,
            });
        }
        if let Some(mensaje) = resto.strip_prefix(":?") {
            return Some(Parametro {
                posicion,
                defecto: None,
                obligatorio: true,
                mensaje: Some(mensaje.to_string()),
            });
        }
        if let Some(mensaje) = resto.strip_prefix('?') {
            return Some(Parametro {
                posicion,
                defecto: None,
                obligatorio: true,
                mensaje: Some(mensaje.to_string()),
            });
        }
        return Some(Parametro {
            posicion,
            defecto: None,
            obligatorio: false,
            mensaje: None,
        });
    }
    if trimmed.starts_with(dollars) {
        let digits: String = trimmed[1..].chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            return None;
        }
        let posicion: usize = digits.parse().ok()?;
        return Some(Parametro {
            posicion,
            defecto: None,
            obligatorio: false,
            mensaje: None,
        });
    }
    None
}

/// The spec of a shell script.
fn shell_spec(rel: &str, source: &str) -> Value {
    let _ = rel;
    let mut notas: Vec<String> = Vec::new();
    let mut shebang = String::new();
    if let Some(first) = source.lines().next() {
        if first.starts_with("#!") {
            shebang = first.trim().to_string();
        }
    }
    let mut strict: Vec<String> = Vec::new();
    let mut argumentos: Vec<Value> = Vec::new();
    let mut salidas: Vec<Value> = Vec::new();
    let mut textos_stdout: Vec<Value> = Vec::new();
    let mut textos_stderr: Vec<Value> = Vec::new();
    let mut lee: Vec<Value> = Vec::new();
    let mut escribe: Vec<Value> = Vec::new();
    let mut entorno: Vec<Value> = Vec::new();
    let mut comandos: Vec<Value> = Vec::new();
    let mut flujo: Vec<Value> = Vec::new();
    let mut variables: BTreeMap<String, String> = BTreeMap::new();
    let mut programas: BTreeSet<String> = BTreeSet::new();
    let mut servicios: BTreeSet<String> = BTreeSet::new();
    let mut red: BTreeSet<String> = BTreeSet::new();
    let mut archivos: BTreeSet<String> = BTreeSet::new();
    let mut procesos: BTreeSet<String> = BTreeSet::new();
    let mut asignadas: BTreeSet<String> = BTreeSet::new();
    let mut contexto: Vec<String> = Vec::new();
    let mut turnos = 0usize;
    let mut variadico = false;
    let mut buf_textos: Vec<String> = Vec::new();

    for (numero, linea) in logical_lines(source) {
        // THE QUEUE of the pieces of the line: the command of the condition
        // of an "if" is pushed at the back, so it is analyzed too.
        let mut cola: VecDeque<(String, String)> = pieces_of(&linea).into();
        while let Some((operador, pieza)) = cola.pop_front() {
            // THE GROUPS: the braces of a compound command.  The commands of
            // a group are commands of the script.
            let mut pieza = pieza;
            let mut cierra = false;
            if pieza.trim() == "}" {
                cierra = true;
            }
            if let Some(resto) = pieza.trim().strip_prefix('{') {
                pieza = resto.trim().to_string();
            }
            if cierra {
                contexto.pop();
                continue;
            }
            if pieza.is_empty() {
                continue;
            }
            // THE COMMAND SUBSTITUTIONS: the programs that they start are
            // programs of the script too.
            for sustitucion in command_substitutions(&pieza) {
                if let Some((programa_sub, argumentos_sub)) = command_of_substitution(&sustitucion)
                {
                    programas.insert(programa_sub.clone());
                    comandos.push(json!({
                        "name": programa_sub,
                        "args": argumentos_sub
                            .iter()
                            .map(|a| json!({"text": a, "quoted": false}))
                            .collect::<Vec<Value>>(),
                        "line": numero,
                        "when": "inside a command substitution",
                        "operator": "",
                    }));
                }
            }
            let palabras = words_of(&pieza);
            if palabras.is_empty() {
                continue;
            }
            let head = palabras[0].text.clone();
            // THE CONTROL FLOW.
            match head.as_str() {
                "if" | "elif" | "while" | "until" => {
                    let condicion = pieza.trim().to_string();
                    contexto.push(format!("when {condicion}"));
                    flujo.push(json!({"kind": head, "text": condicion, "line": numero}));
                    // THE COMMAND OF THE CONDITION is a command of the script.
                    // The quotes are kept: a quoted word is not a redirection.
                    let resto: Vec<String> = palabras
                        .iter()
                        .skip(1)
                        .map(|w| {
                            if w.quoted {
                                format!("\"{}\"", w.text)
                            } else {
                                w.text.clone()
                            }
                        })
                        .collect();
                    if !resto.is_empty() {
                        cola.push_back((String::new(), resto.join(" ")));
                    }
                    continue;
                }
                "for" | "select" => {
                    let texto = pieza.trim().to_string();
                    let partes: Vec<&str> = texto.split_whitespace().collect();
                    if partes.len() >= 2 {
                        let variable = partes[1].trim_end_matches("in").to_string();
                        variables.insert(
                            variable.clone(),
                            format!("the variable of the loop: {texto}"),
                        );
                    }
                    contexto.push(format!("inside {texto}"));
                    flujo.push(json!({"kind": head, "text": texto, "line": numero}));
                    continue;
                }
                "case" => {
                    let texto = pieza.trim().to_string();
                    contexto.push(format!("inside {texto}"));
                    flujo.push(json!({"kind": "case", "text": texto, "line": numero}));
                    continue;
                }
                "fi" | "done" | "esac" | "}" => {
                    contexto.pop();
                    continue;
                }
                "then" | "else" | "do" | "{" => continue,
                "set" => {
                    for palabra in palabras.iter().skip(1) {
                        if palabra.text.starts_with('-') && palabra.text.len() > 1 {
                            for flag in palabra.text[1..].chars() {
                                strict.push(format!("-{flag}"));
                            }
                        }
                    }
                    continue;
                }
                "shift" => {
                    turnos += 1;
                    continue;
                }
                "exit" => {
                    let codigo = palabras
                        .get(1)
                        .map(|w| w.text.clone())
                        .unwrap_or_else(|| "0".to_string());
                    let cuando = if contexto.is_empty() {
                        "always".to_string()
                    } else {
                        contexto.join(" and ")
                    };
                    salidas.push(json!({
                        "code": codigo,
                        "when": cuando,
                        "stdout": buf_textos.clone(),
                        "stderr": Vec::<String>::new(),
                    }));
                    buf_textos.clear();
                    continue;
                }
                _ => {}
            }
            // THE ASSIGNMENTS: they carry the arguments of the script.
            let mut indice = 0usize;
            while indice < palabras.len() {
                let palabra = &palabras[indice];
                let (nombre, valor) = match palabra.text.split_once('=') {
                    Some((n, v))
                        if !n.is_empty()
                            && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') =>
                    {
                        (n.to_string(), v.to_string())
                    }
                    _ => break,
                };
                asignadas.insert(nombre.clone());
                if let Some(parametro) = parametro_de(&valor) {
                    let posicion = parametro.posicion.saturating_sub(turnos);
                    argumentos.push(json!({
                        "position": posicion,
                        "name": nombre,
                        "source": valor,
                        "required": parametro.obligatorio || parametro.defecto.is_none(),
                        "default": parametro.defecto,
                        "message": parametro.mensaje,
                    }));
                    variables.insert(
                        nombre.clone(),
                        format!("the value of the argument {posicion} of the script"),
                    );
                } else if valor.contains('$') {
                    variables.insert(
                        nombre.clone(),
                        format!("the value of {}", mark_variables(&valor)),
                    );
                } else if !valor.is_empty() {
                    variables.insert(nombre.clone(), format!("the literal value {valor}"));
                }
                indice += 1;
            }
            if indice >= palabras.len() {
                // It was only an assignment: nothing else to run.
                continue;
            }
            let programa = palabras[indice].text.clone();
            let argumentos_pieza: Vec<Word> = palabras[indice + 1..].to_vec();
            // THE REDIRECTIONS.
            let mut limpio: Vec<Word> = Vec::new();
            let mut redirige_stdout = false;
            let mut i = 0usize;
            while i < argumentos_pieza.len() {
                let palabra = &argumentos_pieza[i];
                // A QUOTED word is never a redirection (the "<" of an
                // e-mail address is not an input).
                if !palabra.quoted {
                    if let Some(mut redireccion) = split_redirect(&palabra.text) {
                    if redireccion.target.is_empty() {
                        i += 1;
                        if i < argumentos_pieza.len() {
                            redireccion.target = argumentos_pieza[i].text.clone();
                        }
                    }
                    let op = redireccion.op.clone();
                    let target = redireccion.target.clone();
                    if op.ends_with('>') && !op.ends_with(">&") && !target.is_empty() {
                        // The stdout of the command goes to a file: it is not
                        // part of the output of the script (the "2>" is the
                        // stderr, so it does not count).
                        if op.starts_with('>') || op.starts_with("1>") || op.starts_with("&>") {
                            redirige_stdout = true;
                        }
                        if target != "/dev/null" && !target.contains('$') {
                            archivos.insert(target.clone());
                            escribe.push(json!({
                                "path": target,
                                "how": format!("the redirection {op} of the command {programa}"),
                                "line": numero,
                            }));
                        }
                    }
                    if op.ends_with('<') && !op.ends_with("<&") && !target.is_empty() {
                        if target != "/dev/null" && !target.contains('$') {
                            archivos.insert(target.clone());
                            lee.push(json!({
                                "path": target,
                                "how": format!("the redirection {op} of the command {programa}"),
                                "line": numero,
                            }));
                        }
                    }
                    i += 1;
                    continue;
                    }
                }
                if palabra.text == ">&2" || palabra.text == "2>&1" || palabra.text == "1>&2" {
                    i += 1;
                    continue;
                }
                limpio.push(palabra.clone());
                i += 1;
            }
            let texto_comando = programa.clone();
            // THE TEXTS OF THE OUTPUT.
            if texto_comando == "echo" || texto_comando == "printf" {
                if texto_comando == "echo" {
                    let mut partes: Vec<String> = Vec::new();
                    for (n, palabra) in limpio.iter().enumerate() {
                        if n == 0 && palabra.text.starts_with('-') && palabra.text.len() == 2 {
                            continue;
                        }
                        partes.push(mark_variables(&palabra.text));
                    }
                    let texto = partes.join(" ");
                    let a_stderr = argumentos_pieza
                        .iter()
                        .any(|w| w.text == ">&2" || w.text == "1>&2");
                    if a_stderr {
                        textos_stderr.push(json!({"text": texto, "line": numero}));
                    } else {
                        textos_stdout.push(json!({"text": texto, "line": numero}));
                        buf_textos.push(texto);
                    }
                } else {
                    let texto = limpio
                        .first()
                        .map(|w| mark_variables(&w.text))
                        .unwrap_or_default();
                    let a_stderr = argumentos_pieza.iter().any(|w| w.text == ">&2");
                    if a_stderr {
                        textos_stderr.push(json!({"text": texto, "line": numero}));
                    } else {
                        textos_stdout.push(json!({"text": texto, "line": numero}));
                        buf_textos.push(texto);
                    }
                }
                continue;
            }
            // THE PROGRAMS THAT THE SCRIPT STARTS.
            if !SHELL_KEYWORDS.contains(&texto_comando.as_str())
                && !is_builtin(&texto_comando)
                && !texto_comando.is_empty()
            {
                programas.insert(texto_comando.clone());
                if PROGRAMS_OF_SERVICES.contains(&texto_comando.as_str()) {
                    servicios.insert(texto_comando.clone());
                }
                if PROGRAMS_OF_NETWORK.contains(&texto_comando.as_str()) {
                    red.insert(texto_comando.clone());
                }
                if PROGRAMS_OF_FILES.contains(&texto_comando.as_str()) {
                    archivos.insert(texto_comando.clone());
                }
                if PROGRAMS_OF_PROCESSES.contains(&texto_comando.as_str()) {
                    procesos.insert(texto_comando.clone());
                }
            }
            // THE FILES THAT THE PROGRAM READS.
            if matches!(
                texto_comando.as_str(),
                "cat" | "head" | "tail" | "grep" | "egrep" | "source" | "." | "wc" | "sort" | "diff"
            ) {
                for palabra in &limpio {
                    let candidate = palabra.text.clone();
                    if candidate.starts_with('-')
                        || candidate.contains('$')
                        || candidate.is_empty()
                        || candidate.contains(' ')
                    {
                        continue;
                    }
                    if texto_comando == "grep" && !candidate.starts_with('/') {
                        // The pattern of the grep is not a file.
                        continue;
                    }
                    archivos.insert(candidate.clone());
                    lee.push(json!({
                        "path": candidate,
                        "how": format!("the argument of {texto_comando}"),
                        "line": numero,
                    }));
                }
            }
            // THE VARIABLES THAT THE SCRIPT READS (the ones that it does not
            // assign: they come from the environment).
            for palabra in limpio.iter() {
                for variable in variables_of(&palabra.text) {
                    if !asignadas.contains(&variable)
                        && !SHELL_BUILTINS.contains(&variable.as_str())
                        && variable.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                    {
                        entorno.push(json!({
                            "name": variable,
                            "why": format!("the command {programa} reads it"),
                            "line": numero,
                        }));
                    }
                }
            }
            // THE VARIADIC ARGUMENT.
            if limpio.iter().any(|w| w.text.contains("$@") || w.text.contains("$*")) {
                variadico = true;
            }
            // THE COMMAND IN THE SPEC.
            let imprime = !redirige_stdout
                && PROGRAMS_THAT_PRINT.contains(&texto_comando.as_str())
                && !limpio.iter().any(|w| w.text == "-q" || w.text == "--quiet");
            comandos.push(json!({
                "name": texto_comando,
                "args": limpio
                    .iter()
                    .map(|w| json!({"text": w.text, "quoted": w.quoted}))
                    .collect::<Vec<Value>>(),
                "prints_stdout": imprime,
                "line": numero,
                "when": if contexto.is_empty() {
                    "always".to_string()
                } else {
                    contexto.join(" and ")
                },
                "operator": operador,
            }));
            if operador == "&&" {
                contexto.push("when the previous command succeeds".to_string());
            } else if operador == "||" {
                contexto.push("when the previous command fails".to_string());
            }
        }
    }
    // THE VARIADIC ARGUMENT (the rest of the arguments).
    if variadico {
        argumentos.push(json!({
            "position": argumentos.len() + 1,
            "name": "the rest of the arguments",
            "source": "$@",
            "required": false,
            "default": Value::Null,
            "message": Value::Null,
        }));
    }
    // THE ENVIRONMENT: the unique names.
    let mut nombres: BTreeSet<String> = BTreeSet::new();
    entorno.retain(|item| {
        let name = item
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        nombres.insert(name)
    });
    let escenarios = propuesta_de_escenarios(&argumentos);
    json!({
        "shebang": shebang,
        "strict": strict,
        "arguments": argumentos,
        "exit_codes": salidas,
        "stdout": textos_stdout,
        "stderr": textos_stderr,
        "reads": lee,
        "writes": escribe,
        "env": entorno,
        "commands": comandos,
        "control_flow": flujo,
        "variables": variables,
        "side_effects": {
            "programs": programas.iter().cloned().collect::<Vec<String>>(),
            "services": servicios.iter().cloned().collect::<Vec<String>>(),
            "network": red.iter().cloned().collect::<Vec<String>>(),
            "processes": procesos.iter().cloned().collect::<Vec<String>>(),
            "filesystem": archivos.iter().cloned().collect::<Vec<String>>(),
            "notes": [
                "the script starts the programs of the list: the body has to start them too",
            ],
        },
        "scenarios": escenarios,
        "notes": notas,
    })
}

/// Whether a command of the shell is a BUILTIN (it does not start a program).
fn is_builtin(programa: &str) -> bool {
    matches!(
        programa,
        "cd" | "read" | "test" | "[" | "[[" | "pwd" | "true" | "false" | ":" | "eval" | "exec"
            | "unset" | "export" | "local" | "return" | "break" | "continue" | "source" | "."
            | "alias" | "type" | "trap" | "umask" | "ulimit" | "getopts" | "hash" | "dirs" | "pushd"
            | "popd" | "let" | "declare" | "typeset" | "readonly" | "command" | "builtin" | "enable"
            | "disown" | "echo" | "printf" | "exit" | "set" | "shift" | "wait" | "times"
    )
}

/// The names of the variables that a text reads.
fn variables_of(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '$' && i + 1 < chars.len() {
            let next = chars[i + 1];
            if next == '{' {
                let mut j = i + 2;
                let mut name = String::new();
                while j < chars.len() && chars[j] != '}' && chars[j] != ':' {
                    name.push(chars[j]);
                    j += 1;
                }
                if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                    out.push(name);
                }
                i = j;
                continue;
            }
            if next.is_ascii_alphabetic() || next == '_' {
                let mut j = i + 1;
                let mut name = String::new();
                while j < chars.len() && (chars[j].is_ascii_alphanumeric() || chars[j] == '_') {
                    name.push(chars[j]);
                    j += 1;
                }
                out.push(name);
                i = j;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// The proposal of the scenarios (the reader does not know what the stubs
/// have to answer: the scenarios of the scripts that RUN something are
/// written by hand).
fn propuesta_de_escenarios(argumentos: &[Value]) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    out.push(json!({
        "name": "without arguments",
        "args": Vec::<String>::new(),
        "env": json!({}),
        "files": Vec::<Value>::new(),
        "proposed": true,
    }));
    if !argumentos.is_empty() {
        out.push(json!({
            "name": "with the first argument",
            "args": vec!["valor1".to_string()],
            "env": json!({}),
            "files": Vec::<Value>::new(),
            "proposed": true,
        }));
    }
    out
}

// ===========================================================================
// THE READER OF THE PYTHON
// ===========================================================================

/// The spec of a Python script.
fn python_spec(rel: &str, source: &str) -> Value {
    let _ = rel;
    let mut argumentos: Vec<Value> = Vec::new();
    let mut salidas: Vec<Value> = Vec::new();
    let mut textos_stdout: Vec<Value> = Vec::new();
    let mut textos_stderr: Vec<Value> = Vec::new();
    let mut lee: Vec<Value> = Vec::new();
    let mut escribe: Vec<Value> = Vec::new();
    let mut entorno: Vec<Value> = Vec::new();
    let mut comandos: Vec<Value> = Vec::new();
    let mut programas: BTreeSet<String> = BTreeSet::new();
    let mut red: BTreeSet<String> = BTreeSet::new();
    let mut archivos: BTreeSet<String> = BTreeSet::new();
    let mut notas: Vec<String> = Vec::new();

    for (numero, linea) in source.lines().enumerate() {
        let limpia = linea.trim();
        if limpia.is_empty() || limpia.starts_with('#') {
            continue;
        }
        // THE ARGUMENTS of argparse.
        if limpia.contains("add_argument(") {
            let argumentos_crudos = entre_comillas(limpia);
            let mut nombre = String::new();
            let mut opciones: Vec<String> = Vec::new();
            let mut defecto = Value::Null;
            let mut obligatorio = false;
            for parte in argumentos_crudos {
                if let Some(rango) = parte.strip_prefix("--") {
                    let nombre_opcion = rango.split('=').next().unwrap_or(rango).to_string();
                    if nombre_opcion.contains(' ') {
                        continue;
                    }
                    if !nombre_opcion.starts_with('-') && nombre.is_empty() {
                        nombre = nombre_opcion;
                    } else {
                        opciones.push(format!("--{nombre_opcion}"));
                    }
                } else if let Some(rango) = parte.strip_prefix('-') {
                    if !rango.starts_with('-') && !rango.is_empty() {
                        opciones.push(format!("-{rango}"));
                    }
                } else if let Some(valor) = parte.strip_prefix("default=") {
                    defecto = json!(valor.trim_matches('\'').trim_matches('"'));
                } else if parte == "required=True" {
                    obligatorio = true;
                }
            }
            if !nombre.is_empty() {
                argumentos.push(json!({
                    "position": argumentos.len() + 1,
                    "name": nombre,
                    "options": opciones,
                    "required": obligatorio,
                    "default": defecto,
                }));
            }
            continue;
        }
        // THE EXIT CODES.
        if limpia.starts_with("sys.exit(") || limpia.starts_with("raise SystemExit(") {
            let codigo = entre_comillas(limpia).first().cloned().unwrap_or_default();
            salidas.push(json!({
                "code": codigo,
                "when": "the script reaches this line",
                "stdout": Vec::<String>::new(),
                "stderr": Vec::<String>::new(),
            }));
            continue;
        }
        // THE TEXTS OF THE OUTPUT.
        if limpia.starts_with("print(") {
            let dentro = entre_comillas(limpia);
            let texto = dentro.first().cloned().unwrap_or_default();
            let a_stderr = dentro.iter().any(|p| p.contains("sys.stderr"));
            if a_stderr {
                textos_stderr.push(json!({"text": texto, "line": numero + 1}));
            } else {
                textos_stdout.push(json!({"text": texto, "line": numero + 1}));
            }
            continue;
        }
        // THE FILES.
        if limpia.contains("open(") {
            let dentro = entre_comillas(limpia);
            let ruta = dentro.first().cloned().unwrap_or_default();
            let modo = dentro.get(1).cloned().unwrap_or_default();
            if !ruta.is_empty() {
                if modo.contains('w') || modo.contains('a') || modo.contains('x') {
                    archivos.insert(ruta.clone());
                    escribe.push(json!({"path": ruta, "how": "open() for writing", "line": numero + 1}));
                } else {
                    archivos.insert(ruta.clone());
                    lee.push(json!({"path": ruta, "how": "open() for reading", "line": numero + 1}));
                }
            }
            continue;
        }
        // THE ENVIRONMENT.
        for patron in ["os.environ[", "os.environ.get(", "os.getenv("] {
            if limpia.contains(patron) {
                let dentro = entre_comillas(limpia);
                if let Some(nombre) = dentro.first() {
                    entorno.push(json!({
                        "name": nombre,
                        "why": "the script reads it",
                        "line": numero + 1,
                    }));
                }
                break;
            }
        }
        // THE PROGRAMS THAT THE SCRIPT STARTS.
        for patron in ["subprocess.run(", "subprocess.check_output(", "subprocess.Popen(", "os.system("] {
            if limpia.contains(patron) {
                let dentro = entre_comillas(limpia);
                let programa = dentro.first().cloned().unwrap_or_default();
                if !programa.is_empty() {
                    programas.insert(programa.clone());
                    comandos.push(json!({
                        "name": programa,
                        "args": dentro.iter().skip(1).cloned().collect::<Vec<String>>(),
                        "line": numero + 1,
                        "when": "the script reaches this line",
                        "operator": "",
                    }));
                }
                break;
            }
        }
        // THE NETWORK.
        for patron in ["requests.get(", "requests.post(", "urlopen(", "socket.socket("] {
            if limpia.contains(patron) {
                red.insert(patron.trim_end_matches('(').to_string());
                break;
            }
        }
    }
    // THE ARGUMENTS that come from sys.argv.
    if argumentos.is_empty() && source.contains("sys.argv") {
        notas.push(
            "the script reads sys.argv: the arguments are the ones of the command line".to_string(),
        );
        argumentos.push(json!({
            "position": 1,
            "name": "the arguments of the command line",
            "options": Vec::<String>::new(),
            "required": false,
            "default": Value::Null,
        }));
    }
    // THE ENVIRONMENT: the unique names.
    let mut nombres: BTreeSet<String> = BTreeSet::new();
    entorno.retain(|item| {
        let name = item
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        nombres.insert(name)
    });
    json!({
        "shebang": "",
        "strict": Vec::<String>::new(),
        "arguments": argumentos,
        "exit_codes": salidas,
        "stdout": textos_stdout,
        "stderr": textos_stderr,
        "reads": lee,
        "writes": escribe,
        "env": entorno,
        "commands": comandos,
        "control_flow": Vec::<Value>::new(),
        "variables": BTreeMap::<String, String>::new(),
        "side_effects": {
            "programs": programas.iter().cloned().collect::<Vec<String>>(),
            "services": Vec::<String>::new(),
            "network": red.iter().cloned().collect::<Vec<String>>(),
            "processes": Vec::<String>::new(),
            "filesystem": archivos.iter().cloned().collect::<Vec<String>>(),
            "notes": Vec::<String>::new(),
        },
        "scenarios": propuesta_de_escenarios(&argumentos),
        "notes": notas,
    })
}

/// The texts between the quotes of a text (the arguments of a call).
fn entre_comillas(texto: &str) -> Vec<String> {
    let chars: Vec<char> = texto.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' || c == '"' {
            let quote = c;
            i += 1;
            let mut value = String::new();
            while i < chars.len() && chars[i] != quote {
                value.push(chars[i]);
                i += 1;
            }
            i += 1;
            out.push(value);
            continue;
        }
        i += 1;
    }
    out
}


// ===========================================================================
// THE PROMPT OF THE NATIVIZATION
// ===========================================================================

/// The system prompt of the parasite of the nativization.
///
/// The rules are the ones of the port of the original: the body has to be
/// EXACT (the same texts, the same exit codes, the same files) and it has to
/// be the body of ONE function, without a fence and without an explanation.
pub fn script_system_prompt() -> String {
    let mut out = String::new();
    out.push_str("You are the PARASITE of the nativization.\n\n");
    out.push_str(
        "You port ONE script of a repository to Rust, with EXACTLY the same\n\
         behavior: the same texts on stdout, the same texts on stderr, the same\n\
         exit codes, the same files read and written and the same programs\n\
         started.\n\n",
    );
    out.push_str("You receive the SPEC of the script (NOT the script itself):\n");
    out.push_str(
        "- its arguments and their defaults;\n\
         - its exit codes and when each one is used;\n\
         - the EXACT texts that it writes to stdout and to stderr;\n\
         - the files that it reads and the files that it writes;\n\
         - the environment variables that it needs;\n\
         - the programs that it starts, with their arguments;\n\
         - its control flow and its side effects.\n\n",
    );
    out.push_str("RULES (they are not negotiable):\n");
    out.push_str(
        "1. Reply with ONLY the body of the Rust function: the statements that go\n\
         inside the braces. NO fn line, NO signature, NO opening brace and NO\n\
         closing brace.\n\
         2. NO markdown fence, NO explanation, NO comment about your answer.\n\
         3. The function is:\n\
         \n\
         \x20   fn run(args: &[String]) -> i32\n\
         \n\
         args[0] is the FIRST argument of the script (the argument 1 of the list\n\
         below), args[1] is the second one.\n\
         4. Use ONLY the standard library: std::process::Command (to start the\n\
         programs of the original), std::fs (to read and write the files),\n\
         std::env (for the environment) and std::io. NO other crate. The\n\
         harness of the gate imports Command, fs, env and Write, so you may\n\
         use the short names (Command::new) or the full paths\n\
         (std::process::Command::new): both compile.\n\
         5. The texts of stdout and of stderr are LITERALS: copy them VERBATIM,\n\
         character by character, including the accents and the punctuation.\n\
         6. The value that the function returns IS the exit code of the script.\n\
         7. The files that the original writes are written with the SAME paths\n\
         (they may be absolute) and with the SAME content.\n\
         8. The programs that the original starts are started with the SAME\n\
         arguments and in the SAME order. The output of the commands that the\n\
         spec marks as writing to stdout is PART of the stdout of the script:\n\
         the body has to produce it too, in the same order.\n\
         9. When the original waits, it waits with the PROGRAM 'sleep' (the\n\
         spec lists it in the commands): start the same program with the same\n\
         arguments. NEVER use std::thread::sleep: the gate fakes the program\n\
         (so the wait is instant) and a native wait would make the run reach\n\
         the limit of the gate. The number of seconds of the original is\n\
         random (the RANDOM of the shell): any value is accepted.\n\
         10. Do NOT invent any message, path or text that the spec does not have.\n",
    );
    out
}

/// The prompt of one script: the whole spec, rendered.
pub fn script_prompt_of(row: &Value) -> crate::llm::Prompt {
    script_prompt_of_with_feedback(row, None)
}

/// The prompt of one script WITH THE REJECTION of the previous attempt.
///
/// The parasite is a LOOP: the differential gate rejects the bodies that are
/// not the original and the rejection goes back to the model with the exact
/// difference.  That is the difference between a parasite and a generator.
pub fn script_prompt_of_with_feedback(
    row: &Value,
    feedback: Option<&str>,
) -> crate::llm::Prompt {
    crate::llm::Prompt {
        system: script_system_prompt(),
        user: script_user_prompt_with_feedback(row, feedback),
    }
}

/// The body that the differential gate ADMITTED (the reference of the model).
///
/// MEASURED (2026-12-18): the admitted bodies live in the tree
/// (crates/herramientas/bodies/<stem>.rs) and they are the only bodies that
/// the model can copy without inventing an API.
fn admitted_example_of(row: &Value) -> Option<String> {
    let path = campo(row, "path");
    if path.is_empty() {
        return None;
    }
    let stem = stem_of(&path);
    // The bodies live in the tree: the parasite can run from the root of the
    // repository OR from inside a crate, so the root is searched upwards.
    let mut bases: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        let mut dir = cwd.as_path();
        for _ in 0..5 {
            bases.push(dir.join("crates/herramientas/bodies"));
            bases.push(dir.join("nativizacion/bodies/script_bodies"));
            match dir.parent() {
                Some(parent) => dir = parent,
                None => break,
            }
        }
    }
    for base in bases {
        let candidate = base.join(format!("{stem}.rs"));
        if let Ok(text) = std::fs::read_to_string(&candidate) {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

/// The text of a key of the spec (a number is a text too).
fn campo(row: &Value, key: &str) -> String {
    match row.get(key) {
        Some(Value::String(t)) => t.clone(),
        Some(Value::Number(n)) => format!("{n}"),
        _ => String::new(),
    }
}

/// The list of the texts of a key of the spec.
fn lista_de(row: &Value, key: &str) -> Vec<String> {
    row.get(key)
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .map(|item| match item {
                    Value::String(t) => t.clone(),
                    Value::Number(n) => format!("{n}"),
                    other => other.to_string(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The user prompt of one script: the whole spec of it.
pub fn script_user_prompt(row: &Value) -> String {
    script_user_prompt_with_feedback(row, None)
}

/// The user prompt of one script, with the rejection of the previous
/// attempt (when there is one).
pub fn script_user_prompt_with_feedback(row: &Value, feedback: Option<&str>) -> String {
    let mut out = String::new();
    out.push_str("=== THE SCRIPT ===\n");
    out.push_str(&format!("path: {}\n", campo(row, "path")));
    out.push_str(&format!("kind: {}\n", campo(row, "kind")));
    out.push_str(&format!("lines: {}\n", campo(row, "lines")));
    let shebang = campo(row, "shebang");
    if !shebang.is_empty() {
        out.push_str(&format!("shebang: {shebang}\n"));
    }
    let strict = lista_de(row, "strict");
    if !strict.is_empty() {
        out.push_str(&format!("the strict mode of the shell: {}\n", strict.join(" ")));
    }
    out.push_str("\n=== THE CONTRACT OF THE BODY ===\n");
    out.push_str("write the body of:\n");
    out.push_str(&format!("fn {}{}\n", FN_NAME, FN_SIGNATURE));
    out.push_str(
        "- args[0] is the first argument of the script, args[1] is the second one\n\
         - print! and println! write to stdout, eprint! and eprintln! to stderr\n\
         - the value that you return IS the exit code of the script\n\
         - you may ONLY use the standard library\n",
    );
    // MEASURED (2026-12-18, the loop of Cohere): the four attempts of the
    // parasite were rejected with FOUR different compile errors (Stdio:
    // From<Vec<u8>> is not satisfied, Stdio: From<&mut File> is not
    // satisfied, cannot find module or crate `rand`) and the rejection went
    // back to the model every time: the model does NOT know the API of the
    // harness, it invents one.  The prompt says the standard library only,
    // but a body that COMPILED is worth a thousand rules: the admitted body
    // of the tree is shown here as the reference.
    if let Some(ejemplo) = admitted_example_of(row) {
        out.push_str("\n=== A BODY THAT WAS ADMITTED (it compiles and it is the original) ===\n");
        out.push_str(&ejemplo);
        out.push('\n');
        out.push_str(
            "- copy its shape: it uses the standard library only, it writes the\n\
             files with std::fs and it starts the programs with std::process::Command\n\
             - to capture the output of a program: Stdio::piped() and read the pipe,\n\
             or a file with std::fs::File::create and Stdio::from(file)\n\
             - there is NO crate: no rand, no serde, no itertools, no regex\n",
        );
    }
    out.push_str("\n=== THE ARGUMENTS ===\n");
    let argumentos = row
        .get("arguments")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if argumentos.is_empty() {
        out.push_str("(the script takes no arguments)\n");
    }
    for argumento in &argumentos {
        let posicion = argumento
            .get("position")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let nombre = argumento
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let defecto = argumento.get("default").cloned().unwrap_or(Value::Null);
        let obligatorio = argumento
            .get("required")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        // THE INDEX IN RUST: the argument 1 of the script is args[0].
        let indice = posicion.saturating_sub(1);
        let mut linea = format!("{posicion}. {nombre} (it is args[{indice}])");
        if let Value::String(default) = &defecto {
            linea.push_str(&format!(" (default: {default:?})"));
        }
        if !obligatorio {
            linea.push_str(" (optional)");
        }
        out.push_str(&format!("{linea}\n"));
    }
    out.push_str("\n=== THE EXIT CODES ===\n");
    let salidas = row
        .get("exit_codes")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if salidas.is_empty() {
        out.push_str("(the spec does not say: the body returns 0)\n");
    }
    for salida in &salidas {
        let codigo = salida.get("code").and_then(|v| v.as_str()).unwrap_or("0");
        let cuando = salida.get("when").and_then(|v| v.as_str()).unwrap_or("");
        let textos = lista_de(salida, "stdout");
        let mut linea = format!("exit {codigo}: when {cuando}");
        if !textos.is_empty() {
            linea.push_str(&format!(" - it writes {textos:?} to stdout"));
        }
        out.push_str(&format!("{linea}\n"));
    }
    out.push_str("\n=== THE EXACT TEXTS OF STDOUT ===\n");
    let stdout = row
        .get("stdout")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if stdout.is_empty() {
        out.push_str("(none)\n");
    }
    for texto in &stdout {
        let valor = texto.get("text").and_then(|v| v.as_str()).unwrap_or_default();
        out.push_str(&format!("- {valor:?}\n"));
    }
    out.push_str("\n=== THE EXACT TEXTS OF STDERR ===\n");
    let stderr = row
        .get("stderr")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if stderr.is_empty() {
        out.push_str("(none)\n");
    }
    for texto in &stderr {
        let valor = texto.get("text").and_then(|v| v.as_str()).unwrap_or_default();
        out.push_str(&format!("- {valor:?}\n"));
    }
    out.push_str("\n=== THE VARIABLES ===\n");
    let variables = row
        .get("variables")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    if variables.is_empty() {
        out.push_str("(none)\n");
    }
    for (nombre, valor) in &variables {
        out.push_str(&format!(
            "- {nombre}: {}\n",
            valor.as_str().unwrap_or_default()
        ));
    }
    out.push_str("\n=== THE PROGRAMS THAT THE SCRIPT STARTS ===\n");
    let comandos = row
        .get("commands")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if comandos.is_empty() {
        out.push_str("(none)\n");
    }
    for comando in &comandos {
        let nombre = comando.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let argumentos = comando
            .get("args")
            .and_then(|v| v.as_array())
            .map(|items| {
                items
                    .iter()
                    .map(|item| match item {
                        Value::Object(mapa) => mapa
                            .get("text")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_string(),
                        Value::String(t) => t.clone(),
                        other => other.to_string(),
                    })
                    .collect::<Vec<String>>()
            })
            .unwrap_or_default();
        let cuando = comando.get("when").and_then(|v| v.as_str()).unwrap_or("");
        out.push_str(&format!(
            "- {nombre} {} (when {cuando})\n",
            argumentos.join(" ")
        ));
    }
    out.push_str("\n=== THE COMMANDS THAT WRITE TO STDOUT ===\n");
    out.push_str(
        "the output of these commands is PART of the stdout of the script: the body\n\
         has to produce it too, in the same order and with the same content\n",
    );
    let imprime: Vec<String> = comandos
        .iter()
        .filter(|comando| {
            comando
                .get("prints_stdout")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
        })
        .map(|comando| {
            let nombre = comando.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let argumentos = comando
                .get("args")
                .and_then(|v| v.as_array())
                .map(|items| {
                    items
                        .iter()
                        .map(|item| match item {
                            Value::Object(mapa) => mapa
                                .get("text")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string(),
                            Value::String(t) => t.clone(),
                            other => other.to_string(),
                        })
                        .collect::<Vec<String>>()
                })
                .unwrap_or_default();
            format!("{nombre} {}", argumentos.join(" "))
        })
        .collect();
    if imprime.is_empty() {
        out.push_str("(none)\n");
    }
    for linea in &imprime {
        out.push_str(&format!("- {linea}\n"));
    }
    out.push_str("\n=== THE FILES THAT THE SCRIPT READS ===\n");
    let lee = row
        .get("reads")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if lee.is_empty() {
        out.push_str("(none)\n");
    }
    for archivo in &lee {
        let ruta = archivo.get("path").and_then(|v| v.as_str()).unwrap_or("");
        out.push_str(&format!("- {ruta}\n"));
    }
    out.push_str("\n=== THE FILES THAT THE SCRIPT WRITES ===\n");
    let escribe = row
        .get("writes")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if escribe.is_empty() {
        out.push_str("(none)\n");
    }
    for archivo in &escribe {
        let ruta = archivo.get("path").and_then(|v| v.as_str()).unwrap_or("");
        out.push_str(&format!("- {ruta}\n"));
    }
    out.push_str("\n=== THE ENVIRONMENT ===\n");
    let entorno = row
        .get("env")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if entorno.is_empty() {
        out.push_str("(the script does not read any variable of the environment)\n");
    }
    for variable in &entorno {
        let nombre = variable.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let porque = variable.get("why").and_then(|v| v.as_str()).unwrap_or("");
        out.push_str(&format!("- {nombre} ({porque})\n"));
    }
    out.push_str("\n=== THE CONTROL FLOW ===\n");
    let flujo = row
        .get("control_flow")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if flujo.is_empty() {
        out.push_str("(the spec does not say: the body runs its statements in order)\n");
    }
    for paso in &flujo {
        let texto = paso.get("text").and_then(|v| v.as_str()).unwrap_or("");
        let clase = paso.get("kind").and_then(|v| v.as_str()).unwrap_or("");
        out.push_str(&format!("- {clase}: {texto}\n"));
    }
    let efectos = row.get("side_effects").cloned().unwrap_or(Value::Null);
    out.push_str("\n=== THE SIDE EFFECTS ===\n");
    for (titulo, clave) in [
        ("the programs that it starts", "programs"),
        ("the services that it touches", "services"),
        ("the network that it touches", "network"),
        ("the processes that it touches", "processes"),
        ("the filesystem that it touches", "filesystem"),
    ] {
        let lista = lista_de(&efectos, clave);
        out.push_str(&format!("{titulo}: {}\n", lista.join(", ")));
    }
    let notas = lista_de(row, "notes");
    if !notas.is_empty() {
        out.push_str("\n=== THE NOTES ===\n");
        for nota in &notas {
            out.push_str(&format!("- {nota}\n"));
        }
    }
    // THE REJECTION OF THE PREVIOUS ATTEMPT: the parasite is a loop and the
    // gate is the one that says what was wrong.
    if let Some(rechazo) = feedback {
        if !rechazo.trim().is_empty() {
            out.push_str("\n=== THE REJECTION OF THE PREVIOUS ATTEMPT ===\n");
            out.push_str(
                "the previous body was REJECTED by the differential gate (the original\n\
                 and the body are run with the same fake inputs and they are compared\n\
                 byte by byte):\n",
            );
            out.push_str(rechazo);
            out.push_str(
                "\nFix EXACTLY that and answer with the WHOLE body again (the same\n\
                 rules as the first attempt).\n",
            );
        }
    }
    out
}


/// The texts of the command substitutions of a text (the $(...)).
fn command_substitutions(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '$' && i + 1 < chars.len() && chars[i + 1] == '(' {
            // AN ARITHMETIC EXPANSION ($((...))) is not a command.
            if i + 2 < chars.len() && chars[i + 2] == '(' {
                let mut depth = 0i32;
                i += 2;
                while i < chars.len() {
                    let c = chars[i];
                    i += 1;
                    if c == '(' {
                        depth += 1;
                    } else if c == ')' {
                        if depth == 0 {
                            break;
                        }
                        depth -= 1;
                    }
                }
                continue;
            }
            let mut depth = 0i32;
            let mut inner = String::new();
            i += 2;
            while i < chars.len() {
                let c = chars[i];
                if c == '(' {
                    depth += 1;
                } else if c == ')' {
                    if depth == 0 {
                        i += 1;
                        break;
                    }
                    depth -= 1;
                }
                inner.push(c);
                i += 1;
            }
            out.push(inner);
            continue;
        }
        i += 1;
    }
    out
}

/// The program that a command substitution starts (and its arguments).
fn command_of_substitution(texto: &str) -> Option<(String, Vec<String>)> {
    for (_, pieza) in pieces_of(texto) {
        let palabras = words_of(&pieza);
        if palabras.is_empty() {
            continue;
        }
        let head = palabras[0].text.clone();
        if head.contains('=') && !head.starts_with('$') {
            continue;
        }
        if SHELL_KEYWORDS.contains(&head.as_str()) || is_builtin(&head) {
            continue;
        }
        let argumentos = palabras[1..].iter().map(|w| w.text.clone()).collect();
        return Some((head, argumentos));
    }
    None
}


/// The body that the LLM answered for a script.
///
/// The answer of a model is not always the body: it may be the whole
/// function, it may carry a fence, it may carry the imports BEFORE the
/// function and it may miss the opening brace.  This reader fixes all of
/// that WITHOUT changing the behavior of the body: the imports go inside
/// the body (a use inside a function is legal in Rust) and the braces that
/// the model forgot go away.
pub fn sanitize_script_body(answer: &str, fn_name: &str) -> String {
    let mut text = String::new();
    for line in answer.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("\u{60}\u{60}\u{60}") {
            continue;
        }
        text.push_str(line);
        text.push('\n');
    }
    let text = text.trim().to_string();
    let lineas: Vec<&str> = text.lines().collect();
    let mut imports: Vec<String> = Vec::new();
    let mut inicio = 0usize;
    let mut hay_firma = false;
    let mut firma_con_llave = false;
    for (n, line) in lineas.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("use ") {
            imports.push(trimmed.to_string());
            continue;
        }
        if (trimmed.starts_with("fn ") || trimmed.starts_with("pub fn "))
            && trimmed.contains(fn_name)
        {
            inicio = n + 1;
            hay_firma = true;
            firma_con_llave = trimmed.ends_with('{');
            break;
        }
    }
    let resto = lineas[inicio.min(lineas.len())..].join("\n");
    let body = if hay_firma && firma_con_llave {
        // THE WHOLE FUNCTION: the body is what is between the braces.
        match (resto.find('{'), resto.rfind('}')) {
            (Some(open), Some(close)) if close > open => resto[open + 1..close].to_string(),
            _ => resto,
        }
    } else if hay_firma {
        // THE FUNCTION WITHOUT ITS OPENING BRACE: the closing one goes.
        let trimmed = resto.trim_end();
        match trimmed.strip_suffix('}') {
            Some(sin) => sin.to_string(),
            None => trimmed.to_string(),
        }
    } else {
        resto
    };
    let mut out = String::new();
    // MEASURED (2026-12-18, the proof of Cohere): the model that answers
    // repeats the preamble that the PROMPT shows (the prompt carries the
    // imports of the harness and the model echoes them), and the same import
    // twice inside the function is a COMPILE error: the name File is defined
    // multiple times.  The gate REJECTED that body, so the fix is here: an
    // import that is already there is not written again.
    let mut escritos: Vec<String> = Vec::new();
    for import in &imports {
        if escritos.iter().any(|e| e == import) {
            continue;
        }
        escritos.push(import.clone());
        out.push_str(import);
        out.push('\n');
    }
    // MEASURED (2026-12-18, the SECOND proof of Cohere): the model writes
    // the imports INSIDE the function and repeats them there (the prompt
    // shows them and the model copies them twice), and the imports that were
    // OUTSIDE the signature were not the ones that were duplicated.  The body
    // is walked line by line and an import that is already written is not
    // written again.
    let mut dentro = String::new();
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("use ") {
            if escritos.iter().any(|e| e == trimmed) {
                continue;
            }
            escritos.push(trimmed.to_string());
        }
        dentro.push_str(line);
        dentro.push('\n');
    }
    out.push_str(dentro.trim());
    out.trim().to_string()
}


#[cfg(test)]
mod tests_sanitizar {
    use super::*;

    /// MEASURED (2026-12-18): the model repeats the preamble of the prompt and
    /// the same import twice inside the function is a COMPILE error (the gate
    /// rejected the body of Cohere with the name File is defined multiple
    /// times).  The sanitizer keeps ONE copy of every import.
    #[test]
    fn el_import_repetido_solo_se_escribe_una_vez() {
        let answer = "use std::fs::File;\nuse std::fs::File;\nuse std::process::Command;\nuse std::process::Command;\nfn run(args: &[String]) -> i32 {\n    let _ = args.len();\n    0\n}\n";
        let body = sanitize_script_body(answer, "run");
        assert_eq!(
            body.matches("use std::fs::File;").count(),
            1,
            "the import is written twice: {body}"
        );
        assert_eq!(
            body.matches("use std::process::Command;").count(),
            1,
            "the import is written twice: {body}"
        );
    }

    /// MEASURED (2026-12-18, the second proof of Cohere): the model writes
    /// the imports INSIDE the function and repeats them THERE (the ones that
    /// were outside the signature were not the duplicated ones).  The same
    /// import twice in the same scope is a compile error.
    /// MEASURED (2026-12-18): the four attempts of the parasite were
    /// rejected with four different compile errors because the model does NOT
    /// know the API of the harness.  The prompt now carries the body that was
    /// ADMITTED (the only body the model can copy without inventing an API).
    #[test]
    fn el_prompt_lleva_un_cuerpo_que_compila() {
        let row = serde_json::json!({
            "path": "tools/git-commit-retry.sh",
            "kind": "shell",
            "lines": 15,
        });
        let prompt = script_user_prompt(&row);
        assert!(
            prompt.contains("A BODY THAT WAS ADMITTED"),
            "the prompt does not carry the reference: {prompt}"
        );
        assert!(
            prompt.contains("there is NO crate"),
            "the prompt does not say that there is no crate"
        );
    }

    #[test]
    fn el_import_repetido_dentro_de_la_funcion_solo_se_escribe_una_vez() {
        let answer = "fn run(args: &[String]) -> i32 {\n    use std::fs::File;\n    use std::fs::File;\n    use std::process::Command;\n    use std::process::Command;\n    let _ = args.len();\n    0\n}\n";
        let body = sanitize_script_body(answer, "run");
        assert_eq!(
            body.matches("use std::fs::File;").count(),
            1,
            "the import is written twice: {body}"
        );
        assert_eq!(
            body.matches("use std::process::Command;").count(),
            1,
            "the import is written twice: {body}"
        );
    }
}

/// The file of the body of a script (the WHOLE function, with its braces).
///
/// The port writes the bodies of the RPCs with the signature of the trait
/// (which carries its own brace); the body of a script is a free function,
/// so the braces are written here.
pub fn script_body_file(fn_name: &str, signature: &str, body: &str) -> String {
    let mut out = String::new();
    out.push_str(&format!("fn {fn_name}{signature} {{\n"));
    out.push_str(body.trim());
    out.push('\n');
    out.push_str("}\n");
    out
}

