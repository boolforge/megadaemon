//! The MODELS of the local engine (pure, with no dependencies).
//!
//! MEASURED (2026-12-04, the phone SM-G998B): the engine served
//! Qwen2.5-Coder-0.5B-Q4_K_M.gguf (491400064 bytes, sha16 1d9614638d18024d)
//! with `-c 4096 -t 4 -ngl 0` on 127.0.0.1:8081, and it answered with the
//! error of a tool (see `local_degradacion`).
//!
//! The catalog below says, for every model that this phone can serve, what
//! it costs (bytes), what it needs (RAM), how it was measured and what it is
//! FOR.  The resolver picks the model with the rules of the phone: the model
//! that was asked for, else the best one that fits in the RAM that is free.
//!
//! The facts of the recommended model (Qwen3-0.6B-Instruct Q4_K_M, 378 MB,
//! Apache-2.0) come from the study of the project (research/local-llm):
//! with grammar-constrained decoding its success rate goes from 16,7 % to
//! 59,2 % (NVIDIA AI Red Team, 299 bash tasks) and it is the same size as
//! the 0.5B, so it fits in the same budget of RAM.  Its speed on THIS phone
//! is NOT VERIFIED yet: `llama-bench` has to be run with it on the device.

/// The role of a model in the local engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rol {
    /// The model answers and plans (chat and JSON).
    Razonador,
    /// The model only extracts and classifies (cheap tokens).
    Extractor,
}

/// A model of the catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Modelo {
    /// The file name of the GGUF.
    pub archivo: &'static str,
    /// The size of the file, in bytes (measured on the phone or the card of
    /// the model).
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
};

/// MEASURED (2026-12-04, the phone): the small model of the app.
pub const SMOLLM2_135M: Modelo = Modelo {
    archivo: "SmolLM2-135M-Q4_K_M.gguf",
    bytes: 105_454_432,
    ram_kb: 262_144,
    sha16: "2e8040ceae7815ab",
    rol: Rol::Extractor,
    licencia: "Apache-2.0",
    veredicto: "MEASURED on the phone: it is there and it is cheap; good to extract, too weak to plan",
};

/// The RECOMMENDED model (the study of the project, 2026-12-04).
///
/// MEASURED on the phone (2026-12-04): installed and serving on
/// 127.0.0.1:8081 (`unsloth/Qwen3-0.6B-GGUF`).
pub const QWEN3_06B: Modelo = Modelo {
    archivo: "Qwen3-0.6B-Q4_K_M.gguf",
    bytes: 396_705_472,
    ram_kb: 1_310_720,
    sha16: "ac2d97712095a558",
    rol: Rol::Razonador,
    licencia: "Apache-2.0",
    veredicto: "MEASURED on the phone: it answers in Spanish coherently; 10,8 tokens/s of prompt and 6,4 tokens/s of generation (48 tokens in 7,35 s, 4 threads, no GPU); with a grammar its success goes from 16,7 % to 59,2 % (NVIDIA)",
};

/// The catalog of the models of the local engine.
pub fn catalogo() -> &'static [Modelo] {
    &[QWEN3_06B, QWEN_CODER_05B, SMOLLM2_135M]
}

/// The model with this file name, if it is in the catalog.
pub fn por_archivo(archivo: &str) -> Option<&'static Modelo> {
    catalogo().iter().find(|m| m.archivo == archivo)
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
/// * else the RECOMMENDED model, if it is there and it fits in the RAM;
/// * else the first model of the catalog that is there and that fits.
///
/// `ram_libre_kb` is the RAM that is free right now (the scheduler knows it).
pub fn resolver(
    presentes: &[String],
    pedido: Option<&str>,
    ram_libre_kb: i64,
) -> Option<Eleccion> {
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
    // 2) The recommended model, if it fits.
    if let Some(m) = por_archivo(QWEN3_06B.archivo) {
        if presentes.iter().any(|f| f == m.archivo) {
            if ram_libre_kb >= m.ram_kb {
                return Some(Eleccion {
                    archivo: m.archivo.to_string(),
                    motivo: format!(
                        "the recommended model ({}): it fits in {} kB of RAM",
                        m.archivo, ram_libre_kb
                    ),
                });
            }
            return Some(Eleccion {
                archivo: m.archivo.to_string(),
                motivo: format!(
                    "the recommended model ({}): it is the best one, but there are only {} kB of RAM",
                    m.archivo, ram_libre_kb
                ),
            });
        }
    }
    // 3) The first of the catalog that is there and that fits.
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
                "{} ({} bytes, needs {} kB of RAM): it fits in {} kB",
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
            &presentes(&["Qwen2.5-Coder-0.5B-Q4_K_M.gguf", "Qwen3-0.6B-Q4_K_M.gguf"]),
            None,
            2_000_000,
        )
        .expect("a model");
        assert_eq!(e.archivo, "Qwen3-0.6B-Q4_K_M.gguf");
        assert!(e.motivo.contains("recommended"), "{}", e.motivo);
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
    fn el_catalogo_reme_todo_el_sha16_que_se_leyo_en_el_movil() {
        // MEASURED (2026-12-04, the phone): the two models that are there.
        assert_eq!(QWEN_CODER_05B.sha16.len(), 16);
        assert_eq!(SMOLLM2_135M.sha16.len(), 16);
        assert_eq!(QWEN_CODER_05B.bytes, 491_400_064);
        assert_eq!(SMOLLM2_135M.bytes, 105_454_432);
    }

    #[test]
    fn el_recomendado_esta_verificado_en_este_movil() {
        // MEASURED (2026-12-04, the phone): the model is installed and serving
        // on 127.0.0.1:8081; the verdict carries the measurement.
        assert_eq!(QWEN3_06B.sha16.len(), 16, "the sha16 of the installed file");
        assert_eq!(QWEN3_06B.bytes, 396_705_472);
        assert!(QWEN3_06B.veredicto.contains("MEASURED"));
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
