//! MegaDaemon v13.4 — Acceso a artefactos: como se combinan dos politicas.
//!
//! QUÉ RESUELVE
//!
//! El daemon concede permisos por artefacto (leer, cambiar, crear, borrar) y
//! esos permisos llegan de varios sitios a la vez: la clase de capacidad de la
//! herramienta (`tool_policy.rs`), el ambito del agente, el permiso concreto
//! que pidio el usuario y el techo global del entorno. El riesgo clasico es
//! que **al componerlos aparezca un permiso que ninguno tenia**.
//!
//! Este modulo hace que eso sea imposible, con dos reglas:
//!
//!   * **Combinar solo puede reducir.** La interseccion de dos accesos es
//!     acceso bit a bit: un permiso que falta en uno de los dos falta en el
//!     resultado. No hay forma de que la composicion amplie.
//!   * **El techo manda.** Si el entorno solo admite un conjunto de verbos,
//!     un derecho que ese techo no contiene se elimina **aunque** lo
//!     autorizara el ambito: el mas estrecho gana, y ampliar es imposible.
//!
//! Y un valor por defecto con criterio: enlazar un artefacto como contexto
//! concede **leer y nada mas**; el resto hay que pedirlo.
//!
//! PARA QUÉ SIRVE EN MEGADAEMON
//!
//! `tool_policy.rs` decide si una herramienta puede tocar algo. Con este
//! modulo, la decision se compone con una regla que no depende de quien
//! llama: el resultado de `interseccion` es siempre el mas estrecho de todos.
//! Eso convierte el "no se puede ampliar" en una propiedad del codigo y no
//! en una promesa.
//!
//! ORIGEN
//!
//! Trasplantado de `miuuyy/Octopus-SI-OS`
//! (`crates/octopus-policy/src/lib.rs`, MIT), concretamente `ArtifactVerb`,
//! `ArtifactAccess` (`read_only`, `none`, `full`, `allows`, `grants_any`,
//! `intersect`, `masked_by_verbs`) y `CapSet` (`intersect`, `without`,
//! `is_subset`). Se adaptan los nombres al castellano del daemon y se deja
//! fuera la parte del upstream que ata la politica a su propio formato de
//! declaracion.

use std::collections::BTreeSet;

/// Un verbo sobre un artefacto.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verbo {
    /// Leer el contenido.
    Leer,
    /// Modificar un artefacto existente.
    Cambiar,
    /// Crear un artefacto nuevo.
    Crear,
    /// Borrar un artefacto.
    Borrar,
}

impl Verbo {
    /// Todos los verbos, del mas suave al mas destructivo.
    pub const TODOS: [Verbo; 4] = [Self::Leer, Self::Cambiar, Self::Crear, Self::Borrar];

    /// El nombre del verbo, como se escribe en las trazas y en el journal.
    #[must_use]
    pub const fn nombre(&self) -> &'static str {
        match self {
            Self::Leer => "read",
            Self::Cambiar => "change",
            Self::Crear => "create",
            Self::Borrar => "delete",
        }
    }
}

/// Un conjunto de verbos.
///
/// Se usa para el techo del entorno (que verbos se admiten) y para los
/// verbos prohibidos.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConjuntoVerbos(BTreeSet<Verbo>);

impl ConjuntoVerbos {
    /// El conjunto vacio (no admite nada).
    #[must_use]
    pub fn vacio() -> Self {
        Self(BTreeSet::new())
    }

    /// El conjunto de los verbos dados.
    #[must_use]
    pub fn de_permitidos<I: IntoIterator<Item = Verbo>>(verbos: I) -> Self {
        Self(verbos.into_iter().collect())
    }

    /// Los cuatro verbos.
    #[must_use]
    pub fn todos() -> Self {
        Self::de_permitidos(Verbo::TODOS)
    }

    /// Interseccion con otro conjunto: solo quedan los verbos comunes.
    #[must_use]
    pub fn interseccion(&self, otro: &Self) -> Self {
        Self(self.0.intersection(&otro.0).copied().collect())
    }

    /// El conjunto sin los verbos dados.
    #[must_use]
    pub fn sin<I: IntoIterator<Item = Verbo>>(&self, prohibidos: I) -> Self {
        let prohibidos: BTreeSet<Verbo> = prohibidos.into_iter().collect();
        Self(
            self.0
                .iter()
                .copied()
                .filter(|v| !prohibidos.contains(v))
                .collect(),
        )
    }

    /// Si el conjunto contiene el verbo.
    #[must_use]
    pub fn contiene(&self, verbo: Verbo) -> bool {
        self.0.contains(&verbo)
    }

    /// Si el conjunto es subconjunto de otro.
    #[must_use]
    pub fn es_subconjunto(&self, otro: &Self) -> bool {
        self.0.is_subset(&otro.0)
    }

    /// Cuantos verbos tiene.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Si el conjunto esta vacio.
    #[must_use]
    pub fn esta_vacio(&self) -> bool {
        self.0.is_empty()
    }
}

/// Los derechos sobre un artefacto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccesoArtefacto {
    /// Leer.
    pub leer: bool,
    /// Modificar.
    pub cambiar: bool,
    /// Crear.
    pub crear: bool,
    /// Borrar.
    pub borrar: bool,
}

impl Default for AccesoArtefacto {
    fn default() -> Self {
        Self::solo_lectura()
    }
}

impl AccesoArtefacto {
    /// Enlazar un artefacto como contexto concede **leer y nada mas**: es el
    /// valor por defecto, y el resto hay que pedirlo.
    #[must_use]
    pub const fn solo_lectura() -> Self {
        Self {
            leer: true,
            cambiar: false,
            crear: false,
            borrar: false,
        }
    }

    /// Ningun derecho.
    #[must_use]
    pub const fn ninguno() -> Self {
        Self {
            leer: false,
            cambiar: false,
            crear: false,
            borrar: false,
        }
    }

    /// Todos los derechos.
    #[must_use]
    pub const fn completo() -> Self {
        Self {
            leer: true,
            cambiar: true,
            crear: true,
            borrar: true,
        }
    }

    /// Si este acceso concede el verbo.
    #[must_use]
    pub const fn permite(&self, verbo: Verbo) -> bool {
        match verbo {
            Verbo::Leer => self.leer,
            Verbo::Cambiar => self.cambiar,
            Verbo::Crear => self.crear,
            Verbo::Borrar => self.borrar,
        }
    }

    /// Si concede algun derecho.
    #[must_use]
    pub const fn concede_alguno(&self) -> bool {
        self.leer || self.cambiar || self.crear || self.borrar
    }

    /// La interseccion con otro acceso.
    ///
    /// Combinar **solo puede reducir**: un derecho que falta en cualquiera de
    /// los dos falta en el resultado. La interseccion es conmutativa,
    /// idempotente y nunca mas amplia que sus dos entradas.
    #[must_use]
    pub const fn interseccion(&self, otro: &Self) -> Self {
        Self {
            leer: self.leer && otro.leer,
            cambiar: self.cambiar && otro.cambiar,
            crear: self.crear && otro.crear,
            borrar: self.borrar && otro.borrar,
        }
    }

    /// Los derechos enmascarados por un techo de verbos.
    ///
    /// Un derecho que el techo no admite se elimina **aunque** este acceso lo
    /// tuviera: el techo mas estrecho gana y ampliar es imposible.
    #[must_use]
    pub fn enmascarado_por(&self, techo: &ConjuntoVerbos) -> Self {
        Self {
            leer: self.leer && techo.contiene(Verbo::Leer),
            cambiar: self.cambiar && techo.contiene(Verbo::Cambiar),
            crear: self.crear && techo.contiene(Verbo::Crear),
            borrar: self.borrar && techo.contiene(Verbo::Borrar),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_valor_por_defecto_es_solo_lectura() {
        let acceso = AccesoArtefacto::default();
        assert!(acceso.permite(Verbo::Leer));
        assert!(!acceso.permite(Verbo::Cambiar));
        assert!(!acceso.permite(Verbo::Crear));
        assert!(!acceso.permite(Verbo::Borrar));
    }

    #[test]
    fn ninguno_no_concede_nada_y_completo_lo_concede_todo() {
        assert!(!AccesoArtefacto::ninguno().concede_alguno());
        assert!(AccesoArtefacto::completo().concede_alguno());
        for verbo in Verbo::TODOS {
            assert!(AccesoArtefacto::completo().permite(verbo));
        }
    }

    #[test]
    fn la_interseccion_nunca_amplia() {
        let a = AccesoArtefacto::completo();
        let b = AccesoArtefacto::solo_lectura();
        let i = a.interseccion(&b);
        assert!(i.permite(Verbo::Leer));
        assert!(!i.permite(Verbo::Cambiar));
        assert!(!i.permite(Verbo::Crear));
        assert!(!i.permite(Verbo::Borrar));
    }

    #[test]
    fn la_interseccion_es_conmutativa_e_idempotente() {
        let a = AccesoArtefacto {
            leer: true,
            cambiar: true,
            crear: false,
            borrar: true,
        };
        let b = AccesoArtefacto {
            leer: true,
            cambiar: false,
            crear: false,
            borrar: false,
        };
        assert_eq!(a.interseccion(&b), b.interseccion(&a));
        assert_eq!(a.interseccion(&a), a);
    }

    #[test]
    fn la_interseccion_es_mas_estrecha_que_cada_entrada() {
        let a = AccesoArtefacto::completo();
        let b = AccesoArtefacto {
            leer: true,
            cambiar: false,
            crear: true,
            borrar: false,
        };
        let i = a.interseccion(&b);
        for verbo in Verbo::TODOS {
            assert!(!i.permite(verbo) || (a.permite(verbo) && b.permite(verbo)));
        }
    }

    #[test]
    fn el_techo_manda_sobre_un_derecho_autorizado() {
        let acceso = AccesoArtefacto::completo();
        let techo = ConjuntoVerbos::de_permitidos([Verbo::Leer]);
        let limitado = acceso.enmascarado_por(&techo);
        assert!(limitado.permite(Verbo::Leer));
        assert!(!limitado.permite(Verbo::Cambiar));
        assert!(!limitado.permite(Verbo::Crear));
        assert!(!limitado.permite(Verbo::Borrar));
    }

    #[test]
    fn un_techo_vacio_no_deja_pasar_nada() {
        let limitado = AccesoArtefacto::completo().enmascarado_por(&ConjuntoVerbos::vacio());
        assert!(!limitado.concede_alguno());
    }

    #[test]
    fn el_techo_nunca_amplia() {
        let acceso = AccesoArtefacto::solo_lectura();
        let techo = ConjuntoVerbos::todos();
        assert_eq!(acceso.enmascarado_por(&techo), acceso);
    }

    #[test]
    fn el_conjunto_interseca_resta_y_compara() {
        let a = ConjuntoVerbos::de_permitidos([Verbo::Leer, Verbo::Cambiar]);
        let b = ConjuntoVerbos::de_permitidos([Verbo::Cambiar, Verbo::Borrar]);
        let i = a.interseccion(&b);
        assert_eq!(i.len(), 1);
        assert!(i.contiene(Verbo::Cambiar));
        assert!(!i.contiene(Verbo::Leer));
        let sin = a.sin([Verbo::Cambiar]);
        assert!(sin.contiene(Verbo::Leer));
        assert!(!sin.contiene(Verbo::Cambiar));
        assert!(sin.es_subconjunto(&a));
        assert!(!a.es_subconjunto(&sin));
    }

    #[test]
    fn los_verbos_tienen_nombre_estable() {
        assert_eq!(Verbo::Leer.nombre(), "read");
        assert_eq!(Verbo::Cambiar.nombre(), "change");
        assert_eq!(Verbo::Crear.nombre(), "create");
        assert_eq!(Verbo::Borrar.nombre(), "delete");
    }
}
