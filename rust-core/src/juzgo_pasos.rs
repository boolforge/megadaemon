//! MegaDaemon v13.4 — Juez de pasos: separa lo CONFIRMADO de lo merely DECLARADO.
//!
//! QUÉ RESUELVE
//!
//! Cuando un agente (o una delegación) marca un paso como «hecho», ese
//! «hecho» no es lo mismo que «comprobado». Este módulo introduce un
//! **juicio** de tres estados para cada paso terminado:
//!
//!   * `Confirmado` — el paso nombra una comprobación y la comprobación pasa;
//!   * `Declarado` — el paso no tiene comprobación, su comprobación es un
//!     revisor, las comprobaciones están desactivadas, o su comando está
//!     **rechazado** por la política;
//!   * `Discrepancia` — el paso está terminado y su comprobación falla.
//!
//! Y decide **qué se hace** con la comprobación de un paso que acaba de
//! terminar: ejecutarla con límite de tiempo, ejecutarla sin límite, no
//! ejecutarla porque está rechazada, o no ejecutarla porque las
//! comprobaciones están desactivadas.
//!
//! POR QUÉ IMPORTA EN MEGADAEMON
//!
//! El motor de delegación (`delegate.rs`) necesita distinguir «delegado y
//! comprobado» de «delegado y dicho». Sin esa distinción, un plan que se
//! auto-declara completado infla la calidad medida de una cuenta (la EWMA
//! de `delegate.rs` subiría con pasos nunca verificados) y el motor pierde
//! la capacidad de re-juzgar un paso que quedó en discrepancia.
//!
//! CÓMO SE USA
//!
//! El módulo no depende de ningún tipo de plan concreto: define el trait
//! `Paso`, con el que se puede alimentar desde el plan de delegación, el de
//! tareas o el de skills. Todo es puro y testeable sin red.
//!
//! ORIGEN
//!
//! Trasplantado de `mateusz-szczyrzyca/team-agents`
//! (`crates/agent-core/src/plan_judge.rs`, MIT) y adaptado: en vez de
//! atarse a los tipos `Plan`/`Step`/`ItemId` de aquel repo, el módulo define
//! `Paso`/`Chequeo`/`EstadoPaso` propios. La lógica de selección de pasos a
//! juzgar y la de rechazo de comandos son las del upstream.

use std::collections::HashMap;

/// Estado de un paso dentro de un plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EstadoPaso {
    /// El paso todavía no se ha terminado.
    Pendiente,
    /// El paso se ha terminado (aun sin comprobar).
    Hecho,
}

/// La comprobación que el plan exige para dar por bueno un paso.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chequeo {
    /// Un revisor (humano o agente) decide: no hay comando que ejecutar.
    Revisor,
    /// Basta con que exista algo (una ruta, un glob, ...).
    Existe(String),
    /// Un comando que hay que ejecutar y cuyo resultado decide.
    Comando(String),
}

/// Veredicto sobre un paso terminado.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EstadoJuzgo {
    /// El paso nombra una comprobación y la comprobación pasó.
    Confirmado,
    /// El paso no se comprobó de verdad: sin comprobación, con revisor, con
    /// comprobaciones desactivadas o con el comando rechazado.
    Declarado,
    /// El paso está terminado y su comprobación falla.
    Discrepancia,
}

impl EstadoJuzgo {
    /// El estado como cadena corta (`confirmed`, `declared`, `mismatch`).
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Confirmado => "confirmed",
            Self::Declarado => "declared",
            Self::Discrepancia => "mismatch",
        }
    }
}

/// Qué se hace con la comprobación de un paso que acaba de terminar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EjecucionChequeo {
    /// El paso se juzga sin comando: no tiene comprobación, su comprobación
    /// es un revisor, o es una existencia.
    EnLinea,
    /// El comando es un gate rechazado: el paso queda declarado y no corre
    /// ningún comando.
    Rechazada,
    /// Las comprobaciones están desactivadas (`segundos = 0`): el paso queda
    /// declarado y no corre ningún comando.
    Desactivada,
    /// El comando corre en el worktree con el límite de tiempo.
    Ejecutar(String),
}

/// Vista mínima de un paso, para no atar el módulo a un tipo de plan.
pub trait Paso {
    /// Identificador estable del paso dentro de su plan.
    fn id(&self) -> &str;
    /// Estado actual del paso.
    fn estado(&self) -> EstadoPaso;
    /// Huella del contenido del paso: si cambia, el paso se vuelve a juzgar.
    fn huella(&self) -> String;
    /// Comprobación que el plan exige para ese paso, si alguna.
    fn chequeo(&self) -> Option<&Chequeo>;
}

/// Si `comando` está **rechazado** por alguno de los prefijos de gate.
///
/// La comparación es por **palabras completas**, no por subcadena: el
/// prefijo `git push` rechaza `git push --force` pero no `git pushx`.
#[must_use]
pub fn comando_rechazado(comando: &str, rechazados: &[String]) -> bool {
    rechazados.iter().any(|prefijo| {
        let mut palabras = comando.split_whitespace();
        let mut pref = prefijo.split_whitespace().peekable();
        pref.peek().is_some() && pref.all(|palabra| palabras.next() == Some(palabra))
    })
}

/// Los pasos de `actual` que hay que juzgar.
///
/// Se juzga un paso si está terminado **y** además:
///
///   * no estaba en el plan anterior, o
///   * estaba pero no estaba terminado, o
///   * no tiene veredicto anterior, o
///   * su veredicto anterior fue `Discrepancia` (se re-juzga), o
///   * su contenido cambió respecto al plan anterior.
///
/// Un paso que **no** está terminado nunca se juzga.
#[must_use]
pub fn pasos_a_juzgar<'a, P: Paso>(
    actual: &'a [P],
    anterior: Option<&[P]>,
    veredicto_anterior: impl Fn(&str) -> Option<EstadoJuzgo>,
) -> Vec<&'a P> {
    let previos: HashMap<&str, &P> = match anterior {
        Some(pasos) => pasos.iter().map(|p| (p.id(), p)).collect(),
        None => HashMap::new(),
    };
    let mut a_juzgar: Vec<&P> = Vec::new();
    for paso in actual {
        if paso.estado() != EstadoPaso::Hecho {
            continue;
        }
        let Some(previo) = previos.get(paso.id()).copied() else {
            a_juzgar.push(paso);
            continue;
        };
        if previo.estado() != EstadoPaso::Hecho {
            a_juzgar.push(paso);
            continue;
        }
        match veredicto_anterior(paso.id()) {
            None => a_juzgar.push(paso),
            Some(EstadoJuzgo::Discrepancia) => a_juzgar.push(paso),
            Some(_) => {
                if previo.huella() != paso.huella() {
                    a_juzgar.push(paso);
                }
            }
        }
    }
    a_juzgar
}

/// Qué se hace con la comprobación de un paso que acaba de terminar.
#[must_use]
pub fn ejecucion_chequeo(
    chequeo: Option<&Chequeo>,
    segundos: u64,
    rechazados: &[String],
) -> EjecucionChequeo {
    match chequeo {
        None | Some(Chequeo::Revisor | Chequeo::Existe(_)) => EjecucionChequeo::EnLinea,
        Some(Chequeo::Comando(comando)) => {
            if comando_rechazado(comando, rechazados) {
                EjecucionChequeo::Rechazada
            } else if segundos == 0 {
                EjecucionChequeo::Desactivada
            } else {
                EjecucionChequeo::Ejecutar(comando.clone())
            }
        }
    }
}

/// Los pasos de `actual` que hay que juzgar al final de una vuelta, en el
/// orden del plan, con lo que se hace con la comprobación de cada uno.
#[must_use]
pub fn pasos_a_ejecutar<'a, P: Paso>(
    actual: &'a [P],
    anterior: Option<&[P]>,
    veredicto_anterior: impl Fn(&str) -> Option<EstadoJuzgo>,
    segundos: u64,
    rechazados: &[String],
) -> Vec<(String, EjecucionChequeo)> {
    pasos_a_juzgar(actual, anterior, veredicto_anterior)
        .into_iter()
        .map(|paso| {
            (
                paso.id().to_string(),
                ejecucion_chequeo(paso.chequeo(), segundos, rechazados),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Paso de prueba.
    #[derive(Clone, Debug)]
    struct PasoPrueba {
        id: String,
        estado: EstadoPaso,
        huella: String,
        chequeo: Option<Chequeo>,
    }

    impl PasoPrueba {
        fn nuevo(id: &str, estado: EstadoPaso, huella: &str) -> Self {
            Self {
                id: id.to_string(),
                estado,
                huella: huella.to_string(),
                chequeo: None,
            }
        }

        fn con_chequeo(mut self, chequeo: Chequeo) -> Self {
            self.chequeo = Some(chequeo);
            self
        }
    }

    impl Paso for PasoPrueba {
        fn id(&self) -> &str {
            &self.id
        }
        fn estado(&self) -> EstadoPaso {
            self.estado
        }
        fn huella(&self) -> String {
            self.huella.clone()
        }
        fn chequeo(&self) -> Option<&Chequeo> {
            self.chequeo.as_ref()
        }
    }

    #[test]
    fn un_paso_pendiente_no_se_juzga() {
        let actual = vec![PasoPrueba::nuevo("a", EstadoPaso::Pendiente, "texto")];
        let a_juzgar = pasos_a_juzgar(&actual, None, |_| None);
        assert!(a_juzgar.is_empty());
    }

    #[test]
    fn un_paso_nuevo_si_se_juzga() {
        let actual = vec![PasoPrueba::nuevo("a", EstadoPaso::Hecho, "texto")];
        let a_juzgar = pasos_a_juzgar(&actual, None, |_| None);
        assert_eq!(a_juzgar.len(), 1);
        assert_eq!(a_juzgar[0].id(), "a");
    }

    #[test]
    fn un_paso_igual_ya_juzgado_no_se_vuelve_a_juzgar() {
        let anterior = vec![PasoPrueba::nuevo("a", EstadoPaso::Hecho, "texto")];
        let actual = vec![PasoPrueba::nuevo("a", EstadoPaso::Hecho, "texto")];
        let a_juzgar = pasos_a_juzgar(&actual, Some(&anterior), |_| Some(EstadoJuzgo::Confirmado));
        assert!(a_juzgar.is_empty());
    }

    #[test]
    fn un_paso_que_cambio_de_texto_se_juzga() {
        let anterior = vec![PasoPrueba::nuevo("a", EstadoPaso::Hecho, "texto viejo")];
        let actual = vec![PasoPrueba::nuevo("a", EstadoPaso::Hecho, "texto nuevo")];
        let a_juzgar = pasos_a_juzgar(&actual, Some(&anterior), |_| Some(EstadoJuzgo::Confirmado));
        assert_eq!(a_juzgar.len(), 1);
    }

    #[test]
    fn una_discrepancia_se_vuelve_a_juzgar() {
        let anterior = vec![PasoPrueba::nuevo("a", EstadoPaso::Hecho, "texto")];
        let actual = vec![PasoPrueba::nuevo("a", EstadoPaso::Hecho, "texto")];
        let a_juzgar = pasos_a_juzgar(&actual, Some(&anterior), |_| {
            Some(EstadoJuzgo::Discrepancia)
        });
        assert_eq!(a_juzgar.len(), 1);
    }

    #[test]
    fn sin_veredicto_anterior_el_paso_se_juzga() {
        let anterior = vec![PasoPrueba::nuevo("a", EstadoPaso::Hecho, "texto")];
        let actual = vec![PasoPrueba::nuevo("a", EstadoPaso::Hecho, "texto")];
        let a_juzgar = pasos_a_juzgar(&actual, Some(&anterior), |_| None);
        assert_eq!(a_juzgar.len(), 1);
    }

    #[test]
    fn un_paso_que_antes_no_terminaba_se_juzga() {
        let anterior = vec![PasoPrueba::nuevo("a", EstadoPaso::Pendiente, "texto")];
        let actual = vec![PasoPrueba::nuevo("a", EstadoPaso::Hecho, "texto")];
        let a_juzgar = pasos_a_juzgar(&actual, Some(&anterior), |_| Some(EstadoJuzgo::Confirmado));
        assert_eq!(a_juzgar.len(), 1);
    }

    #[test]
    fn el_prefijo_rechazado_es_por_palabras_completas() {
        let rechazados = vec!["git push".to_string()];
        assert!(comando_rechazado("git push --force", &rechazados));
        assert!(comando_rechazado("  git   push  ", &rechazados));
        assert!(!comando_rechazado("git pushx", &rechazados));
        assert!(!comando_rechazado("git status", &rechazados));
    }

    #[test]
    fn sin_prefijos_no_hay_rechazos() {
        assert!(!comando_rechazado("git push", &[]));
    }

    #[test]
    fn la_comprobacion_sin_comando_se_juzga_en_linea() {
        assert_eq!(ejecucion_chequeo(None, 60, &[]), EjecucionChequeo::EnLinea);
        assert_eq!(
            ejecucion_chequeo(Some(&Chequeo::Revisor), 60, &[]),
            EjecucionChequeo::EnLinea
        );
        assert_eq!(
            ejecucion_chequeo(Some(&Chequeo::Existe("out.txt".into())), 60, &[]),
            EjecucionChequeo::EnLinea
        );
    }

    #[test]
    fn un_comando_rechazado_no_corre() {
        let rechazados = vec!["rm -rf".to_string()];
        let ejecucion = ejecucion_chequeo(
            Some(&Chequeo::Comando("rm -rf /tmp/x".into())),
            60,
            &rechazados,
        );
        assert_eq!(ejecucion, EjecucionChequeo::Rechazada);
    }

    #[test]
    fn con_limite_cero_el_comando_no_corre() {
        let ejecucion = ejecucion_chequeo(Some(&Chequeo::Comando("cargo test".into())), 0, &[]);
        assert_eq!(ejecucion, EjecucionChequeo::Desactivada);
    }

    #[test]
    fn un_comando_normal_corre_con_su_texto() {
        let ejecucion = ejecucion_chequeo(Some(&Chequeo::Comando("cargo test".into())), 60, &[]);
        assert_eq!(ejecucion, EjecucionChequeo::Ejecutar("cargo test".into()));
    }

    #[test]
    fn los_pasos_a_ejecutar_siguen_el_orden_del_plan() {
        let actual = vec![
            PasoPrueba::nuevo("a", EstadoPaso::Hecho, "t1")
                .con_chequeo(Chequeo::Comando("cargo test".into())),
            PasoPrueba::nuevo("b", EstadoPaso::Pendiente, "t2"),
            PasoPrueba::nuevo("c", EstadoPaso::Hecho, "t3").con_chequeo(Chequeo::Revisor),
        ];
        let salida = pasos_a_ejecutar(&actual, None, |_| None, 60, &[]);
        assert_eq!(salida.len(), 2);
        assert_eq!(salida[0].0, "a");
        assert_eq!(salida[0].1, EjecucionChequeo::Ejecutar("cargo test".into()));
        assert_eq!(salida[1].0, "c");
        assert_eq!(salida[1].1, EjecucionChequeo::EnLinea);
    }

    #[test]
    fn el_veredicto_tiene_nombre_corto() {
        assert_eq!(EstadoJuzgo::Confirmado.as_str(), "confirmed");
        assert_eq!(EstadoJuzgo::Declarado.as_str(), "declared");
        assert_eq!(EstadoJuzgo::Discrepancia.as_str(), "mismatch");
    }
}
