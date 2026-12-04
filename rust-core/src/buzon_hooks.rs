//! Buzon durable de eventos de hook: la identidad de un evento.
//!
//! POR QUE EXISTE ESTE MODULO:
//!
//! Un hook es un "me ha pasado algo" que el daemon recibe por HTTP. El
//! problema clasico es el **reenvio**: si el daemon contesta 200 y luego se
//! muere, el emisor no sabe si llego, reenvia, y el evento puede procesarse
//! dos veces. La solucion es un buzon durable: se escribe primero, se
//! contesta 200 despues, y cada evento lleva una **llave de identidad** que
//! permite reconocer el reenvio.
//!
//! LA IDEA QUE RESUELVE UN PROBLEMA REAL: LA LLAVE USA LA MARCA DEL
//! EMISOR, NO LA DE LLEGADA.
//!
//! Es tentador usar "la hora a la que llego" como identidad. Es un error: un
//! reenvio llega mas tarde, asi que cada reenvio seria un evento nuevo y la
//! deduplicacion no serviria de nada. La llave tiene que construirse con
//! los datos que el **emisor** puso en el evento: su marca de tiempo, el
//! nombre del evento, la sesion y el turno.
//!
//! Y hay un segundo detalle: algunos eventos pueden repetirse dentro del
//! mismo segundo y del mismo turno (varias llamadas a herramientas, varios
//! subagentes). Para esos hace falta un discriminador extra (el
//! identificador de la llamada o del subagente); si no viene, se usa una
//! huella del contenido completo. Y si no hay forma ninguna de reconocer la
//! identidad, el evento **se acepta siempre**: es mejor procesar un evento
//! de mas que perder uno.
//!
//! ORIGEN (campaña de ingenieria inversa, tanda 2): `Eden-Sun/agents-manager`,
//! `crates/am-base/src/hook_inbox.rs` (`dedupe_key`, `Accepted.accept`,
//! `Pending.pending`).
//! DESTINO: `rust-core/src/buzon_hooks.rs` (pieza nueva propia; este modulo NO
//! edita `hooks_bridge.rs`, que es compartido).
//!
//! ADAPTACIONES: el upstream usa `sqlx`/`sqlite` y `serde_json`; aqui la
//! parte que se trasplanta es la **decision** (que llave tiene este evento y
//! es un reenvio o no), que es la pura. La escritura en la base de datos
//! sigue siendo del llamante. La huella SHA-256 se implementa aqui (la
//! biblioteca estandar no la trae) para que el modulo no dependa de nada.
//!
//! CONVENCIONES DEL DAEMON: nombres y documentación en español, sin
//! `panic!` en la biblioteca, y test propio en el fichero.

use std::collections::BTreeSet;
use std::sync::Mutex;

/// Un evento de hook, con los datos que el **emisor** puso en el.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventoHook<'a> {
    /// Bot al que pertenece el evento.
    pub bot_id: &'a str,
    /// Proveedor que emitió el evento.
    pub proveedor: &'a str,
    /// Marca de tiempo que puso el emisor.
    ///
    /// Es parte de la identidad **a proposito**: si se usara la hora de
    /// llegada, cada reenvio seria un evento nuevo.
    pub recibido_en: Option<&'a str>,
    /// Carga útil cruda: sólo se usa para la huella del contenido.
    pub carga_util: &'a str,
    /// Campos de la carga útil ya extraídos por el llamante.
    ///
    /// Se aceptan varias grafías por campo (`session_id`, `sessionId`,
    /// `thread-id`...) porque cada emisor usa la suya.
    pub campos: &'a [(&'a str, &'a str)],
    /// `true` si el hook de parada estaba activo (parada anidada).
    ///
    /// Una parada anidada no es el fin de un turno: no puede llevar la llave
    /// de "turno completado".
    pub hook_activo: bool,
}

/// Busca el primer campo no vacío entre varios nombres posibles.
fn campo<'a>(evento: &EventoHook<'a>, claves: &[&str]) -> &'a str {
    for clave in claves {
        for (nombre, valor) in evento.campos {
            if nombre == clave && !valor.is_empty() {
                return *valor;
            }
        }
    }
    ""
}

/// Nombre del evento.
fn nombre_evento<'a>(evento: &EventoHook<'a>) -> &'a str {
    campo(evento, &["hook_event_name", "hookEventName", "type"])
}

/// Identificador de la sesión.
fn id_sesion<'a>(evento: &EventoHook<'a>) -> &'a str {
    campo(evento, &["session_id", "sessionId", "thread-id"])
}

/// Identificador del turno.
fn id_turno<'a>(evento: &EventoHook<'a>) -> &'a str {
    campo(
        evento,
        &["prompt_id", "promptId", "turn_id", "turnId", "turn-id"],
    )
}

/// Clave en el formato antiguo (sin discriminador).
///
/// Se conserva para comparar contra filas ya guardadas: si una fila vieja
/// tiene esta clave y el mismo discriminador, es el mismo evento.
fn clave_legada<'a>(evento: &EventoHook<'a>) -> Option<String> {
    let recibido = evento.recibido_en.unwrap_or("");
    if recibido.is_empty() {
        return None;
    }
    Some(format!(
        "{}|{}|{}|{}|{}",
        evento.proveedor,
        recibido,
        nombre_evento(evento),
        id_sesion(evento),
        id_turno(evento)
    ))
}

/// Discriminador para los eventos que pueden repetirse en el mismo turno.
///
/// `PostToolUse` puede ocurrir varias veces en el mismo segundo y turno (varias
/// llamadas a herramientas), y lo mismo con `SubagentStart` y
/// `SubagentStop`. Para esos hace falta su identificador propio; si no
/// viene, se cae a una huella del contenido completo.
fn discriminador<'a>(evento: &EventoHook<'a>) -> Option<String> {
    let (etiqueta, claves): (&str, &[&str]) = match nombre_evento(evento) {
        "PostToolUse" => ("tool_use_id", &["tool_use_id", "toolUseId"]),
        "SubagentStart" | "SubagentStop" => ("agent_id", &["agent_id", "agentId"]),
        _ => return None,
    };
    let id = campo(evento, claves);
    if !id.is_empty() {
        return Some(format!("{etiqueta}:{id}"));
    }
    Some(format!(
        "payload-sha256:{}",
        huella_sha256(evento.carga_util.as_bytes())
    ))
}

/// Si el evento es el final de un turno de codex, devuelve sesión y turno.
///
/// Una parada **anidada** (`stop_hook_active`) no cuenta: el turno sigue
/// vivo y no puede llevar la llave de "turno completado".
fn final_de_turno_codex<'a>(evento: &EventoHook<'a>) -> Option<(String, String)> {
    if evento.proveedor != "codex" || evento.hook_activo {
        return None;
    }
    let tipo = campo(evento, &["type"]);
    let evento_nombre = campo(evento, &["hook_event_name", "hookEventName"]);
    let es_completo = tipo == "agent-turn-complete" || evento_nombre.eq_ignore_ascii_case("stop");
    if !es_completo {
        return None;
    }
    let sesion = campo(evento, &["session_id", "sessionId", "thread-id"]);
    let turno = campo(
        evento,
        &["turn_id", "turnId", "turn-id", "prompt_id", "promptId"],
    );
    if sesion.is_empty() || turno.is_empty() {
        return None;
    }
    Some((sesion.to_owned(), turno.to_owned()))
}

/// Clave de identidad de un evento.
///
/// `None` significa **identidad desconocida**: el evento se acepta siempre.
/// Es la opción segura: peor un evento de más que perder uno.
#[must_use]
pub fn clave_dedupe<'a>(evento: &EventoHook<'a>) -> Option<String> {
    if let Some((sesion, turno)) = final_de_turno_codex(evento) {
        // La longitud delante evita la ambiguedad de concatenar: ("ab","c")
        // y ("a","bc") no pueden dar la misma clave.
        return Some(format!(
            "codex|completed|{}:{sesion}:{}:{turno}",
            sesion.len(),
            turno.len()
        ));
    }
    let base = clave_legada(evento)?;
    Some(match discriminador(evento) {
        Some(discriminador) => format!("{base}|{discriminador}"),
        None => base,
    })
}

/// Resultado de aceptar un evento en el buzón.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aceptado {
    /// Evento nuevo: se guarda.
    Almacenado,
    /// La misma llave ya estaba en el buzón: es un **reenvío**, no un
    /// segundo evento.
    ///
    /// No es un error: la respuesta al emisor es la misma que para un
    /// evento nuevo, porque el evento ya está dentro.
    Duplicado,
}

impl Aceptado {
    /// `true` si el evento es nuevo de verdad.
    #[must_use]
    pub fn es_nuevo(self) -> bool {
        self == Aceptado::Almacenado
    }
}

/// Buzón en memoria con las llaves ya vistas.
///
/// Sustituye al `INSERT OR IGNORE` de la base de datos: el llamante usa
/// el veredicto para escribir (o no) y sigue siendo el dueño del almacen.
#[derive(Debug, Default)]
pub struct BuzonHooks {
    vistas: Mutex<BTreeSet<String>>,
}

impl BuzonHooks {
    /// Buzón vacío.
    #[must_use]
    pub fn new() -> Self {
        Self {
            vistas: Mutex::new(BTreeSet::new()),
        }
    }

    /// Decide si el evento es nuevo o un reenvío, y lo registra.
    pub fn aceptar(&self, evento: &EventoHook<'_>) -> Aceptado {
        let Some(clave) = clave_dedupe(evento) else {
            // Identidad desconocida: se acepta siempre.
            return Aceptado::Almacenado;
        };
        match self.vistas.lock() {
            Ok(mut vistas) => {
                if vistas.insert(clave) {
                    Aceptado::Almacenado
                } else {
                    Aceptado::Duplicado
                }
            }
            Err(_) => Aceptado::Almacenado,
        }
    }

    /// Número de llaves vistas.
    #[must_use]
    pub fn vistas(&self) -> usize {
        self.vistas.lock().map(|v| v.len()).unwrap_or(0)
    }
}

/// Huella SHA-256 de unos bytes, en hexadecimal.
///
/// Se usa como discriminador cuando el evento no trae identificador propio:
/// el mismo contenido produce siempre la misma huella, y contenidos
/// distintos producen huellas distintas.
#[must_use]
pub fn huella_sha256(datos: &[u8]) -> String {
    let digest = sha256(datos);
    let mut salida = String::with_capacity(64);
    for byte in digest {
        salida.push_str(&format!("{byte:02x}"));
    }
    salida
}

/// SHA-256 de unos bytes.
///
/// Implementacion propia (la biblioteca estandar no la trae) para que el
/// modulo no dependa de nada externo.
fn sha256(datos: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    const INICIO: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let mut estado = INICIO;
    let mut mensaje = datos.to_vec();
    let longitud_bits = (datos.len() as u64).wrapping_mul(8);
    mensaje.push(0x80);
    while mensaje.len() % 64 != 56 {
        mensaje.push(0);
    }
    mensaje.extend_from_slice(&longitud_bits.to_be_bytes());

    for bloque in mensaje.chunks(64) {
        let mut w = [0u32; 64];
        for (i, palabra) in bloque.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([palabra[0], palabra[1], palabra[2], palabra[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut v = estado;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ ((!v[4]) & v[6]);
            let temp1 = v[7]
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let temp2 = s0.wrapping_add(maj);
            v[7] = v[6];
            v[6] = v[5];
            v[5] = v[4];
            v[4] = v[3].wrapping_add(temp1);
            v[3] = v[2];
            v[2] = v[1];
            v[1] = v[0];
            v[0] = temp1.wrapping_add(temp2);
        }
        for i in 0..8 {
            estado[i] = estado[i].wrapping_add(v[i]);
        }
    }

    let mut salida = [0u8; 32];
    for (i, palabra) in estado.iter().enumerate() {
        salida[i * 4..i * 4 + 4].copy_from_slice(&palabra.to_be_bytes());
    }
    salida
}

#[cfg(test)]
mod tests {
    use super::*;

    fn evento<'a>(
        campos: &'a [(&'a str, &'a str)],
        recibido: Option<&'a str>,
        carga: &'a str,
    ) -> EventoHook<'a> {
        EventoHook {
            bot_id: "bot-1",
            proveedor: "claude",
            recibido_en: recibido,
            carga_util: carga,
            campos,
            hook_activo: false,
        }
    }

    #[test]
    fn la_huella_sha256_es_la_conocida() {
        assert_eq!(
            huella_sha256(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            huella_sha256(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            huella_sha256(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn la_huella_es_estable_y_distingue_contenidos() {
        assert_eq!(huella_sha256(b"hola"), huella_sha256(b"hola"));
        assert_ne!(huella_sha256(b"hola"), huella_sha256(b"holb"));
    }

    #[test]
    fn un_reenvio_se_reconoce_como_duplicado() {
        let buzon = BuzonHooks::new();
        let campos = [
            ("hook_event_name", "Stop"),
            ("session_id", "s1"),
            ("prompt_id", "t1"),
        ];
        let ev = evento(&campos, Some("2026-12-04T10:00:00Z"), "{}");
        assert_eq!(buzon.aceptar(&ev), Aceptado::Almacenado);
        assert_eq!(buzon.aceptar(&ev), Aceptado::Duplicado);
        assert!(!Aceptado::Duplicado.es_nuevo());
        assert_eq!(buzon.vistas(), 1);
    }

    #[test]
    fn dos_turnos_distintos_no_se_confunden() {
        let buzon = BuzonHooks::new();
        let primero = [
            ("hook_event_name", "Stop"),
            ("session_id", "s1"),
            ("prompt_id", "t1"),
        ];
        let segundo = [
            ("hook_event_name", "Stop"),
            ("session_id", "s1"),
            ("prompt_id", "t2"),
        ];
        assert_eq!(
            buzon.aceptar(&evento(&primero, Some("2026-12-04T10:00:00Z"), "{}")),
            Aceptado::Almacenado
        );
        assert_eq!(
            buzon.aceptar(&evento(&segundo, Some("2026-12-04T10:00:01Z"), "{}")),
            Aceptado::Almacenado
        );
    }

    #[test]
    fn sin_marca_del_emisor_no_hay_identidad_y_se_acepta_siempre() {
        let buzon = BuzonHooks::new();
        let campos = [
            ("hook_event_name", "Stop"),
            ("session_id", "s1"),
            ("prompt_id", "t1"),
        ];
        let ev = evento(&campos, None, "{}");
        assert_eq!(clave_dedupe(&ev), None);
        assert_eq!(buzon.aceptar(&ev), Aceptado::Almacenado);
        assert_eq!(
            buzon.aceptar(&ev),
            Aceptado::Almacenado,
            "sin identidad no se descarta nada: peor uno de mas que perder uno"
        );
        assert_eq!(buzon.vistas(), 0);
    }

    #[test]
    fn la_marca_del_emisor_es_parte_de_la_identidad() {
        let campos = [
            ("hook_event_name", "Stop"),
            ("session_id", "s1"),
            ("prompt_id", "t1"),
        ];
        let a = evento(&campos, Some("2026-12-04T10:00:00Z"), "{}");
        let b = evento(&campos, Some("2026-12-04T10:00:09Z"), "{}");
        assert_ne!(
            clave_dedupe(&a),
            clave_dedupe(&b),
            "dos eventos con marcas distintas son dos eventos"
        );
    }

    #[test]
    fn post_tool_use_se_distingue_por_el_identificador_de_la_llamada() {
        let buzon = BuzonHooks::new();
        let uno = [
            ("hook_event_name", "PostToolUse"),
            ("session_id", "s1"),
            ("prompt_id", "t1"),
            ("tool_use_id", "call-1"),
        ];
        let otro = [
            ("hook_event_name", "PostToolUse"),
            ("session_id", "s1"),
            ("prompt_id", "t1"),
            ("tool_use_id", "call-2"),
        ];
        let marca = Some("2026-12-04T10:00:00Z");
        assert_eq!(
            buzon.aceptar(&evento(&uno, marca, "{}")),
            Aceptado::Almacenado
        );
        assert_eq!(
            buzon.aceptar(&evento(&otro, marca, "{}")),
            Aceptado::Almacenado,
            "dos llamadas a herramientas en el mismo turno son dos eventos"
        );
    }

    #[test]
    fn sin_identificador_se_cae_a_la_huella_del_contenido() {
        let campos = [
            ("hook_event_name", "PostToolUse"),
            ("session_id", "s1"),
            ("prompt_id", "t1"),
        ];
        let ev = evento(&campos, Some("2026-12-04T10:00:00Z"), "{\"a\":1}");
        let clave = clave_dedupe(&ev).expect("hay marca del emisor");
        assert!(
            clave.contains("payload-sha256:"),
            "sin identificador se usa la huella: {clave}"
        );
        let mismo = evento(&campos, Some("2026-12-04T10:00:00Z"), "{\"a\":1}");
        assert_eq!(clave_dedupe(&mismo), Some(clave.clone()));
        let otro = evento(&campos, Some("2026-12-04T10:00:00Z"), "{\"a\":2}");
        assert_ne!(clave_dedupe(&otro), Some(clave));
    }

    #[test]
    fn el_final_de_turno_de_codex_tiene_clave_propia() {
        let campos = [
            ("type", "agent-turn-complete"),
            ("session_id", "s1"),
            ("turn_id", "t1"),
        ];
        let mut ev = evento(&campos, Some("2026-12-04T10:00:00Z"), "{}");
        ev.proveedor = "codex";
        let clave = clave_dedupe(&ev).expect("hay marca");
        assert!(
            clave.starts_with("codex|completed|"),
            "clave propia del fin de turno: {clave}"
        );
    }

    #[test]
    fn una_parada_anidada_no_es_el_final_de_un_turno() {
        let campos = [
            ("type", "agent-turn-complete"),
            ("session_id", "s1"),
            ("turn_id", "t1"),
        ];
        let mut ev = evento(&campos, Some("2026-12-04T10:00:00Z"), "{}");
        ev.proveedor = "codex";
        ev.hook_activo = true;
        let clave = clave_dedupe(&ev).expect("hay marca");
        assert!(
            !clave.starts_with("codex|completed|"),
            "una parada anidada no cierra el turno: {clave}"
        );
    }

    #[test]
    fn la_longitud_delante_evita_la_ambiguedad_de_la_concatenacion() {
        let uno = [
            ("type", "agent-turn-complete"),
            ("session_id", "ab"),
            ("turn_id", "c"),
        ];
        let otro = [
            ("type", "agent-turn-complete"),
            ("session_id", "a"),
            ("turn_id", "bc"),
        ];
        let mut ev1 = evento(&uno, Some("2026-12-04T10:00:00Z"), "{}");
        ev1.proveedor = "codex";
        let mut ev2 = evento(&otro, Some("2026-12-04T10:00:00Z"), "{}");
        ev2.proveedor = "codex";
        assert_ne!(
            clave_dedupe(&ev1),
            clave_dedupe(&ev2),
            "sesion y turno concatenados sin longitud son ambiguos"
        );
    }

    #[test]
    fn se_aceptan_varias_grafias_del_mismo_campo() {
        let con_guion = [
            ("hook_event_name", "Stop"),
            ("session_id", "s1"),
            ("prompt_id", "t1"),
        ];
        let con_camel = [
            ("hook_event_name", "Stop"),
            ("sessionId", "s1"),
            ("promptId", "t1"),
        ];
        let marca = Some("2026-12-04T10:00:00Z");
        assert_eq!(
            clave_dedupe(&evento(&con_guion, marca, "{}")),
            clave_dedupe(&evento(&con_camel, marca, "{}"))
        );
    }
}
