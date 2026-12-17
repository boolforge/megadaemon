//! The pipeline of reverse engineering of ANDROID artifacts.
//!
//! WHY: the pieces existed (the DEX parser, the decompiler, the rebuilder, the
//! ELF readers) but nothing chained them: every artifact was analyzed by hand,
//! one command at a time (MEASURED 2026-12-15, the OTA dex optimizer).
//!
//! WHAT IT DOES
//! ------------
//! 1. **Detects** what the input is, by its magic bytes and, for a ZIP, by its
//!    entries (an APK/JAR carries `classes*.dex`).
//! 2. **Runs the stages** that make sense for that type: a DEX is parsed,
//!    searched and decompiled; an APK/JAR is opened and every DEX inside goes
//!    through the same stage; an OAT/VDEX/ART image and an ELF are read at the
//!    header level.
//! 3. **Writes the report** (JSON and Markdown) with the sha256 of the input,
//!    so the artifact rule is satisfied: one line per artifact, never deleted.
//!
//! THE TYPES (Android first)
//! -------------------------
//! `Dex`, `Apk`, `Jar`, `Oat`, `Vdex`, `Art`, `Elf`, `Zip`, `Texto`,
//! `Desconocido`.

use crate::apk_deobfuscator::DexFile;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

/// What an input is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tipo {
    Dex,
    Apk,
    Jar,
    Oat,
    Vdex,
    Art,
    Elf,
    Zip,
    Texto,
    Desconocido,
}

impl Tipo {
    /// The name of the type, for the report.
    pub fn nombre(&self) -> &'static str {
        match self {
            Tipo::Dex => "dex",
            Tipo::Apk => "apk",
            Tipo::Jar => "jar",
            Tipo::Oat => "oat",
            Tipo::Vdex => "vdex",
            Tipo::Art => "art",
            Tipo::Elf => "elf",
            Tipo::Zip => "zip",
            Tipo::Texto => "texto",
            Tipo::Desconocido => "desconocido",
        }
    }
}

/// The names of the entries of a ZIP (the central directory is not parsed: the
/// local headers are enough to know what the archive carries).
fn entradas_zip(datos: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 30 < datos.len() {
        if &datos[i..i + 4] != b"PK\x03\x04" {
            i += 1;
            continue;
        }
        let n = u16::from_le_bytes([datos[i + 26], datos[i + 27]]) as usize;
        let m = u16::from_le_bytes([datos[i + 28], datos[i + 29]]) as usize;
        let inicio = i + 30;
        if inicio + n > datos.len() {
            break;
        }
        out.push(String::from_utf8_lossy(&datos[inicio..inicio + n]).to_string());
        let tam = u32::from_le_bytes([datos[i + 18], datos[i + 19], datos[i + 20], datos[i + 21]])
            as usize;
        i = inicio + n + m + tam;
    }
    out
}

/// Detects what an input is.
pub fn detectar(datos: &[u8], nombre: &str) -> Tipo {
    if datos.len() >= 8 && &datos[0..4] == b"dex\n" {
        return Tipo::Dex;
    }
    if datos.len() >= 4 && &datos[0..4] == b"oat\n" {
        return Tipo::Oat;
    }
    if datos.len() >= 4 && &datos[0..4] == b"vdex" {
        return Tipo::Vdex;
    }
    if datos.len() >= 4 && &datos[0..4] == b"art\n" {
        return Tipo::Art;
    }
    if datos.len() >= 4 && &datos[0..4] == b"\x7fELF" {
        return Tipo::Elf;
    }
    if datos.len() >= 4 && &datos[0..4] == b"PK\x03\x04" {
        let entradas = entradas_zip(datos);
        if entradas.iter().any(|e| e == "AndroidManifest.xml") {
            return Tipo::Apk;
        }
        if entradas
            .iter()
            .any(|e| e.starts_with("classes") && e.ends_with(".dex"))
        {
            return Tipo::Jar;
        }
        return Tipo::Zip;
    }
    if datos
        .iter()
        .take(512)
        .all(|b| *b == 9 || *b == 10 || *b == 13 || (*b >= 32 && *b < 127))
    {
        return Tipo::Texto;
    }
    let _ = nombre;
    Tipo::Desconocido
}

/// One finding of the report.
#[derive(Debug, Clone)]
pub struct Hallazgo {
    pub etapa: &'static str,
    pub que: String,
    pub detalle: String,
}

/// The report of an artifact.
#[derive(Debug, Clone, Default)]
pub struct Informe {
    pub ruta: String,
    pub tipo: String,
    pub bytes: u64,
    pub sha256: String,
    pub hallazgos: Vec<Hallazgo>,
}

impl Informe {
    /// One finding more.
    pub fn anota(
        &mut self,
        etapa: &'static str,
        que: impl Into<String>,
        detalle: impl Into<String>,
    ) {
        self.hallazgos.push(Hallazgo {
            etapa,
            que: que.into(),
            detalle: detalle.into(),
        });
    }

    /// The report as Markdown (what a human reads).
    pub fn markdown(&self) -> String {
        let mut s = String::new();
        s.push_str("# RE report\n\n");
        s.push_str(&format!("- artifact: `{}`\n", self.ruta));
        s.push_str(&format!("- type: `{}`\n", self.tipo));
        s.push_str(&format!("- bytes: {}\n", self.bytes));
        s.push_str(&format!("- sha256: `{}`\n\n", self.sha256));
        s.push_str("| stage | what | detail |\n|---|---|---|\n");
        for h in &self.hallazgos {
            s.push_str(&format!(
                "| {} | {} | {} |\n",
                h.etapa,
                h.que.replace('|', "/"),
                h.detalle.replace('|', "/")
            ));
        }
        s
    }
}

/// The stage of a DEX: parse, search, decompile.
pub fn etapa_dex(datos: &[u8], buscar: Option<&str>, informe: &mut Informe, etiqueta: &str) {
    match DexFile::parse(datos) {
        Ok(dex) => {
            informe.anota(
                "dex",
                format!("{} parsed", etiqueta),
                format!(
                    "version {}, {} strings, {} types, {} protos, {} fields, {} methods, {} classes, {} map items",
                    dex.version,
                    dex.strings.len(),
                    dex.types.len(),
                    dex.protos.len(),
                    dex.fields.len(),
                    dex.methods.len(),
                    dex.classes.len(),
                    dex.map_items.len()
                ),
            );
            for w in &dex.warnings {
                informe.anota("dex", format!("{} warning", etiqueta), w.clone());
            }
            if let Some(termino) = buscar {
                // The decompiler has its OWN model of the DEX (MEASURED: the two
                // modules do not share the type), so it is parsed once here.
                let dex_dec = crate::dex_decompile::DexFile::parse(datos).ok();
                let t = termino.to_ascii_lowercase();
                for (i, c) in dex.classes.iter().enumerate() {
                    if c.class_name.to_ascii_lowercase().contains(&t) {
                        informe.anota(
                            "search",
                            format!("{} class matches `{}`", etiqueta, termino),
                            c.class_name.clone(),
                        );
                        if let Some(d) = dex_dec.as_ref() {
                            let txt = crate::dex_decompile::decompile_class(d, i as u32);
                            let resumen: String =
                                txt.lines().take(40).collect::<Vec<_>>().join(" / ");
                            informe.anota(
                                "decompile",
                                format!("{} class {} decompiled", etiqueta, i),
                                resumen,
                            );
                        }
                    }
                }
                for s in &dex.strings {
                    if s.to_ascii_lowercase().contains(&t) {
                        informe.anota(
                            "search",
                            format!("{} string matches `{}`", etiqueta, termino),
                            s.chars().take(160).collect::<String>(),
                        );
                    }
                }
            }
        }
        Err(e) => informe.anota("dex", format!("{} does NOT parse", etiqueta), e),
    }
}

/// One entry of a ZIP, with the `zip` crate the daemon already depends on.
fn extraer_entrada(datos: &[u8], nombre: &str) -> Option<Vec<u8>> {
    use std::io::Read;
    let cursor = std::io::Cursor::new(datos);
    let mut zip = zip::ZipArchive::new(cursor).ok()?;
    let mut f = zip.by_name(nombre).ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    Some(buf)
}

/// The DEEP analysis of an APK: the original binaries, the obfuscation, the
/// classification of the classes and the call graph.
///
/// The pipeline used to open the archive and parse the DEX inside it.  The
/// deep analysis of the ORIGINAL (the signatures of the obfuscator, the
/// classification of every class and method, the call graph, the endpoints
/// and the native libraries) already exists in `apk_deobfuscator`: it is
/// called here, so the report of the pipeline IS the reverse engineering of
/// the original.
pub fn etapa_apk_profunda(ruta: &str, buscar: Option<&str>, informe: &mut Informe) {
    let deep = crate::apk_deobfuscator::scan(ruta);
    let ok = deep.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    informe.anota(
        "apk",
        "the deep analysis of the original",
        if ok {
            format!("{} bytes of analysis", deep.to_string().len())
        } else {
            format!("the analysis failed: {}", deep)
        },
    );
    // The deobfuscation: the names that the obfuscator hid, with the role
    // that each one plays and the confidence of the guess.
    if let Some(renames) = deep.get("renames").and_then(|v| v.as_array()) {
        let obfuscated = renames
            .iter()
            .filter(|r| r.get("obfuscated").and_then(|v| v.as_str()).is_some())
            .count();
        let classes = renames
            .iter()
            .filter(|r| r.get("kind").and_then(|v| v.as_str()) == Some("class"))
            .count();
        informe.anota(
            "apk",
            "the deobfuscation of the original",
            format!("{obfuscated} names ({classes} classes) with their role and their confidence"),
        );
    }
    if let Some(endpoints) = deep.get("endpoints").and_then(|v| v.as_array()) {
        let n = endpoints.len();
        if n > 0 {
            informe.anota("apk", "the endpoints of the original", format!("{n} endpoints"));
        }
    }
    // The whole analysis goes into the report: it IS the reverse engineering
    // of the original (the obfuscation, the classification, the call graph,
    // the native libraries and the findings).
    informe.anota("apk", "the analysis of the original, complete", deep.to_string());
    // The low-level comparison: the contracts of the original (its endpoints
    // and its strings of the protocol) against the contracts of the daemon.
    let contratos = crate::antigravity_parity::compare_contracts(&deep);
    informe.anota("apk", "the parity of the contracts of the original", contratos.to_string());
    // The classes that match are decompiled (the reader of the DEX of the
    // archive is the one that parses the entries).
    etapa_paquete_por_ruta(ruta, buscar, informe);
    // The native libraries of the original: the engine is a GO binary and it
    // is analyzed with the NATIVE extractor (the pclntab).
    if let Ok(datos) = fs::read(ruta) {
        etapa_nativas(&datos, informe);
    }
}

/// The native libraries of the original (the engine of Go, analyzed natively).
///
/// The engine of the app is 181 MB of Go: its RE is the pclntab, and the
/// extractor is native (`rust-core/src/go_retool.rs`).  The packages that come
/// out are compared with the Rust that replaces them, so the gap of the port
/// is measured on every push.
pub fn etapa_nativas(datos: &[u8], informe: &mut Informe) {
    let dir = std::env::temp_dir().join("md-re-pipeline-nativas");
    let _ = fs::create_dir_all(&dir);
    for nombre in entradas_zip(datos) {
        if !nombre.ends_with(".so") {
            continue;
        }
        let Some(bytes) = extraer_entrada(datos, &nombre) else {
            continue;
        };
        let base = nombre.rsplit('/').next().unwrap_or("lib.so").to_string();
        let ruta = dir.join(&base);
        if fs::write(&ruta, &bytes).is_err() {
            continue;
        }
        match crate::go_retool::analyze_go_file(&ruta) {
            Ok(rep) => {
                let paquetes: Vec<String> = rep
                    .packages
                    .iter()
                    .map(|p| format!("{} ({} functions)", p.package, p.function_count))
                    .collect();
                informe.anota(
                    "native",
                    format!("the original binary {base}: {} functions of Go", rep.total_functions),
                    paquetes.join(", "),
                );
                let names: Vec<String> = rep.packages.iter().map(|p| p.package.clone()).collect();
                let cmp = crate::antigravity_parity::compare_engine(&names);
                informe.anota("native", "the parity of the engine with the Rust", cmp.to_string());
                // The coverage of the original: for every service, whether the
                // daemon implements it, drives it or misses it.
                let servicios = extraer_servicios(&bytes);
                let coverage = crate::antigravity_parity::coverage_of_original(&servicios);
                informe.anota("native", "the coverage of the original", coverage.to_string());
            }
            Err(e) => informe.anota("native", format!("{base} could not be analyzed"), e),
        }
        let _ = fs::remove_file(&ruta);
    }
}

/// The same analysis, but for the libraries that are already on the disk.
pub fn etapa_nativas_por_nombre(nombres: &[String], informe: &mut Informe) {
    for nombre in nombres {
        let ruta = Path::new(nombre);
        let Ok(bytes) = fs::read(ruta) else {
            continue;
        };
        let base = ruta
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| nombre.clone());
        match crate::go_retool::analyze_go_file(ruta) {
            Ok(rep) => {
                let paquetes: Vec<String> = rep
                    .packages
                    .iter()
                    .map(|p| format!("{} ({} functions)", p.package, p.function_count))
                    .collect();
                informe.anota(
                    "native",
                    format!("the original binary {base}: {} functions of Go", rep.total_functions),
                    paquetes.join(", "),
                );
                let names: Vec<String> = rep.packages.iter().map(|p| p.package.clone()).collect();
                let cmp = crate::antigravity_parity::compare_engine(&names);
                informe.anota("native", "the parity of the engine with the Rust", cmp.to_string());
                // The coverage of the original: for every service, whether the
                // daemon implements it, drives it or misses it.
                let servicios = extraer_servicios(&bytes);
                let coverage = crate::antigravity_parity::coverage_of_original(&servicios);
                informe.anota("native", "the coverage of the original", coverage.to_string());
            }
            Err(e) => informe.anota("native", format!("{base} could not be analyzed"), e),
        }
        let _ = bytes.len();
    }
}

/// The services of the original: the RPC methods of each one.
///
/// The generated Go of the connectrpc has one client per service
/// (`(*theServiceClient).TheMethod`), so the names are in the binary: the
/// INTERFACE of the app is measurable, and it is what the daemon drives (or
/// what the Rust has to replace).
pub fn extraer_servicios(datos: &[u8]) -> Vec<(String, Vec<String>)> {
    let mut grupos: Vec<(String, Vec<String>)> = Vec::new();
    let marcador = b"Client).";
    let mut i = 0usize;
    while let Some(at) = buscar(datos, i, marcador) {
        let mut m = at + marcador.len();
        let mut mend = m;
        while mend < datos.len() && (datos[mend].is_ascii_alphanumeric() || datos[mend] == b'_') {
            mend += 1;
        }
        let mut s = at;
        while s > 0 && (datos[s - 1].is_ascii_alphanumeric() || datos[s - 1] == b'_') {
            s -= 1;
        }
        let servicio = String::from_utf8_lossy(&datos[s..at]).to_string();
        let metodo = String::from_utf8_lossy(&datos[m..mend]).to_string();
        if servicio.ends_with("Service") && !metodo.is_empty() {
            match grupos.iter_mut().find(|(n, _)| *n == servicio) {
                Some((_, metodos)) => {
                    if !metodos.contains(&metodo) {
                        metodos.push(metodo);
                    }
                }
                None => grupos.push((servicio, vec![metodo])),
            }
        }
        i = mend.max(at + 1);
    }
    grupos
}

/// The index of the next occurrence of the needle.
fn buscar(datos: &[u8], desde: usize, aguja: &[u8]) -> Option<usize> {
    if aguja.is_empty() || desde >= datos.len() {
        return None;
    }
    let ultimo = datos.len() - aguja.len();
    (desde..=ultimo).find(|&i| &datos[i..i + aguja.len()] == aguja)
}

/// The stage of an APK/JAR: every DEX inside goes through the DEX stage.
pub fn etapa_paquete(datos: &[u8], buscar: Option<&str>, informe: &mut Informe) {
    for nombre in entradas_zip(datos) {
        if !(nombre.starts_with("classes") && nombre.ends_with(".dex")) {
            continue;
        }
        match extraer_entrada(datos, &nombre) {
            Some(dex_bytes) => etapa_dex(&dex_bytes, buscar, informe, &nombre),
            None => informe.anota(
                "zip",
                format!("{} could not be extracted", nombre),
                "the entry is not stored or the archive is truncated",
            ),
        }
    }
}

/// The same stage, but reading the archive from its path (the deep analysis
/// needs the file: the bundle of the APK and its native libraries).
pub fn etapa_paquete_por_ruta(ruta: &str, buscar: Option<&str>, informe: &mut Informe) {
    let Ok(datos) = fs::read(ruta) else {
        informe.anota(
            "zip",
            "the archive could not be read",
            ruta.to_string(),
        );
        return;
    };
    etapa_paquete(&datos, buscar, informe);
}

/// The stage of the header of an OAT / VDEX / ART image.
pub fn etapa_imagen(datos: &[u8], tipo: Tipo, informe: &mut Informe) {
    let version = if datos.len() >= 8 {
        String::from_utf8_lossy(&datos[4..8]).to_string()
    } else {
        "?".to_string()
    };
    informe.anota(
        "header",
        format!("{} image", tipo.nombre()),
        format!(
            "magic {:?}, version {}, {} bytes",
            String::from_utf8_lossy(&datos[..datos.len().min(4)]),
            version.trim_matches(char::from(0)).trim(),
            datos.len()
        ),
    );
    // The oat header carries the sizes of the sections right after the magic:
    // they are what the optimizer writes and what the reference has to match.
    if tipo == Tipo::Oat && datos.len() >= 72 {
        let u32_at =
            |o: usize| u32::from_le_bytes([datos[o], datos[o + 1], datos[o + 2], datos[o + 3]]);
        informe.anota(
            "header",
            "oat sections (offset, size)".to_string(),
            format!(
                "oat_data={} / {}, oat_exec={} / {}, oat_interpreter={} / {}, oat_dex_file_count={}",
                u32_at(16),
                u32_at(20),
                u32_at(24),
                u32_at(28),
                u32_at(32),
                u32_at(36),
                u32_at(56)
            ),
        );
    }
}

/// The stage of an ELF: the header and the libraries it needs.
pub fn etapa_elf(datos: &[u8], informe: &mut Informe) {
    let clase = if datos.len() > 4 && datos[4] == 2 {
        "64-bit"
    } else {
        "32-bit"
    };
    let maquina = if datos.len() > 19 {
        u16::from_le_bytes([datos[18], datos[19]])
    } else {
        0
    };
    let tipo_elf = if datos.len() > 17 {
        u16::from_le_bytes([datos[16], datos[17]])
    } else {
        0
    };
    informe.anota(
        "elf",
        "ELF header".to_string(),
        format!(
            "class {}, machine {} (183 = AArch64, 62 = x86-64), type {} (2 = executable, 3 = shared object)",
            clase, maquina, tipo_elf
        ),
    );
    // The NEEDED libraries are strings of the dynamic section: they are found
    // by name, which is enough for the report and does not parse the sections.
    let texto = String::from_utf8_lossy(datos);
    for lib in [
        "libart.so",
        "libartbase.so",
        "libdexfile.so",
        "libprofile.so",
        "libarttools.so",
        "libc++.so",
        "liblog.so",
        "libdl.so",
        "libm.so",
        "libc.so",
    ] {
        if texto.contains(lib) {
            informe.anota("elf", "references a library".to_string(), lib.to_string());
        }
    }
}

/// The whole pipeline for one artifact.
pub fn ejecutar(ruta: &Path, buscar: Option<&str>) -> Result<Informe, String> {
    let datos = fs::read(ruta).map_err(|e| format!("{}: {}", ruta.display(), e))?;
    let tipo = detectar(&datos, &ruta.to_string_lossy());
    let mut informe = Informe {
        ruta: ruta.to_string_lossy().to_string(),
        tipo: tipo.nombre().to_string(),
        bytes: datos.len() as u64,
        sha256: crate::apk_deobfuscator::sha256_hex(&datos),
        hallazgos: Vec::new(),
    };
    match tipo {
        Tipo::Dex => etapa_dex(&datos, buscar, &mut informe, "the file"),
        Tipo::Apk => etapa_apk_profunda(&ruta.to_string_lossy(), buscar, &mut informe),
        Tipo::Jar => etapa_paquete(&datos, buscar, &mut informe),
        Tipo::Oat | Tipo::Vdex | Tipo::Art => etapa_imagen(&datos, tipo, &mut informe),
        Tipo::Elf => {
            etapa_elf(&datos, &mut informe);
            // A Go binary (the engine of the app) is analyzed with the native
            // extractor and compared with the Rust that replaces it.
            let nombres = vec![ruta.to_string_lossy().to_string()];
            etapa_nativas_por_nombre(&nombres, &mut informe);
        }
        Tipo::Zip => {
            let entradas = entradas_zip(&datos);
            informe.anota(
                "zip",
                "entries".to_string(),
                format!("{} entries: {}", entradas.len(), entradas.join(", ")),
            );
        }
        Tipo::Texto | Tipo::Desconocido => {
            informe.anota(
                "input",
                "nothing to analyze".to_string(),
                "the type is text or unknown: the pipeline only analyzes Android artifacts",
            );
        }
    }
    Ok(informe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_types_are_detected_by_their_magic() {
        assert_eq!(detectar(b"dex\n035\0", "x.dex"), Tipo::Dex);
        assert_eq!(detectar(b"oat\n064\0", "x.odex"), Tipo::Oat);
        assert_eq!(detectar(b"vdex001\0", "x.vdex"), Tipo::Vdex);
        assert_eq!(detectar(b"art\n064\0", "x.art"), Tipo::Art);
        assert_eq!(detectar(b"\x7fELF\x02\x01\x01\x00", "x.so"), Tipo::Elf);
        assert_eq!(detectar(b"hello world\n", "x.txt"), Tipo::Texto);
        assert_eq!(detectar(&[0u8, 159, 146, 150], "x.bin"), Tipo::Desconocido);
    }

    /// A local header of a ZIP entry (stored, empty).  The header is 30
    /// bytes long and the length of the name is at the offset 26.
    fn cabecera_zip(nombre: &str) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(b"PK\x03\x04");
        // version (2), flags (2), method (2), time (2), date (2), crc (4),
        // compressed size (4), uncompressed size (4).
        v.extend_from_slice(&[
            20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ]);
        v.extend_from_slice(&(nombre.len() as u16).to_le_bytes());
        v.extend_from_slice(&[0, 0]); // the length of the extra field
        v.extend_from_slice(nombre.as_bytes());
        v
    }

    #[test]
    fn a_zip_with_classes_dex_is_a_jar_and_with_a_manifest_an_apk() {
        let jar = cabecera_zip("classes.dex");
        assert_eq!(detectar(&jar, "x.jar"), Tipo::Jar);
        let mut apk = cabecera_zip("classes.dex");
        apk.extend_from_slice(&cabecera_zip("AndroidManifest.xml"));
        assert_eq!(detectar(&apk, "x.apk"), Tipo::Apk);
    }

    #[test]
    fn the_report_is_markdown_with_the_sha256() {
        let mut i = Informe {
            ruta: "x.dex".to_string(),
            tipo: "dex".to_string(),
            bytes: 10,
            sha256: "abc".to_string(),
            hallazgos: Vec::new(),
        };
        i.anota("dex", "parsed", "one | two");
        let md = i.markdown();
        assert!(md.contains("sha256: `abc`"));
        assert!(md.contains("| dex | parsed | one / two |"));
    }

    #[test]
    fn the_mcp_catalog_announces_the_pipeline_with_its_schema() {
        let defs = tool_definitions();
        let arr = defs.as_array().expect("the catalog must be an array");
        let t = arr
            .iter()
            .find(|d| d["name"].as_str() == Some("re_pipeline"))
            .expect("the catalog must announce re_pipeline");
        let props = t["inputSchema"]["properties"]
            .as_object()
            .expect("the tool must declare its properties");
        assert!(props.contains_key("ruta"), "the tool must declare `ruta`");
        assert!(
            props.contains_key("confirm"),
            "the tool must declare `confirm`: publishing to Drive needs it"
        );
    }
}

/// The MCP catalog of the pipeline: ONE tool that runs the whole chain.
pub fn tool_definitions() -> Value {
    json!([{
        "name": "re_pipeline",
        "description": "The native pipeline of reverse engineering of Android artifacts (DEX, APK, JAR, OAT, VDEX, ART, ELF): it detects the type of the input, parses the DEX, searches and decompiles the classes that match, and writes the report with the sha256 of the artifact. With publicar=true it writes the report under artifacts/re/, appends the line to artifacts/MANIFEST.ndjson and uploads it to Drive (it publishes to the cloud, so it needs confirm=true).",
        "inputSchema": {
            "type": "object",
            "properties": {
                "ruta": { "type": "string", "description": "Path of the artifact to analyze" },
                "buscar": { "type": "string", "description": "Text to search for in the classes and the strings of the DEX" },
                "publicar": { "type": "boolean", "default": false, "description": "Write the report, append the manifest line and upload it to Drive" },
                "confirm": { "type": "boolean", "default": false, "description": "Explicit confirmation to publish the report to Drive" }
            },
            "required": ["ruta"]
        }
    }])
}

/// The MCP arm of the pipeline: it analyzes the artifact and (only with an
/// explicit confirmation) publishes the report to Drive.
pub fn dispatch_mcp(args: &Value) -> Value {
    let ruta = args
        .get("ruta")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if ruta.is_empty() {
        return json!({
            "ok": false,
            "error": "missing_path",
            "hint": "the tool needs `ruta`: the path of the artifact to analyze"
        });
    }
    let buscar = args
        .get("buscar")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let want_publish = args
        .get("publicar")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let confirm = args
        .get("confirm")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let informe = match ejecutar(Path::new(ruta), buscar.as_deref()) {
        Ok(i) => i,
        Err(e) => {
            return json!({ "ok": false, "error": e });
        }
    };
    let mut out = json!({
        "ok": true,
        "ruta": informe.ruta,
        "tipo": informe.tipo,
        "bytes": informe.bytes,
        "sha256": informe.sha256,
        "hallazgos": informe.hallazgos.len(),
        "markdown": informe.markdown(),
    });
    if want_publish {
        if !confirm {
            out["ok"] = json!(false);
            out["error"] = json!("needs_confirm");
            out["hint"] = json!("publishing the report to Drive needs confirm=true");
            return out;
        }
        let sd = crate::state_dir::state_dir();
        match publicar(&informe, Some(sd.as_str())) {
            Ok(msg) => out["publicado"] = json!(msg),
            Err(e) => {
                out["ok"] = json!(false);
                out["error"] = json!(e);
            }
        }
    }
    out
}

/// The LAST stage: the report on disk, the manifest line, and the upload to Drive.
///
/// Everything is native: the report is written by this module, the manifest line
/// follows the artifact rule (path, sha256, bytes, producer, timestamp, reason,
/// forensic) and the upload uses the Drive client the daemon already has
/// (`drive_native::ensure_folder` + `drive_native::upload_path`), never a script.
///
/// `state_dir` is where `google_auth` reads the credential; without it the
/// report and the manifest are written and the upload is reported as skipped.
pub fn publicar(informe: &Informe, state_dir: Option<&str>) -> Result<String, String> {
    use std::io::Write;
    let corto = &informe.sha256[..informe.sha256.len().min(16)];
    let dir = Path::new("artifacts").join("re").join(corto);
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {}", dir.display(), e))?;
    let md = dir.join("informe.md");
    fs::write(&md, informe.markdown()).map_err(|e| format!("{}: {}", md.display(), e))?;
    let datos = fs::read(&md).map_err(|e| format!("{}: {}", md.display(), e))?;
    let sha = crate::apk_deobfuscator::sha256_hex(&datos);
    let mut linea = String::new();
    linea.push_str(&format!(
        "{{\"path\":\"{}\",\"sha256\":\"{}\",\"bytes\":{},\"producer\":\"md-re-pipeline\",\"inputs\":[{{\"path\":\"{}\",\"sha256\":\"{}\"}}],\"timestamp\":{},\"reason\":\"the report of the reverse engineering of an Android artifact ({})\",\"forensic\":true}}",
        md.display(),
        sha,
        datos.len(),
        informe.ruta.replace('"', "'"),
        informe.sha256,
        crate::google_auth::now_secs(),
        informe.tipo
    ));
    let manifiesto = Path::new("artifacts").join("MANIFEST.ndjson");
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&manifiesto)
        .map_err(|e| format!("{}: {}", manifiesto.display(), e))?;
    writeln!(f, "{linea}").map_err(|e| format!("{}: {}", manifiesto.display(), e))?;
    let mut salida = format!(
        "report {} ({} bytes), manifest line written",
        md.display(),
        datos.len()
    );
    if let Some(sd) = state_dir {
        match crate::drive_native::ensure_folder("MegaDaemon", "", Some(sd)) {
            Ok(raiz) => match crate::drive_native::ensure_folder("re", &raiz, Some(sd)) {
                Ok(carpeta) => {
                    match crate::drive_native::upload_path(&md, "informe.md", &carpeta, Some(sd)) {
                        Ok(subido) => {
                            salida.push_str(&format!("; uploaded to Drive (folder {carpeta})"))
                        }
                        Err(e) => salida.push_str(&format!("; the upload FAILED: {e}")),
                    }
                }
                Err(e) => salida.push_str(&format!("; the folder could not be created: {e}")),
            },
            Err(e) => salida.push_str(&format!("; Drive is not available: {e}")),
        }
    } else {
        salida.push_str(
            "; no state_dir: the upload is skipped (the report and the manifest are written)",
        );
    }
    Ok(salida)
}
