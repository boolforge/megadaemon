//! MegaDaemon v13.4 — Motor de delegación a cuentas gratuitas ("enjambre
//! oportunista").
//!
//! QUÉ RESUELVE
//!
//! El usuario tiene cuentas **gratuitas** de cloud (Claude, Kimi, MiniMax,
//! DeepSeek, ChatGPT/Codex y Gemini con planes Google One/familiar) y quiere
//! **delegar** trabajo a esas cuentas de forma oportunista/parásita para
//! ahorrar tokens, revisando después los defectos y auto-mejitando el
//! enrutado.  Este módulo es el *cerebro* de esa delegación:
//!
//!   * **cola** de tareas delegables (`submit`),
//!   * **enrutado determinista** que prefiere siempre la cuenta gratuita
//!     adecuada y reserva las cuentas de pago como último recurso
//!     (`pick_account`), incluyendo *learning* por cuenta (EWMA de calidad),
//!   * **contabilidad** de tokens, coste estimado y éxito por cuenta
//!     (`stats`),
//!   * **plantillas de prompt** por tipo de tarea (`prompt_template`),
//!   * **persistencia JSON** de las cuentas con validación estricta
//!     (`load_accounts` / `save_accounts`),
//!   * **auto-mejora**: de las estadísticas se derivan recomendaciones
//!     accionables (`adjustments`) que se aplican validando
//!     (`apply_adjustments`), cerrando el bucle
//!     *delegar → medir → corregir → volver a delegar*.
//!
//! MegaDaemon sigue siendo el **orquestador**: este módulo NO habla con
//! ningún proveedor.  Decide *a quién* delegar, *en qué orden* y *cuánto*
//! cuesta; la ejecución y la ingesta del resultado son de otro módulo.  Por
//! eso todo el enrutado es **puro** (misma entrada → misma salida) y testeable
//! sin red.
//!
//! MODELO DE COSTE
//!
//! Hay dos costes distintos y no deben confundirse:
//!
//!   * **coste de lista** (`estimate_cost_usd`): lo que cuesta el modelo por
//!     la vía API de pago (USD por millón de tokens).  Es el "precio de
//!     sombra" de la delegación;
//!   * **coste efectivo**: lo que le cuesta *de verdad* al usuario.  Una
//!     cuenta de tier gratuito cuesta **0 USD** aunque el modelo de lista sea
//!     caro (la cuota ya está pagada por la suscripción).  El ahorro real del
//!     enjambre es exactamente la diferencia entre ambos.
//!
//! Los precios de la tabla están verificados con `web_search` el **2026-11-19**
//! contra las páginas oficiales de cada proveedor (ver el bloque de fuentes
//! sobre la tabla canónica de precios).  Los modelos gratuitos (tier free del proveedor,
//! modelos locales o marcados `:free`) cuestan 0.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// Tope duro del presupuesto diario por cuenta (USD).  Ninguna cuenta puede
/// declarar más presupuesto que esto: es el "techo" de la validación.
pub const MAX_DAILY_BUDGET_USD: f64 = 25.0;

/// Rango de prioridad admitido por cuenta (mayor = preferida).
pub const MAX_PRIORITY: i32 = 100;

/// Intentos máximos por tarea antes de darla por fallida.
pub const MAX_ATTEMPTS: usize = 3;

/// Factor de suavizado (α) de la EWMA de calidad/éxito.
pub const EWMA_ALPHA: f32 = 0.30;

/// Prior neutro de calidad: una cuenta sin historial vale 0.5 (ni buena ni
/// mala), para que un solo éxito la mejore y un solo fallo laCastigue.
pub const QUALITY_PRIOR: f32 = 0.5;

/// The ceiling of the daily budget of an account (the knob
/// `delegacion.presupuesto_max_diario_usd`).
///
/// MEASURED (2026-12-04): the ceiling was the constant above, so no
/// account could declare more than that; now the knob decides.
pub fn max_daily_budget_usd() -> f64 {
    crate::effective_config::f64_de("delegacion.presupuesto_max_diario_usd", 25.0)
}

/// The ceiling of the priority of an account (the knob
/// `delegacion.prioridad_max`).
pub fn max_priority() -> i32 {
    crate::effective_config::u64_de("delegacion.prioridad_max", 100).min(i32::MAX as u64) as i32
}

/// The attempts a delegated task gets before it is failed (the knob
/// `delegacion.intentos_max`).
pub fn max_attempts() -> usize {
    crate::effective_config::u64_de("delegacion.intentos_max", 3).max(1) as usize
}

/// The smoothing factor of the EWMA of the quality (the knob
/// `delegacion.ewma_alpha`).
pub fn ewma_alpha() -> f32 {
    crate::effective_config::f64_de("delegacion.ewma_alpha", 0.30) as f32
}

/// The neutral quality of an account without history (the knob
/// `delegacion.calidad_prior`).
pub fn quality_prior() -> f32 {
    crate::effective_config::f64_de("delegacion.calidad_prior", 0.5) as f32
}

/// Whether the engine may apply its adjustments BY ITSELF
/// (`delegacion.auto_aplicar`).
///
/// MEASURED (2026-12-04): the adjustments were applied ALWAYS (the
/// background cycle of main.rs), so the knob was decoration: the UI showed
/// it and switching it off did NOTHING.  Now the engine reads it: with the
/// knob off it does NOT change the accounts by itself.
pub fn auto_apply_enabled() -> bool {
    crate::effective_config::bool_de("delegacion.auto_aplicar", true)
}

// ─────────────────────────────────────────────────────────────────────────────
// Tipos públicos
// ─────────────────────────────────────────────────────────────────────────────

/// Una cuenta de proveedor (normalmente gratuita) con su cuota y su
/// presupuesto diario.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProviderAccount {
    /// Identificador estable y único (`kimi-web`, `gemini-family`, ...).
    pub id: String,
    /// Familia de proveedor (`kimi`, `minimax`, `deepseek`, `anthropic`, ...).
    pub provider: String,
    /// Nivel de la cuenta: `free`, `trial`, `family`, `subscription`, `paid`,
    /// `prepaid`, `local`.
    pub tier: String,
    /// Modelo concreto que se usará en esta cuenta.
    pub model: String,
    /// Capacidades que la cuenta puede resolver (`research`, `code`, ...).
    #[serde(default)]
    pub capabilities: Vec<String>,
    /// Peticiones que quedan en la cuota; `None` = cuota no medida.
    #[serde(default)]
    pub remaining_quota: Option<u32>,
    /// Presupuesto diario en USD (techo de gasto real de la cuenta).
    #[serde(default)]
    pub daily_budget_usd: f64,
    /// Prioridad declarada por el usuario (mayor = preferida).
    #[serde(default)]
    pub priority: i32,
    /// Si la cuenta está habilitada para recibir tareas.
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    /// Notas libres (dónde está la cuenta, cómo se usa, etc.).
    #[serde(default)]
    pub notes: String,
    /// **Cómo** se autentica la cuenta (`none`, `api_key_file`, `cookie_file`,
    /// `session_token`, `local`...).  Nunca la credencial: sólo el modo.
    #[serde(default)]
    pub auth_kind: String,
    /// **Dónde** está la credencial: la ruta del fichero de secretos.  Nunca
    /// la credencial.  Vacío = la cuenta no necesita credencial (keyless).
    #[serde(default)]
    pub auth_ref: String,
    /// **Cómo** responde la cuenta: `local` (sólo el motor local), `remoto`
    /// (sólo proveedores remotos) o `hibrido` (local y remoto).
    ///
    /// MEASURED (2026-12-03, el jefe): "la cuenta hibrida que usa local y
    /// remoto no es gratuita, pero puede ser mas eficiente y economica".
    /// El modo DECLARADO sale de como se autentica; el modo MEDIDO (que
    /// respondio de verdad, local o remoto) lo calcula el benchmark.
    #[serde(default)]
    pub modo: String,
}

fn default_enabled() -> bool {
    true
}

/// Una tarea delegable.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DelegationTask {
    /// Identificador de la tarea (se genera si viene vacío).
    pub id: String,
    /// Texto a delegar.
    pub prompt: String,
    /// Tipo de tarea (`research`, `writing`, `code`, `summary`, `audit`,
    /// `classification`): decide la plantilla de prompt.
    #[serde(default)]
    pub kind: String,
    /// Capacidades que la cuenta debe tener (todas, no cualquiera).
    #[serde(default)]
    pub required_capabilities: Vec<String>,
    /// Tope de tokens de salida pedido al proveedor.
    #[serde(default = "default_max_tokens")]
    pub max_tokens: u32,
    /// Deadline (ISO-8601) si lo hay; ordena el plan.
    #[serde(default)]
    pub deadline: Option<String>,
    /// `queued` | `running` | `retry` | `done` | `failed`.
    #[serde(default)]
    pub status: String,
    /// Intentos ya registrados.
    #[serde(default)]
    pub attempts: Vec<Attempt>,
    /// Cuenta a la que se asignó (última asignación).
    #[serde(default)]
    pub assigned_account: Option<String>,
}

fn default_max_tokens() -> u32 {
    1024
}

/// Un intento de ejecución de una tarea en una cuenta concreta.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Attempt {
    /// Cuenta que ejecutó el intento.
    pub account: String,
    /// Modelo usado en el intento.
    pub model: String,
    /// Inicio (ISO-8601).
    pub started_at: String,
    /// Fin (ISO-8601), si terminó.
    #[serde(default)]
    pub finished_at: Option<String>,
    /// Si el intento tuvo éxito.
    #[serde(default)]
    pub ok: bool,
    /// Tokens de entrada consumidos.
    #[serde(default)]
    pub input_tokens: u32,
    /// Tokens de salida consumidos.
    #[serde(default)]
    pub output_tokens: u32,
    /// Error, si lo hubo.
    #[serde(default)]
    pub error: Option<String>,
    /// Calidad revisada (0.0..=1.0) de la respuesta.
    #[serde(default)]
    pub quality_score: Option<f32>,
}

/// Un paso del plan de ejecución de la cola.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlanStep {
    /// Orden de ejecución (1-based).
    pub order: usize,
    /// Tarea que ejecuta este paso.
    pub task_id: String,
    /// Tipo de la tarea.
    pub kind: String,
    /// Cuenta elegida (vacío si no hay ninguna posible).
    pub account: String,
    /// Modelo que usará la cuenta.
    pub model: String,
    /// Tokens de entrada estimados.
    pub estimated_input_tokens: u32,
    /// Tokens de salida estimados.
    pub estimated_output_tokens: u32,
    /// Coste efectivo estimado (0 para cuentas gratuitas).
    pub estimated_cost_usd: f64,
    /// Por qué se eligió esta cuenta (razón legible).
    pub reason: String,
}

/// Acción de auto-mejora aplicable a una cuenta.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", content = "value", rename_all = "snake_case")]
pub enum AdjustmentAction {
    /// Activar la cuenta.
    Enable,
    /// Desactivar la cuenta.
    Disable,
    /// Fijar la prioridad (rango ±`MAX_PRIORITY`).
    SetPriority(i32),
    /// Fijar el presupuesto diario (0.0 ..= `MAX_DAILY_BUDGET_USD`).
    SetBudgetUsd(f64),
    /// Cambiar el modelo de la cuenta.
    SetModel(String),
}

/// Recomendación accionable derivada de las estadísticas.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Adjustment {
    /// Cuenta sobre la que actuar.
    pub account: String,
    /// Qué hacer.
    pub action: AdjustmentAction,
    /// Por qué (razón legible).
    pub reason: String,
}

/// Instantánea de las estadísticas de una cuenta.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct AccountStats {
    pub account: String,
    pub provider: String,
    pub tier: String,
    pub model: String,
    pub capabilities: Vec<String>,
    pub priority: i32,
    pub enabled: bool,
    pub attempts: u32,
    pub ok: u32,
    pub failed: u32,
    pub consecutive_failures: u32,
    /// EWMA de calidad/éxito (0.0..=1.0).
    pub score: f32,
    /// Tasa de éxito (0.0..=1.0).
    pub success_rate: f32,
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Coste efectivo acumulado (USD) — 0 para cuentas gratuitas.
    pub cost_usd: f64,
    /// Coste de lista acumulado (lo que costaría por la vía de pago).
    pub shadow_cost_usd: f64,
    pub remaining_quota: Option<u32>,
    pub daily_budget_usd: f64,
    /// La cuenta ha agotado su cuota.
    pub burned: bool,
}

/// Aprendizaje por cuenta (EWMA + contadores).  Es estado interno del motor.
#[derive(Clone, Debug, Default)]
struct AccountLearning {
    attempts: u32,
    ok: u32,
    failed: u32,
    consecutive_failures: u32,
    ewma: f32,
    input_tokens: u64,
    output_tokens: u64,
    cost_usd: f64,
    shadow_cost_usd: f64,
}

// ─────────────────────────────────────────────────────────────────────────────
// Precios
// ─────────────────────────────────────────────────────────────────────────────

/// Tabla de precios de lista por millón de tokens (USD).
///
/// FUENTES (consultadas con `web_search` el **2026-11-19**):
///
/// * Anthropic — https://docs.anthropic.com/en/docs/about-claude/pricing
///   (tarifa vigente 2026-10-22:
///   https://assets.claude.com/5633dc848caa431115468f31c7085d695bbfb9cc.pdf)
/// * OpenAI — https://developers.openai.com/api/docs/pricing
/// * Google Gemini — https://ai.google.dev/gemini-api/docs/pricing
///   (tier free: "Free of charge" → 0 USD)
/// * Moonshot Kimi — https://platform.kimi.ai/docs/pricing/chat
/// * MiniMax — https://platform.minimax.io/docs/pricing/overview
/// * DeepSeek — https://api-docs.deepseek.com/quick_start/pricing
///
/// Fecha de la última captura de la tabla canónica de precios.
///
/// La tabla vive en [`crate::price_table::FLEET_PRICES`]: es la **única**
/// lista de precios del repo.  Este módulo tenía antes su propia copia
/// (`PRICING_TABLE`) más `PRICING_SOURCES` y `PRICING_OVERRIDES`, y las dos
/// copias discrepaban en seis modelos: el motor de delegación y el libro de
/// gasto podían precio el mismo modelo de forma distinta.
pub const PRICING_VERIFIED_ON: &str = crate::price_table::CAPTURED_AT;

/// Procedencia de un precio: cuánto cuesta, de dónde se copió y cuándo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PriceProvenance {
    /// Modelo tal y como aparece en [`crate::price_table::FLEET_PRICES`].
    pub model: String,
    /// Proveedor dueño del modelo.
    pub provider: String,
    /// USD por millón de tokens de entrada.
    pub input_usd_per_mtok: f64,
    /// USD por millón de tokens de salida.
    pub output_usd_per_mtok: f64,
    /// URL oficial donde se leyó el precio.
    pub source: String,
    /// Fecha (YYYY-MM-DD) en que se verificó el precio.
    pub verified_on: String,
    /// Nota del caso particular (promociones, tarifas alternativas).
    pub note: String,
}

/// Procedencia del precio de un modelo (precio + fuente + fecha).
///
/// `None` si el modelo no está en la tabla canónica: en ese caso el precio
/// no es auditable y el motor lo trata como desconocido (no como gratis).
pub fn price_provenance(model: &str) -> Option<PriceProvenance> {
    let p = crate::price_table::lookup(model)?;
    Some(PriceProvenance {
        model: p.model.to_string(),
        provider: p.provider.to_string(),
        input_usd_per_mtok: p.usd_per_1m_input,
        output_usd_per_mtok: p.usd_per_1m_output,
        source: p.source.to_string(),
        verified_on: p.verified_on.to_string(),
        note: p.note.to_string(),
    })
}
/// Libro de precios: una entrada por modelo de la tabla, con su procedencia.
pub fn pricing_ledger() -> Vec<PriceProvenance> {
    crate::price_table::FLEET_PRICES
        .iter()
        .map(|p| PriceProvenance {
            model: p.model.to_string(),
            provider: p.provider.to_string(),
            input_usd_per_mtok: p.usd_per_1m_input,
            output_usd_per_mtok: p.usd_per_1m_output,
            source: p.source.to_string(),
            verified_on: p.verified_on.to_string(),
            note: p.note.to_string(),
        })
        .collect()
}
/// Precios cuya verificación es más antigua que `max_age_days`.
///
/// Son los que hay que **re-verificar** antes de fiarse del presupuesto: un
/// precio rancio no se corrige a ojo, se vuelve a leer en la fuente.
pub fn pricing_stale(max_age_days: u64, today_epoch_day: u64) -> Vec<PriceProvenance> {
    pricing_ledger()
        .into_iter()
        .filter(|p| {
            days_since(&p.verified_on, today_epoch_day)
                .map(|d| d > max_age_days)
                .unwrap_or(true)
        })
        .collect()
}

/// Informe JSON de precios: libro completo + los que están rancios.
///
/// Pensado para el cockpit y para el informe de 3 líneas: cualquier consumidor
/// puede ver de dónde sale cada número y cuál hay que re-verificar.
pub fn pricing_report(max_age_days: u64) -> Value {
    let today = today_epoch_day();
    let ledger = pricing_ledger();
    let stale = pricing_stale(max_age_days, today);
    json!({
        "verified_on": PRICING_VERIFIED_ON,
        "today": today,
        "max_age_days": max_age_days,
        "models": ledger.len(),
        "stale_models": stale.len(),
        "ledger": ledger,
        "stale": stale,
    })
}

/// Días transcurridos desde la fecha ISO `YYYY-MM-DD` hasta `today_epoch_day`.
///
/// `None` si la fecha no es válida.  Si la fecha es futura devuelve `0`.
pub fn days_since(iso: &str, today_epoch_day: u64) -> Option<u64> {
    let d = parse_iso_date(iso)?;
    if today_epoch_day <= d {
        return Some(0);
    }
    Some(today_epoch_day - d)
}

/// Día epoch (días desde 1970-01-01) de hoy, en UTC.
pub fn today_epoch_day() -> u64 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    secs / 86_400
}

/// Parsea `YYYY-MM-DD` a día epoch.
fn parse_iso_date(s: &str) -> Option<u64> {
    let p: Vec<&str> = s.trim().split('-').collect();
    if p.len() != 3 {
        return None;
    }
    let y: i64 = p[0].parse().ok()?;
    let m: i64 = p[1].parse().ok()?;
    let d: i64 = p[2].parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || y < 1970 {
        return None;
    }
    Some(days_from_civil(y, m, d) as u64)
}

/// Días desde 1970-01-01 para una fecha proleptica gregoriana.
///
/// Algoritmo de días civiles (Hinnant): aritmética entera, sin dependencias
/// nuevas y sin zona horaria (fechas, no instantes).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Marcas que identifican un modelo **gratuito** (coste 0) o local.
pub const FREE_MODEL_MARKERS: &[&str] = &[
    "free", // cualquier "…-free", "…:free", "free-tier"
    ":free",
    "-free",
    "local", // SEERE / ollama / lmstudio → offline
    "offline",
    "ollama",
    "llama.cpp",
    "lmstudio",
    "pollinations",
    "ovhcloud",
    "gpt-oss",       // Groq free tier
    "glm-4.7-flash", // Z.ai free
    "qwen3-",        // Groq free (Qwen3)
    "openrouter/",   // OpenRouter :free
];

/// Normaliza el nombre de un modelo (minúsculas, sin espacios).
pub fn normalize_model(model: &str) -> String {
    model.trim().to_ascii_lowercase()
}

/// ¿Este modelo es gratuito (o local) y por tanto cuesta 0?
pub fn is_free_model(model: &str) -> bool {
    let m = normalize_model(model);
    if m.is_empty() {
        // Sin modelo no se puede afirmar que sea gratis: se trata como
        // desconocido (estimación conservadora), no como gratis.
        return false;
    }
    FREE_MODEL_MARKERS.iter().any(|k| m.contains(k))
}

/// Precio de lista por millón de tokens: `(entrada, salida)` en USD.
/// `None` si el modelo no está en la tabla.
pub fn model_price(model: &str) -> Option<(f64, f64)> {
    let m = normalize_model(model);
    if let Some(p) = lookup_price(&m) {
        return Some(p);
    }
    // Modelos con prefijo de vendor: "openai/gpt-5" → "gpt-5".
    if let Some(idx) = m.rfind('/') {
        let suffix = &m[idx + 1..];
        if let Some(p) = lookup_price(suffix) {
            return Some(p);
        }
    }
    None
}

fn lookup_price(m: &str) -> Option<(f64, f64)> {
    lookup_price_entry(m).map(|(_, i, o, _)| (i, o))
}

/// Busca la entrada de la tabla que corresponde a un modelo.
///
/// Devuelve `(nombre_en_la_tabla, entrada, salida, proveedor)`.  Prefiere la
/// entrada **más larga** que case (p. ej. `claude-opus-4.5` gana a
/// `claude-opus-4`) y resuelve el prefijo de vendedor
/// (`openai/gpt-5` → `gpt-5`).
fn lookup_price_entry(m: &str) -> Option<(&'static str, f64, f64, &'static str)> {
    let p = crate::price_table::lookup(m)?;
    Some((p.model, p.usd_per_1m_input, p.usd_per_1m_output, p.provider))
}
/// Coste estimado en USD de una llamada con `input_tokens` de entrada y
/// `output_tokens` de salida.
///
/// * Los modelos **gratuitos** (tier free, modelos locales, `:free`) cuestan
///   **0.0**.
/// * Los modelos conocidos usan la tabla de precios de lista.
/// * Los modelos **desconocidos** se estiman con una tarifa conservadora
///   por defecto (1.25 $/MTok entrada, 10 $/MTok salida, escala de `gpt-5`)
///   para no subestimar el gasto: [`model_price`] permite al llamante
///   detectar el caso "no tarifado".
pub fn estimate_cost_usd(model: &str, input_tokens: u32, output_tokens: u32) -> f64 {
    if is_free_model(model) {
        return 0.0;
    }
    let (i_rate, o_rate) = model_price(model).unwrap_or((1.25, 10.00));
    (input_tokens as f64 / 1_000_000.0) * i_rate + (output_tokens as f64 / 1_000_000.0) * o_rate
}

// ─────────────────────────────────────────────────────────────────────────────
// Plantillas de prompt
// ─────────────────────────────────────────────────────────────────────────────

/// Plantillas de prompt por tipo de tarea.  `{prompt}` es el hueco donde va
/// el encargo concreto.
pub const PROMPT_TEMPLATES: &[(&str, &str)] = &[
    (
        "research",
        "ROL: analista de investigación.\n\
         ENCARGO: {prompt}\n\n\
         REQUISITOS:\n\
         1. Investiga a fondo y contrasta varias fuentes.\n\
         2. Cita cada fuente con URL y fecha de publicación.\n\
         3. Separa explícitamente HECHOS de INFERENCIAS.\n\
         4. Cierra con las incertidumbres que no has podido resolver.\n\
         FORMATO: JSON con las claves resumen, hallazgos[], fuentes[], incertidumbres[].\n\
         PROHIBIDO inventar referencias o datos.",
    ),
    (
        "writing",
        "ROL: redactor.\n\
         ENCARGO: {prompt}\n\n\
         REQUISITOS:\n\
         1. Texto claro, directo y sin relleno; sin muletillas.\n\
         2. Adapta el registro al lector que se indica en el encargo.\n\
         3. Si el encargo es ambiguo, elige la interpretación más razonable y dilo.\n\
         4. Sin datos inventados ni cifras sin fuente.\n\
         FORMATO: 3 variantes breves + la versión final recomendada + notas de cambios.",
    ),
    (
        "code",
        "ROL: ingeniero de software.\n\
         ENCARGO: {prompt}\n\n\
         REQUISITOS:\n\
         1. Devuelve el código completo y ejecutable, sin placeholders ni pseudocódigo.\n\
         2. Explica las decisiones no obvias.\n\
         3. Señala riesgos, casos límite y cómo probarlo.\n\
         4. Mantén el estilo del repositorio si se describe.\n\
         FORMATO: código + resumen de cambios + lista de pruebas sugeridas.",
    ),
    (
        "summary",
        "ROL: resumidor.\n\
         ENCARGO: {prompt}\n\n\
         REQUISITOS:\n\
         1. Resume sin perder decisiones, cifras ni nombres propios.\n\
         2. No añadas nada que no esté en el original.\n\
         FORMATO: resumen ejecutivo (5 líneas) + puntos clave en viñetas + decisiones + próximos pasos.",
    ),
    (
        "audit",
        "ROL: auditor de código/seguridad.\n\
         ENCARGO: {prompt}\n\n\
         REQUISITOS:\n\
         1. Cada hallazgo con severidad (ALTA/MEDIA/BAJA), evidencia (fichero:línea) e impacto.\n\
         2. Propón la corrección concreta de cada hallazgo.\n\
         3. Marca lo que no se puede verificar con el material dado.\n\
         4. No inventes vulnerabilidades: si no hay defecto, dilo.\n\
         FORMATO: lista de hallazgos + veredicto final.",
    ),
    (
        "classification",
        "ROL: clasificador.\n\
         ENCARGO: {prompt}\n\n\
         REQUISITOS:\n\
         1. Usa sólo las etiquetas canónicas indicadas en el encargo.\n\
         2. Devuelve una sola etiqueta aunque la confianza sea baja.\n\
         3. Razona en una frase.\n\
         FORMATO: JSON estricto {\"label\": \"...\", \"confidence\": 0.0-1.0, \"reason\": \"...\"}.",
    ),
];

/// Normaliza el nombre de un tipo de tarea (minúsculas, sin acentos) y lo
/// mapea a una clave canónica de plantilla.
fn canonical_kind(kind: &str) -> Option<&'static str> {
    let k = kind
        .trim()
        .to_lowercase()
        .replace('ó', "o")
        .replace('Ó', "o")
        .replace('í', "i")
        .replace('Í', "i")
        .replace('á', "a")
        .replace('Á', "a")
        .replace('é', "e")
        .replace('É', "e")
        .replace('ú', "u")
        .replace('Ú', "u")
        .replace('ñ', "n");
    let k = k.replace([' ', '-'], "_");
    Some(match k.as_str() {
        "research" | "investigacion" | "busqueda" | "research_web" => "research",
        "writing" | "redaccion" | "draft" | "copywriting" | "texto" => "writing",
        "code" | "codigo" | "programacion" | "programming" | "dev" => "code",
        "summary" | "resumen" | "resumir" | "tldr" => "summary",
        "audit" | "auditoria" | "review" | "revision" | "code_review" => "audit",
        "classification" | "clasificacion" | "label" | "etiquetado" | "clase" => "classification",
        _ => return None,
    })
}

/// Plantilla de prompt para un tipo de tarea (`research`, `writing`, `code`,
/// `summary`, `audit`, `classification`; se aceptan alias en español).
/// `None` si el tipo no tiene plantilla.
pub fn prompt_template(kind: &str) -> Option<&'static str> {
    let key = canonical_kind(kind)?;
    PROMPT_TEMPLATES
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, t)| *t)
}

/// Renderiza la plantilla de un tipo de tarea con el encargo dentro.
pub fn render_prompt(kind: &str, prompt: &str) -> Option<String> {
    let t = prompt_template(kind)?;
    if t.contains("{prompt}") {
        Some(t.replace("{prompt}", prompt))
    } else {
        Some(format!("{}\n\n{}", t, prompt))
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Utilidades
// ─────────────────────────────────────────────────────────────────────────────

/// ¿Este tier de cuenta no cuesta dinero (cuota ya pagada)?
pub fn tier_is_free(tier: &str) -> bool {
    matches!(
        tier.trim().to_lowercase().as_str(),
        "free" | "trial" | "family" | "subscription" | "local" | "keyless" | "offline"
    )
}

fn now_epoch() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn norm_cap(s: &str) -> String {
    s.trim().to_lowercase()
}

/// Compara capacidades sin distinguir mayúsculas/espacios.
pub fn has_capabilities(account: &ProviderAccount, task: &DelegationTask) -> bool {
    task.required_capabilities.iter().all(|need| {
        account
            .capabilities
            .iter()
            .any(|c| norm_cap(c) == norm_cap(need))
    })
}

/// Estimación de tokens de una tarea: entrada a partir del prompt y salida a
/// partir de `max_tokens`.
pub fn estimate_task_tokens(task: &DelegationTask) -> (u32, u32) {
    let prompt_tokens = (task.prompt.chars().count() as u32 / 4).saturating_add(64);
    let out = if task.max_tokens == 0 {
        default_max_tokens()
    } else {
        task.max_tokens
    };
    (prompt_tokens, out)
}

// ─────────────────────────────────────────────────────────────────────────────
// El motor
// ─────────────────────────────────────────────────────────────────────────────

/// Motor de delegación: cola + enrutado + contabilidad + auto-mejora.
#[derive(Clone, Debug)]
pub struct DelegateEngine {
    accounts: Vec<ProviderAccount>,
    tasks: Vec<DelegationTask>,
    learning: HashMap<String, AccountLearning>,
    seq: u64,
    /// Breaker **por cuenta** (el de 3 estados es el del meta-agente).
    breakers: HashMap<String, CircuitBreaker>,
    /// Presupuesto global por hora.
    hour_budget: HourBudget,
    /// Presupuesto por hora de cada modelo.
    model_budgets: HashMap<String, HourBudget>,
    /// Libro de precios (con fuente citable; si no, `NO VERIFICADO`).
    price_book: PriceBook,
    /// Historial de llamadas medidas.
    measured: Vec<MeasuredCall>,
}

impl Default for DelegateEngine {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl DelegateEngine {
    /// Crea el motor con una lista de cuentas.  Las cuentas con `id` vacío se
    /// descartan y los `id` duplicados se colapsan (gana la primera).
    pub fn new(accounts: Vec<ProviderAccount>) -> Self {
        let mut accs: Vec<ProviderAccount> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for a in accounts {
            if a.id.trim().is_empty() {
                continue;
            }
            if !seen.insert(a.id.clone()) {
                continue; // duplicado: gana la primera
            }
            accs.push(a);
        }
        let mut learning = HashMap::new();
        for a in &accs {
            learning.entry(a.id.clone()).or_default();
        }
        let mut breakers = HashMap::new();
        for a in &accs {
            breakers
                .entry(a.id.clone())
                .or_insert_with(|| CircuitBreaker::new(&a.id));
        }
        DelegateEngine {
            accounts: accs,
            tasks: Vec::new(),
            learning,
            seq: 0,
            breakers,
            // MEASURED (2026-12-04): the budget of the hour was a
            // constant; now the knobs decide.
            hour_budget: HourBudget::new(
                crate::effective_config::u64_de("delegacion.hora_token_limite", 2000000),
                None,
                crate::effective_config::u64_de("delegacion.hora_llamada_limite", 600) as u32,
            ),
            model_budgets: HashMap::new(),
            price_book: DelegateEngine::price_book(),
            measured: Vec::new(),
        }
    }

    /// Cuentas registradas (solo lectura).
    pub fn accounts(&self) -> &[ProviderAccount] {
        &self.accounts
    }

    /// Cola de tareas (solo lectura).
    pub fn tasks(&self) -> &[DelegationTask] {
        &self.tasks
    }

    /// Una cuenta por id.
    pub fn account(&self, id: &str) -> Option<&ProviderAccount> {
        self.accounts.iter().find(|a| a.id == id)
    }

    /// Una tarea por id.
    pub fn task(&self, id: &str) -> Option<&DelegationTask> {
        self.tasks.iter().find(|t| t.id == id)
    }

    /// Tareas que aún esperan ejecución.
    pub fn queue(&self) -> Vec<&DelegationTask> {
        self.tasks
            .iter()
            .filter(|t| is_plannable(&t.status))
            .collect()
    }

    /// Encola una tarea y devuelve su id.  Si la tarea no trae id, se genera
    /// uno; el estado por defecto es `queued` y se anota la cuenta que el
    /// enrutado elegiría ahora mismo (puede cambiar en el plan final).
    pub fn submit(&mut self, mut task: DelegationTask) -> String {
        if task.id.trim().is_empty() {
            self.seq += 1;
            task.id = format!("task-{}-{:04}", now_epoch(), self.seq);
        }
        if task.kind.trim().is_empty() {
            task.kind = "generic".into();
        }
        if task.status.trim().is_empty() {
            task.status = "queued".into();
        }
        if task.max_tokens == 0 {
            task.max_tokens = default_max_tokens();
        }
        task.assigned_account = self.pick_account(&task).ok();
        let id = task.id.clone();
        match self.tasks.iter_mut().find(|t| t.id == id) {
            Some(slot) => *slot = task,
            None => self.tasks.push(task),
        }
        id
    }

    /// Elige cuenta para una tarea.
    ///
    /// Heurística **determinista y pura** (no muta nada).  Es una suma
    /// ponderada cuyos pesos reproducen este orden de preferencia:
    ///
    /// 1. sólo cuentas habilitadas, con cuota no agotada y con **todas** las
    ///    capacidades requeridas;
    /// 2. las cuentas **gratuitas** ganan siempre a las de pago (+1000): las
    ///    cuentas de pago quedan reservadas como último recurso;
    /// 3. a igualdad de tier, más **cuota restante** es mejor;
    /// 4. a igualdad de cuota, **menor coste estimado** es mejor;
    /// 5. las cuentas que fallaron **recientemente** (fallos consecutivos) y
    ///    las que tienen peor tasa de éxito global son penalizadas;
    /// 6. desempate por **calidad aprendida** (EWMA) y por **prioridad**
    ///    declarada; si todo empata, por `id` (alfabético), de modo que el
    ///    resultado es siempre el mismo para la misma entrada.
    pub fn pick_account(&self, task: &DelegationTask) -> Result<String, String> {
        self.pick_account_filtered(task, None)
    }

    /// Igual que [`DelegateEngine::pick_account`] pero **descartando** las
    /// cuentas que no estén en `allow` (decide el breaker).
    pub fn pick_account_filtered(
        &self,
        task: &DelegationTask,
        allow: Option<&HashSet<String>>,
    ) -> Result<String, String> {
        let mut best: Option<(&ProviderAccount, f64)> = None;
        let mut blocked_capability = false;
        let mut blocked_quota = false;
        let mut blocked_disabled = false;
        let mut blocked_breaker = false;

        for acc in &self.accounts {
            if let Some(set) = allow {
                if !set.contains(&acc.id) {
                    blocked_breaker = true;
                    continue;
                }
            }
            if !acc.enabled {
                blocked_disabled = true;
                continue;
            }
            if acc.remaining_quota == Some(0) {
                blocked_quota = true; // cuenta quemada: no recibe nada
                continue;
            }
            if !has_capabilities(acc, task) {
                blocked_capability = true;
                continue;
            }
            let sc = self.routing_score(acc, task);
            match best {
                None => best = Some((acc, sc)),
                Some((b, bs)) => {
                    let better = sc > bs + 1e-9
                        || ((sc - bs).abs() <= 1e-9 && acc.id.as_str() < b.id.as_str());
                    if better {
                        best = Some((acc, sc));
                    }
                }
            }
        }

        match best {
            Some((acc, _)) => Ok(acc.id.clone()),
            None => {
                if self.accounts.is_empty() {
                    Err("no hay cuentas registradas".into())
                } else if blocked_capability {
                    Err(format!(
                        "ninguna cuenta habilitada tiene las capacidades requeridas: {:?}",
                        task.required_capabilities
                    ))
                } else if blocked_quota {
                    Err("todas las cuentas candidatas han agotado la cuota".into())
                } else if blocked_disabled {
                    Err("todas las cuentas están deshabilitadas".into())
                } else if blocked_breaker {
                    Err("todas las cuentas candidatas tienen el circuito abierto".into())
                } else {
                    Err("no hay ninguna cuenta capaz de atender la tarea".into())
                }
            }
        }
    }

    /// Puntuación de enrutado (mayor = mejor).  Es la suma ponderada de los
    /// criterios del enrutado; ver [`DelegateEngine::pick_account`].
    fn routing_score(&self, acc: &ProviderAccount, task: &DelegationTask) -> f64 {
        let mut s = 0.0;

        // 1) capa gratuita primero (las de pago son último recurso).
        s += if tier_is_free(&acc.tier) {
            1000.0
        } else {
            -1000.0
        };

        // 1b) el local (SEERE) es la VOZ de seguridad: entra sólo si no hay
        //     nada mejor.  Sin esta penalización, su "cuota desconocida"
        //     (100 puntos) le haría ganar a las cuentas cloud con cuota
        //     medida corta, que es justo lo contrario de la delegación
        //     parasitaria (gastar cloud gratis, local como último recurso).
        // MEASURED (2026-12-04): the weights of the score were
        // constants; now the knobs decide.
        let penalizacion_local =
            crate::effective_config::f64_de("delegacion.penalizacion_local", 2000.0);
        if acc.tier == "local" || acc.model.starts_with("local-seere") {
            s -= penalizacion_local;
        }

        // 2) cuota restante: más es mejor.  `None` = cuota no medida: se le
        //    supone una capacidad mediana (100), por debajo de una cuenta con
        //    cuota medida abundante y por encima de una con cuota medida corta.
        let cuota_max = crate::effective_config::f64_de("delegacion.cuota_max_puntos", 1000.0);
        let cuota_supuesta =
            crate::effective_config::f64_de("delegacion.cuota_supuesta_puntos", 100.0);
        s += match acc.remaining_quota {
            Some(q) => (q as f64).min(cuota_max),
            None => cuota_supuesta,
        };

        // 3) coste estimado: menos es mejor (USD → 200 puntos por dólar).
        let coste_puntos =
            crate::effective_config::f64_de("delegacion.coste_puntos_por_usd", 200.0);
        s -= self.effective_cost(acc, task) * coste_puntos;

        // 4) calidad aprendida (EWMA 0..1 → hasta 25 puntos).
        let calidad_puntos = crate::effective_config::f64_de("delegacion.calidad_puntos", 25.0);
        s += self.score(&acc.id) as f64 * calidad_puntos;

        // 5) penalización por fallos recientes y por mal historial.
        let l = self.learning.get(&acc.id);
        let consec = l.map(|x| x.consecutive_failures).unwrap_or(0);
        let rate = l
            .map(|x| {
                if x.attempts == 0 {
                    0.0
                } else {
                    x.failed as f64 / x.attempts as f64
                }
            })
            .unwrap_or(0.0);
        // MEASURED (2026-12-04): the penalty of the failures was a
        // constant; now the knobs decide.
        let fallo_puntos = crate::effective_config::f64_de("delegacion.fallo_puntos", 30.0);
        let tasa_fallo_puntos =
            crate::effective_config::f64_de("delegacion.tasa_fallo_puntos", 15.0);
        s -= consec as f64 * fallo_puntos;
        s -= rate * tasa_fallo_puntos;

        // 6) prioridad declarada por el usuario.
        s += acc.priority as f64;

        s
    }

    /// Coste efectivo de una tarea en una cuenta: 0 USD si la cuenta es
    /// gratuita, el precio de lista si es de pago.
    fn effective_cost(&self, acc: &ProviderAccount, task: &DelegationTask) -> f64 {
        let (i, o) = estimate_task_tokens(task);
        if tier_is_free(&acc.tier) {
            0.0
        } else {
            estimate_cost_usd(&acc.model, i, o)
        }
    }

    /// Registra el resultado de un intento: actualiza la tarea, el
    /// aprendizaje de la cuenta, los tokens, el coste y consume una unidad de
    /// cuota.  Si la tarea no existe, el aprendizaje de la cuenta se guarda
    /// igualmente (no se pierde la señal).
    pub fn record_attempt(&mut self, task_id: &str, attempt: Attempt) {
        let ok = attempt.ok;
        let account = attempt.account.clone();
        let reward = attempt
            .quality_score
            .unwrap_or(if ok { 1.0 } else { 0.0 })
            .clamp(0.0, 1.0);
        let list_cost =
            estimate_cost_usd(&attempt.model, attempt.input_tokens, attempt.output_tokens);
        let free = self
            .account(&account)
            .map(|a| tier_is_free(&a.tier))
            .unwrap_or(false);
        let eff_cost = if free { 0.0 } else { list_cost };

        {
            let l = self.learning.entry(account.clone()).or_default();
            l.attempts += 1;
            if ok {
                l.ok += 1;
                l.consecutive_failures = 0;
            } else {
                l.failed += 1;
                l.consecutive_failures += 1;
            }
            // MEASURED (2026-12-04): the smoothing of the EWMA and
            // the neutral quality were constants; now the knobs decide.
            let alpha = ewma_alpha();
            let prior = quality_prior();
            l.ewma = if l.attempts == 1 {
                prior + alpha * (reward - prior)
            } else {
                l.ewma + alpha * (reward - l.ewma)
            };
            l.input_tokens += attempt.input_tokens as u64;
            l.output_tokens += attempt.output_tokens as u64;
            l.cost_usd += eff_cost;
            l.shadow_cost_usd += list_cost;
        }

        // Consumir cuota: un intento es una petición de la cuenta.
        if let Some(acc) = self.accounts.iter_mut().find(|a| a.id == account) {
            if let Some(q) = acc.remaining_quota.as_mut() {
                if *q > 0 {
                    *q -= 1;
                }
            }
        }

        // Adjuntar a la tarea y actualizar su estado.
        let assigned = Some(account);
        if let Some(t) = self.tasks.iter_mut().find(|t| t.id == task_id) {
            t.assigned_account = assigned;
            t.attempts.push(attempt);
            t.status = if ok {
                "done".into()
            } else if t.attempts.len() < max_attempts() {
                "retry".into()
            } else {
                "failed".into()
            };
        }
    }

    /// EWMA de calidad/éxito de una cuenta (0.0..=1.0).  Una cuenta sin
    /// historial vale [`QUALITY_PRIOR`].
    pub fn score(&self, account: &str) -> f32 {
        match self.learning.get(account) {
            Some(l) if l.attempts > 0 => l.ewma,
            _ => quality_prior(),
        }
    }

    /// El aprendizaje por cuenta en JSON (para persistirlo: sin esto lo
    /// que se aprende se pierde en cada reinicio).
    pub fn learning_json(&self) -> Value {
        let mut out = serde_json::Map::new();
        for (id, l) in &self.learning {
            out.insert(
                id.clone(),
                json!({
                    "attempts": l.attempts,
                    "ok": l.ok,
                    "failed": l.failed,
                    "consecutive_failures": l.consecutive_failures,
                    "ewma": l.ewma,
                    "input_tokens": l.input_tokens,
                    "output_tokens": l.output_tokens,
                    "cost_usd": l.cost_usd,
                    "shadow_cost_usd": l.shadow_cost_usd,
                }),
            );
        }
        Value::Object(out)
    }

    /// Restaura el aprendizaje (lo aprendido en sesiones anteriores).
    ///
    /// MEDIDO (2026-12-03): el motor guardaba los intentos en la cola
    /// pero NO el aprendizaje => lo que aprendia se perdia al reiniciar
    /// y el plan no mejoraba.
    pub fn restaurar_learning(&mut self, v: &Value) {
        let Some(m) = v.as_object() else { return };
        for (id, e) in m {
            let l = self.learning.entry(id.clone()).or_default();
            l.attempts = e["attempts"].as_u64().unwrap_or(0) as u32;
            l.ok = e["ok"].as_u64().unwrap_or(0) as u32;
            l.failed = e["failed"].as_u64().unwrap_or(0) as u32;
            l.consecutive_failures = e["consecutive_failures"].as_u64().unwrap_or(0) as u32;
            l.ewma = e["ewma"].as_f64().unwrap_or(quality_prior() as f64) as f32;
            l.input_tokens = e["input_tokens"].as_u64().unwrap_or(0);
            l.output_tokens = e["output_tokens"].as_u64().unwrap_or(0);
            l.cost_usd = e["cost_usd"].as_f64().unwrap_or(0.0);
            l.shadow_cost_usd = e["shadow_cost_usd"].as_f64().unwrap_or(0.0);
        }
    }
    /// Estadísticas por cuenta.
    pub fn account_stats(&self) -> Vec<AccountStats> {
        self.accounts
            .iter()
            .map(|a| {
                let l = self.learning.get(&a.id);
                let attempts = l.map(|x| x.attempts).unwrap_or(0);
                let ok = l.map(|x| x.ok).unwrap_or(0);
                let failed = l.map(|x| x.failed).unwrap_or(0);
                AccountStats {
                    account: a.id.clone(),
                    provider: a.provider.clone(),
                    tier: a.tier.clone(),
                    model: a.model.clone(),
                    capabilities: a.capabilities.clone(),
                    priority: a.priority,
                    enabled: a.enabled,
                    attempts,
                    ok,
                    failed,
                    consecutive_failures: l.map(|x| x.consecutive_failures).unwrap_or(0),
                    score: self.score(&a.id),
                    success_rate: if attempts == 0 {
                        0.0
                    } else {
                        ok as f32 / attempts as f32
                    },
                    input_tokens: l.map(|x| x.input_tokens).unwrap_or(0),
                    output_tokens: l.map(|x| x.output_tokens).unwrap_or(0),
                    cost_usd: l.map(|x| x.cost_usd).unwrap_or(0.0),
                    shadow_cost_usd: l.map(|x| x.shadow_cost_usd).unwrap_or(0.0),
                    remaining_quota: a.remaining_quota,
                    daily_budget_usd: a.daily_budget_usd,
                    burned: a.remaining_quota == Some(0),
                }
            })
            .collect()
    }

    /// Plan de ejecución de la cola: qué tarea va a qué cuenta, en qué orden
    /// y por qué.  Orden: primero las tareas con deadline (la más próxima
    /// primero) y después las que no lo tienen, por orden de entrada.
    pub fn plan(&self) -> Vec<PlanStep> {
        let mut idx: Vec<usize> = (0..self.tasks.len())
            .filter(|i| is_plannable(&self.tasks[*i].status))
            .collect();
        idx.sort_by(|a, b| {
            let ta = &self.tasks[*a];
            let tb = &self.tasks[*b];
            deadline_key(ta).cmp(&deadline_key(tb)).then(a.cmp(b))
        });

        let mut steps = Vec::with_capacity(idx.len());
        for (n, i) in idx.into_iter().enumerate() {
            let task = &self.tasks[i];
            let (in_tok, out_tok) = estimate_task_tokens(task);
            match self.pick_account(task) {
                Ok(id) => {
                    let acc = self.account(&id).expect("la cuenta devuelta existe");
                    let cost = self.effective_cost(acc, task);
                    steps.push(PlanStep {
                        order: n + 1,
                        task_id: task.id.clone(),
                        kind: task.kind.clone(),
                        account: acc.id.clone(),
                        model: acc.model.clone(),
                        estimated_input_tokens: in_tok,
                        estimated_output_tokens: out_tok,
                        estimated_cost_usd: cost,
                        reason: self.routing_reason(acc, task, cost),
                    });
                }
                Err(e) => steps.push(PlanStep {
                    order: n + 1,
                    task_id: task.id.clone(),
                    kind: task.kind.clone(),
                    account: String::new(),
                    model: String::new(),
                    estimated_input_tokens: in_tok,
                    estimated_output_tokens: out_tok,
                    estimated_cost_usd: 0.0,
                    reason: format!("NO ACCOUNT: {}", e),
                }),
            }
        }
        steps
    }

    /// Razón legible de por qué se eligió una cuenta.
    fn routing_reason(&self, acc: &ProviderAccount, task: &DelegationTask, cost: f64) -> String {
        let free = tier_is_free(&acc.tier);
        let quota = match acc.remaining_quota {
            Some(q) => format!("quota {}", q),
            None => "quota not measured".to_string(),
        };
        let list = estimate_cost_usd(
            &acc.model,
            estimate_task_tokens(task).0,
            estimate_task_tokens(task).1,
        );
        format!(
            "account {} ({} · {}) with {}; effective cost ${:.4} (list ${:.4}); quality {:.2}; priority {}",
            acc.id,
            acc.provider,
            acc.tier,
            quota,
            cost,
            list,
            self.score(&acc.id),
            acc.priority
        ) + if free {
            "; free: the paid one is reserved"
        } else {
            "; paid: only because there is no free alternative"
        }
    }

    /// Estadísticas globales: tokens gastados, coste estimado, tasa de éxito
    /// por cuenta y cuentas quemadas.
    pub fn stats(&self) -> Value {
        let st = self.account_stats();
        let mut input_tokens = 0u64;
        let mut output_tokens = 0u64;
        let mut cost = 0.0f64;
        let mut shadow = 0.0f64;
        let mut attempts = 0u64;
        let mut ok = 0u64;
        let mut by_account = serde_json::Map::new();
        let mut burned: Vec<String> = Vec::new();
        let mut disabled: Vec<String> = Vec::new();
        let mut free_accounts = 0u64;
        let mut paid_accounts = 0u64;

        for a in &st {
            input_tokens += a.input_tokens;
            output_tokens += a.output_tokens;
            cost += a.cost_usd;
            shadow += a.shadow_cost_usd;
            attempts += a.attempts as u64;
            ok += a.ok as u64;
            if a.burned {
                burned.push(a.account.clone());
            }
            if !a.enabled {
                disabled.push(a.account.clone());
            }
            if tier_is_free(&a.tier) {
                free_accounts += 1;
            } else {
                paid_accounts += 1;
            }
            by_account.insert(
                a.account.clone(),
                json!({
                    "provider": a.provider,
                    "tier": a.tier,
                    "model": a.model,
                    "attempts": a.attempts,
                    "ok": a.ok,
                    "failed": a.failed,
                    "success_rate": a.success_rate,
                    "score": a.score,
                    "input_tokens": a.input_tokens,
                    "output_tokens": a.output_tokens,
                    "cost_usd": a.cost_usd,
                    "shadow_cost_usd": a.shadow_cost_usd,
                    "remaining_quota": a.remaining_quota,
                    "burned": a.burned,
                }),
            );
        }

        let mut task_counts: HashMap<&str, u64> = HashMap::new();
        for t in &self.tasks {
            *task_counts.entry(status_bucket(&t.status)).or_insert(0) += 1;
        }
        let get = |k: &str| *task_counts.get(k).unwrap_or(&0);

        json!({
            "tasks": {
                "total": self.tasks.len(),
                "queued": get("queued"),
                "retry": get("retry"),
                "done": get("done"),
                "failed": get("failed"),
            },
            "tokens": {
                "input": input_tokens,
                "output": output_tokens,
                "total": input_tokens + output_tokens,
            },
            "cost_usd": {
                "estimated": cost,
                "shadow_if_paid": shadow,
                "savings": shadow - cost,
            },
            "attempts": {
                "total": attempts,
                "ok": ok,
                "failed": attempts.saturating_sub(ok),
            },
            "success_rate": {
                "overall": if attempts == 0 { 0.0 } else { ok as f64 / attempts as f64 },
                "by_account": Value::Object(by_account),
            },
            "accounts": {
                "total": st.len(),
                "free": free_accounts,
                "paid": paid_accounts,
                "burned": burned,
                "disabled": disabled,
            },
            "queue_depth": self.queue().len(),
        })
    }

    /// Recomendaciones accionables derivadas de las estadísticas.  Es el
    /// "qué corregir" del bucle *delegar → medir → corregir → delegar*.
    /// El BENCHMARK de las cuentas: lo que cuesta de verdad y lo que acierta,
    /// por cuenta y por modo (local, remoto, hibrido).
    ///
    /// MEASURED (2026-12-03, el jefe): "la cuenta hibrida que usa local y
    /// remoto no es gratuita, pero puede ser mas eficiente y economica ... y
    /// se hacen benchmarks a saco en esa forma de funcionamiento concreta".
    ///
    /// El modo se MIDE (el historico dice quien respondio de verdad: el motor
    /// local o el remoto) y el dinero sale del libro REAL de gasto (llamadas,
    /// tokens y USD), nunca de una estimacion.
    pub fn benchmark(&self) -> Value {
        let stats = self.account_stats();
        let gasto = crate::providers::spend_report();
        let mut por_id: std::collections::BTreeMap<String, (u64, u64, f64)> =
            std::collections::BTreeMap::new();
        if let Some(arr) = gasto.get("por_proveedor").and_then(|v| v.as_array()) {
            for p in arr {
                let id = p
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if id.is_empty() {
                    continue;
                }
                por_id.insert(
                    id,
                    (
                        p.get("calls").and_then(|v| v.as_u64()).unwrap_or(0),
                        p.get("tokens_total").and_then(|v| v.as_u64()).unwrap_or(0),
                        p.get("usd").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    ),
                );
            }
        }
        // El modo MEDIDO: quien respondio de verdad.
        let mut servidos: std::collections::BTreeMap<String, std::collections::BTreeSet<String>> =
            std::collections::BTreeMap::new();
        let mut lat: std::collections::BTreeMap<String, (u64, u64)> =
            std::collections::BTreeMap::new();
        for m in &self.measured {
            let servido = m.served_by.trim().to_lowercase();
            let modo = if servido.contains("local") {
                "local"
            } else {
                "remoto"
            };
            servidos
                .entry(m.account_id.clone())
                .or_default()
                .insert(modo.to_string());
            let e = lat.entry(m.account_id.clone()).or_insert((0, 0));
            e.0 = e.0.saturating_add(m.latency_ms);
            e.1 = e.1.saturating_add(1);
        }
        let cuentas = self.accounts();
        let mut por_modo: std::collections::BTreeMap<String, (u64, u64, u64, f64, u64)> =
            std::collections::BTreeMap::new();
        let mut lista: Vec<Value> = Vec::new();
        for s in &stats {
            let declarado = cuentas
                .iter()
                .find(|a| a.id == s.account)
                .map(|a| modo_de_cuenta(a))
                .unwrap_or("remoto");
            let observados = servidos.get(&s.account).cloned().unwrap_or_default();
            let modo = if observados.len() > 1 {
                "hibrido".to_string()
            } else if observados.len() == 1 {
                observados
                    .iter()
                    .next()
                    .cloned()
                    .unwrap_or_else(|| "remoto".to_string())
            } else {
                declarado.to_string()
            };
            let (calls, tokens, usd) = por_id.get(&s.account).copied().unwrap_or((0, 0, 0.0));
            let ok = s.ok as u64;
            let failed = s.failed as u64;
            let (suma_lat, n_lat) = lat.get(&s.account).copied().unwrap_or((0, 0));
            let avg_lat = if n_lat > 0 { suma_lat / n_lat } else { 0 };
            let usd_por_ok = if ok > 0 { usd / ok as f64 } else { usd };
            let e = por_modo.entry(modo.clone()).or_insert((0, 0, 0, 0.0, 0));
            e.0 += calls;
            e.1 += ok;
            e.2 += failed;
            e.3 += usd;
            e.4 += tokens;
            lista.push(json!({
                "account": s.account,
                "provider": s.provider,
                "tier": s.tier,
                "model": s.model,
                "mode": modo,
                "declared_mode": declarado,
                "calls": calls,
                "ok": ok,
                "failed": failed,
                "tokens": tokens,
                "usd": (usd * 1e6).round() / 1e6,
                "usd_per_ok_call": (usd_por_ok * 1e6).round() / 1e6,
                "avg_latency_ms": avg_lat,
                "success_rate": s.success_rate,
            }));
        }
        let modos: Vec<Value> = por_modo
            .iter()
            .map(|(modo, (calls, ok, failed, usd, tokens))| {
                let usd_por_ok = if *ok > 0 { usd / *ok as f64 } else { 0.0 };
                let veredicto = match modo.as_str() {
                    "local" => "free: the local engine costs nothing".to_string(),
                    "hibrido" => format!(
                        "NOT free: it uses the local engine AND the remote one: ${:.4} in total, ${:.4} per successful call",
                        usd, usd_por_ok
                    ),
                    _ => format!(
                        "remote: ${:.4} in total, ${:.4} per successful call",
                        usd, usd_por_ok
                    ),
                };
                json!({
                    "mode": modo,
                    "calls": calls,
                    "ok": ok,
                    "failed": failed,
                    "tokens": tokens,
                    "usd": (usd * 1e6).round() / 1e6,
                    "usd_per_ok_call": (usd_por_ok * 1e6).round() / 1e6,
                    "verdict": veredicto,
                })
            })
            .collect();
        json!({
            "ok": true,
            "accounts": lista,
            "modes": modos,
            "measured_calls": self.measured.len(),
            "note": "the mode is measured (who answered), the money is the real ledger",
        })
    }

    pub fn adjustments(&self) -> Vec<Adjustment> {
        let st = self.account_stats();
        let mut out: Vec<Adjustment> = Vec::new();

        // 1) Cuentas quemadas: apagarlas hasta el reset de cuota.
        for a in st.iter().filter(|a| a.burned) {
            out.push(Adjustment {
                account: a.account.clone(),
                action: AdjustmentAction::Disable,
                reason: format!(
                    "the provider quota is exhausted (credits): disable it until the reset ({} attempt(s) recorded)",
                    a.attempts
                ),
            });
        }

        // 2) Cuentas gratuitas oídas sin uso: activarlas para repartir carga.
        for a in st
            .iter()
            .filter(|a| !a.enabled && tier_is_free(&a.tier) && a.attempts == 0 && !a.burned)
        {
            out.push(Adjustment {
                account: a.account.clone(),
                action: AdjustmentAction::Enable,
                reason: "unused free account: enable it to spread the load and save tokens".into(),
            });
        }

        // 3) Mal historial: bajar prioridad.
        //
        // MEASURED (2026-12-04): the steps and the ceiling of the
        // priority were constants; now the knobs decide.
        let techo = max_priority();
        let baja_historial =
            crate::effective_config::u64_de("delegacion.prioridad_baja_historial", 15)
                .min(i32::MAX as u64) as i32;
        for a in st
            .iter()
            .filter(|a| a.attempts >= 3 && a.success_rate < 0.5 && !a.burned)
        {
            let p = a.priority.saturating_sub(baja_historial).max(-techo);
            out.push(Adjustment {
                account: a.account.clone(),
                action: AdjustmentAction::SetPriority(p),
                reason: format!(
                    "success rate {:.0}% after {} attempts: lower the priority to {}",
                    a.success_rate * 100.0,
                    a.attempts,
                    p
                ),
            });
        }

        // 4) Buen historial y cuota: subir prioridad (rebalanceo).
        let sube_historial =
            crate::effective_config::u64_de("delegacion.prioridad_sube_historial", 10)
                .min(i32::MAX as u64) as i32;
        for a in st
            .iter()
            .filter(|a| a.attempts >= 3 && a.success_rate >= 0.9 && !a.burned)
        {
            let p = a.priority.saturating_add(sube_historial).min(techo);
            out.push(Adjustment {
                account: a.account.clone(),
                action: AdjustmentAction::SetPriority(p),
                reason: format!(
                    "success rate {:.0}% after {} attempts with a healthy quota: raise the priority to {}",
                    a.success_rate * 100.0,
                    a.attempts,
                    p
                ),
            });
        }

        // 5) Presupuesto diario excedido: bajarlo.
        for a in st
            .iter()
            .filter(|a| a.daily_budget_usd > 0.0 && a.cost_usd > a.daily_budget_usd)
        {
            // MEASURED (2026-12-04): the reduction of the budget of an
            // account over its limit was a constant; now the knob decides.
            let factor =
                crate::effective_config::f64_de("delegacion.presupuesto_reduccion_factor", 0.5);
            let b = (a.daily_budget_usd * factor).max(0.0);
            out.push(Adjustment {
                account: a.account.clone(),
                action: AdjustmentAction::SetBudgetUsd(b),
                reason: format!(
                    "spend ${:.4} over the daily budget ${:.4}: lower the budget to ${:.4}",
                    a.cost_usd, a.daily_budget_usd, b
                ),
            });
        }

        // 6) Rebalanceo: si hay una cuenta gratuita con las mismas
        //    capacidades que una de pago que ya se ha usado, relegar la de pago.
        for a in st
            .iter()
            .filter(|a| !tier_is_free(&a.tier) && a.attempts > 0)
        {
            let free_alt = st.iter().any(|f| {
                f.account != a.account
                    && tier_is_free(&f.tier)
                    && f.enabled
                    && !f.burned
                    && f.capabilities
                        .iter()
                        .any(|c| a.capabilities.iter().any(|ac| norm_cap(ac) == norm_cap(c)))
            });
            if free_alt {
                let baja_pagada =
                    crate::effective_config::u64_de("delegacion.prioridad_baja_pagada", 20)
                        .min(i32::MAX as u64) as i32;
                let p = a.priority.saturating_sub(baja_pagada).max(-techo);
                out.push(Adjustment {
                    account: a.account.clone(),
                    action: AdjustmentAction::SetPriority(p),
                    reason: format!(
                        "there is a free account with the same capabilities: demote the paid one (priority {})",
                        p
                    ),
                });
            }
        }

        // 7) HIBRIDO: no es gratis (MEDIDO, no supuesto).
        //
        // MEASURED (2026-12-03, el jefe): "la cuenta hibrida que usa local
        // y remoto no es gratuita, pero puede ser mas eficiente y economica".
        // Con las MEDIDAS: si la cuenta hibrida acierta menos del 80% y ha
        // gastado dinero de verdad, baja su prioridad (NO se apaga: puede
        // ser la unica que funciona).
        {
            let gasto = crate::providers::spend_report();
            let mut usd_por_cuenta: std::collections::BTreeMap<String, f64> =
                std::collections::BTreeMap::new();
            if let Some(arr) = gasto.get("por_proveedor").and_then(|v| v.as_array()) {
                for p in arr {
                    let id = p
                        .get("id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let usd = p.get("usd").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    if !id.is_empty() && usd > 0.0 {
                        usd_por_cuenta.insert(id, usd);
                    }
                }
            }
            let cuentas = self.accounts();
            for a in st
                .iter()
                .filter(|a| a.attempts >= 3 && a.success_rate < 0.8)
            {
                let Some(cuenta) = cuentas.iter().find(|c| c.id == a.account) else {
                    continue;
                };
                let modo = modo_de_cuenta(cuenta);
                if modo != "hibrido" {
                    continue;
                }
                let usd = usd_por_cuenta.get(&a.account).copied().unwrap_or(0.0);
                if usd <= 0.0 {
                    continue;
                }
                let baja_hibrida =
                    crate::effective_config::u64_de("delegacion.prioridad_baja_hibrida", 10)
                        .min(i32::MAX as u64) as i32;
                let p = a.priority.saturating_sub(baja_hibrida).max(-techo);
                out.push(Adjustment {
                    account: a.account.clone(),
                    action: AdjustmentAction::SetPriority(p),
                    reason: format!(
                        "the hybrid account (local + remote) is NOT free: ${:.4} spent and a {:.0}% success rate: lower the priority to {}",
                        usd,
                        a.success_rate * 100.0,
                        p
                    ),
                });
            }
        }

        // Tope de recomendaciones para no ahogar al usuario.
        //
        // MEASURED (2026-12-04): the number of recommendations was a
        // constant; now the knob decides.
        out.truncate(crate::effective_config::u64_de("delegacion.max_ajustes", 32) as usize);
        out
    }

    /// Aplica las recomendaciones validando cada una.  Es **todo o nada**:
    /// si alguna ajuste es inválido, no se aplica ninguno y se devuelve el
    /// error.
    ///
    /// MEASURED (2026-12-04): the adjustments were applied ALWAYS (the
    /// background cycle of main.rs applies them every `delegacion.ciclo_min`
    /// minutes), so the knob `delegacion.auto_aplicar` was decoration.  Now
    /// the engine asks first: with the knob off it does NOT change the
    /// accounts by itself and says why.
    pub fn apply_adjustments(&mut self, adj: &[Adjustment]) -> Result<(), String> {
        if !auto_apply_enabled() {
            return Err(
                "the automatic application of the delegation is off (delegacion.auto_aplicar): \
                 no adjustment was applied"
                    .to_string(),
            );
        }
        self.apply_adjustments_manual(adj)
    }

    /// Applies the adjustments that the OWNER asks for (the button of the UI).
    ///
    /// MEASURED (2026-12-04): the knob `delegacion.auto_aplicar` only stops
    /// the AUTOMATIC cycle; it blocked the manual button too, because both
    /// went through the same method.
    pub fn apply_adjustments_manual(&mut self, adj: &[Adjustment]) -> Result<(), String> {
        // Fase 1: validar (sin tocar nada).
        for a in adj {
            if !self.accounts.iter().any(|x| x.id == a.account) {
                return Err(format!("cuenta desconocida: {}", a.account));
            }
            match &a.action {
                AdjustmentAction::SetPriority(p) => {
                    // MEASURED (2026-12-04): the range of the priority
                    // was a constant; now the knob decides.
                    let techo = max_priority();
                    if *p < -techo || *p > techo {
                        return Err(format!(
                            "prioridad fuera de rango ({}): debe estar entre -{} y {}",
                            p, techo, techo
                        ));
                    }
                }
                AdjustmentAction::SetBudgetUsd(b) => {
                    // MEASURED (2026-12-04): the ceiling of the budget
                    // was a constant; now the knob decides.
                    let techo = max_daily_budget_usd();
                    if !b.is_finite() || *b < 0.0 || *b > techo {
                        return Err(format!(
                            "presupuesto inválido ({}): debe estar entre 0.0 y {}",
                            b, techo
                        ));
                    }
                }
                AdjustmentAction::SetModel(m) => {
                    if m.trim().is_empty() {
                        return Err("modelo vacío".to_string());
                    }
                }
                AdjustmentAction::Enable | AdjustmentAction::Disable => {}
            }
        }
        // Fase 2: aplicar.
        for a in adj {
            if let Some(acc) = self.accounts.iter_mut().find(|x| x.id == a.account) {
                match &a.action {
                    AdjustmentAction::Enable => acc.enabled = true,
                    AdjustmentAction::Disable => acc.enabled = false,
                    AdjustmentAction::SetPriority(p) => acc.priority = *p,
                    AdjustmentAction::SetBudgetUsd(b) => acc.daily_budget_usd = *b,
                    AdjustmentAction::SetModel(m) => acc.model = m.clone(),
                }
            }
        }
        Ok(())
    }
}

fn is_plannable(status: &str) -> bool {
    matches!(
        status.trim().to_lowercase().as_str(),
        "" | "queued" | "pending" | "retry" | "running"
    )
}

fn status_bucket(status: &str) -> &'static str {
    match status.trim().to_lowercase().as_str() {
        "queued" | "pending" | "" => "queued",
        "retry" | "running" => "retry",
        "done" | "ok" | "success" => "done",
        _ => "failed",
    }
}

/// Clave de ordenación por deadline: las tareas con deadline van primero (la
/// más próxima primero); las que no lo tienen, al final.
fn deadline_key(task: &DelegationTask) -> (u8, String) {
    match &task.deadline {
        Some(d) if !d.trim().is_empty() => (0, d.trim().to_string()),
        _ => (1, String::new()),
    }
}

// ─────────────────────────────────────────────────────────────────────────────
/// Ruta del fichero de estado del motor de delegación.
/// Reconstruye el motor desde el estado guardado.
///
/// Los intentos se reproducen con `record_attempt` (el aprendizaje es el
/// mismo que en vivo) y la cuota se compensa para no descontarla dos
/// veces.  El aprendizaje persistido se restaura DESPUÉS (si no, lo
/// aprendido se pisaria con la reconstruccion).
pub fn motor_desde_estado(state: &Value) -> DelegateEngine {
    let mut accounts: Vec<ProviderAccount> = state
        .get("accounts")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| serde_json::from_value::<ProviderAccount>(x.clone()).ok())
                .collect()
        })
        .unwrap_or_default();

    let mut consumed: HashMap<String, u32> = HashMap::new();
    if let Some(tasks) = state.get("tasks").and_then(|v| v.as_array()) {
        for t in tasks {
            if let Some(attempts) = t.get("attempts").and_then(|v| v.as_array()) {
                for a in attempts {
                    let acc = a.get("account").and_then(|v| v.as_str()).unwrap_or("");
                    if !acc.is_empty() {
                        *consumed.entry(acc.to_string()).or_insert(0) += 1;
                    }
                }
            }
        }
    }
    for a in accounts.iter_mut() {
        if let Some(q) = a.remaining_quota {
            a.remaining_quota = Some(q.saturating_add(consumed.get(&a.id).copied().unwrap_or(0)));
        }
    }

    let mut engine = DelegateEngine::new(accounts);
    if let Some(tasks) = state.get("tasks").and_then(|v| v.as_array()) {
        for t in tasks {
            let Ok(mut task) = serde_json::from_value::<DelegationTask>(t.clone()) else {
                continue;
            };
            let attempts = std::mem::take(&mut task.attempts);
            let id = task.id.clone();
            engine.submit(task);
            for a in attempts {
                engine.record_attempt(&id, a);
            }
        }
    }
    if let Some(l) = state.get("learning") {
        engine.restaurar_learning(l);
    }
    engine
}

/// Serializa el motor en el estado que se guarda.
pub fn estado_desde_motor(engine: &DelegateEngine) -> Value {
    json!({
        "version": 2,
        "updated_at": crate::util_text::now_iso(),
        "accounts": engine.accounts(),
        "tasks": engine.tasks(),
        "learning": engine.learning_json(),
        // MEASURED (2026-12-03): el benchmark se PERSISTE: sin el, al
        // reiniciar se pierden las medidas y el motor volveria a empezar de
        // cero (que es como se mide mal).
        "benchmark": engine.benchmark(),
    })
}

/// Las capacidades que pide un tipo de trabajo (para el plan).
pub fn capacidades_del_trabajo(kind: &str) -> Vec<String> {
    let k = kind.trim().to_lowercase();
    if k.contains("code") || k.contains("improve") || k.contains("review") || k.contains("fix") {
        vec!["code".to_string(), "writing".to_string()]
    } else if k.contains("digest") || k.contains("summary") {
        vec!["summary".to_string()]
    } else if k.contains("research") || k.contains("search") || k.contains("scrape") {
        vec!["research".to_string()]
    } else {
        vec!["writing".to_string(), "summary".to_string()]
    }
}

/// Encola un trabajo REAL en el motor de delegación.
///
/// MEDIDO (2026-12-03): el plan de distribución salía SIEMPRE vacío porque
/// la cola del motor no recibía los trabajos reales (los que entran por
/// `POST /api/v2/trabajos`).  Ahora cada trabajo se encola también en el
/// motor => el plan dice a qué cuenta iría cada uno, según cuota, coste y
/// tipo de tarea.
pub fn encolar_trabajo(id: &str, kind: &str, payload: &Value) {
    let Some(estado) = cargar_estado() else {
        return;
    };
    let mut engine = motor_desde_estado(&estado);
    let prompt = payload
        .get("prompt")
        .and_then(|v| v.as_str())
        .or_else(|| payload.get("texto").and_then(|v| v.as_str()))
        .or_else(|| payload.get("descripcion").and_then(|v| v.as_str()))
        .unwrap_or(kind)
        .to_string();
    let tarea = DelegationTask {
        id: format!("job-{id}"),
        // MEASURED (2026-12-04): the prompt of a delegated task was
        // cut at 4000 characters; now the knob decides.
        prompt: prompt
            .chars()
            .take(
                crate::effective_config::u64_de("delegacion.prompt_max_caracteres", 4000) as usize,
            )
            .collect(),
        kind: kind.to_string(),
        required_capabilities: capacidades_del_trabajo(kind),
        max_tokens: 1024,
        deadline: None,
        status: "queued".to_string(),
        attempts: Vec::new(),
        assigned_account: None,
    };
    engine.submit(tarea);
    guardar_estado(&engine);
}

/// Cierra un trabajo en el motor de delegación (ok o fallo).
///
/// Es lo que hace que el plan y el aprendizaje reflejen lo que DE VERDAD
/// se hizo (no sólo lo que se planificó).
pub fn cerrar_trabajo(id: &str, kind: &str, ok: bool, error: Option<&str>) {
    let Some(estado) = cargar_estado() else {
        return;
    };
    let mut engine = motor_desde_estado(&estado);
    let tid = format!("job-{id}");
    let cuenta = engine
        .task(&tid)
        .and_then(|t| t.assigned_account.clone())
        .or_else(|| {
            // Sin cuenta asignada: la que el plan eligió ahora mismo.
            let t = DelegationTask {
                id: tid.clone(),
                prompt: String::new(),
                kind: kind.to_string(),
                required_capabilities: capacidades_del_trabajo(kind),
                max_tokens: 1024,
                deadline: None,
                status: "queued".to_string(),
                attempts: Vec::new(),
                assigned_account: None,
            };
            engine.pick_account(&t).ok()
        })
        .unwrap_or_default();
    let modelo = engine
        .account(&cuenta)
        .map(|a| a.model.clone())
        .unwrap_or_default();
    let intento = Attempt {
        account: cuenta,
        model: modelo,
        started_at: crate::util_text::now_iso(),
        finished_at: Some(crate::util_text::now_iso()),
        ok,
        input_tokens: 0,
        output_tokens: 0,
        error: error.map(|e| e.to_string()),
        quality_score: None,
    };
    engine.record_attempt(&tid, intento);
    guardar_estado(&engine);
}

/// Carga el estado del motor (si existe).
pub fn cargar_estado() -> Option<Value> {
    let txt = std::fs::read_to_string(ruta_estado()).ok()?;
    serde_json::from_str::<Value>(&txt).ok()
}

/// Guarda el estado del motor.
pub fn guardar_estado(engine: &DelegateEngine) {
    let nuevo = estado_desde_motor(engine);
    let cuerpo = serde_json::to_string_pretty(&nuevo).unwrap_or_default();
    let _ = crate::util_fs::write_atomic(&ruta_estado(), cuerpo.as_bytes(), 0o600);
}
/// Registra un intento REAL (una llamada a un proveedor) en el motor.
///
/// MEDIDO (2026-12-03): el motor no recibía NINGÚN intento real => no
/// aprendía nada (la EWMA se quedaba en el valor inicial y los ajustes
/// nunca se disparaban).  Aquí cada llamada real cuenta.
pub fn registrar_intento(
    account: &str,
    model: &str,
    input_tokens: u32,
    output_tokens: u32,
    ok: bool,
    error: Option<&str>,
) {
    let ruta = ruta_estado();
    let Ok(texto) = std::fs::read_to_string(&ruta) else {
        return; // el motor no esta desplegado todavia
    };
    let Ok(estado) = serde_json::from_str::<Value>(&texto) else {
        return;
    };
    let mut engine = motor_desde_estado(&estado);
    let intento = Attempt {
        account: account.to_string(),
        model: model.to_string(),
        started_at: crate::util_text::now_iso(),
        finished_at: Some(crate::util_text::now_iso()),
        ok,
        input_tokens,
        output_tokens,
        error: error.map(|e| e.to_string()),
        quality_score: None,
    };
    // La tarea "live" recoge los intentos que no vienen de la cola.
    engine.record_attempt("live", intento);
    let nuevo = estado_desde_motor(&engine);
    let cuerpo = serde_json::to_string_pretty(&nuevo).unwrap_or_default();
    let _ = crate::util_fs::write_atomic(&ruta, cuerpo.as_bytes(), 0o600);
}
pub fn ruta_estado() -> std::path::PathBuf {
    std::path::PathBuf::from(crate::cockpit_server::state_dir()).join("delegate_state.json")
}

/// Las cuentas del motor, construidas desde el vault REAL de proveedores.
///
/// MEDIDO (2026-12-03): la vista de delegación decía "not deployed"
/// (el fichero `delegate_state.json` NUNCA se creaba) mientras el vault
/// tenía el catálogo entero de cuentas.  Ahora las cuentas salen del vault
/// real y llevan la CUOTA medida (una cuenta en pausa queda quemada:
/// `remaining_quota = 0`) y el GASTO real de cada una.
pub fn cuentas_del_vault(vault: &Value, gasto: &Value) -> Vec<ProviderAccount> {
    let mut cuentas = accounts_from_redacted(vault, "");
    let estados = crate::quota_guard::estado(None);
    let gasto_por_id: std::collections::HashMap<String, Value> = gasto
        .get("por_proveedor")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    x.get("id")
                        .and_then(|i| i.as_str())
                        .map(|i| (i.to_string(), x.clone()))
                })
                .collect()
        })
        .unwrap_or_default();
    // MEDIDO (2026-12-03, movil): el vault sobrescribe el tier con
    // "configured" o "custom" cuando el usuario pega una key, y
    // `accounts_from_redacted` degrade lo que no conoce a "paid" => los
    // proveedores GRATUITOS (google-ai-studio, groq-free, zai-glm-free,
    // keyless) parecian de PAGO y el motor habria gastado dinero.  El tier
    // REAL lo sabe el catalogo.
    let catalogo = crate::provider_catalog::catalog_v13_1();
    for cuenta in cuentas.iter_mut() {
        if let Some(p) = catalogo.iter().find(|p| p.id == cuenta.id) {
            let t = p.tier.trim().to_lowercase();
            cuenta.tier = match t.as_str() {
                "offline" => "local".to_string(),
                "free" | "trial" | "family" | "subscription" | "paid" | "prepaid" | "local"
                | "keyless" => t,
                _ => cuenta.tier.clone(),
            };
        }
    }
    let limite_global = crate::providers::daily_budget_snapshot()
        .get("limit_usd")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    // MEASURED (2026-12-04): the delegation had NO budget of its own (it
    // used the global provider budget), so the knob was decoration.  Now it
    // caps the delegation (never above the global one); 0 means "no cap of
    // its own", which is what the code REALLY did.
    let tope_delegacion = crate::effective_config::f64_de("delegacion.presupuesto_diario_usd", 0.0);
    let limite = if tope_delegacion > 0.0 {
        limite_global.min(tope_delegacion)
    } else {
        limite_global
    };
    let pagadas = cuentas
        .iter()
        .filter(|a| !tier_is_free(&a.tier))
        .count()
        .max(1) as f64;
    for cuenta in cuentas.iter_mut() {
        // 1) La cuota medida.
        //
        // MEDIDO (2026-12-03, móvil): una PAUSA de una cuenta keyless (o
        // local) es un LÍMITE DE TASA temporal, no unos créditos quemados:
        // si se marcara como quemada, el motor la desactivaría para
        // siempre.  Sólo las cuentas de PAGO se queman (ahí los créditos
        // sí se acaban); las keyless se reprimen y esperan al reset.
        let en_pausa = estados
            .iter()
            .find(|e| e.provider == cuenta.id)
            .map(|e| e.nivel != crate::quota_guard::Nivel::Normal)
            .unwrap_or(false);
        let de_pago = !tier_is_free(&cuenta.tier);
        cuenta.remaining_quota = if en_pausa && de_pago { Some(0) } else { None };
        if en_pausa && !de_pago {
            // MEASURED (2026-12-04): the step and the ceiling of the
            // priority were constants; now the knobs decide.
            let baja_pausa = crate::effective_config::u64_de("delegacion.prioridad_baja_pagada", 20)
                .min(i32::MAX as u64) as i32;
            let techo = crate::delegate::max_priority();
            cuenta.priority = cuenta.priority.saturating_sub(baja_pausa).max(-techo);
            cuenta.notes = if cuenta.notes.is_empty() {
                "cuota en pausa (limite de tasa): se espera al reset".to_string()
            } else {
                format!("{} · cuota en pausa (limite de tasa)", cuenta.notes)
            };
        }
        // 2) El presupuesto diario: el tope global se reparte entre las
        //    cuentas de pago (las gratuitas no gastan).
        if !tier_is_free(&cuenta.tier) && limite > 0.0 {
            cuenta.daily_budget_usd = (limite / pagadas).max(0.01);
        }
        // 3) Las capacidades: las de siempre + "code" para los modelos
        //    que programan.
        if modelo_programa(&cuenta.model) || modelo_programa(&cuenta.provider) {
            if !cuenta.capabilities.iter().any(|c| c == "code") {
                cuenta.capabilities.push("code".to_string());
            }
        }
        // 4) El gasto real, en las notas (la UI lo enseña).
        if let Some(g) = gasto_por_id.get(&cuenta.id) {
            let usd = g.get("usd").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let llamadas = g.get("calls").and_then(|v| v.as_u64()).unwrap_or(0);
            let tokens = g.get("tokens_total").and_then(|v| v.as_u64()).unwrap_or(0);
            cuenta.notes = format!("gasto ${usd:.4} · {llamadas} llamada(s) · {tokens} tokens");
        }
    }
    cuentas
}

/// ¿Este modelo sirve para PROGRAMAR? (para la capacidad "code").
pub fn modelo_programa(modelo: &str) -> bool {
    let m = modelo.trim().to_lowercase();
    if m.is_empty() {
        return false;
    }
    const CLAVES: &[&str] = &[
        "gpt-5",
        "gpt-4.1",
        "gpt-4o",
        "o3",
        "o4",
        "codex",
        "claude-",
        "deepseek",
        "qwen",
        "minimax-m3",
        "kimi-k",
        "codestral",
        "devstral",
        "sonnet",
        "opus",
        "haiku",
    ];
    CLAVES.iter().any(|k| m.contains(k))
}
// Importación / exportación JSON de cuentas
// ─────────────────────────────────────────────────────────────────────────────

/// Tiers admitidos al importar cuentas.
pub const VALID_TIERS: &[&str] = &[
    "free",
    "trial",
    "family",
    "subscription",
    "paid",
    "prepaid",
    "local",
    "keyless",
];

/// Exporta las cuentas a JSON (pretty).  Formato:
/// `{"version": 1, "accounts": [ ... ]}`.
pub fn save_accounts(accounts: &[ProviderAccount]) -> String {
    let payload = json!({
        "version": 1,
        "accounts": accounts,
    });
    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string())
}

/// Importa cuentas desde JSON con **validación estricta**.
///
/// Acepta un array plano `[ ... ]` o un objeto `{"accounts": [ ... ]}`.
/// Rechaza: campos obligatorios vacíos, `id` duplicados, cuotas negativas o
/// no enteras, presupuestos negativos o por encima de
/// [`MAX_DAILY_BUDGET_USD`], prioridades fuera de rango, `enabled` que no sea
/// booleano y capacidades vacías.
pub fn load_accounts(json_str: &str) -> Result<Vec<ProviderAccount>, String> {
    let root: Value =
        serde_json::from_str(json_str).map_err(|e| format!("JSON inválido: {}", e))?;
    let arr = match &root {
        Value::Array(a) => a.clone(),
        Value::Object(o) => match o.get("accounts") {
            Some(Value::Array(a)) => a.clone(),
            Some(_) => return Err("\"accounts\" debe ser un array".into()),
            None => return Err("falta el array \"accounts\"".into()),
        },
        _ => return Err("la raíz debe ser un array o un objeto con \"accounts\"".into()),
    };
    if arr.is_empty() {
        return Err("no hay cuentas en el JSON".into());
    }

    let mut out: Vec<ProviderAccount> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for (i, v) in arr.iter().enumerate() {
        let obj = v
            .as_object()
            .ok_or_else(|| format!("cuenta {}: no es un objeto JSON", i))?;

        let id = req_str(obj, "id", i)?;
        if id.len() > 64 {
            return Err(format!("cuenta {}: \"id\" demasiado largo (>64)", i));
        }
        if !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' || c == ':')
        {
            return Err(format!(
                "cuenta {}: \"id\" con caracteres no permitidos (solo [A-Za-z0-9._:-])",
                i
            ));
        }
        if !seen.insert(id.clone()) {
            return Err(format!("cuenta {}: \"id\" duplicado ({})", i, id));
        }

        let provider = req_str(obj, "provider", i)?;
        let model = req_str(obj, "model", i)?;

        let tier = match obj.get("tier") {
            Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_lowercase(),
            Some(Value::String(_)) => {
                return Err(format!("cuenta {}: \"tier\" vacío", i));
            }
            Some(_) => return Err(format!("cuenta {}: \"tier\" debe ser texto", i)),
            None => return Err(format!("cuenta {}: falta el campo obligatorio \"tier\"", i)),
        };
        if !VALID_TIERS.contains(&tier.as_str()) {
            return Err(format!(
                "cuenta {}: \"tier\" inválido ({:?}), válidos: {:?}",
                i, tier, VALID_TIERS
            ));
        }

        let mut capabilities = Vec::new();
        match obj.get("capabilities") {
            Some(Value::Array(a)) => {
                for c in a {
                    let s = c
                        .as_str()
                        .ok_or_else(|| format!("cuenta {}: capacidades no textuales", i))?;
                    if s.trim().is_empty() {
                        return Err(format!("cuenta {}: capacidad vacía", i));
                    }
                    capabilities.push(s.trim().to_lowercase());
                }
            }
            Some(_) => return Err(format!("cuenta {}: \"capabilities\" debe ser un array", i)),
            None => {}
        }

        let remaining_quota = match obj.get("remaining_quota") {
            Some(Value::Null) | None => None,
            Some(Value::Number(n)) => {
                let q = n.as_i64().ok_or_else(|| {
                    format!("cuenta {}: \"remaining_quota\" debe ser un entero", i)
                })?;
                if q < 0 {
                    return Err(format!(
                        "cuenta {}: \"remaining_quota\" negativo ({})",
                        i, q
                    ));
                }
                Some(q as u32)
            }
            Some(_) => {
                return Err(format!(
                    "cuenta {}: \"remaining_quota\" debe ser un entero o null",
                    i
                ))
            }
        };

        let daily_budget_usd = match obj.get("daily_budget_usd") {
            Some(Value::Null) | None => 0.0,
            Some(Value::Number(n)) => {
                let b = n
                    .as_f64()
                    .ok_or_else(|| format!("cuenta {}: \"daily_budget_usd\" inválido", i))?;
                if !b.is_finite() {
                    return Err(format!("cuenta {}: \"daily_budget_usd\" no finito", i));
                }
                if b < 0.0 {
                    return Err(format!("cuenta {}: presupuesto negativo ({})", i, b));
                }
                // MEASURED (2026-12-04): the ceiling of the budget was
                // a constant; now the knob decides.
                let techo = max_daily_budget_usd();
                if b > techo {
                    return Err(format!(
                        "cuenta {}: presupuesto ${:.2} por encima del techo ${:.2}",
                        i, b, techo
                    ));
                }
                b
            }
            Some(_) => {
                return Err(format!(
                    "cuenta {}: \"daily_budget_usd\" debe ser un número",
                    i
                ))
            }
        };

        let priority = match obj.get("priority") {
            Some(Value::Null) | None => 0,
            Some(Value::Number(n)) => {
                let p = n
                    .as_i64()
                    .ok_or_else(|| format!("cuenta {}: \"priority\" debe ser un entero", i))?;
                // MEASURED (2026-12-04): the range of the priority was
                // a constant; now the knob decides.
                let techo = max_priority();
                if p < -(techo as i64) || p > techo as i64 {
                    return Err(format!(
                        "cuenta {}: prioridad {} fuera de rango ({}..={})",
                        i,
                        p,
                        -(techo as i64),
                        techo
                    ));
                }
                p as i32
            }
            Some(_) => return Err(format!("cuenta {}: \"priority\" debe ser un entero", i)),
        };

        let enabled = match obj.get("enabled") {
            Some(Value::Null) | None => true,
            Some(Value::Bool(b)) => *b,
            Some(_) => return Err(format!("cuenta {}: \"enabled\" debe ser booleano", i)),
        };

        let notes = match obj.get("notes") {
            Some(Value::Null) | None => String::new(),
            Some(Value::String(s)) => s.clone(),
            Some(_) => return Err(format!("cuenta {}: \"notes\" debe ser texto", i)),
        };

        // Modo y ruta de la credencial: **nunca** la credencial.  La ruta se
        // valida como ruta para que nadie cuelgue ahí un secreto.
        let auth_kind = match obj.get("auth_kind") {
            Some(Value::Null) | None => String::new(),
            Some(Value::String(s)) => s.trim().to_lowercase(),
            Some(_) => return Err(format!("cuenta {}: \"auth_kind\" debe ser texto", i)),
        };
        let auth_ref = match obj.get("auth_ref") {
            Some(Value::Null) | None => String::new(),
            Some(Value::String(s)) => {
                let t = s.trim().to_string();
                if !t.is_empty() && !t.starts_with('/') {
                    return Err(format!(
                        "cuenta {}: \"auth_ref\" debe ser una ruta de fichero (empieza por '/')",
                        i
                    ));
                }
                if t.chars().any(|c| c.is_whitespace()) {
                    return Err(format!(
                        "cuenta {}: \"auth_ref\" con espacios: ahí no va una credencial, va una ruta",
                        i
                    ));
                }
                t
            }
            Some(_) => return Err(format!("cuenta {}: \"auth_ref\" debe ser texto", i)),
        };

        out.push(ProviderAccount {
            id,
            provider,
            tier,
            model,
            capabilities,
            remaining_quota,
            daily_budget_usd,
            priority,
            enabled,
            notes,
            // MEASURED (2026-12-04, el jefe): el modo puede estar DECLARADO
            // en el vault (se elige por modelo); si no, se deriva como antes.
            modo: {
                let declarado = obj
                    .get("modo")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .trim()
                    .to_lowercase();
                if declarado.is_empty() {
                    modo_de(&auth_kind).to_string()
                } else if declarado == "hybrid" {
                    "hibrido".to_string()
                } else {
                    declarado
                }
            },
            auth_kind,
            auth_ref,
        });
    }

    Ok(out)
}

fn req_str(
    obj: &serde_json::Map<String, Value>,
    field: &str,
    idx: usize,
) -> Result<String, String> {
    match obj.get(field) {
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(s.trim().to_string()),
        Some(Value::String(_)) => Err(format!("cuenta {}: \"{}\" vacío", idx, field)),
        Some(_) => Err(format!("cuenta {}: \"{}\" debe ser texto", idx, field)),
        None => Err(format!(
            "cuenta {}: falta el campo obligatorio \"{}\"",
            idx, field
        )),
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Inventario real de cuentas (P1.3 + P1.8)
// ─────────────────────────────────────────────────────────────────────────────
//
// El enrutado sólo es tan bueno como el inventario que conoce: sin saber qué
// cuentas gratuitas existen, "enrutar a la cuenta gratuita adecuada" es una
// frase.  Este cargador traduce un inventario **de cuentas** (proveedor, nº de
// cuentas, capacidades) en [`ProviderAccount`]s listas para el motor.
//
// Regla dura: el inventario **nunca** lleva secretos.  Los tokens/cookies se
// quedan en el almacén privado (fuera del repo) y aquí sólo se cuenta cuántas
// cuentas hay de cada proveedor.  Si el inventario trae un campo con pinta de
// credencial, el cargador lo rechaza en vez de propagarlo.

/// Modelo por defecto **gratuito** de cada proveedor conocido.
///
/// Si el modelo no está en esta tabla, el inventario tiene que traerlo
/// explícito: enrutar a ciegas a un proveedor desconocido es exactamente el
/// fallo que este módulo quiere evitar.
pub const DEFAULT_FREE_MODEL: &[(&str, &str)] = &[
    ("kimi", "kimi-k3"),
    ("moonshot", "kimi-k3"),
    ("minimax", "minimax-m3"),
    ("deepseek", "deepseek-chat"),
    ("chatgpt", "gpt-5.6-sol"),
    ("openai", "gpt-5.6-sol"),
    ("gemini", "gemini-3-flash"),
    ("google", "gemini-3-flash"),
    ("claude", "claude-sonnet-5.5"),
    ("anthropic", "claude-sonnet-5.5"),
];

/// Campos cuyo nombre delata una credencial: el inventario no debe traerlos.
pub const SECRET_FIELD_NAMES: &[&str] = &[
    "token",
    "tokens",
    "password",
    "passwd",
    "secret",
    "api_key",
    "apikey",
    "cookie",
    "cookies",
    "authorization",
    "auth",
    "session_key",
    "refresh_token",
    "access_token",
    "bearer",
    "private_key",
    "credential",
    "credentials",
];

/// Un proveedor del inventario y cuántas cuentas suyas hay.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AccountSeed {
    /// Proveedor (`kimi`, `deepseek`, ...).
    pub provider: String,
    /// Cuántas cuentas hay de este proveedor.
    pub count: u32,
    /// Nivel de las cuentas (`free` por defecto).
    #[serde(default)]
    pub tier: Option<String>,
    /// Modelo concreto (por defecto, el gratuito del proveedor).
    #[serde(default)]
    pub model: Option<String>,
    /// Capacidades que pueden resolver.
    #[serde(default)]
    pub capabilities: Vec<String>,
    /// Prioridad declarada.
    #[serde(default)]
    pub priority: i32,
    /// Notas libres.
    #[serde(default)]
    pub notes: String,
}

/// Busca el campo con pinta de credencial en un JSON (recursivo).
///
/// Devuelve la ruta del campo (``accounts.0.token``) o `None` si el JSON no
/// lleva ninguna credencial.
pub fn find_secret_field(value: &Value, path: &str) -> Option<String> {
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                let p = if path.is_empty() {
                    k.clone()
                } else {
                    format!("{}.{}", path, k)
                };
                let kl = k.to_ascii_lowercase();
                if SECRET_FIELD_NAMES
                    .iter()
                    .any(|s| kl == *s || kl.ends_with(s))
                {
                    return Some(p);
                }
                if let Some(found) = find_secret_field(v, &p) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(arr) => {
            for (i, v) in arr.iter().enumerate() {
                if let Some(found) = find_secret_field(v, &format!("{}[{}]", path, i)) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}

/// Traduce semillas de inventario en cuentas de proveedor.
///
/// - `count` cuentas por proveedor, con `id` estable `{provider}-{n}`.
/// - El `tier` por defecto es `free` (a eso apunta el módulo: enrutar a lo
///   gratis y reservar lo de pago).
/// - El modelo por defecto es el gratuito del proveedor; si no se conoce el
///   proveedor, hay que traer el modelo explícito.
pub fn accounts_from_seeds(seeds: &[AccountSeed]) -> Result<Vec<ProviderAccount>, String> {
    let mut out: Vec<ProviderAccount> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for (i, seed) in seeds.iter().enumerate() {
        let provider = seed.provider.trim().to_lowercase();
        if provider.is_empty() {
            return Err(format!("semilla {}: \"provider\" vacío", i));
        }
        if seed.count == 0 {
            return Err(format!(
                "semilla {} ({}): \"count\" debe ser >= 1 (una cuenta con count 0 no enrutaría nada)",
                i, provider
            ));
        }
        if seed.count > 1000 {
            return Err(format!(
                "semilla {} ({}): \"count\" absurdo (>1000)",
                i, provider
            ));
        }

        let tier = seed
            .tier
            .as_deref()
            .map(|t| t.trim().to_lowercase())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "free".to_string());
        if !VALID_TIERS.contains(&tier.as_str()) {
            return Err(format!(
                "semilla {} ({}): \"tier\" inválido ({:?}), válidos: {:?}",
                i, provider, tier, VALID_TIERS
            ));
        }

        let model = match seed
            .model
            .as_deref()
            .map(|m| m.trim())
            .filter(|m| !m.is_empty())
        {
            Some(m) => m.to_string(),
            None => match DEFAULT_FREE_MODEL
                .iter()
                .find(|(p, _)| *p == provider)
                .map(|(_, m)| m.to_string())
            {
                Some(m) => m,
                None => {
                    return Err(format!(
                        "semilla {} ({}): proveedor sin modelo gratuito conocido; \
                         indica \"model\" explícitamente (no se enruta a ciegas)",
                        i, provider
                    ))
                }
            },
        };

        let caps: Vec<String> = if seed.capabilities.is_empty() {
            vec!["chat".to_string()]
        } else {
            seed.capabilities
                .iter()
                .map(|c| c.trim().to_lowercase())
                .filter(|c| !c.is_empty())
                .collect()
        };
        if caps.is_empty() {
            return Err(format!("semilla {} ({}): capacidades vacías", i, provider));
        }

        for n in 1..=seed.count {
            let id = format!("{}-{}", provider, n);
            if !seen.insert(id.clone()) {
                return Err(format!("semilla {}: id duplicado ({})", i, id));
            }
            out.push(ProviderAccount {
                id,
                provider: provider.clone(),
                tier: tier.clone(),
                model: model.clone(),
                capabilities: caps.clone(),
                // Cuota desconocida: `None` (no se inventa).  El motor trata
                // "desconocida" como mediana, no como infinita.
                remaining_quota: None,
                daily_budget_usd: 0.0,
                priority: seed.priority,
                enabled: true,
                notes: seed.notes.clone(),
                // El inventario no trae credenciales: cada cuenta declara sólo
                // el modo y la ruta del fichero donde vive su credencial.
                auth_kind: String::new(),
                auth_ref: String::new(),
                modo: "remoto".to_string(),
            });
        }
    }

    if out.is_empty() {
        return Err("el inventario no describe ninguna cuenta".into());
    }
    Ok(out)
}

/// Carga el inventario de cuentas desde JSON.
///
/// Acepta un array de semillas o un objeto `{"accounts": [...]}` (alias
/// `providers`).  **Rechaza** cualquier JSON que traiga un campo con pinta
/// de credencial: el inventario son cuentas, no tokens.
pub fn load_inventory(json_str: &str) -> Result<Vec<ProviderAccount>, String> {
    let root: Value =
        serde_json::from_str(json_str).map_err(|e| format!("JSON inválido: {}", e))?;

    if let Some(field) = find_secret_field(&root, "") {
        return Err(format!(
            "el inventario no puede llevar credenciales (campo {:?}); \
             los tokens se guardan aparte, fuera del repo",
            field
        ));
    }

    let arr: Vec<Value> = match &root {
        Value::Array(a) => a.clone(),
        Value::Object(o) => {
            let raw = o
                .get("accounts")
                .or_else(|| o.get("providers"))
                .ok_or("falta el array \"accounts\" (o \"providers\")")?;
            match raw {
                Value::Array(a) => a.clone(),
                _ => return Err("\"accounts\" debe ser un array".into()),
            }
        }
        _ => return Err("la raíz debe ser un array o un objeto con \"accounts\"".into()),
    };
    if arr.is_empty() {
        return Err("el inventario no describe ninguna cuenta".into());
    }

    let mut seeds: Vec<AccountSeed> = Vec::new();
    for (i, v) in arr.iter().enumerate() {
        let obj = v
            .as_object()
            .ok_or_else(|| format!("semilla {}: no es un objeto JSON", i))?;
        let provider = req_str(obj, "provider", i)?;
        let count = match obj.get("count").or_else(|| obj.get("accounts")) {
            Some(Value::Number(n)) => n
                .as_u64()
                .ok_or_else(|| format!("semilla {}: \"count\" no es un entero", i))?
                as u32,
            Some(_) => return Err(format!("semilla {}: \"count\" debe ser un entero", i)),
            None => return Err(format!("semilla {}: falta \"count\"", i)),
        };
        let tier = match obj.get("tier") {
            Some(Value::String(s)) => Some(s.trim().to_lowercase()),
            Some(_) => return Err(format!("semilla {}: \"tier\" debe ser texto", i)),
            None => None,
        };
        let model = match obj.get("model") {
            Some(Value::String(s)) => Some(s.trim().to_string()),
            Some(_) => return Err(format!("semilla {}: \"model\" debe ser texto", i)),
            None => None,
        };
        let mut capabilities = Vec::new();
        match obj.get("capabilities") {
            Some(Value::Array(a)) => {
                for c in a {
                    let s = c
                        .as_str()
                        .ok_or_else(|| format!("semilla {}: capacidades no textuales", i))?;
                    capabilities.push(s.trim().to_lowercase());
                }
            }
            Some(_) => return Err(format!("semilla {}: \"capabilities\" debe ser un array", i)),
            None => {}
        }
        let priority = match obj.get("priority") {
            Some(Value::Number(n)) => n
                .as_i64()
                .ok_or_else(|| format!("semilla {}: \"priority\" no es un entero", i))?
                as i32,
            Some(_) => return Err(format!("semilla {}: \"priority\" debe ser un entero", i)),
            None => 0,
        };
        let notes = match obj.get("notes") {
            Some(Value::String(s)) => s.trim().to_string(),
            Some(_) => return Err(format!("semilla {}: \"notes\" debe ser texto", i)),
            None => String::new(),
        };
        seeds.push(AccountSeed {
            provider,
            count,
            tier,
            model,
            capabilities,
            priority,
            notes,
        });
    }

    accounts_from_seeds(&seeds)
}

/// Inventario de cuentas en JSON (sin secretos) para poder persistirlo.
pub fn save_inventory(accounts: &[ProviderAccount]) -> String {
    let mut by_provider: Vec<(String, Vec<&ProviderAccount>)> = Vec::new();
    for a in accounts {
        match by_provider.iter_mut().find(|(p, _)| *p == a.provider) {
            Some((_, list)) => list.push(a),
            None => by_provider.push((a.provider.clone(), vec![a])),
        }
    }
    let seeds: Vec<Value> = by_provider
        .into_iter()
        .map(|(provider, list)| {
            let first = list[0];
            json!({
                "provider": provider,
                "count": list.len(),
                "tier": first.tier,
                "model": first.model,
                "capabilities": first.capabilities,
                "priority": first.priority,
                "notes": first.notes,
            })
        })
        .collect();
    serde_json::to_string_pretty(&json!({ "accounts": seeds })).unwrap_or_default()
}

// ─────────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────────

// ─────────────────────────────────────────────────────────────────────────────
// BLOQUE "delegación parasitaria": breaker POR CUENTA, presupuesto por hora y
// por modelo, coste MEASURED y estado listo para el bus SIN credenciales.
//
// El breaker de 3 estados, el presupuesto por hora y el libro de precios **no
// se reimplementan aquí**: se REUSAN los de `crate::agent_loop` (carril F3,
// meta-agente) para que el enjambre tenga una sola verdad sobre circuitos y
// presupuesto.  Lo propio de la delegación es:
//
//   * un breaker **por cuenta**: hay varias cuentas gratuitas del mismo
//     proveedor y una puede estar quemada mientras la otra responde;
//   * un presupuesto **por modelo** además del global;
//   * la llamada REAL al proveedor, con tokens y latencia MEASURED y el
//     precio **con su fuente** (`NO VERIFICADO` cuando no hay fuente);
//   * el estado de cada cuenta, listo para anunciarse al bus **sin
//     credenciales** (aquí no se publica nada: sólo se describe).
// ─────────────────────────────────────────────────────────────────────────────

use crate::agent_loop::{BreakerState, CircuitBreaker, Cost, HourBudget, PriceBook};

/// Reparto declarado entre tokens de entrada y de salida.
///
/// El proveedor devuelve `tokens_used` (el total) y **no** el split, así que
/// el coste se reparte con esta proporción *declarada* y la nota del coste lo
/// dice.  No es un número inventado en silencio.
pub const TOKEN_SPLIT_INPUT_RATIO: f64 = 0.70;

/// Aviso que acompaña al coste cuando el reparto entrada/salida es estimado.
pub const TOKEN_SPLIT_NOTE: &str =
    "reparto entrada/salida estimado 70/30: el proveedor no devuelve el split";

/// Techo por defecto de tokens por hora (presupuesto global).
pub const DEFAULT_HOUR_TOKEN_LIMIT: u64 = 2_000_000;

/// Techo por defecto de llamadas por hora (presupuesto global).
pub const DEFAULT_HOUR_CALL_LIMIT: u32 = 600;

/// Lo mínimo que el motor necesita saber de una llamada real.
///
/// Se define aquí (y no se usa `providers::ChatResult` directamente) para que
/// el módulo se pueda probar sin red y sin arrastrar la vault del daemon.
#[derive(Clone, Debug, Default)]
pub struct ProviderReply {
    /// Texto devuelto (si viene vacío, la llamada no sirvió).
    pub reply: String,
    /// Modelo que realmente respondió (`local-seere` si cayó al local).
    pub model_id: String,
    /// Tokens DEVUELTOS por el proveedor.
    pub tokens_used: u64,
    /// Latencia real en ms.
    pub latency_ms: f64,
    /// ¿El proveedor cayó al fallback local?
    pub fallback_used: bool,
}

/// Una llamada REAL a un proveedor: tokens, latencia y coste con su fuente.
#[derive(Clone, Debug)]
pub struct MeasuredCall {
    /// Cuenta que ejecutó la llamada.
    pub account_id: String,
    /// Familia del proveedor.
    pub provider: String,
    /// Modelo solicitado.
    pub model: String,
    /// Modelo que realmente respondió.
    pub served_by: String,
    /// Tokens devueltos por el proveedor (0 si la nube no respondió: los
    /// tokens que devuelve el fallback local no son de esta cuenta).
    pub tokens_total: u64,
    /// Parte estimada de entrada.
    pub tokens_in: u64,
    /// Parte estimada de salida.
    pub tokens_out: u64,
    /// Latencia real en ms.
    pub latency_ms: u64,
    /// Coste con su fuente; `NO VERIFICADO` si no hay precio citable.
    pub cost: Cost,
    /// ¿Respondió la nube?  (si no, la voz fue del fallback local)
    pub ok: bool,
    /// Error de la nube si lo hubo.
    pub error: Option<String>,
    /// Epoch del momento de la llamada.
    pub at: u64,
}

/// Estado de una cuenta para el bus.  **Sin credenciales**: sólo el modo de
/// autenticación y la ruta del fichero donde vive la credencial.
#[derive(Clone, Debug, Serialize)]
pub struct AccountStatus {
    /// Identificador de la cuenta.
    pub id: String,
    /// Familia del proveedor.
    pub provider: String,
    /// Modelo de la cuenta.
    pub model: String,
    /// Tier (`free`, `trial`, `local`...).
    pub tier: String,
    /// ¿La cuenta está habilitada?
    pub enabled: bool,
    /// Modo de autenticación (nunca la credencial).
    pub auth_kind: String,
    /// Ruta del fichero de credenciales (nunca la credencial).
    pub auth_ref: String,
    /// ¿Está la credencial presente?  `None` = no aplica o no comprobado.
    pub auth_ready: Option<bool>,
    /// ¿Se comprobó y respondió?  `false` = sin comprobar o con fallo.
    pub available: bool,
    /// Motivo en una línea.
    pub reason: String,
    /// Detalle.
    pub detail: String,
    /// Epoch de la última comprobación real.
    pub checked_at_epoch: Option<u64>,
    /// Latencia medida en ms.
    pub latency_ms: Option<u64>,
    /// Capacidades de la cuenta.
    pub capabilities: Vec<String>,
    /// USD por 1k tokens de entrada (0 si la cuenta es gratuita).
    pub usd_per_1k_input: f64,
    /// USD por 1k tokens de salida.
    pub usd_per_1k_output: f64,
    /// La cuenta no cuesta dinero.
    pub free: bool,
    /// Nota **construida** (nunca texto libre del usuario: ahí alguien
    /// podría haber pegado una credencial a mano).
    pub notes: String,
}

/// Fuente citable de un proveedor (`https://...` + fecha de verificación).
/// Fecha ISO-8601 (UTC) de un epoch en segundos.
///
/// La usa el bloque de delegación para los intentos y para la salud; el bus
/// la reutiliza en vez de tener una segunda implementación.
pub fn iso_from_epoch(secs: u64) -> String {
    let secs = secs as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        y,
        m,
        d,
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Texto legible de un coste (con su fuente, o el motivo del `NO VERIFICADO`).
fn cost_text(c: &Cost) -> String {
    match (c.usd, &c.source) {
        (Some(usd), Some(src)) => format!("{:.6} USD (fuente: {})", usd, src),
        (Some(usd), None) => format!("{:.6} USD (sin fuente citable)", usd),
        (None, _) => c.note.clone(),
    }
}

/// Error de la nube tal y como lo deja el daemon en la respuesta.
fn cloud_error_from_reply(reply: &str) -> String {
    if let Some(start) = reply.find("[Fallback offline") {
        return reply[start..].trim().to_string();
    }
    let t = reply.trim();
    if t.len() > 300 {
        format!("{}…", &t[..300])
    } else {
        t.to_string()
    }
}

/// ¿Esta ruta parece una ruta de fichero?  (para no publicar basura como
/// `auth_ref`).
fn looks_like_path(s: &str) -> bool {
    s.starts_with('/') && !s.chars().any(|c| c.is_whitespace())
}

/// Construye las cuentas de delegación desde el catálogo **redactado** de
/// proveedores (el mismo JSON que consume el bus).
///
/// **Nunca** trae credenciales: sólo el modo de autenticación (`auth_kind`) y
/// la ruta del fichero donde vive la key (`auth_ref`).  Si el catálogo trae un
/// campo con pinta de credencial, se ignora.
/// El modo de una cuenta, segun como se autentica.
///
/// MEASURED (2026-12-03): `auth_type` "local" es el motor local (gratis),
/// "hybrid" es el que usa local y remoto (NO es gratis: lo remoto se
/// paga), y el resto son remotos.
pub fn modo_de(auth_kind: &str) -> &'static str {
    match auth_kind.trim().to_lowercase().as_str() {
        "local" | "offline" => "local",
        "hybrid" | "hibrido" => "hibrido",
        _ => "remoto",
    }
}

/// El modo DECLARADO de una cuenta.
pub fn modo_de_cuenta(cuenta: &ProviderAccount) -> &'static str {
    if cuenta.modo.trim().is_empty() {
        modo_de(&cuenta.auth_kind)
    } else {
        match cuenta.modo.trim().to_lowercase().as_str() {
            "local" => "local",
            "hibrido" | "hybrid" => "hibrido",
            _ => "remoto",
        }
    }
}

pub fn accounts_from_redacted(redacted: &Value, secrets_ref: &str) -> Vec<ProviderAccount> {
    let mut out: Vec<ProviderAccount> = Vec::new();
    let arr = match redacted.get("providers").and_then(|v| v.as_array()) {
        Some(a) => a,
        None => return out,
    };
    for p in arr {
        let id = p
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let model = p
            .get("model")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if id.is_empty() || model.is_empty() {
            continue;
        }
        let vendor = p
            .get("vendor")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let mut tier = p
            .get("tier")
            .and_then(|v| v.as_str())
            .unwrap_or("paid")
            .trim()
            .to_lowercase();
        if !VALID_TIERS.contains(&tier.as_str()) {
            tier = "paid".to_string();
        }
        let auth_kind = p
            .get("auth_type")
            .and_then(|v| v.as_str())
            .unwrap_or("none")
            .trim()
            .to_lowercase();
        let enabled = p.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true);
        out.push(ProviderAccount {
            id: id.clone(),
            provider: if vendor.is_empty() {
                id.clone()
            } else {
                vendor.to_lowercase()
            },
            tier,
            model,
            capabilities: vec![
                "research".to_string(),
                "writing".to_string(),
                "summary".to_string(),
            ],
            remaining_quota: None,
            daily_budget_usd: 0.0,
            priority: 0,
            enabled,
            notes: String::new(),
            modo: modo_de(&auth_kind).to_string(),
            auth_kind,
            auth_ref: secrets_ref.trim().to_string(),
        });
    }
    out
}

impl DelegateEngine {
    /// Libro de precios: la tabla canónica de la flota.
    ///
    /// Un modelo **sin fuente citable** entra como `without_source` ⇒ su
    /// coste sale como `NO VERIFICADO`: nunca como un número inventado.
    pub fn price_book() -> PriceBook {
        crate::price_table::fleet_price_book()
    }
    /// Breaker de una cuenta (se crea si no existe).
    pub fn breaker_mut(&mut self, account_id: &str) -> &mut CircuitBreaker {
        self.breakers
            .entry(account_id.to_string())
            .or_insert_with(|| CircuitBreaker::new(account_id))
    }

    /// Breaker de una cuenta (sólo lectura).
    pub fn breaker(&self, account_id: &str) -> Option<&CircuitBreaker> {
        self.breakers.get(account_id)
    }

    /// Estado de todos los breakers: `(cuenta, estado, fallos)`.
    pub fn breaker_states(&self) -> Vec<(String, String, u32)> {
        let mut v: Vec<(String, String, u32)> = self
            .breakers
            .iter()
            .map(|(k, b)| (k.clone(), b.state().as_str().to_string(), b.failures()))
            .collect();
        v.sort();
        v
    }

    /// Fija el techo global por hora (tokens, USD, llamadas).
    pub fn set_hour_budget(&mut self, tokens: u64, usd: Option<f64>, calls: u32) {
        self.hour_budget = HourBudget::new(tokens, usd, calls);
    }

    /// Fija el techo por hora de un modelo concreto.
    pub fn set_model_budget(&mut self, model: &str, tokens: u64, usd: Option<f64>, calls: u32) {
        self.model_budgets
            .insert(normalize_model(model), HourBudget::new(tokens, usd, calls));
    }

    /// Coste medido de una llamada: el libro de precios **con su fuente**.
    ///
    /// Si el modelo no está en el libro se busca por prefijo (`kimi-k3-2026` →
    /// `kimi-k3`) y se cita la fuente de su proveedor.  Si no hay ninguna,
    /// el resultado es `NO VERIFICADO`.
    pub fn measured_cost(&self, model: &str, tokens_in: u64, tokens_out: u64) -> Cost {
        let c = self
            .price_book
            .cost_of(&normalize_model(model), tokens_in, tokens_out);
        if c.is_verified() {
            return c;
        }
        // Fallback by prefix (e.g. "kimi-k3-2026" -> "kimi-k3") with the
        // source of the canonical row.
        if let Some(p) = crate::price_table::lookup(model) {
            let i = p.usd_per_1m_input / 1000.0;
            let o = p.usd_per_1m_output / 1000.0;
            let usd = (tokens_in as f64 / 1000.0) * i + (tokens_out as f64 / 1000.0) * o;
            return Cost {
                usd: Some(usd),
                source: Some(crate::price_table::source_note(p)),
                note: format!("price of {} by prefix of {}", p.model, model),
            };
        }
        c
    }

    /// ¿Queda presupuesto (global y del modelo)?
    fn check_budgets(&mut self, model: &str, now: u64, est_tokens: u64) -> Result<(), String> {
        let est = Cost {
            usd: Some(0.0),
            source: None,
            note: "estimate before the call".into(),
        };
        self.hour_budget
            .allows(now, est_tokens, &est)
            .map_err(|e| format!("presupuesto global de la hora: {}", e))?;
        let key = normalize_model(model);
        if let Some(b) = self.model_budgets.get_mut(&key) {
            b.allows(now, est_tokens, &est)
                .map_err(|e| format!("presupuesto del modelo {}: {}", model, e))?;
        }
        Ok(())
    }

    /// Consume presupuesto con lo MEASURED (no con la estimación).
    fn spend_budgets(&mut self, model: &str, now: u64, tokens: u64, cost: &Cost) {
        self.hour_budget.spend(now, tokens, cost);
        let key = normalize_model(model);
        if let Some(b) = self.model_budgets.get_mut(&key) {
            b.spend(now, tokens, cost);
        }
    }

    /// Estado del presupuesto (global y por modelo) en JSON.
    pub fn budget_status(&mut self, now: u64) -> Value {
        let g_tokens = self.hour_budget.tokens_used(now);
        let g_usd = self.hour_budget.usd_used(now);
        let g_calls = self.hour_budget.calls_used(now);
        let g_tok_techo = self.hour_budget.token_limit;
        let g_usd_techo = self.hour_budget.usd_limit;
        let g_call_techo = self.hour_budget.calls_limit;

        let mut per_model = serde_json::Map::new();
        let mut keys: Vec<String> = self.model_budgets.keys().cloned().collect();
        keys.sort();
        for k in keys {
            if let Some(b) = self.model_budgets.get_mut(&k) {
                per_model.insert(
                    k.clone(),
                    json!({
                        "tokens_usados": b.tokens_used(now),
                        "tokens_techo": b.token_limit,
                        "usd_usado": b.usd_used(now),
                        "usd_techo": b.usd_limit,
                        "llamadas_usadas": b.calls_used(now),
                        "llamadas_techo": b.calls_limit,
                    }),
                );
            }
        }

        let verificado: f64 = self.measured.iter().filter_map(|m| m.cost.usd).sum();
        let no_verificado = self
            .measured
            .iter()
            .filter(|m| !m.cost.is_verified())
            .count();
        let llamadas = self.measured.len();

        json!({
            "global": {
                "tokens_usados": g_tokens,
                "tokens_techo": g_tok_techo,
                "usd_usado": g_usd,
                "usd_techo": g_usd_techo,
                "llamadas_usadas": g_calls,
                "llamadas_techo": g_call_techo,
            },
            "por_modelo": Value::Object(per_model),
            "medido": {
                "llamadas": llamadas,
                "usd_verificado": verificado,
                "coste_no_verificado": no_verificado,
            }
        })
    }

    /// Historial de llamadas medidas (sólo lectura).
    pub fn measured_calls(&self) -> &[MeasuredCall] {
        &self.measured
    }

    /// Elige cuenta **saltándose** las que tienen el circuito abierto.
    ///
    /// Si todas las cuentas de pago están en circuito abierto, cae a la
    /// cuenta **local** (`tier = local`): el enjambre nunca se queda sin voz.
    pub fn pick_account_live(&mut self, task: &DelegationTask, now: u64) -> Result<String, String> {
        let mut allowed: HashSet<String> = HashSet::new();
        let mut blocked = false;
        let ids: Vec<String> = self.accounts.iter().map(|a| a.id.clone()).collect();
        let locales: HashSet<String> = self
            .accounts
            .iter()
            .filter(|a| a.tier == "local" || a.model.starts_with("local-seere"))
            .map(|a| a.id.clone())
            .collect();
        for id in ids {
            if locales.contains(&id) {
                // El local es la red de seguridad: no se apaga.
                allowed.insert(id);
                continue;
            }
            if self.breaker_mut(&id).allows(now) {
                allowed.insert(id);
            } else {
                blocked = true;
            }
        }
        match self.pick_account_filtered(task, Some(&allowed)) {
            Ok(id) => Ok(id),
            Err(e) => match self.local_account() {
                Some(id) => Ok(id),
                None => Err(if blocked {
                    format!(
                        "{} (todas las cuentas de pago tienen el circuito abierto y no hay cuenta local)",
                        e
                    )
                } else {
                    e
                }),
            },
        }
    }

    /// La cuenta local de seguridad, si la hay.
    pub fn local_account(&self) -> Option<String> {
        self.accounts
            .iter()
            .find(|a| a.tier == "local" || a.model.starts_with("local-seere"))
            .map(|a| a.id.clone())
    }

    /// Ejecuta una tarea de verdad y **mide** el coste.
    ///
    /// El `runner` es quien habla con el proveedor (así el motor se prueba sin
    /// red).  El runner real es `providers::execute_chat`.
    ///
    /// Respeta, en este orden: cuenta habilitada y con cuota → breaker →
    /// presupuesto (global y del modelo) → llamada → breaker y presupuesto con
    /// lo **medido**.
    pub fn execute_measured_with(
        &mut self,
        task_id: &str,
        account_id: &str,
        prompt: &str,
        runner: &mut dyn FnMut(&str, &str, u32) -> ProviderReply,
    ) -> Result<MeasuredCall, String> {
        let now = now_epoch();
        let acc = self
            .account(account_id)
            .cloned()
            .ok_or_else(|| format!("cuenta desconocida: {}", account_id))?;
        if !acc.enabled {
            return Err(format!("cuenta {} deshabilitada", account_id));
        }
        if acc.remaining_quota == Some(0) {
            return Err(format!("cuenta {} sin cuota", account_id));
        }
        {
            let b = self.breaker_mut(account_id);
            if !b.allows(now) {
                return Err(format!(
                    "circuito abierto para {} ({} fallos consecutivos)",
                    account_id,
                    b.failures()
                ));
            }
        }

        let max_tokens = self
            .tasks
            .iter()
            .find(|t| t.id == task_id)
            .map(|t| t.max_tokens)
            .filter(|m| *m > 0)
            .unwrap_or_else(default_max_tokens);
        let est_tokens = (prompt.chars().count() as u64 / 4).saturating_add(64);
        self.check_budgets(&acc.model, now, est_tokens)?;

        let res = runner(&acc.model, prompt, max_tokens);
        let served_by = res.model_id.clone();
        // El daemon NUNCA devuelve error: si la nube cae, contesta el SEERE
        // local.  Eso es un fallo **de la cuenta**, no del enjambre.
        let fell_back = res.fallback_used || served_by == "local-seere" || served_by == "local";
        let tokens_total = if fell_back { 0 } else { res.tokens_used };
        // MEASURED (2026-12-04): the share of the tokens that counts
        // as the input was a constant; now the knob decides.
        let tokens_in = (tokens_total as f64
            * crate::effective_config::f64_de("delegacion.token_split_input_ratio", 0.70))
        .round() as u64;
        let tokens_out = tokens_total.saturating_sub(tokens_in);
        let latency_ms = if res.latency_ms > 0.0 {
            res.latency_ms.round() as u64
        } else {
            0
        };

        let cost = if fell_back {
            Cost::unverified(
                "la nube no respondió: los tokens devueltos son del fallback local, no de esta cuenta",
            )
        } else {
            let mut c = self.measured_cost(&acc.model, tokens_in, tokens_out);
            if c.note.is_empty() {
                c.note = TOKEN_SPLIT_NOTE.to_string();
            } else {
                c.note = format!("{}; {}", c.note, TOKEN_SPLIT_NOTE);
            }
            c
        };
        let error = if fell_back {
            Some(cloud_error_from_reply(&res.reply))
        } else {
            None
        };

        {
            let b = self.breaker_mut(account_id);
            if fell_back {
                b.on_failure(now);
            } else {
                b.on_success(now);
            }
        }
        // El presupuesto se consume con el GASTO REAL: una cuenta gratuita no
        // gasta USD (aunque su precio de lista quede en el histórico).  Los
        // tokens se cuentan siempre.
        let free_account = tier_is_free(&acc.tier) || is_free_model(&acc.model);
        let spend_cost = if free_account {
            Cost {
                usd: Some(0.0),
                source: cost.source.clone(),
                note:
                    "cuenta gratuita: gasto real 0 USD (el precio de lista queda en el histórico)"
                        .to_string(),
            }
        } else {
            cost.clone()
        };
        self.spend_budgets(&acc.model, now, tokens_total, &spend_cost);

        let call = MeasuredCall {
            account_id: acc.id.clone(),
            provider: acc.provider.clone(),
            model: acc.model.clone(),
            served_by,
            tokens_total,
            tokens_in,
            tokens_out,
            latency_ms,
            cost,
            ok: !fell_back,
            error,
            at: now,
        };
        self.measured.push(call.clone());

        if let Some(t) = self.tasks.iter_mut().find(|t| t.id == task_id) {
            t.attempts.push(Attempt {
                account: acc.id.clone(),
                model: acc.model.clone(),
                started_at: iso_from_epoch(now),
                finished_at: Some(iso_from_epoch(now)),
                ok: !fell_back,
                input_tokens: tokens_in.min(u32::MAX as u64) as u32,
                output_tokens: tokens_out.min(u32::MAX as u64) as u32,
                error: call.error.clone(),
                quality_score: None,
            });
        }
        Ok(call)
    }

    /// Estado de cada cuenta, listo para anunciarse al bus **sin
    /// credenciales**.
    ///
    /// La salud es **real**: si la cuenta nunca se ha llamado, `available` es
    /// `false` con motivo "sin comprobar" (no se inventa que esté sana).
    pub fn account_statuses(&self) -> Vec<AccountStatus> {
        let mut out = Vec::new();
        for acc in &self.accounts {
            let breaker = self.breakers.get(&acc.id);
            let bstate = breaker.map(|b| b.state()).unwrap_or(BreakerState::Closed);
            let bfail = breaker.map(|b| b.failures()).unwrap_or(0);
            let last = self.measured.iter().rev().find(|m| m.account_id == acc.id);

            let (available, reason, detail, checked_at_epoch, latency_ms) = match last {
                Some(m) if m.ok => (
                    true,
                    format!("última llamada OK ({} ms)", m.latency_ms),
                    format!("coste {}", cost_text(&m.cost)),
                    Some(m.at),
                    Some(m.latency_ms),
                ),
                Some(m) => (
                    false,
                    "última llamada fallida".to_string(),
                    m.error.clone().unwrap_or_else(|| "sin detalle".into()),
                    Some(m.at),
                    Some(m.latency_ms),
                ),
                None => {
                    if bstate == BreakerState::Open {
                        (
                            false,
                            format!("circuito abierto ({} fallos)", bfail),
                            "sin comprobar: el circuito se abrió antes de una llamada medida"
                                .into(),
                            None,
                            None,
                        )
                    } else {
                        (
                            false,
                            "sin comprobar".to_string(),
                            format!("breaker {}", bstate.as_str()),
                            None,
                            None,
                        )
                    }
                }
            };

            let auth_ref = if looks_like_path(&acc.auth_ref) {
                acc.auth_ref.clone()
            } else {
                String::new()
            };
            let auth_ready = if auth_ref.is_empty() {
                None
            } else {
                Some(std::path::Path::new(&auth_ref).exists())
            };
            let free = tier_is_free(&acc.tier) || is_free_model(&acc.model);
            let (per_in, per_out) = model_price(&acc.model).unwrap_or((0.0, 0.0));
            let (per_in, per_out) = (per_in / 1000.0, per_out / 1000.0);

            out.push(AccountStatus {
                id: acc.id.clone(),
                provider: acc.provider.clone(),
                model: acc.model.clone(),
                tier: acc.tier.clone(),
                enabled: acc.enabled,
                auth_kind: if acc.auth_kind.trim().is_empty() {
                    "none".to_string()
                } else {
                    acc.auth_kind.clone()
                },
                auth_ref,
                auth_ready,
                available,
                reason,
                detail,
                checked_at_epoch,
                latency_ms,
                capabilities: acc.capabilities.clone(),
                usd_per_1k_input: if free { 0.0 } else { per_in },
                usd_per_1k_output: if free { 0.0 } else { per_out },
                free,
                notes: format!(
                    "cuenta {} de {} (prioridad {})",
                    acc.id, acc.provider, acc.priority
                ),
            });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acc(
        id: &str,
        tier: &str,
        model: &str,
        caps: &[&str],
        quota: Option<u32>,
        priority: i32,
    ) -> ProviderAccount {
        ProviderAccount {
            id: id.into(),
            provider: id.split('-').next().unwrap_or("x").into(),
            tier: tier.into(),
            model: model.into(),
            capabilities: caps.iter().map(|c| c.to_string()).collect(),
            remaining_quota: quota,
            daily_budget_usd: 0.0,
            priority,
            enabled: true,
            notes: String::new(),
            auth_kind: String::new(),
            auth_ref: String::new(),
            // MEASURED (2026-12-04): without this field the crate does not
            // compile (E0063 "missing `modo`"), and the job of quality falls
            // because of it.  Empty means "deduce it from the auth kind".
            modo: String::new(),
        }
    }

    fn task(kind: &str, caps: &[&str]) -> DelegationTask {
        DelegationTask {
            id: String::new(),
            prompt: "resume el informe quarterly".into(),
            kind: kind.into(),
            required_capabilities: caps.iter().map(|c| c.to_string()).collect(),
            max_tokens: 1024,
            deadline: None,
            status: "queued".into(),
            attempts: vec![],
            assigned_account: None,
        }
    }

    fn attempt(account: &str, model: &str, ok: bool, q: Option<f32>) -> Attempt {
        Attempt {
            account: account.into(),
            model: model.into(),
            started_at: "2026-11-19T10:00:00Z".into(),
            finished_at: Some("2026-11-19T10:00:05Z".into()),
            ok,
            input_tokens: 1000,
            output_tokens: 500,
            error: if ok { None } else { Some("boom".into()) },
            quality_score: q,
        }
    }

    #[test]
    fn enrutado_prefiere_siempre_la_cuenta_gratuita_adecuada() {
        let e = DelegateEngine::new(vec![
            acc(
                "paid-claude",
                "paid",
                "claude-sonnet-5.5",
                &["research"],
                Some(100),
                90,
            ),
            acc(
                "free-kimi",
                "free",
                "kimi-k3.1-pro",
                &["research"],
                Some(50),
                0,
            ),
            acc(
                "free-minimax",
                "free",
                "MiniMax-M3.1-Flash",
                &["research"],
                Some(50),
                0,
            ),
        ]);
        let t = task("research", &["research"]);
        let picked = e.pick_account(&t).expect("debe elegir cuenta");
        // La gratuita gana siempre; entre las dos gratuitas, la de mayor cuota
        // y, a igualdad, el id alfabético decide (determinismo).
        assert_eq!(picked, "free-kimi");
        // Aunque la de pago tenga prioridad 90 y la gratuita 0.
        let e2 = DelegateEngine::new(vec![
            acc(
                "aaa-paid",
                "paid",
                "claude-sonnet-5.5",
                &["code"],
                Some(100),
                100,
            ),
            acc("zzz-free", "free", "kimi-k3.1-pro", &["code"], Some(100), 0),
        ]);
        assert_eq!(
            e2.pick_account(&task("code", &["code"])).unwrap(),
            "zzz-free"
        );
    }

    #[test]
    fn una_cuenta_con_cuota_agotada_no_recibe_tareas() {
        let e = DelegateEngine::new(vec![
            acc(
                "free-kimi",
                "free",
                "kimi-k3.1-pro",
                &["research"],
                Some(0),
                10,
            ),
            acc(
                "free-deepseek",
                "free",
                "deepseek-flash",
                &["research"],
                Some(30),
                0,
            ),
        ]);
        let t = task("research", &["research"]);
        let picked = e.pick_account(&t).unwrap();
        assert_eq!(picked, "free-deepseek");
        // Si todas están quemadas, error explícito.
        let e2 = DelegateEngine::new(vec![acc(
            "solo",
            "free",
            "kimi-k3",
            &["research"],
            Some(0),
            0,
        )]);
        let err = e2.pick_account(&t).unwrap_err();
        assert!(
            err.contains("cuota"),
            "el error debe mencionar la cuota: {}",
            err
        );
    }

    #[test]
    fn el_score_mejora_tras_buenos_intentos() {
        let mut e = DelegateEngine::new(vec![acc(
            "free-kimi",
            "free",
            "kimi-k3.1-pro",
            &[],
            Some(10),
            0,
        )]);
        let before = e.score("free-kimi");
        assert!((before - QUALITY_PRIOR).abs() < 1e-6);
        let id = e.submit(task("research", &[]));
        e.record_attempt(&id, attempt("free-kimi", "kimi-k3.1-pro", true, None));
        let after = e.score("free-kimi");
        assert!(
            after > before,
            "el score debe subir: {} -> {}",
            before,
            after
        );
        // Un intento con calidad revisada también sube.
        e.record_attempt(&id, attempt("free-kimi", "kimi-k3.1-pro", true, Some(0.95)));
        assert!(e.score("free-kimi") > after);
        // Un fallo baja el score.
        let good = e.score("free-kimi");
        e.record_attempt(&id, attempt("free-kimi", "kimi-k3.1-pro", false, None));
        assert!(e.score("free-kimi") < good);
    }

    #[test]
    fn round_trip_de_load_y_save() {
        let original = vec![
            acc(
                "free-kimi",
                "free",
                "kimi-k3.1-pro",
                &["research", "summary"],
                Some(42),
                5,
            ),
            acc(
                "paid-claude",
                "paid",
                "claude-sonnet-5.5",
                &["code"],
                Some(10),
                20,
            ),
        ];
        let json_txt = save_accounts(&original);
        let back = load_accounts(&json_txt).expect("el JSON exportado debe reimportarse");
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].id, "free-kimi");
        assert_eq!(back[0].remaining_quota, Some(42));
        assert_eq!(back[0].capabilities, vec!["research", "summary"]);
        assert_eq!(back[1].tier, "paid");
        assert_eq!(back[1].priority, 20);
        assert_eq!(back[1].enabled, true);
    }

    #[test]
    fn las_estadisticas_cuadran() {
        let mut e = DelegateEngine::new(vec![
            acc("free-kimi", "free", "kimi-k3.1-pro", &[], Some(10), 0),
            acc("paid-claude", "paid", "claude-sonnet-5.5", &[], Some(10), 0),
        ]);
        let id = e.submit(task("research", &[]));
        e.record_attempt(&id, attempt("free-kimi", "kimi-k3.1-pro", true, None));
        e.record_attempt(
            &id,
            attempt("paid-claude", "claude-sonnet-5.5", false, None),
        );

        let s = e.stats();
        assert_eq!(s["tokens"]["input"].as_u64().unwrap(), 2000);
        assert_eq!(s["tokens"]["output"].as_u64().unwrap(), 1000);
        assert_eq!(s["tokens"]["total"].as_u64().unwrap(), 3000);
        assert_eq!(s["attempts"]["total"].as_u64().unwrap(), 2);
        assert_eq!(s["attempts"]["ok"].as_u64().unwrap(), 1);
        assert_eq!(s["attempts"]["failed"].as_u64().unwrap(), 1);
        let rate = s["success_rate"]["overall"].as_f64().unwrap();
        assert!((rate - 0.5).abs() < 1e-9, "tasa de éxito: {}", rate);
        // La cuenta gratuita cuesta 0; la de pago cobra el precio de lista.
        let total_cost = s["cost_usd"]["estimated"].as_f64().unwrap();
        let expected = estimate_cost_usd("claude-sonnet-5.5", 1000, 500);
        assert!(
            (total_cost - expected).abs() < 1e-12,
            "coste: {}",
            total_cost
        );
        // El ahorro es el precio de sombra de lo que se habría pagado.
        let shadow = s["cost_usd"]["shadow_if_paid"].as_f64().unwrap();
        let savings = s["cost_usd"]["savings"].as_f64().unwrap();
        assert!((shadow - savings - total_cost).abs() < 1e-12);
    }

    #[test]
    fn apply_adjustments_produce_el_efecto_esperado() {
        let mut e = DelegateEngine::new(vec![
            acc(
                "free-kimi",
                "free",
                "kimi-k3.1-pro",
                &["research"],
                Some(5),
                0,
            ),
            acc(
                "paid-claude",
                "paid",
                "claude-sonnet-5.5",
                &["research"],
                Some(5),
                0,
            ),
        ]);
        let id = e.submit(task("research", &["research"]));
        e.record_attempt(&id, attempt("paid-claude", "claude-sonnet-5.5", true, None));

        let adj = e.adjustments();
        assert!(!adj.is_empty(), "debe haber recomendaciones");
        // La cuenta de pago usada con alternativa gratuita debe ser relegada.
        assert!(adj
            .iter()
            .any(|a| a.account == "paid-claude"
                && matches!(a.action, AdjustmentAction::SetPriority(_))));

        e.apply_adjustments(&adj)
            .expect("los ajustes deben aplicarse");
        assert!(e.account("paid-claude").unwrap().priority < 0);
        // La cuenta gratuita oída y sin uso debe quedar activada.
        let mut e2 =
            DelegateEngine::new(vec![acc("free-kimi", "free", "kimi-k3", &[], Some(5), 0)]);
        e2.accounts[0].enabled = false;
        let a2 = e2.adjustments();
        assert!(a2
            .iter()
            .any(|a| matches!(a.action, AdjustmentAction::Enable)));
        e2.apply_adjustments(&a2).unwrap();
        assert!(e2.account("free-kimi").unwrap().enabled);
    }

    #[test]
    fn el_plan_ordena_y_explica() {
        let mut e = DelegateEngine::new(vec![
            acc(
                "free-kimi",
                "free",
                "kimi-k3.1-pro",
                &["research", "summary"],
                Some(30),
                0,
            ),
            acc(
                "free-gemini",
                "free",
                "gemini-3-flash",
                &["research"],
                Some(30),
                0,
            ),
        ]);
        let mut t1 = task("research", &["research"]);
        t1.id = "t-1".into();
        t1.deadline = Some("2026-11-25T00:00:00Z".into());
        let mut t2 = task("summary", &["summary"]);
        t2.id = "t-2".into();
        e.submit(t1);
        e.submit(t2);

        let plan = e.plan();
        assert_eq!(plan.len(), 2);
        assert_eq!(plan[0].order, 1);
        assert_eq!(plan[0].task_id, "t-1", "la tarea con deadline va primero");
        assert!(!plan[0].account.is_empty());
        assert!(
            plan[0].reason.contains("free: the paid one is reserved"),
            "razon: {}",
            plan[0].reason
        );
        assert_eq!(plan[0].estimated_cost_usd, 0.0);
        assert_eq!(plan[1].task_id, "t-2");
        assert_eq!(plan[1].account, "free-kimi");
    }

    #[test]
    fn las_plantillas_existen_por_tipo_y_se_renderizan() {
        for k in [
            "research",
            "writing",
            "code",
            "summary",
            "audit",
            "classification",
        ] {
            let t = prompt_template(k).unwrap_or_else(|| panic!("falta plantilla {}", k));
            assert!(t.contains("{prompt}"));
            let r = render_prompt(k, "ENCARGO REAL").unwrap();
            assert!(r.contains("ENCARGO REAL"));
        }
        // Alias en español.
        assert!(prompt_template("redacción").is_some());
        assert!(prompt_template("código").is_some());
        assert!(prompt_template("auditoría").is_some());
        assert!(prompt_template("clasificacion").is_some());
        // Tipo desconocido: None.
        assert!(prompt_template("cocina").is_none());
    }

    #[test]
    fn los_modelos_gratis_cuestan_cero() {
        assert_eq!(estimate_cost_usd("local-seere", 1_000_000, 1_000_000), 0.0);
        assert_eq!(
            estimate_cost_usd("openai/gpt-oss-120b", 1_000_000, 1_000_000),
            0.0
        );
        assert_eq!(estimate_cost_usd("openrouter/free", 500_000, 500_000), 0.0);
        // Precio de lista real: Claude Sonnet 5.5 = 2 $/MTok in, 10 $/MTok out.
        let c = estimate_cost_usd("claude-sonnet-5.5", 1_000_000, 1_000_000);
        assert!((c - 12.0).abs() < 1e-9, "coste claude: {}", c);
        // Modelos desconocidos: estimación conservadora, no cero.
        assert!(estimate_cost_usd("modelo-inventado-9000", 1_000_000, 1_000_000) > 0.0);
        assert!(model_price("modelo-inventado-9000").is_none());
    }

    #[test]
    fn la_validacion_rechaza_presupuestos_y_cuotas_malas() {
        // Presupuesto por encima del techo.
        let bad = r#"{"accounts":[{"id":"a","provider":"kimi","tier":"free","model":"kimi-k3",
            "capabilities":["research"],"daily_budget_usd":9999.0}]}"#;
        assert!(load_accounts(bad).unwrap_err().contains("techo"));
        // Presupuesto negativo.
        let bad2 = r#"{"accounts":[{"id":"a","provider":"kimi","tier":"free","model":"kimi-k3",
            "daily_budget_usd":-1.0}]}"#;
        assert!(load_accounts(bad2).unwrap_err().contains("negativo"));
        // Cuota negativa.
        let bad3 = r#"{"accounts":[{"id":"a","provider":"kimi","tier":"free","model":"kimi-k3",
            "remaining_quota":-3}]}"#;
        assert!(load_accounts(bad3).unwrap_err().contains("negativo"));
        // Falta un campo obligatorio.
        let bad4 = r#"{"accounts":[{"provider":"kimi","tier":"free","model":"kimi-k3"}]}"#;
        assert!(load_accounts(bad4).unwrap_err().contains("id"));
        // Tier inválido.
        let bad5 =
            r#"{"accounts":[{"id":"a","provider":"kimi","tier":"barato","model":"kimi-k3"}]}"#;
        assert!(load_accounts(bad5).unwrap_err().contains("tier"));
        // Id duplicado.
        let bad6 = r#"{"accounts":[
            {"id":"a","provider":"kimi","tier":"free","model":"kimi-k3"},
            {"id":"a","provider":"kimi","tier":"free","model":"kimi-k3"}]}"#;
        assert!(load_accounts(bad6).unwrap_err().contains("duplicado"));
        // JSON válido.
        let ok = r#"{"accounts":[{"id":"a","provider":"kimi","tier":"free","model":"kimi-k3",
            "capabilities":["research"],"remaining_quota":10,"daily_budget_usd":1.5,
            "priority":7,"enabled":true,"notes":"web"}]}"#;
        let v = load_accounts(ok).unwrap();
        assert_eq!(v[0].priority, 7);
        assert_eq!(v[0].daily_budget_usd, 1.5);
        assert_eq!(v[0].notes, "web");
    }

    #[test]
    fn los_intentos_consumen_cuota_y_queman_las_cuentas() {
        let mut e = DelegateEngine::new(vec![acc("free-kimi", "free", "kimi-k3", &[], Some(1), 0)]);
        let id = e.submit(task("research", &[]));
        assert_eq!(e.account("free-kimi").unwrap().remaining_quota, Some(1));
        e.record_attempt(&id, attempt("free-kimi", "kimi-k3", true, None));
        assert_eq!(e.account("free-kimi").unwrap().remaining_quota, Some(0));
        // Quemada: el enrutado la excluye.
        let e2 = DelegateEngine::new(vec![acc("free-kimi", "free", "kimi-k3", &[], Some(0), 0)]);
        assert!(e2.pick_account(&task("research", &[])).is_err());
        // Y las estadísticas la marcan como quemada.
        let st = e.account_stats();
        assert!(st[0].burned);
    }

    #[test]
    fn apply_adjustments_rechaza_invalidos_sin_tocar_nada() {
        let mut e = DelegateEngine::new(vec![acc("free-kimi", "free", "kimi-k3", &[], Some(5), 3)]);
        let bad = vec![Adjustment {
            account: "no-existe".into(),
            action: AdjustmentAction::Disable,
            reason: "x".into(),
        }];
        assert!(e.apply_adjustments(&bad).is_err());
        assert!(
            e.account("free-kimi").unwrap().enabled,
            "no debe haber cambios"
        );

        let bad2 = vec![Adjustment {
            account: "free-kimi".into(),
            action: AdjustmentAction::SetBudgetUsd(1e9),
            reason: "x".into(),
        }];
        assert!(e.apply_adjustments(&bad2).is_err());
        assert_eq!(e.account("free-kimi").unwrap().daily_budget_usd, 0.0);
    }

    #[test]
    fn el_enrutado_es_deterministico_y_puro() {
        let e = DelegateEngine::new(vec![
            acc("b-free", "free", "kimi-k3", &["research"], Some(10), 0),
            acc("a-free", "free", "kimi-k3", &["research"], Some(10), 0),
            acc(
                "c-paid",
                "paid",
                "claude-sonnet-5.5",
                &["research"],
                Some(10),
                50,
            ),
        ]);
        let t = task("research", &["research"]);
        let a = e.pick_account(&t).unwrap();
        let b = e.pick_account(&t).unwrap();
        assert_eq!(a, b);
        // Empate de score → desempate alfabético por id.
        assert_eq!(a, "a-free");
        // Y la llamada no ha mutado nada.
        assert_eq!(e.account("a-free").unwrap().remaining_quota, Some(10));
        assert_eq!(e.tasks().len(), 0);
    }

    #[test]
    fn sin_capacidades_no_hay_cuenta() {
        let e = DelegateEngine::new(vec![acc(
            "free-kimi",
            "free",
            "kimi-k3",
            &["research"],
            Some(10),
            0,
        )]);
        let err = e.pick_account(&task("code", &["code"])).unwrap_err();
        assert!(err.contains("capacidades"), "error: {}", err);
    }

    #[test]
    fn la_cola_guarda_los_intentos_y_el_estado() {
        let mut e =
            DelegateEngine::new(vec![acc("free-kimi", "free", "kimi-k3", &[], Some(10), 0)]);
        let id = e.submit(task("research", &["research"]));
        assert!(!id.is_empty());
        assert_eq!(e.tasks().len(), 1);
        assert_eq!(e.task(&id).unwrap().status, "queued");
        e.record_attempt(&id, attempt("free-kimi", "kimi-k3", true, None));
        assert_eq!(e.task(&id).unwrap().status, "done");
        assert_eq!(e.task(&id).unwrap().attempts.len(), 1);
        assert_eq!(
            e.task(&id).unwrap().assigned_account.as_deref(),
            Some("free-kimi")
        );
        // Un fallo deja la tarea en retry hasta agotar los intentos.
        let id2 = e.submit(task("summary", &[]));
        for _ in 0..MAX_ATTEMPTS {
            e.record_attempt(&id2, attempt("free-kimi", "kimi-k3", false, None));
        }
        assert_eq!(e.task(&id2).unwrap().status, "failed");
    }

    // ── Procedencia de los precios (P1.3: "precios reales con fecha y fuente") ──

    #[test]
    fn todo_precio_de_la_tabla_tiene_fuente_y_fecha() {
        for row in crate::price_table::FLEET_PRICES {
            let p = price_provenance(row.model)
                .unwrap_or_else(|| panic!("modelo {} sin procedencia", row.model));
            assert!(
                p.source.starts_with("https://"),
                "{}: fuente no URL: {}",
                row.model,
                p.source
            );
            assert!(
                parse_iso_date(&p.verified_on).is_some(),
                "{}: fecha inválida: {}",
                row.model,
                p.verified_on
            );
            assert_eq!(p.provider, row.provider);
            assert_eq!(p.input_usd_per_mtok, row.usd_per_1m_input);
            assert_eq!(p.output_usd_per_mtok, row.usd_per_1m_output);
        }
    }

    #[test]
    fn el_libro_de_precios_cubre_toda_la_tabla() {
        let ledger = pricing_ledger();
        assert_eq!(ledger.len(), crate::price_table::FLEET_PRICES.len());
        // La procedencia de un modelo resuelve también con prefijo de vendedor.
        let p = price_provenance("openai/gpt-5.6-sol").expect("procedencia con prefijo");
        assert_eq!(p.model, "gpt-5.6-sol");
        assert!(p.note.contains("promotional"), "nota: {}", p.note);
    }

    #[test]
    fn los_precios_rancios_se_detectan_y_se_reportan() {
        let ledger = pricing_ledger();
        let fecha_max = ledger
            .iter()
            .filter_map(|p| parse_iso_date(&p.verified_on))
            .max()
            .expect("fechas");
        // Lo verificado hoy no está rancio, aunque el margen sea 0.
        let hoy = pricing_stale(0, fecha_max);
        assert!(
            hoy.iter().all(|p| p.verified_on != PRICING_VERIFIED_ON),
            "lo verificado hoy no puede estar rancio: {:?}",
            hoy
        );
        // En el límite (exactamente 30 días) todavía no está rancio...
        let limite = pricing_stale(30, fecha_max + 30);
        assert!(
            limite.iter().all(|p| p.verified_on != PRICING_VERIFIED_ON),
            "a 30 días exactos no está rancio todavía: {:?}",
            limite
        );
        // ...y un día más sí.
        let rancios = pricing_stale(30, fecha_max + 31);
        assert!(!rancios.is_empty(), "debería detectar precios rancios");
        assert!(
            rancios.iter().all(|p| {
                days_since(&p.verified_on, fecha_max + 31)
                    .map(|d| d > 30)
                    .unwrap_or(false)
            }),
            "todos los rancios deben superar el margen: {:?}",
            rancios
        );
    }

    #[test]
    fn las_fechas_iso_se_parsean_y_se_cuentan_bien() {
        assert_eq!(parse_iso_date("1970-01-01"), Some(0));
        assert_eq!(parse_iso_date("1970-01-02"), Some(1));
        assert_eq!(parse_iso_date("2026-11-19"), Some(20_776));
        assert_eq!(parse_iso_date("2026-13-01"), None);
        assert_eq!(parse_iso_date("no-es-fecha"), None);
        assert_eq!(days_since("2026-11-19", 20_776), Some(0));
        assert_eq!(days_since("2026-11-19", 20_786), Some(10));
        // Una fecha futura no da un número negativo.
        assert_eq!(days_since("2026-11-19", 20_700), Some(0));
    }

    #[test]
    fn el_informe_de_precios_es_json_con_fuente_y_fecha() {
        let r = pricing_report(30);
        assert!(r["models"].as_u64().unwrap() as usize == crate::price_table::FLEET_PRICES.len());
        assert!(r["ledger"].as_array().unwrap().len() == crate::price_table::FLEET_PRICES.len());
        let primero = &r["ledger"][0];
        assert!(primero["source"].as_str().unwrap().starts_with("https://"));
        assert!(primero["verified_on"].as_str().is_some());
        assert!(r["stale_models"].as_u64().is_some());
    }

    // ── Inventario real de cuentas (P1.3 + P1.8) ──

    /// El inventario real medido en el móvil: 4 cuentas de Kimi, 3 de
    /// DeepSeek y 1 de ChatGPT (sólo recuentos, ningún secreto).
    const INVENTARIO_REAL: &str = r#"{
      "accounts": [
        {"provider": "kimi",     "count": 4, "capabilities": ["research", "chat"]},
        {"provider": "deepseek", "count": 3, "capabilities": ["code", "chat"]},
        {"provider": "chatgpt",  "count": 1, "capabilities": ["research"]}
      ]
    }"#;

    #[test]
    fn el_inventario_real_carga_las_cuentas_gratuitas() {
        let cuentas = load_inventory(INVENTARIO_REAL).expect("inventario");
        assert_eq!(cuentas.len(), 8);
        assert!(cuentas.iter().all(|c| c.tier == "free"));
        assert!(cuentas.iter().all(|c| c.remaining_quota.is_none()));
        // Modelos por defecto del proveedor.
        assert_eq!(cuentas[0].model, "kimi-k3");
        assert!(cuentas.iter().any(|c| c.model == "deepseek-chat"));
        // Ids estables y sin duplicados.
        let mut ids: Vec<&str> = cuentas.iter().map(|c| c.id.as_str()).collect();
        ids.sort();
        let antes = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), antes, "ids duplicados");
        assert!(cuentas.iter().any(|c| c.id == "kimi-1"));
        assert!(cuentas.iter().any(|c| c.id == "deepseek-3"));
    }

    #[test]
    fn el_inventario_nunca_lleva_credenciales() {
        let con_token = r#"{"accounts":[{"provider":"kimi","count":1,"token":"abc123"}]}"#;
        let err = load_inventory(con_token).unwrap_err();
        assert!(err.contains("credenciales"), "error: {}", err);

        let con_cookie = r#"[{"provider":"kimi","count":1,"cookies":{"x":"y"}}]"#;
        let err2 = load_inventory(con_cookie).unwrap_err();
        assert!(err2.contains("credenciales"), "error: {}", err2);
    }

    #[test]
    fn un_proveedor_desconocido_exige_modelo_explicito() {
        let err =
            load_inventory(r#"{"accounts":[{"provider":"inventado","count":1}]}"#).unwrap_err();
        assert!(err.contains("model"), "error: {}", err);

        // Con modelo explícito, se acepta.
        let ok =
            load_inventory(r#"{"accounts":[{"provider":"inventado","count":1,"model":"x-1"}]}"#);
        assert!(ok.is_ok(), "error: {:?}", ok.err());
    }

    #[test]
    fn el_inventario_ida_y_vuelta_conserva_las_cuentas() {
        let cuentas = load_inventory(INVENTARIO_REAL).unwrap();
        let json = save_inventory(&cuentas);
        let vuelta = load_inventory(&json).unwrap();
        assert_eq!(vuelta.len(), cuentas.len());
        assert!(vuelta.iter().all(|c| c.tier == "free"));
        assert!(vuelta.iter().all(|c| c.remaining_quota.is_none()));
    }

    #[test]
    fn el_router_enruta_al_inventario_real_por_capacidad() {
        let cuentas = load_inventory(INVENTARIO_REAL).unwrap();
        let e = DelegateEngine::new(cuentas);
        // "code" sólo lo puede hacer deepseek en este inventario.
        let elegido = e.pick_account(&task("code", &["code"])).unwrap();
        assert!(elegido.starts_with("deepseek"), "elegida: {}", elegido);
        // "research" lo pueden kimi y chatgpt; gana la de más cuota
        // (desconocida = mediana) desempatando por calidad y prioridad:
        // determinista, pero siempre dentro de las gratuitas capaces.
        let elegido2 = e.pick_account(&task("research", &["research"])).unwrap();
        assert!(
            elegido2.starts_with("kimi") || elegido2.starts_with("chatgpt"),
            "elegida: {}",
            elegido2
        );
        // Nada de pago: el inventario es gratuito.
        assert!(e.accounts().iter().all(|c| c.tier == "free"));
    }

    // ── Bloque de delegación parasitaria ────────────────────────────────────

    fn cuenta_con_credencial(id: &str, model: &str, tier: &str) -> ProviderAccount {
        let mut a = acc(id, tier, model, &["research"], Some(100), 0);
        a.auth_kind = "api_key_file".into();
        a.auth_ref = "/data/user/0/com.agy/files/megadaemon/state/kimi.token".into();
        a
    }

    fn reply_ok(tokens: u64, latency: f64) -> ProviderReply {
        ProviderReply {
            reply: "respuesta del proveedor".into(),
            model_id: "kimi-k3".into(),
            tokens_used: tokens,
            latency_ms: latency,
            fallback_used: false,
        }
    }

    fn reply_caida() -> ProviderReply {
        ProviderReply {
            reply: "[Fallback offline activo — errores cloud: timeout]".into(),
            model_id: "local-seere".into(),
            tokens_used: 4242,
            latency_ms: 12.0,
            fallback_used: true,
        }
    }

    #[test]
    fn el_circuito_se_abre_por_cuenta_y_no_toca_las_otras() {
        let mut e = DelegateEngine::new(vec![
            acc("kimi-1", "free", "kimi-k3", &["research"], Some(10), 0),
            acc("kimi-2", "free", "kimi-k3", &["research"], Some(10), 0),
        ]);
        let id = e.submit(task("research", &["research"]));
        for _ in 0..3 {
            let mut runner = |_: &str, _: &str, _: u32| reply_caida();
            let _ = e.execute_measured_with(&id, "kimi-1", "hola", &mut runner);
        }
        let st = e.breaker_states();
        let k1 = st.iter().find(|(id, _, _)| id == "kimi-1").unwrap();
        assert_eq!(k1.1, "abierto", "estado: {:?}", st);
        assert_eq!(k1.2, 3);
        let k2 = st.iter().find(|(id, _, _)| id == "kimi-2").unwrap();
        assert_eq!(k2.1, "cerrado", "estado: {:?}", st);
    }

    #[test]
    fn con_el_circuito_abierto_el_enrutado_va_a_otra_cuenta() {
        let mut e = DelegateEngine::new(vec![
            acc("kimi-1", "free", "kimi-k3", &["research"], Some(10), 0),
            acc("kimi-2", "free", "kimi-k3", &["research"], Some(10), 0),
        ]);
        let id = e.submit(task("research", &["research"]));
        for _ in 0..3 {
            let mut runner = |_: &str, _: &str, _: u32| reply_caida();
            let _ = e.execute_measured_with(&id, "kimi-1", "hola", &mut runner);
        }
        let t = task("research", &["research"]);
        let elegido = e.pick_account_live(&t, now_epoch()).unwrap();
        assert_eq!(elegido, "kimi-2");
    }

    #[test]
    fn la_voz_local_no_se_apaga_nunca() {
        let mut e = DelegateEngine::new(vec![
            acc("kimi-1", "free", "kimi-k3", &["research"], Some(10), 0),
            acc("local-1", "local", "local-seere", &["research"], None, 0),
        ]);
        let id = e.submit(task("research", &["research"]));
        for _ in 0..3 {
            let mut runner = |_: &str, _: &str, _: u32| reply_caida();
            let _ = e.execute_measured_with(&id, "kimi-1", "hola", &mut runner);
        }
        let t = task("research", &["research"]);
        let elegido = e.pick_account_live(&t, now_epoch()).unwrap();
        assert_eq!(elegido, "local-1", "la voz local es el último recurso");
    }

    #[test]
    fn el_presupuesto_global_de_la_hora_corta_la_llamada() {
        let mut e = DelegateEngine::new(vec![acc(
            "kimi-1",
            "free",
            "kimi-k3",
            &["research"],
            Some(10),
            0,
        )]);
        e.set_hour_budget(0, None, 600);
        let id = e.submit(task("research", &["research"]));
        let mut runner = |_: &str, _: &str, _: u32| reply_ok(100, 5.0);
        let err = e
            .execute_measured_with(&id, "kimi-1", "hola", &mut runner)
            .unwrap_err();
        assert!(err.contains("presupuesto global de la hora"), "{}", err);
    }

    #[test]
    fn el_presupuesto_por_modelo_corta_la_llamada() {
        let mut e = DelegateEngine::new(vec![acc(
            "kimi-1",
            "free",
            "kimi-k3",
            &["research"],
            Some(10),
            0,
        )]);
        e.set_model_budget("kimi-k3", 0, None, 600);
        let id = e.submit(task("research", &["research"]));
        let mut runner = |_: &str, _: &str, _: u32| reply_ok(100, 5.0);
        let err = e
            .execute_measured_with(&id, "kimi-1", "hola", &mut runner)
            .unwrap_err();
        assert!(err.contains("presupuesto del modelo kimi-k3"), "{}", err);
    }

    #[test]
    fn el_coste_medido_cita_la_fuente_y_reparte_los_tokens() {
        let mut e = DelegateEngine::new(vec![acc(
            "anth-1",
            "paid",
            "claude-opus-5.5",
            &["research"],
            Some(10),
            0,
        )]);
        let id = e.submit(task("research", &["research"]));
        let mut runner = |_: &str, _: &str, _: u32| reply_ok(1000, 120.0);
        let m = e
            .execute_measured_with(&id, "anth-1", "hola", &mut runner)
            .unwrap();
        assert!(m.ok);
        assert_eq!(m.tokens_total, 1000);
        assert_eq!(m.tokens_in, 700);
        assert_eq!(m.tokens_out, 300);
        assert_eq!(m.latency_ms, 120);
        assert!(m.cost.is_verified(), "coste no verificado: {}", m.cost.note);
        assert!(
            m.cost.source.as_deref().unwrap_or("").contains("https://"),
            "sin fuente: {:?}",
            m.cost.source
        );
        assert!(m.cost.note.contains("70/30"), "nota: {}", m.cost.note);
        // 700 in + 300 out a 4 $/Mtok y 20 $/Mtok:
        //   700/1000*0.004 + 300/1000*0.020 = 0.0028 + 0.006 = 0.0088
        let usd = m.cost.usd.unwrap();
        assert!((usd - 0.0088).abs() < 1e-9, "coste: {}", usd);
    }

    #[test]
    fn un_modelo_sin_fuente_da_coste_no_verificado() {
        let mut e = DelegateEngine::new(vec![acc(
            "x-1",
            "paid",
            "modelo-inventado-9000",
            &["research"],
            Some(10),
            0,
        )]);
        let id = e.submit(task("research", &["research"]));
        let mut runner = |_: &str, _: &str, _: u32| reply_ok(1000, 10.0);
        let m = e
            .execute_measured_with(&id, "x-1", "hola", &mut runner)
            .unwrap();
        assert!(!m.cost.is_verified());
        assert!(m.cost.usd.is_none());
        assert!(
            m.cost.note.contains("NO VERIFICADO"),
            "nota: {}",
            m.cost.note
        );
    }

    #[test]
    fn si_la_nube_cae_el_fallback_local_no_cuenta_como_consumo_de_la_cuenta() {
        let mut e = DelegateEngine::new(vec![acc(
            "kimi-1",
            "free",
            "kimi-k3",
            &["research"],
            Some(10),
            0,
        )]);
        let id = e.submit(task("research", &["research"]));
        let mut runner = |_: &str, _: &str, _: u32| reply_caida();
        let m = e
            .execute_measured_with(&id, "kimi-1", "hola", &mut runner)
            .unwrap();
        assert!(!m.ok, "la nube no respondió: la cuenta falló");
        assert_eq!(
            m.tokens_total, 0,
            "los tokens son del local, no de la cuenta"
        );
        assert!(!m.cost.is_verified());
        assert!(m.error.is_some());
        assert_eq!(e.breaker("kimi-1").unwrap().failures(), 1);
    }

    #[test]
    fn el_estado_para_el_bus_no_lleva_credenciales() {
        let mut a = cuenta_con_credencial("kimi-1", "kimi-k3", "free");
        a.notes = "la clave es sk-secreto-123".into();
        let e = DelegateEngine::new(vec![a]);
        let st = e.account_statuses();
        assert_eq!(st.len(), 1);
        assert_eq!(st[0].auth_kind, "api_key_file");
        assert!(st[0].auth_ref.starts_with('/'));
        // salud honesta: sin comprobar no es "sana"
        assert!(!st[0].available);
        assert_eq!(st[0].reason, "sin comprobar");
        assert!(st[0].checked_at_epoch.is_none());
        // el JSON no lleva el texto libre del usuario (ni sus secretos)
        let j = serde_json::to_string(&st).unwrap();
        assert!(!j.contains("sk-secreto-123"), "{}", j);
        assert!(!j.contains("la clave es"), "{}", j);
    }

    #[test]
    fn la_salud_del_bus_refleja_la_ultima_llamada_real() {
        let mut e = DelegateEngine::new(vec![cuenta_con_credencial("kimi-1", "kimi-k3", "free")]);
        let id = e.submit(task("research", &["research"]));
        let mut runner = |_: &str, _: &str, _: u32| reply_ok(500, 42.0);
        e.execute_measured_with(&id, "kimi-1", "hola", &mut runner)
            .unwrap();
        let st = e.account_statuses();
        assert!(st[0].available);
        assert!(st[0].reason.contains("OK"), "motivo: {}", st[0].reason);
        assert!(st[0].checked_at_epoch.is_some());
        assert_eq!(st[0].latency_ms, Some(42));

        let mut runner2 = |_: &str, _: &str, _: u32| reply_caida();
        e.execute_measured_with(&id, "kimi-1", "hola", &mut runner2)
            .unwrap();
        let st2 = e.account_statuses();
        assert!(!st2[0].available);
        assert_eq!(st2[0].reason, "última llamada fallida");
    }

    #[test]
    fn el_presupuesto_por_hora_se_ve_en_el_estado() {
        let mut e = DelegateEngine::new(vec![acc(
            "kimi-1",
            "free",
            "kimi-k3",
            &["research"],
            Some(10),
            0,
        )]);
        e.set_model_budget("kimi-k3", 1000, Some(0.5), 10);
        let id = e.submit(task("research", &["research"]));
        let mut runner = |_: &str, _: &str, _: u32| reply_ok(400, 10.0);
        e.execute_measured_with(&id, "kimi-1", "hola", &mut runner)
            .unwrap();
        let st = e.budget_status(now_epoch());
        assert_eq!(st["por_modelo"]["kimi-k3"]["tokens_usados"], 400);
        assert_eq!(st["por_modelo"]["kimi-k3"]["llamadas_usadas"], 1);
        assert_eq!(st["global"]["llamadas_usadas"], 1);
        assert_eq!(st["medido"]["llamadas"], 1);
    }

    #[test]
    fn el_libro_de_precios_no_inventa_precios() {
        let pb = DelegateEngine::price_book();
        let c = pb.cost_of("claude-opus-5.5", 1000, 1000);
        assert!(c.is_verified());
        assert!((c.usd.unwrap() - 0.024).abs() < 1e-9);
        let c2 = pb.cost_of("modelo-que-no-existe", 1000, 1000);
        assert!(!c2.is_verified());
        assert!(c2.note.contains("NO VERIFICADO"));
    }

    /// MEDIDO (2026-12-03): el motor NUNCA se desplegaba (nadie creaba el
    /// fichero de estado) => la vista decia "not deployed" y no habia ni
    /// plan ni ajustes.  Ahora las cuentas salen del vault real.
    #[test]
    fn las_cuentas_salen_del_vault_real() {
        let vault = json!({
            "providers": [
                {
                    "id": "openrouter",
                    "vendor": "OpenRouter",
                    "model": "gpt-4o-mini",
                    "tier": "paid",
                    "auth_type": "api_key_file",
                    "enabled": true
                },
                {
                    "id": "pollinations-free",
                    "vendor": "Pollinations",
                    "model": "gpt-4o-mini",
                    "tier": "free",
                    "auth_type": "none",
                    "enabled": true
                }
            ]
        });
        let gasto = json!({
            "por_proveedor": [
                {"id": "openrouter", "usd": 0.0123, "calls": 4, "tokens_total": 9000}
            ]
        });
        let cuentas = cuentas_del_vault(&vault, &gasto);
        assert_eq!(cuentas.len(), 2, "las dos cuentas del vault: {cuentas:?}");
        let pagada = cuentas.iter().find(|c| c.id == "openrouter").unwrap();
        assert_eq!(pagada.tier, "paid");
        assert!(
            pagada.notes.contains("gasto"),
            "las notas llevan el gasto real"
        );
        assert!(
            pagada.capabilities.iter().any(|c| c == "code"),
            "un modelo de codigo tiene la capacidad code: {:?}",
            pagada.capabilities
        );
        let gratis = cuentas
            .iter()
            .find(|c| c.id == "pollinations-free")
            .unwrap();
        assert!(tier_is_free(&gratis.tier));
        assert_eq!(gratis.daily_budget_usd, 0.0, "una cuenta gratuita no gasta");

        // MEDIDO (2026-12-03, movil): el vault dice "configured" y el
        // motor lo degradaba a "paid" => los providers gratuitos parecian
        // de pago (y el motor habria gastado dinero).  El catalogo sabe el
        // tier real.
        let vault2 = json!({
            "providers": [
                {
                    "id": "google-ai-studio",
                    "vendor": "Google",
                    "model": "gemini-3.8-flash",
                    "tier": "configured",
                    "auth_type": "bearer",
                    "enabled": true
                },
                {
                    "id": "minimax-m3",
                    "vendor": "MiniMax",
                    "model": "MiniMax-M3",
                    "tier": "configured",
                    "auth_type": "bearer",
                    "enabled": true
                }
            ]
        });
        let cuentas2 = cuentas_del_vault(&vault2, &json!({}));
        let google = cuentas2
            .iter()
            .find(|c| c.id == "google-ai-studio")
            .unwrap();
        assert_eq!(google.tier, "free", "google-ai-studio es gratuito");
        let minimax = cuentas2.iter().find(|c| c.id == "minimax-m3").unwrap();
        assert_eq!(minimax.tier, "paid", "minimax es de pago");
    }

    /// El aprendizaje (EWMA) tiene que sobrevivir al reinicio: si no, el
    /// motor no aprende de verdad.
    #[test]
    fn el_aprendizaje_sobrevive_a_la_persistencia() {
        let mut e = DelegateEngine::new(vec![acc(
            "kimi-free",
            "free",
            "kimi-k3",
            &["research"],
            Some(50),
            0,
        )]);
        let id = e.submit(task("research", &["research"]));
        e.record_attempt(&id, attempt("kimi-free", "kimi-k3", true, None));
        let antes = e.score("kimi-free");
        assert!(antes > QUALITY_PRIOR, "un acierto sube la calidad: {antes}");

        // Guardar y reconstruir (lo que pasa en cada arranque).
        let estado = estado_desde_motor(&e);
        let e2 = motor_desde_estado(&estado);
        let despues = e2.score("kimi-free");
        assert!(
            (despues - antes).abs() < 1e-6,
            "el aprendizaje se conserva al reconstruir: {antes} => {despues}"
        );
    }

    /// El plan se adapta a la CUOTA: una cuenta quemada (quota 0) no
    /// recibe trabajo aunque sea la mejor.
    #[test]
    fn el_plan_se_aparta_de_las_cuentas_quemadas() {
        let mut e = DelegateEngine::new(vec![
            acc("quemada", "free", "kimi-k3", &["research"], Some(0), 99),
            acc("viva", "free", "kimi-k3", &["research"], Some(10), 0),
        ]);
        let id = e.submit(task("research", &["research"]));
        let plan = e.plan();
        let paso = plan.iter().find(|p| p.task_id == id).unwrap();
        assert_eq!(
            paso.account, "viva",
            "una cuenta con la cuota a 0 no recibe tareas: {paso:?}"
        );
    }

    /// El plan de distribución se crea con los trabajos REALES (los que
    /// entran por la API de trabajos).
    ///
    /// MEDIDO (2026-12-03): el plan salía SIEMPRE vacío porque la cola del
    /// motor no recibía los trabajos reales.
    #[test]
    fn el_plan_incluye_los_trabajos_reales() {
        let ruta = ruta_estado();
        let _ = std::fs::remove_file(&ruta);
        let motor = DelegateEngine::new(vec![
            acc(
                "kimi-free",
                "free",
                "kimi-k3",
                &["research", "writing", "summary", "code"],
                Some(50),
                0,
            ),
            acc(
                "pago",
                "paid",
                "gpt-4o-mini",
                &["research", "writing", "summary", "code"],
                Some(50),
                10,
            ),
        ]);
        guardar_estado(&motor);

        // Un trabajo real de codigo.
        encolar_trabajo(
            "t-1",
            "code.task",
            &json!({"prompt": "arregla el test que falla"}),
        );

        let estado = cargar_estado().expect("el estado del motor");
        let motor = motor_desde_estado(&estado);
        let plan = motor.plan();
        assert_eq!(plan.len(), 1, "el plan tiene el trabajo: {plan:?}");
        assert_eq!(plan[0].task_id, "job-t-1");
        assert_eq!(
            plan[0].account, "kimi-free",
            "el plan elige la cuenta gratuita: {plan:?}"
        );
        assert!(
            plan[0].reason.contains("free: the paid one is reserved"),
            "razon legible: {plan:?}"
        );

        // Y al cerrarlo, el motor aprende.
        cerrar_trabajo("t-1", "code.task", true, None);
        let estado = cargar_estado().expect("el estado del motor");
        let motor = motor_desde_estado(&estado);
        assert!(
            motor.score("kimi-free") > QUALITY_PRIOR,
            "un acierto sube la calidad: {}",
            motor.score("kimi-free")
        );
        let _ = std::fs::remove_file(&ruta);
    }
}
