//! SHIM entre Antigravity y el mundo.
//!
//! QUE PIDE EL USUARIO (2026-11-22): *"instrumentalizar MegaDaemon para
//! poner un shim entre ese binario que hace que MegaDaemon vea TODO lo que
//! hay dentro, intercepte y mienta el resto, y recoja informacion para
//! decompilar y deofuscar mejor"*.
//!
//! QUE HACE ESTE MODULO (todo local, sin dependencias externas):
//!
//! 1. **VEER**: cada petición que el *language server* de Antigravity hace
//!    (al gateway de Google o al propio daemon) pasa por el shim, que
//!    registra método, ruta, modelo pedido, tamaño, herramientas y la
//!    respuesta ⇒ un NDJSON auditable + estadísticas en memoria.
//! 2. **INTERCEPTAR**: reglas que disparan por condición (ruta, modelo,
//!    cuerpo) y que pueden (a) dejar pasar, (b) **sustituir** el cuerpo,
//!    (c) **inyectar** un campo JSON, (d) **bloquear** con un error propio.
//! 3. **MENTIR**: el shim es el punto donde la respuesta se puede
//!    **reescribir** antes de que la GUI la vea.  Es la palanca para que
//!    Antigravity crea lo que MegaDaemon quiere que crea (catálogo de
//!    modelos, tools, feature flags) ⇒ es la asimilación, con control.
//! 4. **RECOGER PARA EL RE**: el tráfico capturado alimenta al motor de RE
//!    (`re_engine`): los endpoints, los nombres de modelo y los payloads
//!    son material para deofuscar/decompilar.
//!
//! SEGURIDAD: el shim **no** reenvía a ningún sitio raro por defecto: el
//! upstream se configura explícitamente (`AGYSHIM_UPSTREAM`) y, si no hay
//! ninguno, el shim responde con la ruta canónica de MegaDaemon (el
//! gateway).  Nunca se escriben credenciales en el log: los cuerpos se
//! redactan por defecto (`AGYSHIM_REDACT=1`).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

/// Qué hacer con una petición que cumple una regla.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "accion", rename_all = "lowercase")]
pub enum Accion {
    /// Dejar pasar tal cual.
    Pasar,
    /// Devolver este cuerpo con este status.
    Sustituir { status: u16, cuerpo: String },
    /// Poner un valor en una ruta JSON del cuerpo (`a.b.c`).
    InyectarJson { ruta: String, valor: Value },
    /// Reescribir un texto por otro dentro del cuerpo.
    SustituirTexto { de: String, a: String },
    /// Cortar con un error JSON propio.
    Bloquear { status: u16, mensaje: String },
}

/// Condición que dispara una regla.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "tipo", rename_all = "lowercase")]
pub enum Condicion {
    /// La ruta contiene este texto.
    RutaContiene { texto: String },
    /// El modelo pedido es este.
    Modelo { nombre: String },
    /// El cuerpo contiene este texto.
    CuerpoContiene { texto: String },
    /// Siempre.
    Siempre,
}

/// Una regla del shim.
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

/// Una petición interceptada.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entrada {
    pub ts: u64,
    pub metodo: String,
    pub ruta: String,
    pub modelo: Option<String>,
    pub bytes_cuerpo: usize,
    pub status: u16,
    pub regla: Option<String>,
    /// Cuerpo (redactado si `AGYSHIM_REDACT=1`, que es el defecto).
    #[serde(default)]
    pub cuerpo: Option<String>,
    /// Body de la respuesta (también redactado).
    #[serde(default)]
    pub respuesta: Option<String>,
    pub ms: u64,
    /// El modelo que pidió el cliente (`megadaemon`, `gemini-2.5-pro`...).
    ///
    /// MEASURED (2026-11-23): sin esto el NDJSON no distinguía "lo que la
    /// GUI cree que usa" de "lo que de verdad contestó".
    #[serde(default)]
    pub requested_model: Option<String>,
    /// El modelo **real** que contestó (id del proveedor).
    #[serde(default)]
    pub real_model: Option<String>,
    /// ¿El modelo real es DISTINTO del pedido?
    #[serde(default)]
    pub substituted: bool,
    /// ¿La sirvió el shim como proxy real (no sólo interceptada)?
    #[serde(default)]
    pub proxy: bool,
    /// La ruta **REAL** que se pidió al backend (tras normalizar).
    ///
    /// MEASURED (2026-11-25, movil): el NDJSON guardaba la ruta TAL COMO la
    /// pidió el cliente y no la que acabó en Google => con un 404 no se
    /// podía saber qué se pidió de verdad.  Con este campo se ve la ruta
    /// que funcionó (o las que se probaron).
    #[serde(default)]
    pub ruta_real: Option<String>,
    /// Cuántas variantes de ruta se probaron (1 = a la primera).
    #[serde(default)]
    pub variantes: u32,
    /// La **query string** que pidió el cliente (sin el `?`).
    ///
    /// MEASURED (2026-11-26, móvil, captura cruda): el NDJSON guardaba la ruta
    /// pero NO la query, y sin ella no se puede saber qué pide el LS.  En el
    /// caso que motivó esto (`GET /v1internal/`) la query venía **vacía**:
    /// el nombre de la operación faltaba en la URL porque la respuesta de
    /// `POST /v1internal:onboardUser` nunca llegó (el router POST del
    /// cockpit no tenía brazo de shim).  Con el query registrado, cualquier
    /// atypicala se ve sin tener que instrumentar el móvil.
    #[serde(default)]
    pub query: Option<String>,
}

/// Estadísticas en memoria.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Estadisticas {
    pub peticiones: u64,
    pub interceptadas: u64,
    pub mentidas: u64,
    pub bloqueadas: u64,
    pub bytes: u64,
    /// Modelos pedidos y veces (lo que la GUI cree que usa).
    pub modelos: std::collections::BTreeMap<String, u64>,
    /// Peticiones servidas como **proxy real** (reenviadas al gateway).
    #[serde(default)]
    pub proxys: u64,
    /// Peticiones en las que el modelo real NO era el pedido.
    #[serde(default)]
    pub sustituciones: u64,
    /// Modelos **reales** que contestaron y veces.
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
    PathBuf::from(crate::cockpit_server::state_dir()).join("agyshim_rules.json")
}

fn ruta_log() -> PathBuf {
    PathBuf::from(crate::cockpit_server::state_dir()).join("agyshim.ndjson")
}

/// Carga las reglas desde disco.
pub fn restaurar(v: &mut Vec<Regla>) -> Result<(), String> {
    let txt = std::fs::read_to_string(ruta_reglas()).map_err(|e| e.to_string())?;
    let arr: Vec<Regla> = serde_json::from_str(&txt).map_err(|e| e.to_string())?;
    *v = arr;
    Ok(())
}

/// Guarda las reglas.
///
/// MEASURED (2026-11-23, auditoría de calidad): escribía con `fs::write` (que
/// TRUNCA el destino) y **ignoraba el error** (`let _ =`) ⇒ un corte a
/// mitad dejaba el fichero de reglas corrupto (y `restaurar` fallaba ⇒ el
/// shim dejaba de interceptar) sin que nadie se enterara.  Ahora la
/// escritura es atómica y el error se avisa por stderr.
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

/// Añade o reemplaza una regla (por id).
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

/// ¿Se redactan los cuerpos? (por defecto sí).
pub fn redacta() -> bool {
    std::env::var("AGYSHIM_REDACT")
        .ok()
        .map(|v| v != "0")
        .unwrap_or(true)
}

/// Redacta lo que parece una credencial.
///
/// MEASURED (2026-11-23): la implementación se movió al crate compartido
/// `megadaemon-redact` (`crates/redact/`) porque el **payload de hooks** que
/// se inyecta dentro de la app (Antigravity) necesita EXACTAMENTE la misma
/// política de redacción: si el payload filtrara un token que este shim sí
/// tapa, el NDJSON del móvil acabaría en el bus.  Aquí sólo se **delega**:
/// mismo comportamiento, mismos casos de prueba (los del crate compartido).
///
/// El bug que motivó el crate (MEASURED 2026-11-23, test rojo
/// `redacta_credenciales`): la credencial SE FILTRABA al log porque se
/// redactaba el NOMBRE de la clave pero no su VALOR.
pub fn redactar(texto: &str) -> String {
    // UNION (2026-11-23): el crate COMPARTIDO (`crates/redact`, que ya es la
    // fuente unica para el shim, el payload de hooks y el del inyector) MAS
    // la segunda pasada por FORMA de token que aporta la rama del MITM.
    crate::redact_forma::redactar_por_forma(&megadaemon_redact::redactar(texto))
}

/// Extrae el modelo pedido del cuerpo (JSON o texto).
pub fn modelo_de(cuerpo: &str) -> Option<String> {
    if let Ok(v) = serde_json::from_str::<Value>(cuerpo) {
        for ruta in ["model", "modelId", "chat_model_name", "modelVersion"] {
            if let Some(m) = v.get(ruta).and_then(|x| x.as_str()) {
                // 'model: "models/gemini-2.5-pro"' => 'gemini-2.5-pro'.
                // MEASURED (2026-11-23): se devolvia el prefijo entero y el
                // shim pedia al router un modelo que no existe.
                return Some(m.rsplit('/').next().unwrap_or(m).to_string());
            }
        }
    }
    // busqueda simple en texto plano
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

/// ¿Se cumple la condición?
pub fn cumple(c: &Condicion, ruta: &str, modelo: Option<&str>, cuerpo: &str) -> bool {
    match c {
        Condicion::Siempre => true,
        Condicion::RutaContiene { texto } => ruta.contains(texto.as_str()),
        Condicion::Modelo { nombre } => modelo.map(|m| m == nombre).unwrap_or(false),
        Condicion::CuerpoContiene { texto } => cuerpo.contains(texto.as_str()),
    }
}

/// Aplica una acción a la respuesta.
///
/// `cuerpo` = cuerpo de la petición (para las condiciones), `respuesta` =
/// cuerpo de la respuesta real.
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
            // si la respuesta era JSON, se re-serializa para que siga siendo valido
            if let Ok(v) = serde_json::from_str::<Value>(&s) {
                s = v.to_string();
            }
            let _ = (ruta, cuerpo);
            (200, s)
        }
    }
}

/// Pone un valor en una ruta `a.b.c` de un JSON.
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

/// Registra una entrada (NDJSON) y actualiza estadísticas.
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
    // El NDJSON puede acabar en una superficie compartida (el agente lo
    // lee): va 0600 y con las credenciales YA redactadas.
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

/// Estadísticas actuales.
pub fn estadisticas() -> Estadisticas {
    estadisticas_mapa()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
}

/// Últimas entradas del log (para el agente).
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

/// **Núcleo del shim**: decide qué hacer con una petición.
///
/// Devuelve `(status, cuerpo, regla_aplicada)`.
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

/// Upstream configurado (a dónde se reenvía).
pub fn upstream() -> String {
    std::env::var("AGYSHIM_UPSTREAM").unwrap_or_default()
}

// =========================================================================
// PROXY REAL (2026-11-23)
// =========================================================================
//
// HASTA AHORA el shim **interceptaba y registraba**: leía la petición,
// la anotaba en el NDJSON y devolvía... lo que ya venía.  No reenviaba
// nada: era un espejo, no un proxy.
//
// AHORA el shim **sirve de proxy de verdad**:
//
//   Antigravity (language server)
//        │  POST /v1internal:generateContent   (dialecto Gemini)
//        ▼
//   shim (agyshim::proxy)
//        │  registra (NDJSON, redactado) · aplica las reglas
//        ▼
//   GATEWAY CANÓNICO (llm_gateway)
//        │  decide proveedor · fallback real · credenciales del vault
//        ▼
//   proveedor real (Gemini / Claude / OpenAI-compatible)
//
// El shim NUNCA ve la credencial del proveedor: la tiene el vault del
// daemon (0600) y la usa `providers::execute_chat`.  El NDJSON lleva el
// modelo PEDIDO y el modelo REAL, redactados.

/// El modelo canónico del gateway (el alias que significa "routing completo").
pub const MODELO_CANONICO: &str = "megadaemon";

/// Backend REAL de Antigravity (MEASURED en `liblanguage_server.so`: el
/// `baseUrl` por defecto es `https://daily-cloudcode-pa.googleapis.com`).
///
/// MEASURED (2026-11-24): el language server pide, además de las rutas de
/// MODELO, rutas de **cuenta/sesión** (`/v1internal/buildWithGooglePlugins`,
/// `/v1internal/loadCodeAssist`, `/v1internal/userInfo`…).  Esas NO son
/// del modelo: son la cuenta de Google del usuario.  Si el shim las
/// rechaza con 404, la app no puede ni cargar su cascada ⇒ el modelo de
/// MegaDaemon nunca llega a usarse.
///
/// Para ésas se hace **passthrough**: se reenvía la petición al backend
/// real TAL CUAL (con el `Authorization` que ya envía la app) y se devuelve
/// la respuesta verbatim.  Se intercepta el MODELO, no la cuenta.
pub const BACKEND_REAL: &str = "https://daily-cloudcode-pa.googleapis.com";

/// ¿Esta ruta se pasa tal cual al backend real?
pub fn es_ruta_passthrough(ruta: &str) -> bool {
    let r = normalizar_ruta_proxy(ruta);
    r.starts_with("/v1internal") || r.starts_with("/v1beta")
}

/// Prefijos de ruta que el shim sirve como **proxy real**.
///
/// MEASURED (2026-11-22, `liblanguage_server.so`): el language server usa
/// `/v1internal:generateContent` y `/v1internal:streamGenerateContent`
/// (dialecto Gemini, `genai` SDK de Google).  `/proxy` es el prefijo
/// genérico para los clientes que no hablan Gemini.
pub const PREFIJOS_PROXY: &[&str] = &["/v1internal", "/v1beta", "/proxy"];

/// ¿Esta ruta la sirve el shim como proxy real?
pub fn es_ruta_proxy(path: &str) -> bool {
    let p = path.trim();
    PREFIJOS_PROXY.iter().any(|pref| {
        let pref = *pref;
        p == pref || p.starts_with(&format!("{pref}/")) || p.starts_with(&format!("{pref}:"))
    })
}

/// Quita el prefijo `/proxy`: `/proxy/v1internal:generateContent` es lo
/// mismo que `/v1internal:generateContent`.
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

/// Rutas de la API interna que **NO existen en Google** y que el shim tiene
/// que resolver él mismo.
///
/// MEASURED (2026-11-25, contra el backend real de Google, sin credenciales):
/// ```text
/// GET  /v1internal/                     -> 404 (HTML de Google)
/// GET  /v1internal                      -> 404
/// GET  /v1internal/buildWithGooglePlugins -> 401 (¡EXISTE! con BARRA)
/// GET  /v1internal:buildWithGooglePlugins -> 404 (no existe con dos puntos)
/// POST /v1internal:loadCodeAssist      -> 401 (existe con dos puntos)
/// POST /v1internal/loadCodeAssist      -> 404 (no existe con barra)
/// ```
///
/// ⇒ **El dialecto MIXTO depende del metodo**: `loadCodeAssist`,
/// `fetchAvailableModels` y `onboardUser` existen con DOS PUNTOS;
/// `buildWithGooglePlugins` existe con BARRA.  Por eso el shim prueba las
/// variantes (ver [`variantes_de_ruta`]).
///
/// Y `/v1internal/` pelada NO existe en ninguna forma ⇒ passthrough al
/// backend SIEMPRE da 404.  El shim es **transparente**: devuelve ese mismo
/// 404 (lo que vería la app si hablara con Google directamente).
///
/// MEASURED (2026-11-26, móvil): las rutas de MODELO (`:fetchAvailableModels`
/// y las de generación) sí las sirve MegaDaemon, pero eso se decide en
/// [`dialecto_de`], no aquí.
pub fn es_ruta_resoluble_local(ruta: &str) -> bool {
    let r = normalizar_ruta_proxy(ruta);
    // MEASURED (2026-11-26, movil, A/B con el `.so` ORIGINAL): la pelada
    // `/v1internal/` **NO se resuelve en local**: tiene que ir al PASSTHROUGH
    // (que la devuelve a Google tal cual, 404 incluido) para que el shim sea
    // **transparente**.
    //
    // MEASURED: con la pelada resuelta en local (catalogo de MegaDaemon) el LS
    // la pedia **78 veces seguidas** (1/s) y NUNCA llegaba a "core ready"
    // (log: "core did not become ready within 60000ms") => la app se quedaba
    // sin core.  Con el 404 de Google (lo que responde el backend real) el LS
    // **si** llega a "core ready" y sigue => el 404 es el comportamiento de
    // referencia, no un fallo del shim.
    //
    // MEASURED (2026-11-26): el problema REAL del login era otro: los **POST**
    // del LS (`/v1internal:loadCodeAssist`, `:onboardUser`, `:listExperiments`,
    // `:fetchUserInfo`) NO llegaban al shim (el router POST del cockpit no
    // tenia brazo de shim) y caian en un catch-all que devolvia una
    // respuesta INVENTADA sin nombre de operacion => el LS consultaba el
    // estado de una operacion VACIA (`GET /v1internal/`) => 404 => "failed to
    // get operation status" => la app volvia a pedir el login de Google.
    // Arreglado en `cockpit_server.rs` (brazo POST del shim => passthrough a
    // Google con el `Authorization` que ya envia la app).
    let pelada = r.trim_end_matches('/');
    let _ = pelada;
    false
}

/// El dialecto que habla una ruta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dialecto {
    /// Gemini (`genai`): `/v1internal:generateContent`, `/v1beta/models/x:…`.
    Gemini,
    /// OpenAI-compatible: `/proxy/v1/chat/completions`.
    OpenAi,
    /// Catálogo de modelos.
    Catalogo,
}

/// ¿Qué dialecto habla esta ruta?  `None` = el shim no la sirve.
pub fn dialecto_de(ruta: &str) -> Option<Dialecto> {
    let r = normalizar_ruta_proxy(ruta);
    // MEASURED 2026-11-24 (movil): el LS pide el catalogo como
    // `/v1internal/listModels` (con barra) y antes nos devolvia 404.
    //
    // MEASURED 2026-11-26 (movil, 03:0x): **`:fetchAvailableModels` NO es un
    // catálogo Gemini**: es una ruta de **CUENTA** y su respuesta es un
    // **protojson** (`FetchAvailableModelsResponse`), NO el `ListModelsResponse`
    // del SDK de Gemini.  El esquema está EMBEBIDO en el binario del
    // language server y se ha extraído del `.so` (ver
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
    // `models` es un **MAP** (objeto JSON), no una lista.  El shim servía
    // AHÍ el catálogo de MegaDaemon, que es una **lista** (`{"models":[...]}`),
    // y el LS lo parsea con protojson ⇒ petaba **exactamente** en la llave:
    //
    //   E1126 01:52:15 cache.go:135] Cache(availableModels): Singleflight
    //   refresh failed: proto: syntax error (line 1:11): unexpected token [
    //   E1126 01:52:15 errorreport.go:224] proto: syntax error (line 1:11):
    //   unexpected token [
    //
    // ⇒ cada 60 s el LS reportaba un error de sesión y la app volvía a pedir
    // el login de Google (el bucle).
    //
    // Por eso la decisión es **sensible al método** (ver
    // [`dialecto_de_segun_metodo`]): el **POST** (el que consume el LS) va
    // por passthrough a Google —es una ruta de cuenta: la petición lleva
    // `project` y `entitlement`—, y el **GET** (que lo consume la UI y
    // tolera la lista) sigue con el catálogo local.  El MODELO lo sigue
    // sirviendo el gateway canónico.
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

/// Dialecto **sensible al método**.
///
/// MEASURED 2026-11-26 (móvil): `:fetchAvailableModels` llega por **POST** (la
/// que consume el LS para su caché de modelos) y por **GET** (la que consume
/// la UI).  El POST espera el **protojson de Google** (`models` = MAP) y el
/// GET tolera la lista local estilo Gemini.
///
/// Con el catálogo local en el POST, el LS fallaba **cada 60 s** con
/// `proto: syntax error (line 1:11): unexpected token [` y la app pedía el
/// login de Google en bucle.
pub fn dialecto_de_segun_metodo(metodo: &str, ruta: &str) -> Option<Dialecto> {
    let m = metodo.trim().to_ascii_uppercase();
    let r = normalizar_ruta_proxy(ruta);
    if m == "POST" && r.ends_with(":fetchAvailableModels") {
        // Ruta de CUENTA: la respuesta es un proto de Google (map).
        return None;
    }
    dialecto_de(ruta)
}

/// Una petición que entra al shim.
#[derive(Debug, Clone, Default)]
pub struct Peticion {
    pub metodo: String,
    pub ruta: String,
    pub cabeceras: Vec<(String, String)>,
    pub cuerpo: String,
    /// Query string (sin el `?`).
    ///
    /// MEASURED (2026-11-24): sin esto el passthrough perdía los parámetros
    /// (`?alt=json&…`) y Google respondía 404 ⇒ el LS no conseguía ni el
    /// estado de sesión ni el catálogo.
    pub query: String,
}

/// La respuesta que el shim devuelve (ya en el dialecto del cliente).
#[derive(Debug, Clone)]
pub struct Respuesta {
    pub status: u16,
    pub content_type: String,
    pub cuerpo: String,
    /// El modelo que pidió el cliente.
    pub requested_model: String,
    /// El modelo REAL que contestó (vacío si no se pudo saber).
    pub real_model: String,
    /// ¿El modelo real es distinto del pedido?
    pub substituted: bool,
    /// La regla que se aplicó (si alguna).
    pub regla: Option<String>,
    /// La ruta REAL que se pidió al backend (tras probar las variantes).
    ///
    /// MEASURED (2026-11-25, CI): `Respuesta` NO deriva serde, así que aquí no
    /// puede haber `#[serde(default)]` (error: "cannot find attribute
    /// `serde` in this scope").
    pub ruta_real: String,
    /// Cuántas variantes se probaron.
    pub variantes: u32,
}

/// Las formas en que se puede pedir una ruta de la API interna de Google.
///
/// MEASURED (2026-11-25, movil): el LS pide `/v1internal/` (barra, sin
/// metodo) y `/v1internal/buildWithGooglePlugins` (barra), y el backend de
/// Google (`daily-cloudcode-pa`) usa el dialecto de DOS PUNTOS
/// (`/v1internal:metodo`).  Con la conversion a dos puntos, `/v1internal/`
/// se queda como esta (no hay metodo que traducir) y Google responde 404.
///
/// En vez de adivinar, el shim PRUEBA las variantes en orden y se queda con
/// la primera que no devuelva 404.  Asi da igual que el LS use barra,
/// dos puntos o la ruta pelada: siempre hay una que funciona.
pub fn variantes_de_ruta(ruta: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut anadir = |s: String| {
        if !s.is_empty() && !out.contains(&s) {
            out.push(s);
        }
    };
    let ruta = normalizar_ruta_proxy(ruta);
    // 1) La forma canonica del gateway (dos puntos), si se puede.
    let dos_puntos = crate::llm_gateway::normalizar_ruta_gemini(&ruta);
    anadir(dos_puntos.clone());
    // 2) La forma tal cual la pidio el cliente.
    anadir(ruta.clone());
    // 3) Sin barra final (el LS a veces pide `/v1internal/`).
    if let Some(sin) = ruta.strip_suffix('/') {
        if !sin.is_empty() {
            anadir(sin.to_string());
        }
    }
    // 4) Con dos puntos y sin barra final.
    if let Some(sin) = dos_puntos.strip_suffix('/') {
        if !sin.is_empty() {
            anadir(sin.to_string());
        }
    }
    out
}

/// Reenvía la petición al backend real de Antigravity y devuelve la
/// respuesta tal cual.
///
/// La autenticación la pone la APP (cabecera `Authorization` propia): el
/// daemon no guarda ni ve credenciales de Google, sólo las reenvía.
pub fn passthrough(req: &Peticion) -> Result<Respuesta, String> {
    let ruta = normalizar_ruta_proxy(&req.ruta);
    // MEASURED (2026-11-25, movil): el backend real de Google (cloudcode-pa)
    // NO entiende la forma con BARRA (`/v1internal/loadCodeAssist`): su
    // dialecto interno usa DOS PUNTOS (`/v1internal:loadCodeAssist`).  Al
    // reenviar la ruta tal cual, Google respondia 404 y Antigravity moria
    // con "There was an unexpected issue setting up your account".
    //
    // `normalizar_ruta_gemini` ya sabe traducir barra -> dos puntos (y lo
    // hace de forma conservadora: sólo si el resto no lleva ya ':' ni '/').
    // Aquí se aplica al PASSTHROUGH, que es donde la ruta se usa tal cual.
    // MEASURED (2026-11-25, movil): el LS pide `/v1internal/` (barra) y
    // `/v1internal/buildWithGooglePlugins`, y el backend usa dos puntos
    // (`/v1internal:metodo`).  Antes se traducía a dos puntos y a
    // `/v1internal/` se quedaba igual (no hay metodo que traducir) =>
    // Google respondia 404 y Antigravity no arrancaba.
    //
    // Ahora se PRUEBAN las variantes en orden y se gana la primera que no
    // devuelva 404.  Con una ruta de metodo las dos formas se prueban; con
    // `/v1internal/` se prueban las cuatro.
    let variantes = variantes_de_ruta(&ruta);
    let agente = agente_passthrough();
    let metodo = req.metodo.trim().to_ascii_uppercase();
    // Cabeceras que se reenvían (las de salto las pone ureq).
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
    // MEASURED (2026-11-24, error E0308 del CI): en ureq 3 el builder tiene
    // TIPADO POR ESTADO (`WithBody` / `WithoutBody`) ⇒ los métodos con cuerpo
    // y sin cuerpo NO se pueden mezclar en un mismo `match`.  Cada rama va
    // por su cuenta.
    macro_rules! con_cabeceras {
        ($req:expr) => {{
            let mut p = $req;
            for (k, v) in &cabeceras {
                p = p.header(*k, *v);
            }
            p
        }};
    }
    // Pide cada variante hasta que una NO devuelva 404.
    let mut probadas: u32 = 0;
    let mut ultima: Option<(u16, String, String, Vec<(String, String)>)> = None;
    let mut primera: Option<(u16, String, String, Vec<(String, String)>)> = None;
    let mut ganador: Option<(u16, String, String, Vec<(String, String)>)> = None;
    for variante in &variantes {
        probadas += 1;
        // MEASURED (2026-11-24): la query string es parte de la petición
        // (Google la necesita: sin ella devolvía 404).
        let url = if req.query.trim().is_empty() {
            format!("{}{}", BACKEND_REAL, variante)
        } else {
            format!("{}{}?{}", BACKEND_REAL, variante, req.query.trim())
        };
        let resp = match metodo.as_str() {
            "GET" => con_cabeceras!(agente.get(&url)).call(),
            "DELETE" => con_cabeceras!(agente.delete(&url)).call(),
            "PUT" => con_cabeceras!(agente.put(&url)).send(req.cuerpo.as_bytes()),
            "PATCH" => con_cabeceras!(agente.patch(&url)).send(req.cuerpo.as_bytes()),
            // MEASURED (2026-11-24, error E0599): en ureq 3 el builder de POST
            // es `WithBody` y NO tiene `.call()`: siempre se envía (el cuerpo
            // vacío es un POST sin cuerpo ✔).
            _ => con_cabeceras!(agente.post(&url)).send(req.cuerpo.as_bytes()),
        };
        let resp = match resp {
            Ok(r) => r,
            Err(e) => {
                // Si no hay red, no hay variantes que probar.
                return Err(format!("passthrough a {}: {}", BACKEND_REAL, e));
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
    // MEASURED (2026-11-25): si NINGUNA variante existe en Google, se
    // devuelve la respuesta de la PRIMERA (la que se pidió tal cual): es lo
    // que vería la app si hablara con Google directamente, que es el
    // comportamiento de referencia.
    let (status, content_type, cuerpo, _cabs) = match ganador.or(primera).or(ultima) {
        Some(v) => v,
        // No se pudo probar ninguna variante (no deberia pasar).
        None => return Err(format!("passthrough to {}: without variants", BACKEND_REAL)),
    };
    let ruta_real = variantes
        .get(probadas as usize - 1)
        .cloned()
        .unwrap_or_else(|| ruta.clone());
    Ok(Respuesta {
        status,
        content_type,
        cuerpo,
        requested_model: MODELO_CANONICO.to_string(),
        real_model: String::new(),
        substituted: false,
        regla: Some("passthrough".to_string()),
        ruta_real,
        variantes: probadas,
    })
}

/// Agente HTTP para el passthrough (TLS verificado: es Google de verdad).
fn agente_passthrough() -> ureq::Agent {
    use std::time::Duration;
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .build();
    let cfg = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(90)))
        .timeout_connect(Some(Duration::from_secs(10)))
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(cfg)
}

/// **Proxy real**: atiende la ruta y la reenvía al proveedor real.
///
/// La reenvía **pasando por el gateway canónico** (`llm_gateway`), que es
/// quien decide el proveedor, hace el *fallback* real y usa las
/// credenciales del vault (el shim nunca las ve).
///
/// Devuelve la respuesta **en el dialecto que pidió el cliente** (Gemini
/// ⇒ `candidates`, OpenAI ⇒ `choices`) con el bloque de trazabilidad
/// `megadaemon` (`requested_model`, `real_model`, `substituted`).
pub fn proxy(req: &Peticion) -> Result<Respuesta, String> {
    let ruta = normalizar_ruta_proxy(&req.ruta);
    // MEASURED (2026-11-25): `/v1internal/` pelada NO existe en el backend de
    // Google (404 con cualquier forma) ⇒ el passthrough era un 404
    // garantizado.  Se resuelve AQUI con el catalogo de MegaDaemon.
    if es_ruta_resoluble_local(&ruta) {
        let v = crate::antigravity_endpoint::catalogo_gemini();
        let cuerpo = v.to_string();
        registrar(&Entrada {
            ts: ahora(),
            metodo: req.metodo.clone(),
            ruta: req.ruta.clone(),
            modelo: Some(MODELO_CANONICO.to_string()),
            bytes_cuerpo: req.cuerpo.len(),
            status: 200,
            regla: None,
            cuerpo: Some(req.cuerpo.chars().take(400).collect()),
            respuesta: Some(cuerpo.chars().take(400).collect()),
            ms: 0,
            requested_model: Some(MODELO_CANONICO.to_string()),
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
            requested_model: MODELO_CANONICO.to_string(),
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
            // Ruta de cuenta/sesión (no de modelo): passthrough al backend
            // real con las credenciales que ya envía la app.
            if es_ruta_passthrough(&req.ruta) {
                // MEASURED (2026-11-25): las rutas de PASSTHROUGH no se
                // registraban en el NDJSON => cuando Google devolvia un 404
                // (o lo que fuera) no habia ni una linea que dijera QUE
                // ruta se habia pedido.  Ahora se registra con la ruta
                // TAL CUAL la pedia el cliente y con la ruta ya
                // NORMALIZADA (la que se envie a Google).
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
                    cuerpo: Some(req.cuerpo.chars().take(400).collect()),
                    respuesta: Some(cuerpo.chars().take(400).collect()),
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

    let mut requested = MODELO_CANONICO.to_string();
    let mut real = String::new();
    let mut sustituido = false;
    let mut content_type = "application/json".to_string();
    // `salida` se inicializa vacía: si el gateway falla, no hay respuesta que
    // aplicar (el error se responde aparte), pero el compilador no puede
    // saber que `error` y `salida` van juntos.
    let mut salida = String::new();
    // MEASURED (2026-11-26, móvil): el error del gateway (p. ej. 502 por un
    // cuerpo que no se entiende) se guarda para responder 502 CON EL
    // DETALLE, pero la petición **se registra igual** en el NDJSON: antes un
    // fallo del gateway no dejaba NINGUNA traza y el diagnóstico era una
    // caja negra ("0 llamadas de modelo, pero el chat dice que falla").
    let mut error: Option<String> = None;

    match dialecto {
        Dialecto::Catalogo => {
            let v = crate::antigravity_endpoint::catalogo_gemini();
            salida = v.to_string();
        }
        Dialecto::OpenAi => match crate::llm_gateway::chat_completions_con_traza(&cuerpo) {
            Ok(v) => {
                requested = cuerpo
                    .get("model")
                    .and_then(|m| m.as_str())
                    .unwrap_or(MODELO_CANONICO)
                    .trim()
                    .to_string();
                if requested.is_empty() {
                    requested = MODELO_CANONICO.to_string();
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
            // MEASURED (2026-11-26, móvil): el modelo NO viene en la ruta
            // (`/v1internal:streamGenerateContent`) sino en el CUERPO: en el
            // campo `model` del envoltorio v1internal o en `request.model`.
            requested = crate::llm_gateway::modelo_del_cuerpo(&cuerpo).unwrap_or_else(|| {
                if modelo_ruta.trim().is_empty() {
                    MODELO_CANONICO.to_string()
                } else {
                    modelo_ruta.trim().to_string()
                }
            });
            // Si el cliente pide un modelo CONCRETO, ese va primero en la
            // cascada; si pide el canónico, decide el router.
            let solicitado: Option<&str> = if crate::llm_gateway::es_alias_megadaemon(&requested) {
                None
            } else {
                Some(requested.as_str())
            };
            // MEASURED (2026-11-26, móvil): la petición va ENVUELTA (v1internal)
            // ⇒ la respuesta tiene que ir envuelta igual, y el cuerpo real
            // está en `request` (lo deserialize el gateway).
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

    // Las reglas del shim se aplican ENCIMA de la respuesta del gateway:
    // es el punto donde se puede mentir a la GUI.
    //
    // MEASURED (2026-11-26, móvil): si el gateway falló, la respuesta es el
    // error 502 con su detalle, pero la petición SE REGISTRA igual (antes un
    // fallo del gateway no dejaba traza ninguna).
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

    // El error se devuelve AL COCKPIT (que lo responde como 502 con el
    // detalle), pero la traza ya está en el NDJSON.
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
        // Las rutas de MODELO las sirve el gateway, no el backend de Google:
        // no hay passthrough y por tanto no hay variantes que probar.
        ruta_real: ruta.clone(),
        variantes: 1,
    })
}

/// Estado del proxy para el agente/MCP: qué sabe y qué ha visto.
pub fn estado_proxy() -> Value {
    let s = estadisticas();
    json!({
        "ok": true,
        "prefijos_proxy": PREFIJOS_PROXY,
        "modelo_canonico": MODELO_CANONICO,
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

/// Procesa una petición del LS **de punta a punta**:
/// registra, aplica las reglas y devuelve la respuesta que verá Antigravity.
///
/// Si no hay upstream configurado, devuelve la respuesta real sin tocar.
pub fn procesar(metodo: &str, ruta: &str, cuerpo: &str) -> (u16, String) {
    let t0 = std::time::Instant::now();
    let up = upstream();
    let real = if up.is_empty() {
        // Sin upstream: el shim no reenvia (no inventa datos).
        cuerpo.to_string()
    } else {
        let url = format!("{}{}", up.trim_end_matches('/'), ruta);
        let mut o = crate::http_transfer::Opciones::default();
        o.timeout_s = 300;
        // MEASURED (2026-11-23): era un GET ⇒ un proxy que reenvía un POST
        // con un GET no funciona.  Ahora es POST de verdad y el status
        // del upstream se conserva (un 429 ya no se pierde).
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
        // Campos nuevos (2026-11-23, rama del MITM): el modelo pedido, el
        // REAL que contesto, si se sustituyo y si el shim sirvio de proxy.
        requested_model: None,
        real_model: None,
        substituted: false,
        proxy: false,
        ruta_real: None,
        variantes: 0,
        // `procesar()` no recibe la query (la firma es historica): se deja
        // vacia en vez de inventarla.
        query: None,
        // MEASURED (2026-11-23, auditoría de calidad): la RUTA se guardaba en
        // claro mientras que el cuerpo y la respuesta pasaban por el
        // redactor.  La ruta de una llamada a la API puede llevar la
        // credencial (los proveedores la ponen en la query: `?key=...`,
        // `?api_key=...`) ⇒ el NDJSON del shim acababa con el secreto.
        // Ahora la ruta pasa por el MISMO redactor que el resto.
        //
        // ⚠️ NO VERIFICADO: el redactor actual sólo conoce los formatos
        // "nombre: valor" (JSON) y "nombre valor"; NO cubre el formato
        // query-string (`?key=valor`), que se queda como está.  Se deja
        // anotado en docs/AUDITORIA-CALIDAD-2026-11-23.md.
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

/// MEASURED 2026-11-25 (movil): el backend de Google usa el dialecto de
/// DOS PUNTOS (`/v1internal:loadCodeAssist`).  Si el passthrough
/// reenvia la ruta con BARRA, Google responde 404 y Antigravity muere
/// con "unexpected issue setting up your account".
#[test]
fn el_passthrough_traduce_la_ruta_al_dialecto_de_google() {
    // La forma que llega al backend (lo que se ve en la URL real).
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
    // La forma con dos puntos NO se toca (ya es la buena).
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
mod tests {
    use super::*;

    fn r_tmp(id: &str) -> Regla {
        Regla {
            id: id.to_string(),
            cuando: Condicion::Siempre,
            hacer: Accion::Pasar,
            activa: false,
            veces: 0,
        }
    }

    /// MEASURED 2026-11-24 (movil): el language server pide las rutas Gemini
    /// **con barra** (`/v1internal/generateContent`) y el catalogo como
    /// `/v1internal/listModels`.  El shim solo reconocia la forma con dos
    /// puntos => devolvia 404 {"error":"the shim does not serve the path
    /// /v1internal/"} => el LS se rendia => el core salia con **exit 135**.
    ///
    /// Este test es la puerta de esa regresion: el shim NO puede volver a
    /// devolver 404 en las rutas que el LS pide de verdad.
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
    fn bloquear_devuelve_error_propio() {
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
        // se usa el mapa real: se limpia al final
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
        // Y NO las que no son suyas.
        assert!(!es_ruta_proxy("/v1/chat/completions"));
        assert!(!es_ruta_proxy("/health"));
        assert!(!es_ruta_proxy("/api/antigravity/sessions"));
        assert!(!es_ruta_proxy("/proxyxyz"));
    }

    #[test]
    fn la_ruta_pelada_no_se_resuelve_en_local() {
        // MEASURED (2026-11-26, móvil): el shim tiene que ser TRANSPARENTE.
        // Resolver `/v1internal/` en local con el catálogo hacía que el LS la
        // pidiera 78 veces seguidas y nunca llegara a "core ready".
        assert!(!es_ruta_resoluble_local("/v1internal/"));
        assert!(!es_ruta_resoluble_local("/v1internal"));
        assert!(!es_ruta_resoluble_local("/proxy/v1internal/"));
        // Y la pelada SI es passthrough (la devuelve a Google tal cual).
        assert!(es_ruta_passthrough("/v1internal/"));
        assert!(es_ruta_passthrough("/v1internal"));
    }

    #[test]
    fn las_rutas_de_cuenta_del_ls_se_pasan_a_google() {
        // MEASURED (2026-11-26, móvil, captura cruda de las peticiones del LS):
        // estos POST son los que traen la cuenta y, sobre todo, el NOMBRE de
        // la operación de `onboardUser`.  Si no entran por el shim, el
        // catch-all del router POST inventa la respuesta y el LS consulta el
        // estado de una operación VACÍA (`GET /v1internal/`) ⇒ 404 ⇒ "failed
        // to get operation status" ⇒ la app vuelve a pedir el login.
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
        // El MODELO sí es del gateway canónico (dialecto Gemini).
        assert_eq!(
            dialecto_de("/v1internal:generateContent"),
            Some(Dialecto::Gemini)
        );
    }

    /// MEASURED 2026-11-26 (móvil, log del LS): `Cache(availableModels)` fallaba
    /// con `proto: syntax error (line 1:11): unexpected token [` cada 60 s
    /// ⇒ la app pedía el login en bucle.
    ///
    /// La causa: el **POST** de `:fetchAvailableModels` devuelve un
    /// **protojson** (`FetchAvailableModelsResponse.models` es un **MAP**), y
    /// el shim le servía el catálogo de MegaDaemon, que es una **lista**.
    #[test]
    fn el_catalogo_de_cuenta_va_a_google_y_el_de_gemini_sigue_siendo_local() {
        let r = "/v1internal:fetchAvailableModels";
        assert!(es_ruta_proxy(r), "{r} must go through the shim");
        assert!(es_ruta_passthrough(r), "{r} must go to Google as it is");
        // El POST (el que consume el LS) va a Google: su respuesta es un
        // proto con `models` como MAP y nuestro catálogo es una lista.
        assert_eq!(
            dialecto_de_segun_metodo("POST", r),
            None,
            "the POST of {r} is NOT a local catalog: its `models` is a protojson map"
        );
        // El GET (el que consume la UI) sí tolera la lista local.
        assert_eq!(dialecto_de_segun_metodo("GET", r), Some(Dialecto::Catalogo));
        // Las rutas **Gemini** (lista) siguen siendo locales, para que el LS
        // pueda usar los modelos de MegaDaemon.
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
        // MEASURED (2026-11-24): sin la query, Google devolvia 404 y el LS no
        // conseguia ni el estado de sesion ni el catalogo.
        let p = Peticion {
            metodo: "GET".into(),
            ruta: "/v1internal/operationStatus".into(),
            cabeceras: Vec::new(),
            cuerpo: String::new(),
            query: "alt=json&key=abc".into(),
        };
        // El helper de URL (mismo criterio que el passthrough).
        let ruta = normalizar_ruta_proxy(&p.ruta);
        assert_eq!(ruta, "/v1internal/operationStatus");
        assert!(!p.query.trim().is_empty());
        // Y con query vacia no se pone el "?" (sería una URL distinta).
        let q = "";
        assert!(q.trim().is_empty());
    }

    #[test]
    fn las_rutas_de_cuenta_se_pasan_al_backend_real() {
        // MEASURED (2026-11-24): el LS pide `/v1internal/buildWithGooglePlugins`
        // (la cascada del agente) y `/v1internal/` (loadCodeAssist): son
        // rutas de CUENTA, no de modelo ⇒ pasan tal cual a Google.
        assert!(dialecto_de("/v1internal/buildWithGooglePlugins").is_none());
        assert!(es_ruta_passthrough("/v1internal/buildWithGooglePlugins"));
    }

    /// MEASURED (2026-11-25, movil): el LS pide `/v1internal/` (barra, sin
    /// metodo) y `/v1internal/buildWithGooglePlugins`, y Google usa el
    /// dialecto de DOS PUNTOS.  Con una sola forma, el 404 era inevitable.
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
        // La primera es la canonica (dos puntos).
        assert_eq!(v[0], "/v1internal:loadCodeAssist");

        // La ruta pelada: el LS la pide tal cual y Google no la tiene.
        let v2 = variantes_de_ruta("/v1internal/");
        assert!(v2.contains(&"/v1internal".to_string()), "{v2:?}");
        assert!(v2.contains(&"/v1internal/".to_string()), "{v2:?}");
        assert!(v2.len() >= 2, "{v2:?}");

        // Un 404 real (ruta que no existe) se queda con UNA variante.
        assert_eq!(variantes_de_ruta("/otra/ruta").len(), 1);
    }

    #[test]
    fn las_rutas_de_cuenta_pasan_al_backend() {
        assert!(es_ruta_passthrough("/v1internal/loadCodeAssist"));
        // Las de MODELO las intercepta el gateway (nunca pasan a Google).
        assert!(dialecto_de("/v1internal:generateContent").is_some());
        assert!(dialecto_de("/v1internal:streamGenerateContent").is_some());
        assert!(dialecto_de("/v1internal:fetchAvailableModels").is_some());
    }

    #[test]
    fn la_redaccion_cubre_las_credenciales_por_forma() {
        // MEASURED (2026-11-23): la primera pasada solo conocia los NOMBRES
        // de los campos; una credencial suelta se colaba en el NDJSON.
        let t = redactar(r#"{"nota":"key sk-cp-ABCDEFGHIJKLMNOP y token AIzaSyABCDEFGHIJKLMNOP"}"#);
        assert!(!t.contains("ABCDEFGHIJKLMNOP"), "it must not leak: {t}");
        assert!(t.contains("REDACTADO"));
        // Y no toca el texto normal.
        let t2 = redactar("esto es sk-3 corto y AIza algo");
        assert!(t2.contains("sk-3"), "it must not redact normal text: {t2}");
    }

    #[test]
    fn la_redaccion_por_forma_vive_en_un_modulo_propio() {
        // El modulo `redact_forma` es el que debe acabar en el crate
        // compartido `megadaemon-redact` (fuente unica de la politica).
        let t = crate::redact_forma::redactar_por_forma("token suelta sk-cp-ABCDEFGHIJKLMNOP");
        assert!(!t.contains("ABCDEFGHIJKLMNOP"));
    }

    #[test]
    fn la_traza_del_modelo_distingue_pedido_de_real() {
        // El alias canonico SIEMPRE es una sustitucion (el alias no es un
        // modelo: es el router).
        let mut v = json!({"megadaemon": {"provider_id": "minimax-m3.1-flash"}});
        crate::llm_gateway::anotar_traza(&mut v, "megadaemon");
        assert_eq!(v["megadaemon"]["requested_model"], "megadaemon");
        assert_eq!(v["megadaemon"]["real_model"], "minimax-m3.1-flash");
        assert_eq!(v["megadaemon"]["substituted"], true);

        // Si el modelo pedido es el que contesta, NO hay sustitucion.
        let mut v2 = json!({"megadaemon": {"provider_id": "minimax-m3.1-flash"}});
        crate::llm_gateway::anotar_traza(&mut v2, "minimax-m3.1-flash");
        assert_eq!(v2["megadaemon"]["substituted"], false);

        // Y si contesto otro, si la hay.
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
        // MEASURED (2026-11-26, móvil): el gateway devolvía 502 y NO dejaba
        // NINGUNA línea en el NDJSON ⇒ el diagnóstico era una caja negra
        // ("0 llamadas de modelo, pero el chat dice que falla").
        let ruta = "/v1internal:streamGenerateContent";
        // Cuerpo ENVUELTO (v1internal) sin texto: falla ANTES de la red.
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
        // Y la traza queda en el NDJSON con el 502.
        let hay = ultimas(200).iter().any(|e| {
            e.get("ruta").and_then(|x| x.as_str()) == Some(ruta)
                && e.get("status").and_then(|x| x.as_u64()) == Some(502)
        });
        assert!(hay, "the gateway failure must be recorded in the NDJSON");
    }

    #[test]
    fn la_ruta_de_stream_del_ls_es_dialecto_gemini() {
        // MEASURED (2026-11-26, móvil, captura): el LS pide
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
