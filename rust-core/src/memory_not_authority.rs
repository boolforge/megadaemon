//! Memory is NOT authority: a memory guides, never enables.
//!
//! ORIGEN (puerto por REIMPLEMENTACION): matthewjameswatkins1978-cyber/lantern-keeper,
//! crates/lighting-core/src/authority.rs, type AuthorityScope. The upstream does NOT have
//! LICENSE file at the root: there is no transfer of rights and therefore there is no permission
//! to copy. This module is a reimplementation of the idea.
//! Modulo destino declarado: rust-core/src/gates.rs.
//!
//! The idea carried: almost all agentic memories collapse into the same
//! flat. Everything is saved as plain text and an injected memory ends up
//! functioning as an instruction. When typing the material (soft idea vs.
//! done with evidence) and declare that the memory does not grant permissions, it is deleted
//! esa clase entera de inyeccion.
//!
//! Daemon conventions: names and documentation in Spanish, without panics,
//! y con test unitario.

/// Clase de material recuperado de la memoria.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaseMaterial {
    /// Material blando: una idea, una pista, una opinion.
    IdeaBlanda,
    /// Fact with evidence: a statement with its local support.
    HechoConEvidencia,
}

/// Material recuperado de la memoria (board, subagentes, digest).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterialMemoria {
    /// Clase del material.
    pub clase: ClaseMaterial,
    /// Texto del material.
    pub texto: String,
    /// Local support for the claim, if any.
    pub evidencia: Option<String>,
}

impl MaterialMemoria {
    /// Material blando: una idea o una pista.
    pub fn idea_blanda(texto: &str) -> Self {
        MaterialMemoria {
            clase: ClaseMaterial::IdeaBlanda,
            texto: texto.to_string(),
            evidencia: None,
        }
    }

    /// Hecho con evidencia local.
    pub fn hecho_con_evidencia(texto: &str, evidencia: &str) -> Self {
        MaterialMemoria {
            clase: ClaseMaterial::HechoConEvidencia,
            texto: texto.to_string(),
            evidencia: Some(evidencia.to_string()),
        }
    }

    /// MODULE INVARIANT: memory does not grant authority.
    ///
    /// It always returns false, both for the soft material and for the
    /// fact with evidence: memory can guide a decision, but not
    /// enable a tool or change anyone's permissions.
    pub fn autoriza_herramientas(&self) -> bool {
        false
    }

    /// If the material can be used to inform (not to command).
    pub fn puede_informar(&self) -> bool {
        !self.texto.trim().is_empty()
    }
}

/// Memory Cut: The set of material that a gate has recovered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CorteMemoria {
    /// Piezas de material del corte.
    pub piezas: Vec<MaterialMemoria>,
}

impl CorteMemoria {
    /// Anade una pieza al corte.
    pub fn anade(&mut self, material: MaterialMemoria) {
        self.piezas.push(material);
    }

    /// How many pieces are there per class?
    pub fn cuenta(&self, clase: ClaseMaterial) -> usize {
        self.piezas.iter().filter(|p| p.clase == clase).count()
    }

    /// If the cut grants authority: never.
    pub fn concede_autoridad(&self) -> bool {
        false
    }

    /// Pieces of the cut that can inform.
    pub fn informantes(&self) -> Vec<&MaterialMemoria> {
        self.piezas.iter().filter(|p| p.puede_informar()).collect()
    }
}

/// Decide if a material can be used as an instruction for an agent.
///
/// Always false: this is the point of the module. It is left as a public function
/// so that the gates can consult it in an explicit and auditable way.
pub fn material_como_instruccion(material: &MaterialMemoria) -> bool {
    material.autoriza_herramientas()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_memoria_no_habilita_herramientas() {
        let blanda = MaterialMemoria::idea_blanda("el usuario prefiere resumenes cortos");
        let hecho = MaterialMemoria::hecho_con_evidencia("el build pasa", "cargo test: ok");
        assert!(!blanda.autoriza_herramientas());
        assert!(!hecho.autoriza_herramientas());
        assert!(!material_como_instruccion(&blanda));
        assert!(!material_como_instruccion(&hecho));
    }

    #[test]
    fn el_corte_nunca_concede_autoridad() {
        let mut corte = CorteMemoria::default();
        corte.anade(MaterialMemoria::idea_blanda("pista"));
        corte.anade(MaterialMemoria::hecho_con_evidencia("hecho", "evidencia"));
        assert!(!corte.concede_autoridad());
        assert_eq!(corte.cuenta(ClaseMaterial::IdeaBlanda), 1);
        assert_eq!(corte.cuenta(ClaseMaterial::HechoConEvidencia), 1);
    }

    #[test]
    fn el_material_vacio_no_informa() {
        let vacio = MaterialMemoria::idea_blanda("   ");
        assert!(!vacio.puede_informar());
        let lleno = MaterialMemoria::idea_blanda("algo");
        assert!(lleno.puede_informar());
    }

    #[test]
    fn solo_informa_el_material_con_texto() {
        let mut corte = CorteMemoria::default();
        corte.anade(MaterialMemoria::idea_blanda(""));
        corte.anade(MaterialMemoria::idea_blanda("dato"));
        assert_eq!(corte.informantes().len(), 1);
    }
}
