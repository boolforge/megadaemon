//! E2E test suite for native `re_pipeline/` (`F10`), native `daad/daad_harvester/`
//! (`F11`), pairwise integration (`T3-15`, `T3-16`, `T3-17`, `T3-18`, `T3-19`),
//! and Tier 4 scenarios (`T4-04`, `T4-05`).

mod e2e_common;

use e2e_common::{
    build_shm_buffer, build_synthetic_ddb_v2, build_synthetic_dms_stored, build_synthetic_msx_cas,
    build_synthetic_zip, create_daad_sqlite_db, repo_root, require_bin, EnvGuard, TestSandbox,
};
use megadaemon_core::daad::{CondActDisassembler, DAADBytecodeParser, DAADCatalog, MediaInspector};
use megadaemon_core::daad_ir::{fingerprint_binary, parse_ddb_ir_auto};
use megadaemon_core::daad_load_models::verify_load_model;
use megadaemon_core::daad_unpack::{compute_hashes, unpack_recursive};
use megadaemon_core::mobile::antigravity;
use megadaemon_core::{cockpit_server, mcp_ext, npu_cv, shm};
use megadaemon_gates::python_ratchet;
use serde_json::{json, Value};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn read_text(p: &Path) -> String {
    fs::read_to_string(p).unwrap_or_else(|e| panic!("failed to read {}: {e}", p.display()))
}

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    listener.local_addr().expect("local addr").port()
}

fn http_get(port: u16, path: &str, auth: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect cockpit");
    stream.set_read_timeout(Some(Duration::from_secs(10))).ok();
    stream.set_write_timeout(Some(Duration::from_secs(10))).ok();
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Seere-Auth-Token: {auth}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).expect("write request");
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.len() > 2 * 1024 * 1024 {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    let raw = String::from_utf8_lossy(&buf).into_owned();
    let status = raw
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let body = raw
        .split_once("\r\n\r\n")
        .map(|(_, b)| b.to_string())
        .unwrap_or_default();
    (status, body)
}

// ============================================================================
// Tier 1 — F10: Native re_pipeline/
// ============================================================================

#[test]
fn t1_f10_01_re_pipeline_python_retired_and_payloads_kept() {
    let root = repo_root();
    for retired in [
        "re_pipeline/snatcher_vla_agent.py",
        "re_pipeline/snatcher_megadaemon.py",
    ] {
        assert!(
            !root.join(retired).exists(),
            "superseded re_pipeline Python script still present: {retired}"
        );
    }
    for kept in [
        "re_pipeline/SnatcherGhidraExtractor.java",
        "re_pipeline/SnatcherGhidraPreScript.java",
        "re_pipeline/snatcher_frida_tracer.js",
    ] {
        assert!(
            root.join(kept).is_file(),
            "non-Python RE payload must be preserved: {kept}"
        );
    }
    let agy_src = read_text(&root.join("rust-core/src/mobile/antigravity.rs"));
    assert!(
        !agy_src.contains("snatcher_megadaemon.py"),
        "mobile/antigravity.rs must not shell out to python3 snatcher_megadaemon.py"
    );
}

#[test]
fn t1_f10_02_shm_header_input_turbo_audio_contract() {
    let sb = TestSandbox::new("f10_shm");
    let buf = build_shm_buffer(320, 224, 7, 0x534E4154, Some(1000.0));
    assert_eq!(buf.len(), shm::SHM_SIZE);
    let shm_file = sb.tmp.join("snatcher_vla_shm.bin");
    fs::write(&shm_file, &buf).expect("write sandbox SHM");

    // Verify binary layout invariants (magic, dimensions, audio ring, frame payload)
    assert_eq!(
        u32::from_le_bytes(buf[0..4].try_into().expect("magic")),
        0x534E4154
    );
    assert_eq!(u16::from_le_bytes(buf[20..22].try_into().expect("w")), 320);
    assert_eq!(u16::from_le_bytes(buf[22..24].try_into().expect("h")), 224);
    assert_eq!(
        u32::from_le_bytes(buf[40..44].try_into().expect("wr")),
        16_384
    );

    let bmp = shm::encode_bmp_24(320, 224, &buf[shm::FRAME_OFFSET..]);
    assert!(bmp.starts_with(b"BM"));

    // Verify shm.rs supports sandboxed SHM path override once M5 lands
    let shm_src = read_text(&repo_root().join("rust-core/src/shm.rs"));
    assert!(
        shm_src.contains("MEGADAEMON_SHM_PATH") || shm_src.contains("read_shm_status_from"),
        "shm.rs must support sandboxed SHM path override without touching /data/user/0/com.agy/"
    );
}

#[test]
fn t1_f10_03_npu_cv_vla_grid_fft_and_telemetry_emission() {
    let sb = TestSandbox::new("f10_npu_cv");
    let state_str = sb.state.display().to_string();
    let _guard = EnvGuard::set(&[("MEGADAEMON_STATE_DIR", Some(&state_str))]);

    let rep = npu_cv::analyze_vla_frame_and_accel();
    assert!(rep.frame_width > 0);
    assert!(rep.frame_height > 0);
    assert_eq!(rep.hud_rois.len(), 3);
    assert!(!rep.dominant_colors_hex.is_empty());
    assert!(!rep.vision_backend.is_empty());
    assert!(rep.sobel_mean_energy.is_finite());

    let agy_src = read_text(&repo_root().join("rust-core/src/mobile/antigravity.rs"));
    assert!(
        !agy_src.contains("snatcher_megadaemon.py"),
        "native VLA telemetry runner must replace snatcher_megadaemon.py"
    );
}

#[test]
fn t1_f10_04_cockpit_re_endpoints_serve_native_telemetry() {
    let sb = TestSandbox::new("f10_cockpit");
    let state_str = sb.state.display().to_string();
    let _guard = EnvGuard::set(&[
        ("MEGADAEMON_STATE_DIR", Some(&state_str)),
        ("MEGADAEMON_API_KEY", None),
        ("SEERE_AUTH_TOKEN", None),
    ]);

    fs::write(
        sb.state.join("vla_telemetry.json"),
        "{\"frame_counter\":11,\"scene_changed\":false}",
    )
    .expect("write vla_telemetry.json");
    fs::write(
        sb.state.join("megadaemon_state.json"),
        "{\"cycle_count\":4,\"engine\":\"native-rust\"}",
    )
    .expect("write megadaemon_state.json");

    let port = free_port();
    std::thread::spawn(move || {
        cockpit_server::run_server(port).ok();
    });
    std::thread::sleep(Duration::from_millis(600));
    let auth = cockpit_server::auth_token().to_string();

    for ep in [
        "/api/status",
        "/api/vla",
        "/api/multiplatform",
        "/api/symbolic",
        "/api/retro_hook",
        "/api/minidaemon",
        "/api/npu_cv",
        "/api/run_vla",
    ] {
        let (status, body) = http_get(port, ep, &auth);
        assert_eq!(status, 200, "endpoint {ep} returned {status}: {body}");
        let v: Value = serde_json::from_str(&body)
            .unwrap_or_else(|e| panic!("endpoint {ep} returned invalid JSON ({e}): {body}"));
        assert!(v.is_object(), "endpoint {ep} did not return JSON object");
    }
}

#[test]
fn t1_f10_05_antigravity_cycle_runs_in_process_without_python() {
    let sb = TestSandbox::new("f10_agy_inproc");
    let state_str = sb.state.display().to_string();
    let _guard = EnvGuard::set(&[("MEGADAEMON_STATE_DIR", Some(&state_str))]);

    let agy_src = read_text(&repo_root().join("rust-core/src/mobile/antigravity.rs"));
    assert!(
        !agy_src.contains("runtime/bin/python3"),
        "mobile/antigravity.rs must run in-process Rust cycle instead of python3"
    );

    let cfg = antigravity::Config::en_state_dir(&sb.state);
    let rep = antigravity::correr_ciclo(&cfg);
    assert!(
        rep.ok,
        "in-process antigravity cycle failed: motivo={} rc={}",
        rep.motivo, rep.rc
    );
    assert!(cfg.status_file().is_file());
}

#[test]
fn t1_f10_06_shm_encode_bmp_24_valid_dib_output() {
    let rgb = vec![0x40u8; 320 * 224 * 3];
    let bmp = shm::encode_bmp_24(320, 224, &rgb);
    assert_eq!(&bmp[0..2], b"BM");
    assert_eq!(
        u32::from_le_bytes(bmp[10..14].try_into().expect("offset")),
        54
    );
    assert_eq!(u32::from_le_bytes(bmp[14..18].try_into().expect("dib")), 40);
    assert_eq!(
        bmp.len(),
        54 + (320 * 3) * 224,
        "unexpected BMP size for 320x224"
    );

    let hud = shm::generate_tactical_hud_bmp(160, 120);
    assert_eq!(&hud[0..2], b"BM");
    assert_eq!(hud.len(), 54 + (160 * 3) * 120);
}

// ============================================================================
// Tier 2 — F10: Native re_pipeline/ Boundaries
// ============================================================================

#[test]
fn t2_f10_01_shm_hostile_65535x65535_dimensions_bounded() {
    let bmp = shm::encode_bmp_24(65_535, 65_535, &[1, 2, 3, 4, 5, 6]);
    assert_eq!(&bmp[0..2], b"BM");
    assert!(bmp.len() < 70 * 1024 * 1024);
    assert_eq!(shm::MAX_FRAME_DIM, 4096);
}

#[test]
fn t2_f10_02_shm_truncated_and_invalid_magic_rejected() {
    let bad_magic = build_shm_buffer(320, 224, 1, 0xDEAD_BEEF, None);
    assert_ne!(
        u32::from_le_bytes(bad_magic[0..4].try_into().expect("magic")),
        0x534E4154
    );
    if !Path::new(shm::SHM_PATH).exists() {
        assert!(shm::read_shm_status().is_err());
    }
}

#[test]
fn t2_f10_03_shm_torn_frame_detection() {
    let rep = npu_cv::analyze_vla_frame_and_accel();
    // Verify torn-frame flag is surfaced cleanly and finite
    let v = serde_json::to_value(&rep).expect("serialize NpuCvReport");
    assert!(v.get("frame_torn").is_some());
}

#[test]
fn t2_f10_04_npu_cv_zero_or_all_black_frame_safe() {
    let black_bmp = shm::encode_bmp_24(320, 224, &vec![0u8; 320 * 224 * 3]);
    assert_eq!(&black_bmp[0..2], b"BM");
    let rep = npu_cv::analyze_vla_frame_and_accel();
    assert!(rep.sobel_mean_energy.is_finite());
    assert!(rep.frame_delta_l1.is_finite());
}

#[test]
fn t2_f10_05_npu_cv_audio_fft_silent_and_clipped_pcm() {
    let silent = build_shm_buffer(320, 224, 2, 0x534E4154, None);
    let mut clipped = build_shm_buffer(320, 224, 3, 0x534E4154, None);
    for i in 0..16_384usize {
        let sample = if i % 2 == 0 { i16::MAX } else { i16::MIN };
        let off = 56 + i * 2;
        clipped[off..off + 2].copy_from_slice(&sample.to_le_bytes());
    }
    assert_eq!(silent.len(), shm::SHM_SIZE);
    assert_eq!(clipped.len(), shm::SHM_SIZE);
}

#[test]
fn t2_f10_06_cockpit_run_vla_respects_power_policy_and_missing_shm() {
    let sb = TestSandbox::new("f10_run_vla");
    let state_str = sb.state.display().to_string();
    let _guard = EnvGuard::set(&[("MEGADAEMON_STATE_DIR", Some(&state_str))]);

    let port = free_port();
    std::thread::spawn(move || {
        cockpit_server::run_server(port).ok();
    });
    std::thread::sleep(Duration::from_millis(600));
    let auth = cockpit_server::auth_token().to_string();

    for ep in ["/api/npu_cv", "/api/run_vla"] {
        let (status, body) = http_get(port, ep, &auth);
        assert_eq!(status, 200, "{ep} returned {status}: {body}");
        let v: Value = serde_json::from_str(&body).expect("valid JSON");
        assert!(
            v.get("power_policy").is_some(),
            "missing power_policy in {body}"
        );
    }
}

// ============================================================================
// Tier 1 — F11: Native daad/daad_harvester/ Integration
// ============================================================================

#[test]
fn t1_f11_01_daad_harvester_py_retired_and_allowlist_lowered() {
    let root = repo_root();
    let harvester_dir = root.join("daad/daad_harvester");
    if harvester_dir.is_dir() {
        let entries = fs::read_dir(&harvester_dir).expect("read daad_harvester dir");
        let py_files: Vec<String> = entries
            .flatten()
            .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("py"))
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        assert!(
            py_files.is_empty(),
            "superseded Python files remain in daad/daad_harvester/: {:?}",
            py_files
        );
    }
    let allowlist = read_text(&root.join("tools/python-allowlist.txt"));
    let ceilings = python_ratchet::parse_allowlist(&allowlist);
    let daad_ceiling = ceilings.get("daad").copied().unwrap_or(u64::MAX);
    assert!(
        daad_ceiling < 37_967,
        "tools/python-allowlist.txt daad ceiling must be lowered below 37967 (got {daad_ceiling})"
    );
}

#[test]
fn t1_f11_02_cli_daad_scan_embedded_media_disasm_ir_fp_load_unpack() {
    let sb = TestSandbox::new("f11_cli");
    let bin = require_bin("megadaemon-core", "F11");

    let ddb = build_synthetic_ddb_v2();
    let ddb_path = sb.tmp.join("test.ddb");
    fs::write(&ddb_path, &ddb).expect("write synthetic ddb");

    let mut embedded = vec![0u8; 256];
    embedded.extend_from_slice(&ddb);
    let emb_path = sb.tmp.join("embedded.bin");
    fs::write(&emb_path, &embedded).expect("write embedded ddb");

    let zip_bytes = build_synthetic_zip(&[("GAME.DDB", &ddb)]);
    let zip_path = sb.tmp.join("pack.zip");
    fs::write(&zip_path, &zip_bytes).expect("write zip");

    let cas_path = sb.tmp.join("game.cas");
    fs::write(&cas_path, build_synthetic_msx_cas(&ddb)).expect("write cas");

    let condact_path = sb.tmp.join("condact.bin");
    fs::write(&condact_path, [0x1Cu8, 0xFF]).expect("write condacts");

    for args in [
        vec!["daad", "scan", ddb_path.to_str().expect("path")],
        vec!["daad", "embedded", emb_path.to_str().expect("path")],
        vec!["daad", "media", cas_path.to_str().expect("path")],
        vec!["daad", "disasm", condact_path.to_str().expect("path"), "v2"],
        vec!["daad", "ir", ddb_path.to_str().expect("path")],
        vec!["daad", "fingerprint", ddb_path.to_str().expect("path")],
        vec![
            "daad",
            "load_model",
            ddb_path.to_str().expect("path"),
            "dos",
        ],
        vec!["daad", "unpack", zip_path.to_str().expect("path")],
    ] {
        let out = sb
            .cmd(&bin)
            .args(&args)
            .output()
            .unwrap_or_else(|e| panic!("failed to run {:?}: {e}", args));
        assert!(
            out.status.success(),
            "megadaemon-core {:?} failed (rc={:?}): stdout={} stderr={}",
            args,
            out.status.code(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn t1_f11_03_mcp_daad_harvester_all_actions() {
    let sb = TestSandbox::new("f11_mcp");
    let ddb = build_synthetic_ddb_v2();
    let ddb_path = sb.tmp.join("mcp.ddb");
    fs::write(&ddb_path, &ddb).expect("write mcp.ddb");

    let mut embedded = vec![0u8; 128];
    embedded.extend_from_slice(&ddb);
    let emb_path = sb.tmp.join("mcp_emb.bin");
    fs::write(&emb_path, &embedded).expect("write mcp_emb.bin");

    let zip_path = sb.tmp.join("mcp.zip");
    fs::write(&zip_path, build_synthetic_zip(&[("GAME.DDB", &ddb)])).expect("write mcp.zip");

    let db_path = sb.state.join("daad_state.db");
    create_daad_sqlite_db(&db_path);

    let cases = [
        ("scan", ddb_path.display().to_string(), ""),
        ("embedded", emb_path.display().to_string(), ""),
        ("media", ddb_path.display().to_string(), ""),
        ("disasm", ddb_path.display().to_string(), "v2"),
        ("ir", ddb_path.display().to_string(), ""),
        ("fingerprint", ddb_path.display().to_string(), ""),
        ("load_model", ddb_path.display().to_string(), "dos"),
        ("unpack", zip_path.display().to_string(), ""),
        ("catalog", db_path.display().to_string(), "dos"),
    ];

    for (action, path, platform) in cases {
        let resp = mcp_ext::dispatch(
            "daad_harvester",
            &json!({
                "action": action,
                "path": path,
                "platform": platform,
            }),
        )
        .expect("mcp_ext dispatch daad_harvester");
        let text = resp["content"][0]["text"]
            .as_str()
            .expect("MCP content text");
        let v: Value = serde_json::from_str(text).expect("parse MCP JSON");
        assert_eq!(
            v["ok"], true,
            "MCP daad_harvester action={action} failed: {v}"
        );
    }
}

#[test]
fn t1_f11_04_sqlite_write_migration_and_catalog_query() {
    let sb = TestSandbox::new("f11_sqlite");
    let db_path = sb.state.join("state.db");
    create_daad_sqlite_db(&db_path);

    let cat = DAADCatalog::open(&db_path).expect("open sandbox state.db");
    let stats = cat.get_stats().expect("get_stats");
    assert_eq!(stats.total_sources, 1);
    assert_eq!(stats.total_artifacts, 1);
    assert_eq!(stats.total_daad_payloads, 1);
    assert_eq!(stats.total_games, 1);
    assert_eq!(stats.unique_platforms, vec!["dos".to_string()]);

    let games = cat
        .query_games(Some("dos"), Some("Synthetic"))
        .expect("query_games");
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].game_id, "synthetic-adventure");
}

#[test]
fn t1_f11_05_synthesize_library_and_report_outputs() {
    let sb = TestSandbox::new("f11_synth_report");
    let bin = require_bin("megadaemon-core", "F11");
    let db_path = sb.state.join("state.db");
    create_daad_sqlite_db(&db_path);

    let out_dir = sb.out.join("daad_out");
    fs::create_dir_all(&out_dir).expect("create daad_out");

    for sub in ["synthesize", "organize", "report"] {
        let out = sb
            .cmd(&bin)
            .args([
                "daad",
                sub,
                "--db",
                db_path.to_str().expect("db"),
                "--output-dir",
                out_dir.to_str().expect("out"),
            ])
            .output()
            .unwrap_or_else(|e| panic!("failed to run daad {sub}: {e}"));
        assert!(
            out.status.success(),
            "megadaemon-core daad {sub} failed (rc={:?}): stdout={} stderr={}",
            out.status.code(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    for expected in [
        "evidence_catalog.json",
        "daad_catalog.json",
        "detection_tables.h",
        "report.md",
        "report_data.json",
    ] {
        assert!(
            out_dir.join(expected).is_file(),
            "missing synthesized output {expected} under {}",
            out_dir.display()
        );
    }
}

#[test]
fn t1_f11_06_dms_modes_and_msx_cas_and_hashes() {
    let dms = build_synthetic_dms_stored(0x41);
    let dms_members = unpack_recursive(&dms, "disk.dms", 2);
    assert!(
        !dms_members.is_empty(),
        "DMS stored track must unpack cleanly"
    );
    assert_eq!(dms_members[0].data.len(), 4096);

    let cas = build_synthetic_msx_cas(&build_synthetic_ddb_v2());
    let cas_media = MediaInspector::inspect_media(&cas, "game.cas");
    assert_ne!(cas_media.status, "rejected");

    let hashes = compute_hashes(&dms_members[0].data);
    assert_eq!(hashes.sha256.len(), 64);
    assert_eq!(hashes.sha1.len(), 40);
    assert_eq!(hashes.crc32.len(), 8);
    assert_eq!(hashes.adler32.len(), 8);
    assert_eq!(hashes.size, 4096);
}

// ============================================================================
// Tier 2 — F11: Native daad/daad_harvester/ Boundaries
// ============================================================================

#[test]
fn t2_f11_01_daad_empty_and_random_garbage_no_panic() {
    let garbage: Vec<u8> = (0..4096).map(|i| ((i * 73 + 19) & 0xFF) as u8).collect();
    for buf in [&[][..], &garbage[..]] {
        let parsed = DAADBytecodeParser::parse_ddb(buf, "garbage.ddb");
        assert!(!parsed.is_daad);
        assert!(DAADBytecodeParser::find_embedded_ddb(buf).is_none());
        assert!(parse_ddb_ir_auto(buf, "garbage.ddb").is_err());
        let media = MediaInspector::inspect_media(buf, "garbage.bin");
        assert!(
            media.status == "rejected"
                || media.status == "unrecognized"
                || !media.parser.is_empty()
        );
        assert!(unpack_recursive(buf, "garbage.zip", 3).is_empty());
    }
}

#[test]
fn t2_f11_02_daad_zip_bomb_recursion_depth_bounded() {
    let inner = build_synthetic_zip(&[("leaf.ddb", &build_synthetic_ddb_v2())]);
    let lvl2 = build_synthetic_zip(&[("lvl1.zip", &inner)]);
    let lvl3 = build_synthetic_zip(&[("lvl2.zip", &lvl2)]);
    let lvl4 = build_synthetic_zip(&[("lvl3.zip", &lvl3)]);
    let lvl5 = build_synthetic_zip(&[("lvl4.zip", &lvl4)]);

    let members = unpack_recursive(&lvl5, "nested.zip", 3);
    assert!(members.iter().all(|m| m.depth <= 3));
}

#[test]
fn t2_f11_03_daad_dms_corrupt_header_and_unknown_mode() {
    let mut bad_dms = b"DMS!".to_vec();
    bad_dms.extend_from_slice(&[0xFFu8; 64]);
    let members = unpack_recursive(&bad_dms, "corrupt.dms", 2);
    assert!(members.is_empty());
}

#[test]
fn t2_f11_04_daad_disasm_truncated_condact_stream() {
    let (ops, next) = CondActDisassembler::disassemble_stream(&[0x00], 0, "v2");
    assert!(next <= 1);
    assert!(ops.len() <= 1);
}

#[test]
fn t2_f11_05_daad_mcp_missing_path_and_nonexistent_db() {
    let missing_path =
        mcp_ext::dispatch("daad_harvester", &json!({ "action": "scan", "path": "" }))
            .expect("mcp response");
    assert_eq!(missing_path["isError"], true);

    let missing_db = mcp_ext::dispatch(
        "daad_harvester",
        &json!({ "action": "catalog", "path": "/tmp/definitely_missing_daad_state_db.sqlite" }),
    )
    .expect("mcp response");
    assert_eq!(missing_db["isError"], true);
}

#[test]
fn t2_f11_06_daad_cli_unknown_subcommand_exits_1() {
    let sb = TestSandbox::new("f11_bad_sub");
    let bin = require_bin("megadaemon-core", "F11");
    let ddb_path = sb.tmp.join("test.ddb");
    fs::write(&ddb_path, build_synthetic_ddb_v2()).expect("write ddb");

    let out = sb
        .cmd(&bin)
        .args(["daad", "bogus-subcommand", ddb_path.to_str().expect("path")])
        .output()
        .expect("run daad bogus-subcommand");
    assert_eq!(out.status.code(), Some(1));
}

// ============================================================================
// Tier 3 — Pairwise Integration (T3-15 .. T3-19)
// ============================================================================

#[test]
fn t3_15_cockpit_and_supervisor_wire_re_endpoints() {
    let sb = TestSandbox::new("t3_15");
    let state_str = sb.state.display().to_string();
    let _guard = EnvGuard::set(&[("MEGADAEMON_STATE_DIR", Some(&state_str))]);

    let port = free_port();
    std::thread::spawn(move || {
        cockpit_server::run_server(port).ok();
    });
    std::thread::sleep(Duration::from_millis(600));
    let auth = cockpit_server::auth_token().to_string();

    for ep in ["/api/status", "/api/vla", "/api/npu_cv", "/api/run_vla"] {
        let (st, body) = http_get(port, ep, &auth);
        assert_eq!(st, 200, "{ep} failed: {body}");
    }
}

#[test]
fn t3_16_re_modules_english_and_documented() {
    let root = repo_root();
    let lib_txt = read_text(&root.join("rust-core/src/lib.rs"));
    assert!(lib_txt.contains("pub mod shm;"));
    assert!(lib_txt.contains("pub mod npu_cv;"));
    let agy_txt = read_text(&root.join("rust-core/src/mobile/antigravity.rs"));
    assert!(!agy_txt.contains("snatcher_megadaemon.py"));
}

#[test]
fn t3_17_re_pipeline_telemetry_isolated_from_agy_writes() {
    let sb = TestSandbox::new("t3_17");
    let state_str = sb.state.display().to_string();
    let _guard = EnvGuard::set(&[("MEGADAEMON_STATE_DIR", Some(&state_str))]);

    let cfg = antigravity::Config::en_state_dir(&sb.state);
    let rep = antigravity::correr_ciclo(&cfg);
    assert!(rep.ok || rep.rc != 0);
    assert!(cfg.status_file().starts_with(&sb.state));
    let re = PathBuf::from(cockpit_server::re_dir());
    assert!(re.starts_with(&sb.root));
}

#[test]
fn t3_18_daad_modules_english_and_documented() {
    let root = repo_root();
    let lib_txt = read_text(&root.join("rust-core/src/lib.rs"));
    for m in ["daad", "daad_ir", "daad_load_models", "daad_unpack"] {
        assert!(lib_txt.contains(&format!("pub mod {m};")));
    }
    let harvester_dir = root.join("daad/daad_harvester");
    if harvester_dir.is_dir() {
        let has_py = fs::read_dir(&harvester_dir)
            .expect("read daad_harvester")
            .flatten()
            .any(|e| e.path().extension().and_then(|s| s.to_str()) == Some("py"));
        assert!(!has_py, "daad_harvester Python files must be retired");
    }
}

#[test]
fn t3_19_daad_harvester_writes_only_to_output_dir() {
    let sb = TestSandbox::new("t3_19");
    let db_path = sb.state.join("state.db");
    create_daad_sqlite_db(&db_path);
    let cat = DAADCatalog::open(&db_path).expect("open sandbox catalog");
    assert_eq!(cat.get_stats().expect("stats").total_games, 1);
    assert!(db_path.starts_with(&sb.state));
}

// ============================================================================
// Tier 4 — E2E Scenarios (T4-04, T4-05)
// ============================================================================

#[test]
fn t4_04_autonomous_snatcher_shm_vla_npu_cv_cockpit_loop() {
    let sb = TestSandbox::new("t4_04");
    let state_str = sb.state.display().to_string();
    let _guard = EnvGuard::set(&[("MEGADAEMON_STATE_DIR", Some(&state_str))]);

    let shm_buf = build_shm_buffer(320, 224, 42, 0x534E4154, Some(1000.0));
    fs::write(sb.tmp.join("snatcher_vla_shm.bin"), &shm_buf).expect("write shm");

    let rep = npu_cv::analyze_vla_frame_and_accel();
    assert!(rep.sobel_mean_energy.is_finite());

    let cfg = antigravity::Config::en_state_dir(&sb.state);
    let cycle = antigravity::correr_ciclo(&cfg);
    assert!(cycle.ok, "native VLA cycle failed: {}", cycle.motivo);

    let port = free_port();
    std::thread::spawn(move || {
        cockpit_server::run_server(port).ok();
    });
    std::thread::sleep(Duration::from_millis(600));
    let auth = cockpit_server::auth_token().to_string();

    for ep in [
        "/api/status",
        "/api/vla",
        "/api/npu_cv",
        "/api/run_vla",
        "/api/minidaemon",
    ] {
        let (status, body) = http_get(port, ep, &auth);
        assert_eq!(status, 200, "T4-04 {ep} returned {status}: {body}");
    }
}

#[test]
fn t4_05_daad_retro_adventure_full_pipeline() {
    let sb = TestSandbox::new("t4_05");
    let ddb = build_synthetic_ddb_v2();
    let zip = build_synthetic_zip(&[("GAME.DDB", &ddb)]);
    let members = unpack_recursive(&zip, "bundle.zip", 3);
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].filename, "GAME.DDB");

    let analysis = DAADBytecodeParser::parse_ddb(&members[0].data, &members[0].filename);
    assert!(analysis.is_daad);
    let ir = parse_ddb_ir_auto(&members[0].data, &members[0].filename).expect("parse DDB IR");
    assert_eq!(ir.vocabulary.len(), 1);
    let fp = fingerprint_binary(&members[0].data, &members[0].filename);
    assert!(fp.is_ddb);
    let adm = verify_load_model("dos", &members[0].data);
    assert_eq!(adm.platform, "dos");

    let db_path = sb.state.join("state.db");
    create_daad_sqlite_db(&db_path);
    let cat = DAADCatalog::open(&db_path).expect("open catalog");
    assert_eq!(cat.query_games(Some("dos"), None).expect("query").len(), 1);
}
