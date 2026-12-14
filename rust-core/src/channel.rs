//! **Swarm channel status and publication**: the *quick tunnel* of
//! Cloudflare (hostname rotatorio) y el canal estable de DuckDNS.
//!
//! The underlying problem that this module solves:
//!
//! * The *quick tunnel* **regenerates the hostname on each reboot** ⇒ the sandbox
//! it becomes **blind** to the mobile if it doesn't discover the new URL for itself.
//! * Mobile **does not have `curl` or `wget`** ⇒ publication **cannot**
//! get a shell script ⇒ it is done by **this code**, which you already have
//! HTTP client (`ureq`) on all platforms.
//!
//! That's why there are **two channels and two files**, never mixed:
//!
//! | Channel | File | For what |
//! |-------|---------|----------|
//! | quick (Cloudflare) | `tunnel.url` | the ephemeral tunnel of this moment |
//! | estable (DuckDNS)  | `channel.url` | el dominio que no rota |
//!
//! And a **third** file, `channel.json`, which is the **complete state**
//! (`duckdns`, `quick`, `ip_publica`, `ts`, `cloudflared_pids`, `paste`) ⇒ lo
//! Publish the mobile and the sandbox reads it.
//!
//! ⚠️ **El `paste` es la pieza que resuelve el caso "el túnel está caído"**:
//! As the mobile has access to the Internet, you can publish its current URL on
//! a **public** paste even though no one can talk to him. The content of
//! paste includes the URL of the previous paste ⇒ the string is **auto-renewable**:
//! the sandbox that knows one paste learns the next.
//!
//! Rules: never panic, never wait infinitely (short timeouts), and **the
//! token de DuckDNS no aparece aquí** (eso vive en `duckdns.rs`).
//!
//! 📜 **Política de publicación de datos del móvil**: `docs/API_V2.md` §5.15 —
//! toda tool que publique fuera exige `confirm=true`, lo dice en su
//! descripción y responde con **QUÉ** se publica y **DÓNDE**.
//!
//! 📡 **The canonical point is NOT the paste**: `paste.rs` has no expiration date and
//! each post creates a new paste (the sandbox cannot discover the
//! following). The canonical is the **endpoint `/channel.json` of the daemon**
//! (public, minimum payload) served by PC relay ⇒ Stable URL, no
//! PAT on mobile and without CDN cache. The repo (Contents API) and the paste
//! (Reader imposed 6h TTL) are **endorsements**.

use megadaemon_canal_guard as canal_guard;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Public paste service (mobile doesn't have curl: post this code).
pub const PASTE_URL: &str = "https://paste.rs";

/// Respaldo: si paste.rs no responde, se prueba éste.
pub const PASTE_URL_ALT: &str = "https://paste.c-net.org/";

/// **Canonical and stable URL** of the channel state: the **daemon endpoint**
/// (`GET /channel.json`, public and with minimal payload) served by **relay
/// del PC**.
///
/// ⚠️ Why not the paste: each publication creates a **new** paste ⇒ the
/// sandbox that knows paste P1 **cannot discover P2** (the string
/// `prev_paste` only follows backwards). And why not the `raw` of the repo:
/// **caches in CDN** ⇒ the old version may work. The relay does not cache and
/// Its non-broken URL ⇒ is the only one that truly serves "the latest".
///
/// It can be overwritten with `MEGADAEMON_CANONICAL_URL` (e.g. if the
/// dominio del relay cambia).
///
/// ⚠️ **A subdomain that is not registered in the account DOES NOT EXIST** and the
/// API de DuckDNS responde **`OK` igualmente** (no crea nada) ⇒ un "OK" no
/// test that the domain resolves ⇒ you have to **verify the DNS** after
/// publish (does `deploy/relay-pc.sh`). That's why we use the subdomain that
/// **yes** is registered in the account.
pub const CANONICAL_URL: &str = "https://mdtmfnc.duckdns.org/channel.json";

/// Effective canonical URL: the one in the environment if there is one, if not the default one.
///
/// MEASURED (2026-12-04): the canonical URL was a constant plus the
/// environment variable.  Now the configuration decides (the environment
/// still wins: the engine applies it on top of the knob when it reads the
/// configuration).
pub fn canonical_efectiva() -> String {
    let v = crate::effective_config::string_de("tunel.url_canonica", CANONICAL_URL);
    let t = v.trim();
    if t.is_empty() {
        CANONICAL_URL.to_string()
    } else {
        t.to_string()
    }
}

/// May the daemon publish its URL OUTSIDE (the knob `tunel.publicar_url`)?
///
/// MEASURED (2026-12-04): this knob was documented and NOBODY read it: the
/// channel was ALWAYS published (a public paste and the public repository),
/// whatever the configuration said.  Now the configuration decides: with the
/// knob off the LOCAL state is still written (the daemon and the fleet read
/// it) but no URL leaves the device.
pub fn publicacion_url_activada() -> bool {
    crate::effective_config::bool_de("tunel.publicar_url", true)
}

/// The production read-back of the publication (no token needed: the `raw`
/// URL is public).
pub fn verificar_publicacion(
    owner: &str,
    repo: &str,
    path: &str,
    quick_esperado: &str,
) -> Result<Value, String> {
    let cfg = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(crate::effective_config::u64_de(
            "tunel.repo_timeout_s",
            20,
        ))))
        .timeout_connect(Some(Duration::from_secs(crate::effective_config::u64_de(
            "tunel.repo_connect_s",
            6,
        ))))
        .http_status_as_error(false)
        .build();
    let agent = ureq::Agent::new_with_config(cfg);
    let mut get = |u: &str| -> Result<(u16, String), String> {
        match agent
            .get(u)
            .header("User-Agent", "MegaDaemon-channel")
            .call()
        {
            Ok(r) => {
                let st = r.status().as_u16();
                let b = r.into_body().read_to_vec().unwrap_or_default();
                Ok((st, String::from_utf8_lossy(&b).to_string()))
            }
            Err(e) => Err(e.to_string()),
        }
    };
    crate::verificacion::verificar_publicacion_con(
        &mut get,
        owner,
        repo,
        path,
        quick_esperado,
        crate::effective_config::u64_de("tunel.verificar_espera_ms", 1000),
        crate::effective_config::u64_de("tunel.verificar_intentos", 4) as u32,
    )
}

/// Publish a file to the repo with the **Contents API** of GitHub ⇒ the URL
/// `raw` of that file is stable and the latest version always works.
///
/// The token is read outside (file 0600 or environment) and **never** recorded.
///
/// MEASURED (2026-12-08): the result now carries the REAL cause of a failure
/// (the HTTP status and the message of GitHub) and the publication is read
/// back from the `raw` URL: `"verificado": true` means that the repo really
/// carries the URL that was published.
pub fn publish_to_repo(
    owner: &str,
    repo: &str,
    path: &str,
    token: &str,
    text: &str,
) -> Option<Value> {
    use base64ct::Encoding;
    let url = format!("https://api.github.com/repos/{owner}/{repo}/contents/{path}");

    let cfg = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(crate::effective_config::u64_de(
            "tunel.repo_timeout_s",
            20,
        ))))
        .timeout_connect(Some(Duration::from_secs(crate::effective_config::u64_de(
            "tunel.repo_connect_s",
            6,
        ))))
        .http_status_as_error(false)
        .build();
    let agent = ureq::Agent::new_with_config(cfg);
    let ahora = epoch_ahora();
    let local: Value = serde_json::from_str(text).unwrap_or(Value::Null);

    // MEASURED (2026-12-08, the owner's phone): the repo carried
    // `quick = "https://vegetation-sendi"` (a TRUNCATED tunnel) => the fleet
    // chased a URL that does not exist.  A `quick` that is not a tunnel is
    // NOT published: the repo keeps the last good URL and the reason is
    // reported (the REAL cause, not a guess).
    let quick = local
        .get("quick")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if !quick.is_empty() {
        let motivo = crate::self_repair::motivo_url_tunel(&quick);
        if !motivo.is_empty() {
            return Some(json!({
                "ok": false,
                "verificado": false,
                "error": format!("the quick is not a valid tunnel: {motivo}"),
                "quick": quick,
            }));
        }
    }

    // MEASURED (2026-12-05): 50 of the last 50 commits of `main` were
    // "canal: estado del canal". A single GET gives us the `sha` (needed to
    // UPDATE) AND the current content: that is what decides whether a commit
    // is needed. If the repo already has this state, there is NO PUT => no
    // commit.
    let remoto: Option<Value> = agent
        .get(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .header("User-Agent", "MegaDaemon-channel")
        .header("Accept", "application/vnd.github+json")
        .call()
        .ok()
        .and_then(|r| r.into_body().read_to_string().ok())
        .and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let sha_actual: Option<String> = remoto
        .as_ref()
        .and_then(|v| v.get("sha"))
        .and_then(|s| s.as_str())
        .map(|s| s.to_string());
    let firma_remota: Option<String> = remoto
        .as_ref()
        .and_then(|v| v.get("content"))
        .and_then(|c| c.as_str())
        .map(|c| {
            c.chars()
                .filter(|ch| !ch.is_whitespace())
                .collect::<String>()
        })
        .and_then(|b64| base64ct::Base64::decode_vec(&b64).ok())
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .map(|v| canal_guard::firma(&v));

    let registro = leer_registro_repo();
    match canal_guard::decidir(firma_remota.as_deref(), &local, registro.as_ref(), ahora) {
        canal_guard::Decision::SinCambios => {
            // Nothing was written, but the repo must ALREADY carry the URL:
            // it is read back from the `raw` URL (the same proof that a
            // publication is verified).
            return Some(match verificar_publicacion(owner, repo, path, &quick) {
                Ok(_) => json!({
                    "ok": true,
                    "verificado": true,
                    "http_status": 200,
                    "unchanged": true,
                    "canonical": canonical_url(owner, repo, path),
                }),
                Err(e) => json!({
                    "ok": false,
                    "verificado": false,
                    "http_status": 200,
                    "unchanged": true,
                    "error": e,
                    "canonical": canonical_url(owner, repo, path),
                }),
            });
        }
        canal_guard::Decision::Esperar { hasta } => {
            // Rate limit or backoff: NOTHING is written to the repo.
            return Some(json!({
                "ok": true,
                "pending": true,
                "retry_at": hasta,
                "detail": "rate limit or backoff: the repository is not written now",
            }));
        }
        canal_guard::Decision::Publicar => {}
    }

    let mut body_obj = json!({
        "message": "canal: estado del canal (quick tunnel + canal estable)",
        "content": base64ct::Base64::encode_string(text.as_bytes()),
        "branch": "main",
    });
    if let (Some(o), Some(sha)) = (body_obj.as_object_mut(), sha_actual.as_ref()) {
        o.insert("sha".to_string(), json!(sha));
    }
    let body = body_obj.to_string();

    let resp = match agent
        .put(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .header("User-Agent", "MegaDaemon-channel")
        .header("Accept", "application/vnd.github+json")
        .send(body.as_bytes())
    {
        Ok(r) => r,
        Err(e) => {
            // Network down: wait before the next attempt (no loop).  The REAL
            // cause of the transport is reported (never a guess).
            guardar_registro_repo(&canal_guard::tras_fallo(registro.as_ref(), &local, ahora));
            return Some(json!({
                "ok": false,
                "verificado": false,
                "error": format!("no se pudo publicar en el repo: {e}"),
            }));
        }
    };
    let status = resp.status().as_u16();
    let texto = resp.into_body().read_to_string().unwrap_or_default();
    // 200 = creado, 201 = actualizado.
    if !(status == 200 || status == 201) {
        guardar_registro_repo(&canal_guard::tras_fallo(registro.as_ref(), &local, ahora));
        return Some(json!({
            "ok": false,
            "verificado": false,
            "http_status": status,
            "error": format!(
                "la Contents API devolvió {status}: {}",
                texto.chars().take(200).collect::<String>()
            ),
        }));
    }
    guardar_registro_repo(&canal_guard::tras_publicar(&local, ahora));
    let v: Value = serde_json::from_str(&texto).unwrap_or(Value::Null);
    // MEASURED (2026-12-08): the PUT can answer 200/201 and the repo keep the
    // PREVIOUS version => the publication is read back from the `raw` URL and
    // the URL that is there is compared with the one that was published.
    let verificado = match verificar_publicacion(owner, repo, path, &quick) {
        Ok(_) => true,
        Err(e) => {
            return Some(json!({
                "ok": false,
                "verificado": false,
                "http_status": status,
                "error": e,
                "canonical": canonical_url(owner, repo, path),
                "commit": v.get("content").and_then(|c| c.get("sha")).and_then(|s| s.as_str()),
            }));
        }
    };
    Some(json!({
        "ok": true,
        "verificado": verificado,
        "http_status": status,
        "canonical": canonical_url(owner, repo, path),
        "commit": v.get("content").and_then(|c| c.get("sha")).and_then(|s| s.as_str()),
    }))
}

/// Unix seconds now (0 if the clock is broken: the guard then does not
/// space the publications, but it never fails).
fn epoch_ahora() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Where the last confirmed publication is stored. Persistent: a restart of
/// the daemon must NOT publish the same thing again.
fn ruta_registro_repo() -> PathBuf {
    channel_dir(None).join(".repo_publish.json")
}

fn leer_registro_repo() -> Option<canal_guard::Registro> {
    let texto = fs::read_to_string(ruta_registro_repo()).ok()?;
    let v: Value = serde_json::from_str(&texto).ok()?;
    canal_guard::Registro::desde_json(&v)
}

fn guardar_registro_repo(r: &canal_guard::Registro) {
    let ruta = ruta_registro_repo();
    let tmp = ruta.with_extension("json.tmp");
    // Escritura atómica (tmp + rename): nadie lee un JSON a medias.
    if fs::write(&tmp, r.a_json().to_string()).is_ok() {
        let _ = fs::rename(&tmp, &ruta);
    }
}

/// The GitHub token to publish to the repo (NEVER checked in).
///
/// MEASURED (2026-12-05, the boss's mobile): the token lives in
/// `<state_dir>/.gh_token` (0600) and the publishing binary ONLY read the
/// entorno ⇒ `no_github_token` ⇒ el repo se quedaba con una URL de hacía dos
/// weeks and the sandbox lost the mobile after a restart.  Here they are read, in
/// this order: the files of the given `state_dir`, those of the `state_dir` by
/// default, those of the mobile prefix and, in the end, the environment.
pub fn token_github(state_dir: Option<&str>) -> Option<String> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(sd) = state_dir {
        dirs.push(PathBuf::from(sd));
    }
    dirs.push(channel_dir(None));
    dirs.push(PathBuf::from("/data/adb/megadaemon/state"));
    dirs.push(PathBuf::from("/data/adb/megadaemon"));
    for d in dirs {
        for nombre in [".gh_token", "github.token"] {
            if let Ok(t) = fs::read_to_string(d.join(nombre)) {
                let t = t.trim().to_string();
                if !t.is_empty() {
                    return Some(t);
                }
            }
        }
    }
    for var in ["MEGADAEMON_GITHUB_TOKEN", "GITHUB_TOKEN"] {
        if let Ok(t) = std::env::var(var) {
            let t = t.trim().to_string();
            if !t.is_empty() {
                return Some(t);
            }
        }
    }
    None
}

/// Read the repo file (the canonical discovery point).
///
/// MEASURED (2026-12-05): publishing WITHOUT reading back is not enough: the PUT can
/// reply 200 and the repo stay with the previous version, and a publication
/// that fails silently leaves the old channel.  Verification is what does
/// that the channel cannot be left behind.
pub fn leer_repo(owner: &str, repo: &str, path: &str, token: Option<&str>) -> Option<Value> {
    use base64ct::Encoding;
    let url = format!("https://api.github.com/repos/{owner}/{repo}/contents/{path}");
    let cfg = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(crate::effective_config::u64_de(
            "tunel.repo_timeout_s",
            20,
        ))))
        .timeout_connect(Some(Duration::from_secs(crate::effective_config::u64_de(
            "tunel.repo_connect_s",
            6,
        ))))
        .http_status_as_error(false)
        .build();
    let agent = ureq::Agent::new_with_config(cfg);
    let mut req = agent
        .get(&url)
        .header("User-Agent", "MegaDaemon-channel")
        .header("Accept", "application/vnd.github+json");
    if let Some(t) = token {
        req = req.header("Authorization", &format!("Bearer {t}"));
    }
    let resp = req.call().ok()?;
    if resp.status().as_u16() != 200 {
        return None;
    }
    let texto = resp.into_body().read_to_string().ok()?;
    let v: Value = serde_json::from_str(&texto).ok()?;
    let b64: String = v
        .get("content")
        .and_then(|c| c.as_str())?
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let bytes = base64ct::Base64::decode_vec(&b64).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Publish the status to the repo AND verify it by reading it back.
///
/// Returns `ok: true` ONLY if the repo contains the live URL: this is the guarantee
/// that the sandbox can find the mobile again.
pub fn publicar_y_verificar(state_dir: Option<&str>, quick: Option<&str>) -> Value {
    let (owner, repo, path) = ("boolforge", "megadaemon", "state/channel.json");
    let mut estado = read_channel_json(state_dir).unwrap_or_else(|| json!({}));
    if let (Some(o), Some(q)) = (estado.as_object_mut(), quick) {
        if !q.trim().is_empty() {
            o.insert("quick".to_string(), json!(q));
        }
    }
    let url_viva = estado
        .get("quick")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if url_viva.is_empty() {
        return json!({
            "ok": false,
            "verificado": false,
            "error": "no_live_url",
            "detail": "the channel state carries no tunnel URL",
        });
    }
    // MEASURED (2026-12-08): the repo carried a TRUNCATED URL
    // (`https://vegetation-sendi`) and the fleet chased it.  The URL is
    // validated BEFORE publishing and the reason is reported.
    let motivo = crate::self_repair::motivo_url_tunel(&url_viva);
    if !motivo.is_empty() {
        return json!({
            "ok": false,
            "verificado": false,
            "error": format!("the quick is not a valid tunnel: {motivo}"),
            "quick": url_viva,
        });
    }
    let Some(token) = token_github(state_dir) else {
        return json!({
            "ok": false,
            "verificado": false,
            "error": "no_github_token",
            "hint": "the token is read from <state_dir>/.gh_token (0600) or MEGADAEMON_GITHUB_TOKEN",
        });
    };
    let publico = public_payload(&estado);
    let texto = serde_json::to_string_pretty(&publico).unwrap_or_default();
    let mut ultimo = Value::Null;
    for intento in 1..=3 {
        match publish_to_repo(owner, repo, path, &token, &texto) {
            Some(out) if out.get("pending").and_then(|v| v.as_bool()) == Some(true) => {
                // Rate limit or backoff: do not insist in a loop.
                return json!({
                    "ok": false,
                    "error": "pendiente_limite_de_frecuencia",
                    "detalle": out,
                });
            }
            Some(out) if out.get("ok").and_then(|v| v.as_bool()) == Some(true) => {
                // What IS in the repo, not what we ask for.
                match leer_repo(owner, repo, path, Some(&token)) {
                    Some(leido) => {
                        let en_repo = leido
                            .get("quick")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        if en_repo == url_viva {
                            return json!({
                                "ok": true,
                                "verificado": true,
                                "intentos": intento,
                                "url": url_viva,
                                "canonical": canonical_url(owner, repo, path),
                            });
                        }
                        ultimo = json!({
                            "ok": false,
                            "error": "el_repo_no_coincide",
                            "url_viva": url_viva,
                            "url_repo": en_repo,
                            "intento": intento,
                        });
                    }
                    None => {
                        ultimo = json!({
                            "ok": false,
                            "error": "no_se_pudo_leer_el_repo",
                            "intento": intento,
                        });
                    }
                }
            }
            Some(out) => ultimo = out,
            None => {
                ultimo = json!({ "ok": false, "error": "no_se_pudo_publicar_en_el_repo" });
            }
        }
    }
    json!({
        "ok": false,
        "verificado": false,
        "error": "el_canal_del_repo_no_quedo_al_dia",
        "detalle": ultimo,
    })
}

/// URL `raw` canónica para un fichero del repo.
pub fn canonical_url(owner: &str, repo: &str, path: &str) -> String {
    format!("https://raw.githubusercontent.com/{owner}/{repo}/main/{path}")
}

/// Name of the channel status file.
pub const CHANNEL_JSON: &str = "channel.json";

/// File with the URL of the stable channel (DuckDNS).
pub const CHANNEL_URL: &str = "channel.url";

/// File with the URL of the quick tunnel (Cloudflare).
pub const TUNNEL_URL: &str = "tunnel.url";

/// Paste timeout: short, because if the mobile is saturated we don't want
/// wait (and the watchdog must be able to retry later).
const PASTE_TIMEOUT: u64 = 12;

/// Channel directory: explicit `state_dir` > daemon's > mobile's.
pub fn channel_dir(state_dir: Option<&str>) -> PathBuf {
    if let Some(d) = state_dir {
        if !d.trim().is_empty() {
            return PathBuf::from(d);
        }
    }
    // The daemon's `state_dir` is the source of truth (see `cockpit_server`).
    let sd = crate::cockpit_server::state_dir();
    if !sd.trim().is_empty() {
        return PathBuf::from(sd);
    }
    PathBuf::from("/data/local/tmp/megadaemon")
}

/// Path of a channel file.
pub fn channel_path(state_dir: Option<&str>, name: &str) -> PathBuf {
    channel_dir(state_dir).join(name)
}

/// Lee `channel.json` (tolerante: si no existe o está corrupto, `None`).
pub fn read_channel_json(state_dir: Option<&str>) -> Option<Value> {
    let raw = fs::read_to_string(channel_path(state_dir, CHANNEL_JSON)).ok()?;
    let mut v: Value = serde_json::from_str(&raw).ok()?;
    // The *quick tunnel* is REGENERATED on every reboot ⇒ `tunnel.url` (which
    // type `98-cloudflared.sh`) is the **source of truth** for `quick` ⇒
    // if the state does not already have it merged, it is filled when reading ⇒ the
    // public endpoint /channel.json always carries the live URL of the tunnel
    // (sin esperar a ninguna publicación).
    let quick = v
        .get("quick")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if quick.is_empty() {
        if let Some(u) = read_url_file(state_dir, TUNNEL_URL) {
            if let Some(o) = v.as_object_mut() {
                o.insert("quick".to_string(), json!(u));
            }
        }
    }
    Some(v)
}

/// Lee un fichero de URL (`tunnel.url` o `channel.url`).
pub fn read_url_file(state_dir: Option<&str>, name: &str) -> Option<String> {
    let raw = fs::read_to_string(channel_path(state_dir, name)).ok()?;
    let t = raw.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

/// Writes a file ATOMICALLY (temporary file + `rename`): a reader NEVER sees
/// a half-written file.
///
/// MEASURED (2026-12-08, the owner's phone): `fs::write` truncates the file
/// and then writes it, so a concurrent reader (the publisher of the channel)
/// could read a PARTIAL URL: the repo published `quick =
/// "https://vegetation-sendi"` (truncated) and the fleet chased a URL that
/// does not exist.  With the temporary file + `rename` the reader sees the old
/// file or the new one, never a mixture.
fn escribir_atomico(path: &std::path::Path, contenido: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or_else(|| std::path::Path::new("."));
    let nombre = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("canal.tmp");
    let tmp = dir.join(format!(".{nombre}.tmp"));
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(contenido)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)
}

/// Type `channel.json` (best effort; create the directory if necessary).
pub fn write_channel_json(state_dir: Option<&str>, value: &Value) -> std::io::Result<()> {
    let path = channel_path(state_dir, CHANNEL_JSON);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).ok();
    }
    let mut texto = serde_json::to_string_pretty(value).unwrap_or_default();
    texto.push('\n');
    escribir_atomico(&path, texto.as_bytes())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).ok();
    }
    Ok(())
}

/// Escribe una URL suelta (`tunnel.url` o `channel.url`).
///
/// The write is ATOMIC: the publisher of the channel reads this file at the
/// same time and it must NEVER read half a URL.
pub fn write_url_file(state_dir: Option<&str>, name: &str, url: &str) -> std::io::Result<()> {
    let path = channel_path(state_dir, name);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).ok();
    }
    escribir_atomico(&path, format!("{url}\n").as_bytes())
}

/// Updates **one** field in `channel.json` without losing the others.
/// Devuelve el JSON resultante.
pub fn merge_channel_field(state_dir: Option<&str>, key: &str, value: Value) -> Value {
    let mut actual = read_channel_json(state_dir).unwrap_or_else(|| json!({}));
    if !actual.is_object() {
        actual = json!({});
    }
    if let Some(o) = actual.as_object_mut() {
        o.insert(key.to_string(), value);
        o.insert("ts".to_string(), json!(now_iso()));
    }
    let _ = write_channel_json(state_dir, &actual);
    actual
}

/// Publish text to a public paste and return **the URL of the paste**.
/// `None` si ningún servicio responde (se avisa, no se cae nada).
pub fn publish_paste(text: &str) -> Option<String> {
    // MEASURED (2026-12-04): the paste service and its fallback were
    // constants; now the configuration decides where the URL of the channel
    // leaves the device.
    let principal = crate::effective_config::string_de("tunel.paste_url", PASTE_URL);
    let alterno = crate::effective_config::string_de("tunel.paste_url_alt", PASTE_URL_ALT);
    paste_en(&principal, text).or_else(|| paste_en(&alterno, text))
}

/// Publica en un servicio concreto. ⚠️ `paste.rs` responde **201** (no 200)
/// with the paste URL in the body ⇒ looking only at 200 ruled out the
/// publication and made it believe that the paste was down.
fn paste_en(url: &str, text: &str) -> Option<String> {
    let cfg = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(crate::effective_config::u64_de(
            "tunel.paste_timeout_s",
            PASTE_TIMEOUT,
        ))))
        .timeout_connect(Some(Duration::from_secs(crate::effective_config::u64_de(
            "tunel.paste_connect_s",
            5,
        ))))
        .http_status_as_error(false)
        .build();
    let agent = ureq::Agent::new_with_config(cfg);
    let resp = agent
        .post(url)
        .header("User-Agent", "MegaDaemon-channel")
        .send(text)
        .ok()?;
    let status = resp.status().as_u16();
    if !(status == 200 || status == 201) {
        return None;
    }
    let cuerpo = resp.into_body().read_to_string().ok()?;
    let url_paste = cuerpo.trim();
    if url_paste.starts_with("http") {
        Some(url_paste.to_string())
    } else {
        None
    }
}

/// Sondea una URL del canal y devuelve `(código_http, ¿el cuerpo es del daemon?)`.
///
/// The mobile **does not have `curl` nor `wget`** ⇒ the polling is done by this code.
///
/// ⚠️ Interpretation (the one that prevented the tunnel from being killed by a key
/// caducada):
/// · `530/000/502/503/504` ⇒ **the tunnel is dead** (or there is no network).
/// · `401/403` ⇒ **el daemon respondió** ⇒ el túnel está **VIVO**: es la
/// credential, **not** the network ⇒ **the tunnel is not touched**.
pub fn probe_url(url: &str) -> (u16, bool) {
    let (code, es_daemon, _detalle) = probe_url_detalle(url);
    (code, es_daemon)
}

/// Como `probe_url`, pero además devuelve el **detalle** del 403 (`reason`,
/// `sent_key_fp`, `key_path`) que el daemon ya expone (`forbidden_body`).
///
/// ⇒ The watchdog can distinguish "no key is configured" from "the
/// credential does not match" **without opening the mobile** and **without parsing the hint**.
pub fn probe_url_detalle(url: &str) -> (u16, bool, Value) {
    probe_url_detalle_con_timeout(url, 0)
}

/// The same probe with a timeout of its own (seconds).
///
/// MEASURED (2026-12-07): the keeper of the phone has its own timeout
/// (`movil.keeper_timeout_tunel_s`): the network of the phone to Cloudflare
/// is unstable (timeouts of DNS and UDP) and a short timeout makes the probe
/// fail for the wrong reason and relaunches a tunnel that is fine.
pub fn probe_url_con_timeout(url: &str, timeout_s: u64) -> (u16, bool) {
    let (code, es_daemon, _detalle) = probe_url_detalle_con_timeout(url, timeout_s);
    (code, es_daemon)
}

/// The probe with a timeout of its own (`0` = the standard one).
pub fn probe_url_detalle_con_timeout(url: &str, timeout_s: u64) -> (u16, bool, Value) {
    let timeout = if timeout_s > 0 {
        timeout_s
    } else {
        crate::effective_config::u64_de("tunel.sonda_timeout_s", 12)
    };
    let cfg = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout)))
        .timeout_connect(Some(Duration::from_secs(crate::effective_config::u64_de(
            "tunel.sonda_connect_s",
            5,
        ))))
        .http_status_as_error(false)
        .build();
    let agent = ureq::Agent::new_with_config(cfg);
    let objetivo = format!("{}/mcp", url.trim_end_matches('/'));
    match agent
        .post(&objetivo)
        .header("Content-Type", "application/json")
        .send("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}")
    {
        Ok(resp) => {
            let code = resp.status().as_u16();
            let cuerpo = resp.into_body().read_to_string().unwrap_or_default();
            let es_daemon = cuerpo.contains("\"error\"") || cuerpo.contains("\"jsonrpc\"");
            let detalle: Value = serde_json::from_str(&cuerpo).unwrap_or(Value::Null);
            (code, es_daemon, detalle)
        }
        Err(e) => {
            // `ureq::Error::StatusCode(u16)`: la variante YA es el codigo.
            let code = match e {
                ureq::Error::StatusCode(c) => c,
                _ => 0,
            };
            (code, false, Value::Null)
        }
    }
}

/// An HTTP code is **not** a reason to kill the tunnel on its own.
pub fn es_canal_muerto(code: u16) -> bool {
    matches!(code, 0 | 502 | 503 | 504 | 521 | 522 | 530)
}

/// Payload **public** of the channel: the only thing you need to **rediscover
/// the channel** are the URLs.
///
/// ⚠️ `ip_publica` y `cloudflared_pids` **NO** se publican por defecto: son
/// device recognition data and do not contribute to the purpose (as requested
/// the cockpit/web agent). They remain in the `channel.json` **local** of the
/// mobile, which is private.
pub fn public_payload(estado: &Value) -> Value {
    json!({
        "quick": estado.get("quick").cloned().unwrap_or(Value::Null),
        "duckdns": estado.get("duckdns").cloned().unwrap_or(Value::Null),
        "canonical": canonical_efectiva(),
        // MEASURED (2026-12-01, boss mobile): the status of the
        // Node CREDENTIALS.  Before the fleet had no way of knowing
        // that a cell phone had the Drive credential REVOKED (not the other way around):
        // the channel only talked about URLs.  Here goes the STATUS (ok/expires),
        // NEVER the secret.
        "credenciales": estado.get("credenciales").cloned().unwrap_or(Value::Null),
        "ts": now_iso(),
    })
}

/// Complete channel status + paste publication (if possible).
///
/// * `quick`: The URL of the current *quick tunnel*.
/// * `duckdns`: la URL estable (dominio que no rota).
/// * `ip_publica`: la IP que ve el propio host.
/// * `pids`: pids of `cloudflared` (left by the watchdog).
///
/// The published paste contains the JSON **with the URL of the previous paste**
/// ⇒ the sandbox that knows one paste learns the next (string
/// self-renewing) ⇒ even if the tunnel is dead, the sandbox can
/// rediscover the URL when the tunnel returns.
pub fn publish(
    state_dir: Option<&str>,
    quick: Option<&str>,
    duckdns: Option<&str>,
    ip_publica: Option<&str>,
    pids: Option<&str>,
) -> Value {
    // 1) fusionar los campos en channel.json
    if let Some(u) = quick {
        let _ = write_url_file(state_dir, TUNNEL_URL, u);
        let _ = merge_channel_field(state_dir, "quick", json!(u));
    }
    if let Some(u) = duckdns {
        let _ = write_url_file(state_dir, CHANNEL_URL, u);
        let _ = merge_channel_field(state_dir, "duckdns", json!(u));
    }
    if let Some(ip) = ip_publica {
        let _ = merge_channel_field(state_dir, "ip_publica", json!(ip));
    }
    if let Some(p) = pids {
        let _ = merge_channel_field(state_dir, "cloudflared_pids", json!(p));
    }

    let mut estado = read_channel_json(state_dir).unwrap_or_else(|| json!({}));
    let paste_previo = estado
        .get("paste")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    // 2) the paste carries the URL of the previous paste (self-renewing chain), the
    // Canonical URL and **only the URLs** (no IP or PIDs: that remains in
    // the local channel.json, which is private).
    if let Some(o) = estado.as_object_mut() {
        o.insert("prev_paste".to_string(), json!(paste_previo));
        o.insert("canonical".to_string(), json!(canonical_efectiva()));
        o.insert("ts".to_string(), json!(now_iso()));
    }
    let mut publico = public_payload(&estado);
    if let Some(o) = publico.as_object_mut() {
        o.insert("prev_paste".to_string(), json!(paste_previo));
    }
    // MEASURED (2026-12-04): the knob `tunel.publicar_url` was documented
    // and NOBODY read it: the daemon ALWAYS published its URL in a public
    // paste.  Now the configuration decides: with the knob off the local
    // state is kept (the daemon needs it) but NOTHING leaves the device.
    if !publicacion_url_activada() {
        let _ = write_channel_json(state_dir, &estado);
        return json!({
            "ok": true,
            "published": false,
            "detail": "the URL publication is disabled by the configuration (tunel.publicar_url)",
            "channel": estado,
        });
    }

    // MEASURED (2026-12-05): the tunnel loop called this every 5 s and every
    // turn did a POST to paste.rs. Now it only publishes if the URL changed,
    // if there is no paste, or if the paste expired.
    let quick_actual = estado
        .get("quick")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let quick_del_paste = estado
        .get("paste_quick")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let ts_paste = estado.get("paste_ts").and_then(|v| v.as_u64()).unwrap_or(0);
    if !canal_guard::necesita_paste(
        &quick_actual,
        &quick_del_paste,
        &paste_previo,
        ts_paste,
        epoch_ahora(),
    ) {
        let _ = write_channel_json(state_dir, &estado);
        return json!({
            "ok": true,
            "published": false,
            "detail": "the paste is current: nothing to publish",
            "paste": paste_previo,
        });
    }

    let texto = serde_json::to_string_pretty(&publico).unwrap_or_default();
    match publish_paste(&texto) {
        Some(url_paste) => {
            if let Some(o) = estado.as_object_mut() {
                o.insert("paste".to_string(), json!(url_paste));
                o.insert("paste_quick".to_string(), json!(quick_actual));
                o.insert("paste_ts".to_string(), json!(epoch_ahora()));
            }
            let _ = write_channel_json(state_dir, &estado);
            let mut salida = json!({
                "ok": true,
                "published": true,
                "paste": url_paste,
            });
            if let (Some(o), Some(s)) = (salida.as_object_mut(), estado.as_object()) {
                for k in ["quick", "duckdns", "ip_publica", "cloudflared_pids", "ts"] {
                    if let Some(v) = s.get(k) {
                        o.insert(k.to_string(), v.clone());
                    }
                }
            }
            salida
        }
        None => {
            // The paste failed: the local state **is** updated.
            let _ = write_channel_json(state_dir, &estado);
            json!({
                "ok": true,
                "published": false,
                "detail": "the paste did not answer; the local state is written anyway",
                "channel": estado,
            })
        }
    }
}

/// Instante actual en ISO-8601 (UTC).
pub fn now_iso() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let (y, mo, d) = civil_from_days(days as i64);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}Z")
}

/// Días desde epoch ⇒ fecha civil (algoritmo de Howard Hinnant).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir_tmp(nombre: &str) -> PathBuf {
        let d = std::env::temp_dir().join(nombre);
        let _ = fs::create_dir_all(&d);
        d
    }

    #[test]
    fn el_json_del_canal_conserva_los_campos_al_fusionar() {
        let d = dir_tmp("md_channel_test1");
        let s = d.to_string_lossy().to_string();
        merge_channel_field(Some(&s), "quick", json!("https://a.trycloudflare.com"));
        merge_channel_field(Some(&s), "ip_publica", json!("1.2.3.4"));
        let v = read_channel_json(Some(&s)).unwrap();
        assert_eq!(
            v.get("quick").and_then(|x| x.as_str()),
            Some("https://a.trycloudflare.com")
        );
        assert_eq!(
            v.get("ip_publica").and_then(|x| x.as_str()),
            Some("1.2.3.4")
        );
        assert!(v.get("ts").is_some());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn el_estado_ignora_un_json_corrupto() {
        let d = dir_tmp("md_channel_test2");
        let s = d.to_string_lossy().to_string();
        fs::write(channel_path(Some(&s), CHANNEL_JSON), "{esto no es json").unwrap();
        assert!(read_channel_json(Some(&s)).is_none());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn quick_y_duckdns_viven_en_ficheros_distintos() {
        let d = dir_tmp("md_channel_test3");
        let s = d.to_string_lossy().to_string();
        write_url_file(Some(&s), TUNNEL_URL, "https://q.trycloudflare.com").unwrap();
        write_url_file(Some(&s), CHANNEL_URL, "https://mdtmfnc.duckdns.org").unwrap();
        let q = fs::read_to_string(channel_path(Some(&s), TUNNEL_URL)).unwrap();
        let k = fs::read_to_string(channel_path(Some(&s), CHANNEL_URL)).unwrap();
        assert!(q.contains("trycloudflare"));
        assert!(k.contains("duckdns"));
        assert_ne!(q, k);
        let _ = fs::remove_dir_all(&d);
    }

    /// The fix that caused the change: the `quick` (live URL of the tunnel) was
    /// rellena al LEER el canal desde `tunnel.url`, que es la fuente de
    /// true (it writes `98-cloudflared.sh` on every boot).
    /// MEASURED: sin esto, `/channel.json` servia `"quick": ""` SIEMPRE
    /// (the script wrote in the log_dir and the daemon read in another place).
    #[test]
    fn el_quick_se_rellena_desde_tunnel_url() {
        let d = dir_tmp("md_channel_test_quick");
        let s = d.to_string_lossy().to_string();
        // channel.json SIN quick (estado recien creado, sin fusionar).
        fs::write(
            channel_path(Some(&s), CHANNEL_JSON),
            r#"{"duckdns":"https://mdtmfnc.duckdns.org","ts":"2026-11-21T00:00:00Z"}"#,
        )
        .unwrap();
        write_url_file(Some(&s), TUNNEL_URL, "https://vivo.trycloudflare.com").unwrap();
        let v = read_channel_json(Some(&s)).unwrap();
        assert_eq!(
            v.get("quick").and_then(|x| x.as_str()),
            Some("https://vivo.trycloudflare.com"),
            "el quick debe salir de tunnel.url: {v}"
        );
        // el resto de campos NO se tocan
        assert_eq!(
            v.get("duckdns").and_then(|x| x.as_str()),
            Some("https://mdtmfnc.duckdns.org")
        );
        let _ = fs::remove_dir_all(&d);
    }

    /// Si el estado YA trae un `quick` (fusionado por el publicador), ese
    /// commands: the padding is a fallback, not an overwrite.
    #[test]
    fn un_quick_ya_fusionado_no_se_sobrescribe() {
        let d = dir_tmp("md_channel_test_quick2");
        let s = d.to_string_lossy().to_string();
        fs::write(
            channel_path(Some(&s), CHANNEL_JSON),
            r#"{"quick":"https://ya-fusionado.trycloudflare.com"}"#,
        )
        .unwrap();
        write_url_file(Some(&s), TUNNEL_URL, "https://otro.trycloudflare.com").unwrap();
        let v = read_channel_json(Some(&s)).unwrap();
        assert_eq!(
            v.get("quick").and_then(|x| x.as_str()),
            Some("https://ya-fusionado.trycloudflare.com")
        );
        let _ = fs::remove_dir_all(&d);
    }

    /// Sin `tunnel.url` no hay nada que rellenar: NO se inventa un valor.
    #[test]
    fn sin_tunnel_url_el_quick_sigue_vacio() {
        let d = dir_tmp("md_channel_test_quick3");
        let s = d.to_string_lossy().to_string();
        fs::write(
            channel_path(Some(&s), CHANNEL_JSON),
            r#"{"ts":"2026-11-21T00:00:00Z"}"#,
        )
        .unwrap();
        let v = read_channel_json(Some(&s)).unwrap();
        assert!(
            v.get("quick")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .is_empty(),
            "no debe inventarse un quick: {v}"
        );
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn la_fecha_utc_es_coherente() {
        let s = now_iso();
        assert_eq!(s.len(), 20, "{s}");
        assert!(s.ends_with('Z'));
    }

    /// MEASURED (2026-12-05, the boss's mobile): the token lives in
    /// `<state_dir>/.gh_token` (0600) and the publish binary only read
    /// el entorno ⇒ `no_github_token` ⇒ el repo se quedaba con una URL de
    /// Two weeks ago and the sandbox lost the mobile after a restart.
    #[test]
    fn el_token_del_canal_se_lee_del_state_dir() {
        let d = dir_tmp("md_channel_test_token");
        fs::write(d.join(".gh_token"), "ghp_marcador_de_prueba\n").unwrap();
        let s = d.to_string_lossy().to_string();
        assert_eq!(
            token_github(Some(&s)).as_deref(),
            Some("ghp_marcador_de_prueba")
        );
        let _ = fs::remove_dir_all(&d);
    }

    /// Without a live URL nothing is published (and the repo is not touched).
    #[test]
    fn no_live_url_is_not_published_in_the_repo() {
        let d = dir_tmp("md_channel_test_no_url");
        let s = d.to_string_lossy().to_string();
        let v = publicar_y_verificar(Some(&s), Some(""));
        assert_eq!(v.get("ok").and_then(|x| x.as_bool()), Some(false));
        assert_eq!(
            v.get("error").and_then(|x| x.as_str()),
            Some("no_live_url")
        );
        let _ = fs::remove_dir_all(&d);
    }
}
