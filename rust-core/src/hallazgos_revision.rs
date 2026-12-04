//! MegaDaemon v13.4 — Hallazgos de revision: que bloquea una aprobacion.
//!
//! QUÉ RESUELVE
//!
//! La auto-mejora del daemon (`agent_mejora.rs`) aprende de las revisiones
//! que recibe, pero un hallazgo de verdad no es un texto suelto: tiene una
//! **importancia** y una **regla** que incumple. Este modulo da ese modelo:
//!
//!   * `Bloqueante` (BLOCKER): logica rota, compilacion o gate;
//!   * `Mayor` (MAJOR): desviacion no explicada de una especificacion;
//!   * `Menor` (MINOR): consejo que nunca bloquea una aprobacion.
//!
//! Y dos reglas que el upstream aprendio a base de equivocarse:
//!
//!   1. **Solo los hallazgos menores permiten aprobar.** Un veredicto de
//!      aprobacion con un bloqueante o un mayor abiertos es una
//!      contradiccion, y el daemon debe detectarla en vez de fiarse del
//!      veredicto.
//!   2. **Una explicacion aceptada protege hasta que el fichero cambia.** Si
//!      un revisor acepto la explicacion de un hallazgo, ese hallazgo deja
//!      de bloquear mientras su fichero no cambie; en cuanto el fichero
//!      cambia, la explicacion deja de valer y el hallazgo vuelve a contar.
//!
//! PARA QUÉ SIRVE EN MEGADAEMON
//!
//! `agent_mejora.rs` decide que propuesta se aplica y cual se descarta. Con
//! este modelo puede **contar con la verdad**: no basta con que el modelo
//! diga 'aprobado', hay que comprobar que no hay hallazgos que bloqueen, y
//! hay que saber que una aprobacion vieja deja de valer cuando el codigo
//! que justificaba cambia.
//!
//! ORIGEN
//!
//! Trasplantado de `mateusz-szczyrzyca/team-agents`
//! (`crates/agent-core/src/review_findings.rs`, MIT). Del upstream se toma el
//! nucleo de decision (la escala de importancia, la regla de aprobacion y la
//! proteccion de la explicacion aceptada); el parser del protocolo de texto
//! del reporte (`parse_report`) no se porta todavia: es un lexer de un
//! formato concreto de su repo, y aqui el daemon recibe los hallazgos ya
//! estructurados.

/// La importancia de un hallazgo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severidad {
    /// Logica rota, compilacion o gate.
    Bloqueante,
    /// Desviacion no explicada de una especificacion.
    Mayor,
    /// Consejo que nunca bloquea una aprobacion.
    Menor,
}

impl Severidad {
    /// La palabra que se usa en los informes y en el estado.
    #[must_use]
    pub const fn palabra(&self) -> &'static str {
        match self {
            Self::Bloqueante => "BLOCKER",
            Self::Mayor => "MAJOR",
            Self::Menor => "MINOR",
        }
    }

    /// Si un hallazgo abierto con esta importancia impide aprobar.
    #[must_use]
    pub const fn bloquea(&self) -> bool {
        !matches!(self, Self::Menor)
    }

    /// Lee la palabra de un informe (`BLOCKER`, `MAJOR`, `MINOR`).
    #[must_use]
    pub fn desde_palabra(palabra: &str) -> Option<Self> {
        match palabra.trim() {
            "BLOCKER" => Some(Self::Bloqueante),
            "MAJOR" => Some(Self::Mayor),
            "MINOR" => Some(Self::Menor),
            _ => None,
        }
    }
}

/// Un hallazgo de revision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hallazgo {
    /// Su importancia.
    pub severidad: Severidad,
    /// La regla de la especificacion que se incumple, separada de la
    /// importancia.
    pub regla: String,
    /// Fichero y linea, u otra localizacion concreta.
    pub sitio: String,
    /// Que pasa y como se arregla.
    pub texto: String,
    /// Como se comprueba que esta arreglado.
    pub comprobacion: String,
    /// Si un revisor acepto la explicacion de este hallazgo.
    pub aceptada: bool,
}

impl Hallazgo {
    /// Un hallazgo sin explicacion aceptada.
    #[must_use]
    pub fn nuevo(
        severidad: Severidad,
        regla: &str,
        sitio: &str,
        texto: &str,
        comprobacion: &str,
    ) -> Self {
        Self {
            severidad,
            regla: regla.to_string(),
            sitio: sitio.to_string(),
            texto: texto.to_string(),
            comprobacion: comprobacion.to_string(),
            aceptada: false,
        }
    }

    /// Un hallazgo con la explicacion ya aceptada por un revisor.
    #[must_use]
    pub fn aceptado(mut self) -> Self {
        self.aceptada = true;
        self
    }

    /// La importancia con la que este hallazgo cuenta **ahora**.
    ///
    /// Una explicacion aceptada deja el hallazgo en `Menor` mientras su
    /// fichero no cambie: en cuanto el fichero cambia, la explicacion deja
    /// de valer y el hallazgo vuelve a su importancia original.
    #[must_use]
    pub fn severidad_efectiva(&self, sitio_cambiado: bool) -> Severidad {
        if self.aceptada && !sitio_cambiado {
            Severidad::Menor
        } else {
            self.severidad
        }
    }
}

/// El veredicto de una revision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Veredicto {
    /// Se aprueba el trabajo.
    Aprobar,
    /// Se pide cambio.
    PedirCambios,
}

impl Veredicto {
    /// La palabra del veredicto.
    #[must_use]
    pub const fn palabra(&self) -> &'static str {
        match self {
            Self::Aprobar => "APPROVE",
            Self::PedirCambios => "REQUEST_CHANGES",
        }
    }
}

/// Los hallazgos que impiden aprobar, contando la proteccion de las
/// explicaciones aceptadas.
///
/// `sitios_cambiados` son los ficheros que han cambiado desde la ultima
/// revision: ahi la explicacion aceptada deja de valer.
#[must_use]
pub fn bloqueantes<'a>(hallazgos: &'a [Hallazgo], sitios_cambiados: &[&str]) -> Vec<&'a Hallazgo> {
    hallazgos
        .iter()
        .filter(|h| {
            let cambiado = sitios_cambiados.iter().any(|s| s == &h.sitio);
            h.severidad_efectiva(cambiado).bloquea()
        })
        .collect()
}

/// Si el veredicto es coherente con los hallazgos.
///
/// Aprobar exige que no haya ningun hallazgo bloqueante; pedir cambios exige
/// que haya al menos uno. Un veredicto que no cumple eso es una
/// contradiccion y no se puede usar.
#[must_use]
pub fn veredicto_consistente(
    veredicto: Veredicto,
    hallazgos: &[Hallazgo],
    sitios_cambiados: &[&str],
) -> bool {
    let hay_bloqueantes = !bloqueantes(hallazgos, sitios_cambiados).is_empty();
    match veredicto {
        Veredicto::Aprobar => !hay_bloqueantes,
        Veredicto::PedirCambios => hay_bloqueantes,
    }
}

/// Un resumen de una linea para el journal de auto-mejora.
#[must_use]
pub fn resumen(hallazgos: &[Hallazgo]) -> String {
    let blockers = hallazgos
        .iter()
        .filter(|h| h.severidad == Severidad::Bloqueante)
        .count();
    let mayores = hallazgos
        .iter()
        .filter(|h| h.severidad == Severidad::Mayor)
        .count();
    let menores = hallazgos
        .iter()
        .filter(|h| h.severidad == Severidad::Menor)
        .count();
    format!("{blockers} BLOCKER, {mayores} MAJOR, {menores} MINOR")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bloqueante() -> Hallazgo {
        Hallazgo::nuevo(
            Severidad::Bloqueante,
            "R-1",
            "src/a.rs:10",
            "logica rota",
            "cargo test",
        )
    }

    fn mayor() -> Hallazgo {
        Hallazgo::nuevo(
            Severidad::Mayor,
            "R-2",
            "src/b.rs:3",
            "desviacion",
            "revisar",
        )
    }

    fn menor() -> Hallazgo {
        Hallazgo::nuevo(Severidad::Menor, "R-3", "src/c.rs:1", "consejo", "nada")
    }

    #[test]
    fn las_palabras_son_las_del_protocolo() {
        assert_eq!(Severidad::Bloqueante.palabra(), "BLOCKER");
        assert_eq!(Severidad::Mayor.palabra(), "MAJOR");
        assert_eq!(Severidad::Menor.palabra(), "MINOR");
        assert_eq!(Severidad::desde_palabra("MAJOR"), Some(Severidad::Mayor));
        assert_eq!(Severidad::desde_palabra("maj"), None);
    }

    #[test]
    fn solo_el_menor_no_bloquea() {
        assert!(Severidad::Bloqueante.bloquea());
        assert!(Severidad::Mayor.bloquea());
        assert!(!Severidad::Menor.bloquea());
    }

    #[test]
    fn aprobar_sin_bloqueantes_es_coherente() {
        let hallazgos = vec![menor()];
        assert!(veredicto_consistente(Veredicto::Aprobar, &hallazgos, &[]));
        assert!(!veredicto_consistente(
            Veredicto::PedirCambios,
            &hallazgos,
            &[]
        ));
    }

    #[test]
    fn un_veredicto_que_contradice_los_hallazgos_no_es_coherente() {
        let hallazgos = vec![bloqueante()];
        assert!(!veredicto_consistente(Veredicto::Aprobar, &hallazgos, &[]));
        assert!(veredicto_consistente(
            Veredicto::PedirCambios,
            &hallazgos,
            &[]
        ));
    }

    #[test]
    fn un_mayor_tambien_impide_aprobar() {
        let hallazgos = vec![mayor()];
        assert!(!veredicto_consistente(Veredicto::Aprobar, &hallazgos, &[]));
    }

    #[test]
    fn una_explicacion_aceptada_no_bloquea_hasta_que_cambia_el_fichero() {
        let hallazgo = mayor().aceptado();
        assert_eq!(hallazgo.severidad_efectiva(false), Severidad::Menor);
        assert_eq!(hallazgo.severidad_efectiva(true), Severidad::Mayor);
    }

    #[test]
    fn la_explicacion_aceptada_solo_protege_a_su_fichero() {
        let hallazgo = mayor().aceptado();
        let hallazgos = vec![hallazgo];
        assert!(bloqueantes(&hallazgos, &[]).is_empty());
        assert_eq!(bloqueantes(&hallazgos, &["otro.rs"]).len(), 0);
        assert_eq!(bloqueantes(&hallazgos, &["src/b.rs:3"]).len(), 1);
    }

    #[test]
    fn el_resumen_cuenta_por_importancia() {
        let hallazgos = vec![bloqueante(), mayor(), menor(), menor()];
        assert_eq!(resumen(&hallazgos), "1 BLOCKER, 1 MAJOR, 2 MINOR");
    }

    #[test]
    fn sin_hallazgos_no_hay_bloqueantes() {
        assert!(bloqueantes(&[], &[]).is_empty());
        assert!(veredicto_consistente(Veredicto::Aprobar, &[], &[]));
    }
}
