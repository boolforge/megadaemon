// ! The gate of the SECRETS: no credential-shaped literal in the versioned tree.
//!
//! MEASURED (2026-12-06): `tools/drive_ls.py` carried FOUR Google API keys
//! written by hand, in a PUBLIC repository, since 2025-11-21 (commit 235c399).
// ! The repository documented it as H-2/P0 and the forensic audit as P0.1, and
// ! nobody removed them: a gate that only warns is not a gate.
//!
// ! What this gate looks for (the SHAPE of a credential, with a minimum
// ! length, so that the code of the redaction module is not accused of
// ! carrying one):
//!
//!   * Google API key (`AIza` + 30)
//!   * Google OAuth client secret (`GOCSPX-` + 20)
//!   * Google OAuth refresh token (`1//` + 40)
//!   * Google access token (`ya29.` + 20)
//!   * GitHub token (`ghp_`, `gho_`, `ghu_`, `ghs_`, `ghr_` + 30)
//!   * GitHub fine-grained token (`github_pat_` + 40)
//!   * AWS access key id (`AKIA` + 16)
//!   * Slack token (`xoxb-`, `xoxp-`, `xapp-` + 20)
//!   * OpenAI/Anthropic key (`sk-` + 32)
//!   * Private key block (`BEGIN ... PRIVATE KEY`)
//!
//! The ALLOWLIST (`tools/secretos-allowlist.txt`) has one line per file with
//! fixtures: `path|motivo|esperado`.  The number of hits of that file has to
// ! be EXACTLY the expected one: a new secret in an allowlisted file changes
// ! the number and the gate goes red (the hole of an allowlist by path only).
//!
// ! Exit code: 0 if there is no credential, 1 if there is one, 2 on a bad use.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

// / A shape of credential: the prefix and the minimum length of the tail.
pub struct Patron {
    // / The name of the shape (in the report).
    pub nombre: &'static str,
    // /The prefix of the credential.
    pub prefijo: &'static str,
    // / The minimum length of the tail (the characters after the prefix).
    pub min_cola: usize,
}

// The markers of the private keys are built at COMPILE TIME: the source of
// this gate must not contain them (the gate would accuse ITSELF, the same
// trap the gate of the property fell into with its marker).
const PEM_SIMPLE: &str = concat!("BEGIN ", "PRIVATE KEY");
const PEM_RSA: &str = concat!("BEGIN ", "RSA PRIVATE KEY");
const PEM_EC: &str = concat!("BEGIN ", "EC PRIVATE KEY");
const PEM_OPENSSH: &str = concat!("BEGIN ", "OPENSSH PRIVATE KEY");
const PEM_PGP: &str = concat!("BEGIN ", "PGP PRIVATE KEY");

// / The shapes of a credential that the gate looks for.
pub const PATRONES: &[Patron] = &[
    Patron {
        nombre: "Google API key",
        prefijo: "AIza",
        min_cola: 30,
    },
    Patron {
        nombre: "Google OAuth client secret",
        prefijo: "GOCSPX-",
        min_cola: 20,
    },
    Patron {
        nombre: "Google OAuth refresh token",
        prefijo: "1//",
        min_cola: 40,
    },
    Patron {
        nombre: "Google access token",
        prefijo: "ya29.",
        min_cola: 20,
    },
    Patron {
        nombre: "GitHub token",
        prefijo: "ghp_",
        min_cola: 30,
    },
    Patron {
        nombre: "GitHub token",
        prefijo: "gho_",
        min_cola: 30,
    },
    Patron {
        nombre: "GitHub token",
        prefijo: "ghu_",
        min_cola: 30,
    },
    Patron {
        nombre: "GitHub token",
        prefijo: "ghs_",
        min_cola: 30,
    },
    Patron {
        nombre: "GitHub token",
        prefijo: "ghr_",
        min_cola: 30,
    },
    Patron {
        nombre: "GitHub fine-grained token",
        prefijo: "github_pat_",
        min_cola: 40,
    },
    Patron {
        nombre: "AWS access key id",
        prefijo: "AKIA",
        min_cola: 16,
    },
    Patron {
        nombre: "Slack token",
        prefijo: "xoxb-",
        min_cola: 20,
    },
    Patron {
        nombre: "Slack token",
        prefijo: "xoxp-",
        min_cola: 20,
    },
    Patron {
        nombre: "Slack token",
        prefijo: "xapp-",
        min_cola: 20,
    },
    Patron {
        nombre: "OpenAI/Anthropic key",
        prefijo: "sk-",
        min_cola: 32,
    },
    Patron {
        nombre: "Private key block",
        prefijo: PEM_SIMPLE,
        min_cola: 0,
    },
    Patron {
        nombre: "Private key block",
        prefijo: PEM_RSA,
        min_cola: 0,
    },
    Patron {
        nombre: "Private key block",
        prefijo: PEM_EC,
        min_cola: 0,
    },
    Patron {
        nombre: "Private key block",
        prefijo: PEM_OPENSSH,
        min_cola: 0,
    },
    Patron {
        nombre: "Private key block",
        prefijo: PEM_PGP,
        min_cola: 0,
    },
];

// / The files bigger than this are not read (the big ones are binaries).
const MAX_BYTES: u64 = 2 * 1024 * 1024;

// / Can this character be part of the tail of a credential?
fn es_cola(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

// / Does the credential start at the beginning of a word?
///
// / MEASURED (2026-12-06): without this, the routes of the APKs of the
// / inventory matched the shape of a Slack token ("com.legalitas.alexapp-ikR2")
/// => two false positives that stopped the CI of a repository with no secret.
fn es_frontera(c: char) -> bool {
    !(c.is_ascii_alphanumeric() || c == '_')
}

// / A hit of a credential WITH its value.
#[derive(Clone, Debug)]
pub struct Hit {
    // / The name of the shape (as it appears in the report).
    pub forma: &'static str,
    // / The value of the credential (the whole match, the prefix included).
    pub valor: String,
    // / The line of the hit (1 = the first line of the text).
    pub linea: usize,
}

// / The hits of one text WITH their values.
///
// / MEASURED (2026-12-06): the gate COUNTS the hits but it does not keep the
/// value, and the report of the device (`md-diagconn4agent`, the file that
// / the one-liner leaves on the phone) needs the value: it is the file that
// /hands the credentials over.  The politics of the shapes has to be ONE (the
// / same prefixes, the same minimum length of the tail and the same frontier
// / rule) or the report and the gate would disagree about what a credential
// / is.  This function is that single source: the gate counts with it and the
// /report prints with it.
pub fn escanear_con_valores(texto: &str) -> Vec<Hit> {
    let mut out: Vec<Hit> = Vec::new();
    for patron in PATRONES {
        let mut desde = 0usize;
        while let Some(i) = texto[desde..].find(patron.prefijo) {
            let ini = desde + i;
            let fin = ini + patron.prefijo.len();
            let cola = texto[fin..].chars().take_while(|c| es_cola(*c)).count();
            let previo = texto[..ini].chars().next_back().unwrap_or(' ');
            if cola >= patron.min_cola && es_frontera(previo) {
                let linea = texto[..ini].matches('\n').count() + 1;
                out.push(Hit {
                    forma: patron.nombre,
                    valor: texto[ini..fin + cola].to_string(),
                    linea,
                });
            }
            desde = fin;
        }
    }
    out
}

// / The hits of one text: (name of the shape, line).
fn cuenta(texto: &str) -> Vec<(&'static str, usize)> {
    escanear_con_valores(texto)
        .into_iter()
        .map(|h| (h.forma, h.linea))
        .collect()
}

// / Scans the files and returns the hits: (file, name of the shape, line).
pub fn escanear(raiz: &Path, rutas: &[PathBuf]) -> Vec<(String, &'static str, usize)> {
    let mut out: Vec<(String, &'static str, usize)> = Vec::new();
    for rel in rutas {
        let ruta = raiz.join(rel);
        let Ok(meta) = fs::metadata(&ruta) else {
            continue;
        };
        if meta.len() > MAX_BYTES {
            continue;
        }
        let Ok(datos) = fs::read(&ruta) else {
            continue;
        };
        let cabeza = &datos[..datos.len().min(8)];
        if cabeza.contains(&0u8) {
            continue;
        }
        let texto = String::from_utf8_lossy(&datos).to_string();
        for (nombre, linea) in cuenta(&texto) {
            out.push((rel.to_string_lossy().to_string(), nombre, linea));
        }
    }
    out
}

/// The allowlist: file -> (reason, expected number of hits).
pub fn allowlist(raiz: &Path) -> BTreeMap<String, (String, usize)> {
    let mut out: BTreeMap<String, (String, usize)> = BTreeMap::new();
    let ruta = raiz.join("tools").join("secretos-allowlist.txt");
    let Ok(texto) = fs::read_to_string(ruta) else {
        return out;
    };
    for linea in texto.lines() {
        let l = linea.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let partes: Vec<&str> = l.split('|').collect();
        if partes.len() < 3 {
            continue;
        }
        let esperado = partes[2].trim().parse::<usize>().unwrap_or(0);
        out.insert(
            partes[0].trim().to_string(),
            (partes[1].trim().to_string(), esperado),
        );
    }
    out
}

/// The versioned files (`git ls-files`: nothing of `git add -A`).
fn versionados(raiz: &Path) -> Vec<PathBuf> {
    let salida = Command::new("git")
        .args(["ls-files"])
        .current_dir(raiz)
        .output();
    let Ok(o) = salida else {
        return Vec::new();
    };
    if !o.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(PathBuf::from)
        .collect()
}

/// The gate: `md-gates secretos [dir]`.
pub fn cmd(args: &[String], raiz: &Path) -> ExitCode {
    let mut dir = raiz.to_path_buf();
    let mut i = 0usize;
    while i < args.len() {
        if args[i] == "--self-test" {
            return if self_test() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            };
        }
        dir = PathBuf::from(&args[i]);
        i += 1;
    }
    let rutas = versionados(&dir);
    if rutas.is_empty() {
        println!("::notice::no versioned files in {:?}", dir);
        return ExitCode::SUCCESS;
    }
    let permitidos = allowlist(&dir);
    let hits = escanear(&dir, &rutas);
    let mut por_fichero: BTreeMap<&str, usize> = BTreeMap::new();
    for (fichero, _, _) in &hits {
        *por_fichero.entry(fichero.as_str()).or_insert(0) += 1;
    }
    let mut fallos: Vec<String> = Vec::new();
    for (fichero, n) in &por_fichero {
        if !permitidos.contains_key(*fichero) {
            fallos.push(format!(
                "{}: {} credential-shaped literals and it is not in the allowlist",
                fichero, n
            ));
        }
    }
    for (fichero, (motivo, esperado)) in &permitidos {
        let real = por_fichero.get(fichero.as_str()).copied().unwrap_or(0);
        if real != *esperado {
            fallos.push(format!(
                "{}: {} hits (the allowlist expects {}: {})",
                fichero, real, esperado, motivo
            ));
        }
    }
    for f in &fallos {
        println!("::error file={}", f);
    }
    if !fallos.is_empty() {
        println!(
            "::error::the versioned tree carries {} credential-shaped literals",
            hits.len()
        );
        return ExitCode::from(1);
    }
    println!(
        "::notice::no credential-shaped literal in {} versioned files",
        rutas.len()
    );
    ExitCode::SUCCESS
}

// / The self-test: the gate sees a credential and says so.
pub fn self_test() -> bool {
    let dir = std::env::temp_dir().join(format!("md-secretos-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    let _ = fs::write(dir.join("limpio.txt"), "nothing to see here\n");
    // The credential is assembled at COMPILE TIME: this file must not carry
    // the literal (the gate would accuse itself).
    let _ = fs::write(
        dir.join("con-secreto.txt"),
        concat!("clave = AIza", "0000000000000000000000000000000000000000", "\n"),
    );
    // The same shape inside a word is NOT a credential (the route of an APK).
    let _ = fs::write(
        dir.join("falso.txt"),
        "ruta = com.legalitas.alexapp-ikR2aZotfDMfG2CX6_Qr1A==\n",
    );
    let rutas = vec![
        PathBuf::from("limpio.txt"),
        PathBuf::from("con-secreto.txt"),
        PathBuf::from("falso.txt"),
    ];
    let hits = escanear(&dir, &rutas);
    let con = hits
        .iter()
        .filter(|(f, _, _)| f == "con-secreto.txt")
        .count();
    let sin = hits.iter().filter(|(f, _, _)| f == "limpio.txt").count();
    let falso = hits.iter().filter(|(f, _, _)| f == "falso.txt").count();
    let _ = fs::remove_dir_all(&dir);
    con == 1 && sin == 0 && falso == 0
}