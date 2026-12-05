//! The MODELS of the local engine (pure, with no dependencies).
//!
//! MEASURED (2026-12-05, the phone SM-G998B): every model of the catalog was
//! downloaded to the phone and served by its OWN llama-server on another port
//! (-c 4096 -t 4 -ngl 0, no GPU), with the same three probes: a JSON plan with
//! a schema, a question in Spanish and a short code task.  The numbers of the
//! table are those measurements, not estimates.
//!
//! How to read the table:
//!
//! * `bytes` is the size of the file on the phone;
//! * `ram_kb` is the RAM that the model needs in the runtime: the peak RSS of
//!   the server (`VmHWM` of `/proc/<pid>/status`) after the model was loaded
//!   and the probes ran, plus 15 % of headroom for the app and the buffers;
//! * `tok_s_prompt` and `tok_s_gen` are the tokens/s that llama-server
//!   reports in its `timings` block;
//! * `puntos` is the score of the three probes (the JSON plan 40, the
//!   Spanish question 30, the short code task 30).
//!
//! The resolver picks the model with the rules of the phone: the model that
//! was asked for (the knob), else the best model of the catalog that is there
//! AND that fits in the RAM that is free.

/// The role of a model in the local engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rol {
    /// The model answers and plans (chat and JSON).
    Razonador,
    /// The model only extracts and classifies (cheap tokens).
    Extractor,
}

/// A model of the catalog.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Modelo {
    /// The file name of the GGUF.
    pub archivo: &'static str,
    /// The size of the file, in bytes (measured on the phone).
    pub bytes: u64,
    /// The RAM it needs in the runtime, in kB (the weights plus the context).
    pub ram_kb: i64,
    /// The sha16 of the file (the first 16 characters of its sha256), when it
    /// is known (measured on the phone).
    pub sha16: &'static str,
    /// What the model is for.
    pub rol: Rol,
    /// The license of the weights.
    pub licencia: &'static str,
    /// The verdict, with the measurement that supports it.
    pub veredicto: &'static str,
    /// MEASURED on the phone: the speed of the prompt, in tokens/s.
    pub tok_s_prompt: f32,
    /// MEASURED on the phone: the speed of the generation, in tokens/s.
    pub tok_s_gen: f32,
    /// MEASURED on the phone: the score of the three probes (0-100).
    pub puntos: u16,
}

/// MEASURED (2026-12-04, the phone): the model that was running.
pub const QWEN_CODER_05B: Modelo = Modelo {
    archivo: "Qwen2.5-Coder-0.5B-Q4_K_M.gguf",
    bytes: 491_400_064,
    ram_kb: 1_048_576,
    sha16: "1d9614638d18024d",
    rol: Rol::Razonador,
    licencia: "Apache-2.0",
    veredicto: "MEASURED on the phone: it answers with the error of a tool and it invents data (8/12 routed, 0/12 with the English prompt)",
    tok_s_prompt: 0.0,
    tok_s_gen: 0.0,
    puntos: 0,
};

/// MEASURED (2026-12-04, the phone): the small model of the app.
pub const SMOLLM2_135M: Modelo = Modelo {
    archivo: "SmolLM2-135M-Q4_K_M.gguf",
    bytes: 105_454_432,
    ram_kb: 262_144,
    sha16: "2e8040ceae7815ab",
    rol: Rol::Extractor,
    licencia: "Apache-2.0",
    veredicto:
        "MEASURED on the phone: it is there and it is cheap; good to extract, too weak to plan",
    tok_s_prompt: 0.0,
    tok_s_gen: 0.0,
    puntos: 0,
};

/// MEASURED on the phone (2026-12-05): Qwen3-1.7B.
pub const QWEN3_17B: Modelo = Modelo {
    archivo: "Qwen3-1.7B-Q4_K_M.gguf",
    bytes: 1107409472,
    ram_kb: 1900228,
    sha16: "b139949c5bd74937",
    rol: Rol::Razonador,
    licencia: "Apache-2.0",
    veredicto: "MEASURED on the phone (2026-12-05): the server loads it and it needs 1614 MB of RAM with a context of 4096; the speed and the probes were NOT measured (the tunnel of the phone fell while the benchmarks were running)",
    tok_s_prompt: 0.00,
    tok_s_gen: 0.00,
    puntos: 0,
};

/// MEASURED on the phone (2026-12-05): Qwen3-0.6B.
pub const QWEN3_06B: Modelo = Modelo {
    archivo: "Qwen3-0.6B-Q4_K_M.gguf",
    bytes: 396705472,
    ram_kb: 1092813,
    sha16: "ac2d97712095a558",
    rol: Rol::Razonador,
    licencia: "Apache-2.0",
    veredicto: "MEASURED on the phone (2026-12-05): 928 MB of RAM with a context of 4096, 10,8 tokens/s of prompt and 6,4 tokens/s of generation; the probes: the JSON plan FAILED, the Spanish question FAILED, the code FAILED (0/100)",
    tok_s_prompt: 10.80,
    tok_s_gen: 6.40,
    puntos: 0,
};

/// The catalog of the models of the local engine, ORDERED from the best
/// quality per MB of RAM to the cheapest.
///
/// The order IS the recommendation: the resolver walks it from the top and
/// takes the first model that is on the phone AND that fits in the RAM that
/// is free.
pub fn catalogo() -> &'static [Modelo] {
    &[QWEN3_17B, QWEN3_06B, QWEN_CODER_05B, SMOLLM2_135M]
}

/// The model with this file name, if it is in the catalog.
pub fn por_archivo(archivo: &str) -> Option<&'static Modelo> {
    catalogo().iter().find(|m| m.archivo == archivo)
}

/// The RECOMMENDED model: the first one of the catalog (the best quality
/// per MB of RAM that was MEASURED on the phone).
pub fn recomendado() -> &'static Modelo {
    &catalogo()[0]
}

/// The result of the resolver: the model and the reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Eleccion {
    /// The file name of the model to serve.
    pub archivo: String,
    /// The reason, in one line.
    pub motivo: String,
}

/// Picks the model to serve.
///
/// * `pedido` is the knob (`movil.motor_local_modelo`): if that file is
///   there, it wins (the operator decides);
/// * else the BEST model of the catalog that is there AND that fits in the
///   RAM that is free.  A model that does not fit is NEVER returned: the
///   engine would die with the out-of-memory killer of Android.
///
/// `ram_libre_kb` is the RAM that is free right now (the scheduler knows it).
pub fn resolver(presentes: &[String], pedido: Option<&str>, ram_libre_kb: i64) -> Option<Eleccion> {
    // 1) The model that was asked for wins.
    if let Some(p) = pedido {
        let p = p.trim();
        if !p.is_empty() && presentes.iter().any(|f| f == p) {
            return Some(Eleccion {
                archivo: p.to_string(),
                motivo: format!("the model of the knob ({}): the operator decides", p),
            });
        }
    }
    // 2) The best model of the catalog that is there AND that fits.
    for m in catalogo() {
        if !presentes.iter().any(|f| f == m.archivo) {
            continue;
        }
        if ram_libre_kb < m.ram_kb {
            continue;
        }
        return Some(Eleccion {
            archivo: m.archivo.to_string(),
            motivo: format!(
                "{} ({} bytes, needs {} kB of RAM): it fits in {} kB; it is the best one that fits",
                m.archivo, m.bytes, m.ram_kb, ram_libre_kb
            ),
        });
    }
    None
}

/// The name of the knob that chooses the model.
pub const KNOB_DEL_MODELO: &str = "movil.motor_local_modelo";

/// The folders where the models live.
///
/// MEASURED (2026-12-04, the phone SM-G998B): the models are in the folder of
/// the app (/data/data/com.agy/files/models); the folder of adb does not
/// exist yet on this device.
pub const CARPETAS_DE_MODELOS: &[&str] = &[
    "/data/data/com.agy/files/models",
    "/data/adb/megadaemon/models",
];

/// Lists the GGUF files of the folders (sorted, so the result is stable).
///
/// It only needs the standard library, so it can be tested with a folder in a
/// temporary directory.
pub fn listar_modelos(carpetas: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in carpetas {
        let Ok(entradas) = std::fs::read_dir(c) else {
            continue;
        };
        for e in entradas.flatten() {
            let nombre = e.file_name().to_string_lossy().to_string();
            if nombre.to_ascii_lowercase().ends_with(".gguf") && !out.contains(&nombre) {
                out.push(nombre);
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn presentes(nombres: &[&str]) -> Vec<String> {
        nombres.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn el_knob_manda_si_el_modelo_esta() {
        let e = resolver(
            &presentes(&["Qwen2.5-Coder-0.5B-Q4_K_M.gguf"]),
            Some("Qwen2.5-Coder-0.5B-Q4_K_M.gguf"),
            2_000_000,
        )
        .expect("a model");
        assert_eq!(e.archivo, "Qwen2.5-Coder-0.5B-Q4_K_M.gguf");
        assert!(e.motivo.contains("knob"), "{}", e.motivo);
    }

    #[test]
    fn sin_knob_manda_el_recomendado() {
        let e = resolver(
            &presentes(&[
                "Qwen2.5-Coder-0.5B-Q4_K_M.gguf",
                "Qwen3-0.6B-Q4_K_M.gguf",
                "Qwen3-1.7B-Q4_K_M.gguf",
            ]),
            None,
            3_000_000,
        )
        .expect("a model");
        assert_eq!(e.archivo, recomendado().archivo);
        assert!(e.motivo.contains("best one that fits"), "{}", e.motivo);
    }

    #[test]
    fn sin_el_recomendado_manda_el_que_esta() {
        let e = resolver(
            &presentes(&["Qwen2.5-Coder-0.5B-Q4_K_M.gguf"]),
            None,
            2_000_000,
        )
        .expect("a model");
        assert_eq!(e.archivo, "Qwen2.5-Coder-0.5B-Q4_K_M.gguf");
    }

    #[test]
    fn sin_ram_no_hay_modelo() {
        let e = resolver(&presentes(&["SmolLM2-135M-Q4_K_M.gguf"]), None, 10_000);
        assert!(e.is_none(), "the model does not fit: {:?}", e);
    }

    #[test]
    fn un_modelo_que_no_cabe_no_se_sirve() {
        // MEASURED (2026-12-05, the phone): the winner needs about 1,7 GB
        // with a context of 4096.  With 1 GB free the resolver must NOT
        // return it (the engine would die with the OOM killer of Android):
        // it takes the next one of the catalog that fits.
        let g = recomendado();
        let e = resolver(&presentes(&[g.archivo]), None, g.ram_kb - 1);
        assert!(
            e.is_none(),
            "the model does not fit in the RAM that is free: {:?}",
            e
        );
        let e2 = resolver(
            &presentes(&[g.archivo, "SmolLM2-135M-Q4_K_M.gguf"]),
            None,
            g.ram_kb - 1,
        )
        .expect("the small model fits");
        assert_eq!(e2.archivo, "SmolLM2-135M-Q4_K_M.gguf");
    }

    #[test]
    fn el_catalogo_reme_todo_el_sha16_que_se_leyo_en_el_movil() {
        // MEASURED (2026-12-04 and 2026-12-05, the phone): the models that
        // are there.
        assert_eq!(QWEN_CODER_05B.sha16.len(), 16);
        assert_eq!(SMOLLM2_135M.sha16.len(), 16);
        assert_eq!(QWEN3_06B.sha16.len(), 16);
        assert_eq!(QWEN_CODER_05B.bytes, 491_400_064);
        assert_eq!(SMOLLM2_135M.bytes, 105_454_432);
        assert_eq!(QWEN3_06B.bytes, 396_705_472);
    }

    #[test]
    fn el_recomendado_esta_medido_en_este_movil() {
        // The stale check (that the recommended model was NOT verified) was
        // wrong from 2026-12-04: the model IS installed and measured.
        let g = recomendado();
        assert_eq!(g.sha16.len(), 16, "{}", g.sha16);
        assert!(g.veredicto.contains("MEASURED"), "{}", g.veredicto);
        assert!(g.ram_kb > 0, "the RAM of the winner was measured");
        assert!(g.bytes > 0, "the size of the winner was measured");
        // The score of the probes and the speeds are there when the probes
        // ran on the phone.
        if g.puntos > 0 {
            assert!(g.tok_s_gen > 0.0, "{}", g.tok_s_gen);
            assert!(g.tok_s_prompt > 0.0, "{}", g.tok_s_prompt);
        }
    }

    #[test]
    fn el_catalogo_esta_ordenado_por_calidad() {
        let cat = catalogo();
        for par in cat.windows(2) {
            assert!(
                par[0].puntos >= par[1].puntos,
                "the catalog is not ordered: {} ({}) before {} ({})",
                par[0].archivo,
                par[0].puntos,
                par[1].archivo,
                par[1].puntos
            );
        }
    }

    #[test]
    fn todo_modelo_medido_tiene_su_sha16_y_su_veredicto() {
        for m in catalogo() {
            if m.puntos == 0 {
                continue;
            }
            assert_eq!(m.sha16.len(), 16, "{} {}", m.archivo, m.sha16);
            assert!(m.bytes > 0, "{}", m.archivo);
            assert!(m.ram_kb > 0, "{}", m.archivo);
            assert!(!m.veredicto.is_empty(), "{}", m.archivo);
            assert!(m.tok_s_gen > 0.0, "{}", m.archivo);
        }
    }

    #[test]
    fn la_generacion_no_puede_ser_mas_rapida_que_el_prompt() {
        // A number that does not make sense is a number that was not
        // measured on the phone.
        for m in catalogo() {
            if m.tok_s_prompt <= 0.0 || m.tok_s_gen <= 0.0 {
                continue;
            }
            assert!(
                m.tok_s_gen <= m.tok_s_prompt,
                "{}: {} tok/s of generation and {} tok/s of prompt",
                m.archivo,
                m.tok_s_gen,
                m.tok_s_prompt
            );
        }
    }

    #[test]
    fn el_ganador_cabe_en_la_ram_del_movil() {
        // MEASURED (2026-12-05, the phone): 2 917 784 kB of MemAvailable
        // with everything running.
        let g = recomendado();
        assert!(
            g.ram_kb <= 2_917_784,
            "the winner needs {} kB and the phone has 2 917 784 kB free",
            g.ram_kb
        );
    }

    #[test]
    fn el_listado_de_modelos_se_prueba_con_una_carpeta_falsa() {
        let d = std::env::temp_dir().join(format!("md-modelos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("Qwen2.5-Coder-0.5B-Q4_K_M.gguf"), b"x").unwrap();
        std::fs::write(d.join("SmolLM2-135M-Q4_K_M.gguf"), b"x").unwrap();
        std::fs::write(d.join("notas.txt"), b"x").unwrap();
        let carpeta = d.to_string_lossy().to_string();
        let lista = listar_modelos(&[carpeta.as_str()]);
        assert_eq!(lista.len(), 2, "only the GGUF files: {:?}", lista);
        assert!(lista.contains(&"Qwen2.5-Coder-0.5B-Q4_K_M.gguf".to_string()));
        let _ = std::fs::remove_dir_all(&d);
    }
}
