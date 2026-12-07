// ! MegaDaemon v13.4 — Alert system.
//!
// ! A daemon that works alone needs to be able to **warn**: low battery, thermal,
// ! disk full, task queue overflowing, medical appointment tomorrow, pharmacological
// ! reminder, app that has been updated with manifest changes, etc.
//!
// ! Design rules:
//!
// ! * **deduplication by key**: the same repeated condition does not generate a
// !   barrage of alerts; increments a counter and updates the last time;
//! * **severidad** (`info`/`warn`/`crit`) y **ventana de silenciado**;
// ! * **acknowledge**: The user (or agent) can acknowledge an alert and it is
// !   recorded, not deleted;
// ! * **delivered** in three destinations: memory, NDJSON file (persistent) and
//!   webhook opcional (`MEGADAEMON_ALERT_WEBHOOK`);
//! * **reglas evaluables**: `check_rules()` corre reglas reales contra el
// !   device status (power, disk, queue, appointments detected).

use serde_json::{json, Value};
use std::io::Write;
use std::sync::{Mutex, OnceLock};

/// Severidad.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Info,
    Warn,
    Crit,
}

impl Severity {
    pub fn as_str(&self) -> &'static str {
        match self {
            Severity::Info => "info",
            Severity::Warn => "warn",
            Severity::Crit => "crit",
        }
    }
    pub fn parse(s: &str) -> Severity {
        match s {
            "crit" | "critical" | "grave" => Severity::Crit,
            "warn" | "warning" | "aviso" => Severity::Warn,
            _ => Severity::Info,
        }
    }
}

// / An alert issued.
#[derive(Clone, Debug)]
pub struct Alert {
    pub id: String,
    pub rule: String,
    pub severity: Severity,
    pub title: String,
    pub body: String,
    pub source: String,
    pub dedup_key: String,
    pub count: u32,
    pub created_at: u64,
    pub last_seen: u64,
    pub acknowledged: bool,
    pub ack_at: Option<u64>,
}

fn store() -> &'static Mutex<Vec<Alert>> {
    static S: OnceLock<Mutex<Vec<Alert>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Vec::new()))
}

fn path() -> String {
    format!("{}/alerts.ndjson", crate::cockpit_server::state_dir())
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// / Default mute window (seconds) for the same key.
const DEDUP_WINDOW: u64 = 3600;

// / Issues an alert. Returns the id (same id if the key already existed).
pub fn raise(rule: &str, severity: Severity, title: &str, body: &str, dedup_key: &str) -> String {
    let key = if dedup_key.is_empty() {
        rule
    } else {
        dedup_key
    };
    let ts = now();
    let mut s = store().lock().unwrap_or_else(|p| p.into_inner());
    let existing = s
        .iter_mut()
        .find(|a| a.dedup_key == key && ts.saturating_sub(a.last_seen) < DEDUP_WINDOW);
    let (id, _count, is_new) = match existing {
        Some(a) => {
            a.count += 1;
            a.last_seen = ts;
            a.title = title.to_string();
            a.body = body.to_string();
            a.severity = severity;
            (a.id.clone(), a.count, false)
        }
        None => {
            let id = format!("alert-{}-{}", ts, s.len() + 1);
            s.push(Alert {
                id: id.clone(),
                rule: rule.to_string(),
                severity,
                title: title.to_string(),
                body: body.to_string(),
                source: "megadaemon".to_string(),
                dedup_key: key.to_string(),
                count: 1,
                created_at: ts,
                last_seen: ts,
                acknowledged: false,
                ack_at: None,
            });
            (id, 1, true)
        }
    };
    drop(s);
    if is_new {
        append_disk(&json!({
            "id": id, "rule": rule, "severity": severity.as_str(),
            "title": title, "body": body, "dedup_key": key, "ts": ts,
        }));
        deliver(&json!({
            "id": id, "rule": rule, "severity": severity.as_str(),
            "title": title, "body": body, "ts": ts,
        }));
    }
    id
}

// / Acknowledges an alert.
pub fn acknowledge(id: &str) -> bool {
    let mut s = store().lock().unwrap_or_else(|p| p.into_inner());
    if let Some(a) = s.iter_mut().find(|a| a.id == id) {
        a.acknowledged = true;
        a.ack_at = Some(now());
        true
    } else {
        false
    }
}

// / List of alerts (optionally filtered by minimum severity).
pub fn list(min_severity: Option<Severity>, include_ack: bool, limit: usize) -> Value {
    let s = store().lock().unwrap_or_else(|p| p.into_inner());
    let mut items: Vec<Value> = s
        .iter()
        .filter(|a| include_ack || !a.acknowledged)
        .filter(|a| match min_severity {
            Some(min) => a.severity >= min,
            None => true,
        })
        .map(|a| {
            json!({
                "id": a.id, "rule": a.rule, "severity": a.severity.as_str(),
                "title": a.title, "body": a.body, "source": a.source,
                "count": a.count, "created_at": a.created_at, "last_seen": a.last_seen,
                "acknowledged": a.acknowledged, "ack_at": a.ack_at,
            })
        })
        .collect();
    items.sort_by(|x, y| {
        let sx = x["severity"].as_str().unwrap_or("info");
        let sy = y["severity"].as_str().unwrap_or("info");
        let rank = |s: &str| match s {
            "crit" => 2,
            "warn" => 1,
            _ => 0,
        };
        rank(sy).cmp(&rank(sx)).then(
            y["last_seen"]
                .as_u64()
                .unwrap_or(0)
                .cmp(&x["last_seen"].as_u64().unwrap_or(0)),
        )
    });
    let total = items.len();
    items.truncate(limit.clamp(1, 500));
    json!({ "ok": true, "total": total, "returned": items.len(), "alerts": items })
}

// / Status of the alert system.
pub fn status() -> Value {
    let s = store().lock().unwrap_or_else(|p| p.into_inner());
    let crit = s
        .iter()
        .filter(|a| a.severity == Severity::Crit && !a.acknowledged)
        .count();
    let warn = s
        .iter()
        .filter(|a| a.severity == Severity::Warn && !a.acknowledged)
        .count();
    let info = s
        .iter()
        .filter(|a| a.severity == Severity::Info && !a.acknowledged)
        .count();
    json!({
        "ok": true,
        "active": crit + warn + info,
        "crit": crit, "warn": warn, "info": info,
        "total_emitted": s.len(),
        "dedup_window_s": DEDUP_WINDOW,
        "persistence": path(),
    })
}

// / Eliminates accused alerts (cleaning).
pub fn prune() -> usize {
    let mut s = store().lock().unwrap_or_else(|p| p.into_inner());
    let before = s.len();
    s.retain(|a| !a.acknowledged);
    before - s.len()
}

// / Write to the persistent file.
fn append_disk(entry: &Value) {
    let _ = std::fs::create_dir_all(crate::cockpit_server::state_dir());
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path())
    {
        let _ = writeln!(f, "{}", entry);
    }
}

// / Optional external delivery (webhook). It does not block the broadcast.
///
/// MEASURED (2026-12-03): la entrega usaba el binario `curl` de Termux
/// (`/data/data/com.termux/files/usr/bin/curl`) y el movil NO TIENE curl
/// ni wget (medido el 2026-11-21) => la entrega NUNCA funciono en el movil,
// / even if the channel seemed configured.  Now the delivery is done by
// /own daemon with its HTTP client (ureq + rustls): no processes
// / external and with TLS.
fn deliver(entry: &Value) {
    let Some(url) = webhook_efectivo() else {
        return;
    };
    let body = entry.clone();
    std::thread::spawn(move || {
        let _ = enviar_webhook(&url, &body);
    });
}

// / The file with the configuration of the delivery channel.
const CHANNEL_FILE: &str = "alerts-channel.json";

// / The path of the channel configuration file.
fn channel_path() -> String {
    format!("{}/{}", crate::cockpit_server::state_dir(), CHANNEL_FILE)
}

// / The delivery channel: WHERE alerts go outside of MegaDaemon.
///
// / MEASURED (2026-12-03): the channel could only be configured with the env
/// `MEGADAEMON_ALERT_WEBHOOK` (que solo pone el servicio) => en la UI
// / it said "Channel none / Configured no" and the boss: "it must be fixed yes or
// / yes". Now there is a PERSISTED configuration that is set from the UI; the
// / env continues sending if it is set (it is the system one).
pub fn channel_config() -> Value {
    if let Ok(url) = std::env::var("MEGADAEMON_ALERT_WEBHOOK") {
        let url = url.trim().to_string();
        if !url.is_empty() {
            return json!({
                "configured": true,
                "kind": "webhook",
                "host": host_de(&url),
                "source": "environment",
                "note": "MEGADAEMON_ALERT_WEBHOOK is set: the alerts are also delivered outside MegaDaemon",
            });
        }
    }
    if let Ok(raw) = std::fs::read_to_string(channel_path()) {
        if let Ok(v) = serde_json::from_str::<Value>(&raw) {
            let url = v
                .get("url")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if !url.is_empty() {
                return json!({
                    "configured": true,
                    "kind": "webhook",
                    "host": host_de(&url),
                    "source": "saved",
                    "note": "the alerts are delivered to the webhook saved in the daemon (it can be changed from here)",
                });
            }
        }
    }
    json!({
        "configured": false,
        "kind": "none",
        "source": "none",
        "note": "no delivery channel: the alerts only live in MegaDaemon (set a webhook URL here to deliver them outside)",
    })
}

// /The host of a URL (without the credentials).
fn host_de(url: &str) -> String {
    url.split("//")
        .nth(1)
        .and_then(|r| r.split('/').next())
        .unwrap_or("configured")
        .to_string()
}

// / Save the delivery channel (the webhook URL).  Returns the state.
pub fn set_channel(url: &str) -> Result<Value, String> {
    let url = url.trim();
    if url.is_empty() {
        return Err("the webhook URL is empty".to_string());
    }
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("the webhook URL must be http:// or https://".to_string());
    }
    let dir = crate::cockpit_server::state_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("mkdir {}: {}", dir, e))?;
    let path = channel_path();
    let body = serde_json::to_string_pretty(&json!({ "url": url, "saved_at": now() }))
        .map_err(|e| e.to_string())?;
    // 0600: The URL can carry a token.
    write_0600(&path, body.as_bytes())?;
    Ok(channel_config())
}

// /Deletes the saved delivery channel.
pub fn clear_channel() -> Result<Value, String> {
    let p = channel_path();
    if std::path::Path::new(&p).exists() {
        std::fs::remove_file(&p).map_err(|e| format!("remove {}: {}", p, e))?;
    }
    Ok(channel_config())
}

// / Write a file with permissions 0600.
fn write_0600(path: &str, data: &[u8]) -> Result<(), String> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .map_err(|e| format!("open {}: {}", path, e))?;
    f.write_all(data)
        .map_err(|e| format!("write {}: {}", path, e))?;
    Ok(())
}

// / The effective URL of the webhook (sent first, then saved).
fn webhook_efectivo() -> Option<String> {
    if let Ok(url) = std::env::var("MEGADAEMON_ALERT_WEBHOOK") {
        let u = url.trim().to_string();
        if !u.is_empty() {
            return Some(u);
        }
    }
    let raw = std::fs::read_to_string(channel_path()).ok()?;
    let v: Value = serde_json::from_str(&raw).ok()?;
    let url = v
        .get("url")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if url.is_empty() {
        None
    } else {
        Some(url)
    }
}

// / Send a JSON to a URL with the daemon's own HTTP client.
fn enviar_webhook(url: &str, entry: &Value) -> Result<u16, String> {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(15)))
        .timeout_connect(Some(std::time::Duration::from_secs(5)))
        .http_status_as_error(false)
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let resp = agent
        .post(url)
        .header("Content-Type", "application/json")
        .send_json(entry.clone())
        .map_err(|e| e.to_string())?;
    Ok(resp.status().as_u16())
}

// / Send a test alert through the channel (and say if it worked).
pub fn test_channel() -> Value {
    let cfg = channel_config();
    if cfg["configured"] != json!(true) {
        return json!({
            "ok": false,
            "error": "no delivery channel is configured",
            "hint": "set a webhook URL first",
        });
    }
    let url = webhook_efectivo().unwrap_or_default();
    match enviar_webhook(
        &url,
        &json!({
            "id": "test",
            "rule": "channel.test",
            "severity": "info",
            "title": "MegaDaemon test alert",
            "body": "the delivery channel works",
            "source": "test",
        }),
    ) {
        Ok(code) => json!({ "ok": true, "status": code, "host": host_de(&url) }),
        Err(e) => json!({ "ok": false, "error": e, "host": host_de(&url) }),
    }
}

// /Battery percentage (0 if could not be read).
fn batt(p: &crate::power_policy::PowerState) -> u8 {
    p.capacity_pct.unwrap_or(0)
}

// / Rules evaluable against the actual state of the device.
pub fn check_rules() -> Value {
    let mut raised = vec![];

    // 1) Energía.
    let (pstate, pol) = crate::power_policy::current_policy();
    if batt(&pstate) <= 15 && !pstate.charging {
        raised.push(raise(
            "power.battery_low",
            Severity::Crit,
            "Battery very low",
            &format!(
                "Battery at {} % without the charger: the heavy tasks are stopped.",
                batt(&pstate)
            ),
            "power.battery_low",
        ));
    } else if batt(&pstate) <= 25 && !pstate.charging {
        raised.push(raise(
            "power.battery_low",
            Severity::Warn,
            "Low battery",
            &format!("Battery at {} % without the charger.", batt(&pstate)),
            "power.battery_low",
        ));
    }
    if pstate.thermal_hot {
        raised.push(raise(
            "power.thermal",
            Severity::Warn,
            "Temperatura alta",
            "The system reports a high thermal state: the load is reduced.",
            "power.thermal",
        ));
    }

    // 2) Disk.
    let df = crate::android::root_exec("df -P /data | tail -1", 15_000, 2048);
    if let Some(pct) = df
        .stdout
        .split_whitespace()
        .last()
        .and_then(|s| s.trim_end_matches('%').parse::<u32>().ok())
    {
        if pct >= 95 {
            raised.push(raise(
                "storage.full",
                Severity::Crit,
                "Almacenamiento casi lleno",
                &format!("/data al {} % de uso.", pct),
                "storage.full",
            ));
        } else if pct >= 88 {
            raised.push(raise(
                "storage.full",
                Severity::Warn,
                "Almacenamiento alto",
                &format!("/data al {} % de uso.", pct),
                "storage.full",
            ));
        }
    }

    // 3) Task queue overflowing or stuck.
    let st = crate::task_scheduler::stats();
    let failed = st["by_state"]["failed"].as_u64().unwrap_or(0);
    if failed > 0 {
        raised.push(raise(
            "tasks.failed",
            Severity::Warn,
            "Tareas fallidas",
            &format!("{} tareas en estado fallido.", failed),
            "tasks.failed",
        ));
    }
    let pending = st["by_state"]["pending"].as_u64().unwrap_or(0);
    if pending > 50 {
        raised.push(raise(
            "tasks.backlog",
            Severity::Warn,
            "Cola de tareas creciendo",
            &format!("{} tareas pendientes.", pending),
            "tasks.backlog",
        ));
    }

    // 4) Appointments/reminders detected by the messaging module.
    if let Some(cands) = crate::messaging::alert_candidates()
        .get("candidates")
        .cloned()
    {
        if let Some(arr) = cands.as_array() {
            for c in arr.iter().take(5) {
                raised.push(raise(
                    "health.appointment",
                    Severity::Info,
                    "Cita o recordatorio detectado",
                    &format!(
                        "{} ({})",
                        c["text"]
                            .as_str()
                            .unwrap_or("")
                            .chars()
                            .take(160)
                            .collect::<String>(),
                        c["when"].as_str().unwrap_or("sin fecha")
                    ),
                    &format!("health.appointment:{}", c["id"].as_str().unwrap_or("?")),
                ));
            }
        }
    }

    json!({
        "ok": true,
        "checked": 5,
        "raised": raised.len(),
        "ids": raised,
        "power": { "battery_pct": batt(&pstate), "charging": pstate.charging,
                   "thermal_hot": pstate.thermal_hot, "allow_heavy": pol.allow_heavy },
    })
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn la_severidad_se_parsea_y_se_ordena() {
        assert_eq!(Severity::parse("crit"), Severity::Crit);
        assert_eq!(Severity::parse("aviso"), Severity::Warn);
        assert_eq!(Severity::parse("cualquier cosa"), Severity::Info);
        assert!(Severity::Crit > Severity::Warn);
        assert!(Severity::Warn > Severity::Info);
    }

    # [test]
    fn deduplica_por_clave() {
        let a = raise("test.dedup", Severity::Info, "A", "b", "k1");
        let b = raise("test.dedup", Severity::Info, "A", "b", "k1");
        assert_eq!(a, b, "la misma clave debe devolver el mismo id");
        let s = store().lock().unwrap_or_else(|p| p.into_inner());
        let al = s.iter().find(|x| x.id == a).unwrap();
        assert_eq!(al.count, 2, "el contador debeCREMENTar");
    }

    # [test]
    fn acuse_marca_y_filtra() {
        let id = raise("test.ack", Severity::Warn, "T", "B", "k-ack");
        assert!(list(None, false, 100)["alerts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["id"] == json!(id)));
        assert!(acknowledge(&id));
        assert!(!list(None, false, 100)["alerts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["id"] == json!(id)));
        assert!(list(None, true, 100)["alerts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["id"] == json!(id)));
    }

    # [test]
    fn el_filtro_por_severidad_respeta_el_minimo() {
        raise("test.sev.info", Severity::Info, "i", "b", "k-info");
        raise("test.sev.crit", Severity::Crit, "c", "b", "k-crit");
        let crit = list(Some(Severity::Crit), true, 100);
        let arr = crit["alerts"].as_array().unwrap();
        assert!(arr.iter().all(|a| a["severity"] == json!("crit")));
    }
}
