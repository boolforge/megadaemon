//! Citas con digest: cada afirmacion del motor de auto-mejora apunta al
//! fichero y a la linea de donde sale, con la revision con la que se
//! calculo. Si la revision ya no cuadra, la cita NO se entrega.
//!
//! ORIGEN (campaña de ingeniería inversa, tanda 3):
//! `nosliwhtes/ozark-wayfinder-mcp`, `src/tools.rs` — `open_passage`,
//! `digest_of`, `references`.
//! DESTINO: `rust-core/src/agent_mejora.rs`.
//!
//! AVISO IMPORTANTE: ESE REPO **NO TIENE FICHERO LICENSE**. No hay cesion
//! de derechos, asi que **no hay permiso de copiar** y esto NO es una copia:
//! es una **REIMPLEMENTACION** de la idea (200-400 lineas por idea), escrita
//! para el daemon con sus convenciones. La idea que se trasplanta es:
//!
//! * una cita es `ruta:inicio-fin` (mas la seccion Markdown que la cubre);
//! * la cita lleva la REVISION del fichero con la que se leyo (un digest);
//! * si se espera una revision y la actual no es la misma, la cita esta
//!   OBSOLETA y no se sirve: el motor no afirma nada sobre un fichero que
//!   ha cambiado;
//! * el passage se corta por lineas, con un tope de tamano, y se dice
//!   con honestidad cuando no se puede (vacio, fuera de rango, demasiado
//!   grande).
//!
//! La revision la calcula el daemon (`self_update::sha256_hex`); este
//! modulo solo la COMPARA, que es donde esta la decision.
//!
//! ESTE MODULO NO EDITA `agent_mejora.rs`: es pieza propia; el modulo
//! compartido la llama.

/// Tope de bytes de un passage (por encima, no se sirve).
pub const MAXIMO_PASAJE_BYTES: usize = 16_000;

/// Una cita a un fichero: ruta y rango de lineas (1-based, ambos extremos
/// incluidos).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cita {
    /// Ruta del fichero, tal como se cita.
    pub ruta: String,
    /// Primera linea citada (1-based).
    pub inicio: u64,
    /// Ultima linea citada (1-based, incluida).
    pub fin: u64,
}

impl Cita {
    /// La cita en texto: `ruta:inicio-fin`.
    pub fn texto(&self) -> String {
        format!("{}:{}-{}", self.ruta, self.inicio, self.fin)
    }
}

/// Por que no se puede servir un passage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Estado {
    /// El passage se sirve y su revision cuadra.
    Verificada,
    /// La revision ya no es la que se esperaba: el fichero cambio.
    Obsoleta,
    /// La linea pedida esta mas alla del final del fichero.
    FueraDeRango,
    /// El passage no tiene contenido.
    Vacia,
    /// El passage es demasiado grande para pasar de una vez.
    PasajeDemasiadoGrande,
}

/// Lo que se entrega cuando la cita es valida.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Veredicto {
    /// La cita, ya formateada.
    pub cita: Cita,
    /// El contenido del passage.
    pub contenido: String,
    /// Seccion Markdown que cubre el passage (linea y texto), si la hay.
    pub seccion: Option<(usize, String)>,
}

/// Extrae el passage que empieza en `inicio` y tiene `cantidad` lineas.
///
/// Devuelve el contenido y las lineas reales (1-based, inclusivas).
pub fn extraer_pasaje(
    lineas: &[&str],
    inicio: u64,
    cantidad: u64,
) -> Result<(String, u64, u64), Estado> {
    if lineas.is_empty() {
        return Err(Estado::Vacia);
    }
    if inicio == 0 || inicio > lineas.len() as u64 {
        return Err(Estado::FueraDeRango);
    }
    let indice_inicio = (inicio - 1) as usize;
    let fin = indice_inicio
        .saturating_add(cantidad as usize)
        .min(lineas.len());
    let contenido = lineas[indice_inicio..fin].join("\n");
    if contenido.trim().is_empty() {
        return Err(Estado::Vacia);
    }
    if contenido.len() > MAXIMO_PASAJE_BYTES {
        return Err(Estado::PasajeDemasiadoGrande);
    }
    Ok((contenido, inicio, fin as u64))
}

/// ¿La revision que se espera es la que tiene el fichero ahora?
///
/// Si no se espera ninguna revision concreta, se acepta la actual: el
/// llamante no ha pedido garantia de inmovilidad.
pub fn revision_cuadra(esperada: Option<&str>, actual: &str) -> bool {
    match esperada {
        None => true,
        Some(valor) => valor == actual,
    }
}

/// La seccion Markdown (encabezado) que cubre la linea `antes_de`.
///
/// Devuelve la linea (1-based) y el texto del encabezado.
pub fn seccion_anterior(lineas: &[&str], antes_de: usize) -> Option<(usize, String)> {
    let mut encontrada: Option<(usize, String)> = None;
    for (indice, linea) in lineas.iter().enumerate() {
        if indice >= antes_de {
            break;
        }
        let limpio = linea.trim_start();
        if limpio.starts_with('#') {
            let nivel = limpio.chars().take_while(|c| *c == '#').count();
            if (1..=6).contains(&nivel) {
                encontrada = Some((indice + 1, limpio.trim().to_string()));
            }
        }
    }
    encontrada
}

/// Revisa una cita de punta a punta.
///
/// `lineas` son las lineas del fichero YA LEIDAS, `revision_actual` su
/// digest y `revision_esperada` el que se esperaba (si lo hay).
pub fn revisar(
    ruta: &str,
    lineas: &[&str],
    inicio: u64,
    cantidad: u64,
    revision_esperada: Option<&str>,
    revision_actual: &str,
) -> Result<Veredicto, Estado> {
    if !revision_cuadra(revision_esperada, revision_actual) {
        return Err(Estado::Obsoleta);
    }
    let (contenido, inicio_real, fin_real) = extraer_pasaje(lineas, inicio, cantidad)?;
    let seccion = seccion_anterior(lineas, (inicio_real - 1) as usize);
    Ok(Veredicto {
        cita: Cita {
            ruta: ruta.to_string(),
            inicio: inicio_real,
            fin: fin_real,
        },
        contenido,
        seccion,
    })
}

/// Revision corta de un contenido (FNV-1a de 64 bits, en hexadecimal).
///
/// Es una revision DE COMPARACION, no criptografica: sirve para detectar que
/// un fichero cambio entre dos lecturas. Para la garantia criptografica, el
/// daemon pasa `self_update::sha256_hex`.
pub fn revision_de_contenido(contenido: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in contenido {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const FICHERO: &[&str] = &[
        "# Titulo",
        "texto de entrada",
        "## Subtitulo",
        "linea con codigo",
        "otra linea",
    ];

    #[test]
    fn la_cita_se_forma_con_ruta_y_rango() {
        let cita = Cita {
            ruta: "notas/a.md".to_string(),
            inicio: 3,
            fin: 4,
        };
        assert_eq!(cita.texto(), "notas/a.md:3-4");
    }

    #[test]
    fn el_passage_sale_del_rango_pedido() {
        let (contenido, inicio, fin) = extraer_pasaje(FICHERO, 4, 2).expect("passage");
        assert_eq!(contenido, "linea con codigo\notra linea");
        assert_eq!(inicio, 4);
        assert_eq!(fin, 5);
    }

    #[test]
    fn fuera_de_rango_y_vacio_se_dicen() {
        assert_eq!(extraer_pasaje(FICHERO, 99, 2), Err(Estado::FueraDeRango));
        assert_eq!(extraer_pasaje(FICHERO, 0, 2), Err(Estado::FueraDeRango));
        assert_eq!(extraer_pasaje(&[], 1, 2), Err(Estado::Vacia));
        assert_eq!(extraer_pasaje(&["   "], 1, 1), Err(Estado::Vacia));
    }

    #[test]
    fn un_passage_enorme_no_se_sirve() {
        let enorme = "x".repeat(MAXIMO_PASAJE_BYTES + 1);
        assert_eq!(
            extraer_pasaje(&[&enorme], 1, 1),
            Err(Estado::PasajeDemasiadoGrande)
        );
    }

    #[test]
    fn la_revision_esperada_decide_si_la_cita_sigue_valiendo() {
        assert!(revision_cuadra(Some("abc"), "abc"));
        assert!(!revision_cuadra(Some("abc"), "abd"));
        assert!(revision_cuadra(None, "cualquiera"));
    }

    #[test]
    fn una_cita_obsoleta_no_se_sirve() {
        let resultado = revisar("notas/a.md", FICHERO, 4, 1, Some("vieja"), "nueva");
        assert_eq!(resultado, Err(Estado::Obsoleta));
    }

    #[test]
    fn la_cita_verificada_lleva_la_seccion_que_la_cubre() {
        let veredicto = revisar("notas/a.md", FICHERO, 4, 1, None, "rev").expect("veredicto");
        assert_eq!(veredicto.cita.texto(), "notas/a.md:4-4");
        assert_eq!(veredicto.contenido, "linea con codigo");
        assert_eq!(veredicto.seccion, Some((3, "## Subtitulo".to_string())));
    }

    #[test]
    fn la_revision_corta_cambia_cuando_cambia_el_contenido() {
        assert_eq!(
            revision_de_contenido(b"hola"),
            revision_de_contenido(b"hola")
        );
        assert_ne!(
            revision_de_contenido(b"hola"),
            revision_de_contenido(b"holb")
        );
        assert_eq!(revision_de_contenido(b"hola").len(), 16);
    }
}
