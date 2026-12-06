//! DEEP BANK of the **endpoint** bridge (`antigravity_endpoint`).
//!
//! The language server of Antigravity is patched so that it talks with the
//! gateway of MegaDaemon instead of with Google. The patch has two rules
//! that this bank pins:
//!
//!   * the URL of the destination must be EXACTLY as long as the original
//!     (the ELF cannot change its layout) and it must carry the secret of
//!     the agent;
//!   * a port that nobody listens on is refused BEFORE the binary is
//!     touched (MEASURED 2026-11-28: patching to 8080 without a listener
//!     left the app with `ERR_LLM_UNREACHABLE`).
//!
//! Everything here is pure or reads paths that do not exist on the host: no
//! network, no device.

use megadaemon_core::antigravity_endpoint as ep;
use serde_json::json;

// ---------------------------------------------------------------------------
// 1. The ports that the daemon serves
// ---------------------------------------------------------------------------

#[test]
fn the_ports_that_the_daemon_serves_are_known() {
    assert!(ep::puerto_servido(9090), "the main port");
    assert!(ep::puerto_servido(8080), "the alias of the cockpit");
    // MEASURED (2026-11-28): the 8080 is served by the web bridge of the
    // phone OR by the alias of the daemon: in both cases it answers.
    assert!(
        !ep::puerto_servido(50999),
        "with five digits the URL does not fit"
    );
    assert!(!ep::puerto_servido(3000), "3000 is not used by the agent");
    assert_eq!(ep::PUERTO_GATEWAY, 9090);
    assert_eq!(ep::PUERTOS_SERVIDOS, &[8080, 9090]);
}

#[test]
fn the_ports_with_a_listener_are_a_subset_of_the_served_ones() {
    // The function opens a loopback socket: on a host without the daemon
    // the answer is empty, but it is ALWAYS a subset of the served ports.
    let con = ep::puertos_con_listener();
    for p in &con {
        assert!(
            ep::PUERTOS_SERVIDOS.contains(p),
            "the port {p} is not served"
        );
    }
    // And they come sorted and without duplicates.
    let mut copia = con.clone();
    copia.sort_unstable();
    copia.dedup();
    assert_eq!(copia, con);
}

#[test]
fn a_port_that_the_daemon_serves_is_usable() {
    assert!(ep::puerto_usable(9090), "the daemon serves it");
    assert!(ep::puerto_usable(8080), "and the alias too");
}

// ---------------------------------------------------------------------------
// 2. The URL of the destination
// ---------------------------------------------------------------------------

#[test]
fn the_url_of_the_destination_is_exactly_as_long_as_the_original() {
    // MEASURED (2026-11-23): the original URL measures 41 bytes and the
    // patch MUST conserve the length (the binary is an ELF: changing its
    // layout breaks it).
    assert_eq!(ep::CLOUCODE_URL.len(), 41);
    for p in [9090u16, 8080, 443] {
        assert_eq!(
            ep::url_destino(p).len(),
            ep::CLOUCODE_URL.len(),
            "the port {p} must give the same length"
        );
    }
    // With five digits the secret does not fit: the patch is refused.
    assert!(!ep::url_destino_valido(50999));
}

#[test]
fn the_url_of_the_destination_points_to_the_gateway_with_the_secret() {
    let u = ep::url_destino(9090);
    assert!(u.starts_with("http://127.0.0.1:9090/mda/"), "{u}");
    assert!(
        u.contains(&ep::secreto_agente()),
        "the URL must carry the secret"
    );
    assert!(ep::url_destino_valido(9090));
}

#[test]
fn the_secret_of_the_agent_is_fifteen_hexadecimal_characters() {
    // MEASURED (2026-11-23): 21 bytes of the prefix + 15 of the secret = 41.
    assert_eq!(ep::LARGO_SECRETO, 15);
    assert_eq!(ep::PREFIJO_AGENTE, "/mda");
    let s = ep::secreto_agente();
    assert_eq!(s.len(), 15, "the secret is {s}");
    assert!(
        s.chars().all(|c| c.is_ascii_hexdigit()),
        "the secret is hexadecimal: {s}"
    );
    // And it is STABLE: the URL patched in the binary must keep working.
    assert_eq!(s, ep::secreto_agente());
}

#[test]
fn the_url_of_the_destination_is_stable_within_the_process() {
    // MEASURED (2026-11-23): the secret is created once and never changes:
    // if it changed, the patched binary would stop validating.
    assert_eq!(ep::url_destino(9090), ep::url_destino(9090));
    assert_eq!(ep::url_destino(8080), ep::url_destino(8080));
}

// ---------------------------------------------------------------------------
// 3. The prefix of the agent (the authentication of the language server)
// ---------------------------------------------------------------------------

#[test]
fn the_prefix_of_the_agent_is_removed_when_the_secret_is_the_right_one() {
    let sec = ep::secreto_agente();
    let ruta = format!("/mda/{sec}/v1internal:generateContent");
    assert_eq!(
        ep::quitar_prefijo_agente(&ruta).as_deref(),
        Some("/v1internal:generateContent")
    );
}

#[test]
fn the_prefix_with_the_padding_of_the_short_ports_is_also_removed() {
    // With a port of fewer digits the URL is padded with 'x': the language
    // server sends that padding behind the secret.
    let sec = ep::secreto_agente();
    let ruta = format!("/mda/{sec}x/v1internal:streamGenerateContent");
    assert_eq!(
        ep::quitar_prefijo_agente(&ruta).as_deref(),
        Some("/v1internal:streamGenerateContent")
    );
}

#[test]
fn a_wrong_secret_does_not_authenticate() {
    let sec = ep::secreto_agente();
    let falsa = if sec == "0123456789abcde" {
        "0123456789abcdee".to_string()
    } else {
        "0123456789abcde".to_string()
    };
    assert_eq!(
        ep::quitar_prefijo_agente(&format!("/mda/{falsa}/v1internal:x")),
        None
    );
}

#[test]
fn a_path_that_is_not_from_the_agent_is_not_authenticated() {
    assert_eq!(ep::quitar_prefijo_agente("/api/v2/dashboard"), None);
    assert_eq!(ep::quitar_prefijo_agente(""), None);
    assert_eq!(ep::quitar_prefijo_agente("/mda/"), None);
    // A secret that is not hexadecimal is refused even before comparing it.
    assert_eq!(
        ep::quitar_prefijo_agente("/mda/zzzzzzzzzzzzzzz/v1internal:x"),
        None
    );
}

// ---------------------------------------------------------------------------
// 4. The plan of the patch (it writes NOTHING)
// ---------------------------------------------------------------------------

#[test]
fn the_plan_of_a_dead_port_says_that_it_is_dead() {
    // MEASURED (2026-11-28): the patch was applied to the 8080 and the
    // daemon was not listening there => the app answered
    // ERR_LLM_UNREACHABLE and the model never arrived.
    let p = ep::plan_endpoint(50999);
    assert_eq!(
        p.get("puerto_servido").and_then(|v| v.as_bool()),
        Some(false)
    );
    assert_eq!(
        p.get("puerto_usable").and_then(|v| v.as_bool()),
        Some(false)
    );
    let aviso = p
        .get("aviso")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    assert!(
        aviso.contains("puerto_muerto"),
        "the warning must be there: {p}"
    );
}

#[test]
fn the_plan_of_a_served_port_has_no_warning() {
    let p = ep::plan_endpoint(9090);
    assert_eq!(
        p.get("puerto_servido").and_then(|v| v.as_bool()),
        Some(true)
    );
    assert_eq!(p.get("puerto_usable").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(p.get("puerto").and_then(|v| v.as_u64()), Some(9090));
    // No warning when the port is one of ours.
    assert_eq!(
        p.get("aviso").unwrap_or(&serde_json::Value::Null),
        &serde_json::Value::Null
    );
    // The URL that would be written is the one of the gateway.
    let destino = ep::url_destino(9090);
    assert!(
        destino.starts_with("http://127.0.0.1:9090/mda/"),
        "the destination is {destino}"
    );
}

#[test]
fn the_patch_to_a_dead_port_fails_before_touching_the_binary() {
    // Without a phone there is no binary: if the guard of the port is
    // BEFORE the read of the file, the error is the one of the port.
    let e = ep::aplicar_endpoint(50999, true).unwrap_err();
    assert!(
        e.contains("puerto_muerto"),
        "it must point at the dead port: {e}"
    );
    // And without confirmation nothing is touched at all.
    let e2 = ep::aplicar_endpoint(8080, false).unwrap_err();
    assert_eq!(e2, "confirm_required");
}

#[test]
fn the_gate_of_the_gui_is_not_patched_without_confirmation() {
    assert_eq!(ep::aplicar_gate(false).unwrap_err(), "confirm_required");
}

// ---------------------------------------------------------------------------
// 5. The catalog of models (what the language server asks for)
// ---------------------------------------------------------------------------

#[test]
fn the_catalog_of_models_always_has_the_canonical_one() {
    let c = ep::catalogo_gemini();
    let nombres: Vec<String> = c["models"]
        .as_array()
        .expect("the models")
        .iter()
        .map(|m| m["name"].as_str().unwrap_or("").to_string())
        .collect();
    assert!(
        nombres.contains(&"models/megadaemon".to_string()),
        "the canonical model must be there: {nombres:?}"
    );
    for m in c["models"].as_array().unwrap() {
        assert!(
            m["name"].as_str().unwrap_or("").starts_with("models/"),
            "the Gemini dialect names them models/<id>"
        );
        assert!(
            m["supportedGenerationMethods"]
                .as_array()
                .map(|a| a.iter().any(|x| x == "generateContent"))
                .unwrap_or(false),
            "every model must be able to generate"
        );
    }
}

// ---------------------------------------------------------------------------
// 6. The state of the two levers
// ---------------------------------------------------------------------------

#[test]
fn the_state_of_the_endpoint_is_read_without_a_device() {
    // There is no language server on the host: the state says so instead
    // of failing.
    let s = ep::estado();
    assert_eq!(s.get("ok").and_then(|v| v.as_bool()), Some(true));
    let endpoint = &s["endpoint"];
    assert_eq!(
        endpoint.get("url_original").and_then(|v| v.as_str()),
        Some(ep::CLOUCODE_URL)
    );
    assert_eq!(
        endpoint
            .get("puertos_servidos")
            .and_then(|v| v.as_array())
            .map(|a| a.len()),
        Some(2)
    );
    assert_eq!(
        endpoint
            .get("longitud_conservada")
            .and_then(|v| v.as_bool()),
        Some(true),
        "the URL of the destination keeps the length of the original"
    );
    // The gate of the GUI is reported too (with its error when it is not
    // there).
    assert!(s.get("gate").is_some(), "the gate must be reported");
}

#[test]
fn the_gate_of_the_gui_is_reported_when_there_is_no_bundle() {
    // There is no web bundle on the host: the plan answers with the error
    // of the read (and, when there IS a bundle, with its path).
    let g = ep::plan_gate();
    assert!(g.get("ok").is_some(), "the gate must answer");
    if g.get("ok").and_then(|v| v.as_bool()) == Some(true) {
        assert!(g.get("ruta").is_some(), "with its path");
        assert_eq!(
            g.get("de").and_then(|v| v.as_str()),
            Some(ep::GATE_CONDICION)
        );
    } else {
        assert!(g.get("error").is_some(), "the reason must be there");
    }
}

// ---------------------------------------------------------------------------
// 7. The dispatch of the tool
// ---------------------------------------------------------------------------

#[test]
fn the_dispatch_only_answers_to_its_own_name() {
    assert_eq!(ep::dispatch("otro", &json!({})), None);
}

#[test]
fn the_dispatch_answers_to_every_action_of_the_hook() {
    for accion in [
        "estado",
        "plan",
        "plan_gate",
        "catalogo",
        "aplicar",
        "aplicar_gate",
        "restaurar",
    ] {
        let v = ep::dispatch("antigravity_endpoint", &json!({ "action": accion }))
            .expect("the tool always answers");
        assert_eq!(
            v.get("accion").and_then(|x| x.as_str()),
            Some(accion),
            "the action {accion} must be reported"
        );
        assert!(v.get("resultado").is_some(), "the result of {accion}");
    }
}

#[test]
fn an_unknown_action_is_refused_with_the_list_of_the_known_ones() {
    let v = ep::dispatch("antigravity_endpoint", &json!({ "action": "inventada" })).unwrap();
    assert_eq!(
        v.pointer("/resultado/error").and_then(|x| x.as_str()),
        Some("accion_desconocida")
    );
    let acciones = v
        .pointer("/resultado/acciones")
        .and_then(|x| x.as_array())
        .expect("the list of the actions");
    assert!(acciones.iter().any(|a| a == "catalogo"));
}

#[test]
fn an_empty_action_is_the_state() {
    let v = ep::dispatch("antigravity_endpoint", &json!({})).unwrap();
    assert_eq!(
        v.get("accion").and_then(|x| x.as_str()),
        Some("estado"),
        "the default action is the state"
    );
}
