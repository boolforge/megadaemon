//! Guard de cuotas: saber cuánto queda, avisar ANTES de que se corte y
//! **parar de forma elegante** (nunca cortar el flujo a mitad).
//!
//! PROBLEMA REAL (2026-11-22): los agentes de la flota se quedaron **sin
//! cuota a mitad de un bloque de trabajo** y perdieron todo lo que no
//! estaba commiteado (varios cientos de líneas).  Este módulo evita que
//! vuelva a pasar:
//!
//! 1. **Observa**: registra el uso real (tokens) y parsea los errores de
//!    cuota que devuelve el proveedor (429, "quota exceeded", "resets at",
//!    "retry after", 402 sin créditos).
//! 2. **Avisa**: cuando el consumo pasa del umbral de aviso, el estado
//!    viaja **dentro de la respuesta del chat** (campo `quota`) ⇒ el
//!    agente lo sabe **sin gastar un solo token extra** en una llamada
//!    aparte.  Hay además un snapshot muy compacto para quien lo pida.
//! 3. **Ahorra**: en modo "ahorro" el daemon prioriza lo local (SEERE) y
//!    deja de gastar cuota en tareas nuevas.
//! 4. **Pausa con elegantía**: en modo "pausa" **no** se corta el trabajo
//!    en curso: se deja terminar el paso actual, la tarea se marca
//!    `resume_after = reset_at` y se reanuda sola cuando la cuota vuelve.
//!
//! Umbrales (configurables por entorno):
//!   `MD_QUOTA_AVISO=80` `MD_QUOTA_AHORRO=90` `MD_QUOTA_PAUSA=98`

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

/// Nivel de la cuota de un proveedor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Nivel {
    /// Todo bien.
    Normal,
    /// Cerca del límite: avisar al agente.
    Aviso,
    /// Muy cerca: no gastar en tareas nuevas.
    Ahorro,
    /// Cortada: pausar con elegancia y esperar al reset.
    Pausa,
}

impl Nivel {
    pub fn as_str(self) -> &'static str {
        match self {
            Nivel::Normal => "normal",
            Nivel::Aviso => "aviso",
            Nivel::Ahorro => "ahorro",
            Nivel::Pausa => "pausa",
        }
    }
    pub fn from_str(s: &str) -> Nivel {
        match s {
            "aviso" => Nivel::Aviso,
            "ahorro" => Nivel::Ahorro,
            "pausa" => Nivel::Pausa,
            _ => Nivel::Normal,
        }
    }
}

/// Una ventana de cuota (5 h, semanal, diaria...).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ventana {
    /// Nombre de la ventana ("5h", "semanal").
    pub nombre: String,
    /// Porcentaje consumido (0..=100).
    pub pct_usado: f64,
    /// Epoch del reset (si el proveedor lo dice).
    #[serde(default)]
    pub reset_at: Option<u64>,
    /// De dónde sale el dato: "error429", "probe", "estimado", "config".
    #[serde(default = "fuente_por_defecto")]
    pub fuente: String,
}

fn fuente_por_defecto() -> String {
    "config".to_string()
}

/// Estado de la cuota de un proveedor.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Estado {
    pub provider: String,
    pub nivel: Nivel,
    pub ventanas: Vec<Ventana>,
    /// Detalle legible (por qué se pause, cuándo vuelve...).
    #[serde(default)]
    pub detalle: Option<String>,
    #[serde(default)]
    pub actualizado_at: u64,
}

/// Error de cuota detectado en la respuesta del proveedor.
#[derive(Debug, Clone)]
pub struct ErrorCuota {
    /// Texto normalizado para el agente.
    pub motivo: String,
    /// Epoch del reset, si lo dice el proveedor.
    pub reset_at: Option<u64>,
    /// Segundos que dice esperar el proveedor.
    pub retry_after: Option<u64>,
    /// MEASURED (2026-12-03, mobile): this is a RATE LIMIT, not an
    /// exhausted quota.  A 429 of "API rate limit exceeded" does not mean
    /// the credit ran out: it means the per-minute limit was crossed.
    pub es_tasa: bool,
}

fn ahora() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn umbral(nombre: &str, defecto: f64) -> f64 {
    std::env::var(nombre)
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(defecto)
}

/// Threshold of an environment variable, but only when it is set.
fn umbral_env(nombre: &str) -> Option<f64> {
    std::env::var(nombre)
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
}

/// Warning threshold, as the percentage of the quota CONSUMED.
///
/// MEASURED (2026-12-04): this threshold was the environment variable
/// MD_QUOTA_AVISO with a hardcoded 80, so the knob `cuota.umbral_aviso_pct`
/// was an orphan.  Now the knob is the canonical source: it counts the
/// quota REMAINING (the config validation asks for a saving threshold LOWER
/// than the warning one, so it cannot be a percentage consumed), hence the
/// consumed threshold is 100 - remaining.  The environment variable still
/// wins (that is how a deployed instance moves it without touching the
/// file).
pub fn umbral_aviso() -> f64 {
    if let Some(v) = umbral_env("MD_QUOTA_AVISO") {
        return v;
    }
    let restante = crate::effective_config::u64_de("cuota.umbral_aviso_pct", 20) as f64;
    (100.0 - restante).clamp(0.0, 100.0)
}
/// Saving threshold, as the percentage of the quota CONSUMED.
///
/// MEASURED (2026-12-04): same story as [`umbral_aviso`]: the knob
/// `cuota.umbral_ahorro_pct` counts the quota REMAINING (factory value 10,
/// the measured 90 % consumed) and the environment variable MD_QUOTA_AHORRO
/// still wins.
pub fn umbral_ahorro() -> f64 {
    if let Some(v) = umbral_env("MD_QUOTA_AHORRO") {
        return v;
    }
    let restante = crate::effective_config::u64_de("cuota.umbral_ahorro_pct", 10) as f64;
    (100.0 - restante).clamp(0.0, 100.0)
}
/// Umbral de pausa (%).
///
/// MEASURED (2026-12-04): the threshold was the environment variable
/// MD_QUOTA_PAUSA with a hardcoded 98, so it could not be moved from the
/// configuration.  Now the knob `cuota.umbral_pausa_pct` is the default and
/// the environment variable still wins.
pub fn umbral_pausa() -> f64 {
    umbral(
        "MD_QUOTA_PAUSA",
        crate::effective_config::f64_de("cuota.umbral_pausa_pct", 98.0),
    )
}

/// Default wait for a RATE LIMIT (429 per minute or per hour).
///
/// MEASURED (2026-12-03, mobile): a 429 of "rate limit" carrying the
/// monthly reset date left the provider out for 28 days.  A per-minute
/// limit clears in minutes: 15 by default (MD_QUOTA_COOLDOWN_TASA).
pub fn cooldown_tasa() -> u64 {
    umbral(
        "MD_QUOTA_COOLDOWN_TASA",
        crate::effective_config::f64_de("cuota.cooldown_tasa_s", 900.0),
    ) as u64
}

/// The percent used recorded in the window of a quota error.
///
/// MEASURED (2026-12-04): the percent was the constant 100 (the quota is
/// burned).  Now the knob `cuota.error_pct` decides it.
pub fn error_pct() -> f64 {
    crate::effective_config::f64_de("cuota.error_pct", 100.0)
}

/// Nivel correspondiente a un porcentaje consumido.
pub fn nivel_para(pct: f64) -> Nivel {
    if pct >= umbral_pausa() {
        Nivel::Pausa
    } else if pct >= umbral_ahorro() {
        Nivel::Ahorro
    } else if pct >= umbral_aviso() {
        Nivel::Aviso
    } else {
        Nivel::Normal
    }
}

type Mapa = BTreeMap<String, Estado>;

fn mapa() -> &'static Mutex<Mapa> {
    static M: OnceLock<Mutex<Mapa>> = OnceLock::new();
    M.get_or_init(|| {
        let mut m = Mapa::new();
        let _ = restaurar_en(&mut m);
        Mutex::new(m)
    })
}

fn ruta_estado() -> String {
    format!("{}/quota.json", crate::cockpit_server::state_dir())
}

fn restaurar_en(m: &mut Mapa) -> Result<(), String> {
    let txt = std::fs::read_to_string(ruta_estado()).map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&txt).map_err(|e| e.to_string())?;
    if let Some(obj) = v.as_object() {
        for (k, val) in obj {
            if let Ok(e) = serde_json::from_value::<Estado>(val.clone()) {
                m.insert(k.clone(), e);
            }
        }
    }
    Ok(())
}

/// Guarda el estado en disco (para que sobreviva a un reinicio).
pub fn persistir() {
    let m = mapa().lock().unwrap_or_else(|p| p.into_inner());
    let v = serde_json::to_value(&*m).unwrap_or_else(|_| json!({}));
    drop(m);
    let _ = std::fs::create_dir_all(crate::cockpit_server::state_dir());
    // Escritura ATÓMICA (MEASURED 2026-11-23, auditoría de calidad): con
    // `fs::write` el fichero de cuota se TRUNCABA antes de escribir ⇒ un
    // corte a mitad dejaba un JSON corrupto y `restaurar_en` lo descartaba
    // en silencio (el daemon se olvidaba de la cuota del proveedor y
    // gastaba como si no tuviera límite).
    let ruta = ruta_estado();
    let datos = serde_json::to_string_pretty(&v).unwrap_or_default();
    if let Err(e) =
        crate::util_fs::write_atomic(std::path::Path::new(&ruta), datos.as_bytes(), 0o600)
    {
        eprintln!("[quota_guard] no se pudo guardar el estado de cuota en {ruta}: {e}");
    }
}

/// Extrae el código HTTP de un mensaje de error del proveedor.
///
/// El error de `call_openai_http` tiene la forma "HTTP 429: ...".
///
/// v16: busca en TODAS las posiciones (antes se quedaba con la primera
/// "HTTP " y, si detrás no había un número, devolvía `None` ⇒ un
/// "HTTP transport error: http status: 429" se tragaba el status).
pub fn status_de_error(msg: &str) -> Option<u16> {
    let mut desde = 0usize;
    while let Some(i) = msg[desde..].find("HTTP ") {
        let ini = desde + i + 5;
        let resto = &msg[ini..];
        let fin = resto
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(resto.len());
        if let Ok(n) = resto[..fin].trim().parse::<u16>() {
            return Some(n);
        }
        desde = ini;
        if desde >= msg.len() {
            break;
        }
    }
    None
}

/// Detecta un error de cuota en el cuerpo de la respuesta de un proveedor.
///
/// Reconoce los mensajes reales que devuelven los proveedores:
/// * HTTP 429 con "rate limit" o "quota exceeded";
/// * "You have exceeded your quota" / "insufficient credits" / 402;
/// * "resets at 5pm" / "resets at 1795130605";
/// * "retry after 42".
pub fn parsear_error_cuota(cuerpo: &str) -> Option<ErrorCuota> {
    let t = cuerpo.to_ascii_lowercase();
    let es_cuota = t.contains("quota")
        || t.contains("rate limit")
        || t.contains("rate_limit")
        || t.contains("too many requests")
        || t.contains("insufficient credit")
        || t.contains("insufficient balance")
        || t.contains("exceeded your")
        || t.contains("billing")
        || t.contains("resource_exhausted");
    if !es_cuota {
        return None;
    }
    let mut reset_at = None;
    // "resets at <epoch>" o "reset at <epoch>"
    for marca in ["resets at ", "reset at ", "resets_in ", "resets in "] {
        if let Some(i) = t.find(marca) {
            let resto = &t[i + marca.len()..];
            let fin = resto
                .find(|c: char| !c.is_ascii_digit() && c != ':' && c != ' ' && c != '.')
                .unwrap_or(resto.len());
            let frag = resto[..fin].trim();
            // v16 (DEFECTO-12): "resets at 1795130605." (CON punto final,
            // que es como lo escribe casi todo el mundo) NO se detectaba:
            // el '.' se colaba en el número, el parseo fallaba y el
            // proveedor no se pausaba con su hora de reset.
            let frag = frag.trim_end_matches('.').trim();
            if let Ok(epoch) = frag.parse::<u64>() {
                if epoch > 1_000_000_000 {
                    reset_at = Some(epoch);
                }
            } else if frag.contains(':') {
                // "5pm" / "17:30" => hoy o mañana a esa hora local.
                if let Some(h) = frag.split(':').next().and_then(|h| h.parse::<u64>().ok()) {
                    let hoy = ahora() / 86_400 * 86_400;
                    let cand = hoy + h * 3_600;
                    reset_at = Some(if cand > ahora() { cand } else { cand + 86_400 });
                }
            }
            break;
        }
    }
    // MEASURED (2026-11-28): el parseo del `retry_after` **no** es una copia:
    // vive en `provider_retry` (fuente única) y lo usan tanto la pausa por
    // cuota como el error que viaja por la cascada (patrón 5).
    let retry_after = crate::provider_retry::parse_retry_after_text(cuerpo);
    let motivo = cuerpo
        .lines()
        .find(|l| {
            let l = l.to_ascii_lowercase();
            l.contains("quota") || l.contains("rate limit") || l.contains("credit")
        })
        .unwrap_or("cuota agotada")
        .trim()
        .chars()
        .take(crate::effective_config::u64_de("cuota.detalle_max_chars", 160) as usize)
        .collect::<String>();
    // MEASURED (2026-12-03, mobile): the 429 of OVHcloud ("API rate limit
    // exceeded") carried the MONTHLY reset date ("resets at 2027-01-01")
    // => the only free provider that worked stayed paused for 693 h
    // (28 days) and the engine was left with no cloud.  A PER-MINUTE
    // limit is not an exhausted quota: it is a cooldown.
    let es_tasa =
        (t.contains("rate limit") || t.contains("rate_limit") || t.contains("too many requests"))
            && !(t.contains("quota")
                || t.contains("insufficient credit")
                || t.contains("insufficient balance")
                || t.contains("exceeded your")
                || t.contains("billing")
                || t.contains("resource_exhausted")
                || t.contains("usage limit")
                || t.contains("daily limit")
                || t.contains("monthly limit"));
    Some(ErrorCuota {
        motivo,
        reset_at,
        retry_after,
        es_tasa,
    })
}

/// Registra un error de cuota y pone al proveedor en pausa hasta el reset.
///
/// `status` es el código HTTP (429, 402, 403...).
pub fn registrar_error_cuota(provider: &str, status: u16, cuerpo: &str) -> Option<ErrorCuota> {
    registrar_error_cuota_con_retry_after(provider, status, cuerpo, None)
}

/// Como [`registrar_error_cuota`], pero con el `retry_after` **estructurado**
/// (el que dice el proveedor en la cabecera `Retry-After`).
///
/// MEASURED (2026-11-28): el `retry_after` de la **cabecera** es más fiable
/// que el del texto del cuerpo (el cuerpo es texto libre y muchas veces no
/// lo trae) ⇒ si viene estructurado, MANDA.  Antes se perdía: la pausa se
/// caía al cooldown a ciegas en vez de esperar lo que pidió el proveedor.
pub fn registrar_error_cuota_con_retry_after(
    provider: &str,
    status: u16,
    cuerpo: &str,
    retry_after: Option<u64>,
) -> Option<ErrorCuota> {
    let e = parsear_error_cuota(cuerpo)?;
    // La cabecera manda sobre el texto del cuerpo.
    let retry_after = retry_after.or(e.retry_after);
    // A RATE LIMIT is a short cooldown with its OWN window ("tasa"): the
    // quota window ("cupo") is not touched => the account is not burned and
    // the provider comes back in minutes, not in a month.
    let (nombre_ventana, pct, reset_at) = if e.es_tasa {
        // A RATE LIMIT waits for what the provider asked for (the header
        // §retry_after§), but NEVER for the monthly date: that was the
        // 693 h bug (the only free provider paused until 2027-01-01).
        let ahora = ahora();
        let espera = retry_after
            .map(|s| s.min(cooldown_tasa()))
            .unwrap_or(cooldown_tasa());
        let tope = ahora + espera;
        // An explicit reset that is SOON is respected; a far one is not.
        let reset = match e.reset_at {
            Some(r) if r <= tope => Some(r),
            _ => Some(tope),
        };
        ("tasa".to_string(), error_pct(), reset)
    } else {
        let r = e.reset_at.or_else(|| retry_after.map(|s| ahora() + s));
        (
            "cupo".to_string(),
            if status == 429 {
                error_pct()
            } else {
                umbral_pausa()
            },
            r,
        )
    };
    let ventana = Ventana {
        nombre: nombre_ventana.clone(),
        pct_usado: pct,
        reset_at,
        fuente: format!("error{status}"),
    };
    let mut m = mapa().lock().unwrap_or_else(|p| p.into_inner());
    let e2 = m.entry(provider.to_string()).or_insert_with(|| Estado {
        provider: provider.to_string(),
        nivel: Nivel::Normal,
        ventanas: Vec::new(),
        detalle: None,
        actualizado_at: 0,
    });
    e2.ventanas.retain(|v| v.nombre != nombre_ventana);
    e2.ventanas.push(ventana);
    e2.nivel = peor_nivel(&e2.ventanas);
    // MEASURED (2026-11-28, móvil): el detalle decía "vuelve 1795820506" (un
    // epoch crudo, ilegible).  Ahora dice "vuelve en 15 min" y el estado
    // guardado conserva el `reset_at` exacto (en `ventanas`).
    e2.detalle = Some(format!(
        "{} (HTTP {status}){}",
        e.motivo,
        match reset_at {
            Some(r) => format!("; vuelve en {}", texto_restante(r.saturating_sub(ahora()))),
            None => String::new(),
        }
    ));
    e2.actualizado_at = ahora();
    drop(m);
    persistir();
    Some(e)
}

fn peor_nivel(ventanas: &[Ventana]) -> Nivel {
    let mut n = Nivel::Normal;
    for v in ventanas {
        let l = nivel_para(v.pct_usado);
        if l > n {
            n = l;
        }
    }
    n
}

/// Registra el uso real (tokens) como porcentaje de un límite conocido.
///
/// Si el límite no se conoce, el dato se guarda igualmente como
/// "estimado" y no cambia el nivel (no se inventa un porcentaje).
pub fn registrar_uso(provider: &str, tokens: u64, limite: Option<u64>) {
    let mut m = mapa().lock().unwrap_or_else(|p| p.into_inner());
    let e = m.entry(provider.to_string()).or_insert_with(|| Estado {
        provider: provider.to_string(),
        nivel: Nivel::Normal,
        ventanas: Vec::new(),
        detalle: None,
        actualizado_at: 0,
    });
    match limite {
        Some(l) if l > 0 => {
            let pct = (tokens as f64 / l as f64 * 100.0).min(100.0);
            e.ventanas.retain(|v| v.nombre != "uso");
            e.ventanas.push(Ventana {
                nombre: "uso".to_string(),
                pct_usado: pct,
                reset_at: None,
                fuente: "estimado".to_string(),
            });
        }
        Some(_) => {}
        None => {
            e.ventanas.retain(|v| v.nombre != "tokens");
            e.ventanas.push(Ventana {
                nombre: "tokens".to_string(),
                pct_usado: 0.0,
                reset_at: None,
                fuente: "tokens".to_string(),
            });
        }
    }
    e.nivel = peor_nivel(&e.ventanas);
    e.actualizado_at = ahora();
    // MEASURED (2026-11-23, auditoría de calidad): esta función NO persistía
    // ⇒ el uso real que se observa (tokens gastados) se quedaba en
    // memoria y se perdía en cada reinicio del daemon.  Como el resto de
    // las funciones del módulo (`registrar_error_cuota`,
    // `establecer_ventanas`), ahora guarda el estado en disco: el guard de
    // cuota está para AVISAR ANTES de que se corte, y sin persistir no
    // sabe cuánto se ha gastado tras un reinicio.
    //
    // OJO: hay que soltar el lock ANTES de persistir (`persistir` vuelve a
    // cogerlo: un `std::sync::Mutex` no es reentrante).
    drop(m);
    persistir();
}

/// Fija las ventanas de cuota de un proveedor (sonda explícita o config).
pub fn establecer_ventanas(provider: &str, ventanas: Vec<Ventana>) {
    let mut m = mapa().lock().unwrap_or_else(|p| p.into_inner());
    let nivel = peor_nivel(&ventanas);
    m.insert(
        provider.to_string(),
        Estado {
            provider: provider.to_string(),
            nivel,
            ventanas,
            detalle: None,
            actualizado_at: ahora(),
        },
    );
    drop(m);
    persistir();
}

/// Estado de un proveedor (o de todos, si `provider` es `None`).
pub fn estado(provider: Option<&str>) -> Vec<Estado> {
    let m = mapa().lock().unwrap_or_else(|p| p.into_inner());
    match provider {
        Some(p) => m.get(p).cloned().map(|e| vec![e]).unwrap_or_default(),
        None => m.values().cloned().collect(),
    }
}

/// El peor nivel entre todos los proveedores.
pub fn nivel_global() -> Nivel {
    let m = mapa().lock().unwrap_or_else(|p| p.into_inner());
    m.values().map(|e| e.nivel).max().unwrap_or(Nivel::Normal)
}

/// Whether the daemon has to stop taking NEW work because of the quota.
///
/// MEASURED (2026-12-04): the knob `cuota.pausar_en_ahorro` was documented
/// but nobody read it: only the PAUSED level stopped the work.  With the
/// knob on (its factory value is true) the SAVING level stops it too: at
/// 90 % of the quota burned, starting a new task spends the last tokens.
/// With the knob off, only the paused level stops the work.
pub fn pausa_por_cuota() -> bool {
    let nivel = nivel_global();
    if nivel >= Nivel::Pausa {
        return true;
    }
    nivel >= Nivel::Ahorro && crate::effective_config::bool_de("cuota.pausar_en_ahorro", true)
}

/// Espera por defecto cuando el proveedor dice 429 pero **no** dice cuándo
/// vuelve (típico en los proveedores gratis: la cuota diaria se agota y
/// sólo se reinicia al día siguiente, pero la API no lo dice).
pub const COOLDOWN_POR_DEFECTO_S: u64 = 900; // 15 minutos

/// The EFFECTIVE wait when the provider does not say when it comes back.
///
/// MEASURED (2026-12-04): the cooldown was a constant (900 s), so a
/// provider without a reset date stayed paused for a quarter of an hour no
/// matter what the operator wanted.  Now the knob `cuota.cooldown_s`
/// decides it.
pub fn cooldown_por_defecto_s() -> u64 {
    crate::effective_config::u64_de("cuota.cooldown_s", COOLDOWN_POR_DEFECTO_S)
}

/// ¿Este proveedor está en pausa (cuota agotada)?
///
/// MEASURED (2026-11-27, captura del móvil): la pausa era **ETERNA**.
///
/// * [`registrar_error_cuota`] guarda el `reset_at` que dice el proveedor.
/// * [`en_pausa`] **nunca lo miraba**: un solo 429 (perfectamente normal en
///   un proveedor gratis) dejaba al proveedor pausado **para siempre**.
/// * La cascada de [`crate::providers`] se saltaba al proveedor con
///   "cuota en pausa" ⇒ con TODOS los proveedores gratuitos quemados por un
///   429, el chat se quedaba **sin nube ninguna** y moría con
///   `ERR_LLM_UNREACHABLE`.
///
/// Ahora la pausa **expira** (media abierta): si la ventana de cuota ya pasó
/// (o se pasó el [`COOLDOWN_POR_DEFECTO_S`] cuando el proveedor no dice
/// cuándo), el proveedor **vuelve a la cascada**.  Si vuelve a fallar, se
/// pausa otra vez.  Además se limpia el estado caducado para que la UI no
/// siga enseñando "pausa" cuando ya no lo está.
pub fn en_pausa(provider: &str) -> bool {
    let (en_pausa, caducada) = {
        let m = mapa().lock().unwrap_or_else(|p| p.into_inner());
        match m.get(provider) {
            None => (false, false),
            Some(e) => evaluar_pausa(e, ahora(), cooldown_por_defecto_s()),
        }
    };
    // Si la pausa caducó, el estado guardado dice "pausa" y la UI lo
    // pintaría como si el proveedor siguiera quemado: se limpia.
    if caducada {
        limpiar_pausa(provider);
    }
    en_pausa
}

/// Decisión de pausa para un estado concreto. **Puro** (sin estado global):
/// devuelve `(en_pausa, caducada)`.
///
/// * `en_pausa`: el proveedor está quemado y la pausa sigue viva.
/// * `caducada`: la pausa ya no aplica (el reset pasó, o se agotó el
///   cooldown) ⇒ el proveedor vuelve a la cascada y hay que limpiar el
///   estado guardado.
pub fn evaluar_pausa(e: &Estado, now: u64, cooldown_s: u64) -> (bool, bool) {
    if e.nivel != Nivel::Pausa {
        return (false, false);
    }
    // La ventana con `reset_at` ya pasó ⇒ la cuota volvió.
    let expirada_por_reset = e
        .ventanas
        .iter()
        .any(|v| v.nombre == "cupo" && v.reset_at.map(|r| r <= now).unwrap_or(false));
    // El proveedor NO dijo cuándo ⇒ cooldown acotado desde el último error.
    let con_reset = e
        .ventanas
        .iter()
        .any(|v| v.nombre == "cupo" && v.reset_at.is_some());
    let expirada_por_cooldown = !con_reset && now >= e.actualizado_at.saturating_add(cooldown_s);
    let caducada = expirada_por_reset || expirada_por_cooldown;
    // Si caducó, el proveedor **vuelve a la cascada** (media abierta): la
    // pausa ya no aplica, aunque el nivel guardado siga siendo "Pausa"
    // (por eso hay que limpiar el estado).
    (!caducada, caducada)
}

/// Formatea un resto de segundos de forma legible ("45 s", "15 min",
/// "2 h 5 min").
pub fn texto_restante(seg: u64) -> String {
    if seg < 60 {
        format!("{} s", seg)
    } else if seg < 3_600 {
        format!("{} min", seg / 60)
    } else {
        format!("{} h {} min", seg / 3_600, (seg % 3_600) / 60)
    }
}

/// Detalle legible de por qué un proveedor está en pausa **y cuánto falta**.
///
/// MEASURED (2026-11-28, móvil): el jefe veía 5 proveedores "en pausa" sin
/// saber por qué ni hasta cuándo.  El motivo ya se guardaba en
/// [`Estado::detalle`], pero no se exponía: aquí se devuelve junto con el
/// tiempo que queda (recalculado al leer, no el que quedó escrito).
pub fn detalle_pausa(provider: &str) -> Option<String> {
    let (detalle, restante) = {
        let m = mapa().lock().unwrap_or_else(|p| p.into_inner());
        let e = m.get(provider)?;
        let restante = e
            .ventanas
            .iter()
            .filter_map(|v| v.reset_at)
            .min()
            .map(|r| r.saturating_sub(ahora()));
        (e.detalle.clone(), restante)
    };
    let motivo = detalle.unwrap_or_else(|| "cuota agotada".to_string());
    // Se quita el "vuelve ..." que traía el detalle guardado (el tiempo se
    // recalcula aquí: el que se guardó puede ser viejo).
    let motivo = match motivo.find("; vuelve") {
        Some(i) => motivo[..i].trim().to_string(),
        None => motivo.trim().to_string(),
    };
    if motivo.is_empty() {
        return None;
    }
    Some(match restante {
        Some(seg) => format!("{}; vuelve en {}", motivo, texto_restante(seg)),
        None => motivo,
    })
}

/// Quita la ventana de cuota caducada y baja el nivel a `Normal`.
///
/// Se llama cuando la pausa ya expiró: el estado guardado en disco decía
/// "pausa" y la UI lo pintaba como si el proveedor siguiera quemado.
fn limpiar_pausa(provider: &str) {
    {
        let mut m = mapa().lock().unwrap_or_else(|p| p.into_inner());
        if let Some(e) = m.get_mut(provider) {
            e.ventanas.retain(|v| v.nombre != "cupo");
            e.nivel = peor_nivel(&e.ventanas);
            if e.nivel == Nivel::Normal {
                e.detalle = None;
            }
            e.actualizado_at = ahora();
        }
    }
    persistir();
}

/// ¿Estamos en modo ahorro (cuota casi agotada)?
pub fn en_ahorro(provider: &str) -> bool {
    let m = mapa().lock().unwrap_or_else(|p| p.into_inner());
    m.get(provider)
        .map(|e| e.nivel >= Nivel::Ahorro)
        .unwrap_or(false)
}

/// Segundos que faltan para el próximo reset conocido.
pub fn segundos_hasta_reset(provider: &str) -> Option<i64> {
    let m = mapa().lock().unwrap_or_else(|p| p.into_inner());
    let e = m.get(provider)?;
    let mut mejor: Option<u64> = None;
    for v in &e.ventanas {
        if let Some(r) = v.reset_at {
            mejor = Some(match mejor {
                Some(b) => b.min(r),
                None => r,
            });
        }
    }
    mejor.map(|r| r as i64 - ahora() as i64)
}

/// El proveedor ha contestado BIEN: su cuota ya no está agotada.
///
/// MEDIDO (2026-12-03, móvil): `minimax-m3` SÍ funciona (reply "OK", 367
/// tokens, sin fallback) y su estado de cuota seguía en "pausa" ("Token Plan
/// usage limit reached") ⇒ el agente recibía "cuota AGOTADA: ... guarda
/// checkpoint y espera" para siempre.  Una respuesta buena deja al
/// proveedor en Normal (la cuota volvió).
pub fn marcar_operativo(provider: &str) {
    let mut m = mapa().lock().unwrap_or_else(|p| p.into_inner());
    let Some(e) = m.get_mut(provider) else { return };
    if e.nivel == Nivel::Normal && e.ventanas.is_empty() {
        return;
    }
    // MEDIDO (2026-12-03, CI 47176411925): esta función hacía
    // `ventanas.clear()` ⇒ borraba TAMBIÉN la ventana "tokens" que
    // `registrar_uso` acababa de registrar (el consumo real se perdía y el
    // test de routing veía `ventanas: []`).
    //
    // Ahora se van SÓLO las ventanas que AFIRMAN que la cuota está
    // agotada: la del error 429 ("cupo") y las que ya están al 100 %.
    // El consumo medido ("uso" y "tokens") se CONSERVA: es un dato, no
    // una señal de parada.
    e.ventanas
        .retain(|v| v.nombre != "cupo" && v.nombre != "tasa" && v.pct_usado < 100.0);
    e.nivel = Nivel::Normal;
    e.detalle = None;
    e.actualizado_at = ahora();
    drop(m);
    persistir();
}

/// Los estados de cuota que **importan**: los de los proveedores que se
/// pueden pedir (con key y habilitados), no los de un proveedor retirado.
///
/// MEDIDO (2026-12-03, móvil): el aviso y el snapshot tomaban el PEOR de
/// TODOS los proveedores del mapa.  Con un `minimax-m3` viejo en pausa
/// ("Token Plan usage limit reached") eso le decía al agente "cuota
/// AGOTADA: termina el paso actual, guarda checkpoint y espera" y le
/// paraba, cuando su modelo (openrouter) iba perfecto: el chat funcionó
/// (202 tokens, 1,7 s, sin fallback) mientras el aviso mandaba parar.
///
/// El jefe (2026-12-03): "no solo de openrouter, también de minimax" ⇒ se
/// vigilan TODOS los proveedores que se pueden pedir.
pub fn estados_utiles() -> Vec<Estado> {
    let ids = crate::providers::proveedores_vigentes();
    if ids.is_empty() {
        return Vec::new();
    }
    estado(None)
        .into_iter()
        .filter(|e| ids.contains(&e.provider))
        .collect()
}

/// Texto corto para el agente (≤ 240 caracteres ⇒ ~60 tokens).
///
/// Se inyecta en la respuesta del chat para que el agente sepa lo que
/// queda **sin pedirlo**.
pub fn aviso_para_agente() -> Option<String> {
    let todos = estados_utiles();
    let default_id = crate::providers::proveedor_por_defecto();
    let mut peor_defecto: Option<&Estado> = None;
    let mut peor_otro: Option<&Estado> = None;
    for e in &todos {
        if e.nivel == Nivel::Normal {
            continue;
        }
        if e.provider == default_id {
            if peor_defecto.map_or(true, |p| e.nivel > p.nivel) {
                peor_defecto = Some(e);
            }
        } else if peor_otro.map_or(true, |p| e.nivel > p.nivel) {
            peor_otro = Some(e);
        }
    }
    // El modelo por DEFECTO manda: si está agotado, el agente para.
    if let Some(e) = peor_defecto {
        return Some(texto_cuota(e, true));
    }
    // Si no, los demás son INFORMACIÓN: se vigilan (el jefe: "no solo de
    // openrouter, también de minimax") pero no mandan parar al agente.
    peor_otro.map(|e| texto_cuota(e, false))
}

/// El texto de cuota de un proveedor.
///
/// `es_defecto` = es el modelo por defecto (el que el agente va a usar):
/// entonces el aviso lleva la directiva.  Si no, es sólo información: el
/// agente sigue con su modelo.
fn texto_cuota(e: &Estado, es_defecto: bool) -> String {
    let pct = e
        .ventanas
        .iter()
        .map(|v| v.pct_usado)
        .fold(0.0f64, f64::max);
    let reset = e.ventanas.iter().filter_map(|v| v.reset_at).min();
    let mut msg = format!(
        "QUOTA {} {}% ({})",
        e.provider,
        pct.round() as i64,
        e.nivel.as_str()
    );
    if let Some(r) = reset {
        let h = (r as i64 - ahora() as i64) as f64 / 3600.0;
        if h > 0.0 {
            msg.push_str(&format!("; reset en {h:.1} h"));
        }
    }
    if !es_defecto {
        msg.push_str(&format!(
            " - otro proveedor: NO afecta al modelo elegido ({})",
            crate::providers::proveedor_por_defecto()
        ));
        return msg;
    }
    match e.nivel {
        Nivel::Aviso => msg.push_str(" - guarda tu trabajo ya y no arranques tareas nuevas"),
        Nivel::Ahorro => {
            msg.push_str(" - modo AHORRO: usa el modelo local y NO abras tareas nuevas")
        }
        Nivel::Pausa => {
            msg.push_str(" - cuota AGOTADA: termina el paso actual, guarda checkpoint y espera")
        }
        Nivel::Normal => {}
    }
    msg
}

/// Snapshot **muy compacto** (mínimo gasto de tokens) para consultas.
///
/// Formato: `{"p":"minimax","n":"aviso","w":{"5h":82},"r":1.3,"m":"..."}`
/// ≈ 60-80 tokens, frente a los ~400 del snapshot completo.
pub fn snapshot_compacto() -> Value {
    snapshot_compacto_de(None)
}

/// Snapshot compacto de UN proveedor concreto.
pub fn snapshot_compacto_de(provider: Option<&str>) -> Value {
    let todos = match provider {
        Some(p) => estado(Some(p)),
        // Sin proveedor concreto: sólo los que el router puede usar
        // (MEDIDO 2026-12-03: el "peor de todos" envenenaba /health con
        // un proveedor viejo en pausa).
        None => estados_utiles(),
    };
    let mut out = serde_json::Map::new();
    let mut peor: Option<&Estado> = None;
    for e in &todos {
        if e.nivel == Nivel::Normal {
            continue;
        }
        match peor {
            None => peor = Some(e),
            Some(p) if e.nivel > p.nivel => peor = Some(e),
            _ => {}
        }
    }
    match peor {
        None => {
            out.insert("n".into(), json!("normal"));
        }
        Some(e) => {
            out.insert("p".into(), json!(e.provider));
            out.insert("n".into(), json!(e.nivel.as_str()));
            let mut w = serde_json::Map::new();
            for v in &e.ventanas {
                w.insert(v.nombre.clone(), json!(v.pct_usado.round() as i64));
            }
            out.insert("w".into(), Value::Object(w));
            if let Some(s) = segundos_hasta_reset(&e.provider) {
                out.insert(
                    "r_h".into(),
                    json!((s as f64 / 3600.0 * 10.0).round() / 10.0),
                );
            }
            if let Some(d) = &e.detalle {
                out.insert(
                    "m".into(),
                    json!(d
                        .chars()
                        .take(
                            crate::effective_config::u64_de("cuota.snapshot_detalle_chars", 120)
                                as usize,
                        )
                        .collect::<String>()),
                );
            }
        }
    }
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MEASURED (2026-12-03, móvil): la pausa de un proveedor que NO es el
    /// modelo por defecto no puede mandar a parar al agente (era lo que
    /// pasaba con `minimax-m3` mientras el modelo elegido, openrouter, iba
    /// perfecto) y una respuesta buena deja al proveedor en Normal.
    #[test]
    fn la_pausa_de_otro_proveedor_no_manda_parar_al_agente() {
        let e = Estado {
            provider: "otro".to_string(),
            nivel: Nivel::Pausa,
            ventanas: vec![Ventana {
                nombre: "5h".to_string(),
                pct_usado: 100.0,
                reset_at: None,
                fuente: "error429".to_string(),
            }],
            detalle: Some("agotada".to_string()),
            actualizado_at: 0,
        };
        let con_directiva = texto_cuota(&e, true);
        assert!(
            con_directiva.contains("cuota AGOTADA"),
            "el modelo por DEFECTO agotado tiene que llevar la directiva: {con_directiva}"
        );
        let sin_directiva = texto_cuota(&e, false);
        assert!(
            !sin_directiva.contains("cuota AGOTADA"),
            "otro proveedor no puede mandar a parar: {sin_directiva}"
        );
        assert!(
            sin_directiva.contains("NO afecta"),
            "el aviso tiene que decir que no afecta al modelo elegido: {sin_directiva}"
        );
    }

    /// Una respuesta buena deja al proveedor en Normal (su cuota volvió).
    #[test]
    fn una_respuesta_buena_deja_al_proveedor_en_normal() {
        let id = "proveedor-de-prueba".to_string();
        {
            let mut m = mapa().lock().unwrap_or_else(|p| p.into_inner());
            m.insert(
                id.clone(),
                Estado {
                    provider: id.clone(),
                    nivel: Nivel::Pausa,
                    ventanas: vec![Ventana {
                        nombre: "5h".to_string(),
                        pct_usado: 100.0,
                        reset_at: None,
                        fuente: "error429".to_string(),
                    }],
                    detalle: Some("agotada".to_string()),
                    actualizado_at: 0,
                },
            );
        }
        marcar_operativo(&id);
        let e = estado(Some(&id));
        assert!(!e.is_empty(), "el proveedor sigue en el mapa");
        assert_eq!(
            e[0].nivel,
            Nivel::Normal,
            "tras contestar bien ya no está en pausa"
        );
        {
            let mut m = mapa().lock().unwrap_or_else(|p| p.into_inner());
            m.remove(&id);
        }
    }

    /// MEASURED (2026-12-03, CI 47176411925): `marcar_operativo` hacia
    /// `ventanas.clear()` ⇒ se llevaba por delante la ventana "tokens" que
    /// `registrar_uso` acababa de registrar (el consumo real se perdía).
    /// Ahora limpia la SEÑAL de agotamiento y conserva el dato de uso.
    #[test]
    fn una_respuesta_buena_no_borra_el_consumo_medido() {
        let id = "proveedor-consumo".to_string();
        registrar_uso(&id, 2000, None);
        registrar_error_cuota_con_retry_after(&id, 429, "rate limit reached", Some(60));
        marcar_operativo(&id);
        let e = estado(Some(&id));
        assert!(!e.is_empty(), "el proveedor sigue en el mapa");
        assert_eq!(
            e[0].nivel,
            Nivel::Normal,
            "una respuesta buena deja al proveedor en normal"
        );
        assert!(
            e[0].ventanas.iter().any(|v| v.nombre == "tokens"),
            "el consumo medido se conserva: {:?}",
            e[0].ventanas
        );
        assert!(
            !e[0].ventanas.iter().any(|v| v.nombre == "cupo"),
            "la señal de agotamiento sí se va: {:?}",
            e[0].ventanas
        );
        {
            let mut m = mapa().lock().unwrap_or_else(|p| p.into_inner());
            m.remove(&id);
        }
    }

    #[test]
    fn detecta_429_de_quota() {
        let e = parsear_error_cuota(
            "{\"error\":{\"message\":\"You have exceeded your quota for this organization\"}}",
        );
        assert!(e.is_some());
    }

    #[test]
    fn detecta_resets_at() {
        let e = parsear_error_cuota("rate limit reached; resets at 1795130605").unwrap();
        assert_eq!(e.reset_at, Some(1795130605));
    }

    #[test]
    fn detecta_retry_after() {
        let e = parsear_error_cuota("429 Too Many Requests, retry after 42 seconds").unwrap();
        assert_eq!(e.retry_after, Some(42));
    }

    #[test]
    fn no_confunde_un_error_normal() {
        assert!(parsear_error_cuota("connection reset by peer").is_none());
        assert!(parsear_error_cuota("model not found").is_none());
    }

    // Patrón 5: el `retry_after` ESTRUCTURADO (cabecera `Retry-After`) tiene
    // que llegar a la pausa: antes sólo se pasaba el TEXTO del error.

    #[test]
    fn el_retry_after_estructurado_llega_a_la_pausa() {
        // El cuerpo NO trae el `retry_after` (sólo la cabecera): sin el dato
        // estructurado la pausa se caía a un cooldown a ciegas.
        registrar_error_cuota_con_retry_after(
            "qg-cabecera",
            429,
            "You have exceeded your quota",
            Some(42),
        )
        .expect("se registra");
        let estado = estado(Some("qg-cabecera"));
        let ventana = estado
            .first()
            .and_then(|e| e.ventanas.iter().find(|v| v.nombre == "cupo"))
            .expect("hay ventana de cuota");
        let reset_at = ventana.reset_at.expect("el reset_at de la cabecera llega");
        let delta = reset_at.saturating_sub(ahora());
        assert!(
            (40..=45).contains(&delta),
            "la pausa dura lo que dijo el proveedor (42 s), no el cooldown: {} s",
            delta
        );
    }

    #[test]
    fn sin_retry_after_no_se_inventa_un_reset() {
        registrar_error_cuota("qg-sin-cabecera", 429, "You have exceeded your quota")
            .expect("se registra");
        let estado = estado(Some("qg-sin-cabecera"));
        let ventana = estado
            .first()
            .and_then(|e| e.ventanas.iter().find(|v| v.nombre == "cupo"))
            .expect("hay ventana de cuota");
        assert!(
            ventana.reset_at.is_none(),
            "sin `retry_after` no se inventa un reset_at: {:?}",
            ventana.reset_at
        );
    }

    #[test]
    fn el_reset_explicito_manda_sobre_el_retry_after() {
        // "resets at <epoch>" es más preciso que un `retry_after`: manda.
        registrar_error_cuota_con_retry_after(
            "qg-reset",
            429,
            "You have exceeded your quota; resets at 1795130605",
            Some(42),
        )
        .expect("se registra");
        let estado = estado(Some("qg-reset"));
        let ventana = estado
            .first()
            .and_then(|e| e.ventanas.iter().find(|v| v.nombre == "cupo"))
            .expect("hay ventana de cuota");
        assert_eq!(ventana.reset_at, Some(1795130605));
    }

    // MEASURED (2026-12-03, movil): el 429 de OVHcloud ("API rate limit
    // exceeded") traia la fecha de reset MENSUAL ("resets at 2027-01-01")
    // => la ventana "cupo" al 100 % dejo al unico proveedor gratis en pausa
    // 693 h (28 dias).  Un limite POR MINUTO es un cooldown, no una cuota.

    #[test]
    fn un_429_de_rate_limit_no_quema_la_cuota() {
        registrar_error_cuota_con_retry_after("qg-tasa", 429, "API rate limit exceeded", Some(42))
            .expect("se registra");
        let estado = estado(Some("qg-tasa"));
        let e = estado.first().expect("hay estado");
        let tasa = e
            .ventanas
            .iter()
            .find(|v| v.nombre == "tasa")
            .expect("hay ventana de tasa");
        assert!(
            e.ventanas.iter().all(|v| v.nombre != "cupo"),
            "la ventana de cuota no se toca: {:?}",
            e.ventanas
        );
        let delta = tasa.reset_at.unwrap_or(0).saturating_sub(ahora());
        assert!(
            (40..=45).contains(&delta),
            "el cooldown del proveedor manda: {} s",
            delta
        );
    }

    #[test]
    fn el_rate_limit_no_espera_al_reset_mensual() {
        // El bug medido: 693 h de pausa hasta 2027-01-01.
        registrar_error_cuota(
            "qg-tasa-mensual",
            429,
            "API rate limit exceeded; resets at 1798761600",
        );
        let estado = estado(Some("qg-tasa-mensual"));
        let e = estado.first().expect("hay estado");
        let tasa = e
            .ventanas
            .iter()
            .find(|v| v.nombre == "tasa")
            .expect("hay ventana de tasa");
        let delta = tasa.reset_at.unwrap_or(0).saturating_sub(ahora());
        assert!(
            delta <= cooldown_tasa(),
            "un limite de tasa no espera 28 dias: {} s",
            delta
        );
        assert!(
            e.ventanas.iter().all(|v| v.nombre != "cupo"),
            "la cuenta no se quema: {:?}",
            e.ventanas
        );
    }

    #[test]
    fn los_umbros_son_jerarquicos() {
        assert_eq!(nivel_para(10.0), Nivel::Normal);
        assert_eq!(nivel_para(85.0), Nivel::Aviso);
        assert_eq!(nivel_para(92.0), Nivel::Ahorro);
        assert_eq!(nivel_para(99.0), Nivel::Pausa);
    }

    #[test]
    fn el_snapshot_compacto_es_pequeno() {
        let v = snapshot_compacto();
        let txt = serde_json::to_string(&v).unwrap();
        assert!(txt.len() < 400, "snapshot demasiado grande: {txt}");
    }

    #[test]
    fn registrar_error_deja_el_proveedor_en_pausa() {
        let p = "test-proveedor-pausa";
        registrar_error_cuota(p, 429, "quota exceeded for this key");
        assert!(en_pausa(p));
        let e = estado(Some(p)).pop().unwrap();
        assert_eq!(e.nivel, Nivel::Pausa);
        assert!(e.detalle.is_some());
    }

    // --- MEASURED 2026-11-27: la pausa era ETERNA -------------------------
    // Un solo 429 dejaba al proveedor quemado para siempre y la cascada se
    // quedaba sin nube.  Ahora la pausa EXPIRA.

    fn estado_de_prueba(nivel: Nivel, reset_at: Option<u64>, t: u64) -> Estado {
        Estado {
            provider: "p".to_string(),
            nivel,
            ventanas: vec![Ventana {
                nombre: "cupo".to_string(),
                pct_usado: 100.0,
                reset_at,
                fuente: "error429".to_string(),
            }],
            detalle: None,
            actualizado_at: t,
        }
    }

    #[test]
    fn la_pausa_viva_sigue_pausando() {
        let e = estado_de_prueba(Nivel::Pausa, Some(2_000_000_000), 1_000);
        let (en_pausa, caducada) = evaluar_pausa(&e, 1_000, 900);
        assert!(en_pausa, "una pausa con reset futuro sigue vigente");
        assert!(!caducada);
    }

    #[test]
    fn la_pausa_expira_cuando_pasa_el_reset() {
        // reset_at = 1.000, ahora = 2.000 ⇒ la cuota ya volvió.
        let e = estado_de_prueba(Nivel::Pausa, Some(1_000), 500);
        let (en_pausa, caducada) = evaluar_pausa(&e, 2_000, 900);
        assert!(caducada, "el reset pasado caduca la pausa");
        assert!(!en_pausa, "el proveedor tiene que volver a la cascada");
    }

    #[test]
    fn la_pausa_sin_reset_expira_con_el_cooldown() {
        // Sin `reset_at` (el proveedor no lo dice) ⇒ cooldown acotado.
        let e = estado_de_prueba(Nivel::Pausa, None, 1_000);
        assert!(
            evaluar_pausa(&e, 1_000 + 899, 900).0,
            "aún dentro del cooldown"
        );
        let (en_pausa, caducada) = evaluar_pausa(&e, 1_000 + 900, 900);
        assert!(caducada, "el cooldown se agota");
        assert!(!en_pausa);
    }

    #[test]
    fn un_nivel_normal_no_esta_en_pausa() {
        let e = estado_de_prueba(Nivel::Normal, None, 1_000);
        assert_eq!(evaluar_pausa(&e, 2_000, 900), (false, false));
    }

    #[test]
    fn la_pausa_caducada_se_limpia_del_estado() {
        let p = "test-proveedor-pausa-caduca";
        // reset_at en el pasado (2023) => la ventana caduca de verdad.
        registrar_error_cuota(p, 429, "You have exceeded your quota; resets at 1700000000");
        assert!(!en_pausa(p), "no debe seguir en pausa");
        let e = estado(Some(p)).pop().unwrap();
        assert_ne!(
            e.nivel,
            Nivel::Pausa,
            "el estado guardado dice: {:?}",
            e.nivel
        );
    }
}
