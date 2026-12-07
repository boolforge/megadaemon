//! The quota window is a regenerative block, not an hourly counter.
//!
//! ORIGEN (puerto directo): tacogips/ai-usage-gauge,
//! crates/ai-usage-core/src/aggregation/blocks.rs, funcion replay_blocks_from_state.
//! Upstream license: MIT (LICENSE file in the root of the repo).
//! Modulo destino declarado: rust-core/src/quota_guard.rs.
//!
//! The idea behind it: the quota is not reset by the clock, it starts in a
//! moment that the client does not know. Adding by hour or by day gives numbers
//! false; the correct thing is to rebuild the complete block by replay from a
//! known reset, with enough prior history to set the phase.
//!
//! Daemon conventions: names and documentation in Spanish, without panics,
//! y con test unitario.

use std::collections::{BTreeMap, BTreeSet};

/// Use event already valued (cost in micro-units for not using floats).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventoUso {
    /// Unique identifier of the event: used for deduplication.
    pub id: String,
    /// Instante del evento (segundos unix).
    pub unix: i64,
    /// Model that consumed the event.
    pub modelo: String,
    /// Coste del evento en micro-unidades.
    pub coste_micro: u64,
}

/// Bloque de cuota reconstruido.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BloqueCuota {
    /// Start time of the block (the known reset).
    pub inicio_unix: i64,
    /// Coste acumulado del bloque.
    pub coste_micro: u64,
    /// Models that have consumed within the block.
    pub modelos: Vec<String>,
    /// Number of events (already deduplicated) that have fallen into the block.
    pub eventos: usize,
}

/// Rebuilds the quota block starting at the known reset.
///
/// Events with a repeated identifier are counted only once (the first
/// that appears) and the ones before the reboot are ignored: they do not belong to this
/// block, but to the previous one.
pub fn reconstruye_bloque(eventos: &[EventoUso], reinicio_unix: i64) -> BloqueCuota {
    let mut vistos: BTreeSet<&str> = BTreeSet::new();
    let mut modelos: BTreeSet<String> = BTreeSet::new();
    let mut coste_micro: u64 = 0;
    let mut cuantos: usize = 0;

    for evento in eventos {
        if !vistos.insert(evento.id.as_str()) {
            continue;
        }
        if evento.unix < reinicio_unix {
            continue;
        }
        coste_micro = coste_micro.saturating_add(evento.coste_micro);
        modelos.insert(evento.modelo.clone());
        cuantos = cuantos.saturating_add(1);
    }

    BloqueCuota {
        inicio_unix: reinicio_unix,
        coste_micro,
        modelos: modelos.into_iter().collect(),
        eventos: cuantos,
    }
}

/// Reconstruye varios bloques a partir de los reinicios conocidos.
///
/// Restarts are taken in order; each block spans from its reset
/// until the next known reboot.
pub fn reconstruye_bloques(eventos: &[EventoUso], reinicios: &[i64]) -> Vec<BloqueCuota> {
    let mut reinicios_ordenados: Vec<i64> = reinicios.to_vec();
    reinicios_ordenados.sort_unstable();
    reinicios_ordenados.dedup();

    let mut bloques = Vec::new();
    for (indice, reinicio) in reinicios_ordenados.iter().enumerate() {
        let fin = reinicios_ordenados.get(indice + 1).copied();
        let propio: Vec<EventoUso> = eventos
            .iter()
            .filter(|e| e.unix >= *reinicio && fin.map(|f| e.unix < f).unwrap_or(true))
            .cloned()
            .collect();
        let bloque = reconstruye_bloque(&propio, *reinicio);
        if bloque.eventos > 0 {
            bloques.push(bloque);
        }
    }
    bloques
}

/// Eventos deduplicados por identificador, en orden de instante.
pub fn deduplica(eventos: &[EventoUso]) -> Vec<EventoUso> {
    let mut vistos: BTreeMap<&str, &EventoUso> = BTreeMap::new();
    for evento in eventos {
        vistos.entry(evento.id.as_str()).or_insert(evento);
    }
    let mut fuera: Vec<EventoUso> = vistos.into_values().cloned().collect();
    fuera.sort_by_key(|e| (e.unix, e.id.clone()));
    fuera
}

#[cfg(test)]
mod tests {
    use super::*;

    fn evento(id: &str, unix: i64, modelo: &str, coste: u64) -> EventoUso {
        EventoUso {
            id: id.to_string(),
            unix,
            modelo: modelo.to_string(),
            coste_micro: coste,
        }
    }

    #[test]
    fn los_eventos_repetidos_se_cuentan_una_vez() {
        let eventos = vec![
            evento("a", 10, "m1", 100),
            evento("a", 10, "m1", 100),
            evento("b", 11, "m2", 50),
        ];
        let bloque = reconstruye_bloque(&eventos, 0);
        assert_eq!(bloque.eventos, 2);
        assert_eq!(bloque.coste_micro, 150);
    }

    #[test]
    fn los_eventos_anteriores_al_reinicio_no_cuentan() {
        let eventos = vec![
            evento("viejo", 5, "m1", 900),
            evento("nuevo", 50, "m1", 100),
        ];
        let bloque = reconstruye_bloque(&eventos, 10);
        assert_eq!(bloque.eventos, 1);
        assert_eq!(bloque.coste_micro, 100);
        assert_eq!(bloque.inicio_unix, 10);
    }

    #[test]
    fn los_modelos_se_listan_sin_repetir() {
        let eventos = vec![
            evento("a", 10, "m1", 10),
            evento("b", 11, "m1", 10),
            evento("c", 12, "m2", 10),
        ];
        let bloque = reconstruye_bloque(&eventos, 0);
        assert_eq!(bloque.modelos, vec!["m1".to_string(), "m2".to_string()]);
    }

    #[test]
    fn varios_reinicios_generan_varios_bloques() {
        let eventos = vec![
            evento("a", 10, "m1", 10),
            evento("b", 100, "m1", 20),
            evento("c", 200, "m1", 30),
        ];
        let bloques = reconstruye_bloques(&eventos, &[0, 150]);
        assert_eq!(bloques.len(), 2);
        assert_eq!(bloques[0].coste_micro, 30);
        assert_eq!(bloques[1].coste_micro, 30);
        assert_eq!(bloques[1].inicio_unix, 150);
    }

    #[test]
    fn la_deduplicacion_conserva_el_primer_evento() {
        let eventos = vec![evento("a", 10, "m1", 10), evento("a", 10, "m1", 999)];
        let fuera = deduplica(&eventos);
        assert_eq!(fuera.len(), 1);
        assert_eq!(fuera[0].coste_micro, 10);
    }
}
