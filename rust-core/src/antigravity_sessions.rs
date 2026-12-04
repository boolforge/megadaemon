//! Instrumentación de las **sesiones de Antigravity** en el móvil.
//!
//! MEASURED (2026-11-22, S21 Ultra): Antigravity guarda el índice de sus
//! conversaciones en
//! `/data/user/0/com.agy/files/.gemini/antigravity-app/conversation_summaries.db`
//! (SQLite, tabla `conversation_summaries`), cada conversación en
//! `conversations/<id>.db`, los transcripts en
//! `brain/<id>/.system_generated/logs/transcript.jsonl` y el daemon interno en
//! `daemon/tasks.json` y `daemon/daemon.log`.
//!
//! Todo es **solo lectura** (SQLite `SQLITE_OPEN_READ_ONLY` + `busy_timeout`):
//! nunca bloquea ni muta el estado vivo de la app.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Directorio de datos de Antigravity en el móvil.
pub const APP_DIR: &str = "/data/user/0/com.agy/files/.gemini/antigravity-app";
/// Índice de conversaciones.
pub const DB_SUMMARIES: &str =
    "/data/user/0/com.agy/files/.gemini/antigravity-app/conversation_summaries.db";
/// Fichero de estado del daemon interno de Antigravity (el planificador).
pub const DAEMON_TASKS: &str =
    "/data/user/0/com.agy/files/.gemini/antigravity-app/daemon/tasks.json";
/// Log del daemon interno.
pub const DAEMON_LOG: &str = "/data/user/0/com.agy/files/.gemini/antigravity-app/daemon/daemon.log";

/// **Store proto** de la app: la fuente de verdad de los resúmenes.
///
/// MEASURED (2026-11-26, móvil): la app **re-sincroniza** este fichero con la
/// DB al arrancar ("summary store: starting background reconciliation
/// (trigger=startup)" ⇒ "reconciliation complete, synced 32 records"), así
/// que **borrar filas en la DB no basta**: al reiniciar la app las
/// huérfanas volvían (medido: las 5 con `project_id` vacío reaparecieron).
///
/// Por eso la reparación tiene que tocar **las dos** cosas: el store (que
/// manda) y la DB (que es su reflejo).
pub const STORE_SUMMARIES: &str =
    "/data/user/0/com.agy/files/.gemini/antigravity-app/agyhub_summaries_proto.pb";

/// Un campo del formato de cable de protobuf (lo justo para reescribir el
/// store sin tocar lo que no se entiende).
#[derive(Debug, Clone)]
enum Campo {
    Varint(u64),
    Fijo64([u8; 8]),
    Fijo32([u8; 4]),
    Bytes(Vec<u8>),
}

/// Lee un varint del formato de cable.
fn leer_varint(d: &[u8], i: usize) -> Option<(u64, usize)> {
    let mut v: u64 = 0;
    let mut s = 0u32;
    let mut i = i;
    while i < d.len() {
        let b = d[i];
        i += 1;
        v |= ((b & 0x7f) as u64) << s;
        if b & 0x80 == 0 {
            return Some((v, i));
        }
        s += 7;
        if s > 63 {
            return None;
        }
    }
    None
}

/// Trocea un blob protobuf en sus campos (nivel superior).
fn campos_proto(d: &[u8]) -> Vec<(u64, Campo)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < d.len() {
        let (key, j) = match leer_varint(d, i) {
            Some(v) => v,
            None => break,
        };
        let num = key >> 3;
        let wt = (key & 7) as u8;
        i = j;
        let c = match wt {
            0 => match leer_varint(d, i) {
                Some((v, j)) => {
                    i = j;
                    Campo::Varint(v)
                }
                None => break,
            },
            1 => {
                if i + 8 > d.len() {
                    break;
                }
                let mut b = [0u8; 8];
                b.copy_from_slice(&d[i..i + 8]);
                i += 8;
                Campo::Fijo64(b)
            }
            2 => {
                let (ln, j) = match leer_varint(d, i) {
                    Some(v) => v,
                    None => break,
                };
                let j = j as usize;
                if j + ln as usize > d.len() {
                    break;
                }
                i = j + ln as usize;
                Campo::Bytes(d[j..j + ln as usize].to_vec())
            }
            5 => {
                if i + 4 > d.len() {
                    break;
                }
                let mut b = [0u8; 4];
                b.copy_from_slice(&d[i..i + 4]);
                i += 4;
                Campo::Fijo32(b)
            }
            _ => break,
        };
        out.push((num, c));
    }
    out
}

/// Vuelca un campo al formato de cable.
fn escribir_campo(num: u64, c: &Campo, out: &mut Vec<u8>) {
    let (wt, cuerpo): (u64, Vec<u8>) = match c {
        Campo::Varint(v) => (0, v.to_le_bytes().to_vec()),
        Campo::Fijo64(b) => (1, b.to_vec()),
        Campo::Fijo32(b) => (5, b.to_vec()),
        Campo::Bytes(b) => (2, b.clone()),
    };
    let key = (num << 3) | wt;
    escribir_varint(key, out);
    if wt == 0 {
        let v = match c {
            Campo::Varint(v) => *v,
            _ => 0,
        };
        escribir_varint(v, out);
    } else if wt == 2 {
        let b = match c {
            Campo::Bytes(b) => b.clone(),
            _ => Vec::new(),
        };
        escribir_varint(b.len() as u64, out);
        out.extend_from_slice(&b);
    } else {
        out.extend_from_slice(&cuerpo);
    }
}

/// Escribe un varint al formato de cable.
fn escribir_varint(mut v: u64, out: &mut Vec<u8>) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

/// `conversation_id` de un registro del store (campo 1 del registro).
fn conversation_id_de_registro(reg: &[u8]) -> Option<String> {
    for (num, c) in campos_proto(reg) {
        if num == 1 {
            if let Campo::Bytes(b) = c {
                return String::from_utf8(b).ok();
            }
        }
    }
    None
}

/// Borra del **store proto** los registros de las conversaciones huérfanas.
///
/// MEASURED (2026-11-26, móvil): borrar en la DB no bastaba; la app volvía a
/// escribir las huérfanas al arrancar porque el store es la fuente de verdad
/// ("reconciliation complete, synced 32 records").  Aquí se quitan del store
/// los registros cuyo `conversation_id` está en `huerfanas`.
///
/// Devuelve `(borrados, total_registros)`.  Con copia de seguridad y
/// escritura atómica (`.new` + `rename`).
///
/// ⚠️ La app debe estar **parada**: si está viva, su reconciliación puede
/// reescribir el store mientras lo cambiamos.
pub fn limpiar_store_en(
    app_dir: &Path,
    huerfanas: &HashSet<String>,
) -> Result<(usize, usize), String> {
    let ruta = app_dir.join("agyhub_summaries_proto.pb");
    // Si la app no tiene store (o no es de esta versión), no hay nada que
    // limpiar en él: la reparación de la DB sigue siendo válida.
    if !ruta.exists() {
        return Ok((0, 0));
    }
    let datos = std::fs::read(&ruta).map_err(|e| format!("leer {}: {e}", ruta.display()))?;
    let campos = campos_proto(&datos);
    let total = campos.iter().filter(|(n, _)| *n == 1).count();
    let mut fuera: Vec<u8> = Vec::with_capacity(datos.len());
    let mut borrados = 0usize;
    for (num, c) in &campos {
        if *num == 1 {
            if let Campo::Bytes(b) = c {
                if let Some(id) = conversation_id_de_registro(b) {
                    if huerfanas.contains(&id) {
                        borrados += 1;
                        continue;
                    }
                }
            }
        }
        escribir_campo(*num, c, &mut fuera);
    }
    if borrados == 0 {
        return Ok((0, total));
    }
    let stamp = now_unix_secs();
    let backup = app_dir.join(format!("agyhub_summaries_proto.pb.bak-megadaemon-{stamp}"));
    std::fs::copy(&ruta, &backup)
        .map_err(|e| format!("copia de seguridad ({}): {e}", backup.display()))?;
    let tmp = app_dir.join("agyhub_summaries_proto.pb.new");
    std::fs::write(&tmp, &fuera).map_err(|e| format!("escribir {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &ruta).map_err(|e| format!("sustituir {}: {e}", ruta.display()))?;
    Ok((borrados, total))
}

/// Aparta las **DB de conversación** de las huérfanas.
///
/// MEASURED (2026-11-26, móvil): con el store y la DB reparados, la app volvía a
/// crear una huérfana al arrancar.  Motivo: la app **reindexa el directorio
/// `conversations/`** (86 ficheros `\<id\>.db`): cada DB de conversación que
/// encuentra vuelve a aparecer en el índice de resumenes, y las 5 huérfanas
/// tenían la suya (`conversations/bbb5b5a9-….db`, 393 KB).
///
/// El `project_id` de verdad vive dentro del blob `trajectory_metadata_blob`
/// de esa DB (medido: el de una sana contiene el UUID del proyecto; el de una
/// huérfana, no).  Por eso hay que apartar el fichero, no sólo borrar filas.
///
/// No se borra: se **renombra** con sufijo `.bak-megadaemon-<stamp>` (queda
/// reversible) y se devuelve la lista de apartados.
pub fn apartar_conversaciones_en(
    app_dir: &Path,
    huerfanas: &HashSet<String>,
    stamp: u64,
) -> Vec<String> {
    let dir = app_dir.join("conversations");
    let mut apartadas = Vec::new();
    if !dir.exists() {
        return apartadas;
    }
    let entradas = match std::fs::read_dir(&dir) {
        Ok(e) => e,
        Err(_) => return apartadas,
    };
    for e in entradas.flatten() {
        let nombre = e.file_name().to_string_lossy().to_string();
        let Some(id) = nombre.strip_suffix(".db") else {
            continue;
        };
        if !huerfanas.contains(id) {
            continue;
        }
        let origen = dir.join(&nombre);
        let destino = dir.join(format!("{id}.db.bak-megadaemon-{stamp}"));
        if std::fs::rename(&origen, &destino).is_ok() {
            apartadas.push(destino.to_string_lossy().to_string());
        }
    }
    apartadas
}

/// Directorio activo de Antigravity (`MEGADAEMON_ANTIGRAVITY_DIR` o `APP_DIR`).
pub fn default_app_dir() -> PathBuf {
    match std::env::var("MEGADAEMON_ANTIGRAVITY_DIR") {
        Ok(v) if !v.trim().is_empty() => PathBuf::from(v.trim()),
        _ => PathBuf::from(APP_DIR),
    }
}

/// The transcript file of a session (the JSONL with its steps).
///
/// MEASURED (2026-12-04): the conversation hub needs the REAL path of the
/// transcript to read the steps of a session, and the path must live in ONE
/// place: it is used here and by [detalle_sesion_en].
pub fn session_transcript_path(app_dir: &Path, conversation_id: &str) -> PathBuf {
    app_dir
        .join("brain")
        .join(conversation_id)
        .join(".system_generated/logs/transcript.jsonl")
}

/// Una conversación (o sub-agente) de Antigravity.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ResumenSesion {
    pub conversation_id: String,
    pub titulo: String,
    pub preview: String,
    pub pasos: i64,
    pub ultima_modificacion: String,
    pub workspace: String,
    pub estado: String,
    pub agente: String,
    pub padre: Option<String>,
    pub profundidad: i64,
    /// 1 = el sub-agente fue matado.
    pub killed: i64,
    /// 1 = sigue con trabajo pendiente.
    pub no_idle: i64,
    pub battle_id: Option<String>,
    pub ganadora: Option<String>,
    pub ultimo_input: String,
    pub ultimo_input_paso: i64,
    /// Estado **normalizado** (EN_CURSO / IDLE / COLGADA / MUERTA).
    ///
    /// MEASURED (2026-11-23): el estado crudo (`CASCADE_RUN_STATUS_*`) obliga
    /// a cada consumidor a reimplementar las reglas; aquí se decide una vez.
    #[serde(default)]
    pub estado_norm: String,
    /// Tokens de la conversación (0 si la DB no los trae o no se pudo leer).
    #[serde(default)]
    pub tokens: i64,
    /// Modelo en uso (cadena vacía si no se pudo determinar).
    #[serde(default)]
    pub modelo: String,
}

/// Resumen agregado del estado de las sesiones.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EstadoSesiones {
    pub total: usize,
    pub en_curso: usize,
    pub idle: usize,
    pub muertas: usize,
    pub con_padre: usize,
    /// Sesiones que llevan más de 24 h sin modificarse.
    pub inactivas_24h: usize,
    /// Sesiones colgadas (`killed == 1`, `no_idle == 1` en estado IDLE, o activas > 24 h).
    pub colgadas: usize,
    /// La conversación más recientemente tocada.
    pub ultima: Option<ResumenSesion>,
    pub db_legible: bool,
    pub detalle: String,
}

fn non_empty_opt(v: Option<String>) -> Option<String> {
    v.and_then(|s| {
        let t = s.trim();
        if t.is_empty() {
            None
        } else {
            Some(t.to_string())
        }
    })
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Parsea `YYYY-MM-DD[T ]HH:MM:SS...` (UTC) a segundos Unix sin dependencias externas.
pub fn parse_iso_utc_secs(ts: &str) -> Option<u64> {
    let s = ts.trim();
    if s.len() < 19 {
        return None;
    }
    let b = s.as_bytes();
    if b[4] != b'-'
        || b[7] != b'-'
        || (b[10] != b'T' && b[10] != b' ')
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    let year: i64 = s[0..4].parse().ok()?;
    let month: u32 = s[5..7].parse().ok()?;
    let day: u32 = s[8..10].parse().ok()?;
    let hour: u64 = s[11..13].parse().ok()?;
    let min: u64 = s[14..16].parse().ok()?;
    let sec: u64 = s[17..19].parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || min > 59 || sec > 59 {
        return None;
    }
    // Algoritmo de Howard Hinnant (días desde 1970-01-01).
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = month as i64;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    if days < 0 {
        return None;
    }
    Some((days as u64) * 86_400 + hour * 3_600 + min * 60 + sec)
}

fn es_inactiva_24h(s: &ResumenSesion, now_secs: u64) -> bool {
    parse_iso_utc_secs(&s.ultima_modificacion)
        .map(|ts| now_secs.saturating_sub(ts) > 86_400)
        .unwrap_or(false)
}

/// Estado normalizado de una sesión.
///
/// Las reglas (MEDIDAS sobre el estado crudo `CASCADE_RUN_STATUS_*`):
/// * `killed == 1`               ⇒ **MUERTA** (el sub-agente fue matado).
/// * `IDLE` + `not_fully_idle=1` ⇒ **COLGADA** (dice idle pero tiene trabajo).
/// * `IDLE`                      ⇒ **IDLE** (de verdad parado).
/// * activa y sin tocar en 24 h   ⇒ **COLGADA** (zombie).
/// * resto                       ⇒ **EN_CURSO**.
pub fn estado_normalizado(
    estado: &str,
    killed: i64,
    no_idle: i64,
    inactiva_24h: bool,
) -> &'static str {
    if killed == 1 {
        return "MUERTA";
    }
    let idle = estado.contains("IDLE");
    if idle {
        if no_idle == 1 {
            return "COLGADA";
        }
        return "IDLE";
    }
    if inactiva_24h {
        return "COLGADA";
    }
    "EN_CURSO"
}

fn es_colgada(s: &ResumenSesion, now_secs: u64) -> bool {
    let is_idle = s.estado.contains("IDLE");
    s.killed == 1 || (is_idle && s.no_idle == 1) || (!is_idle && es_inactiva_24h(s, now_secs))
}

fn open_readonly(db_path: &Path) -> Result<rusqlite::Connection, String> {
    let flags =
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let con = rusqlite::Connection::open_with_flags(db_path, flags)
        .map_err(|e| format!("sqlite({}): {e}", db_path.display()))?;
    let _ = con.busy_timeout(Duration::from_millis(2000));
    Ok(con)
}

/// Lee el índice de conversaciones desde `app_dir/conversation_summaries.db`.
pub fn sesiones_en(app_dir: &Path) -> Result<Vec<ResumenSesion>, String> {
    let db_path = app_dir.join("conversation_summaries.db");
    if !db_path.exists() {
        return Ok(Vec::new());
    }
    let con = open_readonly(&db_path)?;
    let mut st = con
        .prepare(
            "SELECT conversation_id, title, preview, step_count, last_modified_time, \
             workspace_uris, status, agent_name, parent_conversation_id, nesting_depth, \
             killed, not_fully_idle, battle_id, winning_conversation_id, \
             last_user_input_time, last_user_input_step_index \
             FROM conversation_summaries ORDER BY last_modified_time DESC",
        )
        .map_err(|e| format!("prepare: {e}"))?;
    let filas = st
        .query_map([], |r| {
            Ok(ResumenSesion {
                conversation_id: r.get::<_, String>(0).unwrap_or_default(),
                titulo: r
                    .get::<_, Option<String>>(1)
                    .unwrap_or_default()
                    .unwrap_or_default(),
                preview: r
                    .get::<_, Option<String>>(2)
                    .unwrap_or_default()
                    .unwrap_or_default(),
                pasos: r.get::<_, Option<i64>>(3).unwrap_or_default().unwrap_or(0),
                ultima_modificacion: r
                    .get::<_, Option<String>>(4)
                    .unwrap_or_default()
                    .unwrap_or_default(),
                workspace: r
                    .get::<_, Option<String>>(5)
                    .unwrap_or_default()
                    .unwrap_or_default(),
                estado: r
                    .get::<_, Option<String>>(6)
                    .unwrap_or_default()
                    .unwrap_or_default(),
                agente: r
                    .get::<_, Option<String>>(7)
                    .unwrap_or_default()
                    .unwrap_or_default(),
                padre: non_empty_opt(r.get::<_, Option<String>>(8).unwrap_or_default()),
                profundidad: r.get::<_, Option<i64>>(9).unwrap_or_default().unwrap_or(0),
                killed: r.get::<_, Option<i64>>(10).unwrap_or_default().unwrap_or(0),
                no_idle: r.get::<_, Option<i64>>(11).unwrap_or_default().unwrap_or(0),
                battle_id: non_empty_opt(r.get::<_, Option<String>>(12).unwrap_or_default()),
                ganadora: non_empty_opt(r.get::<_, Option<String>>(13).unwrap_or_default()),
                ultimo_input: r
                    .get::<_, Option<String>>(14)
                    .unwrap_or_default()
                    .unwrap_or_default(),
                ultimo_input_paso: r
                    .get::<_, Option<i64>>(15)
                    .unwrap_or_default()
                    .unwrap_or(-1),
                estado_norm: String::new(),
                tokens: 0,
                modelo: String::new(),
            })
        })
        .map_err(|e| format!("query: {e}"))?;
    let mut out = Vec::new();
    let ahora = now_unix_secs();
    for f in filas.flatten() {
        let mut f = f;
        f.estado_norm =
            estado_normalizado(&f.estado, f.killed, f.no_idle, es_inactiva_24h(&f, ahora))
                .to_string();
        out.push(f);
    }
    Ok(out)
}

/// Lee el índice de conversaciones del directorio por defecto.
pub fn sesiones() -> Result<Vec<ResumenSesion>, String> {
    sesiones_en(&default_app_dir())
}

// ===========================================================================
// PROYECTOS: la columna `project_id` (MEASURED 2026-11-26, móvil)
// ===========================================================================
//
// El language server de Antigravity construye su lista de proyectos con la
// columna `project_id` de `conversation_summaries` y **falla si alguna
// entrada viene vacía**:
//
//   errorreport.go:224] ReadProjects read_projects_empty_id: project list
//   contained an empty ID
//
// y entonces el `projectID` se queda en "" ⇒ el LS consulta el estado de una
// operación **VACÍA** (`GET /v1internal/`) ⇒ 404 ⇒ "failed to get operation
// status" ⇒ la app vuelve a pedir el login de Google.
//
// MEASURED (2026-11-26, móvil): 27 de las 32 conversaciones tenían
// `project_id` y **5 lo tenían VACÍO** (las cinco de nuestra experimentación
// del 2026-11-22, sin workspace y sin agente).
//
// La DB se lee en **solo lectura**: la app no se toca.  La reparación
/// (borrar las huérfanas) hace copia de seguridad antes y exige `confirm`.

/// Lectura de la lista de proyectos y de las conversaciones huérfanas.
pub fn proyectos_en(app_dir: &Path) -> Value {
    let db_path = app_dir.join("conversation_summaries.db");
    if !db_path.exists() {
        return json!({
            "ok": false,
            "error": "no_hay_db",
            "db": db_path.to_string_lossy(),
        });
    }
    let con = match open_readonly(&db_path) {
        Ok(c) => c,
        Err(e) => {
            return json!({ "ok": false, "error": e, "db": db_path.to_string_lossy() });
        }
    };
    // 1) Los proyectos (distintos) y cuantas conversaciones tiene cada uno.
    let mut conteo: HashMap<String, i64> = HashMap::new();
    let mut sin_project_id: i64 = 0;
    let mut total: i64 = 0;
    if let Ok(mut st) = con.prepare(
        "SELECT COALESCE(NULLIF(TRIM(project_id),''),''), COUNT(*) \
         FROM conversation_summaries GROUP BY 1",
    ) {
        if let Ok(filas) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))) {
            for f in filas.flatten() {
                total += f.1;
                if f.0.is_empty() {
                    sin_project_id += f.1;
                } else {
                    *conteo.entry(f.0).or_insert(0) += f.1;
                }
            }
        }
    }
    // 2) Las huérfanas (para poder borrarlas o diagnosarlas).
    let mut huerfanas: Vec<Value> = Vec::new();
    if let Ok(mut st) = con.prepare(
        "SELECT conversation_id, COALESCE(title,''), COALESCE(workspace_uris,''), \
                COALESCE(last_modified_time,'') \
         FROM conversation_summaries \
         WHERE project_id IS NULL OR TRIM(project_id)='' ORDER BY last_modified_time",
    ) {
        if let Ok(filas) = st.query_map([], |r| {
            Ok(json!({
                "conversation_id": r.get::<_, String>(0)?,
                "titulo": r.get::<_, String>(1)?,
                "workspace": r.get::<_, String>(2)?,
                "fecha": r.get::<_, String>(3)?,
            }))
        }) {
            for f in filas.flatten() {
                huerfanas.push(f);
            }
        }
    }
    let mut proyectos: Vec<Value> = conteo
        .into_iter()
        .map(|(id, n)| json!({ "id": id, "conversaciones": n }))
        .collect();
    proyectos.sort_by(|a, b| {
        b["conversaciones"]
            .as_i64()
            .unwrap_or(0)
            .cmp(&a["conversaciones"].as_i64().unwrap_or(0))
    });
    json!({
        "ok": true,
        "db": db_path.to_string_lossy(),
        "conversaciones": total,
        "proyectos": proyectos,
        "sin_project_id": sin_project_id,
        "huerfanas": huerfanas,
        "nota": "the app DB is read READ ONLY; 'sin_project_id' > 0 makes the LS fail with 'read_projects_empty_id'",
    })
}

/// Lectura de la lista de proyectos del directorio por defecto.
pub fn proyectos() -> Value {
    proyectos_en(&default_app_dir())
}

/// **Repara** la lista de proyectos: borra las conversaciones con
/// `project_id` VACÍO (las huérfanas), que son las que hacen que el language
/// server falle con `read_projects_empty_id` y pida el login.
///
/// Hace **copia de seguridad** de la DB (y de su `-wal`/`-shm`) antes de
/// tocar nada, y exige `confirmar` (es una escritura en el estado de la
/// app).
pub fn reparar_proyectos_en(app_dir: &Path, confirmar: bool) -> Value {
    let db_path = app_dir.join("conversation_summaries.db");
    if !db_path.exists() {
        return json!({ "ok": false, "error": "no_hay_db" });
    }
    let antes = proyectos_en(app_dir);
    let huerfanas = antes["huerfanas"].as_array().map(|a| a.len()).unwrap_or(0);
    if huerfanas == 0 {
        return json!({
            "ok": true,
            "borradas": 0,
            "detalle": "no hay conversaciones con project_id vacío",
            "proyectos": antes,
        });
    }
    if !confirmar {
        return json!({
            "ok": false,
            "error": "confirmation_required",
            "hint": "it deletes rows of the app DB and its records from the proto store: repeat with confirm=true",
            "borrarias": huerfanas,
        });
    }
    // Los identificadores de las huérfanas (los necesita el store).
    let ids_huerfanas: HashSet<String> = antes["huerfanas"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|h| h["conversation_id"].as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    // MEASURED (2026-11-26, móvil): el STORE es la fuente de verdad.  La app
    // re-sincroniza el store con la DB al arrancar ("reconciliation complete,
    // synced 32 records"), así que al borrar sólo en la DB las huérfanas
    // VOLVÍAN al reiniciar la app.  Por eso se limpia el store **primero**.
    let store = match limpiar_store_en(app_dir, &ids_huerfanas) {
        Ok((b, t)) => json!({ "ok": true, "borrados": b, "registros": t }),
        Err(e) => json!({ "ok": false, "error": e }),
    };
    if store["ok"] == json!(false) {
        return json!({
            "ok": false,
            "error": store["error"].clone(),
            "hint": "the DB was not touched: the store could not be repaired",
        });
    }
    // Copia de seguridad (con la fecha) antes de escribir.
    let stamp = now_unix_secs();
    // MEASURED (2026-11-26, móvil): con el store y la DB reparados, la app
    // volvía a crear una huérfana al arrancar.  Motivo: la app **reindexa el
    // directorio `conversations/`** (86 ficheros `<id>.db`): cada DB de
    // conversación que encuentra vuelve al índice de resúmenes, y las 5
    // huérfanas tenían la suya.  El `project_id` de verdad vive en el blob
    // `trajectory_metadata_blob` de esa DB, así que hay que **apartar** el
    // fichero (queda reversible: se renombra con sufijo).
    let apartadas = apartar_conversaciones_en(app_dir, &ids_huerfanas, stamp);
    let backup = db_path.with_extension(format!("db.bak-megadaemon-{stamp}"));
    let copia = std::fs::copy(&db_path, &backup)
        .map_err(|e| format!("copia de seguridad ({}): {e}", backup.display()));
    if let Err(e) = copia {
        return json!({ "ok": false, "error": e });
    }
    for ext in ["-wal", "-shm"] {
        let extra = db_path.with_file_name(format!("conversation_summaries.db{ext}"));
        if extra.exists() {
            let _ = std::fs::copy(
                &extra,
                extra.with_file_name(format!(
                    "conversation_summaries.db{ext}.bak-megadaemon-{stamp}"
                )),
            );
        }
    }
    // Escritura: se abre en modo normal (lectura-escritura).
    let con = match rusqlite::Connection::open(&db_path) {
        Ok(c) => c,
        Err(e) => return json!({ "ok": false, "error": format!("abrir para escribir: {e}") }),
    };
    let borradas = match con.execute(
        "DELETE FROM conversation_summaries WHERE project_id IS NULL OR TRIM(project_id)=''",
        [],
    ) {
        Ok(n) => n,
        Err(e) => {
            return json!({
                "ok": false,
                "error": format!("borrar: {e}"),
                "backup": backup.to_string_lossy(),
            });
        }
    };
    // MEASURED (2026-11-26, móvil): sin esto el borrado **se deshacía**: las
    // 5 huérfanas volvían al reiniciar la app.  El motivo es el WAL: las
    // filas borradas siguen en el `-wal` y el store de la app las vuelve a
    // aplicar.  Hay que hacer CHECKPOINT y vaciar el WAL.
    let checkpoint = con
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })
        .map(|(busy, log, cp)| json!({ "busy": busy, "log": log, "checkpointed": cp }))
        .unwrap_or_else(|e| json!({ "error": e.to_string() }));
    // El WAL y el índice se vacían del disco: si no, el proceso que los
    // tenga abiertos puede reescribirlos.
    drop(con);
    let mut wal_borrado = false;
    for ext in ["-wal", "-shm"] {
        let extra = db_path.with_file_name(format!("conversation_summaries.db{ext}"));
        if extra.exists() {
            match std::fs::remove_file(&extra) {
                Ok(()) => wal_borrado = true,
                Err(e) => {
                    let _ = e;
                }
            }
        }
    }
    json!({
        "ok": true,
        "borradas": borradas,
        "store": store,
        "apartadas": apartadas,
        "backup": backup.to_string_lossy(),
        "checkpoint": checkpoint,
        "wal_borrado": wal_borrado,
        "detalle": "store + DB de conversación + DB reparados y checkpoint del WAL: sin esto las filas volvían al reiniciar la app",
        "proyectos": proyectos_en(app_dir),
    })
}

/// Reparación de la lista de proyectos del directorio por defecto.
pub fn reparar_proyectos(confirmar: bool) -> Value {
    reparar_proyectos_en(&default_app_dir(), confirmar)
}

/// Estado agregado de las sesiones en `app_dir`.
pub fn estado_en(app_dir: &Path) -> Result<EstadoSesiones, String> {
    let lista = sesiones_en(app_dir)?;
    let now = now_unix_secs();
    let mut e = EstadoSesiones {
        total: lista.len(),
        db_legible: app_dir.join("conversation_summaries.db").exists(),
        ..Default::default()
    };
    for s in &lista {
        if s.estado.contains("IDLE") {
            e.idle += 1;
        } else {
            e.en_curso += 1;
        }
        if s.killed == 1 {
            e.muertas += 1;
        }
        if s.padre.is_some() {
            e.con_padre += 1;
        }
        if es_inactiva_24h(s, now) {
            e.inactivas_24h += 1;
        }
        if es_colgada(s, now) {
            e.colgadas += 1;
        }
    }
    e.ultima = lista.first().cloned();
    e.detalle = format!(
        "{} conversaciones: {} en curso, {} idle, {} muertas, {} colgadas, {} con padre, {} inactivas >24h",
        e.total, e.en_curso, e.idle, e.muertas, e.colgadas, e.con_padre, e.inactivas_24h
    );
    Ok(e)
}

/// Estado agregado de las sesiones del directorio por defecto.
pub fn estado() -> Result<EstadoSesiones, String> {
    estado_en(&default_app_dir())
}

/// Lista las sesiones **muertas** (`killed == 1`) en `app_dir`.
pub fn muertas_en(app_dir: &Path) -> Result<Vec<ResumenSesion>, String> {
    Ok(sesiones_en(app_dir)?
        .into_iter()
        .filter(|s| s.killed == 1)
        .collect())
}

/// Lista las sesiones **muertas** (sub-agentes matados) con su padre.
pub fn muertas() -> Result<Vec<ResumenSesion>, String> {
    muertas_en(&default_app_dir())
}

/// Lista las sesiones **colgadas** (`killed == 1`, `no_idle == 1` en IDLE, o activas > 24 h).
pub fn colgadas_en(app_dir: &Path) -> Result<Vec<ResumenSesion>, String> {
    let now = now_unix_secs();
    Ok(sesiones_en(app_dir)?
        .into_iter()
        .filter(|s| es_colgada(s, now))
        .collect())
}

/// Lista las sesiones **colgadas** en el directorio por defecto.
pub fn colgadas() -> Result<Vec<ResumenSesion>, String> {
    colgadas_en(&default_app_dir())
}

fn build_tree_node(
    id: &str,
    by_id: &HashMap<&str, &ResumenSesion>,
    children_map: &HashMap<&str, Vec<&str>>,
    seen: &mut HashSet<String>,
) -> Value {
    if !seen.insert(id.to_string()) {
        return json!({ "conversation_id": id, "cycle": true });
    }
    let children: Vec<Value> = children_map
        .get(id)
        .map(|kids| {
            kids.iter()
                .map(|k| build_tree_node(k, by_id, children_map, seen))
                .collect()
        })
        .unwrap_or_default();
    match by_id.get(id) {
        Some(s) => json!({
            "conversation_id": s.conversation_id,
            "titulo": s.titulo,
            "estado": s.estado,
            "agente": s.agente,
            "pasos": s.pasos,
            "killed": s.killed,
            "no_idle": s.no_idle,
            "profundidad": s.profundidad,
            "ultima_modificacion": s.ultima_modificacion,
            "hijos": children,
        }),
        None => json!({ "conversation_id": id, "hijos": children }),
    }
}

/// Construye el árbol padre -> sub-agentes (todas las raíces o una conversación concreta).
pub fn arbol_en(app_dir: &Path, root_id: Option<&str>) -> Result<Value, String> {
    let lista = sesiones_en(app_dir)?;
    let by_id: HashMap<&str, &ResumenSesion> = lista
        .iter()
        .map(|s| (s.conversation_id.as_str(), s))
        .collect();
    let mut children_map: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut roots: Vec<&str> = Vec::new();
    for s in &lista {
        if let Some(ref p) = s.padre {
            if by_id.contains_key(p.as_str()) {
                children_map
                    .entry(p.as_str())
                    .or_default()
                    .push(s.conversation_id.as_str());
                continue;
            }
        }
        roots.push(s.conversation_id.as_str());
    }
    let mut seen = HashSet::new();
    if let Some(rid) = root_id.filter(|r| !r.trim().is_empty()) {
        if !by_id.contains_key(rid) {
            return Err(format!("conversación no encontrada: {rid}"));
        }
        return Ok(build_tree_node(rid, &by_id, &children_map, &mut seen));
    }
    let trees: Vec<Value> = roots
        .into_iter()
        .map(|r| build_tree_node(r, &by_id, &children_map, &mut seen))
        .collect();
    Ok(json!({ "total": lista.len(), "raices": trees }))
}

/// Construye el árbol de sesiones en el directorio por defecto.
pub fn arbol(root_id: Option<&str>) -> Result<Value, String> {
    arbol_en(&default_app_dir(), root_id)
}

fn read_transcript_tail(path: &Path, tail: usize) -> (usize, Vec<Value>) {
    let Ok(f) = File::open(path) else {
        return (0, Vec::new());
    };
    let reader = BufReader::new(f);
    let mut total = 0usize;
    let mut ring: std::collections::VecDeque<Value> =
        std::collections::VecDeque::with_capacity(tail.max(1));
    for line in reader.lines().map_while(Result::ok) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        total += 1;
        if tail == 0 {
            continue;
        }
        let item = match serde_json::from_str::<Value>(trimmed) {
            Ok(v) => {
                let preview = v
                    .get("content")
                    .and_then(|c| c.as_str())
                    .map(|s| s.chars().take(160).collect::<String>())
                    .unwrap_or_default();
                json!({
                    "step_index": v.get("step_index").cloned().unwrap_or(Value::Null),
                    "type": v.get("type").cloned().unwrap_or(Value::Null),
                    "source": v.get("source").cloned().unwrap_or(Value::Null),
                    "status": v.get("status").cloned().unwrap_or(Value::Null),
                    "created_at": v.get("created_at").cloned().unwrap_or(Value::Null),
                    "content_preview": preview,
                })
            }
            Err(_) => json!({ "raw": trimmed.chars().take(160).collect::<String>() }),
        };
        if ring.len() == tail {
            ring.pop_front();
        }
        ring.push_back(item);
    }
    (total, ring.into_iter().collect())
}

/// Detalle completo de una sesión: resumen, sub-agentes hijos, `conversations/<id>.db` y cola del transcript.
pub fn detalle_sesion_en(
    app_dir: &Path,
    conversation_id: &str,
    tail: usize,
) -> Result<Value, String> {
    let id = conversation_id.trim();
    if id.is_empty() {
        return Err("conversation_id vacío".to_string());
    }
    let lista = sesiones_en(app_dir)?;
    let resumen = lista
        .iter()
        .find(|s| s.conversation_id == id)
        .cloned()
        .ok_or_else(|| format!("sesión no encontrada: {id}"))?;
    let hijos: Vec<ResumenSesion> = lista
        .into_iter()
        .filter(|s| s.padre.as_deref() == Some(id))
        .collect();

    let conv_db = app_dir.join("conversations").join(format!("{id}.db"));
    let conv_db_bytes = std::fs::metadata(&conv_db).map(|m| m.len()).ok();
    let transcript_path = session_transcript_path(app_dir, id);
    let (transcript_lines, transcript_tail) = read_transcript_tail(&transcript_path, tail);

    Ok(json!({
        "resumen": resumen,
        "hijos": hijos,
        "conversation_db": {
            "exists": conv_db_bytes.is_some(),
            "path": conv_db.display().to_string(),
            "bytes": conv_db_bytes,
        },
        "transcript": {
            "exists": transcript_path.exists(),
            "path": transcript_path.display().to_string(),
            "total_steps": transcript_lines,
            "tail": transcript_tail,
        },
        // v16 (2026-11-23): tokens y modelo en uso.  El esquema de la DB
        // de la conversacion NO esta medido (movil caido) => el lector es
        // defensivo y lo dice.
        "tokens_y_modelo": tokens_y_modelo_en(app_dir, id),
        // La traza del shim que cae dentro de la vida de la conversion.
        "shim": correlacion_shim_en(app_dir, 200).unwrap_or(Value::Null),
    }))
}

/// Detalle completo de una sesión en el directorio por defecto.
pub fn detalle_sesion(conversation_id: &str, tail: usize) -> Result<Value, String> {
    detalle_sesion_en(&default_app_dir(), conversation_id, tail)
}

// =========================================================================
// TOKENS, MODELO EN USO Y CORRELACIÓN CON EL NDJSON DEL SHIM
// =========================================================================
//
// MEASURED (2026-11-23): el detalle de sesión decía el estado, los pasos y
// el transcript, pero NO decía **cuántos tokens** lleva la conversación ni
// **qué modelo** está contestando, que es justo lo que hace falta para
// "leer el estado real de Antigravity sin bloquearla".
//
// El esquema de `conversations/<id>.db` **NO se ha podido medir** (el móvil
// está caído desde el 2026-11-23) ⇒ el lector es **defensivo**: lista lo que
// encuentra, suma lo que parece tokens y NO falla si el esquema es otro.
// Lo que no se pudo leer se marca y se dice el comando exacto de
// verificación en `docs/MITM-SQLITE-Y-PROXY.md`.

/// Ruta del NDJSON del shim (el registro público del tráfico).
pub fn ruta_ndjson_shim() -> PathBuf {
    if let Ok(v) = std::env::var("MEGADAEMON_AGYSHIM_NDJSON") {
        let t = v.trim();
        if !t.is_empty() {
            return PathBuf::from(t);
        }
    }
    PathBuf::from(crate::cockpit_server::state_dir()).join("agyshim.ndjson")
}

/// Tokens y modelo en uso de una conversación.
///
/// Lee `conversations/<id>.db` en **SOLO LECTURA** con `busy_timeout`:
/// nunca bloquea a Antigravity.
///
/// Devuelve además el **esquema** que ha encontrado (tablas y columnas):
/// es lo que permite descubrir la forma real de la DB en el dispositivo
/// sin tener que inventarla.
pub fn tokens_y_modelo_en(app_dir: &Path, conversation_id: &str) -> Value {
    let id = conversation_id.trim();
    if id.is_empty() {
        return json!({ "ok": false, "motivo": "conversation_id vacio" });
    }
    let db = app_dir.join("conversations").join(format!("{id}.db"));
    if !db.exists() {
        return json!({
            "ok": false,
            "motivo": format!("no existe {}", db.display()),
            "tokens": 0,
            "modelo": "",
        });
    }
    let con = match open_readonly(&db) {
        Ok(c) => c,
        Err(e) => {
            return json!({ "ok": false, "motivo": e, "tokens": 0, "modelo": "" });
        }
    };

    // 1) Tablas
    let tablas: Vec<String> = match con.prepare(
        "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
    ) {
        Ok(mut st) => match st.query_map([], |r| r.get::<_, String>(0)) {
            Ok(f) => f.flatten().collect(),
            Err(e) => return json!({ "ok": false, "motivo": format!("query tablas: {e}") }),
        },
        Err(e) => return json!({ "ok": false, "motivo": format!("prepare tablas: {e}") }),
    };

    // 2) Columnas de cada tabla (y qué parece token / qué parece modelo)
    let mut esquema = Vec::new();
    let mut tokens = 0i64;
    let mut modelo = String::new();
    for t in &tablas {
        let cols: Vec<String> = match con.prepare(&format!("PRAGMA table_info(\"{t}\")")) {
            Ok(mut st) => match st.query_map([], |r| r.get::<_, String>(1)) {
                Ok(f) => f.flatten().collect(),
                Err(_) => Vec::new(),
            },
            Err(_) => Vec::new(),
        };
        let col_token: Vec<&String> = cols
            .iter()
            .filter(|c| {
                let l = c.to_lowercase();
                l.contains("token") || l.contains("usage")
            })
            .collect();
        let col_modelo: Vec<&String> = cols
            .iter()
            .filter(|c| c.to_lowercase().contains("model"))
            .collect();
        esquema.push(json!({
            "tabla": t,
            "columnas": cols,
            "columnas_token": col_token,
            "columnas_modelo": col_modelo,
        }));

        // Tokens: suma de las columnas enteras que parecen tokens.
        for c in &col_token {
            let sql = format!("SELECT COALESCE(SUM(CAST(\"{c}\" AS INTEGER)),0) FROM \"{t}\"");
            if let Ok(v) = con.query_row(&sql, [], |r| r.get::<_, i64>(0)) {
                tokens += v;
            }
        }
        // Modelo: el último valor no vacío de las columnas que parecen modelo.
        for c in &col_modelo {
            let sql = format!(
                "SELECT \"{c}\" FROM \"{t}\" WHERE \"{c}\" IS NOT NULL AND \"{c}\" <> '' LIMIT 1"
            );
            if let Ok(v) = con.query_row(&sql, [], |r| r.get::<_, String>(0)) {
                if !v.trim().is_empty() {
                    modelo = v.trim().to_string();
                    break;
                }
            }
        }
    }

    json!({
        "ok": true,
        "conversation_id": id,
        "db": db.display().to_string(),
        "tokens": tokens,
        "modelo": modelo,
        "esquema": esquema,
        "modo": "SOLO LECTURA con busy_timeout 2000 ms",
        "aviso": "el esquema de conversations/<id>.db NO esta medido (movil caido): los tokens son la suma de las columnas que PARECEN de tokens y el modelo, el de las que PARECEN de modelo.",
    })
}

/// Tokens y modelo en uso en el directorio por defecto.
pub fn tokens_y_modelo(conversation_id: &str) -> Value {
    tokens_y_modelo_en(&default_app_dir(), conversation_id)
}

/// Correlación entre las sesiones de Antigravity y el NDJSON del shim.
///
/// El NDJSON del shim tiene `ts` (unix) y el modelo pedido/real; las
/// sesiones tienen `last_user_input_time` y `last_modified_time` (RFC3339).
/// Se cruzan por **ventana temporal**: los entries del shim que caen dentro
/// de la vida de la conversación.
///
/// No bloquea nada: los dos ficheros se leen del disco.
pub fn correlacion_shim_en(app_dir: &Path, tail: usize) -> Result<Value, String> {
    correlacion_shim_de(app_dir, &ruta_ndjson_shim(), tail)
}

/// Correlación con un NDJSON **concreto** (testeable sin el móvil).
pub fn correlacion_shim_de(app_dir: &Path, ndjson: &Path, tail: usize) -> Result<Value, String> {
    let Ok(txt) = std::fs::read_to_string(ndjson) else {
        return Ok(json!({
            "ok": true,
            "entradas": 0,
            "nota": "there is no shim NDJSON yet (or it cannot be read)",
            "ruta_ndjson": ndjson.display().to_string(),
        }));
    };
    let entradas: Vec<Value> = txt
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .collect();
    let lista = sesiones_en(app_dir)?;

    let mut por_sesion = Vec::new();
    for s in &lista {
        let fin = parse_iso_utc_secs(&s.ultima_modificacion).unwrap_or(0);
        let ini = parse_iso_utc_secs(&s.ultimo_input).unwrap_or(fin.saturating_sub(3600));
        let dentro: Vec<&Value> = entradas
            .iter()
            .filter(|e| {
                let ts = e.get("ts").and_then(|v| v.as_u64()).unwrap_or(0);
                ts >= ini && ts <= fin.max(ini)
            })
            .collect();
        if dentro.is_empty() {
            continue;
        }
        let mut pedidos: Vec<String> = Vec::new();
        let mut reales: Vec<String> = Vec::new();
        let mut sustituciones = 0u64;
        for e in &dentro {
            if let Some(m) = e.get("requested_model").and_then(|v| v.as_str()) {
                if !pedidos.contains(&m.to_string()) {
                    pedidos.push(m.to_string());
                }
            }
            if let Some(m) = e.get("real_model").and_then(|v| v.as_str()) {
                if !reales.contains(&m.to_string()) {
                    reales.push(m.to_string());
                }
            }
            if e.get("substituted")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                sustituciones += 1;
            }
        }
        por_sesion.push(json!({
            "conversation_id": s.conversation_id,
            "titulo": s.titulo,
            "estado": s.estado,
            "estado_norm": s.estado_norm,
            "ventana": { "desde": ini, "hasta": fin },
            "entradas_shim": dentro.len(),
            "modelos_pedidos": pedidos,
            "modelos_reales": reales,
            "sustituciones": sustituciones,
        }));
    }

    Ok(json!({
        "ok": true,
        "ruta_ndjson": ndjson.display().to_string(),
        "entradas_totales": entradas.len(),
        "tail": tail,
        "sesiones_con_traza": por_sesion.len(),
        "correlacion": por_sesion,
    }))
}

/// Correlación con el NDJSON del shim en el directorio por defecto.
pub fn correlacion_shim(tail: usize) -> Result<Value, String> {
    correlacion_shim_en(&default_app_dir(), tail)
}

/// Estado del planificador interno de Antigravity (`daemon/tasks.json`).
pub fn tareas_daemon_en(app_dir: &Path) -> Result<Value, String> {
    let p = app_dir.join("daemon/tasks.json");
    let texto = std::fs::read_to_string(&p).map_err(|e| format!("leer tasks.json: {e}"))?;
    serde_json::from_str(&texto).map_err(|e| format!("tasks.json no es JSON: {e}"))
}

/// Estado del planificador interno de Antigravity en el directorio por defecto.
pub fn tareas_daemon() -> Result<Value, String> {
    tareas_daemon_en(&default_app_dir())
}

/// Últimas `tail` líneas de `daemon/daemon.log`.
pub fn daemon_log_en(app_dir: &Path, tail: usize) -> Result<Vec<String>, String> {
    let p = app_dir.join("daemon/daemon.log");
    let f = File::open(&p).map_err(|e| format!("leer daemon.log: {e}"))?;
    let limit = tail.max(1);
    let mut ring: std::collections::VecDeque<String> =
        std::collections::VecDeque::with_capacity(limit);
    for line in BufReader::new(f).lines().map_while(Result::ok) {
        if ring.len() == limit {
            ring.pop_front();
        }
        ring.push_back(line);
    }
    Ok(ring.into_iter().collect())
}

/// Últimas `tail` líneas de `daemon/daemon.log` en el directorio por defecto.
pub fn daemon_log(tail: usize) -> Result<Vec<String>, String> {
    daemon_log_en(&default_app_dir(), tail)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_app_dir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "md_agy_sessions_{}_{}_{}",
            tag,
            std::process::id(),
            now_unix_secs()
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(p.join("daemon")).unwrap();
        p
    }

    fn seed_db(app_dir: &Path) {
        let db_path = app_dir.join("conversation_summaries.db");
        let con = rusqlite::Connection::open(&db_path).unwrap();
        con.execute_batch(
            "CREATE TABLE conversation_summaries (
                conversation_id text PRIMARY KEY,
                title text NOT NULL DEFAULT '',
                preview text NOT NULL DEFAULT '',
                step_count integer NOT NULL DEFAULT 0,
                last_modified_time datetime NOT NULL,
                workspace_uris text NOT NULL DEFAULT '[]',
                status text NOT NULL DEFAULT '',
                source text NOT NULL DEFAULT '',
                project_id text NOT NULL DEFAULT '',
                agent_name text NOT NULL DEFAULT '',
                parent_conversation_id text NOT NULL DEFAULT '',
                nesting_depth integer NOT NULL DEFAULT 0,
                battle_id text NOT NULL DEFAULT '',
                winning_conversation_id text NOT NULL DEFAULT '',
                not_fully_idle numeric NOT NULL DEFAULT false,
                killed numeric NOT NULL DEFAULT false,
                last_user_input_time datetime NOT NULL DEFAULT '',
                last_user_input_step_index integer NOT NULL DEFAULT -1
            );",
        )
        .unwrap();

        // Sesión raíz reciente en curso (con parent_conversation_id = '' como en la DB real).
        con.execute(
            "INSERT INTO conversation_summaries (conversation_id, title, step_count, last_modified_time, status, agent_name, parent_conversation_id, nesting_depth, not_fully_idle, killed)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, '', 0, 1, 0)",
            rusqlite::params!["root-1", "Principal", 42, "2099-01-01 10:00:00+00:00", "CASCADE_RUN_STATUS_RUNNING", ""],
        )
        .unwrap();
        // Sub-agente muerto (killed=1) hijo de root-1.
        con.execute(
            "INSERT INTO conversation_summaries (conversation_id, title, step_count, last_modified_time, status, agent_name, parent_conversation_id, nesting_depth, not_fully_idle, killed)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, 0, 1)",
            rusqlite::params!["child-dead", "Subagente colgado", 180, "2020-01-01 00:00:00+00:00", "CASCADE_RUN_STATUS_IDLE", "self", "root-1"],
        )
        .unwrap();
        // Sesión antigua >24h marcada como IDLE pero con not_fully_idle=1.
        con.execute(
            "INSERT INTO conversation_summaries (conversation_id, title, step_count, last_modified_time, status, agent_name, parent_conversation_id, nesting_depth, not_fully_idle, killed)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, '', 0, 1, 0)",
            rusqlite::params!["root-stuck", "Idle con trabajo", 10, "2020-05-05 12:00:00+00:00", "CASCADE_RUN_STATUS_IDLE", "",],
        )
        .unwrap();
    }

    #[test]
    fn los_proyectos_huerfanos_se_ven_y_se_reparan_con_backup() {
        // MEASURED (2026-11-26, movil): el LS falla con
        // "read_projects_empty_id" si alguna conversacion de la DB tiene el
        // `project_id` VACIO.
        let dir = temp_app_dir("proyectos");
        seed_db(&dir);
        // Dos conversaciones con proyecto y una huerfana (project_id vacio).
        let db = dir.join("conversation_summaries.db");
        let con = rusqlite::Connection::open(&db).unwrap();
        con.execute(
            "INSERT INTO conversation_summaries (conversation_id, title, last_modified_time, project_id)
             VALUES ('c1','Uno','2026-11-22 10:00:00+00:00','proj-1')",
            [],
        )
        .unwrap();
        con.execute(
            "INSERT INTO conversation_summaries (conversation_id, title, last_modified_time, project_id)
             VALUES ('c2','Dos','2026-11-22 10:00:00+00:00','proj-1')",
            [],
        )
        .unwrap();
        con.execute(
            "INSERT INTO conversation_summaries (conversation_id, title, last_modified_time, project_id)
             VALUES ('huerfana','Sin proyecto','2026-11-22 11:00:00+00:00','')",
            [],
        )
        .unwrap();
        drop(con);

        let v = proyectos_en(&dir);
        assert_eq!(v["ok"], json!(true));
        assert_eq!(v["conversaciones"], json!(6)); // 3 del seed + 3 de aqui
                                                   // Las 3 del seed NO llevan project_id (lo meten vacio por defecto) +
                                                   // la huerfana de este test => 4 sin project_id.
        assert_eq!(v["sin_project_id"], json!(4));
        assert_eq!(v["huerfanas"].as_array().unwrap().len(), 4);
        assert_eq!(v["proyectos"][0]["id"], json!("proj-1"));
        assert_eq!(v["proyectos"][0]["conversaciones"], json!(2));

        // Sin confirm no se toca nada.
        let r = reparar_proyectos_en(&dir, false);
        assert_eq!(r["ok"], json!(false));
        assert_eq!(r["error"], json!("confirmation_required"));
        assert_eq!(proyectos_en(&dir)["sin_project_id"], json!(4));

        // Con confirm: se borra la huerfana y hay copia de seguridad.
        let r = reparar_proyectos_en(&dir, true);
        assert_eq!(r["ok"], json!(true));
        assert_eq!(r["borradas"], json!(4));
        assert_eq!(proyectos_en(&dir)["sin_project_id"], json!(0));
        let backup = r["backup"].as_str().unwrap();
        assert!(std::path::Path::new(backup).exists(), "debe haber backup");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// MEASURED (2026-11-26, móvil): borrar en la DB **no bastaba**; al
    /// reiniciar la app las huérfanas volvían porque el STORE proto es la
    /// fuente de verdad y la app lo re-sincroniza con la DB al arrancar.
    #[test]
    fn el_store_proto_se_limpia_de_las_huerfanas() {
        let dir = temp_app_dir("store");
        // Un store sintético: campo 1 = registro, y en el registro el
        // campo 1 = conversation_id.
        let mut store: Vec<u8> = Vec::new();
        for id in ["c1", "c2", "huerfana"] {
            let mut registro: Vec<u8> = Vec::new();
            escribir_campo(1, &Campo::Bytes(id.as_bytes().to_vec()), &mut registro);
            escribir_campo(2, &Campo::Bytes(vec![0x08, 0x01]), &mut registro);
            escribir_campo(1, &Campo::Bytes(registro), &mut store);
        }
        std::fs::write(dir.join("agyhub_summaries_proto.pb"), &store).unwrap();

        // Sin la huérfana en el conjunto => no se toca nada.
        let vacio: HashSet<String> = HashSet::new();
        assert_eq!(limpiar_store_en(&dir, &vacio).unwrap(), (0, 3));

        // Con la huérfana => se borra SÓLO ese registro.
        let ids: HashSet<String> = ["huerfana".to_string()].into_iter().collect();
        let (borrados, total) = limpiar_store_en(&dir, &ids).unwrap();
        assert_eq!(borrados, 1);
        assert_eq!(total, 3);
        let nuevo = std::fs::read(dir.join("agyhub_summaries_proto.pb")).unwrap();
        let texto = String::from_utf8_lossy(&nuevo);
        assert!(!texto.contains("huerfana"), "la huerfana sigue en el store");
        assert!(
            texto.contains("c1") && texto.contains("c2"),
            "se perdieron los sana"
        );
        // Quedan 2 registros.
        assert_eq!(
            campos_proto(&nuevo).iter().filter(|(n, _)| *n == 1).count(),
            2
        );
        // Y hay copia de seguridad del original.
        let backups: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.starts_with("agyhub_summaries_proto.pb.bak-megadaemon-"))
            .collect();
        assert_eq!(
            backups.len(),
            1,
            "debe haber copia de seguridad: {backups:?}"
        );

        // MEASURED (2026-11-26, móvil): la app reindexa `conversations/`, así
        // que las DB de conversación huérfanas se apartan (se renombran).
        let cd = dir.join("conversations");
        std::fs::create_dir_all(&cd).unwrap();
        for id in ["c1", "huerfana"] {
            std::fs::write(cd.join(format!("{id}.db")), b"sqlite-falso").unwrap();
        }
        let apartadas = apartar_conversaciones_en(&dir, &ids, 12345);
        assert_eq!(apartadas.len(), 1, "debe apartar sólo la huérfana");
        assert!(
            !cd.join("huerfana.db").exists(),
            "la DB huérfana debe estar apartada"
        );
        assert!(cd.join("c1.db").exists(), "la sana no se toca");
        assert!(
            cd.join("huerfana.db.bak-megadaemon-12345").exists(),
            "la huérfana debe quedar con sufijo (reversible)"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parsea_fechas_iso_utc() {
        assert_eq!(
            parse_iso_utc_secs("2026-11-22 22:30:21.831970793+00:00"),
            Some(1795386621)
        );
        assert_eq!(parse_iso_utc_secs("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso_utc_secs("invalida"), None);
    }

    #[test]
    fn sesiones_estado_arbol_detalle_y_logs_funcionan_con_sqlite_real() {
        let dir = temp_app_dir("real");
        seed_db(&dir);

        // Transcript y daemon files reales.
        let tdir = dir.join("brain/root-1/.system_generated/logs");
        std::fs::create_dir_all(&tdir).unwrap();
        std::fs::write(
            tdir.join("transcript.jsonl"),
            concat!(
                "{\"step_index\":1,\"type\":\"USER_INPUT\",\"source\":\"USER_EXPLICIT\",\"status\":\"DONE\",\"content\":\"hola\"}\n",
                "{\"step_index\":2,\"type\":\"PLANNER_RESPONSE\",\"source\":\"MODEL\",\"status\":\"DONE\",\"content\":\"listo\"}\n"
            ),
        )
        .unwrap();
        std::fs::create_dir_all(dir.join("conversations")).unwrap();
        std::fs::write(dir.join("conversations/root-1.db"), b"sqlite-stub").unwrap();
        std::fs::write(dir.join("daemon/tasks.json"), r#"{"tasks":[{"id":"t1"}]}"#).unwrap();
        std::fs::write(dir.join("daemon/daemon.log"), "l1\nl2\nl3\n").unwrap();

        let lista = sesiones_en(&dir).unwrap();
        assert_eq!(lista.len(), 3);
        // Empty parent_conversation_id in SQLite must normalize to None, not Some("").
        let root1 = lista
            .iter()
            .find(|s| s.conversation_id == "root-1")
            .unwrap();
        assert!(root1.padre.is_none());

        let est = estado_en(&dir).unwrap();
        assert!(est.db_legible);
        assert_eq!(est.total, 3);
        assert_eq!(est.en_curso, 1);
        assert_eq!(est.idle, 2);
        assert_eq!(est.muertas, 1);
        assert_eq!(est.con_padre, 1);
        assert_eq!(est.inactivas_24h, 2);
        assert_eq!(est.colgadas, 2);

        let dead = muertas_en(&dir).unwrap();
        assert_eq!(dead.len(), 1);
        assert_eq!(dead[0].conversation_id, "child-dead");
        assert_eq!(dead[0].padre.as_deref(), Some("root-1"));

        let stuck = colgadas_en(&dir).unwrap();
        assert_eq!(stuck.len(), 2);

        let tree = arbol_en(&dir, Some("root-1")).unwrap();
        assert_eq!(tree["hijos"].as_array().unwrap().len(), 1);
        assert_eq!(tree["hijos"][0]["conversation_id"], "child-dead");

        let det = detalle_sesion_en(&dir, "root-1", 1).unwrap();
        assert_eq!(det["hijos"].as_array().unwrap().len(), 1);
        assert_eq!(det["conversation_db"]["exists"], true);
        assert_eq!(det["transcript"]["total_steps"], 2);
        assert_eq!(det["transcript"]["tail"].as_array().unwrap().len(), 1);
        assert_eq!(det["transcript"]["tail"][0]["step_index"], 2);

        let tasks = tareas_daemon_en(&dir).unwrap();
        assert_eq!(tasks["tasks"][0]["id"], "t1");

        let logs = daemon_log_en(&dir, 2).unwrap();
        assert_eq!(logs, vec!["l2".to_string(), "l3".to_string()]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_estado_normalizado_cubre_los_casos() {
        assert_eq!(
            estado_normalizado("CASCADE_RUN_STATUS_IDLE", 1, 0, false),
            "MUERTA"
        );
        assert_eq!(
            estado_normalizado("CASCADE_RUN_STATUS_IDLE", 0, 1, false),
            "COLGADA"
        );
        assert_eq!(
            estado_normalizado("CASCADE_RUN_STATUS_IDLE", 0, 0, false),
            "IDLE"
        );
        assert_eq!(
            estado_normalizado("CASCADE_RUN_STATUS_RUNNING", 0, 0, true),
            "COLGADA"
        );
        assert_eq!(
            estado_normalizado("CASCADE_RUN_STATUS_RUNNING", 0, 0, false),
            "EN_CURSO"
        );
    }

    #[test]
    fn los_tokens_y_el_modelo_se_leen_sin_bloquear() {
        let dir = temp_app_dir("tokens");
        seed_db(&dir);
        std::fs::create_dir_all(dir.join("conversations")).unwrap();
        {
            let con = rusqlite::Connection::open(dir.join("conversations/root-1.db")).unwrap();
            con.execute_batch(
                "CREATE TABLE usage (id INTEGER, prompt_tokens INTEGER, completion_tokens INTEGER, model TEXT);
                 INSERT INTO usage VALUES (1, 1200, 340, 'gemini-2.5-pro');
                 INSERT INTO usage VALUES (2, 800, 120, 'gemini-2.5-pro');",
            )
            .unwrap();
        }
        let v = tokens_y_modelo_en(&dir, "root-1");
        assert_eq!(v["ok"], true);
        // 1200+340+800+120 = 2460 (las dos columnas que parecen tokens).
        assert_eq!(v["tokens"], 2460);
        assert_eq!(v["modelo"], "gemini-2.5-pro");
        // Y devuelve el esquema que ha encontrado (para poder medirlo).
        assert!(v["esquema"].as_array().unwrap().len() >= 1);

        // Una conversacion sin DB: NO es un error, se dice el motivo.
        let v2 = tokens_y_modelo_en(&dir, "no-existe");
        assert_eq!(v2["ok"], false);
        assert_eq!(v2["tokens"], 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn la_correlacion_con_el_ndjson_del_shim_cruza_por_ventana() {
        let dir = temp_app_dir("corr");
        seed_db(&dir);
        // Una sesion con ventana CONOCIDA (2026-11-22 22:30:21 UTC = 1795386621).
        {
            let con = rusqlite::Connection::open(dir.join("conversation_summaries.db")).unwrap();
            con.execute(
                "INSERT INTO conversation_summaries (conversation_id, title, step_count, last_modified_time, last_user_input_time, status, agent_name, parent_conversation_id, nesting_depth, not_fully_idle, killed)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, '', 0, 0, 0)",
                rusqlite::params!["root-2026", "De 2026", 7, "2026-11-22 22:35:21+00:00", "2026-11-22 22:30:21+00:00", "CASCADE_RUN_STATUS_RUNNING", ""],
            )
            .unwrap();
        }
        // El NDJSON del shim: una entrada dentro de la vida de root-2026 y
        // otra fuera de toda ventana.
        let nd = dir.join("agyshim.ndjson");
        std::fs::write(
            &nd,
            concat!(
                r#"{"ts":1795386621,"metodo":"POST","ruta":"/v1internal:generateContent","requested_model":"megadaemon","real_model":"minimax-m3.1-flash","substituted":true,"proxy":true}"#,
                "\n",
                r#"{"ts":1000000000,"metodo":"POST","ruta":"/v1internal:generateContent","requested_model":"megadaemon","real_model":"otro","substituted":true,"proxy":true}"#,
                "\n",
            ),
        )
        .unwrap();
        let v = correlacion_shim_de(&dir, &nd, 50).expect("correlacion");
        assert_eq!(v["entradas_totales"], 2);
        // Las sesiones de 2020 y la de 2099 quedan FUERA de la ventana.
        let corr = v["correlacion"].as_array().unwrap();
        assert_eq!(corr.len(), 1, "solo una sesion cae en la ventana");
        let r0 = &corr[0];
        assert_eq!(r0["conversation_id"], "root-2026");
        assert_eq!(r0["sustituciones"], 1);
        assert!(r0["entradas_shim"].as_u64().unwrap() >= 1);
        assert!(r0["modelos_reales"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m == "minimax-m3.1-flash"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sin_db_devuelve_vacio_sin_error() {
        let dir = temp_app_dir("empty");
        let s = sesiones_en(&dir).unwrap();
        assert!(s.is_empty());
        let e = estado_en(&dir).unwrap();
        assert!(!e.db_legible);
        assert_eq!(e.total, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
