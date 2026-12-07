// ! Dating with digest: every self-improvement engine affirmation points to the
// ! file and to the line from which it comes, with the revision with which it is
// ! calculation. If the review no longer fits, the appointment is NOT delivered.
//!
// ! ORIGIN (reverse engineering campaign, wave 3):
//! `nosliwhtes/ozark-wayfinder-mcp`, `src/tools.rs` — `open_passage`,
//! `digest_of`, `references`.
//! DESTINO: `rust-core/src/agent_mejora.rs`.
//!
// ! IMPORTANT NOTICE: THIS REPO **DOES NOT HAVE A LICENSE FILE**. There is no transfer
// ! of rights, so **there is no permission to copy** and this is NOT a copy:
// ! It is a **REIMPLEMENTATION** of the idea (200-400 lines per idea), written
// ! for the daemon with its conventions. The idea that is transplanted is:
//!
//! * una cita es `ruta:inicio-fin` (mas la seccion Markdown que la cubre);
// ! * the citation carries the REVISION of the file with which it was read (a digest);
// ! * if a revision is expected and the current one is not the same, the appointment is
// !   OBSOLETE and not useful: the engine does not affirm anything about a file that
// !   has changed;
// ! * the passage is cut by lines, with a size limit, and is said
// !   honestly when you can't (empty, out of range, too much
// !   big).
//!
//! La revision la calcula el daemon (`self_update::sha256_hex`); este
// ! I only module COMPARE, which is where the decision is.
//!
//! ESTE MODULO NO EDITA `agent_mejora.rs`: es pieza propia; el modulo
// ! shared the flame.

// / Top of bytes of a passage (above, not served).
pub const MAXIMO_PASAJE_BYTES: usize = 16_000;

// / A citation to a file: path and range of lines (1-based, both ends
// / included).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cita {
    // / File path, as mentioned.
    pub ruta: String,
    // / First line cited (1-based).
    pub inicio: u64,
    // / Last line cited (1-based, included).
    pub fin: u64,
}

impl Cita {
    /// La cita en texto: `ruta:inicio-fin`.
    pub fn texto(&self) -> String {
        format!("{}:{}-{}", self.ruta, self.inicio, self.fin)
    }
}

// / Because you can't serve a passage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Estado {
    // / The passage is served and its revision fits.
    Verificada,
    // / The revision is no longer what was expected: the file changed.
    Obsoleta,
    // / The requested line is beyond the end of the file.
    FueraDeRango,
    // / The passage has no content.
    Vacia,
    // / The passage is too big to pass in one go.
    PasajeDemasiadoGrande,
}

// / What is delivered when the appointment is valid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Veredicto {
    // / The appointment, already formatted.
    pub cita: Cita,
    // / The content of the passage.
    pub contenido: String,
    // / Markdown section that covers the passage (line and text), if there is one.
    pub seccion: Option<(usize, String)>,
}

/// Extrae el passage que empieza en `inicio` y tiene `cantidad` lineas.
///
// / Returns the content and the real lines (1-based, inclusive).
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

// / Is the expected revision the one the file has now?
///
// / If no specific revision is expected, the current one is accepted: the
// / caller has not requested a guarantee of immobility.
pub fn revision_cuadra(esperada: Option<&str>, actual: &str) -> bool {
    match esperada {
        None => true,
        Some(valor) => valor == actual,
    }
}

/// La seccion Markdown (encabezado) que cubre la linea `antes_de`.
///
// / Returns the line (1-based) and the header text.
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

// / Review a quote from end to end.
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

// / Short review of content (64-bit FNV-1a, in hexadecimal).
///
// / It is a COMPARISON review, not cryptographic: it serves to detect that
// / a file changed between two readings. For the cryptographic guarantee, the
/// daemon pasa `self_update::sha256_hex`.
pub fn revision_de_contenido(contenido: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in contenido {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

# [cfg(test)]
mod tests {
    use super::*;

    const FICHERO: &[&str] = &[
        "# Titulo",
        "texto de entrada",
        "## Subtitulo",
        "linea con codigo",
        "otra linea",
    ];

    # [test]
    fn la_cita_se_forma_con_ruta_y_rango() {
        let cita = Cita {
            ruta: "notas/a.md".to_string(),
            inicio: 3,
            fin: 4,
        };
        assert_eq!(cita.texto(), "notas/a.md:3-4");
    }

    # [test]
    fn el_passage_sale_del_rango_pedido() {
        let (contenido, inicio, fin) = extraer_pasaje(FICHERO, 4, 2).expect("passage");
        assert_eq!(contenido, "linea con codigo\notra linea");
        assert_eq!(inicio, 4);
        assert_eq!(fin, 5);
    }

    # [test]
    fn fuera_de_rango_y_vacio_se_dicen() {
        assert_eq!(extraer_pasaje(FICHERO, 99, 2), Err(Estado::FueraDeRango));
        assert_eq!(extraer_pasaje(FICHERO, 0, 2), Err(Estado::FueraDeRango));
        assert_eq!(extraer_pasaje(&[], 1, 2), Err(Estado::Vacia));
        assert_eq!(extraer_pasaje(&["   "], 1, 1), Err(Estado::Vacia));
    }

    # [test]
    fn un_passage_enorme_no_se_sirve() {
        let enorme = "x".repeat(MAXIMO_PASAJE_BYTES + 1);
        assert_eq!(
            extraer_pasaje(&[&enorme], 1, 1),
            Err(Estado::PasajeDemasiadoGrande)
        );
    }

    # [test]
    fn la_revision_esperada_decide_si_la_cita_sigue_valiendo() {
        assert!(revision_cuadra(Some("abc"), "abc"));
        assert!(!revision_cuadra(Some("abc"), "abd"));
        assert!(revision_cuadra(None, "cualquiera"));
    }

    # [test]
    fn una_cita_obsoleta_no_se_sirve() {
        let resultado = revisar("notas/a.md", FICHERO, 4, 1, Some("vieja"), "nueva");
        assert_eq!(resultado, Err(Estado::Obsoleta));
    }

    # [test]
    fn la_cita_verificada_lleva_la_seccion_que_la_cubre() {
        let veredicto = revisar("notas/a.md", FICHERO, 4, 1, None, "rev").expect("veredicto");
        assert_eq!(veredicto.cita.texto(), "notas/a.md:4-4");
        assert_eq!(veredicto.contenido, "linea con codigo");
        assert_eq!(veredicto.seccion, Some((3, "## Subtitulo".to_string())));
    }

    # [test]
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
