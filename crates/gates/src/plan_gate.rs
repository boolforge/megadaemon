//! Puerta de revision de planes: la decision humana sobre un plan y el
//! registro de las revisiones que esperan.
//!
//! LA IDEA (lo que se trasplanta): cuando un agente pide salir del modo
//! plan, el daemon puede **retener** la peticion para que una persona la
//! mire. La retencion tiene que ser honesta en sus tres salidas posibles:
//!
//! - **aprobar**: se permite el plan.
//! - **devolver**: se deniega con una critica, que es lo que el agente
//!   revisa para corregir el plan.
//! - **sin decision**: el daemon se aparta y deja que la pregunta propia del
//!   cliente se encargue.
//!
//! La tercera salida es la importante: **la puerta puede retrasar un plan,
//! pero nunca puede aprobarlo en silencio ni bloquearlo**. Todo fallo
//! (tiempo agotado, hook cancelado, peticion malformada) degrada a "sin
//! decision".
//!
//! ORIGEN (campaña de ingenieria inversa, tanda 2): `rdmontgomery/eigenform`,
//! `crates/daemon/src/plan_gate.rs`.
//! DESTINO: `crates/gates/src/plan_gate.rs` (pieza nueva propia; este modulo
//! NO edita ningun modulo compartido).
//!
//! ADAPTACIONES: el upstream usa `tokio` (canales `oneshot`), `axum`,
//! `serde_json` y `chrono`. Aqui la pieza se trasplanta **sin dependencias**
//! (el crate `megadaemon-gates` no tiene ninguna a proposito): las
//! decisiones se representan con tipos propios, el cuerpo de la respuesta se
//! construye a mano y las marcas de tiempo son milisegundos desde epoch. La
//! parte asincrona (esperar al humano) se queda en el llamante; aqui vive la
//! parte que decide: **que se responde, que se retiene y cuando se suelta**.
//!
//! CONVENCIONES DEL DAEMON: nombres y documentacion en castellano, sin
//! `panic!` en la biblioteca y test propio en el fichero.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

/// Tiempo que se retiene una revision antes de devolverla al cliente.
///
/// Un poco por debajo del timeout del hook (1800 s): el daemon contesta
/// ("sin decision") antes de que el cliente se rinda, de modo que el
/// cliente pueda hacer su propia pregunta.
pub const HOLD_POR_DEFECTO_SEGS: u64 = 1740;

/// Timeout del hook en el cliente.
pub const TIMEOUT_HOOK_SEGS: u64 = 1800;

/// Que decide una persona sobre el plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// Aprobar el plan tal cual.
    Aprobar,
    /// Devolver el plan con una critica, que es lo que el agente revisa.
    Devolver(String),
    /// Sin decision: se aparta el daemon y contesta el cliente.
    Terminal,
}

/// Como se traduce una decision al hook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Comportamiento {
    /// Se permite continuar.
    Permitir,
    /// Se deniega, con el motivo (la critica al plan).
    Denegar(String),
    /// No hay decision: responde el cliente con su propia pregunta.
    SinDecision,
}

/// Traduce una decision al comportamiento que ve el hook.
#[must_use]
pub fn comportamiento(decision: &Decision) -> Comportamiento {
    match decision {
        Decision::Aprobar => Comportamiento::Permitir,
        Decision::Devolver(motivo) => Comportamiento::Denegar(motivo.clone()),
        Decision::Terminal => Comportamiento::SinDecision,
    }
}

/// Cuerpo de la respuesta del hook para una decision.
///
/// "Sin decision" es una respuesta **vacia**: es lo que el cliente
/// interpreta como "no hay opinion" y hace que salga su propia pregunta.
/// Nunca se devuelve un cuerpo vacio por error de formato: si el motivo
/// lleva comillas se escapan.
#[must_use]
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

/// Escapa un texto para poder ir dentro de una cadena JSON.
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

/// Tiempo de retencion efectivo, en segundos.
///
/// Con 0 (o un valor que no se/configurado) se usa el valor por defecto,
/// que es menor que el timeout del hook: el daemon siempre contesta antes
/// de que el cliente se rinda.
#[must_use]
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
/// lo manda, pero un navegador siempre lo manda en un POST cruzado. Un
/// `Origin` que no sea local se rechaza, para que un formulario de otro
/// sitio no pueda aprobar un plan.
#[must_use]
pub fn origen_es_local(origen: Option<&str>) -> bool {
    let Some(origen) = origen else {
        return true;
    };
    const LOCALES: [&str; 3] = ["http://127.0.0.1", "http://localhost", "http://[::1]"];
    LOCALES
        .iter()
        .any(|prefijo| origen == *prefijo || origen.starts_with(&format!("{prefijo}:")))
}

/// Texto del plan y de donde salio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextoPlan {
    /// El texto del plan (vacio si no se pudo leer).
    pub texto: String,
    /// De donde salio: `tool_input.plan`, la ruta del fichero, o
    /// `none`.
    pub origen: String,
}

/// Extrae el texto del plan de los campos de la peticion.
///
/// Primero se mira el campo `plan`; si no hay, se busca un campo cuyo
/// nombre parezca una ruta (`*path*` o `*file*`) que apunte a un
/// fichero `.md` legible: las versiones nuevas del cliente mandan el plan
/// en un fichero, no en el JSON.
///
/// `campos` son los pares (clave, valor) del objeto de entrada, en el orden
/// que los tenga el llamante.
#[must_use]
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

/// Una revision de plan en espera.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revision {
    /// Identificador de la revision.
    pub id: String,
    /// Sesion que pide la revision, si la manda.
    pub sesion: Option<String>,
    /// Directorio de trabajo, si lo manda.
    pub cwd: Option<String>,
    /// Texto del plan.
    pub plan: String,
    /// De donde salio el texto del plan.
    pub origen: String,
    /// Momento de la aparicion (ms desde epoch).
    pub creada_en_ms: u64,
}

/// Registro de las revisiones de plan en espera.
///
/// Cada revision se decide **una sola vez**: el primero que decide gana y
/// el resto recibe `false`. Eso evita el caso peligroso de dos personas (o
/// dos hilos) que aprueban y deniegan a la vez.
#[derive(Debug, Default)]
pub struct PuertaDePlanes {
    pendientes: Mutex<BTreeMap<String, Revision>>,
    contador: AtomicU64,
}

impl PuertaDePlanes {
    /// Registro vacio.
    #[must_use]
    pub fn new() -> Self {
        Self {
            pendientes: Mutex::new(BTreeMap::new()),
            contador: AtomicU64::new(0),
        }
    }

    /// Apara una revision y devuelve su identificador.
    ///
    /// El identificador lleva un contador y la marca de tiempo: dos
    /// revisiones del mismo milisegundo no se confunden.
    ///
    /// El contador es **por registro**, igual que en el upstream: la
    /// unicidad del identificador va de la mano del registro que lo emite
    /// (en el daemon hay una sola puerta de planes, asi que no hay
    /// colision). Quien guarde un identificador tiene que guardar tambien
    /// de que registro salio.
    pub fn aparcar(&self, mut revision: Revision, ahora_ms: u64) -> String {
        let n = self.contador.fetch_add(1, Ordering::Relaxed);
        let id = format!("pr{n}-{ahora_ms}");
        revision.id = id.clone();
        if let Ok(mut pendientes) = self.pendientes.lock() {
            pendientes.insert(id.clone(), revision);
        }
        id
    }

    /// Revisiones en espera, de la mas antigua a la mas reciente.
    #[must_use]
    pub fn listar(&self) -> Vec<Revision> {
        match self.pendientes.lock() {
            Ok(pendientes) => pendientes.values().cloned().collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Texto del plan de una revision en espera.
    #[must_use]
    pub fn plan(&self, id: &str) -> Option<String> {
        self.pendientes.lock().ok()?.get(id).map(|r| r.plan.clone())
    }

    /// Decide una revision en espera.
    ///
    /// Devuelve `false` si no hay ninguna revision con ese identificador
    /// (ya decidida, caducada o cancelada).
    pub fn decidir(&self, id: &str, _decision: &Decision) -> bool {
        match self.pendientes.lock() {
            Ok(mut pendientes) => pendientes.remove(id).is_some(),
            Err(_) => false,
        }
    }

    /// Cancela una revision (hook cancelado, tiempo agotado, cierre).
    ///
    /// Devuelve la revision si estaba en espera.
    #[must_use]
    pub fn cancelar(&self, id: &str) -> Option<Revision> {
        match self.pendientes.lock() {
            Ok(mut pendientes) => pendientes.remove(id),
            Err(_) => None,
        }
    }

    /// Numero de revisiones en espera.
    #[must_use]
    pub fn pendientes(&self) -> usize {
        self.pendientes.lock().map(|p| p.len()).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Directorio temporal unico para esta prueba.
    ///
    /// El nombre lleva PID y nanos: dos pruebas del mismo modulo que se
    /// ejecuten a la vez (o dos veces seguidas en el mismo nodo, con el
    /// /tmp compartido) no pueden pisarse el fichero.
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

    #[test]
    fn aprobar_responde_allow() {
        let cuerpo = cuerpo_respuesta(&Decision::Aprobar);
        assert!(cuerpo.contains("\"behavior\":\"allow\""), "{cuerpo}");
        assert!(cuerpo.contains("PermissionRequest"), "{cuerpo}");
        assert_eq!(comportamiento(&Decision::Aprobar), Comportamiento::Permitir);
    }

    #[test]
    fn devolver_responde_deny_con_el_motivo() {
        let cuerpo = cuerpo_respuesta(&Decision::Devolver("falta el rollback".to_owned()));
        assert!(cuerpo.contains("\"behavior\":\"deny\""), "{cuerpo}");
        assert!(cuerpo.contains("falta el rollback"), "{cuerpo}");
        assert_eq!(
            comportamiento(&Decision::Devolver("x".to_owned())),
            Comportamiento::Denegar("x".to_owned())
        );
    }

    #[test]
    fn sin_decision_la_respuesta_vacia() {
        assert_eq!(cuerpo_respuesta(&Decision::Terminal), "");
        assert_eq!(
            comportamiento(&Decision::Terminal),
            Comportamiento::SinDecision
        );
    }

    #[test]
    fn el_motivo_se_escapa_para_poder_ir_en_json() {
        let cuerpo = cuerpo_respuesta(&Decision::Devolver("digamos \"asi\"\nfin".to_owned()));
        assert!(cuerpo.contains("\\\"asi\\\""), "{cuerpo}");
        assert!(
            !cuerpo.contains("\nfin"),
            "el salto no puede ir crudo: {cuerpo}"
        );
    }

    #[test]
    fn el_hold_por_defecto_es_menor_que_el_timeout_del_hook() {
        assert!(HOLD_POR_DEFECTO_SEGS < TIMEOUT_HOOK_SEGS);
        assert_eq!(hold_efectivo(0), HOLD_POR_DEFECTO_SEGS);
        assert_eq!(hold_efectivo(120), 120);
    }

    #[test]
    fn un_origin_de_otro_sitio_no_puede_aprobar_un_plan() {
        assert!(origen_es_local(None), "el cliente no manda Origin");
        assert!(origen_es_local(Some("http://127.0.0.1:8080")));
        assert!(origen_es_local(Some("http://localhost:1234")));
        assert!(origen_es_local(Some("http://[::1]:9000")));
        assert!(!origen_es_local(Some("http://evil.example.com")));
        assert!(!origen_es_local(Some("http://127.0.0.1.evil.com")));
    }

    #[test]
    fn el_texto_del_plan_sale_del_campo_plan() {
        let texto = texto_plan(&[("session_id", "s1"), ("plan", "# Plan\n1. ship")]);
        assert_eq!(texto.texto, "# Plan\n1. ship");
        assert_eq!(texto.origen, "tool_input.plan");
    }

    #[test]
    fn un_campo_plan_vacio_no_gana() {
        let texto = texto_plan(&[("plan", "   ")]);
        assert_eq!(texto.texto, "");
        assert_eq!(texto.origen, "none");
    }

    #[test]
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

    #[test]
    fn un_fichero_que_no_es_markdown_no_se_usa() {
        // El filtro de extension es lo que impide que un plan se lea de un
        // fichero cualquiera: sin el, el gate leeria cualquier ruta.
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

    #[test]
    fn sin_plan_el_origen_es_none() {
        let texto = texto_plan(&[("session_id", "s1"), ("cwd", "/tmp")]);
        assert_eq!(texto.texto, "");
        assert_eq!(texto.origen, "none");
    }

    #[test]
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

    #[test]
    fn cancelar_devuelve_la_revision() {
        let puerta = PuertaDePlanes::new();
        let id = puerta.aparcar(revision("# Plan"), 2_000);
        let cancelada = puerta.cancelar(&id);
        assert!(cancelada.is_some());
        assert_eq!(cancelada.expect("revision").plan, "# Plan");
        assert!(puerta.cancelar(&id).is_none());
        assert_eq!(puerta.pendientes(), 0);
    }

    #[test]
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

    #[test]
    fn el_contador_es_por_registro() {
        // Cada registro cuenta desde cero: la unicidad del id va de la mano
        // del registro que lo emite (en el daemon hay una sola puerta).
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

    #[test]
    fn dentro_de_un_registro_los_identificadores_no_se_repiten() {
        let puerta = PuertaDePlanes::new();
        let a = puerta.aparcar(revision("A"), 1_000);
        let b = puerta.aparcar(revision("B"), 1_000);
        assert_ne!(a, b, "el contador avanza aunque caiga el mismo milisegundo");
    }
}
