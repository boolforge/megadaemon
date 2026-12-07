//! Origin of a remote writing: who writes, from where, and with what
//! guarantee level. A remote write **without provenance does not enter**.
//!
//! PROBLEMA REAL: el daemon expone superficies remotas (MCP, ACP, el movil).
//! A writing that comes from outside without knowing who wrote it is a writing
//! which cannot be audited or reversed. And a form of "provenance" that only
//! stuffed is sometimes worse than not having it: it gives the sensation that the
//! informacion esta y no esta.
//!
//! LA IDEA QUE SE TRASPLANTA (de `alphaonedev/ai-memory-mcp`,
//! `src/handlers/accept_provenance.rs`):
//!
//! 1. Provenance is **negotiated by header** (`Accept-Provenance`) and the
//!    valor se interpreta de forma **tolerantemente**: un valor desconocido
//! falls on the default instead of breaking the client.
//! 2. There are two **forms**: the minimal (who writes and from where) and the verbose
//!    (ademas, la derivacion: nivel de confianza, frescura, nivel de
//!    atestacion).
//! 3. The default form is the **minimum**: it is the one that a client can
//!    entender sin romperse.
//! 4. **Admission** is what really protects: remote writing without
//!    procedencia se rechaza, y la forma solo decide cuanta info se exige.
//!
//! QUE SE TRASPLANTA Y QUE NO
//!
//! - Se trasplantan `ProvenanceShape` y `resolve_from_headers`, con los
//!   nombres y el comportamiento en espanol, y sin `axum`: aqui se
//!   negocia con pares de cadenas.
//! - The recall envelope or the fields derived from Gap 7 are NOT transplanted:
//! in the daemon they are provided by `credentials.rs` and `signing_vault.rs`.
//! - Sin dependencias externas: solo `std`.
//!
//! PUERTO: alphaonedev/ai-memory-mcp `src/handlers/accept_provenance.rs`
//! (`ProvenanceShape`, `resolve_from_headers`, `parse_value`) — Apache-2.0
//! — 2026-12-04.

/// How much provenance is requested from a remote writing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FormaProcedencia {
    /// Only who writes and from where. It is the default form.
    #[default]
    Minima,
    /// Ademas, la derivacion: confianza, frescura y nivel de atestacion.
    Verbosa,
}

impl FormaProcedencia {
    /// If the complete decoration is requested.
    pub fn es_verbosa(self) -> bool {
        matches!(self, FormaProcedencia::Verbosa)
    }

    /// If the form requests more fields than the minimum.
    pub fn exige_derivacion(self) -> bool {
        self.es_verbosa()
    }
}

/// What decides the admission of a remote write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Se admite: hay procedencia y llega al nivel pedido.
    Admitir,
    /// It is admitted, but the provenance does not reach the requested level: enter with
    /// less guarantee than was requested, and the notice leaves it in writing.
    AdmitirConAviso,
    /// Se rechaza: no hay procedencia.
    Rechazar,
}

/// Name of the header that negotiates the form.
pub const CABECERA: &str = "accept-provenance";

/// Resolves the form from the request headers.
///
/// It is compared case-insensitively and the value is trimmed. a header
/// absent, empty or with an unknown value falls into the default form:
/// cutting the customer for a value that does not yet exist breaks the
/// compatibilidad hacia delante.
pub fn resolver_de_cabeceras(cabeceras: &[(String, String)]) -> FormaProcedencia {
    cabeceras
        .iter()
        .find(|(nombre, _)| nombre.trim().eq_ignore_ascii_case(CABECERA))
        .map(|(_, valor)| parsear_valor(valor))
        .unwrap_or_default()
}

/// Solve the shape from the raw value of the header.
pub fn parsear_valor(bruto: &str) -> FormaProcedencia {
    let valor = bruto.trim();
    if valor.eq_ignore_ascii_case("verbose") {
        FormaProcedencia::Verbosa
    } else {
        FormaProcedencia::Minima
    }
}

/// Decides if a remote write can enter.
///
/// * Without provenance: rejected. Requesting more form **does not** exempt from the
///   procedencia.
/// * Coming from the requested level: admitted.
/// * Originating from a lower level of the order: it is admitted with notice, because
/// what is missing is the derivation (trust, freshness, attestation), not the
///   identidad de quien escribe.
pub fn admision(requerida: FormaProcedencia, ofrecida: Option<FormaProcedencia>) -> Decision {
    match (ofrecida, requerida) {
        (None, _) => Decision::Rechazar,
        (Some(_), FormaProcedencia::Minima) => Decision::Admitir,
        (Some(FormaProcedencia::Minima), FormaProcedencia::Verbosa) => Decision::AdmitirConAviso,
        (Some(FormaProcedencia::Verbosa), FormaProcedencia::Verbosa) => Decision::Admitir,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cabeceras(pares: &[(&str, &str)]) -> Vec<(String, String)> {
        pares
            .iter()
            .map(|(n, v)| (n.to_string(), v.to_string()))
            .collect()
    }

    /// The header "verbose" asks for the verbose form.
    #[test]
    fn la_cabecera_verbose_pide_forma_verbosa() {
        let h = cabeceras(&[("accept-provenance", "verbose")]);
        assert_eq!(resolver_de_cabeceras(&h), FormaProcedencia::Verbosa);
        assert!(resolver_de_cabeceras(&h).es_verbosa());
    }

    /// Without a header, the default form is the minimal one.
    #[test]
    fn la_forma_por_defecto_es_la_minima() {
        assert_eq!(
            resolver_de_cabeceras(&cabeceras(&[])),
            FormaProcedencia::Minima
        );
        assert!(!resolver_de_cabeceras(&cabeceras(&[])).es_verbosa());
    }

    /// An unknown or empty value falls to the minimum: the client is not broken.
    #[test]
    fn un_valor_desconocido_cae_en_la_minima() {
        for valor in ["", "  ", "minimal", "verbos", "verbose, please"] {
            let h = cabeceras(&[("accept-provenance", valor)]);
            assert_eq!(
                resolver_de_cabeceras(&h),
                FormaProcedencia::Minima,
                "el valor {valor:?} tiene que caer en la minima"
            );
        }
    }

    /// The header name is not case sensitive.
    #[test]
    fn el_nombre_de_la_cabecera_no_distingue_mayusculas() {
        let h = cabeceras(&[("Accept-Provenance", "VERBOSE")]);
        assert_eq!(resolver_de_cabeceras(&h), FormaProcedencia::Verbosa);
    }

    /// A remote write without provenance is rejected.
    #[test]
    fn una_escritura_remota_sin_procedencia_se_rechaza() {
        assert_eq!(admision(FormaProcedencia::Minima, None), Decision::Rechazar);
        assert_eq!(
            admision(FormaProcedencia::Verbosa, None),
            Decision::Rechazar,
            "pedir mas forma no exime de la procedencia"
        );
    }

    /// Coming from the requested level, enter.
    #[test]
    fn una_escritura_remota_con_procedencia_se_admite() {
        assert_eq!(
            admision(FormaProcedencia::Minima, Some(FormaProcedencia::Minima)),
            Decision::Admitir
        );
        assert_eq!(
            admision(FormaProcedencia::Verbosa, Some(FormaProcedencia::Verbosa)),
            Decision::Admitir
        );
    }

    /// If the verbose form was requested and the minimum one arrives, enter with a warning: it
    /// What is missing is the derivation, not the identity of the writer.
    #[test]
    fn la_procedencia_incompleta_entra_con_aviso() {
        assert_eq!(
            admision(FormaProcedencia::Verbosa, Some(FormaProcedencia::Minima)),
            Decision::AdmitirConAviso
        );
    }

    /// The verbose form requires more fields than the minimum.
    #[test]
    fn la_forma_verbosa_exige_mas_campos() {
        assert!(!FormaProcedencia::Minima.exige_derivacion());
        assert!(FormaProcedencia::Verbosa.exige_derivacion());
    }
}
