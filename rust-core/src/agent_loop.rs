//! F3 — LLM agéntico recursivo (meta-agente) para MegaDaemon.
//!
//! El objetivo no es "una llamada al LLM" sino un **bucle**: decidir → llamar
//! una tool → **evaluar** → **corregirse**.  Con tres cosas que la mayoría de
//! los bucles no tienen y que aquí son requisito:
//!
//! 1. **Memoria de fallos** (`failures.ndjson`): acción, error y qué funcionó.
//!    El mismo error **no se repite en el siguiente ciclo**: antes de ejecutar,
//!    el bucle consulta la memoria y marca la acción como "evitar"; además el
//!    prompt del modelo **incluye** el resumen de lo que falló.
//! 2. **Presupuesto por hora** (no por acción) + **coste real**: tokens y
//!    latencia medidos, y el precio **con su fuente**.  Si no hay fuente ⇒
//!    `NO VERIFICADO`, nunca inventado.
//! 3. **Degradación honesta**: si el modelo devuelve basura, el bucle **no**
//!    inventa una acción: aplica un **criterio fijo** (igual que el
//!    `RuleBrain` de la voz: reclamar > preguntar > decir > callar).
//! 4. **El prompt NUNCA lleva la API key ni el token de sesión**: el prompt se
//!    construye aquí, con sólo la tarea, la memoria de fallos y la lista de
//!    proveedores (sin endpoints con credenciales).
//! 5. **Meta-agente**: enruta la petición al nodo/servicio correcto (el
//!    `service_bus` de W6 + el tablero) — eso es lo que el usuario llama
//!    "meta agente" y lo que quiere para Antigravity.
//! 6. **Circuit breaker de 3 estados** (cerrado/abierto/semiabierto) con
//!    backoff exponencial y **ventana de recuperación medida**: si cae el
//!    proveedor barato cae al siguiente, y **SEERE local es el último
//!    recurso** ⇒ el enjambre nunca se queda sin voz.
//!
//! **Restricción del móvil (load 17,65 · 128 % de IRQ · 876 procesos)**: cada
//! llamada a tool crea 2+ procesos (`su -mm -c sh -c …`).  Un bucle cerrado que
//! llame tools sin tope **tumba el móvil**.  Por eso el bucle tiene un **tope
//! duro de llamadas por tick** y un **tope de procesos de shell por tick**, y
//! el ejecutor debe reutilizar **un único shell root persistente** (socket
//! unix) en vez de un `su` por llamada.
//!
//! **No toca `providers.rs`**: el backend de chat se inyecta (`ChatBackend`).
//!
//! **Patrón 1 — el bucle como manejador de efectos** (2026-11-28): este
//! módulo ya **no** es el bucle: es la **cáscara** del bucle.  La decisión
//! (reductor), la llamada al modelo y la ejecución de las tools viven en
//! `crate::efectos` (`reducir`, `manejar_inferencia`, `manejar_herramientas`,
//! `manejar_tareas`, `bucle`).  Aquí `AgentLoop::tick` sólo construye el
//! estado puro, se lo pasa a `efectos::bucle` y devuelve su informe: **este
//! fichero no llama al modelo ni a las tools** (criterio 1 del
//! `docs/PATRONES_CLI_RUST_DEFINICION.md` §"Patrón 1").  El mismo bucle
//! sirve para el agente interactivo, el programático y el subagente: lo
//! único que cambia es el `modo` (`efectos::Perfil`).

use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::efectos;

/// Precio por modelo.  `source` es **obligatorio** para que el coste sea
/// citable; sin fuente el coste es `NO VERIFICADO` (no se inventa).
#[derive(Clone, Debug, Default)]
pub struct PriceEntry {
    pub usd_per_1k_input: Option<f64>,
    pub usd_per_1k_output: Option<f64>,
    /// Fuente del precio (URL o documento).  Sin fuente => `NO VERIFICADO`.
    pub source: Option<String>,
}

/// Resultado de coste: importe + su fuente, o `NO VERIFICADO`.
#[derive(Clone, Debug)]
pub struct Cost {
    pub usd: Option<f64>,
    pub source: Option<String>,
    pub note: String,
}

impl Cost {
    /// Coste sin precio verificable: se marca, no se estima a ojo.
    pub fn unverified(reason: &str) -> Self {
        Cost {
            usd: None,
            source: None,
            note: format!("NO VERIFICADO: {}", reason),
        }
    }

    pub fn is_verified(&self) -> bool {
        self.usd.is_some()
    }
}

/// Libro de precios por modelo.
#[derive(Clone, Debug, Default)]
pub struct PriceBook {
    entries: HashMap<String, PriceEntry>,
}

impl PriceBook {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registra un precio **con su fuente**.  Sin fuente no se registra.
    pub fn with_source(
        mut self,
        model: &str,
        usd_per_1k_input: f64,
        usd_per_1k_output: f64,
        source: &str,
    ) -> Self {
        self.entries.insert(
            model.to_string(),
            PriceEntry {
                usd_per_1k_input: Some(usd_per_1k_input),
                usd_per_1k_output: Some(usd_per_1k_output),
                source: Some(source.to_string()),
            },
        );
        self
    }

    /// Registra un precio **sin fuente**: queda como `NO VERIFICADO`.
    pub fn without_source(mut self, model: &str) -> Self {
        self.entries.insert(
            model.to_string(),
            PriceEntry {
                usd_per_1k_input: None,
                usd_per_1k_output: None,
                source: None,
            },
        );
        self
    }

    /// Coste de una llamada.  Si el modelo no está en el libro (o su entrada
    /// no tiene fuente) ⇒ `NO VERIFICADO`, **nunca** un número inventado.
    pub fn cost_of(&self, model: &str, tokens_in: u64, tokens_out: u64) -> Cost {
        match self.entries.get(model) {
            None => Cost::unverified(&format!("no hay precio registrado para {}", model)),
            Some(e) => {
                let src = match &e.source {
                    None => {
                        return Cost::unverified(&format!(
                            "el precio de {} no tiene fuente citable",
                            model
                        ))
                    }
                    Some(s) => s.clone(),
                };
                let (Some(i), Some(o)) = (e.usd_per_1k_input, e.usd_per_1k_output) else {
                    return Cost::unverified(&format!("precio incompleto para {}", model));
                };
                let usd = (tokens_in as f64 / 1000.0) * i + (tokens_out as f64 / 1000.0) * o;
                Cost {
                    usd: Some(usd),
                    source: Some(src),
                    note: String::new(),
                }
            }
        }
    }
}

/// Entrada de la memoria de fallos (una línea de `failures.ndjson`).
#[derive(Clone, Debug)]
pub struct FailureEntry {
    pub ts: u64,
    pub tick: u32,
    pub provider: String,
    pub action: String,
    pub error: String,
    pub ok: bool,
    pub detail: String,
}

impl FailureEntry {
    fn to_json(&self) -> Value {
        json!({
            "ts": self.ts,
            "tick": self.tick,
            "provider": self.provider,
            "action": self.action,
            "error": self.error,
            "ok": self.ok,
            "detail": self.detail,
        })
    }

    fn from_json(v: &Value) -> Option<Self> {
        Some(FailureEntry {
            ts: v.get("ts").and_then(|x| x.as_u64()).unwrap_or(0),
            tick: v.get("tick").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
            provider: v
                .get("provider")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            action: v
                .get("action")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            error: v
                .get("error")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            ok: v.get("ok").and_then(|x| x.as_bool()).unwrap_or(false),
            detail: v
                .get("detail")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
        })
    }
}

/// Memoria de fallos: NDJSON append-only en el `state_dir`.
#[derive(Clone, Debug)]
pub struct FailureMemory {
    path: PathBuf,
    entries: Vec<FailureEntry>,
    max_entries: usize,
}

impl FailureMemory {
    pub fn new(path: PathBuf) -> Self {
        // MEASURED (2026-12-04): the size of the memory of failures was
        // a constant; now the knob decides.
        let mut m = FailureMemory {
            path,
            entries: Vec::new(),
            max_entries: crate::effective_config::u64_de("agente.memoria_fallos_max", 500).max(1)
                as usize,
        };
        m.reload();
        m
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Recarga desde disco (NDJSON: una línea por entrada; las líneas
    /// corruptas se ignoran, no tumban la carga).
    pub fn reload(&mut self) {
        self.entries.clear();
        let Ok(text) = fs::read_to_string(&self.path) else {
            return;
        };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if let Ok(v) = serde_json::from_str::<Value>(line) {
                if let Some(e) = FailureEntry::from_json(&v) {
                    self.entries.push(e);
                }
            }
        }
        if self.entries.len() > self.max_entries {
            let drop = self.entries.len() - self.max_entries;
            self.entries.drain(0..drop);
        }
    }

    /// Registra un intento (éxito o fallo) y lo persiste.
    pub fn record(&mut self, e: FailureEntry) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("memoria de fallos: {}", e))?;
        }
        let line = serde_json::to_string(&e.to_json()).map_err(|e| e.to_string())?;
        use std::io::Write;
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .map_err(|e| format!("memoria de fallos: {}", e))?;
        writeln!(f, "{}", line).map_err(|e| format!("memoria de fallos: {}", e))?;
        self.entries.push(e);
        if self.entries.len() > self.max_entries {
            let drop = self.entries.len() - self.max_entries;
            self.entries.drain(0..drop);
        }
        Ok(())
    }

    /// Entradas del diario (sólo lectura).  Es la **semilla** del diario
    /// puro que usa el bucle de efectos (`crate::efectos`).
    pub fn entradas(&self) -> &[FailureEntry] {
        &self.entries
    }

    /// Errores recientes de una acción concreta (últimos `window` ticks).
    pub fn recent_errors(&self, action: &str, current_tick: u32, window: u32) -> Vec<String> {
        recent_errors_in(&self.entries, action, current_tick, window)
    }

    /// ¿Hay que evitar esta acción?  Si el MISMO error ya ocurrió en la
    /// ventana reciente ⇒ sí (el bucle no repite el error).
    pub fn should_avoid(&self, action: &str, current_tick: u32, window: u32) -> Option<String> {
        should_avoid_in(&self.entries, action, current_tick, window)
    }

    /// Resumen para el prompt: "acción → error (n veces)".
    pub fn summary(&self, current_tick: u32, window: u32) -> Vec<String> {
        summary_in(&self.entries, current_tick, window)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Errores recientes de una acción concreta en un diario (los últimos
/// `window` ticks).  Función ** pura**: el bucle de efectos la usa sobre su
/// diario en memoria (sin tocar el disco).
pub fn recent_errors_in(
    fallos: &[FailureEntry],
    action: &str,
    current_tick: u32,
    window: u32,
) -> Vec<String> {
    fallos
        .iter()
        .filter(|e| !e.ok && e.action == action)
        .filter(|e| current_tick.saturating_sub(e.tick) <= window)
        .map(|e| e.error.clone())
        .collect()
}

/// ¿Hay que evitar esta acción?  Si el MISMO error ya ocurrió en la ventana
/// reciente ⇒ sí (el bucle no repite el error).
pub fn should_avoid_in(
    fallos: &[FailureEntry],
    action: &str,
    current_tick: u32,
    window: u32,
) -> Option<String> {
    recent_errors_in(fallos, action, current_tick, window)
        .into_iter()
        .next()
}

/// Resumen para el prompt: "acción → error (n veces)".
pub fn summary_in(fallos: &[FailureEntry], current_tick: u32, window: u32) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for e in fallos.iter() {
        if e.ok || current_tick.saturating_sub(e.tick) > window {
            continue;
        }
        let line = format!("{} -> {} (tick {})", e.action, e.error, e.tick);
        if !out.contains(&line) {
            out.push(line);
        }
    }
    // MEASURED (2026-12-04): the number of failures shown in the
    // prompt was a constant; now the knob decides.
    out.truncate(crate::effective_config::u64_de("agente.resumen_fallos_max", 10) as usize);
    out
}

/// El diario en disco es el **sumidero** del diario puro del bucle de
/// efectos: el reductor decide qué se registra y el driver lo escribe aquí.
impl efectos::Diario for FailureMemory {
    fn entradas(&self) -> &[FailureEntry] {
        &self.entries
    }

    fn registrar(&mut self, entrada: &FailureEntry) {
        let _ = self.record(entrada.clone());
    }
}

/// Error de presupuesto.
#[derive(Clone, Debug)]
pub enum BudgetError {
    Tokens { used: u64, limit: u64 },
    Usd { used: f64, limit: f64 },
    Calls { used: u32, limit: u32 },
}

impl std::fmt::Display for BudgetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BudgetError::Tokens { used, limit } => {
                write!(
                    f,
                    "presupuesto de tokens de la hora agotado ({} / {})",
                    used, limit
                )
            }
            BudgetError::Usd { used, limit } => {
                write!(
                    f,
                    "presupuesto de coste de la hora agotado ({:.6} / {:.6})",
                    used, limit
                )
            }
            BudgetError::Calls { used, limit } => {
                write!(
                    f,
                    "presupuesto de llamadas de la hora agotado ({} / {})",
                    used, limit
                )
            }
        }
    }
}

/// Presupuesto **por hora** (ventana rodante), no por acción.
#[derive(Clone, Debug)]
pub struct HourBudget {
    pub token_limit: u64,
    pub usd_limit: Option<f64>,
    pub calls_limit: u32,
    pub window_secs: u64,
    window_start: u64,
    tokens: u64,
    usd: f64,
    calls: u32,
}

impl HourBudget {
    pub fn new(token_limit: u64, usd_limit: Option<f64>, calls_limit: u32) -> Self {
        HourBudget {
            token_limit,
            usd_limit,
            calls_limit,
            // MEASURED (2026-12-04): the window of the budget was a
            // constant (one hour); now the knob decides.
            window_secs: crate::effective_config::u64_de("agente.presupuesto_ventana_s", 3600),
            window_start: 0,
            tokens: 0,
            usd: 0.0,
            calls: 0,
        }
    }

    fn roll(&mut self, now: u64) {
        if self.window_start == 0 {
            self.window_start = now;
            return;
        }
        if now.saturating_sub(self.window_start) >= self.window_secs {
            self.window_start = now;
            self.tokens = 0;
            self.usd = 0.0;
            self.calls = 0;
        }
    }

    /// ¿Queda presupuesto?  (sin consumir)
    pub fn allows(&mut self, now: u64, tokens: u64, cost: &Cost) -> Result<(), BudgetError> {
        self.roll(now);
        if self.tokens.saturating_add(tokens) > self.token_limit {
            return Err(BudgetError::Tokens {
                used: self.tokens,
                limit: self.token_limit,
            });
        }
        if let (Some(limit), Some(usd)) = (self.usd_limit, cost.usd) {
            if self.usd + usd > limit {
                return Err(BudgetError::Usd {
                    used: self.usd,
                    limit,
                });
            }
        }
        if self.calls + 1 > self.calls_limit {
            return Err(BudgetError::Calls {
                used: self.calls,
                limit: self.calls_limit,
            });
        }
        Ok(())
    }

    /// Consume presupuesto (tras la llamada real).
    pub fn spend(&mut self, now: u64, tokens: u64, cost: &Cost) {
        self.roll(now);
        self.tokens = self.tokens.saturating_add(tokens);
        self.calls = self.calls.saturating_add(1);
        if let Some(usd) = cost.usd {
            self.usd += usd;
        }
    }

    pub fn tokens_used(&mut self, now: u64) -> u64 {
        self.roll(now);
        self.tokens
    }

    pub fn usd_used(&mut self, now: u64) -> f64 {
        self.roll(now);
        self.usd
    }

    pub fn calls_used(&mut self, now: u64) -> u32 {
        self.roll(now);
        self.calls
    }
}

/// Estados del circuit breaker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BreakerState {
    Closed,
    Open,
    HalfOpen,
}

impl BreakerState {
    pub fn as_str(&self) -> &'static str {
        match self {
            BreakerState::Closed => "cerrado",
            BreakerState::Open => "abierto",
            BreakerState::HalfOpen => "semiabierto",
        }
    }
}

/// Circuit breaker de 3 estados con backoff exponencial y **ventana de
/// recuperación medida** (cuánto tardó el proveedor en volver a responder).
#[derive(Clone, Debug)]
pub struct CircuitBreaker {
    pub name: String,
    pub failure_threshold: u32,
    pub base_backoff_secs: u64,
    pub max_backoff_secs: u64,
    pub half_open_successes_to_close: u32,
    state: BreakerState,
    failures: u32,
    opened_at: u64,
    backoff_secs: u64,
    half_open_successes: u32,
    last_recovery_secs: Option<u64>,
    recoveries: Vec<u64>,
}

impl CircuitBreaker {
    pub fn new(name: &str) -> Self {
        // MEASURED (2026-12-04): the thresholds of the breaker were
        // constants; now the knobs decide.
        CircuitBreaker {
            name: name.to_string(),
            failure_threshold: crate::effective_config::u64_de("agente.breaker_umbral_fallos", 3)
                as u32,
            base_backoff_secs: crate::effective_config::u64_de("agente.breaker_backoff_base_s", 30),
            max_backoff_secs: crate::effective_config::u64_de("agente.breaker_backoff_max_s", 900),
            half_open_successes_to_close: crate::effective_config::u64_de(
                "agente.breaker_exitos_para_cerrar",
                1,
            ) as u32,
            state: BreakerState::Closed,
            failures: 0,
            opened_at: 0,
            backoff_secs: 0,
            half_open_successes: 0,
            last_recovery_secs: None,
            recoveries: Vec::new(),
        }
    }

    pub fn state(&self) -> BreakerState {
        self.state
    }

    pub fn failures(&self) -> u32 {
        self.failures
    }

    /// ¿Se permite una llamada ahora?  En abierto sólo tras el backoff
    /// (entonces pasa a semiabierto).
    pub fn allows(&mut self, now: u64) -> bool {
        match self.state {
            BreakerState::Closed | BreakerState::HalfOpen => true,
            BreakerState::Open => {
                if now.saturating_sub(self.opened_at) >= self.backoff_secs {
                    self.state = BreakerState::HalfOpen;
                    self.half_open_successes = 0;
                    true
                } else {
                    false
                }
            }
        }
    }

    pub fn on_success(&mut self, now: u64) {
        match self.state {
            BreakerState::HalfOpen => {
                self.half_open_successes += 1;
                if self.half_open_successes >= self.half_open_successes_to_close {
                    // **Ventana de recuperación MEDIDA**: del open al close.
                    let secs = now.saturating_sub(self.opened_at);
                    self.last_recovery_secs = Some(secs);
                    self.recoveries.push(secs);
                    // MEASURED (2026-12-04): the window of the measured
                    // recoveries was a constant; now the knob decides.
                    let historial = crate::effective_config::u64_de("agente.breaker_historial", 20)
                        .max(1) as usize;
                    if self.recoveries.len() > historial {
                        self.recoveries.remove(0);
                    }
                    self.state = BreakerState::Closed;
                    self.failures = 0;
                    self.backoff_secs = 0;
                }
            }
            _ => {
                self.state = BreakerState::Closed;
                self.failures = 0;
            }
        }
    }

    pub fn on_failure(&mut self, now: u64) {
        self.failures = self.failures.saturating_add(1);
        if self.state == BreakerState::HalfOpen || self.failures >= self.failure_threshold {
            if self.state != BreakerState::Open {
                self.opened_at = now;
                self.backoff_secs = self.base_backoff_secs;
            } else {
                self.backoff_secs = (self.backoff_secs * 2).min(self.max_backoff_secs);
            }
            self.state = BreakerState::Open;
            self.half_open_successes = 0;
        }
    }

    /// Último tiempo de recuperación medido (segundos), si lo hubo.
    pub fn measured_recovery_secs(&self) -> Option<u64> {
        self.last_recovery_secs
    }

    /// Media de las recuperaciones medidas (para dimensionar el backoff con
    /// datos, no con intuición).
    pub fn mean_recovery_secs(&self) -> Option<f64> {
        if self.recoveries.is_empty() {
            return None;
        }
        let sum: u64 = self.recoveries.iter().sum();
        Some(sum as f64 / self.recoveries.len() as f64)
    }
}

/// Acción que el bucle puede ejecutar.  NUNCA se inventa una acción: si el
/// modelo no devuelve algo parseable, se usa el criterio fijo (`Action::Idle`
/// con el motivo) ✓.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Llamar a una tool del registro local.
    Tool { name: String, args: String },
    /// Enrutar a otro nodo/proveedor (meta-agente).
    Delegate { provider: String, task_type: String },
    /// Decir algo (difusión por el bus).
    Speak { text: String },
    /// No hacer nada, con motivo.
    Idle { reason: String },
}

impl Action {
    pub fn key(&self) -> String {
        match self {
            Action::Tool { name, .. } => format!("tool:{}", name),
            Action::Delegate { provider, .. } => format!("delegate:{}", provider),
            Action::Speak { .. } => "speak".to_string(),
            Action::Idle { .. } => "idle".to_string(),
        }
    }

    pub fn describe(&self) -> String {
        match self {
            Action::Tool { name, args } => format!("tool {} {}", name, args),
            Action::Delegate {
                provider,
                task_type,
            } => {
                format!("delegate {} ({})", provider, task_type)
            }
            Action::Speak { text } => format!("speak: {}", text),
            Action::Idle { reason } => format!("idle: {}", reason),
        }
    }
}

/// Parsea la decisión del modelo.  Acepta JSON (`{"action":"tool",...}`) o una
/// forma simple (`TOOL nombre {"args":...}`).  Si no hay nada interpretable
/// ⇒ `None` ⇒ el bucle degrada al criterio fijo ✓.
pub fn parse_decision(reply: &str) -> Option<Action> {
    let trimmed = reply.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        let action = v.get("action").and_then(|x| x.as_str()).unwrap_or("");
        match action {
            "tool" => {
                let name = v
                    .get("name")
                    .or_else(|| v.get("tool"))
                    .and_then(|x| x.as_str())?;
                let args = match v.get("args") {
                    Some(Value::String(s)) => s.clone(),
                    Some(other) => other.to_string(),
                    None => "{}".to_string(),
                };
                return Some(Action::Tool {
                    name: name.to_string(),
                    args,
                });
            }
            "delegate" => {
                let provider = v.get("provider").and_then(|x| x.as_str())?;
                let task_type = v
                    .get("task_type")
                    .or_else(|| v.get("task"))
                    .and_then(|x| x.as_str())
                    .unwrap_or("general");
                return Some(Action::Delegate {
                    provider: provider.to_string(),
                    task_type: task_type.to_string(),
                });
            }
            "speak" => {
                let text = v.get("text").and_then(|x| x.as_str())?;
                return Some(Action::Speak {
                    text: text.to_string(),
                });
            }
            "idle" => {
                let reason = v
                    .get("reason")
                    .and_then(|x| x.as_str())
                    .unwrap_or("sin motivo");
                return Some(Action::Idle {
                    reason: reason.to_string(),
                });
            }
            _ => {}
        }
    }
    // Forma simple: "TOOL nombre {...}" / "DELEGATE proveedor tarea"
    let upper = trimmed.to_uppercase();
    if upper.starts_with("TOOL ") {
        let rest = trimmed[5..].trim();
        let mut it = rest.splitn(2, char::is_whitespace);
        let name = it.next().unwrap_or("").trim().to_string();
        let args = it.next().unwrap_or("{}").trim().to_string();
        if !name.is_empty() {
            return Some(Action::Tool { name, args });
        }
    }
    if upper.starts_with("DELEGATE ") {
        let rest = trimmed[8..].trim();
        let mut it = rest.splitn(2, char::is_whitespace);
        let provider = it.next().unwrap_or("").trim().to_string();
        let task_type = it.next().unwrap_or("general").trim().to_string();
        if !provider.is_empty() {
            return Some(Action::Delegate {
                provider,
                task_type,
            });
        }
    }
    if upper.starts_with("SPEAK ") {
        return Some(Action::Speak {
            text: trimmed[6..].trim().to_string(),
        });
    }
    None
}

/// Proveedor del enjambre (el que decide el meta-agente a quién enrutar).
#[derive(Clone, Debug)]
pub struct ProviderRef {
    pub id: String,
    pub model: String,
    /// `true` para el proveedor local (SEERE): es el **último recurso**.
    pub local: bool,
}

impl ProviderRef {
    pub fn remote(id: &str, model: &str) -> Self {
        ProviderRef {
            id: id.to_string(),
            model: model.to_string(),
            local: false,
        }
    }

    pub fn local(id: &str, model: &str) -> Self {
        ProviderRef {
            id: id.to_string(),
            model: model.to_string(),
            local: true,
        }
    }
}

/// Respuesta del backend de chat (inyectado: no toco `providers.rs`).
#[derive(Clone, Debug)]
pub struct ChatOutcome {
    pub reply: String,
    pub tokens_used: u64,
    pub prompt_tokens: u64,
    pub latency_ms: f64,
    pub model_id: String,
}

/// Backend de chat inyectable (normalmente `providers::execute_chat`).
pub trait ChatBackend {
    fn chat(&mut self, provider: &ProviderRef, prompt: &str) -> Result<ChatOutcome, String>;
}

/// Ejecutor de acciones (tools).  Debe reutilizar **un shell root
/// persistente**; `spawns_per_call` sirve para que el bucle pueda **contar**
/// los procesos que el móvil va a sufrir.
pub trait ToolExecutor {
    fn call(&mut self, action: &Action, tick: u32) -> Result<String, String>;
    /// Procesos que crea cada llamada (2+ si abre un `su` nuevo).
    fn spawns_per_call(&self) -> u32 {
        0
    }
    /// ¿El ejecutor usa un shell persistente?  Si no, el bucle avisa.
    fn uses_persistent_shell(&self) -> bool {
        false
    }
}

/// Router del meta-agente: decide a qué nodo/servicio va la petición
/// (en producción: `service_bus::select` + el tablero).
pub trait Router {
    fn route(&self, provider: &str, task_type: &str) -> Option<String>;
    /// Tarea libre que encaja con el criterio fijo (reclamar > preguntar >
    /// decir > callar).  Si no hay ninguna ⇒ `None`.
    fn fixed_fallback_task(&self) -> Option<String> {
        None
    }
}

/// Configuración del bucle.  Los topes por tick son **duros**: son lo que
/// impide que el bucle tumbe el móvil.
#[derive(Clone, Debug)]
pub struct AgentLoopConfig {
    /// Tope duro de llamadas al LLM por tick.
    pub max_calls_per_tick: u32,
    /// Tope duro de *procesos de shell* por tick (2 por llamada si se abre un
    /// `su` nuevo ⇒ el tope impide la tormenta).
    pub max_shell_spawns_per_tick: u32,
    /// Ventana (en ticks) en la que un error se considera "repetido".
    pub failure_window_ticks: u32,
    /// Presupuesto por hora.
    pub budget: HourBudget,
}

impl Default for AgentLoopConfig {
    fn default() -> Self {
        // MEASURED (2026-12-04): the hard caps of a tick and the budget
        // of the loop were constants; now the knobs decide.
        AgentLoopConfig {
            max_calls_per_tick: crate::effective_config::u64_de("agente.max_llm_por_tick", 3)
                as u32,
            max_shell_spawns_per_tick: crate::effective_config::u64_de(
                "agente.max_shell_por_tick",
                4,
            ) as u32,
            failure_window_ticks: crate::effective_config::u64_de("agente.ventana_fallo_ticks", 5)
                as u32,
            budget: HourBudget::new(
                crate::effective_config::u64_de("agente.presupuesto_hora_tokens", 120000),
                Some(crate::effective_config::f64_de(
                    "agente.presupuesto_hora_usd",
                    1.0,
                )),
                crate::effective_config::u64_de("agente.presupuesto_hora_llamadas", 120) as u32,
            ),
        }
    }
}

/// Informe de un tick del bucle.
#[derive(Clone, Debug)]
pub struct TickReport {
    pub tick: u32,
    pub calls: u32,
    pub tokens: u64,
    pub cost: Cost,
    pub actions: Vec<String>,
    pub final_action: Action,
    pub degraded: bool,
    pub breakers: Vec<(String, BreakerState)>,
    pub provider_used: Option<String>,
    pub stopped_reason: Option<String>,
}

/// El bucle agéntico.
pub struct AgentLoop {
    pub cfg: AgentLoopConfig,
    pub failures: FailureMemory,
    pub prices: PriceBook,
    pub breakers: HashMap<String, CircuitBreaker>,
    pub providers: Vec<ProviderRef>,
    /// Modo del agente: el **mismo** bucle sirve para el interactivo, el
    /// programático y el subagente (sólo cambian los topes y los permisos:
    /// `crate::efectos::Perfil`).
    pub modo: efectos::Modo,
    tick: u32,
}

impl AgentLoop {
    pub fn new(
        cfg: AgentLoopConfig,
        failures: FailureMemory,
        prices: PriceBook,
        providers: Vec<ProviderRef>,
    ) -> Self {
        let mut breakers = HashMap::new();
        for p in &providers {
            breakers.insert(p.id.clone(), CircuitBreaker::new(&p.id));
        }
        AgentLoop {
            cfg,
            failures,
            prices,
            breakers,
            providers,
            modo: efectos::Modo::Interactivo,
            tick: 0,
        }
    }

    /// Cambia el modo del bucle (interactivo / programático / subagente).
    pub fn with_modo(mut self, modo: efectos::Modo) -> Self {
        self.modo = modo;
        self
    }

    /// Ruta canónica de la memoria de fallos: `<state_dir>/failures.ndjson`.
    pub fn default_failures_path(state_dir: &str) -> PathBuf {
        Path::new(state_dir).join("failures.ndjson")
    }

    /// Construye el prompt.  **Nunca** incluye API key, token ni secretos:
    /// sólo la tarea, la memoria de fallos y la lista de proveedores.
    ///
    /// La construcción vive en `crate::efectos` (el bucle de efectos la usa
    /// tal cual, con su diario **puro** en memoria).
    pub fn build_prompt(&self, task: &str) -> String {
        let summary = self
            .failures
            .summary(self.tick, self.cfg.failure_window_ticks);
        efectos::construir_prompt(task, &self.providers, &summary)
    }

    /// Ejecuta UN tick completo: decide → actúa → evalúa → corrige.
    ///
    /// **Patrón 1 (manejador de efectos)**: este método **no** llama al
    /// modelo ni a las tools.  Construye el estado puro, se lo pasa al bucle
    /// de efectos (`crate::efectos::bucle`) y devuelve su informe.  El
    /// modelo se llama **sólo** en `efectos::manejar_inferencia` y las tools
    /// **sólo** en `efectos::manejar_herramientas`.
    pub fn tick(
        &mut self,
        now: u64,
        task: &str,
        backend: &mut dyn ChatBackend,
        executor: &mut dyn ToolExecutor,
        router: &mut dyn Router,
    ) -> TickReport {
        // 1) Perfil del modo (los topes vienen de la configuración).
        let perfil = efectos::Perfil::for_modo(self.modo).con_cfg(&self.cfg);
        // 2) Estado puro: el diario se siembra con lo que ya está escrito.
        let estado = efectos::Estado::nuevo(
            perfil,
            self.cfg.budget.clone(),
            self.prices.clone(),
            self.providers.clone(),
            self.breakers.clone(),
            self.failures.entradas().to_vec(),
            task.to_string(),
        );
        // 3) El bucle de efectos: reduce, despacha y devuelve el informe.
        let mut deps = efectos::Deps {
            backend,
            executor,
            router,
            diario: Some(&mut self.failures),
        };
        let (estado, informe) = efectos::bucle(
            estado,
            efectos::Evento::UserInput {
                texto: task.to_string(),
                now,
            },
            &mut deps,
        );
        // 4) Volcar el estado de vuelta al bucle (breakers, presupuesto, tick).
        self.breakers = estado.breakers;
        self.cfg.budget = estado.presupuesto;
        self.tick = estado.tick;
        // 5) Informe.
        TickReport {
            tick: informe.tick,
            calls: informe.llamadas,
            tokens: informe.tokens,
            cost: informe
                .coste
                .unwrap_or_else(|| Cost::unverified("no se ha llamado a ningun proveedor")),
            actions: informe.acciones,
            final_action: informe.ultima_accion.unwrap_or(Action::Idle {
                reason: "sin accion".to_string(),
            }),
            degraded: informe.degradado,
            breakers: informe.breakers,
            provider_used: informe.proveedor_usado,
            stopped_reason: informe.detenido,
        }
    }
}

/// Ahora en segundos (epoch).  Envuelto para poder testear sin reloj real.
pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_path(name: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("megadaemon-f3-{}-{}", name, std::process::id()));
        p
    }

    struct FakeBackend {
        replies: Vec<Result<String, String>>,
        prompts: Vec<String>,
        models: Vec<String>,
    }

    impl FakeBackend {
        fn new(replies: Vec<Result<String, String>>) -> Self {
            FakeBackend {
                replies,
                prompts: Vec::new(),
                models: Vec::new(),
            }
        }
    }

    impl ChatBackend for FakeBackend {
        fn chat(&mut self, provider: &ProviderRef, prompt: &str) -> Result<ChatOutcome, String> {
            let idx = self.prompts.len();
            self.prompts.push(prompt.to_string());
            self.models.push(provider.model.clone());
            let r = self.replies.get(idx).cloned().unwrap_or_else(|| {
                Ok("{\"action\":\"idle\",\"reason\":\"sin respuestas\"}".into())
            });
            r.map(|reply| ChatOutcome {
                reply,
                tokens_used: 100,
                prompt_tokens: 50,
                latency_ms: 12.0,
                model_id: provider.model.clone(),
            })
        }
    }

    struct FakeExecutor {
        calls: Vec<String>,
        fail_on: Option<String>,
        spawns: u32,
    }

    impl FakeExecutor {
        fn new(fail_on: Option<&str>) -> Self {
            FakeExecutor {
                calls: Vec::new(),
                fail_on: fail_on.map(|s| s.to_string()),
                spawns: 2,
            }
        }
    }

    impl ToolExecutor for FakeExecutor {
        fn call(&mut self, action: &Action, _tick: u32) -> Result<String, String> {
            let k = action.key();
            self.calls.push(k.clone());
            if let Some(f) = &self.fail_on {
                if *f == k {
                    return Err("boom".to_string());
                }
            }
            Ok("hecho".to_string())
        }
        fn spawns_per_call(&self) -> u32 {
            self.spawns
        }
    }

    struct FakeRouter {
        routed: Vec<String>,
        fallback: Option<String>,
    }

    impl Router for FakeRouter {
        fn route(&self, provider: &str, task_type: &str) -> Option<String> {
            Some(format!("{}::{}", provider, task_type))
        }
        fn fixed_fallback_task(&self) -> Option<String> {
            self.fallback.clone()
        }
    }

    fn loop_with(path: PathBuf) -> AgentLoop {
        let prices = PriceBook::new()
            .with_source("m1", 0.0001, 0.0002, "precio de prueba (fuente: test)")
            .without_source("m-sin-fuente");
        AgentLoop::new(
            AgentLoopConfig::default(),
            FailureMemory::new(path),
            prices,
            vec![
                ProviderRef::remote("p1", "m1"),
                ProviderRef::local("seere", "m-local"),
            ],
        )
    }

    #[test]
    fn el_mismo_error_no_se_repite_en_el_siguiente_ciclo() {
        let path = tmp_path("memoria");
        let _ = fs::remove_file(&path);
        let mut ag = loop_with(path.clone());
        let mut backend = FakeBackend::new(vec![
            Ok("{\"action\":\"tool\",\"name\":\"shell\",\"args\":{}}".into()),
            Ok("{\"action\":\"tool\",\"name\":\"shell\",\"args\":{}}".into()),
            Ok("{\"action\":\"tool\",\"name\":\"otra\",\"args\":{}}".into()),
        ]);
        let mut ex = FakeExecutor::new(Some("tool:shell"));
        let mut router = FakeRouter {
            routed: Vec::new(),
            fallback: None,
        };

        // Tick 1: el modelo elige "shell" y la tool falla => se registra.
        let r1 = ag.tick(1000, "tarea", &mut backend, &mut ex, &mut router);
        assert!(!r1.actions.is_empty());
        assert!(ag
            .failures
            .recent_errors("tool:shell", 1, 5)
            .iter()
            .any(|e| e == "boom"));

        // El bucle se corrige EN EL MISMO tick: la segunda propuesta de la
        // misma tool se evita gracias a la memoria de fallos.
        assert!(
            r1.actions.iter().any(|a| a.contains("evitada")),
            "la segunda vuelta deberia evitar la tool que ya fallo: {:?}",
            r1.actions
        );
        // Y la tool que fallo NO se ejecuto dos veces.
        assert_eq!(
            ex.calls.iter().filter(|c| *c == "tool:shell").count(),
            1,
            "la tool que falla no debe ejecutarse otra vez: {:?}",
            ex.calls
        );
        // Tick 2: el prompt ya lleva el resumen de lo que fallo.
        let mut backend2 = FakeBackend::new(vec![Ok(
            "{\"action\":\"tool\",\"name\":\"otra\",\"args\":{}}".into(),
        )]);
        let mut ex2 = FakeExecutor::new(None);
        let mut router2 = FakeRouter {
            routed: Vec::new(),
            fallback: None,
        };
        let r2 = ag.tick(1001, "tarea", &mut backend2, &mut ex2, &mut router2);
        assert!(backend2.prompts[0].contains("YA fallo"));
        assert!(
            ex2.calls.contains(&"tool:otra".to_string()),
            "debe usar otra tool: {:?}",
            r2.actions
        );
    }

    #[test]
    fn presupuesto_por_hora_no_por_accion() {
        let mut b = HourBudget::new(1000, None, 10);
        let c = Cost {
            usd: None,
            source: None,
            note: String::new(),
        };
        assert!(b.allows(100, 500, &c).is_ok());
        b.spend(100, 500, &c);
        // Segunda llamada del mismo minuto: aún hay presupuesto (1000 tokens).
        assert!(b.allows(100, 500, &c).is_ok());
        b.spend(100, 500, &c);
        // Agotado.
        assert!(b.allows(100, 1, &c).is_err());
        // Nueva hora => se reinicia la ventana.
        assert!(b.allows(100 + 3601, 1, &c).is_ok());
    }

    #[test]
    fn coste_con_fuente_y_no_verificado() {
        let pb = PriceBook::new()
            .with_source("m1", 0.001, 0.002, "https://precio.example/2026-01")
            .without_source("m-sin-fuente");
        let c = pb.cost_of("m1", 1000, 1000);
        assert!(c.is_verified());
        assert_eq!(c.source.as_deref(), Some("https://precio.example/2026-01"));
        assert!((c.usd.unwrap() - 0.003).abs() < 1e-9);

        let c2 = pb.cost_of("m-sin-fuente", 1000, 1000);
        assert!(!c2.is_verified());
        assert!(c2.note.contains("NO VERIFICADO"));
        assert!(c2.usd.is_none());

        let c3 = pb.cost_of("modelo-desconocido", 10, 10);
        assert!(!c3.is_verified());
        assert!(c3.usd.is_none());
    }

    #[test]
    fn degradacion_honesta_cuando_el_modelo_devuelve_basura() {
        let path = tmp_path("basura");
        let _ = fs::remove_file(&path);
        let mut ag = loop_with(path);
        let mut backend = FakeBackend::new(vec![Ok("asdfghjkl qwerty no es json".into())]);
        let mut ex = FakeExecutor::new(None);
        let mut router = FakeRouter {
            routed: Vec::new(),
            fallback: Some("t-123".to_string()),
        };
        let r = ag.tick(2000, "tarea", &mut backend, &mut ex, &mut router);
        assert!(r.degraded, "debe marcar degradacion");
        match &r.final_action {
            Action::Tool { name, .. } => assert_eq!(name, "claim_task"),
            other => panic!("no debe inventar acciones, obtuve {:?}", other),
        }
        // El primer prompt no puede tener fallos previos; la memoria ya lo
        // registra para el siguiente ciclo.
        assert!(!backend.prompts[0].contains("YA fallo"));
        assert!(ag.failures.recent_errors("decision", 1, 5).len() > 0);

        // Tick 2: el prompt ya lleva el resumen de lo que fallo.
        let mut backend2 =
            FakeBackend::new(vec![Ok("{\"action\":\"idle\",\"reason\":\"x\"}".into())]);
        let mut ex2 = FakeExecutor::new(None);
        let mut router2 = FakeRouter {
            routed: Vec::new(),
            fallback: Some("t-123".into()),
        };
        ag.tick(2001, "tarea", &mut backend2, &mut ex2, &mut router2);
        assert!(
            backend2.prompts[0].contains("YA fallo"),
            "el prompt siguiente debe llevar la memoria de fallos: {}",
            backend2.prompts[0]
        );
    }

    #[test]
    fn el_prompt_no_lleva_la_key_ni_el_token() {
        let path = tmp_path("prompt");
        let _ = fs::remove_file(&path);
        let ag = loop_with(path);
        let p = ag.build_prompt("tarea");
        assert!(!p.contains("X-Seere-Auth-Token"));
        assert!(!p.contains("X-API-Key"));
        assert!(!p.contains("mdaemon_sk"));
        assert!(p.contains("tarea"));
    }

    #[test]
    fn el_prompt_lleva_los_bloques_canonicos_del_contexto() {
        // MEASURED (2026-11-28, patrón 6): `build_prompt` (el ancla estable)
        // ya NO arma el prompt a mano: lo arma `crate::context`
        // (`construir_contexto`).  Los bloques canónicos son la prueba.
        let path = tmp_path("prompt-bloques");
        let _ = fs::remove_file(&path);
        let ag = loop_with(path);
        let p = ag.build_prompt("tarea");
        assert!(p.contains("[SISTEMA]"), "{}", p);
        assert!(p.contains("[REGLAS]"), "{}", p);
        assert!(p.contains("[ENTRADA]"), "{}", p);
        assert!(p.contains("Tarea: tarea"), "{}", p);
    }

    #[test]
    fn circuit_breaker_tres_estados_con_backoff() {
        let mut br = CircuitBreaker::new("p1");
        br.base_backoff_secs = 10;
        assert_eq!(br.state(), BreakerState::Closed);
        br.on_failure(100);
        br.on_failure(101);
        assert_eq!(br.state(), BreakerState::Closed); // umbral = 3
        br.on_failure(102);
        assert_eq!(br.state(), BreakerState::Open);
        assert!(!br.allows(105), "sigue en backoff");
        assert!(br.allows(112), "pasado el backoff => semiabierto");
        assert_eq!(br.state(), BreakerState::HalfOpen);
        br.on_success(115);
        assert_eq!(br.state(), BreakerState::Closed);
        // Ventana de recuperación MEDIDA.
        assert_eq!(br.measured_recovery_secs(), Some(13));
    }

    #[test]
    fn cadena_de_proveedores_y_ultimo_recurso_local() {
        let path = tmp_path("cadena");
        let _ = fs::remove_file(&path);
        let mut ag = loop_with(path);
        // "p1" falla => el bucle debe pasar a "seere" (el local).
        let mut backend = FakeBackend::new(vec![Err("sin credenciales".into())]);
        let mut ex = FakeExecutor::new(None);
        let mut router = FakeRouter {
            routed: Vec::new(),
            fallback: None,
        };
        let r = ag.tick(3000, "tarea", &mut backend, &mut ex, &mut router);
        assert_eq!(r.provider_used.as_deref(), Some("seere"));
        // El breaker de "p1" cuenta el fallo (umbral=3) pero todavia no se
        // abre: en el mismo tick basta con pasar al siguiente de la cadena.
        assert_eq!(ag.breakers.get("p1").unwrap().failures(), 1);
        assert_eq!(ag.breakers.get("p1").unwrap().state(), BreakerState::Closed);
    }

    #[test]
    fn tope_duro_de_llamadas_por_tick() {
        let path = tmp_path("tope");
        let _ = fs::remove_file(&path);
        let mut ag = loop_with(path);
        ag.cfg.max_calls_per_tick = 2;
        let mut backend = FakeBackend::new(vec![
            Err("e1".into()),
            Err("e2".into()),
            Err("e3".into()),
            Err("e4".into()),
        ]);
        let mut ex = FakeExecutor::new(None);
        let mut router = FakeRouter {
            routed: Vec::new(),
            fallback: None,
        };
        let r = ag.tick(4000, "tarea", &mut backend, &mut ex, &mut router);
        assert!(r.calls <= 2, "no debe pasar del tope: {}", r.calls);
    }
}
