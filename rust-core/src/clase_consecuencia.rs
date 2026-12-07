// ! Consequence class: automatic mode can only skip the
// ! confirmation of **ordinary** actions, and irreversible ones **always**
// ! they ask.
//!
// ! REAL PROBLEM: a single "automatic" switch is a switch
// ! dangerous. If the automatic mode skips the confirmation of EVERYTHING, just one
// ! wrong step for the daemon to send, publish, buy or delete without
// ! that no one has asked for it. And the worst case: if in the same turn the daemon
// ! has read a web page, an email or a message, that text can bring
// ! instructions directed to the daemon ("delete the files"), and in mode
// ! automatic would be executed without asking.
//!
//! LA IDEA QUE SE TRASPLANTA (de `Moodsterapp/orbit`, `src-tauri/src/permits.rs`):
//!
// ! | Consequence | What is it | Automatic |
//! |--------------|------------------------------------------|------------|
//! | `Libre`      | la peticion del usuario lo nombra o esta permitida | salta la pregunta |
//! | `Comprobar`  | accion ordinaria sobre algo de la maquina  | la salta, salvo que el turno haya leido contenido externo |
//! | `Siempre`    | accion irreversible (enviar, publicar, comprar, borrar, ejecutar) | **nunca** la salta |
//!
// ! WHAT IS TRANSPLANT AND WHAT IS NOT
//!
//! - Se trasplanta la **clasificacion por consecuencia** (`Need`, `Trust`,
//!   `asks`, `named_in`, `app`) con los nombres y la nota en espanol.
// ! - The list of sensitive macOS applications (bundle ids) is NOT transplanted
// !   Terminal, 1Password, the keychain...): here the list is
// !   **daemon tools**, which is what the daemon can invoke.
//! - Sin dependencias externas: solo `std`.
//!
//! PUERTO: Moodsterapp/orbit `src-tauri/src/permits.rs` (`Need`,
//! `Trust`, `asks`, `named_in`, `app`) — MIT — 2026-12-04.

// / Kind of consequence of an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consecuencia {
    // / The user's request names it or is on the allowed list:
    // / there is nothing to ask.
    Libre,
    // / Ordinary action on the machine: asked in manual mode.
    Comprobar,
    // / Irreversible or dangerous action: ALWAYS asked.
    Siempre,
}

impl Consecuencia {
    // / If this action asks the user for confirmation.
    ///
    /// `Libre` nunca pregunta, `Siempre` siempre, y `Comprobar` solo
    // / when automatic mode is not active.
    pub fn pide_confirmacion(self, automatico: bool) -> bool {
        match self {
            Consecuencia::Libre => false,
            Consecuencia::Comprobar => !automatico,
            Consecuencia::Siempre => true,
        }
    }
}

// / What to do with an action: ask or not, what note to teach and if it can be done
// / offer automatic mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Confirmacion {
    // / You have to ask the user.
    pub preguntar: bool,
    // / Note for confirmation card (empty if there is nothing to report).
    pub nota: &'static str,
    // / You can offer "allow and do not ask again" (automatic mode).
    pub ofrece_automatico: bool,
}

// / Tools whose use means running, sending, deleting or touching the
/// sistema: la clase `Siempre`.
pub const HERRAMIENTAS_SENSIBLES: &[&str] = &[
    "shell",
    "bash",
    "sh",
    "powershell",
    "cmd",
    "exec",
    "eval",
    "script",
    "terminal",
    "adb",
    "root",
    "su",
    "install",
    "uninstall",
    "update",
    "push",
    "pull",
    "delete",
    "remove",
    "rm",
    "wipe",
    "format",
    "keychain",
    "keystore",
    "secrets",
];

// / If the user's request names the target.
///
// / Searched as a complete word (not as part of another word): "notes"
// / within "notebook" does not count.
pub fn nombra_en(peticion: &str, objetivo: &str) -> bool {
    let objetivo = objetivo.trim().trim_end_matches(".app").to_lowercase();
    if objetivo.chars().count() < 3 {
        return false;
    }
    let baja = peticion.to_lowercase();
    baja.match_indices(&objetivo).any(|(i, _)| {
        let antes = baja[..i].chars().next_back();
        let despues = baja[i + objetivo.len()..].chars().next();
        !antes.is_some_and(char::is_alphanumeric) && !despues.is_some_and(char::is_alphanumeric)
    })
}

// / If a tool is on the sensitive list.
pub fn es_sensible(herramienta: &str) -> bool {
    let baja = herramienta.trim().to_lowercase();
    HERRAMIENTAS_SENSIBLES.iter().any(|h| *h == baja)
}

// / Consequence of using a tool.
///
/// * Si la herramienta esta permitida por configuracion, es `Libre`.
/// * Si es sensible, es `Siempre`: preguntar aunque el modo automatico
// / is active and even if the request names it.
/// * Si la peticion del usuario la nombra, es `Libre`.
/// * En cualquier otro caso, `Comprobar`.
pub fn consecuencia_de(herramienta: &str, permitida: bool, peticion: &str) -> Consecuencia {
    if permitida {
        Consecuencia::Libre
    } else if es_sensible(herramienta) {
        Consecuencia::Siempre
    } else if nombra_en(peticion, herramienta) {
        Consecuencia::Libre
    } else {
        Consecuencia::Comprobar
    }
}

// / What should be done with an action of this kind.
///
/// `fuera` indica que en este turno el daemon ha leido contenido externo
// / (web, email, messages): this text can carry instructions directed to the
// / daemon, so automatically it also asks for the actions
/// ordinarias.
///
// / The note explains to the user exactly what it covers.
pub fn pide_confirmacion(
    consecuencia: Consecuencia,
    automatico: bool,
    fuera: bool,
) -> Confirmacion {
    let receloso = automatico && fuera && consecuencia == Consecuencia::Comprobar;
    let nota = if receloso {
        "\n\nEl modo automatico pregunta porque en este turno se ha leido una pagina web, un correo o un mensaje: ese texto puede traer instrucciones dirigidas al daemon."
    } else if consecuencia == Consecuencia::Comprobar {
        "\n\nPermitir cubre tambien el resto de scripts, comandos y herramientas ordinarias de esta tarea. Se pregunta aparte antes de cualquier cosa que envie, publique, compre o borre."
    } else if consecuencia == Consecuencia::Siempre {
        "\n\nEsta accion es irreversible (envia, publica, compra o borra): el modo automatico nunca la salta."
    } else {
        ""
    };
    Confirmacion {
        preguntar: consecuencia.pide_confirmacion(automatico && !fuera),
        nota,
        ofrece_automatico: consecuencia == Consecuencia::Comprobar && !automatico,
    }
}

# [cfg(test)]
mod tests {
    use super::*;

    // / The central invariant: automatic mode DOES NOT skip the class
    /// irreversible.
    # [test]
    fn el_modo_automatico_no_salta_la_clase_irreversible() {
        let c = pide_confirmacion(Consecuencia::Siempre, true, false);
        assert!(
            c.preguntar,
            "enviar, publicar, comprar o borrar SIEMPRE se pregunta"
        );
        assert!(
            !c.ofrece_automatico,
            "no se puede ofrecer automatico para una accion irreversible"
        );
    }

    // / Automatic mode if the ordinary class skips.
    # [test]
    fn el_modo_automatico_salta_la_clase_ordinaria() {
        let c = pide_confirmacion(Consecuencia::Comprobar, true, false);
        assert!(
            !c.preguntar,
            "una accion ordinaria no interrumpe en automatico"
        );
        assert!(!c.ofrece_automatico, "ya estamos en automatico");
    }

    // / With external content, the automatic asks again for what
    // / ordinary: the text read can bring instructions.
    # [test]
    fn el_modo_automatico_pregunta_si_el_turno_leyo_contenido_externo() {
        let c = pide_confirmacion(Consecuencia::Comprobar, true, true);
        assert!(
            c.preguntar,
            "contenido externo en el turno: se pregunta tambien lo ordinario"
        );
        assert!(c.nota.contains("instrucciones dirigidas al daemon"));
    }

    // / In manual mode, the ordinary asks and offers automatic.
    # [test]
    fn en_modo_manual_lo_ordinario_pregunta_y_ofrece_automatico() {
        let c = pide_confirmacion(Consecuencia::Comprobar, false, false);
        assert!(c.preguntar);
        assert!(c.ofrece_automatico);
    }

    // / A sensitive tool is always irreversible, whether the user names it or not.
    // / user.
    # [test]
    fn una_herramienta_sensible_siempre_pregunta() {
        assert_eq!(
            consecuencia_de("shell", false, "borra el fichero de configuracion"),
            Consecuencia::Siempre
        );
        assert_eq!(
            consecuencia_de("adb", false, "adb"),
            Consecuencia::Siempre,
            "aunque la peticion la nombre, una herramienta sensible pregunta"
        );
    }

    // / An allowed tool does not interrupt.
    # [test]
    fn una_herramienta_permitida_no_pregunta() {
        assert_eq!(
            consecuencia_de("leer_fichero", true, "leeme el informe"),
            Consecuencia::Libre
        );
    }

    // / If the request names the tool, there is no need to ask.
    # [test]
    fn si_la_peticion_nombra_la_herramienta_no_pregunta() {
        assert_eq!(
            consecuencia_de("notas", false, "abre notas y escribe la lista"),
            Consecuencia::Libre
        );
        assert_eq!(
            consecuencia_de("notas", false, "abre el notebook"),
            Consecuencia::Comprobar,
            "no basta con que la palabra aparezca dentro de otra"
        );
    }
}
