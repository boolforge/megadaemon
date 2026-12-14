// ! The language gate of the UI, in Rust.
//!
// ! WHY HERE (and not in Python)
//! ----------------------------
//! The gate used to be `tools/check-textos-ui.py` (169 lines of Python).  The
// ! boss asked for the rewrite in Rust ("Rewrite? Yes, in Rust") and the
// ! ratchet of Python says the same: the Python may only shrink.  This crate
// ! has NO dependencies and builds in seconds, so the gate is even FASTER than
// ! the script was.
//!
// ! WHAT IT CHECKS
//! --------------
// ! 1. **HTML** (blocks): the visible text of the three cockpit files (text
//!    nodes outside `<script>`, `<style>` and comments) may not be Spanish
//!    prose.
//! 2. **Rust** (blocks): in `rust-core/src`, the values of the keys the UI
//!    renders (`motivo`, `hint`, `detail`, `reason`, `nota`, `description`,
//!    `policy`, `exchange`, `texto`, `mensaje`, `error`, `label`,
//!    `etiqueta`) may not be Spanish prose either.  The migration finished
//!    (264 -> 0) and the gate blocks so it cannot come back.
//!
// ! WHAT IT DELIBERATELY DOES NOT COUNT
//! -----------------------------------
//! Machine values (`aplicado`, `fallo`, `in situ`, tool names, action names,
// ! paths, snake_case codes), source comments (a separate batch) and test
// ! data.
//!
//! A gate that always passes is a broken gate: `--self-test` proves the
// ! detector still finds Spanish and still leaves English alone.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

// / The cockpit files whose visible text the boss reads.
pub const HTML: &[&str] = &[
    "web/cockpit_v2.html",
    "web/cockpit_antigravity.html",
    "web/cockpit_template.html",
];

// / The keys whose values ​​the UI renders (and that therefore must be English).
pub const CLAVES_RUST: &[&str] = &[
    "motivo", "hint", "detail", "reason", "nota", "description", "policy",
    "exchange", "texto", "mensaje", "error", "label", "etiqueta",
    // MEASURED (2026-12-03): the "summary" key (the agent's output, the
    // what the boss sees in the job queue) was still in Spanish and the gate
    // I didn't watch it: a gate that doesn't look at what it reads is a broken gate.
    "summary",
];

// / Words that give Spanish prose away.
///
// / NOTE: "no" and "error" are NOT here: they are English words ("no data",
// / "unknown error") and would be false positives.
///
// / MEASURED 2026-12-01: the list is split into two.  The WEAK ones are ALSO
// / machine values ​​of this codebase (the node "movil", the actions "todo",
// / "save", "check", "search", "view", "when"): an English text
// / that mentions them ("In accion=salud or todo:") is NOT Spanish prose.
// / One weak word is not enough to condemn a text; two are.
const PALABRAS: &[&str] = &[
    "el", "la", "los", "las", "un", "una", "unos", "unas", "del", "que",
    "para", "con", "por", "sin", "sobre", "está", "están", "más", "como",
    "pero", "sólo", "esto", "esta", "este", "ya", "todos", "todas", "hay",
    "ser", "puede", "pueden", "debe", "deben", "usa", "usar", "guarda",
    "verifica", "credencial", "fichero", "archivo", "móvil", "botón",
    "pantalla", "cargar", "volver", "salir", "cerrar", "abrir", "añadir",
    "añade", "rescate", "sigue", "vuelve", "queda", "deja", "falta",
    "revisa", "pide", "tienes", "tenemos", "nada", "otro", "otra", "mismo",
    "misma",
];

// / The weak words (counted separately).
const DEBILES: &[&str] = &[
    "todo", "toda", "movil", "guardar", "comprobar", "buscar", "vista",
    "cuando",
];

// / Machine values ​​and keys: NOT prose.
const MAQUINA: &[&str] = &[
    "aplicado", "aplicado_ahora", "omitido", "fallo", "aplazado", "falso",
    "in situ", "ninguno", "ok", "activo", "inactivo", "sin_verificar",
    "vivo", "parado", "montado", "ilegible", "aplicar", "plan", "restore",
    "pieza", "modo", "knobs", "config", "verificar", "importar", "renovar",
    "rescate", "confirmar", "reconciliar", "publicar", "estado", "motivo",
    "error", "detalle", "hint", "reason", "nota", "description", "policy",
    "exchange", "texto", "mensaje", "accion", "cuerpo", "destino", "tool",
    "args", "id", "tipo", "nodo", "carta", "cartas", "orden", "respuesta",
    "accion_desconocida",
];

// / A text that looks like a machine value (not prose).
fn es_codigo(t: &str) -> bool {
    !t.is_empty()
        && t.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "_./:@%+=?&#-".contains(c))
}

// / The words of a text (lowercase, accents kept).
fn palabras(t: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in t.chars() {
        // The underscore is a word char (as in the regex \b): "sin_project_id"
        // is a machine value, not the Spanish word "sin".
        if ch.is_alphanumeric() || ch == '_' {
            cur.extend(ch.to_lowercase());
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

// / Does this text look like Spanish prose?
pub fn prosa(texto: &str) -> bool {
    let t = texto.trim();
    if t.chars().count() < 3 || MAQUINA.contains(&t) {
        return false;
    }
    if es_codigo(t) {
        return false;
    }
    if t.chars().any(|c| "áéíóúñÁÉÍÓÚÑ¡¿".contains(c)) {
        return true;
    }
    let ws = palabras(t);
    if ws.iter().any(|w| PALABRAS.contains(&w.as_str())) {
        return true;
    }
    // One weak word (a machine value that is also a Spanish word) is not
    // enough: two are.  But if the text carries a LIST of machine values
    // ("status | mobile | save"), the weak words are values, not prose.
    if t.contains('|') {
        return false;
    }
    ws.iter()
        .filter(|w| DEBILES.contains(&w.as_str()))
        .count()
        >= 2
}

/// Truncates a string to at most `max_chars` Unicode scalar values without
/// ever slicing mid-character.
fn trunc_utf8(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max_chars).collect();
    out.push('…');
    out
}

/// Case-insensitive ASCII substring search returning the byte offset.
fn find_ascii_ci(haystack: &str, needle: &str) -> Option<usize> {
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    if nb.is_empty() || hb.len() < nb.len() {
        return None;
    }
    (0..=hb.len() - nb.len()).find(|&i| hb[i..i + nb.len()].eq_ignore_ascii_case(nb))
}

/// Removes HTML comments and `<script>`/`<style>` blocks (case-insensitive).
fn limpia_html(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut resto = html;
    loop {
        let mut corte: Option<(usize, &str)> = None;
        for marca in ["<!--", "<script", "<style"] {
            if let Some(i) = find_ascii_ci(resto, marca) {
                if corte.map(|(j, _)| i < j).unwrap_or(true) {
                    corte = Some((i, marca));
                }
            }
        }
        let Some((i, marca)) = corte else { break };
        out.push_str(&resto[..i]);
        let fin = if marca == "<!--" {
            resto[i..]
                .find("-->")
                .map(|k| i + k + 3)
                .unwrap_or(resto.len())
        } else {
            let tag = if marca == "<script" {
                "</script>"
            } else {
                "</style>"
            };
            match find_ascii_ci(&resto[i..], tag) {
                Some(k) => i + k + tag.len(),
                None => resto.len(),
            }
        };
        resto = &resto[fin..];
    }
    out.push_str(resto);
    out
}

// / The text nodes the boss reads (outside script, style and comments).
pub fn texto_visible(html: &str) -> Vec<String> {
    let limpio = limpia_html(html);
    let mut out = Vec::new();
    let b: Vec<char> = limpio.chars().collect();
    let mut i = 0usize;
    while i < b.len() {
        if b[i] == '>' {
            let ini = i + 1;
            let mut j = ini;
            while j < b.len() && b[j] != '<' {
                j += 1;
            }
            let t: String = b[ini..j].iter().collect();
            let t = t.trim();
            if !t.is_empty() {
                out.push(t.to_string());
            }
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

// / The values ​​of the UI keys found in a Rust source.
pub fn valores_rust(txt: &str) -> Vec<(String, String)> {
    let b: Vec<char> = txt.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < b.len() {
        if b[i] != '"' {
            i += 1;
            continue;
        }
        let ini = i + 1;
        let mut j = ini;
        while j < b.len() && b[j] != '"' && b[j] != '\n' {
            j += 1;
        }
        if j >= b.len() || b[j] != '"' {
            i += 1;
            continue;
        }
        let clave: String = b[ini..j].iter().collect();
        if !CLAVES_RUST.contains(&clave.as_str()) {
            i = j + 1;
            continue;
        }
        let mut k = j + 1;
        while k < b.len() && b[k].is_whitespace() {
            k += 1;
        }
        if k >= b.len() || b[k] != ':' {
            i = j + 1;
            continue;
        }
        k += 1;
        while k < b.len() && b[k].is_whitespace() {
            k += 1;
        }
        if k >= b.len() || b[k] != '"' {
            i = j + 1;
            continue;
        }
        let mut v = String::new();
        let mut m = k + 1;
        let mut cerrado = false;
        while m < b.len() {
            if b[m] == '\\' && m + 1 < b.len() {
                v.push(b[m]);
                v.push(b[m + 1]);
                m += 2;
                continue;
            }
            if b[m] == '"' {
                cerrado = true;
                break;
            }
            v.push(b[m]);
            m += 1;
        }
        if cerrado {
            out.push((clave, v));
            i = m + 1;
        } else {
            i = m;
        }
    }
    out
}

// / Every .rs file under dir.
fn ficheros_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entradas) = fs::read_dir(dir) else { return };
    for e in entradas.flatten() {
        let p = e.path();
        if p.is_dir() {
            ficheros_rs(&p, out);
        } else if p.extension().and_then(|x| x.to_str()) == Some("rs") {
            out.push(p);
        }
    }
}

// / The self-test: the detector must have teeth.
fn self_test() -> ExitCode {
    let casos: &[(&str, bool)] = &[
        ("el brillo por defecto NO se aplica solo", true),
        ("Guardar las credenciales", true),
        ("NO VERIFICADO en este firmware", true),
        ("the default brightness is not applied on its own", false),
        ("Save the credentials", false),
        ("NOT VERIFIED on this firmware", false),
    ];
    let fallos: Vec<&(&str, bool)> = casos.iter().filter(|(t, d)| prosa(t) != *d).collect();
    if !fallos.is_empty() {
        println!("EL GATE DE IDIOMA NO DETECTA (o DETECTA DE MAS):");
        for (t, d) in fallos {
            println!("  - {:?}: esperado {}, obtenido {}", t, d, prosa(t));
        }
        return ExitCode::from(1);
    }
    println!("[ui] self-test OK: the detector finds Spanish and leaves English alone");
    ExitCode::SUCCESS
}

// / Runs the gate.  The --informa mode never blocks (it only reports).
pub fn cmd(args: &[String], raiz: &Path) -> ExitCode {
    let informa = args.iter().any(|a| a == "--informa");
    let mut ficheros: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--fichero" && i + 1 < args.len() {
            ficheros.push(args[i + 1].clone());
            i += 2;
        } else {
            i += 1;
        }
    }
    let htmls = if ficheros.is_empty() {
        HTML.iter().map(|s| s.to_string()).collect::<Vec<_>>()
    } else {
        ficheros
    };

    let mut errores: Vec<String> = Vec::new();
    for nombre in &htmls {
        let p = raiz.join(nombre);
        if !p.exists() {
            errores.push(format!("{}: no existe", nombre));
            continue;
        }
        let txt = fs::read_to_string(&p).unwrap_or_default();
        for t in texto_visible(&txt) {
            if prosa(&t) {
                errores.push(format!("{}: {:?}", nombre, trunc_utf8(&t, 120)));
            }
        }
    }
    if informa && !errores.is_empty() {
        println!("[ui] HTML con prosa en espanol:");
        for e in &errores {
            println!("  - {}", e);
        }
    }
    if !informa {
        if !errores.is_empty() {
            println!("LA UI TIENE PROSA EN ESPANOL:");
            for e in &errores {
                println!("  - {}", e);
            }
            return ExitCode::from(1);
        }
        println!(
            "[ui] OK: the {} cockpit files have no Spanish prose",
            htmls.len()
        );
    }

    let mut total = 0usize;
    let mut ficheros_malos = 0usize;
    let mut detalle: Vec<(String, String, String)> = Vec::new();
    let mut rs = Vec::new();
    ficheros_rs(&raiz.join("rust-core").join("src"), &mut rs);
    rs.sort();
    for p in &rs {
        let Ok(txt) = fs::read_to_string(p) else { continue };
        let malos: Vec<(String, String)> = valores_rust(&txt)
            .into_iter()
            .filter(|(_, v)| prosa(v))
            .collect();
        if malos.is_empty() {
            continue;
        }
        ficheros_malos += 1;
        total += malos.len();
        let rel = p.strip_prefix(raiz).unwrap_or(p).to_string_lossy().to_string();
        for (k, v) in &malos {
            detalle.push((rel.clone(), k.clone(), v.clone()));
        }
        println!("  {:4}  {}", malos.len(), rel);
    }
    println!(
        "[ui] Rust: {} visible texts still in Spanish, in {} files",
        total, ficheros_malos
    );
    if total > 0 && !informa {
        println!("LA UI TIENE TEXTOS VISIBLES EN ESPANOL:");
        for (rel, k, v) in &detalle {
            println!("  - {} [{}] {:?}", rel, k, trunc_utf8(v, 120));
        }
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

// / Entry point of the subcommand.
pub fn main(args: &[String], raiz: &Path) -> ExitCode {
    if args.iter().any(|a| a == "--self-test") {
        return self_test();
    }
    cmd(args, raiz)
}
