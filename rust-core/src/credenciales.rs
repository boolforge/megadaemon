//! `credenciales` — las credenciales del nodo **desde la web**.
//!
//! POR QUÉ EXISTE (petición del jefe, 2026-12-01)
//! -------------------------------------------------
//! *"Que todo esto se pueda hacer por web ui… poder configurar por web el
//! Google Drive, el GitHub, etc."*
//!
//! MEDIDO: el plano de control del móvil (`/api/mantenimiento`) ya existía
//! desde el 2026-11-30 con sus diez acciones, pero la **Web UI no lo
//! usaba en absoluto** (cero referencias a `/api/mantenimiento` en
//! `web/cockpit_v2.html`).  Y las credenciales no se podían tocar por
//! ningún lado: el `refresh_token` de Drive estaba REVOCADO
//! (`invalid_grant`) y había que ir al móvil, pegar un `code` en una
//! ventana de `sh` y escribir un PAT de GitHub a mano.
//!
//! REGLAS DE ORO
//! -------------
//! * **El secreto NUNCA se imprime**: sólo su `sha16`.
//! * **Se verifica ANTES de escribir**: un token que no vale no se planta
//!   (el fichero bueno se conserva intacto).
//! * **Escritura atómica**: fichero nuevo + `rename`, `0600`, con copia
//!   `.bak` (MEDIDO 2026-12-01: la respuesta de Google traía un
//!   `refresh_token` NUEVO y el script lo tiraba ⇒ el fichero se quedaba
//!   con un token muerto).
//! * El flujo de Drive es el de **código de autorización con PKCE**: el
//!   cliente OAuth de Google es de tipo WEB, así que el *device code*
//!   (RFC 8628) NO vale para él (MEDIDO 2026-11-30).
//! * **El estado es BARATO**: `estado()` no toca la red (MEDIDO: el móvil
//!   va con load1=21 y la red va justa; refrescar el token contra Google
//!   en cada pintado de la UI sería criminal).  La comprobación contra la
//!   API real es una **acción explícita** (`verificar`), y su resultado se
//!   guarda para que la UI siga siendo honesta sin volver a llamar.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// El ámbito de Drive que necesita el daemon (subir telemetría, informes y
/// copias de seguridad).
const SCOPES: &[&str] = &["https://www.googleapis.com/auth/drive"];
const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/auth";
const REDIRECT_URL: &str = "http://localhost";
/// Los `redirect_uri` que se ofrecen en la UI.
///
/// MEDIDO (2026-12-01): el `redirect_uri` tiene que estar **exactamente**
/// como está en la consola de Google Cloud (puerto incluido) o Google
/// responde `redirect_uri_mismatch`.  Con uno fijo, el flujo sólo funciona
/// si el jefe autorizó justo ése ⇒ se ofrecen varios y, además, se puede
/// **deducir del código pegado** (la URL a la que redirigió Google).
pub const REDIRECT_URIS: &[&str] = &[
    "http://localhost",
    "http://localhost:8080",
    "http://localhost:3000",
    "http://127.0.0.1:8765",
    "http://127.0.0.1",
];
/// Extrae el `code` (y el `redirect_uri`) de lo que el jefe pegará.
///
/// Acepta las DOS formas que se ven en la práctica:
///   * el código pelado (`4/0Ab_c-d…`);
///   * la URL entera a la que redirigió Google
///     (`http://localhost:8080/?code=4%2F0Ab_c-d…&scope=…`).
///
/// MEDIDO (2026-12-01): el navegador **codifica** la barra del código
/// (`%2F`), así que el código pegado hay que **decodificarlo**; sin eso el
/// canje falla con `invalid_grant` aunque el código sea bueno.  Y la base de
/// la URL es el `redirect_uri` REAL que usó Google ⇒ no hay que adivinarlo.
pub fn extraer_codigo(pegado: &str) -> (String, String) {
    let p = pegado.trim();
    if p.is_empty() {
        return (String::new(), String::new());
    }
    if !p.starts_with("http://") && !p.starts_with("https://") {
        return (p.to_string(), String::new());
    }
    let (base, query) = match p.split_once('?') {
        Some((b, q)) => (b.to_string(), q.to_string()),
        None => (p.to_string(), String::new()),
    };
    // El fragmento (#…) también puede traer el código.
    let query = match query.split_once('#') {
        Some((q, frag)) => format!("{q}&{frag}"),
        None => query,
    };
    let mut code = String::new();
    for par in query.split('&') {
        if let Some((k, v)) = par.split_once('=') {
            if k.eq_ignore_ascii_case("code") {
                code = percent_decode(v);
            }
        }
    }
    (code, base)
}

/// Percent-decoding mínimo (`+` = espacio).
pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                let hex = std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(v) => {
                        out.push(v);
                        i += 3;
                    }
                    Err(_) => {
                        out.push(b[i]);
                        i += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

/// El `redirect_uri` elegido: el preferido si está en la lista; si no, el
/// primero (que es el que usa el script de rescate).
pub fn elegir_redirect_uri(preferido: &str) -> String {
    let p = preferido.trim();
    if !p.is_empty() && REDIRECT_URIS.contains(&p) {
        return p.to_string();
    }
    REDIRECT_URIS[0].to_string()
}

/// Variantes de un `redirect_uri` (con y sin barra final).
///
/// MEDIDO (2026-12-01, con el banco de integración): Google redirige a
/// `http://localhost:8080/?code=…` **aunque lo autorizado sea
/// `http://localhost:8080`** (la barra final la pone el navegador) ⇒
/// canjear con la URL tal cual devuelve `redirect_uri_mismatch`.
pub fn variantes_redirect_uri(uri: &str) -> Vec<String> {
    let u = uri.trim();
    if u.is_empty() {
        return vec![];
    }
    let mut v = vec![u.to_string()];
    let sin_barra = u.trim_end_matches('/');
    if !sin_barra.is_empty() && sin_barra != u {
        v.push(sin_barra.to_string());
    } else if !u.ends_with('/') {
        v.push(format!("{u}/"));
    }
    v
}

/// Candidatos de `redirect_uri` para el canje, en orden de preferencia:
/// el **deducido de la URL pegada** (es el que Google usó de verdad), con y
/// sin barra final; y después el que se usó al pedir la autorización.
pub fn candidatas_redirect_uri(url_base: &str, elegido: &str) -> Vec<String> {
    let mut v: Vec<String> = vec![];
    for u in variantes_redirect_uri(url_base)
        .iter()
        .chain(variantes_redirect_uri(elegido).iter())
    {
        if !v.contains(u) {
            v.push(u.clone());
        }
    }
    if v.is_empty() {
        v.push(elegir_redirect_uri(""));
    }
    v
}

/// Dónde se guarda la autorización a medias (el verifier PKCE y el CSRF).
const PENDIENTE: &str = "drive_auth_pendiente.json";
/// Dónde se guarda el estado PUBLICADO de las credenciales (nunca el
/// secreto: sólo ok/sha16/motivo).
const ESTADO_FICHERO: &str = "credenciales.json";

fn state_dir() -> String {
    crate::cockpit_server::state_dir()
}

fn cred_path() -> PathBuf {
    crate::google_auth::credentials_path(Some(&state_dir()))
}

fn github_path() -> PathBuf {
    PathBuf::from(state_dir()).join(".gh_token")
}

fn pendiente_path() -> PathBuf {
    PathBuf::from(state_dir()).join(PENDIENTE)
}

fn estado_path() -> PathBuf {
    PathBuf::from(state_dir()).join(ESTADO_FICHERO)
}

/// Escribe un fichero de forma ATÓMICA (fichero nuevo + rename) y con 0600.
fn escribir_atomico(path: &Path, datos: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("tmp-nuevo");
    std::fs::write(&tmp, datos).map_err(|e| format!("no se pudo escribir {:?}: {}", tmp, e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, path).map_err(|e| format!("no se pudo renombrar a {:?}: {}", path, e))
}

/// El sha16 de un fichero (para no imprimir el secreto).
fn sha16_fichero(path: &Path) -> String {
    match std::fs::read(path) {
        Ok(b) => crate::webui::sha256_hex(&b)[..16].to_string(),
        Err(_) => String::new(),
    }
}

/// El estado que se guardó en la última verificación.
fn estado_guardado() -> Value {
    std::fs::read_to_string(estado_path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null)
}

/// Guarda el estado de las credenciales (nunca el secreto) y lo publica en
/// el canal para que los demás nodos lo vean.
fn guardar_estado(drive: &Value, github: &Value) -> Value {
    let v = json!({
        "ok": drive.get("estado").and_then(|x| x.as_str()) == Some("ok")
            && github.get("estado").and_then(|x| x.as_str()) == Some("ok"),
        "drive": drive,
        "github": github,
        "ts": crate::webui::now_epoch(),
    });
    let _ = escribir_atomico(&estado_path(), v.to_string().as_bytes());
    // El canal público lleva el estado (ok/sha16), nunca el secreto.
    let _ = crate::channel::merge_channel_field(
        Some(&state_dir()),
        "credenciales",
        json!({
            "ok": v["ok"],
            "drive": {"estado": drive.get("estado"), "sha16": drive.get("sha16")},
            "github": {"estado": github.get("estado"), "sha16": github.get("sha16")},
            "ts": v["ts"],
        }),
    );
    v
}

/// El estado de las DOS credenciales.  NUNCA el secreto.
///
/// **No toca la red**: dice lo que se sabe de verdad (¿está el fichero? ¿la
/// última renovación falló? ¿cuándo se verificó por última vez?).
pub fn estado() -> Value {
    let drive = google_drive_estado();
    let github = github_estado();
    json!({
        "ok": drive.get("estado").and_then(|v| v.as_str()) == Some("ok")
            && github.get("estado").and_then(|v| v.as_str()) == Some("ok"),
        "drive": drive,
        "github": github,
        "verificado_ts": estado_guardado().get("ts").cloned().unwrap_or(Value::Null),
    })
}

/// El estado de la credencial de Google Drive (BARATO: no pregunta a Google).
fn google_drive_estado() -> Value {
    let path = cred_path();
    let presente = path.exists();
    let guardado = estado_guardado();
    let drive_guardado = guardado.get("drive").cloned().unwrap_or(Value::Null);
    let mut v = json!({
        "presente": presente,
        "estado": if presente { "sin_verificar" } else { "sin_credencial" },
        "sha16": if presente { sha16_fichero(&path) } else { String::new() },
        "ruta": path.to_string_lossy().to_string(),
    });
    if !presente {
        v["motivo"] = json!("no hay credencial de Drive (el fichero no existe)");
        return v;
    }
    // El estado de renovación que ya sabe el daemon (backoff, último error).
    let st = crate::google_auth::estado_renovacion(Some(&state_dir()));
    let fallo = st.get("fallo").cloned().unwrap_or(Value::Null);
    let ultimo_intento = fallo
        .get("ultimo_intento")
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    if !fallo.is_null() {
        let motivo = fallo
            .get("motivo")
            .and_then(|x| x.as_str())
            .unwrap_or("la renovación falló")
            .to_string();
        v["motivo"] = json!(motivo.clone());
        // MEDIDO 2026-12-01: `invalid_grant` = Google revocó la credencial.
        // Hay que autorizarla OTRA vez (no basta con reintentar).
        v["estado"] = json!(
            if motivo.contains("invalid_grant") || motivo.contains("revoked") {
                "revocada"
            } else {
                "renovacion_fallida"
            }
        );
        v["ultimo_error"] = json!(motivo);
    } else {
        v["motivo"] =
            json!("la credencial está presente; pulsa «Comprobar» para ver si Google la acepta");
    }
    // Lo que se sabía de la última verificación (puede ser viejo: se dice).
    if let Some(e) = drive_guardado.get("estado").and_then(|x| x.as_str()) {
        let ts = drive_guardado
            .get("ts")
            .and_then(|x| x.as_u64())
            .unwrap_or(0);
        if ts > 0 {
            v["verificado"] = json!(e == "ok");
            v["verificado_ts"] = json!(ts);
            // MEDIDO (2026-12-01): el error de renovación guardado es el ÚLTIMO
            // intento del daemon, y puede ser VIEJO: si la credencial se
            // cambió después (o se verificó contra la API más tarde que el
            // fallo), el error ya no describe el fichero de ahora.  Sin esto,
            // después de autorizar Drive desde la web la UI seguía diciendo
            // "REVOCADA" (el error viejo ganaba).
            let guardado_sha = drive_guardado
                .get("sha16")
                .and_then(|x| x.as_str())
                .unwrap_or("");
            let sha_actual = v["sha16"].as_str().unwrap_or("");
            let fallo_mas_nuevo = ultimo_intento > ts;
            if e == "ok" && !fallo_mas_nuevo && guardado_sha == sha_actual {
                v["estado"] = json!("ok");
                v["motivo"] = json!(
                    "verificada contra la API de Drive y la credencial no ha cambiado desde entonces"
                );
            } else if !fallo_mas_nuevo && guardado_sha != sha_actual {
                // La credencial es OTRA (el jefe acaba de autorizar): el error
                // guardado describe la anterior.
                v["estado"] = json!("sin_verificar");
                v["motivo"] = json!(
                    "la credencial ha cambiado desde el último intento: pulsa «Comprobar» para ver si Google la acepta"
                );
            }
        }
    }
    // La cuenta (sólo si se verificó alguna vez): el jefe ve de QUIÉN es.
    if let Some(c) = drive_guardado.get("cuenta").and_then(|x| x.as_str()) {
        if !c.is_empty() {
            v["cuenta"] = json!(c);
        }
    }
    v
}

/// El estado del token de GitHub (BARATO: no pregunta a la API).
fn github_estado() -> Value {
    let path = github_path();
    let presente = path.exists();
    let guardado = estado_guardado();
    let gh_guardado = guardado.get("github").cloned().unwrap_or(Value::Null);
    let mut v = json!({
        "presente": presente,
        "estado": if presente { "sin_verificar" } else { "sin_token" },
        "sha16": if presente { sha16_fichero(&path) } else { String::new() },
        "ruta": path.to_string_lossy().to_string(),
    });
    if !presente {
        v["motivo"] = json!("no hay token de GitHub (el canal nunca se publica)");
        return v;
    }
    let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    v["bytes"] = json!(bytes);
    // MEDIDO 2026-12-01: el token del móvil eran 12 bytes (un marcador, no
    // un PAT).  Un PAT de GitHub son 40 (ghp_) o 93 (github_pat_) bytes.
    v["formato"] = json!(if bytes >= 40 {
        "parece un PAT"
    } else {
        "NO parece un PAT"
    });
    v["motivo"] = json!("presente; pulsa «Comprobar» para ver si la API lo acepta");
    if let Some(e) = gh_guardado.get("estado").and_then(|x| x.as_str()) {
        let ts = gh_guardado.get("ts").and_then(|x| x.as_u64()).unwrap_or(0);
        if ts > 0 {
            v["verificado"] = json!(e == "ok");
            v["verificado_ts"] = json!(ts);
        }
    }
    // De QUIÉN es el token (el login que devolvió la API).
    if let Some(c) = gh_guardado.get("cuenta").and_then(|x| x.as_str()) {
        if !c.is_empty() {
            v["cuenta"] = json!(c);
        }
    }
    v
}

/// **Comprueba de verdad** las dos credenciales contra las APIs reales.
///
/// Es una ACCIÓN, no el estado: porque cada comprobación es una llamada a
/// Google (o a GitHub) y el móvil va justo de red.  El resultado se guarda
/// (para que la UI siga siendo honesta) y se publica en el canal.
pub fn verificar() -> Value {
    let drive = verificar_drive();
    let github = verificar_github();
    let guardado = guardar_estado(&drive, &github);
    json!({
        "ok": guardado.get("ok").cloned().unwrap_or(Value::Null),
        "drive": drive,
        "github": github,
        "ts": guardado.get("ts").cloned().unwrap_or(Value::Null),
    })
}

/// Comprueba la credencial de Drive: renueva el token y lo usa contra la API.
fn verificar_drive() -> Value {
    let path = cred_path();
    if !path.exists() {
        return json!({
            "estado": "sin_credencial",
            "sha16": String::new(),
            "motivo": "no hay credencial de Drive (el fichero no existe)",
            "ts": crate::webui::now_epoch(),
        });
    }
    let sha = sha16_fichero(&path);
    match crate::google_auth::refresh_from_file(&path) {
        Ok(t) => {
            let access = t.access_token.clone();
            match verificar_drive_api(&access) {
                Ok(()) => json!({
                    "estado": "ok",
                    "sha16": sha,
                    "motivo": "Google la acepta (el token se renovó y la API de Drive respondió 200)",
                    "ts": crate::webui::now_epoch(),
                }),
                Err(e) => json!({
                    "estado": "no_sirve",
                    "sha16": sha,
                    "motivo": format!("el token se renovó pero la API de Drive no lo acepta: {}", e),
                    "ts": crate::webui::now_epoch(),
                }),
            }
        }
        Err(e) => {
            let revocada = e.contains("invalid_grant") || e.contains("revoked");
            json!({
                "estado": if revocada { "revocada" } else { "no_sirve" },
                "sha16": sha,
                "motivo": if revocada {
                    format!("REVOCADA por Google (invalid_grant): hay que autorizarla otra vez ({})", e)
                } else {
                    format!("no se pudo renovar: {}", e)
                },
                "ts": crate::webui::now_epoch(),
            })
        }
    }
}

/// Comprueba el PAT de GitHub contra la API.
fn verificar_github() -> Value {
    let path = github_path();
    if !path.exists() {
        return json!({
            "estado": "sin_token",
            "sha16": String::new(),
            "motivo": "no hay token de GitHub (el canal nunca se publica)",
            "ts": crate::webui::now_epoch(),
        });
    }
    let sha = sha16_fichero(&path);
    let token = match std::fs::read_to_string(&path) {
        Ok(t) => t.trim().to_string(),
        Err(e) => {
            return json!({
                "estado": "ilegible",
                "sha16": sha,
                "motivo": format!("no se pudo leer el token: {}", e),
                "ts": crate::webui::now_epoch(),
            })
        }
    };
    match pedir_github(&token) {
        Ok(user) => json!({
            "estado": "ok",
            "sha16": sha,
            "motivo": format!("la API de GitHub lo acepta ({})", user),
            "ts": crate::webui::now_epoch(),
        }),
        Err(e) => json!({
            "estado": "no_sirve",
            "sha16": sha,
            "motivo": e,
            "ts": crate::webui::now_epoch(),
        }),
    }
}

/// La URL de autorización de Drive (+ deja el verifier PKCE a medias).
///
/// La devuelve el daemon; el jefe la abre en el navegador, aprueba y pega
/// el `code` (o la URL entera) en la UI.
///
/// `redirect_uri` es opcional: si no se pasa, se usa el primero de
/// `REDIRECT_URIS`.  El que se usa **se guarda** con el verifier PKCE: el
/// canje tiene que mandar **exactamente** el mismo (RFC 6749 §4.1.3).
pub fn drive_autorizar(redirect_uri: &str) -> Value {
    let path = cred_path();
    let client_id = match leer_campo(&path, "client_id") {
        Some(c) if !c.is_empty() => c,
        _ => {
            return json!({
                "ok": false,
                "error": "no_hay_client_id",
                "motivo": "no se encuentra el client_id de Google en la credencial del nodo",
            })
        }
    };
    let client_secret = leer_campo(&path, "client_secret").unwrap_or_default();
    let elegido = elegir_redirect_uri(redirect_uri);
    let url = match crate::google_auth::build_pkce_auth_url(
        &client_id,
        if client_secret.is_empty() {
            None
        } else {
            Some(client_secret.as_str())
        },
        AUTH_URL,
        crate::google_auth::TOKEN_URL,
        &elegido,
        SCOPES,
    ) {
        Ok((u, verifier, csrf)) => {
            // El verifier y el CSRF se guardan: el canje del código los
            // necesita (PKCE).  También el `redirect_uri` usado.
            let pend = json!({
                "verifier": verifier,
                "csrf": csrf,
                "redirect_uri": elegido,
                "ts": crate::webui::now_epoch(),
            });
            let _ = escribir_atomico(&pendiente_path(), pend.to_string().as_bytes());
            u
        }
        Err(e) => {
            return json!({
                "ok": false,
                "error": "no_se_pudo_crear_la_url",
                "motivo": e,
            })
        }
    };
    json!({
        "ok": true,
        "url": url,
        "aviso": "abre esta URL en el navegador, aprueba y pega aquí el código (o la URL entera).",
        "redirect_uri": elegido,
        "redirect_uris": REDIRECT_URIS,
    })
}

/// Intercambia el código pegado por un token, lo VERIFICA y lo guarda.
pub fn drive_codigo(pegado: &str) -> Value {
    // El jefe pega el `code` o la URL entera.  MEDIDO (2026-12-01): la URL
    // de la barra de direcciones trae el código CODIFICADO (`%2F`) ⇒ hay que
    // decodificarlo, y su base es el `redirect_uri` REAL que usó Google.
    let (codigo, redirect_de_url) = extraer_codigo(pegado);
    if codigo.is_empty() {
        return json!({"ok": false, "error": "codigo_vacio", "motivo": "no se pegó ningún código"});
    }
    let pend = match std::fs::read_to_string(pendiente_path()) {
        Ok(t) => t,
        Err(_) => {
            return json!({
                "ok": false,
                "error": "no_hay_autorizacion_a_media",
                "motivo": "pide primero la URL de autorización (no se guardó el verifier PKCE)",
            })
        }
    };
    let pend: Value = serde_json::from_str(&pend).unwrap_or(Value::Null);
    let verifier = pend
        .get("verifier")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let elegido = pend
        .get("redirect_uri")
        .and_then(|v| v.as_str())
        .unwrap_or(REDIRECT_URL)
        .to_string();
    // Candidatos: el deducido de la URL pegada (con y sin barra final) y el
    // que se usó al pedir la autorización.  Google exige que coincidan
    // EXACTAMENTE (RFC 6749 §4.1.3).
    let candidatas = candidatas_redirect_uri(&redirect_de_url, &elegido);
    let path = cred_path();
    let client_id = leer_campo(&path, "client_id").unwrap_or_default();
    let client_secret = leer_campo(&path, "client_secret").unwrap_or_default();

    // ── El canje (oauth2 5.0, con PKCE) ─────────────────────────────────────
    let mut ultima = String::new();
    let mut token: Option<Value> = None;
    for cand in &candidatas {
        match canjear_codigo(&client_id, &client_secret, &codigo, &verifier, cand) {
            Ok(t) => {
                token = Some(t);
                break;
            }
            Err(e) => {
                // Sólo se reintenta con otra variante si el problema es el
                // `redirect_uri` (Google lo dice explícitamente).
                let desajuste = e.contains("redirect_uri")
                    || e.contains("redirect")
                    || e.contains("redirect_uri_mismatch");
                ultima = e;
                if !desajuste {
                    break;
                }
            }
        }
    }
    let token = match token {
        Some(t) => t,
        None => {
            return json!({
                "ok": false,
                "error": "no_se_pudo_canjear",
                "motivo": format!("{ultima} · se probaron estos redirect_uri: {}", candidatas.join(", ")),
                "redirect_uris": REDIRECT_URIS,
            })
        }
    };
    let refresh = token
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if refresh.is_empty() {
        return json!({
            "ok": false,
            "error": "sin_refresh_token",
            "motivo": "Google no devolvió refresh_token: revisa que elscope sea el de Drive y que se haya aprobado con acceso offline",
        });
    }
    // ── VERIFICAR antes de escribir (el fichero bueno no se toca) ─────────
    let access = token
        .get("access_token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if let Err(e) = verificar_drive_api(&access) {
        return json!({
            "ok": false,
            "error": "el_token_no_sirve",
            "motivo": format!("el token nuevo no sirve contra la API de Drive ({}): no se ha escrito nada", e),
        });
    }
    // ── Guardar (atómico, 0600, con .bak) ──────────────────────────────────
    let nuevo = json!({
        "client_id": client_id,
        "client_secret": client_secret,
        "refresh_token": refresh,
        "type": "authorized_user",
    });
    if path.exists() {
        let _ = std::fs::copy(&path, path.with_extension("json.bak"));
    }
    if let Err(e) = escribir_atomico(&path, nuevo.to_string().as_bytes()) {
        return json!({"ok": false, "error": "no_se_pudo_guardar", "motivo": e});
    }
    let _ = std::fs::remove_file(pendiente_path());
    let sha = sha16_fichero(&path);
    // El estado guardado dice la verdad: la credencial nueva SÍ vale (se
    // comprobó contra la API antes de escribirla).
    let drive = json!({
        "estado": "ok",
        "sha16": sha,
        "motivo": "credencial renovada y VERIFICADA contra la API (no se imprime el token)",
        "ts": crate::webui::now_epoch(),
    });
    let github = estado_guardado()
        .get("github")
        .cloned()
        .unwrap_or_else(|| json!({"estado": "sin_verificar"}));
    guardar_estado(&drive, &github);
    json!({
        "ok": true,
        "sha16": sha,
        "motivo": "credencial de Drive renovada y VERIFICADA contra la API (no se imprime el token)",
    })
}

/// Canjea el código con el crate `oauth2` (con PKCE).
fn canjear_codigo(
    client_id: &str,
    client_secret: &str,
    codigo: &str,
    verifier: &str,
    redirect_uri: &str,
) -> Result<Value, String> {
    use oauth2::basic::BasicClient;
    use oauth2::{
        AuthorizationCode, ClientId, ClientSecret, PkceCodeVerifier, RedirectUrl, TokenResponse,
        TokenUrl,
    };

    let mut client = BasicClient::new(ClientId::new(client_id.to_string())).set_token_uri(
        TokenUrl::new(crate::google_auth::TOKEN_URL.to_string()).map_err(|e| e.to_string())?,
    );
    if !client_secret.is_empty() {
        client = client.set_client_secret(ClientSecret::new(client_secret.to_string()));
    }
    let mut req = client.exchange_code(AuthorizationCode::new(codigo.to_string()));
    if !verifier.is_empty() {
        req = req.set_pkce_verifier(PkceCodeVerifier::new(verifier.to_string()));
    }
    // MEDIDO (2026-12-01): el `redirect_uri` es **obligatorio** en la
    // petición de canje cuando se incluyó en la de autorización (RFC 6749
    // §4.1.3) y para un cliente WEB de Google tiene que coincidir
    // EXACTAMENTE (puerto incluido).  Sin él, Google responde 400
    // (`redirect_uri_mismatch` / `invalid_request`) ⇒ el canje falla
    // siempre.
    if !redirect_uri.trim().is_empty() {
        let ru = RedirectUrl::new(redirect_uri.to_string()).map_err(|e| e.to_string())?;
        req = req.set_redirect_uri(std::borrow::Cow::Owned(ru));
    }
    let tok = req
        .request(&crate::google_auth::ureq_oauth_http)
        .map_err(|e| format!("oauth2 canje falló: {}", e))?;
    let mut out = json!({
        "access_token": tok.access_token().secret(),
        "expires_in": tok.expires_in().map(|d| d.as_secs()).unwrap_or(3600),
    });
    if let Some(rt) = tok.refresh_token() {
        out["refresh_token"] = json!(rt.secret());
    }
    Ok(out)
}

/// Comprueba el access token contra la API REAL de Drive.
fn verificar_drive_api(access: &str) -> Result<(), String> {
    if access.is_empty() {
        return Err("no hay access token".to_string());
    }
    let req = ureq::get("https://www.googleapis.com/drive/v3/about?fields=user")
        .header("Authorization", &format!("Bearer {}", access));
    match req.call() {
        Ok(r) if r.status() == 200 => Ok(()),
        Ok(r) => Err(format!("la API de Drive respondió {}", r.status())),
        Err(e) => Err(e.to_string()),
    }
}

/// Valida un PAT de GitHub contra la API y lo planta (0600).
pub fn github_token(token: &str) -> Value {
    let token = token.trim();
    if token.is_empty() {
        return json!({"ok": false, "error": "token_vacio", "motivo": "no se pegó ningún token"});
    }
    // MEDIDO: el token del móvil eran 12 bytes (no un PAT).  Se avisa PERO
    // se comprueba contra la API de verdad: el tamaño es una pista, la API
    // es la verdad.
    match pedir_github(token) {
        Ok(user) => {
            let path = github_path();
            if let Err(e) = escribir_atomico(&path, token.as_bytes()) {
                return json!({"ok": false, "error": "no_se_pudo_guardar", "motivo": e});
            }
            let sha = sha16_fichero(&path);
            let github = json!({
                "estado": "ok",
                "sha16": sha,
                "cuenta": user,
                "motivo": format!("la API de GitHub lo acepta ({})", user),
                "ts": crate::webui::now_epoch(),
            });
            let drive = estado_guardado()
                .get("drive")
                .cloned()
                .unwrap_or(Value::Null);
            guardar_estado(&drive, &github);
            json!({
                "ok": true,
                "sha16": sha,
                "motivo": format!("token de GitHub VERIFICADO contra la API y plantado (0600) · {}", user),
            })
        }
        Err(e) => json!({
            "ok": false,
            "error": "el_token_no_sirve",
            "motivo": format!("{}: no se ha plantado nada", e),
        }),
    }
}

/// Pregunta a la API de GitHub quién es el dueño del token.
fn pedir_github(token: &str) -> Result<String, String> {
    let req = ureq::get("https://api.github.com/user")
        .header("Authorization", &format!("Bearer {}", token))
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "MegaDaemon-cockpit");
    match req.call() {
        Ok(r) if r.status() == 200 => {
            let cuerpo = r.into_body().read_to_string().unwrap_or_default();
            let v: Value = serde_json::from_str(&cuerpo).unwrap_or(Value::Null);
            let login = v
                .get("login")
                .and_then(|x| x.as_str())
                .unwrap_or("(sin login)");
            Ok(login.to_string())
        }
        Ok(r) => Err(format!("la API de GitHub respondió {}", r.status())),
        Err(e) => Err(format!("no se pudo preguntar a la API de GitHub: {}", e)),
    }
}

/// Lee un campo de un JSON plano (el fichero de credenciales).
fn leer_campo(path: &Path, campo: &str) -> Option<String> {
    let texto = std::fs::read_to_string(path).ok()?;
    let v: Value = serde_json::from_str(&texto).ok()?;
    v.get(campo).and_then(|x| x.as_str()).map(|s| s.to_string())
}

// ===========================================================================
// IMPORTAR (2026-12-01)
// ===========================================================================
//
// Petición del jefe: *"estaría bien poder importar las credenciales de Drive
// y demás, en formato similar a este"* (el `application_default_credentials.json`
// de una cuenta de Google: `type: authorized_user` con client_id,
// client_secret y refresh_token).
//
// El daemon ya sabía guardar EXACTAMENTE ese formato, pero sólo se podía
// llegar a él renewing el flujo de autorización (abrir el navegador y pegar
// un `code`).  Aquí se acepta el fichero (y los formatos parecidos) y se
// VERIFICA contra la API real ANTES de plantarlo: si el `refresh_token` está
// revocado (`invalid_grant`), no se escribe nada y se dice por qué.

/// Lo que se ha pegado, ya normalizado (sin red y sin escribir nada).
pub struct Importado {
    /// "google" o "github".
    pub tipo: &'static str,
    pub client_id: String,
    pub client_secret: String,
    pub refresh_token: String,
    /// El token de GitHub (sólo para ese tipo).
    pub token: String,
}

/// `Debug` a mano y CON REDACCIÓN.
///
/// MEDIDO (2026-12-01): `#[derive(Debug)]` aquí filtraría el `client_secret`
/// y el `refresh_token` a cualquier log (un `{:?}` en un error o en un test
/// basta).  El struct lleva secretos ⇒ su `Debug` los tapa.
impl std::fmt::Debug for Importado {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Importado")
            .field("tipo", &self.tipo)
            .field("client_id", &self.client_id)
            .field("client_secret", &tapa(&self.client_secret))
            .field("refresh_token", &tapa(&self.refresh_token))
            .field("token", &tapa(&self.token))
            .finish()
    }
}

/// "presente" o "(vacío)": nunca el secreto.
fn tapa(s: &str) -> String {
    if s.is_empty() {
        "(vacío)".to_string()
    } else {
        format!("({} bytes)", s.len())
    }
}

/// Normaliza lo pegado: JSON de Google, JSON de un cliente OAuth, o un token.
///
/// MEDIDO (2026-12-01): el fichero que trajo el jefe es
/// `{"type":"authorized_user","client_id":…,"client_secret":…,"refresh_token":…}`.
/// Se aceptan también el `{"installed":{…}}` / `{"web":{…}}` de la consola de
/// Google (que traen client_id y client_secret, pero NO el refresh_token) y
/// el token de GitHub solo o dentro de un JSON.
pub fn normalizar(contenido: &str) -> Result<Importado, String> {
    let texto = contenido.trim();
    if texto.is_empty() {
        return Err("no se pegó nada".to_string());
    }
    let vacio = || Importado {
        tipo: "",
        client_id: String::new(),
        client_secret: String::new(),
        refresh_token: String::new(),
        token: String::new(),
    };
    // --- 1) ¿Es JSON? ---------------------------------------------------
    if let Ok(v) = serde_json::from_str::<Value>(texto) {
        // El cliente OAuth de Google viene envuelto en "installed"/"web".
        let raiz = v
            .get("installed")
            .or_else(|| v.get("web"))
            .cloned()
            .unwrap_or_else(|| v.clone());
        let campo = |k: &str| -> String {
            raiz.get(k)
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .trim()
                .to_string()
        };
        let refresh = campo("refresh_token");
        if !refresh.is_empty() {
            let mut i = vacio();
            i.tipo = "google";
            i.client_id = campo("client_id");
            i.client_secret = campo("client_secret");
            i.refresh_token = refresh;
            return Ok(i);
        }
        // Un token de GitHub puede venir en un JSON.
        for k in ["token", "pat", "access_token", "github_token"] {
            let t = campo(k);
            if !t.is_empty() {
                let mut i = vacio();
                i.tipo = "github";
                i.token = t;
                return Ok(i);
            }
        }
        // JSON pero sin nada reconocible: si trae client_id es un cliente
        // OAuth (no una credencial autorizada) ⇒ se explica.
        if !campo("client_id").is_empty() {
            return Err(
                "este JSON es el CLIENTE de Google (client_id y client_secret), no una credencial \
                 autorizada: necesita un «refresh_token» (pide a Google acceso offline)"
                    .to_string(),
            );
        }
        return Err("el JSON no tiene «refresh_token» (Google) ni «token» (GitHub)".to_string());
    }
    // --- 2) ¿Es un token suelto? ----------------------------------------
    if texto.starts_with("ghp_")
        || texto.starts_with("gho_")
        || texto.starts_with("ghu_")
        || texto.starts_with("ghs_")
        || texto.starts_with("ghr_")
        || texto.starts_with("github_pat_")
    {
        let mut i = vacio();
        i.tipo = "github";
        i.token = texto.to_string();
        return Ok(i);
    }
    if texto.starts_with("1//") {
        let mut i = vacio();
        i.tipo = "google";
        i.refresh_token = texto.to_string();
        return Ok(i);
    }
    Err(
        "no se reconoce el formato: pega el JSON de la credencial (Google) o el token (GitHub)"
            .to_string(),
    )
}

/// Importa una credencial pegada (Google o GitHub).
///
/// Se verifica contra la API REAL antes de escribir: el fichero bueno no se
/// toca si lo nuevo no vale.
pub fn importar(contenido: &str) -> Value {
    let imp = match normalizar(contenido) {
        Ok(i) => i,
        Err(e) => return json!({"ok": false, "error": "formato_no_reconocido", "motivo": e}),
    };
    if imp.tipo == "github" {
        // El mismo camino que el campo de la web: verifica y planta (0600).
        return github_token(&imp.token);
    }
    // ── Google ────────────────────────────────────────────────────────────
    let path = cred_path();
    // El client_id/secret pueden venir en el JSON o estar ya en el fichero
    // guardado (si se importan sólo el refresh_token).
    let client_id = if !imp.client_id.is_empty() {
        imp.client_id.clone()
    } else {
        leer_campo(&path, "client_id").unwrap_or_default()
    };
    let client_secret = if !imp.client_secret.is_empty() {
        imp.client_secret.clone()
    } else {
        leer_campo(&path, "client_secret").unwrap_or_default()
    };
    if client_id.is_empty() {
        return json!({
            "ok": false,
            "error": "sin_client_id",
            "motivo": "el JSON no trae «client_id» y no hay ninguna credencial guardada de la que tomarlo",
        });
    }
    // 1) ¿El refresh_token vale?  (si Google lo revocó, `invalid_grant`).
    let access = match canjear_refresh(&client_id, &client_secret, &imp.refresh_token) {
        Ok(a) => a,
        Err(e) => {
            return json!({
                "ok": false,
                "error": "el_refresh_token_no_sirve",
                "motivo": format!("{e}: no se ha escrito nada (si dice «invalid_grant», Google ha revocado esa credencial)"),
            })
        }
    };
    // 2) ¿Sirve contra la API de Drive?  (y ¿de quién es?)
    let cuenta = match verificar_drive_api_cuenta(&access) {
        Ok(c) => c,
        Err(e) => {
            return json!({
                "ok": false,
                "error": "el_token_no_sirve",
                "motivo": format!("el token no sirve contra la API de Drive ({e}): no se ha escrito nada"),
            })
        }
    };
    // 3) Guardar (atómico, 0600, con .bak).
    let nuevo = json!({
        "client_id": client_id,
        "client_secret": client_secret,
        "refresh_token": imp.refresh_token,
        "type": "authorized_user",
    });
    if path.exists() {
        let _ = std::fs::copy(&path, path.with_extension("json.bak"));
    }
    if let Err(e) = escribir_atomico(&path, nuevo.to_string().as_bytes()) {
        return json!({"ok": false, "error": "no_se_pudo_guardar", "motivo": e});
    }
    let sha = sha16_fichero(&path);
    let drive = json!({
        "estado": "ok",
        "sha16": sha,
        "cuenta": cuenta,
        "motivo": format!("credencial IMPORTADA y VERIFICADA contra la API de Drive ({cuenta}); no se imprime el token"),
        "ts": crate::webui::now_epoch(),
    });
    let github = estado_guardado()
        .get("github")
        .cloned()
        .unwrap_or_else(|| json!({"estado": "sin_verificar"}));
    guardar_estado(&drive, &github);
    // MEDIDO (2026-12-01): the UI is told at once (SSE) instead of waiting
    // for the next poll to see the new credential.
    crate::eventos::publicar("credenciales", &estado());
    json!({
        "ok": true,
        "sha16": sha,
        "cuenta": cuenta,
        "motivo": format!("credencial IMPORTADA y VERIFICADA contra la API de Drive ({cuenta}); no se imprime el token"),
    })
}

/// Canjea un `refresh_token` por un `access_token` (oauth2 5.0).
fn canjear_refresh(client_id: &str, client_secret: &str, refresh: &str) -> Result<String, String> {
    use oauth2::basic::BasicClient;
    use oauth2::{ClientId, ClientSecret, RefreshToken, TokenResponse, TokenUrl};

    let mut client = BasicClient::new(ClientId::new(client_id.to_string())).set_token_uri(
        TokenUrl::new(crate::google_auth::TOKEN_URL.to_string()).map_err(|e| e.to_string())?,
    );
    if !client_secret.is_empty() {
        client = client.set_client_secret(ClientSecret::new(client_secret.to_string()));
    }
    let tok = client
        .exchange_refresh_token(&RefreshToken::new(refresh.to_string()))
        .request(&crate::google_auth::ureq_oauth_http)
        .map_err(|e| format!("Google no aceptó el refresh_token ({e})"))?;
    Ok(tok.access_token().secret().to_string())
}

/// Comprueba el access token contra la API REAL de Drive y devuelve la cuenta.
fn verificar_drive_api_cuenta(access: &str) -> Result<String, String> {
    if access.is_empty() {
        return Err("no hay access token".to_string());
    }
    let req = ureq::get("https://www.googleapis.com/drive/v3/about?fields=user")
        .header("Authorization", &format!("Bearer {}", access));
    match req.call() {
        Ok(r) if r.status() == 200 => {
            let cuerpo = r.into_body().read_to_string().unwrap_or_default();
            let v: Value = serde_json::from_str(&cuerpo).unwrap_or(Value::Null);
            let email = v
                .get("user")
                .and_then(|u| u.get("emailAddress"))
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let nombre = v
                .get("user")
                .and_then(|u| u.get("displayName"))
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            Ok(if nombre.is_empty() {
                email
            } else if email.is_empty() {
                nombre
            } else {
                format!("{nombre} ({email})")
            })
        }
        Ok(r) => Err(format!("la API de Drive respondió {}", r.status())),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_estado_no_filtra_el_secreto() {
        let v = estado();
        let texto = v.to_string();
        // Ni el refresh_token ni el PAT pueden aparecer en el estado.
        assert!(
            !texto.contains("refresh_token"),
            "el estado lleva el secreto"
        );
        assert!(
            !texto.contains("client_secret"),
            "el estado lleva el secreto"
        );
    }

    #[test]
    fn escribir_atomico_deja_el_0600() {
        let dir = std::env::temp_dir().join(format!("md-cred-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("x.json");
        escribir_atomico(&p, b"{\"a\":1}").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "{\"a\":1}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let m = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
            assert_eq!(m, 0o600, "los permisos son {m:o}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// MEDIDO (2026-12-01): el jefe trajo un
    /// `application_default_credentials.json` (el de una cuenta de Google) y
    /// pidió poder importarlo desde la web.  Aquí se normaliza ESE formato
    /// (con valores FICTICIOS: el fichero real nunca entra en el repo).
    #[test]
    fn el_json_de_google_se_normaliza() {
        let j = r#"{"account":"","client_id":"CID.apps.googleusercontent.com","client_secret":"SECRET","refresh_token":"1//REFRESH","type":"authorized_user","universe_domain":"googleapis.com"}"#;
        let i = normalizar(j).expect("normaliza");
        assert_eq!(i.tipo, "google");
        assert_eq!(i.client_id, "CID.apps.googleusercontent.com");
        assert_eq!(i.client_secret, "SECRET");
        assert_eq!(i.refresh_token, "1//REFRESH");
    }

    /// El `{"installed":{…}}` de la consola de Google es el CLIENTE, no una
    /// credencial autorizada: sin `refresh_token` no hay nada que importar.
    #[test]
    fn el_cliente_oauth_sin_refresh_no_se_importa() {
        let j = r#"{"installed":{"client_id":"CID","client_secret":"SECRET","auth_uri":"https://accounts.google.com/o/oauth2/auth"}}"#;
        let e = normalizar(j).expect_err("debe fallar");
        assert!(e.contains("refresh_token"), "{}", e);
    }

    #[test]
    fn un_token_de_github_se_normaliza() {
        let i = normalizar("ghp_ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789").expect("normaliza");
        assert_eq!(i.tipo, "github");
        assert!(i.token.starts_with("ghp_"));
        // Y dentro de un JSON también.
        let i = normalizar(r#"{"token":"github_pat_11ABCDEFG0"}"#).expect("normaliza");
        assert_eq!(i.tipo, "github");
        assert_eq!(i.token, "github_pat_11ABCDEFG0");
    }

    #[test]
    fn lo_que_no_se_reconoce_se_dice() {
        assert!(normalizar("").is_err());
        assert!(normalizar("hola qué tal").is_err());
        assert!(normalizar("{\"sin\":\"nada\"}").is_err());
    }

    /// El `Debug` de un struct con secretos NO puede filtrarlos.
    #[test]
    fn el_debug_no_filtra_los_secretos() {
        let i = normalizar(
            r#"{"client_id":"CID","client_secret":"SEGRETO","refresh_token":"1//REFRESCO"}"#,
        )
        .expect("normaliza");
        let d = format!("{:?}", i);
        assert!(
            !d.contains("SEGRETO"),
            "el Debug filtra el client_secret: {d}"
        );
        assert!(
            !d.contains("REFRESCO"),
            "el Debug filtra el refresh_token: {d}"
        );
        // Pero sí dice lo útil (qué tipo es y el client_id, que no es secreto).
        assert!(d.contains("google"), "{d}");
    }
}
