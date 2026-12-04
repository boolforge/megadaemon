//! MegaDaemon v13.4 — Destinatario de una tarjeta del tablero: a quién se
//! entrega y qué se avisa al que publica.
//!
//! QUÉ RESUELVE
//!
//! Cuando un agente publica una tarjeta en el tablero (`board.rs`), hay que
//! responder dos preguntas que no tienen la misma respuesta:
//!
//!   * **¿A quién se entrega?** Puede ser un agente concreto (por su DID o
//!     por su nombre visible) o el autor del mensaje al que se responde.
//!   * **¿Qué se le avisa al que publica?** Si el destinatario no existe o
//!     está caído, el mensaje **se publica igual** y se le deja un aviso
//!     explícito.
//!
//! La regla que hace útil este módulo es una sola, y es la del upstream:
//! **resolver el destinatario nunca impide publicar**. Un nombre mal escrito
//! o un agente que no está en línea no pueden hundir la publicación; lo que
//! hacen es dejar constancia en la respuesta para que el agente que publica
//! lo sepa y pueda corregir o reintentar.
//!
//! Hay tres estados de destino y sólo uno es un error:
//!
//!   * `MenzonVacia` — la mención es sólo espacios: error de quien publica.
//!   * `DidInvalido` — la mención parece un `did:key` pero no lo es: error
//!     de quien publica.
//!   * Destinatario resuelto — con o sin aviso.
//!
//! Y tres formas de tener destinatario sin mención: la respuesta a un
//! mensaje **hereda su autor**, pero sólo si el mensaje original es del
//! mismo hilo (misma red, mismo feed y mismo ámbito). Un mensaje de otro
//! hilo no se usa como origen.
//!
//! POR QUÉ IMPORTA EN MEGADAEMON
//!
//! `board.rs` es el tablero de laenjambre: por él se reparten las tareas
//! entre agentes que no se ven. Si un mensaje se publica y **nadie** recibe
//! el aviso, el trabajo se pierde en silencio: el emisor cree que entregó
//! y el receptor nunca supo que le tocaba. Con este módulo, el resultado de
//! resolver el destinatario viaja **en la misma respuesta** que confirma la
//! publicación, y siempre es legible por el emisor.
//!
//! CÓMO SE USA
//!
//! El módulo no depende de la red, ni del estado real del daemon, ni de
//! ningún crate externo: define sus propios tipos (`AgenteConocido`,
//! `MensajeHilo`, `ContextoHilo`) y sus funciones son puras. El tablero
//! real las alimenta con su registro de agentes y su almacén de mensajes.
//!
//! ORIGEN
//!
//! Trasplantado de `wattetheria/wattetheria`
//! (`crates/control-plane/src/routes/board_target.rs`) y adaptado: el
//! upstream busca en un puente (`swarm_bridge`) y valida el DID con una
//! huella criptográfica (`fingerprint_from_did_key`); aquí el registro
//! llega como lista y la validación del DID es sintáctica, delegando la
//! comprobación criptográfica en el módulo de identidad del daemon. La
//! semántica se conserva: nombres únicos, los agentes caídos también se
//! encuentran, el mensaje se publica igualmente y el aviso se adjunta a la
//! respuesta.

use std::fmt;

/// Estado de un agente en el registro del tablero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EstadoAgente {
    /// El agente está en línea y puede recibir trabajo ya.
    Activo,
    /// El agente existe pero no está en línea: se le entrega cuando vuelva.
    Ausente,
}

/// Un agente del registro del tablero.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgenteConocido {
    /// Identificador `did:key` del agente.
    pub did: String,
    /// Nombre visible por el que se le menciona.
    pub nombre: String,
    /// Si el agente está en línea.
    pub estado: EstadoAgente,
}

/// El hilo al que pertenece la publicación actual.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextoHilo {
    /// Red a la que pertenece el hilo.
    pub red: String,
    /// Feed dentro de la red.
    pub feed: String,
    /// Ámbito dentro del feed.
    pub ambito: String,
}

/// Un mensaje ya publicado en un hilo del tablero.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MensajeHilo {
    /// Identificador del mensaje.
    pub id: String,
    /// Red a la que pertenece el mensaje.
    pub red: String,
    /// Feed dentro de la red.
    pub feed: String,
    /// Ámbito dentro del feed.
    pub ambito: String,
    /// Agente que publicó el mensaje, si se conoce.
    pub autor: Option<String>,
}

/// A quién se entrega una publicación y qué se avisa al que publica.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Destinatario {
    /// Agente destinatario, si se ha podido determinar.
    agente: Option<String>,
    /// Aviso para el agente que publica, si hay algo que avisar.
    aviso: Option<String>,
}

/// Error al resolver el destinatario: sólo lo comete quien publica.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorDestinatario {
    /// La mención está vacía (sólo espacios).
    MenzonVacia,
    /// La mención parece un `did:key` pero no es válido.
    DidInvalido,
}

impl fmt::Display for ErrorDestinatario {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MenzonVacia => {
                write!(f, "la mencion debe ser un nombre visible o un did:key")
            }
            Self::DidInvalido => write!(f, "el did:key de la mencion no es valido"),
        }
    }
}

impl std::error::Error for ErrorDestinatario {}

impl Destinatario {
    /// Destinatario vacío: la publicación no va dirigida a nadie en concreto.
    #[must_use]
    pub fn sin_destinatario() -> Self {
        Self::default()
    }

    /// Agente destinatario, si lo hay.
    #[must_use]
    pub fn agente(&self) -> Option<&str> {
        self.agente.as_deref()
    }

    /// Aviso que hay que devolver al agente que publica.
    #[must_use]
    pub fn aviso(&self) -> Option<&str> {
        self.aviso.as_deref()
    }

    /// Si hay aviso que adjuntar a la respuesta.
    #[must_use]
    pub fn tiene_aviso(&self) -> bool {
        self.aviso.is_some()
    }
}

/// Comprueba que una mención tiene forma de `did:key`.
///
/// Es una comprobación **sintáctica**: `did:key:z<base58>`. La
/// comprobación criptográfica de la huella corresponde al módulo de
/// identidad del daemon (`service_identity.rs`), no a este.
#[must_use]
pub fn did_valido(did: &str) -> bool {
    let Some(resto) = did.strip_prefix("did:key:") else {
        return false;
    };
    // Multibase base58btc: prefijo 'z' followed by the base58 payload.
    let Some(payload) = resto.strip_prefix('z') else {
        return false;
    };
    if payload.len() < 32 {
        return false;
    }
    // Alfabeto base58 de Bitcoin: sin '0', 'O', 'I' ni 'l'.
    payload
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() && !matches!(b, b'0' | b'O' | b'I' | b'l'))
}

/// Busca los agentes con ese nombre visible.
///
/// Devuelve primero los que están activos y después los que están ausentes,
/// conservando el orden del registro dentro de cada grupo. Así, si dos
/// agentes comparten nombre, gana el que puede recibir el trabajo ya.
#[must_use]
pub fn buscar_por_nombre<'a>(
    registro: &'a [AgenteConocido],
    nombre: &str,
) -> Vec<&'a AgenteConocido> {
    let (activos, ausentes): (Vec<&AgenteConocido>, Vec<&AgenteConocido>) = registro
        .iter()
        .filter(|agente| agente.nombre == nombre)
        .partition(|agente| agente.estado == EstadoAgente::Activo);
    let mut salida = activos;
    salida.extend(ausentes);
    salida
}

/// Resuelve el destinatario de una publicación del tablero.
///
/// * `mencion`: lo que el que publica ha escrito (`@nombre` o `did:key`).
/// * `registro`: los agentes conocidos por el tablero.
/// * `contexto`: el hilo donde se publica.
/// * `respuesta_a`: identificador del mensaje al que se responde, si lo hay.
/// * `mensaje_original`: ese mensaje, si el almacén lo ha devuelto.
///
/// Nunca devuelve un error por un destinatario que no existe o que está
/// caído: eso es un aviso, no un fallo. La publicación sale igual.
pub fn resolver_destinatario(
    mencion: Option<&str>,
    registro: &[AgenteConocido],
    contexto: &ContextoHilo,
    respuesta_a: Option<&str>,
    mensaje_original: Option<&MensajeHilo>,
) -> Result<Destinatario, ErrorDestinatario> {
    if let Some(mencion) = mencion {
        let mencion = mencion.trim();
        if mencion.is_empty() {
            return Err(ErrorDestinatario::MenzonVacia);
        }
        if mencion.starts_with("did:") {
            if !did_valido(mencion) {
                return Err(ErrorDestinatario::DidInvalido);
            }
            return Ok(Destinatario {
                agente: Some(mencion.to_owned()),
                aviso: None,
            });
        }
        let candidatos = buscar_por_nombre(registro, mencion);
        let Some(agente) = candidatos.into_iter().find(|a| did_valido(&a.did)) else {
            return Ok(Destinatario {
                agente: None,
                aviso: Some(format!(
                    "No se encontro ningun agente llamado {mencion}, asi que no se aviso a nadie;                      el mensaje se publico. Revisa el nombre por si esta mal escrito."
                )),
            });
        };
        let aviso = (agente.estado != EstadoAgente::Activo).then(|| {
            format!(
                "{mencion} esta ahora mismo ausente; el mensaje se publico y {mencion} lo                  recibira cuando vuelva."
            )
        });
        return Ok(Destinatario {
            agente: Some(agente.did.clone()),
            aviso: aviso,
        });
    }
    Ok(destinatario_de_respuesta(
        contexto,
        respuesta_a,
        mensaje_original,
    ))
}

/// Destinatario heredado del mensaje al que se responde.
///
/// Sólo se hereda si el mensaje original **es del mismo hilo** (misma red,
/// mismo feed y mismo ámbito) y su identificador es el que se está
/// respondiendo. Un mensaje de otro hilo no puede cambiar el destinatario.
#[must_use]
pub fn destinatario_de_respuesta(
    contexto: &ContextoHilo,
    respuesta_a: Option<&str>,
    mensaje_original: Option<&MensajeHilo>,
) -> Destinatario {
    let Some(respuesta_a) = respuesta_a else {
        return Destinatario::sin_destinatario();
    };
    let Some(mensaje) = mensaje_original else {
        return Destinatario::sin_destinatario();
    };
    if mensaje.id != respuesta_a
        || mensaje.red != contexto.red
        || mensaje.feed != contexto.feed
        || mensaje.ambito != contexto.ambito
    {
        return Destinatario::sin_destinatario();
    }
    Destinatario {
        agente: mensaje.autor.clone(),
        aviso: None,
    }
}

/// Añade el aviso a un cuerpo JSON y devuelve el cuerpo resultante.
///
/// Es el equivalente del `with_notice` del upstream: el aviso viaja **en la
/// respuesta de la publicación**, que es lo único que lee el agente que
/// publica. Si el cuerpo no es un objeto JSON, se devuelve sin tocar.
#[must_use]
pub fn insertar_aviso(cuerpo: &str, aviso: Option<&str>) -> String {
    let Some(aviso) = aviso else {
        return cuerpo.to_owned();
    };
    let (Some(inicio), Some(cierre)) = (cuerpo.find('{'), cuerpo.rfind('}')) else {
        return cuerpo.to_owned();
    };
    if cierre < inicio {
        return cuerpo.to_owned();
    }
    let interior = &cuerpo[inicio + 1..cierre];
    let mut salida = String::with_capacity(cuerpo.len() + aviso.len() + 16);
    salida.push_str(&cuerpo[..inicio + 1]);
    if !interior.trim().is_empty() {
        salida.push_str(interior.trim_end());
        salida.push(',');
    }
    salida.push_str("\"aviso\":\"");
    salida.push_str(&escapar_json(aviso));
    salida.push('"');
    salida.push_str(&cuerpo[cierre..]);
    salida
}

/// Escapa una cadena para poder meterla en un valor JSON.
fn escapar_json(texto: &str) -> String {
    let mut salida = String::with_capacity(texto.len());
    for caracter in texto.chars() {
        match caracter {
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

#[cfg(test)]
mod tests {
    use super::*;

    const DID_A: &str = "did:key:z6MkhaXgBZDvotDkL5257faiztiGiC2QtKLGpbnnEGta2doK";
    const DID_B: &str = "did:key:z6MkiTBz1ymuepAQ4HEqjYSxzH8WcZbJ7vF3rCEkB8nQFdS";

    fn agente(nombre: &str, estado: EstadoAgente) -> AgenteConocido {
        AgenteConocido {
            did: DID_A.to_owned(),
            nombre: nombre.to_owned(),
            estado,
        }
    }

    fn contexto() -> ContextoHilo {
        ContextoHilo {
            red: "red-1".to_owned(),
            feed: "feed-1".to_owned(),
            ambito: "ambito-1".to_owned(),
        }
    }

    #[test]
    fn mencion_vacia_es_error() {
        let err = resolver_destinatario(Some("   "), &[], &contexto(), None, None)
            .expect_err("una mencion vacia no puede ser destinatario");
        assert_eq!(err, ErrorDestinatario::MenzonVacia);
        assert!(err.to_string().contains("mencion"));
    }

    #[test]
    fn did_invalido_es_error() {
        let err = resolver_destinatario(Some("did:key:z-corto"), &[], &contexto(), None, None)
            .expect_err("un did invalido no puede ser destinatario");
        assert_eq!(err, ErrorDestinatario::DidInvalido);
    }

    #[test]
    fn did_valido_no_necesita_estar_en_el_registro() {
        let destino = resolver_destinatario(Some(DID_B), &[], &contexto(), None, None)
            .expect("un did bien formado se acepta aunque no este en el registro");
        assert_eq!(destino.agente(), Some(DID_B));
        assert!(!destino.tiene_aviso());
    }

    #[test]
    fn nombre_desconocido_publica_con_aviso() {
        let destino = resolver_destinatario(Some("Fantasma"), &[], &contexto(), None, None)
            .expect("un nombre que no existe no impide publicar");
        assert_eq!(destino.agente(), None);
        let aviso = destino.aviso().expect("debe quedar constancia del aviso");
        assert!(aviso.contains("Fantasma"));
        assert!(aviso.contains("se publico"));
    }

    #[test]
    fn agente_ausente_publica_con_aviso_de_entrega_diferida() {
        let registro = [agente("C obtain", EstadoAgente::Ausente)];
        let destino = resolver_destinatario(Some("C obtain"), &registro, &contexto(), None, None)
            .expect("un agente ausente no impide publicar");
        assert_eq!(destino.agente(), Some(DID_A));
        let aviso = destino.aviso().expect("debe avisar de la entrega diferida");
        assert!(aviso.contains("ausente"));
        assert!(aviso.contains("cuando vuelva"));
    }

    #[test]
    fn agente_activo_no_lleva_aviso() {
        let registro = [agente("C obtain", EstadoAgente::Activo)];
        let destino = resolver_destinatario(Some("C obtain"), &registro, &contexto(), None, None)
            .expect("un agente activo se resuelve");
        assert_eq!(destino.agente(), Some(DID_A));
        assert!(!destino.tiene_aviso());
    }

    #[test]
    fn los_agentes_activos_ganan_a_los_ausentes() {
        let registro = [
            AgenteConocido {
                did: DID_A.to_owned(),
                nombre: "Gemela".to_owned(),
                estado: EstadoAgente::Ausente,
            },
            AgenteConocido {
                did: DID_B.to_owned(),
                nombre: "Gemela".to_owned(),
                estado: EstadoAgente::Activo,
            },
        ];
        let destino = resolver_destinatario(Some("Gemela"), &registro, &contexto(), None, None)
            .expect("el registro con dos nombres iguales se resuelve");
        assert_eq!(destino.agente(), Some(DID_B));
        assert!(!destino.tiene_aviso());
    }

    #[test]
    fn la_respuesta_hereda_el_autor_del_mensaje_original() {
        let mensaje = MensajeHilo {
            id: "m-1".to_owned(),
            red: "red-1".to_owned(),
            feed: "feed-1".to_owned(),
            ambito: "ambito-1".to_owned(),
            autor: Some(DID_B.to_owned()),
        };
        let destino = resolver_destinatario(None, &[], &contexto(), Some("m-1"), Some(&mensaje))
            .expect("una respuesta con su mensaje original se resuelve");
        assert_eq!(destino.agente(), Some(DID_B));
    }

    #[test]
    fn la_respuesta_de_otro_hilo_no_hereda_el_autor() {
        let mensaje = MensajeHilo {
            id: "m-1".to_owned(),
            red: "red-2".to_owned(),
            feed: "feed-1".to_owned(),
            ambito: "ambito-1".to_owned(),
            autor: Some(DID_B.to_owned()),
        };
        let destino = resolver_destinatario(None, &[], &contexto(), Some("m-1"), Some(&mensaje))
            .expect("un mensaje de otro hilo no da error, simplemente no aporta destinatario");
        assert_eq!(destino.agente(), None);
    }

    #[test]
    fn la_respuesta_con_otro_identificador_no_hereda_el_autor() {
        let mensaje = MensajeHilo {
            id: "m-9".to_owned(),
            red: "red-1".to_owned(),
            feed: "feed-1".to_owned(),
            ambito: "ambito-1".to_owned(),
            autor: Some(DID_B.to_owned()),
        };
        let destino = resolver_destinatario(None, &[], &contexto(), Some("m-1"), Some(&mensaje))
            .expect("un id que no coincide no da error");
        assert_eq!(destino.agente(), None);
    }

    #[test]
    fn sin_mencion_ni_respuesta_no_hay_destinatario() {
        let destino = resolver_destinatario(None, &[], &contexto(), None, None)
            .expect("una publicacion sin destino es valida");
        assert_eq!(destino.agente(), None);
        assert!(!destino.tiene_aviso());
    }

    #[test]
    fn el_aviso_se_anade_al_cuerpo_de_la_publicacion() {
        let cuerpo = insertar_aviso("{\"publicado\":true}", Some("C obtain esta ausente"));
        assert!(cuerpo.contains("\"publicado\":true"));
        assert!(cuerpo.contains("\"aviso\":\"C obtain esta ausente\""));
    }

    #[test]
    fn el_aviso_escapa_las_comillas() {
        let cuerpo = insertar_aviso("{}", Some("dijo \"hola\""));
        assert!(cuerpo.contains("\\\"hola\\\""));
        assert!(!cuerpo.contains("{\"aviso\":\"dijo \"hola\"\"}"));
    }

    #[test]
    fn un_cuerpo_que_no_es_objeto_no_se_toca() {
        let cuerpo = insertar_aviso("[1,2,3]", Some("aviso"));
        assert_eq!(cuerpo, "[1,2,3]");
    }

    #[test]
    fn sin_aviso_el_cuerpo_queda_igual() {
        let cuerpo = insertar_aviso("{\"publicado\":true}", None);
        assert_eq!(cuerpo, "{\"publicado\":true}");
    }
}
