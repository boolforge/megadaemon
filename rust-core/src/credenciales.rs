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
        v["estado"] = json!(if motivo.contains("invalid_grant") || motivo.contains("revoked") {
            "revocada"
        } else {
            "renovacion_fallida"
        });
        v["ultimo_error"] = json!(motivo);
    } else {
        v["motivo"] = json!("la credencial está presente; pulsa «Comprobar» para ver si Google la acepta");
    }
    // Lo que se sabía de la última verificación (puede ser viejo: se dice).
    if let Some(e) = drive_guardado.get("estado").and_then(|x| x.as_str()) {
        let ts = drive_guardado.get("ts").and_then(|x| x.as_u64()).unwrap_or(0);
        if ts > 0 {
            v["verificado"] = json!(e == "ok");
            v["verificado_ts"] = json!(ts);
            // MEDIDO (2026-12-01): el error de renovación guardado es el ÚLTIMO
            // intento del daemon, y puede ser VIEJO: si la credencial se
            // cambió después (o se verificó contra la API más tarde que el
            // fallo), el error ya no describe el fichero de ahora.  Sin esto,
            // después de autorizar Drive desde la web la UI seguía diciendo
            // "REVOCADA" (el error viejo ganaba).
            let guardado_sha = drive_guardado.get("sha16").and_then(|x| x.as_str()).unwrap_or("");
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
    v["formato"] = json!(if bytes >= 40 { "parece un PAT" } else { "NO parece un PAT" });
    v["motivo"] = json!("presente; pulsa «Comprobar» para ver si la API lo acepta");
    if let Some(e) = gh_guardado.get("estado").and_then(|x| x.as_str()) {
        let ts = gh_guardado.get("ts").and_then(|x| x.as_u64()).unwrap_or(0);
        if ts > 0 {
            v["verificado"] = json!(e == "ok");
            v["verificado_ts"] = json!(ts);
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
pub fn drive_autorizar() -> Value {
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
    let url = match crate::google_auth::build_pkce_auth_url(
        &client_id,
        if client_secret.is_empty() {
            None
        } else {
            Some(client_secret.as_str())
        },
        AUTH_URL,
        crate::google_auth::TOKEN_URL,
        REDIRECT_URL,
        SCOPES,
    ) {
        Ok((u, verifier, csrf)) => {
            // El verifier y el CSRF se guardan: el canje del código los
            // necesita (PKCE).
            let pend = json!({
                "verifier": verifier,
                "csrf": csrf,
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
        "redirect_uri": REDIRECT_URL,
    })
}

/// Intercambia el código pegado por un token, lo VERIFICA y lo guarda.
pub fn drive_codigo(codigo: &str) -> Value {
    let codigo = codigo.trim();
    // El jefe pega el `code` o la URL entera: se queda con el `code`.
    let codigo = if codigo.contains("code=") {
        codigo
            .split("code=")
            .nth(1)
            .unwrap_or("")
            .split('&')
            .next()
            .unwrap_or("")
    } else {
        codigo
    };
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
    let path = cred_path();
    let client_id = leer_campo(&path, "client_id").unwrap_or_default();
    let client_secret = leer_campo(&path, "client_secret").unwrap_or_default();

    // ── El canje (oauth2 5.0, con PKCE) ─────────────────────────────────────
    let token = canjear_codigo(&client_id, &client_secret, codigo, &verifier);
    let token = match token {
        Ok(t) => t,
        Err(e) => {
            return json!({
                "ok": false,
                "error": "no_se_pudo_canjear",
                "motivo": e,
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
) -> Result<Value, String> {
    use oauth2::basic::BasicClient;
    use oauth2::{
        AuthorizationCode, ClientId, ClientSecret, PkceCodeVerifier, TokenResponse, TokenUrl,
    };

    let mut client = BasicClient::new(ClientId::new(client_id.to_string()))
        .set_token_uri(TokenUrl::new(crate::google_auth::TOKEN_URL.to_string()).map_err(|e| e.to_string())?);
    if !client_secret.is_empty() {
        client = client.set_client_secret(ClientSecret::new(client_secret.to_string()));
    }
    let mut req = client.exchange_code(AuthorizationCode::new(codigo.to_string()));
    if !verifier.is_empty() {
        req = req.set_pkce_verifier(PkceCodeVerifier::new(verifier.to_string()));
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
                "motivo": format!("la API de GitHub lo acepta ({})", user),
                "ts": crate::webui::now_epoch(),
            });
            let drive = estado_guardado().get("drive").cloned().unwrap_or(Value::Null);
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
    v.get(campo)
        .and_then(|x| x.as_str())
        .map(|s| s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_estado_no_filtra_el_secreto() {
        let v = estado();
        let texto = v.to_string();
        // Ni el refresh_token ni el PAT pueden aparecer en el estado.
        assert!(!texto.contains("refresh_token"), "el estado lleva el secreto");
        assert!(!texto.contains("client_secret"), "el estado lleva el secreto");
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
}
