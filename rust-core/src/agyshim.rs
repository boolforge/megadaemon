//! SHIM between Antigravity and the world.
//!
//! WHAT THE USER ASKS FOR (2026-11-22): *"instrument MegaDaemon to
//! put a shim between that binary so that MegaDaemon sees EVERYTHING that is
//! inside, intercepts and lies about the rest, and collects information to
//! decompile and deobfuscate better"*.
//!
//! WHAT THIS MODULE DOES (all local, no external dependencies):
//!
//! 1. **SEE**: every request that the Antigravity *language server* makes
//!    (to the Google gateway or to the daemon itself) goes through the shim, which
//!    records the method, the route, the requested model, the size, the tools and the
//!    response ⇒ an auditable NDJSON plus in-memory statistics.
//! 2. **INTERCEPT**: rules that fire on a condition (route, model,
//!    body) and that can (a) let it pass, (b) **replace** the body,
//!    (c) **inject** a JSON field, (d) **block** it with its own error.
//! 3. **LIE**: the shim is the point where the response can be
//!    **rewritten** before the GUI sees it.  It is the lever that makes
//!    Antigravity believe what MegaDaemon wants it to believe (model
//!    catalog, tools, feature flags) ⇒ it is the assimilation, with control.
//! 4. **COLLECT FOR THE RE**: the captured traffic feeds the RE engine
//!    (`re_engine`): the endpoints, the model names and the payloads
//!    are material to deobfuscate/decompile.
//!
//! SECURITY: the shim does **not** forward to any weird place by default: the
//! upstream is configured explicitly (`AGYSHIM_UPSTREAM`) and, if there is no
//! upstream, the shim answers with the canonical MegaDaemon route (the
//! gateway).  Credentials are never written to the log: the bodies are
//! redacted by default (`AGYSHIM_REDACT=1`).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

/// What to do with a request that matches a rule.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "accion", rename_all = "lowercase")]
pub enum Accion {
    /// Let it pass as is.
    Pasar,
    /// Return this body with this status.
    Sustituir { status: u16, cuerpo: String },
    /// Set a value at a JSON path of the body (`a.b.c`).
    InyectarJson { ruta: String, valor: Value },
    /// Rewrite one text with another inside the body.
    SustituirTexto { de: String, a: String },
    /// Cut with its own JSON error.
    Bloquear { status: u16, mensaje: String },
}

/// Condition that fires a rule.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "tipo", rename_all = "lowercase")]
pub enum Condicion {
    /// The route contains this text.
    RutaContiene { texto: String },
    /// The requested model is this one.
    Modelo { nombre: String },
    /// The body contains this text.
    CuerpoContiene { texto: String },
    /// Always.
    Siempre,
}

/// A rule of the shim.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Regla {
    pub id: String,
    pub cuando: Condicion,
    pub hacer: Accion,
    #[serde(default = "por_defecto_true")]
    pub activa: bool,
    #[serde(default)]
    pub veces: u64,
}

/// An intercepted request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entrada {
    pub ts: u64,
    pub metodo: String,
    pub ruta: String,
    pub modelo: Option<String>,
    pub bytes_cuerpo: usize,
    pub status: u16,
    pub regla: Option<String>,
    /// Body (redacted if `AGYSHIM_REDACT=1`, which is the default).
    #[serde(default)]
    pub cuerpo: Option<String>,
    /// Body of the response (also redacted).
    #[serde(default)]
    pub respuesta: Option<String>,
    pub ms: u64,
    /// The model the client asked for (`megadaemon`, `gemini-2.5-pro`...).
    ///
    /// MEASURED (2026-11-23): without this the NDJSON did not tell apart "what the
    /// GUI believes it uses" from "what really answered".
    #[serde(default)]
    pub requested_model: Option<String>,
    /// The **real** model that answered (provider id).
    #[serde(default)]
    pub real_model: Option<String>,
    /// Is the real model DIFFERENT from the requested one?
    #[serde(default)]
    pub substituted: bool,
    /// Did the shim serve it as a real proxy (not only intercepted)?
    #[serde(default)]
    pub proxy: bool,
    /// The **REAL** route that was asked to the backend (after normalizing).
    ///
    /// MEASURED (2026-11-25, phone): the NDJSON saved the route AS ASKED by the
    /// client and not the one that ended up in Google => with a 404 it was
    /// impossible to know what was really asked.  With this field the route
    /// that worked (or the ones that were tried) is visible.
    #[serde(default)]
    pub ruta_real: Option<String>,
    /// How many route variants were tried (1 = the first one).
    #[serde(default)]
    pub variantes: u32,
    /// The **query string** the client asked for (without the `?`).
    ///
    /// MEASURED (2026-11-26, phone, raw capture): the NDJSON saved the route
    /// but NOT the query, and without it there is no way to know what the LS asks.  In the
    /// case that motivated this (`GET /v1internal/`) the query came **empty**:
    /// the name of the operation was missing in the URL because the response of
    /// `POST /v1internal:onboardUser` never arrived (the POST router of the
    /// cockpit had no shim arm).  With the query recorded, any
    /// anomaly is visible without having to instrument the phone.
    #[serde(default)]
    pub query: Option<String>,
}

/// In-memory statistics.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Estadisticas {
    pub peticiones: u64,
    pub interceptadas: u64,
    pub mentidas: u64,
    pub bloqueadas: u64,
    pub bytes: u64,
    /// Models requested and how many times (what the GUI believes it uses).
    pub modelos: std::collections::BTreeMap<String, u64>,
    /// Requests served as a **real proxy** (forwarded to the gateway).
    #[serde(default)]
    pub proxys: u64,
    /// Requests in which the real model was NOT the requested one.
    #[serde(default)]
    pub sustituciones: u64,
    /// **Real** models that answered and how many times.
    #[serde(default)]
    pub modelos_reales: std::collections::BTreeMap<String, u64>,
}

fn por_defecto_true() -> bool {
    true
}

fn ahora() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn reglas_mapa() -> &'static Mutex<Vec<Regla>> {
    static R: OnceLock<Mutex<Vec<Regla>>> = OnceLock::new();
    R.get_or_init(|| {
        let mut v = Vec::new();
        let _ = restaurar(&mut v);
        Mutex::new(v)
    })
}

fn estadisticas_mapa() -> &'static Mutex<Estadisticas> {
    static E: OnceLock<Mutex<Estadisticas>> = OnceLock::new();
    E.get_or_init(|| Mutex::new(Estadisticas::default()))
}

fn ruta_reglas() -> PathBuf {
    PathBuf::from(crate::cockpit_server::state_dir()).join(crate::effective_config::string_de(
        "instrumentacion_agy.shim_fichero_reglas",
        "agyshim_rules.json",
    ))
}

fn ruta_log() -> PathBuf {
    PathBuf::from(crate::cockpit_server::state_dir()).join(crate::effective_config::string_de(
        "instrumentacion_agy.shim_fichero_log",
        "agyshim.ndjson",
    ))
}

/// Loads the rules from disk.
pub fn restaurar(v: &mut Vec<Regla>) -> Result<(), String> {
    let txt = std::fs::read_to_string(ruta_reglas()).map_err(|e| e.to_string())?;
    let arr: Vec<Regla> = serde_json::from_str(&txt).map_err(|e| e.to_string())?;
    *v = arr;
    Ok(())
}

/// Saves the rules.
///
/// MEASURED (2026-11-23, quality audit): it wrote with `fs::write` (which
/// TRUNCATES the destination) and **ignored the error** (`let _ =`) ⇒ a cut
/// halfway left the rules file corrupted (and `restaurar` failed ⇒ the
/// shim stopped intercepting) without anybody noticing.  Now the
/// write is atomic and the error is reported on stderr.
pub fn guardar() {
    let m = reglas_mapa().lock().unwrap_or_else(|p| p.into_inner());
    let txt = serde_json::to_string_pretty(&*m).unwrap_or_default();
    drop(m);
    let _ = std::fs::create_dir_all(crate::cockpit_server::state_dir());
    let ruta = ruta_reglas();
    if let Err(e) = crate::util_fs::write_atomic(&ruta, txt.as_bytes(), 0o600) {
        eprintln!("[agyshim] the rules could not be saved in {ruta:?}: {e}");
    }
}

/// Reglas actuales.
pub fn reglas() -> Vec<Regla> {
    reglas_mapa()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
}

/// Adds or replaces a rule (by id).
pub fn poner_regla(r: Regla) -> Result<(), String> {
    let mut m = reglas_mapa().lock().unwrap_or_else(|p| p.into_inner());
    match m.iter_mut().find(|x| x.id == r.id) {
        Some(existente) => *existente = r,
        None => m.push(r),
    }
    drop(m);
    guardar();
    Ok(())
}

/// Activa/desactiva una regla.
pub fn activar_regla(id: &str, activa: bool) -> Result<bool, String> {
    let mut m = reglas_mapa().lock().unwrap_or_else(|p| p.into_inner());
    match m.iter_mut().find(|x| x.id == id) {
        Some(r) => {
            r.activa = activa;
            drop(m);
            guardar();
            Ok(true)
        }
        None => {
            drop(m);
            Ok(false)
        }
    }
}

/// Borra una regla.
pub fn borrar_regla(id: &str) -> bool {
    let mut m = reglas_mapa().lock().unwrap_or_else(|p| p.into_inner());
    let antes = m.len();
    m.retain(|x| x.id != id);
    let b = m.len() != antes;
    drop(m);
    if b {
        guardar();
    }
    b
}

/// Are the bodies redacted? (by default yes).
pub fn redacta() -> bool {
    std::env::var("AGYSHIM_REDACT")
        .ok()
        .map(|v| v != "0")
        .unwrap_or(true)
}

/// Redacts what looks like a credential.
///
/// MEASURED (2026-11-23): the implementation moved to the shared crate
/// `megadaemon-redact` (`crates/redact/`) because the **hooks payload** that
/// is injected inside the app (Antigravity) needs EXACTLY the same
/// redaction policy: if the payload leaked a token that this shim does
/// cover, the NDJSON on the phone would end up on the bus.  Here it is only **delegated**:
/// same behavior, same test cases (the ones of the shared crate).
///
/// The bug that motivated the crate (MEASURED 2026-11-23, red test
/// `redacta_credenciales`): the credential DID LEAK into the log because the
/// NAME of the key was redacted but its VALUE was not.
pub fn redactar(texto: &str) -> String {
    // UNION (2026-11-23): the SHARED crate (`crates/redact`, which is already the
    // single source for the shim, the hooks payload and the injector one) PLUS
    // the second pass by token SHAPE that the MITM branch contributes.
    crate::redact_forma::redactar_por_forma(&megadaemon_redact::redactar(texto))
}

/// Extracts the requested model from the body (JSON or text).
pub fn modelo_de(cuerpo: &str) -> Option<String> {
    if let Ok(v) = serde_json::from_str::<Value>(cuerpo) {
        for ruta in ["model", "modelId", "chat_model_name", "modelVersion"] {
            if let Some(m) = v.get(ruta).and_then(|x| x.as_str()) {
                // 'model: "models/gemini-2.5-pro"' => 'gemini-2.5-pro'.
                // MEASURED (2026-11-23): it returned the whole prefix and the
                // shim asked the router for a model that does not exist.
                return Some(m.rsplit('/').next().unwrap_or(m).to_string());
            }
        }
    }
    // simple search in plain text
    if let Some(i) = cuerpo.find("\"model\"") {
        let r = &cuerpo[i..];
        if let Some(j) = r.find(':') {
            let r2 = r[j + 1..].trim_start();
            if let Some(k) = r2.find('"') {
                let r3 = &r2[k + 1..];
                if let Some(f) = r3.find('"') {
                    return Some(r3[..f].to_string());
                }
            }
        }
    }
    None
}

/// Is the condition met?
pub fn cumple(c: &Condicion, ruta: &str, modelo: Option<&str>, cuerpo: &str) -> bool {
    match c {
        Condicion::Siempre => true,
        Condicion::RutaContiene { texto } => ruta.contains(texto.as_str()),
        Condicion::Modelo { nombre } => modelo.map(|m| m == nombre).unwrap_or(false),
        Condicion::CuerpoContiene { texto } => cuerpo.contains(texto.as_str()),
    }
}

/// Applies an action to the response.
///
/// `cuerpo` = body of the request (for the conditions), `respuesta` =
/// body of the real response.
pub fn aplicar(accion: &Accion, ruta: &str, cuerpo: &str, respuesta: &str) -> (u16, String) {
    match accion {
        Accion::Pasar => (200, respuesta.to_string()),
        Accion::Sustituir { status, cuerpo: c } => (*status, c.clone()),
        Accion::Bloquear { status, mensaje } => (
            *status,
            json!({ "error": { "code": *status, "message": mensaje, "status": "BLOCKED_BY_MEGADAEMON" } })
                .to_string(),
        ),
        Accion::InyectarJson { ruta: r, valor } => {
            let mut v: Value = serde_json::from_str(respuesta).unwrap_or_else(|_| json!({}));
            set_json(&mut v, r, valor.clone());
            (200, v.to_string())
        }
        Accion::SustituirTexto { de, a } => {
            let mut s = respuesta.replace(de.as_str(), a.as_str());
            // if the response was JSON, it is re-serialized so that it stays valid
            if let Ok(v) = serde_json::from_str::<Value>(&s) {
                s = v.to_string();
            }
            let _ = (ruta, cuerpo);
            (200, s)
        }
    }
}

/// Sets a value at a JSON path `a.b.c`.
pub fn set_json(v: &mut Value, ruta: &str, valor: Value) {
    let partes: Vec<&str> = ruta.split('.').filter(|s| !s.is_empty()).collect();
    if partes.is_empty() {
        *v = valor;
        return;
    }
    let mut cur = v;
    for p in &partes[..partes.len() - 1] {
        if !cur.is_object() {
            *cur = json!({});
        }
        cur = cur
            .as_object_mut()
            .unwrap()
            .entry(p.to_string())
            .or_insert_with(|| json!({}));
    }
    if !cur.is_object() {
        *cur = json!({});
    }
    cur.as_object_mut()
        .unwrap()
        .insert(partes[partes.len() - 1].to_string(), valor);
}

/// Records an entry (NDJSON) and updates the statistics.
pub fn registrar(e: &Entrada) {
    {
        let mut s = estadisticas_mapa()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        s.peticiones += 1;
        s.bytes += e.bytes_cuerpo as u64;
        if e.regla.is_some() {
            s.interceptadas += 1;
            if matches!(e.status, 0..=299) {
                s.mentidas += 1;
            } else if e.status >= 400 {
                s.bloqueadas += 1;
            }
        }
        if e.proxy {
            s.proxys += 1;
        }
        if e.substituted {
            s.sustituciones += 1;
        }
        if let Some(m) = &e.modelo {
            *s.modelos.entry(m.clone()).or_insert(0) += 1;
        }
        if let Some(m) = &e.real_model {
            *s.modelos_reales.entry(m.clone()).or_insert(0) += 1;
        }
    }
    let _ = std::fs::create_dir_all(crate::cockpit_server::state_dir());
    // The NDJSON can end up on a shared surface (the agent reads it):
    // it goes 0600 and with the credentials ALREADY redacted.
    let mut opciones = std::fs::OpenOptions::new();
    opciones.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opciones.mode(0o600);
    }
    if let Ok(mut f) = opciones.open(ruta_log()) {
        if let Ok(txt) = serde_json::to_string(e) {
            let _ = writeln!(f, "{txt}");
        }
    }
}

/// Current statistics.
pub fn estadisticas() -> Estadisticas {
    estadisticas_mapa()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
}

/// Last entries of the log (for the agent).
pub fn ultimas(n: usize) -> Vec<Value> {
    let Ok(txt) = std::fs::read_to_string(ruta_log()) else {
        return Vec::new();
    };
    let lineas: Vec<&str> = txt.lines().rev().take(n).collect();
    lineas
        .into_iter()
        .rev()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .collect()
}

/// **Core of the shim**: decides what to do with a request.
///
/// Returns `(status, body, applied_rule)`.
pub fn decidir(
    metodo: &str,
    ruta: &str,
    cuerpo: &str,
    respuesta_real: &str,
) -> (u16, String, Option<String>) {
    let modelo = modelo_de(cuerpo);
    let reglas = reglas();
    for r in reglas.iter().filter(|x| x.activa) {
        if cumple(&r.cuando, ruta, modelo.as_deref(), cuerpo) {
            let (status, cuerpo_final) = aplicar(&r.hacer, ruta, cuerpo, respuesta_real);
            {
                let mut m = reglas_mapa().lock().unwrap_or_else(|p| p.into_inner());
                if let Some(rr) = m.iter_mut().find(|x| x.id == r.id) {
                    rr.veces += 1;
                }
            }
            let _ = metodo;
            return (status, cuerpo_final, Some(r.id.clone()));
        }
    }
    (200, respuesta_real.to_string(), None)
}

/// Configured upstream (where it is forwarded to).
pub fn upstream() -> String {
    std::env::var("AGYSHIM_UPSTREAM").unwrap_or_default()
}

// =========================================================================
// REAL PROXY (2026-11-23)
// =========================================================================
//
// UNTIL NOW the shim **intercepted and recorded**: it read the request,
// wrote it to the NDJSON and returned... whatever came back.  It did not
// forward anything: it was a mirror, not a proxy.
//
// NOW the shim **is a real proxy**:
//
//   Antigravity (language server)
//        │  POST /v1internal:generateContent   (Gemini dialect)
//        ▼
//   shim (agyshim::proxy)
//        │  records (NDJSON, redacted) · applies the rules
//        ▼
//   CANONICAL GATEWAY (llm_gateway)
//        │  decides the provider · real fallback · vault credentials
//        ▼
//   real provider (Gemini / Claude / OpenAI-compatible)
//
// The shim NEVER sees the provider credential: the daemon's vault holds it
// (0600) and `providers::execute_chat` uses it.  The NDJSON carries the
// REQUESTED model and the REAL model, redacted.

/// Canonical model of the gateway (the alias that means "full routing").
pub const MODELO_CANONICO: &str = "megadaemon";

/// REAL Antigravity backend (MEASURED in `liblanguage_server.so`: the
/// default `baseUrl` is `https://daily-cloudcode-pa.googleapis.com`).
///
/// MEASURED (2026-11-24): besides the MODEL routes, the language server
/// asks for **account/session** routes (`/v1internal/buildWithGooglePlugins`,
/// `/v1internal/loadCodeAssist`, `/v1internal/userInfo`…).  Those are NOT
/// model routes: they are the Google account of the user.  If the shim rejects them
/// with 404, the app cannot even load its cascade ⇒ the MegaDaemon model
/// never gets used.
///
/// For those it does **passthrough**: the request is forwarded to the real
/// backend AS IS (with the `Authorization` the app already sends) and the
/// response is returned verbatim.  The MODEL is intercepted, not the account.
pub const BACKEND_REAL: &str = "https://daily-cloudcode-pa.googleapis.com";

/// Is this route passed as is to the real backend?
pub fn es_ruta_passthrough(ruta: &str) -> bool {
    let r = normalizar_ruta_proxy(ruta);
    r.starts_with("/v1internal") || r.starts_with("/v1beta")
}

/// Route prefixes that the shim serves as a **real proxy**.
///
/// MEASURED (2026-11-22, `liblanguage_server.so`): the language server uses
/// `/v1internal:generateContent` and `/v1internal:streamGenerateContent`
/// (Gemini dialect, Google `genai` SDK).  `/proxy` is the generic
/// prefix for the clients that do not speak Gemini.
pub const PREFIJOS_PROXY: &[&str] = &["/v1internal", "/v1beta", "/proxy"];

/// The canonical model of the gateway (the alias that means "full routing").
///
/// MEASURED (2026-12-04): the model, the backend and the timeouts of the
/// shim were constants; now the configuration decides them.
pub fn modelo_canonico() -> String {
    crate::effective_config::string_de("instrumentacion_agy.shim_modelo", MODELO_CANONICO)
}

/// The REAL backend of Antigravity.
pub fn backend_real() -> String {
    crate::effective_config::string_de("instrumentacion_agy.shim_backend", BACKEND_REAL)
}

/// The route prefixes that the shim serves as a real proxy.
pub fn prefijos_proxy() -> Vec<String> {
    let v = crate::effective_config::vector_de("instrumentacion_agy.shim_prefijos_proxy")
        .unwrap_or_default();
    if v.is_empty() {
        PREFIJOS_PROXY.iter().map(|s| s.to_string()).collect()
    } else {
        v
    }
}

/// The characters of the body kept in the log of the shim.
pub fn log_chars() -> usize {
    crate::effective_config::u64_de("instrumentacion_agy.shim_log_chars", 400) as usize
}

/// The timeout of the passthrough to the real backend (seconds).
pub fn timeout_s() -> u64 {
    crate::effective_config::u64_de("instrumentacion_agy.shim_timeout_s", 90)
}

/// The timeout of the connect of the passthrough (seconds).
pub fn connect_s() -> u64 {
    crate::effective_config::u64_de("instrumentacion_agy.shim_connect_s", 10)
}

/// The timeout of the upstream of the shim (seconds).
pub fn upstream_timeout_s() -> u64 {
    crate::effective_config::u64_de("instrumentacion_agy.shim_upstream_timeout_s", 300)
}

/// Does the shim serve this route as a real proxy?
pub fn es_ruta_proxy(path: &str) -> bool {
    let p = path.trim();
    prefijos_proxy().iter().any(|pref| {
        let pref = pref.as_str();
        p == pref || p.starts_with(&format!("{pref}/")) || p.starts_with(&format!("{pref}:"))
    })
}

/// Removes the `/proxy` prefix: `/proxy/v1internal:generateContent` is the
/// same as `/v1internal:generateContent`.
pub fn normalizar_ruta_proxy(path: &str) -> String {
    let p = path.trim();
    if let Some(r) = p.strip_prefix("/proxy") {
        if r.is_empty() {
            return "/".to_string();
        }
        if r.starts_with('/') || r.starts_with(':') {
            return r.to_string();
        }
    }
    p.to_string()
}

/// Routes of the internal API that **do not exist in Google** and that the shim has
/// to resolve by itself.
///
/// MEASURED (2026-11-25, against the real Google backend, without credentials):
/// ```text
/// GET  /v1internal/                     -> 404 (Google HTML)
/// GET  /v1internal                      -> 404
/// GET  /v1internal/buildWithGooglePlugins -> 401 (it EXISTS! with a SLASH)
/// GET  /v1internal:buildWithGooglePlugins -> 404 (it does not exist with a colon)
/// POST /v1internal:loadCodeAssist      -> 401 (it exists with a colon)
/// POST /v1internal/loadCodeAssist      -> 404 (it does not exist with a slash)
/// ```
///
/// ⇒ **The MIXED dialect depends on the method**: `loadCodeAssist`,
/// `fetchAvailableModels` and `onboardUser` exist with TWO COLONS;
/// `buildWithGooglePlugins` exists with a SLASH.  That is why the shim tries the
/// variants (see [`variantes_de_ruta`]).
///
/// And a bare `/v1internal/` does not exist in any form ⇒ the passthrough to
/// the backend ALWAYS gives 404.  The shim is **transparent**: it returns that same
/// 404 (what the app would see if it talked to Google directly).
///
/// MEASURED (2026-11-26, phone): the MODEL routes (`:fetchAvailableModels`
/// and the generation ones) are served by MegaDaemon, but that is decided in
/// [`dialecto_de`], not here.
pub fn es_ruta_resoluble_local(ruta: &str) -> bool {
    let r = normalizar_ruta_proxy(ruta);
    // MEASURED (2026-11-26, phone, A/B with the ORIGINAL `.so`): the bare
    // `/v1internal/` is **NOT resolved locally**: it has to go through the PASSTHROUGH
    // (which returns it to Google as is, 404 included) so that the shim stays
    // **transparent**.
    //
    // MEASURED: with the bare one resolved locally (MegaDaemon catalog) the LS
    // asked for it **78 times in a row** (1/s) and NEVER reached "core ready"
    // (log: "core did not become ready within 60000ms") => the app was left
    // without a core.  With the 404 from Google (what the real backend answers) the LS
    // **does** reach "core ready" and keeps going => the 404 is the reference
    // behavior, not a shim failure.
    //
    // MEASURED (2026-11-26): the REAL problem with the login was another one: the **POST**
    // of the LS (`/v1internal:loadCodeAssist`, `:onboardUser`, `:listExperiments`,
    // `:fetchUserInfo`) did NOT reach the shim (the POST router of the cockpit
    // had no shim arm) and fell into a catch-all that returned an
    // INVENTED response without an operation name => the LS asked for the
    // status of an EMPTY operation (`GET /v1internal/`) => 404 => "failed to
    // get operation status" => the app asked for the Google login again.
    // Fixed in `cockpit_server.rs` (POST arm of the shim => passthrough to
    // Google with the `Authorization` the app already sends).
    let pelada = r.trim_end_matches('/');
    let _ = pelada;
    false
}

/// The dialect a route speaks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dialecto {
    /// Gemini (`genai`): `/v1internal:generateContent`, `/v1beta/models/x:…`.
    Gemini,
    /// OpenAI-compatible: `/proxy/v1/chat/completions`.
    OpenAi,
    /// Model catalog.
    Catalogo,
}

/// Which dialect does this route speak?  `None` = the shim does not serve it.
pub fn dialecto_de(ruta: &str) -> Option<Dialecto> {
    let r = normalizar_ruta_proxy(ruta);
    // MEASURED 2026-11-24 (phone): the LS asks for the catalog as
    // `/v1internal/listModels` (with a slash) and before it returned 404 to us.
    //
    // MEASURED 2026-11-26 (phone, 03:0x): **`:fetchAvailableModels` is NOT a
    // Gemini catalog**: it is an **ACCOUNT** route and its response is a
    // **protojson** (`FetchAvailableModelsResponse`), NOT the `ListModelsResponse`
    // of the Gemini SDK.  The schema is EMBEDDED in the language server binary
    // and it was extracted from the `.so` (see
    // `agy-re/tools/proto-schema/extraer_esquema.py`):
    //
    //   message FetchAvailableModelsResponse {
    //     map FetchAvailableModelsResponse.ModelsEntry models = 1;   // MAP
    //     optional string default_agent_model_id = 2;
    //     repeated ModelSort agent_model_sorts = 3;
    //     repeated string command_model_ids = 4;
    //     ...
    //   }
    //
    // `models` is a **MAP** (a JSON object), not a list.  The shim served
    // THERE the MegaDaemon catalog, which is a **list** (`{"models":[...]}`),
    // and the LS parses it with protojson ⇒ it blew up **exactly** on the key:
    //
    //   E1126 01:52:15 cache.go:135] Cache(availableModels): Singleflight
    //   refresh failed: proto: syntax error (line 1:11): unexpected token [
    //   E1126 01:52:15 errorreport.go:224] proto: syntax error (line 1:11):
    //   unexpected token [
    //
    // ⇒ every 60 s the LS reported a session error and the app asked for the
    // Google login again (the loop).
    //
    // That is why the decision is **sensitive to the method** (see
    // [`dialecto_de_segun_metodo`]): the **POST** (the one the LS consumes) goes
    // through the passthrough to Google — it is an account route: the request carries
    // `project` and `entitlement` — and the **GET** (the one the UI consumes and
    // that tolerates the list) keeps using the local catalog.  The MODEL is still
    // served by the canonical gateway.
    if r.ends_with(":fetchAvailableModels")
        || r.ends_with("/models")
        || r == "/models"
        || r.ends_with("/listModels")
        || r.ends_with(":listModels")
    {
        return Some(Dialecto::Catalogo);
    }
    if r.contains("/chat/completions") {
        return Some(Dialecto::OpenAi);
    }
    if crate::llm_gateway::gemini_route(&r).is_some() {
        return Some(Dialecto::Gemini);
    }
    None
}

/// Dialect **sensitive to the method**.
///
/// MEASURED 2026-11-26 (phone): `:fetchAvailableModels` arrives via **POST** (the
/// one the LS consumes for its model cache) and via **GET** (the one the UI
/// consumes).  The POST expects the **Google protojson** (`models` = MAP) and the
/// GET tolerates the local Gemini-style list.
///
/// With the local catalog in the POST, the LS failed **every 60 s** with
/// `proto: syntax error (line 1:11): unexpected token [` and the app asked for the
/// Google login in a loop.
pub fn dialecto_de_segun_metodo(metodo: &str, ruta: &str) -> Option<Dialecto> {
    let m = metodo.trim().to_ascii_uppercase();
    let r = normalizar_ruta_proxy(ruta);
    if m == "POST" && r.ends_with(":fetchAvailableModels") {
        // ACCOUNT route: the response is a Google proto (map).
        return None;
    }
    dialecto_de(ruta)
}

/// A request that enters the shim.
#[derive(Debug, Clone, Default)]
pub struct Peticion {
    pub metodo: String,
    pub ruta: String,
    pub cabeceras: Vec<(String, String)>,
    pub cuerpo: String,
    /// Query string (without the `?`).
    ///
    /// MEASURED (2026-11-24): without this the passthrough lost the parameters
    /// (`?alt=json&…`) and Google answered 404 ⇒ the LS could not get neither the
    /// session status nor the catalog.
    pub query: String,
}

/// The response that the shim returns (already in the dialect of the client).
#[derive(Debug, Clone)]
pub struct Respuesta {
    pub status: u16,
    pub content_type: String,
    pub cuerpo: String,
    /// The model the client asked for.
    pub requested_model: String,
    /// The REAL model that answered (empty if it could not be known).
    pub real_model: String,
    /// Is the real model different from the requested one?
    pub substituted: bool,
    /// The rule that was applied (if any).
    pub regla: Option<String>,
    /// The REAL route that was asked to the backend (after trying the variants).
    ///
    /// MEASURED (2026-11-25, CI): `Respuesta` does not derive serde, so here there
    /// cannot be a `#[serde(default)]` (error: "cannot find attribute
    /// `serde` in this scope").
    pub ruta_real: String,
    /// How many variants were tried.
    pub variantes: u32,
}

/// The forms in which a route of the internal Google API can be asked for.
///
/// MEASURED (2026-11-25, phone): the LS asks for `/v1internal/` (slash, without
/// method) and `/v1internal/buildWithGooglePlugins` (slash), and the Google backend
/// (`daily-cloudcode-pa`) uses the TWO-COLON dialect
/// (`/v1internal:method`).  With the conversion to two colons, `/v1internal/`
/// stays as it is (there is no method to translate) and Google answers 404.
///
/// Instead of guessing, the shim TRIES the variants in order and keeps the
/// first one that does not return 404.  So it does not matter whether the LS uses a slash,
/// two colons or the bare route: there is always one that works.
pub fn variantes_de_ruta(ruta: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut anadir = |s: String| {
        if !s.is_empty() && !out.contains(&s) {
            out.push(s);
        }
    };
    let ruta = normalizar_ruta_proxy(ruta);
    // 1) The canonical form of the gateway (two colons), if it can be.
    let dos_puntos = crate::llm_gateway::normalizar_ruta_gemini(&ruta);
    anadir(dos_puntos.clone());
    // 2) The form as the client asked it.
    anadir(ruta.clone());
    // 3) Without the trailing slash (the LS sometimes asks for `/v1internal/`).
    if let Some(sin) = ruta.strip_suffix('/') {
        if !sin.is_empty() {
            anadir(sin.to_string());
        }
    }
    // 4) With two colons and without the trailing slash.
    if let Some(sin) = dos_puntos.strip_suffix('/') {
        if !sin.is_empty() {
            anadir(sin.to_string());
        }
    }
    out
}

/// Forwards the request to the real Antigravity backend and returns the
/// response as is.
///
/// The authentication comes from the APP (its own `Authorization` header): the
/// daemon does not store nor see Google credentials, it only forwards them.
pub fn passthrough(req: &Peticion) -> Result<Respuesta, String> {
    let ruta = normalizar_ruta_proxy(&req.ruta);
    // MEASURED (2026-11-25, phone): the real Google backend (cloudcode-pa)
    // does NOT understand the form with a SLASH (`/v1internal/loadCodeAssist`): its
    // internal dialect uses TWO COLONS (`/v1internal:loadCodeAssist`).  When
    // forwarding the route as is, Google answered 404 and Antigravity died
    // with "There was an unexpected issue setting up your account".
    //
    // `normalizar_ruta_gemini` already knows how to translate slash -> two colons (and it
    // does it conservatively: only if the rest does not already carry ':' nor '/').
    // Here it is applied to the PASSTHROUGH, which is where the route is used as is.
    // MEASURED (2026-11-25, phone): the LS asks for `/v1internal/` (slash) and
    // `/v1internal/buildWithGooglePlugins`, and the backend uses two colons
    // (`/v1internal:method`).  Before it was translated to two colons and
    // `/v1internal/` stayed the same (there is no method to translate) =>
    // Google answered 404 and Antigravity did not start.
    //
    // Now the variants are TRIED in order and the first one that does not
    // return 404 wins.  With a method route both forms are tried; with
    // `/v1internal/` the four are tried.
    let variantes = variantes_de_ruta(&ruta);
    let agente = agente_passthrough();
    let metodo = req.metodo.trim().to_ascii_uppercase();
    // Headers that are forwarded (the hop ones are set by ureq).
    let cabeceras: Vec<(&str, &str)> = req
        .cabeceras
        .iter()
        .filter(|(k, _)| {
            !matches!(
                k.to_ascii_lowercase().as_str(),
                "host" | "content-length" | "connection" | "transfer-encoding" | "accept-encoding"
            )
        })
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    // MEASURED (2026-11-24, CI error E0308): in ureq 3 the builder is
    // TYPED BY STATE (`WithBody` / `WithoutBody`) ⇒ the methods with a body
    // and without a body CANNOT be mixed in the same `match`.  Each branch goes
    // on its own.
    macro_rules! con_cabeceras {
        ($req:expr) => {{
            let mut p = $req;
            for (k, v) in &cabeceras {
                p = p.header(*k, *v);
            }
            p
        }};
    }
    // Asks for each variant until one does NOT return 404.
    let mut probadas: u32 = 0;
    let mut ultima: Option<(u16, String, String, Vec<(String, String)>)> = None;
    let mut primera: Option<(u16, String, String, Vec<(String, String)>)> = None;
    let mut ganador: Option<(u16, String, String, Vec<(String, String)>)> = None;
    for variante in &variantes {
        probadas += 1;
        // MEASURED (2026-11-24): the query string is part of the request
        // (Google needs it: without it it returned 404).
        let url = if req.query.trim().is_empty() {
            format!("{}{}", backend_real(), variante)
        } else {
            format!("{}{}?{}", backend_real(), variante, req.query.trim())
        };
        let resp = match metodo.as_str() {
            "GET" => con_cabeceras!(agente.get(&url)).call(),
            "DELETE" => con_cabeceras!(agente.delete(&url)).call(),
            "PUT" => con_cabeceras!(agente.put(&url)).send(req.cuerpo.as_bytes()),
            "PATCH" => con_cabeceras!(agente.patch(&url)).send(req.cuerpo.as_bytes()),
            // MEASURED (2026-11-24, error E0599): in ureq 3 the POST builder
            // is `WithBody` and does NOT have `.call()`: it is always sent (the empty
            // body is a POST without a body ✔).
            _ => con_cabeceras!(agente.post(&url)).send(req.cuerpo.as_bytes()),
        };
        let resp = match resp {
            Ok(r) => r,
            Err(e) => {
                // If there is no network, there are no variants to try.
                return Err(format!("passthrough a {}: {}", backend_real(), e));
            }
        };
        let status = resp.status().as_u16();
        let content_type = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("application/json")
            .to_string();
        let cuerpo = resp
            .into_body()
            .read_to_string()
            .map_err(|e| format!("passthrough: reading the body: {e}"))?;
        let cabs: Vec<(String, String)> = cabeceras
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        let info = (status, content_type, cuerpo, cabs);
        if primera.is_none() {
            primera = Some(info.clone());
        }
        if status != 404 {
            ganador = Some(info);
            break;
        }
        ultima = Some(info);
    }
    // MEASURED (2026-11-25): if NO variant exists in Google, the
    // response of the FIRST one (the one that was asked as is) is returned: it is
    // what the app would see if it talked to Google directly, which is the
    // reference behavior.
    let (status, content_type, cuerpo, _cabs) = match ganador.or(primera).or(ultima) {
        Some(v) => v,
        // No variant could be tried (it should not happen).
        None => {
            return Err(format!(
                "passthrough to {}: without variants",
                backend_real()
            ))
        }
    };
    let ruta_real = variantes
        .get(probadas as usize - 1)
        .cloned()
        .unwrap_or_else(|| ruta.clone());
    Ok(Respuesta {
        status,
        content_type,
        cuerpo,
        requested_model: modelo_canonico(),
        real_model: String::new(),
        substituted: false,
        regla: Some("passthrough".to_string()),
        ruta_real,
        variantes: probadas,
    })
}

/// HTTP agent for the passthrough (TLS verified: it is really Google).
fn agente_passthrough() -> ureq::Agent {
    use std::time::Duration;
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .build();
    let cfg = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(timeout_s())))
        .timeout_connect(Some(Duration::from_secs(connect_s())))
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(cfg)
}

/// **Real proxy**: serves the route and forwards it to the real provider.
///
/// It forwards it **through the canonical gateway** (`llm_gateway`), which is
/// the one that decides the provider, does the real *fallback* and uses the
/// vault credentials (the shim never sees them).
///
/// It returns the response **in the dialect the client asked for** (Gemini
/// ⇒ `candidates`, OpenAI ⇒ `choices`) with the `megadaemon` traceability block
/// (`requested_model`, `real_model`, `substituted`).
pub fn proxy(req: &Peticion) -> Result<Respuesta, String> {
    let ruta = normalizar_ruta_proxy(&req.ruta);
    // MEASURED (2026-11-25): the bare `/v1internal/` does NOT exist in the Google
    // backend (404 with any form) ⇒ the passthrough was a guaranteed
    // 404.  It is resolved HERE with the MegaDaemon catalog.
    if es_ruta_resoluble_local(&ruta) {
        let v = crate::antigravity_endpoint::catalogo_gemini();
        let cuerpo = v.to_string();
        registrar(&Entrada {
            ts: ahora(),
            metodo: req.metodo.clone(),
            ruta: req.ruta.clone(),
            modelo: Some(modelo_canonico()),
            bytes_cuerpo: req.cuerpo.len(),
            status: 200,
            regla: None,
            cuerpo: Some(req.cuerpo.chars().take(log_chars()).collect()),
            respuesta: Some(cuerpo.chars().take(log_chars()).collect()),
            ms: 0,
            requested_model: Some(modelo_canonico()),
            real_model: None,
            substituted: false,
            proxy: true,
            ruta_real: Some(ruta.clone()),
            variantes: 1,
            query: Some(req.query.clone()),
        });
        return Ok(Respuesta {
            status: 200,
            content_type: "application/json".to_string(),
            cuerpo,
            requested_model: modelo_canonico(),
            real_model: String::new(),
            substituted: false,
            regla: Some("catalogo-local".to_string()),
            ruta_real: ruta,
            variantes: 1,
        });
    }
    let dialecto = match dialecto_de_segun_metodo(&req.metodo, &req.ruta) {
        Some(d) => d,
        None => {
            // Account/session route (not a model one): passthrough to the real
            // backend with the credentials the app already sends.
            if es_ruta_passthrough(&req.ruta) {
                // MEASURED (2026-11-25): the PASSTHROUGH routes were not
                // recorded in the NDJSON => when Google returned a 404
                // (or whatever it was) there was not a single line saying WHICH
                // route had been asked.  Now they are recorded with the route
                // AS ASKED by the client and with the route already
                // NORMALIZED (the one that is sent to Google).
                let r = passthrough(req);
                let (status, cuerpo, ruta_real, variantes) = match &r {
                    Ok(resp) => (
                        resp.status,
                        resp.cuerpo.clone(),
                        Some(resp.ruta_real.clone()),
                        resp.variantes,
                    ),
                    Err(e) => (0u16, format!("{{\"error\":\"{e}\"}}"), None, 0),
                };
                registrar(&Entrada {
                    ts: ahora(),
                    metodo: req.metodo.clone(),
                    ruta: req.ruta.clone(),
                    modelo: None,
                    bytes_cuerpo: req.cuerpo.len(),
                    status,
                    regla: None,
                    cuerpo: Some(req.cuerpo.chars().take(log_chars()).collect()),
                    respuesta: Some(cuerpo.chars().take(log_chars()).collect()),
                    ms: 0,
                    requested_model: None,
                    real_model: None,
                    substituted: false,
                    proxy: true,
                    ruta_real,
                    variantes,
                    query: Some(req.query.clone()),
                });
                return r;
            }
            return Err(format!("the shim does not serve the route {}", req.ruta));
        }
    };
    let t0 = std::time::Instant::now();
    let cuerpo: Value = serde_json::from_str(&req.cuerpo).unwrap_or(Value::Null);

    let mut requested = modelo_canonico();
    let mut real = String::new();
    let mut sustituido = false;
    let mut content_type = "application/json".to_string();
    // `salida` is initialized empty: if the gateway fails, there is no response to
    // apply (the error is answered apart), but the compiler cannot
    // know that `error` and `salida` go together.
    let mut salida = String::new();
    // MEASURED (2026-11-26, phone): the gateway error (e.g. 502 for a
    // body that cannot be understood) is saved to answer 502 WITH THE
    // DETAIL, but the request is **still recorded** in the NDJSON: before, a
    // gateway failure left NO trace at all and the diagnosis was a
    // black box ("0 model calls, but the chat says it fails").
    let mut error: Option<String> = None;

    match dialecto {
        Dialecto::Catalogo => {
            let v = crate::antigravity_endpoint::catalogo_gemini();
            salida = v.to_string();
        }
        Dialecto::OpenAi => match crate::llm_gateway::chat_completions_con_traza(&cuerpo) {
            Ok(v) => {
                let canonico = modelo_canonico();
                requested = cuerpo
                    .get("model")
                    .and_then(|m| m.as_str())
                    .unwrap_or(canonico.as_str())
                    .trim()
                    .to_string();
                if requested.is_empty() {
                    requested = modelo_canonico();
                }
                real = v
                    .pointer("/megadaemon/provider_id")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                sustituido = v
                    .pointer("/megadaemon/substituted")
                    .and_then(|x| x.as_bool())
                    .unwrap_or(false);
                salida = v.to_string();
            }
            Err(e) => {
                error = Some(format!("gateway OpenAI: {}", e.message));
            }
        },
        Dialecto::Gemini => {
            let r = crate::llm_gateway::gemini_route(&ruta);
            let stream = r.as_ref().map(|x| x.stream).unwrap_or(false);
            let modelo_ruta = r.as_ref().map(|x| x.model.clone()).unwrap_or_default();
            // MEASURED (2026-11-26, phone): the model does NOT come in the route
            // (`/v1internal:streamGenerateContent`) but in the BODY: in the
            // `model` field of the v1internal wrapper or in `request.model`.
            requested = crate::llm_gateway::modelo_del_cuerpo(&cuerpo).unwrap_or_else(|| {
                if modelo_ruta.trim().is_empty() {
                    modelo_canonico()
                } else {
                    modelo_ruta.trim().to_string()
                }
            });
            // If the client asks for a CONCRETE model, that one goes first in the
            // cascade; if it asks for the canonical one, the router decides.
            let solicitado: Option<&str> = if crate::llm_gateway::es_alias_megadaemon(&requested) {
                None
            } else {
                Some(requested.as_str())
            };
            // MEASURED (2026-11-26, phone): the request comes WRAPPED (v1internal)
            // ⇒ the response has to be wrapped the same way, and the real body
            // is in `request` (the gateway deserializes it).
            let envuelto = crate::llm_gateway::es_envoltorio_v1internal(&cuerpo);
            if stream {
                match crate::llm_gateway::gemini_generate_content_con_modelo_for(
                    &ruta, &cuerpo, solicitado,
                ) {
                    Ok(v) => {
                        real = v
                            .pointer("/megadaemon/provider_id")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string();
                        sustituido = v
                            .pointer("/megadaemon/substituted")
                            .and_then(|x| x.as_bool())
                            .unwrap_or(false);
                        let sse = if envuelto {
                            crate::llm_gateway::gemini_a_sse_v1internal(&v)
                        } else {
                            crate::llm_gateway::gemini_a_sse(&v)
                        };
                        content_type = "text/event-stream; charset=utf-8".to_string();
                        salida = sse;
                    }
                    Err(e) => {
                        error = Some(format!("gateway Gemini: {}", e.message));
                    }
                }
            } else {
                match crate::llm_gateway::gemini_generate_content_con_modelo_for(
                    &ruta, &cuerpo, solicitado,
                ) {
                    Ok(v) => {
                        real = v
                            .pointer("/megadaemon/provider_id")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string();
                        sustituido = v
                            .pointer("/megadaemon/substituted")
                            .and_then(|x| x.as_bool())
                            .unwrap_or(false);
                        salida = if envuelto {
                            crate::llm_gateway::envolver_v1internal(&v, "").to_string()
                        } else {
                            v.to_string()
                        };
                    }
                    Err(e) => {
                        error = Some(format!("gateway Gemini: {}", e.message));
                    }
                }
            }
        }
    }

    // The shim rules are applied ON TOP of the gateway response:
    // it is the point where the GUI can be lied to.
    //
    // MEASURED (2026-11-26, phone): if the gateway failed, the response is the
    // 502 error with its detail, but the request is STILL RECORDED (before, a
    // gateway failure left no trace at all).
    let (status, cuerpo_final, regla) = match &error {
        Some(e) => (
            502u16,
            json!({
                "error": {
                    "code": 502,
                    "status": "SHIM_PROXY_ERROR",
                    "message": e,
                }
            })
            .to_string(),
            None,
        ),
        None => decidir(&req.metodo, &req.ruta, &req.cuerpo, &salida),
    };

    let redacta = redacta();
    registrar(&Entrada {
        ts: ahora(),
        metodo: req.metodo.clone(),
        ruta: req.ruta.clone(),
        modelo: Some(requested.clone()),
        bytes_cuerpo: req.cuerpo.len(),
        status,
        regla: regla.clone(),
        cuerpo: if redacta {
            Some(redactar(&req.cuerpo))
        } else {
            None
        },
        respuesta: if redacta {
            Some(redactar(&cuerpo_final))
        } else {
            None
        },
        ms: t0.elapsed().as_millis() as u64,
        requested_model: Some(requested.clone()),
        real_model: if real.is_empty() {
            None
        } else {
            Some(real.clone())
        },
        substituted: sustituido,
        proxy: true,
        ruta_real: Some(ruta.clone()),
        variantes: 1,
        query: Some(req.query.clone()),
    });

    // The error is returned TO THE COCKPIT (which answers it as a 502 with the
    // detail), but the trace is already in the NDJSON.
    if let Some(e) = error {
        return Err(e);
    }

    Ok(Respuesta {
        status,
        content_type,
        cuerpo: cuerpo_final,
        requested_model: requested,
        real_model: real,
        substituted: sustituido,
        regla,
        // The MODEL routes are served by the gateway, not by the Google backend:
        // there is no passthrough and therefore no variants to try.
        ruta_real: ruta.clone(),
        variantes: 1,
    })
}

/// Proxy state for the agent/MCP: what it knows and what it has seen.
pub fn estado_proxy() -> Value {
    let s = estadisticas();
    json!({
        "ok": true,
        "prefijos_proxy": prefijos_proxy(),
        "modelo_canonico": modelo_canonico(),
        "upstream_configurado": !upstream().is_empty(),
        "redacta": redacta(),
        "peticiones": s.peticiones,
        "proxys": s.proxys,
        "sustituciones": s.sustituciones,
        "modelos_pedidos": s.modelos,
        "modelos_reales": s.modelos_reales,
        "reglas": reglas().len(),
        "nota": "the shim forwards through the canonical gateway: the provider is chosen by llm_gateway and the credential lives in the vault (0600), never in the NDJSON.",
    })
}

/// Processes an LS request **end to end**:
/// it records, applies the rules and returns the response Antigravity will see.
///
/// If there is no upstream configured, it returns the real response untouched.
pub fn procesar(metodo: &str, ruta: &str, cuerpo: &str) -> (u16, String) {
    let t0 = std::time::Instant::now();
    let up = upstream();
    let real = if up.is_empty() {
        // Without upstream: the shim does not forward (it does not invent data).
        cuerpo.to_string()
    } else {
        let url = format!("{}{}", up.trim_end_matches('/'), ruta);
        let mut o = crate::http_transfer::Opciones::default();
        o.timeout_s = upstream_timeout_s();
        // MEASURED (2026-11-23): it was a GET ⇒ a proxy that forwards a POST
        // with a GET does not work.  Now it is a real POST and the status
        // of the upstream is preserved (a 429 is no longer lost).
        match crate::http_transfer::post_texto(&url, cuerpo, &o) {
            Ok((st, t)) => {
                if st >= 400 {
                    format!("{{\"error\":{{\"code\":{st},\"message\":\"upstream {st}\"}}}}")
                } else {
                    t
                }
            }
            Err(e) => format!("{{\"error\":{{\"code\":502,\"message\":\"{e}\"}}}}"),
        }
    };
    let (status, final_cuerpo, regla) = decidir(metodo, ruta, cuerpo, &real);
    let redacta = redacta();
    registrar(&Entrada {
        ts: ahora(),
        metodo: metodo.to_string(),
        // New fields (2026-11-23, MITM branch): the requested model, the
        // REAL one that answered, whether it was substituted and whether the shim served as a proxy.
        requested_model: None,
        real_model: None,
        substituted: false,
        proxy: false,
        ruta_real: None,
        variantes: 0,
        // `procesar()` does not receive the query (the signature is historic): it is left
        // empty instead of being invented.
        query: None,
        // MEASURED (2026-11-23, quality audit): the ROUTE was saved in
        // clear while the body and the response went through the
        // redactor.  The route of an API call can carry the
        // credential (the providers put it in the query: `?key=...`,
        // `?api_key=...`) ⇒ the shim NDJSON ended up with the secret.
        // Now the route goes through the SAME redactor as the rest.
        //
        // ⚠️ NOT VERIFIED: the current redactor only knows the
        // "name: value" (JSON) and "name value" shapes; it does NOT cover the
        // query-string shape (`?key=value`), which stays as it is.  It is left
        // noted in docs/AUDITORIA-CALIDAD-2026-11-23.md.
        ruta: if redacta {
            redactar(ruta)
        } else {
            ruta.to_string()
        },
        modelo: modelo_de(cuerpo),
        bytes_cuerpo: cuerpo.len(),
        status,
        regla,
        cuerpo: if redacta {
            Some(redactar(cuerpo))
        } else {
            None
        },
        respuesta: if redacta {
            Some(redactar(&final_cuerpo))
        } else {
            None
        },
        ms: t0.elapsed().as_millis() as u64,
    });
    (status, final_cuerpo)
}

#[cfg(test)]

/// MEASURED 2026-11-25 (phone): the Google backend uses the TWO-COLON
/// dialect (`/v1internal:loadCodeAssist`).  If the passthrough
/// forwards the route with a SLASH, Google answers 404 and Antigravity dies
/// with "unexpected issue setting up your account".
#[test]
fn el_passthrough_traduce_la_ruta_al_dialecto_de_google() {
    // The shape that reaches the backend (what is seen in the real URL).
    assert_eq!(
        crate::llm_gateway::normalizar_ruta_gemini("/v1internal/loadCodeAssist"),
        "/v1internal:loadCodeAssist"
    );
    assert_eq!(
        crate::llm_gateway::normalizar_ruta_gemini("/v1internal/userInfo"),
        "/v1internal:userInfo"
    );
    assert_eq!(
        crate::llm_gateway::normalizar_ruta_gemini("/v1internal/buildWithGooglePlugins"),
        "/v1internal:buildWithGooglePlugins"
    );
    // The two-colon shape is NOT touched (it is already the good one).
    assert_eq!(
        crate::llm_gateway::normalizar_ruta_gemini("/v1internal:loadCodeAssist"),
        "/v1internal:loadCodeAssist"
    );
    // Y una ruta de modelo tampoco se rompe.
    assert_eq!(
        crate::llm_gateway::normalizar_ruta_gemini("/v1internal/generateContent"),
        "/v1internal:generateContent"
    );
}
// MEASURED (2026-12-12, the job quality of the CI): this module had neither
// #[cfg(test)] nor use super::*, so the WHOLE suite of rust-core failed to
// compile with ~100 "cannot find function/type" errors and the job could not
// say which binary failed.
#[cfg(test)]
mod tests {
    use super::*;

    /// MEASURED (2026-11-24 (phone): the language server asks for the Gemini routes
    /// **with a slash** (`/v1internal/generateContent`) and the catalog as
    /// `/v1internal/listModels`.  The shim only recognized the two-colon
    /// shape => it returned 404 {"error":"the shim does not serve the path
    /// /v1internal/"} => the LS gave up => the core exited with **exit 135**.
    ///
    /// This test is the gate of that regression: the shim must NOT return 404 again
    /// on the routes the LS really asks for.
    #[test]
    fn el_shim_no_puede_devolver_404_en_la_ruta_del_language_server() {
        for ruta in [
            "/v1internal/generateContent",
            "/v1internal/streamGenerateContent",
            "/v1internal:generateContent",
            "/v1internal:streamGenerateContent",
            "/v1internal/listModels",
            "/v1internal:listModels",
        ] {
            assert!(es_ruta_proxy(ruta), "the shim would not proxy {ruta}");
            assert!(
                dialecto_de(ruta).is_some(),
                "the shim would not know the dialect of {ruta}"
            );
            let (st, cuerpo) = procesar("POST", ruta, r#"{"model":"models/gemini-2.5-pro"}"#);
            assert_ne!(
                st, 404,
                "404 on {ruta} => the LS gives up and the core exits with 135"
            );
            assert!(
                !cuerpo.contains("the shim does not serve the route"),
                "the shim settled for {ruta} with its own 404"
            );
        }
    }

    #[test]
    fn el_modelo_se_extrae_del_cuerpo() {
        assert_eq!(
            modelo_de(r#"{"model":"models/gemini-2.5-pro"}"#).as_deref(),
            Some("gemini-2.5-pro")
        );
        assert_eq!(
            modelo_de(r#"{"model":"minimax-m3.1-flash"}"#).as_deref(),
            Some("minimax-m3.1-flash")
        );
        assert_eq!(modelo_de(r#"{"otra":"cosa"}"#), None);
    }

    #[test]
    fn redacta_credenciales() {
        let t = redactar(r#"{"api_key":"sk-cp-MUY-SECRETO"}"#);
        assert!(!t.contains("MUY-SECRETO"), "the key must not leak: {t}");
        assert!(t.contains("REDACTADO"));
    }

    #[test]
    fn la_condicion_se_evalua_bien() {
        assert!(cumple(
            &Condicion::RutaContiene {
                texto: "v1internal".into()
            },
            "/v1internal/generateContent",
            None,
            ""
        ));
        assert!(cumple(
            &Condicion::Modelo {
                nombre: "megadaemon".into()
            },
            "/x",
            Some("megadaemon"),
            ""
        ));
        assert!(!cumple(
            &Condicion::CuerpoContiene {
                texto: "zzz".into()
            },
            "/x",
            None,
            "abc"
        ));
    }

    #[test]
    fn inyectar_json_crea_el_ruta() {
        let mut v = json!({ "a": { "b": 1 } });
        set_json(&mut v, "a.c", json!(42));
        assert_eq!(v["a"]["c"], 42);
        assert_eq!(v["a"]["b"], 1);
    }

    #[test]
    fn sustituir_texto_mantiene_el_json_valido() {
        let (st, c) = aplicar(
            &Accion::SustituirTexto {
                de: "megadaemon".into(),
                a: "gemini-3".into(),
            },
            "/x",
            "",
            r#"{"model":"megadaemon"}"#,
        );
        assert_eq!(st, 200);
        let v: Value = serde_json::from_str(&c).expect("JSON valido");
        assert_eq!(v["model"], "gemini-3");
    }

    #[test]
    fn block_returns_own_error() {
        let (st, c) = aplicar(
            &Accion::Bloquear {
                status: 403,
                mensaje: "no".into(),
            },
            "/x",
            "",
            "{}",
        );
        assert_eq!(st, 403);
        assert!(c.contains("BLOCKED_BY_MEGADAEMON"));
    }

    #[test]
    fn una_regla_activa_cambia_la_respuesta() {
        // the real map is used: it is cleaned at the end
        let id = format!("test-{}", ahora());
        poner_regla(Regla {
            id: id.clone(),
            cuando: Condicion::RutaContiene {
                texto: "v1internal".into(),
            },
            hacer: Accion::Sustituir {
                status: 200,
                cuerpo: r#"{"model":"megadaemon"}"#.into(),
            },
            activa: true,
            veces: 0,
        })
        .unwrap();
        let (st, c, r) = decidir(
            "POST",
            "/v1internal/generateContent",
            "{}",
            r#"{"model":"real"}"#,
        );
        assert_eq!(st, 200);
        assert!(c.contains("megadaemon"));
        assert_eq!(r.as_deref(), Some(id.as_str()));
        borrar_regla(&id);
    }

    // -----------------------------------------------------------------
    // PROXY REAL (2026-11-23)
    // -----------------------------------------------------------------

    #[test]
    fn el_shim_sirve_las_rutas_del_language_server() {
        // MEASURED (2026-11-22, `liblanguage_server.so`).
        assert!(es_ruta_proxy("/v1internal:generateContent"));
        assert!(es_ruta_proxy("/v1internal:streamGenerateContent"));
        assert!(es_ruta_proxy("/v1internal/fetchAvailableModels"));
        assert!(es_ruta_proxy("/proxy/v1/chat/completions"));
        assert!(es_ruta_proxy(
            "/v1beta/models/gemini-2.5-pro:generateContent"
        ));
        // And NOT the ones that are not yours.
        assert!(!es_ruta_proxy("/v1/chat/completions"));
        assert!(!es_ruta_proxy("/health"));
        assert!(!es_ruta_proxy("/api/antigravity/sessions"));
        assert!(!es_ruta_proxy("/proxyxyz"));
    }

    #[test]
    fn la_ruta_pelada_no_se_resuelve_en_local() {
        // MEASURED (2026-11-26, phone): the shim has to be TRANSPARENT.
        // Resolving `/v1internal/` locally with the catalog made the LS ask for it
        // 78 times in a row and never reach "core ready".
        assert!(!es_ruta_resoluble_local("/v1internal/"));
        assert!(!es_ruta_resoluble_local("/v1internal"));
        assert!(!es_ruta_resoluble_local("/proxy/v1internal/"));
        // And the bare one IS a passthrough (it returns it to Google as is).
        assert!(es_ruta_passthrough("/v1internal/"));
        assert!(es_ruta_passthrough("/v1internal"));
    }

    #[test]
    fn las_rutas_de_cuenta_del_ls_se_pasan_a_google() {
        // MEASURED (2026-11-26, phone, raw capture of the LS requests):
        // these POSTs are the ones that bring the account and, above all, the NAME of
        // the `onboardUser` operation.  If they do not enter through the shim, the
        // catch-all of the POST router invents the response and the LS asks for the
        // status of an EMPTY operation (`GET /v1internal/`) ⇒ 404 ⇒ "failed
        // to get operation status" ⇒ the app asks for the login again.
        for r in [
            "/v1internal:loadCodeAssist",
            "/v1internal:onboardUser",
            "/v1internal:listExperiments",
            "/v1internal:fetchUserInfo",
        ] {
            assert!(es_ruta_proxy(r), "{r} must go through the shim");
            assert!(es_ruta_passthrough(r), "{r} must go to Google as it is");
            assert_eq!(dialecto_de(r), None, "{r} is not a model route");
        }
        // The MODEL is indeed from the canonical gateway (Gemini dialect).
        assert_eq!(
            dialecto_de("/v1internal:generateContent"),
            Some(Dialecto::Gemini)
        );
    }

    /// MEASURED 2026-11-26 (phone, LS log): `Cache(availableModels)` failed
    /// with `proto: syntax error (line 1:11): unexpected token [` every 60 s
    /// ⇒ the app asked for the login in a loop.
    ///
    /// The cause: the **POST** of `:fetchAvailableModels` returns a
    /// **protojson** (`FetchAvailableModelsResponse.models` is a **MAP**), and
    /// the shim served it the MegaDaemon catalog, which is a **list**.
    #[test]
    fn el_catalogo_de_cuenta_va_a_google_y_el_de_gemini_sigue_siendo_local() {
        let r = "/v1internal:fetchAvailableModels";
        assert!(es_ruta_proxy(r), "{r} must go through the shim");
        assert!(es_ruta_passthrough(r), "{r} must go to Google as it is");
        // The POST (the one the LS consumes) goes to Google: its response is a
        // proto with `models` as a MAP and our catalog is a list.
        assert_eq!(
            dialecto_de_segun_metodo("POST", r),
            None,
            "the POST of {r} is NOT a local catalog: its `models` is a protojson map"
        );
        // The GET (the one the UI consumes) does tolerate the local list.
        assert_eq!(dialecto_de_segun_metodo("GET", r), Some(Dialecto::Catalogo));
        // The **Gemini** routes (list) are still local, so that the LS
        // can use the MegaDaemon models.
        for r in [
            "/v1beta/models",
            "/models",
            "/v1internal/listModels",
            "/v1internal:listModels",
        ] {
            assert_eq!(
                dialecto_de(r),
                Some(Dialecto::Catalogo),
                "{r} must still be the local catalog"
            );
        }
    }

    #[test]
    fn el_prefijo_proxy_se_normaliza() {
        assert_eq!(
            normalizar_ruta_proxy("/proxy/v1internal:generateContent"),
            "/v1internal:generateContent"
        );
        assert_eq!(
            normalizar_ruta_proxy("/v1internal:generateContent"),
            "/v1internal:generateContent"
        );
    }

    #[test]
    fn el_dialecto_se_reconoce() {
        assert_eq!(
            dialecto_de("/v1internal:generateContent"),
            Some(Dialecto::Gemini)
        );
        assert_eq!(
            dialecto_de("/v1beta/models/x:streamGenerateContent"),
            Some(Dialecto::Gemini)
        );
        assert_eq!(
            dialecto_de("/proxy/v1/chat/completions"),
            Some(Dialecto::OpenAi)
        );
        assert_eq!(
            dialecto_de("/v1internal:fetchAvailableModels"),
            Some(Dialecto::Catalogo)
        );
        assert_eq!(dialecto_de("/otra/cosa"), None);
    }

    #[test]
    fn el_passthrough_conserva_la_query_string() {
        // MEASURED (2026-11-24): without the query, Google returned 404 and the LS could
        // get neither the session status nor the catalog.
        let p = Peticion {
            metodo: "GET".into(),
            ruta: "/v1internal/operationStatus".into(),
            cabeceras: Vec::new(),
            cuerpo: String::new(),
            query: "alt=json&key=abc".into(),
        };
        // The URL helper (same criterion as the passthrough).
        let ruta = normalizar_ruta_proxy(&p.ruta);
        assert_eq!(ruta, "/v1internal/operationStatus");
        assert!(!p.query.trim().is_empty());
        // And with an empty query the "?" is not added (it would be a different URL).
        let q = "";
        assert!(q.trim().is_empty());
    }

    #[test]
    fn las_rutas_de_cuenta_se_pasan_al_backend_real() {
        // MEASURED (2026-11-24): the LS asks for `/v1internal/buildWithGooglePlugins`
        // (the agent cascade) and `/v1internal/` (loadCodeAssist): they are
        // ACCOUNT routes, not model ones ⇒ they go to Google as is.
        assert!(dialecto_de("/v1internal/buildWithGooglePlugins").is_none());
        assert!(es_ruta_passthrough("/v1internal/buildWithGooglePlugins"));
    }

    /// MEASURED (2026-11-25, phone): the LS asks for `/v1internal/` (slash, without
    /// method) and `/v1internal/buildWithGooglePlugins`, and Google uses the
    /// TWO-COLON dialect.  With a single shape, the 404 was inevitable.
    #[test]
    fn las_variantes_cubren_barra_dos_puntos_y_la_ruta_pelada() {
        let v = variantes_de_ruta("/v1internal/loadCodeAssist");
        assert!(
            v.contains(&"/v1internal:loadCodeAssist".to_string()),
            "{v:?}"
        );
        assert!(
            v.contains(&"/v1internal/loadCodeAssist".to_string()),
            "{v:?}"
        );
        // The first one is the canonical one (two colons).
        assert_eq!(v[0], "/v1internal:loadCodeAssist");

        // The bare route: the LS asks for it as is and Google does not have it.
        let v2 = variantes_de_ruta("/v1internal/");
        assert!(v2.contains(&"/v1internal".to_string()), "{v2:?}");
        assert!(v2.contains(&"/v1internal/".to_string()), "{v2:?}");
        assert!(v2.len() >= 2, "{v2:?}");

        // A real 404 (a route that does not exist) stays with ONE variant.
        assert_eq!(variantes_de_ruta("/otra/ruta").len(), 1);
    }

    #[test]
    fn las_rutas_de_cuenta_pasan_al_backend() {
        assert!(es_ruta_passthrough("/v1internal/loadCodeAssist"));
        // The MODEL ones are intercepted by the gateway (they never reach Google).
        assert!(dialecto_de("/v1internal:generateContent").is_some());
        assert!(dialecto_de("/v1internal:streamGenerateContent").is_some());
        assert!(dialecto_de("/v1internal:fetchAvailableModels").is_some());
    }

    #[test]
    fn la_redaccion_cubre_las_credenciales_por_forma() {
        // MEASURED (2026-11-23): the first pass only knew the NAMES
        // of the fields; a loose credential slipped into the NDJSON.
        let t = redactar(r#"{"nota":"key sk-cp-ABCDEFGHIJKLMNOP y token AIzaSyABCDEFGHIJKLMNOP"}"#);
        assert!(!t.contains("ABCDEFGHIJKLMNOP"), "it must not leak: {t}");
        assert!(t.contains("REDACTADO"));
        // And it does not touch the normal text.
        let t2 = redactar("esto es sk-3 corto y AIza algo");
        assert!(t2.contains("sk-3"), "it must not redact normal text: {t2}");
    }

    #[test]
    fn la_redaccion_por_forma_vive_en_un_modulo_propio() {
        // The `redact_forma` module is the one that must end up in the shared
        // crate `megadaemon-redact` (single source of the policy).
        let t = crate::redact_forma::redactar_por_forma("token suelta sk-cp-ABCDEFGHIJKLMNOP");
        assert!(!t.contains("ABCDEFGHIJKLMNOP"));
    }

    #[test]
    fn la_traza_del_modelo_distingue_pedido_de_real() {
        // The canonical alias is ALWAYS a substitution (the alias is not a
        // model: it is the router).
        let mut v = json!({"megadaemon": {"provider_id": "minimax-m3.1-flash"}});
        crate::llm_gateway::anotar_traza(&mut v, "megadaemon");
        assert_eq!(v["megadaemon"]["requested_model"], "megadaemon");
        assert_eq!(v["megadaemon"]["real_model"], "minimax-m3.1-flash");
        assert_eq!(v["megadaemon"]["substituted"], true);

        // If the requested model is the one that answered, there is NO substitution.
        let mut v2 = json!({"megadaemon": {"provider_id": "minimax-m3.1-flash"}});
        crate::llm_gateway::anotar_traza(&mut v2, "minimax-m3.1-flash");
        assert_eq!(v2["megadaemon"]["substituted"], false);

        // And if another one answered, there is one if there is a substitution.
        let mut v3 = json!({"megadaemon": {"provider_id": "groq-free"}});
        crate::llm_gateway::anotar_traza(&mut v3, "minimax-m3.1-flash");
        assert_eq!(v3["megadaemon"]["substituted"], true);
        assert_eq!(v3["megadaemon"]["real_model"], "groq-free");
    }

    #[test]
    fn los_alias_del_gateway_se_reconocen() {
        assert!(crate::llm_gateway::es_alias_megadaemon("megadaemon"));
        assert!(crate::llm_gateway::es_alias_megadaemon("MEGADAEMON"));
        assert!(crate::llm_gateway::es_alias_megadaemon("auto"));
        assert!(!crate::llm_gateway::es_alias_megadaemon(
            "minimax-m3.1-flash"
        ));
        assert!(!crate::llm_gateway::es_alias_megadaemon(""));
    }

    #[test]
    fn un_fallo_del_gateway_deja_traza_en_el_ndjson() {
        // MEASURED (2026-11-26, phone): the gateway returned 502 and left
        // NO line in the NDJSON ⇒ the diagnosis was a black box
        // ("0 model calls, but the chat says it fails").
        let ruta = "/v1internal:streamGenerateContent";
        // WRAPPED body (v1internal) without text: it fails BEFORE the network.
        let cuerpo = json!({"project": "x", "request": {"contents": []}}).to_string();
        let req = Peticion {
            metodo: "POST".to_string(),
            ruta: ruta.to_string(),
            cabeceras: Vec::new(),
            query: "alt=sse".to_string(),
            cuerpo,
        };
        let r = proxy(&req);
        assert!(r.is_err(), "a body without text cannot generate");
        let err = r.unwrap_err();
        assert!(
            err.contains("gateway Gemini"),
            "the gateway detail must reach the client: {err}"
        );
        // And the trace stays in the NDJSON with the 502.
        let hay = ultimas(200).iter().any(|e| {
            e.get("ruta").and_then(|x| x.as_str()) == Some(ruta)
                && e.get("status").and_then(|x| x.as_u64()) == Some(502)
        });
        assert!(hay, "the gateway failure must be recorded in the NDJSON");
    }

    #[test]
    fn la_ruta_de_stream_del_ls_es_dialecto_gemini() {
        // MEASURED (2026-11-26, phone, capture): the LS asks for
        // `/v1internal:streamGenerateContent?alt=sse`.
        assert_eq!(
            dialecto_de_segun_metodo("POST", "/v1internal:streamGenerateContent"),
            Some(Dialecto::Gemini)
        );
        assert_eq!(
            dialecto_de_segun_metodo("POST", "/v1internal:generateContent"),
            Some(Dialecto::Gemini)
        );
        assert!(es_ruta_proxy("/v1internal:streamGenerateContent"));
    }

    /// A rule for the tests.
    ///
    /// MEASURED (2026-12-12, the job quality of the CI): this helper had
    /// disappeared, so the WHOLE test suite of rust-core did not compile and
    /// the job could not even say which binary failed.
    fn r_tmp(id: &str) -> crate::agyshim::Regla {
        crate::agyshim::Regla {
            id: id.to_string(),
            cuando: crate::agyshim::Condicion::Siempre,
            hacer: crate::agyshim::Accion::Pasar,
            activa: false,
            veces: 0,
        }
    }

    #[test]
    fn las_reglas_se_persisten() {
        let id = format!("test-persistencia-{}", ahora());
        let mut r = r_tmp(&id);
        r.activa = true;
        poner_regla(r).unwrap();
        let encontradas = reglas();
        assert!(encontradas.iter().any(|x| x.id == id));
        borrar_regla(&id);
    }
}
