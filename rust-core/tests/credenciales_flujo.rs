//! The Drive/GitHub credential flow from the web: pure helpers and
//! UI consistency with the control plane.
//!
//! POR QUÉ ESTE TEST VIVE EN `tests/` Y NO EN `src/credenciales.rs`:
//! the compilation of the *lib test* of this crate (all dependencies + the
//! harness) asks for more than 3 GiB of RAM.  MEASURED (2026-12-01) in a container
//! de 3.088.007.744 B: `cargo test --lib` muere con SIGKILL (OOM killer)
//! before generating a single test.  An integration test links the rlib now
//! compiled and consumes a fraction of that, so the same coverage is
//! can run on a laptop or in a small container.  The IC (with RAM
//! de sobra) corre las dos batteries: el `cargo test --lib` del workflow y
//! este binario.

use std::fs;
use std::path::Path;

use megadaemon_core::credenciales::{
    candidatas_redirect_uri, elegir_redirect_uri, extraer_codigo, percent_decode,
    variantes_redirect_uri, REDIRECT_URIS,
};

/// UI v2 HTML path (relative to the crate).
fn ui_path() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("web")
        .join("cockpit_v2.html")
}

/// UI v2 text (embedded in the binary as a backup).
const UI_FALLBACK: &str = include_str!("../../web/cockpit_v2.html");

fn ui_source() -> String {
    fs::read_to_string(ui_path()).unwrap_or_else(|_| UI_FALLBACK.to_string())
}

/// Extrae los paths literales que la UI pide con `fetch("...")`.
fn ui_fetch_paths(html: &str) -> Vec<String> {
    let mut out = vec![];
    let mut rest = html;
    while let Some(pos) = rest.find("fetch(") {
        let after = &rest[pos + "fetch(".len()..];
        let after = after.trim_start();
        if let Some(stripped) = after.strip_prefix('"') {
            if let Some(end) = stripped.find('"') {
                let raw = &stripped[..end];
                out.push(raw.split('?').next().unwrap_or(raw).to_string());
            }
        }
        rest = after;
    }
    out
}

#[test]
fn el_codigo_se_extrae_del_codigo_pelado_y_de_la_url() {
    // 1) el código pelado
    let (code, redirect, state) = extraer_codigo("  4/0Ab_c-d  ");
    assert_eq!(code, "4/0Ab_c-d");
    assert_eq!(redirect, "", "un código pelado no deduce redirect_uri");
    assert_eq!(state, "", "a bare code carries no state");

    // 2) the entire URL that Google redirected to.
    // MEASURED (2026-12-01): the browser ENCODES the code bar
    //    (`%2F`) ⇒ sin decodificar, el canje falla con `invalid_grant`
    // even if the code is good.
    let (code, redirect, state) =
        extraer_codigo("http://localhost:8080/?code=4%2F0Ab_c-d&scope=drive&state=x");
    assert_eq!(code, "4/0Ab_c-d", "el %2F del código debe decodificarse");
    // MEASURED (2026-12-07): the OAuth flow returns the `state` with the
    // code (it is the anti-CSRF token of the exchange), so the extraction
    // returns it as the third value.
    assert_eq!(state, "x", "the OAuth state comes back with the code");
    // The base is the URL as the browser displayed it (with the final slash):
    // That is why the exchange tests the variants with and without it.
    assert_eq!(redirect, "http://localhost:8080/");
    assert_eq!(
        variantes_redirect_uri(&redirect),
        vec!["http://localhost:8080/", "http://localhost:8080"]
    );

    // 3) vacío
    assert_eq!(
        extraer_codigo("   "),
        (String::new(), String::new(), String::new())
    );
}

#[test]
fn percent_decoding_minimo() {
    assert_eq!(percent_decode("a+b"), "a b");
    assert_eq!(percent_decode("a%20b"), "a b");
    assert_eq!(percent_decode("a%2Fb"), "a/b");
    // Un % mal formado se deja tal cual (no se pierde información).
    assert_eq!(percent_decode("a%zzb"), "a%zzb");
}

#[test]
fn el_redirect_uri_preferido_solo_si_esta_en_la_lista() {
    assert_eq!(
        elegir_redirect_uri("http://localhost:8080"),
        "http://localhost:8080"
    );
    // Uno inventado NO vale: se cae al primero de la lista.
    assert_eq!(elegir_redirect_uri("http://inventado"), REDIRECT_URIS[0]);
    assert_eq!(elegir_redirect_uri(""), REDIRECT_URIS[0]);
}

#[test]
fn el_redirect_uri_se_prueba_con_y_sin_barra_final() {
    // MEASURED (2026-12-01): Google redirige a `http://localhost:8080/?code=…`
    // aunque lo autorizado sea `http://localhost:8080` ⇒ sin las variantes,
    // el canje devuelve `redirect_uri_mismatch`.
    assert_eq!(
        variantes_redirect_uri("http://localhost:8080/"),
        vec!["http://localhost:8080/", "http://localhost:8080"]
    );
    assert_eq!(
        variantes_redirect_uri("http://localhost:8080"),
        vec!["http://localhost:8080", "http://localhost:8080/"]
    );
    assert_eq!(
        variantes_redirect_uri("http://localhost"),
        vec!["http://localhost", "http://localhost/"]
    );
    assert!(variantes_redirect_uri("   ").is_empty());
}

#[test]
fn las_candidatas_priorizan_la_url_pegada() {
    // Lo pegado manda (es lo que Google usó de verdad).
    let c = candidatas_redirect_uri("http://localhost:8080/", "http://localhost:3000");
    assert_eq!(c[0], "http://localhost:8080/");
    assert_eq!(c[1], "http://localhost:8080");
    assert!(c.contains(&"http://localhost:3000".to_string()));
    // Without URL pasted, the chosen one is first.
    let c = candidatas_redirect_uri("", "http://localhost:3000");
    assert_eq!(c[0], "http://localhost:3000");
    // Without anything: the first on the list.
    let c = candidatas_redirect_uri("", "");
    assert_eq!(c, vec!["http://localhost"]);
}

#[test]
fn la_ui_llama_a_las_tres_rutas_del_plano_de_control() {
    let html = ui_source();
    let pedidas = ui_fetch_paths(&html);
    // MEASURED (2026-12-04): since the API unification the UI calls the
    // CANONICAL path (`/api/v2/...`); the legacy one still works as an alias.
    for r in ["/api/credenciales", "/api/mantenimiento", "/api/rescate"] {
        let canonica = format!("/api/v2{}", &r["/api".len()..]);
        assert!(
            pedidas.iter().any(|p| p == r || *p == canonica),
            "la UI no llama a {} (ni a su canonica {}): el plano de control del movil no se puede usar desde el navegador",
            r,
            canonica
        );
    }
}

#[test]
fn la_ui_pide_el_codigo_y_el_redirect_uri() {
    let html = ui_source();
    // The code (or the entire URL) is pasted into a field and redeemed.
    assert!(
        html.contains("drive_codigo"),
        "la UI no canjea el código de Drive"
    );
    // MEASURED (2026-12-01): el `redirect_uri` tiene que poder elegirse
    // (Google requires that it EXACTLY match an authorized one.)
    assert!(
        html.contains("drive-redirect"),
        "la UI no ofrece elegir el redirect_uri"
    );
    assert!(
        html.contains("drive_autorizar"),
        "la UI no pide la URL de autorización"
    );
}
