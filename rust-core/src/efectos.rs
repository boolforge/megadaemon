//! Pattern 1 — The agent loop as **effects handler**.
//!
//! **Fuente medida**: `affogato/agent/effects/{handler,inference,tasks,tools}.rs`
//! (el crate `affogato` del CLI Devin en Rust, medido en
//! `docs/RE_DEVIN_CLI_RUST.md` §2.1) y el contrato del
//! `docs/PATRONES_CLI_RUST_DEFINICION.md` §"Patrón 1" (líneas 15-53).
//!
//! **Contrato**
//! * Entrada: un **evento** (`UserInput`, `ToolResult`, `TaskDone`, `Tick`).
//! * Salida: `(estado', efectos[])` — el reductor **NO ejecuta nada**.
//! * Each effect is dispatched by **a handler**, which returns the event
//!   siguiente.
//!
//! ```text
//! bucle(state, evento):
//!     (state, efectos) = reducir(state, evento)
//!     for e in efectos:
//!         evento' = manejar(e)      # inferencia | herramientas | tareas
//!         state = bucle(state, evento')
//! ```
//!
//! Aquí la recursión del pseudocódigo es una **pila explícita** (`bucle`):
//! same order (depth, effect by effect) without overflowing the stack of the
//! process, and with a **hard event cap** that guarantees that it ends.
//!
//! **Reglas duras**
//! * [`reducir`] es **PURO**: no llama al modelo, no llama a las tools y no
//! does I/O.  It only returns the list of effects.
//! * Quien llama al modelo es [`manejar_inferencia`]; quien llama a las tools
//!   es [`manejar_herramientas`]; quien lanza trabajo asíncrono (y consulta el
//!   criterio fijo) es [`manejar_tareas`].
//! * The same loop is used for the **interactive** agent, the **programmatic** agent
//!   y el **subagente**: lo único que cambia es el [`Perfil`] (el "modo").
//! * La E/S del diario de fallos la hace el **driver** ([`bucle`]) a través
//!   del [`Diario`], nunca el reductor.
//!
//! **Dependencies**: this module uses **only** types from the crate itself
//! (`crate::`), concretamente de `crate::agent_loop` ([`Action`], [`Cost`],
//! [`PriceBook`], [`ChatBackend`], [`ToolExecutor`], [`Router`], …): son los
//! data that the loop already handled before the refactor.  **It doesn't** matter at all
//! de `providers.rs` ni de ninguna tool: el modelo y las tools entran por los
//! traits injected, so the module can be tested alone.
//!
//! **Punto de cableado** (medido 2026-11-28, refactor aplicado):
//! `rust-core/src/agent_loop.rs:935` (`AgentLoop::tick`) es el único punto
//! that plays the loop.  Before the refactor that method called the model
//! (`backend.chat(...)`, entonces en `agent_loop.rs:941`) y a las tools
//! (`executor.call(...)`, entonces en `agent_loop.rs:1131`) **en línea**.
//! Ahora `AgentLoop::tick` sólo:
//!   1. construye el [`Estado`] puro (`agent_loop.rs:946`),
//!   2. llama a [`bucle`] (`agent_loop.rs:962`),
//!   3. vuelca el estado y devuelve el [`Informe`] (`agent_loop.rs:971`,
//!      `agent_loop.rs:975`).
//! Model and tool calls are **only** in
//! [`manejar_inferencia`] (`efectos.rs:957`) y [`manejar_herramientas`]
//! (`efectos.rs:980`).
//!
//! **INTEGRATION REQUIREMENT**: this module has to be declared in
//! `rust-core/src/lib.rs` (`pub mod efectos;`), junto a `pub mod agent_loop;`.
//! Sin esa línea el crate no compila (`agent_loop.rs` usa `crate::efectos`).

use std::collections::HashMap;

use serde_json::json;

use crate::agent_loop::{
    parse_decision, Action, AgentLoopConfig, BreakerState, ChatBackend, ChatOutcome,
    CircuitBreaker, Cost, FailureEntry, HourBudget, PriceBook, ProviderRef, Router, ToolExecutor,
};

/// Agent mode.  The **same** loop serves all three: the only thing that
/// cambia es el [`Perfil`] (topes y permisos).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modo {
    /// Console/Chat Agent: Talks to the person and can delegate.
    Interactivo,
    /// Programmatic agent (no UI): returns a result, does not speak.
    Programatico,
    /// Subagent: limited work and **without** delegation (avoids recursion).
    Subagente,
}

impl Modo {
    /// Nombre estable (informes y logs).
    pub fn as_str(&self) -> &'static str {
        match self {
            Modo::Interactivo => "interactivo",
            Modo::Programatico => "programatico",
            Modo::Subagente => "subagente",
        }
    }
}

/// Loop caps and permissions for a specific mode.
#[derive(Clone, Debug)]
pub struct Perfil {
    /// Mode (informative: the stops are the ones who rule).
    pub modo: Modo,
    /// Tope duro de llamadas al modelo por tick.
    pub max_calls_per_tick: u32,
    /// Hard cap on events processed per loop (prevents crashes).
    pub max_eventos: u32,
    /// Hard cap on shell processes per tick (mobile is the scarce resource).
    pub max_shell_spawns_per_tick: u32,
    /// Window (in ticks) in which an error is considered "repeated".
    pub ventana_fallos_ticks: u32,
    /// Can the agent delegate to another node?
    pub permite_delegar: bool,
    /// Can the agent speak (bus broadcast)?
    pub permite_hablar: bool,
    /// ¿Se persiste el diario de fallos en disco?
    pub persiste_fallos: bool,
}

impl Perfil {
    /// Default profile of a mode.
    pub fn for_modo(modo: Modo) -> Self {
        match modo {
            Modo::Interactivo => Perfil {
                modo,
                max_calls_per_tick: 3,
                max_eventos: 64,
                max_shell_spawns_per_tick: 4,
                ventana_fallos_ticks: 5,
                permite_delegar: true,
                permite_hablar: true,
                persiste_fallos: true,
            },
            Modo::Programatico => Perfil {
                modo,
                max_calls_per_tick: 3,
                max_eventos: 48,
                max_shell_spawns_per_tick: 4,
                ventana_fallos_ticks: 5,
                permite_delegar: true,
                permite_hablar: false,
                persiste_fallos: true,
            },
            Modo::Subagente => Perfil {
                modo,
                max_calls_per_tick: 2,
                max_eventos: 32,
                max_shell_spawns_per_tick: 2,
                ventana_fallos_ticks: 3,
                permite_delegar: false,
                permite_hablar: false,
                persiste_fallos: false,
            },
        }
    }

    /// Applies loop configuration stops.  The permissions of
    /// mode (delegate / speak / persist) **does not** touch: they are decided by the
    /// mode, not the numerical setting.
    pub fn con_cfg(mut self, cfg: &AgentLoopConfig) -> Self {
        self.max_calls_per_tick = cfg.max_calls_per_tick;
        self.max_shell_spawns_per_tick = cfg.max_shell_spawns_per_tick;
        self.ventana_fallos_ticks = cfg.failure_window_ticks;
        self
    }
}

/// Evento de entrada del bucle.
#[derive(Clone, Debug)]
pub enum Evento {
    /// Person (or shift task) entry: Opens a new tick.
    UserInput { texto: String, now: u64 },
    /// Planner heartbeat: pending work continues; if **no** there is
    /// nada pendiente no produce ningún efecto.
    Tick { now: u64 },
    /// The model responded (or failed).
    InferenciaTerminada {
        provider: ProviderRef,
        resultado: Result<ChatOutcome, String>,
        now: u64,
    },
    /// Una tool terminó.
    ToolResult {
        accion: Action,
        ok: bool,
        salida: String,
        error: Option<String>,
        now: u64,
    },
    /// An asynchronous task has finished (arrives from outside the loop).
    TaskDone {
        id: String,
        ok: bool,
        detalle: String,
        now: u64,
    },
    /// The router resolved a delegation.
    RutaResuelta {
        provider: String,
        task_type: String,
        destino: Option<String>,
        now: u64,
    },
    /// The fixed criterion returned a free task (or none).
    CriterioFijo { tarea: Option<String>, now: u64 },
    /// The asynchronous task was integrated: the loop can continue.
    TareaCerrada { id: String, ok: bool, now: u64 },
    /// No effect event (a handler received an effect that was not its own).
    Inerte { now: u64 },
}

impl Evento {
    /// Reloj lógico del evento (epoch en segundos).
    pub fn now(&self) -> u64 {
        match self {
            Evento::UserInput { now, .. }
            | Evento::Tick { now }
            | Evento::InferenciaTerminada { now, .. }
            | Evento::ToolResult { now, .. }
            | Evento::TaskDone { now, .. }
            | Evento::RutaResuelta { now, .. }
            | Evento::CriterioFijo { now, .. }
            | Evento::TareaCerrada { now, .. }
            | Evento::Inerte { now } => *now,
        }
    }

    /// Nombre estable del evento (informes y logs).
    pub fn as_str(&self) -> &'static str {
        match self {
            Evento::UserInput { .. } => "user_input",
            Evento::Tick { .. } => "tick",
            Evento::InferenciaTerminada { .. } => "inferencia_terminada",
            Evento::ToolResult { .. } => "tool_result",
            Evento::TaskDone { .. } => "task_done",
            Evento::RutaResuelta { .. } => "ruta_resuelta",
            Evento::CriterioFijo { .. } => "criterio_fijo",
            Evento::TareaCerrada { .. } => "tarea_cerrada",
            Evento::Inerte { .. } => "inerte",
        }
    }
}

/// Effect: An action that the loop **proposes** and that is executed by a handler.
/// The reducer never executes them: it just lists them.
#[derive(Clone, Debug)]
pub enum Efecto {
    /// Ask the model for the next turn.
    Inferencia {
        provider: ProviderRef,
        prompt: String,
        now: u64,
    },
    /// Run a tool (or talk on the bus).
    Herramientas { accion: Action, tick: u32, now: u64 },
    /// Lanzar trabajo asíncrono.
    Tareas { tarea: Tarea, now: u64 },
}

/// Asynchronous job that launches the loop.
#[derive(Clone, Debug)]
pub enum Tarea {
    /// Route to another node (meta-agent): the router decides the destination.
    Enrutar { provider: String, task_type: String },
    /// Consult the fixed criteria (claim a task from the board).
    CriterioFijo,
    /// Integrate the result of a completed task.
    Cerrar {
        id: String,
        ok: bool,
        detalle: String,
    },
}

/// Loop status.  **Pure**: has no reference to the model, the
/// tools or disk.  Everything the reducer needs is here.
#[derive(Clone, Debug)]
pub struct Estado {
    /// Topes y permisos del modo.
    pub perfil: Perfil,
    /// Presupuesto por hora (ventana rodante).
    pub presupuesto: HourBudget,
    /// Libro de precios (con fuente; sin fuente ⇒ `NO VERIFICADO`).
    pub precios: PriceBook,
    /// Swarm suppliers (the local is the last resort).
    pub proveedores: Vec<ProviderRef>,
    /// Circuit breakers (uno por proveedor).
    pub breakers: HashMap<String, CircuitBreaker>,
    /// Failure log **in memory** (the reducer only reads and writes it).
    pub fallos: Vec<FailureEntry>,
    /// Tope de entradas del diario en memoria.
    pub max_registros: usize,
    /// Entries decided by the reducer and **pending to persist**
    /// (the driver empties them).
    pub pendientes: Vec<FailureEntry>,
    /// Número de tick.
    pub tick: u32,
    /// Reloj lógico del evento en curso.
    pub now: u64,
    /// Tarea/prompt activo.
    pub tarea: String,
    /// ¿Queda trabajo pendiente (para el latido `Tick`)?
    pub trabajo_pendiente: bool,
    /// Llamadas al modelo en este tick.
    pub llamadas: u32,
    /// Tokens gastados en este tick.
    pub tokens: u64,
    /// Coste real del último turno (con su fuente o `NO VERIFICADO`).
    pub coste: Option<Cost>,
    /// Narration of the tick (what the person sees).
    pub acciones: Vec<String>,
    /// Última acción ejecutada.
    pub ultima_accion: Option<Action>,
    /// Proveedor usado en este tick.
    pub proveedor_usado: Option<String>,
    /// Did the model return garbage and had to be downgraded?
    pub degradado: bool,
    /// Motivo de parada (si lo hay).
    pub detenido: Option<String>,
    /// Último error del tick (se usa como `stopped_reason` si no hay otro).
    pub ultimo_error: Option<String>,
    /// Providers already tried in this tick (they are not repeated).
    pub probados: Vec<String>,
    /// Procesos de shell gastados en este tick.
    pub shells: u32,
    /// Processes created by each call (reported by the executor).
    pub spawns_por_llamada: u32,
    /// Is the tick over?
    pub fin_del_tick: bool,
    /// State of the breakers **at the start** of the tick (report).
    pub breakers_inicio: Vec<(String, BreakerState)>,
}

impl Estado {
    /// New condition.  The diary is seeded with the entries already known
    /// (las lee el driver del [`Diario`]).
    pub fn nuevo(
        perfil: Perfil,
        presupuesto: HourBudget,
        precios: PriceBook,
        proveedores: Vec<ProviderRef>,
        breakers: HashMap<String, CircuitBreaker>,
        fallos: Vec<FailureEntry>,
        tarea: String,
    ) -> Self {
        let mut breakers = breakers;
        for p in &proveedores {
            breakers
                .entry(p.id.clone())
                .or_insert_with(|| CircuitBreaker::new(&p.id));
        }
        let breakers_inicio = breakers
            .iter()
            .map(|(k, v)| (k.clone(), v.state()))
            .collect();
        Estado {
            perfil,
            presupuesto,
            precios,
            proveedores,
            breakers,
            fallos,
            max_registros: 500,
            pendientes: Vec::new(),
            tick: 0,
            now: 0,
            tarea,
            trabajo_pendiente: false,
            llamadas: 0,
            tokens: 0,
            coste: None,
            acciones: Vec::new(),
            ultima_accion: None,
            proveedor_usado: None,
            degradado: false,
            detenido: None,
            ultimo_error: None,
            probados: Vec::new(),
            shells: 0,
            spawns_por_llamada: 0,
            fin_del_tick: false,
            breakers_inicio,
        }
    }

    /// Resets the one-tick counters (the global state — breakers,
    /// presupuesto, diario — **no** se reinicia).
    fn reiniciar_tick(&mut self) {
        self.llamadas = 0;
        self.tokens = 0;
        self.coste = None;
        self.acciones.clear();
        self.ultima_accion = None;
        self.proveedor_usado = None;
        self.degradado = false;
        self.detenido = None;
        self.ultimo_error = None;
        self.probados.clear();
        self.shells = 0;
        self.fin_del_tick = false;
        self.breakers_inicio = self
            .breakers
            .iter()
            .map(|(k, v)| (k.clone(), v.state()))
            .collect();
    }

    /// Logs a failure to the **in-memory** journal (pure).  The writing in
    /// disco la hace el driver (`bucle`) a través del [`Diario`].
    fn registrar_fallo(&mut self, entrada: FailureEntry) {
        self.pendientes.push(entrada.clone());
        self.fallos.push(entrada);
        if self.fallos.len() > self.max_registros {
            let drop = self.fallos.len() - self.max_registros;
            self.fallos.drain(0..drop);
        }
    }
}

/// Report a loop turn.
#[derive(Clone, Debug, Default)]
pub struct Informe {
    /// Número de tick.
    pub tick: u32,
    /// Llamadas al modelo.
    pub llamadas: u32,
    /// Tokens gastados.
    pub tokens: u64,
    /// Coste real del último turno.
    pub coste: Option<Cost>,
    /// Narración del tick.
    pub acciones: Vec<String>,
    /// Última acción ejecutada.
    pub ultima_accion: Option<Action>,
    /// Was there degradation (the model did not return a usable action)?
    pub degradado: bool,
    /// State of the breakers at the beginning of the tick.
    pub breakers: Vec<(String, BreakerState)>,
    /// Proveedor usado.
    pub proveedor_usado: Option<String>,
    /// Motivo de parada.
    pub detenido: Option<String>,
}

/// Fault log sink: **I/O lives here**, never in the
/// reducer.  The reducer only *decides* what is recorded.
pub trait Diario {
    /// Entries already registered (seed of the pure state).
    fn entradas(&self) -> &[FailureEntry];
    /// An input already decided by the reducer persists.
    fn registrar(&mut self, entrada: &FailureEntry);
}

/// Injected dependencies of the loop: the model, the tools and the router.
pub struct Deps<'a> {
    /// Backend de chat (el modelo).  Lo invoca **sólo** [`manejar_inferencia`].
    pub backend: &'a mut dyn ChatBackend,
    /// Ejecutor de tools.  Lo invoca **sólo** [`manejar_herramientas`].
    pub executor: &'a mut dyn ToolExecutor,
    /// Router del meta-agente.  Lo invoca **sólo** [`manejar_tareas`].
    pub router: &'a mut dyn Router,
    /// Sumidero del diario de fallos (`None` = sólo memoria).
    pub diario: Option<&'a mut dyn Diario>,
}

/// Driver step: an event that needs to be reduced, or the effects that remain
/// to ship from a previous reduction.
enum Paso {
    Evento(Evento),
    Efectos(Vec<Efecto>),
}

// ---------------------------------------------------------------------------
// El reductor (PURO)
// ---------------------------------------------------------------------------

/// **El reductor**: `(estado, evento) -> (estado, efectos)`.
///
/// Pure: **does not** call the model, **does not** call the tools and **does not** do I/O.
/// It only decides which effects must be dispatched and with what data.
pub fn reducir(estado: Estado, evento: Evento) -> (Estado, Vec<Efecto>) {
    let mut estado = estado;
    let now = evento.now();
    estado.now = now;
    match evento {
        Evento::UserInput { texto, .. } => {
            // A new entry opens a tick: counters reset.
            estado.tick = estado.tick.saturating_add(1);
            estado.reiniciar_tick();
            estado.tarea = texto;
            estado.trabajo_pendiente = true;
            let efectos = planificar_inferencia(&mut estado, now);
            (estado, efectos)
        }
        Evento::Tick { .. } => {
            // Heartbeat: If nothing is pending, **no** effect.
            estado.tick = estado.tick.saturating_add(1);
            if !estado.trabajo_pendiente {
                return (estado, Vec::new());
            }
            let efectos = planificar_inferencia(&mut estado, now);
            (estado, efectos)
        }
        Evento::InferenciaTerminada {
            provider,
            resultado,
            now,
        } => {
            estado.llamadas = estado.llamadas.saturating_add(1);
            match resultado {
                Err(e) => {
                    if let Some(br) = estado.breakers.get_mut(&provider.id) {
                        br.on_failure(now);
                    }
                    estado.ultimo_error = Some(e.clone());
                    estado.registrar_fallo(FailureEntry {
                        ts: now,
                        tick: estado.tick,
                        provider: provider.id.clone(),
                        action: "decision".to_string(),
                        error: e,
                        ok: false,
                        detail: "el proveedor fallo antes de decidir".to_string(),
                    });
                    // Next supplier in the chain (the store is the last).
                    let efectos = continuar_o_parar(&mut estado, now);
                    (estado, efectos)
                }
                Ok(outcome) => {
                    if let Some(br) = estado.breakers.get_mut(&provider.id) {
                        br.on_success(now);
                    }
                    // Coste real: tokens medidos + precio **con fuente**.
                    let cost = estado.precios.cost_of(
                        &outcome.model_id,
                        outcome.prompt_tokens,
                        outcome.tokens_used,
                    );
                    estado.presupuesto.spend(now, outcome.tokens_used, &cost);
                    estado.tokens = estado.tokens.saturating_add(outcome.tokens_used);
                    estado.coste = Some(cost);
                    match parse_decision(&outcome.reply) {
                        // No interpretable ⇒ **criterio fijo** (nunca inventar).
                        None => {
                            estado.degradado = true;
                            estado.registrar_fallo(FailureEntry {
                                ts: now,
                                tick: estado.tick,
                                provider: provider.id.clone(),
                                action: "decision".to_string(),
                                error: "respuesta no interpretable".to_string(),
                                ok: false,
                                detail: outcome.reply.chars().take(120).collect::<String>(),
                            });
                            // El criterio fijo lo consulta el manejador de
                            // tareas: el reductor no pregunta al router.
                            (
                                estado,
                                vec![Efecto::Tareas {
                                    tarea: Tarea::CriterioFijo,
                                    now,
                                }],
                            )
                        }
                        Some(accion) => {
                            // Fault memory: DO NOT repeat the same error.
                            let previa = crate::agent_loop::should_avoid_in(
                                &estado.fallos,
                                &accion.key(),
                                estado.tick,
                                estado.perfil.ventana_fallos_ticks,
                            );
                            if let Some(prev) = previa {
                                estado.acciones.push(format!(
                                    "evitada {} (ya fallo con: {})",
                                    accion.key(),
                                    prev
                                ));
                                estado.registrar_fallo(FailureEntry {
                                    ts: now,
                                    tick: estado.tick,
                                    provider: provider.id.clone(),
                                    action: accion.key(),
                                    error: prev,
                                    ok: false,
                                    detail: "evitada por memoria de fallos".to_string(),
                                });
                                // The model sees the memory at the following prompt.
                                let efectos = continuar_o_parar(&mut estado, now);
                                (estado, efectos)
                            } else {
                                match plan_accion(&mut estado, accion.clone(), now) {
                                    Some(efecto) => (estado, vec![efecto]),
                                    None => {
                                        let efectos = accion_descartada(&mut estado, &accion, now);
                                        (estado, efectos)
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        Evento::ToolResult {
            accion,
            ok,
            salida,
            error,
            now,
        } => {
            let provider = estado.proveedor_usado.clone().unwrap_or_default();
            match &error {
                Some(e) => {
                    estado
                        .acciones
                        .push(format!("{} -> ERROR {}", accion.describe(), e));
                    estado.registrar_fallo(FailureEntry {
                        ts: now,
                        tick: estado.tick,
                        provider: provider.clone(),
                        action: accion.key(),
                        error: e.clone(),
                        ok: false,
                        detail: "error al ejecutar la tool".to_string(),
                    });
                }
                None => {
                    let short: String = salida.chars().take(160).collect();
                    estado
                        .acciones
                        .push(format!("{} -> {}", accion.describe(), short));
                }
            }
            // On the degraded road the tick already ended with the fallback: it was not
            // duplicates the record of the action result.
            if !estado.degradado {
                estado.registrar_fallo(FailureEntry {
                    ts: now,
                    tick: estado.tick,
                    provider,
                    action: accion.key(),
                    error: if ok {
                        String::new()
                    } else {
                        "error de la tool".to_string()
                    },
                    ok,
                    detail: accion.describe(),
                });
            }
            estado.ultima_accion = Some(accion);
            if !ok {
                if estado.degradado {
                    // El criterio fijo manda: el tick termina igual.
                    estado.fin_del_tick = true;
                    return (estado, Vec::new());
                }
                estado.ultimo_error = Some("la tool fallo".to_string());
                let efectos = continuar_o_parar(&mut estado, now);
                return (estado, efectos);
            }
            estado.fin_del_tick = true;
            (estado, Vec::new())
        }
        Evento::TaskDone {
            id,
            ok,
            detalle,
            now,
        } => {
            estado
                .acciones
                .push(format!("tarea {} terminada: {}", id, detalle));
            estado.trabajo_pendiente = true;
            (
                estado,
                vec![Efecto::Tareas {
                    tarea: Tarea::Cerrar { id, ok, detalle },
                    now,
                }],
            )
        }
        Evento::RutaResuelta {
            provider,
            task_type,
            destino,
            now,
        } => {
            let accion = Action::Delegate {
                provider: provider.clone(),
                task_type: task_type.clone(),
            };
            let ok = match &destino {
                Some(d) => {
                    estado
                        .acciones
                        .push(format!("enrutado a {} ({})", d, task_type));
                    true
                }
                None => {
                    estado.acciones.push(format!(
                        "sin destino para {} ({}): delegacion rechazada",
                        provider, task_type
                    ));
                    false
                }
            };
            estado.registrar_fallo(FailureEntry {
                ts: now,
                tick: estado.tick,
                provider: estado.proveedor_usado.clone().unwrap_or_default(),
                action: accion.key(),
                error: if ok {
                    String::new()
                } else {
                    "error de la tool".to_string()
                },
                ok,
                detail: accion.describe(),
            });
            estado.ultima_accion = Some(accion);
            if !ok {
                estado.ultimo_error = Some("la tool fallo".to_string());
                let efectos = continuar_o_parar(&mut estado, now);
                return (estado, efectos);
            }
            estado.fin_del_tick = true;
            (estado, Vec::new())
        }
        Evento::CriterioFijo { tarea, now } => {
            let fallback = match &tarea {
                Some(t) => Action::Tool {
                    name: "claim_task".to_string(),
                    args: json!({ "task": t }).to_string(),
                },
                None => Action::Idle {
                    reason: "el modelo no devolvio una accion utilizable: criterio fijo = callar"
                        .to_string(),
                },
            };
            estado.acciones.push(format!(
                "respuesta no interpretable -> criterio fijo: {}",
                fallback.describe()
            ));
            match plan_accion(&mut estado, fallback.clone(), now) {
                Some(efecto) => (estado, vec![efecto]),
                None => {
                    let efectos = accion_descartada(&mut estado, &fallback, now);
                    (estado, efectos)
                }
            }
        }
        Evento::TareaCerrada { now, .. } => {
            // The task was integrated: the loop continues (the model sees the
            // result in the next prompt).
            let efectos = continuar_o_parar(&mut estado, now);
            (estado, efectos)
        }
        Evento::Inerte { .. } => (estado, Vec::new()),
    }
}

/// Decide the next step: ask the model for another turn or stop the tick.
fn continuar_o_parar(estado: &mut Estado, now: u64) -> Vec<Efecto> {
    if estado.llamadas >= estado.perfil.max_calls_per_tick {
        estado.fin_del_tick = true;
        return Vec::new();
    }
    planificar_inferencia(estado, now)
}

/// Planea la llamada al modelo: presupuesto ⇒ prompt ⇒ proveedor.
///
/// `None` = no se puede llamar (presupuesto o cadena de proveedores
/// exhausted): the tick stops with its reason.
fn planificar_inferencia(estado: &mut Estado, now: u64) -> Vec<Efecto> {
    // 0) Tope duro de llamadas por tick.
    if estado.llamadas >= estado.perfil.max_calls_per_tick {
        estado.fin_del_tick = true;
        return Vec::new();
    }
    // 1) Is there a budget left for the hour?
    let probe = Cost::unverified("antes de llamar no se conoce el coste");
    if let Err(e) = estado.presupuesto.allows(now, 0, &probe) {
        let motivo = e.to_string();
        estado.detenido = Some(motivo.clone());
        estado.ultima_accion = Some(Action::Idle { reason: motivo });
        estado.fin_del_tick = true;
        return Vec::new();
    }
    // 2) Prompt (with fault memory; **never** with credentials).
    let prompt = construir_prompt(&estado.tarea, &estado.proveedores, &resumen_fallos(estado));
    // 3) Supplier: chain with breaker; The venue is the last resort.
    let Some(provider) = elegir_proveedor(estado, now) else {
        estado.detenido = Some("todos los proveedores en abierto".to_string());
        estado.ultima_accion = Some(Action::Idle {
            reason: "circuit breaker: no hay proveedor disponible".to_string(),
        });
        estado.fin_del_tick = true;
        return Vec::new();
    };
    estado.proveedor_usado = Some(provider.id.clone());
    estado.probados.push(provider.id.clone());
    vec![Efecto::Inferencia {
        provider,
        prompt,
        now,
    }]
}

/// Choose supplier: chain with breaker; the local (SEERE) is the last
/// resource and a provider already failed on this tick is not retried.
fn elegir_proveedor(estado: &mut Estado, now: u64) -> Option<ProviderRef> {
    let order: Vec<ProviderRef> = estado
        .proveedores
        .iter()
        .filter(|p| !p.local)
        .cloned()
        .chain(estado.proveedores.iter().filter(|p| p.local).cloned())
        .collect();
    for p in order {
        if estado.probados.contains(&p.id) {
            continue;
        }
        let br = estado
            .breakers
            .entry(p.id.clone())
            .or_insert_with(|| CircuitBreaker::new(&p.id));
        if br.allows(now) {
            return Some(p);
        }
    }
    None
}

/// Decides how an action is executed: applies the **shell hard stop** and
/// devuelve el efecto.  `None` = la acción se descarta (tope o permiso).
fn plan_accion(estado: &mut Estado, accion: Action, now: u64) -> Option<Efecto> {
    // Hard cap on shell processes per tick (mobile is the scarce resource:
    // cada `su` son 2+ procesos).
    let spawns = estado.spawns_por_llamada;
    if estado.shells.saturating_add(spawns) > estado.perfil.max_shell_spawns_per_tick {
        estado.acciones.push(format!(
            "tope de shell del tick alcanzado ({} + {} > {}): accion descartada",
            estado.shells, spawns, estado.perfil.max_shell_spawns_per_tick
        ));
        return None;
    }
    estado.shells = estado.shells.saturating_add(spawns);
    match accion {
        Action::Delegate {
            provider,
            task_type,
        } => {
            if !estado.perfil.permite_delegar {
                estado.acciones.push(format!(
                    "delegacion no permitida en modo {}: {} ({}) descartada",
                    estado.perfil.modo.as_str(),
                    provider,
                    task_type
                ));
                return None;
            }
            Some(Efecto::Tareas {
                tarea: Tarea::Enrutar {
                    provider,
                    task_type,
                },
                now,
            })
        }
        Action::Speak { text } => {
            if !estado.perfil.permite_hablar {
                estado.acciones.push(format!(
                    "hablar no permitido en modo {}: {} descartado",
                    estado.perfil.modo.as_str(),
                    text
                ));
                return None;
            }
            Some(Efecto::Herramientas {
                accion: Action::Speak { text },
                tick: estado.tick,
                now,
            })
        }
        otra => Some(Efecto::Herramientas {
            accion: otra,
            tick: estado.tick,
            now,
        }),
    }
}

/// Una acción **no** se pudo ejecutar (tope de shell o permiso): se registra
/// as failed and the tick continues (the model is corrected).
fn accion_descartada(estado: &mut Estado, accion: &Action, now: u64) -> Vec<Efecto> {
    estado.ultima_accion = Some(accion.clone());
    estado.registrar_fallo(FailureEntry {
        ts: now,
        tick: estado.tick,
        provider: estado.proveedor_usado.clone().unwrap_or_default(),
        action: accion.key(),
        error: "error de la tool".to_string(),
        ok: false,
        detail: accion.describe(),
    });
    estado.ultimo_error = Some("la tool fallo".to_string());
    continuar_o_parar(estado, now)
}

/// The meta-agent system instruction.
const SISTEMA_METAAGENTE: &str = "Eres el meta-agente de MegaDaemon. Responde SOLO con una accion.";

/// The formats that the meta-agent can emit (a rule).
const FORMATOS_ADMITIDOS: &str = "Formatos admitidos:\n  {\"action\":\"tool\",\"name\":\"<tool>\",\"args\":{...}}\n  {\"action\":\"delegate\",\"provider\":\"<id>\",\"task_type\":\"<tipo>\"}\n  {\"action\":\"speak\",\"text\":\"...\"}";

/// The rule of last resort (the local provider).
const ULTIMO_RECURSO: &str =
    "Provider local (SEERE) es el ultimo recurso: solo si los demas fallan.";

/// The status of the meta-agent context, **already resolved**.
///
/// MEASURED (2026-11-28, pattern 6): The prompt is **not** handwritten here:
/// se le pide al módulo de contexto (`crate::context`) que lo arme.  Esta
/// function only **translates** what the loop has (the task, the
/// providers, fault memory) to the context model; the module
/// `contexto` es el que decide el orden de los bloques, los recorta si
/// a quote arrives and returns the metadata (chars per block).
fn estado_de_contexto(
    _tarea: &str,
    proveedores: &[ProviderRef],
    fallos: &[String],
) -> crate::context::EstadoContexto {
    use crate::context::{EstadoContexto, ProveedorContexto};
    // The memory: the header explains the block and the entries are what
    // already failed.  No glitches **no block** (no ornament blocks).
    let memoria = if fallos.is_empty() {
        Vec::new()
    } else {
        let mut m = vec!["Lo que YA fallo (no lo repitas):".to_string()];
        m.extend(fallos.iter().map(|s| format!("  - {}", s)));
        m
    };
    EstadoContexto {
        sistema: SISTEMA_METAAGENTE.to_string(),
        reglas: vec![FORMATOS_ADMITIDOS.to_string(), ULTIMO_RECURSO.to_string()],
        memoria,
        ficheros: Vec::new(),
        // The effects loop has no compaction history: the
        // memoria de fallos va en su propio bloque.
        historial: crate::compaction_epoch::Historial::nuevo("metaagente"),
        proveedores: proveedores
            .iter()
            .map(|p| ProveedorContexto {
                id: p.id.clone(),
                local: p.local,
            })
            .collect(),
        // Without budget: the budget cut is the caller's (the
        // who knows the model to be used).
        presupuesto_chars: None,
    }
}

/// Build the prompt.  **Never** carries API key, token or secrets: only
/// la tarea, la memoria de fallos y la lista de proveedores.
///
/// MEASURED (2026-11-28, patrón 6): el prompt sale de
/// `crate::context::construir_contexto` (puro: sin red, sin disco, sin
/// modelo) ⇒ los bloques son los canónicos (`[SISTEMA]`, `[REGLAS]`,
/// `[MEMORIA]`, `[ENTRADA]`) y el prompt es **determinista** (mismo estado
/// ⇒ mismo prompt, byte a byte).
pub fn construir_prompt(tarea: &str, proveedores: &[ProviderRef], fallos: &[String]) -> String {
    let estado = estado_de_contexto(tarea, proveedores, fallos);
    let entrada = crate::context::Entrada::nueva(format!("Tarea: {}", tarea));
    crate::context::construir_contexto(&estado, &entrada).to_prompt()
}

/// Summary of what has already failed (for the prompt): "action → error (n times)".
fn resumen_fallos(estado: &Estado) -> Vec<String> {
    crate::agent_loop::summary_in(
        &estado.fallos,
        estado.tick,
        estado.perfil.ventana_fallos_ticks,
    )
}

// ---------------------------------------------------------------------------
// Handlers (YES do I/O)
// ---------------------------------------------------------------------------

/// **inference** effect handler: ask for the next turn
/// modelo.  Devuelve el evento siguiente (`InferenciaTerminada`).
///
/// State is not needed here: the handler just **returns** the event;
/// el reductor es quien actualiza el estado.
pub fn manejar_inferencia(_estado: &mut Estado, efecto: &Efecto, deps: &mut Deps<'_>) -> Evento {
    match efecto {
        Efecto::Inferencia {
            provider,
            prompt,
            now,
        } => {
            let resultado = deps.backend.chat(provider, prompt);
            Evento::InferenciaTerminada {
                provider: provider.clone(),
                resultado,
                now: *now,
            }
        }
        _ => Evento::Inerte { now: 0 },
    }
}

/// **tools** effect handler: runs the tool.  Return the
/// evento siguiente (`ToolResult`).
///
/// State is not needed here: the handler just **returns** the event;
/// el reductor es quien actualiza el estado.
pub fn manejar_herramientas(_estado: &mut Estado, efecto: &Efecto, deps: &mut Deps<'_>) -> Evento {
    match efecto {
        Efecto::Herramientas { accion, tick, now } => {
            let resultado = deps.executor.call(accion, *tick);
            match resultado {
                Ok(salida) => Evento::ToolResult {
                    accion: accion.clone(),
                    ok: true,
                    salida,
                    error: None,
                    now: *now,
                },
                Err(e) => Evento::ToolResult {
                    accion: accion.clone(),
                    ok: false,
                    salida: String::new(),
                    error: Some(e),
                    now: *now,
                },
            }
        }
        _ => Evento::Inerte { now: 0 },
    }
}

/// **Tasks** Effect Handler: Route to another node, query the
/// fixed criterion or integrates the result of a completed task.  Return the
/// evento siguiente.
pub fn manejar_tareas(estado: &mut Estado, efecto: &Efecto, deps: &mut Deps<'_>) -> Evento {
    match efecto {
        Efecto::Tareas {
            tarea:
                Tarea::Enrutar {
                    provider,
                    task_type,
                },
            now,
        } => {
            let destino = deps.router.route(provider, task_type);
            Evento::RutaResuelta {
                provider: provider.clone(),
                task_type: task_type.clone(),
                destino,
                now: *now,
            }
        }
        Efecto::Tareas {
            tarea: Tarea::CriterioFijo,
            now,
        } => {
            let tarea = deps.router.fixed_fallback_task();
            Evento::CriterioFijo { tarea, now: *now }
        }
        Efecto::Tareas {
            tarea: Tarea::Cerrar { id, ok, detalle },
            now,
        } => {
            // Integrate the result of the completed task (here it is
            // write: the handle is the part with I/O).
            estado.registrar_fallo(FailureEntry {
                ts: *now,
                tick: estado.tick,
                provider: estado.proveedor_usado.clone().unwrap_or_default(),
                action: format!("task:{}", id),
                error: if *ok {
                    String::new()
                } else {
                    "la tarea fallo".to_string()
                },
                ok: *ok,
                detail: detalle.clone(),
            });
            Evento::TareaCerrada {
                id: id.clone(),
                ok: *ok,
                now: *now,
            }
        }
        _ => Evento::Inerte { now: 0 },
    }
}

/// Dispatches an effect to its handler.
fn despachar(estado: &mut Estado, efecto: &Efecto, deps: &mut Deps<'_>) -> Evento {
    match efecto {
        Efecto::Inferencia { .. } => manejar_inferencia(estado, efecto, deps),
        Efecto::Herramientas { .. } => manejar_herramientas(estado, efecto, deps),
        Efecto::Tareas { .. } => manejar_tareas(estado, efecto, deps),
    }
}

// ---------------------------------------------------------------------------
// El bucle (driver)
// ---------------------------------------------------------------------------

/// **The loop**: reduces, dispatches each effect to its handler and inserts the
/// evento siguiente de vuelta.  Es **iterativo** (pila explícita, no
/// recursion) and has a hard cap on events ⇒ **always terminates**.
pub fn bucle(estado: Estado, evento_inicial: Evento, deps: &mut Deps<'_>) -> (Estado, Informe) {
    let mut estado = estado;
    let mut pila: Vec<Paso> = vec![Paso::Evento(evento_inicial)];
    let mut procesados: u32 = 0;
    let max_eventos = estado.perfil.max_eventos;
    while let Some(paso) = pila.pop() {
        match paso {
            Paso::Evento(evento) => {
                if estado.fin_del_tick {
                    break;
                }
                if procesados >= max_eventos {
                    estado.detenido = Some(format!(
                        "tope de eventos del bucle alcanzado ({}): el tick se corta",
                        max_eventos
                    ));
                    estado.fin_del_tick = true;
                    break;
                }
                procesados += 1;
                // The executor reports how many processes each call creates:
                // the reducer needs it for the hard stop (reading, not
                // efecto: no se ejecuta ninguna tool aquí).
                estado.spawns_por_llamada = deps.executor.spawns_per_call();
                let (nuevo, efectos) = reducir(estado, evento);
                estado = nuevo;
                let mut efectos = efectos;
                efectos.reverse();
                pila.push(Paso::Efectos(efectos));
            }
            Paso::Efectos(mut efectos) => {
                if let Some(efecto) = efectos.pop() {
                    let evento = despachar(&mut estado, &efecto, deps);
                    // The handler event is processed **before** the
                    // resto de efectos (orden del pseudocódigo).
                    pila.push(Paso::Efectos(efectos));
                    pila.push(Paso::Evento(evento));
                }
            }
        }
        // The journal I/O is done by the driver, never by the reducer.
        if estado.perfil.persiste_fallos {
            if let Some(diario) = deps.diario.as_deref_mut() {
                for entrada in estado.pendientes.drain(..) {
                    diario.registrar(&entrada);
                }
            }
        }
    }
    if estado.acciones.is_empty() {
        estado.acciones.push(format!(
            "sin llamadas (tope por tick: {})",
            estado.perfil.max_calls_per_tick
        ));
    }
    if let Some(e) = estado.ultimo_error.clone() {
        if estado.detenido.is_none() {
            estado.detenido = Some(e);
        }
    }
    let informe = Informe {
        tick: estado.tick,
        llamadas: estado.llamadas,
        tokens: estado.tokens,
        coste: estado.coste.clone(),
        acciones: estado.acciones.clone(),
        ultima_accion: estado.ultima_accion.clone(),
        degradado: estado.degradado,
        breakers: estado.breakers_inicio.clone(),
        proveedor_usado: estado.proveedor_usado.clone(),
        detenido: estado.detenido.clone(),
    };
    (estado, informe)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Backend falso: cuenta las llamadas al modelo.
    struct FakeBackend {
        replies: Vec<Result<String, String>>,
        prompts: Vec<String>,
        calls: usize,
    }

    impl FakeBackend {
        fn new(replies: Vec<Result<String, String>>) -> Self {
            FakeBackend {
                replies,
                prompts: Vec::new(),
                calls: 0,
            }
        }
    }

    impl ChatBackend for FakeBackend {
        fn chat(&mut self, provider: &ProviderRef, prompt: &str) -> Result<ChatOutcome, String> {
            self.calls += 1;
            self.prompts.push(prompt.to_string());
            let idx = self.calls - 1;
            let r = self.replies.get(idx).cloned().unwrap_or_else(|| {
                Ok("{\"action\":\"idle\",\"reason\":\"sin respuestas\"}".to_string())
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

    /// Ejecutor falso: cuenta las llamadas a las tools.
    struct FakeExecutor {
        calls: Vec<String>,
        spawns: u32,
        fail_on: Option<String>,
    }

    impl FakeExecutor {
        fn new() -> Self {
            FakeExecutor {
                calls: Vec::new(),
                spawns: 2,
                fail_on: None,
            }
        }

        fn fallando(name: &str) -> Self {
            FakeExecutor {
                calls: Vec::new(),
                spawns: 2,
                fail_on: Some(name.to_string()),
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

    /// Router falso.
    struct FakeRouter {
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

    /// Diario en memoria (implementa [`Diario`] sin tocar el disco).
    #[derive(Default)]
    struct FakeDiario {
        entradas: Vec<FailureEntry>,
    }

    impl Diario for FakeDiario {
        fn entradas(&self) -> &[FailureEntry] {
            &self.entradas
        }

        fn registrar(&mut self, entrada: &FailureEntry) {
            self.entradas.push(entrada.clone());
        }
    }

    fn estado_de_prueba(modo: Modo) -> Estado {
        Estado::nuevo(
            Perfil::for_modo(modo),
            HourBudget::new(120_000, Some(1.0), 120),
            PriceBook::new().with_source("m1", 0.0001, 0.0002, "precio de prueba (fuente: test)"),
            vec![
                ProviderRef::remote("p1", "m1"),
                ProviderRef::local("seere", "m-local"),
            ],
            HashMap::new(),
            Vec::new(),
            "tarea".to_string(),
        )
    }

    fn deps<'a>(
        backend: &'a mut FakeBackend,
        executor: &'a mut FakeExecutor,
        router: &'a mut FakeRouter,
        diario: &'a mut FakeDiario,
    ) -> Deps<'a> {
        Deps {
            backend,
            executor,
            router,
            diario: Some(diario),
        }
    }

    // --- Criterion 2: the reducer does not execute anything -------------------------

    #[test]
    fn el_reductor_es_puro_no_toca_el_modelo_ni_las_tools() {
        let estado = estado_de_prueba(Modo::Interactivo);
        let backend = FakeBackend::new(vec![Ok("{\"action\":\"idle\"}".to_string())]);
        let executor = FakeExecutor::new();
        let _router = FakeRouter { fallback: None };
        let diario = FakeDiario::default();

        // The reducer does NOT receive backend or executor: it cannot call them.
        let (_estado, efectos) = reducir(
            estado,
            Evento::UserInput {
                texto: "tarea".to_string(),
                now: 100,
            },
        );
        assert_eq!(efectos.len(), 1, "debe proponer exactamente un efecto");
        assert!(matches!(efectos[0], Efecto::Inferencia { .. }));

        // And really: neither the model nor the tools have been called.
        assert_eq!(backend.calls, 0, "el reductor no puede llamar al modelo");
        assert!(
            executor.calls.is_empty(),
            "el reductor no puede llamar a las tools"
        );
        assert!(
            diario.entradas.is_empty(),
            "el reductor no puede escribir en disco"
        );
    }

    #[test]
    fn una_lista_de_efectos_se_puede_dar_sin_ejecutar_nada() {
        let estado = estado_de_prueba(Modo::Interactivo);
        let backend = FakeBackend::new(vec![Ok(
            "{\"action\":\"tool\",\"name\":\"ls\",\"args\":{}}".to_string(),
        )]);
        let executor = FakeExecutor::new();
        let _router = FakeRouter { fallback: None };
        let diario = FakeDiario::default();

        // **Only** the list of effects is requested.
        let (_estado, efectos) = reducir(
            estado,
            Evento::UserInput {
                texto: "tarea".to_string(),
                now: 100,
            },
        );
        assert_eq!(efectos.len(), 1);
        assert!(matches!(efectos[0], Efecto::Inferencia { .. }));

        // Nadie se ha ejecutado: ni modelo, ni tools, ni disco.
        assert_eq!(backend.calls, 0);
        assert!(executor.calls.is_empty());
        assert!(diario.entradas.is_empty());
    }

    // --- Reducer decides, handlers execute ---------------------

    #[test]
    fn user_input_produce_el_efecto_de_inferencia_esperado() {
        let estado = estado_de_prueba(Modo::Interactivo);
        let (estado, efectos) = reducir(
            estado,
            Evento::UserInput {
                texto: "busca el fallo".to_string(),
                now: 100,
            },
        );
        assert_eq!(efectos.len(), 1);
        match &efectos[0] {
            Efecto::Inferencia {
                provider,
                prompt,
                now,
            } => {
                assert_eq!(provider.id, "p1");
                assert!(prompt.contains("busca el fallo"));
                assert_eq!(*now, 100);
            }
            otro => panic!("se esperaba inferencia, obtuve {:?}", otro),
        }
        assert_eq!(estado.tick, 1);
    }

    #[test]
    fn el_manejador_de_inferencia_es_el_que_llama_al_modelo() {
        let mut backend = FakeBackend::new(vec![Ok("{\"action\":\"idle\"}".to_string())]);
        let mut executor = FakeExecutor::new();
        let mut router = FakeRouter { fallback: None };
        let mut diario = FakeDiario::default();
        let mut estado = estado_de_prueba(Modo::Interactivo);

        let efecto = Efecto::Inferencia {
            provider: ProviderRef::remote("p1", "m1"),
            prompt: "hola".to_string(),
            now: 100,
        };
        let evento = manejar_inferencia(
            &mut estado,
            &efecto,
            &mut deps(&mut backend, &mut executor, &mut router, &mut diario),
        );
        assert_eq!(backend.calls, 1, "el manejador llama al modelo");
        assert!(executor.calls.is_empty());
        match evento {
            Evento::InferenciaTerminada {
                provider,
                resultado,
                ..
            } => {
                assert_eq!(provider.id, "p1");
                assert!(resultado.is_ok());
            }
            otro => panic!("se esperaba inferencia terminada, obtuve {:?}", otro),
        }
    }

    #[test]
    fn tool_result_produce_el_efecto_de_herramientas_y_devuelve_el_evento_siguiente() {
        // 1) The model asks for a tool: the reducer proposes the effect.
        let mut backend = FakeBackend::new(vec![Ok(
            "{\"action\":\"tool\",\"name\":\"ls\",\"args\":{}}".to_string(),
        )]);
        let mut executor = FakeExecutor::new();
        let mut router = FakeRouter { fallback: None };
        let mut diario = FakeDiario::default();
        let mut estado = estado_de_prueba(Modo::Interactivo);

        let (_, efectos) = reducir(
            estado.clone(),
            Evento::UserInput {
                texto: "tarea".to_string(),
                now: 100,
            },
        );
        assert_eq!(efectos.len(), 1);
        assert!(matches!(efectos[0], Efecto::Inferencia { .. }));

        // The model responds by asking for the tool.
        let (_, efectos) = reducir(
            estado.clone(),
            Evento::InferenciaTerminada {
                provider: ProviderRef::remote("p1", "m1"),
                resultado: Ok(ChatOutcome {
                    reply: "{\"action\":\"tool\",\"name\":\"ls\",\"args\":{}}".to_string(),
                    tokens_used: 10,
                    prompt_tokens: 5,
                    latency_ms: 1.0,
                    model_id: "m1".to_string(),
                }),
                now: 101,
            },
        );
        assert_eq!(efectos.len(), 1, "el reductor propone la tool");
        let efecto = match &efectos[0] {
            Efecto::Herramientas { accion, .. } => {
                assert_eq!(accion.key(), "tool:ls");
                efectos[0].clone()
            }
            otro => panic!("se esperaba herramientas, obtuve {:?}", otro),
        };

        // 2) The handler executes it and returns the following event.
        let evento = manejar_herramientas(
            &mut estado,
            &efecto,
            &mut deps(&mut backend, &mut executor, &mut router, &mut diario),
        );
        assert_eq!(executor.calls, vec!["tool:ls".to_string()]);
        match &evento {
            Evento::ToolResult { ok, accion, .. } => {
                assert!(ok);
                assert_eq!(accion.key(), "tool:ls");
            }
            otro => panic!("se esperaba tool result, obtuve {:?}", otro),
        }

        // 3) El `ToolResult` vuelve al bucle: el reductor decide el siguiente
        // effect.  With the **OK** tool the tick ends (0 effects); with the
        // tool **failed** the loop is corrected and asks again.
        let (estado, efectos) = reducir(estado, evento);
        assert!(
            efectos.is_empty(),
            "con la tool OK el tick termina: {:?}",
            efectos
        );
        assert_eq!(
            estado.ultima_accion.as_ref().map(|a| a.key()),
            Some("tool:ls".to_string())
        );
        assert!(estado.fin_del_tick);

        // And with the tool failed, the loop continues (inference effect).
        let (estado, efectos) = reducir(
            estado,
            Evento::ToolResult {
                accion: Action::Tool {
                    name: "ls".to_string(),
                    args: "{}".to_string(),
                },
                ok: false,
                salida: String::new(),
                error: Some("boom".to_string()),
                now: 102,
            },
        );
        assert_eq!(efectos.len(), 1);
        assert!(
            matches!(efectos[0], Efecto::Inferencia { .. }),
            "tras una tool fallida el bucle vuelve a preguntar al modelo: {:?}",
            efectos
        );
        assert_eq!(estado.ultimo_error.as_deref(), Some("la tool fallo"));
    }

    #[test]
    fn task_done_produce_el_efecto_de_tareas() {
        let estado = estado_de_prueba(Modo::Interactivo);
        let (estado, efectos) = reducir(
            estado,
            Evento::TaskDone {
                id: "t-7".to_string(),
                ok: true,
                detalle: "hecho".to_string(),
                now: 200,
            },
        );
        assert_eq!(efectos.len(), 1);
        match &efectos[0] {
            Efecto::Tareas { tarea, now } => {
                assert_eq!(*now, 200);
                match tarea {
                    Tarea::Cerrar { id, ok, detalle } => {
                        assert_eq!(id, "t-7");
                        assert!(ok);
                        assert_eq!(detalle, "hecho");
                    }
                    otro => panic!("se esperaba cerrar la tarea, obtuve {:?}", otro),
                }
            }
            otro => panic!("se esperaba el efecto de tareas, obtuve {:?}", otro),
        }
        assert!(estado
            .acciones
            .iter()
            .any(|a| a.contains("t-7") && a.contains("hecho")));
    }

    #[test]
    fn tick_no_produce_efectos_si_no_hay_nada_pendiente() {
        let estado = estado_de_prueba(Modo::Interactivo);
        let (_estado, efectos) = reducir(estado, Evento::Tick { now: 300 });
        assert!(
            efectos.is_empty(),
            "sin trabajo pendiente no debe haber efectos: {:?}",
            efectos
        );
    }

    #[test]
    fn tick_produce_inferencia_si_hay_trabajo_pendiente() {
        let mut estado = estado_de_prueba(Modo::Interactivo);
        let (nuevo, _) = reducir(
            estado.clone(),
            Evento::UserInput {
                texto: "tarea".to_string(),
                now: 100,
            },
        );
        estado = nuevo;
        // The entry opened the tick: the beat continues the work.
        estado.trabajo_pendiente = true;
        let (_, efectos) = reducir(estado, Evento::Tick { now: 101 });
        assert_eq!(efectos.len(), 1);
        assert!(matches!(efectos[0], Efecto::Inferencia { .. }));
    }

    #[test]
    fn el_bucle_termina_con_una_secuencia_finita_de_eventos() {
        let mut backend = FakeBackend::new(vec![
            Ok("{\"action\":\"tool\",\"name\":\"ls\",\"args\":{}}".to_string()),
            Ok("{\"action\":\"tool\",\"name\":\"ls\",\"args\":{}}".to_string()),
            Ok("{\"action\":\"tool\",\"name\":\"ls\",\"args\":{}}".to_string()),
            Ok("{\"action\":\"tool\",\"name\":\"ls\",\"args\":{}}".to_string()),
            Ok("{\"action\":\"tool\",\"name\":\"ls\",\"args\":{}}".to_string()),
            Ok("{\"action\":\"tool\",\"name\":\"ls\",\"args\":{}}".to_string()),
        ]);
        let mut executor = FakeExecutor::fallando("tool:ls");
        let mut router = FakeRouter { fallback: None };
        let mut diario = FakeDiario::default();
        // Three providers: the chain runs out right at the peak of calls.
        let mut estado = estado_de_prueba(Modo::Interactivo);
        estado.proveedores.push(ProviderRef::remote("p2", "m1"));

        let (_estado, informe) = bucle(
            estado,
            Evento::UserInput {
                texto: "tarea".to_string(),
                now: 100,
            },
            &mut deps(&mut backend, &mut executor, &mut router, &mut diario),
        );

        // It finished (does not hang) and respected the limit of calls per tick.
        assert!(
            informe.llamadas <= 3,
            "no debe pasar del tope: {}",
            informe.llamadas
        );
        assert_eq!(informe.llamadas, 3);
        // The tool that fails is not repeated (fault memory) and the journal is
        // escribió (el driver, no el reductor).
        assert_eq!(executor.calls, vec!["tool:ls".to_string()]);
        assert!(!diario.entradas.is_empty());
        assert!(informe
            .acciones
            .iter()
            .any(|a| a.contains("evitada tool:ls")));
    }

    #[test]
    fn la_cadena_de_proveedores_agotada_detiene_el_tick() {
        // Same behavior as the original loop: a supplier already
        // tested on this tick no retry; when the chain runs out,
        // the tick stops with its reason.
        let mut backend = FakeBackend::new(vec![
            Err("sin credenciales".to_string()),
            Err("sin credenciales".to_string()),
        ]);
        let mut executor = FakeExecutor::new();
        let mut router = FakeRouter { fallback: None };
        let mut diario = FakeDiario::default();

        let (_estado, informe) = bucle(
            estado_de_prueba(Modo::Interactivo),
            Evento::UserInput {
                texto: "tarea".to_string(),
                now: 100,
            },
            &mut deps(&mut backend, &mut executor, &mut router, &mut diario),
        );
        assert_eq!(informe.llamadas, 2, "p1 y el local: dos intentos");
        assert_eq!(
            informe.detenido.as_deref(),
            Some("todos los proveedores en abierto")
        );
        assert_eq!(informe.proveedor_usado.as_deref(), Some("seere"));
    }

    #[test]
    fn el_mismo_bucle_sirve_para_los_tres_modos() {
        for modo in [Modo::Interactivo, Modo::Programatico, Modo::Subagente] {
            let mut backend = FakeBackend::new(vec![Ok(
                "{\"action\":\"tool\",\"name\":\"ls\",\"args\":{}}".to_string(),
            )]);
            let mut executor = FakeExecutor::new();
            let mut router = FakeRouter { fallback: None };
            let mut diario = FakeDiario::default();
            let estado = estado_de_prueba(modo);

            let (estado, informe) = bucle(
                estado,
                Evento::UserInput {
                    texto: "tarea".to_string(),
                    now: 100,
                },
                &mut deps(&mut backend, &mut executor, &mut router, &mut diario),
            );

            // All three modes use **the same** loop and arrive at the same point.
            assert_eq!(informe.llamadas, 1, "modo {:?}", modo);
            assert_eq!(informe.acciones.len(), 1, "modo {:?}", modo);
            assert!(informe.acciones[0].contains("tool ls"), "modo {:?}", modo);
            assert_eq!(
                executor.calls,
                vec!["tool:ls".to_string()],
                "modo {:?}",
                modo
            );
            assert_eq!(estado.perfil.modo, modo);
        }
    }

    #[test]
    fn el_subagente_no_delega_y_el_interactivo_si() {
        // Delegación en modo interactivo: el router decide el destino.
        let mut backend = FakeBackend::new(vec![Ok(
            "{\"action\":\"delegate\",\"provider\":\"seere\",\"task_type\":\"build\"}".to_string(),
        )]);
        let mut executor = FakeExecutor::new();
        let mut router = FakeRouter { fallback: None };
        let mut diario = FakeDiario::default();
        let (estado, informe) = bucle(
            estado_de_prueba(Modo::Interactivo),
            Evento::UserInput {
                texto: "tarea".to_string(),
                now: 100,
            },
            &mut deps(&mut backend, &mut executor, &mut router, &mut diario),
        );
        assert!(
            informe.acciones.iter().any(|a| a.contains("enrutado a")),
            "el interactivo delega: {:?}",
            informe.acciones
        );
        assert_eq!(
            estado.ultima_accion.map(|a| a.key()),
            Some("delegate:seere".to_string())
        );

        // Same loop, subagent mode: delegation is rejected.
        let mut backend = FakeBackend::new(vec![Ok(
            "{\"action\":\"delegate\",\"provider\":\"seere\",\"task_type\":\"build\"}".to_string(),
        )]);
        let mut executor = FakeExecutor::new();
        let mut router = FakeRouter { fallback: None };
        let mut diario = FakeDiario::default();
        let (_estado, informe) = bucle(
            estado_de_prueba(Modo::Subagente),
            Evento::UserInput {
                texto: "tarea".to_string(),
                now: 100,
            },
            &mut deps(&mut backend, &mut executor, &mut router, &mut diario),
        );
        assert!(
            informe.acciones.iter().any(|a| a.contains("no permitida")),
            "el subagente no delega: {:?}",
            informe.acciones
        );
    }

    #[test]
    fn la_degradacion_honesta_no_inventa_acciones() {
        // The model returns garbage: the fixed criterion decides (shut up if there is no
        // free task), and the loop does **not** invent a tool.
        let mut backend = FakeBackend::new(vec![Ok("asdfghjkl no es json".to_string())]);
        let mut executor = FakeExecutor::new();
        let mut router = FakeRouter { fallback: None };
        let mut diario = FakeDiario::default();
        let (estado, informe) = bucle(
            estado_de_prueba(Modo::Interactivo),
            Evento::UserInput {
                texto: "tarea".to_string(),
                now: 100,
            },
            &mut deps(&mut backend, &mut executor, &mut router, &mut diario),
        );
        assert!(informe.degradado, "debe marcar degradación");
        assert!(informe
            .acciones
            .iter()
            .any(|a| a.contains("respuesta no interpretable")));
        assert!(
            !diario.entradas.is_empty(),
            "la memoria de fallos se escribe"
        );
        assert!(estado.degradado);
    }

    #[test]
    fn el_tope_duro_de_shell_descarta_la_accion() {
        let mut backend = FakeBackend::new(vec![Ok(
            "{\"action\":\"tool\",\"name\":\"ls\",\"args\":{}}".to_string(),
        )]);
        let mut executor = FakeExecutor::new();
        let mut router = FakeRouter { fallback: None };
        let mut diario = FakeDiario::default();
        let mut estado = estado_de_prueba(Modo::Interactivo);
        // Each call opens 2 processes and the limit is 1 ⇒ the action is discarded.
        estado.perfil.max_shell_spawns_per_tick = 1;
        let (_, informe) = bucle(
            estado,
            Evento::UserInput {
                texto: "tarea".to_string(),
                now: 100,
            },
            &mut deps(&mut backend, &mut executor, &mut router, &mut diario),
        );
        assert!(executor.calls.is_empty(), "no debe ejecutar la tool");
        assert!(informe.acciones.iter().any(|a| a.contains("tope de shell")));
    }

    // -----------------------------------------------------------------------
    // Pattern 6: the prompt is created by the context module
    // -----------------------------------------------------------------------

    /// A test provider.
    fn prov(id: &str, local: bool) -> ProviderRef {
        ProviderRef {
            id: id.to_string(),
            model: "m".to_string(),
            local,
        }
    }

    #[test]
    fn el_prompt_lo_arma_el_modulo_de_contexto() {
        // MEASURED (2026-11-28, pattern 6): meta-agent prompt exits
        // `context::construir_contexto` => los bloques son los canónicos.
        let p = construir_prompt("la tarea", &[prov("seere", true)], &[]);
        assert!(p.contains("[SISTEMA]"), "{}", p);
        assert!(p.contains("[REGLAS]"), "{}", p);
        assert!(p.contains("[ENTRADA]"), "{}", p);
        assert!(p.contains("Eres el meta-agente de MegaDaemon"), "{}", p);
        assert!(p.contains("Formatos admitidos:"), "{}", p);
        assert!(
            p.contains("Proveedores disponibles: seere (local, ultimo recurso)"),
            "{}",
            p
        );
        assert!(p.contains("Tarea: la tarea"), "{}", p);
    }

    #[test]
    fn la_memoria_de_fallos_va_en_su_bloque() {
        // MEASURED (2026-11-28): The phrase the loop uses ("I ALREADY failed") is
        // maintains: the [MEMORY] block has it as its header.
        let fallos = vec!["tool ls: no such file".to_string()];
        let p = construir_prompt("la tarea", &[], &fallos);
        assert!(p.contains("[MEMORIA]"), "{}", p);
        assert!(p.contains("Lo que YA fallo (no lo repitas):"), "{}", p);
        assert!(p.contains("  - tool ls: no such file"), "{}", p);
    }

    #[test]
    fn sin_fallos_no_hay_bloque_de_memoria() {
        // MEASURED (2026-11-28): no trim blocks: no glitches, the
        // [MEMORY] block does not appear (same as before wiring).
        let p = construir_prompt("la tarea", &[], &[]);
        assert!(!p.contains("[MEMORIA]"), "{}", p);
        assert!(!p.contains("[EPOCA]"), "{}", p);
        assert!(!p.contains("[HISTORIAL]"), "{}", p);
        assert!(!p.contains("[FICHEROS]"), "{}", p);
    }

    #[test]
    fn el_prompt_es_determinista_byte_a_byte() {
        // MEASURED (2026-11-28): mismo estado => mismo prompt (el módulo de
        // contexto no mete el reloj ni el azar).
        let a = construir_prompt("la tarea", &[prov("seere", true)], &["x".to_string()]);
        let b = construir_prompt("la tarea", &[prov("seere", true)], &["x".to_string()]);
        assert_eq!(a, b);
    }

    #[test]
    fn el_prompt_no_lleva_credenciales() {
        // The prompt never contains API key, token or secrets.
        let p = construir_prompt("la tarea", &[prov("seere", true)], &[]);
        for prohibido in [
            "X-Seere-Auth-Token",
            "X-API-Key",
            "mdaemon_sk",
            "MEGADAEMON_API_KEY",
            "MEGADAEMON_COCKPIT_TOKEN",
        ] {
            assert!(!p.contains(prohibido), "{} en el prompt", prohibido);
        }
    }

    #[test]
    fn el_prompt_y_el_contexto_coinciden_byte_a_byte() {
        // MEASURED (2026-11-28): the prompt **is** the context (there are not two
        // sources of truth): can be compared with the exact prompt that
        // arma `context::construir_contexto` sin red.
        let proveedores = [prov("seere", true)];
        let fallos = vec!["x".to_string()];
        let p = construir_prompt("la tarea", &proveedores, &fallos);
        let estado = estado_de_contexto("la tarea", &proveedores, &fallos);
        let entrada = crate::context::Entrada::nueva("Tarea: la tarea");
        let ctx = crate::context::construir_contexto(&estado, &entrada);
        assert_eq!(p, ctx.to_prompt());
    }
}
