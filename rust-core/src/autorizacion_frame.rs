// ! Authorization per frame: the agent can only act on a frame that the
// ! engine has ARMED and belongs to the call session.
//!
//! ORIGEN (campaña de ingeniería inversa, tanda 3): `anomalyco/opencode-rune`,
//! `apps/browser-engine/src/frame_authority.rs` — `ArmState`, `Frame`,
//! `WebTarget`, `Access`, `check_frame`, `verify_typed_call`, `arm`.
//! DESTINO: `rust-core/src/tool_policy.rs`.
//!
// ! THE IDEA (what is transplanted):
//!
// ! * **ARM before acting**: a tab must be armed (for one
// !   explicit action) before the engine executes anything on it. If it is not
// !   armed, the call is REJECTED: the gate is fault closed.
// ! * **Session rules**: a frame belongs to a session; a call made
// !   in another session you cannot touch that frame (if you could, the agent
// !   I would write in the tab that it is not).
// ! * **Extension pages are left out**: an extension frame is
// !   distinguishes and rejects itself for its own reason.
// ! * **Verified objective**: a file upload (or any action with
// !   objective) requires that the session has been verified by the engine.
//!
//! ESTE MODULO NO EDITA `tool_policy.rs`: es pieza propia; el modulo
// ! shared the flame.

use std::collections::HashMap;

// / What can be done with a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Acceso {
    // / Normal Frame: you can act on it.
    Frame,
    // /Frame of a page extension: not touched.
    Extension,
    // / The engine does not know it (or it does not fit the session).
    NoDisponible,
}

// / Unarmed status of a tab.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum EstadoArmado {
    // / Navy: you can act.
    Armado,
    // / It is an extension page: it is waiting (error closed).
    ExtensionDiferido,
    // / Unprepared: everything is rejected.
    #[default]
    SinPreparar,
}

// / A frame of the eyelash tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marco {
    // /Frame parent, if it has one.
    pub padre: Option<String>,
    // / Session to which it belongs.
    pub sesion: Option<String>,
    /// URL committeada.
    pub url: Option<String>,
    // / Origin (schema + domain).
    pub origen: String,
    // / If it is an extension page.
    pub extension: bool,
    // / Frame revision (changes with each navigation).
    pub rev: u64,
}

// / A web target verified by the engine (a session with its root frame).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjetivoWeb {
    // /Target of the objective.
    pub target: String,
    // / Frame root of the target.
    pub frame_raiz: Option<String>,
}

// / Why an action is rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motivo {
    // / The tab is not armed: nothing is executed.
    SinArmar,
    // / The frame is one page long.
    FrameDeExtension,
    // / The engine does not know that frame or it does not belong to the session.
    FrameNoDisponible,
    // / The session has not been verified by the engine.
    SesionNoVerificada,
}

// / What to do after a verified call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Poste {
    // / Nothing else is needed.
    Ninguno,
    // / The frame must still be alive when the response arrives.
    Frame(String),
    /// El `objectId` devuelto pasa a ser utilizable en esta sesion.
    Resolver(String),
    // / You have to check the frame where the user clicked.
    Impacto,
    // / You have to read the frame tree.
    Arbol,
}

// / How the call is dispatched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Despacho {
    // / Send the call to the engine, with whatever needs to be checked later.
    Enviar(Poste),
    // / Resubmit web targets that were docked late.
    ReprocesarObjetivosWeb {
        // / Pairs (target, session).
        objetivos: Vec<(String, Option<String>)>,
    },
    // / Re-enable runtime.
    ReHabilitar,
}

// / The authority of the engine over the frames of a tab.
#[derive(Debug, Default)]
pub struct Autoridad {
    estado: EstadoArmado,
    marcos: HashMap<String, Marco>,
    sesiones: HashMap<String, ObjetivoWeb>,
    marco_principal: Option<String>,
    objetivos_tarde: Vec<(String, Option<String>)>,
}

impl Autoridad {
    // / New authority: unassembled (everything is rejected).
    pub fn nueva() -> Self {
        Self {
            estado: EstadoArmado::SinPreparar,
            marcos: HashMap::new(),
            sesiones: HashMap::new(),
            marco_principal: None,
            objetivos_tarde: Vec::new(),
        }
    }

    // / unarmed status.
    pub fn estado(&self) -> EstadoArmado {
        self.estado
    }

    // / Arm the tab: you must activate the auto-attach, the page and the
    // / runtime, and read the frame tree. Returns existing messages
    // / to send to the engine, in order.
    pub fn armar(&mut self) -> Vec<String> {
        self.estado = EstadoArmado::Armado;
        vec![
            "Target.setAutoAttach".to_string(),
            "Page.enable".to_string(),
            "Runtime.enable".to_string(),
            "Page.getFrameTree".to_string(),
        ]
    }

    // / Create an extension page: only the page and the runtime (without
    // /auto-attach), and stays on deferred until the tab is rooted
    // /commit a non-extension URL.
    pub fn armar_extension(&mut self) -> Vec<String> {
        self.estado = EstadoArmado::ExtensionDiferido;
        vec!["Page.enable".to_string(), "Runtime.enable".to_string()]
    }

    // / Register a frame of the tree.
    pub fn registrar_marco(&mut self, frame_id: &str, marco: Marco) {
        self.marcos.insert(frame_id.to_string(), marco);
    }

    // / Registers a web target verified by the engine.
    pub fn registrar_sesion(&mut self, sesion: &str, objetivo: ObjetivoWeb) {
        self.sesiones.insert(sesion.to_string(), objetivo);
    }

    // / Sets the main frame of the tab.
    pub fn fijar_marco_principal(&mut self, frame_id: &str) {
        self.marco_principal = Some(frame_id.to_string());
    }

    // / Write down a target that was attached late (it must be resubmitted).
    pub fn anotar_objetivo_tarde(&mut self, target: &str, sesion: Option<String>) {
        self.objetivos_tarde.push((target.to_string(), sesion));
    }

    // / What can be done with a frame.
    pub fn acceso(&self, frame_id: &str) -> Acceso {
        match self.marcos.get(frame_id) {
            None => Acceso::NoDisponible,
            Some(marco) if marco.extension => Acceso::Extension,
            Some(_) => Acceso::Frame,
        }
    }

    // / The root frame of a session (or of the tab if there is no session).
    pub fn frame_raiz(&self, sesion: Option<&str>) -> Option<String> {
        match sesion {
            None => self.marco_principal.clone(),
            Some(sesion) => self
                .sesiones
                .get(sesion)
                .and_then(|objetivo| objetivo.frame_raiz.clone()),
        }
    }

    // / Checks a frame for the call session.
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

    // / Checks the objective of an action with objective (upload a file).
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

    // / Verifies a call before executing it.
    ///
    /// Devuelve como se despacha. Si el estado no es `Armado`, se rechaza
    // / ALWAYS (closed fault).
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

# [cfg(test)]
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

    # [test]
    fn sin_armar_se_rechaza_todo() {
        let mut autoridad = Autoridad::nueva();
        assert_eq!(autoridad.estado(), EstadoArmado::SinPreparar);
        assert_eq!(
            autoridad.verificar_llamada("Runtime.evaluate", Some("s1"), None),
            Err(Motivo::SinArmar)
        );
    }

    # [test]
    fn armar_devuelve_los_mensajes_en_orden() {
        let mut autoridad = Autoridad::nueva();
        let mensajes = autoridad.armar();
        assert_eq!(mensajes[0], "Target.setAutoAttach");
        assert_eq!(mensajes[3], "Page.getFrameTree");
        assert_eq!(autoridad.estado(), EstadoArmado::Armado);
    }

    # [test]
    fn la_extension_se_arma_diferida_y_sigue_cerrada() {
        let mut autoridad = Autoridad::nueva();
        autoridad.armar_extension();
        assert_eq!(autoridad.estado(), EstadoArmado::ExtensionDiferido);
        assert_eq!(
            autoridad.verificar_llamada("Runtime.evaluate", None, None),
            Err(Motivo::SinArmar)
        );
    }

    # [test]
    fn un_frame_ajeno_a_la_sesion_no_se_toca() {
        let autoridad = armada();
        assert_eq!(
            autoridad.comprobar_frame("f1", Some("otra")),
            Err(Motivo::FrameNoDisponible)
        );
        assert_eq!(autoridad.comprobar_frame("f1", Some("s1")), Ok(()));
    }

    # [test]
    fn un_frame_que_no_existe_no_se_toca() {
        let autoridad = armada();
        assert_eq!(
            autoridad.comprobar_frame("fantasma", Some("s1")),
            Err(Motivo::FrameNoDisponible)
        );
    }

    # [test]
    fn un_frame_de_extension_tiene_su_propio_motivo() {
        let mut autoridad = armada();
        autoridad.registrar_marco("fx", marco(Some("s1"), true));
        assert_eq!(
            autoridad.comprobar_frame("fx", Some("s1")),
            Err(Motivo::FrameDeExtension)
        );
    }

    # [test]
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

    # [test]
    fn la_llamada_verificada_se_despacha_con_su_poste() {
        let mut autoridad = armada();
        let despacho = autoridad
            .verificar_llamada("Runtime.evaluate", Some("s1"), None)
            .expect("despacho");
        assert_eq!(despacho, Despacho::Enviar(Poste::Frame("f1".to_string())));
    }

    # [test]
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
