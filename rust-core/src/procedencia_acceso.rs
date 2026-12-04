//! Procedencia de una escritura remota: quien escribe, desde donde, y con que
//! nivel de garantia. Una escritura remota **sin procedencia no entra**.
//!
//! PROBLEMA REAL: el daemon expone superficies remotas (MCP, ACP, el movil).
//! Una escritura que llega de fuera sin saber quien la hizo es una escritura
//! que no se puede auditar ni revertir. Y una forma de "provenance" que solo
//! se rellena a veces es peor que no tenerla: da la sensacion de que la
//! informacion esta y no esta.
//!
//! LA IDEA QUE SE TRASPLANTA (de `alphaonedev/ai-memory-mcp`,
//! `src/handlers/accept_provenance.rs`):
//!
//! 1. La procedencia se **negocia por cabecera** (`Accept-Provenance`) y el
//!    valor se interpreta de forma **tolerantemente**: un valor desconocido
//!    cae en el valor por defecto en vez de romper al cliente.
//! 2. Hay dos **formas**: la minima (quien escribe y desde donde) y la verbosa
//!    (ademas, la derivacion: nivel de confianza, frescura, nivel de
//!    atestacion).
//! 3. La forma por defecto es la **minima**: es la que un cliente puede
//!    entender sin romperse.
//! 4. La **admision** es lo que de verdad protege: una escritura remota sin
//!    procedencia se rechaza, y la forma solo decide cuanta info se exige.
//!
//! QUE SE TRASPLANTA Y QUE NO
//!
//! - Se trasplantan `ProvenanceShape` y `resolve_from_headers`, con los
//!   nombres y el comportamiento en espanol, y sin `axum`: aqui se
//!   negocia con pares de cadenas.
//! - NO se trasplanta el envelope de recall ni los campos derivados del Gap 7:
//!   en el daemon los aporta `credentials.rs` y `signing_vault.rs`.
//! - Sin dependencias externas: solo `std`.
//!
//! PUERTO: alphaonedev/ai-memory-mcp `src/handlers/accept_provenance.rs`
//! (`ProvenanceShape`, `resolve_from_headers`, `parse_value`) — Apache-2.0
//! — 2026-12-04.

/// Cuanta procedencia se pide a una escritura remota.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FormaProcedencia {
    /// Solo quien escribe y desde donde. Es la forma por defecto.
    #[default]
    Minima,
    /// Ademas, la derivacion: confianza, frescura y nivel de atestacion.
    Verbosa,
}

impl FormaProcedencia {
    /// Si se pide la decoracion completa.
    pub fn es_verbosa(self) -> bool {
        matches!(self, FormaProcedencia::Verbosa)
    }

    /// Si la forma pide mas campos de los que trae la minima.
    pub fn exige_derivacion(self) -> bool {
        self.es_verbosa()
    }
}

/// Que decide la admision de una escritura remota.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Se admite: hay procedencia y llega al nivel pedido.
    Admitir,
    /// Se admite, pero la procedencia no llega al nivel pedido: entra con
    /// menos garantia de la que se pidio, y el aviso lo deja escrito.
    AdmitirConAviso,
    /// Se rechaza: no hay procedencia.
    Rechazar,
}

/// Nombre de la cabecera que negocia la forma.
pub const CABECERA: &str = "accept-provenance";

/// Resuelve la forma a partir de las cabeceras de la peticion.
///
/// Se compara sin distinguir mayusculas y se recorta el valor. Una cabecera
/// ausente, vacia o con un valor desconocido cae en la forma por defecto:
/// cortar al cliente por un valor que todavia no existe rompe la
/// compatibilidad hacia delante.
pub fn resolver_de_cabeceras(cabeceras: &[(String, String)]) -> FormaProcedencia {
    cabeceras
        .iter()
        .find(|(nombre, _)| nombre.trim().eq_ignore_ascii_case(CABECERA))
        .map(|(_, valor)| parsear_valor(valor))
        .unwrap_or_default()
}

/// Resuelve la forma a partir del valor crudo de la cabecera.
pub fn parsear_valor(bruto: &str) -> FormaProcedencia {
    let valor = bruto.trim();
    if valor.eq_ignore_ascii_case("verbose") {
        FormaProcedencia::Verbosa
    } else {
        FormaProcedencia::Minima
    }
}

/// Decide si una escritura remota puede entrar.
///
/// * Sin procedencia: se rechaza. Pedir mas forma **no** exime de la
///   procedencia.
/// * Con procedencia del nivel pedido: se admite.
/// * Con procedencia de menos nivel del pedido: se admite con aviso, porque
///   lo que falta es la derivacion (confianza, frescura, atestacion), no la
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

    /// La cabecera "verbose" pide la forma verbosa.
    #[test]
    fn la_cabecera_verbose_pide_forma_verbosa() {
        let h = cabeceras(&[("accept-provenance", "verbose")]);
        assert_eq!(resolver_de_cabeceras(&h), FormaProcedencia::Verbosa);
        assert!(resolver_de_cabeceras(&h).es_verbosa());
    }

    /// Sin cabecera, la forma por defecto es la minima.
    #[test]
    fn la_forma_por_defecto_es_la_minima() {
        assert_eq!(
            resolver_de_cabeceras(&cabeceras(&[])),
            FormaProcedencia::Minima
        );
        assert!(!resolver_de_cabeceras(&cabeceras(&[])).es_verbosa());
    }

    /// Un valor desconocido o vacio cae en la minima: no se rompe el cliente.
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

    /// El nombre de la cabecera no distingue mayusculas.
    #[test]
    fn el_nombre_de_la_cabecera_no_distingue_mayusculas() {
        let h = cabeceras(&[("Accept-Provenance", "VERBOSE")]);
        assert_eq!(resolver_de_cabeceras(&h), FormaProcedencia::Verbosa);
    }

    /// Una escritura remota sin procedencia se rechaza.
    #[test]
    fn una_escritura_remota_sin_procedencia_se_rechaza() {
        assert_eq!(admision(FormaProcedencia::Minima, None), Decision::Rechazar);
        assert_eq!(
            admision(FormaProcedencia::Verbosa, None),
            Decision::Rechazar,
            "pedir mas forma no exime de la procedencia"
        );
    }

    /// Con procedencia del nivel pedido, entra.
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

    /// Si se pidio la forma verbosa y llega la minima, entra con aviso: lo
    /// que falta es la derivacion, no la identidad de quien escribe.
    #[test]
    fn la_procedencia_incompleta_entra_con_aviso() {
        assert_eq!(
            admision(FormaProcedencia::Verbosa, Some(FormaProcedencia::Minima)),
            Decision::AdmitirConAviso
        );
    }

    /// La forma verbosa exige mas campos que la minima.
    #[test]
    fn la_forma_verbosa_exige_mas_campos() {
        assert!(!FormaProcedencia::Minima.exige_derivacion());
        assert!(FormaProcedencia::Verbosa.exige_derivacion());
    }
}
