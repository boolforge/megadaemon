//! Planificador de puntos de cache de prompt por estabilidad de segmento.
//!
//! ORIGEN (puerto directo): BarryAllen53/barry-harness,
//! crates/bh-anthropic/src/cache_plan.rs, funcion plan_cache.
//! Licencia del upstream: MIT (fichero LICENSE en la raiz del repo).
//! Modulo destino declarado: rust-core/src/compaction_epoch.rs.
//!
//! La idea que se porta: el cache de prompt exige que el prefijo sea
//! byte-identico, asi que no basta con cachearlo "todo". Se recalcula cuanto
//! lleva cada bloque (herramientas, prompt de sistema), se localiza el ultimo
//! segmento estable y se ahi coloca el punto de cache, degradando el TTL a
//! cinco minutos cuando el proveedor no ofrece el de una hora.
//!
//! Convenciones del daemon: nombres y documentacion en espanol, sin panics,
//! y con test unitario.

/// Estabilidad de un segmento del prompt: define hasta cuando aguanta el cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Estabilidad {
    /// Cambia en cada peticion (contenido del turno).
    Turno,
    /// Cambia por sesion.
    Sesion,
    /// Estable a nivel de proyecto: no cambia entre peticiones.
    Proyecto,
}

/// Segmento del prompt de sistema con su estabilidad.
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

/// Lo que el proveedor de modelos soporta de cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CapacidadesCache {
    /// Minimo de tokens de prefijo que el proveedor exige.
    pub min_tokens_prefijo: u64,
    /// Maximo de puntos de cache admitidos.
    pub max_breakpoints: usize,
    /// Si el proveedor ofrece TTL de una hora.
    pub ttl_una_hora: bool,
}

/// Posicion en el prompt donde se puede cortar el prefijo cacheado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PosicionCache {
    /// Despues de las herramientas (la parte mas estable del prompt).
    UltimaHerramienta,
    /// En un segmento concreto del prompt de sistema.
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
    /// Donde se corta el prefijo.
    pub posicion: PosicionCache,
    /// TTL del punto de cache en segundos.
    pub ttl_segundos: u64,
}

/// Caracteres aproximados por token (mismo criterio que el upstream).
const CARACTERES_POR_TOKEN: u64 = 4;
/// TTL corto: cinco minutos.
const TTL_CORTO_SEGUNDOS: u64 = 300;
/// TTL largo: una hora.
const TTL_LARGO_SEGUNDOS: u64 = 3600;

/// Estima los tokens a partir de los caracteres del prefijo.
fn tokens(caracteres: u64) -> u64 {
    caracteres / CARACTERES_POR_TOKEN
}

/// Calcula los puntos de cache del prompt.
///
/// Devuelve como mucho caps.max_breakpoints puntos, ordenados del prefijo mas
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
