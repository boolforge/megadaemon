//! Hechos de gate: un rechazo y una excepcion son **datos contables por
//! codigo**, no texto suelto en un log.
//!
//! PROBLEMA REAL: el gate de MegaDaemon decide, pero si sus rechazos no quedan
//! **contados por codigo**, no hay forma de saber que gate molesta de verdad,
//! que excepcion se esta usando de mas, ni que un codigo ya no hace falta. Sin
//! eso, el gate es una caja negra y nadie se atreve a tocarlo.
//!
//! LA IDEA QUE SE TRASPLANTA (de `Richards-LLC/cassy`,
//! `cas-cli/src/gates/facts.rs`):
//!
//! 1. Cada rechazo se registra **por codigo**: un hecho por codigo emitido.
//! 2. Un rechazo **sin codigo registrado** tambien es contable: se guarda
//!    bajo `SIN_CODIGO`. Un gate que no dice por que para es un dato, no un
//!    ruido.
//! 3. Una **excepcion** (override) se atribuye a los codigos que nombra su
//!    motivo; si el motivo no nombra ninguno, se atribuye al **ultimo rechazo
//!    de esa tarea**; y si tampoco hay, a `SIN_CODIGO`.
//! 4. El **resumen** cuenta, por codigo, rechazos, excepciones, falsos
//!    positivos y sombreados: de ahi sale que gate sobra.
//! 5. Una excepcion **siempre** necesita motivo.
//!
//! QUE SE TRASPLANTA Y QUE NO
//!
//! - Se trasplanta la **contabilidad por codigo** (`record_refusal`,
//!   `record_override`, `last_refused_codes`, `summarize`) con los nombres
//!   en espanol.
//! - NO se trasplanta el almacen de eventos ni el catalogo de codigos
//!   registrados: el daemon ya tiene `gates.rs` para eso.
//! - Sin dependencias externas: solo `std`.
//!
//! PUERTO: Richards-LLC/cassy `cas-cli/src/gates/facts.rs` (`record_refusal`,
//! `record_override`, `last_refused_codes`, `summarize`) — Apache-2.0 — 2026-12-04.

use std::collections::BTreeMap;

/// Codigo con el que se cuenta un rechazo que no dijo por que para.
pub const SIN_CODIGO: &str = "sin-codigo";

/// Longitud maxima del detalle guardado: el hecho es un resumen, no el texto.
pub const MAX_DETALLE: usize = 400;

/// Tipo de hecho de gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoHecho {
    /// El gate rechazo la llamada.
    Rechazo,
    /// Un supervisor dejo pasar la llamada de todas formas.
    Excepcion,
    /// El supervisor dijo que era un falso positivo.
    FalsoPositivo,
    /// El gate habria denegado, pero otro mecanismo (sandbox) ya lo impidio.
    Sombreado,
}

/// Un hecho de gate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hecho {
    /// Que paso.
    pub tipo: TipoHecho,
    /// Codigos de gate implicados.
    pub codigos: Vec<String>,
    /// Tarea a la que pertenece, si se sabe.
    pub tarea: Option<String>,
    /// Detalle (recortado).
    pub detalle: String,
    /// Quien lo hizo, si aplica.
    pub actor: Option<String>,
}

/// Recuentos por codigo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Recuentos {
    /// Veces que el gate denego.
    pub rechazos: u64,
    /// Veces que alguien lo dejo pasar.
    pub excepciones: u64,
    /// Veces que se declaro falso positivo.
    pub falsos_positivos: u64,
    /// Veces que habria denegado y otro mecanismo lo impidio.
    pub sombreados: u64,
}

/// Historial de hechos de gate.
#[derive(Debug, Clone, Default)]
pub struct HistorialRechazos {
    hechos: Vec<Hecho>,
}

impl HistorialRechazos {
    /// Historial vacio.
    pub fn nueva() -> Self {
        Self::default()
    }

    /// Registra un rechazo y devuelve los codigos con los que se conto.
    ///
    /// Si no hay codigo, se cuenta bajo `SIN_CODIGO`: un rechazo sin codigo
    /// es informacion, no ruido.
    pub fn registrar_rechazo(
        &mut self,
        tarea: Option<&str>,
        texto: &str,
        codigos: &[&str],
    ) -> Vec<String> {
        let contados: Vec<String> = if codigos.is_empty() {
            vec![SIN_CODIGO.to_string()]
        } else {
            codigos.iter().map(|c| (*c).to_string()).collect()
        };
        let detalle = primera_linea(texto);
        self.hechos.push(Hecho {
            tipo: TipoHecho::Rechazo,
            codigos: contados.clone(),
            tarea: tarea.map(str::to_string),
            detalle,
            actor: None,
        });
        contados
    }

    /// Registra una excepcion (un supervisor dejo pasar la llamada).
    ///
    /// Los codigos se toman, en este orden: los que se pasan, los que nombra
    /// el motivo, el ultimo rechazo de la tarea y, si no hay nada de eso,
    /// `SIN_CODIGO`.
    pub fn registrar_excepcion(
        &mut self,
        tarea: Option<&str>,
        codigos: &[&str],
        actor: &str,
        motivo: &str,
    ) -> Result<Vec<String>, String> {
        if motivo.trim().is_empty() {
            return Err("una excepcion necesita un motivo".to_string());
        }
        let contados: Vec<String> = if !codigos.is_empty() {
            codigos.iter().map(|c| (*c).to_string()).collect()
        } else if let Some(t) = tarea {
            self.ultimos_codigos_rechazados(t)
        } else {
            Vec::new()
        };
        let contados = if contados.is_empty() {
            vec![SIN_CODIGO.to_string()]
        } else {
            contados
        };
        self.hechos.push(Hecho {
            tipo: TipoHecho::Excepcion,
            codigos: contados.clone(),
            tarea: tarea.map(str::to_string),
            detalle: recorte(motivo),
            actor: Some(actor.to_string()),
        });
        Ok(contados)
    }

    /// Registra un falso positivo declarado por un supervisor.
    pub fn registrar_falso_positivo(
        &mut self,
        codigo: &str,
        tarea: Option<&str>,
        motivo: &str,
    ) -> Result<(), String> {
        if codigo.trim().is_empty() {
            return Err("un falso positivo necesita un codigo de gate".to_string());
        }
        self.hechos.push(Hecho {
            tipo: TipoHecho::FalsoPositivo,
            codigos: vec![codigo.to_string()],
            tarea: tarea.map(str::to_string),
            detalle: recorte(motivo),
            actor: None,
        });
        Ok(())
    }

    /// Registra que el gate habria denegado pero otro mecanismo ya lo impidio.
    ///
    /// Sirve para medir si un gate de texto se puede borrar: si el sandbox ya
    /// cubre el caso, el gate sobra.
    pub fn registrar_sombreado(&mut self, codigo: &str, detalle: &str) {
        self.hechos.push(Hecho {
            tipo: TipoHecho::Sombreado,
            codigos: vec![codigo.to_string()],
            tarea: None,
            detalle: recorte(detalle),
            actor: None,
        });
    }

    /// Codigos del **ultimo** rechazo de una tarea.
    pub fn ultimos_codigos_rechazados(&self, tarea: &str) -> Vec<String> {
        self.hechos
            .iter()
            .rev()
            .find(|h| h.tipo == TipoHecho::Rechazo && h.tarea.as_deref() == Some(tarea))
            .map(|h| h.codigos.clone())
            .unwrap_or_default()
    }

    /// Recuentos por codigo.
    pub fn resumen(&self) -> BTreeMap<String, Recuentos> {
        let mut mapa: BTreeMap<String, Recuentos> = BTreeMap::new();
        for hecho in &self.hechos {
            for codigo in &hecho.codigos {
                let entrada = mapa.entry(codigo.clone()).or_default();
                match hecho.tipo {
                    TipoHecho::Rechazo => entrada.rechazos += 1,
                    TipoHecho::Excepcion => entrada.excepciones += 1,
                    TipoHecho::FalsoPositivo => entrada.falsos_positivos += 1,
                    TipoHecho::Sombreado => entrada.sombreados += 1,
                }
            }
        }
        mapa
    }

    /// Todos los hechos, en orden.
    pub fn hechos(&self) -> &[Hecho] {
        &self.hechos
    }
}

/// Codigos conocidos que aparecen nombrados en un texto libre.
///
/// Se parte por todo lo que no sea alfanumerico ni `-`, de modo que
/// `[gate-001]` y `gate-001` se reconocen igual.
pub fn codigos_en_texto(texto: &str, conocidos: &[&str]) -> Vec<String> {
    let mut encontrados: Vec<String> = Vec::new();
    for token in texto.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')) {
        if token.is_empty() {
            continue;
        }
        if conocidos.contains(&token) && !encontrados.iter().any(|c| c == token) {
            encontrados.push(token.to_string());
        }
    }
    encontrados
}

/// Primera linea no vacia de un texto.
fn primera_linea(texto: &str) -> String {
    recorte(
        texto
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or_default(),
    )
}

/// Recorta el detalle a la longitud maxima.
fn recorte(texto: &str) -> String {
    texto.chars().take(MAX_DETALLE).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un rechazo sin codigo registrado tambien se cuenta.
    #[test]
    fn un_rechazo_sin_codigo_tambien_es_contable() {
        let mut h = HistorialRechazos::nueva();
        let codigos = h.registrar_rechazo(Some("t1"), "el gate no dijo por que", &[]);
        assert_eq!(codigos, vec![SIN_CODIGO.to_string()]);
        let resumen = h.resumen();
        assert_eq!(resumen.get(SIN_CODIGO).map(|r| r.rechazos), Some(1));
    }

    /// El rechazo se cuenta bajo el codigo que emitio.
    #[test]
    fn el_rechazo_se_cuenta_por_codigo() {
        let mut h = HistorialRechazos::nueva();
        h.registrar_rechazo(Some("t1"), "gate-001: no puedes hacer push", &["gate-001"]);
        h.registrar_rechazo(Some("t1"), "gate-002: no puedes publicar", &["gate-002"]);
        let resumen = h.resumen();
        assert_eq!(resumen.get("gate-001").map(|r| r.rechazos), Some(1));
        assert_eq!(resumen.get("gate-002").map(|r| r.rechazos), Some(1));
    }

    /// La excepcion se atribuye a los codigos que nombra el motivo.
    #[test]
    fn la_excepcion_se_atribuye_a_los_codigos_del_motivo() {
        let mut h = HistorialRechazos::nueva();
        h.registrar_rechazo(Some("t1"), "gate-001: push", &["gate-001"]);
        let codigos = h
            .registrar_excepcion(Some("t1"), &[], "jefe", "esta vez si: gate-001 es urgente")
            .expect("la excepcion con motivo es valida");
        assert_eq!(codigos, vec!["gate-001".to_string()]);
        let resumen = h.resumen();
        assert_eq!(resumen.get("gate-001").map(|r| r.excepciones), Some(1));
    }

    /// Si el motivo no nombra codigo, se atribuye al ultimo rechazo de la tarea.
    #[test]
    fn la_excepcion_sin_codigo_cae_en_el_ultimo_rechazo_de_la_tarea() {
        let mut h = HistorialRechazos::nueva();
        h.registrar_rechazo(Some("t1"), "gate-001: push", &["gate-001"]);
        h.registrar_rechazo(Some("t2"), "gate-777: otra cosa", &["gate-777"]);
        let codigos = h
            .registrar_excepcion(Some("t1"), &[], "jefe", "lo hago yo")
            .expect("la excepcion con motivo es valida");
        assert_eq!(codigos, vec!["gate-001".to_string()]);
    }

    /// Sin nada a lo que atribuirlas, la excepcion va a SIN_CODIGO.
    #[test]
    fn la_excepcion_sin_rechazos_previos_cae_en_sin_codigo() {
        let mut h = HistorialRechazos::nueva();
        let codigos = h
            .registrar_excepcion(Some("t9"), &[], "jefe", "lo hago yo")
            .expect("la excepcion con motivo es valida");
        assert_eq!(codigos, vec![SIN_CODIGO.to_string()]);
    }

    /// Una excepcion sin motivo no se registra.
    #[test]
    fn una_excepcion_sin_motivo_no_se_registra() {
        let mut h = HistorialRechazos::nueva();
        let err = h
            .registrar_excepcion(Some("t1"), &["gate-001"], "jefe", "   ")
            .expect_err("sin motivo no hay excepcion");
        assert!(err.contains("motivo"));
        assert!(
            h.hechos().is_empty(),
            "no debe quedar ningun hecho registrado"
        );
    }

    /// El ultimo rechazo es el de la tarea, no el de otra.
    #[test]
    fn los_ultimos_codigos_rechazados_son_los_de_la_tarea() {
        let mut h = HistorialRechazos::nueva();
        h.registrar_rechazo(Some("t1"), "gate-001", &["gate-001"]);
        h.registrar_rechazo(Some("t2"), "gate-002", &["gate-002"]);
        h.registrar_rechazo(Some("t1"), "gate-003", &["gate-003"]);
        assert_eq!(
            h.ultimos_codigos_rechazados("t1"),
            vec!["gate-003".to_string()]
        );
        assert_eq!(
            h.ultimos_codigos_rechazados("t2"),
            vec!["gate-002".to_string()]
        );
        assert!(h.ultimos_codigos_rechazados("t9").is_empty());
    }

    /// El resumen cuenta cada tipo por codigo.
    #[test]
    fn el_resumen_cuenta_cada_tipo_por_codigo() {
        let mut h = HistorialRechazos::nueva();
        h.registrar_rechazo(Some("t1"), "gate-001", &["gate-001"]);
        h.registrar_falso_positivo("gate-001", Some("t1"), "ruido")
            .expect("falso positivo con codigo");
        h.registrar_sombreado("gate-001", "el sandbox ya lo impidio");
        let resumen = h.resumen();
        let r = resumen.get("gate-001").copied().unwrap_or_default();
        assert_eq!(r.rechazos, 1);
        assert_eq!(r.falsos_positivos, 1);
        assert_eq!(r.sombreados, 1);
        assert_eq!(r.excepciones, 0);
    }

    /// El detalle se recorta: el hecho es un resumen.
    #[test]
    fn el_detalle_se_recorta() {
        let mut h = HistorialRechazos::nueva();
        let largo = "x".repeat(MAX_DETALLE + 100);
        h.registrar_rechazo(Some("t1"), &largo, &["gate-001"]);
        let detalle = h.hechos()[0].detalle.chars().count();
        assert_eq!(detalle, MAX_DETALLE);
    }

    /// Los codigos nombrados en texto libre se reconocen con o sin corchetes.
    #[test]
    fn los_codigos_en_texto_libre_se_reconocen() {
        let conocidos = ["gate-001", "gate-002"];
        assert_eq!(
            codigos_en_texto("bloqueado por [gate-001] hoy", &conocidos),
            vec!["gate-001".to_string()]
        );
        assert_eq!(
            codigos_en_texto("gate-001 y gate-002", &conocidos),
            vec!["gate-001".to_string(), "gate-002".to_string()]
        );
        assert!(codigos_en_texto("nada que ver", &conocidos).is_empty());
    }
}
