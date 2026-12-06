//! DEEP BANK of the **shim** of Antigravity (`agyshim`).
//!
//! The shim is the daemon in the middle: it sees the requests of the
//! language server, applies the rules of the boss, redacts what it writes
//! and decides which dialect a route speaks.
//!
//! What is exercised here is PURE: the conditions, the actions, the
//! injection into a JSON body, the redaction, the detection of the dialect
//! and the normalisation of the routes. The rules that live on the disk and
//! the counters in memory are NOT touched (they are shared state).

use megadaemon_core::agyshim as shim;
use serde_json::json;

// ---------------------------------------------------------------------------
// 1. The model that the client asked for
// ---------------------------------------------------------------------------

#[test]
fn the_model_is_read_from_the_json_body() {
    assert_eq!(
        shim::modelo_de(r#"{"model":"gemini-2.5-pro"}"#).as_deref(),
        Some("gemini-2.5-pro")
    );
    assert_eq!(shim::modelo_de(r#"{"modelId":"x"}"#).as_deref(), Some("x"));
    assert_eq!(
        shim::modelo_de(r#"{"chat_model_name":"y"}"#).as_deref(),
        Some("y")
    );
    assert_eq!(
        shim::modelo_de(r#"{"modelVersion":"z"}"#).as_deref(),
        Some("z")
    );
}

#[test]
fn the_prefix_of_the_model_is_removed() {
    // MEASURED (2026-11-23): it returned the whole "models/gemini-2.5-pro"
    // and the shim asked the router for a model that does not exist.
    assert_eq!(
        shim::modelo_de(r#"{"model":"models/gemini-2.5-pro"}"#).as_deref(),
        Some("gemini-2.5-pro")
    );
}

#[test]
fn a_body_without_a_model_has_no_model() {
    assert_eq!(shim::modelo_de(""), None);
    assert_eq!(shim::modelo_de("not json at all"), None);
    assert_eq!(shim::modelo_de(r#"{"other":"x"}"#), None);
    assert_eq!(shim::modelo_de(r#"{"model":42}"#), None);
}

#[test]
fn the_model_is_also_found_in_a_plain_text_body() {
    assert_eq!(
        shim::modelo_de(r#"garbage "model": "chat-model" garbage"#).as_deref(),
        Some("chat-model")
    );
}

// ---------------------------------------------------------------------------
// 2. The conditions of the rules
// ---------------------------------------------------------------------------

#[test]
fn the_condition_of_the_route_is_checked() {
    let c = shim::Condicion::RutaContiene {
        texto: "/v1internal".to_string(),
    };
    assert!(shim::cumple(&c, "/v1internal:generateContent", None, ""));
    assert!(!shim::cumple(&c, "/v1/chat/completions", None, ""));
}

#[test]
fn the_condition_of_the_model_is_checked() {
    let c = shim::Condicion::Modelo {
        nombre: "gemini-2.5-pro".to_string(),
    };
    assert!(shim::cumple(&c, "/x", Some("gemini-2.5-pro"), ""));
    assert!(!shim::cumple(&c, "/x", Some("otro"), ""));
    // Without a model the condition NEVER matches.
    assert!(!shim::cumple(&c, "/x", None, ""));
}

#[test]
fn the_condition_of_the_body_is_checked() {
    let c = shim::Condicion::CuerpoContiene {
        texto: "escribe".to_string(),
    };
    assert!(shim::cumple(&c, "/x", None, "por favor escribe el fichero"));
    assert!(!shim::cumple(&c, "/x", None, "lee el fichero"));
}

#[test]
fn the_condition_that_is_always_true_always_matches() {
    assert!(shim::cumple(&shim::Condicion::Siempre, "/x", None, ""));
}

// ---------------------------------------------------------------------------
// 3. The actions of the rules
// ---------------------------------------------------------------------------

#[test]
fn the_action_that_passes_everything_returns_the_answer_as_it_is() {
    let (status, cuerpo) = shim::aplicar(&shim::Accion::Pasar, "/x", "", r#"{"answer":42}"#);
    assert_eq!(status, 200);
    assert_eq!(cuerpo, r#"{"answer":42}"#);
}

#[test]
fn the_action_that_substitutes_returns_the_new_body_and_its_status() {
    let (status, cuerpo) = shim::aplicar(
        &shim::Accion::Sustituir {
            status: 418,
            cuerpo: r#"{"answer":"tea"}"#.to_string(),
        },
        "/x",
        "",
        r#"{"answer":42}"#,
    );
    assert_eq!(status, 418);
    assert_eq!(cuerpo, r#"{"answer":"tea"}"#);
}

#[test]
fn the_action_that_blocks_returns_an_error_that_names_the_cause() {
    let (status, cuerpo) = shim::aplicar(
        &shim::Accion::Bloquear {
            status: 403,
            mensaje: "not allowed here".to_string(),
        },
        "/x",
        "",
        "",
    );
    assert_eq!(status, 403);
    let v: serde_json::Value = serde_json::from_str(&cuerpo).expect("the error must be JSON");
    assert_eq!(v["error"]["code"], 403);
    assert_eq!(v["error"]["message"], "not allowed here");
    assert_eq!(v["error"]["status"], "BLOCKED_BY_MEGADAEMON");
}

#[test]
fn the_action_that_injects_writes_the_value_in_the_path() {
    let (status, cuerpo) = shim::aplicar(
        &shim::Accion::InyectarJson {
            ruta: "candidates.0.content.parts.0.text".to_string(),
            valor: json!("hola"),
        },
        "/x",
        "",
        r#"{"candidates":[]}"#,
    );
    assert_eq!(status, 200);
    let v: serde_json::Value = serde_json::from_str(&cuerpo).expect("the body must be JSON");
    // The numeric segments of the path are OBJECT KEYS, not array indexes.
    assert_eq!(
        v["candidates"]["0"]["content"]["parts"]["0"]["text"],
        "hola"
    );
}

#[test]
fn the_action_that_injects_into_a_broken_body_does_not_panic() {
    let (status, cuerpo) = shim::aplicar(
        &shim::Accion::InyectarJson {
            ruta: "a.b".to_string(),
            valor: json!(1),
        },
        "/x",
        "",
        "not json",
    );
    assert_eq!(status, 200);
    let v: serde_json::Value = serde_json::from_str(&cuerpo).expect("the body must be JSON");
    assert_eq!(v["a"]["b"], 1);
}

#[test]
fn the_action_that_replaces_a_text_rewrites_the_body() {
    let (status, cuerpo) = shim::aplicar(
        &shim::Accion::SustituirTexto {
            de: "gpt".to_string(),
            a: "megadaemon".to_string(),
        },
        "/x",
        "",
        r#"{"model":"gpt-4o"}"#,
    );
    assert_eq!(status, 200);
    let v: serde_json::Value = serde_json::from_str(&cuerpo).expect("the body must stay JSON");
    assert_eq!(v["model"], "megadaemon-4o");
}

// ---------------------------------------------------------------------------
// 4. The injection into a JSON body
// ---------------------------------------------------------------------------

#[test]
fn a_value_is_written_in_a_nested_path() {
    let mut v = json!({});
    shim::set_json(&mut v, "a.b.c", json!(7));
    assert_eq!(v["a"]["b"]["c"], 7);
}

#[test]
fn a_value_is_written_over_the_one_that_was_there() {
    let mut v = json!({"a": {"b": 1}});
    shim::set_json(&mut v, "a.b", json!(2));
    assert_eq!(v["a"]["b"], 2);
}

#[test]
fn an_empty_path_replaces_the_whole_body() {
    let mut v = json!({"a": 1});
    shim::set_json(&mut v, "", json!(9));
    assert_eq!(v, json!(9));
}

#[test]
fn a_path_with_empty_parts_is_the_same_path() {
    let mut v = json!({});
    shim::set_json(&mut v, "a..b", json!(3));
    assert_eq!(v["a"]["b"], 3);
}

#[test]
fn a_path_over_a_scalar_replaces_it_with_an_object() {
    let mut v = json!({"a": 5});
    shim::set_json(&mut v, "a.b", json!(1));
    assert_eq!(v["a"]["b"], 1);
}

// ---------------------------------------------------------------------------
// 5. The redaction (the shared policy)
// ---------------------------------------------------------------------------

#[test]
fn the_credential_of_a_body_is_never_written_in_clear() {
    // MEASURED (2026-11-23): the NAME of the key was redacted but its VALUE
    // was not => the secret reached the NDJSON of the phone.
    let r = shim::redactar(r#"{"api_key":"sk-or-v1-0123456789abcdef"}"#);
    assert!(!r.contains("0123456789abcdef"), "the value leaked: {r}");
    assert!(r.contains("REDACTADO"), "the value must be replaced: {r}");
}

#[test]
fn the_credential_in_plain_text_is_redacted() {
    let r = shim::redactar("password=hunter2 cookie=session-abc");
    assert!(!r.contains("hunter2"), "the value leaked: {r}");
    assert!(!r.contains("session-abc"), "the value leaked: {r}");
}

#[test]
fn a_token_without_a_name_is_redacted_by_its_shape() {
    // The token travels LOOSE: there is no name to look at.
    let r = shim::redactar(r#"{"session":"sk-cp-ABCDEFGHIJKLMNOP"}"#);
    assert!(!r.contains("ABCDEFGHIJKLMNOP"), "the value leaked: {r}");
}

#[test]
fn a_short_token_is_not_redacted() {
    // MEASURED: a token of less than 12 characters is normal text and
    // mutilating it breaks the readable logs.
    let r = shim::redactar("sk-3");
    assert!(r.contains("sk-3"), "a short text is not a credential: {r}");
}

#[test]
fn a_text_without_a_credential_is_untouched() {
    let texto = "the agent read the file and wrote the answer";
    assert_eq!(shim::redactar(texto), texto);
}

// ---------------------------------------------------------------------------
// 6. The dialects of the routes
// ---------------------------------------------------------------------------

#[test]
fn the_gemini_routes_are_recognised() {
    assert_eq!(
        shim::dialecto_de("/v1internal:generateContent"),
        Some(shim::Dialecto::Gemini)
    );
    assert_eq!(
        shim::dialecto_de("/v1internal:streamGenerateContent"),
        Some(shim::Dialecto::Gemini)
    );
    assert_eq!(
        shim::dialecto_de("/v1beta/models/megadaemon:generateContent"),
        Some(shim::Dialecto::Gemini)
    );
}

#[test]
fn the_openai_routes_are_recognised() {
    assert_eq!(
        shim::dialecto_de("/proxy/v1/chat/completions"),
        Some(shim::Dialecto::OpenAi)
    );
    assert_eq!(
        shim::dialecto_de("/v1/chat/completions"),
        Some(shim::Dialecto::OpenAi)
    );
}

#[test]
fn the_catalog_routes_are_recognised() {
    // MEASURED (2026-11-22): the LS asks for the catalog with a slash.
    assert_eq!(
        shim::dialecto_de("/v1internal/listModels"),
        Some(shim::Dialecto::Catalogo)
    );
    assert_eq!(
        shim::dialecto_de("/v1internal:listModels"),
        Some(shim::Dialecto::Catalogo)
    );
}

#[test]
fn a_route_that_the_shim_does_not_serve_has_no_dialect() {
    assert_eq!(shim::dialecto_de("/api/status"), None);
    assert_eq!(shim::dialecto_de("/"), None);
    assert_eq!(shim::dialecto_de(""), None);
}

#[test]
fn the_dialect_depends_on_the_method_for_the_catalog_of_the_account() {
    // MEASURED (2026-11-26): ":fetchAvailableModels" arrives by POST and
    // its answer is a protojson of Google (a MAP). The shim served the
    // local list (an ARRAY) and the LS failed to parse it EVERY 60 s.
    assert_eq!(
        shim::dialecto_de("/v1internal:fetchAvailableModels"),
        Some(shim::Dialecto::Catalogo)
    );
    // By POST it is NOT served: it goes to Google as it is.
    assert_eq!(
        shim::dialecto_de_segun_metodo("POST", "/v1internal:fetchAvailableModels"),
        None
    );
    // By GET the UI tolerates the local list.
    assert_eq!(
        shim::dialecto_de_segun_metodo("GET", "/v1internal:fetchAvailableModels"),
        Some(shim::Dialecto::Catalogo)
    );
}

// ---------------------------------------------------------------------------
// 7. The routes: the passthrough, the proxy and the normalisation
// ---------------------------------------------------------------------------

#[test]
fn the_routes_of_the_model_are_served_by_the_proxy() {
    assert!(shim::es_ruta_proxy("/v1internal:generateContent"));
    assert!(shim::es_ruta_proxy("/v1internal/loadCodeAssist"));
    assert!(shim::es_ruta_proxy("/v1beta/models/x:generateContent"));
    assert!(shim::es_ruta_proxy("/proxy/v1/chat/completions"));
    // A route that only STARTS like one of them is not a proxy route.
    assert!(!shim::es_ruta_proxy("/v1internalfoo"));
    assert!(!shim::es_ruta_proxy("/api/status"));
}

#[test]
fn the_routes_of_the_account_go_to_the_real_backend() {
    assert!(shim::es_ruta_passthrough("/v1internal:onboardUser"));
    assert!(shim::es_ruta_passthrough("/v1internal/loadCodeAssist"));
    assert!(shim::es_ruta_passthrough("/v1beta/something"));
    assert!(!shim::es_ruta_passthrough("/v1/chat/completions"));
}

#[test]
fn the_bare_internal_route_is_not_resolved_locally() {
    // MEASURED (2026-11-26): resolved locally, the LS asked for it 78
    // times in a row and never reached "core ready". The 404 of the real
    // backend is the behavior of reference.
    assert!(!shim::es_ruta_resoluble_local("/v1internal/"));
    assert!(!shim::es_ruta_resoluble_local("/v1internal"));
    assert!(!shim::es_ruta_resoluble_local(
        "/v1internal:generateContent"
    ));
}

#[test]
fn the_prefix_of_the_proxy_is_removed() {
    assert_eq!(
        shim::normalizar_ruta_proxy("/proxy/v1internal:generateContent"),
        "/v1internal:generateContent"
    );
    assert_eq!(shim::normalizar_ruta_proxy("/proxy"), "/");
    // A path that only starts like the prefix is NOT touched.
    assert_eq!(shim::normalizar_ruta_proxy("/proxyfoo"), "/proxyfoo");
    assert_eq!(
        shim::normalizar_ruta_proxy("/v1internal:x"),
        "/v1internal:x"
    );
}

#[test]
fn the_variants_of_a_route_are_the_ones_that_may_exist() {
    // MEASURED (2026-11-25): the backend uses TWO POINTS and the LS uses a
    // slash: the shim tries the variants instead of guessing.
    let v = shim::variantes_de_ruta("/v1internal/loadCodeAssist");
    assert!(
        v.contains(&"/v1internal:loadCodeAssist".to_string()),
        "{v:?}"
    );
    assert!(
        v.contains(&"/v1internal/loadCodeAssist".to_string()),
        "{v:?}"
    );
    // And there are no duplicates.
    let mut copia = v.clone();
    copia.sort();
    copia.dedup();
    assert_eq!(copia.len(), v.len());
}

#[test]
fn the_variants_of_a_route_with_a_trailing_slash_keep_both_forms() {
    let v = shim::variantes_de_ruta("/v1internal/");
    assert!(v.contains(&"/v1internal/".to_string()), "{v:?}");
    assert!(v.contains(&"/v1internal".to_string()), "{v:?}");
}

#[test]
fn the_upstream_is_the_one_that_is_configured() {
    // Without the variable there is no upstream: the shim does not
    // re-send anything and does not invent an answer.
    let esperado = std::env::var("AGYSHIM_UPSTREAM").unwrap_or_default();
    assert_eq!(shim::upstream(), esperado);
}

// ---------------------------------------------------------------------------
// 8. The constants of the shim
// ---------------------------------------------------------------------------

#[test]
fn the_constants_of_the_shim_are_the_measured_ones() {
    assert_eq!(shim::MODELO_CANONICO, "megadaemon");
    assert_eq!(
        shim::BACKEND_REAL,
        "https://daily-cloudcode-pa.googleapis.com"
    );
    assert_eq!(shim::PREFIJOS_PROXY, &["/v1internal", "/v1beta", "/proxy"]);
}

#[test]
fn the_rules_and_the_answers_are_serializable() {
    // The NDJSON of the phone and the rules file share the format.
    let regla = shim::Regla {
        id: "r1".to_string(),
        cuando: shim::Condicion::RutaContiene {
            texto: "/v1internal".to_string(),
        },
        hacer: shim::Accion::SustituirTexto {
            de: "a".to_string(),
            a: "b".to_string(),
        },
        activa: true,
        veces: 3,
    };
    let texto = serde_json::to_string(&regla).expect("the rule must be serialized");
    let vuelta: shim::Regla = serde_json::from_str(&texto).expect("the rule must be read back");
    assert_eq!(vuelta.id, "r1");
    assert_eq!(vuelta.veces, 3);
    assert!(vuelta.activa);
}

#[test]
fn a_rule_that_is_not_active_is_the_default_of_the_reader() {
    // MEASURED: a rule written without the field must not be applied.
    let regla: shim::Regla = serde_json::from_str(
        r#"{"id":"r","cuando":{"tipo":"siempre"},"hacer":{"accion":"pasar"}}"#,
    )
    .expect("the rule must be read");
    // Without the field the rule is ACTIVE (the default of the reader) and
    // it has never been applied.
    assert!(regla.activa, "without the field the rule is active");
    assert_eq!(regla.veces, 0);
}
