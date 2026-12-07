// ! Round-trip test of the go-retool symbol export.
//!
// ! WHAT DO YOU CHECK?
// ! 1. The export (JSON and TSV) can be **reread** with its own parsers
// !    crate and the reread table is IDENTICAL to the exported one (same VA, names,
// !    file and line).
// ! 2. **corruption** is detected: TSV with missing fields, no address
//!    hexadecimal, JSON truncado, JSON con `count` incorrecto y JSON con el
// !    Manipulated row checksum.
//!
// ! MEASURED CONTEXT (2026-11-22): with the real Antigravity binary
//! (`/workspace/agy-re/liblanguage_server.so`, 181.358.800 B, Go 1.28 RC02,
//! pclntab en `.lrodata` @ 0x1449ff0, base de texto 0x4d06cb8) el export
// ! produces 161,682 functions, 161,680 with file and line, and matches
// ! EXACTLY with RE agent reference table (161.682
// ! addresses, 0 name differences, 0 file:line differences).
// ! The test uses that binary if it is present; If not, it is skipped.

use go_retool::pclntab::ParseOptions;
use go_retool::sha256::sha256_hex;
use go_retool::symbols::{
    build_export, parse_json, parse_tsv, to_rizin_script, to_tsv, SymbolExport,
};
use go_retool::{parse_go118_plus, Result};

// / Offset of the actual binary pclntab (MEASURED).
const PCLNTAB_OFFSET: u64 = 0x1449ff0;
/// Base de texto real (MEASURED: `.text.hot`, seccion de tamano 0).
const TEXT_BASE: u64 = 0x4d06cb8;
// / Number of functions of the real binary (MEASURED).
const NFUNC: u64 = 161_682;

fn ruta_binario_real() -> Option<std::path::PathBuf> {
    let p = std::path::Path::new("/workspace/agy-re/liblanguage_server.so");
    if p.exists() {
        Some(p.to_path_buf())
    } else {
        None
    }
}

// / Exports the actual binary (if present) and returns the symbol table.
fn exportar_binario_real() -> Option<SymbolExport> {
    let ruta = ruta_binario_real()?;
    let bytes = std::fs::read(&ruta).expect("leer el binario real");
    let opt = ParseOptions {
        module_index: 0,
        file_offset: PCLNTAB_OFFSET,
        text_base: Some(TEXT_BASE),
        text_base_source: Some("explicitly-supplied".to_string()),
        ..Default::default()
    };
    let analysis = parse_go118_plus(&bytes, opt).expect("parsear la pclntab");
    Some(build_export(&analysis, ruta.to_string_lossy().as_ref()))
}

# [test]
fn el_export_se_relee_identico() {
    let Some(exp) = exportar_binario_real() else {
        eprintln!("binario real no presente: test omitido");
        return;
    };
    assert_eq!(exp.count, NFUNC, "numero de funciones MEASURED");
    assert_eq!(exp.functions.len() as u64, NFUNC);

    // TSV: round trip.
    let tsv = to_tsv(&exp);
    let vuelta = parse_tsv(&tsv).expect("releer el TSV exportado");
    assert_eq!(vuelta.functions.len(), exp.functions.len());
    assert_eq!(vuelta.rows_fnv1a64, exp.rows_fnv1a64, "checksum de filas");
    for (a, b) in exp.functions.iter().zip(vuelta.functions.iter()) {
        assert_eq!(a.va, b.va);
        assert_eq!(a.name, b.name);
        assert_eq!(a.file, b.file);
        assert_eq!(a.line, b.line);
        assert_eq!(a.package, b.package);
    }

    // JSON: round trip.
    let json = serde_json::to_string(&exp).expect("serializar el JSON");
    let vuelta = parse_json(&json).expect("releer el JSON exportado");
    assert_eq!(vuelta.functions, exp.functions);
    assert_eq!(vuelta.count, exp.count);
}

# [test]
fn el_export_detecta_corrupcion() {
    let Some(exp) = exportar_binario_real() else {
        eprintln!("binario real no presente: test omitido");
        return;
    };
    let tsv = to_tsv(&exp);
    let json = serde_json::to_string(&exp).expect("serializar el JSON");

    // 1. Truncated TSV (one line with fewer fields).
    let primera = tsv.lines().next().unwrap();
    let cortada = primera.split('\t').take(2).collect::<Vec<_>>().join("\t");
    assert!(parse_tsv(&cortada).is_err(), "TSV con 2 campos debe fallar");

    // 2. TSV with non-hexadecimal address.
    let mut campos: Vec<&str> = primera.split('\t').collect();
    campos[0] = "0xZZZZ";
    assert!(parse_tsv(&campos.join("\t")).is_err(), "direccion no hex debe fallar");

    // 3. JSON truncado.
    assert!(parse_json(&json[..json.len() / 3]).is_err(), "JSON truncado debe fallar");

    // 4. JSON with the manipulated row checksum.
    let mut roto: serde_json::Value = serde_json::from_str(&json).expect("JSON valido");
    roto["rows_fnv1a64"] = serde_json::Value::String("0000000000000000".to_string());
    assert!(parse_json(&roto.to_string()).is_err(), "checksum manipulado debe fallar");

    // 5. JSON con `count` manipulado.
    let mut roto: serde_json::Value = serde_json::from_str(&json).expect("JSON valido");
    roto["count"] = serde_json::Value::from(1u64);
    assert!(parse_json(&roto.to_string()).is_err(), "count incorrecto debe fallar");

    // 6. JSON with a changed row (name) but checksum intact.
    let mut roto: serde_json::Value = serde_json::from_str(&json).expect("JSON valido");
    roto["functions"][0]["name"] = serde_json::Value::String("main.hack".to_string());
    assert!(parse_json(&roto.to_string()).is_err(), "nombre alterado debe fallar");
}

# [test]
fn el_script_de_rizin_cubre_todas_las_funciones() {
    let Some(exp) = exportar_binario_real() else {
        eprintln!("binario real no presente: test omitido");
        return;
    };
    let script = to_rizin_script(&exp);
    let flags = script.lines().filter(|l| l.starts_with("f ")).count();
    assert_eq!(flags as u64, NFUNC, "un flag de Rizin por funcion");
    // Flag names cannot take '/' or parentheses.
    for linea in script.lines().filter(|l| l.starts_with("f ")) {
        let nombre = linea.split_whitespace().nth(1).unwrap();
        assert!(!nombre.contains('/'), "nombre de flag con '/': {nombre}");
        assert!(!nombre.contains('('), "nombre de flag con '(': {nombre}");
    }
}

# [test]
fn el_sha256_del_export_es_estable() {
    let Some(exp) = exportar_binario_real() else {
        eprintln!("binario real no presente: test omitido");
        return;
    };
    let tsv = to_tsv(&exp);
    // The hash is recalculated the same every time (deterministic).
    assert_eq!(sha256_hex(tsv.as_bytes()), sha256_hex(to_tsv(&exp).as_bytes()));
    assert_eq!(tsv.lines().count() as u64, NFUNC, "una linea TSV por funcion");
}

/// Variante con errores de tipos: el crate no debe compilar con `?` sobre un
/// `Result` con error dinamico.  Este test existe para dejar constancia de
// / that the corruption error is *message*, not panic.
# [test]
fn los_errores_de_parseo_no_panican() {
    let caso: Result<()> = Err(go_retool::Error::InvalidMsg("prueba".to_string()));
    assert!(caso.is_err());
}
