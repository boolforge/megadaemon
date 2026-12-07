//! **ACP session lifecycle** (module `session.rs` of the
//! `protocol.rs`, `docs/DECISION_ACP.md` §3).
//!
//! MEASURED (registro ACP oficial, 2026-11-26, 41 agentes que inicializan):
//! `loadSession` 39/41 · `sessionList` 35/41 · `sessionResume` 25/41 ·
//! `sessionFork` **18/41** · `setModel` 2/41.
//!
//! ⇒ The **core** is `session/new` + `session/prompt` + `session/cancel`;
//! `load`/`list`/`resume` son de uso mayoritario y `fork` es una de las
//! four extensions that are implemented (that's why the "forest": a fork is
//! a child that retains the parent's history, such as pattern 3 of the parent's doc
//! patrones).
//!
//! MEASURED (2026-11-27): `sessionStop` lo usan **0/41** ⇒ NO es mínimo común
//! and is not implemented as a kernel method; the "finished" status
//! alcanza por `cancel` o por el `stopReason` de `session/prompt`.

use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

use super::super::acp_schema::{ContentBlock, SessionId, StopReason};

// The SQLite session store **per thread**.
//
// MEASURED (2026-11-28): en los TESTS `state_dir()` es un temporal **por
// thread** ⇒ the store has to be per thread as well: if it were global, the
// first thread that opened it would set the path and the other tests
// would write in the state of another (the same bug that already fixed
// `state_dir.rs`).  In production there is a single state and SQLite opens the same
// base desde varios hilos sin problema (WAL + `busy_timeout`).
thread_local! {
    static STORE: RefCell<Option<crate::acp_session_store::AcpSesionStore>> =
        RefCell::new(None);
}

/// Open (or reuse) the session store and run `f` with it.
///
/// Persistence is a **side effect, never a crash**: if the
/// warehouse cannot be opened, it is notified by stderr and the ACP is still **in
/// memoria** (devuelve `None`).
fn con_store<R>(f: impl FnOnce(&crate::acp_session_store::AcpSesionStore) -> R) -> Option<R> {
    STORE.with(|celda| {
        let mut c = celda.borrow_mut();
        if c.is_none() {
            match crate::acp_session_store::AcpSesionStore::abrir_en_state_dir() {
                Ok(s) => *c = Some(s),
                Err(e) => {
                    eprintln!("acp-sesion: no se pudo abrir el almacen: {}", e);
                    return None;
                }
            }
        }
        c.as_ref().map(f)
    })
}

/// The **global** record of the process.
///
/// MEASURED (2026-11-27): el daemon es un proceso largo y `session/cancel`,
/// `session/resume` y `session/fork` son llamadas SUELTAS ⇒ el registro
/// has to survive between calls; If not, each one would see a record
/// vacío.
pub fn global() -> &'static Mutex<Registro> {
    static G: OnceLock<Mutex<Registro>> = OnceLock::new();
    // MEASURED (2026-11-28): record is RESTORED from SQLite store
    // (`acp_sesion_store`): las sesiones y su historial sobreviven a un
    // reinicio del daemon.
    G.get_or_init(|| Mutex::new(Registro::restaurar()))
}

/// Grab the global register by tolerating a poisoned mutex (a prior panic
/// cannot leave the daemon without ACP).
pub fn con_global<R>(f: impl FnOnce(&mut Registro) -> R) -> R {
    let mut g = match global().lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    f(&mut g)
}

/// State of a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Estado {
    /// Activa: admite `session/prompt`.
    Activa,
    /// Cancelada: se puede `session/resume`.
    Cancelada,
    /// Terminada: el turno ended con un `stopReason`; no admite más prompts.
    Terminada,
}

impl Estado {
    /// The stable name (for the JSON).
    pub fn nombre(self) -> &'static str {
        match self {
            Estado::Activa => "activa",
            Estado::Cancelada => "cancelada",
            Estado::Terminada => "terminada",
        }
    }

    /// ¿Admite un `session/prompt`?
    pub fn admite_prompt(self) -> bool {
        matches!(self, Estado::Activa)
    }
}

/// An ACP session.
#[derive(Debug, Clone, PartialEq)]
pub struct Sesion {
    /// Identifier (opaque to the client).
    pub id: String,
    /// Session working directory.
    pub cwd: String,
    /// Current mode (ACP v1 has modes; the log tests them little).
    pub modo: Option<String>,
    /// The session you forked (the FOREST).
    pub padre: Option<String>,
    /// Estado.
    pub estado: Estado,
    /// Prompts and responses (history preserved).
    pub mensajes: Vec<Value>,
    /// Turnos completados.
    pub turnos: u32,
}

impl Sesion {
    /// Identificador ACP tipado.
    pub fn session_id(&self) -> SessionId {
        SessionId(self.id.clone())
    }

    /// The JSON summary (what the client sees).
    pub fn resumen(&self) -> Value {
        json!({
            "sessionId": self.id,
            "cwd": self.cwd,
            "estado": self.estado.nombre(),
            "modo": self.modo,
            "padre": self.padre,
            "turnos": self.turnos,
            "mensajes": self.mensajes.len(),
        })
    }
}

/// El registro de sesiones (en memoria).
///
/// MEASURED: ACP does not say where the sessions are saved (the client brings the
/// historial con `session/load`).  Aquí viven en memoria del proceso; la
/// persistencia (SQLite, `board.rs`) es otro módulo.
#[derive(Debug, Default)]
pub struct Registro {
    /// The sessions, by id.
    sesiones: Vec<Sesion>,
    /// Counter for ids.
    siguiente: u64,
    /// The **FOREST** of each session (pattern 3): the message nodes.
    ///
    /// MEASURED (2026-11-28): forest is **persisted** in the measured table
    /// `message_nodes` (`acp_sesion_store::guardar_bosque`) y se
    /// **restaura** al arrancar ([`Registro::restaurar`]).  Antes el bosque
    /// it only existed in process memory and each call rebuilt it
    /// from the messages that were passed to him (`capacidades.rs::revert`): to the
    /// restarting the daemon the branches were lost.
    bosques: BTreeMap<String, crate::message_tree::Estado>,
}

impl Registro {
    /// Registro vacío.
    pub fn nuevo() -> Self {
        Registro::default()
    }

    /// **Restores** sessions from the SQLite store.
    ///
    /// MEASURED (2026-11-28): session persistence (the store
    /// `acp_sesion_store`) era un módulo sin usar; ahora las sesiones
    /// survive a daemon restart: upon boot they recover from the
    /// warehouse with its complete history.
    ///
    /// If the store is not there (or cannot be read) a record is returned
    /// empty: the ACP has to work even if there is no persistence.
    pub fn restaurar() -> Registro {
        let mut r = Registro::nuevo();
        con_store(|store| {
            let Ok(resumenes) = crate::acp_session_store::listar(store.conexion()) else {
                return;
            };
            for res in resumenes {
                let historial =
                    crate::acp_session_store::cargar_historial(store.conexion(), &res.id).ok();
                // Los mensajes **detallados** (con su época y su `seq`): son
                // those that allow **reconstructing** the forest if it were not
                // guardado.
                let detallados = historial
                    .as_ref()
                    .map(|h| h.mensajes.clone())
                    .unwrap_or_default();
                let (modo, padre, estado, turnos, mensajes) = match historial {
                    Some(h) => (
                        h.sesion.modo.clone(),
                        h.sesion.padre.clone(),
                        h.sesion.estado,
                        h.sesion.turnos,
                        h.sesion.mensajes.clone(),
                    ),
                    None => (
                        res.modo.clone(),
                        res.padre.clone(),
                        res.estado,
                        res.turnos,
                        Vec::new(),
                    ),
                };
                r.sesiones.push(Sesion {
                    id: res.id.clone(),
                    cwd: res.cwd.clone(),
                    modo,
                    padre,
                    estado: match estado.nombre() {
                        "cancelada" => Estado::Cancelada,
                        "terminada" => Estado::Terminada,
                        _ => Estado::Activa,
                    },
                    mensajes,
                    turnos,
                });
                // EL BOSQUE (patrón 3): se restaura de `message_nodes` ⇒ la
                // topología (padre/hijo, ramas) sobrevive al reinicio.
                r.bosques.insert(
                    res.id.clone(),
                    Self::restaurar_bosque(store, &res.id, &detallados),
                );
                // The id counter continues AFTER the restored ids,
                // so that a new session does not repeat an id.
                if let Some(n) = res
                    .id
                    .strip_prefix("ses-")
                    .and_then(|x| x.parse::<u64>().ok())
                {
                    if n >= r.siguiente {
                        r.siguiente = n;
                    }
                }
            }
        });
        r
    }

    fn id_nuevo(&mut self) -> String {
        self.siguiente += 1;
        format!("ses-{:06}", self.siguiente)
    }

    /// The session in the STORE format (what is persisted).
    ///
    /// MEASURED (2026-11-28): In-memory model and persisted model are
    /// almost the same; the store adds the current era and brands of
    /// time.  The conversion lives here so that the store does not depend on the
    /// ACP and the ACP does not depend on the store.
    fn a_sesion_store(&self, s: &Sesion) -> crate::acp_session_store::SesionAcp {
        let ahora = crate::acp_session_store::ahora();
        crate::acp_session_store::SesionAcp {
            id: s.id.clone(),
            cwd: s.cwd.clone(),
            modo: s.modo.clone(),
            padre: s.padre.clone(),
            estado: crate::acp_session_store::EstadoSesion::desde_nombre(s.estado.nombre()),
            // The epoch is used by the store for compaction; the ACP does not
            // compact (history is kept in its entirety) ⇒ always 0.
            current_epoch: 0,
            turnos: s.turnos,
            mensajes: s.mensajes.clone(),
            created_at: ahora,
            updated_at: ahora,
        }
    }

    /// **Persists** the session in SQLite (pattern: persistence is another
    /// módulo, `acp_sesion_store`).
    ///
    /// MEASURED (2026-11-28): If the store cannot be opened or written, the
    /// ACP session **still running** (is in memory): persistence
    /// It is a side effect, never a blockage.  The failure is reported by
    /// stderr so it can be seen.
    ///
    /// MEASURED (`acp_sesion_store::guardar_sesion`): el guardado es un
    /// **upsert** which appends **just the suffix** of the missing history
    /// (common prefix) ⇒ saving the same session twice **does not** duplicate
    /// mensajes.
    fn persistir(&mut self, id: &str) {
        let Some(s) = self.obtener(id) else {
            return;
        };
        let cwd = s.cwd.clone();
        let modo = s.modo.clone();
        let mut sesion = self.a_sesion_store(s);
        // The forest knows your session data (what is stored in the table
        // `sessions` measure): synchronized here ⇒ forest **restored**
        // es igual al que había en memoria.
        if let Some(b) = self.bosques.get_mut(id) {
            b.sesion.working_directory = cwd;
            b.sesion.backend_type = modo.unwrap_or_default();
            b.sesion.model = String::new();
            b.sesion.permission_mode = String::new();
            b.sesion.total_tokens = 0;
        }
        // The living epoch is that of the FOREST (pattern 3): a bifurcation (a
        // revert by steps) opens a new epoch and the measured row
        // `sessions.current_epoch` saves it.
        let bosque = self.bosques.get(id);
        if let Some(b) = bosque {
            sesion.current_epoch = b.current_epoch;
        }
        con_store(|store| {
            if let Err(e) = crate::acp_session_store::guardar_sesion(store.conexion(), &sesion) {
                eprintln!(
                    "acp-sesion: no se pudo guardar la sesion {}: {}",
                    sesion.id, e
                );
            }
            // El BOSQUE en la tabla medida `message_nodes`.  Si falla, la
            // session is still **in memory** (persistence is an effect
            // secondary, never a lock) and the failure is reported by stderr.
            if let Some(b) = bosque {
                if let Err(e) = crate::acp_session_store::guardar_bosque(store.conexion(), b) {
                    eprintln!(
                        "acp-sesion: no se pudo guardar el bosque de {}: {}",
                        b.session_id, e
                    );
                }
            }
        });
    }

    /// The **message forest** of a session (if any): the topology of
    /// sus nodos (patrón 3, tabla medida `message_nodes`).
    ///
    /// No confundir con [`Registro::bosque`]: aquel es el árbol de
    /// **sessions** (father → children) and this is the **messages** of a session.
    pub fn bosque_mensajes(&self, id: &str) -> Option<&crate::message_tree::Estado> {
        self.bosques.get(id)
    }

    /// The forest of a session, **creating it** if it is not there (so that it always
    /// there is one where you can post your messages).
    fn bosque_mut(&mut self, id: &str) -> &mut crate::message_tree::Estado {
        self.bosques
            .entry(id.to_string())
            .or_insert_with(|| crate::message_tree::Estado::nuevo(id.to_string()))
    }

    /// **Adds a node** to the session forest.
    ///
    /// El rol y el contenido salen del **mismo** `Value` ACP que se persiste
    /// en `messages` ⇒ el nodo del bosque y la fila del mensaje dicen
    /// exactamente lo mismo.
    fn anadir_nodo(&mut self, id: &str, v: &Value) {
        let rol = crate::acp_session_store::rol_de_json(v);
        let contenido = crate::acp_session_store::contenido_de_json(v);
        let b = self.bosque_mut(id);
        if let Err(e) = b.anadir_mensaje(rol, contenido) {
            eprintln!(
                "acp-sesion: no se pudo anadir el nodo al bosque de {}: {}",
                id, e
            );
        }
    }

    /// **Restores** the forest of a vault session.
    ///
    /// * If the forest is saved (`message_nodes`) ⇒ it is loaded **as is**
    /// (with its branches).
    /// * If **not** present (the session was saved before the session existed
    ///   persistencia del bosque) ⇒ se **reconstruye** del historial
    /// persisted ⇒ nothing is lost and the forest is complete from the
    ///   primer arranque.
    fn restaurar_bosque(
        store: &crate::acp_session_store::AcpSesionStore,
        id: &str,
        historial: &[crate::acp_session_store::MensajeAcp],
    ) -> crate::message_tree::Estado {
        match crate::acp_session_store::cargar_bosque(store.conexion(), id) {
            Ok(Some(b)) => b,
            Ok(None) => {
                let b = Self::bosque_desde_historial(id, historial);
                if let Err(e) = crate::acp_session_store::guardar_bosque(store.conexion(), &b) {
                    eprintln!(
                        "acp-sesion: no se pudo guardar el bosque reconstruido de {}: {}",
                        id, e
                    );
                }
                b
            }
            Err(e) => {
                eprintln!("acp-sesion: no se pudo leer el bosque de {}: {}", id, e);
                // No forest in store: rebuilds the same (in memory)
                // ⇒ the session continues to work.
                Self::bosque_desde_historial(id, historial)
            }
        }
    }

    /// Rebuilds a session's forest from its history
    /// **persistido** (los mensajes con su época y su `seq`).
    ///
    /// The `seq` and the epoch are the **measurements** of `messages`
    /// (`sequence_number` y `compaction_epoch`) ⇒ el bosque reconstruido
    /// has the same keys as the history rows.
    fn bosque_desde_historial(
        id: &str,
        historial: &[crate::acp_session_store::MensajeAcp],
    ) -> crate::message_tree::Estado {
        let mut b = crate::message_tree::Estado::nuevo(id.to_string());
        for m in historial {
            if let Err(e) = b.anadir_mensaje_completo(
                m.rol.clone(),
                m.contenido.clone(),
                m.compaction_epoch,
                m.sequence_number,
                m.created_at,
            ) {
                eprintln!(
                    "acp-sesion: no se pudo reconstruir el nodo {} de {}: {}",
                    m.sequence_number, id, e
                );
                break;
            }
        }
        b
    }

    /// `session/new`.
    pub fn nueva(&mut self, cwd: &str, modo: Option<String>) -> Sesion {
        let id = self.id_nuevo();
        let s = Sesion {
            id: id.clone(),
            cwd: cwd.to_string(),
            modo,
            padre: None,
            estado: Estado::Activa,
            mensajes: Vec::new(),
            turnos: 0,
        };
        self.sesiones.push(s.clone());
        // The forest starts empty: the session has no messages yet.
        self.bosques
            .insert(id.clone(), crate::message_tree::Estado::nuevo(id.clone()));
        self.persistir(&s.id);
        s
    }

    /// Search for a session by id.
    pub fn obtener(&self, id: &str) -> Option<&Sesion> {
        self.sesiones.iter().find(|s| s.id == id)
    }

    fn obtener_mut(&mut self, id: &str) -> Option<&mut Sesion> {
        self.sesiones.iter_mut().find(|s| s.id == id)
    }

    /// `session/list`: the summary of all.
    pub fn listar(&self) -> Vec<Value> {
        self.sesiones.iter().map(|s| s.resumen()).collect()
    }

    /// `session/cancel`: cancela una sesión activa.
    ///
    /// MEASURED: `sessionStop` does not exist in the registry (0/41) ⇒ the
    /// Cancellation is the terminal state that does exist.
    pub fn cancelar(&mut self, id: &str) -> Result<Estado, String> {
        let estado = match self.obtener_mut(id) {
            None => return Err(format!("no existe la sesión {}", id)),
            Some(s) => {
                s.estado = Estado::Cancelada;
                s.estado
            }
        };
        self.persistir(id);
        Ok(estado)
    }

    /// `session/resume`: reactiva una sesión cancelada.
    pub fn reanudar(&mut self, id: &str) -> Result<Estado, String> {
        let estado = match self.obtener_mut(id) {
            None => return Err(format!("no existe la sesión {}", id)),
            Some(s) => {
                if s.estado == Estado::Terminada {
                    return Err(format!(
                        "la sesión {} está terminada y no se puede reanudar",
                        id
                    ));
                }
                s.estado = Estado::Activa;
                s.estado
            }
        };
        self.persistir(id);
        Ok(estado)
    }

    /// `session/fork`: una sesión HIJA que conserva el historial del padre.
    ///
    /// MEASURED: the official record proves it at 18/41 ⇒ it is an extension
    /// real, not an invention.  And it is the convergence with pattern 3 of the
    /// patterns doc (the conversation as a forest: the revert is a fork).
    pub fn fork(&mut self, id_padre: &str, cwd: Option<&str>) -> Result<Sesion, String> {
        let padre = self
            .obtener(id_padre)
            .ok_or_else(|| format!("no existe la sesión {}", id_padre))?
            .clone();
        let id = self.id_nuevo();
        let hija = Sesion {
            id: id.clone(),
            cwd: cwd.map(|c| c.to_string()).unwrap_or(padre.cwd.clone()),
            modo: padre.modo.clone(),
            padre: Some(padre.id.clone()),
            estado: Estado::Activa,
            // The history is COPIED: the parent is not touched (undo without
            // borrar).
            mensajes: padre.mensajes.clone(),
            turnos: padre.turnos,
        };
        self.sesiones.push(hija.clone());
        // The son's FOREST: a **COPY** of the father's (pattern 3: the
        // fork copies the history and the parent **does not** change, not a message).
        let bosque = match self.bosques.get(id_padre) {
            Some(b) => b.copiar_para(id.clone()),
            None => crate::message_tree::Estado::nuevo(id.clone()),
        };
        self.bosques.insert(id.clone(), bosque);
        self.persistir(&hija.id);
        Ok(hija)
    }

    /// Log a prompt in the session (for history).
    pub fn registrar_prompt(&mut self, id: &str, bloques: &[ContentBlock]) -> Result<(), String> {
        let v = json!({
            "role": "user",
            "content": bloques,
        });
        {
            let s = self
                .obtener_mut(id)
                .ok_or_else(|| format!("no existe la sesión {}", id))?;
            if !s.estado.admite_prompt() {
                return Err(format!(
                    "la sesión {} está {} y no admite un prompt",
                    id,
                    s.estado.nombre()
                ));
            }
            s.mensajes.push(v.clone());
        }
        // The FOREST: a **child** node of the living head.
        self.anadir_nodo(id, &v);
        self.persistir(id);
        Ok(())
    }

    /// Registers an **update** of the session (`session/update` notification).
    ///
    /// MEASURED (2026-11-28, `docs/DECISION_ACP.md` §3.2): the dispatch of the
    /// updates was not wired.  The update is saved in **history**
    /// of the session (which is what `session/load` returns) ⇒ the client that
    /// Reload the session and also see what happened in it.
    pub fn registrar_update(&mut self, id: &str, update: &Value) -> Result<(), String> {
        {
            let s = self
                .obtener_mut(id)
                .ok_or_else(|| format!("no existe la sesión {}", id))?;
            s.mensajes.push(update.clone());
        }
        // The FOREST: a **child** node of the living head.
        self.anadir_nodo(id, update);
        self.persistir(id);
        Ok(())
    }

    /// The history of a session (messages and updates).
    pub fn historial(&self, id: &str) -> Vec<Value> {
        match self.obtener(id) {
            Some(s) => s.mensajes.clone(),
            None => Vec::new(),
        }
    }

    /// Record the response of a turn and close the turn.
    pub fn cerrar_turno(&mut self, id: &str, razon: StopReason) -> Result<(), String> {
        let v = json!({
            "role": "assistant",
            "stopReason": format!("{:?}", razon),
        });
        {
            let s = self
                .obtener_mut(id)
                .ok_or_else(|| format!("no existe la sesión {}", id))?;
            s.mensajes.push(v.clone());
            s.turnos += 1;
            // MEASURED: `sessionStop` no existe en ACP v1 (0/41) ⇒ una sesión
            // that ends by the `stopReason` of the turn is TERMINATED.
            if razon == StopReason::EndTurn {
                s.estado = Estado::Terminada;
            }
        }
        // The FOREST: a **child** node of the living head.
        self.anadir_nodo(id, &v);
        self.persistir(id);
        Ok(())
    }

    /// The **revert steps** of a session: the points that can be
    /// volver (patrón 3, `message_tree::pasos_revert`).
    ///
    /// MEASURED: reference exposes `cognition.ai/revert/listSteps` ⇒ the
    /// puntos de retorno se **listan** y luego se ejecuta el elegido.
    pub fn pasos_de_revert(&self, id: &str, objetivo: i64) -> Vec<crate::message_tree::PasoRevert> {
        match self.bosques.get(id) {
            Some(b) => crate::message_tree::pasos_revert(b, objetivo),
            None => Vec::new(),
        }
    }

    /// **Reverts** to a point in the forest **without deleting anything** and **forks**
    /// (pattern 3): the new branch is the one that is still alive and the old branch
    /// sigue consultable.
    ///
    /// MEASURED: the reference revert is a **fork** of the forest
    /// (`cognition.ai/revert/forkFromStep`) ⇒ el punto elegido se convierte
    /// at a new return point and **nothing is deleted**.
    ///
    /// Returns how many messages the agent now sees (the live view of the
    /// rama nueva).
    pub fn revertir_a_paso(
        &mut self,
        id: &str,
        objetivo: i64,
        indice: usize,
    ) -> Result<usize, String> {
        let bosque = self
            .bosques
            .get(id)
            .ok_or_else(|| format!("no existe la sesión {}", id))?
            .clone();
        let mut preparado = bosque.clone();
        preparado.preparar_revert(objetivo)?;
        let nuevo = crate::message_tree::aplicar_paso(&preparado, indice)?;
        let vista = nuevo.vista_viva().len();
        self.bosques.insert(id.to_string(), nuevo);
        // The FOREST changes ⇒ it is persisted (the new branch remains in
        // `message_nodes`).
        self.persistir(id);
        Ok(vista)
    }

    /// El árbol de sesiones (padre → hijos): el BOSQUE.
    pub fn bosque(&self) -> Value {
        let raices: Vec<&Sesion> = self.sesiones.iter().filter(|s| s.padre.is_none()).collect();
        let hijos = |id: &str| -> Vec<Value> {
            self.sesiones
                .iter()
                .filter(|s| s.padre.as_deref() == Some(id))
                .map(|s| s.resumen())
                .collect()
        };
        // El mapa se construye FUERA del `json!`: `serde_json::Map` no es
        // `Serialize` as type, only its values.
        let mapa_hijos: serde_json::Map<String, Value> = raices
            .iter()
            .map(|s| (s.id.clone(), Value::Array(hijos(&s.id))))
            .collect();
        json!({
            "raices": raices.iter().map(|s| s.resumen()).collect::<Vec<_>>(),
            "hijos": mapa_hijos,
        })
    }
}

// =============================================================================
// CLI
// =============================================================================
/// `megadaemon-core acp-sesion <nueva|listar|cancelar|reanudar|fork|bosque>`
pub fn run_cli(args: &[String]) -> i32 {
    match run_cli_res(args) {
        Ok(v) => {
            println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            0
        }
        Err(e) => {
            eprintln!("acp-sesion error: {}", e);
            1
        }
    }
}

fn run_cli_res(args: &[String]) -> Result<Value, String> {
    let sub = args.first().map(|s| s.as_str()).unwrap_or("");
    let mut r = Registro::nuevo();
    match sub {
        "nueva" => {
            let cwd = args.get(1).map(|s| s.as_str()).unwrap_or("/tmp");
            let s = r.nueva(cwd, None);
            Ok(json!({ "ok": true, "sesion": s.resumen() }))
        }
        "listar" => Ok(json!({ "ok": true, "sesiones": r.listar() })),
        "cancelar" | "reanudar" | "fork" => {
            let id = args.get(1).map(|s| s.as_str()).unwrap_or("");
            // So that the CLI has something to operate on, the session is created.
            let s = r.nueva("/tmp", None);
            let _ = s;
            match sub {
                "cancelar" => {
                    let e = r.cancelar(id)?;
                    Ok(json!({ "ok": true, "estado": e.nombre() }))
                }
                "reanudar" => {
                    let e = r.reanudar(id)?;
                    Ok(json!({ "ok": true, "estado": e.nombre() }))
                }
                _ => {
                    let h = r.fork(id, None)?;
                    Ok(json!({ "ok": true, "sesion": h.resumen() }))
                }
            }
        }
        "bosque" => Ok(json!({ "ok": true, "bosque": r.bosque() })),
        "" => Err("uso: acp-sesion <nueva|listar|cancelar|reanudar|fork|bosque> [id]".to_string()),
        otro => Err(format!("subcomando desconocido: {}", otro)),
    }
}

// =============================================================================
// TESTS
// =============================================================================
#[cfg(test)]
mod tests {
    use super::*;
    use crate::acp_schema::TextContent;

    fn bloque(t: &str) -> ContentBlock {
        ContentBlock::Text(TextContent {
            text: t.to_string(),
            annotations: None,
            meta: None,
        })
    }

    #[test]
    fn una_sesion_nueva_esta_activa_y_tiene_id() {
        let mut r = Registro::nuevo();
        let s = r.nueva("/tmp", None);
        assert!(s.id.starts_with("ses-"));
        assert_eq!(s.estado, Estado::Activa);
        assert!(s.estado.admite_prompt());
        assert!(r.obtener(&s.id).is_some());
    }

    #[test]
    fn los_ids_son_distintos() {
        let mut r = Registro::nuevo();
        let a = r.nueva("/tmp", None);
        let b = r.nueva("/tmp", None);
        assert_ne!(a.id, b.id);
    }

    #[test]
    fn cancelar_y_reanudar_cambian_el_estado() {
        let mut r = Registro::nuevo();
        let s = r.nueva("/tmp", None);
        assert_eq!(r.cancelar(&s.id).unwrap(), Estado::Cancelada);
        assert_eq!(r.reanudar(&s.id).unwrap(), Estado::Activa);
    }

    #[test]
    fn cancelar_una_sesion_que_no_existe_es_un_error() {
        let mut r = Registro::nuevo();
        assert!(r.cancelar("nope").is_err());
        assert!(r.reanudar("nope").is_err());
        assert!(r.fork("nope", None).is_err());
    }

    #[test]
    fn el_fork_crea_un_hijo_con_el_historial_del_padre() {
        let mut r = Registro::nuevo();
        let p = r.nueva("/tmp", None);
        r.registrar_prompt(&p.id, &[bloque("hola")]).unwrap();
        let h = r.fork(&p.id, None).unwrap();
        assert_eq!(h.padre.as_deref(), Some(p.id.as_str()));
        assert_eq!(h.mensajes.len(), 1);
        // El padre NO se toca.
        assert_eq!(r.obtener(&p.id).unwrap().mensajes.len(), 1);
        assert_eq!(r.obtener(&p.id).unwrap().turnos, 0);
    }

    #[test]
    fn el_fork_es_un_bosque_y_no_un_bosque_ciclico() {
        let mut r = Registro::nuevo();
        let p = r.nueva("/tmp", None);
        let h1 = r.fork(&p.id, None).unwrap();
        let h2 = r.fork(&h1.id, None).unwrap();
        assert_eq!(h2.padre.as_deref(), Some(h1.id.as_str()));
        let b = r.bosque();
        let raices = b["raices"].as_array().unwrap();
        assert_eq!(raices.len(), 1);
        assert_eq!(raices[0]["sessionId"], json!(p.id));
    }

    #[test]
    fn una_sesion_cancelada_no_admite_prompts() {
        let mut r = Registro::nuevo();
        let s = r.nueva("/tmp", None);
        r.cancelar(&s.id).unwrap();
        let e = r.registrar_prompt(&s.id, &[bloque("hola")]).unwrap_err();
        assert!(e.contains("cancelada"), "{}", e);
    }

    #[test]
    fn cerrar_el_turno_registra_el_motivo_y_termina_la_sesion() {
        let mut r = Registro::nuevo();
        let s = r.nueva("/tmp", None);
        r.registrar_prompt(&s.id, &[bloque("hola")]).unwrap();
        r.cerrar_turno(&s.id, StopReason::EndTurn).unwrap();
        // MEASURED: el prestamo de `r.obtener(...)` se acaba en cada
        // sentencia; si se guarda la referencia, el `r.reanudar` de abajo
        // no compila (E0502).
        let turnos = r.obtener(&s.id).unwrap().turnos;
        let estado = r.obtener(&s.id).unwrap().estado;
        assert_eq!(turnos, 1);
        assert_eq!(estado, Estado::Terminada);
        // And a terminated session CANNOT be resumed.
        assert!(r.reanudar(&s.id).is_err());
    }

    #[test]
    fn la_sesion_se_persiste_y_vuelve_del_almacen() {
        // MEASURED (2026-11-28): session persistence (the store
        // `acp_sesion_store`) ya no es un modulo sin usar: lo que se crea
        // queda en el almacen y `restaurar()` lo devuelve.
        let mut r = Registro::nuevo();
        let s = r.nueva("/tmp/mi-proyecto", Some("code".to_string()));
        r.registrar_prompt(&s.id, &[bloque("hola")]).unwrap();

        // 1) En el almacen.
        let store = crate::acp_session_store::AcpSesionStore::abrir_en_state_dir()
            .expect("el almacen tiene que abrir");
        let cargada = crate::acp_session_store::cargar_sesion(store.conexion(), &s.id)
            .expect("la sesion tiene que estar en el almacen");
        assert_eq!(cargada.cwd, "/tmp/mi-proyecto");
        assert_eq!(cargada.modo.as_deref(), Some("code"));

        // 2) And when you restore the registry it returns with its history.
        let r2 = Registro::restaurar();
        let s2 = r2.obtener(&s.id).expect("la sesion restaurada");
        assert_eq!(s2.cwd, "/tmp/mi-proyecto");
        assert_eq!(s2.modo.as_deref(), Some("code"));
        assert_eq!(s2.mensajes.len(), 1, "el historial se conserva");
        assert!(
            !s2.mensajes.is_empty(),
            "el historial no se pierde: {:?}",
            s2.mensajes
        );
    }

    #[test]
    fn guardar_dos_veces_no_duplica_el_historial() {
        // MEASURED (2026-11-28): `guardar_sesion` anexa SOLO el sufijo que
        // was missing (common prefix) ⇒ persist the same session for several
        // veces no duplica mensajes.
        let mut r = Registro::nuevo();
        let s = r.nueva("/tmp/mi-proyecto", None);
        r.registrar_prompt(&s.id, &[bloque("hola")]).unwrap();
        r.registrar_prompt(&s.id, &[bloque("adios")]).unwrap();

        let r2 = Registro::restaurar();
        let s2 = r2.obtener(&s.id).expect("la sesion restaurada");
        assert_eq!(s2.mensajes.len(), 2, "dos prompts, dos mensajes");
    }

    #[test]
    fn el_historial_conserva_prompt_y_respuesta() {
        let mut r = Registro::nuevo();
        let s = r.nueva("/tmp", None);
        r.registrar_prompt(&s.id, &[bloque("hola")]).unwrap();
        r.cerrar_turno(&s.id, StopReason::EndTurn).unwrap();
        let s = r.obtener(&s.id).unwrap();
        assert_eq!(s.mensajes.len(), 2);
        assert_eq!(s.mensajes[0]["role"], json!("user"));
        assert_eq!(s.mensajes[1]["role"], json!("assistant"));
    }

    // ── EL BOSQUE (patrón 3) ───────────────────────────────────────────

    #[test]
    fn el_bosque_se_persiste_y_vuelve_al_arrancar() {
        // MEASURED (2026-11-28): the forest (pattern 3) **persists** in the
        // tabla medida `message_nodes` y se **restaura** al arrancar: al
        // restart the daemon the tree is still there (previously it only lived in
        // memoria y se reconstruía en cada llamada).
        let mut r = Registro::nuevo();
        let s = r.nueva("/tmp/mi-proyecto", None);
        r.registrar_prompt(&s.id, &[bloque("hola")]).unwrap();
        r.registrar_update(
            &s.id,
            &json!({
                "sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": "buenas"},
            }),
        )
        .unwrap();

        // 1) In the warehouse, in the MEASURE table.
        let store = crate::acp_session_store::AcpSesionStore::abrir_en_state_dir()
            .expect("el almacen tiene que abrir");
        let filas: i64 = store
            .conexion()
            .query_row(
                "SELECT COUNT(*) FROM message_nodes WHERE session_id=?1",
                [&s.id],
                |r| r.get(0),
            )
            .expect("cuenta los nodos");
        assert_eq!(filas, 2, "un nodo por mensaje");

        // 2) When starting again, the forest returns to its topology.
        let r2 = Registro::restaurar();
        let b = r2.bosque_mensajes(&s.id).expect("el bosque restaurado");
        assert_eq!(b.nodos.len(), 2, "los dos nodos vuelven");
        assert_eq!(b.raices().len(), 1, "una raíz");
        let cabeza = b.cabeza.expect("cabeza viva");
        assert_eq!(
            b.nodos[&cabeza].padre,
            Some(1),
            "el segundo cuelga del primero"
        );
        assert_eq!(
            b.vista_viva().len(),
            2,
            "la vista viva son los dos mensajes"
        );
        // And the restored forest is EQUAL to the one in memory.
        assert_eq!(b, r.bosque_mensajes(&s.id).expect("el bosque vivo"));
    }

    #[test]
    fn el_revert_por_pasos_bifurca_el_bosque_y_la_rama_se_persiste() {
        // MEASURED (pattern 3): the revert is a **fork** of the forest: the branch
        // original **is not** touched and the new one is the one that is still alive.
        let mut r = Registro::nuevo();
        let s = r.nueva("/tmp", None);
        r.registrar_prompt(&s.id, &[bloque("uno")]).unwrap();
        r.registrar_prompt(&s.id, &[bloque("dos")]).unwrap();
        r.registrar_prompt(&s.id, &[bloque("tres")]).unwrap();
        assert_eq!(r.bosque_mensajes(&s.id).unwrap().nodos.len(), 3);

        // The return points, from closest to furthest.
        let pasos = r.pasos_de_revert(&s.id, 1);
        assert_eq!(pasos.len(), 2, "dos puntos de retorno");
        assert_eq!(pasos[0].nodo_id, 2, "el más cercano primero");
        assert_eq!(pasos[1].nodo_id, 1);

        // Se ejecuta el paso elegido: el bosque se bifurca (y no borra).
        let vista = r.revertir_a_paso(&s.id, 1, 1).expect("revierte");
        assert_eq!(vista, 1, "la rama nueva ve sólo el primer mensaje");
        let b = r.bosque_mensajes(&s.id).expect("el bosque");
        assert_eq!(b.nodos.len(), 4, "tres mensajes y el nodo de bifurcación");
        assert_eq!(b.raices().len(), 1, "sigue siendo un árbol con una raíz");
        assert_eq!(b.historial_de(3).len(), 3, "la rama original sigue intacta");

        // When booting again, the fork is still there.
        let r2 = Registro::restaurar();
        let b2 = r2.bosque_mensajes(&s.id).expect("el bosque restaurado");
        assert_eq!(b2.nodos, b.nodos, "la rama vuelve igual");
        assert_eq!(b2.cabeza, b.cabeza);
        assert_eq!(b2.current_epoch, b.current_epoch, "la época viva también");
    }

    #[test]
    fn el_fork_copia_el_bosque_y_el_padre_no_cambia() {
        // MEASURED (pattern 3, criterion 1): after a fork the parent **does not**
        // changes (not a message) and the child has the history copied.
        let mut r = Registro::nuevo();
        let p = r.nueva("/tmp", None);
        r.registrar_prompt(&p.id, &[bloque("hola")]).unwrap();
        let antes = r.bosque_mensajes(&p.id).expect("bosque del padre").clone();

        let h = r.fork(&p.id, None).expect("fork");
        let hijo = r.bosque_mensajes(&h.id).expect("bosque del hijo");
        assert_eq!(hijo.nodos.len(), 1, "el hijo tiene su copia");
        assert_eq!(hijo.nodos[&1].historial.len(), 1);
        // El padre no se ha movido.
        assert_eq!(
            r.bosque_mensajes(&p.id).expect("bosque del padre"),
            &antes,
            "el padre no cambia"
        );
        // Y al arrancar, los dos bosques vuelven.
        let r2 = Registro::restaurar();
        assert_eq!(r2.bosque_mensajes(&p.id).expect("padre"), &antes);
        assert_eq!(r2.bosque_mensajes(&h.id).expect("hijo").nodos.len(), 1);
    }

    #[test]
    fn una_sesion_sin_bosque_se_reconstruye_al_arrancar() {
        // If the session was saved **before** persistence existed
        // del bosque, al arrancar se **reconstruye** del historial
        // persisted ⇒ nothing is lost (and is saved for
        // siguiente vez).
        let mut r = Registro::nuevo();
        let s = r.nueva("/tmp", None);
        r.registrar_prompt(&s.id, &[bloque("hola")]).unwrap();
        r.registrar_update(
            &s.id,
            &json!({
                "sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": "buenas"},
            }),
        )
        .unwrap();

        // The forest is deleted (as if the session had been saved before).
        let store = crate::acp_session_store::AcpSesionStore::abrir_en_state_dir()
            .expect("el almacen tiene que abrir");
        store
            .conexion()
            .execute("DELETE FROM message_nodes WHERE session_id=?1", [&s.id])
            .expect("borra el bosque");
        assert!(
            crate::acp_session_store::cargar_bosque(store.conexion(), &s.id)
                .expect("carga")
                .is_none()
        );

        // On boot, the forest returns (reconstructed from history).
        let r2 = Registro::restaurar();
        let b = r2.bosque_mensajes(&s.id).expect("el bosque reconstruido");
        assert_eq!(b.nodos.len(), 2, "los dos mensajes vuelven al bosque");
        assert_eq!(b.vista_viva().len(), 2);
        assert_eq!(b.raices().len(), 1);
        // And it is saved: the next time it comes from `message_nodes`.
        assert!(
            crate::acp_session_store::cargar_bosque(store.conexion(), &s.id)
                .expect("carga")
                .is_some()
        );
    }

    #[test]
    fn si_el_almacen_no_abre_la_sesion_sigue_en_memoria() {
        // MEASURED (2026-11-28): persistence is a side effect: yes
        // the magazine cannot be opened, the ACP is still **in memory** and the
        // Failure is reported by stderr (nothing is lost).
        // The warehouse is broken by putting a DIRECTORY where the
        // base (`board.sqlite`): SQLite no puede abrirlo.
        let dir = crate::state_dir::state_dir();
        std::fs::create_dir_all(&dir).expect("crea el estado");
        std::fs::create_dir_all(format!(
            "{}/{}",
            dir,
            crate::acp_session_store::ACPS_DB_FILE
        ))
        .expect("rompe la base");
        assert!(
            crate::acp_session_store::AcpSesionStore::abrir_en_state_dir().is_err(),
            "el almacen tiene que estar caido para que este test signifique algo"
        );

        let mut r = Registro::nuevo();
        let s = r.nueva("/tmp", None);
        r.registrar_prompt(&s.id, &[bloque("hola")]).unwrap();
        r.registrar_update(
            &s.id,
            &json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "hola"}}),
        )
        .unwrap();

        // The session is still in memory, with its history...
        let sesion = r.obtener(&s.id).expect("la sesion sigue en memoria");
        assert_eq!(sesion.mensajes.len(), 2, "el historial no se pierde");
        // ...y su bosque.
        let b = r
            .bosque_mensajes(&s.id)
            .expect("el bosque sigue en memoria");
        assert_eq!(b.nodos.len(), 2, "los dos nodos siguen en memoria");
        assert_eq!(b.vista_viva().len(), 2);
        assert_eq!(b.raices().len(), 1);
    }
}
