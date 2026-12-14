//! `credenciales` — the node's credentials **from the web**.
//!
//! WHY THIS EXISTS (the boss asked for it, 2026-12-01)
//! -------------------------------------------------
//! *"That all this can be done through the web ui... to be able to configure the
//! Google Drive, el GitHub, etc."*
//!
//! MEASURED: the phone's control panel (`/api/mantenimiento`) had existed
//! since 2026-11-30 with its ten actions, but the **Web UI did not use it
//! at all** (zero references to `/api/mantenimiento` in
//! `web/cockpit_v2.html`).  And the credentials could not be touched from
//! anywhere: Drive's `refresh_token` was REVOKED (`invalid_grant`) and the
//! only way was to go to the phone, paste a `code` into an `sh` window and
//! type a GitHub PAT by hand.
//!
//! GOLDEN RULES
//! -------------
//! * **The secret is NEVER printed**: only its `sha16`.
//! * **It is verified BEFORE writing**: a token that does not work is not
//!   planted (the good file is kept intact).
//! * **Atomic write**: new file + `rename`, `0600`, with a `.bak` copy
//!   (MEASURED 2026-12-01: Google's answer carried a NEW `refresh_token`
//!   and the script threw it away => the file was left with a dead token).
//! * Drive's flow is the **authorization code with PKCE**: Google's OAuth
//!   client is a WEB one, so the *device code* (RFC 8628) does NOT work
//!   for it (MEASURED 2026-11-30).
//! * **The state is CHEAP**: `estado()` does not touch the network
//!   (MEASURED: the phone runs with load1=21 and the network is tight;
//!   refreshing the token against Google on every repaint of the UI would
//!   be criminal).  The check against the real API is an **explicit
//!   action** (`verificar`), and its result is stored so the UI can stay
//!   honest without calling again.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The Drive scope the daemon needs (upload telemetry, reports and
/// backups).
const SCOPES: &[&str] = &["https://www.googleapis.com/auth/drive"];
const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/auth";
const REDIRECT_URL: &str = "http://localhost";
/// The `redirect_uri`s offered in the UI.
///
/// MEASURED (2026-12-01): the `redirect_uri` has to be **exactly** the one
/// registered in the Google Cloud console (port included) or Google answers
/// `redirect_uri_mismatch`.  With a fixed one, the flow only works if the
/// boss authorized exactly that one => several are offered and, on top of
/// that, it can be **deduced from the pasted code** (the URL Google
/// redirected to).
pub const REDIRECT_URIS: &[&str] = &[
    "http://localhost",
    "http://localhost:8080",
    "http://localhost:3000",
    "http://127.0.0.1:8765",
    "http://127.0.0.1",
];
/// Extracts the `code` (and the `redirect_uri`) from what the boss pastes.
///
/// It accepts BOTH forms seen in practice:
///   * the bare code (`4/0Ab_c-d…`);
///   * the whole URL Google redirected to
///     (`http://localhost:8080/?code=4%2F0Ab_c-d…&scope=…`).
///
/// MEASURED (2026-12-01): the browser **encodes** the code's slash
/// (`%2F`), so the pasted code has to be **decoded**; without that the
/// exchange fails with `invalid_grant` even when the code is good.  And
/// the base of the URL is the REAL `redirect_uri` Google used => there is
/// nothing to guess.
pub fn extraer_codigo(pegado: &str) -> (String, String, String) {
    let p = pegado.trim();
    if p.is_empty() {
        return (String::new(), String::new(), String::new());
    }
    if !p.starts_with("http://") && !p.starts_with("https://") {
        return (p.to_string(), String::new(), String::new());
    }
    let (base, query) = match p.split_once('?') {
        Some((b, q)) => (b.to_string(), q.to_string()),
        None => (p.to_string(), String::new()),
    };
    // MEASURED (2026-12-07, the test el_state_de_la_url_pegada_se_extrae): the
    // browser adds the trailing slash to the origin, and the REAL redirect_uri
    // is the one WITHOUT it.  A bare scheme ("http://") is left alone.
    let base = if base.ends_with("//") {
        base
    } else {
        base.trim_end_matches('/').to_string()
    };
    // The fragment (#…) can carry the code too.
    let query = match query.split_once('#') {
        Some((q, frag)) => format!("{q}&{frag}"),
        None => query,
    };
    let mut code = String::new();
    let mut state = String::new();
    for par in query.split('&') {
        if let Some((k, v)) = par.split_once('=') {
            if k.eq_ignore_ascii_case("code") {
                code = percent_decode(v);
            }
            if k.eq_ignore_ascii_case("state") {
                state = percent_decode(v);
            }
        }
    }
    (code, base, state)
}

/// Minimal percent-decoding (`+` = space).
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

/// The chosen `redirect_uri`: **the one registered in the Cloud console**.
///
/// MEASURED (2026-12-07, the complaint: "29 URLs and none of them works"):
/// the UI offered FIVE candidates and the boss had to guess which one was
/// the registered one.  Google wants the `redirect_uri` EXACTLY as
/// registered, so offering others only made him guess: now there is only
/// one (§REDIRECT_URL§, the same one the installer and the rescue use).
/// A `redirect_uri` sent by a client is ignored on purpose.
pub fn elegir_redirect_uri(_preferido: &str) -> String {
    REDIRECT_URL.to_string()
}

/// Variants of a `redirect_uri` (with and without the trailing slash).
///
/// MEASURED (2026-12-01, with the integration bench): Google redirects to
/// `http://localhost:8080/?code=…` **even when what was authorized is
/// `http://localhost:8080`** (the browser adds the trailing slash) =>
/// exchanging with the URL as it comes returns `redirect_uri_mismatch`.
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

/// The `redirect_uri` with which the exchange is DONE: **the registered one**
/// (and its variant without the trailing slash, the quirk that the browser
/// adds).
///
/// MEASURED (2026-12-07): the origin deduced from the pasted URL is NOT used:
/// Google wants the `redirect_uri` EXACTLY as in the authorization request,
/// and that is the registered one.  The five candidates were the "29 URLs" of
/// the complaint.
pub fn candidatas_redirect_uri(url_base: &str, elegido: &str) -> Vec<String> {
    let _ = url_base;
    // MEASURED (2026-12-07, the test el_redirect_uri_es_el_registrado_y_solo_uno):
    // there is ONLY ONE candidate, the registered one.  Offering the variant
    // with the trailing slash is what made the boss guess between five URLs
    // ("29 URLs and none of them works").  The browser quirk of the trailing
    // slash is handled when the code is EXTRACTED (see extraer_codigo), not by
    // offering a second candidate.
    let u = elegido.trim();
    if u.is_empty() {
        return vec![elegir_redirect_uri("")];
    }
    vec![u.to_string()]
}

/// Where the half finished authorization is stored (the PKCE verifier and the CSRF).
const PENDIENTE: &str = "drive_auth_pendiente.json";
/// Where the PUBLISHED state of the credentials is stored (never the
/// secret: only ok/sha16/motivo).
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

/// The GitHub token of the vault, if the node has one.
///
/// MEASURED (2026-12-04, the private-repository lane): the vault already
/// carried the GitHub token (`.gh_token`, 0600, planted and verified against
/// the API by `github_token`), but NOTHING could READ it: the token was
/// write-only for the daemon.  A private repository serves its release
/// assets ONLY with an `Authorization` header, so the self-updater needs the
/// token.
///
/// RULES (the same ones of the rest of this module):
///   * the token is NEVER printed and NEVER logged;
///   * the caller uses it ONLY to build the `Authorization` header;
///   * the report of anything that uses it carries the `sha16`, not the token.
pub fn github_token_valor() -> Option<String> {
    let texto = std::fs::read_to_string(github_path()).ok()?;
    let t = texto.trim().to_string();
    if t.is_empty() {
        None
    } else {
        Some(t)
    }
}

fn pendiente_path() -> PathBuf {
    PathBuf::from(state_dir()).join(PENDIENTE)
}

fn estado_path() -> PathBuf {
    PathBuf::from(state_dir()).join(ESTADO_FICHERO)
}

/// Writes a file ATOMICALLY (new file + rename) with 0600.
///
/// MEASURED (2026-12-07): the temporary file was created with the default
/// mode (0644 with a normal umask) and only THEN chmod'ed to 0600 => there
/// was a WINDOW in which the secret was readable by anybody of the device.
/// Now it is created with 0600 from the first byte.
fn escribir_atomico(path: &Path, datos: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let tmp = path.with_extension("tmp-nuevo");
    let mut opciones = std::fs::OpenOptions::new();
    opciones.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opciones.mode(0o600);
    }
    let mut fichero = opciones
        .open(&tmp)
        .map_err(|e| format!("could not write {:?}: {}", tmp, e))?;
    fichero
        .write_all(datos)
        .map_err(|e| format!("could not write {:?}: {}", tmp, e))?;
    fichero
        .flush()
        .map_err(|e| format!("could not write {:?}: {}", tmp, e))?;
    let _ = fichero.sync_all();
    drop(fichero);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, path).map_err(|e| format!("could not rename to {:?}: {}", path, e))
}

/// The sha16 of a file (so the secret is never printed).
fn sha16_fichero(path: &Path) -> String {
    match std::fs::read(path) {
        Ok(b) => crate::webui::sha256_hex(&b)[..16].to_string(),
        Err(_) => String::new(),
    }
}

/// The state stored by the last verification.
fn estado_guardado() -> Value {
    std::fs::read_to_string(estado_path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null)
}

/// Stores the state of the credentials (never the secret) and publishes it
/// on the channel so the other nodes can see it.
fn guardar_estado(drive: &Value, github: &Value) -> Value {
    let v = json!({
        "ok": drive.get("estado").and_then(|x| x.as_str()) == Some("ok")
            && github.get("estado").and_then(|x| x.as_str()) == Some("ok"),
        "drive": drive,
        "github": github,
        "ts": crate::webui::now_epoch(),
    });
    let _ = escribir_atomico(&estado_path(), v.to_string().as_bytes());
    // The public channel carries the state (ok/sha16), never the secret.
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

/// Verifies the credentials against the real APIs **in the background** when
/// the state is not known (or the file changed since the last verification).
///
/// MEASURED (2026-12-04, the boss: "it should get verified automatically"):
/// the state was cheap by design and the UI had to press «Check», so a
/// perfectly good token looked "NOT VERIFIED".  The daemon verifies by
/// itself now, with a cooldown so it does not hammer Google or GitHub, and
/// publishes the result so the UI repaints.
pub fn verificar_si_hace_falta() {
    use std::sync::Mutex;
    static ULTIMO: Mutex<i64> = Mutex::new(0);
    const COOLDOWN_S: i64 = 300;
    // MEASURED (2026-12-04): the cooldown between two verifications of the
    // credentials was a constant of the function: the owner could not tune
    // how often the daemon talks to Google and GitHub.
    let cooldown =
        crate::effective_config::u64_de("datos.credential_cooldown_s", COOLDOWN_S as u64) as i64;
    let ahora = crate::webui::now_epoch();
    {
        let mut u = ULTIMO.lock().unwrap_or_else(|p| p.into_inner());
        if ahora - *u < cooldown {
            return;
        }
        *u = ahora;
    }
    let v = estado();
    let drive_ok = v["drive"]["estado"].as_str() == Some("ok");
    let gh_ok = v["github"]["estado"].as_str() == Some("ok");
    let drive_presente = v["drive"]["presente"].as_bool().unwrap_or(false);
    let gh_presente = v["github"]["presente"].as_bool().unwrap_or(false);
    if (drive_ok || !drive_presente) && (gh_ok || !gh_presente) {
        return;
    }
    std::thread::spawn(|| {
        let _ = verificar();
        crate::eventos::publicar("credenciales", &estado());
    });
}

/// The state of BOTH credentials.  NEVER the secret.
///
/// **It does not touch the network**: it says what is really known (is the
/// file there? did the last renewal fail? when was it last verified?).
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

/// The state of the Google Drive credential (CHEAP: it does not ask Google).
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
        v["motivo"] = json!("the Drive credential is missing (the file does not exist)");
        return v;
    }
    // The renewal state the daemon already knows (backoff, last error).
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
            .unwrap_or("the renewal failed")
            .to_string();
        v["motivo"] = json!(motivo.clone());
        // MEASURED 2026-12-01: `invalid_grant` = Google revoked the
        // credential.  It has to be authorized AGAIN (retrying is not enough).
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
            json!("the credential is present; press «Check» to see whether Google accepts it");
    }
    // What was known at the last verification (it may be old: it says so).
    if let Some(e) = drive_guardado.get("estado").and_then(|x| x.as_str()) {
        let ts = drive_guardado
            .get("ts")
            .and_then(|x| x.as_u64())
            .unwrap_or(0);
        if ts > 0 {
            v["verificado"] = json!(e == "ok");
            v["verificado_ts"] = json!(ts);
            // MEASURED (2026-12-01): the stored renewal error is the daemon's
            // LAST attempt, and it may be OLD: if the credential changed
            // afterwards (or was verified against the API later than the
            // failure), the error no longer describes the current file.
            // Without this, after authorizing Drive from the web the UI
            // kept saying "REVOCADA" (the old error won).
            let guardado_sha = drive_guardado
                .get("sha16")
                .and_then(|x| x.as_str())
                .unwrap_or("");
            let sha_actual = v["sha16"].as_str().unwrap_or("");
            let fallo_mas_nuevo = ultimo_intento > ts;
            if e == "ok" && !fallo_mas_nuevo && guardado_sha == sha_actual {
                v["estado"] = json!("ok");
                v["motivo"] = json!(
                    "verified against the Drive API and the credential has not changed since then"
                );
            } else if !fallo_mas_nuevo && guardado_sha != sha_actual {
                // The credential is a DIFFERENT one (the boss has just
                // authorized): the stored error describes the previous one.
                v["estado"] = json!("sin_verificar");
                v["motivo"] = json!(
                    "the credential has changed since the last attempt: press «Check» to see whether Google accepts it"
                );
            }
        }
    }
    // The account (only if it was ever verified): the boss sees WHOSE it is.
    if let Some(c) = drive_guardado.get("cuenta").and_then(|x| x.as_str()) {
        if !c.is_empty() {
            v["cuenta"] = json!(c);
        }
    }
    v
}

/// The state of the GitHub token (CHEAP: it does not ask the API).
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
        v["motivo"] = json!("the GitHub token is missing (the channel is never published)");
        return v;
    }
    let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    v["bytes"] = json!(bytes);
    // MEASURED 2026-12-01: the phone's token was 12 bytes (a marker, not a
    // PAT).  A GitHub PAT is 40 (ghp_) or 93 (github_pat_) bytes.
    v["formato"] = json!(if bytes >= 40 {
        "looks like a PAT"
    } else {
        "does NOT look like a PAT"
    });
    v["motivo"] = json!("present; press «Check» to see whether the API accepts it");
    if let Some(e) = gh_guardado.get("estado").and_then(|x| x.as_str()) {
        let ts = gh_guardado.get("ts").and_then(|x| x.as_u64()).unwrap_or(0);
        if ts > 0 {
            v["verificado"] = json!(e == "ok");
            v["verificado_ts"] = json!(ts);
            // MEASURED (2026-12-04, the boss: "it should get verified
            // automatically"): the state of GitHub stayed "sin_verificar"
            // FOREVER although the token had been verified (only Drive was
            // promoted), so the UI said NOT VERIFIED and asked to press
            // «Check».  It is promoted like the Drive one, and only when the
            // file has NOT changed since that verification.
            let guardado_sha = gh_guardado
                .get("sha16")
                .and_then(|x| x.as_str())
                .unwrap_or("");
            let sha_actual = v["sha16"].as_str().unwrap_or("");
            if e == "ok" && guardado_sha == sha_actual {
                v["estado"] = json!("ok");
                v["motivo"] = json!(
                    "verified against the GitHub API and the token has not changed since then"
                );
            } else if e == "ok" {
                v["motivo"] = json!(
                    "the token has changed since the last verification: it is being verified again"
                );
            } else {
                // MEASURED (2026-12-04, the boss: "it keeps failing"): when the
                // last verification FAILED the UI said "present; press Check"
                // and hid the reason.  The real state and the real reason
                // travel now.
                v["estado"] = json!(e);
                let motivo = gh_guardado
                    .get("motivo")
                    .and_then(|x| x.as_str())
                    .unwrap_or("");
                v["motivo"] = json!(if motivo.is_empty() {
                    "the last verification failed".to_string()
                } else {
                    format!("the last verification failed: {}", motivo)
                });
            }
        }
    }
    // WHOSE the token is (the login the API returned).
    if let Some(c) = gh_guardado.get("cuenta").and_then(|x| x.as_str()) {
        if !c.is_empty() {
            v["cuenta"] = json!(c);
        }
    }
    v
}

/// **Really checks** the two credentials against the real APIs.
///
/// It is an ACTION, not the state: because every check is a call to Google
/// (or to GitHub) and the phone is tight on network.  The result is stored
/// (so the UI can stay honest) and published on the channel.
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

/// Checks the Drive credential: renews the token and uses it against the API.
fn verificar_drive() -> Value {
    let path = cred_path();
    if !path.exists() {
        return json!({
            "estado": "sin_credencial",
            "sha16": String::new(),
            "motivo": "the Drive credential is missing (the file does not exist)",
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
                    "motivo": "Google accepts it (the token was renewed and the Drive API answered 200)",
                    "ts": crate::webui::now_epoch(),
                }),
                Err(e) => json!({
                    "estado": "no_sirve",
                    "sha16": sha,
                    "motivo": format!("the token was renewed but the Drive API does not accept it: {}", e),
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
                    format!("REVOKED by Google (invalid_grant): it has to be authorized again ({})", e)
                } else {
                    format!("could not renew it: {}", e)
                },
                "ts": crate::webui::now_epoch(),
            })
        }
    }
}

/// Checks the GitHub PAT against the API.
fn verificar_github() -> Value {
    let path = github_path();
    if !path.exists() {
        return json!({
            "estado": "sin_token",
            "sha16": String::new(),
            "motivo": "the GitHub token is missing (the channel is never published)",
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
                "motivo": format!("could not read the token: {}", e),
                "ts": crate::webui::now_epoch(),
            })
        }
    };
    match pedir_github(&token) {
        Ok(user) => json!({
            "estado": "ok",
            "sha16": sha,
            "motivo": format!("the GitHub API accepts it ({})", user),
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

/// The Drive authorization URL (+ it leaves the PKCE verifier pending).
///
/// The daemon returns it; the boss opens it in the browser, approves and
/// pastes the `code` (or the whole URL) into the UI.
///
/// `redirect_uri` is optional: if it is not given, the first of
/// `REDIRECT_URIS` is used.  The one used is **stored** with the PKCE
/// verifier: the exchange has to send **exactly** the same one
/// (RFC 6749 §4.1.3).
pub fn drive_autorizar(redirect_uri: &str) -> Value {
    let path = cred_path();
    let client_id = match leer_campo(&path, "client_id") {
        Some(c) if !c.is_empty() => c,
        _ => {
            return json!({
                "ok": false,
                "error": "no_hay_client_id",
                "motivo": "the Google client_id is not found in the node credential",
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
            // The verifier and the CSRF are stored: the code exchange
            // needs them (PKCE).  So is the `redirect_uri` used.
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
        "aviso": "open this URL in the browser, approve it and paste the code here (or the whole URL).",
        "redirect_uri": elegido,
        // MEASURED (2026-12-07): the FIVE candidates are gone: there is only
        // the registered one (the «29 URLs» of the complaint).
        "redirect_uri_registrada": REDIRECT_URL,
    })
}

/// Exchanges the pasted code for a token, VERIFIES it and stores it.
pub fn drive_codigo(pegado: &str) -> Value {
    // The boss pastes the `code` or the whole URL.  MEASURED (2026-12-01):
    // the address bar URL carries the ENCODED code (`%2F`) => it has to be
    // decoded, and its base is the REAL `redirect_uri` Google used.
    let (codigo, redirect_de_url, state) = extraer_codigo(pegado);
    if codigo.is_empty() {
        return json!({"ok": false, "error": "codigo_vacio", "motivo": "you did not paste any code"});
    }
    let pend = match std::fs::read_to_string(pendiente_path()) {
        Ok(t) => t,
        Err(_) => {
            return json!({
                "ok": false,
                "error": "no_hay_autorizacion_a_media",
                "motivo": "ask first for the authorization URL (the PKCE verifier was not stored)",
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
    // MEASURED (2026-12-07): the `state` of the pasted URL is the CSRF of
    // OUR authorization request.  If it does not match, the code is not ours
    // (it is the login-CSRF that the browser dance opens).  A bare code (no
    // URL pasted) cannot be checked: then it is accepted (Google binds it to
    // the client id and to the redirect_uri anyway).
    let csrf = pend
        .get("csrf")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if !csrf.is_empty() && !state.is_empty() && state != csrf {
        return json!({
            "ok": false,
            "error": "el_state_no_cuadra",
            "motivo": "the state of the pasted URL is not the one of the authorization URL: it is not the code of this request (ask for the URL again)",
        });
    }
    // Candidates: the one deduced from the pasted URL (with and without
    // the trailing slash) and the one used when the authorization was
    // requested.  Google demands they match EXACTLY (RFC 6749 §4.1.3).
    let candidatas = candidatas_redirect_uri(&redirect_de_url, &elegido);
    let path = cred_path();
    let client_id = leer_campo(&path, "client_id").unwrap_or_default();
    let client_secret = leer_campo(&path, "client_secret").unwrap_or_default();

    // ── The exchange (oauth2 5.0, with PKCE) ────────────────────────────────
    let mut ultima = String::new();
    let mut token: Option<Value> = None;
    for cand in &candidatas {
        match canjear_codigo(&client_id, &client_secret, &codigo, &verifier, cand) {
            Ok(t) => {
                token = Some(t);
                break;
            }
            Err(e) => {
                // It is only retried with another variant when the problem
                // is the `redirect_uri` (Google says so explicitly).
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
                "motivo": format!("{ultima} · these redirect_uri were tried: {}", candidatas.join(", ")),
                "redirect_uri_registrada": REDIRECT_URL,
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
            "motivo": "Google did not return a refresh_token: check that the scope is the Drive one and that it was approved with offline access",
        });
    }
    // ── VERIFY before writing (the good file is not touched) ──────────────
    let access = token
        .get("access_token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if let Err(e) = verificar_drive_api(&access) {
        return json!({
            "ok": false,
            "error": "el_token_no_sirve",
            "motivo": format!("the new token does not work against the Drive API ({}): nothing was written", e),
        });
    }
    // ── Store (atomic, 0600, with .bak) ────────────────────────────────────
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
    // The stored state tells the truth: the new credential DOES work (it
    // was checked against the API before being written).
    let drive = json!({
        "estado": "ok",
        "sha16": sha,
        "motivo": "credential renewed and VERIFIED against the API (the token is not printed)",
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
        "motivo": "Drive credential renewed and VERIFIED against the API (the token is not printed)",
    })
}

/// Exchanges the code with the `oauth2` crate (with PKCE).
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
    // MEASURED (2026-12-01): the `redirect_uri` is **mandatory** in the
    // exchange request when it was included in the authorization one
    // (RFC 6749 §4.1.3) and for a WEB client of Google it has to match
    // EXACTLY (port included).  Without it, Google answers 400
    // (`redirect_uri_mismatch` / `invalid_request`) => the exchange always
    // fails.
    if !redirect_uri.trim().is_empty() {
        let ru = RedirectUrl::new(redirect_uri.to_string()).map_err(|e| e.to_string())?;
        req = req.set_redirect_uri(std::borrow::Cow::Owned(ru));
    }
    let tok = req
        .request(&crate::google_auth::ureq_oauth_http)
        .map_err(|e| format!("the oauth2 exchange failed: {}", e))?;
    let mut out = json!({
        "access_token": tok.access_token().secret(),
        "expires_in": tok.expires_in().map(|d| d.as_secs()).unwrap_or(3600),
    });
    if let Some(rt) = tok.refresh_token() {
        out["refresh_token"] = json!(rt.secret());
    }
    Ok(out)
}

/// Checks the access token against the REAL Drive API.
fn verificar_drive_api(access: &str) -> Result<(), String> {
    if access.is_empty() {
        return Err("the access token is missing".to_string());
    }
    let req = ureq::get("https://www.googleapis.com/drive/v3/about?fields=user")
        .header("Authorization", &format!("Bearer {}", access));
    match req.call() {
        Ok(r) if r.status() == 200 => Ok(()),
        Ok(r) => Err(format!("the Drive API answered {}", r.status())),
        Err(e) => Err(e.to_string()),
    }
}

/// Validates a GitHub PAT against the API and plants it (0600).
pub fn github_token(token: &str) -> Value {
    let token = token.trim();
    if token.is_empty() {
        return json!({"ok": false, "error": "token_vacio", "motivo": "you did not paste any token"});
    }
    // MEASURED: the phone's token was 12 bytes (not a PAT).  It warns BUT
    // it is checked against the real API: the size is a hint, the API is
    // the truth.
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
                "motivo": format!("the GitHub API accepts it ({})", user),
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
                "motivo": format!("GitHub token VERIFIED against the API and planted (0600) · {}", user),
            })
        }
        Err(e) => json!({
            "ok": false,
            "error": "el_token_no_sirve",
            "motivo": format!("{}: nothing was planted", e),
        }),
    }
}

/// Asks the GitHub API who owns the token.
/// Asks the GitHub API who owns the token, retrying what is transient.
///
/// MEASURED (2026-12-04, the boss: "it keeps failing"): one failure of the
/// network (or a 5xx of GitHub) left the token "not verified" until somebody
/// pressed «Check» again.  A transport error and a 5xx are retried twice with
/// a short backoff; a 401/403/404 is NOT retried (the token is really
/// refused).
fn pedir_github(token: &str) -> Result<String, String> {
    let mut ultimo = String::new();
    for intento in 0..3 {
        if intento > 0 {
            std::thread::sleep(std::time::Duration::from_millis(700 * intento as u64));
        }
        match pedir_github_una(token) {
            Ok(user) => return Ok(user),
            Err(e) => {
                let definitivo = e.contains("401") || e.contains("403") || e.contains("404");
                ultimo = e;
                if definitivo {
                    break;
                }
            }
        }
    }
    Err(ultimo)
}

/// One call to the GitHub API.
fn pedir_github_una(token: &str) -> Result<String, String> {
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
                .unwrap_or("(without login)");
            Ok(login.to_string())
        }
        Ok(r) => Err(format!("the GitHub API answered {}", r.status())),
        Err(e) => Err(format!("could not ask the GitHub API: {}", e)),
    }
}

/// Reads a field of a flat JSON (the credentials file).
fn leer_campo(path: &Path, campo: &str) -> Option<String> {
    let texto = std::fs::read_to_string(path).ok()?;
    let v: Value = serde_json::from_str(&texto).ok()?;
    v.get(campo).and_then(|x| x.as_str()).map(|s| s.to_string())
}

// ===========================================================================
// IMPORTAR (2026-12-01)
// ===========================================================================
//
// The boss asked for: *"it would be good to be able to import the Drive
// credentials and the like, in a format similar to this"* (the
// `application_default_credentials.json` of a Google account:
// `type: authorized_user` with client_id, client_secret and refresh_token).
//
// The daemon already knew how to store EXACTLY that format, but the only
// way to get there was renewing the authorization flow (opening the browser
// and pasting a `code`).  Here the file (and the similar formats) is
// accepted and it is VERIFIED against the real API BEFORE being planted:
// if the `refresh_token` is revoked (`invalid_grant`), nothing is written
// and the reason is given.

/// What was pasted, already normalized (no network, nothing written).
pub struct Importado {
    /// "google" or "github".
    pub tipo: &'static str,
    pub client_id: String,
    pub client_secret: String,
    pub refresh_token: String,
    /// The GitHub token (only for that type).
    pub token: String,
}

/// Hand-written `Debug`, WITH REDACTION.
///
/// MEASURED (2026-12-01): `#[derive(Debug)]` here would leak the
/// `client_secret` and the `refresh_token` into any log (a `{:?}` in an
/// error or in a test is enough).  The struct carries secrets => its
/// `Debug` covers them up.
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

/// "present" or "(empty)": never the secret.
fn tapa(s: &str) -> String {
    if s.is_empty() {
        "(empty)".to_string()
    } else {
        format!("({} bytes)", s.len())
    }
}

/// Normalizes what was pasted: Google JSON, an OAuth client JSON, or a token.
///
/// MEASURED (2026-12-01): the file the boss brought is
/// `{"type":"authorized_user","client_id":…,"client_secret":…,"refresh_token":…}`.
/// The `{"installed":{…}}` / `{"web":{…}}` of the Google Cloud console are
/// accepted too (they carry client_id and client_secret, but NO
/// refresh_token), and so is the GitHub token alone or inside a JSON.
pub fn normalizar(contenido: &str) -> Result<Importado, String> {
    let texto = contenido.trim();
    if texto.is_empty() {
        return Err("nothing was pasted".to_string());
    }
    let vacio = || Importado {
        tipo: "",
        client_id: String::new(),
        client_secret: String::new(),
        refresh_token: String::new(),
        token: String::new(),
    };
    // --- 1) Is it JSON? --------------------------------------------------
    if let Ok(v) = serde_json::from_str::<Value>(texto) {
        // Google's OAuth client comes wrapped in "installed"/"web".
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
        // A GitHub token can come inside a JSON.
        for k in ["token", "pat", "access_token", "github_token"] {
            let t = campo(k);
            if !t.is_empty() {
                let mut i = vacio();
                i.tipo = "github";
                i.token = t;
                return Ok(i);
            }
        }
        // JSON but nothing recognizable: if it carries a client_id it is an
        // OAuth client (not an authorized credential) => it is explained.
        if !campo("client_id").is_empty() {
            return Err(
                "this JSON is the Google CLIENT (client_id and client_secret), not an authorized \
                 credential: it needs a «refresh_token» (ask Google for offline access)"
                    .to_string(),
            );
        }
        return Err(
            "the JSON has neither «refresh_token» (Google) nor «token» (GitHub)".to_string(),
        );
    }
    // --- 2) Is it a bare token? -------------------------------------------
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
        "the format is not recognized: paste the credential JSON (Google) or the token (GitHub)"
            .to_string(),
    )
}

/// Imports a pasted credential (Google or GitHub).
///
/// It is verified against the REAL API before writing: the good file is not
/// touched if the new one does not work.
pub fn importar(contenido: &str) -> Value {
    let imp = match normalizar(contenido) {
        Ok(i) => i,
        Err(e) => return json!({"ok": false, "error": "formato_no_reconocido", "motivo": e}),
    };
    if imp.tipo == "github" {
        // The same path as the web field: verify and plant (0600).
        return github_token(&imp.token);
    }
    // ── Google ────────────────────────────────────────────────────────────
    let path = cred_path();
    // The client_id/secret can come from the JSON or already be in the saved
    // file (when only the refresh_token is imported).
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
            "motivo": "the JSON carries no «client_id» and there is no stored credential to take it from",
        });
    }
    // 1) Is the refresh_token good?  (if Google revoked it: `invalid_grant`).
    let access = match canjear_refresh(&client_id, &client_secret, &imp.refresh_token) {
        Ok(a) => a,
        Err(e) => {
            return json!({
                "ok": false,
                "error": "el_refresh_token_no_sirve",
                "motivo": format!("{e}: nothing was written (if it says «invalid_grant», Google revoked that credential)"),
            })
        }
    };
    // 2) Does it work against the Drive API?  (and whose account is it?)
    let cuenta = match verificar_drive_api_cuenta(&access) {
        Ok(c) => c,
        Err(e) => {
            return json!({
                "ok": false,
                "error": "el_token_no_sirve",
                "motivo": format!("the token does not work against the Drive API ({e}): nothing was written"),
            })
        }
    };
    // 3) Save (atomic, 0600, with .bak).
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
        "motivo": format!("credential IMPORTED and VERIFIED against the Drive API ({cuenta}); the token is not printed"),
        "ts": crate::webui::now_epoch(),
    });
    let github = estado_guardado()
        .get("github")
        .cloned()
        .unwrap_or_else(|| json!({"estado": "sin_verificar"}));
    guardar_estado(&drive, &github);
    // MEASURED (2026-12-01): the UI is told at once (SSE) instead of waiting
    // for the next poll to see the new credential.
    crate::eventos::publicar("credenciales", &estado());
    json!({
        "ok": true,
        "sha16": sha,
        "cuenta": cuenta,
        "motivo": format!("credential IMPORTED and VERIFIED against the Drive API ({cuenta}); the token is not printed"),
    })
}

/// Exchanges a `refresh_token` for an `access_token` (oauth2 5.0).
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
        .map_err(|e| format!("Google did not accept the refresh_token ({e})"))?;
    Ok(tok.access_token().secret().to_string())
}

/// Checks the access token against the REAL Drive API and returns the account.
fn verificar_drive_api_cuenta(access: &str) -> Result<String, String> {
    if access.is_empty() {
        return Err("the access token is missing".to_string());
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
        Ok(r) => Err(format!("the Drive API answered {}", r.status())),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_does_not_leak_the_secret() {
        let v = estado();
        let texto = v.to_string();
        // Neither the refresh_token nor the PAT can show up in the state.
        assert!(
            !texto.contains("refresh_token"),
            "the state carries the secret"
        );
        assert!(
            !texto.contains("client_secret"),
            "the state carries the secret"
        );
    }

    #[test]
    fn atomic_write_leaves_0600() {
        let dir = std::env::temp_dir().join(format!("md-cred-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("x.json");
        escribir_atomico(&p, b"{\"a\":1}").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "{\"a\":1}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let m = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
            assert_eq!(m, 0o600, "the permissions are {m:o}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// MEASURED (2026-12-01): the boss brought an
    /// `application_default_credentials.json` (the one of a Google account)
    /// and asked to be able to import it from the web.  THAT format is
    /// normalized here (with FAKE values: the real file never enters the
    /// repo).
    #[test]
    fn the_google_json_is_normalized() {
        let j = r#"{"account":"","client_id":"CID.apps.googleusercontent.com","client_secret":"SECRET","refresh_token":"1//REFRESH","type":"authorized_user","universe_domain":"googleapis.com"}"#;
        let i = normalizar(j).expect("normaliza");
        assert_eq!(i.tipo, "google");
        assert_eq!(i.client_id, "CID.apps.googleusercontent.com");
        assert_eq!(i.client_secret, "SECRET");
        assert_eq!(i.refresh_token, "1//REFRESH");
    }

    /// The `{"installed":{…}}` of the Google Cloud console is the CLIENT, not
    /// an authorized credential: without a `refresh_token` there is nothing
    /// to import.
    #[test]
    fn the_oauth_client_without_refresh_is_not_imported() {
        let j = r#"{"installed":{"client_id":"CID","client_secret":"SECRET","auth_uri":"https://accounts.google.com/o/oauth2/auth"}}"#;
        let e = normalizar(j).expect_err("debe fallar");
        assert!(e.contains("refresh_token"), "{}", e);
    }

    #[test]
    fn a_github_token_is_normalized() {
        let tok = ["ghp", "_ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"].concat();
        let i = normalizar(&tok).expect("normaliza");
        assert_eq!(i.tipo, "github");
        assert!(i.token.starts_with("ghp_"));
        // And inside a JSON too.
        let i = normalizar(r#"{"token":"github_pat_11ABCDEFG0"}"#).expect("normaliza");
        assert_eq!(i.tipo, "github");
        assert_eq!(i.token, "github_pat_11ABCDEFG0");
    }

    #[test]
    fn what_is_not_recognized_is_reported() {
        assert!(normalizar("").is_err());
        assert!(normalizar("hola qué tal").is_err());
        assert!(normalizar("{\"sin\":\"nada\"}").is_err());
    }

    /// The `Debug` of a struct with secrets must NOT leak them.
    #[test]
    fn the_debug_does_not_leak_the_secrets() {
        let i = normalizar(
            r#"{"client_id":"CID","client_secret":"SEGRETO","refresh_token":"1//REFRESCO"}"#,
        )
        .expect("normaliza");
        let d = format!("{:?}", i);
        assert!(
            !d.contains("SEGRETO"),
            "the Debug leaks the client_secret: {d}"
        );
        assert!(
            !d.contains("REFRESCO"),
            "the Debug leaks the refresh_token: {d}"
        );
        // But it does say the useful thing (what type it is and the
        // client_id, which is not a secret).
        assert!(d.contains("google"), "{d}");
    }

    /// MEASURED (2026-12-07): hay SOLO una `redirect_uri` (la registrada): las
    /// five candidates were the “29 URLs” of the boss's complaint.
    #[test]
    fn el_redirect_uri_es_el_registrado_y_solo_uno() {
        assert_eq!(elegir_redirect_uri(""), REDIRECT_URL);
        assert_eq!(elegir_redirect_uri("http://localhost:8080"), REDIRECT_URL);
        assert_eq!(elegir_redirect_uri("http://127.0.0.1"), REDIRECT_URL);
        // And the exchange is made with that (never with the origin deduced from the url
        // pegada: Google quiere la EXACTA de la peticion de autorizacion).
        assert_eq!(
            candidatas_redirect_uri("http://localhost:8080", REDIRECT_URL),
            vec![REDIRECT_URL.to_string()]
        );
    }

    /// El `state` de la url pegada es el CSRF de NUESTRA peticion: hay que
    /// sacarlo para poder compararlo (anti-CSRF).
    #[test]
    fn el_state_de_la_url_pegada_se_extrae() {
        let (codigo, base, state) =
            extraer_codigo("http://localhost/?code=4%2F0Abc&state=st123&scope=x");
        assert_eq!(codigo, "4/0Abc");
        assert_eq!(base, "http://localhost");
        assert_eq!(state, "st123");
        // A loose code: there is no state to check.
        let (codigo, base, state) = extraer_codigo("4/0Abc");
        assert_eq!(codigo, "4/0Abc");
        assert_eq!(base, "");
        assert_eq!(state, "");
    }

    /// The credential is written with 0600 FROM THE FIRST BYTE: before the
    /// temporary was created with 0644 and changed later (there was a window
    /// with the readable secret).
    #[test]
    fn la_credencial_se_escribe_con_0600() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("md_cred_{}", crate::webui::now_epoch()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("gdrive_credentials.json");
        escribir_atomico(&path, br#"{"refresh_token":"1//secreto"}"#).unwrap();
        let modo = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(modo, 0o600, "the mode is {modo:o}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
