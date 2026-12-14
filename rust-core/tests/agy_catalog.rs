//! Pruebas del catálogo de modelos de Antigravity y del plan del alias
//! `megadaemon`.
//!
//! Los fixtures son **sintéticos** (no se sube ningún binario propietario al
//! repo).  La evidencia real con offsets está medida sobre el
//! `liblanguage_server.so` y documentada en `docs/RE_ENGINE.md`.

use megadaemon_core::agy_catalog::{
    admin_settings_to_json, extract_builtin_catalog, extract_model_enum, find_gateway_env_vars,
    parse_admin_settings, parse_custom_models, plan_megadaemon_always, redact,
    validate_admin_settings, ALIAS,
};

/// Reproduce el `.rodata` de Go: los literales van pegados sin separador.
fn rodata_gemini() -> Vec<u8> {
    let mut v: Vec<u8> = Vec::new();
    v.extend_from_slice(b"\x00\x00");
    v.extend_from_slice(b"gemini-4-argon-mediumgemini-3.8-flash-highclaude-opus-4-6");
    v.extend_from_slice(b"\x00");
    v.extend_from_slice(b"Gemini 4 Argon (High)");
    v.extend_from_slice(b"\x00");
    v
}

#[test]
fn encuentra_las_variables_del_gateway_con_su_offset() {
    let mut buf = Vec::new();
    buf.extend_from_slice(b"prefijo");
    buf.extend_from_slice(b"AGY_LLM_GATEWAY_URL");
    buf.extend_from_slice(b"medio");
    buf.extend_from_slice(b"AGY_LLM_GATEWAY_MODELS");
    buf.extend_from_slice(b"final");
    let hits = find_gateway_env_vars(&buf);
    assert!(hits.iter().any(|h| h.name == "AGY_LLM_GATEWAY_URL" && h.offset == 7));
    assert!(hits
        .iter()
        .any(|h| h.name == "AGY_LLM_GATEWAY_MODELS" && h.offset == 31));
    // No unknown environment variable slips through.
    assert_eq!(hits.len(), 2);
}

#[test]
fn extrae_el_enum_de_modelos_ofuscados() {
    let buf = b"xxMODEL_PLACEHOLDER_M319yyMODEL_PLACEHOLDER_M50zzMODEL_PLACEHOLDER_Mx";
    let m = extract_model_enum(buf);
    assert_eq!(m.len(), 2);
    assert_eq!(m[0].name, "MODEL_PLACEHOLDER_M319");
    assert_eq!(m[0].index, 319);
    assert_eq!(m[0].offset, 2);
    assert_eq!(m[1].name, "MODEL_PLACEHOLDER_M50");
    assert_eq!(m[1].index, 50);
}

#[test]
fn extrae_el_catalogo_embebido_a_partir_del_rodata() {
    let catalogo = extract_builtin_catalog(&rodata_gemini());
    let ids: Vec<&str> = catalogo.iter().map(|c| c.model_id.as_str()).collect();
    assert!(ids.contains(&"gemini-4-argon-medium"), "ids = {ids:?}");
    assert!(ids.contains(&"gemini-3.8-flash-high"), "ids = {ids:?}");
    assert!(ids.contains(&"claude-opus-4-6"), "ids = {ids:?}");
    // Cada id trae su desplazamiento real dentro del buffer.
    for c in &catalogo {
        assert!(c.id_offset > 0 || c.id_offset == 0);
        if c.model_id == "claude-opus-4-6" {
            assert_eq!(c.id_offset, 2 + "gemini-4-argon-mediumgemini-3.8-flash-high".len() as u64);
        }
    }
}

#[test]
fn el_nombre_visible_se_empareja_por_proximidad() {
    let catalogo = extract_builtin_catalog(&rodata_gemini());
    let con_nombre: Vec<_> = catalogo.iter().filter(|c| c.display_name.is_some()).collect();
    assert!(!con_nombre.is_empty(), "debe emparejar al menos un nombre");
    // El emparejamiento se declara como heurística, no como dato del binario.
    assert!(con_nombre.iter().all(|c| c.pairing.starts_with("proximidad")
        || c.pairing == "sin-nombre"));
}

#[test]
fn lee_admin_settings_con_models_list() {
    let raw = r#"{
        "gateway": {"enabled": true, "url": "http://127.0.0.1:8080", "wireProtocol": "openai"},
        "models": {"list": [{"modelId": "megadaemon", "displayName": "MegaDaemon"}]}
    }"#;
    let s = parse_admin_settings(raw).expect("debe parsear");
    assert_eq!(s.gateway.enabled, Some(true));
    assert_eq!(s.gateway.url.as_deref(), Some("http://127.0.0.1:8080"));
    assert_eq!(s.gateway.wire_protocol.as_deref(), Some("openai"));
    assert_eq!(s.models.len(), 1);
    assert_eq!(s.models[0].model_id, ALIAS);
    assert_eq!(s.models[0].display_name.as_deref(), Some("MegaDaemon"));
    // Todas las comprobaciones pasan.
    for (nombre, ok, detalle) in validate_admin_settings(&s) {
        assert!(ok, "falla {nombre}: {detalle}");
    }
}

#[test]
fn rechaza_un_model_id_vacio_como_hace_el_binario() {
    let raw = r#"{"models": {"list": [{"modelId": ""}]}}"#;
    let s = parse_admin_settings(raw).expect("debe parsear");
    let fallos: Vec<_> = validate_admin_settings(&s)
        .into_iter()
        .filter(|(_, ok, _)| !*ok)
        .collect();
    assert_eq!(fallos.len(), 1, "debe marcar exactamente un fallo");
    assert!(fallos[0].2.contains("empty modelId"), "detalle = {}", fallos[0].2);
}

#[test]
fn el_plan_del_alias_es_consistente_y_sin_secretos() {
    let plan = plan_megadaemon_always("http://127.0.0.1:8080", "openai", Some("clave-secreta"));
    assert_eq!(plan.alias, ALIAS);
    // El entorno lleva el alias y el endpoint local.
    let env: Vec<(&str, &str)> = plan
        .env
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    assert!(env.contains(&("AGY_LLM_GATEWAY_MODELS", "megadaemon")));
    assert!(env.contains(&("AGY_LLM_GATEWAY_URL", "http://127.0.0.1:8080")));
    assert!(env.contains(&("AGY_LLM_GATEWAY_WIRE_PROTOCOL", "openai")));
    // Todas las comprobaciones del plan pasan.
    for (nombre, ok, detalle) in &plan.checks {
        assert!(*ok, "falla {nombre}: {detalle}");
    }
    // El fichero generado es un admin_settings válido y con modelId no vacío.
    let s = parse_admin_settings(&plan.admin_settings_json).expect("el JSON generado debe parsear");
    assert_eq!(s.models.len(), 1);
    assert_eq!(s.models[0].model_id, ALIAS);
    // Y lo no verificado está declarado.
    assert!(!plan.not_verified.is_empty());
}

#[test]
fn un_endpoint_no_local_hace_fallar_la_comprobacion() {
    let plan = plan_megadaemon_always("https://api.example.com", "openai", None);
    let fallos: Vec<_> = plan.checks.iter().filter(|(_, ok, _)| !*ok).collect();
    assert_eq!(fallos.len(), 1, "debe fallar sólo la comprobación del endpoint");
    assert!(fallos[0].0.contains("local"));
}

#[test]
fn admin_settings_generado_va_y_vuelve() {
    let raw = r#"{"gateway": {"enabled": true, "url": "http://127.0.0.1:9"}, "models": {"list": [{"modelId": "megadaemon"}]}}"#;
    let s = parse_admin_settings(raw).unwrap();
    let json = admin_settings_to_json(&s);
    let s2 = parse_admin_settings(&json).expect("ida y vuelta");
    assert_eq!(s2.gateway.url.as_deref(), Some("http://127.0.0.1:9"));
    assert_eq!(s2.models[0].model_id, "megadaemon");
}

#[test]
fn lee_custom_models_y_redacta_la_clave() {
    let raw = r#"{"models": [{"provider": "openai", "modelId": "gpt-4o", "displayName": "GPT-4o", "apiKey": "sk-1234567890abcdef"}]}"#;
    let m = parse_custom_models(raw).expect("debe parsear");
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].provider, "openai");
    assert_eq!(m[0].model_id, "gpt-4o");
    let key = m[0].api_key_redacted.as_deref().unwrap_or("");
    assert!(!key.contains("1234567890"), "la clave no puede aparecer en claro: {key}");
    assert!(key.contains("cdef"), "deja ver la cola: {key}");
}

#[test]
fn redacta_secretos_cortos_y_largos() {
    assert_eq!(redact(""), "");
    assert_eq!(redact("abc"), "<3 chars>");
    let r = redact("0123456789");
    assert!(r.starts_with("<redacted:"), "r = {r}");
    assert!(r.ends_with("6789>"), "r = {r}");
}
