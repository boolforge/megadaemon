//! **Address-based hook plan**: Go functions in Antigravity's `.so`
//! (the language server).
//!
// ! WHY A PLAN INSTEAD OF SYMBOLS
//! ------------------------------
//! The `.so` is a **stripped Go 1.28 binary**: it has only 558 dynamic symbols
//! (runtime only) => **`dlsym` cannot find internal functions** and libc hooks
// ! do not fire (Go uses raw syscalls). The only way to hook
// ! an internal function is by **its address**, provided by
//! `pclntab` (resolved by `go-retool`, already in MegaDaemon).
//!
// ! PLAN FORMAT (plain text, one line per hook, tab-separated)
//! ----------------------------------------------------------
//! ```text
//! RUTA_DEL_MODULO<TAB>VA_ELF_HEX<TAB>ID<TAB>TAREA
//! ```
//!
//! * `RUTA_DEL_MODULO`: module file path (or filename) as loaded in the
//!   process (e.g. `liblanguage_server.so`).
//! * `VA_ELF_HEX`: virtual address of the function **in the ELF** (without the
// !   load bias). The payload adds the runtime module base.
//! * `ID`: short hook name (for NDJSON).
//! * `TAREA`: `observar` (log) or `sustituir_url` (override return value).
//!
// ! Plain text (instead of JSON) is intentional: the payload does **not** depend
// ! on serde so any tool can generate the plan.
//!
//! WARNING: **Use the `pclntab` address**: the Ghidra corpus index is shifted
//! **+0x1000000 (1 MiB)** higher (measured on 93% of
// ! functions). A plan built from Ghidra addresses targets 1 MiB off.

// / A single hook entry in the plan.
#[derive(Debug, Clone)]
pub struct Objetivo {
    // / Path or name of the module where the function lives.
    pub modulo: String,
    // / Function address in the ELF (without load bias).
    pub va_elf: u64,
    // / Short name (appears in NDJSON).
    pub id: String,
    /// Action taken on call (`observar`, `sustituir_url`, ...).
    pub tarea: String,
    // / Value to RETURN (hex) when overriding: replacement content for the
    // / function's return value.
    ///
    /// For a Go `string`, the return value spans **two** registers (pointer +
    // / length): the payload writes the bytes into process memory and
    // / updates x0 and x1 (AArch64) / rax and rdx (x86_64).
    pub valor: Option<Vec<u8>>,
}

// / Default location of the hook plan (on mobile).
pub const RUTA_PLAN_POR_DEFECTO: &str = "/data/local/tmp/megadaemon/hooks-plan.txt";

// / Environment variable that can override the plan path.
pub const ENV_PLAN: &str = "MEGADAEMON_HOOK_PLAN";

// / Plan path: from the environment if set, otherwise the default.
pub fn ruta() -> String {
    std::env::var(ENV_PLAN).unwrap_or_else(|_| RUTA_PLAN_POR_DEFECTO.to_string())
}

// / Reads the plan. Malformed lines are skipped (a partial plan is
// / better than no plan).
pub fn lee(ruta: &str) -> Vec<Objetivo> {
    let Ok(txt) = std::fs::read_to_string(ruta) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for linea in txt.lines() {
        let l = linea.trim_end_matches(['\r', '\n']);
        if l.trim().is_empty() || l.trim_start().starts_with('#') {
            continue;
        }
        let p: Vec<&str> = l.split('\t').collect();
        if p.len() < 4 {
            continue;
        }
        let va = u64::from_str_radix(p[1].trim().trim_start_matches("0x"), 16).unwrap_or(0);
        if va == 0 {
            continue;
        }
        // Optional fifth column: the substitution value, in HEX.
        let valor = p.get(4).map(|v| v.trim()).filter(|v| !v.is_empty()).map(|v| {
            let limpio: String = v.chars().filter(|c| c.is_ascii_hexdigit()).collect();
            let bytes = limpio.as_bytes().to_vec();
            let mut out = Vec::with_capacity(bytes.len() / 2);
            let mut i = 0;
            while i + 1 < bytes.len() {
                let h = std::str::from_utf8(&bytes[i..i + 2]).unwrap_or("00");
                out.push(u8::from_str_radix(h, 16).unwrap_or(0));
                i += 2;
            }
            out
        });
        out.push(Objetivo {
            modulo: p[0].trim().to_string(),
            va_elf: va,
            id: p[2].trim().to_string(),
            tarea: p[3].trim().to_string(),
            valor,
        });
    }
    out
}

# [cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_un_plan_de_una_linea_por_hook() {
        let txt = "# comentario\n\
                   /data/x/liblanguage_server.so\t0x66a2f78\tGenerateContent\tobservar\n\
                   \n\
                   liblanguage_server.so\t0x66a27f8\tStreamGenerate\tobservar\n";
        let dir = std::env::temp_dir().join("md_plan_test.txt");
        std::fs::write(&dir, txt).unwrap();
        let v = lee(dir.to_str().unwrap());
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].va_elf, 0x66a2f78);
        assert_eq!(v[0].id, "GenerateContent");
        assert_eq!(v[0].tarea, "observar");
        assert_eq!(v[1].modulo, "liblanguage_server.so");
        let _ = std::fs::remove_file(&dir);
    }

    #[test]
    fn ignora_lineas_mal_formadas() {
        let dir = std::env::temp_dir().join("md_plan_bad.txt");
        std::fs::write(&dir, "basura\nsin-tab\nmod\tzzz\tid\tobs\n").unwrap();
        assert!(lee(dir.to_str().unwrap()).is_empty());
        let _ = std::fs::remove_file(&dir);
    }
}
