//! Autorizacion por frame: el agente solo puede actuar sobre un frame que el
//! motor ha ARMADO y que pertenece a la sesion de la llamada.
//!
//! ORIGEN (campaña de ingeniería inversa, tanda 3): `anomalyco/opencode-rune`,
//! `apps/browser-engine/src/frame_authority.rs` — `ArmState`, `Frame`,
//! `WebTarget`, `Access`, `check_frame`, `verify_typed_call`, `arm`.
//! DESTINO: `rust-core/src/tool_policy.rs`.
//!
//! LA IDEA (lo que se trasplanta):
//!
//! * **ARMAR antes de actuar**: una pestana tiene que estar armada (por una
//!   accion explicita) antes de que el motor ejecute nada en ella. Si no esta
//!   armada, la llamada se RECHAZA: el gate es de fallo cerrado.
//! * **La sesion manda**: un frame pertenece a una sesion; una llamada hecha
//!   en otra sesion no puede tocar ese frame (si pudiera, el agente
//!   escribiria en la pestana que no es).
//! * **Las paginas de extension quedan fuera**: un frame de extension se
//!   distingue y se rechaza con su propio motivo.
//! * **Objetivo verificado**: una subida de fichero (o cualquier accion con
//!   objetivo) exige que la sesion la haya verificado el motor.
//!
//! ESTE MODULO NO EDITA `tool_policy.rs`: es pieza propia; el modulo
//! compartido la llama.

use std::collections::HashMap;

/// Que se puede hacer con un frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Acceso {
    /// Frame normal: se puede actuar sobre el.
    Frame,
    /// Frame de una pagina de extension: no se toca.
    Extension,
    /// El motor no lo conoce (o no encaja con la sesion).
    NoDisponible,
}

/// Estado de unarmed de una pestana.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum EstadoArmado {
    /// Armada: se puede actuar.
    Armado,
    /// Es una pagina de extension: se queda a la espera (fallo cerrado).
    ExtensionDiferido,
    /// Sin preparar: se rechaza todo.
    #[default]
    SinPreparar,
}

/// Un frame del arbol de la pestana.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marco {
    /// Frame padre, si lo tiene.
    pub padre: Option<String>,
    /// Sesion a la que pertenece.
    pub sesion: Option<String>,
    /// URL committeada.
    pub url: Option<String>,
    /// Origen (esquema + dominio).
    pub origen: String,
    /// Si es una pagina de extension.
    pub extension: bool,
    /// Revision del frame (cambia con cada navegacion).
    pub rev: u64,
}

/// Un objetivo web verificado por el motor (una sesion con su frame raiz).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjetivoWeb {
    /// Target del objetivo.
    pub target: String,
    /// Frame raiz del objetivo.
    pub frame_raiz: Option<String>,
}

/// Por que se rechaza una accion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motivo {
    /// La pestana no esta armada: no se ejecuta nada.
    SinArmar,
    /// El frame es de una pagina de extension.
    FrameDeExtension,
    /// El motor no conoce ese frame o no pertenece a la sesion.
    FrameNoDisponible,
    /// La sesion no la ha verificado el motor.
    SesionNoVerificada,
}

/// Lo que hay que hacer despues de una llamada verificada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Poste {
    /// No hace falta nada mas.
    Ninguno,
    /// El frame tiene que seguir vivo cuando llegue la respuesta.
    Frame(String),
    /// El `objectId` devuelto pasa a ser utilizable en esta sesion.
    Resolver(String),
    /// Hay que comprobar el frame donde el usuario hizo clic.
    Impacto,
    /// Hay que leer el arbol de frames.
    Arbol,
}

/// Como se despacha la llamada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Despacho {
    /// Enviar la llamada al motor, con lo que haya que comprobar despues.
    Enviar(Poste),
    /// Reenviar los objetivos web que se acoplaron tarde.
    ReprocesarObjetivosWeb {
        /// Pares (target, sesion).
        objetivos: Vec<(String, Option<String>)>,
    },
    /// Volver a habilitar el runtime.
    ReHabilitar,
}

/// La autoridad del motor sobre los frames de una pestana.
#[derive(Debug, Default)]
pub struct Autoridad {
    estado: EstadoArmado,
    marcos: HashMap<String, Marco>,
    sesiones: HashMap<String, ObjetivoWeb>,
    marco_principal: Option<String>,
    objetivos_tarde: Vec<(String, Option<String>)>,
}

impl Autoridad {
    /// Autoridad nueva: sin armar (todo se rechaza).
    pub fn nueva() -> Self {
        Self {
            estado: EstadoArmado::SinPreparar,
            marcos: HashMap::new(),
            sesiones: HashMap::new(),
            marco_principal: None,
            objetivos_tarde: Vec::new(),
        }
    }

    /// Estado de unarmed.
    pub fn estado(&self) -> EstadoArmado {
        self.estado
    }

    /// Arma la pestana: hay que activar el auto-attach, la pagina y el
    /// runtime, y leer el arbol de frames. Devuelve los mensajes que hay
    /// que enviar al motor, en orden.
    pub fn armar(&mut self) -> Vec<String> {
        self.estado = EstadoArmado::Armado;
        vec![
            "Target.setAutoAttach".to_string(),
            "Page.enable".to_string(),
            "Runtime.enable".to_string(),
            "Page.getFrameTree".to_string(),
        ]
    }

    /// Arma una pagina de extension: solo la pagina y el runtime (sin
    /// auto-attach), y se queda en diferido hasta que la pestana rooted
    /// commitee una URL que no sea de extension.
    pub fn armar_extension(&mut self) -> Vec<String> {
        self.estado = EstadoArmado::ExtensionDiferido;
        vec!["Page.enable".to_string(), "Runtime.enable".to_string()]
    }

    /// Registra un frame del arbol.
    pub fn registrar_marco(&mut self, frame_id: &str, marco: Marco) {
        self.marcos.insert(frame_id.to_string(), marco);
    }

    /// Registra un objetivo web verificado por el motor.
    pub fn registrar_sesion(&mut self, sesion: &str, objetivo: ObjetivoWeb) {
        self.sesiones.insert(sesion.to_string(), objetivo);
    }

    /// Fija el frame principal de la pestana.
    pub fn fijar_marco_principal(&mut self, frame_id: &str) {
        self.marco_principal = Some(frame_id.to_string());
    }

    /// Anota un objetivo que se acoplo tarde (hay que reenviarlo).
    pub fn anotar_objetivo_tarde(&mut self, target: &str, sesion: Option<String>) {
        self.objetivos_tarde.push((target.to_string(), sesion));
    }

    /// Que se puede hacer con un frame.
    pub fn acceso(&self, frame_id: &str) -> Acceso {
        match self.marcos.get(frame_id) {
            None => Acceso::NoDisponible,
            Some(marco) if marco.extension => Acceso::Extension,
            Some(_) => Acceso::Frame,
        }
    }

    /// El frame raiz de una sesion (o de la pestana si no hay sesion).
    pub fn frame_raiz(&self, sesion: Option<&str>) -> Option<String> {
        match sesion {
            None => self.marco_principal.clone(),
            Some(sesion) => self
                .sesiones
                .get(sesion)
                .and_then(|objetivo| objetivo.frame_raiz.clone()),
        }
    }

    /// Comprueba un frame para la sesion de la llamada.
    pub fn comprobar_frame(&self, frame_id: &str, sesion: Option<&str>) -> Result<(), Motivo> {
        let encaja = match self.marcos.get(frame_id) {
            Some(marco) => marco.sesion.as_deref() == sesion,
            None => false,
        };
        if !encaja && self.acceso(frame_id) != Acceso::Extension {
            return Err(Motivo::FrameNoDisponible);
        }
        match self.acceso(frame_id) {
            Acceso::Frame => Ok(()),
            Acceso::Extension => Err(Motivo::FrameDeExtension),
            Acceso::NoDisponible => Err(Motivo::FrameNoDisponible),
        }
    }

    /// Comprueba el objetivo de una accion con objetivo (subir un fichero).
    pub fn comprobar_objetivo(
        &self,
        sesion: Option<&str>,
        frame_id: Option<&str>,
    ) -> Result<(), Motivo> {
        if let Some(sesion) = sesion {
            if !self.sesiones.contains_key(sesion) {
                return Err(Motivo::SesionNoVerificada);
            }
        }
        let objetivo = frame_id
            .map(str::to_owned)
            .or_else(|| self.frame_raiz(sesion));
        if let Some(frame) = objetivo {
            self.comprobar_frame(&frame, sesion)?;
        }
        Ok(())
    }

    /// Verifica una llamada antes de ejecutarla.
    ///
    /// Devuelve como se despacha. Si el estado no es `Armado`, se rechaza
    /// SIEMPRE (fallo cerrado).
    pub fn verificar_llamada(
        &mut self,
        metodo: &str,
        sesion: Option<&str>,
        frame_id: Option<&str>,
    ) -> Result<Despacho, Motivo> {
        if self.estado != EstadoArmado::Armado {
            return Err(Motivo::SinArmar);
        }
        if let Some(sesion) = sesion {
            if !self.sesiones.contains_key(sesion) {
                return Err(Motivo::SesionNoVerificada);
            }
        }
        let frame = frame_id
            .map(str::to_owned)
            .or_else(|| self.frame_raiz(sesion));
        if let Some(frame) = frame.as_deref() {
            self.comprobar_frame(frame, sesion)?;
        }
        match metodo {
            "Page.enable" => Ok(Despacho::ReprocesarObjetivosWeb {
                objetivos: self.objetivos_tarde.clone(),
            }),
            "Runtime.enable" => Ok(Despacho::ReHabilitar),
            "Page.getFrameTree" => Ok(Despacho::Enviar(Poste::Arbol)),
            "DOM.getNodeForLocation" => Ok(Despacho::Enviar(Poste::Impacto)),
            _ => match frame {
                Some(frame) => Ok(Despacho::Enviar(Poste::Frame(frame))),
                None => Ok(Despacho::Enviar(Poste::Ninguno)),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marco(sesion: Option<&str>, extension: bool) -> Marco {
        Marco {
            padre: None,
            sesion: sesion.map(str::to_string),
            url: Some("https://ejemplo.test/".to_string()),
            origen: "https://ejemplo.test".to_string(),
            extension,
            rev: 1,
        }
    }

    fn armada() -> Autoridad {
        let mut autoridad = Autoridad::nueva();
        autoridad.armar();
        autoridad.registrar_marco("f1", marco(Some("s1"), false));
        autoridad.registrar_sesion(
            "s1",
            ObjetivoWeb {
                target: "t1".to_string(),
                frame_raiz: Some("f1".to_string()),
            },
        );
        autoridad.fijar_marco_principal("f1");
        autoridad
    }

    #[test]
    fn sin_armar_se_rechaza_todo() {
        let mut autoridad = Autoridad::nueva();
        assert_eq!(autoridad.estado(), EstadoArmado::SinPreparar);
        assert_eq!(
            autoridad.verificar_llamada("Runtime.evaluate", Some("s1"), None),
            Err(Motivo::SinArmar)
        );
    }

    #[test]
    fn armar_devuelve_los_mensajes_en_orden() {
        let mut autoridad = Autoridad::nueva();
        let mensajes = autoridad.armar();
        assert_eq!(mensajes[0], "Target.setAutoAttach");
        assert_eq!(mensajes[3], "Page.getFrameTree");
        assert_eq!(autoridad.estado(), EstadoArmado::Armado);
    }

    #[test]
    fn la_extension_se_arma_diferida_y_sigue_cerrada() {
        let mut autoridad = Autoridad::nueva();
        autoridad.armar_extension();
        assert_eq!(autoridad.estado(), EstadoArmado::ExtensionDiferido);
        assert_eq!(
            autoridad.verificar_llamada("Runtime.evaluate", None, None),
            Err(Motivo::SinArmar)
        );
    }

    #[test]
    fn un_frame_ajeno_a_la_sesion_no_se_toca() {
        let autoridad = armada();
        assert_eq!(
            autoridad.comprobar_frame("f1", Some("otra")),
            Err(Motivo::FrameNoDisponible)
        );
        assert_eq!(autoridad.comprobar_frame("f1", Some("s1")), Ok(()));
    }

    #[test]
    fn un_frame_que_no_existe_no_se_toca() {
        let autoridad = armada();
        assert_eq!(
            autoridad.comprobar_frame("fantasma", Some("s1")),
            Err(Motivo::FrameNoDisponible)
        );
    }

    #[test]
    fn un_frame_de_extension_tiene_su_propio_motivo() {
        let mut autoridad = armada();
        autoridad.registrar_marco("fx", marco(Some("s1"), true));
        assert_eq!(
            autoridad.comprobar_frame("fx", Some("s1")),
            Err(Motivo::FrameDeExtension)
        );
    }

    #[test]
    fn una_sesion_no_verificada_se_rechaza() {
        let mut autoridad = armada();
        assert_eq!(
            autoridad.verificar_llamada("Runtime.evaluate", Some("inventada"), None),
            Err(Motivo::SesionNoVerificada)
        );
        assert_eq!(
            autoridad.comprobar_objetivo(Some("inventada"), None),
            Err(Motivo::SesionNoVerificada)
        );
    }

    #[test]
    fn la_llamada_verificada_se_despacha_con_su_poste() {
        let mut autoridad = armada();
        let despacho = autoridad
            .verificar_llamada("Runtime.evaluate", Some("s1"), None)
            .expect("despacho");
        assert_eq!(despacho, Despacho::Enviar(Poste::Frame("f1".to_string())));
    }

    #[test]
    fn el_objetivo_verificado_necesita_su_sesion() {
        let mut autoridad = armada();
        autoridad.anotar_objetivo_tarde("t2", None);
        let despacho = autoridad
            .verificar_llamada("Page.enable", Some("s1"), None)
            .expect("despacho");
        assert_eq!(
            despacho,
            Despacho::ReprocesarObjetivosWeb {
                objetivos: vec![("t2".to_string(), None)]
            }
        );
    }
}
