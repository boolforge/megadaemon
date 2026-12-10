//! Shared test harness, RAII sandbox isolation, binary locator, and synthetic
//! fixture builders for the MegaDaemon nativization E2E test suite.
//!
//! All items are pure Rust, self-contained, and strictly isolated to temporary
//! directories under `std::env::temp_dir()` so nothing ever mutates
//! `/data/user/0/com.agy/` or `/data/adb/`.

#![allow(dead_code)]

use rusqlite::Connection;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

static SANDBOX_SEQ: AtomicU64 = AtomicU64::new(1);

/// Process-wide mutex serializing tests that temporarily mutate environment variables.
pub static ENV_LOCK: Mutex<()> = Mutex::new(());

/// RAII environment variable guard that restores previous values on drop.
pub struct EnvGuard {
    saved: Vec<(String, Option<String>)>,
    _lock: MutexGuard<'static, ()>,
}

impl EnvGuard {
    /// Acquire [`ENV_LOCK`] and apply key-value overrides (`None` removes the variable).
    pub fn set(vars: &[(&str, Option<&str>)]) -> Self {
        let lock = ENV_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut saved = Vec::with_capacity(vars.len());
        for (k, v) in vars {
            saved.push(((*k).to_string(), std::env::var(k).ok()));
            match v {
                Some(val) => std::env::set_var(k, val),
                None => std::env::remove_var(k),
            }
        }
        Self { saved, _lock: lock }
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        for (k, prev) in self.saved.iter().rev() {
            match prev {
                Some(val) => std::env::set_var(k, val),
                None => std::env::remove_var(k),
            }
        }
    }
}

/// Isolated RAII temporary filesystem sandbox for E2E tests.
pub struct TestSandbox {
    /// Root directory of the sandbox.
    pub root: PathBuf,
    /// Simulated `MEGADAEMON_PREFIX`.
    pub prefix: PathBuf,
    /// Simulated `MEGADAEMON_STATE_DIR`.
    pub state: PathBuf,
    /// Simulated `TMPDIR`.
    pub tmp: PathBuf,
    /// Simulated `HOME`.
    pub home: PathBuf,
    /// Incoming agent artifacts directory.
    pub incoming: PathBuf,
    /// Output directory.
    pub out: PathBuf,
    /// Fake `/proc` directory.
    pub proc_dir: PathBuf,
    /// Fake `bin/` directory.
    pub bin: PathBuf,
}

impl TestSandbox {
    /// Create a fresh isolated sandbox directory tree under `std::env::temp_dir()`.
    pub fn new(tag: &str) -> Self {
        let seq = SANDBOX_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let root = std::env::temp_dir().join(format!("md_e2e_{tag}_{pid}_{seq}"));
        let prefix = root.join("prefix");
        let state = root.join("state");
        let tmp = root.join("tmp");
        let home = root.join("home");
        let incoming = root.join("incoming");
        let out = root.join("out");
        let proc_dir = root.join("proc");
        let bin = root.join("bin");

        for dir in [
            &root, &prefix, &state, &tmp, &home, &incoming, &out, &proc_dir, &bin,
        ] {
            fs::create_dir_all(dir).expect("create sandbox directory");
        }

        Self {
            root,
            prefix,
            state,
            tmp,
            home,
            incoming,
            out,
            proc_dir,
            bin,
        }
    }

    /// Deterministic environment variable overrides isolating a child process to this sandbox.
    pub fn env_overrides(&self) -> Vec<(String, String)> {
        vec![
            (
                "MEGADAEMON_PREFIX".to_string(),
                self.prefix.display().to_string(),
            ),
            (
                "MEGADAEMON_STATE_DIR".to_string(),
                self.state.display().to_string(),
            ),
            (
                "MEGADAEMON_LOG".to_string(),
                self.prefix.join("megadaemon.log").display().to_string(),
            ),
            (
                "MEGADAEMON_URL_FILE".to_string(),
                self.prefix.join("megadaemon.url").display().to_string(),
            ),
            (
                "MEGADAEMON_STATE_FILE".to_string(),
                self.prefix.join("megadaemon.state").display().to_string(),
            ),
            (
                "MEGADAEMON_ENV".to_string(),
                self.prefix.join("megadaemon.env").display().to_string(),
            ),
            ("HOME".to_string(), self.home.display().to_string()),
            ("TMPDIR".to_string(), self.tmp.display().to_string()),
            ("PROC_DIR".to_string(), self.proc_dir.display().to_string()),
        ]
    }

    /// Build a `Command` pre-configured with sandbox environment overrides and
    /// all live API keys/tokens stripped.
    pub fn cmd(&self, bin: &Path) -> Command {
        let mut c = Command::new(bin);
        for key in [
            "GEMINI_API_KEY",
            "OPENAI_API_KEY",
            "OPENROUTER_API_KEY",
            "ANTHROPIC_API_KEY",
            "MINIMAX_API_KEY",
            "GITHUB_TOKEN",
            "GH_TOKEN",
            "MEGADAEMON_API_KEY",
            "SEERE_AUTH_TOKEN",
            "MEGADAEMON_LISTEN",
            "MEGADAEMON_COCKPIT_PORT",
        ] {
            c.env_remove(key);
        }
        for (k, v) in self.env_overrides() {
            c.env(k, v);
        }
        c
    }
}

impl Drop for TestSandbox {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).ok();
    }
}

/// Resolve the repository root from `CARGO_MANIFEST_DIR`.
pub fn repo_root() -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or(manifest)
}

/// Locate a compiled workspace binary by name across Cargo env vars and target directories.
pub fn locate_bin(name: &str) -> Result<PathBuf, String> {
    let env_underscore = format!("CARGO_BIN_EXE_{}", name.replace('-', "_"));
    for var in [env_underscore, format!("CARGO_BIN_EXE_{name}")] {
        if let Ok(val) = std::env::var(&var) {
            let p = PathBuf::from(val);
            if p.is_file() {
                return Ok(p);
            }
        }
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(name));
            if let Some(parent) = dir.parent() {
                candidates.push(parent.join(name));
            }
        }
    }
    if let Ok(target_dir) = std::env::var("CARGO_TARGET_DIR") {
        let td = PathBuf::from(target_dir);
        candidates.push(td.join("release").join(name));
        candidates.push(td.join("debug").join(name));
    }

    let root = repo_root();
    for base in [
        root.join("rust-core/target"),
        root.join("target"),
        root.join("crates/herramientas/target"),
        root.join("crates/gates/target"),
        root.join("crates/oneliner/target"),
        root.join("crates/quality/target"),
    ] {
        candidates.push(base.join("release").join(name));
        candidates.push(base.join("debug").join(name));
    }

    for cand in candidates {
        if cand.is_file() {
            return Ok(cand);
        }
    }

    Err(format!(
        "missing native binary '{name}' in workspace target directories"
    ))
}

/// Locate a required native binary or panic with a descriptive feature requirement error.
pub fn require_bin(name: &str, feature: &str) -> PathBuf {
    locate_bin(name)
        .unwrap_or_else(|e| panic!("missing native binary '{name}' required for {feature}: {e}"))
}

// ============================================================================
// Synthetic SQLite Sync Fixture Builders (F03)
// ============================================================================

/// Write a synthetic Claude `conversation_snapshots.db` SQLite fixture.
pub fn write_claude_db(path: &Path) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create claude db dir");
    }
    let conn = Connection::open(path).expect("open claude db");
    conn.execute_batch(
        "CREATE TABLE snapshot_headers (
            conversation_id TEXT PRIMARY KEY,
            updated_at INTEGER,
            newest_message_at INTEGER
        );
        CREATE TABLE snapshot_messages (
            conversation_id TEXT,
            message_id TEXT,
            parent_message_id TEXT,
            body TEXT
        );
        INSERT INTO snapshot_headers VALUES ('claude-conv-1', 1700000500000, 1700000500000);
        INSERT INTO snapshot_messages VALUES (
            'claude-conv-1',
            'msg-1',
            '',
            '{\"sender\":\"human\",\"created_at\":1700000400000,\"blocks\":[{\"content\":{\"block\":{\"type\":\"text\",\"text\":\"Inspect ELF header offsets\"}}}]}'
        );
        INSERT INTO snapshot_messages VALUES (
            'claude-conv-1',
            'msg-2',
            'msg-1',
            '{\"sender\":\"assistant\",\"created_at\":1700000500000,\"blocks\":[{\"content\":{\"block\":{\"type\":\"thinking\",\"thinking\":\"Checking PT_LOAD segments\",\"summaries\":[{\"summary\":\"Segment check\"}]}}},{\"content\":{\"block\":{\"type\":\"tool_use\",\"name\":\"read_elf\",\"input\":{\"offset\":0}}}},{\"content\":{\"block\":{\"type\":\"tool_result\",\"content\":\"ELF64 valid\"}}},{\"content\":{\"block\":{\"type\":\"text\",\"text\":\"The ELF64 header is valid.\"}}}]}'
        );",
    )
    .expect("populate claude db");
}

/// Write a synthetic DeepSeek `deepseek_chat_0.db` SQLite fixture including `app_user_info`.
pub fn write_deepseek_db(path: &Path) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create deepseek db dir");
    }
    let conn = Connection::open(path).expect("open deepseek db");
    let synth_tok = ["ds_demo_", "tok_", "0000111122223333"].concat();
    let sql = format!(
        "CREATE TABLE chat_session_list (
            id TEXT PRIMARY KEY,
            title TEXT,
            inserted_at REAL,
            updated_at REAL,
            model_type TEXT
        );
        CREATE TABLE \"chat_session_messages_ds-sess-1\" (
            message_id INTEGER PRIMARY KEY,
            role TEXT,
            fragments TEXT,
            inserted_at REAL
        );
        CREATE TABLE app_user_info (
            token TEXT,
            email TEXT
        );
        INSERT INTO chat_session_list VALUES ('ds-sess-1', 'DeepSeek Kernel Probe', 1700000100, 1700000200, 'deepseek-reasoner');
        INSERT INTO \"chat_session_messages_ds-sess-1\" VALUES (
            1,
            'user',
            '[{{\"type\":\"REQUEST\",\"content\":\"Analyze statvfs flags\"}}]',
            1700000100
        );
        INSERT INTO \"chat_session_messages_ds-sess-1\" VALUES (
            2,
            'assistant',
            '[{{\"type\":\"THINK\",\"content\":\"Reviewing libc statvfs\"}},{{\"type\":\"SEARCH\",\"content\":\"linux statvfs\"}},{{\"type\":\"TOOL_SEARCH\",\"results\":[{{\"title\":\"man7\",\"snippet\":\"f_bavail * f_frsize\"}}]}},{{\"type\":\"RESPONSE\",\"content\":\"Use f_bavail multiplied by f_frsize.\"}}]',
            1700000200
        );
        INSERT INTO app_user_info VALUES ('{synth_tok}', 'tester@example.invalid');"
    );
    conn.execute_batch(&sql).expect("populate deepseek db");
}

/// Write a synthetic Kimi `kimi_1_chat.db` SQLite fixture.
pub fn write_kimi_db(path: &Path) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create kimi db dir");
    }
    let conn = Connection::open(path).expect("open kimi db");
    conn.execute_batch(
        "CREATE TABLE DBChatItem (
            id TEXT PRIMARY KEY,
            name TEXT,
            update_time REAL,
            extra TEXT
        );
        CREATE TABLE DBChatMessage (
            id TEXT PRIMARY KEY,
            chat_id TEXT,
            event_offset INTEGER,
            status INTEGER,
            extra TEXT
        );
        INSERT INTO DBChatItem VALUES ('kimi-chat-1', 'Kimi Memory Audit', 1700000300, '{}');
        INSERT INTO DBChatMessage VALUES (
            'km-1',
            'kimi-chat-1',
            1,
            0,
            '{\"role\":2,\"blocks\":[{\"text\":{\"content\":\"Check slab allocator metrics\"}}]}'
        );
        INSERT INTO DBChatMessage VALUES (
            'km-2',
            'kimi-chat-1',
            2,
            0,
            '{\"role\":1,\"blocks\":[{\"think\":{\"content\":\"Inspecting /proc/meminfo\"}},{\"text\":{\"content\":\"MemAvailable is 2400 MB.\"}}]}'
        );",
    )
    .expect("populate kimi db");
}

/// Write a synthetic ChatGPT `main_conversations.db` SQLite fixture.
pub fn write_chatgpt_db(path: &Path) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create chatgpt db dir");
    }
    let conn = Connection::open(path).expect("open chatgpt db");
    conn.execute_batch(
        "CREATE TABLE DBConversation (
            id TEXT PRIMARY KEY,
            conversation TEXT
        );
        CREATE TABLE DBMessage (
            id TEXT PRIMARY KEY,
            conversationId TEXT
        );
        CREATE TABLE DBMessageChunk (
            messageId TEXT,
            chunkIndex INTEGER,
            chunk TEXT
        );
        INSERT INTO DBConversation VALUES (
            'gpt-conv-1',
            '{\"title\":\"Rust FFI Safety\",\"creation_date\":1700000000,\"modification_date\":1700000400,\"default_model_slug\":\"gpt-4o\"}'
        );
        INSERT INTO DBMessage VALUES ('gpt-m1', 'gpt-conv-1');
        INSERT INTO DBMessage VALUES ('gpt-m2', 'gpt-conv-1');
        INSERT INTO DBMessageChunk VALUES (
            'gpt-m1',
            0,
            '{\"role\":\"user\",\"model\":\"\",\"content\":{\"type\":\"text\",\"content\":\"Explain unsafe_op_in_unsafe_fn\"}}'
        );
        INSERT INTO DBMessageChunk VALUES (
            'gpt-m2',
            0,
            '{\"role\":\"assistant\",\"model\":\"gpt-4o\",\"content\":{\"type\":\"text\",\"content\":\"Explicit unsafe blocks are required inside unsafe fn.\"}}'
        );",
    )
    .expect("populate chatgpt db");
}

/// Write a generic chat database for `gemini`, `perplexity`, `mistral`, `copilot`, or `poe`.
pub fn write_generic_chat_db(path: &Path, table: &str, text_col: &str, ts_col: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create generic db dir");
    }
    let conn = Connection::open(path).expect("open generic db");
    let sql = format!(
        "CREATE TABLE \"{table}\" (
            id INTEGER PRIMARY KEY,
            role TEXT,
            \"{text_col}\" TEXT,
            \"{ts_col}\" REAL
        );
        INSERT INTO \"{table}\" VALUES (1, 'user', 'Verify generic extractor for {table}', 1700000010);
        INSERT INTO \"{table}\" VALUES (2, 'assistant', 'Generic schema parsed cleanly for {table}', 1700000020);"
    );
    conn.execute_batch(&sql).expect("populate generic db");
}

/// Write a synthetic Chromium `Cookies` SQLite database with plain, encrypted, and analytics cookies.
pub fn write_cookies_db(path: &Path) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create cookies db dir");
    }
    let conn = Connection::open(path).expect("open cookies db");
    conn.execute_batch(
        "CREATE TABLE cookies (
            host_key TEXT,
            name TEXT,
            value TEXT,
            encrypted_value BLOB,
            expires_utc INTEGER,
            is_secure INTEGER
        );
        INSERT INTO cookies VALUES ('.chatgpt.com', '__Secure-next-auth.session-token', 'plain_session_demo_001', X'', 13390000000000000, 1);
        INSERT INTO cookies VALUES ('.chatgpt.com', '_ga', 'GA1.1.12345.67890', X'', 13390000000000000, 0);
        INSERT INTO cookies VALUES ('.claude.ai', 'sessionKey', '', X'763130AABBCCDDEEFF', 13390000000000000, 1);
        INSERT INTO cookies VALUES ('.claude.ai', '__cf_bm', 'cf_state_cookie_val', X'', 13390000000000000, 1);",
    )
    .expect("populate cookies db");
}

// ============================================================================
// Protobuf FileDescriptorSet & Minimal ELF64 Builders (F08 / T4-03)
// ============================================================================

/// Encode an unsigned 64-bit integer as protobuf base-128 varint.
pub fn pb_varint(out: &mut Vec<u8>, mut val: u64) {
    loop {
        let byte = (val & 0x7F) as u8;
        val >>= 7;
        if val == 0 {
            out.push(byte);
            break;
        }
        out.push(byte | 0x80);
    }
}

/// Encode a protobuf field tag (`(field_number << 3) | wire_type`).
pub fn pb_tag(out: &mut Vec<u8>, field: u32, wire_type: u8) {
    pb_varint(out, ((field as u64) << 3) | (wire_type as u64));
}

/// Encode a length-delimited bytes field (wire type 2).
pub fn pb_bytes(out: &mut Vec<u8>, field: u32, data: &[u8]) {
    pb_tag(out, field, 2);
    pb_varint(out, data.len() as u64);
    out.extend_from_slice(data);
}

/// Encode a length-delimited UTF-8 string field (wire type 2).
pub fn pb_string(out: &mut Vec<u8>, field: u32, s: &str) {
    pb_bytes(out, field, s.as_bytes());
}

/// Encode a varint field (wire type 0).
pub fn pb_u64(out: &mut Vec<u8>, field: u32, val: u64) {
    pb_tag(out, field, 0);
    pb_varint(out, val);
}

/// Build a synthetic `FieldDescriptorProto` payload.
pub fn pb_field_descriptor(
    name: &str,
    number: u64,
    label: u64,
    field_type: u64,
    type_name: Option<&str>,
    oneof_index: Option<u64>,
    proto3_optional: bool,
) -> Vec<u8> {
    let mut f = Vec::new();
    pb_string(&mut f, 1, name);
    pb_u64(&mut f, 3, number);
    pb_u64(&mut f, 4, label);
    pb_u64(&mut f, 5, field_type);
    if let Some(tn) = type_name {
        pb_string(&mut f, 6, tn);
    }
    if let Some(oi) = oneof_index {
        pb_u64(&mut f, 9, oi);
    }
    if proto3_optional {
        pb_u64(&mut f, 17, 1);
    }
    f
}

/// Build a `FileDescriptorSet` containing a `proto3` file with message, nested message, enum, and service.
pub fn build_proto3_fds() -> Vec<u8> {
    // Nested message: Detail { string note = 1; }
    let mut nested = Vec::new();
    pb_string(&mut nested, 1, "Detail");
    pb_bytes(
        &mut nested,
        2,
        &pb_field_descriptor("note", 1, 1, 9, None, None, false),
    );

    // Enum: Status { STATUS_UNSPECIFIED = 0; STATUS_OK = 1; }
    let mut ev0 = Vec::new();
    pb_string(&mut ev0, 1, "STATUS_UNSPECIFIED");
    pb_u64(&mut ev0, 2, 0);
    let mut ev1 = Vec::new();
    pb_string(&mut ev1, 1, "STATUS_OK");
    pb_u64(&mut ev1, 2, 1);
    let mut en = Vec::new();
    pb_string(&mut en, 1, "Status");
    pb_bytes(&mut en, 2, &ev0);
    pb_bytes(&mut en, 2, &ev1);

    // Message: ProbeRequest { string id = 1; Detail detail = 2; Status status = 3; }
    let mut msg = Vec::new();
    pb_string(&mut msg, 1, "ProbeRequest");
    pb_bytes(
        &mut msg,
        2,
        &pb_field_descriptor("id", 1, 1, 9, None, None, false),
    );
    pb_bytes(
        &mut msg,
        2,
        &pb_field_descriptor(
            "detail",
            2,
            1,
            11,
            Some(".demo.v1.ProbeRequest.Detail"),
            None,
            false,
        ),
    );
    pb_bytes(
        &mut msg,
        2,
        &pb_field_descriptor("status", 3, 1, 14, Some(".demo.v1.Status"), None, false),
    );
    pb_bytes(&mut msg, 3, &nested);

    // Service: ProbeService { rpc Check(ProbeRequest) returns (ProbeRequest); }
    let mut method = Vec::new();
    pb_string(&mut method, 1, "Check");
    pb_string(&mut method, 2, ".demo.v1.ProbeRequest");
    pb_string(&mut method, 3, ".demo.v1.ProbeRequest");
    let mut svc = Vec::new();
    pb_string(&mut svc, 1, "ProbeService");
    pb_bytes(&mut svc, 2, &method);

    // FileDescriptorProto
    let mut file = Vec::new();
    pb_string(&mut file, 1, "demo/v1/probe.proto");
    pb_string(&mut file, 2, "demo.v1");
    pb_bytes(&mut file, 4, &msg);
    pb_bytes(&mut file, 5, &en);
    pb_bytes(&mut file, 6, &svc);
    pb_string(&mut file, 12, "proto3");

    let mut fds = Vec::new();
    pb_bytes(&mut fds, 1, &file);
    fds
}

/// Build a `FileDescriptorSet` containing a `proto2` file with `required`/`optional`/`repeated`,
/// `group`, `extensions`, and `reserved`.
pub fn build_proto2_fds() -> Vec<u8> {
    // Group nested message: LegacyGroup { optional int32 code = 1; }
    let mut grp = Vec::new();
    pb_string(&mut grp, 1, "LegacyGroup");
    pb_bytes(
        &mut grp,
        2,
        &pb_field_descriptor("code", 1, 1, 5, None, None, false),
    );

    // Extension range 100..200
    let mut ext_range = Vec::new();
    pb_u64(&mut ext_range, 1, 100);
    pb_u64(&mut ext_range, 2, 200);

    // Reserved range 50..55 and reserved name "obsolete"
    let mut res_range = Vec::new();
    pb_u64(&mut res_range, 1, 50);
    pb_u64(&mut res_range, 2, 55);

    let mut msg = Vec::new();
    pb_string(&mut msg, 1, "LegacyPacket");
    pb_bytes(
        &mut msg,
        2,
        &pb_field_descriptor("seq", 1, 2, 3, None, None, false),
    );
    pb_bytes(
        &mut msg,
        2,
        &pb_field_descriptor("tags", 2, 3, 9, None, None, false),
    );
    pb_bytes(
        &mut msg,
        2,
        &pb_field_descriptor(
            "legacygroup",
            3,
            1,
            10,
            Some(".legacy.v1.LegacyPacket.LegacyGroup"),
            None,
            false,
        ),
    );
    pb_bytes(&mut msg, 3, &grp);
    pb_bytes(&mut msg, 5, &ext_range);
    pb_bytes(&mut msg, 9, &res_range);
    pb_string(&mut msg, 10, "obsolete");

    let mut file = Vec::new();
    pb_string(&mut file, 1, "legacy/v1/packet.proto");
    pb_string(&mut file, 2, "legacy.v1");
    pb_bytes(&mut file, 4, &msg);
    pb_string(&mut file, 12, "proto2");

    let mut fds = Vec::new();
    pb_bytes(&mut fds, 1, &file);
    fds
}

/// Build a `FileDescriptorSet` with `map_entry`, real `oneof`, and `proto3_optional`.
pub fn build_map_oneof_fds() -> Vec<u8> {
    // LabelsEntry nested message with MessageOptions { map_entry = true (field 7) }
    let mut m_opts = Vec::new();
    pb_u64(&mut m_opts, 7, 1);

    let mut map_entry = Vec::new();
    pb_string(&mut map_entry, 1, "LabelsEntry");
    pb_bytes(
        &mut map_entry,
        2,
        &pb_field_descriptor("key", 1, 1, 9, None, None, false),
    );
    pb_bytes(
        &mut map_entry,
        2,
        &pb_field_descriptor("value", 2, 1, 9, None, None, false),
    );
    pb_bytes(&mut map_entry, 7, &m_opts);

    let mut oo_choice = Vec::new();
    pb_string(&mut oo_choice, 1, "choice");
    let mut oo_opt = Vec::new();
    pb_string(&mut oo_opt, 1, "_nickname");

    let mut msg = Vec::new();
    pb_string(&mut msg, 1, "ConfigEntry");
    pb_bytes(
        &mut msg,
        2,
        &pb_field_descriptor(
            "labels",
            1,
            3,
            11,
            Some(".cfg.v1.ConfigEntry.LabelsEntry"),
            None,
            false,
        ),
    );
    pb_bytes(
        &mut msg,
        2,
        &pb_field_descriptor("raw_text", 2, 1, 9, None, Some(0), false),
    );
    pb_bytes(
        &mut msg,
        2,
        &pb_field_descriptor("raw_code", 3, 1, 5, None, Some(0), false),
    );
    pb_bytes(
        &mut msg,
        2,
        &pb_field_descriptor("nickname", 4, 1, 9, None, Some(1), true),
    );
    pb_bytes(&mut msg, 3, &map_entry);
    pb_bytes(&mut msg, 8, &oo_choice);
    pb_bytes(&mut msg, 8, &oo_opt);

    let mut file = Vec::new();
    pb_string(&mut file, 1, "cfg/v1/config.proto");
    pb_string(&mut file, 2, "cfg.v1");
    pb_bytes(&mut file, 4, &msg);
    pb_string(&mut file, 12, "proto3");

    let mut fds = Vec::new();
    pb_bytes(&mut fds, 1, &file);
    fds
}

/// Build a `FileDescriptorSet` with `syntax = "editions"`, `edition = 2026`, and a custom option `>= 1000`.
pub fn build_edition_and_custom_opt_fds() -> Vec<u8> {
    let mut msg = Vec::new();
    pb_string(&mut msg, 1, "EditionMsg");
    pb_bytes(
        &mut msg,
        2,
        &pb_field_descriptor("title", 1, 1, 9, None, None, false),
    );

    // FileOptions with custom extension field 50001 (wire type 0, value 1)
    let mut file_opts = Vec::new();
    pb_string(&mut file_opts, 11, "example.invalid/ed/v1"); // go_package
    pb_u64(&mut file_opts, 50001, 1);

    let mut file = Vec::new();
    pb_string(&mut file, 1, "ed/v1/edition.proto");
    pb_string(&mut file, 2, "ed.v1");
    pb_bytes(&mut file, 4, &msg);
    pb_bytes(&mut file, 8, &file_opts);
    pb_string(&mut file, 12, "editions");
    pb_u64(&mut file, 14, 2026);

    let mut fds = Vec::new();
    pb_bytes(&mut fds, 1, &file);
    fds
}

/// Wrap raw read-only payload bytes into a minimal valid little-endian ELF64 with one `PT_LOAD` (`PF_R`) segment.
pub fn wrap_elf64_rodata(payload: &[u8]) -> Vec<u8> {
    let ehdr_size: usize = 64;
    let phdr_size: usize = 56;
    let data_offset = ehdr_size + phdr_size;
    let total_size = data_offset + payload.len();
    let mut elf = vec![0u8; total_size];

    // ELF64 header
    elf[0..4].copy_from_slice(b"\x7fELF");
    elf[4] = 2; // EI_CLASS = ELFCLASS64
    elf[5] = 1; // EI_DATA = ELFDATA2LSB
    elf[6] = 1; // EI_VERSION = EV_CURRENT
    elf[16..18].copy_from_slice(&2u16.to_le_bytes()); // ET_EXEC
    elf[18..20].copy_from_slice(&0x3Eu16.to_le_bytes()); // EM_X86_64
    elf[20..24].copy_from_slice(&1u32.to_le_bytes()); // e_version
    elf[32..40].copy_from_slice(&(ehdr_size as u64).to_le_bytes()); // e_phoff
    elf[52..54].copy_from_slice(&(ehdr_size as u16).to_le_bytes()); // e_ehsize
    elf[54..56].copy_from_slice(&(phdr_size as u16).to_le_bytes()); // e_phentsize
    elf[56..58].copy_from_slice(&1u16.to_le_bytes()); // e_phnum

    // PT_LOAD (type=1), PF_R (flags=4)
    let p = ehdr_size;
    elf[p..p + 4].copy_from_slice(&1u32.to_le_bytes()); // p_type = PT_LOAD
    elf[p + 4..p + 8].copy_from_slice(&4u32.to_le_bytes()); // p_flags = PF_R
    elf[p + 8..p + 16].copy_from_slice(&0u64.to_le_bytes()); // p_offset
    elf[p + 16..p + 24].copy_from_slice(&0x400000u64.to_le_bytes()); // p_vaddr
    elf[p + 24..p + 32].copy_from_slice(&0x400000u64.to_le_bytes()); // p_paddr
    elf[p + 32..p + 40].copy_from_slice(&(total_size as u64).to_le_bytes()); // p_filesz
    elf[p + 40..p + 48].copy_from_slice(&(total_size as u64).to_le_bytes()); // p_memsz
    elf[p + 48..p + 56].copy_from_slice(&0x1000u64.to_le_bytes()); // p_align

    elf[data_offset..].copy_from_slice(payload);
    elf
}

// ============================================================================
// Synthetic SHM Fixture Builder (F10)
// ============================================================================

/// Build a 1 MiB synthetic `snatcher_vla_shm.bin` buffer in memory.
pub fn build_shm_buffer(
    width: u16,
    height: u16,
    frame_counter: u32,
    magic: u32,
    pcm_tone_hz: Option<f64>,
) -> Vec<u8> {
    let mut buf = vec![0u8; 1_048_576];
    buf[0..4].copy_from_slice(&magic.to_le_bytes());
    buf[4..8].copy_from_slice(&1u32.to_le_bytes()); // version
    buf[8..12].copy_from_slice(&frame_counter.to_le_bytes());
    buf[12..20].copy_from_slice(&1_700_000_000_000u64.to_le_bytes());
    buf[20..22].copy_from_slice(&width.to_le_bytes());
    buf[22..24].copy_from_slice(&height.to_le_bytes());
    buf[24..26].copy_from_slice(&24u16.to_le_bytes()); // bpp
    buf[26..28].copy_from_slice(&1u16.to_le_bytes()); // format RGB24

    // Optional PCM ring buffer at 56..32824 (16384 * i16)
    if let Some(hz) = pcm_tone_hz {
        buf[40..44].copy_from_slice(&16_384u32.to_le_bytes());
        buf[44..48].copy_from_slice(&0u32.to_le_bytes());
        for i in 0..16_384usize {
            let sample_f = (2.0 * std::f64::consts::PI * hz * (i as f64) / 44_100.0).sin();
            let sample = (sample_f * 16_000.0) as i16;
            let off = 56 + i * 2;
            buf[off..off + 2].copy_from_slice(&sample.to_le_bytes());
        }
    }

    // Paint non-zero RGB24 pattern at offset 32824
    let frame_offset = 32_824usize;
    let pixels = (width as usize).saturating_mul(height as usize);
    let max_pixels = (buf.len().saturating_sub(frame_offset)) / 3;
    for p in 0..pixels.min(max_pixels) {
        let base = frame_offset + p * 3;
        buf[base] = ((p * 7) & 0xFF) as u8;
        buf[base + 1] = ((p * 13) & 0xFF) as u8;
        buf[base + 2] = ((p * 29) & 0xFF) as u8;
    }
    buf
}

// ============================================================================
// Synthetic DAAD & Archive Fixture Builders (F11)
// ============================================================================

/// Compute CRC-16/ARC (`0xA001`) matching `daad_unpack.rs`.
pub fn crc16_arc(data: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for &b in data {
        crc ^= b as u16;
        for _ in 0..8 {
            crc = if (crc & 1) != 0 {
                (crc >> 1) ^ 0xA001
            } else {
                crc >> 1
            };
        }
    }
    crc
}

/// Build a valid synthetic DRC v2 `.ddb` binary (DOS target, big-endian pointers).
pub fn build_synthetic_ddb_v2() -> Vec<u8> {
    // Layout:
    // 0..60:   DRC v2 header (machine=0 DOS, base=0x0000, submachine=0x5F, process_count=1)
    // 60..68:  Vocabulary: 1 word ("LOOK" XOR 0xFF + id=1 + type=0 Verb) + 0x00 terminator
    // 80..82:  Process pointer table (pointers[1] = 80 -> process 0 at offset 82)
    // 82..86:  Process 0 entry 0: verb=1, noun=1, condact_addr=88
    // 86:      0x00 end of process 0 entries
    // 88..90:  CondAct stream: [0x1C (NEWLINE), 0xFF (STREAM_TERMINATOR)]
    let total_len = 90usize;
    let mut ddb = vec![0u8; total_len];
    ddb[0] = 2; // major_version = 2
    ddb[1] = 0x00; // DOS (0x0 << 4), English (0)
    ddb[2] = 0x5F; // submachine = 95
    ddb[7] = 1; // process_count = 1

    // Write pointers[1] = 80 (offset 8 + 1*2 = 10)
    ddb[10..12].copy_from_slice(&80u16.to_be_bytes());
    // Write pointers[7] = 60 (offset 8 + 7*2 = 22)
    ddb[22..24].copy_from_slice(&60u16.to_be_bytes());
    // Write pointers[12] = file_length = 90 (offset 8 + 12*2 = 32)
    ddb[32..34].copy_from_slice(&(total_len as u16).to_be_bytes());

    // Vocabulary entry at 60: 5 XOR-0xFF chars "LOOK " + id=1 + type=0 (Verb)
    let word = b"LOOK ";
    for (i, &ch) in word.iter().enumerate() {
        ddb[60 + i] = ch ^ 0xFF;
    }
    ddb[65] = 1; // word_id
    ddb[66] = 0; // VocabWordType::Verb
    ddb[67] = 0; // terminator

    // Process pointer table at 80: process 0 -> 82
    ddb[80..82].copy_from_slice(&82u16.to_be_bytes());
    // Process 0 entry 0 at 82: verb=1, noun=1, condact=88
    ddb[82] = 1;
    ddb[83] = 1;
    ddb[84..86].copy_from_slice(&88u16.to_be_bytes());
    ddb[86] = 0; // end of process 0

    // CondAct stream at 88: opcode 0x1C + terminator 0xFF
    ddb[88] = 0x1C;
    ddb[89] = 0xFF;

    ddb
}

/// Build an in-memory ZIP archive containing `(name, bytes)` entries.
pub fn build_synthetic_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let buf = std::io::Cursor::new(Vec::new());
    let mut writer = zip::ZipWriter::new(buf);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, bytes) in entries {
        writer.start_file(*name, opts).expect("start zip entry");
        writer.write_all(bytes).expect("write zip entry");
    }
    writer.finish().expect("finish zip").into_inner()
}

/// Build a synthetic MSX `.cas` tape image (`1F A6 DE BA CC 13 7D 74` magic + payload).
pub fn build_synthetic_msx_cas(payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0x1F, 0xA6, 0xDE, 0xBA, 0xCC, 0x13, 0x7D, 0x74];
    out.extend_from_slice(payload);
    out
}

/// Build a valid synthetic Amiga `DMS!` container with one stored (`mode=0`) track of `4096` bytes.
pub fn build_synthetic_dms_stored(fill_byte: u8) -> Vec<u8> {
    let mut hdr = vec![0u8; 56];
    hdr[0..4].copy_from_slice(b"DMS!");
    // general_info at 10..12 = 0 (unencrypted)
    let hdr_crc = crc16_arc(&hdr[4..54]);
    hdr[54..56].copy_from_slice(&hdr_crc.to_be_bytes());

    let payload = vec![fill_byte; 4096];
    let checksum: u16 = payload
        .iter()
        .fold(0u16, |acc, &b| acc.wrapping_add(b as u16));
    let data_crc = crc16_arc(&payload);

    let mut th = vec![0u8; 20];
    th[0..2].copy_from_slice(b"TR");
    th[2..4].copy_from_slice(&0u16.to_be_bytes()); // track_num = 0
    th[6..8].copy_from_slice(&(payload.len() as u16).to_be_bytes()); // packed_len
    th[10..12].copy_from_slice(&(payload.len() as u16).to_be_bytes()); // unpacked_len (> 2048 & % 512 == 0)
    th[13] = 0; // mode = NOCOMP / stored
    th[14..16].copy_from_slice(&checksum.to_be_bytes());
    th[16..18].copy_from_slice(&data_crc.to_be_bytes());
    let th_crc = crc16_arc(&th[0..18]);
    th[18..20].copy_from_slice(&th_crc.to_be_bytes());

    let mut out = Vec::with_capacity(hdr.len() + th.len() + payload.len());
    out.extend_from_slice(&hdr);
    out.extend_from_slice(&th);
    out.extend_from_slice(&payload);
    out
}

/// Create a populated DAAD preservation SQLite database matching `DAADCatalog` schema.
pub fn create_daad_sqlite_db(path: &Path) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create daad db dir");
    }
    let conn = Connection::open(path).expect("open daad db");
    conn.execute_batch(
        "CREATE TABLE sources (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            url TEXT,
            kind TEXT,
            fetched_at TEXT
        );
        CREATE TABLE artifacts (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            source_id INTEGER,
            filename TEXT,
            sha256 TEXT,
            size_bytes INTEGER,
            is_daad_payload INTEGER DEFAULT 0
        );
        CREATE TABLE version_evidence (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            artifact_id INTEGER,
            ddb_version TEXT,
            platform TEXT
        );
        CREATE TABLE games (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            game_id TEXT,
            title TEXT,
            platform TEXT,
            language TEXT,
            year INTEGER,
            publisher TEXT,
            author TEXT
        );
        INSERT INTO sources (url, kind, fetched_at) VALUES ('local://synthetic', 'archive', '2026-12-08T00:00:00Z');
        INSERT INTO artifacts (source_id, filename, sha256, size_bytes, is_daad_payload)
            VALUES (1, 'probe.ddb', 'deadbeef00000000', 90, 1);
        INSERT INTO version_evidence (artifact_id, ddb_version, platform)
            VALUES (1, '2.0', 'dos');
        INSERT INTO games (game_id, title, platform, language, year, publisher, author)
            VALUES ('synthetic-adventure', 'Synthetic Adventure', 'dos', 'en', 1990, 'TestPub', 'TestAuthor');",
    )
    .expect("populate daad db");
}
