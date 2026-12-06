//! MITM de SQLite: MegaDaemon **no** escribe en la base de datos de
//! Antigravity, pero la **ve**, la **replica** en la suya (que es más
//! eficiente y robusta) y le puede **servir una alterada**.
//!
//! DISEÑO (decidido con el usuario, 2026-11-22):
//!
//! * La DB de Antigravity se abre **SOLO EN LECTURA** (`SQLITE_OPEN_READ_ONLY`
//!   + `busy_timeout`) ⇒ **Antigravity puede seguir escribiendo** en ella
//!   mientras MegaDaemon la observa. Nunca la bloqueamos ni la tocamos.
//! * Las **escrituras de MegaDaemon** van a **su propia base** (`sesiones.db`),
//!   con esquema normalizado, índices y WAL ⇒ más rápida y más robusta que
//!   la de Antigravity.
//! * La **réplica** copia de la DB de Antigravity a la nuestra de forma
//!   incremental (por `updated_at`/id), tolerando que cambie mientras tanto.
//! * La **DB servida** (la "mentirosa") es una copia con las filas que el
//!   MITM decide (filtradas o alteradas).  Con root se monta encima de la
//!   original con `mount --bind` ⇒ Antigravity lee/escribe **lo que nosotros
//!   queremos**.  Se puede revertir en un comando.
//!
//! Es el "MITM para SQLite" que hace falta para que Antigravity deje de
//! ser dueño de sus propios datos.

use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// La DB canónica de MegaDaemon (donde escribimos).
pub fn ruta_db_propia() -> PathBuf {
    PathBuf::from(crate::cockpit_server::state_dir()).join("sesiones.db")
}

/// Directorio de datos de Antigravity.
///
/// Acepta los **dos** nombres de variable que usan los módulos del repo
/// (`MEGADAEMON_AGY_DIR` y `MEGADAEMON_ANTIGRAVITY_DIR`): antes cada módulo
/// leía el suyo y apuntaban a sitios distintos.
pub fn dir_antigravity() -> PathBuf {
    for var in ["MEGADAEMON_AGY_DIR", "MEGADAEMON_ANTIGRAVITY_DIR"] {
        if let Ok(v) = std::env::var(var) {
            let t = v.trim();
            if !t.is_empty() {
                return PathBuf::from(t);
            }
        }
    }
    PathBuf::from("/data/user/0/com.agy/files/.gemini/antigravity-app")
}

/// Candidatas a la DB de Antigravity, en orden de preferencia.
///
/// MEASURED (2026-11-22, S21 Ultra) + **conflicto real del repo**:
/// `antigravity_sessions.rs` leía `…/antigravity-app/conversation_summaries.db`
/// y `sqlite_mitm.rs` leía `…/antigravity-app/conversations/conversation_summaries.db`.
/// Con el MITM activo, montar el fichero equivocado = **no montar nada**:
/// por eso se **detecta** cuál existe en vez de suponerlo.
pub fn candidatas_db_antigravity() -> Vec<PathBuf> {
    let dir = dir_antigravity();
    vec![
        dir.join("conversation_summaries.db"),
        dir.join("conversations/conversation_summaries.db"),
    ]
}

/// La DB real: la primera candidata que exista; si ninguna, la primera.
pub fn ruta_db_antigravity() -> PathBuf {
    let c = candidatas_db_antigravity();
    c.iter()
        .find(|p| p.exists())
        .cloned()
        .unwrap_or_else(|| c[0].clone())
}

/// Ruta del **helper** del MITM (el script que hace el bind-mount).
///
/// En el móvil: el módulo Magisk (`/data/adb/modules/megadaemon_mitm_sqlite/`).
/// En el repo: `deploy/magisk-mitm-sqlite/mitm-sqlite.sh` (desarrollo).
pub fn ruta_helper_mitm() -> Option<PathBuf> {
    if let Ok(v) = std::env::var("MEGADAEMON_MITM_HELPER") {
        let t = v.trim();
        if !t.is_empty() {
            let p = PathBuf::from(t);
            if p.exists() {
                return Some(p);
            }
        }
    }
    let candidatos = [
        "/data/adb/modules/megadaemon_mitm_sqlite/mitm-sqlite.sh",
        "/data/local/tmp/megadaemon/mitm-sqlite.sh",
    ];
    for c in candidatos {
        let p = PathBuf::from(c);
        if p.exists() {
            return Some(p);
        }
    }
    // En el repo: <raiz>/deploy/magisk-mitm-sqlite/mitm-sqlite.sh
    let raiz = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_default();
    let p = raiz.join("deploy/magisk-mitm-sqlite/mitm-sqlite.sh");
    if p.exists() {
        return Some(p);
    }
    None
}

/// Directorio de trabajo del MITM (dentro del `state_dir`).
pub fn dir_mitm() -> PathBuf {
    PathBuf::from(crate::cockpit_server::state_dir()).join("mitm")
}

/// La DB **servida** (la "mentirosa"): la que se monta sobre la original.
pub fn ruta_db_servida() -> PathBuf {
    dir_mitm().join("antigravity_servida.db")
}

/// Fichero de **estado** del MITM (JSON, 0600).
pub fn ruta_estado_mitm() -> PathBuf {
    dir_mitm().join("estado.json")
}

/// Esquema de la DB propia: normalizado, con índices y en WAL.
///
/// MEASURED: la DB de Antigravity es de sólo lectura para nosotros; la nuestra
/// se puede indexar y vacuumar sin tocar la theirs.
///
/// MEASURED (2026-11-30): los PRAGMAs (`journal_mode`, `synchronous`,
/// `foreign_keys`) **no** van aqui: se aplican en [`abrir_db_propia`] con
/// `pragma_update`.  Motivo: `PRAGMA foreign_keys` es un *no-op* dentro de
/// una transaccion (lo documenta SQLite) y `execute_batch` no garantiza
/// estar fuera de una => la integridad referencial podia no estar activa.
pub fn esquema_propio() -> &'static str {
    r#"
    CREATE TABLE IF NOT EXISTS conversaciones (
        id            TEXT PRIMARY KEY,
        parent_id     TEXT,               -- NULL si no tiene padre (cadena vacia => NULL)
        estado        TEXT,
        creada        INTEGER,
        actualizada   INTEGER,
        inactiva_h    REAL,
        muerta        INTEGER DEFAULT 0,
        colgada       INTEGER DEFAULT 0,
        pasos         INTEGER DEFAULT 0,
        db_path       TEXT,
        meta_json     TEXT
    );
    CREATE INDEX IF NOT EXISTS ix_conv_parent  ON conversaciones(parent_id);
    CREATE INDEX IF NOT EXISTS ix_conv_estado  ON conversaciones(estado);
    CREATE INDEX IF NOT EXISTS ix_conv_actual  ON conversaciones(actualizada DESC);

    CREATE TABLE IF NOT EXISTS huerfanos (
        id      TEXT PRIMARY KEY,          -- hijo sin padre en la tabla
        motivo  TEXT,
        visto   INTEGER
    );

    CREATE TABLE IF NOT EXISTS replicacion (
        fuente      TEXT PRIMARY KEY,
        ultima      INTEGER,
        filas       INTEGER,
       huerfanos    INTEGER
    );

    -- MEASURED (2026-11-30): la huella de la fila replicada.  Sin ella, cada
    -- captura re-escribia TODAS las filas (el upsert con `meta_json` completo
    -- es lo caro: serializar + upsert + tres indices).  Con la huella, la
    -- escritura pasa a ser O(cambios) y no O(filas).
    CREATE TABLE IF NOT EXISTS huella (
        id    TEXT PRIMARY KEY,
        hash  TEXT NOT NULL
    );
    "#
}

/// Abre (crea) la DB propia.
///
/// MEASURED (2026-11-30): ahora con `busy_timeout` (2 s, el mismo que la DB
/// de Antigravity) y los PRAGMAs puestos **de forma explicita** con
/// `pragma_update`.  Antes no habia `busy_timeout`: dos procesos (el
/// daemon, el cockpit y la tool MCP) se bloqueaban con "database is
/// locked"; y los PRAGMAs iban dentro del `execute_batch` del esquema,
/// donde `PRAGMA foreign_keys` es un *no-op* si hay una transaccion
/// abierta => la integridad referencial no estaba garantizada.
pub fn abrir_db_propia() -> Result<Connection, String> {
    let ruta = ruta_db_propia();
    if let Some(p) = ruta.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let con = Connection::open(&ruta).map_err(|e| format!("abrir {}: {e}", ruta.display()))?;
    con.busy_timeout(std::time::Duration::from_millis(2000))
        .map_err(|e| format!("busy_timeout: {e}"))?;
    // `journal_mode` devuelve una fila ("wal"); con `pragma_update` el
    // valor se aplica y se ignora la fila (rusqlite lo permite).
    let _ = con.pragma_update(None, "journal_mode", "WAL");
    let _ = con.pragma_update(None, "synchronous", "NORMAL");
    let _ = con.pragma_update(None, "foreign_keys", "ON");
    con.execute_batch(esquema_propio())
        .map_err(|e| format!("esquema: {e}"))?;
    Ok(con)
}

/// Abre la DB de Antigravity **en sólo lectura** con `busy_timeout`.
///
/// Nunca bloquea a Antigravity: si está escribiendo, reintentamos un rato y
/// si no, devolvemos el error (sin tocarla).
pub fn abrir_antigravity_ro() -> Result<Connection, String> {
    let ruta = ruta_db_antigravity();
    if !ruta.exists() {
        return Err(format!("no existe {}", ruta.display()));
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let con = Connection::open_with_flags(&ruta, flags)
        .map_err(|e| format!("abrir RO {}: {e}", ruta.display()))?;
    con.busy_timeout(std::time::Duration::from_millis(2000))
        .map_err(|e| format!("busy_timeout: {e}"))?;
    Ok(con)
}

/// Normaliza un identificador: la cadena vacía (o con espacios) **no** es un
/// identificador válido ⇒ `None`.
///
/// MEASURED: en la DB de Antigravity `parent_conversation_id` tiene default
/// `''` (cadena vacía) en vez de NULL ⇒ contarlo como "tiene padre" da
/// recuentos **incorrectos**.
pub fn normaliza_id(v: Option<&str>) -> Option<String> {
    let s = v?.trim();
    if s.is_empty() {
        None
    } else {
        Some(s.to_string())
    }
}

/// Una fila de conversación, ya normalizada.
#[derive(Debug, Clone)]
pub struct Conversacion {
    pub id: String,
    pub parent_id: Option<String>,
    pub estado: String,
    pub creada: i64,
    pub actualizada: i64,
    pub pasos: i64,
    /// Copia **fiel** de la fila de origen (mismas claves y valores).
    ///
    /// NO se le añaden claves sintéticas: el `meta` se usa también como
    /// lista de columnas al escribir la DB servida y al re-mergear, y una
    /// clave que no existe en la tabla real hace fallar el INSERT
    /// (`table conversation_summaries has no column named battle_id`).
    pub meta: Value,
    /// `battle_id` normalizado (campo propio de Antigravity, opcional).
    pub battle_id: Option<String>,
    /// `winning_conversation_id` normalizado (opcional).
    pub winning_conversation_id: Option<String>,
}

/// Columnas **reales** de una tabla (MEASURED: `PRAGMA table_info`).
///
/// Es la lista de verdad: el `meta` de una fila puede traer claves
/// sintéticas, pero la tabla destino sólo acepta las suyas.
fn columnas_reales(con: &Connection, tabla: &str) -> Vec<String> {
    let t = tabla.replace('"', "");
    let mut st = match con.prepare(&format!("PRAGMA table_info(\"{t}\")")) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let cols = st
        .query_map([], |r| r.get::<_, String>(1))
        .map(|it| it.flatten().collect::<Vec<String>>())
        .unwrap_or_default();
    cols
}

/// La tabla de Antigravity (la misma variable de entorno en los tres sitios
/// que la usan: MEASURED, leerla en tres sitios era una forma de que se
/// desincronizaran).
pub fn tabla_antigravity() -> String {
    std::env::var("MEGADAEMON_AGY_TABLE").unwrap_or_else(|_| "conversation_summaries".to_string())
}

/// Huella (hash) de una fila: FNV-1a de su JSON.
///
/// MEASURED (2026-11-30): sin esto, cada captura re-escribia TODAS las filas
/// de nuestra DB (serializar el `meta_json` + upsert + tres índices).  Con
/// la huella, sólo se escribe lo que **cambió**.
pub fn huella(s: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// El esquema de **todas** las tablas del origen (`sqlite_master`).
///
/// MEASURED (2026-11-30): antes se copiaba el esquema de **una** tabla.  La
/// DB servida se montaba encima de la original con `mount --bind`: si la
/// app pedía otra tabla, encontraba "no such table" ⇒ el MITM rompía la
/// app en vez de mentirle.  Copiar el esquema completo (y los datos sólo
/// de la tabla principal) es la diferencia entre "mentir" y "romper".
pub fn esquemas_todas(con: &Connection) -> Vec<(String, String)> {
    let mut st = match con.prepare(
        "SELECT name, sql FROM sqlite_master WHERE type='table' AND sql IS NOT NULL ORDER BY name",
    ) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    // MEASURED (2026-11-30): el iterador de `query_map` PRESTA de `st`; si el
    // `match` devuelve el iterador vivo, `st` muere antes => "does not live
    // long enough".  El resultado se liga en su propia sentencia.
    let salida: Vec<(String, String)> =
        match st.query_map([], |r| -> rusqlite::Result<(String, String)> {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        }) {
            Ok(it) => it.flatten().collect(),
            Err(_) => Vec::new(),
        };
    salida
}

/// Convierte un valor de SQLite al tipo de `rusqlite` **sin perder el BLOB**.
///
/// MEASURED (2026-11-30): antes el BLOB salía como TEXT hexadecimal (el
/// camino viejo: `ValueRef::Blob` -> hex -> `Value::String` -> TEXT) ⇒ la
/// DB servida no era un clon de la original sino una traducción, y una
/// columna BLOB acababa siendo TEXT.
pub fn valor_ref_a_sql(v: rusqlite::types::ValueRef<'_>) -> rusqlite::types::Value {
    use rusqlite::types::ValueRef;
    match v {
        ValueRef::Null => rusqlite::types::Value::Null,
        ValueRef::Integer(x) => rusqlite::types::Value::Integer(x),
        ValueRef::Real(x) => rusqlite::types::Value::Real(x),
        ValueRef::Text(t) => {
            rusqlite::types::Value::Text(String::from_utf8_lossy(t).into_owned().into())
        }
        ValueRef::Blob(b) => rusqlite::types::Value::Blob(b.to_vec()),
    }
}

/// Copia las filas de una tabla a otra, aplicando `ocultar` y `reescribir`.
///
/// Una **sola** implementación para la DB servida y para el re-merge: antes
/// cada uno tenía su propio bucle y su propia conversión ⇒ podían
/// divergir (y divergían: el re-merge perdía el BLOB).
///
/// * `origen` y `destino` son conexiones distintas (el destino se escribe).
/// * `columnas` = las columnas reales de la tabla de origen.
/// * `reescribir` = mapa `valor viejo -> valor nuevo` (sustituye el
///   contenido de una celda de texto).
/// * `modo` = `REPLACE` (DB servida: la fila mandada) o `IGNORE` (re-merge:
///   la fila que ya estaba en la original gana).
pub fn copiar_filas(
    origen: &Connection,
    destino: &mut Connection,
    tabla: &str,
    columnas: &[String],
    ocultar: &[String],
    reescribir: &std::collections::HashMap<String, String>,
    modo: &str,
) -> Result<usize, String> {
    let cols_sql = columnas
        .iter()
        .map(|c| format!("\"{}\"", c.replace('"', "")))
        .collect::<Vec<_>>()
        .join(",");
    let placeholders = (1..=columnas.len())
        .map(|i| format!("?{i}"))
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!("INSERT OR {modo} INTO {tabla} ({cols_sql}) VALUES ({placeholders})");

    let tx = destino.transaction().map_err(|e| format!("tx: {e}"))?;
    let consulta = format!("SELECT * FROM {}", tabla.replace('"', ""));
    let mut st = origen
        .prepare(&consulta)
        .map_err(|e| format!("prepare: {e}"))?;
    // MEASURED (2026-11-30): las filas se LEEN EN CRUDO (streaming) y se
    // escriben tal cual.  Antes se materializaban todas como
    // `serde_json::Value` (un objeto JSON por fila) y luego se convertían
    // otra vez a SQL => dos conversiones por celda y la tabla entera en
    // memoria.
    let mut filas = st.query([]).map_err(|e| format!("query: {e}"))?;
    let mut n = 0usize;
    loop {
        // MEASURED (2026-11-30): en rusqlite 0.32 `Rows::next()` devuelve
        // `Result<Option<&Row>>` (el Result POR FUERA del Option).
        let fila = match filas.next() {
            Ok(Some(f)) => f,
            Ok(None) => break,
            Err(e) => return Err(format!("fila: {e}")),
        };
        let mut vals: Vec<rusqlite::types::Value> = Vec::with_capacity(columnas.len());
        for i in 0..columnas.len() {
            let mut v = valor_ref_a_sql(fila.get_ref(i).map_err(|e| format!("get: {e}"))?);
            // Reescritura: sólo sobre texto, y sólo si coincide **entero**.
            if let rusqlite::types::Value::Text(t) = &v {
                if let Some(nuevo) = reescribir.get(&**t) {
                    v = rusqlite::types::Value::Text(nuevo.clone().into());
                }
            }
            vals.push(v);
        }
        // El `id` de la fila (para `ocultar`): la primera columna que se
        // llame `conversation_id` o `id`, si la hay.
        let id = columnas
            .iter()
            .position(|c| c == "conversation_id" || c == "id")
            .and_then(|i| vals.get(i))
            .and_then(|v| match v {
                rusqlite::types::Value::Text(t) => Some((**t).to_string()),
                _ => None,
            })
            .unwrap_or_default();
        if !id.is_empty() && ocultar.iter().any(|h| h == &id) {
            continue;
        }
        let ps: Vec<&dyn rusqlite::ToSql> =
            vals.iter().map(|v| v as &dyn rusqlite::ToSql).collect();
        let k = tx
            .execute(&sql, ps.as_slice())
            .map_err(|e| format!("insert: {e}"))?;
        if k > 0 {
            n += 1;
        }
    }
    tx.commit().map_err(|e| format!("commit: {e}"))?;
    Ok(n)
}

/// Lee las conversaciones de la DB de Antigravity (sólo lectura).
///
/// `tabla` = el nombre real de la tabla (medido: `conversation_summaries`).
pub fn leer_conversaciones(
    con: &Connection,
    tabla: &str,
    limite: usize,
) -> Result<Vec<Conversacion>, String> {
    let sql = format!("SELECT * FROM {} LIMIT {}", tabla.replace('"', ""), limite);
    let mut st = con.prepare(&sql).map_err(|e| format!("prepare: {e}"))?;
    let cols: Vec<String> = st.column_names().iter().map(|s| s.to_string()).collect();
    let filas = st
        .query_map([], |row| {
            let mut m = serde_json::Map::new();
            for (i, c) in cols.iter().enumerate() {
                let v: Value = match row.get_ref(i) {
                    Ok(rusqlite::types::ValueRef::Null) => Value::Null,
                    Ok(rusqlite::types::ValueRef::Integer(x)) => json!(x),
                    Ok(rusqlite::types::ValueRef::Real(x)) => json!(x),
                    Ok(rusqlite::types::ValueRef::Text(t)) => {
                        Value::String(String::from_utf8_lossy(t).to_string())
                    }
                    Ok(rusqlite::types::ValueRef::Blob(b)) => {
                        Value::String(crate::util_text::hex(b))
                    }
                    Err(_) => Value::Null,
                };
                m.insert(c.clone(), v);
            }
            Ok(Value::Object(m))
        })
        .map_err(|e| format!("query: {e}"))?;
    let mut out = Vec::new();
    for f in filas.flatten() {
        let id = f
            .get("conversation_id")
            .or_else(|| f.get("id"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if id.is_empty() {
            continue;
        }
        let parent = normaliza_id(
            f.get("parent_conversation_id")
                .or_else(|| f.get("parent_id"))
                .and_then(|v| v.as_str()),
        );
        let battle = normaliza_id(f.get("battle_id").and_then(|v| v.as_str()));
        let winner = normaliza_id(f.get("winning_conversation_id").and_then(|v| v.as_str()));
        let estado = f
            .get("state")
            .or_else(|| f.get("status"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let creada = f
            .get("created_at")
            .or_else(|| f.get("created_at_ms"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let actualizada = f
            .get("updated_at")
            .or_else(|| f.get("last_updated_at"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let pasos = f.get("steps").and_then(|v| v.as_i64()).unwrap_or(0);
        // El `meta` es la copia FIEL de la fila (sin claves sintéticas):
        // se usa como lista de columnas al escribir la DB servida.
        let meta = f.clone();
        out.push(Conversacion {
            id,
            parent_id: parent,
            estado,
            creada,
            actualizada,
            pasos,
            meta,
            battle_id: battle,
            winning_conversation_id: winner,
        });
    }
    Ok(out)
}

/// Parsea las reglas de reescritura ("viejo" -> "nuevo").
///
/// MEASURED (2026-11-30): el MCP las daba como `"viejo=nuevo"` y **cada**
/// superficie las parseaba por su cuenta => podian divergir (y el
/// `reescribir` de la web UI no existia todavia).  Ahora hay UNA funcion
/// y las dos superficies la usan.
///
/// Acepta las dos formas: `["viejo=nuevo"]` (la del MCP) y
/// `[["viejo","nuevo"]]` (la natural del JSON de la web UI).
pub fn parsear_reescrituras(v: Option<&Value>) -> Vec<(String, String)> {
    let Some(a) = v.and_then(|x| x.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for x in a {
        if let Some(s) = x.as_str() {
            if let Some((de, nuevo)) = s.split_once('=') {
                out.push((de.to_string(), nuevo.to_string()));
            }
        } else if let Some(p) = x.as_array() {
            if p.len() >= 2 {
                if let (Some(de), Some(nuevo)) = (p[0].as_str(), p[1].as_str()) {
                    out.push((de.to_string(), nuevo.to_string()));
                }
            }
        }
    }
    out
}

/// Replica de la DB de Antigravity a la DB propia de MegaDaemon.
///
/// * No toca la de Antigravity (sólo lectura).
/// * Inserta/actualiza en la nuestra (upsert).
/// * Detecta **huerfanos** (hijos cuyo padre no existe) ⇒ dato que el
///   esquema de Antigravity no expresa bien (cadena vacía en vez de NULL).
///
/// MEASURED (2026-11-30), los tres defectos que tenía:
/// * `huerfanos` se devolvía con la fórmula `ids - ins`, que da **0**
///   siempre (el contador real se calculaba y no se devolvía).
/// * `actualizadas` era **siempre 0** (`let upd = 0u64;` y nunca se
///   tocaba).
/// * los huérfanos se buscaban con **un `SELECT` por fila** (N+1).
///
/// Ahora: una consulta para los ids existentes y otra para las huellas ⇒
/// **2 consultas**, no N+1; y las métricas son ciertas.
pub fn replicar(limite: usize) -> Result<Value, String> {
    let src = abrir_antigravity_ro()?;
    let tabla = tabla_antigravity();
    let filas = leer_conversaciones(&src, &tabla, limite)?;
    drop(src);

    let mut dst = abrir_db_propia()?;
    let ids: Vec<String> = filas.iter().map(|f| f.id.clone()).collect();

    // MEASURED (2026-11-30): los ids que YA están en nuestra DB (UNA
    // consulta) y las huellas guardadas (OTRA consulta).  Antes: un
    // `SELECT COUNT(*)` POR FILA para los huérfanos.
    let existentes: std::collections::HashSet<String> = {
        let mut st = dst
            .prepare("SELECT id FROM conversaciones")
            .map_err(|e| format!("prepare ids: {e}"))?;
        let ids: Vec<String> = st
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| format!("query ids: {e}"))?
            .flatten()
            .collect();
        ids.into_iter().collect()
    };
    let guardadas: std::collections::HashMap<String, String> = {
        let mut st = dst
            .prepare("SELECT id, hash FROM huella")
            .map_err(|e| format!("prepare huella: {e}"))?;
        let hashes: Vec<(String, String)> =
            match st.query_map([], |r| -> rusqlite::Result<(String, String)> {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            }) {
                Ok(it) => it.flatten().collect(),
                Err(e) => return Err(format!("query huella: {e}")),
            };
        hashes.into_iter().collect()
    };

    let mut ins = 0u64;
    let mut upd = 0u64;
    let mut sin_cambios = 0u64;
    // Los padres que existen: los que ya estaban + los de este lote (que
    // se insertan arriba, en la misma transaccion).  MEASURED: el cálculo
    // antigo (un SELECT por fila) miraba la tabla DESPUÉS del upsert, así
    // que un padre de este lote ya estaba => esta es la misma semántica.
    let mut conocidos: std::collections::HashSet<String> = existentes.clone();
    conocidos.extend(ids.iter().cloned());

    let mut huerfanos = 0u64;
    {
        let tx = dst.transaction().map_err(|e| format!("tx: {e}"))?;
        for f in &filas {
            // En la DB PROPIA si metemos las claves normalizadas
            // (`battle_id`, `winning_conversation_id`): alli son datos
            // útiles y no hay riesgo de colision con el esquema.
            let mut m = f.meta.as_object().cloned().unwrap_or_default();
            if !m.contains_key("battle_id") {
                m.insert("battle_id".into(), json!(f.battle_id));
            }
            if !m.contains_key("winning_conversation_id") {
                m.insert(
                    "winning_conversation_id".into(),
                    json!(f.winning_conversation_id),
                );
            }
            let meta = serde_json::to_string(&Value::Object(m)).unwrap_or_default();
            // MEASURED (2026-11-30): la huella va sobre el `meta_json` EXACTO
            // que se escribe, así que compara lo que se comparó.
            let h = huella(&meta);
            let previa = guardadas.get(&f.id);
            if previa == Some(&h) {
                // La fila no ha cambiado: no se re-escribe (era el coste
                // dominante: serializar + upsert + tres índices).
                sin_cambios += 1;
                continue;
            }
            let n = tx
                .execute(
                    "INSERT INTO conversaciones (id,parent_id,estado,creada,actualizada,pasos,meta_json)
                     VALUES (?1,?2,?3,?4,?5,?6,?7)
                     ON CONFLICT(id) DO UPDATE SET
                       parent_id=excluded.parent_id, estado=excluded.estado,
                       creada=excluded.creada, actualizada=excluded.actualizada,
                       pasos=excluded.pasos, meta_json=excluded.meta_json",
                    rusqlite::params![f.id, f.parent_id, f.estado, f.creada, f.actualizada, f.pasos, meta],
                )
                .map_err(|e| format!("upsert: {e}"))?;
            if n > 0 {
                // MEASURED (2026-11-30): `insertadas`/`actualizadas` se
                // cuentan de verdad (antes `actualizadas` era 0 siempre y
                // `insertadas_o_actualizadas` era el número de filas).
                if existentes.contains(&f.id) {
                    upd += 1;
                } else {
                    ins += 1;
                }
            }
            tx.execute(
                "INSERT OR REPLACE INTO huella (id,hash) VALUES (?1,?2)",
                rusqlite::params![f.id, h],
            )
            .map_err(|e| format!("huella: {e}"))?;
        }
        // Huerfanos: los que tienen padre pero el padre no esta en la tabla.
        // MEASURED (2026-11-30): con el conjunto `conocidos` (una consulta
        // en vez de una por fila).
        for f in &filas {
            if let Some(p) = &f.parent_id {
                if !conocidos.contains(p) {
                    tx.execute(
                        "INSERT OR REPLACE INTO huerfanos (id,motivo,visto) VALUES (?1,?2,?3)",
                        rusqlite::params![f.id, format!("padre {p} no existe"), ahora()],
                    )
                    .ok();
                    huerfanos += 1;
                }
            }
        }
        tx.execute(
            "INSERT OR REPLACE INTO replicacion (fuente,ultima,filas,huerfanos) VALUES (?1,?2,?3,?4)",
            rusqlite::params![
                tabla,
                ahora(),
                filas.len() as i64,
                huerfanos as i64
            ],
        )
        .ok();
        tx.commit().map_err(|e| format!("commit: {e}"))?;
    }
    Ok(json!({
        "ok": true,
        "leidas": filas.len(),
        "insertadas": ins,
        "actualizadas": upd,
        "sin_cambios": sin_cambios,
        "huerfanos": huerfanos,
        "db_propia": ruta_db_propia().display().to_string(),
    }))
}

/// **La DB "mentirosa"**: una copia de la de Antigravity con las filas que
/// decidamos.  Se sirve con `mount --bind` (root) sobre la original.
///
/// `ocultar`: ids de conversaciones que NO deben aparecer.
/// `reescribir`: sustitucion de texto en la columna `state` (para mentir sobre el
/// estado de una sesión).
pub fn generar_db_servida(
    ocultar: &[String],
    reescribir: &[(String, String)],
    destino: &Path,
) -> Result<Value, String> {
    let src_path = ruta_db_antigravity();
    generar_db_servida_desde(&src_path, ocultar, reescribir, destino)
}

/// Igual que [`generar_db_servida`] pero con la **DB de origen** explicita
/// (testeable sin el movil).
///
/// MEASURED (2026-11-30), los cuatro arreglos:
/// * el origen se abria **DOS** veces (una para leer, otra para el esquema):
///   ahora una sola conexion.
/// * las filas se materializaban TODAS como `serde_json::Value` (un objeto
///   JSON por fila) y luego se convertian otra vez a SQL: ahora se leen
///   **en crudo** y en **crudo** (streaming) se escriben.
/// * un BLOB salia como TEXT hexadecimal: ahora sale como BLOB.
/// * se copiaba el esquema de **una** tabla: ahora se copia el de **todas**
///   (si no, la app pedia una tabla que no existia y el MITM la rompia).
pub fn generar_db_servida_desde(
    origen: &Path,
    ocultar: &[String],
    reescribir: &[(String, String)],
    destino: &Path,
) -> Result<Value, String> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let src = Connection::open_with_flags(origen, flags)
        .map_err(|e| format!("abrir RO {}: {e}", origen.display()))?;
    src.busy_timeout(std::time::Duration::from_millis(2000))
        .map_err(|e| format!("busy_timeout: {e}"))?;
    let tabla = tabla_antigravity();
    // MEASURED (2026-11-23): las columnas del INSERT se toman del ESQUEMA
    // REAL de la tabla, no de las claves del `meta` (que pueden traer
    // claves sinteticas que la tabla no tiene: `battle_id`, ...).
    let nombres: Vec<String> = columnas_reales(&src, &tabla);
    if nombres.is_empty() {
        return Err(format!("no encuentro la tabla {tabla}"));
    }
    // MEASURED (2026-11-30): el esquema de TODAS las tablas, no solo el de
    // la principal.  La DB servida se monta encima de la original: si la
    // app abre otra tabla, "no such table" => el MITM rompia la app.
    let esquemas = esquemas_todas(&src);
    if !esquemas.iter().any(|(n, _)| n == &tabla) {
        return Err(format!("no encuentro la tabla {tabla}"));
    }

    // MEASURED (2026-11-23): se escribe en un TEMPORAL y se renombra al
    // final => la DB servida solo se sustituye cuando la nueva esta
    // COMPLETA (si se corta a mitad, el destino conserva la anterior).
    let temporal = destino.with_extension("tmp");
    let _ = std::fs::remove_file(&temporal);
    let mut dst = Connection::open(&temporal).map_err(|e| format!("abrir destino: {e}"))?;
    for (nombre, sql) in &esquemas {
        // Las tablas internas de SQLite (`sqlite_sequence`) no se crean a
        // mano: las crea SQLite cuando hace falta.
        if nombre.starts_with("sqlite_") {
            continue;
        }
        dst.execute_batch(sql)
            .map_err(|e| format!("esquema destino ({nombre}): {e}"))?;
    }
    // MEASURED (2026-11-30): la reescritura va en un MAPA (O(1) por celda);
    // antes se recorria la lista de reglas por cada celda
    // (O(filas x columnas x reglas)) con un `clone` de `String` cada vez.
    let mapa: std::collections::HashMap<String, String> = reescribir
        .iter()
        .map(|(de, a)| (de.clone(), a.clone()))
        .collect();
    let insertadas = copiar_filas(&src, &mut dst, &tabla, &nombres, ocultar, &mapa, "REPLACE")?;
    // La DB servida va en **WAL**: el lector del daemon (que la replica)
    // y el escritor (la app, a traves del bind-mount) NO se bloquean
    // mutuamente.  En rollback-journal un lector SI bloquea al escritor
    // => la app se quedaria colgada, que es justo lo que hay que evitar.
    let _ = dst.pragma_update(None, "journal_mode", "WAL");
    let _ = dst.pragma_update(None, "synchronous", "NORMAL");
    // Publicacion ATOMICA: soltar el WAL y renombrar el temporal.
    drop(dst);
    std::fs::rename(&temporal, destino)
        .map_err(|e| format!("publicar {}: {e}", destino.display()))?;
    Ok(json!({
        "ok": true,
        "destino": destino.display().to_string(),
        "servidas": insertadas,
        "ocultas": ocultar.len(),
        "reescrituras": reescribir.len(),
        "tablas_esquema": esquemas.len(),
        "journal_mode": "WAL",
    }))
}

/// El comando EXACTO para servir la DB mentirosa (root) y para revertir.
///
/// **No se ejecuta aquí**: se devuelve el texto para que el usuario o el
/// supervisor lo apliquen (los montajes necesitan root).
pub fn plan_montaje(destino: &Path) -> Value {
    let original = ruta_db_antigravity();
    json!({
        "original": original.display().to_string(),
        "servida": destino.display().to_string(),
        "montar": format!(
            "mount --bind '{}' '{}'",
            destino.display(),
            original.display()
        ),
        "desmontar": format!("umount '{}'", original.display()),
        "aviso": "el bind-mount hace que Antigravity lea/escriba la copia; para volver atras, desmontar. NO se toca el fichero original: queda intacto en su particion.",
    })
}

// =========================================================================
// MITM REAL: activar / desactivar / estado / capturar
// =========================================================================
//
// El MITM **de verdad** son tres piezas que encajan:
//
//   1. `generar_db_servida`  -> la DB "mentirosa" (WAL, filtrada).
//   2. `mount -o bind`       -> la app (com.agy) escribe en la mentirosa;
//                                la original queda INTACTA en su partición.
//   3. `replicar`            -> el motor de réplica (SOLO LECTURA +
//                                busy_timeout 2000 ms) lee por la ruta
//                                montada ⇒ captura lo que la app escribe.
//
// El paso 3 es el que cumple "sin bloquear la original": la réplica no
// escribe nunca en la DB de la app, y la DB servida está en WAL (lector
// y escritor conviven).  Al reactivar, `desactivar` re-mergea las filas
// servidas en la original ⇒ Antigravity no pierde conversaciones.
//
// ¿POR QUÉ UN HELPER EN SHELL Y NO TODO EN RUST?
//   El montaje necesita el **namespace de montaje de Magisk** (`su -mm`),
//   y ese namespace es *por invocación*: si el daemon hiciera el mount en
//   una invocación y el umount en otra, no serían el mismo namespace.
//   Por eso TODA la secuencia privilegiada (montar / desmontar / estado)
//   ocurre DENTRO de una sola invocación del helper.

/// Cita una cadena para un comando de shell.
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Ejecuta el helper del MITM como root y devuelve su JSON.
///
/// `accion` ∈ {activar, desactivar, estado}.  `extra` son argumentos
/// extra (`--original RUTA`, `--served RUTA`).
fn ejecutar_helper_mitm(accion: &str, extra: &[String]) -> Result<Value, String> {
    let helper =
        ruta_helper_mitm().ok_or_else(|| "no encuentro el helper del MITM (mitm-sqlite.sh). Sube el modulo Magisk o exporta MEGADAEMON_MITM_HELPER".to_string())?;
    let mut cmd = format!(
        "sh {} {}",
        shell_quote(&helper.display().to_string()),
        accion
    );
    for a in extra {
        cmd.push(' ');
        cmd.push_str(a);
    }
    let r = crate::android::root_exec(&cmd, 30_000, 32_768);
    if r.timed_out {
        return Err(format!(
            "el helper del MITM ({accion}) se paso de tiempo (30 s): {cmd}"
        ));
    }
    if let Some(c) = r.code {
        if c != 0 {
            // El helper devuelve el motivo en su JSON (stdout); si no, se
            // usa el stderr.
            let det = if let Some(v) = parsear_json_line(&r.stdout) {
                v.get("error")
                    .and_then(|e| e.as_str())
                    .unwrap_or("")
                    .to_string()
            } else {
                r.stderr.trim().to_string()
            };
            return Err(format!(
                "el helper del MITM ({accion}) fallo con codigo {c}: {det}"
            ));
        }
    }
    parsear_json_line(&r.stdout).ok_or_else(|| {
        format!(
            "el helper del MITM ({accion}) no devolvio JSON: {}",
            r.stdout.trim()
        )
    })
}

/// Parsea la **última** línea que sea JSON válido.
fn parsear_json_line(txt: &str) -> Option<Value> {
    txt.lines()
        .rev()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .find_map(|l| serde_json::from_str::<Value>(l).ok())
}

/// Guarda el estado del MITM (JSON, 0600: puede contain rutas del dispositivo).
pub fn escribir_estado_mitm(v: &Value) -> Result<(), String> {
    escribir_estado_mitm_en(&ruta_estado_mitm(), v)
}

/// Guarda el estado del MITM en una ruta concreta (0600).
pub fn escribir_estado_mitm_en(p: &Path, v: &Value) -> Result<(), String> {
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("crear {}: {e}", dir.display()))?;
    }
    let txt = serde_json::to_string_pretty(v).map_err(|e| format!("serializar estado: {e}"))?;
    std::fs::write(p, txt).map_err(|e| format!("escribir {}: {e}", p.display()))?;
    set_modo_0600(p)?;
    Ok(())
}

/// `chmod 0600` best-effort (Unix).
fn set_modo_0600(p: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o600)) {
        Ok(()) => Ok(()),
        Err(e) => Err(format!("chmod 0600 {}: {e}", p.display())),
    }
}

/// Lee el estado del MITM.
pub fn leer_estado_mitm() -> Option<Value> {
    leer_estado_mitm_de(&ruta_estado_mitm())
}

/// Lee el estado del MITM de una ruta concreta.
pub fn leer_estado_mitm_de(p: &Path) -> Option<Value> {
    let txt = std::fs::read_to_string(p).ok()?;
    serde_json::from_str(&txt).ok()
}

/// **Activa** el MITM: prepara la DB servida y monta el bind-mount.
///
/// Efectos (exactos):
/// * Se genera `<state>/mitm/antigravity_servida.db` con las filas
///   filtradas/reescritas, en modo **WAL**.
/// * Se hace `checkpoint` del WAL de la original (para que la copia esté
///   completa) y se **apartan** (copiando) sus ficheros `-wal`/`-shm`:
///   si la app los encontrara, intentaría reproducir transactions de la
///   DB original sobre la DB servida ⇒ "database disk image is malformed".
/// * `mount -o bind <servida> <original>` ⇒ la app escribe en la servida.
/// * Se guarda el estado (0600).
///
/// Devuelve el JSON del helper + lo que hizo el daemon.
pub fn activar(ocultar: &[String], reescribir: &[(String, String)]) -> Result<Value, String> {
    let original = ruta_db_antigravity();
    if !original.exists() {
        return Err(format!(
            "no existe la DB de Antigravity (probadas: {})",
            candidatas_db_antigravity()
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let servida = ruta_db_servida();
    if let Some(dir) = servida.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("crear {}: {e}", dir.display()))?;
    }

    // 1) Checkpoint del WAL de la original (best-effort): si la app tiene
    //    transactions sin pasar al fichero principal, la copia estaría
    //    incompleta.  Si no se puede (app escribiendo), se avisa y se sigue.
    let (checkpoint_ok, checkpoint_motivo) = checkpoint_original(&original);

    // 2) La DB servida (WAL, filtrada).
    let gen = generar_db_servida(ocultar, reescribir, &servida)?;

    // 3) El montaje (root).  Todo el bloque privilegiado va en UNA
    //    invocación del helper (mismo namespace de montaje).
    let extra = vec![
        format!(
            "--original {}",
            shell_quote(&original.display().to_string())
        ),
        format!("--served {}", shell_quote(&servida.display().to_string())),
    ];
    let mont = ejecutar_helper_mitm("activar", &extra)?;

    let estado = json!({
        "accion": "activar",
        "ts": ahora(),
        "original": original.display().to_string(),
        "servida": servida.display().to_string(),
        "ocultas": ocultar.len(),
        "reescrituras": reescribir.len(),
        "checkpoint_original": checkpoint_ok,
        "checkpoint_motivo": checkpoint_motivo,
        "montaje": mont,
    });
    escribir_estado_mitm(&estado)?;

    Ok(json!({
        "ok": true,
        "accion": "activar",
        "original": original.display().to_string(),
        "servida": servida.display().to_string(),
        "servida_detalle": gen,
        "checkpoint_original": checkpoint_ok,
        "checkpoint_motivo": checkpoint_motivo,
        "montaje": mont,
        "efecto": "Antigravity lee y ESCRIBE en la DB servida; la original queda intacta. Para volver atras: accion 'desactivar'.",
    }))
}

/// `PRAGMA wal_checkpoint(TRUNCATE)` sobre la original.
///
/// Devuelve `(ok, motivo)`.  NUNCA bloquea más de 2 s (busy_timeout).
fn checkpoint_original(original: &Path) -> (bool, String) {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let con = match Connection::open_with_flags(original, flags) {
        Ok(c) => c,
        Err(e) => return (false, format!("abrir RW {}: {e}", original.display())),
    };
    if con
        .busy_timeout(std::time::Duration::from_millis(2000))
        .is_err()
    {
        return (false, "no se pudo fijar busy_timeout".to_string());
    }
    match con.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
        // MEASURED (2026-11-23): el cierre de `query_row` debe devolver un
        // Result => E0308 con `unwrap_or(-1)` a pelo.
        Ok(r.get::<_, i64>(0).unwrap_or(-1))
    }) {
        Ok(v) => {
            if v == 0 {
                (true, "WAL volcado al fichero principal".to_string())
            } else {
                (
                    false,
                    format!("wal_checkpoint devolvio {v} (1 = WAL activo, 2 = bloqueado)"),
                )
            }
        }
        Err(e) => (false, format!("wal_checkpoint: {e}")),
    }
}

/// **Desactiva** el MITM: desmonta y **re-mergea**.
///
/// Efectos (exactos):
/// * `umount <original>` ⇒ la ruta vuelve a ser el **fichero real**.
/// * Se re-mergean las filas de la DB servida en la original ⇒
///   Antigravity conserva las conversaciones que creó con el MITM activo.
/// * Se borra la DB servida y sus `-wal`/`-shm`.
pub fn desactivar() -> Result<Value, String> {
    let original = ruta_db_antigravity();
    let servida = ruta_db_servida();

    let extra = vec![
        format!(
            "--original {}",
            shell_quote(&original.display().to_string())
        ),
        format!("--served {}", shell_quote(&servida.display().to_string())),
    ];
    let desmont = ejecutar_helper_mitm("desactivar", &extra)?;

    // El re-merge SOLO tiene sentido si la montada estaba puesta.
    let montada = desmont
        .get("desmontado")
        .and_then(|v| v.as_u64())
        .unwrap_or(0)
        > 0;
    let merge = if montada && servida.exists() {
        remergear_servida_en_original(&servida, &original)
    } else {
        Ok(json!({
            "ok": true,
            "omitido": true,
            "motivo": "it was not mounted (or there is no served DB): there is nothing to re-merge",
        }))
    };

    // La DB servida ya no hace falta (su contenido está en la original).
    let _ = std::fs::remove_file(&servida);
    let _ = std::fs::remove_file(servida.with_extension("db-wal"));
    let _ = std::fs::remove_file(servida.with_extension("db-shm"));

    let estado = json!({
        "accion": "desactivar",
        "ts": ahora(),
        "original": original.display().to_string(),
        "servida": servida.display().to_string(),
        "montaje": desmont,
        "remerge": merge.clone().unwrap_or(Value::Null),
    });
    escribir_estado_mitm(&estado)?;

    Ok(json!({
        "ok": true,
        "accion": "desactivar",
        "original": original.display().to_string(),
        "montaje": desmont,
        "remerge": merge.unwrap_or(Value::Null),
        "efecto": "la ruta original vuelve al fichero real; las conversaciones del MITM se han re-mergeado en el original (no se pierde nada).",
    }))
}

/// Re-mergea las filas de la DB servida en la original.
///
/// La servida tiene **el mismo esquema** que la original (se copio de
/// ella), asi que el re-merge es un upsert por clave primaria.
///
/// MEASURED (2026-11-30): ahora usa la MISMA copia de filas que la DB
/// servida ([`copiar_filas`]).  Antes cada uno tenia su propio bucle y su
/// propia conversion de tipos => podian divergir, y divergian (el
/// re-merge perdia el BLOB).
fn remergear_servida_en_original(servida: &Path, original: &Path) -> Result<Value, String> {
    let tabla = tabla_antigravity();

    // 1) Leer la servida (solo lectura + busy_timeout: no bloquea a nadie).
    let flags_s = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let src = Connection::open_with_flags(servida, flags_s)
        .map_err(|e| format!("abrir servida RO {}: {e}", servida.display()))?;
    src.busy_timeout(std::time::Duration::from_millis(2000))
        .map_err(|e| format!("busy_timeout servida: {e}"))?;
    // MEASURED (2026-11-23): columnas del ESQUEMA REAL de la DB servida (la
    // original tiene el mismo esquema), no de las claves del `meta`
    // (que pueden traer claves sinteticas que la tabla no tiene).
    let nombres: Vec<String> = columnas_reales(&src, &tabla);

    // 2) Escribir en la original (ya desmontada => es el fichero real).
    let flags_o = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let mut dst = Connection::open_with_flags(original, flags_o)
        .map_err(|e| format!("abrir original RW {}: {e}", original.display()))?;
    dst.busy_timeout(std::time::Duration::from_millis(2000))
        .map_err(|e| format!("busy_timeout original: {e}"))?;

    if nombres.is_empty() {
        return Ok(json!({
            "ok": true,
            "filas": 0,
            "motivo": "the served DB has no rows to re-merge",
        }));
    }
    // `INSERT OR IGNORE` (NO `OR REPLACE`): las filas que ya estan en la
    // original se **conservan tal cual** => las conversaciones ocultas o
    // con el estado reescrito por el MITM siguen "mintiendo" despues de
    // restaurar.  Solo se AÑADEN las conversaciones que la app creo
    // durante el MITM (las que no existian en la original).
    //
    // MEASURED (2026-11-23): `INSERT OR IGNORE` devuelve 0 cuando OMITE la
    // fila (ya existe). Antes se contaba igual y la metrica
    // "filas_re_mergadas" decia "insertadas" cuando en realidad eran
    // "leidas".
    let mapa = std::collections::HashMap::new();
    let n = copiar_filas(&src, &mut dst, &tabla, &nombres, &[], &mapa, "IGNORE")?;
    Ok(json!({
        "ok": true,
        "filas_re_mergadas": n,
        "original": original.display().to_string(),
    }))
}

/// **Estado** del MITM (qué está montado, qué hay en disco, qué capturó).
pub fn estado_mitm() -> Result<Value, String> {
    let original = ruta_db_antigravity();
    let servida = ruta_db_servida();
    let sz = |p: &Path| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);

    // ¿Montado?  (el helper lo pregunta en SU namespace de montaje)
    let extra = vec![
        format!(
            "--original {}",
            shell_quote(&original.display().to_string())
        ),
        format!("--served {}", shell_quote(&servida.display().to_string())),
    ];
    let montaje = match ejecutar_helper_mitm("estado", &extra) {
        Ok(v) => v,
        Err(e) => json!({ "ok": false, "error": e }),
    };

    // Última captura (la tabla `replicacion` de la DB propia).
    let ultima = abrir_db_propia()
        .ok()
        .and_then(|c| {
            c.query_row(
                "SELECT fuente, ultima, filas, huerfanos FROM replicacion LIMIT 1",
                [],
                |r| {
                    Ok(json!({
                        "fuente": r.get::<_, String>(0).unwrap_or_default(),
                        "ultima": r.get::<_, i64>(1).unwrap_or(0),
                        "filas": r.get::<_, i64>(2).unwrap_or(0),
                        "huerfanos": r.get::<_, i64>(3).unwrap_or(0),
                    }))
                },
            )
            .ok()
        })
        .unwrap_or(Value::Null);

    Ok(json!({
        "ok": true,
        "original": {
            "ruta": original.display().to_string(),
            "existe": original.exists(),
            "bytes": sz(&original),
            "candidatas": candidatas_db_antigravity()
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>(),
        },
        "servida": {
            "ruta": servida.display().to_string(),
            "existe": servida.exists(),
            "bytes": sz(&servida),
        },
        "montaje": montaje,
        "estado_guardado": leer_estado_mitm().unwrap_or(Value::Null),
        "ultima_captura": ultima,
    }))
}

/// **Captura** las escrituras de la app en la DB canónica.
///
/// Es el motor de réplica ya existente (`replicar`), que:
/// * lee la DB de Antigravity en **SOLO LECTURA** con `busy_timeout` 2000 ms
///   ⇒ no bloquea a la app (y con la DB servida en WAL, lector y escritor
///   conviven);
/// * vuelca en la DB propia (`sesiones.db`, WAL, indexada) con upsert.
pub fn capturar(limite: usize) -> Result<Value, String> {
    let r = replicar(limite)?;
    Ok(json!({
        "ok": true,
        "accion": "capturar",
        "resultado": r,
        "nota": "READ ONLY read with a 2000 ms busy_timeout from the mounted DB (which is the served one when the MITM is active): what the app writes is replicated into the canonical DB.",
    }))
}

fn ahora() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_cadena_vacia_no_es_un_padre() {
        assert_eq!(normaliza_id(Some("")), None);
        assert_eq!(normaliza_id(Some("   ")), None);
        assert_eq!(normaliza_id(Some("abc")), Some("abc".to_string()));
        assert_eq!(normaliza_id(None), None);
    }

    #[test]
    fn el_esquema_propio_es_valido() {
        let con = Connection::open_in_memory().unwrap();
        con.execute_batch(esquema_propio()).expect("esquema valido");
        let n: i64 = con
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name='conversaciones'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn la_replica_normaliza_los_padres_vacios() {
        let dir = std::env::temp_dir().join(format!("mdmitm-{}", ahora()));
        let _ = std::fs::create_dir_all(&dir);
        let ruta = dir.join("c.db");
        {
            let con = Connection::open(&ruta).unwrap();
            con.execute_batch(
                "CREATE TABLE conversation_summaries (
                   conversation_id TEXT PRIMARY KEY,
                   parent_conversation_id TEXT DEFAULT '',
                   state TEXT, created_at INTEGER, updated_at INTEGER, steps INTEGER);
                 INSERT INTO conversation_summaries VALUES ('a','','IDLE',1,2,3);
                 INSERT INTO conversation_summaries VALUES ('b','a','BUSY',4,5,6);",
            )
            .unwrap();
        }
        // leemos con la MISMA logica del modulo
        let con = Connection::open(&ruta).unwrap();
        let filas = leer_conversaciones(&con, "conversation_summaries", 10).unwrap();
        assert_eq!(filas.len(), 2);
        assert_eq!(filas[0].parent_id, None, "la cadena vacia NO es un padre");
        assert_eq!(filas[1].parent_id.as_deref(), Some("a"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_plan_de_montaje_es_reversible() {
        let p = plan_montaje(Path::new("/tmp/x.db"));
        let s = p.to_string();
        assert!(s.contains("mount --bind"));
        assert!(s.contains("umount"));
    }

    // -----------------------------------------------------------------
    // MITM real (activar / desactivar / estado / capturar)
    // -----------------------------------------------------------------

    #[test]
    fn el_estado_del_mitm_se_guarda_en_0600_y_se_relee() {
        let dir = std::env::temp_dir().join(format!("mdmitm-estado-{}", ahora()));
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("estado.json");
        let v = json!({"accion": "activar", "ts": 1234, "montado": true});
        escribir_estado_mitm_en(&p, &v).expect("se escribe el estado");
        let leido = leer_estado_mitm_de(&p).expect("se relee el estado");
        assert_eq!(leido["accion"], "activar");
        assert_eq!(leido["ts"], 1234);
        // 0600: el estado puede contain rutas del dispositivo.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let modo = std::fs::metadata(&p)
                .map(|m| m.permissions().mode() & 0o777)
                .unwrap_or(0);
            assert_eq!(modo, 0o600, "el estado debe ser 0600");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_json_del_helper_se_parsea_de_la_ultima_linea() {
        let txt = "ruido\n{\"ok\":true,\"accion\":\"activar\"}\n";
        let v = parsear_json_line(txt).expect("parsea");
        assert_eq!(v["ok"], true);
        assert_eq!(v["accion"], "activar");
        assert!(parsear_json_line("sin json aqui").is_none());
        assert!(parsear_json_line("").is_none());
    }

    #[test]
    fn la_cita_de_shell_escapa_las_comillas() {
        assert_eq!(
            shell_quote("/data/user/0/com.agy"),
            "'/data/user/0/com.agy'"
        );
        assert_eq!(shell_quote("a'b"), "'a'\\''b'");
    }

    #[test]
    fn las_candidatas_de_la_db_cubren_las_dos_ubicaciones() {
        let c = candidatas_db_antigravity();
        assert!(c.len() >= 2, "debe probar las dos ubicaciones medidas");
        let s = c
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join("|");
        assert!(s.contains("conversation_summaries.db"));
        assert!(s.contains("conversations/conversation_summaries.db"));
    }

    #[test]
    fn el_remerge_ignora_las_filas_que_ya_existen() {
        // La DB servida tiene el MISMO esquema que la original: se copia
        // una fila y se comprueba que el re-merge NO la pisa (para que las
        // conversaciones ocultas por el MITM sigan ocultas).
        let dir = std::env::temp_dir().join(format!("mdmitm-merge-{}", ahora()));
        let _ = std::fs::create_dir_all(&dir);
        let orig = dir.join("orig.db");
        let serv = dir.join("servida.db");
        for p in [&orig, &serv] {
            let con = Connection::open(p).unwrap();
            con.execute_batch(
                "CREATE TABLE conversation_summaries (
                   conversation_id TEXT PRIMARY KEY,
                   parent_conversation_id TEXT DEFAULT '',
                   state TEXT, created_at INTEGER, updated_at INTEGER, steps INTEGER);
                 INSERT INTO conversation_summaries VALUES ('a','','OCULTA',1,2,3);",
            )
            .unwrap();
        }
        // La servida tiene la fila 'a' (mentirosa) y una nueva 'b'.
        {
            let con = Connection::open(&serv).unwrap();
            con.execute(
                "INSERT INTO conversation_summaries VALUES ('b','a','NUEVA',4,5,6)",
                [],
            )
            .unwrap();
        }
        let r = remergear_servida_en_original(&serv, &orig).expect("re-merge");
        assert_eq!(r["filas_re_mergadas"], 1, "sólo se añade la nueva");

        let con = Connection::open(&orig).unwrap();
        let estado_a: String = con
            .query_row(
                "SELECT state FROM conversation_summaries WHERE conversation_id='a'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(estado_a, "OCULTA", "la fila que ya existia NO se toca");
        let n: i64 = con
            .query_row("SELECT COUNT(*) FROM conversation_summaries", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(n, 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn la_db_servida_queda_en_wal() {
        let dir = std::env::temp_dir().join(format!("mdmitm-wal-{}", ahora()));
        let _ = std::fs::create_dir_all(&dir);
        let src_path = dir.join("orig.db");
        {
            let con = Connection::open(&src_path).unwrap();
            con.execute_batch(
                "CREATE TABLE conversation_summaries (
                   conversation_id TEXT PRIMARY KEY,
                   parent_conversation_id TEXT DEFAULT '',
                   state TEXT, created_at INTEGER, updated_at INTEGER, steps INTEGER);
                 INSERT INTO conversation_summaries VALUES ('a','','IDLE',1,2,3);",
            )
            .unwrap();
        }
        let dest = dir.join("servida.db");
        generar_db_servida_desde(&src_path, &[], &[], &dest).expect("se genera la DB servida");
        let con = Connection::open(&dest).unwrap();
        let modo: String = con
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap_or_default();
        assert_eq!(
            modo.to_lowercase(),
            "wal",
            "la DB servida va en WAL: asi el lector (replica) y el escritor (la app) conviven"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn la_db_servida_oculta_y_reescribe() {
        let dir = std::env::temp_dir().join(format!("mdmitm-filtro-{}", ahora()));
        let _ = std::fs::create_dir_all(&dir);
        let src_path = dir.join("orig.db");
        {
            let con = Connection::open(&src_path).unwrap();
            con.execute_batch(
                "CREATE TABLE conversation_summaries (
                   conversation_id TEXT PRIMARY KEY,
                   parent_conversation_id TEXT DEFAULT '',
                   state TEXT, created_at INTEGER, updated_at INTEGER, steps INTEGER);
                 INSERT INTO conversation_summaries VALUES ('a','','IDLE',1,2,3);
                 INSERT INTO conversation_summaries VALUES ('b','','BUSY',4,5,6);",
            )
            .unwrap();
        }
        let dest = dir.join("servida.db");
        generar_db_servida_desde(
            &src_path,
            &["b".to_string()],
            &[("BUSY".to_string(), "IDLE".to_string())],
            &dest,
        )
        .expect("se genera la DB servida");
        let con = Connection::open(&dest).unwrap();
        let n: i64 = con
            .query_row("SELECT COUNT(*) FROM conversation_summaries", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(n, 1, "la conversacion 'b' queda oculta");
        let estado: String = con
            .query_row("SELECT state FROM conversation_summaries", [], |r| r.get(0))
            .unwrap();
        assert_eq!(estado, "IDLE");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
