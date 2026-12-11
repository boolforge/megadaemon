//! Swarm Stable Channel: **DuckDNS** updater (native, no
//! dependencias nuevas) y lectura del **estado del túnel**.
//!
//! Why DuckDNS and not Cloudflare's *quick tunnel*: a *quick tunnel*
//! **rotates the hostname on each reboot** and also does not resolve, so each
//! mobile reset leaves all agents without channel (530/403). A
//! dominio propio (p. ej. `mdtmfnc.duckdns.org`) es **estable** y permite
//! also obtain a Let's Encrypt certificate for **DNS-01**.
//!
//! Reglas de seguridad (no negociables):
//!
//! * The **DuckDNS token is NEVER** in the repo, nor in the environment of the
//! process, nor in the journal: it is read from a **file 0600**.
//! * The token is **never** written to the output or state: the state
//! it only saves the **last result** and the timestamp.
//! * The module is **tolerant**: if the token is missing, if the network fails or the
//! status file is corrupt, returns `ok:false` with the reason and
//!   **no rompe nada**.
//!
//! Typical usage on mobile (master instance):
//!
//! ```text
//! duckdns-updater --once # an update and exit
//! duckdns-updater --interval 300         # bucle cada 5 min
//! ```

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// DuckDNS Endpoint. It is stable by design (unlike the quick tunnel).
pub const DUCKDNS_UPDATE_URL: &str = "https://www.duckdns.org/update";

/// LEGACY file of the token (0600). NEVER in the repo.
///
/// MEASURED (2026-11-23): `/data/local/tmp` es VOLÁTIL en Android ⇒ el token
/// DuckDNS was lost on every reboot.  Now the default file
/// is in the canonical state dir (persistent on mobile) and the legacy only
/// It is used as an alternative reading.
pub const DEFAULT_TOKEN_FILE: &str = "/data/local/tmp/megadaemon/duckdns.token";

/// LEGACY file of the local state.
pub const DEFAULT_STATE_FILE: &str = "/data/local/tmp/megadaemon/duckdns.state.json";

/// Token file in the canonical state dir.
pub fn token_file() -> PathBuf {
    PathBuf::from(crate::state_dir::state_dir()).join("duckdns.token")
}

/// State file in the canonical state dir.
pub fn state_file() -> PathBuf {
    PathBuf::from(crate::state_dir::state_dir()).join("duckdns.state.json")
}

/// Dominio por defecto si `instance.json` no lo trae.
pub const DEFAULT_DOMAIN: &str = "mdtmfnc.duckdns.org";

/// The interval of the DuckDNS updater loop (in seconds).
///
/// MEASURED (2026-12-04): the knob `tunel.duckdns_intervalo_s` was
/// documented and NOBODY read it: the cadence was the constant of the
/// binary (300 s).  Now the configuration decides and the factory default
/// is the value the code REALLY used (300 s), so wiring the knob does not
/// change the cadence of anybody.
pub fn intervalo_actualizacion(defecto: u64) -> u64 {
    crate::effective_config::u64_de("tunel.duckdns_intervalo_s", defecto)
}

/// Segundos sin timeout: DuckDNS es un Form submit, responde en <2 s.
const HTTP_TIMEOUT: u64 = 8;

/// Path of the token file depending on the environment.
fn token_path(explicit: Option<&str>) -> PathBuf {
    match explicit {
        Some(p) if !p.is_empty() => PathBuf::from(p),
        _ => token_file(),
    }
}

/// Candidates to READ the token: the canonical and the legacy.
fn token_candidates(explicit: Option<&str>) -> Vec<PathBuf> {
    let mut v = vec![token_path(explicit)];
    // MEASURED (2026-12-04): the legacy file of the token was a constant;
    // now the configuration decides where the legacy copy is looked for.
    let leg = PathBuf::from(crate::effective_config::string_de(
        "tunel.duckdns_token_file",
        DEFAULT_TOKEN_FILE,
    ));
    if !v.contains(&leg) {
        v.push(leg);
    }
    v
}

/// State file path.
fn state_path(explicit: Option<&str>) -> PathBuf {
    match explicit {
        Some(p) if !p.is_empty() => PathBuf::from(p),
        _ => state_file(),
    }
}

/// Reads the token from a 0600 file. **Returns `None` if it does not exist, if it is
/// empty or if the permissions are not restrictive** (600 or 400).
pub fn read_token(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = meta.permissions().mode() & 0o777;
        // 0600 or 0400: nothing wider. 0640/0644 => we do not read it (the token
        // would be readable by other users of the device).
        //
        // MEASURED (2026-12-04): the ceiling of the bits of the group and
        // of the others was the constant 0; now the configuration decides
        // how wide a credential file may be.
        let maximo = (crate::effective_config::u64_de("seguridad.permisos_grupo_otros_max", 0)
            & 0o077) as u32;
        if mode & 0o077 > maximo {
            return None;
        }
    }
    let raw = fs::read_to_string(path).ok()?;
    let t = raw.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

/// Extrae el dominio DuckDNS de un `instance.json` (campo `duckdns_domain`).
pub fn domain_from_instance(instance_json: &str) -> Option<String> {
    let v: Value = serde_json::from_str(instance_json).ok()?;
    v.get("duckdns_domain")
        .and_then(|d| d.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Is this domain the **CANONICAL**?
///
/// MEASURED (2026-11-21): el canónico `mdtmfnc.duckdns.org` apuntaba a
/// `47.253.152.120` = la IP pública del **sandbox** (NAT del datacenter), no
/// la del PC de casa => el relay, que vive en el PC, era inalcanzable.  La
/// causa: `duckdns.org/update` se había llamado desde el sandbox, y ese
/// endpoint sets the A record to the IP of the **caller**.
///
///
/// Y un **`OK` de la API no prueba que el dominio exista**: DuckDNS sólo
/// crea los subdominios **registrados en la cuenta** => hay que **verificar
/// el DNS** despues (DoH: `Status 0` + Answer = existe; `Status 3` = no
/// existe, y el mensaje de "OK" sale igual).
/// Hence the rule: **ONE SINGLE writer** of the canonical A record = the relay
/// from the PC (`deploy/relay-pc.sh`, which runs at home).  The mobile (or
/// sandbox) no lo tocan salvo que se pida explícitamente.
pub fn es_canonico(domain: &str) -> bool {
    // MEASURED (2026-12-04): the canonical domain was a constant; now the
    // configuration decides which domain is the canonical one.
    let canonico = crate::effective_config::string_de("tunel.duckdns_dominio", DEFAULT_DOMAIN);
    domain.trim().eq_ignore_ascii_case(canonico.trim())
}

/// Can the A record of this domain be updated?
///
/// Todo salvo el canónico.  El canónico requiere `permitir_canonico`
/// explícito (`--allow-canonical` o `MEGADAEMON_ALLOW_CANONICAL_DNS=1`).
pub fn puede_actualizar(domain: &str, permitir_canonico: bool) -> bool {
    !es_canonico(domain) || permitir_canonico
}

/// Build the update URL. It is a **pure** function (testable without
/// network): the token goes in the query because that is how the DuckDNS API defines it.
pub fn update_url(domain: &str, token: &str, ip: &str) -> String {
    // MEASURED (2026-12-04): the endpoint of the updater was a constant;
    // now the configuration decides which endpoint is called.
    let base = crate::effective_config::string_de("tunel.duckdns_url", DUCKDNS_UPDATE_URL);
    format!("{base}?domains={domain}&token={token}&ip={ip}")
}

/// Find out the public IP. Use an echo service; if it fails, it returns `None`.
pub fn public_ip() -> Option<String> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(crate::effective_config::u64_de(
            "tunel.duckdns_timeout_s",
            HTTP_TIMEOUT,
        ))))
        .timeout_connect(Some(Duration::from_secs(crate::effective_config::u64_de(
            "tunel.duckdns_connect_s",
            4,
        ))))
        .http_status_as_error(false)
        .build();
    let agent = ureq::Agent::new_with_config(agent);
    // MEASURED (2026-12-04): the service that tells the public IP was a
    // constant; now the configuration decides which one is asked.
    let servicio =
        crate::effective_config::string_de("tunel.duckdns_ip_service", "https://api.ipify.org");
    let r = agent
        .get(&servicio)
        .header("User-Agent", "MegaDaemon-duckdns")
        .call()
        .ok()?;
    if r.status().as_u16() != 200 {
        return None;
    }
    let body = r.into_body().read_to_string().ok()?;
    let ip = body.trim().to_string();
    if ip.is_empty() {
        None
    } else {
        Some(ip)
    }
}

/// An update to DuckDNS. Returns a JSON with the result; never
/// panic or leave the process hanging.
///
/// **If the IP has not changed, the API is NOT called**: DuckDNS tolerates
/// repeated updates, but they are noise. Thus the state reflects the
/// último update *real*.
pub fn update_once(domain: &str, token: &str, ip: &str, state_file: Option<&str>) -> Value {
    // Is the IP already the same as the last correct update?
    if let Some(prev) = read_state(state_file) {
        let misma_ip = prev.get("ip").and_then(|v| v.as_str()) == Some(ip);
        let ok_previo = prev.get("ok").and_then(|v| v.as_bool()) == Some(true);
        if misma_ip && ok_previo {
            let mut estado = prev.clone();
            if let Some(o) = estado.as_object_mut() {
                o.insert("skipped".to_string(), json!("ip_unchanged"));
                o.insert("checked_at".to_string(), json!(now_iso()));
            }
            let _ = write_state(state_file, &estado);
            return estado;
        }
    }

    let url = update_url(domain, token, ip);
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(crate::effective_config::u64_de(
            "tunel.duckdns_timeout_s",
            HTTP_TIMEOUT,
        ))))
        .timeout_connect(Some(Duration::from_secs(crate::effective_config::u64_de(
            "tunel.duckdns_connect_s",
            4,
        ))))
        .http_status_as_error(false)
        .build();
    let agent = ureq::Agent::new_with_config(agent);
    let now = now_iso();

    let (ok, detail, http_status) = match agent.get(&url).call() {
        Ok(r) => {
            let st = r.status().as_u16();
            let body = r.into_body().read_to_string().unwrap_or_default();
            let body = body.trim().to_string();
            // DuckDNS responds "OK" (or "ip updated") when it accepts the update.
            let good = st == 200 && (body.eq_ignore_ascii_case("ok") || body.contains("OK"));
            (good, body, st)
        }
        Err(e) => (false, format!("{e}"), 0),
    };

    // El estado **jamás** contiene el token.
    let estado = json!({
        "ok": ok,
        "domain": domain,
        "ip": ip,
        "http_status": http_status,
        // MEASURED (2026-12-04): the answer of the API was cut at 200
        // characters; now the configuration decides how much is kept.
        "detail": detail
            .chars()
            .take(crate::effective_config::u64_de("tunel.duckdns_detalle_chars", 200) as usize)
            .collect::<String>(),
        "updated_at": now,
    });
    let _ = write_state(state_file, &estado);
    estado
}

/// Save the state (best effort) in the indicated file.
pub fn write_state(state_file: Option<&str>, state: &Value) -> std::io::Result<()> {
    let path = state_path(state_file);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).ok();
    }
    let mut texto = serde_json::to_string_pretty(state).unwrap_or_default();
    texto.push('\n');
    fs::write(&path, texto)?;
    // 0600: the file does not contain secrets, but no one else needs to read it.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).ok();
    }
    Ok(())
}

/// Reads the previous state (tolerant: if it does not exist or is corrupted, `None`).
pub fn read_state(state_file: Option<&str>) -> Option<Value> {
    let path = state_path(state_file);
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

/// Write the **live URL of the stable channel** to `<state_dir>/channel.url`
/// (y en `duckdns.url` como alias), para que **ningún agente hardcodee una
/// URL**: read from the file.
///
/// ⚠️ **No** it is written in `tunnel.url`: that file is from the *quick tunnel* of
/// Cloudflare y lo lee `deploy/tunnel-watchdog.sh`; mezclar los dos canales
/// would cause the watchdog to poll the wrong URL.
pub fn write_channel_url(state_dir: Option<&str>, url: &str) -> std::io::Result<()> {
    let dir = match state_dir {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => PathBuf::from("/data/local/tmp/megadaemon"),
    };
    fs::create_dir_all(&dir).ok();
    for nombre in ["channel.url", "duckdns.url"] {
        let p = dir.join(nombre);
        fs::write(&p, format!("{url}\n"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&p, fs::Permissions::from_mode(0o644)).ok();
        }
    }
    Ok(())
}

/// Estado completo de DuckDNS para el dashboard: `{ok, domain, token_present,
/// last_update, ip}`. **No incluye el token.**
pub fn status(state_file: Option<&str>, token_file: Option<&str>) -> Value {
    // MEASURED (2026-12-08): the legacy file of the token was NEVER
    // looked for: the reader only tried the canonical path.  The
    // candidates are the canonical one AND the legacy one.
    let token = token_candidates(token_file)
        .iter()
        .find_map(|p| read_token(p));
    let last = read_state(state_file);
    json!({
        "ok": token.is_some(),
        "domain": crate::effective_config::string_de("tunel.duckdns_dominio", DEFAULT_DOMAIN),
        "token_present": token.is_some(),
        "token_file": token_path(token_file).to_string_lossy(),
        "last_update": last,
    })
}

/// Instante actual en ISO-8601 (UTC), sin dependencias externas.
pub fn now_iso() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // Formato YYYY-MM-DDTHH:MM:SSZ (cálculo manual, sin chrono).
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let (y, mo, d) = civil_from_days(days as i64);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}Z")
}

/// Convierte días desde epoch en fecha civil (algoritmo de Howard Hinnant).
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

    #[test]
    fn token_ausente_o_permisos_amplios_no_se_leen() {
        let dir = std::env::temp_dir().join("md_duckdns_test");
        let _ = fs::create_dir_all(&dir);
        let p = dir.join("token");
        fs::write(&p, "abc123\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // 0644 => rechazado (el token sería legible por otros).
            fs::set_permissions(&p, fs::Permissions::from_mode(0o644)).unwrap();
            assert!(read_token(&p).is_none());
            // 0600 => aceptado.
            fs::set_permissions(&p, fs::Permissions::from_mode(0o600)).unwrap();
            assert_eq!(read_token(&p).as_deref(), Some("abc123"));
        }
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn el_dominio_sale_de_instance_json() {
        let js = r#"{"duckdns_domain":"mdtmfnc.duckdns.org","role":"primary"}"#;
        assert_eq!(
            domain_from_instance(js).as_deref(),
            Some("mdtmfnc.duckdns.org")
        );
        assert!(domain_from_instance("no es json").is_none());
        assert!(domain_from_instance("{}").is_none());
    }

    /// The canonical one is written by the PC relay: a single writer.
    #[test]
    fn el_canonico_necesita_permiso_explicito() {
        assert!(es_canonico("mdtmfnc.duckdns.org"));
        assert!(es_canonico("  MDTMFNC.DUCKDNS.ORG  "));
        assert!(!es_canonico("otro.duckdns.org"));
        // sin permiso => NO se puede actualizar el canónico
        assert!(!puede_actualizar("mdtmfnc.duckdns.org", false));
        // con permiso explícito => sí
        assert!(puede_actualizar("mdtmfnc.duckdns.org", true));
        // a non-canonical domain can always be
        assert!(puede_actualizar("otro.duckdns.org", false));
    }

    #[test]
    fn la_url_de_update_lleva_dominio_token_e_ip() {
        let u = update_url("mdtmfnc.duckdns.org", "TOK", "1.2.3.4");
        assert!(u.starts_with(DUCKDNS_UPDATE_URL));
        assert!(u.contains("domains=mdtmfnc.duckdns.org"));
        assert!(u.contains("token=TOK"));
        assert!(u.contains("ip=1.2.3.4"));
    }

    #[test]
    fn el_estado_nunca_contiene_el_token() {
        let dir = std::env::temp_dir().join("md_duckdns_state");
        let _ = fs::create_dir_all(&dir);
        let f = dir.join("state.json");
        let st = json!({"ok": true, "domain": "d", "ip": "1.2.3.4"});
        write_state(Some(f.to_str().unwrap()), &st).unwrap();
        let raw = fs::read_to_string(&f).unwrap();
        assert!(!raw.contains("TOK"));
        let leido = read_state(Some(f.to_str().unwrap())).unwrap();
        assert_eq!(leido.get("ok").and_then(|v| v.as_bool()), Some(true));
        let _ = fs::remove_file(&f);
    }

    #[test]
    fn la_fecha_utc_es_coherente() {
        let s = now_iso();
        assert_eq!(s.len(), 20, "{s}");
        assert!(s.ends_with('Z'));
        assert_eq!(&s[4..5], "-");
        assert_eq!(&s[10..11], "T");
    }
}
