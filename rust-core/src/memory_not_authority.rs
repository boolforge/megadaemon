//! La memoria NO es autoridad: un recuerdo orienta, nunca habilita.
//!
//! ORIGEN (puerto por REIMPLEMENTACION): matthewjameswatkins1978-cyber/lantern-keeper,
//! crates/lighting-core/src/authority.rs, tipo AuthorityScope. El upstream NO tiene
//! fichero LICENSE en la raiz: no hay cesion de derechos y por tanto no hay permiso
//! para copiar. Este modulo es una reimplementacion propia de la idea.
//! Modulo destino declarado: rust-core/src/gates.rs.
//!
//! La idea que se porta: casi todas las memorias agenticas collapsan en un mismo
//! plano. Todo se guarda como texto plano y un recuerdo inyectado acaba
//! funcionando como instruccion. Al tipar el material (idea blanda frente a
//! hecho con evidencia) y declarar que la memoria no concede permisos, se elimina
//! esa clase entera de inyeccion.
//!
//! Convenciones del daemon: nombres y documentacion en espanol, sin panics,
//! y con test unitario.

/// Clase de material recuperado de la memoria.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaseMaterial {
    /// Material blando: una idea, una pista, una opinion.
    IdeaBlanda,
    /// Hecho con evidencia: una afirmacion con su respaldo local.
    HechoConEvidencia,
}

/// Material recuperado de la memoria (board, subagentes, digest).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterialMemoria {
    /// Clase del material.
    pub clase: ClaseMaterial,
    /// Texto del material.
    pub texto: String,
    /// Respaldo local de la afirmacion, si lo hay.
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

    /// INVARIANTE DEL MODULO: la memoria no concede autoridad.
    ///
    /// Siempre devuelve false, tanto para el material blando como para el
    /// hecho con evidencia: la memoria puede orientar una decision, pero no
    /// habilita una herramienta ni cambia los permisos de nadie.
    pub fn autoriza_herramientas(&self) -> bool {
        false
    }

    /// Si el material puede usarse para informar (no para mandar).
    pub fn puede_informar(&self) -> bool {
        !self.texto.trim().is_empty()
    }
}

/// Corte de memoria: el conjunto de material que un gate ha recuperado.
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

    /// Cuantas piezas hay por clase.
    pub fn cuenta(&self, clase: ClaseMaterial) -> usize {
        self.piezas.iter().filter(|p| p.clase == clase).count()
    }

    /// Si el corte concede autoridad: nunca.
    pub fn concede_autoridad(&self) -> bool {
        false
    }

    /// Piezas del corte que pueden informar.
    pub fn informantes(&self) -> Vec<&MaterialMemoria> {
        self.piezas.iter().filter(|p| p.puede_informar()).collect()
    }
}

/// Decide si un material puede usarse como instruccion para un agente.
///
/// Siempre false: este es el punto del modulo. Se deja como funcion publica
/// para que los gates puedan consultarla de forma explicita y auditable.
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
