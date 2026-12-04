//! Fusión de señales de ranking por RRF (Reciprocal Rank Fusion).
//!
//! POR QUE EXISTE ESTE MODULO:
//!
//! El daemon ranks candidatos por varias señales a la vez (semántica,
//! léxica, coincidencia de entidades y recencia). Rankear por una sola señal
//! es frágil: cada una falla en un escenario distinto. La alternativa
//! clásica es sumar las puntuaciones, pero las señales viven en escalas
//! incomparables (coseno similarities 0..1 contra BM25 0..40).
//!
//! RRF evita ese problema: **sólo cuenta el orden**, no la magnitud. Cada
//! señal aporta `peso / (k + rango)`, así que una señal que puntúa 40 o
//! 0,001 pesa igual si ocupa el mismo puesto. Es la técnica que usan los
//! buscadores híbridos para combinar BM25 con vectores.
//!
//! LA IDEA QUE RESUELVE UN PROBLEMA REAL DEL DAEMON: el arranque en frío.
//! Una señal puede no tener nada que aportar (ningún resultado del canal
//! tiene puntuación mayor que cero). Si su peso se quedase como estaba, la
//! suma de pesos de la fusión sería menor que uno y los canales muertos
//! se comerían parte del presupuesto de relevancia. Aquí los canales vacíos
//! se detectan y su peso se **renormaliza** entre los que sí aportan, de
//! modo que el peso total siempre suma uno.
//!
//! ORIGEN: `vvooki-sys/loomem`, `loomem-core/src/search/fusion.rs`
//! (fusión RRF), con la señal de recencia de
//! `loomem-core/src/search/signals/recency.rs` y la tabla de pesos de
//! `loomem-core/src/search/query_taxonomy.rs`. Licencia del upstream:
//! la del repositorio (segun la cabecera del LICENSE de la raiz).
//!
//! ADAPTACIONES AL DAEMON:
//!
//! - Se han quitado los canales que el daemon no usa (aristas de grafo) y
//!   la señal "densa" se llama `denso`, como el resto de la vocabulario.
//! - La tabla de pesos pasa de `WeightVector` a `Pesos` y los tipos de
//!   consulta se nombran en español.
//! - El upstream calculaba internamente las señales crudas; aquí el
//!   llamante las aporta ya calculadas (el daemon las tiene en sistemas
//!   distintos) y el módulo se ocupa de la parte que sí es reutilizable:
//!   rangos, pesos activos, fusión y desglose.
//!
//! CONVENCIONES DEL DAEMON: nombres y documentación en español, sin
//! `panic!` en la biblioteca (todo devuelve valores válidos o
//! `Option`), y test propio en el fichero.

/// Constante `k` de RRF.
///
/// 60 es el valor por defecto de la literatura y el que usa el upstream.
/// Es el "suelo" que amortigua la diferencia entre el primer puesto y el
/// segundo: con `k` grande, las señales se parecen mucho entre sí; con
/// `k` pequeño, el primer puesto manda.
pub const RRF_K: f32 = 60.0;

/// Tipo de consulta, que decide el reparto de pesos entre canales.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TipoConsulta {
    /// Búsqueda de un hecho concreto: manda lo semántico y lo léxico.
    Hecho,
    /// Búsqueda centrada en el tiempo: la recencia pesa más.
    Temporal,
    /// Búsqueda que cruza entidades: la coincidencia de entidades pesa más.
    Relacional,
    /// Búsqueda de lo reciente: la recencia domina.
    Reciente,
    /// Búsqueda de un documento concreto.
    Documento,
}

/// Pesos por canal, normalizados para sumar uno.
///
/// Los valores en bruto son niveles (alto, medio, bajo, cero) y se
/// normalizan al construir los pesos; así el reparto relativo es lo que
/// importa y no la escala.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pesos {
    /// Peso del canal semántico (denso).
    pub denso: f32,
    /// Peso del canal léxico (BM25 y semejantes).
    pub lexico: f32,
    /// Peso del canal de coincidencia de entidades.
    pub entidad: f32,
    /// Peso del canal de recencia.
    pub reciente: f32,
}

/// Nivel alto de peso.
const NIVEL_ALTO: f32 = 0.35;
/// Nivel medio de peso.
const NIVEL_MEDIO: f32 = 0.20;
/// Nivel bajo de peso.
const NIVEL_BAJO: f32 = 0.08;
/// Nivel nulo de peso.
const NIVEL_CERO: f32 = 0.00;

impl Pesos {
    /// Pesos por defecto para un tipo de consulta, ya normalizados.
    ///
    /// Cada fila suma exactamente uno (dentro de la tolerancia de coma
    /// flotante) para que la fusión no dependa del tipo de consulta en
    /// la magnitud, sólo en el reparto.
    #[must_use]
    pub fn para_tipo(tipo: TipoConsulta) -> Self {
        let bruto = match tipo {
            // Semántica y léxico altos, entidad media, recencia baja.
            TipoConsulta::Hecho => [NIVEL_ALTO, NIVEL_ALTO, NIVEL_MEDIO, NIVEL_BAJO],
            // La recencia transporta la señal temporal.
            TipoConsulta::Temporal => [NIVEL_MEDIO, NIVEL_BAJO, NIVEL_BAJO, NIVEL_MEDIO],
            // Las entidades mandan en preguntas relacionales.
            TipoConsulta::Relacional => [NIVEL_MEDIO, NIVEL_BAJO, NIVEL_ALTO, NIVEL_BAJO],
            // Recencia domina; el resto acompaña.
            TipoConsulta::Reciente => [NIVEL_BAJO, NIVEL_BAJO, NIVEL_BAJO, NIVEL_ALTO],
            // Buscar un documento: semántica y léxico altos.
            TipoConsulta::Documento => [NIVEL_ALTO, NIVEL_ALTO, NIVEL_BAJO, NIVEL_BAJO],
        };
        Self::normalizar(bruto)
    }

    /// Normaliza una fila de pesos para que sume uno.
    ///
    /// Si la suma es cero (fila vacía) se devuelve una fila de ceros: es
    /// preferible un reparto degenerado y detectable a una división por
    /// cero.
    #[must_use]
    pub fn normalizar(bruto: [f32; 4]) -> Self {
        let suma: f32 = bruto.iter().sum();
        if suma <= 0.0 {
            return Self {
                denso: 0.0,
                lexico: 0.0,
                entidad: 0.0,
                reciente: 0.0,
            };
        }
        Self {
            denso: bruto[0] / suma,
            lexico: bruto[1] / suma,
            entidad: bruto[2] / suma,
            reciente: bruto[3] / suma,
        }
    }
}

/// Puntuación cruda de un candidato en cada canal.
///
/// Los valores son los que cada subsistema del daemon produce (ningún
/// canal se recalcula aquí); sólo importa su orden y si son cero.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Puntuaciones {
    /// Puntuación del canal semántico.
    pub denso: f32,
    /// Puntuación del canal léxico.
    pub lexico: f32,
    /// Puntuación del canal de entidades.
    pub entidad: f32,
    /// Puntuación del canal de recencia.
    pub reciente: f32,
}

/// Parámetros de la fusión.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParametrosFusion {
    /// Marca de tiempo actual (segundos Unix), usada por la recencia.
    pub ahora_ts: i64,
    /// Constante de tiempo de la recencia, en días.
    pub tau_recencia_dias: f64,
    /// Constante `k` de RRF.
    pub k: f32,
}

impl Default for ParametrosFusion {
    fn default() -> Self {
        Self {
            ahora_ts: 0,
            tau_recencia_dias: TAU_RECENCIA_POR_DEFECTO,
            k: RRF_K,
        }
    }
}

/// Tau por defecto de la señal de recencia, en días.
pub const TAU_RECENCIA_POR_DEFECTO: f64 = 30.0;

/// Segundos por día, para convertir el tau a segundos.
const SEGUNDOS_POR_DIA: f64 = 86_400.0;

/// Puntuación y rango de un candidato en un canal concreto.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PuntuacionCanal {
    /// Puesto del candidato en el canal (1 = primero) o `None` si el
    /// canal no appropriatedó de él (puntuación cero).
    pub rango: Option<u32>,
    /// Puntuación cruda del canal.
    pub bruto: f32,
}

/// Desglose de un candidato: su posición en cada canal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Desglose {
    /// Canal semántico.
    pub denso: PuntuacionCanal,
    /// Canal léxico.
    pub lexico: PuntuacionCanal,
    /// Canal de entidades.
    pub entidad: PuntuacionCanal,
    /// Canal de recencia.
    pub reciente: PuntuacionCanal,
}

/// Resultado de la fusión.
#[derive(Debug, Clone, PartialEq)]
pub struct ResultadoFusion {
    /// Desglose por candidato, en el **mismo orden** de entrada.
    pub desgloses: Vec<Desglose>,
    /// Índices de los candidatos ordenados de mayor a menor puntuación
    /// fusionada.
    pub orden: Vec<usize>,
    /// Puntuación fusionada de cada candidato, en el orden de entrada.
    pub puntuaciones: Vec<f32>,
}

/// Qué canales están vacíos (ningún candidato aporta en ellos).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CanalesVacios {
    denso: bool,
    lexico: bool,
    entidad: bool,
    reciente: bool,
}

/// Pesos efectivos de cada canal tras descartar los vacíos.
#[derive(Debug, Clone, Copy, PartialEq)]
struct PesosActivos {
    denso: f32,
    lexico: f32,
    entidad: f32,
    reciente: f32,
}

impl PesosActivos {
    /// Renormaliza los pesos dejando fuera los canales vacíos.
    ///
    /// Si todos los canales están vacíos, los pesos activos valen cero: el
    /// llamante sigue recibiendo un desglose válido y puede decidir por su
    /// cuenta qué hacer.
    fn renormalizar(pesos: &Pesos, vacios: CanalesVacios) -> Self {
        let canales = [
            (pesos.denso, vacios.denso),
            (pesos.lexico, vacios.lexico),
            (pesos.entidad, vacios.entidad),
            (pesos.reciente, vacios.reciente),
        ];
        let suma_activa: f32 = canales
            .iter()
            .filter(|(_, vacio)| !*vacio)
            .map(|(peso, _)| *peso)
            .sum();
        let tomar = |bruto: f32, vacio: bool| -> f32 {
            if vacio || suma_activa <= 0.0 {
                0.0
            } else {
                bruto / suma_activa
            }
        };
        Self {
            denso: tomar(pesos.denso, vacios.denso),
            lexico: tomar(pesos.lexico, vacios.lexico),
            entidad: tomar(pesos.entidad, vacios.entidad),
            reciente: tomar(pesos.reciente, vacios.reciente),
        }
    }
}

/// Fonde los candidatos con RRF.
///
/// `ids` da un identificador estable por candidato (en el mismo orden y
/// con la misma longitud que `candidatos`): es la clave de desempate, y
/// sin ella dos ejecuciones con las mismas puntuaciones podrían dar
/// órdenes distintos.
#[must_use]
pub fn fusionar(
    candidatos: &[Puntuaciones],
    ids: &[&str],
    pesos: &Pesos,
    params: &ParametrosFusion,
) -> ResultadoFusion {
    if candidatos.is_empty() {
        return ResultadoFusion {
            desgloses: Vec::new(),
            orden: Vec::new(),
            puntuaciones: Vec::new(),
        };
    }

    let denso = vector_denso(candidatos);
    let lexico = vector_lexico(candidatos);
    let entidad = vector_entidad(candidatos);
    let reciente = vector_reciente(candidatos);

    let rangos_denso = rangos_desde_bruto(&denso, ids);
    let rangos_lexico = rangos_desde_bruto(&lexico, ids);
    let rangos_entidad = rangos_desde_bruto(&entidad, ids);
    let rangos_reciente = rangos_desde_bruto(&reciente, ids);

    let activos = PesosActivos::renormalizar(
        pesos,
        CanalesVacios {
            denso: todo_cero(&denso),
            lexico: todo_cero(&lexico),
            entidad: todo_cero(&entidad),
            reciente: todo_cero(&reciente),
        },
    );

    let n = candidatos.len();
    let mut puntuaciones = vec![0.0f32; n];
    for i in 0..n {
        puntuaciones[i] = termino_rrf(activos.denso, rangos_denso[i], params.k)
            + termino_rrf(activos.lexico, rangos_lexico[i], params.k)
            + termino_rrf(activos.entidad, rangos_entidad[i], params.k)
            + termino_rrf(activos.reciente, rangos_reciente[i], params.k);
    }

    let mut orden: Vec<usize> = (0..n).collect();
    orden.sort_by(|&a, &b| {
        puntuaciones[b]
            .partial_cmp(&puntuaciones[a])
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| ids[a].cmp(ids[b]))
    });

    let desgloses = (0..n)
        .map(|i| Desglose {
            denso: PuntuacionCanal {
                rango: rangos_denso[i],
                bruto: denso[i],
            },
            lexico: PuntuacionCanal {
                rango: rangos_lexico[i],
                bruto: lexico[i],
            },
            entidad: PuntuacionCanal {
                rango: rangos_entidad[i],
                bruto: entidad[i],
            },
            reciente: PuntuacionCanal {
                rango: rangos_reciente[i],
                bruto: reciente[i],
            },
        })
        .collect();

    ResultadoFusion {
        desgloses,
        orden,
        puntuaciones,
    }
}

/// Un término de RRF: `peso / (k + rango)`.
///
/// Si el canal no apropiado del candidato (`rango` es `None`) el término
/// vale cero: RRF lo trata como rango infinito.
fn termino_rrf(peso: f32, rango: Option<u32>, k: f32) -> f32 {
    match rango {
        Some(r) => peso / (k + r as f32),
        None => 0.0,
    }
}

/// Calcula el puesto de cada candidato en un canal (1 = el mejor).
///
/// Los puestos se asignan sólo a los candidatos con puntuación mayor que
/// cero: los demás no aportan a ese canal y se quedan con `None`. Los
/// empates se rompen por identificador ascendente, de modo que el orden
/// no depende del orden de entrada.
fn rangos_desde_bruto(bruto: &[f32], ids: &[&str]) -> Vec<Option<u32>> {
    let n = bruto.len();
    let mut indexes: Vec<(usize, f32)> = bruto.iter().copied().enumerate().collect();
    indexes.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| ids[a.0].cmp(ids[b.0]))
    });
    let mut rangos: Vec<Option<u32>> = vec![None; n];
    let mut siguiente: u32 = 1;
    for (indice, puntuacion) in indexes {
        if puntuacion > 0.0 {
            rangos[indice] = Some(siguiente);
            siguiente += 1;
        }
    }
    rangos
}

/// Comprueba si un canal no aporta nada (todas las puntuaciones son cero).
fn todo_cero(bruto: &[f32]) -> bool {
    bruto.iter().all(|s| *s <= 0.0)
}

/// Vector de puntuaciones del canal denso.
fn vector_denso(candidatos: &[Puntuaciones]) -> Vec<f32> {
    candidatos.iter().map(|c| c.denso).collect()
}

/// Vector de puntuaciones del canal léxico.
fn vector_lexico(candidatos: &[Puntuaciones]) -> Vec<f32> {
    candidatos.iter().map(|c| c.lexico).collect()
}

/// Vector de puntuaciones del canal de entidades.
fn vector_entidad(candidatos: &[Puntuaciones]) -> Vec<f32> {
    candidatos.iter().map(|c| c.entidad).collect()
}

/// Vector de puntuaciones del canal de recencia.
fn vector_reciente(candidatos: &[Puntuaciones]) -> Vec<f32> {
    candidatos.iter().map(|c| c.reciente).collect()
}

/// Decaimiento exponencial de la recencia.
///
/// Devuelve un valor en `[0, 1]`: 1 para un candidato con la misma
/// marca de tiempo que `ahora_ts` y 0 para uno muy viejo. Las marcas de
/// tiempo futuras se treatan como el instante presente (se recortan a
/// cero) en lugar de puntuar por encima de uno.
#[must_use]
pub fn decaimiento_recencia(marca_tiempo: i64, ahora_ts: i64, tau_dias: f64) -> f32 {
    let tau_segundos = tau_dias.max(1e-3) * SEGUNDOS_POR_DIA;
    let delta = ((ahora_ts - marca_tiempo).max(0)) as f64 / tau_segundos;
    (-delta).exp() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pesos_factuales() -> Pesos {
        Pesos::para_tipo(TipoConsulta::Hecho)
    }

    fn candidato(denso: f32, lexico: f32, entidad: f32, reciente: f32) -> Puntuaciones {
        Puntuaciones {
            denso,
            lexico,
            entidad,
            reciente,
        }
    }

    #[test]
    fn fusionar_sin_candidatos_devuelve_vacio() {
        let res = fusionar(&[], &[], &pesos_factuales(), &ParametrosFusion::default());
        assert!(res.desgloses.is_empty());
        assert!(res.orden.is_empty());
        assert!(res.puntuaciones.is_empty());
    }

    #[test]
    fn los_pesos_de_cada_tipo_suman_uno() {
        for tipo in [
            TipoConsulta::Hecho,
            TipoConsulta::Temporal,
            TipoConsulta::Relacional,
            TipoConsulta::Reciente,
            TipoConsulta::Documento,
        ] {
            let p = Pesos::para_tipo(tipo);
            let suma = p.denso + p.lexico + p.entidad + p.reciente;
            assert!(
                (suma - 1.0).abs() < 1e-5,
                "los pesos de {tipo:?} suman {suma}, deberian sumar 1"
            );
        }
    }

    #[test]
    fn una_fila_de_pesos_vacia_se_normaliza_a_ceros() {
        let p = Pesos::normalizar([0.0; 4]);
        assert_eq!(p.denso, 0.0);
        assert_eq!(p.lexico, 0.0);
        assert_eq!(p.entidad, 0.0);
        assert_eq!(p.reciente, 0.0);
    }

    #[test]
    fn los_rangos_se_asignan_en_descendente_y_empujan_a_uno() {
        let ids = ["a", "b", "c", "d"];
        let rangos = rangos_desde_bruto(&[0.5, 0.9, 0.1, 0.7], &ids);
        assert_eq!(rangos, vec![Some(3), Some(1), Some(4), Some(2)]);
    }

    #[test]
    fn un_candidato_con_puntuacion_cero_no_tiene_rango() {
        let ids = ["a", "b", "c", "d"];
        let rangos = rangos_desde_bruto(&[0.0, 0.5, 0.0, 0.3], &ids);
        assert_eq!(rangos, vec![None, Some(1), None, Some(2)]);
    }

    #[test]
    fn los_empates_se_rompen_por_identificador_ascendente() {
        let ids = ["zebra", "alfa", "mike"];
        let rangos = rangos_desde_bruto(&[0.5, 0.5, 0.5], &ids);
        assert_eq!(rangos, vec![Some(3), Some(1), Some(2)]);
    }

    #[test]
    fn un_canal_vacio_no_se_lleva_peso() {
        let pesos = pesos_factuales();
        let activos = PesosActivos::renormalizar(
            &pesos,
            CanalesVacios {
                denso: true,
                lexico: false,
                entidad: false,
                reciente: false,
            },
        );
        assert_eq!(activos.denso, 0.0, "un canal vacio no aporta peso");
        let suma = activos.denso + activos.lexico + activos.entidad + activos.reciente;
        assert!(
            (suma - 1.0).abs() < 1e-5,
            "los pesos activos suman {suma}, deberian sumar 1"
        );
        assert!(
            activos.lexico > pesos.lexico,
            "el peso del canal vacio se reparte: {} -> {}",
            pesos.lexico,
            activos.lexico
        );
    }

    #[test]
    fn si_todos_los_canales_estan_vacios_los_pesos_activos_son_cero() {
        let pesos = pesos_factuales();
        let activos = PesosActivos::renormalizar(
            &pesos,
            CanalesVacios {
                denso: true,
                lexico: true,
                entidad: true,
                reciente: true,
            },
        );
        let suma = activos.denso + activos.lexico + activos.entidad + activos.reciente;
        assert_eq!(suma, 0.0, "sin canales vivos no hay peso que repartir");
    }

    #[test]
    fn la_fusion_ordena_por_puntuacion_combinada() {
        let candidatos = [
            candidato(0.9, 8.0, 0.0, 0.0),
            candidato(0.1, 0.5, 0.0, 0.0),
            candidato(0.5, 4.0, 0.0, 0.0),
        ];
        let ids = ["a", "b", "c"];
        let res = fusionar(
            &candidatos,
            &ids,
            &pesos_factuales(),
            &ParametrosFusion::default(),
        );
        assert_eq!(res.orden[0], 0, "el mas fuerte va primero");
        assert_eq!(*res.orden.last().expect("hay candidatos"), 1);
    }

    #[test]
    fn los_desgloses_siguen_el_orden_de_entrada() {
        let candidatos = [candidato(0.9, 5.0, 0.0, 0.0), candidato(0.5, 8.0, 0.0, 0.0)];
        let ids = ["alfa", "bravo"];
        let res = fusionar(
            &candidatos,
            &ids,
            &pesos_factuales(),
            &ParametrosFusion::default(),
        );
        assert_eq!(res.desgloses[0].denso.rango, Some(1));
        assert_eq!(res.desgloses[1].denso.rango, Some(2));
        assert_eq!(res.desgloses[1].lexico.rango, Some(1));
        assert_eq!(res.desgloses[0].lexico.rango, Some(2));
    }

    #[test]
    fn un_canal_sin_aportes_deja_el_rango_a_none() {
        let candidatos = [candidato(0.9, 5.0, 0.0, 0.0)];
        let ids = ["a"];
        let res = fusionar(
            &candidatos,
            &ids,
            &pesos_factuales(),
            &ParametrosFusion::default(),
        );
        assert_eq!(res.desgloses[0].entidad.rango, None);
    }

    #[test]
    fn la_recencia_dominante_gana_a_un_candidato_mas_viejo() {
        let candidatos = [
            candidato(0.9, 8.0, 0.0, 0.01),
            candidato(0.5, 4.0, 0.0, 0.99),
        ];
        let ids = ["viejo", "nuevo"];
        // Con los pesos de "Reciente" la recencia domina el reparto.
        let pesos = Pesos::para_tipo(TipoConsulta::Reciente);
        let res = fusionar(&candidatos, &ids, &pesos, &ParametrosFusion::default());
        let pos_nuevo = res.orden.iter().position(|&i| ids[i] == "nuevo");
        let pos_viejo = res.orden.iter().position(|&i| ids[i] == "viejo");
        assert!(
            pos_nuevo < pos_viejo,
            "el candidato reciente debe ir antes: {:?}",
            res.orden.iter().map(|&i| ids[i]).collect::<Vec<_>>()
        );
    }

    #[test]
    fn el_empate_se_rompe_por_identificador() {
        let candidatos = [candidato(0.5, 5.0, 0.0, 0.0), candidato(0.5, 5.0, 0.0, 0.0)];
        let ids = ["zebra", "alfa"];
        let res = fusionar(
            &candidatos,
            &ids,
            &pesos_factuales(),
            &ParametrosFusion::default(),
        );
        assert_eq!(ids[res.orden[0]], "alfa");
    }

    #[test]
    fn el_decaimiento_de_recencia_va_de_uno_a_cero() {
        let ahora = 1_000_000;
        assert!((decaimiento_recencia(ahora, ahora, 30.0) - 1.0).abs() < 1e-6);
        let un_tau = (TAU_RECENCIA_POR_DEFECTO * SEGUNDOS_POR_DIA) as i64;
        let valor = decaimiento_recencia(ahora - un_tau, ahora, TAU_RECENCIA_POR_DEFECTO);
        assert!(
            (valor - (-1.0f64).exp() as f32).abs() < 1e-6,
            "a un tau el decaimiento es exp(-1): {valor}"
        );
        // Un anio de antiguedad con tau de 30 dias: exp(-365/30) ~ 5e-6.
        let un_ano = 365 * SEGUNDOS_POR_DIA as i64;
        let viejo = decaimiento_recencia(0, un_ano, TAU_RECENCIA_POR_DEFECTO);
        assert!(viejo >= 0.0);
        assert!(
            viejo < 0.01,
            "un anio de antiguedad vale {viejo}, no casi cero"
        );
    }

    #[test]
    fn una_marca_de_tiempo_futura_se_trata_como_el_presente() {
        let ahora = 1_000_000;
        let valor = decaimiento_recencia(ahora + 5_000, ahora, TAU_RECENCIA_POR_DEFECTO);
        assert!(
            (valor - 1.0).abs() < 1e-6,
            "el futuro no puntua por encima de uno: {valor}"
        );
    }

    #[test]
    fn la_constante_k_es_la_de_la_literatura() {
        assert_eq!(RRF_K, 60.0);
    }
}
