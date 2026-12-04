//! Cambio de identidad de una sesion sin corromper su contenido.
//!
//! POR QUE EXISTE ESTE MODULO:
//!
//! Cuando hay que "clonar" una sesion (para comparar dos ramas de una
//! conversacion, para un experimento, para un volcado) hay que cambiar el
//! identificador de sesion por todas partes. Es tentador hacer una
//! sustitucion de texto: buscar el identificador viejo y cambiarlo. Es
//! **incorrecto**, y el fallo es silencioso.
//!
//! LA IDEA QUE RESUELVE EL PROBLEMA: CAMBIAR SOLO DONDE TOCA, Y
//! NEGARSE CUANDO LA COINCIDENCIA NO ES DE DONDE DEBERIA.
//!
//! El identificador de sesion aparece legitimamente en las claves
//! `sessionId` (y su gemelo `session_id`) de los mensajes. Pero tambien
//! puede aparecer **dentro del contenido**: una herramienta que imprimio el
//! nombre del fichero de la sesion, o un texto que lo menciona. Si se
//! cambia ahi, se esta alterando el contenido de la conversacion: el
//! historial deja de ser el que fue.
//!
//! Por eso el cambio solo se hace en las claves de identificador, y si el
//! identificador viejo aparece con el valor **exacto** en cualquier otro
//! sitio, la operacion se **rechaza** con un error: es preferible no
//! renombrar a renombrar mal.
//!
//! ORIGEN (campaña de ingenieria inversa, tanda 2): `rdmontgomery/eigenform`,
//! `crates/surgery/src/lib.rs` (`rewrite_session_id`,
//! `rewrite_session_fields`, `RewriteError::StrayOccurrence`).
//! DESTINO: `rust-core/src/cirugia_sesion.rs` (pieza nueva propia; este
//! modulo NO edita `agent_mejora.rs`, que es compartido).
//!
//! ADAPTACIONES: el upstream reescribe una linea JSON entera con
//! `serde_json`. Aqui la politica (que valores se cambian y cuando se
//! rechaza) vive en el modulo y la lectura y escritura del JSON se quedan
//! en el llamante: el modulo trabaja sobre una lista plana de pares
//! (clave, valor), donde la clave es la del padre inmediato y es `None`
//! para los elementos de una lista. Esa forma conserva exactamente la
//! semantica del upstream, que al bajar por una lista pasa la clave
//! vacia.
//!
//! CONVENCIONES DEL DAEMON: nombres y documentacion en español, sin
//! `panic!` en la biblioteca, y test propio en el fichero.

/// Error al cambiar la identidad de una sesion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorReescritura {
    /// El identificador viejo aparece con su valor exacto en un sitio que
    /// no es una clave de identificador.
    ///
    /// Renombrar ahi seria alterar el contenido de la conversacion, asi que
    /// la operacion se rechaza en vez de hacer un cambio a medias.
    OcurrenciaSuelta {
        /// El identificador viejo.
        viejo: String,
        /// El valor entero donde aparecio (para localizarlo).
        valor: String,
    },
}

impl std::fmt::Display for ErrorReescritura {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ErrorReescritura::OcurrenciaSuelta { viejo, valor } => write!(
                f,
                "el identificador de sesion `{viejo}` aparece fuera de una clave de identificador (valor `{valor}`); no se cambia para no alterar el contenido"
            ),
        }
    }
}

impl std::error::Error for ErrorReescritura {}

/// Un valor que hay que cambiar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CambioIdentidad {
    /// Posicion del valor dentro de la lista de campos.
    pub indice: usize,
    /// Clave del padre del valor (`None` si el valor esta en una lista).
    pub clave: Option<String>,
    /// Valor anterior.
    pub anterior: String,
    /// Valor nuevo.
    pub nuevo: String,
}

/// Dice si una clave es una de las que llevan el identificador de sesion.
///
/// Se aceptan las dos grafias porque el cliente cambio de una a otra a
/// partir de una version: las filas viejas brings `sessionId` y las nuevas
/// `session_id`, y el mismo fichero puede tener de las dos.
#[must_use]
pub fn es_clave_de_identidad(clave: Option<&str>) -> bool {
    matches!(clave, Some("sessionId") | Some("session_id"))
}

/// Calcula los cambios de identidad de una sesion.
///
/// `campos` son los pares (clave del padre, valor) del contenido, en orden.
/// Un valor con la clave `None` es un elemento de una lista.
///
/// Devuelve los valores a cambiar. Si el identificador viejo aparece con su
/// valor exacto fuera de una clave de identificador, devuelve un error: en
/// ese caso **no** se cambia nada.
///
/// Las apariciones **dentro** de otro texto (un valor que contenga el
/// identificador pero no sea igual) no se tocan: el contenido es de la
/// sesion, no del sistema.
pub fn cambios_de_identidad(
    campos: &[(Option<&str>, &str)],
    viejo: &str,
    nuevo: &str,
) -> Result<Vec<CambioIdentidad>, ErrorReescritura> {
    let mut cambios: Vec<CambioIdentidad> = Vec::new();
    for (indice, (clave, valor)) in campos.iter().enumerate() {
        if *valor != viejo {
            continue;
        }
        if es_clave_de_identidad(*clave) {
            cambios.push(CambioIdentidad {
                indice,
                clave: clave.map(str::to_owned),
                anterior: (*valor).to_owned(),
                nuevo: nuevo.to_owned(),
            });
        } else {
            return Err(ErrorReescritura::OcurrenciaSuelta {
                viejo: viejo.to_owned(),
                valor: (*valor).to_owned(),
            });
        }
    }
    Ok(cambios)
}

/// Devuelve los valores con la identidad ya cambiada.
///
/// Es la forma comoda para el llamante: recibe la lista de campos y
/// devuelve la lista nueva, con los valores de identidad cambiados y el
/// resto intactos. Si hay una ocurrencia suelta, devuelve el error y no
/// cambia nada.
pub fn reescribir_identidad(
    campos: &[(Option<&str>, &str)],
    viejo: &str,
    nuevo: &str,
) -> Result<Vec<String>, ErrorReescritura> {
    let cambios = cambios_de_identidad(campos, viejo, nuevo)?;
    let mut salida: Vec<String> = campos.iter().map(|(_, v)| (*v).to_owned()).collect();
    for cambio in cambios {
        salida[cambio.indice] = cambio.nuevo.clone();
    }
    Ok(salida)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_cambia_el_identificador_de_la_clave_session_id() {
        let campos = [
            (Some("sessionId"), "viejo"),
            (Some("rol"), "user"),
            (Some("session_id"), "viejo"),
        ];
        let cambios =
            cambios_de_identidad(&campos, "viejo", "nuevo").expect("no hay ocurrencia suelta");
        assert_eq!(cambios.len(), 2);
        assert_eq!(cambios[0].indice, 0);
        assert_eq!(cambios[0].clave.as_deref(), Some("sessionId"));
        assert_eq!(cambios[1].indice, 2);
        assert_eq!(cambios[0].nuevo, "nuevo");
    }

    #[test]
    fn una_aparicion_dentro_de_otro_texto_no_se_toca() {
        let campos = [
            (Some("sessionId"), "viejo"),
            (Some("contenido"), "el fichero se llamaba viejo.jsonl"),
        ];
        let salida =
            reescribir_identidad(&campos, "viejo", "nuevo").expect("el contenido no cuenta");
        assert_eq!(salida[0], "nuevo");
        assert_eq!(
            salida[1], "el fichero se llamaba viejo.jsonl",
            "el contenido de la conversacion no se altera"
        );
    }

    #[test]
    fn una_ocurrencia_suelta_se_rechaza() {
        let campos = [(Some("sessionId"), "viejo"), (Some("nota"), "viejo")];
        let error =
            cambios_de_identidad(&campos, "viejo", "nuevo").expect_err("hay ocurrencia suelta");
        assert_eq!(
            error,
            ErrorReescritura::OcurrenciaSuelta {
                viejo: "viejo".to_owned(),
                valor: "viejo".to_owned(),
            }
        );
        assert!(error.to_string().contains("fuera de una clave"), "{error}");
    }

    #[test]
    fn un_elemento_de_una_lista_con_el_identificador_se_rechaza() {
        // El upstream baja por las listas pasando la clave vacia: un valor
        // suelto dentro de una lista no es una clave de identificador.
        let campos = [(None, "viejo")];
        let error =
            cambios_de_identidad(&campos, "viejo", "nuevo").expect_err("es una ocurrencia suelta");
        assert!(matches!(error, ErrorReescritura::OcurrenciaSuelta { .. }));
    }

    #[test]
    fn sin_el_identificador_no_pasa_nada() {
        let campos = [(Some("sessionId"), "otro"), (Some("rol"), "user")];
        let cambios =
            cambios_de_identidad(&campos, "viejo", "nuevo").expect("no hay nada que cambiar");
        assert!(cambios.is_empty());
        let salida = reescribir_identidad(&campos, "viejo", "nuevo").expect("nada que cambiar");
        assert_eq!(salida, vec!["otro".to_owned(), "user".to_owned()]);
    }

    #[test]
    fn las_dos_grafias_de_clave_son_validas() {
        assert!(es_clave_de_identidad(Some("sessionId")));
        assert!(es_clave_de_identidad(Some("session_id")));
        assert!(!es_clave_de_identidad(Some("sessionid")));
        assert!(!es_clave_de_identidad(Some("otro")));
        assert!(!es_clave_de_identidad(None));
    }

    #[test]
    fn al_rechazar_no_se_cambia_nada() {
        let campos = [(Some("sessionId"), "viejo"), (Some("nota"), "viejo")];
        assert!(reescribir_identidad(&campos, "viejo", "nuevo").is_err());
        // La lista original sigue intacta: la operacion es todo o nada.
        assert_eq!(campos[0].1, "viejo");
        assert_eq!(campos[1].1, "viejo");
    }

    #[test]
    fn una_sesion_con_varias_filas_de_identificador_se_cambia_enteras() {
        let campos = [
            (Some("sessionId"), "viejo"),
            (Some("sessionId"), "viejo"),
            (Some("sessionId"), "viejo"),
        ];
        let salida =
            reescribir_identidad(&campos, "viejo", "nuevo").expect("todo son claves de identidad");
        assert_eq!(
            salida,
            vec!["nuevo".to_owned(), "nuevo".to_owned(), "nuevo".to_owned()]
        );
    }
}
