//! **Plan de hooks por dirección**: las funciones Go del `.so` de
//! Antigravity (el language server).
//!
// ! WHY A PLAN AND NOT SYMBOLS
//! ------------------------------
//! El `.so` es un binario **Go 1.28 stripped**: sus símbolos dinámicos son
//! 558 (sólo del runtime) ⇒ **no hay `dlsym` que valga** y los ganchos de
// ! libc do not fire (Go uses raw syscalls).  The only way to hook
// ! An internal function is to know **its address**, and that is given by the
//! `pclntab` (lo resuelve `go-retool`, ya en MegaDaemon).
//!
// ! PLAN FORMAT (plain text, one line per hook, tabulated)
//! ----------------------------------------------------------
//! ```text
//! RUTA_DEL_MODULO<TAB>VA_ELF_HEX<TAB>ID<TAB>TAREA
//! ```
//!
//! * `RUTA_DEL_MODULO`: ruta del fichero del módulo (o su nombre) tal como
//!   se cargó en el proceso (p. ej. `liblanguage_server.so`).
//! * `VA_ELF_HEX`: dirección virtual de la función **en el ELF** (sin el
// !   load bias).  The payload adds the base of the module in runtime.
//! * `ID`: nombre corto del hook (para el NDJSON).
//! * `TAREA`: `observar` (loguear) o `sustituir_url` (cambiar el retorno).
//!
// ! The plain text (and not JSON) is on purpose: the payload does **not** depend on
// ! serde and thus the plan can be generated with any tool.
//!
//! ⚠️ **La dirección buena es la del `pclntab`**: el índice de Ghidra del
//! corpus está **+0x1000000 (1 MiB)** por encima (medido, 93 % de las
// ! functions).  A plan made with Ghidra addresses targets 1 MiB
// ! mistaken.

// / A hook of the plan.
#[derive(Debug, Clone)]
pub struct Objetivo {
    // / Path or name of the module where the function lives.
    pub modulo: String,
    // / Address of the function in the ELF (without bias).
    pub va_elf: u64,
    // / Short name (appears in NDJSON).
    pub id: String,
    /// Qué se hace con la llamada (`observar`, `sustituir_url`, ...).
    pub tarea: String,
    // / Value to RETURN (in hexadecimal) when the task replaces: is the
    // /content with which the function returns is replaced.
    ///
    /// Para una `string` de Go el retorno son **dos** registros (puntero +
    // / length): the payload writes the bytes to the process memory and
    // / changes x0 and x1 (AArch64) / rax and rdx (x86_64).
    pub valor: Option<Vec<u8>>,
}

// / Where to search for the default plan (on mobile).
pub const RUTA_PLAN_POR_DEFECTO: &str = "/data/local/tmp/megadaemon/hooks-plan.txt";

// /Environment variable that can override the plan path.
pub const ENV_PLAN: &str = "MEGADAEMON_HOOK_PLAN";

// / Plan route: the one in the environment if it exists, if not the default one.
pub fn ruta() -> String {
    std::env::var(ENV_PLAN).unwrap_or_else(|_| RUTA_PLAN_POR_DEFECTO.to_string())
}

// / Read the plan.  Malformed lines are ignored (a half-baked plan is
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

    # [test]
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

    # [test]
    fn ignora_lineas_mal_formadas() {
        let dir = std::env::temp_dir().join("md_plan_bad.txt");
        std::fs::write(&dir, "basura\nsin-tab\nmod\tzzz\tid\tobs\n").unwrap();
        assert!(lee(dir.to_str().unwrap()).is_empty());
        let _ = std::fs::remove_file(&dir);
    }
}
