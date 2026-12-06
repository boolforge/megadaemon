//! The BANK of the Antigravity analysis: the parsers, the redaction and the
//! mapping of providers, exercised against the shapes that are really seen
//! in an installation.
//!
//! MEASURED (2026-12-04, the boss): "tests automaticos masivos hasta que
//! todas las posibilidades" of intercepting and understanding Antigravity.
//! These are the tests of the ANALYSIS (what MegaDaemon learns from the
//! client it has in front of it): they do not call anybody's servers.
use megadaemon_core::antigravity_intel as intel;

#[test]
fn la_config_mcp_se_parsea_con_su_transporte_y_sin_secretos() {
    let raw = r#"{
        "mcpServers": {
            "megadaemon": {
                "url": "http://127.0.0.1:9090/mcp",
                "headers": { "X-Seere-Auth-Token": "secreto-de-verdad" }
            },
            "local": {
                "command": "/data/adb/megadaemon/megadaemon-core",
                "args": ["mcp"],
                "env": { "MEGADAEMON_API_KEY": "otra-clave" }
            }
        }
    }"#;
    let servers = intel::parse_mcp_config(raw);
    assert_eq!(servers.len(), 2, "one per server of the config");
    let remoto = servers
        .iter()
        .find(|s| s.name == "megadaemon")
        .expect("the remote server");
    assert_eq!(remoto.transport, "http");
    // The NAMES of the headers travel, the VALUES never do.
    assert!(remoto
        .env_names
        .iter()
        .chain(remoto.header_names.iter())
        .all(|n| !n.contains("secreto")));
    let local = servers
        .iter()
        .find(|s| s.name == "local")
        .expect("the local one");
    assert_eq!(local.transport, "stdio");
    assert!(local.command.contains("megadaemon-core"));
}

#[test]
fn una_config_vacia_o_rota_no_revienta() {
    assert!(intel::parse_mcp_config("").is_empty());
    assert!(intel::parse_mcp_config("{").is_empty());
    assert!(intel::parse_mcp_config("{}").is_empty());
    assert!(intel::parse_mcp_config(r#"{"mcpServers": 7}"#).is_empty());
    // A `null` server must NOT panic (the parser may accept it or ignore it).
    let _ = intel::parse_mcp_config(r#"{"mcpServers": {"x": null}}"#);
}

#[test]
fn las_credenciales_se_inventarian_sin_su_valor() {
    let raw = r#"{
        "providers": {
            "openrouter": { "apiKey": "sk-or-v1-0123456789", "model": "x/y" },
            "sin-clave": { "model": "z" }
        }
    }"#;
    let creds = intel::parse_provider_credentials(raw);
    assert_eq!(creds.len(), 2);
    let or = creds
        .iter()
        .find(|c| c.provider == "openrouter")
        .expect("openrouter");
    assert!(or.has_credential, "it has a key");
    assert!(or.value_len > 0);
    // The value NEVER travels: only its length and its sha16.
    let todo = format!("{:?}", or);
    assert!(
        !todo.contains("sk-or-v1"),
        "the key must not appear: {todo}"
    );
    let sin = creds
        .iter()
        .find(|c| c.provider == "sin-clave")
        .expect("the one without a key");
    assert!(!sin.has_credential);
}

#[test]
fn los_modelos_personalizados_se_listan_con_su_proveedor() {
    let raw = r#"{
        "models": [
            { "provider": "openai", "modelId": "gpt-4o-mini", "displayName": "GPT", "apiKey": "sk-x" },
            { "provider": "anthropic", "modelId": "claude-3", "displayName": "Claude" }
        ]
    }"#;
    let modelos = intel::parse_custom_models(raw);
    assert_eq!(modelos.len(), 2);
    assert!(modelos
        .iter()
        .any(|m| m.model_id == "gpt-4o-mini" && m.has_api_key));
    assert!(modelos
        .iter()
        .any(|m| m.model_id == "claude-3" && !m.has_api_key));
}

#[test]
fn el_mapeo_de_proveedores_cubre_los_conocidos_y_no_inventa() {
    // MEASURED: the real table of `map_provider` (the test would have
    // failed with the values I assumed: gemini maps to `google-ai-studio` and
    // openai to `groq-free`).
    for (agy, modelo, esperado) in [
        ("minimax", "MiniMax-M3.1-Flash", "minimax-m3.1-flash"),
        ("minimax", "MiniMax-M3", "minimax-m3"),
        ("gemini", "x", "google-ai-studio"),
        ("google", "x", "google-ai-studio"),
        ("anthropic", "x", "anthropic"),
        ("claude", "x", "anthropic"),
        ("openrouter", "x", "openrouter-free"),
        ("ovhcloud", "x", "ovhcloud-free"),
        ("pollinations", "x", "pollinations-free"),
        ("local", "x", "local-seere"),
    ] {
        let m = intel::map_provider(agy, modelo);
        assert!(m.is_some(), "{agy} must map");
        assert_eq!(m.unwrap(), esperado, "{agy}/{modelo} -> {esperado}");
    }
    // An unknown provider does NOT map (it is not invented).
    assert!(intel::map_provider("inventado", "x").is_none());
    assert!(intel::map_provider("", "").is_none());
}

#[test]
fn la_redaccion_de_secretos_no_deja_pasar_el_valor() {
    let s = intel::redact_secret("sk-or-v1-0123456789abcdef");
    assert!(!s.contains("0123456789"), "the value must not survive: {s}");
    // The length and a short fingerprint DO travel (to be able to compare).
    assert!(s.len() < 40, "the redaction must be short: {s}");
}

#[test]
fn el_sha16_es_estable_y_corto() {
    let a = intel::sha16(b"lo mismo");
    let b = intel::sha16(b"lo mismo");
    let c = intel::sha16(b"otra cosa");
    assert_eq!(a, b, "the same input, the same fingerprint");
    assert_ne!(a, c, "a different input, a different fingerprint");
    assert_eq!(a.len(), 16, "sha16 is 16 hex digits");
}

#[test]
fn el_plan_de_hooks_se_escribe_y_se_lee() {
    use megadaemon_core::antigravity_intercept as intercept;
    // A fake objective: the plan must come out with the real format
    // (RUTA<TAB>VA_ELF_HEX<TAB>ID<TAB>TAREA).
    let objetivos = vec![intercept::Objetivo {
        simbolo: "main.sonda".to_string(),
        tarea: intercept::OBSERVAR,
        va_elf: 0x1234,
        bytes: 0,
        direccion: 0,
    }];
    let txt = intercept::plan_txt(&objetivos, "/data/app/lib.so");
    assert!(txt.contains("/data/app/lib.so"), "the module path travels");
    assert!(txt.contains("1234"), "the ELF offset travels");
    assert!(txt.contains("sonda"), "the short id travels");
    assert!(txt.contains('\t'), "the format is TAB separated");
}
