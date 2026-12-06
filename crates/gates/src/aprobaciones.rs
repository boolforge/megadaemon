// ! An approval that the daemon waits for before doing something.
//!
// ! # ORIGIN (direct port, MIT)
//!
//! | upstream | fichero | simbolo |
//! |---|---|---|
//! | `WiggidyW/diverge-grok-bot-unofficial` | `grok-bot-unofficial-agent/src/approvals.rs` | `Approval` / `Approvals` / `text` |
//!
//! La atribucion esta en `docs/PORTES-TANDA6-LICENCIAS.md`.
//!
// ! # THE RULES (as is, which are the value of the upstream)
//!
//! 1. Una aprobacion `pending` (o sin estado) se PIDE: una peticion, que se
// !    remains standing for the duration of the task. One already ordered cannot be ordered twice.
// ! 2. An approval of the same id with ANY other state is DECIDED:
// !    Your petition is withdrawn.
// ! 3. A request to which someone responded, with undecided approval,
//!    se vuelve a hacer a los `OTRO_VEZ`, y asi hasta que se decida. Una que
// !    the daemon could not do, or that it did not reach anyone, or that it was lost, it was
//!    vuelve a hacer a los `MAS_TARDE`.
// ! 4. When the task is finished, ALL standing requests are removed.
//!
// ! # ADAPTATIONS (because it is not a copy)
//!
//! * El upstream es async (tokio, `Notify`) y este crate es SIN DEPENDENCIAS:
// !   here the request is made by the caller and here only the POLICY remains
// !   (what action does it take). The rules are the same.
// ! * The text of the request is in Spanish (the daemon speaks Spanish) and the
// !   command is enclosed in a fence longer than any series of
// !   serious accents of the command itself.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

// / When a request to which SOMEONE responded is requested again.
pub const OTRO_VEZ: Duration = Duration::from_secs(3);
// / When a request is requested again that did not reach anyone or was lost.
pub const MAS_TARDE: Duration = Duration::from_secs(30);

// / An approval, just as it is given by the one who asks for it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Aprobacion {
    // / Your identifier: it is the key to the entire cycle.
    pub id: String,
    // / What is going to be done (what the supplier gave).
    pub resumen: Option<String>,
    // / Why it is needed (what the supplier gave).
    pub motivo: Option<String>,
    /// Su estado; `None` o `pending` = sin decidir.
    pub estado: Option<String>,
    // / The exact command you want to execute (what the provider gave).
    pub comando: Option<String>,
}

impl Aprobacion {
    // / If the approval remains UNDECIDED.
    # [must_use]
    pub fn sin_decidir(&self) -> bool {
        match self.estado.as_deref() {
            None => true,
            Some(estado) => estado == "pending",
        }
    }
}

// / What to do with an approval.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Accion {
    // / Ask for it: the text goes inside.
    Pedir(String),
    // / Withdraw the petition that was standing.
    Retirar {
        // / The id of the withdrawn approval.
        id: String,
    },
    // / There is nothing to do.
    Nada,
}

// / The text of the petition (rule 1).
///
// / What the provider didn't give is left out (and the link goes at the end).
# [must_use]
pub fn texto(bot: &str, aprobacion: &Aprobacion, frontend: Option<&str>) -> String {
    let mut out = format!("Se necesita aprobacion para `{bot}`");
    match aprobacion.resumen.as_deref().filter(|r| !r.is_empty()) {
        Some(resumen) => out.push_str(&format!(": {resumen}.")),
        None => out.push('.'),
    }
    if let Some(motivo) = aprobacion.motivo.as_deref().filter(|m| !m.is_empty()) {
        out.push(' ');
        out.push_str(motivo);
    }
    if let Some(comando) = aprobacion.comando.as_deref().filter(|c| !c.is_empty()) {
        // A fence longer than any series of serious command accents.
        let largo = comando.split(|c| c != '`').map(str::len).max().unwrap_or(0);
        let valla = "`".repeat(largo.max(2) + 1);
        out.push_str(&format!("\n\n{valla}\n{comando}\n{valla}"));
    }
    if let Some(frontend) = frontend {
        out.push_str(&format!(
            "\n\n[Decidela en el panel del daemon]({frontend})."
        ));
    }
    out
}

// / The internal state of a standing request.
#[derive(Debug, Clone)]
struct Pedido {
    // / When you can order again.
    proximo: Instant,
    // / How many times has it been requested.
    veces: u32,
    // / The text of the request, to be able to repeat it as is.
    texto: String,
}

// / Approvals of a task: those that are requested and those that are not.
///
// / When you release the object (rule 4) all standing requests are withdrawn.
#[derive(Debug, Default)]
pub struct Aprobaciones {
    pedidas: HashMap<String, Pedido>,
    // / Where the withdrawals are noted (to be able to observe them in the tests).
    registro: Option<Arc<Mutex<Vec<String>>>>,
}

impl Aprobaciones {
    // / An empty set.
    # [must_use]
    pub fn nuevo() -> Self {
        Self {
            pedidas: HashMap::new(),
            registro: None,
        }
    }

    /// Un conjunto que anota cada retirada en `registro` (lo usa el daemon
    // / to audit and tests to verify it).
    # [must_use]
    pub fn con_registro(registro: Arc<Mutex<Vec<String>>>) -> Self {
        Self {
            pedidas: HashMap::new(),
            registro: Some(registro),
        }
    }

    // / Rule 1: what to do with an approval.
    pub fn item(&mut self, bot: &str, aprobacion: &Aprobacion, ahora: Instant) -> Accion {
        if !aprobacion.sin_decidir() {
            // Rule 2: is decided, your petition is withdrawn.
            return self.decidir(&aprobacion.id);
        }
        if self.pedidas.contains_key(&aprobacion.id) {
            // Rule 1: An already ordered item cannot be ordered twice.
            return Accion::Nada;
        }
        let texto = texto(bot, aprobacion, None);
        self.pedidas.insert(
            aprobacion.id.clone(),
            Pedido {
                proximo: ahora + OTRO_VEZ,
                veces: 1,
                texto: texto.clone(),
            },
        );
        Accion::Pedir(texto)
    }

    // / Rule 2: approval is decided, your request is withdrawn.
    pub fn decidir(&mut self, id: &str) -> Accion {
        self.pedidas.remove(id);
        self.anotar(id);
        Accion::Retirar { id: id.to_string() }
    }

    // / Rule 3: someone responded, with undecided approval: it is returned to
    /// pedir a los `OTRO_VEZ`.
    pub fn respondida(&mut self, id: &str, ahora: Instant) -> Accion {
        self.reintentar(id, ahora, OTRO_VEZ)
    }

    // / Rule 3: the request did not reach anyone or was lost: it is requested again
    /// los `MAS_TARDE`.
    pub fn perdida(&mut self, id: &str, ahora: Instant) -> Accion {
        self.reintentar(id, ahora, MAS_TARDE)
    }

    // / The ids of the approvals with standing request.
    # [must_use]
    pub fn pendientes(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.pedidas.keys().cloned().collect();
        ids.sort();
        ids
    }

    // / If there is a standing request for that id.
    # [must_use]
    pub fn esta_de_pie(&self, id: &str) -> bool {
        self.pedidas.contains_key(id)
    }

    // / How many times has approval been requested.
    # [must_use]
    pub fn veces_pedida(&self, id: &str) -> u32 {
        self.pedidas.get(id).map(|p| p.veces).unwrap_or(0)
    }

    // / Rule 4: withdraw all standing petitions.
    pub fn retirar_todas(&mut self) {
        let ids: Vec<String> = self.pedidas.keys().cloned().collect();
        for id in ids {
            self.pedidas.remove(&id);
            self.anotar(&id);
        }
    }

    fn reintentar(&mut self, id: &str, ahora: Instant, espera: Duration) -> Accion {
        let Some(pedido) = self.pedidas.get_mut(id) else {
            return Accion::Nada;
        };
        if ahora < pedido.proximo {
            // It's not time to retry yet.
            return Accion::Nada;
        }
        pedido.proximo = ahora + espera;
        pedido.veces = pedido.veces.saturating_add(1);
        Accion::Pedir(pedido.texto.clone())
    }

    fn anotar(&self, id: &str) {
        if let Some(registro) = &self.registro {
            let mut r = registro.lock().unwrap_or_else(PoisonError::into_inner);
            r.push(id.to_string());
        }
    }
}

impl Drop for Aprobaciones {
    // / Rule 4.
    fn drop(&mut self) {
        self.retirar_todas();
    }
}

# [cfg(test)]
mod tests {
    use super::*;

    // / The serious accent, for the borders of the text.
    const TIC: char = '\u{60}';

    fn valla(n: usize) -> String {
        std::iter::repeat(TIC).take(n).collect()
    }

    fn aprobacion() -> Aprobacion {
        Aprobacion {
            id: "889c".to_string(),
            resumen: Some("Registrar el webhook en el servidor".to_string()),
            motivo: Some("Esto manda una clave a un servicio externo.".to_string()),
            estado: Some("pending".to_string()),
            comando: Some(format!("curl -X POST https://example.test")),
        }
    }

    # [test]
    fn la_peticion_dice_que_se_pide_y_donde_se_decide() {
        let t = texto(
            "Tobias",
            &aprobacion(),
            Some("http://localhost:8080/aprobaciones"),
        );
        assert!(t.starts_with("Se necesita aprobacion para "));
        assert!(t.contains("manda una clave a un servicio externo."));
        assert!(t.contains(&format!(
            "{v}\ncurl -X POST https://example.test\n{v}",
            v = valla(3)
        )));
        assert!(
            t.ends_with("[Decidela en el panel del daemon](http://localhost:8080/aprobaciones).")
        );
    }

    # [test]
    fn lo_que_el_proveedor_no_dio_se_deja_fuera() {
        let vacia = Aprobacion {
            id: "1".to_string(),
            ..Aprobacion::default()
        };
        assert_eq!(
            texto("John", &vacia, None),
            format!("Se necesita aprobacion para {t}John{t}.", t = TIC)
        );
        let con_comando = Aprobacion {
            id: "1".to_string(),
            comando: Some(format!("echo {v}x{v}", v = valla(3))),
            ..Aprobacion::default()
        };
        assert_eq!(
            texto("John", &con_comando, None),
            format!(
                "Se necesita aprobacion para {t}John{t}.\n\n{v}\necho {v3}x{v3}\n{v}",
                t = TIC,
                v = valla(4),
                v3 = valla(3)
            )
        );
    }

    # [test]
    fn se_pide_una_vez_y_no_se_repite() {
        let mut aprobaciones = Aprobaciones::nuevo();
        let ahora = Instant::now();
        let a = aprobacion();
        match aprobaciones.item("Tobias", &a, ahora) {
            Accion::Pedir(t) => assert!(t.contains("Se necesita aprobacion")),
            otra => panic!("se esperaba Pedir, hubo {:?}", otra),
        }
        assert_eq!(aprobaciones.pendientes(), vec!["889c".to_string()]);
        // One already ordered cannot be ordered twice.
        assert_eq!(aprobaciones.item("Tobias", &a, ahora), Accion::Nada);
        assert_eq!(aprobaciones.veces_pedida("889c"), 1);
    }

    # [test]
    fn decidir_retira_la_peticion() {
        let mut aprobaciones = Aprobaciones::nuevo();
        let ahora = Instant::now();
        let mut a = aprobacion();
        let _ = aprobaciones.item("Tobias", &a, ahora);
        a.estado = Some("approved".to_string());
        match aprobaciones.item("Tobias", &a, ahora) {
            Accion::Retirar { id } => assert_eq!(id, "889c"),
            otra => panic!("se esperaba Retirar, hubo {:?}", otra),
        }
        assert!(aprobaciones.pendientes().is_empty());
        assert!(!aprobaciones.esta_de_pie("889c"));
    }

    # [test]
    fn lo_que_se_responde_se_repite_pronto_y_lo_perdido_tarde() {
        let mut aprobaciones = Aprobaciones::nuevo();
        let inicio = Instant::now();
        let a = aprobacion();
        let _ = aprobaciones.item("Tobias", &a, inicio);
        // Nobody responded yet: it is not repeated.
        assert_eq!(aprobaciones.respondida("889c", inicio), Accion::Nada);
        // After 3 seconds, it is requested again (with the same text).
        let despues = inicio + OTRO_VEZ;
        match aprobaciones.respondida("889c", despues) {
            Accion::Pedir(t) => assert!(t.contains("Se necesita aprobacion")),
            otra => panic!("se esperaba Pedir, hubo {:?}", otra),
        }
        assert_eq!(aprobaciones.veces_pedida("889c"), 2);
        // A missed request is repeated later (30 s).
        let mut aprobaciones = Aprobaciones::nuevo();
        let _ = aprobaciones.item("Tobias", &a, inicio);
        assert_eq!(aprobaciones.perdida("889c", inicio), Accion::Nada);
        let tarde = inicio + MAS_TARDE;
        match aprobaciones.perdida("889c", tarde) {
            Accion::Pedir(_) => {}
            otra => panic!("se esperaba Pedir, hubo {:?}", otra),
        }
        assert_eq!(aprobaciones.veces_pedida("889c"), 2);
    }

    # [test]
    fn al_soltar_el_conjunto_se_retiran_todas() {
        let registro = Arc::new(Mutex::new(Vec::new()));
        {
            let mut aprobaciones = Aprobaciones::con_registro(Arc::clone(&registro));
            let ahora = Instant::now();
            let mut a = aprobacion();
            let _ = aprobaciones.item("Tobias", &a, ahora);
            a.id = "777".to_string();
            let _ = aprobaciones.item("Tobias", &a, ahora);
            assert_eq!(aprobaciones.pendientes().len(), 2);
        }
        let retiradas = registro.lock().expect("registro legible");
        assert_eq!(retiradas.len(), 2, "{:?}", retiradas);
        assert!(retiradas.contains(&"889c".to_string()));
        assert!(retiradas.contains(&"777".to_string()));
    }
}
