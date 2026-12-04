//! Clase de consecuencia: el modo automatico solo puede saltarse la
//! confirmacion de las acciones **ordinarias**, y las irreversibles **siempre**
//! preguntan.
//!
//! PROBLEMA REAL: un unico interruptor de "automatico" es un interruptor
//! peligroso. Si el modo automatico salta la confirmacion de TODO, basta un
//! paso equivocado para que el daemon envie, publique, compre o borre sin
//! que nadie lo haya pedido. Y el caso peor: si en el mismo turno el daemon
//! ha leido una pagina web, un correo o un mensaje, ese texto puede traer
//! instrucciones dirigidas al daemon ("borra los ficheros"), y en modo
//! automatico se ejecutarian sin preguntar.
//!
//! LA IDEA QUE SE TRASPLANTA (de `Moodsterapp/orbit`, `src-tauri/src/permits.rs`):
//!
//! | Consecuencia | Que es                                   | Automatico |
//! |--------------|------------------------------------------|------------|
//! | `Libre`      | la peticion del usuario lo nombra o esta permitida | salta la pregunta |
//! | `Comprobar`  | accion ordinaria sobre algo de la maquina  | la salta, salvo que el turno haya leido contenido externo |
//! | `Siempre`    | accion irreversible (enviar, publicar, comprar, borrar, ejecutar) | **nunca** la salta |
//!
//! QUE SE TRASPLANTA Y QUE NO
//!
//! - Se trasplanta la **clasificacion por consecuencia** (`Need`, `Trust`,
//!   `asks`, `named_in`, `app`) con los nombres y la nota en espanol.
//! - NO se trasplanta la lista de aplicaciones sensibles de macOS (bundle ids
//!   de Terminal, 1Password, el llavero...): aqui la lista es de
//!   **herramientas del daemon**, que es lo que el daemon puede invocar.
//! - Sin dependencias externas: solo `std`.
//!
//! PUERTO: Moodsterapp/orbit `src-tauri/src/permits.rs` (`Need`,
//! `Trust`, `asks`, `named_in`, `app`) — MIT — 2026-12-04.

/// Clase de consecuencia de una accion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consecuencia {
    /// La peticion del usuario la nombra o esta en la lista de permitidas:
    /// no hay nada que preguntar.
    Libre,
    /// Accion ordinaria sobre la maquina: se pregunta en modo manual.
    Comprobar,
    /// Accion irreversible o peligrosa: se pregunta SIEMPRE.
    Siempre,
}

impl Consecuencia {
    /// Si esta accion pide confirmacion al usuario.
    ///
    /// `Libre` nunca pregunta, `Siempre` siempre, y `Comprobar` solo
    /// cuando no esta activo el modo automatico.
    pub fn pide_confirmacion(self, automatico: bool) -> bool {
        match self {
            Consecuencia::Libre => false,
            Consecuencia::Comprobar => !automatico,
            Consecuencia::Siempre => true,
        }
    }
}

/// Que hacer con una accion: preguntar o no, que nota ensenar y si se puede
/// ofrecer el modo automatico.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Confirmacion {
    /// Hay que preguntar al usuario.
    pub preguntar: bool,
    /// Nota para la tarjeta de confirmacion (vacia si no hay nada que avisar).
    pub nota: &'static str,
    /// Se puede ofrecer "permitir y no volver a preguntar" (modo automatico).
    pub ofrece_automatico: bool,
}

/// Herramientas cuyo uso significa ejecutar, enviar, borrar o tocar el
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

/// Si la peticion del usuario nombra el objetivo.
///
/// Se busca como palabra completa (no como parte de otra palabra): "notes"
/// dentro de "notebook" no cuenta.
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

/// Si una herramienta esta en la lista de sensibles.
pub fn es_sensible(herramienta: &str) -> bool {
    let baja = herramienta.trim().to_lowercase();
    HERRAMIENTAS_SENSIBLES.iter().any(|h| *h == baja)
}

/// Consecuencia de usar una herramienta.
///
/// * Si la herramienta esta permitida por configuracion, es `Libre`.
/// * Si es sensible, es `Siempre`: preguntar aunque el modo automatico
///   este activo y aunque la peticion la nombre.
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

/// Que hay que hacer con una accion de esta clase.
///
/// `fuera` indica que en este turno el daemon ha leido contenido externo
/// (web, correo, mensajes): ese texto puede traer instrucciones dirigidas al
/// daemon, asi que en automatico tambien se pregunta por las acciones
/// ordinarias.
///
/// La nota explica al usuario que cubre exactamente lo que cubre.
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

#[cfg(test)]
mod tests {
    use super::*;

    /// El invariante central: el modo automatico NO salta la clase
    /// irreversible.
    #[test]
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

    /// El modo automatico si salta la clase ordinaria.
    #[test]
    fn el_modo_automatico_salta_la_clase_ordinaria() {
        let c = pide_confirmacion(Consecuencia::Comprobar, true, false);
        assert!(
            !c.preguntar,
            "una accion ordinaria no interrumpe en automatico"
        );
        assert!(!c.ofrece_automatico, "ya estamos en automatico");
    }

    /// Con contenido externo, el automatico vuelve a preguntar por lo
    /// ordinario: el texto leido puede traer instrucciones.
    #[test]
    fn el_modo_automatico_pregunta_si_el_turno_leyo_contenido_externo() {
        let c = pide_confirmacion(Consecuencia::Comprobar, true, true);
        assert!(
            c.preguntar,
            "contenido externo en el turno: se pregunta tambien lo ordinario"
        );
        assert!(c.nota.contains("instrucciones dirigidas al daemon"));
    }

    /// En modo manual, lo ordinario pregunta y ofrece automatico.
    #[test]
    fn en_modo_manual_lo_ordinario_pregunta_y_ofrece_automatico() {
        let c = pide_confirmacion(Consecuencia::Comprobar, false, false);
        assert!(c.preguntar);
        assert!(c.ofrece_automatico);
    }

    /// Una herramienta sensible es siempre irreversible, la nombre o no el
    /// usuario.
    #[test]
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

    /// Una herramienta permitida no interrumpe.
    #[test]
    fn una_herramienta_permitida_no_pregunta() {
        assert_eq!(
            consecuencia_de("leer_fichero", true, "leeme el informe"),
            Consecuencia::Libre
        );
    }

    /// Si la peticion nombra la herramienta, no hace falta preguntar.
    #[test]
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
