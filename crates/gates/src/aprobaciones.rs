//! Una aprobacion que el daemon espera antes de hacer algo.
//!
//! # ORIGEN (puerto directo, MIT)
//!
//! | upstream | fichero | simbolo |
//! |---|---|---|
//! | `WiggidyW/diverge-grok-bot-unofficial` | `grok-bot-unofficial-agent/src/approvals.rs` | `Approval` / `Approvals` / `text` |
//!
//! La atribucion esta en `docs/PORTES-TANDA6-LICENCIAS.md`.
//!
//! # LAS REGLAS (tal cual, que son el valor del upstream)
//!
//! 1. Una aprobacion `pending` (o sin estado) se PIDE: una peticion, que se
//!    queda de pie mientras dure la tarea. Una ya pedida no se pide dos veces.
//! 2. Una aprobacion del mismo id con CUALQUIER otro estado esta DECIDIDA:
//!    su peticion se retira.
//! 3. Una peticion a la que alguien respondio, con la aprobacion sin decidir,
//!    se vuelve a hacer a los `OTRO_VEZ`, y asi hasta que se decida. Una que
//!    el daemon no pudo hacer, o que no llego a nadie, o que se perdio, se
//!    vuelve a hacer a los `MAS_TARDE`.
//! 4. Cuando la tarea acaba, se retiran TODAS las peticiones que siguen de pie.
//!
//! # ADAPTACIONES (por que no es una copia)
//!
//! * El upstream es async (tokio, `Notify`) y este crate es SIN DEPENDENCIAS:
//!   aqui la peticion la hace el llamante y aqui solo queda la POLITICA
//!   (que accion toca). Las reglas son las mismas.
//! * El texto de la peticion va en español (el daemon habla español) y el
//!   comando se encierra en una valla mas larga que cualquier serie de
//!   acentos graves del propio comando.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Cuando se vuelve a pedir una peticion a la que ALGUIEN respondio.
pub const OTRO_VEZ: Duration = Duration::from_secs(3);
/// Cuando se vuelve a pedir una peticion que no llego a nadie o se perdio.
pub const MAS_TARDE: Duration = Duration::from_secs(30);

/// Una aprobacion, tal y como la da el que la pide.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Aprobacion {
    /// Su identificador: es la clave de todo el ciclo.
    pub id: String,
    /// Que se va a hacer (lo que el proveedor dio).
    pub resumen: Option<String>,
    /// Por que hace falta (lo que el proveedor dio).
    pub motivo: Option<String>,
    /// Su estado; `None` o `pending` = sin decidir.
    pub estado: Option<String>,
    /// El comando exacto que se quiere ejecutar (lo que el proveedor dio).
    pub comando: Option<String>,
}

impl Aprobacion {
    /// Si la aprobacion sigue SIN DECIDIR.
    #[must_use]
    pub fn sin_decidir(&self) -> bool {
        match self.estado.as_deref() {
            None => true,
            Some(estado) => estado == "pending",
        }
    }
}

/// Lo que hay que hacer con una aprobacion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Accion {
    /// Pedirla: el texto va dentro.
    Pedir(String),
    /// Retirar la peticion que estaba de pie.
    Retirar {
        /// El id de la aprobacion retirada.
        id: String,
    },
    /// No hay nada que hacer.
    Nada,
}

/// El texto de la peticion (regla 1).
///
/// Lo que el proveedor no dio se deja fuera (y el enlace va al final).
#[must_use]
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
        // Una valla mas larga que cualquier serie de acentos graves del comando.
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

/// El estado interno de una peticion de pie.
#[derive(Debug, Clone)]
struct Pedido {
    /// Cuando se puede volver a pedir.
    proximo: Instant,
    /// Cuantas veces se ha pedido.
    veces: u32,
    /// El texto de la peticion, para poder repetirla tal cual.
    texto: String,
}

/// Las aprobaciones de una tarea: las que se piden y las que no.
///
/// Al soltar el objeto (regla 4) se retiran todas las peticiones de pie.
#[derive(Debug, Default)]
pub struct Aprobaciones {
    pedidas: HashMap<String, Pedido>,
    /// Donde se anotan las retiradas (para poder observarlas en las pruebas).
    registro: Option<Arc<Mutex<Vec<String>>>>,
}

impl Aprobaciones {
    /// Un conjunto vacio.
    #[must_use]
    pub fn nuevo() -> Self {
        Self {
            pedidas: HashMap::new(),
            registro: None,
        }
    }

    /// Un conjunto que anota cada retirada en `registro` (lo usa el daemon
    /// para auditar y las pruebas para comprobarlo).
    #[must_use]
    pub fn con_registro(registro: Arc<Mutex<Vec<String>>>) -> Self {
        Self {
            pedidas: HashMap::new(),
            registro: Some(registro),
        }
    }

    /// Regla 1: que hay que hacer con una aprobacion.
    pub fn item(&mut self, bot: &str, aprobacion: &Aprobacion, ahora: Instant) -> Accion {
        if !aprobacion.sin_decidir() {
            // Regla 2: esta decidida, su peticion se retira.
            return self.decidir(&aprobacion.id);
        }
        if self.pedidas.contains_key(&aprobacion.id) {
            // Regla 1: una ya pedida no se pide dos veces.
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

    /// Regla 2: la aprobacion esta decidida, su peticion se retira.
    pub fn decidir(&mut self, id: &str) -> Accion {
        self.pedidas.remove(id);
        self.anotar(id);
        Accion::Retirar { id: id.to_string() }
    }

    /// Regla 3: alguien respondio, con la aprobacion sin decidir: se vuelve a
    /// pedir a los `OTRO_VEZ`.
    pub fn respondida(&mut self, id: &str, ahora: Instant) -> Accion {
        self.reintentar(id, ahora, OTRO_VEZ)
    }

    /// Regla 3: la peticion no llego a nadie o se perdio: se vuelve a pedir a
    /// los `MAS_TARDE`.
    pub fn perdida(&mut self, id: &str, ahora: Instant) -> Accion {
        self.reintentar(id, ahora, MAS_TARDE)
    }

    /// Los ids de las aprobaciones con peticion de pie.
    #[must_use]
    pub fn pendientes(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.pedidas.keys().cloned().collect();
        ids.sort();
        ids
    }

    /// Si hay una peticion de pie para ese id.
    #[must_use]
    pub fn esta_de_pie(&self, id: &str) -> bool {
        self.pedidas.contains_key(id)
    }

    /// Cuantas veces se ha pedido una aprobacion.
    #[must_use]
    pub fn veces_pedida(&self, id: &str) -> u32 {
        self.pedidas.get(id).map(|p| p.veces).unwrap_or(0)
    }

    /// Regla 4: retira todas las peticiones de pie.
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
            // Todavia no toca reintentar.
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
    /// Regla 4.
    fn drop(&mut self) {
        self.retirar_todas();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// El acento grave, para las vallas del texto.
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

    #[test]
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

    #[test]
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

    #[test]
    fn se_pide_una_vez_y_no_se_repite() {
        let mut aprobaciones = Aprobaciones::nuevo();
        let ahora = Instant::now();
        let a = aprobacion();
        match aprobaciones.item("Tobias", &a, ahora) {
            Accion::Pedir(t) => assert!(t.contains("Se necesita aprobacion")),
            otra => panic!("se esperaba Pedir, hubo {:?}", otra),
        }
        assert_eq!(aprobaciones.pendientes(), vec!["889c".to_string()]);
        // Una ya pedida no se pide dos veces.
        assert_eq!(aprobaciones.item("Tobias", &a, ahora), Accion::Nada);
        assert_eq!(aprobaciones.veces_pedida("889c"), 1);
    }

    #[test]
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

    #[test]
    fn lo_que_se_responde_se_repite_pronto_y_lo_perdido_tarde() {
        let mut aprobaciones = Aprobaciones::nuevo();
        let inicio = Instant::now();
        let a = aprobacion();
        let _ = aprobaciones.item("Tobias", &a, inicio);
        // Nadie respondio todavia: no se repite.
        assert_eq!(aprobaciones.respondida("889c", inicio), Accion::Nada);
        // Pasados los 3 segundos, se vuelve a pedir (con el mismo texto).
        let despues = inicio + OTRO_VEZ;
        match aprobaciones.respondida("889c", despues) {
            Accion::Pedir(t) => assert!(t.contains("Se necesita aprobacion")),
            otra => panic!("se esperaba Pedir, hubo {:?}", otra),
        }
        assert_eq!(aprobaciones.veces_pedida("889c"), 2);
        // Una peticion perdida se repite mas tarde (30 s).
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

    #[test]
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
