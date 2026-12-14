//! The inventory of the `state/` and `reference/` trees.
//!
// ! WHY THIS EXISTS
//! ---------------
//! MEASURED (2026-12-01): the `state/` folder of the repo is the RUNTIME
// ! OUTPUT of the daemon committed to git: the board, the journals, the
// ! grammars, the instance registry and the agent registry are all written
// ! by the daemon (or by the swarm tools) while it runs, and they end up in
// ! the history.  That is three problems at once:
//!
// ! * the repo grows with data that changes on every run;
// ! * two agents that run the daemon produce MERGE CONFLICTS on a binary
//!   file (`board.sqlite`) that nobody can resolve by hand;
// ! * the instance registry names where the credentials live, and a
// !   credential that lands here is a credential in the history FOREVER.
//!
//! And `reference/` is the conformance material (the SEERE engine of the
//! analyst and the Go `lsauth` contract): it has to keep saying what the
// ! Rust implementation has to satisfy, or it rots silently.
//!
// ! So this module INVENTORIES both trees (what is there, who writes it,
// ! whether it is volatile, whether it has a schema version) and CHECKS the
// ! invariants that keep them honest.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

// / The kind of a file of the tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clase {
    // / Written by the daemon or the swarm while it runs.
    Runtime,
    /// A fixed asset (a grammar, a prompt).
    Activo,
    // / The registry of the agents of the swarm.
    Registro,
    // / The corpus published by the swarm (the RE findings).
    Corpus,
    // / The contract (the JSON that the Rust implementation must satisfy).
    Contrato,
    // / The reference implementation (the Python engine, the Go package).
    Referencia,
    // / A fixture of the regression.
    Fixture,
    /// A document.
    Documento,
}

impl Clase {
    pub fn etiqueta(&self) -> &'static str {
        match self {
            Clase::Runtime => "runtime",
            Clase::Activo => "activo",
            Clase::Registro => "registro",
            Clase::Corpus => "corpus",
            Clase::Contrato => "contrato",
            Clase::Referencia => "referencia",
            Clase::Fixture => "fixture",
            Clase::Documento => "documento",
        }
    }

    // / Does the daemon (or the swarm) write this file while it runs?
    pub fn es_volatil(&self) -> bool {
        matches!(self, Clase::Runtime | Clase::Registro)
    }
}

// / The files that the daemon writes at runtime, with the reason.
///
/// MEASURED (2026-12-01): `rust-core/src/seere_v11.rs` writes the grammars
/// and the prompts INTO the state dir (`fs::write("{STATE_DIR}/seere.gbnf",
/// ...)`) ⇒ the copies in the repo are output, not source.
const RUNTIME: &[(&str, &str)] = &[
    ("state/board.sqlite", "el tablero de tareas (SQLite)"),
    ("state/mesh_journal.ndjson", "el journal del bus"),
    ("state/mesh_board.json", "el tablon del enjambre"),
    ("state/devlog.json", "el log de desarrollo del daemon"),
    ("state/delegated_tasks.json", "las tareas delegadas"),
    ("state/channel.json", "el canal de control"),
    ("state/drive_handoff.json", "el traspaso de Drive"),
    ("state/drive_handoff_2026-11-24.json", "un traspaso de Drive viejo"),
    ("state/instance.json", "el registro de la instancia (donde vive la credencial)"),
    ("state/roadmap.json", "la hoja de ruta del enjambre"),
    ("state/backup_target.json", "el destino de la copia de seguridad"),
    ("state/seere.gbnf", "la gramatica ACT: la escribe seere_v11.rs en cada arranque"),
    ("state/seere_bin.gbnf", "la gramatica BIN: idem"),
    ("state/seere_final.gbnf", "la gramatica final: idem"),
    ("state/seere_prompt_en.txt", "el prompt en ingles: idem"),
    ("state/seere_prompt_es.txt", "el prompt en espanol: idem"),
];

// / The registry of the agents (written by the swarm tools).
const REGISTRO: &[&str] = &[
    "state/agents/agent-general.json",
    "state/agents/antigravity-general.json",
    "state/agents/cloud-sandbox.json",
    "state/agents/inventory-agent.json",
    "state/agents/phone-inventory.json",
];

// / The corpus published by the swarm.
const CORPUS: &[&str] = &["state/sync/re_cloud-sandbox.ndjson", "state/sync/re_inventory-agent.ndjson"];

// / The class of a path.
pub fn clase(ruta_rel: &str) -> Clase {
    if RUNTIME.iter().any(|(p, _)| *p == ruta_rel) {
        return Clase::Runtime;
    }
    if REGISTRO.contains(&ruta_rel) {
        return Clase::Registro;
    }
    if CORPUS.contains(&ruta_rel) {
        return Clase::Corpus;
    }
    if ruta_rel.starts_with("reference/") {
        if ruta_rel.ends_with(".json") && ruta_rel.contains("contract") {
            return Clase::Contrato;
        }
        if ruta_rel.contains("regression") {
            return Clase::Fixture;
        }
        if ruta_rel.ends_with(".go") {
            return Clase::Referencia;
        }
        if ruta_rel.ends_with(".py") {
            return Clase::Referencia;
        }
        if ruta_rel.ends_with(".md") {
            return Clase::Documento;
        }
    }
    if ruta_rel.ends_with(".md") {
        return Clase::Documento;
    }
    Clase::Activo
}

// / One line of the inventory.
pub struct Entrada {
    pub ruta: String,
    pub clase: Clase,
    pub bytes: u64,
    pub lineas: usize,
    pub version: Option<String>,
}

// / Walks a tree and inventories it.
pub fn inventariar(raiz: &Path, subdir: &str) -> Vec<Entrada> {
    let mut out = Vec::new();
    let dir = raiz.join(subdir);
    let Ok(entradas) = fs::read_dir(&dir) else {
        return out;
    };
    let mut pila: Vec<PathBuf> = entradas.flatten().map(|e| e.path()).collect();
    while let Some(p) = pila.pop() {
        if p.is_dir() {
            if let Ok(sub) = fs::read_dir(&p) {
                for e in sub.flatten() {
                    pila.push(e.path());
                }
            }
            continue;
        }
        let Ok(meta) = fs::metadata(&p) else {
            continue;
        };
        let ruta_rel = p
            .strip_prefix(raiz)
            .unwrap_or(&p)
            .to_string_lossy()
            .to_string();
        let clase = clase(&ruta_rel);
        let texto = fs::read_to_string(&p).unwrap_or_default();
        let lineas = texto.lines().count();
        let version = version_de(&texto);
        out.push(Entrada {
            ruta: ruta_rel,
            clase,
            bytes: meta.len(),
            lineas,
            version,
        });
    }
    out.sort_by(|a, b| a.ruta.cmp(&b.ruta));
    out
}

/// The version of a JSON document (`"version"` or `"schema"`).
pub fn version_de(texto: &str) -> Option<String> {
    for clave in ["\"version\"", "\"schema\"", "\"schema_version\""] {
        if let Some(i) = texto.find(clave) {
            let resto = &texto[i + clave.len()..];
            let resto = resto.trim_start();
            let resto = resto.strip_prefix(':')?;
            let resto = resto.trim_start();
            if let Some(num) = resto
                .strip_prefix('"')
                .and_then(|s| s.split('"').next())
            {
                return Some(num.to_string());
            }
            if let Some(num) = resto
                .split(|c: char| !c.is_ascii_digit())
                .find(|s| !s.is_empty())
            {
                return Some(num.to_string());
            }
        }
    }
    None
}

// / A finding of the inventory.
pub struct Hallazgo {
    pub ruta: String,
    pub clase: &'static str,
    pub detalle: String,
    pub grave: bool,
}

// / The secrets that must NEVER be in the tree.
///
// / The rule is not "the word appears": a registry that says WHERE the
/// credential lives (`api_key_file`) is fine; a file that CONTAINS the
// /credential is not.
pub fn buscar_secretos(texto: &str) -> Vec<String> {
    let mut out = Vec::new();
    for clave in [
        "api_key",
        "apikey",
        "token",
        "secret",
        "password",
        "passwd",
        "credential",
        "private_key",
    ] {
        let mut desde = 0usize;
        while let Some(i) = texto[desde..].find(clave) {
            let i = desde + i;
            desde = i + clave.len();
            let resto = &texto[i + clave.len()..];
            let mut resto = resto.trim_start();
            // The key of a JSON is quoted: `"api_key": "value"` => after the
            // NAME comes the closing quote and THEN the colon.
            if let Some(r) = resto.strip_prefix('"') {
                resto = r.trim_start();
            } else if let Some(r) = resto.strip_prefix('\'') {
                resto = r.trim_start();
            }
            let Some(resto) = resto.strip_prefix(':') else {
                continue;
            };
            let resto = resto.trim_start();
            let valor = if let Some(r) = resto.strip_prefix('"') {
                r.split('"').next().unwrap_or("")
            } else if let Some(r) = resto.strip_prefix('\'') {
                r.split('\'').next().unwrap_or("")
            } else {
                ""
            };
            if valor.is_empty() || valor.len() < 16 {
                continue;
            }
            // A path is not a secret.
            if valor.starts_with('/') || valor.starts_with('.') || valor.contains('/') {
                continue;
            }
            // An alias is not a secret.
            if valor.ends_with("-local") || valor.ends_with("_local") || valor.starts_with("alias:") {
                continue;
            }
            out.push(format!("{} = {:?}", clave, valor));
        }
    }
    out
}

// / The checks of the tree.
///
/// * `tracked`: the files that git tracks (the ones that go to the history).
/// * `ignorado`: the paths that `.gitignore` already covers.
pub fn comprobar(
    raiz: &Path,
    entradas: &[Entrada],
    tracked: &BTreeMap<String, bool>,
    ignorado: &[String],
) -> Vec<Hallazgo> {
    let mut out = Vec::new();
    for e in entradas {
        let es_tracked = tracked.get(&e.ruta).copied().unwrap_or(false);
        // 1) A credential in the tree is a credential in the history forever.
        let ruta_abs = raiz.join(&e.ruta);
        if let Ok(texto) = fs::read_to_string(&ruta_abs) {
            for secreto in buscar_secretos(&texto) {
                out.push(Hallazgo {
                    ruta: e.ruta.clone(),
                    clase: "secreto",
                    detalle: format!("parece una credencial en el arbol: {}", secreto),
                    grave: true,
                });
            }
        }
        // 2) A volatile file that git tracks will conflict on every merge.
        if e.clase.es_volatil() && es_tracked {
            let cubierto = ignorado
                .iter()
                .any(|p| e.ruta.starts_with(p.trim_end_matches('*')));
            if !cubierto {
                out.push(Hallazgo {
                    ruta: e.ruta.clone(),
                    clase: "volatil",
                    detalle:
                        "es salida del daemon y lo lleva git: se regenera solo, pero cada ejecucion deja un diff (y un conflicto de merge)"
                            .to_string(),
                    grave: false,
                });
            }
        }
        // 3) A JSON without a version cannot be migrated when it changes.
        if e.ruta.ends_with(".json") && e.version.is_none() && e.clase != Clase::Corpus {
            out.push(Hallazgo {
                ruta: e.ruta.clone(),
                clase: "sin-version",
                detalle:
                    "el JSON no dice que version tiene: sin eso, un cambio de formato es una rotura, no una migracion"
                        .to_string(),
                grave: false,
            });
        }
    }
    out
}

/// Reads the `.gitignore` of the repository.
pub fn leer_gitignore(raiz: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(texto) = fs::read_to_string(raiz.join(".gitignore")) else {
        return out;
    };
    for linea in texto.lines() {
        let l = linea.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        out.push(l.to_string());
    }
    out
}

/// The files that git tracks (`git ls-files`).
pub fn ficheros_tracked(raiz: &Path) -> BTreeMap<String, bool> {
    let mut out = BTreeMap::new();
    let salida = std::process::Command::new("git")
        .arg("-C")
        .arg(raiz)
        .args(["ls-files", "-z"])
        .output();
    let Ok(salida) = salida else {
        return out;
    };
    let texto = String::from_utf8_lossy(&salida.stdout).to_string();
    for ruta in texto.split('\0') {
        if !ruta.is_empty() {
            out.insert(ruta.to_string(), true);
        }
    }
    out
}

# [cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_clase_de_un_fichero_no_se_inventa() {
        assert_eq!(clase("state/board.sqlite"), Clase::Runtime);
        assert_eq!(clase("state/agents/agent-general.json"), Clase::Registro);
        assert_eq!(clase("state/sync/re_inventory-agent.ndjson"), Clase::Corpus);
        assert_eq!(clase("reference/ls_auth_contract.json"), Clase::Contrato);
        assert_eq!(clase("reference/go/lsauth/decision.go"), Clase::Referencia);
    }

    #[test]
    fn la_version_se_lee_del_json() {
        assert_eq!(version_de(r#"{"version": 3, "a": 1}"#).as_deref(), Some("3"));
        assert_eq!(version_de(r#"{"schema": "2"}"#).as_deref(), Some("2"));
        assert_eq!(version_de(r#"{"a": 1}"#), None);
    }

    #[test]
    fn un_secreto_se_distingue_de_una_ruta() {
        let txt = concat!(r#"{"api_key_file": "/data/secret/env", "api_key": "AKIA"#, "1234567890ABCDEF\"}");
        let s = buscar_secretos(txt);
        assert_eq!(s.len(), 1);
        assert!(s[0].contains("api_key ="));
        // A path is not a secret.
        let solo_ruta = r#"{"api_key_file": "/data/secret/env"}"#;
        assert!(buscar_secretos(solo_ruta).is_empty());
    }
}
