//! # Pattern 3 — The conversation is a **FOREST**
//!
//! Implements **pattern 3** of `docs/PATRONES_CLI_RUST_DEFINICION.md:93-124`:
//! the conversation is **not** a list, it is a **forest** of nodes; it can
//! **fork** (`fork`) and it can **revert** **without ever deleting anything**.
//!
//! ## Measured source
//!
//! * The forest: `message_nodes.parent_node_id` (the **measured** table with
//!   `UNIQUE(session_id, node_id)` and a null `parent_node_id` at the root) —
//!   `docs/RE_DEVIN_CLI_RUST.md:243-251` and §4.2 (`docs/RE_DEVIN_CLI_RUST.md:292`).
//! * The revert is a **fork of the forest**: the reference exposes
//!   `cognition.ai/revert/{listSteps,preview,execute,forkFromStep}`
//!   (`docs/RE_DEVIN_CLI_RUST.md:292`).  Hence the **revert by steps**:
//!   list the return points and execute the chosen one.
//! * The epoch: `sessions.current_epoch` + `messages.compaction_epoch` with
//!   `UNIQUE(session_id, compaction_epoch, sequence_number)`
//!   (`docs/RE_DEVIN_CLI_RUST.md:218-241`).
//! * The pattern contract (node `{id, parent, sequence, epoch}`, `fork` with a
//!   **copied** history, `revert` that **does not delete**, forest with **several
//!   roots**): `docs/PATRONES_CLI_RUST_DEFINICION.md:100-117`.
//!
//! ## What is NOT MEASURED
//!
//! * **How** the reference stores the copy of the history of a fork: NOT
//!   MEASURED.  Here it is deduced from the measured DDL (see below).
//! * The **format** of the label of a revert step: NOT MEASURED.  Here it is
//!   `"{role}: {content}"` truncated, and `"return point"` for the nodes
//!   that are a fork.
//! * The **content** of `chat_message`: NOT MEASURED (the reference only measures
//!   that it is `TEXT NOT NULL`).  Here it is **our** JSON.
//! * Whether a fork of the reference opens a new epoch: NOT MEASURED, but
//!   **forced** by the measured DDL (see below).
//!
//! ## Why a fork **forces** opening an epoch (derived from the measured DDL)
//!
//! The measured `messages` has `UNIQUE(session_id, compaction_epoch,
//! sequence_number)`.  The fork **copies** the history of the parent, and the copy
//! has **the same `sequence_number`** as the original (the `seq` is global
//! and does not restart, same as in `compaction_epoch.rs`).  If the copy lived
//! in the **same** epoch, it would clash with the parent's `UNIQUE` ⇒ either the
//! original was overwritten (forbidden: the revert **does not delete**) or it could not exist.
//!
//! ⇒ **The fork opens a new epoch** for its copy.  It is the same epoch
//! semantics that `compaction_epoch.rs` already uses: an epoch is a stretch of the log,
//! and changing epoch **does not delete** the previous one (`revertir_a(epoch)`).
//!
//! ## Model (pure, no I/O)
//!
//! * [`Nodo`] = `{id, parent, sequence, epoch}` + the **materialized history**
//!   (the copy) + its own message.
//! * [`Estado`] = the forest: the nodes, the **head** (the live node), the current
//!   epoch and the prepared revert target.
//! * A node is **never** mutated: adding a message creates a **child**; that is why
//!   the history of a node is always the same after it has children, and the
//!   copied history of a fork **does not** change even if the parent is still alive.
//!
//! ## Persistence
//!
//! It is stored in SQLite with the **measured** tables of pattern 10
//! (`crate::board_schema`):
//!
//! | data | measured table | columns |
//! |---|---|---|
//! | forest topology | `message_nodes` | `session_id`, `node_id`, `parent_node_id`, `chat_message`, `created_at` |
//! | message log per epoch | `messages` | `sequence_number`, `role`, `content`, `timestamp`, `compaction_epoch` |
//! | live epoch | `sessions` | `current_epoch` |
//!
//! `chat_message` stores the **own message** of the node in JSON (our
//! format, NOT MEASURED).  The history of a node is **rebuilt** when loading by
//! walking the chain of parents (invariant: the history of a node = the
//! messages of its path from the root).
//!
//! No extra table is needed: `app_state` (a **measured** table) stores the
//! live head with the key `message_tree.head/{session_id}` (the name of the key
//! is **ours**).
//!
//! ## Split of the measured tables (pattern 10)
//!
//! | table | owner | what it writes |
//! |---|---|---|
//! | `message_nodes` | **the forest** | the topology (one node = one row) |
//! | `app_state` | **the forest** | the live head (`message_tree.head/<id>`) |
//! | `sessions` | the session store | the session row (`current_epoch`) |
//! | `messages` | the session store | the messages (with the exact ACP `Value`) |
//!
//! [`guardar_bosque`] is the writer **of the topology** (it is used by the ACP
//! session store, which is already the owner of `sessions` and of `messages`);
//! [`guardar`] also writes those two, and it is the complete writer of the module.

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Measured table where the topology of the forest lives.
pub const TABLA_NODOS: &str = "message_nodes";
/// Measured table where the message log per epoch lives.
pub const TABLA_MENSAJES: &str = "messages";
/// Measured table where the live epoch of the session lives.
pub const TABLA_SESIONES: &str = "sessions";
/// Prefix of the `app_state` key (measured table) with the live head.
pub const PREFIJO_CABEZA: &str = "message_tree.head/";

// ── The pure model ────────────────────────────────────────────────────────

/// A message of the history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mensaje {
    /// Global sequence number: it never restarts (same as in
    /// `compaction_epoch.rs`).
    pub seq: u64,
    /// The epoch this message belongs to.
    pub epoch: u32,
    pub rol: String,
    pub contenido: String,
}

/// A node of the forest: `{id, parent, sequence, epoch}`.
///
/// The **history** is materialized inside the node: that is why the `fork` can
/// copy it and the parent **does not** change (not a single message).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Nodo {
    /// Id of the node inside the forest of the session (`message_nodes.node_id`).
    pub id: i64,
    /// The parent (`message_nodes.parent_node_id`); `None` at a root.
    pub padre: Option<i64>,
    /// Sequence of the last message of the history.
    pub secuencia: u64,
    /// The epoch in which the node was born.
    pub epoch: u32,
    /// The **own** message of the node (`None` at a return point / fork).
    pub mensaje: Option<Mensaje>,
    /// The **materialized** history (copied in the fork).
    pub historial: Vec<Mensaje>,
    /// When it was created (`message_nodes.created_at`).
    pub creado_en: i64,
}

impl Nodo {
    /// Is it a return point (a fork, without an own message)?
    pub fn es_fork(&self) -> bool {
        self.mensaje.is_none()
    }
}

/// The session data that the `sessions` table (measured) stores and that this
/// module does not decide (the working directory, the backend, the model...).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatosSesion {
    pub working_directory: String,
    pub backend_type: String,
    pub model: String,
    pub permission_mode: String,
    pub total_tokens: i64,
}

impl Default for DatosSesion {
    fn default() -> Self {
        DatosSesion {
            working_directory: String::new(),
            backend_type: "megadaemon".to_string(),
            model: String::new(),
            permission_mode: "default".to_string(),
            total_tokens: 0,
        }
    }
}

/// The state of the forest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Estado {
    pub session_id: String,
    /// The nodes, by id.
    pub nodos: BTreeMap<i64, Nodo>,
    /// The live node (the head of the branch that is being worked on).
    pub cabeza: Option<i64>,
    /// The live epoch (`sessions.current_epoch`).
    pub current_epoch: u32,
    /// The next node id.
    pub siguiente_id: i64,
    /// The next **global** sequence number.
    pub siguiente_seq: u64,
    /// The target of a revert by steps (it is set by [`Estado::preparar_revert`]).
    pub revert_objetivo: Option<i64>,
    /// The session data (`sessions` table).
    pub sesion: DatosSesion,
}

/// Alias: the state **is** the forest.
pub type Bosque = Estado;

/// Un punto de retorno posible de un revert por pasos.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasoRevert {
    /// Position in the list of steps (0 = the closest to the head).
    pub indice: usize,
    /// The node one can go back to.
    pub nodo_id: i64,
    /// How it is described to the user (NOT MEASURED: our own format).
    pub etiqueta: String,
    /// How many messages are undone when this step is chosen.
    pub distancia: usize,
    /// The epoch of the node.
    pub epoch: u32,
}

impl Estado {
    /// A new forest (empty) for a session.
    pub fn nuevo(session_id: impl Into<String>) -> Self {
        Estado {
            session_id: session_id.into(),
            nodos: BTreeMap::new(),
            cabeza: None,
            current_epoch: 0,
            siguiente_id: 1,
            siguiente_seq: 1,
            revert_objetivo: None,
            sesion: DatosSesion::default(),
        }
    }

    // ── Consultas (puras) ────────────────────────────────────────────────

    /// The **roots** of the forest: the nodes without a parent.
    ///
    /// With more than one root the tree is a **forest**, not a list.
    pub fn raices(&self) -> Vec<i64> {
        let mut v: Vec<i64> = self
            .nodos
            .values()
            .filter(|n| n.padre.is_none())
            .map(|n| n.id)
            .collect();
        v.sort_unstable();
        v
    }

    /// Is it a real forest (more than one root)?
    pub fn es_bosque(&self) -> bool {
        self.raices().len() > 1
    }

    /// The children of a node, in order.
    pub fn hijos(&self, nodo_id: i64) -> Vec<i64> {
        let mut v: Vec<i64> = self
            .nodos
            .values()
            .filter(|n| n.padre == Some(nodo_id))
            .map(|n| n.id)
            .collect();
        v.sort_unstable();
        v
    }

    /// The history of a node (its materialized copy).
    pub fn historial_de(&self, nodo_id: i64) -> Vec<Mensaje> {
        self.nodos
            .get(&nodo_id)
            .map(|n| n.historial.clone())
            .unwrap_or_default()
    }

    /// What the agent sees now: the history of the head.
    pub fn vista_viva(&self) -> Vec<Mensaje> {
        match self.cabeza {
            Some(c) => self.historial_de(c),
            None => Vec::new(),
        }
    }

    /// **All** the messages of the forest (the ones that exist in `messages`),
    /// without repeating: they are deduplicated by `(epoch, seq)`.
    ///
    /// This is the "complete history" of criterion 2: after a revert everything
    /// stays **queryable**, because the revert does not delete anything.
    pub fn todos_los_mensajes(&self) -> Vec<Mensaje> {
        let mut vistos: BTreeSet<(u32, u64)> = BTreeSet::new();
        let mut out: Vec<Mensaje> = Vec::new();
        for nodo in self.nodos.values() {
            for m in &nodo.historial {
                if vistos.insert((m.epoch, m.seq)) {
                    out.push(m.clone());
                }
            }
        }
        out.sort_by_key(|m| (m.epoch, m.seq));
        out
    }

    /// The messages of a concrete epoch.
    pub fn mensajes_de_epoch(&self, epoch: u32) -> Vec<Mensaje> {
        self.todos_los_mensajes()
            .into_iter()
            .filter(|m| m.epoch == epoch)
            .collect()
    }

    /// The path from a root to a node (both included).
    pub fn ruta(&self, nodo_id: i64) -> Vec<i64> {
        let mut r = Vec::new();
        let mut cur = Some(nodo_id);
        let mut guard = 0usize;
        while let Some(id) = cur {
            r.push(id);
            guard += 1;
            if guard > self.nodos.len() + 1 {
                break; // ciclo defensivo
            }
            cur = self.nodos.get(&id).and_then(|n| n.padre);
        }
        r.reverse();
        r
    }

    /// Is `ancestro` an ancestor of `nodo` (or the same one)?
    pub fn es_ancestro(&self, ancestro: i64, nodo: i64) -> bool {
        let mut cur = Some(nodo);
        let mut guard = 0usize;
        while let Some(id) = cur {
            if id == ancestro {
                return true;
            }
            guard += 1;
            if guard > self.nodos.len() + 1 {
                return false;
            }
            cur = self.nodos.get(&id).and_then(|n| n.padre);
        }
        false
    }

    // ── Operaciones (puras) ───────────────────────────────────────────────

    /// Adds a message to the live branch: it creates a **child** of the head.
    ///
    /// The parent is **not** mutated (that is why its history never changes).
    /// Returns the id of the new node.
    pub fn anadir_mensaje(
        &mut self,
        rol: impl Into<String>,
        contenido: impl Into<String>,
    ) -> Result<i64, String> {
        self.anadir_mensaje_en(rol, contenido, ahora())
    }

    /// Same as [`Estado::anadir_mensaje`] but with the explicit timestamp
    /// (for deterministic tests).
    pub fn anadir_mensaje_en(
        &mut self,
        rol: impl Into<String>,
        contenido: impl Into<String>,
        creado_en: i64,
    ) -> Result<i64, String> {
        let padre = self.cabeza;
        let base = match padre {
            Some(p) => self
                .nodos
                .get(&p)
                .ok_or_else(|| format!("el nodo vivo {} no existe", p))?
                .historial
                .clone(),
            None => Vec::new(),
        };
        let seq = self.siguiente_seq;
        let mensaje = Mensaje {
            seq,
            epoch: self.current_epoch,
            rol: rol.into(),
            contenido: contenido.into(),
        };
        let mut historial = base;
        historial.push(mensaje.clone());

        let id = self.siguiente_id;
        self.siguiente_id += 1;
        self.siguiente_seq += 1;
        self.nodos.insert(
            id,
            Nodo {
                id,
                padre,
                secuencia: seq,
                epoch: self.current_epoch,
                mensaje: Some(mensaje),
                historial,
                creado_en,
            },
        );
        self.cabeza = Some(id);
        Ok(id)
    }

    /// Adds a message with its **explicit** epoch and **`seq`**.
    ///
    /// To **rebuild** a forest from an already persisted history: the
    /// `seq` is the **measured** `sequence_number` of `messages` and the epoch is
    /// its `compaction_epoch` ⇒ the rebuilt forest has exactly the
    /// same keys as the `messages` rows (and therefore the same
    /// `UNIQUE(session_id, compaction_epoch, sequence_number)`).
    ///
    /// The parent is the **live head** (same as [`Estado::anadir_mensaje`]):
    /// the message hangs from the live node.
    pub fn anadir_mensaje_completo(
        &mut self,
        rol: impl Into<String>,
        contenido: impl Into<String>,
        epoch: u32,
        seq: u64,
        creado_en: i64,
    ) -> Result<i64, String> {
        let padre = self.cabeza;
        let base = match padre {
            Some(p) => self
                .nodos
                .get(&p)
                .ok_or_else(|| format!("el nodo vivo {} no existe", p))?
                .historial
                .clone(),
            None => Vec::new(),
        };
        let mensaje = Mensaje {
            seq,
            epoch,
            rol: rol.into(),
            contenido: contenido.into(),
        };
        let mut historial = base;
        historial.push(mensaje.clone());

        let id = self.siguiente_id;
        self.siguiente_id += 1;
        // The `seq` is global: it never restarts.
        if seq.saturating_add(1) > self.siguiente_seq {
            self.siguiente_seq = seq.saturating_add(1);
        }
        // The live epoch is the one of the live branch.
        if epoch > self.current_epoch {
            self.current_epoch = epoch;
        }
        self.nodos.insert(
            id,
            Nodo {
                id,
                padre,
                secuencia: seq,
                epoch,
                mensaje: Some(mensaje),
                historial,
                creado_en,
            },
        );
        self.cabeza = Some(id);
        Ok(id)
    }

    /// Creates a **new root**: an independent chain inside the same
    /// session.  That is what makes the tree a **forest** and not a list.
    pub fn nueva_raiz(
        &mut self,
        rol: impl Into<String>,
        contenido: impl Into<String>,
    ) -> Result<i64, String> {
        let id = self.siguiente_id;
        self.siguiente_id += 1;
        let seq = self.siguiente_seq;
        self.siguiente_seq += 1;
        let mensaje = Mensaje {
            seq,
            epoch: self.current_epoch,
            rol: rol.into(),
            contenido: contenido.into(),
        };
        self.nodos.insert(
            id,
            Nodo {
                id,
                padre: None,
                secuencia: seq,
                epoch: self.current_epoch,
                mensaje: Some(mensaje.clone()),
                historial: vec![mensaje],
                creado_en: ahora(),
            },
        );
        self.cabeza = Some(id);
        Ok(id)
    }

    /// **Forks**: it creates a child of `nodo_id` with the **copied history**.
    ///
    /// * The parent **does not change** (not a single message): that is criterion 1.
    /// * The child opens a **new epoch** (mandatory: the measured `UNIQUE` of
    ///   `messages` would not let the copy live with the original in the same
    ///   epoch ⇒ see the module doc-comment).
    /// * The head moves to the child (the new branch is the one that stays alive).
    pub fn fork(&mut self, nodo_id: i64) -> Result<i64, String> {
        let padre = self
            .nodos
            .get(&nodo_id)
            .ok_or_else(|| format!("no existe el nodo {}", nodo_id))?;
        let nueva_epoch = self.current_epoch + 1;
        // The COPY: the messages are replicated in the new epoch.
        let historial: Vec<Mensaje> = padre
            .historial
            .iter()
            .map(|m| Mensaje {
                epoch: nueva_epoch,
                ..m.clone()
            })
            .collect();
        let secuencia = historial.last().map(|m| m.seq).unwrap_or(0);

        let id = self.siguiente_id;
        self.siguiente_id += 1;
        self.nodos.insert(
            id,
            Nodo {
                id,
                padre: Some(nodo_id),
                secuencia,
                epoch: nueva_epoch,
                mensaje: None,
                historial,
                creado_en: ahora(),
            },
        );
        self.current_epoch = nueva_epoch;
        self.cabeza = Some(id);
        self.revert_objetivo = None;
        Ok(id)
    }

    /// **Copies** the forest to another session (the *fork*).
    ///
    /// The topology and the messages are copied as is — the history is
    /// copied and the parent **does not** change a single message (criterion 1 of pattern
    /// 3) — and the only thing that changes is the session the nodes belong
    /// to: the rows go into `message_nodes` with the new `session_id`.
    ///
    /// NOT MEASURED: the reference does not say whether the **forest** fork copies the
    /// topology or only the messages.  Here the whole topology is copied
    /// because that is what the pattern 3 fork does (`fork` = child with the
    /// copied history) and because the measured `parent_node_id` is **within**
    /// the session (`UNIQUE(session_id, node_id)`).
    pub fn copiar_para(&self, session_id: impl Into<String>) -> Estado {
        let mut copia = self.clone();
        copia.session_id = session_id.into();
        // The revert target is not inherited: it belongs to another branch.
        copia.revert_objetivo = None;
        copia
    }

    /// **Reverts** to a node: the head moves to that node **without deleting anything**.
    ///
    /// This is the "revert to a node": it moves the live point inside the forest.
    /// (The "revert **by steps**" is [`Estado::aplicar_paso`], which also
    /// **forks** from the chosen point.)
    pub fn revertir_a(&mut self, nodo_id: i64) -> Result<(), String> {
        let nodo = self
            .nodos
            .get(&nodo_id)
            .ok_or_else(|| format!("no existe el nodo {}", nodo_id))?;
        self.cabeza = Some(nodo_id);
        // The live epoch is the one of the node one goes back to (like
        // `compaction_epoch.rs::revertir_a`): the history stays whole.
        self.current_epoch = nodo.epoch;
        self.revert_objetivo = None;
        Ok(())
    }

    /// Prepares a **revert by steps**: it says which one is the target (the node
    /// one wants to go back to) so that [`pasos_revert`] can list the return
    /// points and [`Estado::aplicar_paso`] can execute the chosen one.
    pub fn preparar_revert(&mut self, objetivo: i64) -> Result<(), String> {
        let cabeza = self.cabeza.ok_or("no hay ningún nodo vivo")?;
        if !self.nodos.contains_key(&objetivo) {
            return Err(format!("no existe el nodo {}", objetivo));
        }
        if !self.es_ancestro(objetivo, cabeza) {
            return Err(format!(
                "el nodo {} no está en el camino del nodo vivo {}",
                objetivo, cabeza
            ));
        }
        self.revert_objetivo = Some(objetivo);
        Ok(())
    }
}

/// The **steps** of a revert by steps: the possible return points between
/// the live node and the `objetivo`, with their label and their distance.
///
/// * They are listed **from the closest to the farthest** (distance 1, 2, 3...): that way
///   "undo 1 step" is the first one.
/// * If the `objetivo` is not on the path of the live node, there are **no steps**.
///
/// It is a **pure** function: it touches neither the disk nor the state.
pub fn pasos_revert(estado: &Estado, objetivo: i64) -> Vec<PasoRevert> {
    let Some(cabeza) = estado.cabeza else {
        return Vec::new();
    };
    if !estado.nodos.contains_key(&objetivo) {
        return Vec::new();
    }
    // The path from the target to the head (both included).
    let Some(camino) = camino_entre(estado, objetivo, cabeza) else {
        return Vec::new();
    };
    if camino.len() < 2 {
        return Vec::new();
    }
    // The steps are the nodes of the path EXCLUDING the head (that is where
    // we already are) and INCLUDING the target.
    let candidatos: Vec<i64> = camino[..camino.len() - 1].to_vec();
    let total = estado.vista_viva().len();

    let mut pasos: Vec<PasoRevert> = candidatos
        .iter()
        .map(|id| {
            let nodo = &estado.nodos[id];
            PasoRevert {
                indice: 0,
                nodo_id: *id,
                etiqueta: etiqueta_de(nodo),
                distancia: total.saturating_sub(nodo.historial.len()),
                epoch: nodo.epoch,
            }
        })
        .collect();
    // From the closest (the last of the path) to the farthest (the target).
    pasos.reverse();
    for (i, p) in pasos.iter_mut().enumerate() {
        p.indice = i;
    }
    pasos
}

/// **Executes** the chosen revert step.
///
/// Unlike [`Estado::revertir_a`], this **forks** from the chosen
/// point (like the reference `forkFromStep`) and moves the head there:
/// the chosen step becomes a new return point and **the original branch
/// stays intact** (nothing is deleted).
///
/// Returns the new state; the original is not touched.
pub fn aplicar_paso(estado: &Estado, indice_paso: usize) -> Result<Estado, String> {
    let objetivo = estado
        .revert_objetivo
        .ok_or("no hay ningún objetivo de revert preparado (llama antes a preparar_revert)")?;
    let pasos = pasos_revert(estado, objetivo);
    let paso = pasos.get(indice_paso).ok_or_else(|| {
        format!(
            "el paso {} no existe (hay {} pasos)",
            indice_paso,
            pasos.len()
        )
    })?;
    let mut nuevo = estado.clone();
    nuevo.fork(paso.nodo_id)?;
    nuevo.revert_objetivo = None;
    Ok(nuevo)
}

/// The path between two nodes (from `desde` to `hasta`, both included), or
/// `None` if `hasta` is not a descendant of `desde` (the path does not exist).
fn camino_entre(estado: &Estado, desde: i64, hasta: i64) -> Option<Vec<i64>> {
    let mut r: Vec<i64> = Vec::new();
    let mut cur = Some(hasta);
    let mut guard = 0usize;
    while let Some(id) = cur {
        r.push(id);
        if id == desde {
            r.reverse();
            return Some(r);
        }
        guard += 1;
        if guard > estado.nodos.len() + 1 {
            return None;
        }
        cur = estado.nodos.get(&id).and_then(|n| n.padre);
    }
    None
}

/// The label of a node (our own format, NOT MEASURED).
fn etiqueta_de(nodo: &Nodo) -> String {
    match &nodo.mensaje {
        Some(m) if !m.rol.is_empty() => {
            let contenido: String = m
                .contenido
                .chars()
                .take(crate::effective_config::u64_de("datos.message_preview_chars", 60) as usize)
                .collect();
            format!("{}: {}", m.rol, contenido)
        }
        _ => "punto de retorno (fork)".to_string(),
    }
}

/// The clock (seconds).
fn ahora() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

// ── Persistencia (SQLite) ─────────────────────────────────────────────────

/// Ensures the measured schema (idempotent) before touching the database.
pub fn asegurar_esquema(conn: &Connection) -> Result<(), rusqlite::Error> {
    crate::board_schema::aplicar(conn).map(|_| ())
}

/// Saves the forest in SQLite (**measured** tables of pattern 10).
///
/// * `message_nodes`: the topology (one node = one row).
/// * `messages`: the message log per epoch (`INSERT OR IGNORE`: the
///   fork copy lives in its own epoch and **never** overwrites the parent's).
/// * `sessions`: the live epoch (`current_epoch`).
/// * `app_state`: the live head.
pub fn guardar(conn: &Connection, estado: &Estado) -> Result<(), rusqlite::Error> {
    asegurar_esquema(conn)?;

    // The session (measured table).
    conn.execute(
        "INSERT INTO sessions(id, working_directory, backend_type, model, permission_mode,
                              created_at, last_activity_at, total_tokens, current_epoch, hidden)
         VALUES(?1,?2,?3,?4,?5,?6,?6,?7,?8,0)
         ON CONFLICT(id) DO UPDATE SET
            working_directory=excluded.working_directory,
            backend_type=excluded.backend_type,
            model=excluded.model,
            permission_mode=excluded.permission_mode,
            last_activity_at=excluded.last_activity_at,
            total_tokens=excluded.total_tokens,
            current_epoch=excluded.current_epoch",
        params![
            estado.session_id,
            estado.sesion.working_directory,
            estado.sesion.backend_type,
            estado.sesion.model,
            estado.sesion.permission_mode,
            ahora(),
            estado.sesion.total_tokens,
            estado.current_epoch as i64
        ],
    )?;

    // The message log, per epoch.  `INSERT OR IGNORE` because the
    // measured UNIQUE is (session_id, compaction_epoch, sequence_number) and the
    // fork copy has the SAME seq as the parent (in another epoch).
    for nodo in estado.nodos.values() {
        for m in &nodo.historial {
            conn.execute(
                "INSERT OR IGNORE INTO messages(session_id, sequence_number, role, content,
                                                tool_call_id, tool_calls_json, timestamp,
                                                compaction_epoch)
                 VALUES(?1,?2,?3,?4,NULL,NULL,?5,?6)",
                params![
                    estado.session_id,
                    m.seq as i64,
                    m.rol,
                    m.contenido,
                    nodo.creado_en,
                    m.epoch as i64
                ],
            )?;
        }
    }

    // The topology of the forest and the live head.
    guardar_bosque(conn, estado)?;

    Ok(())
}

/// Saves **only the topology** of the forest: the measured table `message_nodes`
/// and the live head in `app_state`.
///
/// MEASURED (pattern 10): the measured DDL has no column at all for the
/// head ⇒ the head lives in `app_state` (the measured key/value table)
/// with the key `message_tree.head/<session_id>`.  **No columns are
/// invented for the measured schema**.
///
/// WHY IT DOES NOT WRITE `sessions` NOR `messages`
/// ------------------------------------------
/// Those rows belong to **another owner**: the ACP session store
/// (`acp_sesion_store`) writes the `sessions` row (with `created_at`,
/// `last_activity_at` and `total_tokens`) and the messages (with the exact ACP
/// `Value` in `tool_calls_json`).  If the forest overwrote them:
///
/// * `total_tokens` and `last_activity_at` would be lost (the forest does not
///   know them: its [`DatosSesion`] has them by default), and
/// * the messages of the forest (without `tool_calls_json`) would clash with the
///   **measured** `UNIQUE(session_id, compaction_epoch, sequence_number)` ⇒
///   the message save would fail.
///
/// ⇒ The forest writes **its** table (`message_nodes`) and **its** key
/// (`app_state`); the content of the messages belongs to the session store.
///
/// It is **idempotent**: one `upsert` per node ⇒ saving the same forest twice
/// does not duplicate nor corrupt anything.
pub fn guardar_bosque(conn: &Connection, estado: &Estado) -> Result<(), rusqlite::Error> {
    asegurar_esquema(conn)?;

    // The nodes (the topology of the forest).
    for nodo in estado.nodos.values() {
        conn.execute(
            "INSERT INTO message_nodes(session_id, node_id, parent_node_id, chat_message, created_at)
             VALUES(?1,?2,?3,?4,?5)
             ON CONFLICT(session_id, node_id) DO UPDATE SET
                parent_node_id=excluded.parent_node_id,
                chat_message=excluded.chat_message,
                created_at=excluded.created_at",
            params![
                estado.session_id,
                nodo.id,
                nodo.padre,
                nodo_a_json(nodo).to_string(),
                nodo.creado_en
            ],
        )?;
    }

    // The live head, in `app_state` (measured table).
    let clave = format!("{}{}", PREFIJO_CABEZA, estado.session_id);
    let cabeza = estado.cabeza.map(|c| c.to_string()).unwrap_or_default();
    conn.execute(
        "INSERT INTO app_state(key,value) VALUES(?1,?2)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![clave, cabeza],
    )?;

    Ok(())
}

/// Loads the forest of a session from SQLite.
///
/// It rebuilds the history of each node by walking the chain of parents
/// (invariant: the history of a node = the messages of its path from the
/// root).
pub fn cargar(conn: &Connection, session_id: &str) -> Result<Estado, rusqlite::Error> {
    let mut estado = Estado::nuevo(session_id);

    // The session.
    let sesion: Option<(String, String, String, String, i64, i64)> = conn
        .query_row(
            "SELECT working_directory, backend_type, model, permission_mode, total_tokens, current_epoch
             FROM sessions WHERE id=?1",
            params![session_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )
        .optional()?;
    let mut hay_sesion = false;
    if let Some((wd, bt, modelo, pm, tokens, epoch)) = sesion {
        estado.sesion = DatosSesion {
            working_directory: wd,
            backend_type: bt,
            model: modelo,
            permission_mode: pm,
            total_tokens: tokens,
        };
        estado.current_epoch = epoch.max(0) as u32;
        hay_sesion = true;
    }

    // The nodes.
    let mut crudos: Vec<(i64, Option<i64>, String, i64)> = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT node_id, parent_node_id, chat_message, created_at
             FROM message_nodes WHERE session_id=?1 ORDER BY node_id",
        )?;
        let filas = stmt.query_map(params![session_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?;
        for f in filas {
            crudos.push(f?);
        }
    }

    for (node_id, padre, chat, creado_en) in crudos {
        let v: Value = serde_json::from_str(&chat).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?;
        let epoch = v.get("epoch").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
        let seq = v.get("seq").and_then(|x| x.as_u64()).unwrap_or(0);
        let rol = v
            .get("role")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let contenido = v
            .get("content")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let es_fork = v.get("fork").and_then(|x| x.as_bool()).unwrap_or(false);
        let mensaje = if es_fork {
            None
        } else {
            Some(Mensaje {
                seq,
                epoch,
                rol,
                contenido,
            })
        };
        estado.nodos.insert(
            node_id,
            Nodo {
                id: node_id,
                padre,
                secuencia: seq,
                epoch,
                mensaje,
                historial: Vec::new(),
                creado_en,
            },
        );
        if node_id >= estado.siguiente_id {
            estado.siguiente_id = node_id + 1;
        }
    }

    // Rebuild the history of each node (from the bottom up).
    let mut ids: Vec<i64> = estado.nodos.keys().copied().collect();
    ids.sort_unstable();
    let mut resueltos: BTreeSet<i64> = BTreeSet::new();
    let mut progreso = true;
    while progreso {
        progreso = false;
        for id in ids.iter() {
            if resueltos.contains(id) {
                continue;
            }
            let (padre, mensaje, epoch) = match estado.nodos.get(id) {
                Some(n) => (n.padre, n.mensaje.clone(), n.epoch),
                None => continue,
            };
            let base = match padre {
                Some(p) => {
                    if !resueltos.contains(&p) {
                        continue; // the parent is not resolved yet
                    }
                    estado
                        .nodos
                        .get(&p)
                        .map(|n| n.historial.clone())
                        .unwrap_or_default()
                }
                None => Vec::new(),
            };
            let mut historial = base;
            // The inherited messages **adopt the epoch of this node**: that is
            // what the fork does (the copy lives in the new epoch).  That way the
            // rebuilt history is EXACTLY the one that was in memory.
            for m in historial.iter_mut() {
                m.epoch = epoch;
            }
            if let Some(m) = mensaje {
                historial.push(m);
            }
            if let Some(n) = estado.nodos.get_mut(id) {
                n.historial = historial;
                n.epoch = epoch;
            }
            resueltos.insert(*id);
            progreso = true;
        }
    }

    // The next global sequence.
    let max_seq = estado
        .nodos
        .values()
        .flat_map(|n| n.historial.iter())
        .map(|m| m.seq)
        .max()
        .unwrap_or(0);
    estado.siguiente_seq = max_seq + 1;

    // The live head.
    let clave = format!("{}{}", PREFIJO_CABEZA, session_id);
    let cabeza: Option<String> = conn
        .query_row(
            "SELECT value FROM app_state WHERE key=?1",
            params![clave],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(c) = cabeza {
        if let Ok(id) = c.parse::<i64>() {
            if estado.nodos.contains_key(&id) {
                estado.cabeza = Some(id);
            }
        }
    }
    if estado.cabeza.is_none() {
        // Without a saved head: the most recent leaf.
        estado.cabeza = ids.last().copied();
    }
    if !hay_sesion {
        // Without a session row, the live epoch is the one of the live node.
        if let Some(c) = estado.cabeza {
            if let Some(n) = estado.nodos.get(&c) {
                estado.current_epoch = n.epoch;
            }
        }
    }

    Ok(estado)
}

/// The JSON of a node (our own format; NOT MEASURED).
fn nodo_a_json(nodo: &Nodo) -> Value {
    json!({
        "seq": nodo.secuencia,
        "epoch": nodo.epoch,
        "fork": nodo.mensaje.is_none(),
        "role": nodo.mensaje.as_ref().map(|m| m.rol.clone()).unwrap_or_default(),
        "content": nodo.mensaje.as_ref().map(|m| m.contenido.clone()).unwrap_or_default(),
    })
}

// ── TESTS ─────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn bd() -> Connection {
        Connection::open_in_memory().expect("bd en memoria")
    }

    /// A 3-message conversation (user, assistant, user).
    fn conversacion() -> Estado {
        let mut e = Estado::nuevo("s1");
        e.anadir_mensaje_en("user", "hola", 1).unwrap();
        e.anadir_mensaje_en("assistant", "buenas", 2).unwrap();
        e.anadir_mensaje_en("user", "mas cosas", 3).unwrap();
        e
    }

    #[test]
    fn una_conversacion_vacia_no_tiene_nodos() {
        let e = Estado::nuevo("s0");
        assert!(e.nodos.is_empty());
        assert!(e.cabeza.is_none());
        assert!(e.raices().is_empty());
        assert!(e.vista_viva().is_empty());
        assert_eq!(e.current_epoch, 0);
    }

    #[test]
    fn anadir_mensajes_crea_la_cadena_con_sus_padres() {
        let e = conversacion();
        assert_eq!(e.nodos.len(), 3);
        let raices = e.raices();
        assert_eq!(raices.len(), 1, "una cadena normal tiene una raíz");
        let raiz = raices[0];
        assert_eq!(e.nodos[&raiz].padre, None);
        let hijos = e.hijos(raiz);
        assert_eq!(hijos.len(), 1);
        assert_eq!(e.nodos[&hijos[0]].padre, Some(raiz));
        // The history of the head has the 3 messages.
        assert_eq!(e.vista_viva().len(), 3);
        // The root node only has its own message.
        assert_eq!(e.historial_de(raiz).len(), 1);
    }

    #[test]
    fn tras_un_fork_el_padre_no_cambia_ni_un_mensaje() {
        // Acceptance criterion 1.
        let mut e = conversacion();
        let padre = e.cabeza.unwrap();
        let antes_padre = e.nodos[&padre].clone();
        let antes_whole = e.nodos.clone();

        let hijo = e.fork(padre).expect("fork");

        // The parent: identical, message by message.
        assert_eq!(e.nodos[&padre], antes_padre, "el padre cambió tras el fork");
        assert_eq!(
            e.nodos[&padre].historial, antes_padre.historial,
            "el padre perdió o ganó mensajes"
        );
        // And no other node changed either.
        for (id, nodo) in antes_whole.iter() {
            assert_eq!(&e.nodos[id], nodo, "el nodo {} cambió", id);
        }
        // The child has the COPIED history (same content, another epoch).
        assert_eq!(e.nodos[&hijo].padre, Some(padre));
        assert_eq!(e.nodos[&hijo].historial.len(), 3);
        assert_eq!(e.nodos[&hijo].secuencia, antes_padre.secuencia);
        assert_eq!(e.nodos[&hijo].epoch, 1, "el fork abre una época nueva");
        assert!(e.nodos[&hijo].es_fork());
        // The copied messages have the same seq (global) but another epoch.
        for (m, c) in e.nodos[&hijo]
            .historial
            .iter()
            .zip(antes_padre.historial.iter())
        {
            assert_eq!(m.seq, c.seq);
            assert_eq!(m.contenido, c.contenido);
            assert_eq!(m.epoch, 1);
            assert_eq!(c.epoch, 0);
        }
    }

    #[test]
    fn el_fork_no_altera_el_historial_copiado_del_padre_despues() {
        // The copy is a COPY: staying in the parent does not change it.
        let mut e = conversacion();
        let padre = e.cabeza.unwrap();
        let hijo = e.fork(padre).unwrap();
        let copia = e.nodos[&hijo].historial.clone();
        // The parent stays alive and adds one more message.
        e.anadir_mensaje_en("user", "y ahora otra cosa", 4).unwrap();
        assert_eq!(
            e.nodos[&hijo].historial, copia,
            "la copia del fork cambió al seguir en el padre"
        );
        assert_eq!(e.nodos[&hijo].historial.len(), 3);
        assert_eq!(e.nodos[&e.cabeza.unwrap()].historial.len(), 4);
    }

    #[test]
    fn tras_un_revert_el_historial_completo_sigue_consultable() {
        // Acceptance criterion 2: the revert does NOT delete.
        let mut e = conversacion();
        let total_antes = e.todos_los_mensajes().len();
        let mensajes_antes = e.todos_los_mensajes();
        let raiz = e.raices()[0];

        e.revertir_a(raiz).expect("revert");

        // The head is the node one went back to...
        assert_eq!(e.cabeza, Some(raiz));
        // ...but NOTHING has been deleted: the complete history is still there.
        let despues = e.todos_los_mensajes();
        assert_eq!(despues.len(), total_antes, "el revert borró mensajes");
        for m in mensajes_antes.iter() {
            assert!(
                despues.contains(m),
                "desapareció el mensaje {}: {}",
                m.seq,
                m.contenido
            );
        }
        // The nodes are all still there.
        assert_eq!(e.nodos.len(), 3);
    }

    #[test]
    fn dos_raices_constituyen_un_bosque() {
        // Acceptance criterion 3: the tree is a forest, not a list.
        let mut e = conversacion();
        assert!(!e.es_bosque(), "una sola cadena no es un bosque");
        let r2 = e.nueva_raiz("user", "otra conversación").unwrap();
        let raices = e.raices();
        assert_eq!(raices.len(), 2);
        assert!(e.es_bosque());
        assert_eq!(e.nodos[&r2].padre, None);
        // Son ramas independientes.
        e.anadir_mensaje_en("assistant", "respuesta aparte", 5)
            .unwrap();
        assert_eq!(e.vista_viva().len(), 2);
        // The other branch was not touched.
        assert_eq!(e.historial_de(raices[0]).len(), 1);
    }

    #[test]
    fn el_revert_por_pasos_lista_los_puntos_de_retorno() {
        let mut e = conversacion();
        let raiz = e.raices()[0];
        e.preparar_revert(raiz).expect("preparar");

        let pasos = pasos_revert(&e, raiz);
        // The head is the 3rd message; the steps are the 2 previous ones + the root.
        assert_eq!(pasos.len(), 2, "pasos: {:?}", pasos);
        // From the closest to the farthest.
        assert_eq!(pasos[0].distancia, 1);
        assert_eq!(pasos[1].distancia, 2);
        assert_eq!(pasos[1].nodo_id, raiz);
        // Con etiqueta.
        assert!(pasos[0].etiqueta.contains("buenas"));
        assert_eq!(pasos[0].indice, 0);
        assert_eq!(pasos[1].indice, 1);
        // And they are pure: the state does not change.
        assert_eq!(e.cabeza, e.nodos.keys().last().copied());
    }

    #[test]
    fn el_revert_por_pasos_ejecuta_el_paso_elegido() {
        let mut e = conversacion();
        let raiz = e.raices()[0];
        e.preparar_revert(raiz).expect("preparar");
        let pasos = pasos_revert(&e, raiz);
        let elegido = pasos[0].nodo_id;

        let nuevo = aplicar_paso(&e, 0).expect("aplicar el paso");

        // The head is at the chosen step (which is now a fork).
        let nuevo_head = nuevo.cabeza.unwrap();
        assert_eq!(nuevo.nodos[&nuevo_head].padre, Some(elegido));
        // The original stays intact: nothing has been deleted.
        assert_eq!(nuevo.nodos.len(), e.nodos.len() + 1);
        for m in e.todos_los_mensajes().iter() {
            assert!(
                nuevo.todos_los_mensajes().contains(m),
                "desapareció el mensaje {}",
                m.seq
            );
        }
        // And the step opens its own epoch (like a fork).
        assert!(nuevo.current_epoch > e.current_epoch);
    }

    #[test]
    fn un_paso_que_no_existe_da_error() {
        let e = conversacion();
        // Sin objetivo preparado.
        let err = aplicar_paso(&e, 0).unwrap_err();
        assert!(err.contains("objetivo"), "error: {}", err);

        let mut e2 = conversacion();
        let raiz = e2.raices()[0];
        e2.preparar_revert(raiz).unwrap();
        let err = aplicar_paso(&e2, 99).unwrap_err();
        assert!(err.contains("no existe"), "error: {}", err);
    }

    #[test]
    fn un_objetivo_que_no_es_ancestro_no_tiene_pasos() {
        let mut e = conversacion();
        let raiz = e.raices()[0];
        e.nueva_raiz("user", "otra rama").unwrap();
        // The root is NOT on the path of the head (which is on the other branch).
        assert!(pasos_revert(&e, raiz).is_empty());
        assert!(e.preparar_revert(raiz).is_err());
    }

    #[test]
    fn el_fork_obligatorio_a_una_epoca_nueva_y_el_padro_no_se_pisa() {
        // Derived from the measured UNIQUE: the copy and the original cannot
        // live in the same epoch.
        let mut e = conversacion();
        let padre = e.cabeza.unwrap();
        let epoch_padre = e.current_epoch;
        e.fork(padre).unwrap();
        assert_eq!(e.current_epoch, epoch_padre + 1);
        assert_eq!(e.mensajes_de_epoch(epoch_padre).len(), 3);
        assert_eq!(e.mensajes_de_epoch(epoch_padre + 1).len(), 3);
        // The messages of the new epoch are copies (same seq, same thing).
        for (a, b) in e
            .mensajes_de_epoch(epoch_padre)
            .iter()
            .zip(e.mensajes_de_epoch(epoch_padre + 1).iter())
        {
            assert_eq!(a.seq, b.seq);
            assert_eq!(a.contenido, b.contenido);
        }
    }

    #[test]
    fn la_secuencia_global_no_se_reinicia() {
        let mut e = conversacion();
        let ultimo = e.vista_viva().last().unwrap().seq;
        e.fork(e.cabeza.unwrap()).unwrap();
        e.anadir_mensaje("user", "tras el fork").unwrap();
        let nuevo = e.vista_viva().last().unwrap().seq;
        assert!(
            nuevo > ultimo,
            "el seq se reinició: {} -> {}",
            ultimo,
            nuevo
        );
        // After a revert it is not reused either.
        e.revertir_a(e.raices()[0]).unwrap();
        e.anadir_mensaje("user", "otra vez").unwrap();
        assert!(e.vista_viva().last().unwrap().seq > nuevo);
    }

    #[test]
    fn guardar_y_cargar_conserva_el_bosque() {
        let conn = bd();
        let mut e = conversacion();
        e.nueva_raiz("user", "otra cadena").unwrap();
        e.anadir_mensaje("assistant", "en la otra cadena").unwrap();
        guardar(&conn, &e).expect("guardar");

        let c = cargar(&conn, "s1").expect("cargar");
        assert_eq!(c.nodos.len(), e.nodos.len());
        assert_eq!(c.raices(), e.raices());
        assert_eq!(c.cabeza, e.cabeza);
        assert_eq!(c.current_epoch, e.current_epoch);
        // The history of each node is rebuilt the same way.
        for (id, nodo) in e.nodos.iter() {
            assert_eq!(
                &c.nodos[id].historial, &nodo.historial,
                "el historial del nodo {} no se reconstruyó bien",
                id
            );
        }
        assert_eq!(c.todos_los_mensajes(), e.todos_los_mensajes());
    }

    #[test]
    fn el_historial_se_persiste_en_messages_y_el_padro_no_se_borra() {
        let conn = bd();
        let mut e = conversacion();
        let padre = e.cabeza.unwrap();
        guardar(&conn, &e).expect("guardar");
        let antes: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE session_id='s1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(antes, 3);

        e.fork(padre).unwrap();
        guardar(&conn, &e).expect("guardar tras el fork");

        // The 3 messages of the parent stay in their epoch...
        let padre_epoch: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE session_id='s1' AND compaction_epoch=0",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(padre_epoch, 3, "el padre perdió sus mensajes");
        // ...and the copy of the fork is in the new epoch.
        let copia: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE session_id='s1' AND compaction_epoch=1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(copia, 3);
        // The measured UNIQUE forbids the same (epoch, seq) twice.
        let dupe = conn.execute(
            "INSERT INTO messages(session_id,sequence_number,role,content,timestamp,compaction_epoch)
             VALUES('s1',1,'user','x',1,0)",
            [],
        );
        assert!(dupe.is_err());
    }

    #[test]
    fn el_bosque_sobrevive_a_un_viaje_de_id_y_vuelta() {
        let conn = bd();
        let mut e = conversacion();
        let padre = e.cabeza.unwrap();
        e.fork(padre).unwrap();
        e.nueva_raiz("user", "tercera cadena").unwrap();
        guardar(&conn, &e).unwrap();
        let c = cargar(&conn, "s1").unwrap();
        assert_eq!(c.raices().len(), 2);
        assert_eq!(c.nodos.len(), e.nodos.len());
        // The copy of the fork is rebuilt with the SAME history (same
        // messages) but in the epoch of the fork.
        let padre_en_carga = c.nodos[&padre].historial.clone();
        let hijo = c
            .nodos
            .values()
            .find(|n| n.padre == Some(padre) && n.es_fork())
            .expect("el nodo del fork");
        assert_eq!(hijo.historial.len(), padre_en_carga.len());
        for (a, b) in hijo.historial.iter().zip(padre_en_carga.iter()) {
            assert_eq!(a.seq, b.seq);
            assert_eq!(a.contenido, b.contenido);
            assert_eq!(a.epoch, hijo.epoch, "la copia no está en la época del fork");
            assert_eq!(b.epoch, padre_en_carga[0].epoch);
        }
        // And the next sequence is still global.
        assert_eq!(c.siguiente_seq, e.siguiente_seq);
    }

    #[test]
    fn un_nodo_inexistente_da_error() {
        let mut e = conversacion();
        assert!(e.fork(999).is_err());
        assert!(e.revertir_a(999).is_err());
        assert!(e.preparar_revert(999).is_err());
    }

    #[test]
    fn revertir_a_un_nodo_no_crea_nodos_ni_borra_ninguno() {
        let mut e = conversacion();
        let antes = e.nodos.len();
        let raiz = e.raices()[0];
        e.revertir_a(raiz).unwrap();
        assert_eq!(e.nodos.len(), antes);
        assert_eq!(e.cabeza, Some(raiz));
        // The live epoch is the one of the node one goes back to.
        assert_eq!(e.current_epoch, e.nodos[&raiz].epoch);
    }

    #[test]
    fn el_historial_de_un_nodo_es_el_camino_desde_la_raiz() {
        let e = conversacion();
        let raiz = e.raices()[0];
        let camino = e.ruta(e.cabeza.unwrap());
        assert_eq!(camino.len(), 3);
        assert_eq!(camino[0], raiz);
        // The sum of the own messages of the path = the history.
        let cuenta: usize = camino
            .iter()
            .map(|id| e.nodos[id].historial.len())
            .collect::<Vec<_>>()
            .last()
            .copied()
            .unwrap_or(0);
        assert_eq!(cuenta, 3);
    }
}
