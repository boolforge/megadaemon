//! Planificador de puntos de cache de prompt por estabilidad de segmento.
//!
//! ORIGEN (puerto directo): BarryAllen53/barry-harness,
//! crates/bh-anthropic/src/cache_plan.rs, funcion plan_cache.
//! Upstream license: MIT (LICENSE file in the root of the repo).
//! Modulo destino declarado: rust-core/src/compaction_epoch.rs.
//!
//! The idea behind this: the prompt cache requires that the prefix be
//! byte-identical, so it is not enough to cache "everything". It is recalculated how much
//! contains each block (tools, system prompt), the last one is located
//! segmento estable y se ahi coloca el punto de cache, degradando el TTL a
//! five minutes when the provider does not offer one hour.
//!
//! Daemon conventions: names and documentation in Spanish, without panics,
//! y con test unitario.

/// Stability of a prompt segment: defines how long the cache can last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Estabilidad {
    /// It changes with each request (content of the shift).
    Turno,
    /// Cambia por sesion.
    Sesion,
    /// Estable a nivel de proyecto: no cambia entre peticiones.
    Proyecto,
}

/// System prompt segment with its stability.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SegmentoSistema {
    /// Texto del segmento.
    pub texto: String,
    /// Estabilidad del segmento.
    pub estabilidad: Estabilidad,
}

/// Bloque de contenido de un mensaje.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BloqueMensaje {
    /// Texto del bloque.
    pub texto: String,
    /// Si el bloque es de razonamiento (no se cachea).
    pub es_razonamiento: bool,
}

/// Mensaje de la conversacion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mensaje {
    /// Bloques del mensaje.
    pub bloques: Vec<BloqueMensaje>,
}

/// What the model provider supports for caching.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CapacidadesCache {
    /// Minimum number of prefix tokens that the provider requires.
    pub min_tokens_prefijo: u64,
    /// Maximo de puntos de cache admitidos.
    pub max_breakpoints: usize,
    /// If the provider offers one-hour TTL.
    pub ttl_una_hora: bool,
}

/// Position in the prompt where the cached prefix can be cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PosicionCache {
    /// After the tools (the most stable part of the prompt).
    UltimaHerramienta,
    /// In a specific segment of the system prompt.
    SegmentoSistema(usize),
    /// En un bloque concreto de un mensaje.
    BloqueMensaje {
        /// Indice del mensaje.
        mensaje: usize,
        /// Indice del bloque dentro del mensaje.
        bloque: usize,
    },
}

/// Punto de cache planeado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PuntoCache {
    /// Where the prefix is ​​cut.
    pub posicion: PosicionCache,
    /// TTL del punto de cache en segundos.
    pub ttl_segundos: u64,
}

/// Approximate characters per token (same criteria as upstream).
const CARACTERES_POR_TOKEN: u64 = 4;
/// TTL corto: cinco minutos.
const TTL_CORTO_SEGUNDOS: u64 = 300;
/// TTL largo: una hora.
const TTL_LARGO_SEGUNDOS: u64 = 3600;

/// Estimate tokens from the prefix characters.
fn tokens(caracteres: u64) -> u64 {
    caracteres / CARACTERES_POR_TOKEN
}

/// Calculates the cache points of the prompt.
///
/// Returns at most caps.max_breakpoints points, sorted by prefix plus
/// estable al menos estable.
pub fn plan_cache(
    herramientas: &[String],
    sistema: &[SegmentoSistema],
    mensajes: &[Mensaje],
    caps: &CapacidadesCache,
) -> Vec<PuntoCache> {
    let ttl = if caps.ttl_una_hora {
        TTL_LARGO_SEGUNDOS
    } else {
        TTL_CORTO_SEGUNDOS
    };
    let minimo = caps.min_tokens_prefijo;
    let mut puntos: Vec<PuntoCache> = Vec::new();
    let mut caracteres: u64 = 0;

    for herramienta in herramientas {
        caracteres = caracteres.saturating_add(herramienta.chars().count() as u64);
    }
    if !herramientas.is_empty()
        && tokens(caracteres) >= minimo
        && puntos.len() < caps.max_breakpoints
    {
        puntos.push(PuntoCache {
            posicion: PosicionCache::UltimaHerramienta,
            ttl_segundos: ttl,
        });
    }

    let ultimo_estable = sistema
        .iter()
        .rposition(|segmento| segmento.estabilidad == Estabilidad::Proyecto);
    let mut caracteres_sistema = sistema
        .iter()
        .map(|segmento| segmento.texto.chars().count() as u64);
    if let Some(indice) = ultimo_estable {
        let estables: u64 = caracteres_sistema.by_ref().take(indice + 1).sum();
        caracteres = caracteres.saturating_add(estables);
        if tokens(caracteres) >= minimo && puntos.len() < caps.max_breakpoints {
            puntos.push(PuntoCache {
                posicion: PosicionCache::SegmentoSistema(indice),
                ttl_segundos: ttl,
            });
        }
    }
    let resto: u64 = caracteres_sistema.sum();
    caracteres = caracteres.saturating_add(resto);

    let cola = mensajes.len().saturating_sub(1);
    let ancla_mensaje = if cola > 0 { Some(cola - 1) } else { None };
    let mut ancla: Option<PosicionCache> = None;
    let mut cola_pos: Option<PosicionCache> = None;

    for (indice_mensaje, mensaje) in mensajes.iter().enumerate() {
        for (indice_bloque, bloque) in mensaje.bloques.iter().enumerate() {
            caracteres = caracteres.saturating_add(bloque.texto.chars().count() as u64);
            if bloque.es_razonamiento || tokens(caracteres) < minimo {
                continue;
            }
            let posicion = PosicionCache::BloqueMensaje {
                mensaje: indice_mensaje,
                bloque: indice_bloque,
            };
            if Some(indice_mensaje) == ancla_mensaje {
                ancla = Some(posicion);
            }
            if indice_mensaje == cola {
                cola_pos = Some(posicion);
            }
        }
    }

    for posicion in [ancla, cola_pos].into_iter().flatten() {
        if puntos.len() >= caps.max_breakpoints {
            break;
        }
        if !puntos.contains(&PuntoCache {
            posicion,
            ttl_segundos: ttl,
        }) {
            puntos.push(PuntoCache {
                posicion,
                ttl_segundos: ttl,
            });
        }
    }

    puntos
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caps(max: usize) -> CapacidadesCache {
        CapacidadesCache {
            min_tokens_prefijo: 10,
            max_breakpoints: max,
            ttl_una_hora: true,
        }
    }

    fn segmento(texto: &str, estabilidad: Estabilidad) -> SegmentoSistema {
        SegmentoSistema {
            texto: texto.to_string(),
            estabilidad,
        }
    }

    #[test]
    fn las_herramientas_largas_producen_punto_de_cache() {
        let herramientas = vec!["una herramienta con bastante texto para el prompt".to_string()];
        let puntos = plan_cache(&herramientas, &[], &[], &caps(4));
        assert_eq!(puntos[0].posicion, PosicionCache::UltimaHerramienta);
        assert_eq!(puntos[0].ttl_segundos, TTL_LARGO_SEGUNDOS);
    }

    #[test]
    fn las_herramientas_cortas_no_producen_punto() {
        let herramientas = vec!["corta".to_string()];
        let puntos = plan_cache(&herramientas, &[], &[], &caps(4));
        assert!(puntos.is_empty());
    }

    #[test]
    fn el_ttl_se_degrada_a_cinco_minutos() {
        let herramientas = vec!["una herramienta con bastante texto para el prompt".to_string()];
        let capacidades = CapacidadesCache {
            min_tokens_prefijo: 10,
            max_breakpoints: 4,
            ttl_una_hora: false,
        };
        let puntos = plan_cache(&herramientas, &[], &[], &capacidades);
        assert_eq!(puntos[0].ttl_segundos, TTL_CORTO_SEGUNDOS);
    }

    #[test]
    fn el_punto_de_cache_del_sistema_apunta_al_segmento_estable() {
        let sistema = vec![
            segmento(
                "reglas del proyecto que no cambian nunca",
                Estabilidad::Proyecto,
            ),
            segmento("nota que cambia en cada turno", Estabilidad::Turno),
        ];
        let puntos = plan_cache(&[], &sistema, &[], &caps(4));
        assert_eq!(puntos[0].posicion, PosicionCache::SegmentoSistema(0));
    }

    #[test]
    fn se_respeta_el_maximo_de_puntos() {
        let herramientas = vec!["una herramienta con bastante texto para el prompt".to_string()];
        let sistema = vec![segmento(
            "reglas del proyecto que no cambian nunca",
            Estabilidad::Proyecto,
        )];
        let mensajes = vec![Mensaje {
            bloques: vec![BloqueMensaje {
                texto: "un bloque de mensaje razonablemente largo".to_string(),
                es_razonamiento: false,
            }],
        }];
        let puntos = plan_cache(&herramientas, &sistema, &mensajes, &caps(1));
        assert_eq!(puntos.len(), 1);
    }
}
