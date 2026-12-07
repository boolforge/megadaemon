// ! Pattern 6 — **build the context** (here) ≠ **drive the agent** (there).
//!
// ! ## What this module does
//!
//! `construir_contexto(estado, entrada) -> Contexto` **arma el prompt**:
// ! returns the **blocks** that compose it and the **metadata** of those
// ! blocks.  It is **pure**: it does not talk to the model, it does not run tools, it does not
// ! does I/O (neither network nor disk).  Everything you need is already resolved in the
//! `EstadoContexto`; quien habla con el modelo es el "conductor"
//! (`conducir`), que en MegaDaemon todavía no existe como módulo: hoy el
//! prompt se arma dentro del bucle (`agent_loop.rs`).
//!
// ! ## Where does the structure come from (MEASURED)
//!
// ! * **Separation** is measured from the reference product:
//!   `fx/context.rs` (arma el contexto: reglas, skills, memoria, ficheros) y
//!   `fx/driver.rs` (conduce la ejecución) — §2.5 de
//!   `docs/RE_DEVIN_CLI_RUST.md`, y patrón 6 de
//!   `docs/PATRONES_CLI_RUST_DEFINICION.md`.
// ! * The **blocks** of MegaDaemon come from what is put together today in
//!   `rust-core/src/agent_loop.rs` (`build_prompt`, líneas 827-856): sistema,
// !   Supported formats, task, providers and fault memory.
//! * La **vista viva por época** sale de `rust-core/src/compaction_epoch.rs`:
// !   the history that the agent sees is that of the **current** time
//!   (`Historial::vista_viva`), no el historial entero (que no se borra nunca).
//!
// ! ## What is NOT measured (and therefore is said, not hidden)
//!
//! * El bloque **FICHEROS**: la referencia lo tiene (`fx/context.rs` mete
// !   files), but **the MegaDaemon prompt today does not include files**.  He
// !   block exists because the state can bring files already read (here only
// !   are formatted, so that the construction remains pure), but **there is no
// !   no metered prompt that uses it**: its content is a convention of this
//!   módulo.
//! * Las **etiquetas** (`[SISTEMA]`, `[REGLAS]`, ...) **no están medidas**: el
//!   prompt plano de `agent_loop.rs` no lleva etiquetas.  Aquí se ponen para
// !   that each block is identifiable at the prompt and so that the tests
// !   can check the exact prompt.
// ! * The **order** of the blocks is the canonical one for this module (system,
// !   rules, memory, files, time, history, entry); the flat prompt
// !   current sandwiches "Task" between the rules and the providers.
//! * El **presupuesto** de caracteres no está medido: `presupuesto_chars` es
//!   `None` por defecto (sin límite ⇒ no se recorta nada).  El umbral por
//!   modelo vive en `model_catalog::umbral_compactacion` y lo pasa el
// !   caller, who is the one who knows what model is going to be used.
//!
// ! ## Clipping contract (nothing is silently deleted)
//!
// ! If the context does not fit in the budget, the cut is **noted**: what
// ! block has been touched, how many units have been removed and **how many
// ! characters have been saved** (measured: original length - final length).  He
// ! Savings are counted in **characters** (Unicode scalars, such as
//! `compaction_epoch::Mensaje::chars`), nunca en tokens inventados.

// ---------------------------------------------------------------------------
// Lints de este módulo (directiva del jefe: `unsafe` al MÍNIMO, calidad al MÁXIMO)
// ---------------------------------------------------------------------------
// `forbid(unsafe_code)`: este módulo es **100 % seguro por construcción** —
// It arms text in memory, it does not touch the system (neither files, nor sockets, nor
// `libc`), y su única dependencia es `compaction_epoch`, que también es puro.
// Es `forbid` y no `deny` a propósito: así ni una línea de `unsafe` puede
// enter here without breaking the compilation.
// `warn(missing_docs)`: todo lo público está documentado; si mañana se añade
// something undocumented, the compiler warns.
// `deny(clippy::unwrap_used)` / `deny(clippy::expect_used)` /
// `deny(clippy::panic)`: en **producción** ni un `unwrap()`, ni un `expect()`,
// ni un `panic!` — la construcción no puede fallar: `MetaContexto` y
// `RecorteContexto` son **datos**, y el recorte se describe, no se propaga.
// Los tests sí los pueden usar (para afirmar), y lo dicen con un `allow`
// explícito.
#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![deny(clippy::unwrap_used)]
#![deny(clippy::expect_used)]
#![deny(clippy::panic)]

use crate::compaction_epoch::Historial;
use std::collections::BTreeMap;

// /The class of a prompt block.
///
// / The order of the enumeration is the **canonical order** of the blocks in the
// /prompt (and the order in which the metadata is traversed).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ClaseBloque {
    // / Who is the agent and what does he have to do.
    Sistema,
    // / Supported formats and routing rules (including line of
    // / available suppliers).
    Reglas,
    // / What has already failed: the agent should not repeat it.
    Memoria,
    // / The files that the agent can see (content already read by the agent
    /// llamador).
    Ficheros,
    // / The living era of compaction.
    Epoca,
    // / The history of the current era (the living view).
    Historial,
    // / User input: the question that needs to be answered.
    Entrada,
}

impl ClaseBloque {
    // / The label that opens the block within the prompt.
    pub fn etiqueta(&self) -> &'static str {
        match self {
            ClaseBloque::Sistema => "[SISTEMA]",
            ClaseBloque::Reglas => "[REGLAS]",
            ClaseBloque::Memoria => "[MEMORIA]",
            ClaseBloque::Ficheros => "[FICHEROS]",
            ClaseBloque::Epoca => "[EPOCA]",
            ClaseBloque::Historial => "[HISTORIAL]",
            ClaseBloque::Entrada => "[ENTRADA]",
        }
    }
}

// / A file that the agent can see at the prompt.
///
// / The **content is already read**: the construction of the context is pure and not
// / can play the record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FicheroContexto {
    // / Name or path (informational: the content is already here).
    pub nombre: String,
    // / The content of the file, already read by the caller.
    pub contenido: String,
}

// / A provider that the agent can use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProveedorContexto {
    // / Provider identifier.
    pub id: String,
    // / If it is the **local** provider (the last resort).
    pub local: bool,
}

// / User input: what needs to be answered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entrada {
    // /The user's text (the "task" of the loop).
    pub texto: String,
}

impl Entrada {
    // / New entry from a text.
    pub fn nueva(texto: impl Into<String>) -> Self {
        Entrada {
            texto: texto.into(),
        }
    }
}

impl From<&str> for Entrada {
    fn from(s: &str) -> Self {
        Entrada::nueva(s)
    }
}

// / Everything the context needs, **already resolved**.
///
// / The caller is responsible for reading what is needed (files, memory
/// fallos, historial) y de traerlo aquí **ya en memoria**: `construir_contexto`
// / doesn't read anything from anywhere.
#[derive(Clone, Debug)]
pub struct EstadoContexto {
    // / The base instruction of the agent (system).
    pub sistema: String,
    // / The rules: one per line, in the order in which they must be fulfilled.
    pub reglas: Vec<String>,
    // / Memory: what has already failed, one line per entry.
    pub memoria: Vec<String>,
    // / The files that the agent can see.
    pub ficheros: Vec<FicheroContexto>,
    // / The history with eras: this is where the live view comes from.
    pub historial: Historial,
    // / The available providers (rendered as another rule).
    pub proveedores: Vec<ProveedorContexto>,
    /// El presupuesto de caracteres del prompt.  `None` = sin límite: **no
    // / nothing is cut** (a number is not invented).
    pub presupuesto_chars: Option<usize>,
}

impl Default for EstadoContexto {
    fn default() -> Self {
        Self::nuevo()
    }
}

impl EstadoContexto {
    // / Empty state: no system, no rules, no memory, no files and with
    // / the history at epoch 0.
    pub fn nuevo() -> Self {
        EstadoContexto {
            sistema: String::new(),
            reglas: Vec::new(),
            memoria: Vec::new(),
            ficheros: Vec::new(),
            historial: Historial::nuevo("sesion"),
            proveedores: Vec::new(),
            presupuesto_chars: None,
        }
    }

    // / Sets the character budget of the prompt.
    pub fn con_presupuesto(mut self, presupuesto: Option<usize>) -> Self {
        self.presupuesto_chars = presupuesto;
        self
    }
}

// / A prompt block: its class and its final text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BloqueContexto {
    // / What class is the block.
    pub clase: ClaseBloque,
    // / The text of the block, as it goes to the prompt (includes its label).
    pub texto: String,
}

// / What has been cut out of a block, and why.
///
// / Savings are measured in **characters**: original block length - length
// /end.  If the entire block disappeared, the saving is its full length.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecorteContexto {
    // / The affected block.
    pub clase: ClaseBloque,
    // / Characters saved (measured, not estimated).
    pub chars_ahorrados: usize,
    // / How many units (lines of content) have been removed.
    pub unidades_eliminadas: usize,
    // / If the entire block has disappeared from the prompt.
    pub bloque_eliminado: bool,
    // / Why it has been cut (legible text: the budget and what was left over).
    pub motivo: String,
}

// / Context metadata: what is measured **at no cost** (without network, without
// / disk, no model).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetaContexto {
    // / Number of prompt blocks.
    pub bloques: usize,
    // / Characters from all blocks together (without separators).
    pub chars_totales: usize,
    // / Characters per block class.
    pub chars_por_clase: BTreeMap<ClaseBloque, usize>,
    /// El presupuesto que se aplicó (`None` = sin presupuesto).
    pub presupuesto_chars: Option<usize>,
    // / If the context **fits** in the budget (after the cut).
    pub cabe: bool,
    // / If something had to be cut.
    pub recortado: bool,
    // / What has been cut, block by block (empty if not necessary).
    pub recortes: Vec<RecorteContexto>,
    // / The living era of compaction.
    pub epoch: u32,
    // / Live view messages that had history.
    pub mensajes_vista_viva: usize,
    // / Live view messages that have fit into the history block.
    pub mensajes_visibles: usize,
    // / Characters that the context had **before** trimming (the reference
    // / to measure how much has been saved).
    pub total_inicial_chars: usize,
}

// / The constructed context: the prompt blocks and their metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contexto {
    // / The blocks, in canonical order.
    pub bloques: Vec<BloqueContexto>,
    // /The metadata of those blocks.
    pub metadatos: MetaContexto,
}

impl Contexto {
    // / Assemble the final prompt: the blocks joined by a blank line.
    ///
    // / **Deterministic**: same context ⇒ same prompt, byte by byte.  There is no
    // / timestamps, tick numbers or randomness in the prompt.
    pub fn to_prompt(&self) -> String {
        let partes: Vec<&str> = self.bloques.iter().map(|b| b.texto.as_str()).collect();
        partes.join("\n\n")
    }

    // / The block of a class (if present).
    pub fn bloque(&self, clase: ClaseBloque) -> Option<&BloqueContexto> {
        self.bloques.iter().find(|b| b.clase == clase)
    }

    // /The text of a block (if present).
    pub fn texto_de(&self, clase: ClaseBloque) -> Option<&str> {
        self.bloque(clase).map(|b| b.texto.as_str())
    }
}

// / Build the context: **pure**.
///
// / Does not call the model, does not run tools, and does not do I/O.  Return the
// /prompt blocks and their metadata.  If the context does not fit
// / budget, it is cut and **it is said what has been cut and how much has been
// /saved** (in characters).
pub fn construir_contexto(estado: &EstadoContexto, entrada: &Entrada) -> Contexto {
    let mut internos = bloques_internos(estado, entrada);
    let total_inicial = chars_totales(&internos);
    let recortes = match estado.presupuesto_chars {
        None => Vec::new(),
        Some(p) => recortar(&mut internos, p, total_inicial),
    };

    let bloques: Vec<BloqueContexto> = internos
        .iter()
        .map(|b| BloqueContexto {
            clase: b.clase,
            texto: b.texto(),
        })
        .collect();

    let mensajes_visibles = internos
        .iter()
        .find(|b| b.clase == ClaseBloque::Historial)
        .map(|b| b.unidades.len())
        .unwrap_or(0);

    let metadatos = metadatos(&bloques, estado, recortes, total_inicial, mensajes_visibles);
    Contexto { bloques, metadatos }
}

// =============================================================================
// INTERNAL
// =============================================================================

// / A block under construction: the label + its units (lines of
// / content).  The clipping works on the units, not on the text.
struct BloqueInterno {
    clase: ClaseBloque,
    unidades: Vec<String>,
}

impl BloqueInterno {
    fn nuevo(clase: ClaseBloque, unidades: Vec<String>) -> Self {
        BloqueInterno { clase, unidades }
    }

    // /The final text of the block (label + units).
    fn texto(&self) -> String {
        if self.unidades.is_empty() {
            return self.clase.etiqueta().to_string();
        }
        let mut s = String::with_capacity(self.clase.etiqueta().len() + 16);
        s.push_str(self.clase.etiqueta());
        s.push('\n');
        s.push_str(&self.unidades.join("\n"));
        s
    }

    // / Block characters (Unicode scalars).
    fn chars(&self) -> usize {
        self.texto().chars().count()
    }
}

// / The blocks in canonical order.  A block **without content does not appear**
// / (there are no empty blocks in the prompt).
fn bloques_internos(estado: &EstadoContexto, entrada: &Entrada) -> Vec<BloqueInterno> {
    let mut v: Vec<BloqueInterno> = Vec::new();

    // 1) System.
    let sistema = if estado.sistema.is_empty() {
        Vec::new()
    } else {
        vec![estado.sistema.clone()]
    };
    v.push(BloqueInterno::nuevo(ClaseBloque::Sistema, sistema));

    // 2) Rules.  The supplier line is one more rule: it says who can
    // call the agent (and what is the last resort).
    let mut reglas = estado.reglas.clone();
    if !estado.proveedores.is_empty() {
        reglas.push(linea_proveedores(&estado.proveedores));
    }
    v.push(BloqueInterno::nuevo(ClaseBloque::Reglas, reglas));

    // 3) Memory (what has already failed).
    v.push(BloqueInterno::nuevo(
        ClaseBloque::Memoria,
        estado.memoria.clone(),
    ));

    // 4) Files (content already read by the caller).
    let ficheros: Vec<String> = estado
        .ficheros
        .iter()
        .map(|f| format!("--- {} ---\n{}", f.nombre, f.contenido))
        .collect();
    v.push(BloqueInterno::nuevo(ClaseBloque::Ficheros, ficheros));

    // 5) Living era.  Only if there is history: without messages there is no era that
    // announce, and the prompt does not have decorative blocks.
    if !estado.historial.historial_completo().is_empty() {
        v.push(BloqueInterno::nuevo(
            ClaseBloque::Epoca,
            vec![linea_epoca(estado)],
        ));
    }

    // 6) History: **live view only** (the current era).  The history
    // The entire thing is not deleted (it is still in place), but it is not shown here.
    let historial: Vec<String> = estado
        .historial
        .vista_viva()
        .iter()
        .map(|m| format!("{}: {}", m.rol, m.contenido))
        .collect();
    v.push(BloqueInterno::nuevo(ClaseBloque::Historial, historial));

    // 7) User input: comes last (it is what needs to be answered).
    let ent = if entrada.texto.is_empty() {
        Vec::new()
    } else {
        vec![entrada.texto.clone()]
    };
    v.push(BloqueInterno::nuevo(ClaseBloque::Entrada, ent));

    v.retain(|b| !b.unidades.is_empty());
    v
}

// / The supplier line: the ids, and the location marked as a last resort.
fn linea_proveedores(proveedores: &[ProveedorContexto]) -> String {
    let lista: Vec<String> = proveedores
        .iter()
        .map(|p| {
            if p.local {
                format!("{} (local, ultimo recurso)", p.id)
            } else {
                p.id.clone()
            }
        })
        .collect();
    format!("Proveedores disponibles: {}", lista.join(", "))
}

// / The era line: what era is alive and how much history is seen.
fn linea_epoca(estado: &EstadoContexto) -> String {
    let h = &estado.historial;
    let epochs: Vec<String> = h.epochs().iter().map(|e| e.to_string()).collect();
    format!(
        "Epoch viva: {} | Vista viva: {} mensajes | Historial completo: {} mensajes | Epochs: {}",
        h.current_epoch,
        h.vista_viva().len(),
        h.historial_completo().len(),
        epochs.join(",")
    )
}

// / Characters of all blocks.
fn chars_totales(bloques: &[BloqueInterno]) -> usize {
    bloques.iter().map(|b| b.chars()).sum()
}

// / Trim order: **the first is the one that is trimmed first**.
///
/// `Sistema`, `Epoca` y `Entrada` no se recortan nunca: son la identidad del
// /agent, the state of the compaction and the question; without them there is no
// /prompt whatever.
const ORDEN_RECORTE: [ClaseBloque; 4] = [
    ClaseBloque::Historial,
    ClaseBloque::Ficheros,
    ClaseBloque::Memoria,
    ClaseBloque::Reglas,
];

// / Cut out the blocks until the total fits in the budget.
///
/// Política (documentada, determinista):
///
/// 1. Se recorta por **bloque**, en el orden de `ORDEN_RECORTE`.
// / 2. Within a block, units are removed **by seniority**, starting
// / for the second: the first (the summary of the time) is preserved
// / as long as the block survives, and what is preserved at the end are the
// / **most recent** units.
// / 3. If two units still do not fit, the first one is removed; yes with one
// / also, the block **disappears in its entirety** (and is noted).
///
// / What is removed **is noted**: block, removed units and characters
/// ahorrados (medidos).
fn recortar(
    bloques: &mut Vec<BloqueInterno>,
    presupuesto: usize,
    total_inicial: usize,
) -> Vec<RecorteContexto> {
    let mut recortes: Vec<RecorteContexto> = Vec::new();
    if total_inicial <= presupuesto {
        return recortes;
    }

    // Original length of each class, to measure the exact savings.
    let mut original: BTreeMap<ClaseBloque, usize> = BTreeMap::new();
    for b in bloques.iter() {
        *original.entry(b.clase).or_insert(0usize) += b.chars();
    }

    for clase in ORDEN_RECORTE {
        let mut unidades_eliminadas = 0usize;
        let mut bloque_eliminado = false;
        loop {
            if chars_totales(bloques) <= presupuesto {
                break;
            }
            let Some(i) = bloques.iter().position(|b| b.clase == clase) else {
                break;
            };
            if bloques[i].unidades.is_empty() {
                break;
            }
            // The first unit (summary of the period) is preserved while the
            // block survives; those in the middle fall by seniority.
            // MEASURED (2026-12-04): the number of units that a block
            // keeps before it starts losing them was a constant (3).  now
            // the knob `modelos.contexto_unidades_minimas` decides it.
            let minimo = crate::effective_config::u64_de("modelos.contexto_unidades_minimas", 3)
                .max(1) as usize;
            let idx = if bloques[i].unidades.len() >= minimo {
                1
            } else {
                0
            };
            bloques[i].unidades.remove(idx);
            unidades_eliminadas += 1;
            if bloques[i].unidades.is_empty() {
                bloques.remove(i);
                bloque_eliminado = true;
                break;
            }
        }
        if unidades_eliminadas > 0 {
            let final_chars: usize = bloques
                .iter()
                .filter(|b| b.clase == clase)
                .map(|b| b.chars())
                .sum();
            let orig = *original.get(&clase).unwrap_or(&0usize);
            let mut motivo = format!(
                "el contexto ({} chars) no cabia en el presupuesto ({} chars)",
                total_inicial, presupuesto
            );
            if bloque_eliminado {
                motivo.push_str("; el bloque se ha eliminado del prompt");
            }
            recortes.push(RecorteContexto {
                clase,
                chars_ahorrados: orig.saturating_sub(final_chars),
                unidades_eliminadas,
                bloque_eliminado,
                motivo,
            });
        }
    }
    recortes
}

// /Calculates context metadata.
fn metadatos(
    bloques: &[BloqueContexto],
    estado: &EstadoContexto,
    recortes: Vec<RecorteContexto>,
    total_inicial: usize,
    mensajes_visibles: usize,
) -> MetaContexto {
    let mut chars_por_clase: BTreeMap<ClaseBloque, usize> = BTreeMap::new();
    let mut chars_totales = 0usize;
    for b in bloques {
        let c = b.texto.chars().count();
        chars_totales += c;
        *chars_por_clase.entry(b.clase).or_insert(0usize) += c;
    }
    let presupuesto = estado.presupuesto_chars;
    let cabe = match presupuesto {
        None => true,
        Some(p) => chars_totales <= p,
    };
    MetaContexto {
        bloques: bloques.len(),
        chars_totales,
        chars_por_clase,
        presupuesto_chars: presupuesto,
        cabe,
        recortado: !recortes.is_empty(),
        recortes,
        epoch: estado.historial.current_epoch,
        mensajes_vista_viva: estado.historial.vista_viva().len(),
        mensajes_visibles,
        total_inicial_chars: total_inicial,
    }
}

// =============================================================================
// TESTS
// =============================================================================

# [cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "los tests affirms: para comprobar hacen falta unwrap y panic"
)]
mod tests {
    use super::*;

    /// Estado de ejemplo: reproduce las piezas que hoy arma `agent_loop.rs`.
    fn estado_demo() -> EstadoContexto {
        let mut historial = Historial::nuevo("s1");
        historial.anadir("user", "hola");
        historial.anadir("assistant", "buenas");

        let mut e = EstadoContexto::nuevo();
        e.sistema = "Eres el meta-agente de MegaDaemon. Responde SOLO con una accion.".to_string();
        e.reglas = vec![
            "Formatos admitidos:".to_string(),
            "  {\"action\":\"tool\",\"name\":\"<tool>\",\"args\":{...}}".to_string(),
        ];
        e.memoria = vec!["decision -> timeout (tick 3)".to_string()];
        e.proveedores = vec![
            ProveedorContexto {
                id: "cloud".to_string(),
                local: false,
            },
            ProveedorContexto {
                id: "seere".to_string(),
                local: true,
            },
        ];
        e.historial = historial;
        e
    }

    fn entrada_demo() -> Entrada {
        Entrada::nueva("Tarea: instalar el launcher")
    }

    // / A state with enough history (to test the cut).
    fn estado_con_historial_largo() -> EstadoContexto {
        let mut e = estado_demo();
        e.memoria = vec![
            "decision -> timeout (tick 3)".to_string(),
            "tool leer -> permiso denegado (tick 4)".to_string(),
        ];
        e.ficheros = vec![FicheroContexto {
            nombre: "notas.txt".to_string(),
            contenido: "contenido del fichero".to_string(),
        }];
        let mut historial = Historial::nuevo("s1");
        historial.anadir("user", "primera pregunta del usuario");
        historial.anadir("assistant", "primera respuesta del asistente");
        historial.anadir("user", "segunda pregunta del usuario");
        historial.anadir("assistant", "segunda respuesta del asistente");
        e.historial = historial;
        e
    }

    // -------------------------------------------------------------------------
    // Acceptance Criterion 1: The exact prompt is stable.
    // -------------------------------------------------------------------------

    # [test]
    fn el_prompt_exacto_es_estable_byte_a_byte() {
        let e = estado_demo();
        let entrada = entrada_demo();
        let c1 = construir_contexto(&e, &entrada);
        let c2 = construir_contexto(&e, &entrada);
        // Mismo estado => mismo prompt, byte a byte.
        assert_eq!(c1.to_prompt(), c2.to_prompt());
        // And the prompt is EXACT (compared by hand, without timestamps).
        let esperado = r#"[SISTEMA]
Eres el meta-agente de MegaDaemon. Responde SOLO con una accion.

[REGLAS]
Formatos admitidos:
  {"action":"tool","name":"<tool>","args":{...}}
Proveedores disponibles: cloud, seere (local, ultimo recurso)

[MEMORIA]
decision -> timeout (tick 3)

[EPOCA]
Epoch viva: 0 | Vista viva: 2 mensajes | Historial completo: 2 mensajes | Epochs: 0

[HISTORIAL]
user: hola
assistant: buenas

[ENTRADA]
Tarea: instalar el launcher"#;
        assert_eq!(c1.to_prompt(), esperado);
    }

    # [test]
    fn el_prompt_no_cambia_entre_dos_construcciones_del_mismo_estado() {
        let e = estado_con_historial_largo().con_presupuesto(Some(400));
        let c1 = construir_contexto(&e, &entrada_demo());
        let c2 = construir_contexto(&e, &entrada_demo());
        assert_eq!(c1.to_prompt().as_bytes(), c2.to_prompt().as_bytes());
        assert_eq!(c1.metadatos, c2.metadatos);
    }

    // -------------------------------------------------------------------------
    // Acceptance Criterion 2: The model and tools are not called.
    // -------------------------------------------------------------------------

    # [test]
    fn la_construccion_no_llama_al_modelo_ni_a_las_tools() {
        // Look at the CODE of the file (comments are removed before:
        // If not, the module documentation itself would give false positives).
        let codigo = sin_comentarios(include_str!("context.rs"));
        // The prohibited words are built in runtime so that this test
        // do not have them written in the file (otherwise, grep would be found
        // in addition).
        let prohibidas: Vec<String> = vec![
            ["provider", "s::"].concat(),
            ["execute_", "chat"].concat(),
            ["execute_", "tool"].concat(),
            ["run_", "tool"].concat(),
        ];
        for palabra in &prohibidas {
            assert!(
                !codigo.contains(palabra.as_str()),
                "el modulo de contexto referencia '{}'",
                palabra
            );
        }
    }

    # [test]
    fn el_prompt_no_depende_del_reloj_ni_del_azar() {
        let codigo = sin_comentarios(include_str!("context.rs"));
        let prohibidas: Vec<String> = vec![
            ["Instant", "::now"].concat(),
            ["SystemTime", "::now"].concat(),
            ["rand", "::"].concat(),
        ];
        for palabra in &prohibidas {
            assert!(
                !codigo.contains(palabra.as_str()),
                "el modulo de contexto usa '{}' (el prompt debe ser determinista)",
                palabra
            );
        }
    }

    // -------------------------------------------------------------------------
    // The budget: with ease it is not cut; With little, it is cut and said.
    // -------------------------------------------------------------------------

    # [test]
    fn con_presupuesto_amplio_no_se_recorta() {
        let e = estado_con_historial_largo().con_presupuesto(Some(100_000));
        let ctx = construir_contexto(&e, &entrada_demo());
        assert!(ctx.metadatos.cabe);
        assert!(!ctx.metadatos.recortado);
        assert!(ctx.metadatos.recortes.is_empty());
        assert_eq!(
            ctx.metadatos.chars_totales,
            ctx.metadatos.total_inicial_chars
        );
    }

    # [test]
    fn sin_presupuesto_no_se_recorta_nunca() {
        let e = estado_con_historial_largo();
        let ctx = construir_contexto(&e, &entrada_demo());
        assert!(ctx.metadatos.cabe);
        assert!(!ctx.metadatos.recortado);
        assert_eq!(ctx.metadatos.presupuesto_chars, None);
    }

    # [test]
    fn con_presupuesto_corto_se_recorta_y_se_dice_que_bloque_y_cuantos_chars() {
        let e = estado_con_historial_largo();
        let sin_recorte = construir_contexto(&e, &entrada_demo());
        let hist_chars = sin_recorte.metadatos.chars_por_clase[&ClaseBloque::Historial];
        // Budget: everything but the history, plus 10 chars of cushion.
        let presupuesto = sin_recorte.metadatos.chars_totales - hist_chars + 10;
        let e2 = e.clone().con_presupuesto(Some(presupuesto));
        let ctx = construir_contexto(&e2, &entrada_demo());

        assert!(ctx.metadatos.recortado);
        assert!(!ctx.metadatos.recortes.is_empty());
        let r = ctx.metadatos.recortes[0].clone();
        // It says WHAT block.
        assert_eq!(r.clase, ClaseBloque::Historial);
        // It tells you HOW MANY chars have been saved (measured, not estimated).
        assert!(r.chars_ahorrados > 0);
        assert!(r.unidades_eliminadas > 0);
        // And it is said WHY.
        assert!(r.motivo.contains("presupuesto"));
        // The result fits.
        assert!(ctx.metadatos.cabe);
        assert!(ctx.metadatos.chars_totales <= presupuesto);
        // And the record has really been cut.
        assert!(ctx.metadatos.mensajes_visibles < ctx.metadatos.mensajes_vista_viva);
    }

    # [test]
    fn el_ahorro_se_mide_en_caracteres_y_suma_exacto() {
        let e = estado_con_historial_largo();
        let sin_recorte = construir_contexto(&e, &entrada_demo());
        let presupuesto = sin_recorte.metadatos.chars_totales / 2;
        let e2 = e.clone().con_presupuesto(Some(presupuesto));
        let ctx = construir_contexto(&e2, &entrada_demo());

        let ahorro: usize = ctx
            .metadatos
            .recortes
            .iter()
            .map(|r| r.chars_ahorrados)
            .sum();
        assert_eq!(
            ahorro,
            ctx.metadatos.total_inicial_chars - ctx.metadatos.chars_totales
        );
        // And the savings per block is the original length minus the end.
        for r in &ctx.metadatos.recortes {
            let final_chars = ctx
                .bloques
                .iter()
                .filter(|b| b.clase == r.clase)
                .map(|b| b.texto.chars().count())
                .sum::<usize>();
            let original = sin_recorte
                .bloques
                .iter()
                .filter(|b| b.clase == r.clase)
                .map(|b| b.texto.chars().count())
                .sum::<usize>();
            assert_eq!(r.chars_ahorrados, original - final_chars);
        }
    }

    // -------------------------------------------------------------------------
    // History by era: just the living view.
    // -------------------------------------------------------------------------

    # [test]
    fn la_historia_usa_la_vista_viva_de_la_epoca_actual() {
        let mut historial = Historial::nuevo("s1");
        historial.anadir("user", "pregunta vieja");
        historial.anadir("assistant", "respuesta vieja");
        historial.compactar("resumen de la conversacion", 10);
        historial.anadir("user", "pregunta de la epoca nueva");

        let mut e = estado_demo();
        e.historial = historial;
        let ctx = construir_contexto(&e, &entrada_demo());

        // The living era is the new one (the 1st).
        assert_eq!(ctx.metadatos.epoch, 1);
        let bloque = ctx.texto_de(ClaseBloque::Historial).unwrap();
        // The living view: the summary + what was said in the current era.
        assert!(bloque.contains("resumen de la conversacion"));
        assert!(bloque.contains("pregunta de la epoca nueva"));
        // The old era thing is NOT in the prompt.
        assert!(!bloque.contains("pregunta vieja"));
        assert!(!bloque.contains("respuesta vieja"));
        // But the ENTIRE history is still intact (compact does not delete).
        assert_eq!(e.historial.historial_completo().len(), 4);
    }

    // -------------------------------------------------------------------------
    // User input goes in your block.
    // -------------------------------------------------------------------------

    # [test]
    fn la_entrada_del_usuario_va_en_su_bloque_y_es_el_ultimo() {
        let ctx = construir_contexto(&estado_demo(), &entrada_demo());
        let entrada = ctx.bloque(ClaseBloque::Entrada).expect("bloque de entrada");
        assert!(entrada.texto.contains("Tarea: instalar el launcher"));
        // And it is the last block of the prompt (it is what you have to answer).
        assert_eq!(ctx.bloques.last().unwrap().clase, ClaseBloque::Entrada);
        // The input has not been sneaked into other blocks.
        assert!(!ctx
            .texto_de(ClaseBloque::Sistema)
            .unwrap()
            .contains("instalar el launcher"));
    }

    // -------------------------------------------------------------------------
    // The metadata is consistent with the blocks.
    // -------------------------------------------------------------------------

    # [test]
    fn los_metadatos_coinciden_con_los_textos_de_los_bloques() {
        let e = estado_con_historial_largo().con_presupuesto(Some(600));
        let ctx = construir_contexto(&e, &entrada_demo());
        let mut suma = 0usize;
        for b in &ctx.bloques {
            let c = b.texto.chars().count();
            suma += c;
            assert_eq!(
                ctx.metadatos.chars_por_clase[&b.clase], c,
                "los chars por clase no cuadran para {:?}",
                b.clase
            );
        }
        assert_eq!(ctx.metadatos.chars_totales, suma);
        assert_eq!(ctx.metadatos.bloques, ctx.bloques.len());
        // The chars of the prompt with separators are those of the content + 2 for
        // separation between blocks.
        assert_eq!(
            ctx.to_prompt().chars().count(),
            ctx.metadatos.chars_totales + 2 * (ctx.bloques.len().saturating_sub(1))
        );
    }

    # [test]
    fn un_bloque_sin_contenido_no_aparece_en_el_prompt() {
        let mut e = estado_demo();
        e.memoria.clear();
        e.ficheros.clear();
        let ctx = construir_contexto(&e, &entrada_demo());
        assert!(ctx.bloque(ClaseBloque::Memoria).is_none());
        assert!(ctx.bloque(ClaseBloque::Ficheros).is_none());
        assert!(!ctx.to_prompt().contains("[MEMORIA]"));
        assert!(!ctx.to_prompt().contains("[FICHEROS]"));
        // They don't invent metadata either.
        assert!(!ctx
            .metadatos
            .chars_por_clase
            .contains_key(&ClaseBloque::Memoria));
    }

    # [test]
    fn los_bloques_cumplen_el_orden_canonico() {
        let ctx = construir_contexto(&estado_con_historial_largo(), &entrada_demo());
        let orden: Vec<ClaseBloque> = ctx.bloques.iter().map(|b| b.clase).collect();
        assert_eq!(
            orden,
            vec![
                ClaseBloque::Sistema,
                ClaseBloque::Reglas,
                ClaseBloque::Memoria,
                ClaseBloque::Ficheros,
                ClaseBloque::Epoca,
                ClaseBloque::Historial,
                ClaseBloque::Entrada,
            ]
        );
    }

    # [test]
    fn el_bloque_de_ficheros_muestra_el_contenido_que_le_pasan() {
        let e = estado_con_historial_largo();
        let ctx = construir_contexto(&e, &entrada_demo());
        let bloque = ctx.texto_de(ClaseBloque::Ficheros).unwrap();
        assert!(bloque.contains("notas.txt"));
        assert!(bloque.contains("contenido del fichero"));
    }

    # [test]
    fn un_estado_vacio_solo_tiene_la_entrada() {
        // Without a system, rules, memory or files there are no blocks to teach;
        // and without history there is no season to announce either (MEASURED 2026-11-28:
        // the [EPOCA] block with 0 messages was noise at the prompt).
        let ctx = construir_contexto(&EstadoContexto::nuevo(), &entrada_demo());
        assert_eq!(ctx.bloques.len(), 1);
        assert_eq!(ctx.bloques[0].clase, ClaseBloque::Entrada);
        assert_eq!(
            ctx.metadatos.chars_totales,
            ctx.bloques[0].texto.chars().count()
        );
    }

    /// El módulo **no tiene ni una línea de `unsafe`** (directiva del jefe:
    /// `unsafe` al mínimo, y aquí el mínimo es cero).
    ///
    // / It is checked on the **code** of the file (comments are removed
    // / before: if not, the documentation itself would give false positives).  The
    // / needles are built in runtime so that this test does not have to be written
    // / what you are looking for.
    # [test]
    fn el_modulo_no_tiene_unsafe() {
        let codigo = sin_comentarios(include_str!("context.rs"));
        let needles: Vec<String> = vec![
            ["unsafe", " {"].concat(),
            ["unsafe", " fn"].concat(),
            ["unsafe", " impl"].concat(),
            ["unsafe", " trait"].concat(),
            ["unsafe", " extern"].concat(),
        ];
        for needle in &needles {
            assert!(
                !codigo.contains(needle.as_str()),
                "el modulo de contexto tiene '{}' (debe ser 100 % seguro)",
                needle
            );
        }
        // Y la garantía está puesta: sin `forbid` esto es sólo una costumbre.
        let garantia = ["forbid(unsafe_", "code)]"].concat();
        assert!(
            codigo.contains(garantia.as_str()),
            "el modulo debe declarar el linter de prohibicion de unsafe"
        );
    }

    /// En **producción** ni un `unwrap()`, ni un `expect()`, ni un `panic!`:
    // / the construction of the context cannot fail (the cuts are
    /// *describen* en `MetaContexto`, no se propagan como errores).
    # [test]
    fn la_produccion_no_tiene_unwrap_ni_panic() {
        let fuente = include_str!("context.rs");
        // The production part is everything before the testing module.
        let produccion = match fuente.find("#[cfg(test)]") {
            Some(i) => &fuente[..i],
            None => fuente,
        };
        let codigo = sin_comentarios(produccion);
        let needles: Vec<String> = vec![
            [".", "unwrap()"].concat(),
            [".", "expect("].concat(),
            ["panic", "!"].concat(),
        ];
        for needle in &needles {
            assert!(
                !codigo.contains(needle.as_str()),
                "la produccion del modulo usa '{}' (los errores son tipados)",
                needle
            );
        }
    }

    /// Quita los comentarios del código fuente (`//` y `/* */`), respetando
    // / text strings and character literals.
    ///
    // / It is used to check the **code** and not its documentation.  Limitation
    /// conocida: las cadenas crudas (`r#"..."#`) con comillas dentro no se
    // / treat as raw strings (this module does not use them).
    fn sin_comentarios(src: &str) -> String {
        let c: Vec<char> = src.chars().collect();
        let mut out = String::with_capacity(src.len());
        let mut i = 0usize;
        while i < c.len() {
            let ch = c[i];
            // Line comment.
            if ch == '/' && i + 1 < c.len() && c[i + 1] == '/' {
                i += 2;
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            // Block comment (nested).
            if ch == '/' && i + 1 < c.len() && c[i + 1] == '*' {
                let mut nivel = 1usize;
                i += 2;
                while i < c.len() && nivel > 0 {
                    if c[i] == '/' && i + 1 < c.len() && c[i + 1] == '*' {
                        nivel += 1;
                        i += 2;
                        continue;
                    }
                    if c[i] == '*' && i + 1 < c.len() && c[i + 1] == '/' {
                        nivel -= 1;
                        i += 2;
                        continue;
                    }
                    if c[i] == '\n' {
                        out.push('\n');
                    }
                    i += 1;
                }
                continue;
            }
            // Text string or character literal: Integers are copied.
            if ch == '"' || ch == '\'' {
                let delim = ch;
                out.push(ch);
                i += 1;
                while i < c.len() {
                    let d = c[i];
                    out.push(d);
                    i += 1;
                    if d == '\\' && i < c.len() {
                        out.push(c[i]);
                        i += 1;
                        continue;
                    }
                    if d == delim {
                        break;
                    }
                }
                continue;
            }
            out.push(ch);
            i += 1;
        }
        out
    }
}
