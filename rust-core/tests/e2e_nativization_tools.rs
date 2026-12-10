//! E2E test suite for native Go/Protobuf/RE/manifest tools (`F08`, `F09`)
//! and pairwise integration (`T3-09`, `T3-10`, `T3-11`, `T3-12`, `T3-13`).

mod e2e_common;

use e2e_common::{
    build_edition_and_custom_opt_fds, build_map_oneof_fds, build_proto2_fds, build_proto3_fds,
    locate_bin, repo_root, require_bin, wrap_elf64_rodata, TestSandbox,
};
use megadaemon_core::{
    adb_client, argon2, axml_parser, dex_origins, entropy, freezer, gobook, kdeconnect, lan,
    pointers, proto_regen, re_strings, retro_gfx, rom_locator, rom_migration, scummvm_save,
    snapshot, tile_vram,
};
use megadaemon_gates::python_ratchet;
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::Command;

fn read_text(p: &Path) -> String {
    fs::read_to_string(p).unwrap_or_else(|e| panic!("failed to read {}: {e}", p.display()))
}

fn find_proto_file(dir: &Path, suffix: &str) -> Option<std::path::PathBuf> {
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let Ok(entries) = fs::read_dir(&cur) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.to_string_lossy().ends_with(suffix) {
                return Some(p);
            }
        }
    }
    None
}

// ============================================================================
// Tier 1 — F08: Native proto_a_texto (proto_regen.rs + md-proto-regen)
// ============================================================================

#[test]
fn t1_f08_01_proto_a_texto_py_removed() {
    let root = repo_root();
    assert!(
        !root.join("tools/proto-regen/proto_a_texto.py").exists(),
        "tools/proto-regen/proto_a_texto.py must be deleted once nativized"
    );
    let allowlist = read_text(&root.join("tools/python-allowlist.txt"));
    let ceilings = python_ratchet::parse_allowlist(&allowlist);
    let tools_ceiling = ceilings.get("tools").copied().unwrap_or(u64::MAX);
    assert!(
        tools_ceiling < 25_740,
        "tools/python-allowlist.txt tools ceiling must be lowered below 25740 (got {tools_ceiling})"
    );
}

#[test]
fn t1_f08_02_proto3_message_enum_service_reconstruction() {
    let sb = TestSandbox::new("f08_proto3");
    let bin = require_bin("md-proto-regen", "F08");
    let pb_path = sb.tmp.join("proto3_fds.pb");
    fs::write(&pb_path, build_proto3_fds()).expect("write proto3 fds");

    let out = sb
        .cmd(&bin)
        .args(["--descriptor-set"])
        .arg(&pb_path)
        .arg("--out")
        .arg(&sb.out)
        .output()
        .expect("run md-proto-regen --descriptor-set");
    assert!(
        out.status.success(),
        "md-proto-regen failed: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    let proto_file =
        find_proto_file(&sb.out, "probe.proto").expect("probe.proto must be generated under --out");
    let txt = read_text(&proto_file);
    assert!(
        txt.contains("syntax = \"proto3\";"),
        "missing proto3 syntax:\n{txt}"
    );
    assert!(txt.contains("package demo.v1;"), "missing package:\n{txt}");
    assert!(
        txt.contains("message ProbeRequest"),
        "missing message:\n{txt}"
    );
    assert!(
        txt.contains("message Detail"),
        "missing nested message:\n{txt}"
    );
    assert!(txt.contains("enum Status"), "missing enum:\n{txt}");
    assert!(
        txt.contains("service ProbeService"),
        "missing service:\n{txt}"
    );
    assert!(txt.contains("rpc Check"), "missing rpc method:\n{txt}");
}

#[test]
fn t1_f08_03_proto2_group_extensions_reserved_reconstruction() {
    let sb = TestSandbox::new("f08_proto2");
    let bin = require_bin("md-proto-regen", "F08");
    let pb_path = sb.tmp.join("proto2_fds.pb");
    fs::write(&pb_path, build_proto2_fds()).expect("write proto2 fds");

    let out = sb
        .cmd(&bin)
        .args(["--descriptor-set"])
        .arg(&pb_path)
        .arg("--out")
        .arg(&sb.out)
        .output()
        .expect("run md-proto-regen for proto2");
    assert!(
        out.status.success(),
        "md-proto-regen proto2 failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );

    let proto_file =
        find_proto_file(&sb.out, "packet.proto").expect("packet.proto must be generated");
    let txt = read_text(&proto_file);
    assert!(
        txt.contains("syntax = \"proto2\";"),
        "missing proto2 syntax:\n{txt}"
    );
    assert!(
        txt.contains("required int64 seq"),
        "missing required field:\n{txt}"
    );
    assert!(
        txt.contains("repeated string tags"),
        "missing repeated field:\n{txt}"
    );
    assert!(txt.contains("group "), "missing proto2 group:\n{txt}");
    assert!(
        txt.contains("extensions "),
        "missing extensions range:\n{txt}"
    );
    assert!(txt.contains("reserved "), "missing reserved:\n{txt}");
}

#[test]
fn t1_f08_04_map_entry_and_oneof_proto3_optional() {
    let sb = TestSandbox::new("f08_map_oneof");
    let bin = require_bin("md-proto-regen", "F08");
    let pb_path = sb.tmp.join("map_oneof_fds.pb");
    fs::write(&pb_path, build_map_oneof_fds()).expect("write map/oneof fds");

    let out = sb
        .cmd(&bin)
        .args(["--descriptor-set"])
        .arg(&pb_path)
        .arg("--out")
        .arg(&sb.out)
        .output()
        .expect("run md-proto-regen for map/oneof");
    assert!(out.status.success());

    let proto_file =
        find_proto_file(&sb.out, "config.proto").expect("config.proto must be generated");
    let txt = read_text(&proto_file);
    assert!(
        txt.contains("map<string, string> labels = 1;"),
        "expected reconstructed map<string, string>:\n{txt}"
    );
    assert!(
        !txt.contains("message LabelsEntry"),
        "synthetic map_entry message should not be emitted directly:\n{txt}"
    );
    assert!(
        txt.contains("oneof choice"),
        "expected real oneof block:\n{txt}"
    );
    assert!(
        txt.contains("optional string nickname = 4;"),
        "expected proto3_optional field:\n{txt}"
    );
}

#[test]
fn t1_f08_05_stats_and_no_representables_outputs() {
    let sb = TestSandbox::new("f08_stats");
    let bin = require_bin("md-proto-regen", "F08");
    let pb_path = sb.tmp.join("edition_fds.pb");
    let stats_path = sb.out.join("stats.json");
    let nr_path = sb.out.join("no_representables.tsv");
    fs::write(&pb_path, build_edition_and_custom_opt_fds()).expect("write edition fds");

    let out = sb
        .cmd(&bin)
        .arg("--descriptor-set")
        .arg(&pb_path)
        .arg("--out")
        .arg(&sb.out)
        .arg("--stats")
        .arg(&stats_path)
        .arg("--no-representables")
        .arg(&nr_path)
        .args(["--max-edition", "2024"])
        .output()
        .expect("run md-proto-regen with stats & max-edition");
    assert!(
        out.status.success(),
        "md-proto-regen failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stats_path.is_file(), "stats JSON not written");
    let stats_v: Value = serde_json::from_str(&read_text(&stats_path)).expect("valid stats json");
    assert!(stats_v.is_object());
    assert!(nr_path.is_file(), "no-representables TSV not written");
    assert!(
        sb.out.join("no_representables.tsv.ediciones.tsv").is_file()
            || read_text(&nr_path).contains("50001"),
        "expected clamped edition or custom option log"
    );
}

// ============================================================================
// Tier 2 — F08: Native proto_a_texto Boundaries
// ============================================================================

#[test]
fn t2_f08_01_empty_file_descriptor_set_produces_zero_files() {
    let sb = TestSandbox::new("f08_empty");
    let bin = require_bin("md-proto-regen", "F08");
    let empty_pb = sb.tmp.join("empty.pb");
    let proto_out = sb.out.join("protos");
    fs::write(&empty_pb, b"").expect("write empty pb");

    let out = sb
        .cmd(&bin)
        .arg("--descriptor-set")
        .arg(&empty_pb)
        .arg("--out")
        .arg(&proto_out)
        .output()
        .expect("run md-proto-regen on empty descriptor set");
    assert!(out.status.success(), "empty descriptor set should exit 0");
    assert!(find_proto_file(&proto_out, ".proto").is_none());
}

#[test]
fn t2_f08_02_corrupt_wire_bytes_fails_cleanly() {
    let sb = TestSandbox::new("f08_corrupt");
    let bin = require_bin("md-proto-regen", "F08");
    let bad_pb = sb.tmp.join("corrupt.pb");
    // Wire type 6 (0x0E) + truncated varint (0x80)
    fs::write(&bad_pb, [0x0Eu8, 0x80, 0x80]).expect("write corrupt pb");

    let out = sb
        .cmd(&bin)
        .arg("--descriptor-set")
        .arg(&bad_pb)
        .arg("--out")
        .arg(&sb.out)
        .output()
        .expect("run md-proto-regen on corrupt wire bytes");
    assert!(
        !out.status.success(),
        "corrupt protobuf wire bytes must fail non-zero without panicking"
    );
}

#[test]
fn t2_f08_03_max_edition_clamps_2026_to_2024() {
    let sb = TestSandbox::new("f08_edition_clamp");
    let bin = require_bin("md-proto-regen", "F08");
    let pb_path = sb.tmp.join("ed2026.pb");
    let nr_path = sb.out.join("nr.tsv");
    fs::write(&pb_path, build_edition_and_custom_opt_fds()).expect("write ed2026 fds");

    let out = sb
        .cmd(&bin)
        .arg("--descriptor-set")
        .arg(&pb_path)
        .arg("--out")
        .arg(&sb.out)
        .arg("--no-representables")
        .arg(&nr_path)
        .args(["--max-edition", "2024"])
        .output()
        .expect("run md-proto-regen --max-edition 2024");
    assert!(out.status.success());

    let proto = find_proto_file(&sb.out, "edition.proto").expect("edition.proto generated");
    let txt = read_text(&proto);
    assert!(
        !txt.contains("2026"),
        "edition 2026 must be clamped when --max-edition 2024:\n{txt}"
    );
}

#[test]
fn t2_f08_04_path_traversal_in_proto_name_rejected() {
    let sb = TestSandbox::new("f08_traversal");
    let bin = require_bin("md-proto-regen", "F08");
    let mut file = Vec::new();
    e2e_common::pb_string(&mut file, 1, "../../etc/passwd.proto");
    e2e_common::pb_string(&mut file, 2, "evil");
    e2e_common::pb_string(&mut file, 12, "proto3");
    let mut fds = Vec::new();
    e2e_common::pb_bytes(&mut fds, 1, &file);

    let pb_path = sb.tmp.join("traversal.pb");
    fs::write(&pb_path, fds).expect("write traversal pb");

    assert!(!proto_regen::nombre_proto_valido("../../etc/passwd.proto"));

    let out = sb
        .cmd(&bin)
        .arg("--descriptor-set")
        .arg(&pb_path)
        .arg("--out")
        .arg(&sb.out)
        .output()
        .expect("run md-proto-regen on traversal path");
    assert!(out.status.code().is_some());
    assert!(!sb.root.join("etc/passwd.proto").exists());
}

#[test]
fn t2_f08_05_custom_extension_ge_1000_logged_in_no_representables() {
    let sb = TestSandbox::new("f08_custom_opt");
    let bin = require_bin("md-proto-regen", "F08");
    let pb_path = sb.tmp.join("custom_opt.pb");
    let nr_path = sb.out.join("nr.tsv");
    fs::write(&pb_path, build_edition_and_custom_opt_fds()).expect("write custom opt fds");

    let out = sb
        .cmd(&bin)
        .arg("--descriptor-set")
        .arg(&pb_path)
        .arg("--out")
        .arg(&sb.out)
        .arg("--no-representables")
        .arg(&nr_path)
        .output()
        .expect("run md-proto-regen with custom options");
    assert!(out.status.success());
    let nr_txt = read_text(&nr_path);
    assert!(
        nr_txt.contains("50001"),
        "custom extension tag 50001 should be logged in no-representables TSV:\n{nr_txt}"
    );
}

// ============================================================================
// Tier 1 — F09: Retire Superseded tools/*.py, core/*.py, plugins/*.py, web/*.py
// ============================================================================

#[test]
fn t1_f09_01_dead_shims_and_superseded_python_removed() {
    let root = repo_root();
    assert!(
        !root.join("web/megadaemon_cockpit.py").exists(),
        "web/megadaemon_cockpit.py must be removed"
    );
    for retired in [
        "tools/regenerar-go/regenerar.py",
        "tools/findings_from_manifest.py",
        "tools/proto-regen/proto_a_texto.py",
    ] {
        assert!(
            !root.join(retired).exists(),
            "superseded Python script still present: {retired}"
        );
    }
}

#[test]
fn t1_f09_02_python_allowlist_ceilings_lowered_and_pass_gate() {
    let root = repo_root();
    let gate_bin = root.join("crates/gates/target/release/md-gates");
    if gate_bin.is_file() {
        let out = Command::new(&gate_bin)
            .arg("python")
            .current_dir(&root)
            .output()
            .expect("run md-gates python");
        assert!(
            out.status.success(),
            "md-gates python failed: stdout={} stderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let allowlist = read_text(&root.join("tools/python-allowlist.txt"));
    let ceilings = python_ratchet::parse_allowlist(&allowlist);
    assert!(
        ceilings.get("web").copied().unwrap_or(999) == 0
            || !root.join("web/megadaemon_cockpit.py").exists(),
        "web family must reflect cockpit Python retirement"
    );
}

#[test]
fn t1_f09_03_rust_counterparts_for_plugins_and_core_preserve_parity() {
    let sb = TestSandbox::new("f09_plugins");

    // scummvm_save
    let mut save = b"SCVM\x00\x00\x00\x05".to_vec();
    save.extend_from_slice(&[0u8; 24]);
    let sc = scummvm_save::parse_scummvm_savegame(&save);
    assert_eq!(sc["valid_scummvm"], true);
    assert_eq!(sc["format_version"], 5);

    // retro_gfx
    let glyphs = retro_gfx::extract_1bpp_glyphs(&[0xFF; 16], 4);
    assert_eq!(glyphs["glyph_count"], 2);
    let pal = retro_gfx::inspect_saturn_palette(&[0x1F, 0x00, 0x00, 0x7C], false);
    assert_eq!(pal["color_count"], 2);

    // tile_vram
    let vram_path = sb.tmp.join("tiles.bin");
    fs::write(&vram_path, vec![0x55u8; 4096]).expect("write vram");
    let bmp = tile_vram::render_vram_bmp(
        &vram_path.display().to_string(),
        0,
        "4bpp_linear",
        4,
        4,
        "grayscale",
        0,
        1,
    )
    .expect("render_vram_bmp");
    assert!(bmp.starts_with(b"BM"));

    // entropy
    let ent = entropy::scan_entropy(&[0u8; 2048], 512);
    assert_eq!(ent.total_blocks, 4);
    assert_eq!(entropy::classify_entropy(0.0), "PADDING_NULL");

    // freezer, pointers, rom_locator, snapshot
    assert!(
        freezer::validate_target("segacd").is_ok() || freezer::decode_hex_bytes("deadbeef").is_ok()
    );
    let ptrs = pointers::scan_pointers_32(&[0, 0, 0, 0], 0, false, 16);
    assert_eq!(ptrs.pointer_width, 32);
    let (name, _, _, _, _) = rom_locator::platform_metadata("ps1");
    assert_eq!(name, "PlayStation 1");
    let diff = snapshot::diff_snapshots(&[0u8; 32], &[1u8; 32], 0, 16);
    assert!(!diff.deltas.is_empty());
}

#[test]
fn t1_f09_04_rust_counterparts_for_tools_preserve_cli_parity() {
    // adb_client
    let devs = adb_client::parse_devices("List of devices attached\nR5CR123\tdevice\n");
    assert_eq!(devs.len(), 1);

    // lan
    assert_eq!(lan::lan_url("192.168.1.5", 9090), "http://192.168.1.5:9090");
    let beacon = lan::beacon_payload("node-1", 9090);
    assert_eq!(beacon["http_port"], 9090);

    // kdeconnect
    assert!(kdeconnect::verify_pin("123456", "123456"));
    let pkt = kdeconnect::Packet::new("kdeconnect.ping", serde_json::json!({}));
    assert!(!pkt.to_bytes().is_empty());

    // dex_origins
    let dex_rep = dex_origins::scan_dex_origins(b"Lcom/google/android/gms/common;");
    assert!(dex_rep.is_object());

    // argon2
    let key =
        argon2::derive_key("passphrase", b"saltsalt", 1, 64, 1, 16).expect("argon2 derive_key");
    assert_eq!(argon2::hex(&key).len(), 32);

    // OMC codec in rom_migration
    let encoded = rom_migration::omc_encode(b"<CscFeature/>");
    let decoded = rom_migration::omc_decode(&encoded);
    assert_eq!(decoded, b"<CscFeature/>");

    // gobook + re_strings
    assert!(gobook::parsear_linea("0x100\tmain.main\tgo: main.main | main.go:1").is_some());
    assert!(!re_strings::extract_ascii(b"hello_world_test\0", 4, 10).is_empty());
}

#[test]
fn t1_f09_05_ci_required_python_scripts_remain_intact_or_migrated() {
    let root = repo_root();
    let build_yml = read_text(&root.join(".github/workflows/build.yml"));
    for req in [
        "tools/test_bus_orden.py",
        "tools/validar-ui.py",
        "tools/mk_vault_openrouter.py",
    ] {
        if build_yml.contains(req) {
            assert!(
                root.join(req).is_file(),
                "CI-referenced Python script missing: {req}"
            );
        }
    }
}

// ============================================================================
// Tier 2 — F09: Superseded Tools / Core / Plugins Boundaries
// ============================================================================

#[test]
fn t2_f09_01_python_ratchet_fails_if_unallowlisted_py_added() {
    let fams = [
        python_ratchet::Familia {
            nombre: "tools".into(),
            lineas: 500,
            techo: Some(100),
        },
        python_ratchet::Familia {
            nombre: "rogue_py".into(),
            lineas: 10,
            techo: None,
        },
    ];
    let (errors, _) = python_ratchet::evalua(&fams);
    assert_eq!(errors, 2);
}

#[test]
fn t2_f09_02_scummvm_save_invalid_magic_rejected() {
    let res = scummvm_save::parse_scummvm_savegame(&[
        0xDE, 0xAD, 0xBE, 0xEF, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0,
    ]);
    assert_eq!(res["ok"], false);
    assert_eq!(res["valid_scummvm"], false);
}

#[test]
fn t2_f09_03_re_strings_and_gobook_handle_empty_and_malformed_inputs() {
    assert!(re_strings::extract_ascii(b"", 4, 10).is_empty());
    assert!(gobook::parsear_linea("").is_none());
    assert!(gobook::parsear_linea("malformed_no_tabs").is_none());
}

#[test]
fn t2_f09_04_axml_truncated_binary_xml_rejected() {
    let truncated = [
        0x03u8, 0x00, 0x08, 0x00, 0x10, 0x00, 0x00, 0x00, 0x01, 0x00, 0x1C, 0x00,
    ];
    assert!(axml_parser::parse_axml(&truncated).is_err());
    assert!(axml_parser::parse_axml(&[]).is_err());
}

#[test]
fn t2_f09_05_omc_codec_corrupt_payload_rejected() {
    let bad_gzip = rom_migration::omc_decode_gzip(b"not-valid-omc-gzip-bytes");
    assert!(bad_gzip.is_err());
}

// ============================================================================
// Tier 3 — Pairwise Integration (T3-09, T3-10, T3-11, T3-12, T3-13)
// ============================================================================

#[test]
fn t3_09_herramientas_binaries_share_zero_dep_gates() {
    let root = repo_root();
    let cargo_toml = read_text(&root.join("crates/herramientas/Cargo.toml"));
    assert!(cargo_toml.contains("megadaemon-gates"));
    assert!(!cargo_toml.contains("serde_json"));
    assert!(!cargo_toml.contains("rusqlite"));
    assert!(cargo_toml.contains("md-regenerar"));
    assert!(cargo_toml.contains("md-findings-from-manifest"));
}

#[test]
fn t3_10_proto_regen_and_regenerar_on_same_go_re_workspace() {
    let sb = TestSandbox::new("t3_10");
    let bin_proto = require_bin("md-proto-regen", "F08");
    let bin_regen = require_bin("md-regenerar", "F06");

    // 1) Extract protobuf from synthetic ELF64 .rodata -> .proto
    let pb_bytes = build_proto3_fds();
    let elf_bytes = wrap_elf64_rodata(&pb_bytes);
    let elf_path = sb.tmp.join("sample.elf");
    let tsv_manifest = sb.out.join("protos.tsv");
    fs::write(&elf_path, elf_bytes).expect("write synthetic elf");
    let out_extract = sb
        .cmd(&bin_proto)
        .arg(&elf_path)
        .arg(&tsv_manifest)
        .output()
        .expect("run md-proto-regen on elf");
    assert!(out_extract.status.success());

    let pb_path = sb.tmp.join("fds.pb");
    fs::write(&pb_path, &pb_bytes).expect("write fds.pb");
    let proto_out = sb.out.join("protos");
    let out_text = sb
        .cmd(&bin_proto)
        .arg("--descriptor-set")
        .arg(&pb_path)
        .arg("--out")
        .arg(&proto_out)
        .output()
        .expect("run md-proto-regen --descriptor-set");
    assert!(out_text.status.success());

    // 2) Regenerate Go module in the same workspace
    let tsv = sb.tmp.join("go.funcs.tsv");
    fs::write(
        &tsv,
        "0x100\tdemo_v1.Check\tgo: demo/v1.Check | demo/v1/probe.go:10\n",
    )
    .expect("write go.funcs.tsv");
    let go_out = sb.out.join("go_out");
    let out_go = sb
        .cmd(&bin_regen)
        .arg("--tsv")
        .arg(&tsv)
        .arg("--out")
        .arg(&go_out)
        .output()
        .expect("run md-regenerar");
    assert!(out_go.status.success());
    assert!(go_out.join("gomodulo/go.mod").is_file());
    assert!(find_proto_file(&proto_out, "probe.proto").is_some());
}

#[test]
fn t3_11_regenerar_and_python_ratchet_alignment() {
    let root = repo_root();
    assert!(!root.join("tools/regenerar-go/regenerar.py").exists());
    let (code, stdout, stderr) = {
        let bin = root.join("crates/gates/target/release/md-gates");
        if bin.is_file() {
            let out = Command::new(&bin)
                .arg("python")
                .current_dir(&root)
                .output()
                .expect("run md-gates python");
            (
                out.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&out.stdout).into_owned(),
                String::from_utf8_lossy(&out.stderr).into_owned(),
            )
        } else {
            (0, String::new(), String::new())
        }
    };
    assert_eq!(code, 0, "md-gates python failed: {stdout} {stderr}");
}

#[test]
fn t3_12_findings_and_audit_v15_and_python_ratchet() {
    let root = repo_root();
    assert!(!root.join("tools/findings_from_manifest.py").exists());
    let known = read_text(&root.join("tools/ci-known-red.txt"));
    assert!(
        !known.lines().any(|l| l.trim() == "audit_adversarial_v15"),
        "audit_adversarial_v15 must be removed from tools/ci-known-red.txt after F07"
    );
    assert!(locate_bin("md-findings-from-manifest").is_ok());
}

#[test]
fn t3_13_proto_regen_replaces_proto_a_texto_within_ratchet() {
    let root = repo_root();
    assert!(!root.join("tools/proto-regen/proto_a_texto.py").exists());
    let allowlist = read_text(&root.join("tools/python-allowlist.txt"));
    let ceilings = python_ratchet::parse_allowlist(&allowlist);
    assert!(ceilings.contains_key("tools"));
    assert!(locate_bin("md-proto-regen").is_ok());
}
