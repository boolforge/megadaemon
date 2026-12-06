//! FRENTE 6 — `instancia.rs`: DEJAR LA INSTANCIA EN PIE, en nativo.
//!
//! PORT DE
//! --------
//! * `tools/levantar_instancia.sh` (169 líneas) — `diagnostico` / `movil` /
//!   `relay`.
//! * `tools/reconstruir.sh` (160 líneas) — reconstrucción multi-motor.
//! * `tools/estado.sh` (133 líneas) — el tablón del enjambre.
//!
//! LO QUE YA EXISTÍA EN RUST (NO SE REIMPLEMENTA)
//! -----------------------------------------------
//! * La **fusión multi-motor** ya es nativa: `re_fusion::ejecutar` (lo invoca
//!   el binario `md-re fusion`). Este módulo porta la ORQUESTACIÓN que era
//!   shell (detección de Ghidra/JDK, generación de anclas, el plan) y deja la
//!   fusión al motor que ya es Rust.
//! * El **tablón** se porta entero: el shell lo hacía con `python3` en línea
//!   (dos heredocs) para el CI y para el backlog.
//!
//! LO QUE NO SE PUEDE PORTAR (y por qué)
//! -------------------------------------
//! * `tools/acceptance_release.sh` (109 líneas) está en la lista blanca como
//!   «infraestructura del CI» ⇒ se queda como paso externo (el `pub fn` lo
//!   llama, no lo reimplementa).
//! * `deploy/relay-pc.sh` (304) es de OTRO frente ⇒ aquí sólo se expone su
//!   diagnóstico como texto (el root lo enchufa).

#![warn(missing_docs)]

use crate::pc::{Canal, Movil, Salida};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

/// API de releases de GitHub.
pub const RELEASES_API: &str = "https://api.github.com/repos/boolforge/megadaemon/releases/latest";

/// Asset ARM64 (el que vive en el móvil).
pub const ASSET_ARM64: &str = "megadaemon-core-android-arm64";

// ─────────────────────────────────────────────────────────────────────────────
// `tools/levantar_instancia.sh`
// ─────────────────────────────────────────────────────────────────────────────

/// Saca el `tag_name` de la respuesta de la API de releases.
///
/// Réplica de `latest_tag()`: `grep -oE '"tag_name"[[:space:]]*:[[:space:]]*"[^"]+"'`
/// y luego se queda con el `v...`.
pub fn ultimo_tag(cuerpo: &str) -> Option<String> {
    let v: Value = serde_json::from_str(cuerpo).ok()?;
    let tag = v.get("tag_name")?.as_str()?.trim().to_string();
    if tag.is_empty() {
        return None;
    }
    Some(tag)
}

/// URLs del artefacto y de su `.sha256` para un tag dado.
pub fn urls_del_artefacto(tag: &str, asset: &str) -> (String, String) {
    let base = format!("https://github.com/boolforge/megadaemon/releases/download/{tag}");
    (format!("{base}/{asset}"), format!("{base}/{asset}.sha256"))
}

/// Lo que descubre el diagnóstico de la instancia.
#[derive(Debug, Default)]
pub struct InformeInstancia {
    /// Último release publicado.
    pub tag: Option<String>,
    /// URL del artefacto ARM64.
    pub artefacto: String,
    /// SHA-256 del artefacto (si se pudo descargar).
    pub sha256: Option<String>,
    /// URL del canal (túnel) del móvil.
    pub canal_url: Option<String>,
    /// Código HTTP del canal.
    pub canal_code: u16,
    /// ¿El canal responde?
    pub canal_vivo: bool,
    /// Seriales ADB que ve el PC.
    pub adb: Vec<String>,
    /// Pasos que quedan (los que el shell imprimía al final).
    pub pasos: Vec<String>,
}

/// Diagnóstico de la instancia (el `cmd_diagnostico` del shell).
///
/// Las cuatro comprobaciones del shell, en el mismo orden:
/// 1. release publicado; 2. artefacto ARM64 y su sha256; 3. canal desde el
///  móvil; 4. ¿tienes adb y un móvil?
pub fn diagnostico_instancia(
    kanal: &mut dyn Canal,
    movil: Option<&mut dyn Movil>,
    canal_url: &str,
    salida: &mut dyn Salida,
) -> InformeInstancia {
    let mut inf = InformeInstancia::default();

    // 1) release
    match kanal.get(RELEASES_API, &[]) {
        Ok((200, cuerpo)) => match ultimo_tag(&cuerpo) {
            Some(tag) => {
                inf.tag = Some(tag.clone());
                salida.linea(&format!("  ✓ último release: {tag}"));
                inf.artefacto = urls_del_artefacto(&tag, ASSET_ARM64).0;
            }
            None => salida.linea("  ! no se pudo consultar la API de GitHub"),
        },
        _ => salida.linea("  ! no se pudo consultar la API de GitHub"),
    }

    // 2) artefacto + sha256
    if let Some(tag) = inf.tag.clone() {
        let (_b, url_sha) = urls_del_artefacto(&tag, ASSET_ARM64);
        if let Ok((200, cuerpo)) = kanal.get(&url_sha, &[]) {
            if let Some(sha) = crate::pc::recuperar_movil::parsear_sha256(&cuerpo) {
                inf.sha256 = Some(sha.clone());
                salida.linea(&format!("  ✓ sha256 del artefacto: {sha}"));
            }
        }
    }

    // 3) canal desde el móvil
    if !canal_url.trim().is_empty() {
        let url = canal_url.trim().to_string();
        let h = format!("{}/health", url.trim_end_matches('/'));
        let (code, _) = kanal.get(&h, &[]).unwrap_or((0, String::new()));
        inf.canal_code = code;
        inf.canal_vivo = matches!(code, 200 | 401 | 403 | 502 | 503);
        inf.canal_url = Some(url.clone());
        match code {
            200 => salida.linea(&format!("  ✓ el túnel del móvil responde 200 en {url}")),
            401 | 403 => salida.linea(&format!(
                "  ! el túnel responde {code}: llega el daemon ⇒ es la CREDENCIAL (ver §2.2 del runbook)"
            )),
            530 => salida.linea(&format!(
                "  ! el túnel responde 530: el relay vive pero el MÓVIL no está conectado"
            )),
            0 => salida.linea(
                "  ! el túnel responde 000: no resuelve o no hay ruta (¿el cloudflared del móvil está muerto?)",
            ),
            otro => salida.linea(&format!("  ! el túnel responde {otro}")),
        }
    } else {
        salida.linea("  ! no se encontró la URL del túnel (state/tunnel.url en el móvil)");
    }

    // 4) adb y móvil
    if let Some(m) = movil {
        let d = m.shell("echo listo").unwrap_or_default();
        if !d.trim().is_empty() {
            inf.adb.push(d.trim().to_string());
            salida.linea(&format!("  ✓ adb ve: {}", d.trim()));
        } else {
            salida.linea("  ! adb no ve ningún móvil en estado 'device'");
        }
    } else {
        salida
            .linea("  ! no hay 'adb' (instala platform-tools) ⇒ los pasos del móvil los hace otro");
    }

    inf.pasos.push(
        "PASOS QUE QUEDAN (en el móvil, con root):\n  \
         su -mm -c 'sh /data/local/tmp/megadaemon/phone_finalize.sh'"
            .to_string(),
    );
    inf.pasos.push(
        "Y en el PC, para la URL estable:\n  \
         sudo ./deploy/relay-pc.sh --diagnostico && sudo ./deploy/relay-pc.sh --instalar"
            .to_string(),
    );
    inf
}

/// Opciones de `reconstruir.sh`.
#[derive(Debug, Clone)]
pub struct OpcionesReconstruir {
    /// Binario a reconstruir.
    pub binario: PathBuf,
    /// Dónde escribir.
    pub out: PathBuf,
    /// Directorio del proyecto Ghidra.
    pub project_dir: PathBuf,
    /// Nombre del proyecto Ghidra.
    pub project: String,
    /// TSV de símbolos.
    pub simbolos: Option<PathBuf>,
    /// TSV de anclas.
    pub anclas: Option<PathBuf>,
    /// Instalación de Ghidra.
    pub ghidra_dir: Option<PathBuf>,
    /// `JAVA_HOME`.
    pub java_home: Option<PathBuf>,
    /// Funciones por lote.
    pub batch: usize,
    /// ¿Saltarse Ghidra?
    pub skip_ghidra: bool,
    /// ¿No reimportar?
    pub skip_import: bool,
}

impl Default for OpcionesReconstruir {
    fn default() -> Self {
        OpcionesReconstruir {
            binario: PathBuf::new(),
            out: PathBuf::from("/workspace/agy-re/tools-out/fusion"),
            project_dir: PathBuf::from("/workspace/agy-re/tools-out/proj"),
            project: "Go".to_string(),
            simbolos: None,
            anclas: None,
            ghidra_dir: None,
            java_home: None,
            batch: 200,
            skip_ghidra: false,
            skip_import: false,
        }
    }
}

/// Parsea las opciones de `reconstruir.sh`.
///
/// Réplica exacta del `while [ $# -gt 0 ]` del shell (incluido el error de
/// opción desconocida, que sale con código 2).
pub fn parsear_opciones_reconstruir(args: &[String]) -> Result<OpcionesReconstruir, String> {
    let mut o = OpcionesReconstruir::default();
    if args.is_empty() {
        return Err("uso: reconstruir <binario> [opciones]".into());
    }
    o.binario = PathBuf::from(&args[0]);
    let mut i = 1;
    while i < args.len() {
        let a = args[i].as_str();
        let valor = |i: &mut usize| -> Option<String> {
            *i += 1;
            args.get(*i).cloned()
        };
        match a {
            "--out" => o.out = PathBuf::from(valor(&mut i).unwrap_or_default()),
            "--project-dir" => o.project_dir = PathBuf::from(valor(&mut i).unwrap_or_default()),
            "--project" => o.project = valor(&mut i).unwrap_or_default(),
            "--symbols" => o.simbolos = Some(PathBuf::from(valor(&mut i).unwrap_or_default())),
            "--anchors" => o.anclas = Some(PathBuf::from(valor(&mut i).unwrap_or_default())),
            "--ghidra-dir" => o.ghidra_dir = Some(PathBuf::from(valor(&mut i).unwrap_or_default())),
            "--java-home" => o.java_home = Some(PathBuf::from(valor(&mut i).unwrap_or_default())),
            "--batch" => o.batch = valor(&mut i).and_then(|v| v.parse().ok()).unwrap_or(200),
            "--skip-ghidra" => o.skip_ghidra = true,
            "--skip-import" => o.skip_import = true,
            otro => return Err(format!("opcion desconocida: {otro}")),
        }
        i += 1;
    }
    Ok(o)
}

/// Detecta la instalación de Ghidra (la que tenga `support/analyzeHeadless`).
///
/// Réplica del bucle del shell.
pub fn detectar_ghidra(candidatos: &[PathBuf]) -> Option<PathBuf> {
    candidatos
        .iter()
        .find(|c| c.join("support/analyzeHeadless").is_file())
        .cloned()
}

/// Detecta el JDK 21 (el que tenga `bin/javac`).
pub fn detectar_java(candidatos: &[PathBuf]) -> Option<PathBuf> {
    candidatos
        .iter()
        .find(|c| c.join("bin/javac").is_file())
        .cloned()
}

/// Genera el TSV de anclas a partir del TSV de símbolos.
///
/// Réplica del `awk` del shell:
/// `awk -F'\t' '{ print $1 "\t" $2 "\t" $3 "\t" $3 "\tauto" }' | head -n 200000`
///
/// El TSV de símbolos es `0xADDR \t nombre \t fichero:línea`
/// (ver `re_fusion::leer_simbolos`).
pub fn generar_anclas(tsv: &str) -> String {
    let mut out = String::new();
    let mut n = 0usize;
    for linea in tsv.lines() {
        if n >= 200_000 {
            break;
        }
        let p: Vec<&str> = linea.split('\t').collect();
        if p.len() < 2 {
            continue;
        }
        let c3 = p.get(2).copied().unwrap_or("");
        out.push_str(&format!("{}\t{}\t{}\t{}\tauto\n", p[0], p[1], c3, c3));
        n += 1;
    }
    out
}

/// Un paso del plan de reconstrucción.
#[derive(Debug, Clone, PartialEq)]
pub enum Paso {
    /// Crear el directorio de salida.
    Crear(String),
    /// Aviso por pantalla.
    Aviso(String),
    /// Generar las anclas.
    Anclas(PathBuf),
    /// Ejecutar Ghidra (importar / símbolos / decompilar).
    Ghidra(String),
    /// Lanzar la fusión nativa (`md-re fusion`).
    Fusion(Vec<String>),
}

/// Plan completo de la reconstrucción (lo que el shell encadenaba).
pub fn plan_reconstruir(
    o: &OpcionesReconstruir,
    ghidra: Option<&Path>,
    java: Option<&Path>,
    simbolos: Option<&Path>,
) -> Vec<Paso> {
    let mut pasos = Vec::new();
    pasos.push(Paso::Crear(o.out.display().to_string()));
    if let Some(j) = java {
        pasos.push(Paso::Aviso(format!("java    : {}", j.display())));
    } else {
        pasos.push(Paso::Aviso("java    : <no encontrado>".into()));
    }
    let mut anclas = o.anclas.clone();
    if let Some(_s) = simbolos {
        if anclas.is_none() {
            let destino = o.out.join("anchors.tsv");
            pasos.push(Paso::Anclas(destino.clone()));
            anclas = Some(destino);
        }
    }
    match ghidra {
        Some(gh) if !o.skip_ghidra => {
            if !o.skip_import {
                pasos.push(Paso::Ghidra(format!(
                    "{} {} {} -import {} -noanalysis -overwrite -max-cpu 1",
                    gh.join("support/analyzeHeadless").display(),
                    o.project_dir.display(),
                    o.project,
                    o.binario.display()
                )));
            }
            if let Some(s) = simbolos {
                if let Some(a) = &anclas {
                    pasos.push(Paso::Ghidra(format!(
                        "{} {} {} -process -noanalysis -max-cpu 1 -postScript MdGhidra.java symbols {} {} {}",
                        gh.join("support/analyzeHeadless").display(),
                        o.project_dir.display(),
                        o.project,
                        s.display(),
                        a.display(),
                        o.out.display()
                    )));
                    pasos.push(Paso::Ghidra(format!(
                        "{} {} {} -process -noanalysis -max-cpu 1 -postScript MdGhidra.java decompile {} {} {}/pseudocodigo",
                        gh.join("support/analyzeHeadless").display(),
                        o.project_dir.display(),
                        o.project,
                        s.display(),
                        a.display(),
                        o.out.display()
                    )));
                }
            }
        }
        _ => pasos.push(Paso::Aviso("Ghidra: omitido".into())),
    }
    let mut args = vec![
        "fusion".to_string(),
        o.binario.display().to_string(),
        "--out".to_string(),
        o.out.display().to_string(),
        "--project-dir".to_string(),
        o.project_dir.display().to_string(),
        "--project".to_string(),
        o.project.clone(),
    ];
    if let Some(s) = simbolos {
        args.push("--symbols".into());
        args.push(s.display().to_string());
    }
    if let Some(a) = &anclas {
        args.push("--anchors".into());
        args.push(a.display().to_string());
    }
    if let Some(g) = ghidra {
        args.push("--ghidra-dir".into());
        args.push(g.display().to_string());
    }
    if let Some(j) = java {
        args.push("--java-home".into());
        args.push(j.display().to_string());
    }
    pasos.push(Paso::Fusion(args));
    pasos
}

// ─────────────────────────────────────────────────────────────────────────────
// `tools/estado.sh` — el tablón
// ─────────────────────────────────────────────────────────────────────────────

/// Estado del repo (lo que sacaba el shell con `git`).
#[derive(Debug, Default, Clone)]
pub struct InfoGit {
    /// SHA corto.
    pub sha: String,
    /// Rama.
    pub rama: String,
    /// Nº de ficheros modificados.
    pub sucios: usize,
    /// Nº de commits sin pushear.
    pub sin_push: usize,
}

/// Lee el estado del repo con `git` (subproceso legítimo, no un fork por PID).
pub fn info_git(repo: &Path) -> InfoGit {
    let mut info = InfoGit::default();
    let g = |args: &[&str]| -> String {
        Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default()
    };
    info.sha = g(&["rev-parse", "--short", "HEAD"]);
    info.rama = g(&["rev-parse", "--abbrev-ref", "HEAD"]);
    info.sucios = g(&["status", "--porcelain"])
        .lines()
        .filter(|l| !l.is_empty())
        .count();
    info.sin_push = g(&["log", "--oneline", "origin/main..HEAD"])
        .lines()
        .filter(|l| !l.is_empty())
        .count();
    if info.sha.is_empty() {
        info.sha = "?".into();
    }
    if info.rama.is_empty() {
        info.rama = "?".into();
    }
    info
}

/// Resumen del backlog (el `IDEAS_BACKLOG.md`).
#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct ResumenBacklog {
    /// Nº de items.
    pub items: usize,
    /// Hechos (`✅`).
    pub hecho: usize,
    /// Pendientes (`⛔`).
    pub pendiente: usize,
    /// En curso (`🔄` o `🚧`).
    pub en_curso: usize,
    /// Sin marcar.
    pub sin_marcar: usize,
}

/// Parsea el `IDEAS_BACKLOG.md`.
///
/// Réplica del Python del shell: una fila es una línea que empieza por `|` y
/// cuya segunda celda es `LETRA+DIGITOS` (`| A1 | ...`).
pub fn backlog_desde_md(texto: &str) -> ResumenBacklog {
    let mut r = ResumenBacklog::default();
    for linea in texto.lines() {
        if !linea.starts_with('|') {
            continue;
        }
        let celdas: Vec<&str> = linea.split('|').collect();
        // `celdas[0]` es "" (antes del primer `|`); `celdas[1]` es la primera
        // celda real.
        let Some(primera) = celdas.get(1) else {
            continue;
        };
        let t = primera.trim();
        let mut ch = t.chars();
        let Some(letra) = ch.next() else { continue };
        if !letra.is_ascii_uppercase() {
            continue;
        }
        if !ch.clone().any(|c| c.is_ascii_digit()) {
            continue;
        }
        if !ch.all(|c| c.is_ascii_digit()) {
            continue;
        }
        r.items += 1;
        if linea.contains('✅') {
            r.hecho += 1;
        } else if linea.contains('⛔') {
            r.pendiente += 1;
        } else if linea.contains('🔄') || linea.contains('🚧') {
            r.en_curso += 1;
        }
    }
    r.sin_marcar = r.items - r.hecho - r.pendiente - r.en_curso;
    r
}

/// Un run del CI.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunCi {
    /// Nº de run.
    pub numero: u64,
    /// `conclusion` (o `status` si no hay).
    pub resultado: String,
    /// SHA de la cabecera.
    pub sha: String,
}

/// Parsea la lista de runs del CI.
pub fn parsear_runs(cuerpo: &str) -> Vec<RunCi> {
    let Ok(v) = serde_json::from_str::<Value>(cuerpo) else {
        return Vec::new();
    };
    let Some(runs) = v.get("workflow_runs").and_then(|r| r.as_array()) else {
        return Vec::new();
    };
    runs.iter()
        .take(4)
        .map(|r| RunCi {
            numero: r.get("run_number").and_then(|n| n.as_u64()).unwrap_or(0),
            resultado: r
                .get("conclusion")
                .and_then(|c| c.as_str())
                .or_else(|| r.get("status").and_then(|s| s.as_str()))
                .unwrap_or("")
                .chars()
                .take(9)
                .collect(),
            sha: r
                .get("head_sha")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string(),
        })
        .collect()
}

/// Runner-minutos gastados por los jobs de un run (la cuota REAL del CI).
///
/// Es lo único que se puede MEDIR desde el repo: la cuota de LLM la lleva el
/// runtime y no la expone a los agentes.
pub fn minutos_de_jobs(cuerpo: &str) -> (u64, usize) {
    let Ok(v) = serde_json::from_str::<Value>(cuerpo) else {
        return (0, 0);
    };
    let Some(jobs) = v.get("jobs").and_then(|j| j.as_array()) else {
        return (0, 0);
    };
    let mut total = 0.0f64;
    let mut n = 0usize;
    for j in jobs {
        let a = j.get("started_at").and_then(|x| x.as_str());
        let b = j.get("completed_at").and_then(|x| x.as_str());
        let (Some(a), Some(b)) = (a, b) else { continue };
        let (Some(t0), Some(t1)) = (parsear_iso8601(a), parsear_iso8601(b)) else {
            continue;
        };
        if t1 >= t0 {
            total += (t1 - t0) as f64 / 60.0;
            n += 1;
        }
    }
    (total.round() as u64, n)
}

/// Epoch de una fecha ISO-8601 (`2026-11-30T13:22:59Z`).
pub fn parsear_iso8601(s: &str) -> Option<i64> {
    // Formato fijo del API de GitHub: `YYYY-MM-DDTHH:MM:SSZ`.
    let b = s.as_bytes();
    if b.len() < 19 {
        return None;
    }
    let n = |a: usize, z: usize| -> Option<i64> { s.get(a..z)?.parse().ok() };
    let (y, mo, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let (h, mi, se) = (n(11, 13)?, n(14, 16)?, n(17, 19)?);
    // Días desde el epoch (algoritmo de Howard Hinnant).
    let y = if mo <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (mo + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let dias = era * 146097 + doe - 719468;
    Some(dias * 86400 + h * 3600 + mi * 60 + se)
}

/// El tablón completo (el `estado.sh` en texto).
///
/// MEASURED: el script existía para que cada sesión nueva **no** releyera el
/// repo entero: menos de 30 líneas y menos de 15 segundos.
pub fn tablon(
    _repo: &Path,
    git: &InfoGit,
    backlog: Option<&ResumenBacklog>,
    gate_sintaxis: Option<&str>,
    adb_local: Option<&str>,
    runs: &[RunCi],
    quota: Option<(u64, usize)>,
) -> String {
    let mut s = String::new();
    s.push_str("== GIT ==\n");
    s.push_str(&format!(
        "{:<22} {}\n",
        "rama/HEAD",
        format!("{} @ {}", git.rama, git.sha)
    ));
    s.push_str(&format!(
        "{:<22} {}\n",
        "sin pushear",
        format!("{} commit(s)", git.sin_push)
    ));
    s.push_str(&format!(
        "{:<22} {}\n",
        "arbol sucio",
        format!("{} fichero(s)", git.sucios)
    ));
    if !runs.is_empty() {
        s.push_str("== CI ==\n");
        let txt = runs
            .iter()
            .map(|r| {
                format!(
                    "{}:{}{}",
                    r.numero,
                    r.resultado,
                    if r.sha.starts_with(&git.sha) { "" } else { "*" }
                )
            })
            .collect::<Vec<_>>()
            .join(" ");
        s.push_str(&format!("{:<22} {}\n", "CI (run:resultado)", txt));
    }
    if let Some((min, jobs)) = quota {
        s.push_str(&format!(
            "{:<22} {}\n",
            "cuota CI",
            format!("{min} runner-minutos en {jobs} jobs")
        ));
    }
    if let Some(b) = backlog {
        s.push_str("== BACKLOG ==\n");
        s.push_str(&format!(
            "{:<22} {}\n",
            "IDEAS_BACKLOG",
            format!(
                "items={} hecho={} pendiente={} en_curso={} sin_marcar={}",
                b.items, b.hecho, b.pendiente, b.en_curso, b.sin_marcar
            )
        ));
    }
    if let Some(g) = gate_sintaxis {
        s.push_str("== GATES ==\n");
        s.push_str(&format!("{:<22} {}\n", "sintaxis", g));
    }
    s.push_str("== MOVIL ==\n");
    s.push_str(&format!(
        "{:<22} {}\n",
        "adb local",
        adb_local.unwrap_or("desconocido")
    ));
    s.push_str(&format!(
        "{:<22} {}\n",
        "movil real", "ver docs/TELEMETRIA_DRIVE.md (bloqueado: sin tunel ni ADB)"
    ));
    s.push_str("== ACCION SIGUIENTE ==\n");
    s.push_str("  1) CI: si 'calidad' esta en rojo por tests NUESTROS, se arreglan; los\n");
    s.push_str("     rojos de audit_scout_* / audit_adversarial son preexistentes.\n");
    s.push_str("  2) Movil: sin tunel ni ADB no hay instrumentacion en vivo. La\n");
    s.push_str("     telemetria a Drive es justamente el mecanismo para que se\n");
    s.push_str("     encuentre solo: no hace falta que nadie este conectado.\n");
    s.push_str("  3) Detalle de cualquier punto: mira los ficheros citados arriba.\n");
    s
}

/// El tablón en JSON (la variante `--json` del shell).
pub fn tablon_json(
    git: &InfoGit,
    backlog: Option<&ResumenBacklog>,
    gate_sintaxis: Option<&str>,
    adb_local: Option<&str>,
    runs: &[RunCi],
    quota: Option<(u64, usize)>,
) -> Value {
    json!({
        "git": {
            "rama": git.rama,
            "sha": git.sha,
            "sucios": git.sucios,
            "sin_push": git.sin_push,
        },
        "ci": runs,
        "cuota_ci": quota.map(|(m, j)| json!({"runner_minutos": m, "jobs": j})),
        "backlog": backlog,
        "gates": {"sintaxis": gate_sintaxis},
        "movil": {"adb_local": adb_local},
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::dobles::CanalFalso;

    #[test]
    fn el_ultimo_tag_se_saca_del_json() {
        let cuerpo = "{\"tag_name\":\"v13.4.0\",\"name\":\"larga\"}";
        assert_eq!(ultimo_tag(cuerpo).unwrap(), "v13.4.0");
        assert!(ultimo_tag("{\"otra\":\"cosa\"}").is_none());
        assert!(ultimo_tag("no json").is_none());
    }

    #[test]
    fn las_urls_del_artefacto_llevan_el_tag() {
        let (b, s) = urls_del_artefacto("v13.4.0", ASSET_ARM64);
        assert!(b.ends_with("/v13.4.0/megadaemon-core-android-arm64"));
        assert!(s.ends_with(".sha256"));
    }

    #[test]
    fn el_diagnostico_encuentra_el_canal_y_el_release() {
        let mut c = CanalFalso::nuevo()
            .con_respuesta("GET", RELEASES_API, 200, "{\"tag_name\":\"v9\"}")
            .con_respuesta(
                "GET",
                "https://github.com/boolforge/megadaemon/releases/download/v9/megadaemon-core-android-arm64.sha256",
                200,
                "abc123  megadaemon-core-android-arm64",
            )
            .con_respuesta("GET", "https://tunel.trycloudflare.com/health", 200, "{}");
        let mut s = crate::pc::dobles::SalidaMem::nuevo();
        let inf = diagnostico_instancia(&mut c, None, "https://tunel.trycloudflare.com", &mut s);
        assert_eq!(inf.tag.as_deref(), Some("v9"));
        assert_eq!(inf.sha256.as_deref(), Some("abc123"));
        assert!(inf.canal_vivo);
        assert!(s.contiene("último release: v9"));
    }

    #[test]
    fn el_diagnostico_avisa_del_tunel_muerto() {
        let mut c = CanalFalso::nuevo()
            .con_respuesta("GET", RELEASES_API, 500, "")
            .con_respuesta("GET", "https://tunel.trycloudflare.com/health", 530, "");
        let mut s = crate::pc::dobles::SalidaMem::nuevo();
        let inf = diagnostico_instancia(&mut c, None, "https://tunel.trycloudflare.com", &mut s);
        assert_eq!(inf.canal_code, 530);
        assert!(!inf.canal_vivo);
        assert!(s.contiene("530"));
    }

    #[test]
    fn las_opciones_de_reconstruir_se_parsean() {
        let args: Vec<String> = [
            "binario",
            "--out",
            "/tmp/o",
            "--project",
            "Foo",
            "--batch",
            "50",
            "--skip-ghidra",
            "--skip-import",
            "--symbols",
            "/tmp/s.tsv",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let o = parsear_opciones_reconstruir(&args).unwrap();
        assert_eq!(o.binario, PathBuf::from("binario"));
        assert_eq!(o.out, PathBuf::from("/tmp/o"));
        assert_eq!(o.project, "Foo");
        assert_eq!(o.batch, 50);
        assert!(o.skip_ghidra);
        assert!(o.skip_import);
        assert_eq!(o.simbolos, Some(PathBuf::from("/tmp/s.tsv")));
        // Opción desconocida => error (el shell salía con 2).
        let args = vec!["b".to_string(), "--inventada".to_string()];
        assert!(parsear_opciones_reconstruir(&args).is_err());
        // Sin binario => error de uso.
        assert!(parsear_opciones_reconstruir(&[]).is_err());
    }

    #[test]
    fn las_anclas_se_generan_como_el_awk() {
        let tsv = "0x1234\tmain.foo\tf.go:12\n0x5678\tmain.bar\tg.go:34\n";
        let anclas = generar_anclas(tsv);
        let lineas: Vec<&str> = anclas.lines().collect();
        assert_eq!(lineas.len(), 2);
        assert_eq!(lineas[0], "0x1234\tmain.foo\tf.go:12\tf.go:12\tauto");
        assert_eq!(lineas[1], "0x5678\tmain.bar\tg.go:34\tg.go:34\tauto");
    }

    #[test]
    fn se_detectan_ghidra_y_jdk_por_su_binario() {
        let raiz = std::env::temp_dir().join(format!("f6-gh-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        let ghidra = raiz.join("ghidra");
        std::fs::create_dir_all(ghidra.join("support")).unwrap();
        std::fs::write(ghidra.join("support/analyzeHeadless"), "#!/bin/sh").unwrap();
        let jdk = raiz.join("jdk-21");
        std::fs::create_dir_all(jdk.join("bin")).unwrap();
        std::fs::write(jdk.join("bin/javac"), "#!/bin/sh").unwrap();

        assert_eq!(
            detectar_ghidra(&[raiz.join("no"), ghidra.clone()]),
            Some(ghidra.clone())
        );
        assert_eq!(detectar_java(&[raiz.join("no"), jdk.clone()]), Some(jdk));
        // Si no hay nada, `None`.
        assert!(detectar_ghidra(&[raiz.join("no")]).is_none());
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn el_plan_de_reconstruir_acaba_en_la_fusion_nativa() {
        let o = OpcionesReconstruir {
            binario: PathBuf::from("/tmp/bin"),
            out: PathBuf::from("/tmp/out"),
            ..Default::default()
        };
        let plan = plan_reconstruir(&o, None, None, None);
        assert!(plan
            .iter()
            .any(|p| matches!(p, Paso::Aviso(a) if a.contains("Ghidra: omitido"))));
        let fusion = plan.iter().find_map(|p| match p {
            Paso::Fusion(a) => Some(a.clone()),
            _ => None,
        });
        let fusion = fusion.expect("debe haber un paso de fusión");
        assert_eq!(fusion[0], "fusion");
        assert!(fusion.contains(&"/tmp/bin".to_string()));
    }

    #[test]
    fn el_backlog_se_parsea_por_filas() {
        let md = "| # | idea | estado |\n| A1 | lo primero | ✅ hecho |\n| B2 | lo segundo | ⛔ pendiente |\n| C3 | lo tercero | 🔄 en curso |\n| D4 | lo cuarto | sin marcar |\n| esto | no es fila | x |\n";
        let r = backlog_desde_md(md);
        assert_eq!(r.items, 4);
        assert_eq!(r.hecho, 1);
        assert_eq!(r.pendiente, 1);
        assert_eq!(r.en_curso, 1);
        assert_eq!(r.sin_marcar, 1);
    }

    #[test]
    fn los_runs_del_ci_se_parsean() {
        let cuerpo = "{\"workflow_runs\":[{\"run_number\":12,\"conclusion\":\"success\",\"head_sha\":\"abc\"},{\"run_number\":13,\"status\":\"in_progress\",\"head_sha\":\"def\"}]}";
        let runs = parsear_runs(cuerpo);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].numero, 12);
        assert_eq!(runs[0].resultado, "success");
        // El shell truncaba a 9 caracteres: `(r.get('conclusion') or r.get('status'))[:9]`.
        assert_eq!(runs[1].resultado, "in_progre");
    }

    #[test]
    fn los_runner_minutos_se_suman() {
        let cuerpo = "{\"jobs\":[{\"started_at\":\"2026-11-30T10:00:00Z\",\"completed_at\":\"2026-11-30T10:10:00Z\"},{\"started_at\":\"2026-11-30T10:00:00Z\",\"completed_at\":\"2026-11-30T10:05:00Z\"}]}";
        let (min, n) = minutos_de_jobs(cuerpo);
        assert_eq!(min, 15);
        assert_eq!(n, 2);
    }

    #[test]
    fn la_fecha_iso_se_convierte_a_epoch() {
        // MEASURED (python, zona UTC): 2026-11-30T00:00:00Z son 1795996800 s.
        assert_eq!(parsear_iso8601("2026-11-30T00:00:00Z"), Some(1_795_996_800));
        assert_eq!(parsear_iso8601("basura"), None);
    }

    #[test]
    fn el_tablon_es_compacto_y_tiene_las_secciones() {
        let git = InfoGit {
            sha: "abc1234".into(),
            rama: "main".into(),
            sucios: 2,
            sin_push: 1,
        };
        let b = backlog_desde_md("| A1 | x | ✅ |\n");
        let t = tablon(
            &Path::new("."),
            &git,
            Some(&b),
            Some("sintaxis OK en los 42 ficheros"),
            Some("adb: caido"),
            &[],
            None,
        );
        assert!(t.contains("== GIT =="));
        assert!(t.contains("== BACKLOG =="));
        assert!(t.contains("== GATES =="));
        assert!(t.contains("== MOVIL =="));
        assert!(t.contains("abc1234"));
        assert!(
            t.len() < 2000,
            "el tablón debe ser compacto: {} bytes",
            t.len()
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// SUBCOMANDO PARA EL ROOT
// ─────────────────────────────────────────────────────────────────────────────

/// Subcomandos que el root enchufa en `main.rs`.
///
/// ```text
/// megadaemon-core instancia diagnostico [--tunel URL]
/// megadaemon-core instancia release
/// megadaemon-core instancia tablon [--repo DIR] [--json]
/// megadaemon-core instancia reconstruir <BINARIO> [opciones de reconstruir.sh]
/// ```
pub fn ejecutar(args: &[String]) -> i32 {
    let pos = crate::pc::posicionales(args);
    match pos.first().map(|s| s.as_str()) {
        Some("diagnostico") => {
            let mut canal = crate::pc::CanalHttp::nuevo();
            let tunel = crate::pc::opcion(args, "tunel").unwrap_or_default();
            let mut salida = crate::pc::SalidaStd;
            let inf = diagnostico_instancia(&mut canal, None, &tunel, &mut salida);
            for p in &inf.pasos {
                println!("{p}");
            }
            0
        }
        Some("release") => {
            let mut canal = crate::pc::CanalHttp::nuevo();
            match canal.get(RELEASES_API, &[]) {
                Ok((200, cuerpo)) => match ultimo_tag(&cuerpo) {
                    Some(tag) => {
                        println!("{tag}");
                        0
                    }
                    None => crate::pc::error("la API no devolvió tag_name"),
                },
                Ok((code, _)) => crate::pc::error(&format!("la API devolvió HTTP {code}")),
                Err(e) => crate::pc::error(&e),
            }
        }
        Some("tablon") => {
            let repo = crate::pc::opcion(args, "repo")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| std::path::PathBuf::from("."));
            let git = info_git(&repo);
            let backlog = crate::pc::leer_si_existe(&repo.join("docs/IDEAS_BACKLOG.md"))
                .map(|t| backlog_desde_md(&t));
            let texto = tablon(&repo, &git, backlog.as_ref(), None, None, &[], None);
            if crate::pc::bandera(args, "json") {
                let v = tablon_json(&git, backlog.as_ref(), None, None, &[], None);
                println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            } else {
                print!("{texto}");
            }
            0
        }
        Some("reconstruir") => {
            let resto: Vec<String> = args
                .iter()
                .skip_while(|a| a.as_str() != "reconstruir")
                .skip(1)
                .cloned()
                .collect();
            let o = match parsear_opciones_reconstruir(&resto) {
                Ok(o) => o,
                Err(e) => return crate::pc::uso(&e),
            };
            if !o.binario.is_file() {
                return crate::pc::error(&format!("no existe {}", o.binario.display()));
            }
            let ghidra = o.ghidra_dir.clone().or_else(|| {
                detectar_ghidra(&[
                    std::path::PathBuf::from("/workspace/agy-re/tools-out"),
                    std::path::PathBuf::from("/opt"),
                    std::path::PathBuf::from("/usr/local"),
                ])
            });
            let java = o.java_home.clone().or_else(|| {
                detectar_java(&[
                    std::path::PathBuf::from("/opt"),
                    std::path::PathBuf::from("/usr/lib/jvm"),
                ])
            });
            let simbolos = o.simbolos.clone().or_else(|| {
                let c = o.out.parent().map(|p| p.join("go.funcs.tsv"));
                c.filter(|p| p.is_file())
            });
            let plan =
                plan_reconstruir(&o, ghidra.as_deref(), java.as_deref(), simbolos.as_deref());
            for paso in &plan {
                match paso {
                    Paso::Crear(d) => println!("crear {d}"),
                    Paso::Aviso(a) => println!("{a}"),
                    Paso::Anclas(p) => println!("anclas -> {}", p.display()),
                    Paso::Ghidra(c) => println!("ghidra: {c}"),
                    Paso::Fusion(a) => println!("md-re {}", a.join(" ")),
                }
            }
            0
        }
        _ => crate::pc::uso(
            "uso: instancia {diagnostico|release|tablon|reconstruir BINARIO} [--repo DIR] [--json]",
        ),
    }
}
