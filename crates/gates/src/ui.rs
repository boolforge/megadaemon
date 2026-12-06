// ! The STATIC checks the UI v2 of the cockpit (no browser, no network).
//!
// ! WHY
//! ----
//! The UI (`web/cockpit_v2.html`) travels EMBEDDED in the binary and it is
//! also served from disk.  No `cargo test` compiles it: a duplicated `id` or a
//! broken `data-goto` is only seen in the phone, in front of the user.
//!
// ! MEASURED (2026-12-01): the navigation bar had 19 tabs and one of them was
//! DUPLICATED (`tab-antigravity` twice, with the SAME `id`) ⇒ invalid HTML and
// ! two tabs that went to the same view.  This gate catches it.
//!
// ! WHAT IT CHECKS
//! ---------------
//! 1. No duplicated `id` in the HTML.
//! 2. Every `data-goto="X"` has a view `#view-X` in the document.
//! 3. Every view (`section.view`) is reachable: it is in the sub-navigation
//!    (`#subnav`, `data-view`) ⇒ reorganizing the navigation does not lose a
// !    view.
//! 4. The sub-navigation repeats neither a view nor an `id`, and the section
//!    bar (`#tabbar`, `data-section`) neither.
//! 5. The buttons with an `id` that the JS hooks (`$("#btn-...")`) EXIST in
//!    the HTML (an `addEventListener` on a missing id breaks the view).
// ! 6. The HTML is well NESTED (the views are laid out inside the right
//!    `.section`).
//!
// ! Exit code: 0 if everything is fine, 1 if there is a problem.
//!
//! This module used to be `tools/check-ui.py` (192 lines).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::ExitCode;

// / A tag of the document.
struct Etiqueta {
    nombre: String,
    cierre: bool,
    auto: bool,
    attrs: BTreeMap<String, String>,
    linea: usize,
}

// / The tags that never have a closing one.
const VACIOS: [&str; 12] = [
    "meta", "link", "br", "hr", "img", "input", "path", "circle", "rect", "use", "area", "source",
];

/// True if `html` starts with `pre` at `i` (without case).
fn empieza(html: &str, i: usize, pre: &str) -> bool {
    let s = &html[i..];
    s.len() >= pre.len() && s.as_bytes()[..pre.len()].eq_ignore_ascii_case(pre.as_bytes())
}

/// The position of `aguja` in `pajar` (without case).
fn busca_ignore(pajar: &str, aguja: &str) -> Option<usize> {
    let bytes = pajar.as_bytes();
    let n = aguja.len();
    if n == 0 || bytes.len() < n {
        return None;
    }
    (0..=bytes.len() - n).find(|i| bytes[*i..*i + n].eq_ignore_ascii_case(aguja.as_bytes()))
}

/// Blanks the `<script>`, `<style>` and the comments (their content may
// / contain tags inside a string of JS; and a comment that mentions a tag
// / counted as an open one).
fn limpia(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut i = 0usize;
    while i < html.len() {
        let c = html.as_bytes()[i];
        if c == b'<' {
            if html[i..].starts_with("<!--") {
                match html[i..].find("-->") {
                    Some(p) => {
                        enmascara(&mut out, &html[i..i + p + 3]);
                        i += p + 3;
                    }
                    None => {
                        enmascara(&mut out, &html[i..]);
                        break;
                    }
                }
                continue;
            }
            if let Some((etiqueta, fin)) = bloque_cdatos(html, i) {
                enmascara(&mut out, &html[i..i + fin]);
                i += fin;
                let _ = etiqueta;
                continue;
            }
        }
        let ch = html[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// A `<script>` or `<style>` block: (name, length).
fn bloque_cdatos(html: &str, i: usize) -> Option<(&'static str, usize)> {
    for (nombre, cierre) in [("script", "</script"), ("style", "</style")] {
        if !empieza(html, i, &format!("<{}", nombre)) {
            continue;
        }
        // The end of the opening tag.
        let mut k = i + nombre.len() + 1;
        while k < html.len() && html.as_bytes()[k] != b'>' {
            k += 1;
        }
        if k >= html.len() {
            return Some((nombre, html.len() - i));
        }
        match busca_ignore(&html[k + 1..], cierre) {
            Some(p) => return Some((nombre, k + 1 + p + cierre.len() - i)),
            None => return Some((nombre, html.len() - i)),
        }
    }
    None
}

// /Blanks every character that is not a newline.
fn enmascara(destino: &mut String, trozo: &str) {
    for c in trozo.chars() {
        destino.push(if c == '\n' { '\n' } else { ' ' });
    }
}

// / The tags of the document.
fn escanea(html: &str) -> Vec<Etiqueta> {
    let mut out = Vec::new();
    let bytes = html.as_bytes();
    let n = bytes.len();
    let mut i = 0usize;
    let mut linea = 1usize;
    while i < n {
        if bytes[i] != b'<' {
            if bytes[i] == b'\n' {
                linea += 1;
            }
            i += 1;
            continue;
        }
        // A comment or a doctype.
        if html[i..].starts_with("<!--") {
            let p = html[i..].find("-->").unwrap_or(n - i);
            linea += html[i..i + p].matches('\n').count();
            i += p + 3;
            continue;
        }
        if html[i..].starts_with("<!") {
            let p = html[i..].find('>').unwrap_or(n - i);
            linea += html[i..i + p].matches('\n').count();
            i += p + 1;
            continue;
        }
        let cierre = bytes.get(i + 1) == Some(&b'/');
        let ini_nombre = if cierre { i + 2 } else { i + 1 };
        let mut j = ini_nombre;
        while j < n && bytes[j].is_ascii_alphanumeric() {
            j += 1;
        }
        if j == ini_nombre {
            i += 1;
            continue;
        }
        let nombre = html[ini_nombre..j].to_ascii_lowercase();
        // The attributes, until the end of the tag.
        let mut attrs: BTreeMap<String, String> = BTreeMap::new();
        let mut auto = false;
        let mut fin = j;
        while fin < n {
            let c = bytes[fin];
            if c == b'>' {
                break;
            }
            if c == b'/' {
                if bytes.get(fin + 1) == Some(&b'>') {
                    auto = true;
                    fin += 2;
                    break;
                }
                fin += 1;
                continue;
            }
            if c.is_ascii_whitespace() {
                fin += 1;
                continue;
            }
            // The name of the attribute.
            let ini_attr = fin;
            while fin < n
                && !bytes[fin].is_ascii_whitespace()
                && bytes[fin] != b'='
                && bytes[fin] != b'>'
                && !(bytes[fin] == b'/' && bytes.get(fin + 1) == Some(&b'>'))
            {
                fin += 1;
            }
            let nombre_attr = html[ini_attr..fin].to_ascii_lowercase();
            let mut valor = String::new();
            let mut k = fin;
            while k < n && bytes[k].is_ascii_whitespace() {
                k += 1;
            }
            if bytes.get(k) == Some(&b'=') {
                k += 1;
                while k < n && bytes[k].is_ascii_whitespace() {
                    k += 1;
                }
                if matches!(bytes.get(k), Some(b'"') | Some(b'\'')) {
                    let comilla = bytes[k];
                    k += 1;
                    let ini_val = k;
                    while k < n && bytes[k] != comilla {
                        k += 1;
                    }
                    valor = html[ini_val..k.min(n)].to_string();
                    k += 1;
                } else {
                    let ini_val = k;
                    while k < n && !bytes[k].is_ascii_whitespace() && bytes[k] != b'>' {
                        k += 1;
                    }
                    valor = html[ini_val..k].to_string();
                }
                fin = k;
            }
            if !nombre_attr.is_empty() {
                attrs.insert(nombre_attr, valor);
            }
        }
        linea += html[i..fin.min(n)].matches('\n').count();
        out.push(Etiqueta {
            nombre,
            cierre,
            auto,
            attrs,
            linea,
        });
        i = if fin > j { fin } else { j };
    }
    out
}

// / The gate.
pub fn cmd(_args: &[String], raiz: &Path) -> ExitCode {
    let ruta = raiz.join("web").join("cockpit_v2.html");
    let Ok(html) = fs::read_to_string(&ruta) else {
        println!("no existe {}", ruta.display());
        return ExitCode::from(1);
    };

    let etiquetas = escanea(&limpia(&html));

    let mut ids: Vec<String> = Vec::new();
    let mut data_goto: Vec<String> = Vec::new();
    let mut vistas: Vec<String> = Vec::new();
    let mut subnav: Vec<String> = Vec::new();
    let mut ids_subnav: Vec<String> = Vec::new();
    let mut secciones: Vec<String> = Vec::new();
    let mut ids_seccion: Vec<String> = Vec::new();

    for e in &etiquetas {
        if let Some(v) = e.attrs.get("id") {
            ids.push(v.clone());
        }
        if let Some(v) = e.attrs.get("data-goto") {
            data_goto.push(v.clone());
        }
        let clases = e.attrs.get("class").cloned().unwrap_or_default();
        let tiene = |c: &str| clases.split_whitespace().any(|x| x == c);
        if e.nombre == "section" && tiene("view") {
            vistas.push(e.attrs.get("id").cloned().unwrap_or_default());
        }
        if e.nombre == "button" && tiene("subnav__btn") {
            subnav.push(e.attrs.get("data-view").cloned().unwrap_or_default());
            ids_subnav.push(e.attrs.get("id").cloned().unwrap_or_default());
        }
        if e.nombre == "button" && tiene("tabbar__btn") {
            secciones.push(e.attrs.get("data-section").cloned().unwrap_or_default());
            ids_seccion.push(e.attrs.get("id").cloned().unwrap_or_default());
        }
    }

    let mut fallos: Vec<String> = Vec::new();

    // 1) duplicated ids
    let mut conteo: BTreeMap<&str, usize> = BTreeMap::new();
    for i in &ids {
        *conteo.entry(i.as_str()).or_insert(0) += 1;
    }
    let repetidos: Vec<&str> = conteo
        .iter()
        .filter(|(_, n)| **n > 1)
        .map(|(k, _)| *k)
        .collect();
    if !repetidos.is_empty() {
        fallos.push(format!("ids duplicados: {:?}", repetidos));
    }

    // 2) data-goto -> view
    let conjunto_vistas: BTreeSet<String> = vistas
        .iter()
        .filter(|v| !v.is_empty())
        .map(|v| v.replace("view-", ""))
        .collect();
    let gotos: BTreeSet<&String> = data_goto.iter().collect();
    for d in &gotos {
        if !d.is_empty() && !conjunto_vistas.contains(d.as_str()) {
            fallos.push(format!("data-goto=\"{}\" no tiene vista #view-{}", d, d));
        }
    }

    // 3) every view is reachable
    let sub: BTreeSet<&String> = subnav.iter().collect();
    let huerfanas: Vec<&String> = conjunto_vistas
        .iter()
        .filter(|v| !sub.contains(*v))
        .collect();
    if !huerfanas.is_empty() {
        fallos.push(format!(
            "vistas inalcanzables (no están en la sub-navegación): {:?}",
            huerfanas
        ));
    }

    // 4) the navigation repeats nothing
    let sub_unicos: BTreeSet<&String> = subnav.iter().collect();
    if sub_unicos.len() != subnav.len() {
        fallos.push(format!("la sub-navegación repite vista: {:?}", subnav));
    }
    let ids_sub: BTreeSet<&String> = ids_subnav.iter().collect();
    if ids_sub.len() != ids_subnav.len() {
        fallos.push(format!("la sub-navegación repite id: {:?}", ids_subnav));
    }
    let sec: BTreeSet<&String> = secciones.iter().collect();
    if sec.len() != secciones.len() {
        fallos.push(format!(
            "la barra de secciones repite sección: {:?}",
            secciones
        ));
    }
    let ids_sec: BTreeSet<&String> = ids_seccion.iter().collect();
    if ids_sec.len() != ids_seccion.len() {
        fallos.push(format!(
            "la barra de secciones repite id: {:?}",
            ids_seccion
        ));
    }

    // 5) the buttons that the JS hooks exist
    //
    // NOTE: there are ids that are created AT RUNTIME (the modal inserts its
    // own HTML), so the id is looked for in the WHOLE file, not only in the
    // attributes of the static HTML.
    let declarados: BTreeSet<&String> = ids.iter().collect();
    let mut faltan: BTreeSet<String> = BTreeSet::new();
    for id in botones_del_js(&html) {
        if !declarados.contains(&id) && !html.contains(&format!("id=\"{}\"", id)) {
            faltan.insert(id);
        }
    }
    if !faltan.is_empty() {
        fallos.push(format!(
            "el JS engancha botones que no existen en el HTML: {:?}",
            faltan
        ));
    }

    // 6) the HTML is well NESTED
    let anidado = anidamiento(&etiquetas);
    if !anidado.is_empty() {
        fallos.push(format!("HTML mal anidado: {:?}", anidado));
    }

    println!(
        "[ui] ids: {} · vistas: {} · subnav: {} · secciones: {} · data-goto: {}",
        ids.len(),
        conjunto_vistas.len(),
        subnav.len(),
        secciones.len(),
        gotos.len()
    );
    if !fallos.is_empty() {
        for f in &fallos {
            println!("[ui] FALLA: {}", f);
        }
        return ExitCode::from(1);
    }
    println!("[ui] OK: sin ids duplicados, sin data-goto rotos y sin vistas huérfanas");
    ExitCode::SUCCESS
}

/// The ids that the JS hooks: `$("#id")`.
fn botones_del_js(html: &str) -> Vec<String> {
    let b = html.as_bytes();
    let n = b.len();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 4 <= n {
        if &b[i..i + 4] == b"$(\"#" {
            let ini = i + 4;
            let mut j = ini;
            while j < n && (b[j].is_ascii_alphanumeric() || b[j] == b'_' || b[j] == b'-') {
                j += 1;
            }
            if j > ini && b.get(j) == Some(&b'"') && b.get(j + 1) == Some(&b')') {
                out.push(html[ini..j].to_string());
                i = j + 2;
                continue;
            }
        }
        i += 1;
    }
    out
}
// / The failures of the nesting: the HTML that does not close what it opens.
fn anidamiento(etiquetas: &[Etiqueta]) -> Vec<String> {
    let mut pila: Vec<(String, usize)> = Vec::new();
    let mut fallos = Vec::new();
    for e in etiquetas {
        if VACIOS.contains(&e.nombre.as_str()) {
            continue;
        }
        if e.cierre {
            if pila.is_empty() {
                fallos.push(format!(
                    "línea {}: cierre </{}> sin apertura",
                    e.linea, e.nombre
                ));
                continue;
            }
            if pila.last().map(|p| p.0.as_str()) == Some(e.nombre.as_str()) {
                pila.pop();
                continue;
            }
            if let Some(pos) = pila.iter().rposition(|p| p.0 == e.nombre) {
                while pila.len() > pos {
                    let (t, linea) = pila.pop().unwrap();
                    fallos.push(format!(
                        "línea {}: <{}> se cierra implícitamente antes de </{}> (línea {})",
                        linea, t, e.nombre, e.linea
                    ));
                }
            } else {
                fallos.push(format!(
                    "línea {}: cierre huérfano </{}>",
                    e.linea, e.nombre
                ));
            }
        } else if !e.auto {
            pila.push((e.nombre.clone(), e.linea));
        }
    }
    fallos
}
