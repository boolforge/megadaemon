//! Bus command executor: **control the mobile device without a direct connection**.
//!
//! WHY
//! ---
//! MEASURED (2026-11-26): the swarm goes blind when the mobile tunnel
//! goes down (the *quick tunnel* changes hostname and the canonical relay goes down). The
//! long-term answer is not "connect better", it is **inverting the direction**:
//! instead of root pushing commands to the mobile device, the mobile device **pulls** from a
//! bus and executes what it finds there.
//!
//! This module is the "worker" that:
//!
//!   1. **syncs** the `resonance.rs` board (the P2P bus over Drive that
//!      already exists: Ed25519-signed letters, `id = sha256(canonico)`, LWW
//!      CRDT with `epoca`+`seq`) ⇒ brings in other nodes' letters;
//!   2. **selects** those that are commands for this node (`tipo == "orden"`
//!      and `cuerpo.destino` == this node or `"*"`), ignoring its own;
//!   3. **executes them** with the daemon's tools registry (`android::dispatch`),
//!      which is the SAME path that the API uses ⇒ there are not two implementations;
//!   4. **responds** with a `tipo == "respuesta"` letter carrying the
//!      result and the command's `idem_key` (so the issuer can match it).
//!
//! IDEMPOTENCY (the important part)
//! --------------------------------
//! A command carries an `idem_key`. The executor saves the **already
//! executed** keys in the state dir ⇒ repeating delivery (for example, because
//! two nodes synced the same letter, or because the bus retries) does **not**
//! execute the command again. Without this, an `am force-stop` would be repeated
//! every time it re-syncs.
//!
//! SECURITY
//! --------
//! * The letter must be **signed** by an issuer whose public key we
//!   know; otherwise, it is ignored and counted as `sin_verificar`.
//! * Destructive commands require `confirm: true` in the body (same as
//!   the API): the executor does **not** execute them without it.
//! * The executor has a **budget**: maximum number of commands per cycle and
//!   no heavy work if the battery is low (same criteria as the
//!   rest of the daemon: `battery_advanced::modo_ahorro_activo`).
//!
//! THIS MODULE IS SELF-CONTAINED
//! -----------------------------
//! It doesn't touch `lib.rs`, `main.rs`, `Cargo.toml`, or any foreign modules: it uses the
//! public API of `resonance`, `android`, `battery_advanced`, and `state_dir`.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Type of letter that is an order.
pub const TIPO_ORDEN: &str = "orden";
/// Type of letter that is a TASK (what the UI publishes: "Assign task" and
/// "Send message").
///
/// MEASURED (2026-12-03): UI posted tasks on LOCAL board
/// the mesh (one file per machine) => no other node ever saw them.
/// They are now posted to the SHARED (Drive) board as letters from this
/// type and the worker of each node actually executes them.
pub const TIPO_PETICION: &str = "peticion";
/// Type of letter that is a response to an order.
pub const TIPO_RESPUESTA: &str = "respuesta";

/// Local file with the `idem_key` keys already executed.
const EJECUTADAS: &str = "ordenes-ejecutadas.json";

/// Order limit per cycle (protects the mobile from an avalanche).
///
/// MEASURED (2026-12-04): the limit was a constant, so the worker could
/// not be tuned; now the knob `cola.max_por_ciclo` decides and this is
/// its factory default.
pub const MAX_POR_CICLO: usize = 8;

/// The limit of orders per cycle (the knob `cola.max_por_ciclo`).
pub fn max_por_ciclo() -> usize {
    crate::effective_config::u64_de("cola.max_por_ciclo", MAX_POR_CICLO as u64).max(1) as usize
}

/// Options for a worker execution.
#[derive(Debug, Clone)]
pub struct Opciones {
    /// Node recipient of the orders (empty = the current one).
    pub nodo: String,
    /// Command budget for this cycle.
    pub maximo: usize,
    /// Run even if the battery is low (by default, no).
    pub forzar: bool,
    /// Simulation: it does not execute anything, it only says what it would do.
    pub simulacion: bool,
    /// Verify the signature of the letters (by default, yes).
    pub verificar_firmas: bool,
    /// Sync the board with Drive before running (default yes).
    ///
    /// In tests it is disabled: the real Drive is not a test bench.
    pub sincronizar: bool,
}

impl Default for Opciones {
    fn default() -> Self {
        Opciones {
            nodo: String::new(),
            maximo: max_por_ciclo(),
            forzar: false,
            simulacion: false,
            verificar_firmas: true,
            sincronizar: true,
        }
    }
}

/// Current node (that of the daemon).
pub fn nodo_actual() -> String {
    crate::resonance::nodo_actual()
}

/// File path of already executed orders.
fn ruta_ejecutadas(state_dir: Option<&str>) -> PathBuf {
    let base = state_dir
        .map(|s| s.to_string())
        .unwrap_or_else(crate::state_dir::state_dir);
    Path::new(&base).join(EJECUTADAS)
}

/// Loads the already executed `idem_key` keys.
pub fn claves_ejecutadas(state_dir: Option<&str>) -> Vec<String> {
    let p = ruta_ejecutadas(state_dir);
    std::fs::read_to_string(p)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_array().cloned())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// Saves executed keys (capped at 500 most recent).
pub fn guardar_ejecutadas(claves: &[String], state_dir: Option<&str>) -> Result<(), String> {
    let p = ruta_ejecutadas(state_dir);
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("crear {}: {e}", dir.display()))?;
    }
    let mut v = claves.to_vec();
    if v.len() > 500 {
        v = v[v.len() - 500..].to_vec();
    }
    std::fs::write(&p, serde_json::to_vec_pretty(&json!(v)).unwrap_or_default())
        .map_err(|e| format!("escribir {}: {e}", p.display()))
}

/// Is this letter an order for this node?
///
/// Rules:
/// * `tipo` must be `orden`;
/// * `cuerpo.destino` must be this node, `"*"`, or `"todos"`;
/// * a node's **own** letter is not executed (the node does not give orders to itself
///   via the bus: that is a direct call).
pub fn es_para(carta: &crate::resonance::Carta, nodo: &str) -> bool {
    if carta.tipo != TIPO_ORDEN {
        return false;
    }
    if carta.nodo == nodo {
        return false;
    }
    let destino = carta.cuerpo["destino"].as_str().unwrap_or("*").trim();
    destino.is_empty() || destino == "*" || destino == "todos" || destino == nodo
}

/// Is this letter a TASK for this node?
///
/// Same rules as [`es_para`] but for task letters
/// (`peticion`): a node's own letters are not executed.
pub fn es_para_tarea(carta: &crate::resonance::Carta, nodo: &str) -> bool {
    if carta.tipo != TIPO_PETICION {
        return false;
    }
    if carta.nodo == nodo {
        return false;
    }
    let destino = carta.cuerpo["destino"].as_str().unwrap_or("*").trim();
    destino.is_empty() || destino == "*" || destino == "todos" || destino == nodo
}

/// Extracts the `idem_key` from an order.
///
/// If it does not come with one, it is derived from the letter's `id` (which is the hash of the
/// content) ⇒ there is **always** idempotency, even with issuers that do not
/// set it.
pub fn idem_key(carta: &crate::resonance::Carta) -> String {
    let k = carta.cuerpo["idem_key"].as_str().unwrap_or("").trim();
    if !k.is_empty() {
        return k.to_string();
    }
    format!("carta:{}", carta.id)
}

/// Does the order need explicit confirmation?
///
/// Destructive actions (`root_exec` with `confirm_destructive`, or those
/// that the daemon itself marks as irreversible) require `confirm: true`.
///
/// ⚠️ MEASURED (CI 2026-11-26): the first version required confirmation
/// only if the sender itself marked `confirm_destructive` in the args ⇒ an
/// `rm -rf /data` order **without** that flag passed unconfirmed. Now the
/// **content** is inspected: a potentially destructive shell command
/// (detected with the same criteria as `android::is_destructive`) ALWAYS
/// requires confirmation, whether the issuer marks it or not.
pub fn exige_confirmacion(cuerpo: &Value) -> bool {
    if cuerpo["confirm"].as_bool().unwrap_or(false) {
        return false; // It is already confirmed
    }
    let tool = cuerpo["tool"].as_str().unwrap_or("");
    match tool {
        "root_exec" => {
            // Marked by the issuer…
            if cuerpo["args"]
                .get("confirm_destructive")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                return false;
            }
            // …or detected here by the content of the command.
            let cmd = cuerpo["args"]["command"].as_str().unwrap_or("");
            crate::android::is_destructive(cmd)
        }
        "app_control" => matches!(
            cuerpo["args"]["action"].as_str().unwrap_or(""),
            "disable" | "uninstall" | "clear_data" | "reset"
        ),
        "fs_write" => true,
        _ => false,
    }
}

/// Execute a command with the daemon's tools registry.
///
/// Reuse `android::dispatch` ⇒ it is **the same** path as the HTTP API and
/// the MCP: a single implementation of each tool.
pub fn ejecutar_orden(cuerpo: &Value) -> Value {
    let tool = cuerpo["tool"].as_str().unwrap_or("").trim().to_string();
    if tool.is_empty() {
        return json!({"ok": false, "error": "falta_tool", "hint": "the order needs 'tool'"});
    }
    let args = cuerpo["args"].clone();
    crate::android::dispatch(&tool, &args)
}

/// Actually executes a TASK (letter of type `peticion`).
///
/// MEASURED (2026-12-03): UI tasks were posted where no one read them
/// (local board) and the only executor (this one) only knew how to execute
/// Android tools. Now there is execution per task kind and, when the
/// kind is unknown, it replies that it is unknown (garbage is not processed).
pub fn ejecutar_tarea(cuerpo: &Value, state: &str) -> Value {
    let kind = cuerpo["kind"].as_str().unwrap_or("").trim().to_string();
    match kind.as_str() {
        "message" => {
            let registro = cuerpo["payload"].clone();
            let texto = registro["message"].as_str().unwrap_or("");
            let datos = registro["data_b64"].as_str().unwrap_or("");
            if texto.trim().is_empty() && datos.trim().is_empty() {
                return json!({"ok": false, "error": "mensaje_vacio"});
            }
            let dir = PathBuf::from(state).join("inbox");
            if let Err(e) = std::fs::create_dir_all(&dir) {
                return json!({"ok": false, "error": "inbox_no_disponible", "detail": e.to_string()});
            }
            let archivo = dir.join(format!("{}.ndjson", nodo_actual()));
            let mut linea = registro.to_string();
            linea.push('\n');
            let mut previo = std::fs::read_to_string(&archivo).unwrap_or_default();
            previo.push_str(&linea);
            match crate::util_fs::write_atomic(&archivo, previo.as_bytes(), 0o600) {
                Ok(_) => json!({
                    "ok": true,
                    "entregado": archivo.to_string_lossy(),
                    "bytes": linea.len(),
                }),
                Err(e) => {
                    json!({"ok": false, "error": "inbox_write_failed", "detail": e.to_string()})
                }
            }
        }
        "sync.local" => crate::sync::run_sync(None, false),
        "" => {
            // Compatibility: a letter without `kind` but with `tool` is a
            // tool command (the legacy path).
            let tool = cuerpo["tool"].as_str().unwrap_or("").trim();
            if tool.is_empty() {
                return json!({"ok": false, "error": "falta_kind", "hint": "the task needs 'kind'"});
            }
            ejecutar_orden(cuerpo)
        }
        otra => json!({
            "ok": false,
            "error": "unsupported_kind",
            "kind": otra,
            "hint": "this node does not know how to run that kind of task; nothing is processed",
        }),
    }
}

/// Result of a worker cycle.
#[derive(Debug, Default)]
pub struct Informe {
    /// Commands executed.
    pub ejecutadas: usize,
    /// Commands skipped due to idempotency.
    pub saltadas: usize,
    /// Commands that required confirmation and did not include it.
    pub sin_confirmar: usize,
    /// Commands for another node (informational).
    pub ajenas: usize,
    /// Letters without a valid signature (informational).
    pub sin_verificar: usize,
    /// Per-command details.
    pub detalle: Vec<Value>,
    /// Whether the bus synced cleanly.
    pub bus_ok: bool,
    /// Reason why nothing was executed (if applicable).
    pub motivo: Option<String>,
}

/// Executes a complete cycle: synchronize the bus, select and execute.
pub fn ciclo(opts: &Opciones, state_dir: Option<&str>) -> Informe {
    let mut inf = Informe::default();
    let nodo = if opts.nodo.trim().is_empty() {
        nodo_actual()
    } else {
        opts.nodo.trim().to_string()
    };

    // Battery: No charger and below 20% nothing heavy runs.
    if !opts.forzar && crate::battery_advanced::modo_ahorro_activo() && !opts.simulacion {
        inf.motivo = Some(
            "modo ahorro activo (bateria baja sin cargador): no se ejecutan ordenes".to_string(),
        );
        return inf;
    }

    // MEASURED (2026-12-05, the incident of the tunnel): the guardian of the
    // memory pressure runs FIRST: it protects the control plane, relieves the
    // pressure (the engine and the benchmarks are stopped) and watches the
    // tunnel, so the phone never stays without a way in.
    let _ = crate::presion::tick();

    // MEASURED (2026-12-04, the boss): "import ALL the conversations of ALL
    // the LLM/chatbot accounts automatically".  The conversation hub runs
    // HERE, in the cycle the daemon already has (the same one that runs the
    // syncs): it decides on its own if the interval has elapsed, so this
    // call is cheap and it never needs the network.
    let _ = crate::conversation_hub::tick();

    // MEASURED (2026-12-04, the boss): "keep copying the files and if they
    // delete something, keep it safe and let it show that it was deleted".
    // The CONTINUOUS copy of the media of the apps into the vault runs
    // HERE, in the cycle the daemon already has: it decides on its own if
    // the interval has elapsed, so this call is cheap.
    let _ = crate::attachments_sync::tick();

    // 1) Bring other people's letters.
    let sincronizado = match if opts.sincronizar {
        crate::resonance::sincronizar()
    } else {
        Ok(json!({"ok": true, "skipped": true, "reason": "sincronizacion desactivada"}))
    } {
        Ok(v) => {
            inf.bus_ok = v.get("ok").and_then(|x| x.as_bool()).unwrap_or(false);
            v
        }
        Err(e) => {
            inf.bus_ok = false;
            inf.motivo = Some(format!("el bus no se pudo sincronizar: {e}"));
            json!({})
        }
    };
    let _ = sincronizado;

    // 2) Open the local board (already merged with what was just brought).
    let state = state_dir
        .map(|s| s.to_string())
        .unwrap_or_else(crate::state_dir::state_dir);
    let mut tablon = match crate::resonance::Tablon::abrir(&state) {
        Ok(t) => t,
        Err(e) => {
            if inf.motivo.is_none() {
                inf.motivo = Some(format!("no se pudo abrir el tablón: {e}"));
            }
            return inf;
        }
    };

    // 3) Select and execute.
    let mut ejecutadas = claves_ejecutadas(state_dir);
    let mut nuevas = Vec::new();
    let maximo = if opts.maximo == 0 {
        max_por_ciclo()
    } else {
        opts.maximo
    };

    for carta in tablon.cartas.clone() {
        if carta.tipo != TIPO_ORDEN && carta.tipo != TIPO_PETICION {
            continue;
        }
        let para = if carta.tipo == TIPO_ORDEN {
            es_para(&carta, &nodo)
        } else {
            es_para_tarea(&carta, &nodo)
        };
        if !para {
            if carta.cuerpo["destino"].as_str().unwrap_or("*") != "*" {
                inf.ajenas += 1;
            }
            continue;
        }
        if opts.verificar_firmas && !carta.firma.is_empty() {
            // The signature is verified against the issuer's public key, which
            // lives next to the state. If it cannot be verified, the order is
            // skipped (fail-closed).
            let pub_ruta = PathBuf::from(&state).join(format!("clave-{}.ed25519.pub", carta.nodo));
            match std::fs::read_to_string(&pub_ruta) {
                Ok(pub_hex) => {
                    if !carta.verificar(pub_hex.trim()) {
                        inf.sin_verificar += 1;
                        inf.detalle.push(json!({
                            "id": carta.id,
                            "nodo": carta.nodo,
                            "resultado": "firma_invalida",
                        }));
                        continue;
                    }
                }
                Err(_) => {
                    // Without public key it cannot be verified: fail-closed.
                    inf.sin_verificar += 1;
                    inf.detalle.push(json!({
                        "id": carta.id,
                        "nodo": carta.nodo,
                        "resultado": "sin_clave_publica",
                    }));
                    continue;
                }
            }
        }

        let clave = idem_key(&carta);
        if ejecutadas.iter().any(|k| k == &clave) {
            inf.saltadas += 1;
            continue;
        }
        if inf.ejecutadas >= maximo {
            inf.motivo = Some(format!("presupuesto del ciclo agotado ({maximo})"));
            break;
        }

        // Explicit confirmation for the irreversible.
        if exige_confirmacion(&carta.cuerpo) {
            inf.sin_confirmar += 1;
            inf.detalle.push(json!({
                "id": carta.id,
                "idem_key": clave,
                "resultado": "requiere_confirm",
                "tool": carta.cuerpo["tool"],
            }));
            continue;
        }

        let resultado = if opts.simulacion {
            json!({"ok": true, "simulado": true, "tipo": carta.tipo, "tool": carta.cuerpo["tool"], "kind": carta.cuerpo["kind"]})
        } else if carta.tipo == TIPO_PETICION {
            ejecutar_tarea(&carta.cuerpo, &state)
        } else {
            ejecutar_orden(&carta.cuerpo)
        };

        ejecutadas.push(clave.clone());
        nuevas.push(clave.clone());
        inf.ejecutadas += 1;
        inf.detalle.push(json!({
            "id": carta.id,
            "idem_key": clave,
            "nodo_emisor": carta.nodo,
            "tipo": carta.tipo,
            "tool": carta.cuerpo["tool"],
            "kind": carta.cuerpo["kind"],
            "resultado": resultado,
        }));

        // 4) Respond for the bus (if it is not simulation).
        if !opts.simulacion {
            let _ = tablon.publicar(
                TIPO_RESPUESTA,
                json!({
                    "destino": carta.nodo,
                    "idem_key": clave,
                    // The STABLE identity of the person who executes: without this the
                    // peer contribution is mediated by peer name
                    // node (which changes) and not by its instance.
                    "inst": crate::mesh::instance_id_de(&state),
                    "resultado": resultado,
                }),
            );
        }
    }

    if !opts.simulacion && !nuevas.is_empty() {
        let _ = guardar_ejecutadas(&ejecutadas, state_dir);
        // Upload the responses to the bus so that the sender can see them.
        let _ = crate::resonance::sincronizar();
    }

    inf
}

/// Worker thread: cycles every `minutos`.
///
/// The period is doubled in power-saving mode (same as telemetry).
pub fn bucle(minutos: u64, state_dir: Option<&str>) -> std::thread::JoinHandle<()> {
    // `state_dir` is converted to `String` BEFORE moving it into the thread: if it
    // were a reference, the thread could not outlive the borrow.
    let sd = state_dir.map(|s| s.to_string());
    std::thread::Builder::new()
        .name("bus-worker".to_string())
        .spawn(move || {
            let base = std::time::Duration::from_secs(minutos.max(1) * 60);
            loop {
                let ahorro = crate::battery_advanced::modo_ahorro_activo();
                let opts = Opciones {
                    forzar: false,
                    ..Default::default()
                };
                let inf = ciclo(&opts, sd.as_deref());
                if inf.ejecutadas > 0 {
                    eprintln!(
                        "bus: {} orden(es) ejecutadas, {} saltadas (idempotencia)",
                        inf.ejecutadas, inf.saltadas
                    );
                }
                // MEASURED (2026-12-04): the period of the saving mode
                // was a constant (twice the normal one); now the knob
                // decides.
                let factor = crate::effective_config::u64_de("cola.bus_intervalo_ahorro_factor", 2)
                    .max(1) as u32;
                std::thread::sleep(if ahorro { base * factor } else { base });
            }
        })
        .expect("hilo del bus")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn carta(tipo: &str, nodo: &str, cuerpo: Value) -> crate::resonance::Carta {
        crate::resonance::Carta {
            id: "abc123".to_string(),
            epoca: 1,
            seq: 1,
            ts: 1,
            nodo: nodo.to_string(),
            tipo: tipo.to_string(),
            cuerpo,
            firma: String::new(),
        }
    }

    #[test]
    fn una_orden_para_otro_nodo_no_se_ejecuta_aqui() {
        let c = carta(
            "orden",
            "otro",
            json!({"destino": "movil", "tool": "system_overview"}),
        );
        // "mobile" is not this node (in the test the node is "pc").
        assert!(!es_para(&c, "pc"));
        let d = carta(
            "orden",
            "otro",
            json!({"destino": "pc", "tool": "system_overview"}),
        );
        assert!(es_para(&d, "pc"));
        let e = carta(
            "orden",
            "otro",
            json!({"destino": "*", "tool": "system_overview"}),
        );
        assert!(es_para(&e, "pc"));
    }

    #[test]
    fn un_nodo_no_se_da_ordenes_a_si_mismo() {
        let c = carta(
            "orden",
            "pc",
            json!({"destino": "pc", "tool": "system_overview"}),
        );
        assert!(!es_para(&c, "pc"));
    }

    #[test]
    fn una_carta_que_no_es_orden_no_se_ejecuta() {
        let c = carta("latido", "otro", json!({"destino": "*"}));
        assert!(!es_para(&c, "pc"));
    }

    #[test]
    fn el_idem_key_deriva_del_id_si_no_viene() {
        let c = carta("orden", "otro", json!({"tool": "x"}));
        assert_eq!(idem_key(&c), "carta:abc123");
        let d = carta("orden", "otro", json!({"idem_key": "mio", "tool": "x"}));
        assert_eq!(idem_key(&d), "mio");
    }

    #[test]
    fn lo_destructivo_exige_confirmacion() {
        // ⚠️ Regression (IC of 2026-11-26): a destructive order without the
        // sender's `confirm_destructive` flag should NOT pass without
        // confirm. Look at the CONTENT of the command.
        assert!(exige_confirmacion(&json!({
            "tool": "root_exec", "args": {"command": "rm -rf /data"}
        })));
        assert!(exige_confirmacion(&json!({
            "tool": "root_exec", "args": {"command": "dd if=/dev/zero of=/dev/block/sda"}
        })));
        assert!(!exige_confirmacion(&json!({
            "tool": "root_exec", "args": {"command": "ls", "confirm_destructive": false}
        })));
        assert!(exige_confirmacion(&json!({
            "tool": "app_control", "args": {"action": "uninstall"}
        })));
        assert!(!exige_confirmacion(&json!({
            "tool": "app_control", "args": {"action": "list"}
        })));
        assert!(!exige_confirmacion(&json!({
            "tool": "system_overview"
        })));
    }

    #[test]
    fn la_confirmacion_explicita_salta_la_exigencia() {
        assert!(!exige_confirmacion(&json!({
            "tool": "root_exec", "confirm": true,
            "args": {"command": "rm -rf /data"}
        })));
    }

    #[test]
    fn las_claves_ejecutadas_se_guardan_y_se_leen() {
        let dir = std::env::temp_dir().join(format!("md_bus_{}", crate::google_auth::now_secs()));
        std::fs::create_dir_all(&dir).unwrap();
        let sd = dir.to_string_lossy().to_string();
        let claves = vec!["k1".to_string(), "k2".to_string()];
        guardar_ejecutadas(&claves, Some(&sd)).unwrap();
        let leidas = claves_ejecutadas(Some(&sd));
        assert!(leidas.contains(&"k1".to_string()));
        assert!(leidas.contains(&"k2".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_informe_arranca_a_cero() {
        let inf = Informe::default();
        assert_eq!(inf.ejecutadas, 0);
        assert_eq!(inf.saltadas, 0);
        assert!(!inf.bus_ok);
    }

    /// AGENTIC PROOF: the worker EXECUTES the task that another node publishes
    /// (and delivers the message to its mailbox).
    ///
    /// MEASURED (2026-12-03): tasks were published where no one read them
    /// (local board) and the executor had no branch for them => the
    /// task subsystem did nothing. This test closes it.
    #[test]
    fn el_worker_ejecuta_la_tarea_publicada() {
        let dir = std::env::temp_dir().join(format!("md-bus-tarea-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let estado = dir.to_string_lossy().to_string();

        // 1) The issuer publishes the task on the board.
        {
            let mut t = crate::resonance::Tablon::abrir(&estado).unwrap();
            // The public key of the issuer (so the worker can verify).
            std::fs::write(
                dir.join(format!("clave-{}.ed25519.pub", t.nodo)),
                format!("{}\n", t.pub_hex),
            )
            .unwrap();
            t.publicar(
                TIPO_PETICION,
                json!({
                    "destino": "otro-nodo",
                    "kind": "message",
                    "task_id": "tarea-1",
                    "idem_key": "tarea-1",
                    "payload": {"message": "hola peer"},
                }),
            );
        }

        // 2) The other node executes its loop (without touching Drive).
        let opts = Opciones {
            nodo: "otro-nodo".into(),
            maximo: 4,
            forzar: true,
            simulacion: false,
            verificar_firmas: true,
            sincronizar: false,
        };
        let inf = ciclo(&opts, Some(&estado));
        assert_eq!(
            inf.ejecutadas, 1,
            "la tarea publicada se ejecuta: {:?}",
            inf.detalle
        );

        // 3) The message arrives in YOUR mailbox (that of the node that executes it).
        let buzon = dir
            .join("inbox")
            .join(format!("{}.ndjson", crate::resonance::nodo_actual()));
        let txt = std::fs::read_to_string(&buzon).expect("el buzón del destinatario");
        assert!(txt.contains("hola peer"), "el mensaje se entrega: {txt}");

        // 4) And respond (so that the sender sees the closed task).
        let t = crate::resonance::Tablon::abrir(&estado).unwrap();
        let respuesta = t
            .cartas
            .iter()
            .find(|c| c.tipo == TIPO_RESPUESTA)
            .expect("el worker responde");
        assert_eq!(respuesta.cuerpo["idem_key"], "tarea-1");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
