// ! Plan revision gate: the human decision about a plan and the
// ! record of the revisions they expect.
//!
// ! THE IDEA (what is transplanted): when an agent asks to leave the mode
// ! plan, the daemon can **hold** the request for a person to
// ! Look. The retention has to be honest in its three possible outputs:
//!
// ! - **approve**: the plan is allowed.
// ! - **return**: it is denied with a criticism, which is what the agent
// !   review to correct the plan.
// ! - **without decision**: the daemon steps aside and lets the daemon's own question
// !   client takes care of it.
//!
// ! The third exit is the important one: **the door can delay a plan,
// ! but you can never silently approve or block it**. All failure
// ! (timeout, hook canceled, malformed request) downgrades to "without
// ! decision".
//!
//! ORIGEN (campaña de ingenieria inversa, tanda 2): `rdmontgomery/eigenform`,
//! `crates/daemon/src/plan_gate.rs`.
//! DESTINO: `crates/gates/src/plan_gate.rs` (pieza nueva propia; este modulo
// ! DOES NOT edit any shared module).
//!
//! ADAPTACIONES: el upstream usa `tokio` (canales `oneshot`), `axum`,
//! `serde_json` y `chrono`. Aqui la pieza se trasplanta **sin dependencias**
//! (el crate `megadaemon-gates` no tiene ninguna a proposito): las
// ! decisions are represented with their own types, the body of the response is
// ! builds by hand and timestamps are milliseconds from epoch. The
// ! asynchronous part (wait for human) stays with the caller; here lives the
// ! part that decides: **what is answered, what is retained and when is released**.
//!
// ! DAEMON CONVENTIONS: names and documentation in Spanish, without
//! `panic!` en la biblioteca y test propio en el fichero.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

// / Time a revision is held before returning it to the client.
///
// / A little below the hook timeout (1800 s): the daemon answers
// / ("no decision") before the client gives up, so that the
// / client can ask their own question.
pub const HOLD_POR_DEFECTO_SEGS: u64 = 1740;

// / Hook timeout on the client.
pub const TIMEOUT_HOOK_SEGS: u64 = 1800;

// / That a person decides about the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    // / Approve the plan as is.
    Aprobar,
    // / Return the plan with a critique, which is what the agent reviews.
    Devolver(String),
    // / No decision: the daemon moves away and the client answers.
    Terminal,
}

// / How a decision is translated into the hook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Comportamiento {
    // / Allowed to continue.
    Permitir,
    // / It is denied, with the reason (criticism of the plan).
    Denegar(String),
    // / There is no decision: the client responds with his own question.
    SinDecision,
}

// / Translates a decision to the behavior seen by the hook.
# [must_use]
pub fn comportamiento(decision: &Decision) -> Comportamiento {
    match decision {
        Decision::Aprobar => Comportamiento::Permitir,
        Decision::Devolver(motivo) => Comportamiento::Denegar(motivo.clone()),
        Decision::Terminal => Comportamiento::SinDecision,
    }
}

// / Body of the hook response for a decision.
///
// / "No decision" is an **empty** response: it is what the client
// / interprets it as "no opinion" and raises its own question.
// / An empty body is never returned due to a format error: if the reason
// / has quotes are escaped.
# [must_use]
pub fn cuerpo_respuesta(decision: &Decision) -> String {
    let decision_json = match decision {
        Decision::Aprobar => "{\"behavior\":\"allow\"}".to_owned(),
        Decision::Devolver(motivo) => {
            format!(
                "{{\"behavior\":\"deny\",\"message\":\"{}\"}}",
                escapar_json(motivo)
            )
        }
        Decision::Terminal => return String::new(),
    };
    format!(
        "{{\"hookSpecificOutput\":{{\"hookEventName\":\"PermissionRequest\",\"decision\":{decision_json}}}}}"
    )
}

// / Escapes a text to be able to go inside a JSON string.
fn escapar_json(texto: &str) -> String {
    let mut salida = String::with_capacity(texto.len());
    for c in texto.chars() {
        match c {
            '"' => salida.push_str("\\\""),
            '\\' => salida.push_str("\\\\"),
            '\n' => salida.push_str("\\n"),
            '\r' => salida.push_str("\\r"),
            '\t' => salida.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                salida.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => salida.push(c),
        }
    }
    salida
}

// / Effective retention time, in seconds.
///
// / With 0 (or a value that is not/configured) the default value is used,
// / which is less than the hook timeout: the daemon always answers first
// / for the client to give up.
# [must_use]
pub fn hold_efectivo(segundos_configurados: u64) -> u64 {
    if segundos_configurados == 0 {
        HOLD_POR_DEFECTO_SEGS
    } else {
        segundos_configurados
    }
}

/// Decide si un `Origin` viene del propio daemon.
///
/// `None` (el cliente no manda `Origin`) se acepta: el hook del cliente no
// / sends it, but a browser always sends it in a cross POST. A
/// `Origin` que no sea local se rechaza, para que un formulario de otro
// / site cannot approve a plan.
# [must_use]
pub fn origen_es_local(origen: Option<&str>) -> bool {
    let Some(origen) = origen else {
        return true;
    };
    const LOCALES: [&str; 3] = ["http://127.0.0.1", "http://localhost", "http://[::1]"];
    LOCALES
        .iter()
        .any(|prefijo| origen == *prefijo || origen.starts_with(&format!("{prefijo}:")))
}

// / Text of the plan and where it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextoPlan {
    // / The text of the plan (empty if it could not be read).
    pub texto: String,
    /// De donde salio: `tool_input.plan`, la ruta del fichero, o
    /// `none`.
    pub origen: String,
}

// / Extracts the plan text from the request fields.
///
/// Primero se mira el campo `plan`; si no hay, se busca un campo cuyo
/// nombre parezca una ruta (`*path*` o `*file*`) que apunte a un
/// fichero `.md` legible: las versiones nuevas del cliente mandan el plan
/// en un fichero, no en el JSON.
///
/// `campos` son los pares (clave, valor) del objeto de entrada, en el orden
// / that the caller has them.
# [must_use]
pub fn texto_plan(campos: &[(&str, &str)]) -> TextoPlan {
    for (clave, valor) in campos {
        if clave.eq_ignore_ascii_case("plan") && !valor.trim().is_empty() {
            return TextoPlan {
                texto: (*valor).to_owned(),
                origen: "tool_input.plan".to_owned(),
            };
        }
    }
    for (clave, valor) in campos {
        let clave = clave.to_ascii_lowercase();
        if !(clave.contains("path") || clave.contains("file")) {
            continue;
        }
        if !valor.ends_with(".md") {
            continue;
        }
        if let Ok(texto) = std::fs::read_to_string(valor) {
            return TextoPlan {
                texto,
                origen: (*valor).to_owned(),
            };
        }
    }
    TextoPlan {
        texto: String::new(),
        origen: "none".to_owned(),
    }
}

// / A plan review on hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revision {
    /// Identificador de la revision.
    pub id: String,
    // / Session that requests the review, if sent.
    pub sesion: Option<String>,
    // / Work directory, if you send it.
    pub cwd: Option<String>,
    // / Text of the plan.
    pub plan: String,
    // / Where did the text of the plan come from?
    pub origen: String,
    // / Time of appearance (more since epoch).
    pub creada_en_ms: u64,
}

// / Record of pending plan revisions.
///
// / Each review is decided **only once**: the first to decide wins and
/// el resto recibe `false`. Eso evita el caso peligroso de dos personas (o
// / two threads) that approve and deny at the same time.
#[derive(Debug, Default)]
pub struct PuertaDePlanes {
    pendientes: Mutex<BTreeMap<String, Revision>>,
    contador: AtomicU64,
}

impl PuertaDePlanes {
    // / Empty record.
    # [must_use]
    pub fn new() -> Self {
        Self {
            pendientes: Mutex::new(BTreeMap::new()),
            contador: AtomicU64::new(0),
        }
    }

    // / Prepares a review and returns its identifier.
    ///
    // / The identifier has a counter and the timestamp: two
    // / revisions of the same millisecond are not confused.
    ///
    // / The counter is **per record**, the same as in the upstream: the
    // / uniqueness of the identifier goes hand in hand with the record that issues it
    // / (in the daemon there is only one plan door, so there is no
    // / collision). Whoever saves an identifier must also save
    // / What record did it come from?
    pub fn aparcar(&self, mut revision: Revision, ahora_ms: u64) -> String {
        let n = self.contador.fetch_add(1, Ordering::Relaxed);
        let id = format!("pr{n}-{ahora_ms}");
        revision.id = id.clone();
        if let Ok(mut pendientes) = self.pendientes.lock() {
            pendientes.insert(id.clone(), revision);
        }
        id
    }

    // / Revisions waiting, from oldest to most recent.
    # [must_use]
    pub fn listar(&self) -> Vec<Revision> {
        match self.pendientes.lock() {
            Ok(pendientes) => pendientes.values().cloned().collect(),
            Err(_) => Vec::new(),
        }
    }

    // / Text of the plan of a pending review.
    # [must_use]
    pub fn plan(&self, id: &str) -> Option<String> {
        self.pendientes.lock().ok()?.get(id).map(|r| r.plan.clone())
    }

    // / Decides a review on hold.
    ///
    /// Devuelve `false` si no hay ninguna revision con ese identificador
    // / (already decided, expired or canceled).
    pub fn decidir(&self, id: &str, _decision: &Decision) -> bool {
        match self.pendientes.lock() {
            Ok(mut pendientes) => pendientes.remove(id).is_some(),
            Err(_) => false,
        }
    }

    // / Cancels a review (hook canceled, time out, close).
    ///
    // / Returns the revision if it was waiting.
    # [must_use]
    pub fn cancelar(&self, id: &str) -> Option<Revision> {
        match self.pendientes.lock() {
            Ok(mut pendientes) => pendientes.remove(id),
            Err(_) => None,
        }
    }

    // / Number of reviews waiting.
    # [must_use]
    pub fn pendientes(&self) -> usize {
        self.pendientes.lock().map(|p| p.len()).unwrap_or(0)
    }
}

# [cfg(test)]
mod tests {
    use super::*;

    // / Unique temporary directory for this test.
    ///
    // / The name has PID and nanos: two tests of the same module that are
    // / run at the same time (or twice in a row on the same node, with the
    // / /tmp shared) cannot be accessed by the file.
    fn temporal_unico(nombre: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("{nombre}-{}-{}", std::process::id(), nanos))
    }

    fn revision(plan: &str) -> Revision {
        Revision {
            id: String::new(),
            sesion: Some("sesion-1".to_owned()),
            cwd: None,
            plan: plan.to_owned(),
            origen: "tool_input.plan".to_owned(),
            creada_en_ms: 0,
        }
    }

    # [test]
    fn aprobar_responde_allow() {
        let cuerpo = cuerpo_respuesta(&Decision::Aprobar);
        assert!(cuerpo.contains("\"behavior\":\"allow\""), "{cuerpo}");
        assert!(cuerpo.contains("PermissionRequest"), "{cuerpo}");
        assert_eq!(comportamiento(&Decision::Aprobar), Comportamiento::Permitir);
    }

    # [test]
    fn devolver_responde_deny_con_el_motivo() {
        let cuerpo = cuerpo_respuesta(&Decision::Devolver("falta el rollback".to_owned()));
        assert!(cuerpo.contains("\"behavior\":\"deny\""), "{cuerpo}");
        assert!(cuerpo.contains("falta el rollback"), "{cuerpo}");
        assert_eq!(
            comportamiento(&Decision::Devolver("x".to_owned())),
            Comportamiento::Denegar("x".to_owned())
        );
    }

    # [test]
    fn sin_decision_la_respuesta_vacia() {
        assert_eq!(cuerpo_respuesta(&Decision::Terminal), "");
        assert_eq!(
            comportamiento(&Decision::Terminal),
            Comportamiento::SinDecision
        );
    }

    # [test]
    fn el_motivo_se_escapa_para_poder_ir_en_json() {
        let cuerpo = cuerpo_respuesta(&Decision::Devolver("digamos \"asi\"\nfin".to_owned()));
        assert!(cuerpo.contains("\\\"asi\\\""), "{cuerpo}");
        assert!(
            !cuerpo.contains("\nfin"),
            "el salto no puede ir crudo: {cuerpo}"
        );
    }

    # [test]
    fn el_hold_por_defecto_es_menor_que_el_timeout_del_hook() {
        assert!(HOLD_POR_DEFECTO_SEGS < TIMEOUT_HOOK_SEGS);
        assert_eq!(hold_efectivo(0), HOLD_POR_DEFECTO_SEGS);
        assert_eq!(hold_efectivo(120), 120);
    }

    # [test]
    fn un_origin_de_otro_sitio_no_puede_aprobar_un_plan() {
        assert!(origen_es_local(None), "el cliente no manda Origin");
        assert!(origen_es_local(Some("http://127.0.0.1:8080")));
        assert!(origen_es_local(Some("http://localhost:1234")));
        assert!(origen_es_local(Some("http://[::1]:9000")));
        assert!(!origen_es_local(Some("http://evil.example.com")));
        assert!(!origen_es_local(Some("http://127.0.0.1.evil.com")));
    }

    # [test]
    fn el_texto_del_plan_sale_del_campo_plan() {
        let texto = texto_plan(&[("session_id", "s1"), ("plan", "# Plan\n1. ship")]);
        assert_eq!(texto.texto, "# Plan\n1. ship");
        assert_eq!(texto.origen, "tool_input.plan");
    }

    # [test]
    fn un_campo_plan_vacio_no_gana() {
        let texto = texto_plan(&[("plan", "   ")]);
        assert_eq!(texto.texto, "");
        assert_eq!(texto.origen, "none");
    }

    # [test]
    fn el_plan_tambien_puede_venir_en_un_fichero_markdown() {
        let dir = temporal_unico("gates_plan_gate_test");
        std::fs::create_dir_all(&dir).expect("se puede crear el directorio temporal");
        let ruta = dir.join("plan.md");
        std::fs::write(&ruta, "# Plan\n1. ship").expect("se puede escribir el fichero");
        let ruta_str = ruta.to_string_lossy().to_string();

        let texto = texto_plan(&[("plan_path", ruta_str.as_str())]);
        assert_eq!(texto.texto, "# Plan\n1. ship");
        assert_eq!(texto.origen, ruta_str);

        let _ = std::fs::remove_file(&ruta);
    }

    # [test]
    fn un_fichero_que_no_es_markdown_no_se_usa() {
        // The extension filter is what prevents a plan from being read from a
        // Any file: without it, the gate would read any route.
        let dir = temporal_unico("gates_plan_gate_ext_test");
        std::fs::create_dir_all(&dir).expect("se puede crear el directorio temporal");
        let ruta = dir.join("plan.txt");
        std::fs::write(&ruta, "esto no es un plan").expect("se puede escribir el fichero");
        let ruta_str = ruta.to_string_lossy().to_string();

        let texto = texto_plan(&[("plan_path", ruta_str.as_str())]);
        assert_eq!(texto.texto, "", "un .txt no es un plan");
        assert_eq!(texto.origen, "none");

        let _ = std::fs::remove_file(&ruta);
    }

    # [test]
    fn sin_plan_el_origen_es_none() {
        let texto = texto_plan(&[("session_id", "s1"), ("cwd", "/tmp")]);
        assert_eq!(texto.texto, "");
        assert_eq!(texto.origen, "none");
    }

    # [test]
    fn una_revision_se_decide_una_sola_vez() {
        let puerta = PuertaDePlanes::new();
        let id = puerta.aparcar(revision("# Plan"), 1_000);
        assert_eq!(puerta.pendientes(), 1);
        assert_eq!(puerta.listar().len(), 1);
        assert_eq!(puerta.plan(&id).as_deref(), Some("# Plan"));

        assert!(puerta.decidir(&id, &Decision::Aprobar));
        assert!(
            !puerta.decidir(&id, &Decision::Devolver("x".to_owned())),
            "la segunda decision no aplica: ya no hay revision"
        );
        assert_eq!(puerta.pendientes(), 0);
    }

    # [test]
    fn cancelar_devuelve_la_revision() {
        let puerta = PuertaDePlanes::new();
        let id = puerta.aparcar(revision("# Plan"), 2_000);
        let cancelada = puerta.cancelar(&id);
        assert!(cancelada.is_some());
        assert_eq!(cancelada.expect("revision").plan, "# Plan");
        assert!(puerta.cancelar(&id).is_none());
        assert_eq!(puerta.pendientes(), 0);
    }

    # [test]
    fn las_revisiones_se_listan_de_mas_antigua_a_mas_reciente() {
        let puerta = PuertaDePlanes::new();
        let a = puerta.aparcar(revision("A"), 1_000);
        let b = puerta.aparcar(revision("B"), 2_000);
        let listado = puerta.listar();
        assert_eq!(listado.len(), 2);
        assert_eq!(listado[0].id, a);
        assert_eq!(listado[1].id, b);
        assert_eq!(listado[0].plan, "A");
        assert_eq!(listado[1].plan, "B");
        assert!(a < b, "los identificadores ordenan por aparicion");
    }

    # [test]
    fn el_contador_es_por_registro() {
        // Each record counts from scratch: the uniqueness of the id goes hand in hand
        // of the register that issues it (in the daemon there is only one door).
        let uno = PuertaDePlanes::new();
        let otro = PuertaDePlanes::new();
        let a = uno.aparcar(revision("A"), 1_000);
        let b = otro.aparcar(revision("B"), 1_000);
        assert_eq!(a, b, "dos registros distintos pueden emitir el mismo id");
        assert_eq!(uno.pendientes(), 1);
        assert_eq!(otro.pendientes(), 1);
        assert_eq!(uno.plan(&a).as_deref(), Some("A"));
        assert_eq!(otro.plan(&b).as_deref(), Some("B"));
    }

    # [test]
    fn dentro_de_un_registro_los_identificadores_no_se_repiten() {
        let puerta = PuertaDePlanes::new();
        let a = puerta.aparcar(revision("A"), 1_000);
        let b = puerta.aparcar(revision("B"), 1_000);
        assert_ne!(a, b, "el contador avanza aunque caiga el mismo milisegundo");
    }
}
