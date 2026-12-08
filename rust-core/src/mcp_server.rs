//! MegaDaemon v13.0 Zenith — Native Rust Antigravity MCP Server (JSON-RPC 2.0 over stdio)
//! Integrates MiniMax-M2.7 / M2.5, Parasitic Free Swarm, DiE/Binwalk, Rizin, CIRX v3.4 SSA,
//! MBA Deobfuscation, and Exynos 2100 NPU probes directly as first-class Antigravity MCP tools!

use crate::{binwalk_die, cirx_rtl, frida_dbi, kaitai_imhex, npu_cv, providers};
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

fn write_jsonrpc(val: &Value) {
    let mut out = io::stdout().lock();
    if let Ok(s) = serde_json::to_string(val) {
        let _ = writeln!(out, "{}", s);
        let _ = out.flush();
    }
}

/// Catálogo unificado de herramientas MCP (RE + control del dispositivo).
/// Las de dispositivo viven en `crate::android`; se fusionan aquí para que
/// stdio and HTTP expose EXACTLY the same catalog.
pub fn tool_definitions() -> Value {
    let mut base = tool_definitions_core();
    if let Some(arr) = base.as_array_mut() {
        if let Some(dev_arr) = crate::android::tool_definitions().as_array().cloned() {
            arr.extend(dev_arr);
        }
        if let Some(sync_arr) = crate::sync::tool_definitions().as_array().cloned() {
            arr.extend(sync_arr);
        }
        // The lane of Gmail: the mail of EVERY Google account of the owner
        // (one token per account).  MEASURED (2026-12-04, the phone): the
        // owner has SEVEN Google accounts and only ONE of them is connected
        // today; the others need the consent of the owner.
        if let Some(gmail_arr) = crate::gmail::tool_definitions().as_array().cloned() {
            arr.extend(gmail_arr);
        }
        if let Some(adb_arr) = crate::adb_tool::tool_definitions().as_array().cloned() {
            arr.extend(adb_arr);
        }
        // v14: the new module tools (capabilities, task_queue,
        // alerts, agent, apk_inventory, dex_decompile, app_intel, root_hide,
        // repo_updates, profile, battery, git, scrape, sshd, …) live en
        // `mcp_ext`.  Sin esta línea el dispatcher (`/api/tool/<nombre>`)
        // las sirve pero NO aparecen en `tools/list`, así que un agente MCP
        // who only reads the catalog does not see them.
        if let Some(ext_arr) = crate::mcp_ext::tool_definitions().as_array().cloned() {
            arr.extend(ext_arr);
        }
        // v16 (Antigravity Assimilation): The IDE Model and Environment
        // that it contains are already capabilities of the daemon (a single source).
        if let Some(m_arr) = crate::antigravity_model::tool_definitions()
            .as_array()
            .cloned()
        {
            arr.extend(m_arr);
        }
        // v16 (2026-11-23): the FAKE FILE of the language server (the daemon
        // owns the original and puts a fake one with the provider's URL
        // replaced by that of the local gateway).
        if let Some(f_arr) = crate::antigravity_fake_so::tool_definitions()
            .as_array()
            .cloned()
        {
            arr.extend(f_arr);
        }
        if let Some(e_arr) = crate::antigravity_env::tool_definitions()
            .as_array()
            .cloned()
        {
            arr.extend(e_arr);
        }
    }
    base
}

fn tool_definitions_core() -> Value {
    let mut catalogo = json!([
        {
            "name": "minimax_chat",
            "description": "Invoke MiniMax-M2.7, MiniMax-M2.7-highspeed, MiniMax-M2.5, or MiniMax-M2.5-highspeed directly using the configured MiniMax API key in MegaDaemon.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "prompt": { "type": "string", "description": "User prompt or reverse-engineering task." },
                    "model": {
                        "type": "string",
                        "description": "Provider ID: local-seere (default, offline), minimax-m3.1-flash, pollinations-free, ovhcloud-free, groq-free, google-ai-studio (retired models such as M2.5/M2.7 and GitHub Models are NOT offered)",
                        "default": "local-seere"
                    },
                    "system": { "type": "string", "description": "Optional system instruction." },
                    "attachment_path": { "type": "string", "description": "Optional path to ANY file (.7z, .exe, .elf, .md, .py, .bin) for grounded Rust DiE/Binwalk pre-analysis." },
                    "max_tokens": { "type": "integer", "default": 1024 },
                    "include_reasoning": { "type": "boolean", "default": false, "description": "v16: include the internal reasoning (CoT) of the model. By default it is NOT returned (it pollutes the agent context and can leak keys)." }
                },
                "required": ["prompt"]
            }
        },
        {
            "name": "megadaemon_chat",
            "description": "MegaDaemon OpenAI-compatible gateway: the 'model' is ALWAYS 'megadaemon' and MegaDaemon routes it (requested provider -> fallback -> local SEERE) with traceability. Same path as POST /v1/chat/completions.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "model": { "type": "string", "default": "megadaemon", "description": "'megadaemon' (full routing) or the id of a specific provider." },
                    "messages": { "type": "array", "description": "OpenAI messages (role + content). The content can be text or an array of parts." },
                    "max_tokens": { "type": "integer", "default": 2048 },
                    "include_trace": { "type": "boolean", "default": false, "description": "Adds the 'megadaemon' block with the traceability (provider, latency, fallback)." },
                    "include_reasoning": { "type": "boolean", "default": false, "description": "Adds 'reasoning_content' with the reasoning of the model." }
                },
                "required": ["messages"]
            }
        },
        {
            "name": "megadaemon_voice",
            "description": "The VOICE of MegaDaemon: the daemon as an agent of the swarm (identity, plan, action and diffusion). Actions: plan | act | speak | whoami | status. Plan decides with a fixed criterion or with an LLM (it falls back to the fixed criterion if the model does not answer). Act runs through the same registry as /api/tool/<n> (read/action tools; the destructive ones are vetoed).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["plan", "act", "speak", "whoami", "status"],
                        "default": "status"
                    },
                    "llm": { "type": "boolean", "default": false, "description": "plan: decide with an LLM instead of the fixed criterion." },
                    "broadcast": { "type": "boolean", "default": true, "description": "act: broadcast the result over the 4 channels." },
                    "peer": { "type": "string", "description": "speak: nodo destino." },
                    "text": { "type": "string", "description": "speak: mensaje." },
                    "tool": { "type": "string", "description": "act/do: the daemon tool." },
                    "args": { "type": "object", "description": "act/do: the tool arguments." },
                    "task_id": { "type": "string", "description": "act/claim: the task id." },
                    "capability": { "type": "string" }
                },
                "required": ["action"]
            }
        },
        {
            "name": "megadaemon_catalog",
            "description": "Unified catalog of the service bus: MODELS + AGENTS/SERVICES with id, kind, endpoint, auth_kind, health, latency, cost_estimate, capabilities and enabled. What cannot be measured is null with the reason (nothing is invented).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "description": "model | agent | service (empty = all)" },
                    "task": { "type": "string", "description": "task hint to choose the provider (offline, reasoning, ...)." }
                }
            }
        },
        {
            "name": "swarm_chat",
            "description": "Route a prompt to any model in MegaDaemon's Parasitic Swarm (MiniMax M3.1-Flash/M3, Pollinations zero-key, OpenRouter :free, Groq gpt-oss, Google AI Studio Gemini, Cloudflare Workers AI, Z.ai GLM-Flash, local SEERE v13.1).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "prompt": { "type": "string" },
                    "provider_id": { "type": "string", "default": "local-seere" },
                    "attachment_path": { "type": "string" }
                },
                "required": ["prompt"]
            }
        },
        {
            "name": "megadaemon_die_binwalk",
            "description": "Run native Rust Detect It Easy (DiE) + Binwalk + Scalpel + Bulk Extractor + Comtype Scanner on ANY file (Windows PE, Linux/Android ELF/APK/DEX, macOS Mach-O, DOS MZ/COM, 7z/ZIP, retro ROMs).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file_path": { "type": "string", "description": "Absolute path to file to analyze." }
                },
                "required": ["file_path"]
            }
        },
        {
            "name": "megadaemon_rizin",
            "description": "Run native ARM64 Rizin 0.9.1 multi-OS binary inspection (functions, imports, exports, strings, sections, disasm, info) with zero JVM overhead.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file_path": { "type": "string" },
                    "mode": { "type": "string", "default": "info", "description": "info | functions | imports | exports | strings | sections | disasm" },
                    "arch": { "type": "string", "default": "auto" }
                },
                "required": ["file_path"]
            }
        },
        {
            "name": "megadaemon_cirx_analyze",
            "description": "Execute LTO-Decomp v3.4 CIRX Micro-RTL SSA pipeline, Risk Score S/R, MAS Track Router, Absolute Set Closure Lemma check, and SMT-LIB2 overlap query export.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "mas": { "type": "number", "default": 0.75 },
                    "m": { "type": "integer", "default": 10 },
                    "p": { "type": "number", "default": 0.05 },
                    "a": { "type": "integer", "default": 3 },
                    "l": { "type": "integer", "default": 1 },
                    "i": { "type": "integer", "default": 0 }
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
            "name": "megadaemon_mba_simplify",
            "description": "Algebraically simplify obfuscated Mixed Boolean-Arithmetic (MBA) expressions and opaque predicates (D810/Goomba style).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "expression": { "type": "string", "description": "e.g. (x ^ y) + 2*(x & y)" }
                },
                "required": ["expression"]
            }
        },
        {
            "name": "megadaemon_npu_cv",
            "description": "Probe Exynos 2100 NPU (/dev/vertex10, EDEN), Mali-G78 GPU, KleidiAI CPU thermals, and VLA Computer Vision telemetry.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "signing_vault",
            "description": "MegaDaemon electronic signature vault (pure Rust, no JVM): stores and replicates cryptographic material (X.509 certificates, CMS/CAdES SignedData, PDF PAdES-B-B) in two zones. PUBLIC zone = replicable to every instance; PRIVATE zone = personal material that NEVER leaves the device. Indexed NDJSON manifest with the SHA-256 verified at the destination (fail-closed per entry), names validated without path traversal, idempotent put and a get that re-verifies the hash.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["list", "put", "get", "verify", "export_public", "import_public"],
                        "default": "list"
                    },
                    "name": { "type": "string", "description": "Name of the artifact inside the vault (no paths and no '..')." },
                    "zone": { "type": "string", "enum": ["public", "private"], "description": "public = replicable to every instance; private = local, never leaves the device." },
                    "content_b64": { "type": "string", "description": "Content of the artifact in base64 (for put)." },
                    "mime": { "type": "string", "description": "MIME type of the artifact (optional)." },
                    "origin": { "type": "string", "description": "Origin of the artifact (optional)." },
                    "bundle_b64": { "type": "string", "description": "Replication package in base64 (for import_public)." }
                }
            }
        }
    ]);
    // MEASURED (2026-12-04): the default output tokens of the chat tools
    // were constants in the schema; now the configuration decides what the
    // catalog announces (and what the engine really uses).
    let max_tokens = crate::effective_config::u64_de("protocolos.mcp_max_tokens", 1024);
    let max_tokens_gateway =
        crate::effective_config::u64_de("protocolos.mcp_max_tokens_gateway", 2048);
    if let Some(arr) = catalogo.as_array_mut() {
        for tool in arr.iter_mut() {
            let nombre = tool
                .get("name")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let defecto = match nombre.as_str() {
                "minimax_chat" | "swarm_chat" => Some(max_tokens),
                "megadaemon_chat" => Some(max_tokens_gateway),
                _ => None,
            };
            let Some(defecto) = defecto else { continue };
            if let Some(props) = tool
                .get_mut("inputSchema")
                .and_then(|s| s.get_mut("properties"))
                .and_then(|p| p.get_mut("max_tokens"))
            {
                props["default"] = json!(defecto);
            }
        }
    }
    catalogo
}

/// Dispatch a tool. The device ones are resolved in
/// `crate::android::dispatch` (capa tipada con validación y auditoría).
pub fn dispatch_tool(name: &str, args: &Value) -> Value {
    if let Some(r) = crate::mcp_ext::dispatch(name, args) {
        let text = serde_json::to_string_pretty(&r).unwrap_or_default();
        return json!({
            "content": [{ "type": "text", "text": text }],
            "structuredContent": r,
            "isError": r.get("ok").and_then(|v| v.as_bool()) == Some(false),
        });
    }
    if let Some(r) = crate::sync::dispatch(name, args) {
        let text = serde_json::to_string_pretty(&r).unwrap_or_default();
        return json!({
            "content": [{ "type": "text", "text": text }],
            "structuredContent": r,
            "isError": r.get("ok").and_then(|v| v.as_bool()) == Some(false),
        });
    }
    if crate::android::tool_definitions()
        .as_array()
        .map(|a| a.iter().any(|d| d["name"].as_str() == Some(name)))
        .unwrap_or(false)
    {
        let r = crate::android::dispatch(name, args);
        // Formato MCP: el contenido va en `content[].text`; los campos
        // structured ones are added separately for clients who know how to use them.
        let text = serde_json::to_string_pretty(&r).unwrap_or_default();
        return json!({
            "content": [{ "type": "text", "text": text }],
            "structuredContent": r,
            "isError": r.get("ok").and_then(|v| v.as_bool()) == Some(false),
        });
    }
    if name == "adb" {
        let r = crate::adb_tool::dispatch(name, args)
            .unwrap_or(json!({ "ok": false, "error": "no result" }));
        let text = serde_json::to_string_pretty(&r).unwrap_or_default();
        return json!({
            "content": [{ "type": "text", "text": text }],
            "structuredContent": r,
            "isError": r.get("ok").and_then(|v| v.as_bool()) == Some(false),
        });
    }
    if name == "signing_vault" {
        let action = args
            .get("action")
            .and_then(|v| v.as_str())
            .unwrap_or("list");
        let r = crate::signing_vault::handle_action(
            action,
            args,
            std::path::Path::new(&crate::cockpit_server::state_dir()),
        );
        let text = serde_json::to_string_pretty(&r).unwrap_or_default();
        return json!({
            "content": [{ "type": "text", "text": text }],
            "structuredContent": r,
            "isError": r.get("ok").and_then(|v| v.as_bool()) == Some(false),
        });
    }
    if name == "megadaemon_voice" {
        let action = args
            .get("action")
            .and_then(|v| v.as_str())
            .unwrap_or("status");
        let r = crate::voice_runtime::handle(action, args);
        let text = serde_json::to_string_pretty(&r).unwrap_or_default();
        return json!({
            "content": [{ "type": "text", "text": text }],
            "structuredContent": r,
            "isError": r.get("ok").and_then(|v| v.as_bool()) == Some(false),
        });
    }
    if name == "megadaemon_catalog" {
        let kind = args.get("kind").and_then(|v| v.as_str()).unwrap_or("");
        let mut r = crate::voice_runtime::catalog();
        if !kind.is_empty() {
            if let Some(items) = r.get_mut("items").and_then(|v| v.as_array_mut()) {
                items.retain(|i| i.get("kind").and_then(|v| v.as_str()).unwrap_or("") == kind);
            }
        }
        if let Some(task) = args.get("task").and_then(|v| v.as_str()) {
            r["picked_provider"] = match crate::voice_runtime::pick_provider(task) {
                Some(p) => json!(p),
                None => json!(null),
            };
        }
        let text = serde_json::to_string_pretty(&r).unwrap_or_default();
        return json!({
            "content": [{ "type": "text", "text": text }],
            "structuredContent": r,
            "isError": false,
        });
    }
    match name {
        "minimax_chat" => {
            let prompt = args["prompt"].as_str().unwrap_or("");
            let model = args["model"].as_str().unwrap_or("local-seere");
            let sys = args["system"].as_str();
            let att = args["attachment_path"].as_str();
            let max_tok = args["max_tokens"]
                .as_u64()
                .unwrap_or(crate::effective_config::u64_de(
                    "protocolos.mcp_max_tokens",
                    1024,
                )) as u32;
            // v16 (DEFAULT-10): Internal Reasoning (CoT) is NO longer supported
            // inject into default agent context: before
            // `minimax_chat` devolvía el CoT crudo en <reasoning>…</reasoning>
            // and the agent swallowed it whole on every call.
            let want_reasoning = args["include_reasoning"].as_bool().unwrap_or(false);
            let res = providers::execute_chat(prompt, Some(model), att, sys, max_tok);
            let txt = if want_reasoning && !res.reasoning.trim().is_empty() {
                format!(
                    "[{} | {} ms | {} tok]\n<reasoning>\n{}\n</reasoning>\n\n{}",
                    res.model_name, res.latency_ms, res.tokens_used, res.reasoning, res.reply
                )
            } else {
                format!(
                    "[{} | {} ms | {} tok]\n{}",
                    res.model_name, res.latency_ms, res.tokens_used, res.reply
                )
            };
            json!({ "content": [{ "type": "text", "text": txt }] })
        }
        // v16: OpenAI-compatible gateway by MCP (parity with CLI
        // `gateway` y con el endpoint HTTP `/v1/chat/completions`).
        "megadaemon_chat" => {
            let body = args.clone();
            match crate::llm_gateway::chat_completions(&body) {
                Ok(v) => {
                    let txt = serde_json::to_string_pretty(&v).unwrap_or_default();
                    json!({ "content": [{ "type": "text", "text": txt }], "structuredContent": v })
                }
                Err(e) => json!({
                    "content": [{ "type": "text", "text": serde_json::to_string_pretty(&e.to_json()).unwrap_or_default() }],
                    "isError": true
                }),
            }
        }
        "swarm_chat" => {
            let prompt = args["prompt"].as_str().unwrap_or("");
            let pid = args["provider_id"].as_str().unwrap_or("local-seere");
            let att = args["attachment_path"].as_str();
            let res = providers::execute_chat(
                prompt,
                Some(pid),
                att,
                None,
                crate::effective_config::u64_de("protocolos.mcp_max_tokens", 1024) as u32,
            );
            let txt = format!(
                "[{} | {} ms]\n{}",
                res.model_name, res.latency_ms, res.reply
            );
            json!({ "content": [{ "type": "text", "text": txt }] })
        }
        "megadaemon_die_binwalk" => {
            let fp = args["file_path"].as_str().unwrap_or("");
            let rep = binwalk_die::analyze_binary_full(fp);
            let txt = serde_json::to_string_pretty(&rep).unwrap_or_default();
            json!({ "content": [{ "type": "text", "text": txt }] })
        }
        "megadaemon_rizin" => {
            let fp = args["file_path"].as_str().unwrap_or("");
            let mode = args["mode"].as_str().unwrap_or("info");
            let arch = args["arch"].as_str();
            let rep = frida_dbi::run_rizin_analysis(fp, mode, arch);
            let txt = serde_json::to_string_pretty(&rep).unwrap_or_default();
            json!({ "content": [{ "type": "text", "text": txt }] })
        }
        "megadaemon_cirx_analyze" => {
            let mas = args["mas"].as_f64().unwrap_or(0.75);
            let m = args["m"].as_u64().unwrap_or(10);
            let p = args["p"].as_f64().unwrap_or(0.05);
            let a = args["a"].as_u64().unwrap_or(3);
            let l = args["l"].as_u64().unwrap_or(1);
            let i = args["i"].as_u64().unwrap_or(0);
            let rep = cirx_rtl::run_reference_pipeline(mas, m, p, a, l, i);
            let txt = serde_json::to_string_pretty(&rep).unwrap_or_default();
            json!({ "content": [{ "type": "text", "text": txt }] })
        }
        "megadaemon_mba_simplify" => {
            let expr = args["expression"].as_str().unwrap_or("(x ^ y) + 2*(x & y)");
            let rep = kaitai_imhex::simplify_mba_expression(expr);
            let txt = serde_json::to_string_pretty(&rep).unwrap_or_default();
            json!({ "content": [{ "type": "text", "text": txt }] })
        }
        "megadaemon_npu_cv" => {
            let rep = npu_cv::analyze_vla_frame_and_accel();
            let txt = serde_json::to_string_pretty(&rep).unwrap_or_default();
            json!({ "content": [{ "type": "text", "text": txt }] })
        }
        _ => {
            // v14: the tools of the new modules (apk_inventory, dex_decompile,
            // app_intel, root_hide) SÍ aparecen en tools/list (se merges con
            // `mcp_ext::tool_definitions()`), pero no tenían ruta de
            // invocación aquí => el MCP respondía "Unknown tool" a tools que
            // he himself had just announced.  They are now routed.
            if let Some(r) = crate::mcp_ext::dispatch(name, args) {
                let text = serde_json::to_string_pretty(&r).unwrap_or_default();
                return json!({
                    "content": [{ "type": "text", "text": text }],
                    "structuredContent": r,
                    "isError": r.get("ok").and_then(|v| v.as_bool()) == Some(false),
                });
            }
            // v16 (asimilación de Antigravity): mismas reglas de contrato
            // (content + structuredContent + isError).
            if let Some(r) = crate::antigravity_fake_so::dispatch(name, args) {
                // MEASURED (2026-11-23): esta fn devuelve `Value`, no
                // `Option<Value>` => E0308 con `return Some(r)`.
                return r;
            }
            if let Some(r) = crate::antigravity_model::dispatch(name, args) {
                let text = serde_json::to_string_pretty(&r).unwrap_or_default();
                return json!({
                    "content": [{ "type": "text", "text": text }],
                    "structuredContent": r,
                    "isError": r.get("ok").and_then(|v| v.as_bool()) == Some(false),
                });
            }
            if let Some(r) = crate::antigravity_env::dispatch(name, args) {
                let text = serde_json::to_string_pretty(&r).unwrap_or_default();
                return json!({
                    "content": [{ "type": "text", "text": text }],
                    "structuredContent": r,
                    "isError": r.get("ok").and_then(|v| v.as_bool()) == Some(false),
                });
            }
            json!({
                "isError": true,
                "content": [{ "type": "text", "text": format!("Unknown tool: {}", name) }]
            })
        }
    }
}

/// JSON-RPC 2.0 core shared by the stdio transport and the HTTP.
/// Devuelve `None` para notificaciones (no requieren respuesta).
pub fn handle_rpc(req: &Value) -> Option<Value> {
    let id = req.get("id").cloned();
    let method = req["method"].as_str().unwrap_or("");

    let result = match method {
        "initialize" => Some(json!({
            "protocolVersion": crate::effective_config::string_de("protocolos.mcp_version", "2024-11-05"),
            "capabilities": { "tools": { "listChanged": false } },
            "serverInfo": { "name": "megadaemon-zenith", "version": env!("CARGO_PKG_VERSION") },
            "instructions": "MegaDaemon v13.3 — servidor MCP nativo: análisis RE (DiE/Binwalk/Rizin/CIRX/NPU) + control tipado del dispositivo Android (root_exec, apps, pantalla, Magisk, SELinux, props, duplicados SHA-256)."
        })),
        "ping" => Some(json!({})),
        "tools/list" => Some(json!({ "tools": tool_definitions() })),
        "tools/call" => {
            let params = &req["params"];
            let name = params["name"].as_str().unwrap_or("");
            let args = &params["arguments"];
            Some(dispatch_tool(name, args))
        }
        "resources/list" => Some(json!({ "resources": [] })),
        "prompts/list" => Some(json!({ "prompts": [] })),
        _ => None,
    };

    let id_val = match id {
        Some(v) => v,
        None => return None, // notificación
    };
    match method {
        "notifications/initialized" | "notifications/canceled" => None,
        _ => match result {
            Some(r) => Some(json!({ "jsonrpc": "2.0", "id": id_val, "result": r })),
            None => Some(json!({
                "jsonrpc": "2.0",
                "id": id_val,
                "error": {
                    "code": crate::effective_config::f64_de("protocolos.mcp_err_desconocido", -32601.0) as i64,
                    "message": format!("Method not found: {}", method)
                }
            })),
        },
    }
}

pub fn run_stdio_mcp_server() {
    let stdin = io::stdin();
    for line in stdin.lock().lines().flatten() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(_) => continue,
        };
        if let Some(resp) = handle_rpc(&req) {
            write_jsonrpc(&resp);
        }
    }
}
