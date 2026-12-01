//! **Panel de operaciones del cockpit**: las tareas que hasta ahora exigían un
//! script de shell en el móvil (renovar el token de Google Drive, plantar el
//! token de GitHub, publicar el canal) se hacen **desde el navegador**.
//!
//! MEDIDO (2026-12-01, móvil del jefe): el `md-rescate.sh` deja el móvil
//! funcionando pero **el token de Drive está REVOCADO** (`invalid_grant`) y el
//! `.gh_token` del móvil es basura (12 B). Renovar el token exigía:
//!
//! ```text
//! su -c "sh tools/renovar-drive.sh"   →  pegar el código de Google en el terminal
//! printf '%s' "$TOKEN" > .gh_token     → _root shell, a mano, 0600
//! ```
//!
//! ⇒ el móvil queda **medio arreglado**: el daemon responde, pero no publica
//! telemetría ni canal.  Y el ciclo era largo y frágil (cada paso por SSH/ADB).
//!
//! Este módulo lo cierra **desde la web**, con tres reglas que vienen
//! medidas (no de opinion):
//!
//! 1. **NUNCA se escribe un secreto sin verificarlo antes.**  El token nuevo
//!    de Drive se comprueba contra la API de Drive y el de GitHub contra
//!    `GET /user` ANTES de tocar el fichero ⇒ si no sirven, el fichero bueno
//!    (el que había) sigue intacto.
//! 2. **El secreto no sale nunca por la respuesta.**  Sólo la huella
//!    (sha16) y el `login` de GitHub.
//! 3. **Todo lo que publica fuera (repo/paste) exige `confirmar=true`**, como
//!    el resto de las tools que escriben fuera del nodo
//!    (`docs/API_V2.md` §5.15).
//!
//! Los endpoints v2 que expose este módulo:
//!
//! | Método | Ruta                              | Qué hace |
//! |--------|-----------------------------------|----------|
//! | GET    | `/api/v2/ops`                     | Estado de Drive, GitHub, canal y stack (sin tocar nada) |
//! | POST   | `/api/v2/ops/drive/autorizar`    | URL de autorización de Google (con el `client_id` real) |
//! | POST   | `/api/v2/ops/drive/renovar`      | Canjea el código → token nuevo (verificado) |
//! | GET    | `/api/v2/ops/github`              | Estado del token de GitHub (ruta, bytes, huella, validez) |
//! | POST   | `/api/v2/ops/github/token`        | Valida y guarda un token de GitHub nuevo (0600) |
//! | POST   | `/api/v2/ops/canal`               | Publica el canal (paste + repo) |

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Endpoint de autorización de Google (cliente WEB).
pub const GOOGLE_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/auth";

/// Endpoint de intercambio de código por tokens.
pub const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";

/// Scope de Drive que usa el daemon.
pub const DRIVE_SCOPE: &str = "https://www.googleapis.com/auth/drive";

/// API de Drive usada para **verificar** el token nuevo.
pub const DRIVE_ABOUT_URL: &str =
    "https://www.googleapis.com/drive/v3/about?fields=user,storageQuota";

/// API de GitHub usada para **verificar** el token nuevo.
pub const GITHUB_USER_URL: &str = "https://api.github.com/user";

/// `redirect_uri` candidatos, en el orden en que se prueban.
///
/// MEDIDO (2026-11-30): el `redirect_uri` se valida en la consola de Google
/// Cloud ANTES del login (`redirect_uri_mismatch`) ⇒ hay que probarlos en
/// orden y deducir del `redirect_uri` el que se usó al pedir el código.
pub const REDIRECT_URIS: &[&str] = &[
    "http://localhost",
    "http://localhost:8080",
    "http://localhost:3000",
    "http://127.0.0.1:8765",
    "http://127.0.0.1",
];

/// `state` de la petición de autorización (evita confusiones entre sesiones).
pub const ESTADO_OAUTH: &str = "megadaemon";

// ─────────────────────────────────────────────────────────────────────────────
// Utilidades puras (testeables sin red ni móvil)
// ─────────────────────────────────────────────────────────────────────────────

/// Percent-encoding de un valor de formulario (`application/x-www-form-urlencoded`).
pub fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// Huella sha16 de un contenido: permite decir "cambió" sin decir qué es.
pub fn huella16(datos: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let h = Sha256::digest(datos);
    h.iter()
        .map(|x| format!("{:02x}", x))
        .collect::<String>()
        .chars()
        .take(16)
        .collect()
}

/// Extrae el `code` (y el `redirect_uri`) de lo que el usuario pegaró.
///
/// Acepta las DOS formas que se ven en la práctica:
///   * el código pelado (`4/0Ab_c-d…`);
///   * la URL entera a la que redirigió Google
///     (`http://localhost:8080/?code=4/0Ab_c-d…&scope=…`).
///
/// En el segundo caso el `redirect_uri` se deduce de la URL (Google exige que
/// coincidan, puerto incluido) ⇒ el canje no depende de acertar a la primera.
pub fn extraer_codigo(pegado: &str) -> (String, String) {
    let p = pegado.trim();
    if p.is_empty() {
        return (String::new(), String::new());
    }
    if !p.starts_with("http://") && !p.starts_with("https://") {
        return (p.to_string(), String::new());
    }
    // Es una URL: se separa la base (redirect_uri) de la query.
    let (base, query) = match p.split_once('?') {
        Some((b, q)) => (b.to_string(), q.to_string()),
        None => (p.to_string(), String::new()),
    };
    // El fragmento (#...) también puede traer el código.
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
    // La base sin la query es el redirect_uri; si el usuario puso la URL con
    // puerto, se conserva (Google lo exige tal cual).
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

/// El `redirect_uri` a usar: el preferido si está en la lista, si no el
/// primero (el que el script de rescate usa por defecto).
pub fn elegir_redirect_uri(preferido: &str) -> String {
    let p = preferido.trim();
    if !p.is_empty() && REDIRECT_URIS.contains(&p) {
        return p.to_string();
    }
    REDIRECT_URIS[0].to_string()
}

/// Variantes de un `redirect_uri` para el canje (con y sin barra final).
///
/// MEDIDO (2026-12-01, con el test de integración): Google redirige a
/// `http://localhost:8080/?code=…` **aunque lo autorizado sea
/// `http://localhost:8080`** (la barra final la pone el navegador al
/// redirigir) ⇒ canjear con la URL tal cual devuelve `redirect_uri_mismatch`
/// y el flujo "pega la URL completa" no funciona.  Se prueban las DOS formas:
/// el error de Google es explícito y el canje no cuesta red de verdad.
///
/// El caso "http://localhost" (sin puerto) también genera la variante con
/// barra: `http://localhost/` es un `redirect_uri` DISTINTO para Google.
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

/// Candidatos de `redirect_uri` para el canje, en orden de preferencia.
///
/// 1. El **deducido de la URL pegada** (es el que Google usó de verdad), con y
///    sin barra final.
/// 2. El que eligió el usuario en el desplegable de la UI.
/// 3. El primero de la lista, si no hay ninguno de los dos.
///
/// MEDIDO (2026-12-01): Google redirige a `http://localhost:8080/?code=…`
/// aunque lo autorizado sea `http://localhost:8080` ⇒ sin las variantes, el
/// canje de la URL pegada falla con `redirect_uri_mismatch`.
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

/// URL de autorización de Google (sin PKCE: el cliente es WEB y trae
/// `client_secret`, que es la credencial confidencial del intercambio).
pub fn url_autorizacion(client_id: &str, redirect_uri: &str) -> String {
    format!(
        "{GOOGLE_AUTH_URL}?client_id={}&response_type=code&scope={}&access_type=offline&prompt=consent&include_granted_scopes=true&state={ESTADO_OAUTH}&redirect_uri={}",
        urlencode(client_id),
        urlencode(DRIVE_SCOPE),
        urlencode(redirect_uri)
    )
}

/// Candidatas para el token de GitHub, en orden de preferencia.
///
/// MEDIDO (2026-12-01): el móvil guarda el token en `$PREFIXO/.gh_token`
/// (lo que leen `md-rescate.sh` y el instalador), pero el `gh` del PC lo
/// tiene en `~/.config/gh/hosts.yml` ⇒ se buscan los dos sitios.
pub fn candidatos_github(prefijo: &str, state_dir: &str, home: &str) -> Vec<PathBuf> {
    let mut v = vec![
        PathBuf::from(format!("{prefijo}/.gh_token")),
        PathBuf::from(format!("{prefijo}/github.token")),
        PathBuf::from(format!("{state_dir}/.gh_token")),
    ];
    if !home.is_empty() {
        v.push(PathBuf::from(format!("{home}/.gh_token")));
        v.push(PathBuf::from(format!("{home}/.config/gh/hosts.yml")));
    }
    v
}

/// Saca el token del `hosts.yml` de `gh` (`oauth_token: …`).
pub fn token_de_hosts_yml(texto: &str) -> Option<String> {
    for linea in texto.lines() {
        let l = linea.trim();
        if let Some(v) = l.strip_prefix("oauth_token:") {
            let t = v.trim().trim_matches('"').trim_matches('\'');
            if !t.is_empty() {
                return Some(t.to_string());
            }
        }
    }
    None
}

/// El token de GitHub de la primera candidata que tenga algo útil.
pub fn token_github_disponible(
    prefijo: &str,
    state_dir: &str,
    home: &str,
) -> Option<(PathBuf, String)> {
    for c in candidatos_github(prefijo, state_dir, home) {
        let Ok(texto) = fs::read_to_string(&c) else {
            continue;
        };
        let t = if c.ends_with("hosts.yml") {
            token_de_hosts_yml(&texto)?
        } else {
            texto.trim().to_string()
        };
        if t.is_empty() {
            continue;
        }
        return Some((c, t));
    }
    None
}

// ─────────────────────────────────────────────────────────────────────────────
// HTTP
// ─────────────────────────────────────────────────────────────────────────────

/// Agente HTTP endurecido (los mismos timeouts que el canal).
fn agente() -> ureq::Agent {
    let cfg = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .timeout_connect(Some(Duration::from_secs(6)))
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(cfg)
}

/// Comprueba un token de GitHub contra `GET /user`.
///
/// Devuelve el `login`, los `scopes` y si el token sirve.  **No** devuelve el
/// token.
///
/// Timeouts cortos a propósito: esto se llama al PINTAR el panel de
/// operaciones ⇒ si el móvil va sin red, la vista no puede quedarse
/// esperando (el móvil es lento y va justo de CPU).
pub fn verificar_github(token: &str) -> Value {
    let t = token.trim();
    if t.is_empty() {
        return json!({"ok": false, "valido": false, "error": "token vacío"});
    }
    let cfg = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(8)))
        .timeout_connect(Some(Duration::from_secs(4)))
        .http_status_as_error(false)
        .build();
    let ag = ureq::Agent::new_with_config(cfg);
    let resp = ag
        .get(GITHUB_USER_URL)
        .header("Authorization", &format!("Bearer {t}"));
    let resp = match resp.header("User-Agent", "MegaDaemon-ops").call() {
        Ok(r) => r,
        Err(e) => {
            return json!({"ok": false, "valido": false, "error": format!("no se pudo hablar con GitHub: {e}")})
        }
    };
    let status = resp.status().as_u16();
    let scopes = resp
        .headers()
        .get("x-oauth-scopes")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let cuerpo = resp.into_body().read_to_string().unwrap_or_default();
    if status != 200 {
        let detalle = serde_json::from_str::<Value>(&cuerpo)
            .ok()
            .and_then(|v| {
                v.get("message")
                    .and_then(|m| m.as_str())
                    .map(|s| s.to_string())
            })
            .unwrap_or_else(|| cuerpo.chars().take(160).collect());
        return json!({
            "ok": false,
            "valido": false,
            "http_status": status,
            "error": if status == 401 || status == 403 {
                "GitHub rechazó el token (revocado, expirado o sin permisos)".to_string()
            } else {
                format!("GitHub respondió HTTP {status}: {detalle}")
            },
        });
    }
    let v: Value = serde_json::from_str(&cuerpo).unwrap_or(Value::Null);
    json!({
        "ok": true,
        "valido": true,
        "login": v.get("login").and_then(|x| x.as_str()).unwrap_or(""),
        "scopes": scopes,
        "http_status": status,
    })
}

/// Comprueba un token de acceso de Drive contra la API de Drive.
///
/// Se usa **antes** de escribir la credencial: si el token nuevo no sirve, el
/// fichero bueno (el que había) se conserva intacto.
pub fn verificar_drive(access_token: &str) -> Value {
    let t = access_token.trim();
    if t.is_empty() {
        return json!({"ok": false, "valido": false, "error": "token vacío"});
    }
    let ag = agente();
    let resp = match ag
        .get(DRIVE_ABOUT_URL)
        .header("Authorization", &format!("Bearer {t}"))
        .call()
    {
        Ok(r) => r,
        Err(e) => {
            return json!({"ok": false, "valido": false, "error": format!("no se pudo hablar con Drive: {e}")})
        }
    };
    let status = resp.status().as_u16();
    let cuerpo = resp.into_body().read_to_string().unwrap_or_default();
    if status != 200 {
        return json!({
            "ok": false,
            "valido": false,
            "http_status": status,
            "error": format!("Drive respondió HTTP {status}"),
        });
    }
    let v: Value = serde_json::from_str(&cuerpo).unwrap_or(Value::Null);
    let user = v.get("user").cloned().unwrap_or(Value::Null);
    json!({
        "ok": true,
        "valido": true,
        "http_status": status,
        "cuenta": user.get("emailAddress").and_then(|x| x.as_str()).unwrap_or(""),
        "storage": v.get("storageQuota").and_then(|s| s.get("limit")).and_then(|x| x.as_str()).unwrap_or(""),
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// Estado (GET /api/v2/ops)
// ─────────────────────────────────────────────────────────────────────────────

fn state_dir() -> String {
    crate::cockpit_server::state_dir()
}

fn prefijo() -> String {
    crate::cockpit_server::base_dir()
}

fn home_dir() -> String {
    std::env::var("HOME").unwrap_or_default()
}

/// Estado de Google Drive **sin** tocar nada (ni red, ni ficheros).
pub fn drive_estado() -> Value {
    let sd = state_dir();
    let st = crate::google_auth::status(Some(&sd));
    let renov = st.get("renovacion").cloned().unwrap_or(json!({}));
    let creds = st
        .get("credentials_path")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    // ¿La credencial tiene lo MÍNIMO para renovar?  Comprobación **local**
    // (sin red): `refresh_from_file` sí llama a Google, y llamar en cada
    // lectura del panel machacaría la API con un token revocado (el bug del
    // backoff que ya se arregló en `google_auth`).
    let utilizable = credencial_utilizable(Path::new(creds));
    json!({
        "credencial": {
            "ruta": creds,
            "presente": st.get("credentials_present").and_then(|v| v.as_bool()).unwrap_or(false),
            "bytes": st.get("credentials_bytes").and_then(|v| v.as_u64()).unwrap_or(0),
            "huella": st.get("credentials_fingerprint_sha16").and_then(|v| v.as_str()).unwrap_or(""),
            "utilizable": utilizable,
        },
        "token_cacheado": st.get("token_cached").and_then(|v| v.as_bool()).unwrap_or(false),
        "token_caducado": st.get("token_expired").and_then(|v| v.as_bool()).unwrap_or(true),
        "renovacion": renov,
        "redirect_uris": REDIRECT_URIS,
    })
}

/// Estado de GitHub: dónde está el token, cuánto ocupa, su huella y si vale.
///
/// `validar=true` llama a la API de GitHub (lento: 1 red).  `false` se queda
/// en lo **local** (rutas, bytes, huella) ⇒ el panel puede pintarse sin
/// esperas y la comprobación real se pide aparte.
pub fn github_estado(validar: bool) -> Value {
    let pref = prefijo();
    let sd = state_dir();
    let hd = home_dir();
    let candidatas = candidatos_github(&pref, &sd, &hd);
    let ficheros: Vec<Value> = candidatas
        .iter()
        .map(|c| {
            let (existe, bytes) = match fs::metadata(c) {
                Ok(m) => (true, m.len()),
                Err(_) => (false, 0),
            };
            json!({
                "ruta": c.display().to_string(),
                "existe": existe,
                "bytes": bytes,
            })
        })
        .collect();
    let encontrado = token_github_disponible(&pref, &sd, &hd);
    let (ruta, token) = match encontrado {
        Some((p, t)) => (Some(p), Some(t)),
        None => (None, None),
    };
    let bytes_token = ruta
        .as_ref()
        .and_then(|p| fs::metadata(p).ok())
        .map(|m| m.len())
        .unwrap_or(0);
    let verificacion = if !validar {
        json!({"ok": true, "valido": null, "error": null, "validado": false})
    } else {
        match &token {
            Some(t) => verificar_github(t),
            None => {
                json!({"ok": false, "valido": false, "error": "no hay token de GitHub en ninguna ruta"})
            }
        }
    };
    json!({
        "ok": true,
        "prefijo": pref,
        "ficheros": ficheros,
        "ruta": ruta.map(|p| p.display().to_string()).unwrap_or_default(),
        "bytes": bytes_token,
        // La huella permite ver si el token CAMBIÓ sin mostrarlo nunca.
        "huella": token.as_ref().map(|t| huella16(t.as_bytes())).unwrap_or_default(),
        "verificacion": verificacion,
    })
}

/// Estado del canal (URLs públicas + destino de publicación).
pub fn canal_estado() -> Value {
    let sd = state_dir();
    let quick =
        crate::channel::read_url_file(Some(&sd), crate::channel::TUNNEL_URL).unwrap_or_default();
    let duck =
        crate::channel::read_url_file(Some(&sd), crate::channel::CHANNEL_URL).unwrap_or_default();
    let estado = crate::channel::read_channel_json(Some(&sd)).unwrap_or(json!({}));
    json!({
        "quick": quick,
        "duckdns": duck,
        "canonica": crate::channel::canonical_efectiva(),
        "estado": estado,
        "publico": crate::channel::public_payload(&estado),
    })
}

/// El parte consolidado de operaciones.
///
/// ⚠️ Deliberadamente **ligero**: NO incluye el barrido de `/proc` ni el
/// informe del motor de autorreparación (MEDIDO 2026-12-01: en el móvil con
/// 830 procesos ese barrido cuesta segundos y el móvil ya va con load 21).
/// El estado del stack y de la salud lo dan `/api/v2/stack` y
/// `/api/v2/diagnostico`, y la autorreparación se pide sólo cuando el
/// usuario pulsa «Reparar ahora».
pub fn estado() -> Value {
    json!({
        "ok": true,
        "generado": crate::webui::now_iso(),
        "drive": drive_estado(),
        "github": github_estado(false),
        "canal": canal_estado(),
        "stack": crate::stack::estado_json(&crate::stack::Config::del_entorno()),
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// Drive: autorizar + renovar
// ─────────────────────────────────────────────────────────────────────────────

/// Lee `client_id`/`client_secret` de la credencial guardada.
///
/// La credencial del móvil es pretty-printed (MEDIDO 2026-11-30): un parser
/// que exige `"clave":"valor"` sin espacios NO encuentra nada ⇒ aquí se
/// parsea el JSON de verdad (no con `sed`).
pub fn credencial_gdrive() -> Option<Value> {
    let sd = state_dir();
    let candidatas = crate::google_auth::credentials_candidates(Some(&sd));
    for c in candidatas {
        if let Ok(texto) = fs::read_to_string(&c) {
            if let Ok(v) = serde_json::from_str::<Value>(&texto) {
                if v.get("client_id").and_then(|x| x.as_str()).is_some() {
                    return Some(v);
                }
            }
        }
    }
    None
}

/// ¿La credencial tiene lo mínimo para renovar?  **Local**: no llama a Google.
pub fn credencial_utilizable(path: &Path) -> bool {
    let Ok(texto) = fs::read_to_string(path) else {
        return false;
    };
    let Ok(v) = serde_json::from_str::<Value>(&texto) else {
        return false;
    };
    let tiene = |k: &str| {
        v.get(k)
            .and_then(|x| x.as_str())
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
    };
    tiene("client_id") && tiene("client_secret") && tiene("refresh_token")
}

/// **Autorizar**: devuelve la URL que el usuario tiene que abrir en el
/// navegador para aprobar el acceso a Drive.
///
/// `redirect_uri` es opcional: si no se pasa, se usa el primero de la lista.
pub fn drive_autorizar(args: &Value) -> Value {
    let cred = credencial_gdrive();
    let client_id = args
        .get("client_id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or_else(|| {
            cred.as_ref()
                .and_then(|c| c.get("client_id"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_default();
    if client_id.is_empty() {
        return json!({
            "ok": false,
            "error": "no hay client_id de Google",
            "hint": "no se encontró la credencial de Drive; pega el client_id y el client_secret a mano",
            "redirect_uris": REDIRECT_URIS,
        });
    }
    let redirect_uri = elegir_redirect_uri(
        args.get("redirect_uri")
            .and_then(|v| v.as_str())
            .unwrap_or(""),
    );
    json!({
        "ok": true,
        "client_id": client_id,
        "redirect_uri": redirect_uri,
        "redirect_uris": REDIRECT_URIS,
        "scope": DRIVE_SCOPE,
        "auth_url": url_autorizacion(&client_id, &redirect_uri),
        "instrucciones": [
            "abre la URL en el navegador y aprueba el acceso",
            "Google redirige a un localhost que no existe: no pasa nada, es normal",
            "copia la URL COMPLETA de la barra de direcciones y pégala aquí",
        ],
    })
}

/// Canjea un código de autorización por tokens.
///
/// `Ok((json, redirect_uri))` si Google acepta; `Err(json)` con el detalle del
/// error si no.  **Aquí no se escribe nada en disco**: quien llama decide.
fn canjear_codigo(
    ag: &ureq::Agent,
    client_id: &str,
    client_secret: &str,
    code: &str,
    redirect_uri: &str,
) -> Result<(Value, String), Value> {
    let cuerpo = format!(
        "grant_type={}&code={}&client_id={}&client_secret={}&redirect_uri={}",
        urlencode("authorization_code"),
        urlencode(code),
        urlencode(client_id),
        urlencode(client_secret),
        urlencode(redirect_uri)
    );
    let resp = match ag
        .post(GOOGLE_TOKEN_URL)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("User-Agent", "MegaDaemon-ops")
        .send(cuerpo.as_bytes())
    {
        Ok(r) => r,
        Err(e) => {
            return Err(json!({"ok": false, "error": format!("no se pudo hablar con Google: {e}")}))
        }
    };
    let status = resp.status().as_u16();
    let texto = resp.into_body().read_to_string().unwrap_or_default();
    let v: Value = serde_json::from_str(&texto).unwrap_or(json!({}));
    if status != 200 {
        let err = v
            .get("error")
            .and_then(|x| x.as_str())
            .unwrap_or("error_desconocido")
            .to_string();
        let desc = v
            .get("error_description")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let mut hint = match err.as_str() {
            "redirect_uri_mismatch" => format!(
                "ese redirect_uri no está autorizado para este client_id; prueba con otro de la lista ({}). \
                 Si no hay ninguno, añade el que uses en la consola de Google Cloud.",
                REDIRECT_URIS.join(", ")
            ),
            "invalid_grant" => "el código ya se usó o ha caducado: pide uno nuevo".to_string(),
            _ => String::new(),
        };
        if hint.is_empty() {
            hint = desc.clone();
        }
        return Err(json!({
            "ok": false,
            "error": format!("Google respondió HTTP {status}: {err}"),
            "detalle": desc,
            "hint": hint,
            "redirect_uris": REDIRECT_URIS,
        }));
    }
    Ok((v, redirect_uri.to_string()))
}

/// **Renovar**: canjea el código pegado por un token nuevo, lo VERIFICA y
/// sólo entonces escribe la credencial (0600, atómico).
///
/// Si algo falla (código malo, `redirect_uri` no autorizado, red caída), **la
/// credencial anterior se conserva intacta**.
pub fn drive_renovar(args: &Value) -> Value {
    let pegado = args
        .get("code")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if pegado.trim().is_empty() {
        return json!({"ok": false, "error": "falta el código de autorización"});
    }
    let (code, redirect_de_url) = extraer_codigo(&pegado);
    if code.is_empty() {
        return json!({
            "ok": false,
            "error": "no se encontró el código en lo que has pegado",
            "hint": "pega el código (4/0Ab_c-d…) o la URL completa a la que te redirigió Google",
        });
    }
    // Candidatos de `redirect_uri` para el canje, en este orden:
    //   1. el **deducido de la URL pegada** (es el que Google usó de verdad),
    //      con y sin barra final;
    //   2. el que eligió el usuario en el desplegable de la UI;
    //   3. el primero de la lista, si no hay ninguno de los dos.
    let elegido = args
        .get("redirect_uri")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let candidatas = candidatas_redirect_uri(&redirect_de_url, &elegido);
    let redirect_uri = candidatas[0].clone();

    let cred = credencial_gdrive();
    let client_id = args
        .get("client_id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or_else(|| {
            cred.as_ref()
                .and_then(|c| c.get("client_id"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_default();
    let client_secret = args
        .get("client_secret")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or_else(|| {
            cred.as_ref()
                .and_then(|c| c.get("client_secret"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_default();
    if client_id.is_empty() {
        return json!({
            "ok": false,
            "error": "no hay client_id de Google",
            "hint": "pega el client_id y el client_secret a mano (la credencial guardada no los tiene)",
        });
    }

    // ── 1) Canje del código ────────────────────────────────────────────────
    // Se prueban las variantes del `redirect_uri` (con/sin barra final): si
    // Google dice `redirect_uri_mismatch`, se pasa a la siguiente; cualquier
    // otro error (código malo, red) se para ahí (no tiene sentido repetir).
    let ag = agente();
    let mut ultima_err = json!({});
    let mut v = json!({});
    let mut redirect_usado = redirect_uri.clone();
    let mut canjeado = false;
    for cand in &candidatas {
        match canjear_codigo(&ag, &client_id, &client_secret, &code, cand) {
            Ok((val, ru)) => {
                v = val;
                redirect_usado = ru;
                canjeado = true;
                break;
            }
            Err(err) => {
                let texto = err.get("error").and_then(|x| x.as_str()).unwrap_or("");
                let desajuste = texto.contains("redirect_uri_mismatch");
                ultima_err = err;
                redirect_usado = cand.clone();
                if !desajuste {
                    break;
                }
            }
        }
    }
    if !canjeado {
        let mut err = ultima_err.clone();
        if err.get("error").is_none() {
            err = json!({
                "ok": false,
                "error": "no se pudo canjear el código",
                "hint": "pega el código (4/0Ab_c-d…) o la URL completa a la que te redirigió Google",
            });
        }
        err["redirect_usado"] = json!(redirect_usado);
        err["redirect_uris"] = json!(candidatas);
        err["credencial_intacta"] = json!(true);
        return err;
    }

    // ── 2) Verificar el token NUEVO antes de escribir nada ─────────────────
    let access = v
        .get("access_token")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    if access.is_empty() {
        return json!({"ok": false, "error": "Google no devolvió access_token", "credencial_intacta": true});
    }
    let verif = verificar_drive(&access);
    if verif.get("valido").and_then(|v| v.as_bool()) != Some(true) {
        return json!({
            "ok": false,
            "error": "el token nuevo no sirve contra la API de Drive",
            "detalle": verif.get("error").and_then(|v| v.as_str()).unwrap_or(""),
            "credencial_intacta": true,
        });
    }
    let refresh = v
        .get("refresh_token")
        .and_then(|x| x.as_str())
        .map(|s| s.to_string())
        .or_else(|| {
            // Google no lo devuelve si el usuario ya había aprobado y no se
            // fuerza `prompt=consent`: en ese caso se conserva el anterior
            // (puede estar revocado, pero es lo que hay).
            cred.as_ref()
                .and_then(|c| c.get("refresh_token"))
                .and_then(|x| x.as_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_default();
    if refresh.is_empty() {
        return json!({
            "ok": false,
            "error": "Google no devolvió refresh_token",
            "hint": "repite la autorización con prompt=consent (la URL que se genera ya lo lleva)",
            "credencial_intacta": true,
        });
    }

    // ── 3) Escribir (atómico, 0600) ────────────────────────────────────────
    let sd = state_dir();
    let ruta = crate::google_auth::credentials_path(Some(&sd));
    let nueva = json!({
        "type": "authorized_user",
        "client_id": client_id,
        "client_secret": client_secret,
        "refresh_token": refresh,
        "token_uri": GOOGLE_TOKEN_URL,
        "universe_domain": "googleapis.com",
    });
    let bytes = match serde_json::to_string_pretty(&nueva) {
        Ok(s) => s.into_bytes(),
        Err(e) => return json!({"ok": false, "error": format!("no se pudo serializar: {e}")}),
    };
    if let Err(e) = crate::stack::escribir_atomico_bytes(&ruta, &bytes, 0o600) {
        return json!({"ok": false, "error": format!("no se pudo escribir la credencial: {e}")});
    }
    // El daemon adopta la credencial nueva YA (sin esperar al backoff).
    crate::google_auth::invalidate();

    json!({
        "ok": true,
        "verificado": true,
        "ruta": ruta.display().to_string(),
        "huella": huella16(&bytes),
        "bytes": bytes.len() as u64,
        "cuenta": verif.get("cuenta").and_then(|v| v.as_str()).unwrap_or(""),
        "redirect_uri": redirect_usado,
        "detalle": "el token nuevo está verificado contra la API de Drive y guardado con permisos 0600",
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// GitHub
// ─────────────────────────────────────────────────────────────────────────────

/// Guarda un token de GitHub nuevo: **primero se valida**, después se escribe.
pub fn github_token(args: &Value) -> Value {
    let token = args
        .get("token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if token.is_empty() {
        return json!({"ok": false, "error": "falta el token de GitHub"});
    }
    let verif = verificar_github(&token);
    if verif.get("valido").and_then(|v| v.as_bool()) != Some(true) {
        return json!({
            "ok": false,
            "error": verif.get("error").and_then(|v| v.as_str()).unwrap_or("el token no vale"),
            "token_guardado": false,
        });
    }
    let pref = prefijo();
    let sd = state_dir();
    // MEDIDO (2026-12-01): el watchdog del túnel busca el token en
    // `$PREFIXO/.gh_token`, `$PREFIXO/github.token`, `$STATE_DIR/.gh_token` y
    // `$STATE_DIR/github.token` (deploy/tunnel-watchdog.sh) ⇒ se escribe en
    // los DOS sitios (0600) para que el watchdog pueda publicar el canal solo.
    let rutas = vec![
        PathBuf::from(format!("{pref}/.gh_token")),
        PathBuf::from(format!("{sd}/.gh_token")),
    ];
    let mut escrita = Vec::new();
    for r in &rutas {
        match crate::stack::escribir_atomico_bytes(r, token.as_bytes(), 0o600) {
            Ok(()) => escrita.push(r.display().to_string()),
            Err(e) => {
                return json!({
                    "ok": false,
                    "error": format!("no se pudo escribir {}: {e}", r.display()),
                    "escritas": escrita,
                })
            }
        }
    }
    json!({
        "ok": true,
        "ruta": escrita.first().cloned().unwrap_or_default(),
        "rutas": escrita,
        "bytes": token.len() as u64,
        "huella": huella16(token.as_bytes()),
        "login": verif.get("login").and_then(|v| v.as_str()).unwrap_or(""),
        "scopes": verif.get("scopes").and_then(|v| v.as_str()).unwrap_or(""),
        "detalle": "token verificado contra api.github.com y guardado con permisos 0600",
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// Canal
// ─────────────────────────────────────────────────────────────────────────────

/// Publica el canal: en el paste (siempre) y en el repo (si hay token).
///
/// Exige `confirmar=true` (publica fuera del nodo).
pub fn canal_publicar(args: &Value) -> Value {
    let confirmar = args
        .get("confirmar")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !confirmar {
        return json!({
            "ok": false,
            "error": "hace falta confirmar=true para publicar el canal",
            "que": "paste público (paste.rs) + state/channel.json en el repo boolforge/megadaemon",
        });
    }
    let sd = state_dir();
    let quick = crate::channel::read_url_file(Some(&sd), crate::channel::TUNNEL_URL);
    let duck = crate::channel::read_url_file(Some(&sd), crate::channel::CHANNEL_URL);

    // 1) paste + estado local
    let paste = crate::channel::publish(Some(&sd), quick.as_deref(), duck.as_deref(), None, None);
    let paste_ok = paste.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);

    // 2) repo (respaldos estable)
    let pref = prefijo();
    let hd = home_dir();
    let token = token_github_disponible(&pref, &sd, &hd).map(|(_, t)| t);
    let repo = match &token {
        Some(t) => {
            let estado = crate::channel::read_channel_json(Some(&sd)).unwrap_or(json!({}));
            let publico = crate::channel::public_payload(&estado);
            let texto = serde_json::to_string_pretty(&publico).unwrap_or_default();
            crate::channel::publish_to_repo(
                "boolforge",
                "megadaemon",
                "state/channel.json",
                t,
                &texto,
            )
        }
        None => Some(json!({
            "ok": false,
            "error": "no_github_token",
            "hint": "planta el token de GitHub desde el panel de operaciones",
        })),
    };

    json!({
        "ok": paste_ok || repo.as_ref().map(|r| r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false)).unwrap_or(false),
        "paste": paste,
        "repo": repo,
        "estado": crate::channel::read_channel_json(Some(&sd)).unwrap_or(json!({})),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_codigo_pelado_se_usa_tal_cual() {
        let (code, redirect) = extraer_codigo("4/0Ab_c-dE123");
        assert_eq!(code, "4/0Ab_c-dE123");
        assert!(redirect.is_empty());
    }

    #[test]
    fn de_una_url_se_saca_el_codigo_y_el_redirect_uri() {
        let (code, redirect) =
            extraer_codigo("http://localhost:8080/?code=4/0Ab_XYZ&scope=drive&state=megadaemon");
        assert_eq!(code, "4/0Ab_XYZ");
        assert_eq!(redirect, "http://localhost:8080/");
    }

    #[test]
    fn una_url_con_fragmento_tambien_valida() {
        let (code, _) = extraer_codigo("http://localhost/#code=4/0Ab_FRAG&scope=drive");
        assert_eq!(code, "4/0Ab_FRAG");
    }

    #[test]
    fn lo_vacio_no_es_un_codigo() {
        let (code, _) = extraer_codigo("   ");
        assert!(code.is_empty());
    }

    #[test]
    fn el_redirect_uri_preferido_solo_si_esta_autorizado() {
        assert_eq!(
            elegir_redirect_uri("http://localhost:3000"),
            "http://localhost:3000"
        );
        // Uno inventado NO vale: se cae al primero de la lista.
        assert_eq!(elegir_redirect_uri("http://inventado"), "http://localhost");
        assert_eq!(elegir_redirect_uri(""), "http://localhost");
    }

    #[test]
    fn las_candidatas_de_redirect_uri_priorizan_la_url_pegada() {
        // Lo pegado manda (es lo que Google usó), con y sin barra final.
        let c = candidatas_redirect_uri("http://localhost:8080/", "http://localhost:3000");
        assert_eq!(c[0], "http://localhost:8080/");
        assert_eq!(c[1], "http://localhost:8080");
        assert!(c.contains(&"http://localhost:3000".to_string()));
        // Sin URL pegada, el elegido del desplegable es el primero.
        let c = candidatas_redirect_uri("", "http://localhost:3000");
        assert_eq!(c[0], "http://localhost:3000");
        // Sin nada: el primero de la lista.
        let c = candidatas_redirect_uri("", "");
        assert_eq!(c, vec!["http://localhost"]);
    }

    #[test]
    fn el_redirect_uri_se_prueba_con_y_sin_barra_final() {
        // Google redirige con barra aunque lo autorizado no la tenga.
        assert_eq!(
            variantes_redirect_uri("http://localhost:8080/"),
            vec!["http://localhost:8080/", "http://localhost:8080"]
        );
        assert_eq!(
            variantes_redirect_uri("http://localhost:8080"),
            vec!["http://localhost:8080", "http://localhost:8080/"]
        );
        // Sin puerto también son dos URIs distintas para Google.
        assert_eq!(
            variantes_redirect_uri("http://localhost"),
            vec!["http://localhost", "http://localhost/"]
        );
        assert!(variantes_redirect_uri("   ").is_empty());
    }

    #[test]
    fn la_url_de_autorizacion_lleva_el_scope_y_el_prompt() {
        let u = url_autorizacion("123.apps.googleusercontent.com", "http://localhost");
        assert!(u.contains("client_id=123.apps.googleusercontent.com"));
        assert!(u.contains("access_type=offline"));
        assert!(u.contains("prompt=consent"));
        assert!(u.contains("scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fdrive"));
    }

    #[test]
    fn el_hosts_yml_de_gh_da_el_token() {
        let y = "github.com:\n    user: boss\n    oauth_token: ghp_MARCADOR_1234\n";
        assert_eq!(token_de_hosts_yml(y).as_deref(), Some("ghp_MARCADOR_1234"));
        assert!(token_de_hosts_yml("github.com:\n    user: boss\n").is_none());
    }

    #[test]
    fn la_huella_no_revela_el_contenido() {
        let h = huella16(b"ghp_secreto");
        assert_eq!(h.len(), 16);
        assert!(!h.contains("secreto"));
    }

    #[test]
    fn las_candidatas_de_github_incluyen_el_prefijo_del_movil() {
        let c = candidatos_github(
            "/data/adb/megadaemon",
            "/data/adb/megadaemon/state",
            "/root",
        );
        assert!(c
            .iter()
            .any(|p| p.display().to_string() == "/data/adb/megadaemon/.gh_token"));
        assert!(c
            .iter()
            .any(|p| p.display().to_string().ends_with("hosts.yml")));
    }

    #[test]
    fn urlencode_escapa_lo_que_hace_falta() {
        assert_eq!(urlencode("a b&c=d"), "a%20b%26c%3Dd");
        assert_eq!(urlencode("abcXYZ019-_.~"), "abcXYZ019-_.~");
    }
}
