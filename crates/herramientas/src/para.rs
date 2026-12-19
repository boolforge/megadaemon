// ! The REPORT for the other agent: the complete log + the parsed
// ! credentials + the diagnosis, in ONE file whose NAME carries the DATE and
// ! the TIME.
//!
// ! WHY A FILE AND NOT A SERVICE
//! -----------------------------
// ! MEASURED (2026-12-06): the credentials of the phone (the Google ones for
// ! Drive, the GitHub token for the channel) and the logs that explain what
// ! happened were spread over 74 files whose names changed with the hour
//! (`megadaemon-daemon-20261206-194018.log.txt`).  To get them back
// ! Somebody had to ask, again and again, always the same thing.
//!
// ! The answer is ONE file, ONE time, with the DATE in the name:
//!
//! ```text
//! diagconn4agent-20261206-205148-formateado.txt
//! ```
//!
//!   * the commander (`md-diagconn4agent`) writes it at the end of the
// !     restoration, in the state dir and in the sdcard (to pull it without
//!     root);
// !   * the binary stays INSTALLED in the prefix: it is regenerated when it
//!     is needed without asking anybody;
// !   * the content is the COMPLETE LOG (every text file), the PARSED
// !     CREDENTIALS (with their shape, file and line) and the KEYS of the
//!     credential files.
//!
// ! THE POLICY OF THE SHAPES IS A SINGLE ONE
//! -----------------------------------------
// ! The shapes of a credential are the ones of the gate of the secrets
//! (`crates/gates/src/secretos.rs`): the same prefixes, the same minimum
// ! length of the tail and the same frontier rule.  If the report and the
// ! gate had different policies, one of them would let through what the
//! other forbids.

use megadaemon_gates::json_lite::{self, Valor};
use megadaemon_gates::secretos::escanear_con_valores;
use crate::sha::sha256_file;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

// / The prefix of the name of the report.
pub const PREFIJO: &str = "diagconn4agent";

// / The suffix of the name of the report.
pub const SUFIJO: &str = "-formateado.txt";

// / The copy that can be pulled WITHOUT root (the sdcard of the user).
pub const COPIA_POR_DEFECTO: &str = "/sdcard/megadaemon";

// / The cap of the content of ONE file (the log of the daemon is 8 MB).
pub const MAX_POR_DEFECTO: u64 = 4 * 1024 * 1024;

// /One file of the inventory.
pub struct Entrada {
    // / The path relative to the root that was scanned.
    pub rel: String,
    // / The absolute path.
    pub ruta: PathBuf,
    // /The size in bytes.
    pub bytes: u64,
    // / The SHA-256 (empty if it could not be read).
    pub sha: String,
    // / Whether the file is text (and therefore can go into the report).
    pub texto: bool,
}

// /One credential found.
pub struct Credencial {
    // / The shape of the credential.
    pub forma: String,
    // /The file where it is.
    pub fichero: String,
    // / The line (1 = the first).
    pub linea: usize,
    // / The value.
    pub valor: String,
}

// / The date in UTC (without a dependency: the epoch seconds of the clock).
pub fn ahora_utc() -> String {
    let (a, m, d, h, mi, s) = fecha_hora();
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        a, m, d, h, mi, s
    )
}

// / The time in UTC (the shape of `date -u +%H:%M:%S`).
pub fn hora_utc() -> String {
    let (_, _, _, h, mi, s) = fecha_hora();
    format!("{h:02}:{mi:02}:{s:02}")
}

// / The stamp of the name of the file: YYYYMMDD-HHMMSS (UTC).
pub fn sello() -> String {
    let (a, m, d, h, mi, s) = fecha_hora();
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", a, m, d, h, mi, s)
}

// / The name of the report with the date and the time in it.
pub fn nombre_fichero() -> String {
    format!("{}-{}{}", PREFIJO, sello(), SUFIJO)
}

// / The civil date and time (the algorithm of Howard Hinnant: it does not
// /need a calendar library).
fn fecha_hora() -> (i64, u32, u32, u32, u32, u32) {
    let seg = match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(_) => 0,
    };
    let dias = seg.div_euclid(86_400);
    let dentro = seg.rem_euclid(86_400);
    let h = (dentro / 3600) as u32;
    let mi = ((dentro % 3600) / 60) as u32;
    let s = (dentro % 60) as u32;
    let z = dias + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let a = if m <= 2 { y + 1 } else { y };
    (a, m, d, h, mi, s)
}

// / Walks the directory and builds the inventory (sorted, deterministic).
pub fn inventariar(raiz: &Path) -> Vec<Entrada> {
    let mut out: Vec<Entrada> = Vec::new();
    let mut pendientes: Vec<PathBuf> = vec![raiz.to_path_buf()];
    while let Some(dir_actual) = pendientes.pop() {
        let Ok(lectura) = fs::read_dir(&dir_actual) else {
            continue;
        };
        let mut hijos: Vec<PathBuf> = lectura.filter_map(|e| e.ok().map(|e| e.path())).collect();
        hijos.sort();
        for hijo in hijos {
            let Ok(meta) = fs::symlink_metadata(&hijo) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                pendientes.push(hijo);
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            let rel = hijo
                .strip_prefix(raiz)
                .unwrap_or(&hijo)
                .to_string_lossy()
                .to_string();
            let bytes = meta.len();
            let sha = sha256_file(&hijo.to_string_lossy()).unwrap_or_default();
            let texto = es_texto(&hijo);
            out.push(Entrada {
                rel,
                ruta: hijo,
                bytes,
                sha,
                texto,
            });
        }
    }
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    out
}

// / Is the file text? (the same rule as the gate of the secrets: no NUL in
// / the head and it decodes as UTF-8).
pub fn es_texto(ruta: &Path) -> bool {
    let Ok(mut f) = File::open(ruta) else {
        return false;
    };
    let mut cabeza = [0u8; 8];
    let leidos = match f.read(&mut cabeza) {
        Ok(n) => n,
        Err(_) => return false,
    };
    if cabeza[..leidos].contains(&0u8) {
        return false;
    }
    let Ok(datos) = fs::read(ruta) else {
        return false;
    };
    String::from_utf8(datos).is_ok()
}

// / Looks for the credentials in every text file (the shapes of the gate).
pub fn buscar_credenciales(entradas: &[Entrada]) -> Vec<Credencial> {
    let mut out: Vec<Credencial> = Vec::new();
    for entrada in entradas {
        if !entrada.texto {
            continue;
        }
        let Ok(datos) = fs::read(&entrada.ruta) else {
            continue;
        };
        let texto = String::from_utf8_lossy(&datos).to_string();
        for hit in escanear_con_valores(&texto) {
            out.push(Credencial {
                forma: hit.forma.to_string(),
                fichero: entrada.rel.clone(),
                linea: hit.linea,
                valor: hit.valor,
            });
        }
    }
    out
}

// / The keys of the files of credentials (the ADC of Google, the credentials
// / of Drive): a 'client_id' is not a shape of credential but it is PART of
// / the credential, so it is listed too.
pub fn claves_de_credenciales(entradas: &[Entrada]) -> Vec<(String, String, String)> {
    let mut out: Vec<(String, String, String)> = Vec::new();
    for entrada in entradas {
        if !entrada.texto {
            continue;
        }
        let nombre = entrada.rel.to_lowercase();
        let es_credencial = nombre.contains("credential")
            || nombre.contains("credencial")
            || nombre.contains("token")
            || nombre.contains("secret")
            || nombre.contains("adc")
            || nombre.contains("account");
        if !es_credencial {
            continue;
        }
        let Ok(datos) = fs::read(&entrada.ruta) else {
            continue;
        };
        let texto = String::from_utf8_lossy(&datos).to_string();
        let Ok(Valor::Obj(mapa)) = json_lite::parse(&texto) else {
            continue;
        };
        for (clave, valor) in mapa {
            let texto_valor = match valor {
                Valor::Texto(t) => t,
                otro => format!("{:?}", otro),
            };
            out.push((entrada.rel.clone(), clave, texto_valor));
        }
    }
    out
}

// / Writes the report in the destination and in the copy of the sdcard.
///
// / Returns the path of the report that was written.
pub fn escribir(
    raiz: &Path,
    destino: &Path,
    copia: Option<&Path>,
    extras: &[(String, String)],
    con_contenido: bool,
    max_bytes: u64,
) -> std::io::Result<(PathBuf, usize, usize)> {
    let entradas = inventariar(raiz);
    let credenciales = buscar_credenciales(&entradas);
    let claves = claves_de_credenciales(&entradas);
    let cuerpo = informe(
        raiz,
        &entradas,
        &credenciales,
        &claves,
        extras,
        con_contenido,
        max_bytes,
    );
    if let Some(parent) = destino.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(destino, cuerpo.as_bytes())?;
    if let Some(copia) = copia {
        if copia != destino {
            if let Some(parent) = copia.parent() {
                let _ = fs::create_dir_all(parent);
            }
            // No sdcard (or no permission) is NOT an error: the report is
            // already in the state dir.
            let _ = fs::write(copia, cuerpo.as_bytes());
        }
    }
    Ok((destino.to_path_buf(), entradas.len(), credenciales.len()))
}

// / The report.
pub fn informe(
    raiz: &Path,
    entradas: &[Entrada],
    credenciales: &[Credencial],
    claves: &[(String, String, String)],
    extras: &[(String, String)],
    con_contenido: bool,
    max_bytes: u64,
) -> String {
    let mut s = String::with_capacity(64 * 1024);
    s.push_str("================================================================================\n");
    s.push_str("DIAGCONN PARA EL AGENTE -- MegaDaemon\n");
    s.push_str(&format!(
        "GENERADO: {} (UTC) · RAIZ: {}\n",
        ahora_utc(),
        raiz.display()
    ));
    s.push_str("================================================================================\n");
    s.push_str("AVISO: este fichero contiene credenciales EN CLARO.  Vive en el movil (state dir\n");
    s.push_str("y sdcard) y por eso NO se sube a ningun sitio publico.  Tratalo como una llave:\n");
    s.push_str("si se filtra, la credencial se rota.\n");
    s.push_str("================================================================================\n\n");

    // --- 1. the inventory ------------------------------------------------------------------
    s.push_str("## 1. INVENTARIO\n\n");
    s.push_str("| fichero | bytes | sha256 |\n|---|---:|---|\n");
    for e in entradas {
        s.push_str(&format!(
            "| {} | {} | {} |\n",
            e.rel.replace('|', "\\|"),
            e.bytes,
            if e.sha.is_empty() {
                "-".to_string()
            } else {
                e.sha.clone()
            }
        ));
    }
    let total: u64 = entradas.iter().map(|e| e.bytes).sum();
    s.push_str(&format!(
        "\n{} file(s) · {} B en total\n\n",
        entradas.len(),
        total
    ));

    // --- 2. the credentials -------------------------------------------------
    s.push_str("## 2. CREDENCIALES PARSEADAS\n\n");
    s.push_str("Las formas son las del gate de los secretos (crates/gates/src/secretos.rs):\n");
    s.push_str("una sola politica para el gate y para este informe.\n\n");
    if credenciales.is_empty() {
        s.push_str("(ninguna con esa forma)\n\n");
    } else {
        s.push_str("| # | forma | fichero | linea | valor |\n|---:|---|---|---:|---|\n");
        for (i, c) in credenciales.iter().enumerate() {
            s.push_str(&format!(
                "| {} | {} | {} | {} | {} |\n",
                i + 1,
                c.forma,
                c.fichero.replace('|', "\\|"),
                c.linea,
                c.valor.replace('|', "\\|")
            ));
        }
        s.push('\n');
    }

    // --- 3. the keys of the credential files --------------------------------
    s.push_str("## 3. CLAVES DE LOS FICHEROS DE CREDENCIALES\n\n");
    if claves.is_empty() {
        s.push_str("(no hay ficheros de credenciales)\n\n");
    } else {
        s.push_str("| fichero | clave | valor |\n|---|---|---|\n");
        for (f, k, v) in claves {
            s.push_str(&format!(
                "| {} | {} | {} |\n",
                f.replace('|', "\\|"),
                k,
                v.replace('|', "\\|")
            ));
        }
        s.push('\n');
    }

    // --- 4. the diagnosis (the extra sections) ---------------------------
    if !extras.is_empty() {
        s.push_str("## 4. DIAGNOSTICO\n");
        for (titulo, cuerpo) in extras {
            s.push_str(&format!("\n### {}\n\n~~~\n{}\n~~~\n", titulo, cuerpo.trim_end()));
        }
    }

    // --- 5. the complete log ------------------------------------------------
    if con_contenido {
        s.push_str("\n## 5. LOG COMPLETO\n\n");
        for e in entradas {
            if !e.texto {
                continue;
            }
            let Ok(datos) = fs::read(&e.ruta) else {
                continue;
            };
            let recortado = datos.len() as u64 > max_bytes;
            let trozo = if recortado {
                &datos[..max_bytes as usize]
            } else {
                &datos[..]
            };
            s.push_str(&format!(
                "\n### {} ({} B{})\n\n~~~\n",
                e.rel,
                e.bytes,
                if recortado {
                    format!(", RECORTADO a {} B", max_bytes)
                } else {
                    String::new()
                }
            ));
            s.push_str(&String::from_utf8_lossy(trozo));
            if !trozo.ends_with(b"\n") {
                s.push('\n');
            }
            s.push_str("~~~\n");
        }
    }
    s
}
