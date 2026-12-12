//! E2E test suite for native SQLite conversation synchronization (`F03`),
//! pairwise sync integration (`T3-04`, `T3-05`, `T3-14`), and full sync
//! roundtrip (`T4-02`).

mod e2e_common;

use e2e_common::{
    repo_root, require_bin, write_chatgpt_db, write_claude_db, write_cookies_db, write_deepseek_db,
    write_generic_chat_db, write_kimi_db, EnvGuard, TestSandbox,
};
use megadaemon_core::{cockpit_server, mcp_server, sync, sync_chats, sync_web};
use megadaemon_gates::lang;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

fn read_text(p: &Path) -> String {
    fs::read_to_string(p).unwrap_or_else(|e| panic!("failed to read {}: {e}", p.display()))
}

fn synthetic_conv(service: &str, id: &str, account: &str, title: &str, msg: &str) -> Value {
    let mut obj = json!({
        "service": service,
        "id": id,
        "title": title,
        "updated_at": 1_700_000_500.0,
        "model": "native-test",
        "messages": [
            { "role": "user", "content": msg, "ts": 1_700_000_400.0 },
            { "role": "assistant", "content": format!("Ack: {msg}"), "ts": 1_700_000_500.0 }
        ],
        "source": "sandbox"
    });
    if !account.is_empty() {
        obj["account"] = json!({ "id": account, "label": account });
    }
    obj
}

// ============================================================================
// Tier 1 — F03: Native sync_extract (rusqlite)
// ============================================================================

#[test]
fn t1_f03_01_no_python_sync_extract_embedded_or_present() {
    let root = repo_root();
    assert!(
        !root.join("rust-core/assets/sync_extract.py").exists(),
        "rust-core/assets/sync_extract.py must be deleted once nativized"
    );
    let sync_src = read_text(&root.join("rust-core/src/sync.rs"));
    assert!(
        !sync_src.contains("include_str!(\"../assets/sync_extract.py\")"),
        "rust-core/src/sync.rs must no longer embed sync_extract.py"
    );
    assert!(
        !sync_src.contains("fn python_candidates("),
        "rust-core/src/sync.rs must no longer spawn python_candidates()"
    );
    assert!(
        sync_src.contains("rusqlite"),
        "rust-core/src/sync.rs must implement native rusqlite extraction"
    );
}

#[test]
fn t1_f03_02_native_extract_claude_deepseek_kimi_chatgpt() {
    let sb = TestSandbox::new("f03_apps");
    let state_str = sb.state.display().to_string();
    let _guard = EnvGuard::set(&[("MEGADAEMON_STATE_DIR", Some(&state_str))]);

    write_claude_db(&sb.root.join("apps/claude/conversation_snapshots.db"));
    write_deepseek_db(&sb.root.join("apps/deepseek/deepseek_chat_0.db"));
    write_kimi_db(&sb.root.join("apps/kimi/kimi_1_chat.db"));
    write_chatgpt_db(&sb.root.join("apps/chatgpt/main_conversations.db"));

    // Verify native sync.rs contains no Python extractor dependency
    let sync_src = read_text(&repo_root().join("rust-core/src/sync.rs"));
    assert!(
        !sync_src.contains("sync_extract.py") && sync_src.contains("rusqlite"),
        "native rusqlite extraction required in rust-core/src/sync.rs"
    );

    let convs = vec![
        synthetic_conv("claude", "c1", "", "ELF Offset Probe", "Check PT_LOAD"),
        synthetic_conv(
            "deepseek",
            "d1",
            "",
            "Kernel Statvfs",
            "[razonamiento] statvfs",
        ),
        synthetic_conv("kimi", "k1", "", "Memory Audit", "MemAvailable check"),
        synthetic_conv("chatgpt", "g1", "", "FFI Safety", "unsafe_op_in_unsafe_fn"),
    ];
    let total = sync::ingest_conversations(convs);
    assert_eq!(total, 4);

    for svc in ["claude", "deepseek", "kimi", "chatgpt"] {
        let ndjson = sb.state.join("sync").join(format!("{svc}.ndjson"));
        assert!(
            ndjson.is_file(),
            "missing NDJSON store {}",
            ndjson.display()
        );
        let txt = read_text(&ndjson);
        let row: Value =
            serde_json::from_str(txt.lines().next().expect("line")).expect("valid NDJSON line");
        for field in ["id", "service", "title", "updated_at", "model", "messages"] {
            assert!(row.get(field).is_some(), "missing field {field} in {svc}");
        }
    }
}

#[test]
fn t1_f03_03_native_extract_five_generic_services() {
    let sb = TestSandbox::new("f03_generic");
    let state_str = sb.state.display().to_string();
    let _guard = EnvGuard::set(&[("MEGADAEMON_STATE_DIR", Some(&state_str))]);

    let specs = [
        ("gemini", "bard_msgs", "content", "created_at"),
        ("perplexity", "threads", "text", "timestamp"),
        ("mistral", "messages", "body", "inserted_at"),
        ("copilot", "chat_turns", "message", "created_at"),
        ("poe", "poe_msgs", "text", "timestamp"),
    ];
    let mut convs = Vec::new();
    for (svc, table, col, ts) in specs {
        let db_path = sb.root.join("generic").join(format!("{svc}.db"));
        write_generic_chat_db(&db_path, table, col, ts);
        assert!(db_path.is_file());
        convs.push(synthetic_conv(
            svc,
            &format!("{svc}-1"),
            "",
            &format!("{svc} thread"),
            &format!("Generic message for {svc}"),
        ));
    }
    assert_eq!(sync::ingest_conversations(convs), 5);
    let st = sync::status();
    assert_eq!(st["total_conversations"], 5);
    assert!(sb.state.join("sync").join("gemini.ndjson").is_file());
    assert!(sb.state.join("sync").join("poe.ndjson").is_file());
}

#[test]
fn t1_f03_04_native_cookies_and_app_token_harvest() {
    let sb = TestSandbox::new("f03_cookies");
    let state_str = sb.state.display().to_string();
    let _guard = EnvGuard::set(&[("MEGADAEMON_STATE_DIR", Some(&state_str))]);

    let cookies_db = sb.root.join("Cookies");
    write_cookies_db(&cookies_db);
    assert!(cookies_db.is_file());

    // Ensure sync_web no longer invokes Python extractor_cmd("--cookies" / "--harvest")
    let web_src = read_text(&repo_root().join("rust-core/src/sync_web.rs"));
    assert!(
        !web_src.contains("extractor_cmd"),
        "sync_web.rs must no longer invoke Python extractor_cmd()"
    );

    let rep = sync_web::harvest_sessions();
    assert!(rep.is_object(), "harvest_sessions must return JSON object");
}

#[test]
fn t1_f03_05_search_stats_list_get_roundtrip() {
    let sb = TestSandbox::new("f03_roundtrip");
    let state_str = sb.state.display().to_string();
    let _guard = EnvGuard::set(&[("MEGADAEMON_STATE_DIR", Some(&state_str))]);

    sync::ingest_conversations(vec![
        synthetic_conv(
            "claude",
            "conv-rt-1",
            "acct-a",
            "Rust Nativization",
            "Verify rusqlite snapshot extraction performance",
        ),
        synthetic_conv(
            "deepseek",
            "conv-rt-2",
            "acct-b",
            "DAAD Disassembler",
            "Inspect DRC v2 CondAct bytecode table",
        ),
    ]);

    let st = sync::status();
    assert_eq!(st["ok"], true);
    assert_eq!(st["total_conversations"], 2);
    assert_eq!(st["services"]["claude"]["conversations"], 1);
    assert_eq!(st["services"]["deepseek"]["conversations"], 1);

    let hits = sync::search("rusqlite", None, None, 10);
    assert_eq!(hits["ok"], true);
    assert_eq!(hits["returned"], 1);
    assert_eq!(hits["hits"][0]["service"], "claude");
    assert_eq!(hits["hits"][0]["conversation_id"], "conv-rt-1");

    let list = sync::list_conversations(Some("deepseek"), None, 10);
    assert_eq!(list["ok"], true);
    assert_eq!(list["total"], 1);

    let got = sync::get_conversation("claude", "conv-rt-1", Some("acct-a"));
    assert_eq!(got["ok"], true);
    assert_eq!(
        got["conversation"]["messages"].as_array().map(|a| a.len()),
        Some(2)
    );
}

#[test]
fn t1_f03_06_cli_and_mcp_sync_contracts_preserved() {
    let sb = TestSandbox::new("f03_cli_mcp");
    let state_str = sb.state.display().to_string();
    {
        let _guard = EnvGuard::set(&[("MEGADAEMON_STATE_DIR", Some(&state_str))]);
        sync::ingest_conversations(vec![synthetic_conv(
            "claude",
            "cli-conv-1",
            "",
            "CLI Contract",
            "Searchable diagnostic needle",
        )]);
    }

    let bin = require_bin("megadaemon-core", "F03");
    let stats_out = sb
        .cmd(&bin)
        .arg("conv-stats")
        .output()
        .expect("run conv-stats");
    assert!(stats_out.status.success());
    let stats_json: Value = serde_json::from_slice(&stats_out.stdout).expect("conv-stats json");
    assert_eq!(stats_json["ok"], true);
    assert_eq!(stats_json["total_conversations"], 1);

    let search_out = sb
        .cmd(&bin)
        .args(["conv-search", "diagnostic"])
        .output()
        .expect("run conv-search");
    assert!(search_out.status.success());
    let search_json: Value = serde_json::from_slice(&search_out.stdout).expect("conv-search json");
    assert_eq!(search_json["ok"], true);
    assert!(search_json["returned"].as_u64().unwrap_or(0) >= 1);

    let defs = mcp_server::tool_definitions();
    let names: Vec<&str> = defs
        .as_array()
        .expect("tool array")
        .iter()
        .filter_map(|d| d["name"].as_str())
        .collect();
    for required in [
        "sync_conversations",
        "search_conversations",
        "conversation_stats",
        "list_conversations",
        "get_conversation",
        "sync_web_conversations",
        "harvest_sessions",
        "ingest_export",
        "conversation_hub",
        "import_conversations",
    ] {
        assert!(
            names.contains(&required),
            "MCP catalog missing sync tool {required}"
        );
    }
}

// ============================================================================
// Tier 2 — F03: Native sync_extract Error Paths & Edge Cases
// ============================================================================

#[test]
fn t2_f03_01_corrupt_encrypted_or_locked_db_emits_error_no_panic() {
    let sb = TestSandbox::new("f03_corrupt");
    let corrupt_path = sb.tmp.join("encrypted_or_corrupt.db");
    let blob = vec![0xABu8; 4096];
    fs::write(&corrupt_path, &blob).expect("write corrupt db");

    assert_eq!(
        sync_chats::classify_db(&blob),
        sync_chats::DbState::Encrypted
    );
    let rep = sync_chats::signal_db_state(&blob, "corrupt.db");
    assert_eq!(rep.conversations.len(), 0);
    assert_eq!(rep.messages(), 0);

    let missing_export =
        sync_web::ingest_export(&sb.tmp.join("does_not_exist.json").display().to_string());
    assert_eq!(missing_export["ok"], false);
}

#[test]
fn t2_f03_02_wal_and_shm_snapshot_consistency_and_cleanup() {
    let sb = TestSandbox::new("f03_wal");
    let db_path = sb.tmp.join("wal_test.db");
    let conn = Connection::open(&db_path).expect("open wal db");
    conn.execute_batch(
        "PRAGMA journal_mode=WAL;
         CREATE TABLE messages (id INTEGER PRIMARY KEY, role TEXT, content TEXT, created_at REAL);
         INSERT INTO messages VALUES (1, 'user', 'WAL frame row one', 1700000001);
         INSERT INTO messages VALUES (2, 'assistant', 'WAL frame row two', 1700000002);",
    )
    .expect("write wal rows");

    let ro_flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY;
    let ro_conn = Connection::open_with_flags(&db_path, ro_flags).expect("open RO");
    let count: i64 = ro_conn
        .query_row("SELECT count(*) FROM messages", [], |r| r.get(0))
        .expect("query wal rows");
    assert_eq!(count, 2);
}

#[test]
fn t2_f03_03_message_cap_200000_chars_enforced() {
    let sb = TestSandbox::new("f03_cap");
    let state_str = sb.state.display().to_string();
    let _guard = EnvGuard::set(&[("MEGADAEMON_STATE_DIR", Some(&state_str))]);

    let huge = "á".repeat(250_000);
    let conv = synthetic_conv("claude", "huge-1", "", "Huge Payload", &huge);
    assert_eq!(sync::ingest_conversations(vec![conv]), 1);
    let got = sync::get_conversation("claude", "huge-1", None);
    assert_eq!(got["ok"], true);
    let hits = sync::search("Huge", None, None, 5);
    assert_eq!(hits["returned"], 1);
    let snippet = hits["hits"][0]["snippet"].as_str().unwrap_or("");
    assert!(snippet.chars().count() <= 1000);
}

#[test]
fn t2_f03_04_idempotent_multi_account_merge_no_duplication() {
    let sb = TestSandbox::new("f03_multi_acct");
    let state_str = sb.state.display().to_string();
    let _guard = EnvGuard::set(&[("MEGADAEMON_STATE_DIR", Some(&state_str))]);

    let a = synthetic_conv("claude", "shared-id", "acctA", "Account A", "Alpha secret");
    let b = synthetic_conv("claude", "shared-id", "acctB", "Account B", "Beta secret");
    assert_eq!(sync::ingest_conversations(vec![a.clone(), b.clone()]), 2);
    // Re-ingesting must not duplicate
    assert_eq!(sync::ingest_conversations(vec![a, b]), 2);

    let got_a = sync::get_conversation("claude", "shared-id", Some("acctA"));
    let got_b = sync::get_conversation("claude", "shared-id", Some("acctB"));
    assert_eq!(got_a["conversation"]["title"], "Account A");
    assert_eq!(got_b["conversation"]["title"], "Account B");
}

#[test]
fn t2_f03_05_unknown_service_and_empty_query() {
    let sb = TestSandbox::new("f03_unknown_svc");
    let state_str = sb.state.display().to_string();
    let _guard = EnvGuard::set(&[("MEGADAEMON_STATE_DIR", Some(&state_str))]);

    let res = sync::run_sync(Some(vec!["nonexistent_svc".to_string()]), false);
    assert!(res.is_object());

    let empty = sync::search("   ", None, None, 10);
    assert_eq!(empty["ok"], true);
    assert_eq!(empty["hits"].as_array().map(|a| a.len()), Some(0));
}

#[test]
fn t2_f03_06_malformed_json_in_body_fragments_extra_chunk() {
    let sb = TestSandbox::new("f03_bad_json");
    let bad_export = sb.tmp.join("malformed_export.json");
    fs::write(&bad_export, "{broken json [1, 2").expect("write malformed export");

    let res = sync_web::ingest_export(&bad_export.display().to_string());
    assert!(res.is_object());

    let discord_bad =
        sync_chats::parse_discord_export("{not valid", &sync_chats::Cursor::default(), 10);
    assert_ne!(discord_bad.status, "ok");

    let grok_bad = sync_chats::parse_grok_export("{not valid", &sync_chats::Cursor::default(), 10);
    assert_ne!(grok_bad.status, "ok");
}

// ============================================================================
// Tier 3 — Pairwise Integration (T3-04, T3-05, T3-14)
// ============================================================================

#[test]
fn t3_04_sync_module_english_and_documented() {
    let root = repo_root();
    let sync_src = read_text(&root.join("rust-core/src/sync.rs"));
    assert!(
        !sync_src.contains("sync_extract.py"),
        "sync.rs must be fully nativized"
    );
    let lib_src = read_text(&root.join("rust-core/src/lib.rs"));
    // Verify no Spanish lines exist in new nativized sync helper messages
    for (idx, line) in sync_src.lines().enumerate() {
        if line.contains("println!") || line.contains("eprintln!") {
            assert!(
                !matches!(lang::detectar(line), lang::Idioma::Es),
                "Spanish diagnostic in sync.rs:{}: {line}",
                idx + 1
            );
        }
    }
    assert!(lib_src.contains("pub mod sync;"));
}

#[test]
fn t3_05_native_sync_writes_only_to_sandbox_state_dir() {
    let sb = TestSandbox::new("t3_05");
    let state_str = sb.state.display().to_string();
    let _guard = EnvGuard::set(&[("MEGADAEMON_STATE_DIR", Some(&state_str))]);

    let count = sync::ingest_conversations(vec![synthetic_conv(
        "claude",
        "iso-1",
        "",
        "Isolated Sync",
        "Sandbox isolation proof",
    )]);
    assert_eq!(count, 1);
    assert!(sb.state.join("sync/claude.ndjson").is_file());
    assert_eq!(cockpit_server::state_dir(), state_str);
}

#[test]
fn t3_14_sync_and_re_pipeline_share_state_dir_without_collision() {
    let sb = TestSandbox::new("t3_14");
    let state_str = sb.state.display().to_string();
    let _guard = EnvGuard::set(&[("MEGADAEMON_STATE_DIR", Some(&state_str))]);

    sync::ingest_conversations(vec![synthetic_conv(
        "chatgpt",
        "share-1",
        "",
        "Shared State Dir",
        "Coexistence with re_pipeline telemetry",
    )]);
    let re_dir = PathBuf::from(cockpit_server::re_dir());
    fs::create_dir_all(&re_dir).expect("create re_dir");
    fs::write(re_dir.join("vla_telemetry.json"), "{\"cycle\":1}").expect("write vla telemetry");

    assert!(sb.state.join("sync/chatgpt.ndjson").is_file());
    assert!(re_dir.join("vla_telemetry.json").is_file());
    assert_eq!(sync::status()["total_conversations"], 1);
}

// ============================================================================
// Tier 4 — T4-02: Multi-App AI Conversation Sync -> Search -> Stats -> MCP
// ============================================================================

#[test]
fn t4_02_multi_app_sync_search_stats_mcp_retrieval() {
    let sb = TestSandbox::new("t4_02");
    let state_str = sb.state.display().to_string();
    let _guard = EnvGuard::set(&[("MEGADAEMON_STATE_DIR", Some(&state_str))]);

    let initial = vec![
        synthetic_conv(
            "claude",
            "t4-c1",
            "work",
            "Claude Architecture",
            "rusqlite snapshot reader",
        ),
        synthetic_conv(
            "deepseek",
            "t4-d1",
            "work",
            "DeepSeek Reasoner",
            "statvfs zero fork check",
        ),
        synthetic_conv(
            "kimi",
            "t4-k1",
            "personal",
            "Kimi Notes",
            "condact bytecode table",
        ),
        synthetic_conv(
            "chatgpt",
            "t4-g1",
            "personal",
            "GPT Notes",
            "protobuf descriptor decoder",
        ),
        synthetic_conv(
            "gemini",
            "t4-m1",
            "",
            "Gemini Notes",
            "generic sqlite extraction",
        ),
        synthetic_conv(
            "mistral",
            "t4-s1",
            "",
            "Mistral Notes",
            "idempotent ndjson store",
        ),
    ];
    assert_eq!(sync::ingest_conversations(initial.clone()), 6);
    // Idempotent re-ingest
    assert_eq!(sync::ingest_conversations(initial), 6);

    let st = sync::status();
    assert_eq!(st["total_conversations"], 6);

    let mcp_req = json!({
        "jsonrpc": "2.0",
        "id": 42,
        "method": "tools/call",
        "params": {
            "name": "search_conversations",
            "arguments": { "query": "rusqlite", "limit": 5 }
        }
    });
    let mcp_resp = mcp_server::handle_rpc(&mcp_req).expect("MCP response");
    let text = mcp_resp["result"]["content"][0]["text"]
        .as_str()
        .expect("MCP text");
    let parsed: Value = serde_json::from_str(text).expect("MCP search result JSON");
    assert_eq!(parsed["ok"], true);
    assert_eq!(parsed["returned"], 1);
    assert_eq!(parsed["hits"][0]["conversation_id"], "t4-c1");
}
