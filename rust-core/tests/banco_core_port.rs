//! The test bank of the port of `core/` (2026-12-07).
//!
//! It exercises the port from the OUTSIDE (the public API of the crate), the
//! same way the other banks of `rust-core/tests` do: the modules are
//! used as a caller uses them, not as their own unit tests do.
//!
//! What it covers:
//!
//! * the JSON envelope of every capability (the `"ok"` and the `"error"`);
//! * the failure that must NOT look like a success;
//! * the dispatcher of the command line;
//! * the MCP tools of the port.

use std::path::{Path, PathBuf};

use serde_json::Value;

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("md-banco-core-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn is_ok(v: &Value) -> bool {
    v.get("ok").and_then(|x| x.as_bool()) == Some(true)
}

fn is_error(v: &Value) -> bool {
    v.get("ok").and_then(|x| x.as_bool()) == Some(false)
        && v.get("error").and_then(|e| e.get("code")).is_some()
}

#[test]
fn la_entropia_de_un_fichero_real_tiene_el_envoltorio() {
    let d = tmpdir("entropia");
    let path = d.join("datos.bin");
    let mut data = Vec::with_capacity(100_000);
    for i in 0..100_000u32 {
        data.push((i % 251) as u8);
    }
    std::fs::write(&path, &data).unwrap();
    let v = megadaemon_core::core_entropy::profile_file_json(
        &path,
        &megadaemon_core::core_entropy::Options::with_block_size(4096),
    );
    assert!(is_ok(&v), "the answer was {v}");
    assert_eq!(v["bytes_scanned"], 100_000);
    assert!(v["global_entropy"].as_f64().unwrap() > 7.0);
    assert!(v["blocks_total"].as_u64().unwrap() >= 24);
    assert!(v["chi_square"].as_f64().is_some());
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn un_fichero_que_no_existe_es_un_error_y_no_un_exito() {
    let v = megadaemon_core::core_entropy::profile_file_json(
        Path::new("/no/existe/este/fichero"),
        &megadaemon_core::core_entropy::Options::default(),
    );
    assert!(is_error(&v), "the answer was {v}");
    assert_eq!(v["error"]["code"], "not_found");
}

#[test]
fn el_minero_de_punteros_encuentra_la_tabla() {
    let d = tmpdir("punteros");
    let path = d.join("rom.bin");
    let mut blob = vec![0u8; 0x400];
    for (i, p) in [0x0380u16, 0x0386, 0x038C, 0x0392].iter().enumerate() {
        blob[i * 2..i * 2 + 2].copy_from_slice(&p.to_le_bytes());
    }
    blob[0x380..0x384].copy_from_slice(b"HOLA");
    blob[0x386..0x38B].copy_from_slice(b"MUNDO");
    blob[0x38C..0x390].copy_from_slice(b"OTRO");
    blob[0x392..0x397].copy_from_slice(b"FINAL");
    std::fs::write(&path, &blob).unwrap();

    let mut opts = megadaemon_core::core_pointers::PointerOptions::default();
    opts.width = megadaemon_core::core_pointers::Width::Bits16;
    opts.profile = megadaemon_core::core_pointers::Profile::Relative;
    let v = megadaemon_core::core_pointers::scan_file_json(&path, &opts);
    assert!(is_ok(&v), "the answer was {v}");
    assert_eq!(v["tables_found"], 1);
    let tables = v["pointer_tables"].as_array().unwrap();
    assert_eq!(tables[0]["count"], 4);
    let refs = tables[0]["cross_refs"].as_array().unwrap();
    assert!(refs.iter().any(|r| r == "HOLA"));
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn el_diff_de_dos_snapshots_agrupa_las_regiones() {
    let d = tmpdir("diff");
    let a = d.join("a.bin");
    let b = d.join("b.bin");
    let mut buf_a = vec![0u8; 4096];
    let mut buf_b = buf_a.clone();
    buf_b[100..110].fill(1);
    buf_b[2048] = 9;
    std::fs::write(&a, &buf_a).unwrap();
    std::fs::write(&b, &buf_b).unwrap();
    let v = megadaemon_core::core_snapshot::diff_files_json(&a, &b, 0x8000_0000, 64);
    assert!(is_ok(&v), "the answer was {v}");
    assert_eq!(v["changed_bytes"], 11);
    assert_eq!(v["regions_found"], 2);
    assert_eq!(v["regions"][0]["offset"], 100);
    // MEASURED (2026-12-12, the merge): the literal does not fit the i32 that
    // the compiler infers for an untyped integer (0x8000_0064 = 2147483748);
    // the address of the region is a u64.
    assert_eq!(v["regions"][0]["address"], 0x8000_0064u64);
    assert_eq!(v["regions"][1]["offset"], 2048);
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn el_desempaquetador_del_d88_verifica_los_sectores() {
    let d = tmpdir("d88");
    let path = d.join("disco.d88");
    let mut img = vec![0u8; 0x400];
    img[..6].copy_from_slice(b"BANCO\x00");
    img[0x20..0x24].copy_from_slice(&0x100u32.to_le_bytes());
    let mut hdr = [0u8; 16];
    hdr[2] = 1;
    hdr[3] = 1;
    hdr[4..6].copy_from_slice(&256u16.to_le_bytes());
    hdr[14..16].copy_from_slice(&256u16.to_le_bytes());
    let data: Vec<u8> = (0..256u16).map(|i| i as u8).collect();
    hdr[9] = data.iter().fold(0u8, |a, &b| a.wrapping_add(b));
    img[0x100..0x110].copy_from_slice(&hdr);
    img[0x110..0x210].copy_from_slice(&data);
    std::fs::write(&path, &img).unwrap();

    let out = d.join("out");
    let opts = megadaemon_core::core_dump::DumpOptions::with_out_dir(&out);
    let v = megadaemon_core::core_dump::dump_json("pc88", &path, &opts);
    assert!(is_ok(&v), "the answer was {v}");
    assert_eq!(v["sectors_extracted"], 1);
    assert_eq!(v["crc_errors"], 0);
    assert!(out.join("pc88_linear.img").exists());
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn el_deenmarcado_cd_saca_el_iso_limpio() {
    let d = tmpdir("cd");
    let path = d.join("track.bin");
    let mut track = vec![0u8; 2352 * 3];
    for s in 0..3usize {
        track[s * 2352 + 16..s * 2352 + 16 + 2048].fill((s + 1) as u8);
    }
    std::fs::write(&path, &track).unwrap();
    let out = d.join("out");
    let opts = megadaemon_core::core_dump::DumpOptions::with_out_dir(&out);
    let v = megadaemon_core::core_dump::dump_json("pce", &path, &opts);
    assert!(is_ok(&v), "the answer was {v}");
    assert_eq!(v["sectors_extracted"], 3);
    let iso = std::fs::read(out.join("pce_mode1_clean.iso")).unwrap();
    assert_eq!(iso.len(), 6144);
    assert_eq!(iso[4096], 3);
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn el_despachador_de_la_linea_de_comandos_responde() {
    let d = tmpdir("cli");
    let path = d.join("datos.bin");
    std::fs::write(&path, vec![0u8; 8192]).unwrap();
    let code = megadaemon_core::core_cli::dispatch(&[
        "entropy".to_string(),
        path.display().to_string(),
    ]);
    assert_eq!(code, Some(0));
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn el_despachador_rechaza_lo_que_no_es_suyo() {
    assert!(megadaemon_core::core_cli::dispatch(&["cockpit".to_string()]).is_none());
}

#[test]
fn las_herramientas_mcp_del_puerto_responden() {
    let d = tmpdir("mcp");
    let path = d.join("datos.bin");
    std::fs::write(&path, vec![0x41u8; 4096]).unwrap();
    let args = serde_json::json!({"path": path.display().to_string()});
    let v = megadaemon_core::core_cli::handle_mcp_call("core_entropy", &args).unwrap();
    assert!(is_ok(&v), "the answer was {v}");
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn la_auditoria_dice_que_falta_lo_que_falta() {
    let d = tmpdir("audit");
    let v = megadaemon_core::core_cli::handle_mcp_call(
        "core_audit",
        &serde_json::json!({"root": d.display().to_string()}),
    )
    .unwrap();
    assert!(is_ok(&v), "the answer was {v}");
    assert_eq!(v["assets_present"], 0);
    assert!(v["assets"].as_array().unwrap().len() >= 6);
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn la_gestion_de_privilegios_dice_lo_que_sabe() {
    let v = megadaemon_core::core_privileges::detect_json();
    assert!(is_ok(&v), "the answer was {v}");
    assert!(v["escalation"].as_str().is_some());
    assert!(!v["escalation_reason"].as_str().unwrap().is_empty());
}
