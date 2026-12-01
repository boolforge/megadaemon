//! Coherencia UI ↔ API v2 + helpers puros del panel de operaciones (v14).
//!
//! POR QUÉ ESTE TEST VIVE EN `tests/` Y NO EN `src/webui.rs`:
//! la compilación del *lib test* de este crate (todas las dependencias + el
//! harness de test) pide más de 3 GiB de RAM.  MEDIDO (2026-12-01) en un
//! contenedor de 3.088.007.744 B: `cargo test --lib` muere con SIGKILL
//! (OOM killer) antes de generar un solo test.  Un test de integración
//! enlaza la rlib ya compilada y consume una fracción de eso, así que la
//! misma cobertura se puede ejecutar en un portátil o en un contenedor
//! pequeño.  El CI (con RAM de sobra) corre las dos batteries: el
//! `cargo test --lib` del workflow y este binario.
//!
//! Lo que se comprueba aquí (mismas reglas que los tests unitarios):
//!   1. Toda ruta de `api_v2_routes()` se pide desde la UI con `fetch("…")`.
//!   2. La UI no pide rutas v2 que la tabla no conoce.
//!   3. Los helpers puros de `ops` (extracción de código, redirect_uri,
//!      URL de autorización, candidatos de GitHub, `hosts.yml`, credencial)
//!      se comportan como espera el panel.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use megadaemon_core::ops::{
    elegir_redirect_uri, extraer_codigo, huella16, percent_decode, token_de_hosts_yml,
    url_autorizacion, urlencode, variantes_redirect_uri, REDIRECT_URIS,
};
use megadaemon_core::webui::api_v2_routes;

/// Ruta del HTML de la UI v2 (relativo al crate).
fn ui_path() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("web")
        .join("cockpit_v2.html")
}

/// Texto de la UI v2 (embebido en el binario como respaldo).
const UI_FALLBACK: &str = include_str!("../../web/cockpit_v2.html");

fn ui_source() -> String {
    fs::read_to_string(ui_path()).unwrap_or_else(|_| UI_FALLBACK.to_string())
}

/// Extrae los paths literales que la UI pide con `fetch("...")`.
/// Se ignora el query string: `fetch("/api/v2/share/get?path=…")` llama a
/// `/api/v2/share/get` con parámetros.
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

/// Extrae todos los literales `"/api/…"` de la UI.
fn ui_api_literals(html: &str) -> Vec<String> {
    let mut out = vec![];
    let mut rest = html;
    while let Some(pos) = rest.find("\"/api/") {
        let after = &rest[pos + 1..];
        if let Some(end) = after.find('"') {
            let raw = &after[..end];
            if !raw.ends_with('/') {
                out.push(raw.split('?').next().unwrap_or(raw).to_string());
            }
            rest = &after[end..];
        } else {
            break;
        }
    }
    out
}

#[test]
fn cada_ruta_de_la_api_v2_se_pide_desde_la_ui() {
    let html = ui_source();
    let asked = ui_fetch_paths(&html);
    assert!(
        !asked.is_empty(),
        "la UI v2 no tiene ninguna llamada fetch(\"...\") literal"
    );
    for (m, p) in api_v2_routes() {
        assert!(
            asked.iter().any(|a| a == p),
            "la UI v2 no llama a {} {} (la ruta existe en la API pero nadie la usa)",
            m,
            p
        );
    }
}

#[test]
fn la_ui_no_llama_a_rutas_v2_inexistentes() {
    let html = ui_source();
    let v2: HashSet<String> = api_v2_routes()
        .into_iter()
        .map(|(_, p)| p.to_string())
        .collect();
    for literal in ui_api_literals(&html) {
        if !literal.starts_with("/api/v2/") {
            continue; // las rutas v1 las valida el test unitario de `webui.rs`
        }
        assert!(
            v2.contains(&literal),
            "la UI v2 pide {} pero esa ruta no existe en api_v2_routes()",
            literal
        );
    }
}

#[test]
fn el_panel_de_operaciones_esta_registrado() {
    let rutas: HashSet<String> = api_v2_routes()
        .into_iter()
        .map(|(_, p)| p.to_string())
        .collect();
    for r in [
        "/api/v2/ops",
        "/api/v2/ops/drive/autorizar",
        "/api/v2/ops/drive/renovar",
        "/api/v2/ops/github",
        "/api/v2/ops/github/token",
        "/api/v2/ops/canal",
    ] {
        assert!(rutas.contains(r), "falta la ruta {} en api_v2_routes()", r);
    }
}

#[test]
fn la_ui_tiene_la_vista_de_operaciones() {
    let html = ui_source();
    assert!(
        html.contains("view-operaciones"),
        "la UI no tiene la vista de operaciones"
    );
    assert!(
        html.contains("ops/drive/renovar"),
        "la UI no llama a la renovación de Drive"
    );
    assert!(
        html.contains("ops/github/token"),
        "la UI no llama al guardado del token de GitHub"
    );
    assert!(
        html.contains("ops/canal"),
        "la UI no llama a la publicación del canal"
    );
}

#[test]
fn el_codigo_de_autorizacion_se_extrae_de_ambas_formas() {
    // 1) el código pelado
    let (code, redirect) = extraer_codigo("  4/0Ab_c-d  ");
    assert_eq!(code, "4/0Ab_c-d");
    assert_eq!(redirect, "", "un código pelado no deduce redirect_uri");

    // 2) la URL entera a la que redirigió Google
    let (code, redirect) =
        extraer_codigo("http://localhost:8080/?code=4%2F0Ab_c-d&scope=drive&state=megadaemon");
    assert_eq!(code, "4/0Ab_c-d", "el %2F del código debe decodificarse");
    // MEDIDO (2026-12-01): la URL pegada trae la barra final que pone el
    // navegador ⇒ el canje tiene que probar las DOS variantes.
    assert_eq!(redirect, "http://localhost:8080/");
    assert_eq!(
        variantes_redirect_uri(&redirect),
        vec!["http://localhost:8080/", "http://localhost:8080"]
    );

    // 3) vacío
    assert_eq!(extraer_codigo("   "), (String::new(), String::new()));
}

#[test]
fn el_redirect_uri_siempre_es_uno_de_la_lista() {
    assert_eq!(
        elegir_redirect_uri("http://localhost:8080"),
        "http://localhost:8080"
    );
    // Uno inventado NO vale: se cae al primero de la lista.
    assert_eq!(
        elegir_redirect_uri("http://ejemplo.inventado"),
        REDIRECT_URIS[0]
    );
    assert_eq!(elegir_redirect_uri(""), REDIRECT_URIS[0]);
}

#[test]
fn la_url_de_autorizacion_lleva_lo_que_hace_falta() {
    let url = url_autorizacion(
        "client-id.apps.googleusercontent.com",
        "http://localhost:8080",
    );
    assert!(url.starts_with("https://accounts.google.com/o/oauth2/auth?"));
    assert!(url.contains("client_id=client-id.apps.googleusercontent.com"));
    assert!(url.contains("response_type=code"));
    assert!(
        url.contains("access_type=offline"),
        "sin refresh_token no hay token nuevo"
    );
    assert!(url.contains("prompt=consent"));
    assert!(url.contains("redirect_uri=http%3A%2F%2Flocalhost%3A8080"));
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
fn urlencoding_de_formulario() {
    assert_eq!(urlencode("abc-_.~"), "abc-_.~");
    assert_eq!(urlencode("a b"), "a%20b");
    assert_eq!(urlencode("a/b"), "a%2Fb");
}

#[test]
fn la_huella_es_estable_y_no_revela_el_secreto() {
    let a = huella16(b"secreto");
    let b = huella16(b"secreto");
    assert_eq!(a, b, "la huella debe ser estable");
    assert_eq!(a.len(), 16);
    assert_ne!(a, huella16(b"otro"));
    assert!(
        !a.contains("secreto"),
        "la huella no puede contener el secreto"
    );
}

#[test]
fn el_token_de_gh_se_saca_del_hosts_yml() {
    let txt = "github.com:\n    oauth_token: ghp_ABC123\n    user: jefe\n";
    assert_eq!(token_de_hosts_yml(txt).as_deref(), Some("ghp_ABC123"));
    assert_eq!(token_de_hosts_yml("sin token aqui\n"), None);
}

#[test]
fn la_credencial_incompleta_no_sirve() {
    let dir = std::env::temp_dir().join(format!("md-ops-test-{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let ruta = dir.join("credencial.json");
    let completa = r#"{"client_id":"a","client_secret":"b","refresh_token":"c"}"#;
    fs::write(&ruta, completa).expect("credencial");
    assert!(
        megadaemon_core::ops::credencial_utilizable(&ruta),
        "una credencial completa debe servir"
    );
    fs::write(&ruta, r#"{"client_id":"a"}"#).expect("credencial incompleta");
    assert!(
        !megadaemon_core::ops::credencial_utilizable(&ruta),
        "una credencial sin refresh_token no debe servir"
    );
    let _ = fs::remove_dir_all(&dir);
}
