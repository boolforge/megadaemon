//! MegaDaemon v13.4 — Catálogo MCP extendido.
//!
//! All new capabilities (framework, APK, repos, profile, messaging,
//! marcadores, batería, git, identidad, SSH) se publican como herramientas
//! MCP with the same contract as the rest: JSON Schema typed, errors
//! estructurados y `structuredContent` para clientes que lo saben usar.
//!
//! Security rule applied to the entire file: **no action that
//! modify the device, publish to a remote or kill running processes
//! sin `confirm: true`**.

use serde_json::{json, Value};

/// Definiciones de las herramientas nuevas.
pub fn tool_definitions() -> Value {
    // The tools in the "Titanium backups / catalog / plan" block
    // migration" and "Swift Backup container" live in their own module
    // (another file owner): here only the array is **extended** (a hunk)
    // so that the CLI, the MCP and the agent talk about the same code.
    let base = json!([
            {
                "name": "instrumentacion_agy",
                "description": "Antigravity (com.agy) instrumentation on the phone: the language server .so pointing to MegaDaemon's local gateway ('falso' mode: the daemon owns the original; or 'in situ': patched), MegaDaemon registered as a model, the MCP bridge inside Antigravity and the MITM (bind-mount) of the conversation DB. It is idempotent and it is applied ONLY every 60 s if something is missing. Actions: estado (what is applied right now), plan (what would be done), aplicar (applies what the configuration says), restore (puts the original .so back and unmounts the MITM).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "accion": { "type": "string", "enum": ["estado", "plan", "aplicar", "restore"], "default": "estado" },
                        "confirmar": { "type": "boolean", "default": false, "description": "Explicit confirmation to touch the app .so (destructive, but reversible)" },
                        "puerto": { "type": "integer", "description": "Local port of the MegaDaemon gateway (default 9090)" }
                    }
                }
            },
            {
                "name": "antigravity",
                "description": "Bridge to the agentic Antigravity IDE (com.agy) running on the phone: its local language server (127.0.0.1:45157, self-signed HTTPS) speaks Connect RPC and is opened with the CSRF token the SPA publishes in window.__APP_CONFIG__.csrfToken (header x-codeium-csrf-token). Actions: status | catalog | models | conversations | search | conversation | tasks | enqueue. catalog/models return the REAL model catalog with their real id and their obfuscated id (MODEL_PLACEHOLDER_*). enqueue puts work in the Antigravity agent: it burns quota and creates a conversation, so it requires confirm=true.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["status", "catalog", "models", "conversations", "search", "conversation", "tasks", "enqueue"], "default": "status" },
                        "query": { "type": "string", "description": "Text to search for in the conversations (action=search)" },
                        "cascade_id": { "type": "string", "description": "Id of the conversation (action=conversation)" },
                        "prompt": { "type": "string", "description": "Text to enqueue in the agent (action=enqueue)" },
                        "workspaces": { "type": "array", "items": { "type": "string" }, "description": "Workspace URIs for the agent (optional)" },
                        "limit": { "type": "integer", "description": "Maximum number of results (search, default 20)" },
                        "confirm": { "type": "boolean", "default": false }
                    },
                    "required": ["action"]
                }
            },
            {
                "name": "drive_backup",
                "description": "Google Drive from MegaDaemon itself: it uploads a file or a WHOLE directory (compressed into a ZIP) with resumable upload in 256 KiB chunks, SHA-256 verified locally and OAuth credentials read from the 0600 file. No curl, no dd, no scripts: all in Rust. Actions: upload | download | status. Uploading publishes the content to a remote: it requires confirm=true.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["upload", "sync", "download", "status"], "default": "upload" },
                        "path": { "type": "string", "description": "Local path to upload (file or directory)" },
                        "name": { "type": "string", "description": "Name in Drive (optional; by default, the one of the file)" },
                        "folder_id": { "type": "string", "description": "Target folder in Drive (empty = My Drive)" },
                        "workers": { "type": "integer", "default": 8, "description": "Parallel threads for sync (default 8)" },
                        "verify_delete": { "type": "boolean", "default": false, "description": "Delete the local copy after verifying the remote size (sync)" },
                        "file_id": { "type": "string", "description": "Drive id to download (action=download)" },
                        "dest": { "type": "string", "description": "Destination path of the download (action=download)" },
                        "confirm": { "type": "boolean", "default": false }
                    },
                    "required": ["confirm"]
                }
            },
            {
                "name": "channel_publish",
                "description": "It publishes the phone channel state (the quick tunnel URL and the stable DuckDNS channel URL) OUTSIDE the phone: it writes state/channel.json and publishes it to a public paste, so that the sandbox rediscovers the URL even if the tunnel is down. Publishing exposes a device URL on a public site: that is why it requires confirm=true.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "quick": { "type": "string", "description": "Current quick tunnel URL (optional)" },
                        "duckdns": { "type": "string", "description": "Stable DuckDNS URL (optional)" },
                        "ip_publica": { "type": "string", "description": "Public IP seen by the host (optional)" },
                        "cloudflared_pids": { "type": "string", "description": "cloudflared pids (optional)" },
                        "confirm": { "type": "boolean", "default": false }
                    },
                    "required": ["confirm"]
                }
            },
            {
                "name": "daad_harvester",
                "description": "Evidence-led DAAD database recognizer, full DDB IR extractor, interpreter fingerprinter, load-model verifier (10 retro targets), recursive media unpacker (ZIP, GZ, +3DOS, P00, TAP, TZX, D64, CPC DSK, ADF, DMS, FAT12), CondAct disassembler, and SQLite preservation catalog interface.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Path to the file, disk image, or state.db database" },
                        "action": { "type": "string", "enum": ["scan", "embedded", "media", "disasm", "catalog", "ir", "fingerprint", "load_model", "unpack"], "default": "scan" },
                        "platform": { "type": "string", "description": "Platform filter for catalog, dialect (v1/v2) for disasm, or target for load_model (amiga_hunk, atari_st_prg, c64_prg, c64_entry_state, cpc_amsdos, dos_mz, plus4_prg, zx_plus3dos, msx_z80, pcw_z80)" },
                        "query": { "type": "string", "description": "Search filter for catalog (title or id)" }
                    }
                }
            },
            {
                "name": "coding_agent",
                "description": "Autonomous multi-turn ReAct software engineering agent in pure Rust. Reads, edits, searches, and runs commands inside a sandboxed workspace using MegaDaemon's live provider vault with automatic SEERE fallback and JSONL session persistence.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "goal": { "type": "string", "description": "Software engineering goal to solve in the session" },
                        "workspace_root": { "type": "string", "description": "Root directory of the workspace (optional; default '.')" },
                        "model": { "type": "string", "description": "Preferred LLM model (optional)" },
                        "session_id": { "type": "string", "description": "JSONL session id to resume or tag (optional)" },
                        "max_turns": { "type": "integer", "default": 15, "description": "Maximum number of ReAct turns (default 15)" },
                        "allow_outside_workspace": { "type": "boolean", "default": false, "description": "Allow access outside workspace_root (default false)" }
                    },
                    "required": ["goal"]
                }
            },
            {
                "name": "go_retool",
                "description": "Pure-Rust Go binary reverse engineering toolset (ELF/PE/Mach-O container scan, Go 1.18+ pclntab function & package recovery, Ghidra JSON export, and stackmap inspection).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Path to the Go binary (ELF, PE or Mach-O)" },
                        "action": { "type": "string", "enum": ["analyze", "container", "functions", "ghidra_json"], "default": "analyze" },
                        "query": { "type": "string", "description": "Optional function name filter (accion functions)" },
                        "limit": { "type": "integer", "default": 200, "description": "Maximum number of functions to return" }
                    },
                    "required": ["path"]
                }
            },
            {
                "name": "es_eid",
                "description": "Spanish eID engine (FNMT Electronic Certificate .p12/.pfx via p12-keystore + x509-cert + rustls mTLS, and DNIe Electronic ID 3.0/4.0 via rdnie ATR/APDU).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["inspect_p12", "dnie_atr", "dnie_apdu"], "default": "inspect_p12" },
                        "path": { "type": "string", "description": "Path to .p12/.pfx file (inspect_p12)" },
                        "password": { "type": "string", "description": "PKCS#12 password (inspect_p12)" },
                        "atr_hex": { "type": "string", "description": "Hex ATR bytes (dnie_atr)" },
                        "pin": { "type": "string", "description": "DNIe PIN (dnie_apdu)" },
                        "digest_hex": { "type": "string", "description": "32-byte SHA-256 hex digest (dnie_apdu)" },
                        "key_ref": { "type": "integer", "default": 1 }
                    },
                    "required": ["action"]
                }
            },
            {
                "name": "ast_analyze",
                "description": "Tree-sitter Rust AST symbol extraction and syntax-error verification.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Path to .rs file" }
                    },
                    "required": ["path"]
                }
            },
            {
                "name": "re_disasm",
                "description": "Multi-ISA disassembler & provenance inspector (iced-x86, Capstone ARM64/ARM/x64, goblin + gimli DWARF).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["disasm", "provenance"], "default": "disasm" },
                        "arch": { "type": "string", "enum": ["arm64", "arm", "x86_64", "x86_32"], "default": "arm64" },
                        "hex": { "type": "string", "description": "Hex machine code bytes (disasm)" },
                        "base_addr": { "type": "string", "description": "Hex base address e.g. 0x400000" },
                        "max_insns": { "type": "integer", "default": 64 },
                        "path": { "type": "string", "description": "Binary path (provenance)" }
                    }
                }
            },
            {
                "name": "re_spec",
                "description": "The engine of the LTO-Decomp specification: the structural checks (NDJSON with a real exit code), the obligations that are still open and the context of the agent (the obligations, the absolute set, the guarantee classes and the map of the sections).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "accion": { "type": "string", "enum": ["obligations", "check", "context"], "default": "obligations" },
                        "spec": { "type": "string", "description": "Path of the specification (for the check and the context)" },
                        "only": { "type": "string", "description": "Comma separated checks: overlap, polarity, align, conformal, badges, lint" }
                    }
                }
            },
            {
                "name": "job_queue",
                "description": "Durable SQLite job queue with leases, idempotency keys, retries, and crash recovery.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["enqueue", "claim", "complete", "fail", "cancel", "list"], "default": "list" },
                        "kind": { "type": "string" },
                        "payload": { "type": "object" },
                        "idempotency_key": { "type": "string" },
                        "id": { "type": "integer" },
                        "error": { "type": "string" },
                        "limit": { "type": "integer", "default": 50 }
                    }
                }
            },
            {
                "name": "rhai_eval",
                "description": "Resource-bounded sandboxed Rhai scripting engine.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "script": { "type": "string" },
                        "max_ops": { "type": "integer", "default": 50000 }
                    },
                    "required": ["script"]
                }
            },
            {
                "name": "term_snapshot",
                "description": "Parse raw ANSI/VT terminal output into a rendered vt100 screen snapshot.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "raw": { "type": "string" },
                        "rows": { "type": "integer", "default": 24 },
                        "cols": { "type": "integer", "default": 80 }
                    },
                    "required": ["raw"]
                }
            },
            {
                "name": "tool_audit",
                "description": "Query recent tool invocations and policy decisions from the SQLite audit journal.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "limit": { "type": "integer", "default": 30 }
                    }
                }
            },
            {
                "name": "drive_vfs",
                "description": "Google Drive Virtual Filesystem (ls, stat, read, find, mkdir, write, move) with SQLite metadata cache for browsing MakeMKV-RE-v6-backup, playground-sdk-research/output, etc. 'move' is the REAL engine to organize the Drive (move an item into another folder).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["ls", "stat", "read", "find", "mkdir", "write", "move"], "default": "ls" },
                        "to": { "type": "string", "description": "Target folder (for move), e.g. drive:/MegaDaemon/Projects" },
                        "path": { "type": "string", "description": "VFS path e.g. drive:/MakeMKV-RE-v6-backup" },
                        "query": { "type": "string", "description": "Search substring (find)" },
                        "local_path": { "type": "string", "description": "Local source path (write)" },
                        "remote_name": { "type": "string", "description": "Target filename (write)" },
                        "max_bytes": { "type": "integer", "default": 65536 },
                        "limit": { "type": "integer", "default": 100 }
                    }
                }
            },
            {
                "name": "plugin_data",
                "description": "PLUGIN_DATA per IDENTITY (pattern 9 of docs/DISENO_PATRONES_CLI_RUST.md): a plugin's data lives in <estado>/plugins/<identidad>, WITHOUT the version, so it survives plugin updates (and it is removed when the plugin is uninstalled). Globs are validated without '..', '#' nor '@' (anti path-traversal). Actions: 'validar_glob', 'validar_identidad', 'listar', 'plugins', 'escribir', 'leer', 'purgar'.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["validar_glob", "validar_identidad", "listar", "plugins", "escribir", "leer", "purgar"], "default": "listar" },
                        "identidad": { "type": "string", "description": "Plugin identity (lowercase ASCII, digits, '.', '_', '-')" },
                        "nombre": { "type": "string", "description": "Name of the data file (without separators)" },
                        "contenido": { "type": "string", "description": "Content to write (UTF-8)" },
                        "glob": { "type": "string", "description": "Glob to validate (without '..', '#' nor '@')" }
                    }
                }
            },
            {
                "name": "cache_keepalive",
                "description": "KEEPALIVE of the provider prompt cache (pattern 2 of docs/DISENO_PATRONES_CLI_RUST.md): it decides which entries form the CACHEABLE PREFIX (the initial run of stable entries; a tool or dynamic content cuts it), computes its signature and says whether the cache is still alive (reuse), has expired (refresh) or is gone (invalidated). It saves money: a stable prefix is billed at cache price. Actions: 'prefijo', 'evaluar', 'politica'.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["prefijo", "evaluar", "politica"], "default": "prefijo" },
                        "entradas": { "type": "string", "description": "Prompt entries: 'sistema:texto|usuario:texto|herramienta:texto'" },
                        "ahora_s": { "type": "integer", "description": "Turn clock in seconds (deterministic)" }
                    }
                }
            },
            {
                "name": "compaction_epoch",
                "description": "COMPACTION BY EPOCH, without deleting (pattern 4 of docs/DISENO_PATRONES_CLI_RUST.md): compaction marks an epoch instead of truncating; the previous history REMAINS queryable. It models the history of a session (list of messages), returns the epochs, the LIVE VIEW (only the current epoch) and the full history, and allows reverting to an earlier epoch without touching the history. Actions: 'epochs', 'vista', 'revertir'.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["epochs", "vista", "revertir"], "default": "epochs" },
                        "session_id": { "type": "string", "description": "Id of the session" },
                        "mensajes": { "type": "array", "description": "History: [{'rol':'user','contenido':'...'}]", "items": { "type": "object" } },
                        "resumen": { "type": "string", "description": "Summary that opens the new epoch" },
                        "presupuesto_chars": { "type": "integer", "description": "Live view budget: if it is not given, the MODEL threshold (catalog) is used and, if there is no model either, it always compacts" },
                        "modelo": { "type": "string", "description": "Session model: its compaction threshold comes from the catalog (pattern 5b)" },
                        "epoch": { "type": "integer", "description": "Epoch to revert to" }
                    }
                }
            },
            {
                "name": "acp_transport",
                "description": "JSON-RPC 2.0 TRANSPORT of ACP v1 (docs/DECISION_ACP.md §3): it parses a line from the wire (one line per message, NDJSON), returns it classified (request/notification/response) and frames messages. Over stdio the framing is NDJSON; LSP framing is rejected with a clear message.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["parsear", "enmarcar"], "default": "parsear" },
                        "linea": { "type": "string", "description": "The line from the wire (JSON-RPC)" },
                        "metodo": { "type": "string", "description": "Method to frame" }
                    }
                }
            },
            {
                "name": "acp_sesion",
                "description": "ACP v1 SESSION LIFECYCLE (docs/DECISION_ACP.md §3): new/list/cancel/resume/fork. MEASURED (ACP log, 2026-11-26): loadSession 39/41, sessionList 35/41, sessionResume 25/41, sessionFork 18/41, and sessionStop 0/41 (NOT the common minimum). The fork creates a CHILD that keeps the parent's history (the 'forest'), without touching the parent.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["nueva", "listar", "cancelar", "reanudar", "fork", "bosque", "update", "historial"], "default": "listar" },
                        "session_id": { "type": "string", "description": "Id of the session" },
                        "cwd": { "type": "string", "description": "Working directory" },
                        "tipo": { "type": "string", "enum": ["agente", "usuario", "pensamiento"], "default": "agente", "description": "Which kind of update is emitted (action=update)" },
                        "texto": { "type": "string", "description": "Content of the update (action=update)" }
                    }
                }
            },
            {
                "name": "acp_permisos",
                "description": "ACP PERMISSIONS (mdaemon/policy/evaluate and mdaemon/sandbox/describe): the verdict of the repo policy with the order DENY > ASK > ALLOW, and the REAL isolation of this machine (bwrap / seatbelt). The logical permission and the isolation are the same object: 'tool_policy.rs' decides and 'sandbox_linux.rs' compiles that decision into an isolation rule.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["evaluar", "describir"], "default": "describir" },
                        "tool": { "type": "string", "description": "Tool name" },
                        "args": { "type": "object", "description": "Tool arguments" },
                        "caller": { "type": "string", "description": "Who is asking (for the policy context)" },
                        "workspace_root": { "type": "string", "description": "Root of the workspace" }
                    }
                }
            },
            {
                "name": "drive_tubo",
                "description": "THE PIPE: Google Drive as an EXTERNAL store (native in Rust, no scripts). 'listar'/'inventario' lists what is in the folder; 'subir' uploads a file or a FOLDER (packaged as .tar.gz); 'bajar' downloads and verifies the sha256; 'tubo' = upload + VERIFY + delete the local copy (it only deletes if the sha256 matches). Meant for when the disk quota is the bottleneck.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["listar", "inventario", "subir", "bajar", "tubo"], "default": "listar" },
                        "path": { "type": "string", "description": "Local path to upload (subir/tubo) or local destination (bajar)" },
                        "file_id": { "type": "string", "description": "Id of the file in Drive (bajar)" },
                        "folder_id": { "type": "string", "description": "Target Drive folder (if it is not given, it is looked up by name)" },
                        "carpeta": { "type": "string", "description": "Name of the Drive folder (default 'megadaemon-backup')" },
                        "nombre": { "type": "string", "description": "Remote name (if it is not given, the one of the file; folders are called <nombre>.tar.gz)" },
                        "borrar_local": { "type": "boolean", "default": false, "description": "In 'tubo': delete the local copy after verifying (only if the sha256 matches)" },
                        "limit": { "type": "integer", "default": 200 }
                    }
                }
            },
            {
                "name": "retro_apk_tools",
                "description": "Pure-Rust Retro & Android binary tools (AXML AndroidManifest decoder, 1bpp 8x8 font extractor, Saturn VDP2 CRAM palette inspector, ScummVM savegame parser).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["axml", "font_1bpp", "saturn_palette", "scummvm_save"], "default": "axml" },
                        "path": { "type": "string", "description": "Path to binary file" },
                        "max_chars": { "type": "integer", "default": 64 },
                        "endian": { "type": "string", "enum": ["be", "le"], "default": "be" }
                    },
                    "required": ["path"]
                }
            },

            {
                "name": "clipboard",
                "description": "Distributed clipboard: history with deduplication and expiry, search, classification (url/phone/code) and synchronization between nodes. Anything that looks like a secret (key, token, OTP) is marked SENSITIVE and is NOT persisted in the history nor propagated over the mesh. Actions: list, put, get, copy, clear, search, status.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["list", "put", "get", "copy", "clear", "search", "status"], "default": "list" },
                        "text": { "type": "string", "description": "text to store (accion put)" },
                        "query": { "type": "string", "description": "text to search (accion search)" },
                        "id": { "type": "string", "description": "id of a specific item (actions get/copy)" },
                        "origin": { "type": "string", "description": "origin of the item (app package)" },
                        "limit": { "type": "number", "description": "maximum number of results" }
                    }
                }
            },

            {
                "name": "doctor",
                "description": "Diagnosis and recovery of the phone in ONE command, with the forensic binary written in C (mddoctor, 43 KB, <1 MB of RAM): it works WHEN the daemon is broken. Actions: doctor (facts + verdict), salud (real tunnel URL, tunnel DNS and TCP, /health over sockets without curl or wget, processes, SHA-256 and ELF of the binary in service), entorno (the REAL process permissions: capabilities, seccomp, mounts, limits, SELinux), repair (fixes what can be fixed without the daemon; aplicar=true runs it and requires confirmar=true), scan (raw facts), recover (recovery plan; aplicar=true runs it and requires confirmar=true), reconectar (restarts the tunnel and/or the daemon, waits for /health and SAYS the new URL: the way to regain control of a phone that went away; aplicar=true does it and requires confirmar=true), todo (doctor+salud in one report), selftest (it tests its own probes). If the binary is missing, it returns the native diagnosis.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "accion": { "type": "string", "enum": ["doctor", "salud", "entorno", "repair", "reconectar", "scan", "recover", "todo", "selftest"], "default": "doctor" },
                        "aplicar": { "type": "boolean", "description": "In accion=recover or repair: execute instead of only showing the plan." },
                        "confirmar": { "type": "boolean", "description": "Required if aplicar=true (destructive actions)." },
                        "espera": { "type": "integer", "description": "In accion=salud or todo: seconds of waiting for /health before giving up." }
                    }
                }
            },
            {
                "name": "capabilities",
                "description": "Catalog of MegaDaemon capabilities with REAL verification of the dependencies on the device (binaries, paths, modules). It also returns the catalog fingerprint to detect drift between versions.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["verify", "manifest", "summary"], "default": "verify" }
                    }
                }
            },
            {
                "name": "env_introspect",
                "description": "It asks the REAL ENVIRONMENT of the device (partitions, /dev, binaries, apps, RAM, paths, props, processes) and answers with the truth: source + ts + device. If something does not exist it returns available:false + reason. It never invents.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "question": { "type": "string", "description": "question in natural language (\"does NPU.bin exist?\")" },
                        "action": { "type": "string", "enum": ["partitions", "dev", "binaries", "app", "ram", "path", "prop", "processes", "help"] },
                        "filter": { "type": "string", "description": "filter for action=binaries (name of the binary)" },
                        "package": { "type": "string", "description": "package for action=app" }
                    },
                    "required": ["question"]
                }
            },
            {
                "name": "alerts",
                "description": "Alert system: it evaluates the real rules (battery, thermal, disk, queue, appointments) or lists/acknowledges the raised alerts.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["check", "list", "ack", "status", "prune"] },
                        "id": { "type": "string" },
                        "severity": { "type": "string", "enum": ["info", "warn", "crit"] },
                        "limit": { "type": "integer", "default": 50 }
                    }
                }
            },
            {
                "name": "agent",
                "description": "Agentic core: it turns a goal into a plan of tasks and runs it. It uses the local LLM when it is available (0 tokens) and a deterministic heuristic planner otherwise.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["plan", "run", "status"] },
                        "goal": { "type": "string" },
                        "prefer_llm": { "type": "boolean", "default": true },
                        "model": { "type": "string", "description": "the provider id or model the planner must use (no silent fallback to another provider)" },
                        "max_tasks": { "type": "integer", "default": 5 }
                    },
                    "required": ["goal"]
                }
            },
            {
                "name": "task_submit",
                "description": "Assigns a task to MegaDaemon: the goal, the context, the constraints, the acceptance criteria, the files, the output format, the budget and the provider policy. The daemon PLANS the task first (a free provider of the rotation writes the steps, their acceptance criteria, the risks, the dependencies and the step that proves the goal) and then EXECUTES it with the agent loop. It answers with the id of the task, its state, its plan and its result. The submission is idempotent: the same idempotency_key returns the same task.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "goal": { "type": "string", "description": "What has to be done." },
                        "context": { "type": "string", "description": "The context of the goal (the code, the notes, the history)." },
                        "constraints": { "type": "array", "items": { "type": "string" } },
                        "acceptance_criteria": { "type": "array", "items": { "type": "string" }, "description": "How the owner knows that the task is finished." },
                        "files": { "type": "array", "items": { "type": "string" } },
                        "output_format": { "type": "string" },
                        "budget": {
                            "type": "object",
                            "properties": {
                                "max_calls": { "type": "integer", "description": "Maximum calls to a model for the whole task." },
                                "max_tokens": { "type": "integer" },
                                "timeout_s": { "type": "integer" }
                            }
                        },
                        "provider_policy": {
                            "type": "object",
                            "properties": {
                                "preferred": { "type": "array", "items": { "type": "string" }, "description": "The providers the owner asks for (they go first)." },
                                "allow_local": { "type": "boolean", "default": true },
                                "max_providers": { "type": "integer", "default": 3 }
                            }
                        },
                        "idempotency_key": { "type": "string", "description": "The same key returns the same task (it never runs it twice)." },
                        "run_now": { "type": "boolean", "default": true, "description": "true = the daemon runs it right away; false = it waits in the queue." }
                    },
                    "required": ["goal"]
                }
            },
            {
                "name": "task_status",
                "description": "The state of an assigned task: queued, running, needs_input, done, failed or canceled. It also says which provider is running it and how much it has spent.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "string", "description": "The id of the task." }
                    },
                    "required": ["id"]
                }
            },
            {
                "name": "task_result",
                "description": "The answer of an assigned task: the result, the artifacts, the log path, the usage, the error (if it failed), the plan that was written before the work and the provider that did the work.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "string", "description": "The id of the task." }
                    },
                    "required": ["id"]
                }
            },
            {
                "name": "task_plan",
                "description": "The STRUCTURED plan of a goal, without running anything: the steps with their acceptance criteria, the risks, the dependencies, the next action and the step that proves the goal. A free provider of the rotation writes it; when no provider answers, the plan is the heuristic one and it SAYS so.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "goal": { "type": "string", "description": "What has to be done." },
                        "context": { "type": "string" },
                        "constraints": { "type": "array", "items": { "type": "string" } },
                        "acceptance_criteria": { "type": "array", "items": { "type": "string" } },
                        "files": { "type": "array", "items": { "type": "string" } },
                        "output_format": { "type": "string" }
                    },
                    "required": ["goal"]
                }
            },
            {
                "name": "apk_inventory",
                "description": "Inventory and analysis of the installed APKs: binary manifest (AXML) with permissions and components, DEX, native libraries, SHA-256, manifest fingerprint and change detection between versions.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["inventory", "analyze", "dump", "drift"], "default": "inventory" },
                        "path": { "type": "string" },
                        "limit": { "type": "integer", "default": 50 },
                        "dest_dir": { "type": "string" },
                        "known": { "type": "object", "description": "previous manifest to compare against" }
                    }
                }
            },
            {
                "name": "re_masivo",
                "description": "Massive per-app RE: (1) WORKLIST: which apps watch for root, prioritized and WITH THE WHY (score + reasons); (2) ANALIZAR: one app as a unit of work with a budget (time/bytes/signals) and its own NDJSON log; (3) DIGEST: a compact table (one line per app) instead of the full dumps, to save tokens. Observation only: it modifies nothing.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["worklist", "analizar", "analizar_lote", "digest", "bitacora"], "default": "worklist" },
                        "paquete": { "type": "string" },
                        "limite": { "type": "integer", "default": 25 },
                        "solo_terceros": { "type": "boolean", "default": true },
                        "lineas": { "type": "integer", "default": 50 },
                        "max_apps": { "type": "integer", "default": 25 },
                        "max_por_app_ms": { "type": "integer", "default": 20000 },
                        "max_por_app_bytes": { "type": "integer", "default": 201326592 },
                        "max_senales_por_app": { "type": "integer", "default": 12 }
                    }
                }
            },
            {
                "name": "dex_decompile",
                "description": "DEX decompiler in pure Rust (no Java, dex2jar or Ghidra): pseudo-Java per class, Dalvik disassembly, deobfuscation map (obfuscated names, encrypted strings, control flow) and the DEX strings. It accepts a loose .dex or an APK (it extracts classes*.dex).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["decompile", "strings", "obfuscation"], "default": "decompile" },
                        "path": { "type": "string", "description": "ABSOLUTE path of a .dex or of an APK" }
                    },
                    "required": ["path"]
                }
            },
            {
                "name": "app_intel",
                "description": "Intelligence of AI apps (Claude, ChatGPT/Codex, Gemini, DeepSeek, Kimi, MiniMax, Grok, Manus, Cursor, Windsurf, Antigravity): local data paths, session formats, endpoints, idempotent export/import plan and interoperability notes without API key. Secrets are always redacted.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["profiles", "profile", "scan", "exchange", "notes"], "default": "profiles" },
                        "id": { "type": "string" },
                        "root": { "type": "string", "description": "root directory of the app data" }
                    }
                }
            },
            {
                "name": "root_hide",
                "description": "Root hiding audit: leak signals matrix per app (su, Magisk, Zygisk, Xposed, props, Play Integrity), remediation plan with reversible actions and the layout of the own Magisk module.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["audit", "plan", "magisk_layout"], "default": "audit" },
                        "packages": { "type": "array", "items": { "type": "string" } }
                    }
                }
            },
            {
                "name": "store_manager",
                "description": "Universal store/repo manager: it registers stores (repo, Magisk module, APK, payload, tool), downloads and caches their index, verifies it (sha256 per entry and optional RSA signature of the index), searches entries and installs them with hash verification. No third-party SDKs nor external binaries. Actions: list, add, remove, refresh, search, plan, install, stats.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["list", "add", "remove", "refresh", "search", "plan", "install", "stats"], "default": "list" },
                        "id": { "type": "string", "description": "Store identifier" },
                        "name": { "type": "string" },
                        "kind": { "type": "string", "enum": ["repo", "magisk", "apk", "payload", "tool"], "default": "repo" },
                        "base_url": { "type": "string" },
                        "index_path": { "type": "string" },
                        "public_key": { "type": "string", "description": "Public RSA key in base64 with the n:e format" },
                        "trust": { "type": "string", "enum": ["sha256", "signed"], "default": "sha256" },
                        "query": { "type": "string" },
                        "entry": { "type": "string", "description": "id of the entry to install" },
                        "confirm": { "type": "boolean", "default": false }
                    }
                }
            },
            {
                "name": "root_detectors",
                "description": "Apps that DETECT root, measured on the device: it extracts the real string table of the DEX of each APK, looks for detection signatures (su paths, Magisk, props, Xposed/Frida, Play Integrity, emulator, Knox) and adds the dynamic evidence seen in logcat. Every finding carries the exact string and the file it came from.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["scan", "summary"], "default": "scan" },
                        "limit": { "type": "integer", "default": 40 },
                        "scope": { "type": "string", "enum": ["third_party", "all"], "default": "third_party" }
                    }
                }
            },
            {
                "name": "root_consumers",
                "description": "Apps that USE root, measured on the device: real Magisk policies (deny list and allow list read from the Magisk app database or from `magisk --sqlite`), installed root managers and `su` events observed in logcat together with the app that requested them.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["scan", "summary"], "default": "scan" }
                    }
                }
            },
            {
                "name": "repo_updates",
                "description": "Automatic app updates from repositories (F-Droid, Obtainium). It computes the update plan by comparing versions; downloading and installing requires explicit confirmation.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["repos", "status", "plan", "watch", "download", "install"] },
                        "repo_id": { "type": "string" },
                        "package": { "type": "string" },
                        "dest_dir": { "type": "string" },
                        "apk_path": { "type": "string" },
                        "confirm": { "type": "boolean", "default": false }
                    }
                }
            },
            {
                "name": "profile",
                "description": "User profile built from ALL the synchronized history: interests, strengths, weaknesses, pending items, evolving topics, daily digest and a report for professionals.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["analyze", "briefing", "drift", "digest"] },
                        "markdown": { "type": "boolean", "default": true },
                        "window_days": { "type": "integer", "default": 30 },
                        "days": { "type": "integer", "default": 14 }
                    }
                }
            },
            {
                "name": "messaging",
                "description": "Messaging and appointments: Telegram (the device's own SQLite database), SMS/MMS (content provider) and WhatsApp metadata. WhatsApp messages are encrypted by the keystore and are reported as unreadable, never invented.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["inventory", "telegram", "sms", "whatsapp", "medical", "ingest", "candidates"] },
                        "limit": { "type": "integer", "default": 500 }
                    }
                }
            },
            {
                "name": "bookmarks",
                "description": "Bookmarks, saved sessions and passkeys of all the device browsers, with Netscape HTML export (importable by any browser or system).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["inventory", "export", "passkeys", "manager_export"] },
                        "dest_path": { "type": "string" },
                        "package": { "type": "string" }
                    }
                }
            },
            {
                "name": "battery_saver",
                "description": "Advanced power saving: it integrates the real Xtreme Battery Saver configuration if it is installed and kills only cacheable background processes, respecting foreground apps, notifications and the energy policy.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["status", "apply", "protect", "xbs"] },
                        "aggressive": { "type": "boolean", "default": false },
                        "confirm": { "type": "boolean", "default": false },
                        "protected": { "type": "array", "items": { "type": "string" } }
                    }
                }
            },
            {
                "name": "automation",
                "description": "MegaDaemon trigger and rule engine (if X then Y): system events (SMS, call, battery, temperature, network, WiFi, app opened, file, scheduler) -> actions (notification, script, HTTP, file, setting, root command, broadcast). Persistent rules + journal + cooldown.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["list", "add", "remove", "enable", "disable", "poll", "events", "fire", "journal"] },
                        "rule": { "type": "object", "description": "complete rule in JSON (trigger, conditions, actions)" },
                        "rule_id": { "type": "string" },
                        "event": { "type": "string", "enum": ["sms_received", "call_missed", "call_ended", "call_incoming", "battery_changed", "charger_changed", "app_opened", "app_closed", "file_created", "temperature_changed", "network_changed", "wifi_changed", "schedule", "screen_on", "screen_off", "boot_completed"] },
                        "key": { "type": "string" },
                        "value": { "type": "number" },
                        "text": { "type": "string" },
                        "limit": { "type": "integer", "default": 50 },
                        "dry_run": { "type": "boolean", "default": false },
                        "confirm": { "type": "boolean", "default": false }
                    }
                }
            },
            {
                "name": "cron",
                "description": "Persistent cron scheduler in Rust: 5-field tasks with on-disk state, retries, catch-up of missed runs, resumption of interrupted tasks and resource limits. No crond on the phone: this replaces it.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["list", "add", "remove", "tick", "plan", "resume"] },
                        "job": { "type": "object", "description": "cron job in JSON (cron, action, catch_up, heavy...)" },
                        "job_id": { "type": "string" },
                        "limit": { "type": "integer", "default": 50 },
                        "dry_run": { "type": "boolean", "default": false },
                        "confirm": { "type": "boolean", "default": false }
                    }
                }
            },
            {
                "name": "energy",
                "description": "Energy and thermal automation: profiles (charge limit, thermal thresholds, heavy-work veto), integration with the Magisk XtremeBS module and with the Samsung battery protection. It decides and applies over the real measured state.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["status", "snapshot", "profiles", "apply", "set_profile"] },
                        "profile": { "type": "string", "description": "Energy profile to apply (normal | conservacion | viaje). Empty: the one configured in 'energia.perfil' (auto = the daemon chooses it from the measured state)." },
                        "confirm": { "type": "boolean", "default": false }
                    }
                }
            },
            {
                "name": "brillo",
                "description": "PHONE BRIGHTNESS (Samsung SM-G998B, Android 14). It leaves the brightness in MANUAL (the ambient light sensor stops driving it: that is the screen_brightness_mode=0 key, the one the system itself watches) and monitors it without getting in the way: by default at MAXIMUM, and if the user moves the slider its value is respected. Every write is VERIFIED against the applied brightness (dumpsys power), never blindly. Actions: estado | fijar (0-255) | maximo | config | config_actualizar | reafirmar | shim (which shim is active and what could be verified) | vigilante (arrancar|parar|tick) | costo (it MEASURES on the phone the interactions per cycle: event vs polling) | rapido (the state WITHOUT touching the phone: 0 interactions) | informe (the WHOLE assignment in one command: cost, FIFO bridge, watchdog alive and whether the brightness moves by itself) | shim_probar (it writes to the shim FIFO and checks that the daemon consumes it) | sensor | diagnostico (for the on-phone test: settings, applied brightness, ALS, files and an A/B test of the write paths with aplicar=true) | observar (time series: who changes the brightness and how often) | adaptativo (the OneUI adaptive brightness keys; aplicar=true neutralizes it).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "accion": { "type": "string", "enum": ["estado", "fijar", "maximo", "config", "config_actualizar", "reafirmar", "shim", "vigilante", "sensor", "diagnostico", "observar", "adaptativo", "costo", "shim_probar", "rapido", "informe"], "default": "estado" },
                        "aplicar": { "type": "boolean", "description": "In accion=diagnostico: A/B test of the write paths (it changes the brightness for a moment and restores it). In accion=adaptativo: set the OneUI adaptive brightness to 0.", "default": false },
                        "muestras": { "type": "integer", "description": "In accion=observar: number of samples (2-120).", "default": 12 },
                        "intervalo_s": { "type": "integer", "description": "In accion=observar: seconds between samples (1-60).", "default": 5 },
                        "neutralizar_adaptativo": { "type": "boolean", "description": "Set 'content_adaptive_brightness' (OneUI adaptive brightness) to 0 when the key exists. NOT VERIFIED on this firmware: opt-in.", "default": false },
                        "valor": { "type": "integer", "minimum": 0, "maximum": 255, "description": "Brightness 0-255 (accion fijar)." },
                        "brillo_por_defecto": { "type": "integer", "minimum": 0, "maximum": 255, "description": "Default brightness (accion config_actualizar). Default 255 (maximum)." },
                        "politica": { "type": "string", "enum": ["respetar_usuario", "firme", "pasivo"], "description": "respetar_usuario: if the user moves the slider, its value is respected. firme: it is always re-imposed. pasivo: nothing is touched.", "default": "respetar_usuario" },
                        "intervalo_vigilancia_s": { "type": "integer", "description": "Watchdog period in seconds (2-3600).", "default": 15 },
                        "permitir_automatico": { "type": "boolean", "description": "If true, the module does NOT touch the mode and automatic brightness may live.", "default": false },
                        "escribir_ajuste_legacy": { "type": "boolean", "description": "Also write the integer setting 'screen_brightness' (0-255). MEASURED on the SM-G998B: that is the one that exists (247); the float does not.", "default": true },
                        "solo_float_si_existe": { "type": "boolean", "description": "Write 'screen_brightness_float' only if the key ALREADY exists in the firmware (MEASURED: on One UI 6 it does not exist ⇒ it is not created).", "default": true },
                        "usar_cmd_display": { "type": "boolean", "description": "Also use 'cmd display set-brightness' (float 0-1) if the provider path has no effect.", "default": true },
                        "verificar_aplicado": { "type": "boolean", "description": "Verify the applied brightness with 'dumpsys power' (1 more JVM).", "default": true },
                        "vigilante_accion": { "type": "string", "enum": ["arrancar", "parar", "tick"], "default": "tick", "description": "What to do with the watchdog (accion vigilante)." }
                    }
                }
            },
            {
                "name": "comms",
                "description": "Communications automation: auto-replies, forwarding, call recording and log, governed by the user consent (comms_consent.json). Everything that is decided is recorded.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["status", "consent", "decide", "handle", "journal"] },
                        "event": { "type": "string", "enum": ["sms_received", "sms_sent", "call_incoming", "call_missed", "call_ended"] },
                        "peer": { "type": "string" },
                        "body": { "type": "string" },
                        "consent": { "type": "object" },
                        "limit": { "type": "integer", "default": 50 }
                    }
                }
            },
            {
                "name": "bridge",
                "description": "Bridge with the installed automators (AutoTasker, Termux:Boot, Tasker, MacroDroid): it detects which one is there, what trigger surface it really exposes and builds the am command to launch it. It also exposes the event inbox.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["detect", "report", "fire", "inbox"] },
                        "package": { "type": "string" },
                        "action_name": { "type": "string" },
                        "extras": { "type": "array", "items": { "type": "array", "items": { "type": "string" } } },
                        "confirm": { "type": "boolean", "default": false }
                    }
                }
            },
            {
                "name": "git_ops",
                "description": "Git operations for the device repository. Workflow: status → diff → commit_push with a non-empty explicit list of repository-relative paths. It refuses to stage the whole repository or include pre-staged changes. confirm=true is required; push is optional, never forced, and only runs after a successful commit.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["status", "identity", "diff", "commit_push", "log"] },
                        "message": { "type": "string" },
                        "paths": { "type": "array", "items": { "type": "string" } },
                        "push": { "type": "boolean", "default": false },
                        "confirm": { "type": "boolean", "default": false }
                    }
                }
            },
            {
                "name": "identity_and_web",
                "description": "Identity profiles per service (UA and the real app headers) and a discreet HTTP client with advanced scraping, link extraction, plain text and robots.txt compliance.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["list", "scrape"] },
                        "url": { "type": "string" },
                        "identity": { "type": "string", "default": "browser.mobile" },
                        "respect_robots": { "type": "boolean", "default": true },
                        "max_bytes": { "type": "integer", "default": 524288 }
                    }
                }
            },
            {
                "name": "root_stealth",
                "description": "Root hiding profile so that the apps that reject rooted environments (banking, AEAT) work again. It does not fake hardware attestation; everything is reversible and auditable.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["status", "preview", "apply"] },
                        "scope": { "type": "string", "enum": ["all", "targeted"], "default": "all" },
                        "confirm": { "type": "boolean", "default": false }
                    }
                }
            },
            {
                "name": "ssh_remote",
                "description": "Native SSH server: state, host key preparation and execution of the megadaemon command grammar over SSH.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["status", "install_host_key", "authorized_keys", "dispatch"] },
                        "command": { "type": "string" }
                    }
                }
            },
            {
                "name": "meta_route",
                "description": "Meta-agent: it turns a natural language request into an executable plan (task type, bus service with its REAL health, the MCP tool to call and the board task). It does not run unless execute=true is requested. No secrets.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "request": { "type": "string", "description": "the user request in free text" },
                        "execute": { "type": "boolean", "default": false, "description": "if true, it runs the first step of the plan and returns the real answer" }
                    },
                    "required": ["request"]
                }
            },
            {
                "name": "service_bus",
                "description": "Service bus: unified catalog of MODELS (the providers of providers.rs) and AGENTS/SERVICES (other MegaDaemon nodes, MCP clients such as Antigravity, third-party MCP servers, local tools). Automatic selection by task type (inference/build/analysis/writing) with a real fallback and a budget per tick/day. Health is NEVER invented: if it cannot be checked, available=false with the reason. No secrets: only auth_kind and the path of the credentials file.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["catalog", "select", "probe", "bridge"], "default": "catalog" },
                        "task": { "type": "string", "enum": ["inference", "build", "analysis", "writing"] },
                        "id": { "type": "string", "description": "concrete service (for probe)" },
                        "path": { "type": "string", "description": "Antigravity MCP config file (for bridge)" },
                        "enabled_tools": { "type": "array", "items": { "type": "string" }, "description": "subset of tools to expose (bridge); empty = all" },
                        "confirm": { "type": "boolean", "default": false }
                    }
                }
            },
            {
                "name": "github",
                "description": "GitHub connector: it lists the user repos, reads issues and PRs, and publishes the swarm state as an issue or PR. Publishing requires confirm=true. The token is read from a local file at send time: it never travels in the requests, in the catalog nor in the shared state.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["repos", "issues", "prs", "publish", "bridge"] },
                        "repo": { "type": "string", "description": "owner/name" },
                        "state": { "type": "string", "default": "open", "enum": ["open", "closed", "all"] },
                        "title": { "type": "string" },
                        "head": { "type": "string", "description": "branch with the commit (to publish as PR)" },
                        "base": { "type": "string", "default": "main" },
                        "confirm": { "type": "boolean", "default": false }
                    }
                }
            },
            {
                "name": "delegate",
                "description": "Parasitic delegation to free cloud accounts: 3-state breaker PER ACCOUNT, hourly budget (global and per model), MEASURED cost (real tokens and latency from providers::execute_chat) with the price source (NOT VERIFIED if there is no source) and announcement to the bus WITHOUT credentials (only the auth mode and the file path). With the circuit open, the local voice (SEERE) stays available: the swarm never goes mute.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["accounts", "status", "announce", "execute"], "default": "status" },
                        "prompt": { "type": "string", "description": "task to delegate (for execute)" },
                        "account": { "type": "string", "description": "concrete account (for execute); empty = the one the routing picks" },
                        "kind": { "type": "string", "default": "research", "description": "task type (prompt template)" }
                    }
                }
            },
            {
                "name": "api_keys",
                "description": "It manages the API key registry per agent: it mints a new revocable key without touching the main key, revokes an existing one or lists the registry. Revocation is destructive and requires confirm=true.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["mint", "revoke", "list"] },
                        "label": { "type": "string", "description": "agent label (cloud-sandbox, agente-externo, ...)" },
                        "target": { "type": "string", "description": "full key, prefix of 8+ characters or label to revoke" },
                        "reveal": { "type": "boolean", "default": false, "description": "list the keys in clear (it is audited)" },
                        "confirm": { "type": "boolean", "default": false }
                    }
                }
            },
            {
                "name": "npu_vs4l_probe",
                "description": "It probes the VS4L/NPU driver of the Exynos 2100 (/dev/vertex10) with the right method: ioctl WITHOUT argument => the driver returns the SIZE of the data it expects. It tells EINVAL (recognized, invalid argument) apart from ENOTTY (does not exist). It writes nothing and does not need root (node 0644).",
                "inputSchema": { "type": "object", "properties": {} }
            },
            {
                "name": "resonance",
                "description": "Swarm p2p BOARD backed by Drive (the resilience bus): signed announcement bulletin, convergent and with history. Actions: estado (what is on the board), publicar (leave a letter: latido|peticion|aviso|cambio|cierre), sincronizar (fetch the letters of the other nodes and merge them), plegar (turn the journal into the common snapshot). Useful when the phone or an agent is down: the board keeps the information and the history even if the node dies.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "accion": {
                            "type": "string",
                            "description": "estado | publicar | sincronizar | plegar"
                        },
                        "tipo": {
                            "type": "string",
                            "description": "latido | peticion | aviso | cambio | cierre (to publish)."
                        },
                        "cuerpo": {
                            "type": "string",
                            "description": "JSON of the letter body (to publish)."
                        }
                    }
                }
            },
            {
                "name": "reparar_entorno",
                "description": "MegaDaemon REPAIRS ITSELF: it diagnoses and fixes its own environment (persistent prefix /data/adb/megadaemon, binary in service, Magisk watchdog, guardian, API key, Drive credentials and web template). Actions: diagnostico (only looks, touches nothing) | reparar (looks and fixes; it is idempotent) | restaurar (the COMPLETE tools/restaurar-movil.sh process, done from inside and with a budget) | estado (budget + restoration log). Each link returns what/to touch/what blocks. Useful when the phone is left without daemon, without key (everything 403) or without tunnel: no PC nor ADB needed.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "accion": {
                            "type": "string",
                            "description": "diagnostico | reparar | restaurar | estado",
                            "default": "diagnostico"
                        },
                        "fuerza": {
                            "type": "boolean",
                            "description": "ignore the hourly budget (manual restoration only)",
                            "default": false
                        }
                    }
                }
            },
            {
                "name": "autorreparar",
                "description": "AUTOMATIC SELF-REPAIR: the daemon detects the 9 MEASURED symptoms of the phone (process mush, invalid tunnel URL, tunnel down, 8765 legacy with a listener, daemon without /health, outdated build, telemetry not published, channel not published, missing instance base, outdated stack, missing stack files) and FIXES ITSELF, without anyone running a script by hand. It is the tools/restaurar-movil.sh process done from inside. Actions: diagnostico (only looks) | restaurar (repairs and leaves a trace in the log and in the record) | estado (budget + record). The budget (max per hour), the 'already restored' mark and the growing backoff avoid the loop.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "accion": {
                            "type": "string",
                            "description": "diagnostico | restaurar | estado",
                            "default": "diagnostico"
                        },
                        "fuerza": {
                            "type": "boolean",
                            "description": "ignore the hourly budget (manual restoration only)",
                            "default": false
                        }
                    }
                }
            },
            {
                "name": "mantenimiento",
                "description": "PHONE CONTROL PLANE (boss directive 2026-11-30): update, verify, repair, restore and recover the system, all from the web or from here. Actions: estado (the consolidated report, it does not touch the disk) | comprobar (is there a new version?) | actualizar (it installs the new version and restarts the daemon) | verificar (the environment and the stack files) | reparar (it fixes what can be fixed) | restaurar (a file or a tree from a backup, verified by SHA-256) | recuperar (it brings the tunnel up if the watchdog killed it) | instalar (it reinstalls the stack) | selftest (the installer smoke test). Everything is NATIVE (no shell) and every action is idempotent.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "accion": {
                            "type": "string",
                            "description": "estado | comprobar | actualizar | verificar | reparar | restaurar | restaurar_arbol | recuperar | instalar | selftest",
                            "default": "estado"
                        },
                        "origen": {
                            "type": "string",
                            "description": "(restaurar) the source file inside the backup"
                        },
                        "destino": {
                            "type": "string",
                            "description": "(restaurar/restaurar_arbol) where the file or the tree must end up"
                        },
                        "backup": {
                            "type": "string",
                            "description": "(restaurar_arbol) the backup folder"
                        },
                        "sha": {
                            "type": "string",
                            "description": "(restaurar) the expected SHA-256 of the source: if it does not match, it is NOT restored"
                        },
                        "manifiesto": {
                            "type": "string",
                            "description": "(restaurar_arbol) file with the path->SHA-256 manifest; if omitted, it is computed over the backup"
                        },
                        "simular": {
                            "type": "boolean",
                            "description": "(instalar) touch nothing: just say what would be done",
                            "default": false
                        }
                    }
                }
            },
            {
                "name": "diagnostico",
                "description": "AUTOMATIC DIAGNOSIS: the node collects its full state (processes, ports, /health, self-contained stack, binary and its SHA-256, energy, network, supervisor log and shim NDJSON) and publishes it to Drive (MegaDaemon/diagnostico/<nodo>/). The root reads it from the sandbox, without ADB and without anyone having to paste text. Actions: recoger (reads only) | publicar (it uploads the report to Drive).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "accion": {
                            "type": "string",
                            "description": "recoger | publicar",
                            "default": "recoger"
                        }
                    }
                }
            },
            {
                "name": "gasto_datos",
                "description": "Jazztel DATA USAGE (MNO 21403): it measures the system traffic SPLIT BY TRANSPORT (WiFi versus mobile data, classifying the interface) and compares it with the operator state (the figure that is billed), warning about thresholds, renewal and DISCREPANCY between the two (that is what explains why it does not match Android). Actions: estado | movil | wifi | avisos | desglose | guardar (it writes the operator state, 0600, outside the repo).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "accion": {
                            "type": "string",
                            "enum": ["estado", "movil", "wifi", "avisos", "desglose", "guardar"],
                            "default": "estado"
                        },
                        "estado_operador": {
                            "type": "object",
                            "description": "Operator state (accion guardar): consumed_bytes, included_bytes, remaining_bytes, expiration_date, consumption_type, source."
                        },
                        "umbral_mb": {
                            "type": "integer",
                            "description": "Warning threshold in MiB (accion avisos; default 500).",
                            "default": 500
                        }
                    }
                }
            },
            {
                "name": "bus_ordenes",
                "description": "PULL ORDER BUS: the node PULLS the orders from the bus (Drive, through the resonance board) and runs them with its own tool registry — without anyone having to be connected. Actions: ciclo (syncs, selects and runs) | estado (reports only). Destructive orders require 'confirm: true' in the body; idempotency is guaranteed by the 'idem_key' (a repeated order is NOT run again).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "nodo": { "type": "string", "description": "Target node (empty = the current one)." },
                        "maximo": { "type": "integer", "description": "Order budget in this cycle.", "default": 8 },
                        "forzar": { "type": "boolean", "description": "Run even if the battery is low.", "default": false },
                        "simulacion": { "type": "boolean", "description": "Do not run: just say what would be done.", "default": false },
                        "sin_verificar_firmas": { "type": "boolean", "description": "Do not check the Ed25519 signature of the sender (unsafe).", "default": false }
                    }
                }
            },
            {
                "name": "telemetria",
                "description": "TELEMETRY TO DRIVE: the node pushes its state (battery, charge, network SPLIT BY TRANSPORT — wifi versus mobile data —, live instrumentation of the hooks NDJSON) and the CONNECTION DATA (tunnel URL, port, build, sha16 of the keys). With that the root knows where to connect without depending on the tunnel being alive, and the node detects itself as 'ready'. Actions: estado | publicar | conexion | listo | sonda | artefacto (it uploads a binary/NDJSON to Drive, not to GitHub).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "accion": {
                            "type": "string",
                            "description": "estado | publicar | conexion | listo | sonda | artefacto",
                            "default": "estado"
                        },
                        "url": { "type": "string", "description": "URL to probe (accion sonda)." },
                        "ruta": { "type": "string", "description": "Local path of the artifact (accion artefacto)." },
                        "nombre": { "type": "string", "description": "Name of the artifact in Drive." },
                        "carpeta": { "type": "string", "description": "Target VFS folder of the artifact." }
                    }
                }
            },
            {
                "name": "re_profunda",
                "description": "DEEP APK RE: what 'dex_decompile' and 'apk_inventory' do NOT cover. (1) XREFS: which class and which method use each string. (2) Relative REST PATHS with their API family (consumption-api, balances-api...). (3) ENTROPY of the assets: a high-entropy payload without magic is a protected module. (4) Certificate PINS: if the declared pin is NOT a signing certificate, it is the SERVER's one (a user CA would not be valid). (5) String DECRYPTORS, with the distinction between an obfuscator and a 3DS2 payment SDK. Actions: analizar (full report) | rutas | pins | descifradores | xrefs (filter with buscar).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "accion": {
                            "type": "string",
                            "enum": ["analizar", "rutas", "pins", "descifradores", "xrefs"],
                            "default": "analizar"
                        },
                        "ruta": { "type": "string", "description": "Local path of the APK to analyze." },
                        "buscar": { "type": "string", "description": "Text to filter by (accion xrefs; empty = all)." }
                    },
                    "required": ["ruta"]
                }
            },
            {
                "name": "stack",
                "description": "SELF-CONTAINED STACK: the daemon carries INSIDE the supervisor, the keeper, cloudflared, the Antigravity scripts and the Web UI, and reconciles them on its own (embedded SHA-256 vs the one on disk). This is what stops the phone from breaking on update (measured on 2026-11-25: the old supervisor could not find the new binary and could not relaunch the daemon). Actions: estado (only looks) | reconciliar (it rewrites what differs and restarts the supervisor if it changed; it is idempotent).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "accion": {
                            "type": "string",
                            "description": "estado | reconciliar",
                            "default": "estado"
                        }
                    }
                }
            },
            {
                "name": "capacidades",
                "description": "MegaDaemon's OWN CAPABILITIES (the ones written with the AST -> Rust procedure): the session message queue, the lead's subagents, the model options, the context building and the revert by steps of the conversation forest. Actions: cola.listar | cola.encolar | cola.actualizar | cola.borrar | cola.redirigir | subagente.listar | subagente.obtener | subagente.foreground | subagente.background | subagente.cancelar | modelos.listar | modelos.enriquecer | modelos.filtrar | modelos.default | contexto.construir | revert.pasos | revert.ejecutar. The queue and the subagents are PERSISTED (they survive a daemon restart).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "accion": {
                            "type": "string",
                            "description": "familia.opcion (see the tool description)"
                        },
                        "session_id": { "type": "string", "description": "Session (message queue and revert)." },
                        "texto": { "type": "string", "description": "Body of the message (cola.encolar) or the request (contexto.construir)." },
                        "id": { "type": "string", "description": "Id of the message or of the subagent." },
                        "prioridad": { "type": "integer", "description": "Priority of the message (higher = sooner)." },
                        "lead": { "type": "string", "description": "Id of the lead (subagents)." },
                        "tarea": { "type": "string", "description": "Task of the subagent." },
                        "presupuesto_tokens": { "type": "integer", "description": "Budget of the subagent." },
                        "proveedor": { "type": "string", "description": "Filter by provider (modelos.filtrar)." },
                        "catalogo": { "type": "object", "description": "Native catalog proposed by the client (modelos.enriquecer)." },
                        "sistema": { "type": "string", "description": "Base instruction of the agent (contexto.construir)." },
                        "reglas": { "type": "array", "items": { "type": "string" }, "description": "Rules, one per line." },
                        "memoria": { "type": "array", "items": { "type": "string" }, "description": "Memory: what already failed." },
                        "presupuesto_chars": { "type": "integer", "description": "Prompt budget (no limit if it is not set)." },
                        "mensajes": { "type": "array", "description": "Forest messages (revert): [{rol, texto}]." },
                        "objetivo": { "type": "integer", "description": "Target node of the revert." },
                        "indice": { "type": "integer", "description": "Revert step to run (revert.ejecutar)." },
                        "capacidades": { "type": "array", "items": { "type": "string" }, "description": "Capabilities that the client declares (mutual opt-in of the subagents)." }
                    },
                    "required": ["accion"]
                }
            },
            {
                "name": "task_queue",
                "description": "MegaDaemon's SHARED task queue (phone + PC + agents). Actions: list (see the queue), submit (enqueue), claim (TAKE tasks with a lease for this node), lease (renew), migrate (move the work from one node to another when one fails or runs out of quota), pause (pause due to quota/network), merge (merge with what is in Drive). IMPORTANT: if the quota is on 'pausa', claim does NOT return tasks: finish your current step, save your checkpoint and wait for the reset.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "accion": {
                            "type": "string",
                            "description": "list | submit | claim | lease | migrate | pause | merge | sync"
                        },
                        "nodo": { "type": "string", "description": "Name of this node (pc, movil, agente-...)." },
                        "kind": { "type": "string", "description": "Task type (for submit)." },
                        "payload": { "type": "string", "description": "JSON of the payload (for submit)." },
                        "prioridad": { "type": "integer", "description": "Prioridad (0-9, 9 = maxima)." },
                        "max": { "type": "integer", "description": "Maximum number of tasks to take (claim)." },
                        "lease_s": { "type": "integer", "description": "Lease duration in seconds (default 900)." },
                        "desde": { "type": "string", "description": "Nodo origen (migrate)." },
                        "hacia": { "type": "string", "description": "Nodo destino (migrate)." },
                        "until": { "type": "integer", "description": "Epoch until which it is paused (pause)." },
                        "motivo": { "type": "string", "description": "Reason for the pause (quota, network...)." }
                    }
                }
            },
            {
                "name": "http_fetch",
                "description": "Native HTTP transfers (MegaDaemon's 'curl', in pure Rust: the phone has NO curl/wget). It downloads a URL to a file (with Range resume, retries and SHA-256 verification), queries headers (HEAD), does a text GET or a file POST. It also accepts a list of URLs to download them IN PARALLEL. It returns bytes, sha256, seconds and real MB/s.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "url": { "type": "string", "description": "URL to download/query (for parallel, the list goes in 'urls')." },
                        "urls": { "type": "array", "items": { "type": "string" }, "description": "Several URLs to download in parallel." },
                        "destino": { "type": "string", "description": "Path of the destination file (if omitted, the body is returned in memory)." },
                        "method": { "type": "string", "description": "GET (defecto), HEAD o POST/PUT." },
                        "sha256": { "type": "string", "description": "Expected SHA-256: if it does not match, the download is NOT accepted." },
                        "workers": { "type": "integer", "description": "Parallel threads (default 4)." },
                        "timeout_s": { "type": "integer", "description": "Global timeout in seconds (default 120)." },
                        "retries": { "type": "integer", "description": "Retries (default 3)." }
                    }
                }
            },
            {
                "name": "sqlite_mitm",
                "description": "REAL MITM of the Antigravity database. 'estado' says whether it is mounted and whether it has captured; 'activar' generates the served DB (WAL) and MOUNTS the bind-mount (the app writes to the copy, the original stays intact); 'desactivar' unmounts and RE-MERGES (no conversation is lost); 'capturar' replicates right now what the app has written to the canonical DB; 'servida' generates the copy without mounting it; 'montaje' returns the exact command. The replica is READ ONLY with busy_timeout 2000 ms: it never blocks the app.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "accion": { "type": "string", "description": "estado (defecto) | activar | desactivar | capturar | replicar | servida | montaje" },
                        "ocultar": { "type": "array", "items": { "type": "string" }, "description": "IDs of the conversations that must NOT be visible in the served DB (they are hidden entirely)." },
                        "reescribir": { "type": "array", "items": { "type": "string" }, "description": "'FROM=TO' substitutions in the state column (to lie about the state of a session)." },
                        "destino": { "type": "string", "description": "Path of the served DB (default <state_dir>/mitm/antigravity_servida.db)." },
                        "limite": { "type": "integer", "description": "Maximum number of rows to replicate (default 5000)." }
                    }
                }
            },
            {
                "name": "agyshim",
                "description": "Antigravity SHIM/PROXY. 'estado' says which routes it serves and what it has seen (requested and real models, substitutions); 'reglas' lists the interception/lie rules (add/remove/activate); 'log' returns the last NDJSON entries (CREDENTIALS REDACTED); 'proxy' makes a test call through the shim and returns the gateway answer with the model trace (megadaemon.requested_model / real_model / substituted).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "accion": { "type": "string", "description": "estado (defecto) | reglas | log | proxy" },
                        "id": { "type": "string", "description": "ID of the rule (for add/remove/activate)." },
                        "regla": { "type": "object", "description": "Rule to add: {id, cuando:{tipo,texto|nombre}, hacer:{accion,...}, activa}." },
                        "tail": { "type": "integer", "description": "Number of NDJSON entries to return (default 20)." },
                        "ruta": { "type": "string", "description": "Test path (default /v1internal:generateContent)." },
                        "cuerpo": { "type": "string", "description": "JSON body of the test request." }
                    }
                }
            },
            {
                "name": "antigravity_sessions",
                "description": "Full instrumentation (READ ONLY, busy_timeout 2000 ms: it never blocks Antigravity) of the sessions: aggregate state, list, dead/hung sub-agents, parent->children tree, detail with the transcript and the daemon tasks/log, TOKENS and MODEL in use (defensive read: the conversations/<id>.db schema is not measured and the one found is reported) and CORRELATION with the shim NDJSON (which model the GUI asked for and which model really answered).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "accion": { "type": "string", "description": "estado (defecto) | list | dead | stalled | tree | detail | log | tasks | tokens | correlacion" },
                        "conversation_id": { "type": "string", "description": "Conversation id for detail, or optional root for tree." },
                        "tail": { "type": "integer", "description": "Number of trailing lines/steps for detail or log (default 20)." },
                        "app_dir": { "type": "string", "description": "Alternative Antigravity data directory (optional)." }
                    }
                }
            },
    {
                "name": "re_analyze",
                "description": "MegaDaemon RE/DEOBFUSCATION ENGINE (SINGLE entry point): it identifies the binary (ELF/PE/MachO/DEX/APK/Go/UPX) WITH evidence, extracts interesting strings, and really deobfuscates: MBA with an EQUIVALENCE PROOF (BDD), control-flow flattening with differential testing, encrypted strings, obfuscated constants and opaque predicates (accion 'motor'); the 'mba' action simplifies an expression and returns its proof. The catalogo action lists ALL the capabilities with the module that implements them. It NEVER runs the analyzed binary: it is static analysis.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "accion": { "type": "string", "description": "catalogo | identify | analyze | strings | deobfuscate | motor | mba" },
                        "ruta": { "type": "string", "description": "Path of the binary (mandatory except in catalogo and mba)." },
                        "max_cadenas": { "type": "integer", "description": "Maximum number of interesting strings (default 60)." },
                        "plat_key": { "type": "string", "description": "Platform key to decrypt strings." },
                        "expr": { "type": "string", "description": "MBA expression to simplify (accion mba), e.g. '(x ^ y) + 2*(x & y)'." },
                        "ventana_disasm": { "type": "integer", "description": "Bytes of code to disassemble for the engine (default 262144)." }
                    }
                }
    },
    {
                "name": "re_fusion",
                "description": "MULTI-ENGINE RECONSTRUCTION: it runs the engines MegaDaemon already has (headless Ghidra for the pseudocode, Rizin for functions/imports/strings, DiE+Binwalk for the format, the own engine for MBA/CFF/crypto and pclntab for the Go symbols with file:line), COMPARES what each one gives and FUSES the best: pseudocode + original Go name + file:line + strings. Actions: compare (fast, no Ghidra) | fusion (everything) | informe (only the comparison table). The binario parameter is mandatory; simbolos/anclas are the TSVs; ghidra_dir and java_home are auto-detected (Ghidra 11.2+ requires JDK 21).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "accion": { "type": "string", "description": "compare | fusion | informe" },
                        "binario": { "type": "string", "description": "Path of the binary to reconstruct (mandatory)." },
                        "simbolos": { "type": "string", "description": "TSV of symbols (0xADDR <TAB> name <TAB> comment)." },
                        "anclas": { "type": "string", "description": "TSV of anchors to decompile (0xADDR <TAB> name <TAB> symbol <TAB> loc <TAB> tag)." },
                        "out": { "type": "string", "description": "Output directory (default /workspace/agy-re/tools-out/fusion)." },
                        "project_dir": { "type": "string", "description": "Proyecto Ghidra." },
                        "project": { "type": "string", "description": "Name of the Ghidra project (Go)." },
                        "ghidra_dir": { "type": "string", "description": "Ghidra installation (auto-detected if omitted)." },
                        "java_home": { "type": "string", "description": "JAVA_HOME (auto-detected if omitted)." },
                        "max_memoria": { "type": "string", "description": "JVM heap (default 1400M; with less than 3 GB of RAM use 1200M)." },
                        "timeout_s": { "type": "integer", "description": "Timeout per Ghidra phase in seconds (default 1800)." },
                        "sin_ghidra": { "type": "string", "description": "Set any value to NOT use Ghidra (it avoids the JVM)." },
                        "sin_rizin": { "type": "string", "description": "Set any value to NOT use Rizin." },
                        "sin_die": { "type": "string", "description": "Set any value to NOT use DiE/Binwalk." }
                    }
                }
            },
    {
                "name": "supervisor",
                "description": "Android WATCHDOG: it installs (or queries) the supervisor in /data/adb/service.d/99-megadaemon.sh, which Magisk runs on every boot. It guarantees that the daemon stays alive, that the auto-update comes into service (the daemon exits with code 10 and the watchdog relaunches it) and that the endpoint patch and the mounts are kept. Actions: estado | instalar | desinstalar | watchdog (the script text).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "accion": { "type": "string", "description": "estado | instalar | desinstalar | watchdog" }
                    }
                }
            },
    {
                "name": "frida_hooks",
                "description": "Frida hooks to OBSERVE Antigravity without touching its data: sqlite (which tables/queries the app touches, with credentials redacted), network (which hosts it connects to: it serves to verify the endpoint patch) and files (which files it opens or deletes). Actions: listar | obtener.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "accion": { "type": "string", "description": "listar | obtener" },
                        "nombre": { "type": "string", "description": "sqlite | red | ficheros" }
                    }
                }
            },
    {
                "name": "hooks_payload",
                "description": "INSTRUMENTATION PAYLOAD in Rust with frida-gum (the OFFICIAL Frida bindings, not a handmade injector): a .so that is loaded in the target process (Antigravity) and records SQLITE (file/table/query), NETWORK (host:port, to verify the endpoint patch) and FILES (path and action) into an NDJSON, with the credentials redacted. Actions: estado (does the payload exist? sha256? target process alive? available loaders?) | instalar (it downloads the release asset, verifies the sha256 and leaves it in /data/local/tmp/megadaemon/hooks-payload.so with mode 0700) | activar (it loads the payload in the target process via root_exec: frida client with Module.load, or Magisk/Zygisk module) | leer (the last lines of the NDJSON).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "accion": { "type": "string", "enum": ["estado", "instalar", "activar", "leer"], "default": "estado", "description": "estado | instalar | activar | leer" },
                        "paquete": { "type": "string", "description": "Package of the target process (default com.agy)." },
                        "cargador": { "type": "string", "enum": ["auto", "frida", "zygisk", "manual"], "default": "auto", "description": "auto | frida | zygisk | manual (manual only returns the commands)." },
                        "n": { "type": "integer", "description": "Number of NDJSON lines to read (default 50)." },
                        "ruta": { "type": "string", "description": "Concrete path of the NDJSON (optional; by default the candidates are tried)." }
                    }
                }
            },
    {
                "name": "phone_backup",
                "description": "Native app backup engine (pure Rust, no curl nor shell): inventory of the phone apps, AEGIS-256 encrypted container per segment with a sha256 manifest per file, AEAD verification, restoration (dry run by default, requires confirm=true) and PIPELINED UPLOAD to Drive (it uploads every closed segment while the next one is gathered; it measures MiB/s and ETA). Anti-freeze: lowest class nice/ionice, sleep between batches and a rest if the system load spikes. Actions: inventory | create | list | verify | restore | upload. create/restore/upload write or publish to Drive: they require confirm=true.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["inventory", "create", "list", "verify", "restore", "upload"], "default": "inventory", "description": "inventory | create | list | verify | restore | upload" },
                        "out": { "type": "string", "description": "Directory/path of the container." },
                        "folder_id": { "type": "string", "description": "Drive folder id (for upload)." },
                        "packages": { "type": "array", "items": { "type": "string" } },
                        "confirm": { "type": "boolean" }
                    }
                }
            },
            {
                "name": "quota_status",
                "description": "State of the providers/models QUOTA and the daily USD budget: how much is left (%), when it resets and which mode it is in (normal/aviso/ahorro/pausa). VERY compact answer (~70 tokens) to save. In 'pausa' it means the quota is running out: finish the current step, save your checkpoint and wait for the reset; do not keep opening new tasks.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "provider": {
                            "type": "string",
                            "description": "Provider id (optional; without it, the worst of all)."
                        },
                        "full": {
                            "type": "boolean",
                            "description": "true = full detail + daily_budget (it spends more tokens); by default, a compact snapshot."
                        },
                        "set_daily_budget_usd": {
                            "type": ["number", "null"],
                            "description": "Optional: it sets the daily spending limit in USD (null = no limit)."
                        }
                    }
                }
            },
            {
                "name": "csc_verify",
                "description": "Post-patch CSC verifier: it reads the active CSC (mps_code.dat), decrypts the OMC cscfeature.xml of the phone, checks the value of CscFeature_VoiceCall_ConfigRecording, contrasts it with the fileSize of contents.db, looks for clear copies of the framework and returns the live map of the CSCs with the feature. With expect_value it requires an EXACT value (e.g. 'RecordingAllowed' or 'RecordingAllowedByMenu,disclaimer_latin'): if the present value differs it returns verdict MISMATCH, and it always states the variant (without-disclaimer / with-disclaimer / off).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "expect_value": {
                            "type": "string",
                            "description": "Exact value expected for CscFeature_VoiceCall_ConfigRecording (optional)."
                        }
                    }
                }
            },
        ]);
    let mut out = base.as_array().cloned().unwrap_or_default();
    if let Some(extra) = crate::titanium_backup::tool_definitions_mcp().as_array() {
        out.extend(extra.clone());
    }
    if let Some(extra) = crate::swift_container::tool_definitions_mcp().as_array() {
        out.extend(extra.clone());
    }
    // The token vault (the encrypted backup of the credentials).
    if let Some(extra) = crate::tokens_ops::tool_definitions_mcp().as_array() {
        out.extend(extra.clone());
    }
    // El control MCP (los servidores del `mcp_config.json` REAL del móvil).
    if let Some(extra) = crate::mcp_control::tool_definitions().as_array() {
        out.extend(extra.clone());
    }
    // MEASURED (2026-12-06): the 73 modules that the daemon declared and did not
    // used, already resurrected and accessible from the agent.
    if let Some(extra) = crate::modulos_vivos::tool_definitions_mcp().as_array() {
        out.extend(extra.clone());
    }
    Value::Array(out)
}

/// Despacha las herramientas nuevas. `None` = no es de este grupo.
pub fn dispatch(name: &str, args: &Value) -> Option<Value> {
    let s = |k: &str| {
        args.get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let n = |k: &str| args.get(k).and_then(|v| v.as_u64()).unwrap_or(0);
    let i = |k: &str| args.get(k).and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    let b = |k: &str| args.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    let sa = |k: &str| {
        args.get(k)
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect::<Vec<String>>()
            })
            .unwrap_or_default()
    };

    // Bloque "backups Titanium / catalogo / plan de migracion" y bloque
    // "contenedor Swift Backup": se resuelven antes del `match` porque sus
    // names do not clash with those here.
    if let Some(r) = crate::titanium_backup::dispatch_mcp(name, args) {
        return Some(r);
    }
    if let Some(r) = crate::swift_container::dispatch_mcp(name, args) {
        return Some(r);
    }
    // The token vault (state, backup, verification, recovery).
    if let Some(r) = crate::tokens_ops::dispatch_mcp(name, args) {
        return Some(r);
    }
    // El control MCP: el registro REAL (el `mcp_config.json` del móvil).
    //
    // MEASURED (2026-11-28): The mutual opt-in is fulfilled here in another way:
    // on the MCP surface **the tool call IS the statement** (the
    // cliente elige llamar a `mcp_control`), así que se le pasan las tres
    // declared capabilities.  In the ACP route the opt-in remains strict
    // (el cliente declara en `initialize._meta`).
    if let Some(r) = crate::mcp_control::dispatch_mcp(
        name,
        args,
        &mut crate::mcp_control::FileRegistry::real(),
        &crate::mcp_control::Declaration::of(&crate::mcp_control::McpCapability::all()),
    ) {
        return Some(r);
    }

    let r = match name {
        // MEASURED (2026-12-06): the 73 modules that the daemon declared and did not
        // used, already resurrected: the agent calls them by their id and their operation.
        "modulos_vivos" => {
            let modulo = s("modulo");
            let operacion = s("operacion");
            let args = args.get("args").cloned().unwrap_or(serde_json::Value::Null);
            crate::modulos_vivos::despachar(&modulo, &operacion, &args).unwrap_or_else(|| {
                json!({
                    "ok": false,
                    "error": "unknown_module",
                    "module": modulo,
                    "hint": "ask for the operation 'catalogo' to see the 73 modules and their operations",
                })
            })
        }
        // Las capacidades propias (cola de mensajes, subagentes, opciones de
        // model, context and revert by steps): a single facade.
        "capacidades" => {
            let r = crate::capacidades::despachar(args);
            let texto = serde_json::to_string_pretty(&r).unwrap_or_default();
            let ok = r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
            return Some(json!({
                "content": [{ "type": "text", "text": texto }],
                "isError": !ok,
            }));
        }
        // Bridge against Antigravity (the mobile's agentic engine).
        // Mismas acciones que el CLI `md-antigravity`: paridad total.
        "instrumentacion_agy" => {
            let args = json!({
                "accion": s("accion"),
                "confirmar": b("confirmar"),
                "puerto": args.get("puerto").and_then(|v| v.as_u64()).unwrap_or(
                    crate::effective_config::u64_de("protocolos.mcp_puerto_gateway", 9090),
                ),
            });
            let r = crate::agy_instrumentation::dispatch(&args);
            return Some(
                json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&r).unwrap_or_default() }] }),
            );
        }
        "antigravity" => {
            let cfg = crate::antigravity_bridge::BridgeConfig::default();
            let br = match crate::antigravity_bridge::AntigravityBridge::new(&cfg) {
                Ok(b) => b,
                Err(e) => {
                    return Some(
                        json!({ "content": [{ "type": "text", "text": format!("antigravity: the bridge could not be opened: {e}") }], "isError": true }),
                    )
                }
            };
            let action = {
                let a = s("action");
                if a.trim().is_empty() {
                    "status".to_string()
                } else {
                    a
                }
            };
            let out: Result<Value, String> = (|| match action.as_str() {
                "status" => br.agent_status().map_err(|e| e.to_string()),
                "catalog" | "models" => {
                    let raw = br.model_catalog().map_err(|e| e.to_string())?;
                    let models: Vec<Value> = crate::antigravity_bridge::model_catalog_from(&raw)
                        .iter()
                        .map(|m| {
                            json!({
                                "id": m.id,
                                "display_name": m.display_name,
                                "placeholder": m.placeholder,
                                "provider": m.provider,
                                "api_provider": m.api_provider,
                                "vertex_model_id": m.vertex_model_id,
                                "recommended": m.recommended,
                                "supports_images": m.supports_images,
                                "supports_thinking": m.supports_thinking,
                                "max_tokens": m.max_tokens,
                                "max_output_tokens": m.max_output_tokens,
                                "quota_remaining_fraction": m.quota_remaining_fraction,
                                "quota_reset_time": m.quota_reset_time,
                            })
                        })
                        .collect();
                    let mut v = json!({
                        "models": models,
                        "model_count": crate::antigravity_bridge::model_catalog_from(&raw).len(),
                        "default_model": crate::antigravity_bridge::default_model_from(&raw),
                    });
                    if action == "catalog" {
                        v["mcp"] = br
                            .tool_catalog()
                            .unwrap_or(json!({"servers": [], "tools": []}));
                    }
                    Ok(v)
                }
                "conversations" => {
                    let convs = br.conversations().map_err(|e| e.to_string())?;
                    Ok(json!({
                        "conversations": convs.iter().map(|c| json!({
                            "cascade_id": c.cascade_id,
                            "title": c.title,
                            "trajectory_id": c.trajectory_id,
                            "status": c.status,
                            "step_count": c.step_count,
                            "last_modified": c.last_modified,
                            "workspaces": c.workspaces,
                        })).collect::<Vec<Value>>(),
                        "count": convs.len(),
                    }))
                }
                "search" => {
                    let q = s("query");
                    if q.trim().is_empty() {
                        return Ok(json!({ "ok": false, "error": "missing query" }));
                    }
                    let limite_knob =
                        crate::effective_config::u64_de("protocolos.mcp_busqueda_limite", 20);
                    let limit = if n("limit") > 0 {
                        n("limit")
                    } else {
                        limite_knob
                    };
                    br.search(&q, limit as u32).map_err(|e| e.to_string())
                }
                "conversation" => {
                    let id = s("cascade_id");
                    if id.trim().is_empty() {
                        return Ok(json!({ "ok": false, "error": "missing cascade_id" }));
                    }
                    let t = br.conversation(&id).map_err(|e| e.to_string())?;
                    let steps = crate::antigravity_bridge::step_summaries_from(&t);
                    Ok(json!({
                        "cascade_id": t.pointer("/trajectory/cascadeId").and_then(|x| x.as_str()).unwrap_or(&id),
                        "status": t.get("status").and_then(|x| x.as_str()).unwrap_or(""),
                        "num_total_steps": t.get("numTotalSteps").and_then(|x| x.as_u64()).unwrap_or(0),
                        "steps": steps.iter().map(|s| json!({
                            "kind": s.kind, "status": s.status, "text": s.text, "error": s.error
                        })).collect::<Vec<Value>>(),
                    }))
                }
                "tasks" => {
                    let hooks = br.tasks().map_err(|e| e.to_string())?;
                    Ok(json!({
                        "tasks": hooks.iter().map(|h| json!({
                            "id": h.id,
                            "name": h.name,
                            "trigger": h.trigger_type,
                            "interval_sec": h.interval_sec,
                            "enabled": h.enabled,
                            "command_preview": h.command_preview,
                            "last_run_status": h.last_run_status,
                            "last_run_duration": h.last_run_duration,
                        })).collect::<Vec<Value>>(),
                        "count": hooks.len(),
                    }))
                }
                "enqueue" => {
                    let prompt = s("prompt");
                    if prompt.trim().is_empty() {
                        return Ok(json!({ "ok": false, "error": "missing prompt" }));
                    }
                    if !b("confirm") {
                        return Ok(json!({
                            "ok": false,
                            "error": "antigravity enqueue requires confirm=true",
                            "hint": "it queues real work in the Antigravity agent of the phone (it burns quota and creates a conversation)",
                        }));
                    }
                    let ws = sa("workspaces");
                    let cid = br.enqueue(&prompt, &ws).map_err(|e| e.to_string())?;
                    Ok(json!({ "ok": true, "cascade_id": cid, "model": br.model() }))
                }
                other => {
                    Ok(json!({ "ok": false, "error": format!("accion_desconocida: {other}") }))
                }
            })();
            match out {
                Ok(v) => {
                    json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default() }] })
                }
                Err(e) => {
                    json!({ "content": [{ "type": "text", "text": format!("antigravity: {e}") }], "isError": true })
                }
            }
        }
        "drive_backup" => {
            // The entire Drive path of the daemon (OAuth token + resumeable upload)
            // vive en Rust: aqui no se shella a curl ni se invoca Python.
            let action = {
                let a = s("action");
                if a.trim().is_empty() {
                    "upload".to_string()
                } else {
                    a
                }
            };
            let st = crate::cockpit_server::state_dir();
            match action.as_str() {
                "status" => {
                    let v = crate::drive_native::status(Some(&st));
                    json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default() }] })
                }
                "download" => {
                    let file_id = s("file_id");
                    if file_id.is_empty() {
                        json!({ "content": [{ "type": "text", "text": "drive_backup download: missing file_id" }], "isError": true })
                    } else {
                        let dest = {
                            let d = s("dest");
                            if d.trim().is_empty() {
                                crate::drive_native::default_download_path(&file_id)
                                    .display()
                                    .to_string()
                            } else {
                                d
                            }
                        };
                        match crate::drive_native::download_file(
                            &file_id,
                            std::path::Path::new(&dest),
                            Some(&st),
                        ) {
                            Ok(n) => {
                                json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&json!({ "ok": true, "bytes": n, "dest": dest })).unwrap_or_default() }] })
                            }
                            Err(e) => {
                                json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&json!({ "ok": false, "error": e })).unwrap_or_default() }], "isError": true })
                            }
                        }
                    }
                }
                "sync" => {
                    if !b("confirm") {
                        json!({ "content": [{ "type": "text", "text": "drive_backup sync requires confirm=true" }] })
                    } else {
                        let path = s("path");
                        let name = {
                            let nm = s("name");
                            if nm.trim().is_empty() {
                                std::path::Path::new(&path)
                                    .file_name()
                                    .map(|x| x.to_string_lossy().to_string())
                                    .unwrap_or_else(|| "MegaDaemon_Sync".to_string())
                            } else {
                                nm
                            }
                        };
                        let folder = s("folder_id");
                        let raw_w = n("workers") as usize;
                        let workers = if raw_w == 0 { 8 } else { raw_w.clamp(1, 16) };
                        match crate::drive_native::upload_dir_parallel(
                            std::path::Path::new(&path),
                            &name,
                            &folder,
                            workers,
                            b("verify_delete"),
                            Some(&st),
                        ) {
                            Ok(v) => {
                                json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default() }] })
                            }
                            Err(e) => {
                                json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&json!({ "ok": false, "error": e })).unwrap_or_default() }], "isError": true })
                            }
                        }
                    }
                }
                _ => {
                    if !b("confirm") {
                        json!({ "content": [{ "type": "text", "text": "drive_backup requires confirm=true (it uploads the content to Google Drive)" }] })
                    } else {
                        let path = s("path");
                        if path.trim().is_empty() {
                            json!({ "content": [{ "type": "text", "text": "drive_backup upload: missing path" }], "isError": true })
                        } else {
                            let name = {
                                let n = s("name");
                                if n.trim().is_empty() {
                                    std::path::Path::new(&path)
                                        .file_name()
                                        .map(|x| x.to_string_lossy().to_string())
                                        .unwrap_or_else(|| "backup.bin".to_string())
                                } else {
                                    n
                                }
                            };
                            let folder = s("folder_id");
                            match crate::drive_native::upload_path(
                                std::path::Path::new(&path),
                                &name,
                                &folder,
                                Some(&st),
                            ) {
                                Ok(u) => {
                                    json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&json!({
                                    "ok": true, "file_id": u.file_id, "name": u.name,
                                    "bytes": u.bytes, "sha256": u.sha256,
                                    "transport": "native (ureq, pure Rust)"
                                })).unwrap_or_default() }] })
                                }
                                Err(e) => {
                                    json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&json!({ "ok": false, "error": e })).unwrap_or_default() }], "isError": true })
                                }
                            }
                        }
                    }
                }
            }
        }
        "channel_publish" => {
            // Publish the device URL outside of the mobile. It's not
            // destructive, but it DOES expose a public URL: that is why it requires
            // `confirm: true` (misma politica que el resto de tools).
            if !b("confirm") {
                json!({ "content": [{ "type": "text", "text": "channel_publish requires confirm=true (it publishes the device URL to a public paste)" }] })
            } else {
                let out = crate::channel::publish(
                    None,
                    Some(s("quick")).filter(|x| !x.is_empty()).as_deref(),
                    Some(s("duckdns")).filter(|x| !x.is_empty()).as_deref(),
                    Some(s("ip_publica")).filter(|x| !x.is_empty()).as_deref(),
                    Some(s("cloudflared_pids"))
                        .filter(|x| !x.is_empty())
                        .as_deref(),
                );
                let txt = serde_json::to_string_pretty(&out).unwrap_or_default();
                json!({ "content": [{ "type": "text", "text": txt }] })
            }
        }
        "npu_vs4l_probe" => {
            let rep = crate::npu_vs4l::probe();
            let txt = serde_json::to_string_pretty(&rep).unwrap_or_default();
            json!({ "content": [{ "type": "text", "text": txt }] })
        }
        "task_queue" => {
            let accion = args
                .get("accion")
                .and_then(|v| v.as_str())
                .unwrap_or("list");
            let nodo = args.get("nodo").and_then(|v| v.as_str()).unwrap_or("pc");
            let v = match accion {
                "list" => {
                    let t = crate::task_scheduler::list();
                    json!({ "ok": true, "count": t.len(), "tareas": t.iter().map(|x| json!({
                        "id": x.id, "kind": x.kind, "state": x.state.as_str(),
                        "priority": x.priority, "node": x.node,
                        "resume_after": x.resume_after, "motivo_pausa": x.motivo_pausa,
                    })).collect::<Vec<_>>() })
                }
                "submit" => {
                    let kind = args
                        .get("kind")
                        .and_then(|v| v.as_str())
                        .unwrap_or("generica");
                    let payload = args
                        .get("payload")
                        .and_then(|v| v.as_str())
                        .and_then(|s| serde_json::from_str(s).ok())
                        .unwrap_or(Value::Null);
                    let prio = args.get("prioridad").and_then(|v| v.as_u64()).unwrap_or(
                        crate::effective_config::u64_de("protocolos.mcp_prioridad_claim", 5),
                    ) as u8;
                    let id = crate::task_scheduler::submit(
                        kind,
                        payload,
                        prio,
                        vec![],
                        Default::default(),
                    );
                    json!({ "ok": true, "id": id })
                }
                "claim" => {
                    // MEASURED (2026-12-04): the knob `cuota.pausar_en_ahorro`
                    // also stops the new work at the SAVING level (before this
                    // only the paused level stopped it).
                    if crate::quota_guard::pausa_por_cuota() {
                        json!({
                            "ok": false,
                            "motivo": "quota on pause: finish your current step, save the checkpoint and wait for the reset",
                            "aviso": crate::quota_guard::aviso_para_agente(),
                        })
                    } else {
                        let max = args.get("max").and_then(|v| v.as_u64()).unwrap_or(
                            crate::effective_config::u64_de("protocolos.mcp_claim_max", 1),
                        ) as usize;
                        let lease = args.get("lease_s").and_then(|v| v.as_u64()).unwrap_or(
                            crate::effective_config::u64_de("protocolos.mcp_lease_s", 900),
                        );
                        let ids = crate::task_scheduler::repartir_por_nodo(nodo, max, lease);
                        json!({ "ok": true, "nodo": nodo, "tomadas": ids })
                    }
                }
                "lease" => {
                    let s = args.get("lease_s").and_then(|v| v.as_u64()).unwrap_or(
                        crate::effective_config::u64_de("protocolos.mcp_lease_s", 900),
                    );
                    json!({ "ok": true, "renovadas": crate::task_scheduler::renovar_lease(nodo, s) })
                }
                "migrate" => {
                    let desde = args.get("desde").and_then(|v| v.as_str()).unwrap_or("");
                    let hacia = args.get("hacia").and_then(|v| v.as_str()).unwrap_or("");
                    json!({ "ok": true, "migradas": crate::task_scheduler::migrar_tareas(desde, hacia) })
                }
                "pause" => {
                    let until = args.get("until").and_then(|v| v.as_u64());
                    let motivo = args
                        .get("motivo")
                        .and_then(|v| v.as_str())
                        .unwrap_or("cuota");
                    json!({ "ok": true, "pausadas": crate::task_scheduler::pausar_por_cuota(nodo, until, motivo) })
                }
                "sync" => match crate::task_sync::sincronizar_drive() {
                    Ok(r) => r,
                    Err(e) => json!({ "ok": false, "error": e }),
                },
                "merge" => {
                    let export = crate::task_scheduler::export_all_tasks(nodo);
                    json!({ "ok": true, "export": export })
                }
                _ => json!({ "ok": false, "error": format!("accion_desconocida: {accion}") }),
            };
            let txt = serde_json::to_string(&v).unwrap_or_default();
            json!({ "content": [{ "type": "text", "text": txt }] })
        }
        "resonance" => {
            let accion = args
                .get("accion")
                .and_then(|v| v.as_str())
                .unwrap_or("estado");
            let state = crate::cockpit_server::state_dir();
            let r = match accion {
                "estado" => match crate::resonance::Tablon::abrir(&state) {
                    Ok(t) => json!({"ok": true, "estado": t.estado()}),
                    Err(e) => json!({"ok": false, "error": e.to_string()}),
                },
                "publicar" => {
                    let tipo = args
                        .get("tipo")
                        .and_then(|v| v.as_str())
                        .unwrap_or("cambio");
                    let cuerpo = args
                        .get("cuerpo")
                        .and_then(|v| v.as_str())
                        .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
                        .unwrap_or_else(|| json!({"texto": args.get("cuerpo").and_then(|v| v.as_str()).unwrap_or("")}));
                    match crate::resonance::Tablon::abrir(&state) {
                        Ok(mut t) => {
                            let c = t.publicar(tipo, cuerpo);
                            json!({"ok": true, "carta": c.a_json()})
                        }
                        Err(e) => json!({"ok": false, "error": e.to_string()}),
                    }
                }
                "sincronizar" => match crate::resonance::sincronizar() {
                    Ok(v) => v,
                    Err(e) => json!({"ok": false, "error": e}),
                },
                "plegar" => match crate::resonance::Tablon::abrir(&state) {
                    Ok(mut t) => match t.plegar() {
                        Ok((n, b)) => json!({
                            "ok": true, "cartas": n, "bytes": b,
                            "instantanea": t.dir.join("foto.json").to_string_lossy(),
                        }),
                        Err(e) => json!({"ok": false, "error": e.to_string()}),
                    },
                    Err(e) => json!({"ok": false, "error": e.to_string()}),
                },
                _ => {
                    json!({"ok": false, "error": "accion_desconocida (estado|publicar|sincronizar|plegar)"})
                }
            };
            json!({ "content": [{ "type": "text", "text": r.to_string() }] })
        }
        "reparar_entorno" => {
            // El motor base (ficheros, binario, key) MAS el motor de
            // autorreparacion (procesos, tunel, sintomas).  La accion
            // "restaurar" es el proceso COMPLETO de
            // tools/restorar-movil.sh, done from within and with
            // presupuesto para no entrar en bucle.
            let accion = args
                .get("accion")
                .and_then(|v| v.as_str())
                .unwrap_or("diagnostico");
            let v: Value = match accion {
                "reparar" | "repair" => crate::repair_environment::reparar_ahora().a_json(),
                "restaurar" | "restore" | "estado" | "state" => {
                    crate::self_repair::tool_dispatch(args)
                }
                _ => {
                    // The COMPLETE diagnosis: base engine links +
                    // the 11 symptoms + the budget + the record.
                    crate::self_repair::tool_dispatch(&json!({"accion": "diagnostico"}))
                }
            };
            json!({ "content": [{ "type": "text", "text": v.to_string() }] })
        }
        "autorreparar" => {
            let v = crate::self_repair::tool_dispatch(args);
            json!({ "content": [{ "type": "text", "text": v.to_string() }] })
        }
        // PLANO DE CONTROL DEL MOVIL (actualizar/verificar/reparar/restaurar/
        // recover) — the same dispatcher that serves the cockpit in
        // `/api/mantenimiento` ⇒ una sola implementación, dos puertas.
        "mantenimiento" => {
            let v = crate::maintenance::dispatch(args);
            json!({ "content": [{ "type": "text", "text": v.to_string() }] })
        }
        // Stack autocontenido: el daemon lleva dentro el supervisor, el
        // keeper, the Antigravity scripts and the Web UI, and reconciles them.
        // MEASURED (2026-11-25): without this, the phone would break when updating
        // (el supervisor viejo no encontraba el binario nuevo).
        // Automatic diagnosis: the node publishes its status in Drive and the
        // root reads it from the sandbox (without ADB, without pasting text).
        "diagnostico" => {
            let accion = args
                .get("accion")
                .and_then(|v| v.as_str())
                .unwrap_or("recoger");
            let v = match accion {
                "publicar" | "publish" => match crate::diagnostics::publicar() {
                    Ok(v) => v,
                    Err(e) => json!({"ok": false, "error": e}),
                },
                _ => crate::diagnostics::recoger(),
            };
            json!({ "content": [{ "type": "text", "text": v.to_string() }] })
        }
        // v17 — RE profunda de APK: xrefs, rutas REST, pins de certificado y
        // string decoders.  It is the module that supports the reading of the
        // operator app data subsystem.
        "re_profunda" => {
            let v = crate::re_deep::dispatch(args);
            json!({ "content": [{ "type": "text", "text": v.to_string() }] })
        }
        // v17 — Doctor: Forensic Diagnosis in C (mddoctor) via
        // the MegaDaemon API.  It works WHEN the daemon is broken, which
        // It's when it's needed.  Without binary, it downgrades to native diagnostics.
        "doctor" => {
            let v = crate::doctor::dispatch(args);
            json!({ "content": [{ "type": "text", "text": v.to_string() }] })
        }
        // v17 — Telemetry to Drive: the mobile **pushes** its status (network
        // broken down wifi/mobile, battery, live instrumentation) and data
        // connection.  So root does not depend on the tunnel being alive:
        // lee el estado de Drive y sabe a dónde conectarse.
        "telemetria" => {
            let v = crate::telemetria::dispatch(args);
            json!({ "content": [{ "type": "text", "text": v.to_string() }] })
        }
        // v17 — Gasto de datos de Jazztel: el desglose WiFi vs datos
        // mobile phones and the comparison with the figure billed by the operator.
        "gasto_datos" => {
            let v = crate::data_spend::dispatch(args);
            json!({ "content": [{ "type": "text", "text": v.to_string() }] })
        }
        // v19 — Mobile brightness: politics shim on
        // `screen_brightness_mode` (manual ⇒ el sensor de luz ambiente deja de
        // send), brightness at maximum by default and respect for the buttons
        // of the system.  Each writing is checked against the applied gloss.
        "brillo" => {
            let v = crate::brightness::dispatch(args);
            json!({ "content": [{ "type": "text", "text": v.to_string() }] })
        }
        // v17 — PULL command bus: the mobile PULLS the bus and executes.  It is what
        // that allows you to control the mobile phone and its apps (even in the first
        // plane) WITHOUT anyone having to be connected.
        "bus_ordenes" => {
            let o = crate::bus_ejecutor::Opciones {
                nodo: s("nodo"),
                maximo: n("maximo") as usize,
                forzar: b("forzar"),
                simulacion: b("simulacion"),
                verificar_firmas: !b("sin_verificar_firmas"),
                sincronizar: !b("sin_sincronizar"),
            };
            let inf = crate::bus_ejecutor::ciclo(&o, None);
            let v = json!({
                "ok": true,
                "ejecutadas": inf.ejecutadas,
                "saltadas": inf.saltadas,
                "sin_confirmar": inf.sin_confirmar,
                "ajenas": inf.ajenas,
                "sin_verificar": inf.sin_verificar,
                "bus_ok": inf.bus_ok,
                "motivo": inf.motivo,
                "detalle": inf.detalle,
            });
            json!({ "content": [{ "type": "text", "text": v.to_string() }] })
        }
        "stack" => {
            let accion = args
                .get("accion")
                .and_then(|v| v.as_str())
                .unwrap_or("estado");
            let cfg = crate::stack::Config::del_entorno();
            let v = match accion {
                "reconciliar" | "repair" | "reparar" => {
                    let informe = crate::stack::reconciliar(&cfg);
                    let reiniciado = if informe.supervisor_cambiado {
                        crate::stack::reiniciar_supervisor()
                    } else {
                        false
                    };
                    json!({
                        "ok": informe.ok(),
                        "informe": informe.a_json(),
                        "supervisor_reiniciado": reiniciado,
                        "estado": crate::stack::estado_json(&cfg),
                    })
                }
                _ => crate::stack::estado_json(&cfg),
            };
            json!({ "content": [{ "type": "text", "text": v.to_string() }] })
        }
        "http_fetch" => {
            let mut o = crate::http_transfer::Opciones::default();
            if let Some(t) = args.get("timeout_s").and_then(|v| v.as_u64()) {
                o.timeout_s = t;
            }
            if let Some(r) = args.get("retries").and_then(|v| v.as_u64()) {
                o.reintentos = r as u32;
            }
            if let Some(s) = args.get("sha256").and_then(|v| v.as_str()) {
                o.sha256_esperado = Some(s.to_string());
            }
            if let Some(d) = args.get("destino").and_then(|v| v.as_str()) {
                if !d.is_empty() {
                    o.destino = Some(std::path::PathBuf::from(d));
                }
            }
            let method = args.get("method").and_then(|v| v.as_str()).unwrap_or("GET");
            let urls: Vec<String> = args
                .get("urls")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            let v = if !urls.is_empty() {
                // Paralelo.
                let workers = args
                    .get("workers")
                    .and_then(|x| x.as_u64())
                    .unwrap_or(crate::effective_config::u64_de("protocolos.mcp_workers", 4))
                    as usize;
                let dir = o.destino.clone().unwrap_or_else(|| {
                    std::path::PathBuf::from("/data/local/tmp/megadaemon/downloads")
                });
                let _ = std::fs::create_dir_all(&dir);
                crate::http_transfer::descargar_paralelo(&urls, &dir, workers, &o)
            } else {
                let url = args.get("url").and_then(|v| v.as_str()).unwrap_or("");
                if url.is_empty() {
                    json!({ "content": [{ "type": "text", "text": "http_fetch needs 'url' or 'urls'" }] })
                } else if method.eq_ignore_ascii_case("HEAD") {
                    match crate::http_transfer::head(url, &o) {
                        Ok(h) => serde_json::to_value(h).unwrap_or(Value::Null),
                        Err(e) => json!({ "error": e }),
                    }
                } else if method.eq_ignore_ascii_case("GET") && o.destino.is_none() {
                    match crate::http_transfer::get_texto(url, &o) {
                        Ok((st, t)) => {
                            json!({
                                "status": st,
                                "body": t.chars()
                                    .take(crate::effective_config::u64_de("protocolos.mcp_cuerpo_chars", 4000) as usize)
                                    .collect::<String>()
                            })
                        }
                        Err(e) => json!({ "error": e }),
                    }
                } else if method.eq_ignore_ascii_case("POST") || method.eq_ignore_ascii_case("PUT")
                {
                    let f = o.destino.clone().unwrap_or_default();
                    match crate::http_transfer::subir(url, &f, &o, method) {
                        Ok(r) => serde_json::to_value(r).unwrap_or(Value::Null),
                        Err(e) => json!({ "error": e }),
                    }
                } else {
                    match crate::http_transfer::descargar_con_reintentos(url, &o) {
                        Ok(r) => serde_json::to_value(r).unwrap_or(Value::Null),
                        Err(e) => json!({ "error": e }),
                    }
                }
            };
            let txt = serde_json::to_string(&v).unwrap_or_default();
            json!({ "content": [{ "type": "text", "text": txt }] })
        }
        "phone_backup" => {
            // Native app backup engine: the SAME library as the
            // binario `md-backup` (paridad CLI <-> MCP <-> agent_coding).
            let action = {
                let a = s("action");
                if a.trim().is_empty() {
                    "inventory".to_string()
                } else {
                    a
                }
            };
            let st = crate::cockpit_server::state_dir();
            let root = std::path::PathBuf::from({
                let r = s("root");
                if r.is_empty() {
                    "/".to_string()
                } else {
                    r
                }
            });
            let packages = sa("packages");
            // `create`, `restore` y `upload` escriben o publican: exigen
            // `confirm: true` (misma politica que el resto de tools).
            let needs_confirm = matches!(action.as_str(), "create" | "restore" | "upload");
            if needs_confirm && !b("confirm") {
                json!({ "content": [{ "type": "text", "text": format!("phone_backup {action} requires confirm=true") }], "isError": true })
            } else {
                let res: Result<Value, String> = match action.as_str() {
                    "inventory" => {
                        let opts = crate::backup_apps::InventoryOptions {
                            root: root.clone(),
                            packages: packages.clone(),
                            measure: b("measure"),
                            ..Default::default()
                        };
                        crate::backup_apps::inventory(&opts).map(|apps| {
                            json!({
                                "ok": true,
                                "packages": apps.len(),
                                "apps": apps,
                            })
                        })
                    }
                    "list" => {
                        let out = s("out");
                        if out.is_empty() {
                            Err("phone_backup list needs 'out'".to_string())
                        } else {
                            crate::backup_apps::list(std::path::Path::new(&out))
                                .map(|v| json!({ "ok": true, "containers": v }))
                        }
                    }
                    "verify" => {
                        let out = s("out");
                        if out.is_empty() {
                            Err("phone_backup verify needs 'out'".to_string())
                        } else {
                            let key = match s("key") {
                                p if p.trim().is_empty() => Ok(None),
                                p => crate::backup_apps::read_key_file(std::path::Path::new(&p))
                                    .map(Some),
                            };
                            match key {
                                Err(e) => Err(e),
                                Ok(key) => crate::backup_apps::verify(
                                    std::path::Path::new(&out),
                                    key.as_deref(),
                                )
                                .map(|r| json!({ "ok": r.ok, "report": r })),
                            }
                        }
                    }
                    "create" => {
                        let out = s("out");
                        if out.is_empty() {
                            Err("phone_backup create needs 'out'".to_string())
                        } else {
                            let opts = crate::backup_apps::CreateOptions {
                                root: root.clone(),
                                out: std::path::PathBuf::from(&out),
                                packages: packages.clone(),
                                segment_bytes: if n("segment_bytes") > 0 {
                                    n("segment_bytes")
                                } else {
                                    crate::backup_apps::DEFAULT_SEGMENT_BYTES
                                },
                                passphrase: s("password").into(),
                                key_out: {
                                    let k = s("key_out");
                                    if k.is_empty() {
                                        None
                                    } else {
                                        Some(std::path::PathBuf::from(k))
                                    }
                                },
                                ..Default::default()
                            };
                            let mut sink = crate::backup_apps::NullSink;
                            crate::backup_apps::create(&opts, &mut sink)
                                .map(|r| json!({ "ok": true, "report": r }))
                        }
                    }
                    "restore" => {
                        let out = s("out");
                        if out.is_empty() {
                            Err("phone_backup restore needs 'out'".to_string())
                        } else {
                            let key = match s("key") {
                                p if p.trim().is_empty() => Ok(None),
                                p => crate::backup_apps::read_key_file(std::path::Path::new(&p))
                                    .map(Some),
                            };
                            let key = match key {
                                Err(e) => {
                                    return Some(
                                        json!({ "content": [{ "type": "text", "text": json!({"ok": false, "error": e}).to_string() }], "isError": true }),
                                    )
                                }
                                Ok(k) => k,
                            };
                            let dest = {
                                let d = s("dest");
                                if d.is_empty() {
                                    "/".to_string()
                                } else {
                                    d
                                }
                            };
                            let opts = crate::backup_apps::RestoreOptions {
                                dir: std::path::PathBuf::from(&out),
                                dest: std::path::PathBuf::from(&dest),
                                packages: packages.clone(),
                                confirm: b("confirm"),
                                overwrite: b("overwrite"),
                                key,
                            };
                            crate::backup_apps::restore(&opts)
                                .map(|r| json!({ "ok": r.mismatches.is_empty(), "report": r }))
                        }
                    }
                    "upload" => {
                        let out = s("out");
                        let folder = s("folder_id");
                        if out.is_empty() {
                            Err("phone_backup upload needs 'out'".to_string())
                        } else if folder.is_empty() {
                            Err("phone_backup upload needs 'folder_id'".to_string())
                        } else {
                            let workers = if n("workers") == 0 {
                                3usize
                            } else {
                                (n("workers") as usize).clamp(1, 16)
                            };
                            let state_dir = {
                                let sd = s("state_dir");
                                if sd.is_empty() {
                                    st.clone()
                                } else {
                                    sd
                                }
                            };
                            // El `?` no vale aquí (esta función devuelve
                            // `Option`): la subida va en una clausura que
                            // sí devuelve `Result`.
                            (|| -> Result<Value, String> {
                                // Subcarpeta (p.ej. `P0-apps`): se busca o se crea
                                // with the native VFS.
                                let folder = match s("subfolder") {
                                    sub if sub.trim().is_empty() => folder.clone(),
                                    sub => crate::drive_native::ensure_folder(
                                        &sub,
                                        &folder,
                                        Some(&state_dir),
                                    )?,
                                };
                                let name = {
                                    let nm = s("name");
                                    if nm.is_empty() {
                                        std::path::Path::new(&out)
                                            .file_name()
                                            .map(|x| x.to_string_lossy().to_string())
                                            .unwrap_or_else(|| "backup".to_string())
                                    } else {
                                        nm
                                    }
                                };
                                let mut up =
                                    crate::backup_apps::DriveUploader::new(&folder, &name, workers);
                                up.chunk_bytes = if n("chunk_bytes") > 0 {
                                    n("chunk_bytes")
                                } else {
                                    crate::backup_apps::DRIVE_CHUNK_MIN
                                };
                                up.state_dir = Some(state_dir.clone());
                                up.delete_after_upload = b("delete_after_upload");
                                up.container_dir = Some(std::path::PathBuf::from(&out));
                                up.start()?;
                                let header =
                                    crate::backup_apps::read_header(std::path::Path::new(&out))?;
                                for sg in &header.segments {
                                    let p =
                                        std::path::Path::new(&out).join("segments").join(&sg.name);
                                    if !p.exists() {
                                        continue;
                                    }
                                    // `submit` es un método del trait `SegmentSink`:
                                    // it is called with the full path so as not to
                                    // depender del `use`.
                                    crate::backup_apps::SegmentSink::submit(
                                        &mut up,
                                        &crate::backup_apps::SealedSegment {
                                            index: sg.index,
                                            path: p,
                                            info: sg.clone(),
                                        },
                                    )?;
                                }
                                let manifest =
                                    crate::backup_apps::read_manifest(std::path::Path::new(&out))?;
                                crate::backup_apps::SegmentSink::finish(
                                    &mut up, &header, &manifest,
                                )?;
                                let stats = up.stats();
                                let up_ms = stats.ended_ms.saturating_sub(stats.started_ms).max(1);
                                Ok(json!({
                                    "ok": up.errors().is_empty(),
                                    "segments": stats.segments,
                                    "bytes": stats.bytes,
                                    "mib_per_s": (crate::backup_apps::mib_per_s(stats.bytes, up_ms) * 1000.0).round() / 1000.0,
                                    "eta_s": crate::backup_apps::eta_s(stats.bytes, stats.total_bytes.max(stats.bytes), up_ms).round() as u64,
                                    "errors": up.errors(),
                                }))
                            })()
                        }
                    }
                    other => Err(format!("unknown phone_backup action '{}'", other)),
                };
                match res {
                    Ok(v) => {
                        json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default() }] })
                    }
                    Err(e) => {
                        json!({ "content": [{ "type": "text", "text": json!({"ok": false, "error": e}).to_string() }], "isError": true })
                    }
                }
            }
        }
        "antigravity_sessions" => {
            let accion = args
                .get("accion")
                .and_then(|v| v.as_str())
                .unwrap_or("estado");
            let conv_id = args
                .get("conversation_id")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let tail = args.get("tail").and_then(|v| v.as_u64()).unwrap_or(
                crate::effective_config::u64_de("protocolos.mcp_log_tail", 20),
            ) as usize;
            let dir_buf = match args.get("app_dir").and_then(|v| v.as_str()) {
                Some(d) if !d.trim().is_empty() => std::path::PathBuf::from(d.trim()),
                _ => crate::antigravity_sessions::default_app_dir(),
            };
            let dir = dir_buf.as_path();
            let v = match accion {
                "list" => crate::antigravity_sessions::sesiones_en(dir)
                    .map(|x| serde_json::to_value(x).unwrap_or(Value::Null)),
                "dead" => crate::antigravity_sessions::muertas_en(dir)
                    .map(|x| serde_json::to_value(x).unwrap_or(Value::Null)),
                "stalled" => crate::antigravity_sessions::colgadas_en(dir)
                    .map(|x| serde_json::to_value(x).unwrap_or(Value::Null)),
                "tree" => crate::antigravity_sessions::arbol_en(
                    dir,
                    if conv_id.is_empty() {
                        None
                    } else {
                        Some(conv_id)
                    },
                ),
                "detail" => crate::antigravity_sessions::detalle_sesion_en(dir, conv_id, tail),
                "log" => crate::antigravity_sessions::daemon_log_en(dir, tail)
                    .map(|lines| json!({ "lines": lines })),
                "tasks" => crate::antigravity_sessions::tareas_daemon_en(dir),
                // v16 (2026-11-23): tokens, modelo en uso y correlacion con
                // the NDJSON of the shim.
                "tokens" => Ok(crate::antigravity_sessions::tokens_y_modelo_en(
                    dir, conv_id,
                )),
                "correlacion" => crate::antigravity_sessions::correlacion_shim_en(dir, tail),
                _ => crate::antigravity_sessions::estado_en(dir)
                    .map(|x| serde_json::to_value(x).unwrap_or(Value::Null)),
            };
            let txt = match v {
                Ok(x) => serde_json::to_string_pretty(&x).unwrap_or_default(),
                Err(e) => format!("ERROR: {e}"),
            };
            json!({ "content": [{ "type": "text", "text": txt }] })
        }
        "agyshim" => {
            let accion = args
                .get("accion")
                .and_then(|v| v.as_str())
                .unwrap_or("estado");
            let tail = args.get("tail").and_then(|v| v.as_u64()).unwrap_or(
                crate::effective_config::u64_de("protocolos.mcp_log_tail", 20),
            ) as usize;
            match accion {
                "reglas" => {
                    let sub = args
                        .get("subaccion")
                        .and_then(|v| v.as_str())
                        .unwrap_or("list");
                    let id = args
                        .get("id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    match sub {
                        "add" => match args.get("regla") {
                            None => json!({ "ok": false, "error": "missing 'regla'" }),
                            Some(r) => {
                                match serde_json::from_value::<crate::agyshim::Regla>(r.clone()) {
                                    Ok(regla) => match crate::agyshim::poner_regla(regla) {
                                        Ok(()) => {
                                            json!({ "ok": true, "accion": "rule added", "reglas": crate::agyshim::reglas().len() })
                                        }
                                        Err(e) => json!({ "ok": false, "error": e }),
                                    },
                                    Err(e) => {
                                        json!({ "ok": false, "error": format!("invalid rule: {e}") })
                                    }
                                }
                            }
                        },
                        "remove" => json!({ "ok": crate::agyshim::borrar_regla(&id), "id": id }),
                        "activate" | "deactivate" => {
                            let activa = sub == "activate";
                            match crate::agyshim::activar_regla(&id, activa) {
                                Ok(true) => json!({ "ok": true, "id": id, "activa": activa }),
                                Ok(false) => {
                                    json!({ "ok": false, "error": "no such rule", "id": id })
                                }
                                Err(e) => json!({ "ok": false, "error": e }),
                            }
                        }
                        _ => json!({
                            "ok": true,
                            "reglas": crate::agyshim::reglas(),
                        }),
                    }
                }
                "log" => json!({
                    "ok": true,
                    "entradas": crate::agyshim::ultimas(tail),
                    "nota": "the bodies are REDACTED: no credential leaves the NDJSON.",
                }),
                "proxy" => {
                    let ruta = args
                        .get("ruta")
                        .and_then(|v| v.as_str())
                        .unwrap_or("/v1internal:generateContent");
                    let cuerpo = args
                        .get("cuerpo")
                        .and_then(|v| v.as_str())
                        .unwrap_or(r#"{"contents":[{"role":"user","parts":[{"text":"ping"}]}]}"#);
                    let peticion = crate::agyshim::Peticion {
                        metodo: "POST".to_string(),
                        ruta: ruta.to_string(),
                        cabeceras: Vec::new(),
                        cuerpo: cuerpo.to_string(),
                        query: String::new(),
                    };
                    match crate::agyshim::proxy(&peticion) {
                        Ok(r) => json!({
                            "ok": true,
                            "status": r.status,
                            "requested_model": r.requested_model,
                            "real_model": r.real_model,
                            "substituted": r.substituted,
                            "regla": r.regla,
                            "cuerpo": r.cuerpo,
                        }),
                        Err(e) => json!({ "ok": false, "error": e }),
                    }
                }
                _ => crate::agyshim::estado_proxy(),
            }
        }
        "sqlite_mitm" => {
            let accion = args
                .get("accion")
                .and_then(|v| v.as_str())
                .unwrap_or("estado");
            let s = |k: &str| {
                args.get(k)
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            match accion {
                // ---- MITM REAL (2026-11-23) -------------------------------
                // `activar`   : genera la DB servida y MONTA el bind-mount
                //                (la app escribe en la copia; la original
                //                queda intacta).
                // `desactivar`: DESMONTA y re-mergea (no se pierde nada).
                // `estado`    : qué está montado, qué hay en disco, qué
                // captured the replica.
                // `capturar`  : replica AHORA lo que la app ha escrito.
                "activar" => {
                    let ocultar: Vec<String> = args
                        .get("ocultar")
                        .and_then(|v| v.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                                .collect()
                        })
                        .unwrap_or_default();
                    // MEASURED (2026-11-30): the parsing of the rules of
                    // rewrite is the SAME that uses the web UI
                    // (`sqlite_mitm::parsear_reescrituras`): una sola
                    // implementacion => las dos superficies no divergen.
                    let reescribir =
                        crate::sqlite_mitm::parsear_reescrituras(args.get("reescribir"));
                    match crate::sqlite_mitm::activar(&ocultar, &reescribir) {
                        Ok(v) => v,
                        Err(e) => json!({"ok": false, "error": e}),
                    }
                }
                "desactivar" => match crate::sqlite_mitm::desactivar() {
                    Ok(v) => v,
                    Err(e) => json!({"ok": false, "error": e}),
                },
                "capturar" => {
                    let limite =
                        args.get("limite").and_then(|v| v.as_u64()).unwrap_or(5000) as usize;
                    match crate::sqlite_mitm::capturar(limite) {
                        Ok(v) => v,
                        Err(e) => json!({"ok": false, "error": e}),
                    }
                }
                "estado" => match crate::sqlite_mitm::estado_mitm() {
                    Ok(v) => v,
                    Err(e) => json!({"ok": false, "error": e}),
                },
                "montaje" | "plan" => {
                    let dest = std::path::PathBuf::from(if s("destino").is_empty() {
                        crate::sqlite_mitm::ruta_db_servida().display().to_string()
                    } else {
                        s("destino")
                    });
                    crate::sqlite_mitm::plan_montaje(&dest)
                }
                "replicar" => {
                    let limite =
                        args.get("limite").and_then(|v| v.as_u64()).unwrap_or(5000) as usize;
                    match crate::sqlite_mitm::replicar(limite) {
                        Ok(v) => v,
                        Err(e) => json!({"ok": false, "error": e}),
                    }
                }
                "servida" => {
                    let ocultar: Vec<String> = args
                        .get("ocultar")
                        .and_then(|v| v.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                                .collect()
                        })
                        .unwrap_or_default();
                    let reescribir: Vec<(String, String)> = args
                        .get("reescribir")
                        .and_then(|v| v.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| x.as_str())
                                .filter_map(|t| {
                                    t.split_once('=')
                                        .map(|(a, b)| (a.to_string(), b.to_string()))
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    let dest = std::path::PathBuf::from(if s("destino").is_empty() {
                        format!(
                            "{}/antigravity_servida.db",
                            crate::cockpit_server::state_dir()
                        )
                    } else {
                        s("destino")
                    });
                    match crate::sqlite_mitm::generar_db_servida(&ocultar, &reescribir, &dest) {
                        Ok(v) => json!({"ok": true, "resultado": v,
                                       "montaje": crate::sqlite_mitm::plan_montaje(&dest)}),
                        Err(e) => json!({"ok": false, "error": e}),
                    }
                }
                _ => {
                    json!({"ok": false, "error": "accion_desconocida: use estado|activar|desactivar|capturar|replicar|servida|montaje"})
                }
            }
        }
        "re_analyze" => {
            let accion = args
                .get("accion")
                .and_then(|v| v.as_str())
                .unwrap_or("catalogo");
            let ruta = args.get("ruta").and_then(|v| v.as_str()).unwrap_or("");
            let v = match accion {
                "catalogo" => crate::re_engine::catalogo(),
                "identify" => match crate::re_engine::identificar(std::path::Path::new(ruta)) {
                    Ok(id) => serde_json::to_value(id).unwrap_or(Value::Null),
                    Err(e) => json!({ "ok": false, "error": e }),
                },
                "strings" => match std::fs::read(ruta) {
                    Ok(d) => json!({
                        "ok": true,
                        "cadenas": crate::re_engine::cadenas_interesantes(
                            &d,
                            args.get("max_cadenas").and_then(|v| v.as_u64()).unwrap_or(60) as usize,
                        ),
                    }),
                    Err(e) => json!({ "ok": false, "error": format!("read: {e}") }),
                },
                "deobfuscate" => {
                    let key = args.get("plat_key").and_then(|v| v.as_str()).unwrap_or("");
                    let rep = crate::deobfuscate::deobfuscate_binary(key, ruta, 500);
                    serde_json::to_value(rep).unwrap_or(Value::Null)
                }
                "motor" => {
                    // MOTOR DE DEOFUSCACION (unico punto de entrada): MBA con
                    // BDD test, control-flow flattening with differential test,
                    // strings cifrados, constantes ofuscadas y predicados opacos.
                    let mut o = crate::re_engine::OpcionesDeofuscacion::default();
                    if let Some(n) = args.get("max_cadenas").and_then(|v| v.as_u64()) {
                        o.max_cadenas = n as usize;
                    }
                    if let Some(n) = args.get("ventana_disasm").and_then(|v| v.as_u64()) {
                        o.ventana_disasm = n as usize;
                    }
                    match crate::re_engine::deobfuscar(std::path::Path::new(ruta), &o) {
                        Ok(v) => v,
                        Err(e) => json!({ "ok": false, "error": e }),
                    }
                }
                "mba" => {
                    // MBA simplification with PROOF of equivalence (BDD).
                    let expr = args.get("expr").and_then(|v| v.as_str()).unwrap_or("");
                    crate::re_engine::mba(expr)
                }
                _ => {
                    let mut o = crate::re_engine::OpcionesAnalisis::default();
                    o.max_cadenas = args
                        .get("max_cadenas")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(60) as usize;
                    match crate::re_engine::analizar(std::path::Path::new(ruta), &o) {
                        Ok(v) => v,
                        Err(e) => json!({ "ok": false, "error": e }),
                    }
                }
            };
            let txt = serde_json::to_string(&v).unwrap_or_default();
            json!({ "content": [{ "type": "text", "text": txt }] })
        }
        "quota_status" => {
            if let Some(lim) = args.get("set_daily_budget_usd") {
                if lim.is_null() {
                    crate::providers::set_daily_budget_usd(None);
                } else if let Some(v) = lim.as_f64() {
                    crate::providers::set_daily_budget_usd(Some(v));
                }
            }
            let full = args.get("full").and_then(|v| v.as_bool()).unwrap_or(false);
            let provider = args.get("provider").and_then(|v| v.as_str()).unwrap_or("");
            let v = if full {
                json!({
                    "estado": crate::quota_guard::estado(if provider.is_empty() { None } else { Some(provider) }),
                    "aviso": crate::quota_guard::aviso_para_agente(),
                    "daily_budget": crate::providers::daily_budget_snapshot(),
                })
            } else {
                crate::quota_guard::snapshot_compacto_de(if provider.is_empty() {
                    None
                } else {
                    Some(provider)
                })
            };
            let txt = serde_json::to_string(&v).unwrap_or_default();
            json!({ "content": [{ "type": "text", "text": txt }] })
        }
        "csc_verify" => {
            // `expect_value` exige un valor EXACTO de la feature: el verificador
            // It does NOT presuppose which of the two variants of the CSC is the legal one.
            let exp = s("expect_value");
            let rep = crate::csc_verify::verify_expecting(if exp.is_empty() {
                None
            } else {
                Some(exp.as_str())
            });
            let txt = serde_json::to_string_pretty(&rep).unwrap_or_default();
            json!({ "content": [{ "type": "text", "text": txt }] })
        }
        "daad_harvester" => {
            let path = s("path");
            let action = {
                let a = s("action");
                if a.is_empty() {
                    "scan".to_string()
                } else {
                    a
                }
            };
            if action == "catalog" {
                let cat = if path.is_empty() {
                    crate::daad::DAADCatalog::open_default()
                } else {
                    crate::daad::DAADCatalog::open(&path)
                };
                match cat {
                    Ok(catalog) => {
                        let platform = if s("platform").is_empty() {
                            None
                        } else {
                            Some(s("platform"))
                        };
                        let query = if s("query").is_empty() {
                            None
                        } else {
                            Some(s("query"))
                        };
                        let stats = catalog.get_stats().ok();
                        let games = catalog
                            .query_games(platform.as_deref(), query.as_deref())
                            .unwrap_or_default();
                        let res = json!({
                            "ok": true,
                            "stats": stats,
                            "count": games.len(),
                            "games": games,
                        });
                        let txt = serde_json::to_string_pretty(&res).unwrap_or_default();
                        json!({ "content": [{ "type": "text", "text": txt }] })
                    }
                    Err(e) => {
                        let txt = serde_json::to_string_pretty(&json!({ "ok": false, "error": e }))
                            .unwrap_or_default();
                        json!({ "content": [{ "type": "text", "text": txt }], "isError": true })
                    }
                }
            } else if path.is_empty() {
                json!({ "content": [{ "type": "text", "text": "{\"ok\":false,\"error\":\"missing_path\"}" }], "isError": true })
            } else {
                match std::fs::read(&path) {
                    Ok(data) => {
                        let res = match action.as_str() {
                            "embedded" => {
                                if let Some((offset, size, analysis)) =
                                    crate::daad::DAADBytecodeParser::find_embedded_ddb(&data)
                                {
                                    json!({ "ok": true, "embedded": true, "offset": offset, "size": size, "analysis": analysis })
                                } else {
                                    json!({ "ok": true, "embedded": false, "message": "no embedded DDB found" })
                                }
                            }
                            "media" => {
                                let media =
                                    crate::daad::MediaInspector::inspect_media(&data, &path);
                                json!({ "ok": true, "media": media })
                            }
                            "disasm" => {
                                let dialect = if s("platform") == "v1" { "v1" } else { "v2" };
                                let (condacts, next_offset) =
                                    crate::daad::CondActDisassembler::disassemble_stream(
                                        &data, 0, dialect,
                                    );
                                json!({ "ok": true, "count": condacts.len(), "next_offset": next_offset, "condacts": condacts })
                            }
                            "ir" => match crate::daad_ir::parse_ddb_ir_auto(&data, &path) {
                                Ok(doc) => json!({ "ok": true, "ir": doc }),
                                Err(e) => json!({ "ok": false, "error": e }),
                            },
                            "fingerprint" => {
                                let fp = crate::daad_ir::fingerprint_binary(&data, &path);
                                json!({ "ok": true, "fingerprint": fp })
                            }
                            "load_model" => {
                                let platform = s("platform");
                                let admission =
                                    crate::daad_load_models::verify_load_model(&platform, &data);
                                json!({ "ok": true, "admission": admission })
                            }
                            "unpack" => {
                                let members = crate::daad_unpack::unpack_recursive(&data, &path, 3);
                                json!({ "ok": true, "count": members.len(), "members": members })
                            }
                            _ => {
                                let analysis =
                                    crate::daad::DAADBytecodeParser::parse_ddb(&data, &path);
                                json!({ "ok": true, "analysis": analysis })
                            }
                        };
                        let txt = serde_json::to_string_pretty(&res).unwrap_or_default();
                        json!({ "content": [{ "type": "text", "text": txt }] })
                    }
                    Err(e) => {
                        let txt = serde_json::to_string_pretty(
                            &json!({ "ok": false, "error": e.to_string() }),
                        )
                        .unwrap_or_default();
                        json!({ "content": [{ "type": "text", "text": txt }], "isError": true })
                    }
                }
            }
        }
        "coding_agent" => {
            let goal = s("goal");
            if goal.trim().is_empty() {
                json!({ "content": [{ "type": "text", "text": "{\"ok\":false,\"error\":\"missing_goal\"}" }], "isError": true })
            } else {
                let ws_raw = s("workspace_root");
                let workspace_root = if ws_raw.trim().is_empty() {
                    std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."))
                } else {
                    std::path::PathBuf::from(ws_raw)
                };
                let model = {
                    let m = s("model");
                    if m.trim().is_empty() {
                        None
                    } else {
                        Some(m)
                    }
                };
                let session_id = {
                    let sid = s("session_id");
                    if sid.trim().is_empty() {
                        None
                    } else {
                        Some(sid)
                    }
                };
                let max_turns = args
                    .get("max_turns")
                    .and_then(|v| v.as_u64())
                    .map(|n| (n as usize).clamp(1, 50))
                    .unwrap_or(15);
                let cfg = crate::agent_coding::CodingAgentConfig {
                    workspace_root,
                    max_turns,
                    max_context_chars: 120_000,
                    model,
                    session_id,
                    allow_outside_workspace: b("allow_outside_workspace"),
                };
                let report = crate::agent_coding::run_coding_session_live(&goal, &cfg);
                let txt = serde_json::to_string_pretty(&report).unwrap_or_default();
                json!({ "content": [{ "type": "text", "text": txt }] })
            }
        }
        "go_retool" => {
            let path = s("path");
            if path.trim().is_empty() {
                json!({ "content": [{ "type": "text", "text": "{\"ok\":false,\"error\":\"missing_path\"}" }], "isError": true })
            } else {
                let action = {
                    let a = s("action");
                    if a.is_empty() {
                        "analyze".to_string()
                    } else {
                        a
                    }
                };
                let query = {
                    let q = s("query");
                    if q.trim().is_empty() {
                        None
                    } else {
                        Some(q)
                    }
                };
                let limit = args
                    .get("limit")
                    .and_then(|v| v.as_u64())
                    .map(|n| n as usize)
                    .unwrap_or(200);
                let res = crate::go_retool::handle_action(
                    &action,
                    std::path::Path::new(&path),
                    query.as_deref(),
                    limit,
                );
                let txt = serde_json::to_string_pretty(&res).unwrap_or_default();
                json!({ "content": [{ "type": "text", "text": txt }] })
            }
        }
        "es_eid" => {
            let action = {
                let a = s("action");
                if a.is_empty() {
                    "inspect_p12".to_string()
                } else {
                    a
                }
            };
            let decode_hex = |h: &str| -> Vec<u8> {
                (0..h.len())
                    .step_by(2)
                    .filter_map(|i| h.get(i..i + 2).and_then(|b| u8::from_str_radix(b, 16).ok()))
                    .collect()
            };
            match action.as_str() {
                "inspect_p12" => {
                    let path = s("path");
                    let pass = s("password");
                    match crate::es_eid::load_pkcs12(std::path::Path::new(&path), &pass) {
                        Ok(id) => {
                            let txt =
                                serde_json::to_string_pretty(&id.inspection).unwrap_or_default();
                            json!({ "content": [{ "type": "text", "text": txt }] })
                        }
                        Err(e) => {
                            json!({ "content": [{ "type": "text", "text": json!({"ok": false, "error": e}).to_string() }], "isError": true })
                        }
                    }
                }
                "dnie_atr" => {
                    let bytes = decode_hex(&s("atr_hex"));
                    let res = crate::es_eid::inspect_dnie_atr(&bytes);
                    let txt = serde_json::to_string_pretty(&res).unwrap_or_default();
                    json!({ "content": [{ "type": "text", "text": txt }] })
                }
                "dnie_apdu" => {
                    let pin = s("pin");
                    let digest_bytes = decode_hex(&s("digest_hex"));
                    if digest_bytes.len() != 32 {
                        json!({ "content": [{ "type": "text", "text": "{\"ok\":false,\"error\":\"digest_hex must be 32 bytes (64 hex chars)\"}" }], "isError": true })
                    } else {
                        let mut arr = [0u8; 32];
                        arr.copy_from_slice(&digest_bytes);
                        let key_ref =
                            args.get("key_ref").and_then(|v| v.as_u64()).unwrap_or(1) as u8;
                        let frames = crate::es_eid::dnie_sign_apdu_sequence(&pin, key_ref, &arr);
                        let txt = serde_json::to_string_pretty(&frames).unwrap_or_default();
                        json!({ "content": [{ "type": "text", "text": txt }] })
                    }
                }
                other => {
                    json!({ "content": [{ "type": "text", "text": format!("{{\"ok\":false,\"error\":\"unknown action {}\"}}", other) }], "isError": true })
                }
            }
        }
        "ast_analyze" => {
            let path = s("path");
            match crate::code_ast::analyze_file(std::path::Path::new(&path)) {
                Ok(rep) => {
                    let txt = serde_json::to_string_pretty(&rep).unwrap_or_default();
                    json!({ "content": [{ "type": "text", "text": txt }] })
                }
                Err(e) => {
                    json!({ "content": [{ "type": "text", "text": json!({"ok": false, "error": e}).to_string() }], "isError": true })
                }
            }
        }
        "re_spec" => {
            let accion = {
                let a = s("accion");
                if a.is_empty() {
                    "obligations".to_string()
                } else {
                    a
                }
            };
            let spec = s("spec");
            let spec_path = std::path::Path::new(&spec);
            match accion.as_str() {
                "check" => {
                    let only: Vec<String> = s("only")
                        .split(',')
                        .map(|x| x.trim().to_string())
                        .filter(|x| !x.is_empty())
                        .collect();
                    let options = crate::re_spec::RunOptions { only, strict: false };
                    match crate::re_spec::run_file(spec_path, &options) {
                        Ok(report) => {
                            let txt = report.to_ndjson();
                            json!({ "content": [{ "type": "text", "text": txt }] })
                        }
                        Err(e) => {
                            json!({ "content": [{ "type": "text", "text": json!({"ok": false, "error": e}).to_string() }], "isError": true })
                        }
                    }
                }
                "context" => {
                    let text = std::fs::read_to_string(spec_path).unwrap_or_default();
                    let model = crate::re_spec::parse_spec(&text);
                    let ctx = crate::re_spec::agent_context(&model);
                    json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&ctx).unwrap_or_default() }] })
                }
                _ => {
                    let text = std::fs::read_to_string(spec_path).unwrap_or_default();
                    let model = crate::re_spec::parse_spec(&text);
                    let ctx = crate::re_spec::obligations_context(&model);
                    json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&ctx).unwrap_or_default() }] })
                }
            }
        }
        "re_disasm" => {
            let action = {
                let a = s("action");
                if a.is_empty() {
                    "disasm".to_string()
                } else {
                    a
                }
            };
            if action == "provenance" {
                let path = s("path");
                match crate::re_disasm::inspect_binary_provenance(std::path::Path::new(&path)) {
                    Ok(v) => {
                        json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default() }] })
                    }
                    Err(e) => {
                        json!({ "content": [{ "type": "text", "text": json!({"ok": false, "error": e}).to_string() }], "isError": true })
                    }
                }
            } else {
                let arch = {
                    let a = s("arch");
                    if a.is_empty() {
                        "arm64".to_string()
                    } else {
                        a
                    }
                };
                let hex_str = s("hex").replace(' ', "");
                let bytes: Vec<u8> = (0..hex_str.len())
                    .step_by(2)
                    .filter_map(|i| {
                        hex_str
                            .get(i..i + 2)
                            .and_then(|b| u8::from_str_radix(b, 16).ok())
                    })
                    .collect();
                let base_str = s("base_addr");
                let base =
                    u64::from_str_radix(base_str.trim_start_matches("0x"), 16).unwrap_or(0x400000);
                let max_insns =
                    args.get("max_insns").and_then(|v| v.as_u64()).unwrap_or(64) as usize;
                let res = if arch == "x86_32" || arch == "x86_64" {
                    let bits = if arch == "x86_32" { 32 } else { 64 };
                    Ok(crate::re_disasm::disasm_x86_iced(
                        &bytes, bits, base, max_insns,
                    ))
                } else {
                    crate::re_disasm::disasm_capstone(&bytes, &arch, base, max_insns)
                };
                match res {
                    Ok(rep) => {
                        json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&rep).unwrap_or_default() }] })
                    }
                    Err(e) => {
                        json!({ "content": [{ "type": "text", "text": json!({"ok": false, "error": e}).to_string() }], "isError": true })
                    }
                }
            }
        }
        "job_queue" => {
            let db = std::path::Path::new(&crate::cockpit_server::state_dir())
                .join("megadaemon_jobs.db");
            match crate::job_queue::JobQueue::open(&db) {
                Ok(q) => {
                    let action = {
                        let a = s("action");
                        if a.is_empty() {
                            "list".to_string()
                        } else {
                            a
                        }
                    };
                    let out: Result<Value, String> = match action.as_str() {
                        "enqueue" => {
                            let kind = s("kind");
                            let payload = args.get("payload").cloned().unwrap_or_else(|| json!({}));
                            let key = {
                                let k = s("idempotency_key");
                                if k.is_empty() {
                                    None
                                } else {
                                    Some(k)
                                }
                            };
                            q.enqueue(&kind, &payload, key.as_deref(), 3)
                                .map(|r| serde_json::to_value(r).unwrap_or(Value::Null))
                        }
                        "claim" => q
                            .claim_next(60)
                            .map(|r| serde_json::to_value(r).unwrap_or(Value::Null)),
                        "complete" => {
                            let id = args.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
                            let res_v = args.get("payload").cloned().unwrap_or_else(|| json!({}));
                            q.complete(id, &res_v)
                                .map(|_| json!({"ok": true, "id": id}))
                        }
                        "fail" => {
                            let id = args.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
                            let err = s("error");
                            q.fail_or_retry(id, &err)
                                .map(|st| json!({"ok": true, "id": id, "status": st}))
                        }
                        "cancel" => {
                            let id = args.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
                            q.cancel(id).map(|c| json!({"ok": true, "canceled": c}))
                        }
                        _ => {
                            let limit =
                                args.get("limit").and_then(|v| v.as_u64()).unwrap_or(50) as usize;
                            q.list(limit)
                                .map(|v| serde_json::to_value(v).unwrap_or(Value::Null))
                        }
                    };
                    match out {
                        Ok(v) => {
                            json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default() }] })
                        }
                        Err(e) => {
                            json!({ "content": [{ "type": "text", "text": json!({"ok": false, "error": e}).to_string() }], "isError": true })
                        }
                    }
                }
                Err(e) => {
                    json!({ "content": [{ "type": "text", "text": json!({"ok": false, "error": e}).to_string() }], "isError": true })
                }
            }
        }
        "rhai_eval" => {
            let script = s("script");
            let max_ops = args
                .get("max_ops")
                .and_then(|v| v.as_u64())
                .unwrap_or(50_000);
            let rep = crate::script_sandbox::eval_sandboxed(&script, max_ops);
            json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&rep).unwrap_or_default() }] })
        }
        "term_snapshot" => {
            let raw = s("raw");
            let rows = args.get("rows").and_then(|v| v.as_u64()).unwrap_or(24) as u16;
            let cols = args.get("cols").and_then(|v| v.as_u64()).unwrap_or(80) as u16;
            let snap = crate::term_state::render_vt100_snapshot(raw.as_bytes(), rows, cols);
            json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&snap).unwrap_or_default() }] })
        }
        "tool_audit" => {
            let db = std::path::Path::new(&crate::cockpit_server::state_dir())
                .join("megadaemon_audit.db");
            let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(30) as usize;
            match crate::tool_policy::AuditJournal::open(&db).and_then(|j| j.recent(limit)) {
                Ok(rows) => {
                    json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&rows).unwrap_or_default() }] })
                }
                Err(e) => {
                    json!({ "content": [{ "type": "text", "text": json!({"ok": false, "error": e}).to_string() }], "isError": true })
                }
            }
        }
        "plugin_data" => {
            // PLUGIN_DATA by identity (pattern 9): persistence that survives
            // to updates + globs without path-traversal.
            let base = crate::plugin_data::raiz();
            let action = {
                let a = s("action");
                if a.is_empty() {
                    "listar".to_string()
                } else {
                    a
                }
            };
            let identidad = s("identidad");
            let nombre = s("nombre");
            let contenido = s("contenido");
            let glob = s("glob");
            let res: Result<Value, String> = match action.as_str() {
                "validar_glob" => (|| -> Result<Value, String> {
                    crate::plugin_data::validar_glob(&glob)?;
                    Ok(json!({ "ok": true, "glob": glob }))
                })(),
                "validar_identidad" => (|| -> Result<Value, String> {
                    crate::plugin_data::validar_identidad(&identidad)?;
                    Ok(json!({ "ok": true, "identidad": identidad }))
                })(),
                "listar" | "ls" => (|| -> Result<Value, String> {
                    let es = crate::plugin_data::listar(&base, &identidad)?;
                    let items: Vec<Value> = es
                        .iter()
                        .map(|e| {
                            json!({ "nombre": e.nombre, "bytes": e.bytes, "modificado_s": e.modificado_s })
                        })
                        .collect();
                    Ok(json!({ "identidad": identidad, "entradas": items }))
                })(),
                "plugins" => (|| -> Result<Value, String> {
                    let ids = crate::plugin_data::listar_plugins(&base)?;
                    Ok(json!({ "plugins": ids }))
                })(),
                "escribir" | "write" => (|| -> Result<Value, String> {
                    if identidad.is_empty() {
                        return Err("missing 'identidad'".to_string());
                    }
                    if nombre.is_empty() {
                        return Err("missing 'nombre'".to_string());
                    }
                    let ruta = crate::plugin_data::escribir(
                        &base,
                        &identidad,
                        &nombre,
                        contenido.as_bytes(),
                    )?;
                    Ok(json!({ "ok": true, "ruta": ruta.display().to_string() }))
                })(),
                "leer" | "read" => (|| -> Result<Value, String> {
                    if identidad.is_empty() {
                        return Err("missing 'identidad'".to_string());
                    }
                    if nombre.is_empty() {
                        return Err("missing 'nombre'".to_string());
                    }
                    let txt = crate::plugin_data::leer(&base, &identidad, &nombre)?;
                    Ok(json!({ "ok": true, "contenido": txt }))
                })(),
                "purgar" | "purge" => (|| -> Result<Value, String> {
                    if identidad.is_empty() {
                        return Err("missing 'identidad'".to_string());
                    }
                    let bytes = crate::plugin_data::purgar(&base, &identidad)?;
                    Ok(json!({ "ok": true, "bytes_borrados": bytes }))
                })(),
                otro => Err(format!("accion_desconocida: {}", otro)),
            };
            match res {
                Ok(v) => {
                    json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default() }] })
                }
                Err(e) => {
                    json!({ "content": [{ "type": "text", "text": json!({"ok": false, "error": e}).to_string() }], "isError": true })
                }
            }
        }
        "cache_keepalive" => {
            // Prompt cache keepalive (pattern 2): which entries form the
            // cacheable prefix and whether the cache is still alive.
            let action = {
                let a = s("action");
                if a.is_empty() {
                    "prefijo".to_string()
                } else {
                    a
                }
            };
            let spec = s("entradas");
            let ahora_s = args.get("ahora_s").and_then(|v| v.as_u64()).unwrap_or(0);
            let res: Result<Value, String> = match action.as_str() {
                "prefijo" => (|| -> Result<Value, String> {
                    let es = crate::cache_keepalive::leer_entradas(&spec)?;
                    let p = crate::cache_keepalive::Prefijo::calcular(&es);
                    Ok(json!({
                        "chars": p.chars,
                        "cortado_por_volatil": p.cortado_por_volatil,
                        "entradas": p.entradas.len(),
                        "firma": crate::cache_keepalive::firma(&p.entradas),
                    }))
                })(),
                "evaluar" => (|| -> Result<Value, String> {
                    let es = crate::cache_keepalive::leer_entradas(&spec)?;
                    let pol = crate::cache_keepalive::Politica::default();
                    let plan = crate::cache_keepalive::evaluar(None, &es, ahora_s, &pol);
                    Ok(json!({
                        "decision": format!("{:?}", plan.decision),
                        "motivo": plan.motivo,
                        "chars_completos": plan.chars_completos,
                        "chars_cacheados": plan.chars_cacheados,
                        "ahorro_chars": plan.ahorro_chars,
                    }))
                })(),
                "politica" => (|| -> Result<Value, String> {
                    let p = crate::cache_keepalive::Politica::default();
                    Ok(json!({
                        "ttl_s": p.ttl_s,
                        "minimo_chars": p.minimo_chars,
                        "presupuesto_chars": p.presupuesto_chars,
                    }))
                })(),
                otro => Err(format!("accion_desconocida: {}", otro)),
            };
            match res {
                Ok(v) => {
                    json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default() }] })
                }
                Err(e) => {
                    json!({ "content": [{ "type": "text", "text": json!({"ok": false, "error": e}).to_string() }], "isError": true })
                }
            }
        }
        "compaction_epoch" => {
            // Compaction by epoch, without erasing (pattern 4).
            let action = {
                let a = s("action");
                if a.is_empty() {
                    "epochs".to_string()
                } else {
                    a
                }
            };
            let session_id = s("session_id");
            let resumen = s("resumen");
            let epoch = args.get("epoch").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let res: Result<Value, String> = (|| -> Result<Value, String> {
                let sid = if session_id.is_empty() {
                    "sesion".to_string()
                } else {
                    session_id.clone()
                };
                let mut h = crate::compaction_epoch::Historial::nuevo(sid);
                if let Some(ms) = args.get("mensajes").and_then(|v| v.as_array()) {
                    for m in ms {
                        let rol = m.get("rol").and_then(|v| v.as_str()).unwrap_or("user");
                        let cont = m.get("contenido").and_then(|v| v.as_str()).unwrap_or("");
                        h.anadir(rol, cont);
                    }
                }
                // Si hay resumen y presupuesto, se compacta (o se compacta
                // always if there is no budget: 0 = unlimited).
                // Patrón 5(b) (MEASURED 2026-11-28): el umbral de
                // compaction is BY MODEL and comes from the CATALOG, not from
                // a constant hardcoded into the caller.  If he
                // caller does not pass quote and says the model is used
                // yours; if not, 0 = no limit (it is always compacted).
                let modelo = args.get("modelo").and_then(|v| v.as_str()).unwrap_or("");
                let presupuesto = match args.get("presupuesto_chars").and_then(|v| v.as_u64()) {
                    Some(v) => v as usize,
                    None if !modelo.trim().is_empty() => {
                        crate::model_catalog::umbral_compactacion(modelo)
                    }
                    None => 0,
                };
                let compactado = if resumen.is_empty() {
                    None
                } else {
                    Some(h.compactar(resumen.clone(), presupuesto))
                };
                match action.as_str() {
                    "epochs" => Ok(json!({
                        "session_id": h.session_id,
                        "current_epoch": h.current_epoch,
                        "presupuesto_chars": presupuesto,
                        "umbral_del_modelo": if modelo.trim().is_empty() {
                            Value::Null
                        } else {
                            json!(crate::model_catalog::umbral_compactacion(modelo))
                        },
                        "epochs": h.epochs(),
                        "compactado": compactado.map(|c| json!({
                            "epoch_nueva": c.epoch_nueva,
                            "epoch_sellada": c.epoch_sellada,
                            "mensajes_sellados": c.mensajes_sellados,
                            "chars_ahorrados": c.chars_ahorrados,
                        })),
                        "ddl": crate::compaction_epoch::DDL_MEDIDO,
                    })),
                    "vista" => Ok(json!({
                        "current_epoch": h.current_epoch,
                        "vista_viva": h.vista_viva().len(),
                        "chars_vivos": h.chars_vivos(),
                        "historial_completo": h.mensajes.len(),
                        "chars_totales": h.chars_totales(),
                    })),
                    "revertir" => (|| -> Result<Value, String> {
                        h.revertir_a(epoch)?;
                        Ok(json!({
                            "ok": true,
                            "current_epoch": h.current_epoch,
                            "historial_completo": h.mensajes.len(),
                        }))
                    })(),
                    otro => Err(format!("accion_desconocida: {}", otro)),
                }
            })();
            match res {
                Ok(v) => {
                    json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default() }] })
                }
                Err(e) => {
                    json!({ "content": [{ "type": "text", "text": json!({"ok": false, "error": e}).to_string() }], "isError": true })
                }
            }
        }
        "acp_transport" => {
            // Transporte JSON-RPC 2.0 de ACP (patrón de protocol.rs).
            let action = {
                let a = s("action");
                if a.is_empty() {
                    "parsear".to_string()
                } else {
                    a
                }
            };
            let linea = s("linea");
            let metodo = s("metodo");
            let res: Result<Value, String> = match action.as_str() {
                "parsear" => (|| -> Result<Value, String> {
                    match crate::protocol_acp::transport::parsear(&linea) {
                        Ok(e) => {
                            let tipo = match e {
                                crate::protocol_acp::transport::Entrada::Solicitud(_) => {
                                    "solicitud"
                                }
                                crate::protocol_acp::transport::Entrada::Notificacion(_) => {
                                    "notificacion"
                                }
                                crate::protocol_acp::transport::Entrada::Respuesta(_) => {
                                    "respuesta"
                                }
                            };
                            Ok(json!({
                                "ok": true,
                                "tipo": tipo,
                                "metodo": e.metodo(),
                                "id": e.id(),
                                "es_error": e.es_error(),
                            }))
                        }
                        Err(err) => Ok(json!({
                            "ok": false,
                            "error": { "code": err.code, "message": err.message },
                        })),
                    }
                })(),
                "enmarcar" => (|| -> Result<Value, String> {
                    if metodo.is_empty() {
                        return Err("missing method".to_string());
                    }
                    let m = crate::protocol_acp::transport::solicitud(json!(1), &metodo, None);
                    Ok(json!({
                        "ok": true,
                        "linea": crate::protocol_acp::transport::enmarcar(&m).trim_end().to_string(),
                    }))
                })(),
                otro => Err(format!("accion_desconocida: {}", otro)),
            };
            match res {
                Ok(v) => {
                    json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default() }] })
                }
                Err(e) => {
                    json!({ "content": [{ "type": "text", "text": json!({"ok": false, "error": e}).to_string() }], "isError": true })
                }
            }
        }
        "acp_sesion" => {
            // Ciclo de vida de sesión ACP.
            let action = {
                let a = s("action");
                if a.is_empty() {
                    "listar".to_string()
                } else {
                    a
                }
            };
            let session_id = s("session_id");
            let cwd = s("cwd");
            let res: Result<Value, String> = (|| -> Result<Value, String> {
                // MEASURED: el registro es GLOBAL del proceso: `cancelar`,
                // `reanudar` y `fork` son llamadas sueltas y tienen que ver
                // the session that was created before.
                crate::protocol_acp::sesion::con_global(|r| {
                    // MEASURED (2026-11-28): the session was created BEFORE
                    // mirar la accion => CADA llamada (incluso "listar")
                    // It left a garbage session in the registry.  now alone
                    // se crea en la accion "nueva".
                    match action.as_str() {
                        "nueva" => {
                            let base = r.nueva(if cwd.is_empty() { "/tmp" } else { &cwd }, None);
                            Ok(json!({ "ok": true, "sesion": base.resumen() }))
                        }
                        "listar" => Ok(json!({ "ok": true, "sesiones": r.listar() })),
                        "cancelar" => {
                            let e = r.cancelar(&session_id)?;
                            Ok(json!({ "ok": true, "estado": e.nombre() }))
                        }
                        "reanudar" => {
                            let e = r.reanudar(&session_id)?;
                            Ok(json!({ "ok": true, "estado": e.nombre() }))
                        }
                        "fork" => {
                            let h = r.fork(&session_id, None)?;
                            Ok(json!({ "ok": true, "sesion": h.resumen() }))
                        }
                        "bosque" => Ok(json!({ "ok": true, "bosque": r.bosque() })),
                        // MEASURED (2026-11-28, docs/DECISION_ACP.md §3.2): el
                        // dispatch de `session/update` no estaba cableado.
                        // Here it is: the canonical notification is built,
                        // goes into the HISTORY of the session (which
                        // devuelve `session/load`) y se devuelve la línea
                        // NDJSON ready for cable.
                        "update" => {
                            let texto = s("texto");
                            let tipo = s("tipo");
                            let u = match tipo.as_str() {
                                "usuario" => crate::protocol_acp::updates::texto_usuario(&texto),
                                "pensamiento" => crate::protocol_acp::updates::pensamiento(&texto),
                                _ => crate::protocol_acp::updates::texto_agente(&texto),
                            };
                            let v = crate::protocol_acp::updates::params(&session_id, &u);
                            r.registrar_update(&session_id, &v)?;
                            Ok(json!({
                                "ok": true,
                                "notificacion": crate::protocol_acp::updates::enmarcar(&session_id, &u),
                                "update": v,
                            }))
                        }
                        "historial" => Ok(json!({
                            "ok": true,
                            "session_id": session_id,
                            "historial": r.historial(&session_id),
                        })),
                        otro => Err(format!("accion_desconocida: {}", otro)),
                    }
                })
            })();
            match res {
                Ok(v) => {
                    json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default() }] })
                }
                Err(e) => {
                    json!({ "content": [{ "type": "text", "text": json!({"ok": false, "error": e}).to_string() }], "isError": true })
                }
            }
        }
        "acp_permisos" => {
            // mdaemon/policy/evaluate y mdaemon/sandbox/describe.
            let action = {
                let a = s("action");
                if a.is_empty() {
                    "describir".to_string()
                } else {
                    a
                }
            };
            let tool = s("tool");
            let caller = s("caller");
            let workspace_root = s("workspace_root");
            let res: Result<Value, String> = match action.as_str() {
                "evaluar" => (|| -> Result<Value, String> {
                    if tool.is_empty() {
                        return Err("missing 'tool'".to_string());
                    }
                    let args = args.get("args").cloned().unwrap_or_else(|| json!({}));
                    let root = if workspace_root.is_empty() {
                        std::path::PathBuf::from("/tmp")
                    } else {
                        std::path::PathBuf::from(&workspace_root)
                    };
                    let ctx = crate::tool_policy::ToolContext::for_agent(
                        root,
                        if caller.is_empty() {
                            "acp-mcp".to_string()
                        } else {
                            caller.clone()
                        },
                        false,
                    );
                    let v = crate::protocol_acp::permisos::evaluar(&ctx, &tool, &args, None);
                    Ok(json!({ "ok": true, "veredicto": v.a_json() }))
                })(),
                "describir" => Ok(json!({
                    "ok": true,
                    "sandbox": crate::protocol_acp::permisos::describir_sandbox(),
                })),
                otro => Err(format!("accion_desconocida: {}", otro)),
            };
            match res {
                Ok(v) => {
                    json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default() }] })
                }
                Err(e) => {
                    json!({ "content": [{ "type": "text", "text": json!({"ok": false, "error": e}).to_string() }], "isError": true })
                }
            }
        }
        "drive_tubo" => {
            // THE TUBE (native in Rust): Drive as external storage.
            let st = crate::cockpit_server::state_dir();
            let action = {
                let a = s("action");
                if a.is_empty() {
                    "listar".to_string()
                } else {
                    a
                }
            };
            let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(200) as usize;
            let carpeta = s("carpeta");
            let folder_id = s("folder_id");
            let nombre = s("nombre");
            let ruta = s("path");
            let file_id = s("file_id");
            let borrar = args
                .get("borrar_local")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            // MEASURED 2026-11-27: los brazos del `match` devolvian `Value`
            // (no `Result`), asi que el `?` no aplicaba => E0277.  Ahora cada
            // brazo es una closure que SI devuelve `Result<Value, String>`.
            let cid_de = || -> Result<String, String> {
                crate::drive_tube::resolver_carpeta(
                    if carpeta.is_empty() {
                        crate::drive_tube::CARPETA_POR_DEFECTO
                    } else {
                        &carpeta
                    },
                    if folder_id.is_empty() {
                        None
                    } else {
                        Some(&folder_id)
                    },
                    Some(&st),
                )
            };
            let res: Result<Value, String> = match action.as_str() {
                "listar" | "ls" => (|| -> Result<Value, String> {
                    let cid = cid_de()?;
                    crate::drive_tube::listar(&cid, limit, Some(&st))
                })(),
                "inventario" | "inv" => (|| -> Result<Value, String> {
                    let cid = cid_de()?;
                    crate::drive_tube::inventario(&cid, limit, Some(&st))
                })(),
                "subir" | "upload" => (|| -> Result<Value, String> {
                    if ruta.is_empty() {
                        return Err("missing 'path' (the local path to upload)".to_string());
                    }
                    let cid = cid_de()?;
                    crate::drive_tube::subir(
                        &ruta,
                        if nombre.is_empty() {
                            None
                        } else {
                            Some(&nombre)
                        },
                        &cid,
                        Some(&st),
                    )
                })(),
                "bajar" | "download" => {
                    if file_id.is_empty() {
                        Err("missing 'file_id'".to_string())
                    } else if ruta.is_empty() {
                        Err("missing 'path' (the local destination)".to_string())
                    } else {
                        crate::drive_tube::bajar(&file_id, &ruta, Some(&st))
                    }
                }
                "tubo" => {
                    if ruta.is_empty() {
                        Err("missing 'path' (the local path)".to_string())
                    } else {
                        crate::drive_tube::tubo(
                            &ruta,
                            if nombre.is_empty() {
                                None
                            } else {
                                Some(&nombre)
                            },
                            if carpeta.is_empty() {
                                None
                            } else {
                                Some(&carpeta)
                            },
                            if folder_id.is_empty() {
                                None
                            } else {
                                Some(&folder_id)
                            },
                            borrar,
                            Some(&st),
                        )
                    }
                }
                _ => Err(format!("unknown action '{}'", action)),
            };
            match res {
                Ok(v) => {
                    json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default() }] })
                }
                Err(e) => {
                    json!({ "content": [{ "type": "text", "text": json!({"ok": false, "error": e}).to_string() }], "isError": true })
                }
            }
        }
        "drive_vfs" => {
            let st = crate::cockpit_server::state_dir();
            let action = {
                let a = s("action");
                if a.is_empty() {
                    "ls".to_string()
                } else {
                    a
                }
            };
            let vpath = {
                let p = s("path");
                if p.is_empty() {
                    "drive:/".to_string()
                } else {
                    p
                }
            };
            let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(100) as usize;
            let res: Result<Value, String> = match action.as_str() {
                "ls" => crate::drive_vfs::ls(&vpath, Some(&st), limit)
                    .map(|v| serde_json::to_value(v).unwrap_or(Value::Null)),
                "stat" => crate::drive_vfs::stat_path(&vpath, Some(&st))
                    .map(|v| serde_json::to_value(v).unwrap_or(Value::Null)),
                "find" => crate::drive_vfs::find_by_name(&s("query"), Some(&st), limit)
                    .map(|v| serde_json::to_value(v).unwrap_or(Value::Null)),
                "mkdir" => crate::drive_vfs::mkdir_p(&vpath, Some(&st))
                    .map(|id| json!({"ok": true, "folder_id": id})),
                "read" => {
                    let max_b = args
                        .get("max_bytes")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(65536) as usize;
                    crate::drive_vfs::read_file_bytes(&vpath, max_b, Some(&st))
                        .map(|b| json!({"ok": true, "bytes": b.len(), "text": String::from_utf8_lossy(&b)}))
                }
                "write" => {
                    let lp = s("local_path");
                    let rn = s("remote_name");
                    crate::drive_vfs::write_local_file(
                        std::path::Path::new(&lp),
                        &vpath,
                        &rn,
                        Some(&st),
                    )
                }
                "move" => {
                    // The REAL engine of the Drive organization (previously
                    // toward a loose script in Python: two implementations
                    // para lo mismo y, medido, el PATCH sin `Content-Type`
                    // returned 200 WITHOUT moving anything).
                    //   path = elemento (ruta VFS o id);  to = carpeta destino.
                    let destino = s("to");
                    if destino.is_empty() {
                        Err("missing 'to' (the target folder)".to_string())
                    } else {
                        // MEASURED (2026-11-23): `?` sobre un Result NO vale
                        // aqui (el dispatch devuelve Option) => E0277.  Se
                        // encapsulates in a closure that DOES return Result.
                        (|| -> Result<Value, String> {
                            let (file_id, from_id) = if vpath.starts_with("drive:") {
                                let e = crate::drive_vfs::stat_path(&vpath, Some(&st))?;
                                let p = crate::drive_vfs::parent_de(&e.id, Some(&st))?;
                                (e.id, p)
                            } else {
                                let p = crate::drive_vfs::parent_de(&vpath, Some(&st))?;
                                (vpath.clone(), p)
                            };
                            let dest_id = crate::drive_vfs::stat_path(&destino, Some(&st))?.id;
                            crate::drive_vfs::move_item(&file_id, &from_id, &dest_id, Some(&st))?;
                            Ok(json!({"ok": true, "file_id": file_id, "de": from_id, "a": dest_id}))
                        })()
                    }
                }
                other => Err(format!("unknown drive_vfs action '{}'", other)),
            };
            match res {
                Ok(v) => {
                    json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default() }] })
                }
                Err(e) => {
                    json!({ "content": [{ "type": "text", "text": json!({"ok": false, "error": e}).to_string() }], "isError": true })
                }
            }
        }
        "retro_apk_tools" => {
            let action = {
                let a = s("action");
                if a.is_empty() {
                    "axml".to_string()
                } else {
                    a
                }
            };
            let path = s("path");
            match std::fs::read(&path) {
                Ok(bytes) => {
                    let out: Result<Value, String> = match action.as_str() {
                        "axml" => crate::axml_parser::parse_axml(&bytes)
                            .map(|r| serde_json::to_value(r).unwrap_or(Value::Null)),
                        "font_1bpp" => {
                            let max_c = args.get("max_chars").and_then(|v| v.as_u64()).unwrap_or(64)
                                as usize;
                            Ok(crate::retro_gfx::extract_1bpp_glyphs(&bytes, max_c))
                        }
                        "saturn_palette" => {
                            let be = s("endian") != "le";
                            Ok(crate::retro_gfx::inspect_saturn_palette(&bytes, be))
                        }
                        "scummvm_save" => Ok(crate::scummvm_save::parse_scummvm_savegame(&bytes)),
                        "dex_origins" => Ok(crate::dex_origins::scan_dex_origins(&bytes)),
                        other => Err(format!("unknown retro_apk_tools action '{}'", other)),
                    };
                    match out {
                        Ok(v) => {
                            json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default() }] })
                        }
                        Err(e) => {
                            json!({ "content": [{ "type": "text", "text": json!({"ok": false, "error": e}).to_string() }], "isError": true })
                        }
                    }
                }
                Err(e) => {
                    json!({ "content": [{ "type": "text", "text": json!({"ok": false, "error": e.to_string()}).to_string() }], "isError": true })
                }
            }
        }
        "clipboard" => {
            let dir = crate::cockpit_server::state_dir();
            let accion = {
                let a = s("action");
                if a.is_empty() {
                    "list".to_string()
                } else {
                    a
                }
            };
            let cuerpo = json!({
                "action": accion,
                "text": s("text"),
                "query": s("query"),
                "id": s("id"),
                "origin": s("origin"),
                "limit": n("limit"),
            });
            let r = crate::clipboard::handle_action(&accion, &cuerpo, &dir);
            let txt = serde_json::to_string_pretty(&r).unwrap_or_default();
            json!({ "content": [{ "type": "text", "text": txt }] })
        }
        "capabilities" => match s("action").as_str() {
            "manifest" => crate::capability::manifest(),
            "summary" => crate::capability::summary_by_kind(),
            _ => crate::capability::verify_cached(),
        },
        "task_queue" => match s("action").as_str() {
            "submit" => {
                let kind = s("kind");
                if kind.is_empty() {
                    json!({ "ok": false, "error": "missing_kind" })
                } else if !crate::agent_core::is_known_kind(&kind) {
                    json!({ "ok": false, "error": "unknown_kind", "hint": kind })
                } else {
                    let payload = args.get("payload").cloned().unwrap_or(json!({}));
                    let id = crate::task_scheduler::submit(
                        &kind,
                        payload,
                        n("priority") as u8,
                        vec![],
                        crate::task_scheduler::Resources::default(),
                    );
                    json!({ "ok": true, "id": id, "kind": kind })
                }
            }
            "run" => {
                let max = if n("max") == 0 { 5 } else { n("max") as usize };
                json!({ "ok": true, "executed": crate::task_scheduler::run_due(max) })
            }
            "stats" => crate::task_scheduler::stats(),
            "cancel" => json!({ "ok": crate::task_scheduler::cancel(&s("task_id")) }),
            "retry" => json!({ "ok": crate::task_scheduler::retry(&s("task_id")) }),
            "export" => crate::task_scheduler::export_tasks(&s("node")),
            "journal" => crate::task_scheduler::journal_json(if n("limit") == 0 {
                50
            } else {
                n("limit") as usize
            }),
            _ => crate::task_scheduler::list_json(),
        },
        "alerts" => match s("action").as_str() {
            "check" => crate::alerts::check_rules(),
            "ack" => json!({ "ok": crate::alerts::acknowledge(&s("id")) }),
            "status" => crate::alerts::status(),
            "prune" => json!({ "ok": true, "removed": crate::alerts::prune() }),
            // MEASURED (2026-12-03): el canal de entrega solo se podia
            // configurar con una env del servicio => la UI decia
            // "Configured no" y no habia forma de arreglarlo desde ahi.
            "channel" => match crate::alerts::set_channel(&s("url")) {
                Ok(v) => json!({ "ok": true, "channel": v }),
                Err(e) => json!({ "ok": false, "error": e }),
            },
            "channel_clear" => match crate::alerts::clear_channel() {
                Ok(v) => json!({ "ok": true, "channel": v }),
                Err(e) => json!({ "ok": false, "error": e }),
            },
            "channel_test" => crate::alerts::test_channel(),
            _ => {
                let sev = s("severity");
                let min = if sev.is_empty() {
                    None
                } else {
                    Some(crate::alerts::Severity::parse(&sev))
                };
                crate::alerts::list(
                    min,
                    b("include_ack"),
                    if n("limit") == 0 {
                        50
                    } else {
                        n("limit") as usize
                    },
                )
            }
        },
        "agent" => match s("action").as_str() {
            "plan" => {
                // MEASURED (2026-12-03): the model chosen by the boss
                // reached the UI but NOT the planner (the goal went without
                // model and the planner always used the local engine).
                let modelo = s("model");
                let p = crate::agent_core::plan_with_model(
                    &s("goal"),
                    b("prefer_llm"),
                    Some(modelo.as_str()),
                );
                json!({
                    "ok": true, "source": p.source, "notes": p.notes,
                    "summary": p.summary,
                    "steps": p.steps.iter().map(|s| json!({
                        "title": s.title, "why": s.why, "acceptance": s.acceptance,
                        "risk": s.risk, "kind": s.kind
                    })).collect::<Vec<Value>>(),
                    "model": crate::agent_core::modelo_elegido(Some(modelo.as_str())),
                    "tasks": p.tasks.iter().map(|t| json!({
                        "kind": t.kind, "payload": t.payload, "priority": t.priority
                    })).collect::<Vec<Value>>()
                })
            }
            "run" => {
                let modelo = s("model");
                crate::agent_core::run_with_model(
                    &s("goal"),
                    b("prefer_llm"),
                    if n("max_tasks") == 0 {
                        5
                    } else {
                        n("max_tasks") as usize
                    },
                    Some(modelo.as_str()),
                )
            }
            _ => crate::agent_core::status(),
        },
        // MEASURED (2026-12-04, the boss): the tasks that the owner ASSIGNS
        // to the daemon.  The daemon plans them (a free provider of the
        // rotation), runs them with the agent loop and answers.
        "task_submit" => crate::assigned_task_daemon::submit_task(args),
        "task_status" => crate::assigned_task_daemon::task_status(&s("id")),
        "task_result" => crate::assigned_task_daemon::task_result(&s("id")),
        "task_plan" => crate::assigned_task_daemon::plan_task(args),
        "apk_inventory" => match s("action").as_str() {
            "analyze" => crate::apk_inventory::analyze_apk(&s("path")),
            "dump" => crate::apk_inventory::dump_all(&s("dest_dir")),
            "drift" => crate::apk_inventory::drift(args.get("known").unwrap_or(&Value::Null)),
            _ => crate::apk_inventory::inventory(if n("limit") == 0 {
                50
            } else {
                n("limit") as usize
            }),
        },
        // v16: RE masivo por app (worklist + analisis por unidad + digest).
        // Modulo propio: `mass_re.rs`.
        // MEASURED (2026-11-27, CI 46073417966): este brazo devolvía
        // `Option<Value>` mientras que TODOS los demás devuelven `Value`
        // ⇒ E0308 "match arms have incompatible types".  El `Some` sobra:
        // el `match` entero se envuelve en `Some(r)` al final.
        "re_masivo" => crate::mass_re::dispatch(args),
        // v14: DEX decompiler.  The Android external agent uses it to
        // analizar APKs crudas sin invertir en Ghidra-DEX ni en smali.
        "dex_decompile" => match s("action").as_str() {
            "strings" => {
                let dex = match crate::dex_decompile::load_dex(&s("path")) {
                    Ok(d) => d,
                    Err(e) => return Some(json!({ "ok": false, "error": e })),
                };
                let v = crate::dex_decompile::dex_strings(&dex);
                json!({
                    "ok": true,
                    "count": v.len(),
                    "strings": v,
                })
            }
            "obfuscation" => {
                let dex = match crate::dex_decompile::load_dex(&s("path")) {
                    Ok(d) => d,
                    Err(e) => return Some(json!({ "ok": false, "error": e })),
                };
                serde_json::to_value(crate::dex_decompile::analyze_obfuscation(&dex))
                    .unwrap_or_else(|e| json!({ "ok": false, "error": e.to_string() }))
            }
            "decompile" => {
                let dex = match crate::dex_decompile::load_dex(&s("path")) {
                    Ok(d) => d,
                    Err(e) => return Some(json!({ "ok": false, "error": e })),
                };
                let java = crate::dex_decompile::decompile_all(&dex);
                json!({
                    "ok": true,
                    "chars": java.len(),
                    "java": java,
                })
            }
            _ => json!({
                "ok": false,
                "error": "unknown_action",
                "hint": "actions: decompile | strings | obfuscation",
                "path": "ABSOLUTE path of a .dex or of an APK (classes*.dex are extracted)",
            }),
        },
        // v14: intel de apps (rutas de datos, endpoints, plan de export/import)
        // y auditoría de ocultación de root.
        "app_intel" => match s("action").as_str() {
            "profiles" => json!({
                "ok": true,
                "profiles": crate::app_intel::known_profiles(),
            }),
            "profile" => match crate::app_intel::profile_by_id(&s("id")) {
                Some(p) => json!({ "ok": true, "profile": p }),
                None => json!({ "ok": false, "error": "unknown_profile", "id": s("id") }),
            },
            "scan" => {
                let scan = crate::app_intel::scan_local_storage(&s("root"));
                json!({
                    "ok": true,
                    "files": scan.files,
                    "summary": scan.summary,
                })
            }
            "exchange" => {
                let Some(p) = crate::app_intel::profile_by_id(&s("id")) else {
                    return Some(json!({ "ok": false, "error": "unknown_profile", "id": s("id") }));
                };
                let plan = crate::app_intel::data_exchange_plan(&p, &s("root"));
                json!({
                    "ok": true,
                    "items": plan.items,
                    "total_bytes": plan.total_bytes,
                    "warnings": plan.warnings,
                })
            }
            "notes" => json!({
                "ok": true,
                "notes": crate::app_intel::interop_notes(&s("id")),
            }),
            _ => json!({
                "ok": false,
                "error": "unknown_action",
                "hint": "actions: profiles | profile | scan | exchange | notes",
            }),
        },
        "root_detectors" => {
            let limit = n("limit").max(1) as usize;
            let scope = s("scope");
            let third = scope != "all";
            crate::root_intel::detectors(limit, third)
        }
        "root_consumers" => crate::root_intel::consumers(),
        "root_hide" => match s("action").as_str() {
            "audit" => {
                let pkgs = sa("packages");
                // MEASURED: el entorno se sondea en el dispositivo real, no se
                // simula. Antes usaba DeviceEnv::clean() y devolvia
                // "clean (simulated)" with a false score of 100.
                let env = crate::root_intel::probe_env(&pkgs);
                let audits = crate::root_hide::audit_all(&pkgs, &env);
                json!({
                    "ok": true,
                    "audits": audits,
                    "env": "measured on the device",
                    "ficheros_presentes": env.files_present,
                    "props": env.props,
                    "magisk_version": env.magisk_version,
                    "zygisk": env.zygisk,
                    "denylist_apps": env.denylist_apps,
                    "shamiko": env.shamiko,
                    "trickystore": env.trickystore,
                    "play_integrity_fix": env.play_integrity_fix,
                    "hide_my_applist": env.hide_my_applist,
                    "zygisk_next": env.zygisk_next,
                    "procesos_detectados": env.processes.len(),
                })
            }
            "plan" => {
                let pkgs = sa("packages");
                let env = crate::root_intel::probe_env(&pkgs);
                let audits = crate::root_hide::audit_all(&pkgs, &env);
                let remeds: Vec<crate::root_hide::Remediation> = audits
                    .iter()
                    .flat_map(crate::root_hide::plan_remediation)
                    .collect();
                json!({ "ok": true, "remediations": remeds })
            }
            "magisk_layout" => json!({
                "ok": true,
                "files": crate::root_hide::magisk_module_layout(),
            }),
            _ => json!({
                "ok": false,
                "error": "unknown_action",
                "hint": "actions: audit | plan | magisk_layout",
            }),
        },
        "repo_updates" => match s("action").as_str() {
            "repos" => crate::repo_updates::repos(),
            "status" => crate::repo_updates::status(),
            "plan" => crate::repo_updates::plan(None),
            "watch" => crate::repo_updates::watch_once(),
            "download" => {
                crate::repo_updates::download(&s("package"), &s("repo_id"), &s("dest_dir"))
            }
            "install" => {
                if !b("confirm") {
                    json!({ "ok": false, "error": "needs_confirm", "hint": "installing an app requires confirm=true" })
                } else {
                    crate::repo_updates::apply(&s("package"), &s("apk_path"), true)
                }
            }
            _ => crate::repo_updates::status(),
        },
        "profile" => match s("action").as_str() {
            "briefing" => crate::profile_analysis::briefing(b("markdown")),
            "drift" => crate::profile_analysis::topic_drift(if n("window_days") == 0 {
                30
            } else {
                n("window_days") as u32
            }),
            "digest" => crate::profile_analysis::daily_digest(if n("days") == 0 {
                14
            } else {
                n("days") as u32
            }),
            _ => crate::profile_analysis::analyze(),
        },
        "messaging" => match s("action").as_str() {
            "telegram" => crate::messaging::telegram(if n("limit") == 0 {
                500
            } else {
                n("limit") as usize
            }),
            "sms" => crate::messaging::sms(if n("limit") == 0 {
                500
            } else {
                n("limit") as usize
            }),
            "whatsapp" => crate::messaging::whatsapp(if n("limit") == 0 {
                500
            } else {
                n("limit") as usize
            }),
            "medical" => crate::messaging::medical(if n("limit") == 0 {
                200
            } else {
                n("limit") as usize
            }),
            "ingest" => crate::messaging::ingest_all(),
            "candidates" => crate::messaging::alert_candidates(),
            _ => crate::messaging::inventory(),
        },
        "bookmarks" => match s("action").as_str() {
            "export" => crate::bookmarks::export_all(&s("dest_path")),
            "passkeys" => crate::bookmarks::passkey_inventory(),
            "manager_export" => {
                crate::bookmarks::password_manager_export(&s("package"), &s("dest_path"))
            }
            _ => crate::bookmarks::inventory(),
        },
        "battery_saver" => match s("action").as_str() {
            "apply" => {
                crate::battery_saver::apply(b("confirm"), b("aggressive"), Some(sa("protected")))
            }
            "protect" => crate::battery_saver::set_protected(sa("protected")),
            "xbs" => crate::battery_saver::xbs_config(),
            _ => crate::battery_saver::status(),
        },
        "automation" => match s("action").as_str() {
            "add" => {
                let rule = args.get("rule").cloned().unwrap_or(json!({}));
                match crate::automation_runtime::automation_add(&rule) {
                    Ok(v) => v,
                    Err(e) => json!({"ok": false, "error": e}),
                }
            }
            "remove" => match crate::automation_runtime::automation_remove(&s("rule_id")) {
                Ok(v) => v,
                Err(e) => json!({"ok": false, "error": e}),
            },
            "enable" => match crate::automation_runtime::automation_toggle(&s("rule_id"), true) {
                Ok(v) => v,
                Err(e) => json!({"ok": false, "error": e}),
            },
            "disable" => match crate::automation_runtime::automation_toggle(&s("rule_id"), false) {
                Ok(v) => v,
                Err(e) => json!({"ok": false, "error": e}),
            },
            "poll" => crate::automation_runtime::automation_poll(b("dry_run")),
            "events" => {
                let evs = crate::automation_runtime::poll_events();
                json!({
                    "ok": true,
                    "events": evs.iter().map(|e| json!({
                        "kind": e.kind.as_str(), "key": e.key, "value": e.value, "ts": e.ts
                    })).collect::<Vec<_>>(),
                })
            }
            "fire" => {
                let val = args.get("value").and_then(|x| x.as_f64());
                match crate::automation_runtime::automation_fire(
                    &s("event"),
                    &s("key"),
                    val,
                    &s("text"),
                    b("dry_run"),
                ) {
                    Ok(v) => v,
                    Err(e) => json!({"ok": false, "error": e}),
                }
            }
            "journal" => crate::automation_runtime::automation_journal(if n("limit") == 0 {
                50
            } else {
                n("limit") as usize
            }),
            _ => crate::automation_runtime::automation_list(),
        },
        "cron" => match s("action").as_str() {
            "add" => {
                let job = args.get("job").cloned().unwrap_or(json!({}));
                match crate::automation_runtime::cron_add(&job) {
                    Ok(v) => v,
                    Err(e) => json!({"ok": false, "error": e}),
                }
            }
            "remove" => match crate::automation_runtime::cron_remove(&s("job_id")) {
                Ok(v) => v,
                Err(e) => json!({"ok": false, "error": e}),
            },
            "plan" => crate::automation_runtime::cron_plan(),
            "tick" => crate::automation_runtime::cron_tick(b("dry_run")),
            "resume" => crate::automation_runtime::cron_resume(),
            _ => crate::automation_runtime::cron_list(),
        },
        "energy" => match s("action").as_str() {
            "snapshot" => {
                let txt = crate::automation_runtime::probe_energy_text();
                json!({
                    "ok": true,
                    "raw": txt,
                    "snapshot": crate::energy_automation::snapshot_to_json(
                        &crate::automation_runtime::energy_snapshot(),
                    ),
                })
            }
            "profiles" => crate::automation_runtime::energy_profiles(),
            "apply" => crate::automation_runtime::energy_apply(&s("profile")),
            "set_profile" => match crate::automation_runtime::energy_set_profile(&s("profile")) {
                Ok(v) => v,
                Err(e) => json!({"ok": false, "error": e}),
            },
            _ => crate::automation_runtime::energy_status(),
        },
        "comms" => match s("action").as_str() {
            "consent" => match args.get("consent").cloned() {
                Some(c) => match crate::automation_runtime::comms_set_consent(&c) {
                    Ok(v) => v,
                    Err(e) => json!({"ok": false, "error": e}),
                },
                None => crate::automation_runtime::comms_status(),
            },
            "decide" => {
                match crate::automation_runtime::comms_decide(&s("event"), &s("peer"), &s("body")) {
                    Ok(v) => v,
                    Err(e) => json!({"ok": false, "error": e}),
                }
            }
            "handle" => {
                match crate::automation_runtime::comms_handle(&s("event"), &s("peer"), &s("body")) {
                    Ok(v) => v,
                    Err(e) => json!({"ok": false, "error": e}),
                }
            }
            "journal" => crate::automation_runtime::comms_journal(if n("limit") == 0 {
                50
            } else {
                n("limit") as usize
            }),
            _ => crate::automation_runtime::comms_status(),
        },
        "bridge" => match s("action").as_str() {
            "report" => crate::automation_runtime::bridge_report(),
            "fire" => {
                let extras: Vec<(String, String)> = args
                    .get("extras")
                    .and_then(|x| x.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|e| {
                                let p = e.as_array()?;
                                Some((
                                    p.first()?.as_str()?.to_string(),
                                    p.get(1)?.as_str()?.to_string(),
                                ))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                match crate::automation_runtime::bridge_fire(
                    &s("package"),
                    &s("action_name"),
                    &extras,
                ) {
                    Ok(v) => v,
                    Err(e) => json!({"ok": false, "error": e}),
                }
            }
            "inbox" => crate::automation_runtime::bridge_inbox(),
            _ => crate::automation_runtime::bridge_detect(),
        },
        "git_ops" => match s("action").as_str() {
            "identity" => crate::git_ops::identity(),
            "diff" => crate::git_ops::diff(if n("limit") == 0 {
                65536
            } else {
                n("limit") as usize
            }),
            "commit_push" => crate::git_ops::commit_push(
                &s("message"),
                Some(sa("paths")),
                b("confirm"),
                b("push"),
            ),
            "log" => crate::git_ops::log(if n("limit") == 0 {
                10
            } else {
                n("limit") as usize
            }),
            _ => crate::git_ops::status(),
        },
        "identity_and_web" => match s("action").as_str() {
            "scrape" => {
                let ident = s("identity");
                let ident = if ident.is_empty() {
                    "browser.mobile".to_string()
                } else {
                    ident
                };
                crate::service_identity::scrape(
                    &s("url"),
                    &ident,
                    b("respect_robots"),
                    if n("max_bytes") == 0 {
                        512 * 1024
                    } else {
                        n("max_bytes") as usize
                    },
                )
            }
            _ => crate::service_identity::list(),
        },
        "root_stealth" => match s("action").as_str() {
            "preview" => crate::root_stealth::preview(&s("scope")),
            "apply" => crate::root_stealth::apply(&s("scope"), b("confirm")),
            _ => crate::root_stealth::status(),
        },
        "ssh_remote" => match s("action").as_str() {
            "install_host_key" => crate::sshd::install_host_key(),
            "authorized_keys" => crate::sshd::authorized_keys_status(),
            "dispatch" => json!({
                "ok": true,
                "output": crate::sshd::dispatch(&s("command")),
            }),
            _ => crate::sshd::status(),
        },
        "env_introspect" => crate::env_introspect::ask(&s("question"), args),
        "api_keys" => {
            let dir = crate::cockpit_server::state_dir();
            match s("action").as_str() {
                "mint" => {
                    let label = s("label");
                    match crate::api_key::generate_extra_key(&dir, &label) {
                        Ok(key) => json!({
                            "ok": true,
                            "action": "mint",
                            "label": label,
                            "api_key": key,
                            "note": "this key is unique to the agent and is revoked without touching the main one; do not persist it in any shared state",
                        }),
                        Err(e) => json!({ "ok": false, "error": e }),
                    }
                }
                "revoke" => {
                    let target = s("target");
                    if target.is_empty() {
                        json!({ "ok": false, "error": "missing_target" })
                    } else if !b("confirm") {
                        json!({
                            "ok": false,
                            "error": "confirmation_required",
                            "hint": "revoking leaves the agent without access: repeat with confirm=true",
                        })
                    } else {
                        match crate::api_key::revoke_extra_key(&dir, &target) {
                            Ok(true) => json!({ "ok": true, "action": "revoke", "revoked": true }),
                            Ok(false) => json!({
                                "ok": false,
                                "error": "not_found",
                                "hint": "no key of the registry matches that target",
                            }),
                            Err(e) => json!({ "ok": false, "error": e }),
                        }
                    }
                }
                _ => {
                    let reveal = b("reveal");
                    let rows = crate::api_key::list_extra_keys(&dir, reveal);
                    json!({
                        "ok": true,
                        "action": "list",
                        "revealed": reveal,
                        "count": rows.len(),
                        "keys": rows
                            .into_iter()
                            .map(|(label, key)| json!({ "label": label, "key": key }))
                            .collect::<Vec<_>>(),
                    })
                }
            }
        }
        // v15 (W6): bus de servicios — catálogo unificado + selección.
        "meta_route" => {
            // `s()` ya devuelve &str (no Option) -> no hay que desempaquetar.
            let request = s("request").to_string();
            crate::meta_agent::handle(&request, b("execute"))
        }
        "service_bus" => {
            let dir = crate::mesh::default_state_dir();
            let snapshot = match crate::mesh::Mesh::open(&dir) {
                Ok(m) => m.snapshot(),
                Err(e) => json!({ "peers": [], "error": e.to_string() }),
            };
            let mut bus = crate::service_bus::bus_from_runtime(
                &crate::providers::list_providers_redacted(),
                crate::providers::PROVIDERS_PATH,
                &snapshot,
                300,
                &crate::cockpit_server::endpoint_mcp(),
            );
            match s("action").as_str() {
                "probe" => {
                    let prober = crate::service_bus::TcpProber::default();
                    let id = s("id");
                    if id.is_empty() {
                        let res = bus.probe_all(&prober);
                        json!({ "ok": true, "probed": res.len(), "health": res.into_iter().map(|(id, h)| json!({"id": id, "available": h.available, "reason": h.reason})).collect::<Vec<_>>() })
                    } else {
                        match bus.probe_one(&id, &prober) {
                            Ok(h) => {
                                json!({ "ok": true, "id": id, "available": h.available, "reason": h.reason, "detail": h.detail, "checked_at": h.checked_at })
                            }
                            Err(e) => json!({ "ok": false, "error": e }),
                        }
                    }
                }
                "select" => {
                    let task = crate::service_bus::TaskType::parse(&s("task"))
                        .unwrap_or(crate::service_bus::TaskType::Inference);
                    let sel = bus.select(task);
                    json!({
                        "ok": true,
                        "task": task.as_str(),
                        "chosen": sel.chosen,
                        "chain": sel.chain,
                        "reason": sel.reason,
                        "estimated_cost_usd": sel.estimated_cost_usd,
                        "rejected": sel.rejected.into_iter().map(|(id, why)| json!({"id": id, "why": why})).collect::<Vec<_>>(),
                    })
                }
                // Antigravity MCP Bridge: generates the config and, with
                // confirm=true, it **merges** it into the real file (merge +
                // backup + rename atómico, idempotente).  Conserva las claves
                // raíz que ya había (`providers`) y las cabeceras reales.
                "bridge" => {
                    let path = if s("path").is_empty() {
                        "/data/user/0/com.agy/files/.gemini/config/mcp_config.json".to_string()
                    } else {
                        s("path")
                    };
                    let et_owned = sa("enabled_tools");
                    let enabled_tools: Vec<&str> = et_owned.iter().map(|s| s.as_str()).collect();
                    let bridge = crate::service_bus::antigravity_bridge_config(
                        &crate::cockpit_server::endpoint_mcp(),
                        "md-secrets/instance.env",
                        &enabled_tools,
                    );
                    if !b("confirm") {
                        return Some(json!({
                            "ok": true,
                            "dry_run": true,
                            "path": path,
                            "server": crate::service_bus::ANTIGRAVITY_SERVER_NAME,
                            "config": bridge,
                            "hint": "repeat with confirm=true to merge it into the file (merge + backup + rename)",
                        }));
                    }
                    match crate::service_bus::apply_bridge_file(&path, &bridge) {
                        Ok(v) => v,
                        Err(e) => json!({ "ok": false, "error": e }),
                    }
                }
                _ => bus.catalog_json(),
            }
        }
        // v15 (W6): conector de GitHub (repos, issues/PRs, publicar estado).
        // v15 (W6): delegación parasitaria (breaker por cuenta, presupuesto
        // per hour and per model, measured cost, announcement to the bus without credentials).
        "delegate" => {
            let redacted = crate::providers::list_providers_redacted();
            let accounts = crate::delegate::accounts_from_redacted(
                &redacted,
                crate::providers::PROVIDERS_PATH,
            );
            let mut engine = crate::delegate::DelegateEngine::new(accounts);
            match s("action").as_str() {
                "accounts" => json!({ "ok": true, "accounts": engine.account_statuses() }),
                "status" => {
                    let now = crate::service_bus::now_epoch();
                    json!({
                        "ok": true,
                        "budget": engine.budget_status(now),
                        "breakers": engine.breaker_states().into_iter().map(|(id, state, fails)| json!({"id": id, "state": state, "failures": fails})).collect::<Vec<_>>(),
                        "measured_calls": engine.measured_calls().len(),
                    })
                }
                "announce" => {
                    let dir = crate::mesh::default_state_dir();
                    let snapshot = match crate::mesh::Mesh::open(&dir) {
                        Ok(m) => m.snapshot(),
                        Err(e) => json!({ "peers": [], "error": e.to_string() }),
                    };
                    let mut bus = crate::service_bus::bus_from_runtime(
                        &redacted,
                        crate::providers::PROVIDERS_PATH,
                        &snapshot,
                        300,
                        &crate::cockpit_server::endpoint_mcp(),
                    );
                    let n = bus.announce_delegate(&engine);
                    json!({ "ok": true, "announced": n, "catalog": bus.catalog_json() })
                }
                "execute" => {
                    let prompt = s("prompt");
                    if prompt.trim().is_empty() {
                        json!({ "ok": false, "error": "missing prompt" })
                    } else {
                        let mut runner = |model: &str, p: &str, max: u32| {
                            let r = crate::providers::execute_chat(p, Some(model), None, None, max);
                            crate::delegate::ProviderReply {
                                reply: r.reply,
                                model_id: r.model_id,
                                tokens_used: r.tokens_used,
                                latency_ms: r.latency_ms,
                                fallback_used: r.fallback_used,
                            }
                        };
                        let mut task = crate::delegate::DelegationTask {
                            id: String::new(),
                            prompt: prompt.clone(),
                            kind: s("kind"),
                            required_capabilities: Vec::new(),
                            max_tokens: 1024,
                            deadline: None,
                            status: "queued".to_string(),
                            attempts: Vec::new(),
                            assigned_account: None,
                        };
                        if task.kind.trim().is_empty() {
                            task.kind = "research".to_string();
                        }
                        let task_id = engine.submit(task);
                        let cuenta = if !s("account").is_empty() {
                            s("account")
                        } else {
                            engine
                                .task(&task_id)
                                .and_then(|t| t.assigned_account.clone())
                                .unwrap_or_default()
                        };
                        if cuenta.is_empty() {
                            json!({ "ok": false, "error": "no account can serve the task" })
                        } else {
                            match engine.execute_measured_with(
                                &task_id,
                                &cuenta,
                                &prompt,
                                &mut runner,
                            ) {
                                Ok(m) => json!({
                                    "ok": true,
                                    "account": m.account_id,
                                    "model": m.model,
                                    "served_by": m.served_by,
                                    "llamada_ok": m.ok,
                                    "tokens": m.tokens_total,
                                    "tokens_in": m.tokens_in,
                                    "tokens_out": m.tokens_out,
                                    "latency_ms": m.latency_ms,
                                    "coste_usd": m.cost.usd,
                                    "coste_fuente": m.cost.source,
                                    "coste_nota": m.cost.note,
                                    "error": m.error,
                                }),
                                Err(e) => json!({ "ok": false, "error": e }),
                            }
                        }
                    }
                }
                _ => json!({ "ok": false, "error": "accion_desconocida" }),
            }
        }
        "github" => {
            let cfg = crate::github_connector::GitHubConfig::with_token_ref(
                &crate::github_connector::token_path_por_defecto()
                    .to_string_lossy()
                    .to_string(),
            );
            let client = crate::github_connector::UreqClient::new(cfg.token_ref.as_str());
            let repo = if s("repo").is_empty() {
                cfg.default_repo.clone()
            } else {
                s("repo")
            };
            match s("action").as_str() {
                "repos" => match crate::github_connector::list_repos(&cfg, 1, 50, &client) {
                    Ok(repos) => json!({ "ok": true, "count": repos.len(), "repos": repos }),
                    Err(e) => json!({ "ok": false, "error": e }),
                },
                "issues" | "prs" => {
                    let only_prs = s("action") == "prs";
                    match crate::github_connector::list_issues(
                        &cfg,
                        &repo,
                        &s("state"),
                        only_prs,
                        &client,
                    ) {
                        Ok(items) => {
                            json!({ "ok": true, "repo": repo, "count": items.len(), "items": items })
                        }
                        Err(e) => json!({ "ok": false, "error": e }),
                    }
                }
                "publish" => {
                    let dir = crate::mesh::default_state_dir();
                    let snapshot = match crate::mesh::Mesh::open(&dir) {
                        Ok(m) => m.snapshot(),
                        Err(e) => json!({ "peers": [], "error": e.to_string() }),
                    };
                    let title = if s("title").is_empty() {
                        format!("Swarm state · {}", crate::mesh::now_iso())
                    } else {
                        s("title")
                    };
                    let kind = if s("head").is_empty() {
                        crate::github_connector::PublishKind::Issue
                    } else {
                        crate::github_connector::PublishKind::PullRequest {
                            head: s("head"),
                            base: if s("base").is_empty() {
                                "main".into()
                            } else {
                                s("base")
                            },
                        }
                    };
                    match crate::github_connector::publish_swarm_state(
                        &cfg,
                        &repo,
                        &snapshot,
                        &kind,
                        &title,
                        b("confirm"),
                        &client,
                    ) {
                        Ok(v) => v,
                        Err(e) => json!({ "ok": false, "error": e }),
                    }
                }
                "bridge" => json!({
                    "ok": true,
                    "config": crate::service_bus::antigravity_bridge_config(
                        &crate::cockpit_server::endpoint_mcp(),
                        "md-secrets/instance.env",
                        &["minimax_chat", "swarm_chat"],
                    ),
                    "note": "the key is injected when writing the config; it is not published in the shared state",
                }),
                _ => {
                    json!({ "ok": false, "error": "unknown_action", "hint": "repos|issues|prs|publish|bridge" })
                }
            }
        }
        // v15: gestor de tiendas/repos universal ("mega store manager").
        // No third-party SDKs or external binaries: everything in Rust, with
        // sha256 per entry and optional RSA signing of the index.
        "store_manager" => {
            let action = s("action");
            let dir = std::path::PathBuf::from(crate::mesh::default_state_dir());
            crate::store_manager::handle_action(&action, args, &dir)
        }
        // v16 (Antigravity assimilation): the tools of the modules
        // asimilación se enrutan AQUÍ también, para que `agent_coding`
        // (que usa `megadaemon_tool` -> `mcp_ext::dispatch`) llegue a ellas
        // with the same parity as the MCP and the CLI.
        "antigravity_model" => {
            return crate::antigravity_model::dispatch(name, args);
        }
        "antigravity_env" => {
            return crate::antigravity_env::dispatch(name, args);
        }
        "antigravity_endpoint" => {
            return crate::antigravity_endpoint::dispatch(name, args);
        }
        // Reconstruccion multi-motor: Ghidra + Rizin + DiE + motor propio
        // + pclntab.  Compare the methods and merge the best of each one.
        // Android watchdog: the daemon installs itself
        // in /data/adb/service.d for Magisk, so the
        // self-update (the daemon comes out with code 10) goes into service.
        "supervisor" => {
            let accion = args
                .get("accion")
                .and_then(|v| v.as_str())
                .unwrap_or("estado");
            match accion {
                "instalar" => crate::supervisor::instalar(),
                "desinstalar" => crate::supervisor::desinstalar(),
                "estado" => crate::supervisor::estado(),
                "watchdog" => json!({
                    "ok": true,
                    "script": crate::supervisor::WATCHDOG_SH,
                    "ruta_destino": crate::supervisor::RUTA_SERVICE_D,
                }),
                _ => {
                    json!({"ok": false, "error": "accion_desconocida: use estado|instalar|desinstalar|watchdog"})
                }
            }
        }
        // Hooks de Frida para observar Antigravity (SQLite, red, ficheros).
        "frida_hooks" => {
            let accion = args
                .get("accion")
                .and_then(|v| v.as_str())
                .unwrap_or("listar");
            match accion {
                "listar" => {
                    let hooks: Vec<Value> = crate::frida_hooks::hooks_disponibles()
                        .into_iter()
                        .map(|(n, s)| json!({"nombre": n, "bytes": s.len()}))
                        .collect();
                    json!({"ok": true, "hooks": hooks})
                }
                "obtener" => {
                    let n = args.get("nombre").and_then(|v| v.as_str()).unwrap_or("");
                    match crate::frida_hooks::hook_por_nombre(n) {
                        Some(s) => json!({"ok": true, "nombre": n, "script": s}),
                        None => json!({"ok": false, "error": format!("unknown hook: {n}")}),
                    }
                }
                _ => json!({"ok": false, "error": "accion_desconocida: use listar|obtener"}),
            }
        }
        // Payload de instrumentacion en Rust con frida-gum (bindings
        // oficiales de Frida): instalar, activar y leer el NDJSON.
        "hooks_payload" => {
            let accion = args
                .get("accion")
                .and_then(|v| v.as_str())
                .unwrap_or("estado")
                .trim()
                .to_string();
            crate::hooks_payload::dispatch(&accion, args)
        }
        "re_fusion" => {
            let accion = args
                .get("accion")
                .and_then(|v| v.as_str())
                .unwrap_or("compare");
            let s = |k: &str| {
                args.get(k)
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            let ruta = s("binario");
            if ruta.is_empty() {
                return Some(json!({"ok": false, "error": "missing 'binario'"}));
            }
            let opt = |k: &str| -> Option<std::path::PathBuf> {
                let v = s(k);
                if v.trim().is_empty() {
                    None
                } else {
                    Some(std::path::PathBuf::from(v))
                }
            };
            let o = crate::re_fusion::OpcionesFusion {
                binario: std::path::PathBuf::from(&ruta),
                simbolos_tsv: opt("simbolos"),
                anchors_tsv: opt("anclas"),
                ghidra_dir: opt("ghidra_dir"),
                java_home: opt("java_home"),
                project_dir: opt("project_dir").unwrap_or_else(|| {
                    std::path::PathBuf::from("/workspace/agy-re/tools-out/proj")
                }),
                project_name: if s("project").is_empty() {
                    "Go".to_string()
                } else {
                    s("project")
                },
                out_dir: opt("out").unwrap_or_else(|| {
                    std::path::PathBuf::from("/workspace/agy-re/tools-out/fusion")
                }),
                max_memory: if s("max_memoria").is_empty() {
                    "1400M".to_string()
                } else {
                    s("max_memoria")
                },
                timeout: std::time::Duration::from_secs(s("timeout_s").parse().unwrap_or(1800)),
                hacer_motor: true,
                hacer_die: s("sin_die").is_empty(),
                hacer_rizin: s("sin_rizin").is_empty(),
                // Ghidra es el lento (JVM): solo si lo piden explicitamente.
                hacer_ghidra: !s("sin_ghidra").is_empty(),
            };
            let r = crate::re_fusion::ejecutar(&o);
            match accion {
                "informe" => json!({
                    "ok": true,
                    "comparativa": r.get("comparativa").cloned().unwrap_or_default(),
                }),
                _ => r,
            }
        }
        _ => return None,
    };
    let _ = i("unused");
    Some(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_new_tools_have_outline() {
        for d in tool_definitions().as_array().unwrap() {
            assert!(d["name"].as_str().is_some());
            assert!(d["description"].as_str().is_some());
            assert_eq!(d["inputSchema"]["type"], json!("object"));
        }
    }

    #[test]
    fn los_parametros_de_accion_son_enums() {
        for d in tool_definitions().as_array().unwrap() {
            if let Some(props) = d["inputSchema"]["properties"].as_object() {
                if let Some(a) = props.get("action") {
                    assert!(
                        a.get("enum").is_some(),
                        "{}: action must be an enum (free text = command injection)",
                        d["name"]
                    );
                }
            }
        }
    }

    #[test]
    fn un_nombre_desconocido_no_lo_gestiona_este_modulo() {
        assert!(dispatch("no_existe", &json!({})).is_none());
    }

    #[test]
    fn las_acciones_destructivas_exigen_confirmacion() {
        // root_stealth.apply sin confirm debe fallar.
        let r = dispatch(
            "root_stealth",
            &json!({ "action": "apply", "scope": "all" }),
        )
        .unwrap();
        assert_eq!(r["ok"], json!(false));
        // battery_saver.apply igual.
        let r2 = dispatch("battery_saver", &json!({ "action": "apply" })).unwrap();
        assert_eq!(r2["ok"], json!(false));
        // git commit_push igual.
        let r3 = dispatch(
            "git_ops",
            &json!({ "action": "commit_push", "message": "x" }),
        )
        .unwrap();
        assert_eq!(r3["ok"], json!(false));
    }
}
