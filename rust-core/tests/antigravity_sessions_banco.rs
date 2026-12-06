//! DEEP BANK of the **sessions** of Antigravity (`antigravity_sessions`).
//!
//! The sessions are the state of the agent: which conversations are
//! running, which are stuck, which are dead, and how they hang from each
//! other. This bank exercises:
//!
//!   * the parser of the ISO timestamps (no external crate);
//!   * the NORMALIZATION of the raw state (the rules measured on the
//!     phone: killed ⇒ MUERTA, IDLE with work ⇒ COLGADA, …);
//!   * the reader of the index of conversations (SQLite, READ ONLY) over a
//!     temporary database: the tree of sub-agents, the orphans and the
//!     correlation with the NDJSON of the shim.

use megadaemon_core::antigravity_sessions as ses;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Helpers: a temporary installation with a synthetic index
// ---------------------------------------------------------------------------

fn tmp_app(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("md_agy_ses_banco_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(p.join("daemon")).unwrap();
    p
}

/// The schema of the real index of conversations (the one of the phone).
fn seed_index(app_dir: &Path) {
    let db = app_dir.join("conversation_summaries.db");
    let con = rusqlite::Connection::open(&db).unwrap();
    con.execute_batch(
        "CREATE TABLE conversation_summaries (
            conversation_id text PRIMARY KEY,
            title text NOT NULL DEFAULT '',
            preview text NOT NULL DEFAULT '',
            step_count integer NOT NULL DEFAULT 0,
            last_modified_time datetime NOT NULL,
            workspace_uris text NOT NULL DEFAULT '[]',
            status text NOT NULL DEFAULT '',
            source text NOT NULL DEFAULT '',
            project_id text NOT NULL DEFAULT '',
            agent_name text NOT NULL DEFAULT '',
            parent_conversation_id text NOT NULL DEFAULT '',
            nesting_depth integer NOT NULL DEFAULT 0,
            battle_id text NOT NULL DEFAULT '',
            winning_conversation_id text NOT NULL DEFAULT '',
            not_fully_idle numeric NOT NULL DEFAULT false,
            killed numeric NOT NULL DEFAULT false,
            last_user_input_time datetime NOT NULL DEFAULT '',
            last_user_input_step_index integer NOT NULL DEFAULT -1
        );",
    )
    .unwrap();
    // A root that is running right now.
    con.execute(
        "INSERT INTO conversation_summaries (conversation_id, title, step_count, last_modified_time, status, project_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        rusqlite::params![
            "root-1",
            "Principal",
            42,
            "2099-01-01 10:00:00+00:00",
            "CASCADE_RUN_STATUS_RUNNING",
            "proj-1"
        ],
    )
    .unwrap();
    // A sub-agent that was KILLED (the MEASURED case).
    con.execute(
        "INSERT INTO conversation_summaries (conversation_id, title, step_count, last_modified_time, status, agent_name, parent_conversation_id, nesting_depth, not_fully_idle, killed, project_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, 0, 1, ?8)",
        rusqlite::params![
            "child-dead",
            "Subagente muerto",
            180,
            "2020-01-01 00:00:00+00:00",
            "CASCADE_RUN_STATUS_IDLE",
            "self",
            "root-1",
            "proj-1"
        ],
    )
    .unwrap();
    // An IDLE that still has work pending (the other MEASURED case).
    con.execute(
        "INSERT INTO conversation_summaries (conversation_id, title, step_count, last_modified_time, status, not_fully_idle, killed, project_id)
         VALUES (?1, ?2, ?3, ?4, ?5, 1, 0, '')",
        rusqlite::params![
            "root-stuck",
            "Idle con trabajo",
            10,
            "2020-05-05 12:00:00+00:00",
            "CASCADE_RUN_STATUS_IDLE"
        ],
    )
    .unwrap();
}

// ---------------------------------------------------------------------------
// 1. The parser of the timestamps (no external crate)
// ---------------------------------------------------------------------------

#[test]
fn an_iso_timestamp_is_parsed_into_seconds() {
    assert_eq!(ses::parse_iso_utc_secs("1970-01-01T00:00:00"), Some(0));
    assert_eq!(
        ses::parse_iso_utc_secs("2020-01-01T00:00:00"),
        Some(1577836800)
    );
    assert_eq!(
        ses::parse_iso_utc_secs("2026-11-22T10:00:00"),
        Some(1795341600)
    );
    // A leap day is a real day.
    assert_eq!(
        ses::parse_iso_utc_secs("2024-02-29T23:59:59"),
        Some(1709251199)
    );
}

#[test]
fn the_space_is_accepted_as_the_separator() {
    assert_eq!(
        ses::parse_iso_utc_secs("2026-11-22 10:00:00"),
        Some(1795341600)
    );
    // And the fractions of a second are ignored (the order is preserved).
    assert_eq!(
        ses::parse_iso_utc_secs("2026-11-22T10:00:00.123456Z"),
        Some(1795341600)
    );
}

#[test]
fn a_timestamp_that_is_not_one_is_refused() {
    for ts in [
        "",
        "not a timestamp",
        "2026-11-22",
        "2026-13-01T00:00:00", // month 13
        "2026-11-32T00:00:00", // day 32
        "2026-11-22T24:00:00", // hour 24
        "2026-11-22T00:60:00", // minute 60
        "2026-11-22T00:00:60", // second 60
        "2026-11-22X10:00:00", // wrong separator
        "aaaa-11-22T10:00:00", // not numbers
    ] {
        assert_eq!(
            ses::parse_iso_utc_secs(ts),
            None,
            "the timestamp {ts:?} must be refused"
        );
    }
}

#[test]
fn a_timestamp_before_the_epoch_is_refused() {
    // The algorithm only counts the days since 1970: before it, there is
    // nothing to say.
    assert_eq!(ses::parse_iso_utc_secs("1969-12-31T23:59:59"), None);
}

// ---------------------------------------------------------------------------
// 2. The normalization of the raw state (the MEASURED rules)
// ---------------------------------------------------------------------------

#[test]
fn a_killed_sub_agent_is_dead() {
    assert_eq!(
        ses::estado_normalizado("CASCADE_RUN_STATUS_RUNNING", 1, 0, false),
        "MUERTA"
    );
    // Even if it says that it is idle: the kill wins.
    assert_eq!(
        ses::estado_normalizado("CASCADE_RUN_STATUS_IDLE", 1, 0, false),
        "MUERTA"
    );
}

#[test]
fn an_idle_with_work_pending_is_stuck() {
    // MEASURED (2026-11-23): "idle" with not_fully_idle=1 means it has work
    // pending: the agent is stuck, not idle.
    assert_eq!(
        ses::estado_normalizado("CASCADE_RUN_STATUS_IDLE", 0, 1, false),
        "COLGADA"
    );
}

#[test]
fn a_real_idle_is_idle() {
    assert_eq!(
        ses::estado_normalizado("CASCADE_RUN_STATUS_IDLE", 0, 0, false),
        "IDLE"
    );
}

#[test]
fn an_old_running_session_is_stuck() {
    // A zombie: active and untouched for more than 24 h.
    assert_eq!(
        ses::estado_normalizado("CASCADE_RUN_STATUS_RUNNING", 0, 0, true),
        "COLGADA"
    );
}

#[test]
fn the_rest_is_in_course() {
    assert_eq!(
        ses::estado_normalizado("CASCADE_RUN_STATUS_RUNNING", 0, 0, false),
        "EN_CURSO"
    );
    assert_eq!(ses::estado_normalizado("", 0, 0, false), "EN_CURSO");
    // The state is matched as a SUBSTRING: the raw state has the prefix.
    assert_eq!(
        ses::estado_normalizado("CASCADE_RUN_STATUS_IDLE_X", 0, 0, false),
        "IDLE"
    );
}

// ---------------------------------------------------------------------------
// 3. The index of the conversations (READ ONLY)
// ---------------------------------------------------------------------------

#[test]
fn an_installation_without_an_index_has_no_sessions() {
    let dir = tmp_app("vacio");
    let lista = ses::sesiones_en(&dir).expect("an installation without an index is not an error");
    assert!(lista.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_sessions_are_read_with_their_normalized_state() {
    let dir = tmp_app("lectura");
    seed_index(&dir);
    let lista = ses::sesiones_en(&dir).expect("the index must be read");
    assert_eq!(lista.len(), 3);

    let running = lista
        .iter()
        .find(|s| s.conversation_id == "root-1")
        .unwrap();
    assert_eq!(running.titulo, "Principal");
    assert_eq!(running.pasos, 42);
    assert_eq!(running.estado_norm, "EN_CURSO");
    assert_eq!(running.padre, None, "a root has no parent");
    assert_eq!(running.profundidad, 0);

    let dead = lista
        .iter()
        .find(|s| s.conversation_id == "child-dead")
        .unwrap();
    assert_eq!(dead.estado_norm, "MUERTA");
    assert_eq!(dead.killed, 1);
    assert_eq!(dead.padre.as_deref(), Some("root-1"));
    assert_eq!(dead.profundidad, 1);
    assert_eq!(dead.agente, "self");

    let stuck = lista
        .iter()
        .find(|s| s.conversation_id == "root-stuck")
        .unwrap();
    assert_eq!(stuck.estado_norm, "COLGADA");
    assert_eq!(stuck.no_idle, 1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_state_of_the_sessions_is_counted() {
    let dir = tmp_app("estado");
    seed_index(&dir);
    let e = ses::estado_en(&dir).expect("the state must be read");
    assert_eq!(e.total, 3);
    assert_eq!(e.muertas, 1);
    assert_eq!(e.con_padre, 1);
    assert!(e.db_legible, "the index is there");
    // The detail tells the numbers in a sentence.
    assert!(e.detalle.contains("3 conversaciones"), "{}", e.detalle);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_dead_and_the_stuck_are_listed() {
    let dir = tmp_app("muertas");
    seed_index(&dir);
    let muertas = ses::muertas_en(&dir).unwrap();
    assert_eq!(muertas.len(), 1);
    assert_eq!(muertas[0].conversation_id, "child-dead");

    let colgadas = ses::colgadas_en(&dir).unwrap();
    // The killed one and the idle-with-work one.
    assert_eq!(colgadas.len(), 2);
    let ids: Vec<&str> = colgadas
        .iter()
        .map(|s| s.conversation_id.as_str())
        .collect();
    assert!(ids.contains(&"child-dead"), "{ids:?}");
    assert!(ids.contains(&"root-stuck"), "{ids:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_tree_of_the_sub_agents_is_built() {
    let dir = tmp_app("arbol");
    seed_index(&dir);
    let arbol = ses::arbol_en(&dir, None).expect("the tree must be built");
    assert_eq!(arbol["total"], 3);
    let raices = arbol["raices"].as_array().expect("the roots");
    // Two roots: the running one and the idle-with-work one.
    assert_eq!(raices.len(), 2, "the killed one hangs from its parent");
    let principal = raices
        .iter()
        .find(|r| r["conversation_id"] == "root-1")
        .expect("the principal one");
    assert_eq!(principal["hijos"].as_array().map(|h| h.len()), Some(1));
    assert_eq!(principal["hijos"][0]["conversation_id"], "child-dead");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_tree_of_a_conversation_that_does_not_exist_is_an_error() {
    let dir = tmp_app("arbol-fallido");
    seed_index(&dir);
    let e = ses::arbol_en(&dir, Some("no-existe")).unwrap_err();
    assert!(
        e.contains("no-existe"),
        "the reason must say which one: {e}"
    );
    // An empty id is the whole tree, not an error.
    assert!(ses::arbol_en(&dir, Some("")).is_ok());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_orphans_of_the_index_are_seen_and_the_repair_asks_for_confirmation() {
    let dir = tmp_app("huerfanas");
    seed_index(&dir);
    // "root-stuck" has an EMPTY project_id: it is an orphan.
    let p = ses::proyectos_en(&dir);
    assert_eq!(p["ok"], true);
    assert_eq!(p["sin_project_id"], 1);
    assert_eq!(p["huerfanas"].as_array().map(|h| h.len()), Some(1));
    assert_eq!(p["huerfanas"][0]["conversation_id"], "root-stuck");
    // The projects that ARE there.
    let proyectos = p["proyectos"].as_array().expect("the projects");
    assert_eq!(proyectos.len(), 1);
    assert_eq!(proyectos[0]["id"], "proj-1");
    assert_eq!(proyectos[0]["conversaciones"], 2);

    // Without confirmation nothing is touched.
    let r = ses::reparar_proyectos_en(&dir, false);
    assert_eq!(r["ok"], false);
    assert_eq!(r["error"], "confirmation_required");
    assert_eq!(
        ses::proyectos_en(&dir)["sin_project_id"],
        1,
        "nothing was deleted"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_repair_of_the_orphans_deletes_them_and_leaves_a_backup() {
    let dir = tmp_app("reparacion");
    seed_index(&dir);
    let r = ses::reparar_proyectos_en(&dir, true);
    assert_eq!(r["ok"], true, "{}", r);
    assert_eq!(r["borradas"], 1);
    // The backup exists and the orphan is gone.
    let backup = r["backup"].as_str().expect("the backup");
    assert!(
        Path::new(backup).exists(),
        "the backup must be there: {backup}"
    );
    assert_eq!(ses::proyectos_en(&dir)["sin_project_id"], 0);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// 4. The other files of the installation
// ---------------------------------------------------------------------------

#[test]
fn the_tasks_of_the_daemon_are_read_and_broken_ones_are_refused() {
    let dir = tmp_app("tasks");
    std::fs::write(
        dir.join("daemon").join("tasks.json"),
        r#"[{"id":"t1","name":"Loop"}]"#,
    )
    .unwrap();
    let v = ses::tareas_daemon_en(&dir).expect("the tasks must be read");
    assert_eq!(v[0]["id"], "t1");

    std::fs::write(dir.join("daemon").join("tasks.json"), "{not json").unwrap();
    let e = ses::tareas_daemon_en(&dir).unwrap_err();
    assert!(
        e.contains("tasks.json"),
        "the reason must name the file: {e}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_log_of_the_daemon_is_read_from_the_end() {
    let dir = tmp_app("log");
    std::fs::write(
        dir.join("daemon").join("daemon.log"),
        "one
two
three
four
",
    )
    .unwrap();
    let lineas = ses::daemon_log_en(&dir, 2).expect("the log must be read");
    assert_eq!(lineas, vec!["three".to_string(), "four".to_string()]);
    // A tail of zero is one line (it never divides by zero).
    let una = ses::daemon_log_en(&dir, 0).unwrap();
    assert_eq!(una.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_log_that_does_not_exist_is_an_error_with_its_name() {
    let dir = tmp_app("log-vacio");
    let e = ses::daemon_log_en(&dir, 10).unwrap_err();
    assert!(
        e.contains("daemon.log"),
        "the reason must name the file: {e}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_detail_of_a_session_that_does_not_exist_is_an_error() {
    let dir = tmp_app("detalle");
    seed_index(&dir);
    let e = ses::detalle_sesion_en(&dir, "no-existe", 10).unwrap_err();
    assert!(
        e.contains("no-existe"),
        "the reason must say which one: {e}"
    );
    // An empty id is refused BEFORE touching the index.
    let e2 = ses::detalle_sesion_en(&dir, "", 10).unwrap_err();
    assert!(
        e2.contains("conversation_id"),
        "the reason must be clear: {e2}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_detail_of_a_session_brings_its_children_and_its_transcript() {
    let dir = tmp_app("detalle-ok");
    seed_index(&dir);
    // A transcript of the session.
    let brain = dir
        .join("brain")
        .join("root-1")
        .join(".system_generated")
        .join("logs");
    std::fs::create_dir_all(&brain).unwrap();
    std::fs::write(
        brain.join("transcript.jsonl"),
        "{\"step_index\":1,\"type\":\"user\",\"content\":\"hola\"}\n",
    )
    .unwrap();

    let d = ses::detalle_sesion_en(&dir, "root-1", 10).expect("the detail must be built");
    assert_eq!(d["resumen"]["conversation_id"], "root-1");
    assert_eq!(d["hijos"].as_array().map(|h| h.len()), Some(1));
    assert_eq!(d["transcript"]["exists"], true);
    assert_eq!(d["transcript"]["total_steps"], 1);
    assert_eq!(d["transcript"]["tail"][0]["content_preview"], "hola");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_tokens_and_the_model_of_a_session_that_has_no_db_are_reported() {
    let dir = tmp_app("tokens");
    let v = ses::tokens_y_modelo_en(&dir, "no-existe");
    assert_eq!(v["ok"], false);
    assert_eq!(v["tokens"], 0);
    assert_eq!(v["modelo"], "");
    // An empty id is refused with a reason.
    let v2 = ses::tokens_y_modelo_en(&dir, "");
    assert_eq!(v2["ok"], false);
    assert!(v2["motivo"]
        .as_str()
        .unwrap_or("")
        .contains("conversation_id"));
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// 5. The correlation with the NDJSON of the shim
// ---------------------------------------------------------------------------

#[test]
fn the_correlation_without_a_ndjson_is_empty_and_not_an_error() {
    let dir = tmp_app("correlacion-vacia");
    seed_index(&dir);
    let ndjson = dir.join("no-existe.ndjson");
    let c = ses::correlacion_shim_de(&dir, &ndjson, 100).expect("the correlation must answer");
    assert_eq!(c["ok"], true);
    // Without an NDJSON the answer is the "there is nothing yet" one: the
    // count is under "entradas" (the one of the normal answer is
    // "entradas_totales").
    assert_eq!(c["entradas"], 0);
    assert!(c["nota"].as_str().unwrap_or("").contains("NDJSON"), "{c}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_entries_of_the_shim_are_correlated_with_the_session_that_made_them() {
    let dir = tmp_app("correlacion");
    seed_index(&dir);
    let ndjson = dir.join("shim.ndjson");
    // The window of "root-1" is the one of its last modification: the
    // entry has to fall inside it.
    // The window of "root-1" is the one of its last modification
    // (2099-01-01T10:00:00 = 4070944800) minus one hour when the session has
    // no input registered.
    let dentro = 4070944740u64;
    let fuera = 1000u64; // long before any session
    std::fs::write(
        &ndjson,
        format!(
            "{{\"ts\":{dentro},\"requested_model\":\"megadaemon\",\"real_model\":\"minimax-m3.1-flash\",\"substituted\":true}}\n             {{\"ts\":{fuera},\"requested_model\":\"otro\",\"real_model\":\"otro\",\"substituted\":false}}\n"
        ),
    )
    .unwrap();

    let c = ses::correlacion_shim_de(&dir, &ndjson, 100).expect("the correlation must answer");
    assert_eq!(c["entradas_totales"], 2);
    // The session whose window contains the entry.
    let con_traza = c["correlacion"].as_array().expect("the correlation");
    let root = con_traza
        .iter()
        .find(|s| s["conversation_id"] == "root-1")
        .expect("the root must be correlated");
    assert_eq!(root["entradas_shim"], 1, "only the entry of its window");
    assert_eq!(root["modelos_pedidos"][0], "megadaemon");
    assert_eq!(root["modelos_reales"][0], "minimax-m3.1-flash");
    assert_eq!(root["sustituciones"], 1);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// 6. The store proto (the source of truth of the app)
// ---------------------------------------------------------------------------

#[test]
fn the_store_is_cleaned_of_the_orphans() {
    let dir = tmp_app("store");
    // A store with three records: field 1 = a record whose field 1 is the
    // conversation_id.
    let mut store: Vec<u8> = Vec::new();
    for id in ["c1", "c2", "huerfana"] {
        let mut registro: Vec<u8> = Vec::new();
        let bytes = id.as_bytes().to_vec();
        registro.push(0x0a); // field 1, wire type 2
        registro.push(bytes.len() as u8);
        registro.extend_from_slice(&bytes);
        store.push(0x0a);
        store.push(registro.len() as u8);
        store.extend_from_slice(&registro);
    }
    std::fs::write(dir.join("agyhub_summaries_proto.pb"), &store).unwrap();

    // Without the orphan in the set, nothing is touched.
    let vacio: HashSet<String> = HashSet::new();
    assert_eq!(ses::limpiar_store_en(&dir, &vacio).unwrap(), (0, 3));

    // With it, ONLY that record is removed.
    let ids: HashSet<String> = ["huerfana".to_string()].into_iter().collect();
    assert_eq!(ses::limpiar_store_en(&dir, &ids).unwrap(), (1, 3));
    let nuevo = std::fs::read(dir.join("agyhub_summaries_proto.pb")).unwrap();
    let texto = String::from_utf8_lossy(&nuevo);
    assert!(!texto.contains("huerfana"), "the orphan is still there");
    assert!(
        texto.contains("c1") && texto.contains("c2"),
        "the healthy ones were lost"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_installation_without_a_store_has_nothing_to_clean() {
    let dir = tmp_app("store-vacio");
    let ids: HashSet<String> = ["c1".to_string()].into_iter().collect();
    assert_eq!(ses::limpiar_store_en(&dir, &ids).unwrap(), (0, 0));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_conversation_databases_of_the_orphans_are_aparted() {
    let dir = tmp_app("apartar");
    let convs = dir.join("conversations");
    std::fs::create_dir_all(&convs).unwrap();
    std::fs::write(convs.join("c1.db"), "uno").unwrap();
    std::fs::write(convs.join("huerfana.db"), "dos").unwrap();

    let ids: HashSet<String> = ["huerfana".to_string()].into_iter().collect();
    let apartadas = ses::apartar_conversaciones_en(&dir, &ids, 42);
    assert_eq!(apartadas.len(), 1);
    assert!(
        apartadas[0].ends_with("huerfana.db.bak-megadaemon-42"),
        "{apartadas:?}"
    );
    // The healthy one is NOT touched.
    assert!(convs.join("c1.db").exists(), "the healthy one was moved");
    assert!(
        !convs.join("huerfana.db").exists(),
        "the orphan was not moved"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
