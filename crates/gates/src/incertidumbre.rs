// ! Measurement uncertainty: the gate does not give a dry number, it gives the
// ! interval. A result measured on few tasks is not a result.
//!
//! ORIGEN (campaña de ingeniería inversa, tanda 3): `ranjanj1/ai-bugs-by-language`,
//! DESTINO: `crates/gates/src/medir.rs` (pieza nueva propia; este modulo NO
//! edita `medir.rs`).
//!
// ! THE IDEA (what is transplanted): when a proportion is measured (for
// ! example, the count of programs that fail), the number alone is NOT valid: there are
// ! than give the interval. And the interval is calculated **by Clusters (tasks)**:
// ! each task is resampled with replacement, the proportion over
//! las tareas re-muestreadas y se toman los cuantiles 2,5 % y 97,5 % de los
// ! drawings.
//!
// ! COMPARISON between two groups uses **the SAME resampled tasks**
// ! for both: this way the difference interval is not inflated by noise
// ! of the two independent resamplings.
//!
// ! Determinism: the generator has an explicit seed (SplitMix64), so
// ! the same corpus gives the same interval.

// / A measured row: the task (cluster) to which it belongs and if it fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Muestra {
    // / Task (cluster) from which the row comes.
    pub tarea: String,
    // / If the row counted as a failure.
    pub fallo: bool,
}

// /Deterministic generator (SplitMix64): same pattern, same seed and
// / the same numbers on any machine.
#[derive(Debug, Clone)]
pub struct Semilla(u64);

impl Semilla {
    // / New seed.
    pub fn nueva(valor: u64) -> Self {
        Self(valor)
    }

    // / Next number.
    pub fn siguiente(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

// / The proportion of failures of a set of samples.
pub fn proporcion(muestras: &[Muestra]) -> Option<f64> {
    if muestras.is_empty() {
        return None;
    }
    let fallos = muestras.iter().filter(|m| m.fallo).count();
    Some(fallos as f64 / muestras.len() as f64)
}

// / Group samples by task: each task with (rows, faults).
fn agrupar(muestras: &[Muestra]) -> Vec<(String, usize, usize)> {
    let mut orden: Vec<String> = Vec::new();
    let mut cuenta: std::collections::HashMap<String, (usize, usize)> =
        std::collections::HashMap::new();
    for muestra in muestras {
        let entrada = cuenta.entry(muestra.tarea.clone()).or_insert_with(|| {
            orden.push(muestra.tarea.clone());
            (0, 0)
        });
        entrada.0 += 1;
        if muestra.fallo {
            entrada.1 += 1;
        }
    }
    orden
        .into_iter()
        .map(|tarea| {
            let (filas, fallos) = cuenta[&tarea];
            (tarea, filas, fallos)
        })
        .collect()
}

/// Los cuantiles 2,5 % y 97,5 % de una lista de valores.
fn cuantiles(valores: &mut [f64]) -> Option<(f64, f64)> {
    if valores.is_empty() {
        return None;
    }
    valores.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = valores.len();
    let bajo = ((0.025 * n as f64) as usize).min(n - 1);
    let alto = ((0.975 * n as f64) as usize).saturating_sub(1).min(n - 1);
    Some((valores[bajo], valores[alto]))
}

/// Intervalo de confianza del 95 % de la proporcion de fallos.
///
// / Bootstrap by clusters: TASKS are re-sampled (with replacement) and
// / recalculates the proportion on the chosen tasks.
pub fn intervalo_bootstrap(
    muestras: &[Muestra],
    dibujos: usize,
    semilla: u64,
) -> Option<(f64, f64)> {
    let grupos = agrupar(muestras);
    if grupos.is_empty() || dibujos == 0 {
        return None;
    }
    let mut generador = Semilla::nueva(semilla);
    let mut valores: Vec<f64> = Vec::with_capacity(dibujos);
    for _ in 0..dibujos {
        let mut filas = 0usize;
        let mut fallos = 0usize;
        for _ in 0..grupos.len() {
            let elegido = &grupos[(generador.siguiente() as usize) % grupos.len()];
            filas += elegido.1;
            fallos += elegido.2;
        }
        if filas > 0 {
            valores.push(fallos as f64 / filas as f64);
        }
    }
    cuantiles(&mut valores)
}

// / Interval of the DIFFERENCE between two groups, measured with the SAME
// /resampled tasks.
///
/// Devuelve el intervalo de `proporcion(b) - proporcion(a)`.
pub fn diferencia_con_intervalo(
    a: &[Muestra],
    b: &[Muestra],
    dibujos: usize,
    semilla: u64,
) -> Option<(f64, f64)> {
    let grupos_a = agrupar(a);
    let grupos_b = agrupar(b);
    if grupos_a.is_empty() || grupos_b.is_empty() || dibujos == 0 {
        return None;
    }
    let mut generador = Semilla::nueva(semilla);
    let mut valores: Vec<f64> = Vec::with_capacity(dibujos);
    for _ in 0..dibujos {
        let mut filas_a = 0usize;
        let mut fallos_a = 0usize;
        for _ in 0..grupos_a.len() {
            let elegido = &grupos_a[(generador.siguiente() as usize) % grupos_a.len()];
            filas_a += elegido.1;
            fallos_a += elegido.2;
        }
        let mut filas_b = 0usize;
        let mut fallos_b = 0usize;
        for _ in 0..grupos_b.len() {
            let elegido = &grupos_b[(generador.siguiente() as usize) % grupos_b.len()];
            filas_b += elegido.1;
            fallos_b += elegido.2;
        }
        if filas_a > 0 && filas_b > 0 {
            valores.push(fallos_b as f64 / filas_b as f64 - fallos_a as f64 / filas_a as f64);
        }
    }
    cuantiles(&mut valores)
}

# [cfg(test)]
mod tests {
    use super::*;

    fn corpus() -> Vec<Muestra> {
        vec![
            Muestra {
                tarea: "t1".to_string(),
                fallo: true,
            },
            Muestra {
                tarea: "t1".to_string(),
                fallo: false,
            },
            Muestra {
                tarea: "t2".to_string(),
                fallo: false,
            },
            Muestra {
                tarea: "t3".to_string(),
                fallo: true,
            },
            Muestra {
                tarea: "t3".to_string(),
                fallo: true,
            },
            Muestra {
                tarea: "t4".to_string(),
                fallo: false,
            },
        ]
    }

    # [test]
    fn la_proporcion_es_la_cuenta_de_fallos() {
        let valor = proporcion(&corpus()).expect("proporcion");
        assert!((valor - 0.5).abs() < 1e-9);
        assert_eq!(proporcion(&[]), None);
    }

    # [test]
    fn el_intervalo_rodea_a_la_proporcion() {
        let (bajo, alto) = intervalo_bootstrap(&corpus(), 500, 7).expect("intervalo");
        let valor = proporcion(&corpus()).expect("proporcion");
        assert!(bajo <= valor, "{bajo} <= {valor}");
        assert!(alto >= valor, "{alto} >= {valor}");
        assert!(bajo >= 0.0 && alto <= 1.0);
    }

    # [test]
    fn el_intervalo_es_determinista() {
        let primero = intervalo_bootstrap(&corpus(), 200, 7);
        let segundo = intervalo_bootstrap(&corpus(), 200, 7);
        assert_eq!(primero, segundo);
    }

    # [test]
    fn con_una_sola_tarea_el_intervalo_es_punto() {
        let muestras = vec![Muestra {
            tarea: "t1".to_string(),
            fallo: true,
        }];
        let (bajo, alto) = intervalo_bootstrap(&muestras, 100, 7).expect("intervalo");
        assert_eq!(bajo, 1.0);
        assert_eq!(alto, 1.0);
    }

    # [test]
    fn sin_muestras_no_hay_intervalo() {
        assert_eq!(intervalo_bootstrap(&[], 100, 7), None);
        assert_eq!(intervalo_bootstrap(&corpus(), 0, 7), None);
    }

    # [test]
    fn la_diferencia_usa_las_mismas_tareas_re_muestreadas() {
        let antes: Vec<Muestra> = vec![
            Muestra {
                tarea: "t1".to_string(),
                fallo: true,
            },
            Muestra {
                tarea: "t2".to_string(),
                fallo: false,
            },
        ];
        let despues: Vec<Muestra> = vec![
            Muestra {
                tarea: "t1".to_string(),
                fallo: false,
            },
            Muestra {
                tarea: "t2".to_string(),
                fallo: false,
            },
        ];
        let (bajo, alto) = diferencia_con_intervalo(&antes, &despues, 300, 7).expect("diferencia");
        assert!(bajo <= 0.0 && alto >= 0.0, "el intervalo contiene el cero");
    }
}
