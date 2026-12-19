// ! The upload of a binary to the phone: the pieces, the commands and the
// ! comparison of the sizes.
//!
//! WHY HERE AND NOT IN THE BINARIES
//! ---------------------------------
//! The two scripts of the shell (`tools/subir_binario_movil.sh` and
//! `tools/completar_subida_movil.sh`) share the whole protocol, and the
//! native code of the daemon (`rust-core/src/pc/subir.rs`) already solved
//! it: this module is the SAME logic, without the daemon's dependencies.
//!
//! THE REAL CONSTRAINTS (MEASURED 2026-11-22 on the S21 Ultra)
//! -----------------------------------------------------------
//! * the phone has NO `curl` and NO `wget` (`toybox wget` -> rc=127);
//! * Linux caps every ARGUMENT at 128 KB (`MAX_ARG_STRLEN`) and the argv
//!   at 2 MB (`ARG_MAX`) => a 700 KB argument is NOT accepted;
//! * `printf %s a b c` CONCATENATES its arguments => ~1.4 MB of base64
//!   travel split in pieces of 90 KB;
//! * the body of the HTTP request has NO such limit => the JSON of the call
//!   travels in a FILE that `curl` reads with `--data-binary @file`.
//!
//! THE COMPARISON IS DONE INSIDE THE PHONE
//! ----------------------------------------
//! The `stdout` of `root_exec` comes truncated (~4 KB) => listing the 147
//! pieces from outside does not fit.  The expected sizes travel in the
//! command and the phone answers only with the WRONG ones.

use crate::base64;

/// The size of a piece (80 KiB => ~107 KB of base64 => it fits in 128 KB).
pub const TAM_TROZO: usize = 80 * 1024;

/// The directory of the upload in the phone (the one of the script).
pub const DIR_SUBIDA: &str = "/data/local/tmp/megadaemon/.up";

/// The file with the URL of the instance.
pub const SECRETS: &str = "/workspace/md-secrets";

/// The file with the API key of the phone.
pub const CLAVE_API: &str = "/workspace/.secrets/s21_api.key";

/// The URL of the instance (the one of `instance.env`).
///
/// The shell read it with `grep '^MEGADAEMON_URL=' | cut -d= -f2- | tr -d
/// "\"'"`): this is the same thing.
pub fn url_de_instancia() -> Result<String, String> {
    let ruta = format!("{SECRETS}/instance.env");
    let texto = std::fs::read_to_string(&ruta).map_err(|e| format!("{ruta}: {e}"))?;
    for linea in texto.lines() {
        let Some(valor) = linea.strip_prefix("MEGADAEMON_URL=") else {
            continue;
        };
        let limpio: String = valor.chars().filter(|c| *c != '"' && *c != '\'').collect();
        return Ok(limpio);
    }
    Err(format!("{ruta} no has MEGADAEMON_URL="))
}

/// The API key of the phone (the file is 0600 and never goes to the argv).
pub fn clave_api() -> Result<String, String> {
    let texto = std::fs::read_to_string(CLAVE_API).map_err(|e| format!("{CLAVE_API}: {e}"))?;
    Ok(texto.trim().to_string())
}

/// The name of a piece (`parte_000`, `parte_001`, ...).
pub fn nombre_trozo(indice: usize) -> String {
    format!("parte_{indice:03}")
}

/// The command that writes a piece in the phone.
///
/// The base64 goes RAW (without quotes): its alphabet is safe in the shell
/// and the command is ONE argument (`su -mm -c`).
pub fn comando_escribir_parte(dir: &str, indice: usize, datos: &[u8]) -> String {
    let b64 = base64::encode(datos);
    format!(
        "printf %s {b64} | base64 -d > {dir}/{}",
        nombre_trozo(indice)
    )
}

/// The command that CLEANS the directory of the upload.
pub fn comando_limpiar(dir: &str) -> String {
    format!("mkdir -p {dir} && rm -f {dir}/parte_*")
}

/// The command that COMPARES the sizes of the pieces INSIDE the phone.
///
/// The expected sizes travel in the command and the phone answers with the
/// wrong ones (`MAL <file> <actual> <expected>`) and with the total.
pub fn comando_comparar(dir: &str, tamanos: &[u64]) -> String {
    let lista = tamanos
        .iter()
        .map(|t| t.to_string())
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "cd {dir} && set -- {lista} && for f in $(ls parte_* 2>/dev/null | sort); do \
         s=$(stat -c %s \"$f\"); e=$1; shift; \
         [ \"$s\" = \"$e\" ] || echo \"MAL $f $s $e\"; done; \
         echo TOTALREMOTO $(ls parte_* 2>/dev/null | wc -l)"
    )
}

/// The command that ASSEMBLES the pieces (with the EXPLICIT list).
///
/// With a glob the pieces of a previous upload enter the assembly and the
/// result is LONGER than the original (the bug that the shell fixed).
pub fn comando_ensamblar(dir: &str, dest: &str, nombres: &[String]) -> String {
    let lista = nombres.join(" ");
    format!(
        "cd {dir} && cat {lista} > {dest}.new && chmod 755 {dest}.new && \
         sha256sum {dest}.new && stat -c %s {dest}.new"
    )
}

/// A piece with the wrong size in the phone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrozoMalo {
    /// The name of the file (in the phone).
    pub archivo: String,
    /// The size that the phone has.
    pub real: u64,
    /// The size that it should have.
    pub esperado: u64,
}

/// The pieces that the phone declared WRONG.
pub fn parsear_malos(stdout: &str) -> Vec<TrozoMalo> {
    let mut out = Vec::new();
    for linea in stdout.lines() {
        let Some(rest) = linea.trim().strip_prefix("MAL ") else {
            continue;
        };
        let p: Vec<&str> = rest.split_whitespace().collect();
        if p.len() < 3 {
            continue;
        }
        let (Ok(real), Ok(esperado)) = (p[1].parse::<u64>(), p[2].parse::<u64>()) else {
            continue;
        };
        out.push(TrozoMalo {
            archivo: p[0].to_string(),
            real,
            esperado,
        });
    }
    out
}

/// The number of pieces that the phone has.
pub fn parsear_total_remoto(stdout: &str) -> Option<usize> {
    for linea in stdout.lines() {
        if let Some(rest) = linea.trim().strip_prefix("TOTALREMOTO ") {
            return rest.trim().parse().ok();
        }
    }
    None
}

/// The pieces of a file (of `tam` bytes each).
pub fn trocear(datos: &[u8], tam: usize) -> Vec<&[u8]> {
    if tam == 0 {
        return vec![datos];
    }
    datos.chunks(tam).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_nombre_de_la_pieza() {
        assert_eq!(nombre_trozo(0), "parte_000");
        assert_eq!(nombre_trozo(147), "parte_147");
    }

    #[test]
    fn el_troceado_sigue_el_split() {
        let datos: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let trozos = trocear(&datos, TAM_TROZO);
        assert_eq!(trozos.len(), 3);
        assert_eq!(trozos[0].len(), TAM_TROZO);
        assert_eq!(trozos[2].len(), 200_000 - 2 * TAM_TROZO);
    }

    #[test]
    fn el_comando_de_la_pieza_no_parte_la_linea() {
        let cmd = comando_escribir_parte(DIR_SUBIDA, 3, b"hola");
        assert_eq!(
            cmd,
            "printf %s aG9sYQ== | base64 -d > /data/local/tmp/megadaemon/.up/parte_003"
        );
    }

    #[test]
    fn los_malos_se_leen() {
        let salida = "MAL parte_002 10 20\nTOTALREMOTO 5\n";
        let malos = parsear_malos(salida);
        assert_eq!(malos.len(), 1);
        assert_eq!(malos[0].archivo, "parte_002");
        assert_eq!(malos[0].real, 10);
        assert_eq!(malos[0].esperado, 20);
        assert_eq!(parsear_total_remoto(salida), Some(5));
    }
}
