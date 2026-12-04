//! The EXTREME battery of agentic tests.
//!
//! MEASURED (2026-12-04, the boss): "una vez termines, bateria extrema de
//! tests agenticos de todo tipo".  This bank exercises the agent end to end
//! WITHOUT network and without the phone: the planner (every shape a model
//! answers in, the invented kinds, the empty answers), the task kinds it is
//! allowed to produce, the run persistence, the tool catalogue of the chat,
//! the mode of an account and the budget rules.
use megadaemon_core::agent_core as core;
use megadaemon_core::api_registry as registry;
use serde_json::{json, Value};

fn kinds() -> Vec<&'static str> {
    core::is_known_kind_list()
}

#[test]
fn el_planificador_entiende_las_tres_formas_y_no_inventa() {
    let con_valla = "Here you go:\n```json\n[{\"kind\":\"device.overview\",\"payload\":{}}]\n```";
    let t = core::extraer_tareas(con_valla, "estado");
    assert!(!t.is_empty(), "a fenced JSON array is understood");

    let lineas = "device.overview|{}\ncapabilities.verify|{}";
    assert_eq!(
        core::extraer_tareas(lineas, "estado").len(),
        2,
        "two lines, two tasks"
    );

    let prosa = "First I would run device.overview and then capabilities.verify.";
    assert_eq!(
        core::extraer_tareas(prosa, "estado").len(),
        2,
        "the kinds mentioned in prose"
    );

    assert!(core::extraer_tareas("[{\"kind\":\"no.existe\"}]", "g").is_empty());
    assert!(core::extraer_tareas("", "g").is_empty());
    assert!(core::extraer_tareas("I cannot help with that.", "g").is_empty());
}

#[test]
fn el_planificador_no_repite_tareas_ni_pasa_de_cuatro() {
    let repetidas = "device.overview|{}\ndevice.overview|{}\ndevice.overview|{}";
    assert_eq!(
        core::extraer_tareas(repetidas, "g").len(),
        1,
        "the same kind is not planned twice"
    );
    let muchas = (0..20)
        .map(|_| "device.overview|{}".to_string())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        core::extraer_tareas(&muchas, "g").len() <= 4,
        "at most four tasks"
    );
}

#[test]
fn todo_kind_conocido_es_aceptado_por_el_planificador() {
    for k in kinds() {
        let t = core::extraer_tareas(&format!("{k}|{{}}"), "g");
        assert_eq!(t.len(), 1, "the known kind {k} must be accepted");
        assert_eq!(t[0].kind, k);
    }
}

#[test]
fn un_kind_inventado_nunca_entra_en_el_plan() {
    for falso in [
        "rm.rf",
        "shell.exec",
        "device.overviewx",
        "device",
        "overview",
        "../../etc/passwd",
        "device.overview; rm -rf /",
    ] {
        let t = core::extraer_tareas(&format!("{falso}|{{}}"), "g");
        assert!(
            t.iter().all(|x| kinds().contains(&x.kind.as_str())),
            "the invented kind {falso} must not enter"
        );
    }
}

#[test]
fn el_payload_invalido_se_convierte_en_una_consulta() {
    let t = core::extraer_tareas("device.overview|esto no es json", "mi objetivo");
    assert_eq!(t.len(), 1);
    assert!(t[0].payload.is_object(), "the payload is an object");
}

#[test]
fn el_plan_heuristico_siempre_devuelve_algo_util() {
    let largo = "a".repeat(5000);
    for goal in [
        "",
        "   ",
        "hola",
        "sincroniza mis conversaciones",
        "dime el estado del sistema",
        "busca en mis conversaciones lo de ayer",
        "un objetivo que no existe",
        "\u{1F680}\u{1F680}",
        largo.as_str(),
    ] {
        let p = core::heuristic_plan(goal);
        assert!(!p.tasks.is_empty(), "the heuristic always plans something");
        for t in &p.tasks {
            assert!(kinds().contains(&t.kind.as_str()), "known kind: {}", t.kind);
        }
    }
}

#[test]
fn las_tareas_del_plan_llevan_prioridad_y_sin_dependencias() {
    let p = core::heuristic_plan("sincroniza mis conversaciones y mira las alertas");
    for t in &p.tasks {
        assert!(t.priority > 0, "a task has a priority");
        assert!(
            t.deps.is_empty(),
            "the heuristic plans without dependencies"
        );
    }
}

#[test]
fn el_chat_ofrece_tools_reales_del_catalogo() {
    let tools = megadaemon_core::llm_gateway::tools_para_el_chat();
    assert!(!tools.is_empty(), "the chat offers tools");
    let defs = megadaemon_core::mcp_ext::tool_definitions();
    for t in &tools {
        let f = t.get("function").expect("each tool is an OpenAI function");
        let nombre = f.get("name").and_then(|n| n.as_str()).unwrap_or_default();
        assert!(!nombre.is_empty(), "a tool has a name");
        assert!(
            f.get("parameters").is_some(),
            "a tool has its schema: {nombre}"
        );
        let existe = defs
            .as_array()
            .map(|a| {
                a.iter()
                    .any(|d| d.get("name").and_then(|n| n.as_str()) == Some(nombre))
            })
            .unwrap_or(false);
        assert!(existe, "the tool {nombre} exists in the catalogue");
    }
}

#[test]
fn las_tools_del_chat_no_son_las_peligrosas() {
    for t in megadaemon_core::llm_gateway::tools_para_el_chat() {
        let nombre = t
            .get("function")
            .and_then(|f| f.get("name"))
            .and_then(|n| n.as_str())
            .unwrap_or_default();
        for prohibido in ["borrar", "delete", "restore", "factory", "flash", "rom"] {
            assert!(
                !nombre.contains(prohibido),
                "the chat must not offer {nombre}"
            );
        }
    }
}

#[test]
fn el_modo_de_una_cuenta_se_deriva_y_se_declara() {
    use megadaemon_core::delegate::{modo_de, modo_de_cuenta, ProviderAccount};
    assert_eq!(modo_de("local"), "local");
    let mut c = ProviderAccount::default();
    c.auth_kind = "bearer".into();
    c.modo = String::new();
    assert_eq!(modo_de_cuenta(&c), "remoto");
    c.modo = "hibrido".into();
    assert_eq!(modo_de_cuenta(&c), "hibrido");
    c.modo = "local".into();
    assert_eq!(modo_de_cuenta(&c), "local");
    c.modo = "hybrid".into();
    assert_eq!(modo_de_cuenta(&c), "hibrido");
    c.modo = "lo que sea".into();
    assert_eq!(
        modo_de_cuenta(&c),
        "remoto",
        "an unknown mode falls back to remote"
    );
}

#[test]
fn toda_ruta_de_la_api_v2_tiene_exactamente_una_descripcion() {
    let desc = megadaemon_core::webui::route_descriptions();
    for (m, p) in megadaemon_core::webui::api_v2_routes() {
        let n = desc
            .iter()
            .filter(|(dm, dp, _)| *dm == m && *dp == p)
            .count();
        assert_eq!(n, 1, "the route {m} {p} has exactly one description");
    }
}

#[test]
fn ninguna_ruta_v2_se_declara_dos_veces() {
    let rutas = megadaemon_core::webui::api_v2_routes();
    for (i, (m, p)) in rutas.iter().enumerate() {
        for (j, (m2, p2)) in rutas.iter().enumerate() {
            if i < j {
                assert!(!(m == m2 && p == p2), "the route {m} {p} is declared twice");
            }
        }
    }
}

#[test]
fn una_capacidad_tiene_siempre_ruta_canonica() {
    for (ruta, clase) in registry::RUTAS_V1 {
        match clase {
            registry::Clase::Capacidad => {
                let canonica =
                    registry::canonica_de_todas(ruta).expect("a capability has a canonical path");
                assert!(canonica.starts_with("/api/v2/"), "{ruta} -> {canonica}");
                assert!(
                    registry::v1_de_canonica(&canonica).is_some(),
                    "{canonica} is served"
                );
            }
            registry::Clase::Superada(c) => {
                assert!(c.starts_with("/api/v2"), "{ruta} points to a v2 route")
            }
            registry::Clase::Protocolo => assert!(
                registry::canonica_de_todas(ruta).is_none(),
                "a protocol does not move: {ruta}"
            ),
            registry::Clase::Canonica => {}
        }
    }
}

#[test]
fn el_registro_de_la_api_no_tiene_rutas_repetidas() {
    let mut vistas: Vec<&str> = Vec::new();
    for (ruta, _) in registry::RUTAS_V1 {
        assert!(
            !vistas.contains(ruta),
            "the route {ruta} is twice in the registry"
        );
        vistas.push(ruta);
    }
}

#[test]
fn el_mapa_de_protocolos_cubre_los_esenciales() {
    let c = registry::catalogo();
    let lista = c["protocols"].as_array().expect("the protocols");
    for esencial in ["mcp", "adb", "frida", "sqlite", "drive", "github", "llm"] {
        assert!(
            lista.iter().any(|p| p["id"].as_str() == Some(esencial)),
            "the map covers {esencial}"
        );
    }
    for p in lista {
        assert!(
            p["what"].as_str().map(|s| !s.is_empty()).unwrap_or(false),
            "says what it is"
        );
        assert!(
            p["how"].as_str().map(|s| !s.is_empty()).unwrap_or(false),
            "says how it is spoken"
        );
        assert!(
            p["where"].as_str().map(|s| !s.is_empty()).unwrap_or(false),
            "says where it lives"
        );
        assert!(
            !p["operations"]
                .as_array()
                .map(|a| a.is_empty())
                .unwrap_or(true),
            "has operations"
        );
    }
}

#[test]
fn los_runs_se_guardan_y_se_vuelven_a_leer() {
    let p = core::heuristic_plan("dime el estado del sistema");
    let resultados =
        vec![json!({ "id": "t1", "kind": p.tasks[0].kind, "ok": true, "result": "hecho" })];
    let id = core::guardar_run("dime el estado del sistema", &p, &resultados);
    assert!(!id.is_empty(), "the run is saved");
    // MEASURED (2026-12-04, CI): the tests of this battery run IN PARALLEL and
    // another one saves runs too, so "the first one" is not necessarily this
    // one: the run is looked up by its id.
    let runs = core::runs_recientes(50);
    let lista = runs["runs"].as_array().expect("the runs");
    let mio = lista
        .iter()
        .find(|r| r["id"].as_str() == Some(id.as_str()))
        .expect("the run that was just saved is in the list");
    assert_eq!(mio["goal"].as_str(), Some("dime el estado del sistema"));
    assert_eq!(mio["results"][0]["result"].as_str(), Some("hecho"));
}

#[test]
fn un_run_sin_resultados_no_revienta() {
    let p = core::heuristic_plan("nada");
    let id = core::guardar_run("nada", &p, &[]);
    assert!(!id.is_empty());
    assert!(core::runs_recientes(5)["ok"].as_bool().unwrap_or(false));
}

#[test]
fn los_runs_recientes_devuelven_los_mas_nuevos_primero() {
    let p = core::heuristic_plan("a");
    let mut ids: Vec<String> = Vec::new();
    for i in 0..3 {
        ids.push(core::guardar_run(&format!("objetivo {i}"), &p, &[]));
    }
    let runs = core::runs_recientes(50);
    let lista = runs["runs"].as_array().expect("the runs");
    // The runs of THIS test, in the order the API returns them (the newest
    // first): the battery runs in parallel, so only their relative order is
    // asserted.
    let mios: Vec<&Value> = lista
        .iter()
        .filter(|r| ids.iter().any(|id| r["id"].as_str() == Some(id.as_str())))
        .collect();
    assert_eq!(mios.len(), 3, "the three runs are in the list");
    assert_eq!(
        mios[0]["goal"].as_str(),
        Some("objetivo 2"),
        "the newest is first"
    );
    assert_eq!(
        mios[2]["goal"].as_str(),
        Some("objetivo 0"),
        "the oldest is last"
    );
}

#[test]
fn el_presupuesto_diario_dice_de_donde_viene_su_tope() {
    let snap = megadaemon_core::providers::daily_budget_snapshot();
    assert!(
        snap.get("limit_source").is_some(),
        "the snapshot says where the cap comes from"
    );
}

#[test]
fn la_lista_de_kinds_no_tiene_duplicados() {
    let mut vistas: Vec<&str> = Vec::new();
    for k in kinds() {
        assert!(!vistas.contains(&k), "the kind {k} is twice");
        vistas.push(k);
    }
    assert!(!vistas.is_empty(), "there are kinds");
}
