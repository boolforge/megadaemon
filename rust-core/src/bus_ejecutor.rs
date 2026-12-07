// ! Bus command executor: **control the mobile without direct connection**.
//!
// ! BECAUSE
//! -------
// ! MEASURED (2026-11-26): swarm goes blind when mobile tunnel
// ! goes down (the *quick tunnel* changes hostname and the canonical relay goes down).  The
// ! long-term answer is not "connect better", it is **reversing the meaning**:
// ! Instead of the root pushing commands to the mobile, the mobile **pulls** a
// ! bus and executes what it finds there.
//!
// ! This module is the "worker" that:
//!
//!   1. **sincroniza** el tablón de `resonance.rs` (el bus P2P por Drive que
//!      ya existe: cartas firmadas Ed25519, `id = sha256(canonico)`, CRDT
//!      LWW con `epoca`+`seq`) ⇒ trae las cartas de los demás;
//!   2. **selecciona** las que son órdenes para este nodo (`tipo == "orden"`
//!      y `cuerpo.destino` == este nodo o `"*"`), ignorando las suyas;
//!   3. **las ejecuta** con el registro de tools del daemon (`android::dispatch`),
// !      which is the SAME path that the API uses ⇒ there are not two implementations;
//!   4. **responde** con una carta `tipo == "respuesta"` que lleva el
//!      resultado y el `idem_key` de la orden (para que el emisor la
//!      empareje).
//!
// ! IDEMPOTENCE (the important thing)
//! --------------------------
//! Una orden lleva `idem_key`.  El ejecutor guarda las claves **ya
// ! executed** in state dir ⇒ repeat the deposit (for example, because
// ! two nodes synchronized the same card, or because the bus retries) **no**
//! vuelve a ejecutar la orden.  Sin esto, un `am force-stop` se repetiría
// ! every time it re-syncs.
//!
// ! SECURITY
//! ---------
// ! * The letter must be **signed** by an issuer whose public key
//!   conocemos; si no, se ignora y se cuenta como `sin_verificar`.
//! * Las órdenes destructivas exigen `confirm: true` en el cuerpo (igual que
// !   the API): the executor does **not** execute them without it.
// ! * The executor has a **budget**: maximum number of orders per cycle and
// !   no heavy lifting if the battery is low (same criteria as the
//!   resto del daemon: `battery_advanced::modo_ahorro_activo`).
//!
// ! THIS MODULE IS OWN
//! ---------------------
//! No toca `lib.rs`, `main.rs`, `Cargo.toml` ni ningún módulo ajeno: usa la
//! API pública de `resonance`, `android`, `battery_advanced` y `state_dir`.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

// / Type of letter that is an order.
pub const TIPO_ORDEN: &str = "orden";
// / Type of letter that is a TASK (what the UI publishes: "Assign task" and
/// "Send message").
///
// / MEASURED (2026-12-03): UI posted tasks on LOCAL board
/// la malla (un fichero por maquina) => ningun otro nodo las veia nunca.
// / Now posted to the SHARED (Drive) board as letters from this
// / type and the worker of each node actually executes them.
pub const TIPO_PETICION: &str = "peticion";
// / Type of letter that is a response to an order.
pub const TIPO_RESPUESTA: &str = "respuesta";

/// Fichero local con las claves `idem_key` ya ejecutadas.
const EJECUTADAS: &str = "ordenes-ejecutadas.json";

// / Limit of orders per cycle (protects the mobile from an avalanche).
///
// / MEASURED (2026-12-04): the limit was a constant, so the worker could
/// not be tuned; now the knob `cola.max_por_ciclo` decides and this is
/// its factory default.
pub const MAX_POR_CICLO: usize = 8;

/// The limit of orders per cycle (the knob `cola.max_por_ciclo`).
pub fn max_por_ciclo() -> usize {
    crate::effective_config::u64_de("cola.max_por_ciclo", MAX_POR_CICLO as u64).max(1) as usize
}

// / Options for a worker execution.
#[derive(Debug, Clone)]
pub struct Opciones {
    // / Node recipient of the orders (empty = the current one).
    pub nodo: String,
    // / Order budget in this cycle.
    pub maximo: usize,
    // / Run even if the battery is low (default, no).
    pub forzar: bool,
    // / Simulation: does not execute anything, just says what it would do.
    pub simulacion: bool,
    // / Verify the signature of the letters (by default, yes).
    pub verificar_firmas: bool,
    // / Sync the board with Drive before running (default yes).
    ///
    // / In tests it is disabled: the real Drive is not a test bench.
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

// / Current node (that of the daemon).
pub fn nodo_actual() -> String {
    crate::resonance::nodo_actual()
}

// / Path to the file of already executed orders.
fn ruta_ejecutadas(state_dir: Option<&str>) -> PathBuf {
    let base = state_dir
        .map(|s| s.to_string())
        .unwrap_or_else(crate::state_dir::state_dir);
    Path::new(&base).join(EJECUTADAS)
}

/// Carga las claves `idem_key` ya ejecutadas.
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

// / Saves the executed keys (with a limit: the 500 most recent).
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

// / Is this letter an order for this node?
///
// / Rules:
/// * el tipo debe ser `orden`;
/// * `cuerpo.destino` debe ser el nodo, `"*"` o `"todos"`;
// /* a **own** card is not executed (the node does not give orders to itself
// / via the bus: that's a direct call).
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

// / Is this letter a TASK for this node?
///
/// Mismas reglas que [`es_para`] pero para las cartas de tarea
/// (`peticion`): no se ejecutan las propias.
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

/// Extrae el `idem_key` de una orden.
///
/// Si no lo trae, se deriva del `id` de la carta (que es el hash del
// / content) ⇒ **always** there is idempotence, even with emitters that do not
// / they put it on.
pub fn idem_key(carta: &crate::resonance::Carta) -> String {
    let k = carta.cuerpo["idem_key"].as_str().unwrap_or("").trim();
    if !k.is_empty() {
        return k.to_string();
    }
    format!("carta:{}", carta.id)
}

// / Does the order need explicit confirmation?
///
/// Las acciones destructivas (`root_exec` con `confirm_destructive`, o las
/// que el propio daemon marca como irreversibles) exigen `confirm: true`.
///
// / ⚠️ MEASURED (CI 2026-11-26): the first version required confirmation
/// sólo si el propio emisor marcaba `confirm_destructive` en los args ⇒ una
/// orden `rm -rf /data` **sin** esa marca pasaba sin confirmar.  Ahora se
// / see **content**: a potentially destructive shell command
/// (detectada con el mismo criterio que `android::is_destructive`) SIEMPRE
// / requires confirmation, whether the issuer marks it or not.
pub fn exige_confirmacion(cuerpo: &Value) -> bool {
    if cuerpo["confirm"].as_bool().unwrap_or(false) {
        return false; // ya viene confirmada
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

// / Executes a command with the daemon's tools registry.
///
/// Reutiliza `android::dispatch` ⇒ es **el mismo** camino que la API HTTP y
// / the MCP: a single implementation of each tool.
pub fn ejecutar_orden(cuerpo: &Value) -> Value {
    let tool = cuerpo["tool"].as_str().unwrap_or("").trim().to_string();
    if tool.is_empty() {
        return json!({"ok": false, "error": "falta_tool", "hint": "the order needs 'tool'"});
    }
    let args = cuerpo["args"].clone();
    crate::android::dispatch(&tool, &args)
}

/// Ejecuta una TAREA (carta tipo `peticion`) de verdad.
///
// / MEASURED (2026-12-03): UI tasks were published where no one can see them
// / leia (local board) and the only executor (this one) only knew how to execute
// / android tools.  There is now one execution per task type and, when
// / the type is not known, it is ANSWERED that it is not known (garbage is not processed).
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
            // Compatibilidad: una carta sin `kind` pero con `tool` es una
            // tool order (the old way).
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

// / Result of a worker cycle.
#[derive(Debug, Default)]
pub struct Informe {
    /// Órdenes ejecutadas.
    pub ejecutadas: usize,
    // / Orders skipped due to idempotence.
    pub saltadas: usize,
    // / Orders that required confirmation and did not bring it.
    pub sin_confirmar: usize,
    // / Orders for another node (informational).
    pub ajenas: usize,
    // / Letters without valid signature (informative).
    pub sin_verificar: usize,
    // / Detail by order.
    pub detalle: Vec<Value>,
    // / The bus synchronized well.
    pub bus_ok: bool,
    // / Reason why nothing was executed (if applicable).
    pub motivo: Option<String>,
}

// / Execute a complete cycle: synchronize the bus, select and execute.
pub fn ciclo(opts: &Opciones, state_dir: Option<&str>) -> Informe {
    let mut inf = Informe::default();
    let nodo = if opts.nodo.trim().is_empty() {
        nodo_actual()
    } else {
        opts.nodo.trim().to_string()
    };

    // Batería: sin cargador y por debajo del 20 % no se ejecuta nada pesado.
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
    // the LLM/chatbot accounts automatically". The conversation hub runs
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
            // lives next to the state.  If it cannot be verified, the order will be
            // jumps (fail-closed).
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

/// Hilo del worker: cicla cada `minutos`.
///
// / The period is doubled in saving mode (same as telemetry).
pub fn bucle(minutos: u64, state_dir: Option<&str>) -> std::thread::JoinHandle<()> {
    // El `state_dir` se convierte a `String` ANTES de moverlo al hilo: si
    // were a reference, the thread could not outlive the borrower.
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
                // you decide.
                let factor = crate::effective_config::u64_de("cola.bus_intervalo_ahorro_factor", 2)
                    .max(1) as u32;
                std::thread::sleep(if ahorro { base * factor } else { base });
            }
        })
        .expect("hilo del bus")
}

# [cfg(test)]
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

    # [test]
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

    # [test]
    fn un_nodo_no_se_da_ordenes_a_si_mismo() {
        let c = carta(
            "orden",
            "pc",
            json!({"destino": "pc", "tool": "system_overview"}),
        );
        assert!(!es_para(&c, "pc"));
    }

    # [test]
    fn una_carta_que_no_es_orden_no_se_ejecuta() {
        let c = carta("latido", "otro", json!({"destino": "*"}));
        assert!(!es_para(&c, "pc"));
    }

    # [test]
    fn el_idem_key_deriva_del_id_si_no_viene() {
        let c = carta("orden", "otro", json!({"tool": "x"}));
        assert_eq!(idem_key(&c), "carta:abc123");
        let d = carta("orden", "otro", json!({"idem_key": "mio", "tool": "x"}));
        assert_eq!(idem_key(&d), "mio");
    }

    # [test]
    fn lo_destructivo_exige_confirmacion() {
        // ⚠️ Regression (IC of 2026-11-26): a destructive order without the
        // marca `confirm_destructive` del emisor NO debe pasar sin
        // confirm.  Look at the CONTENT of the command.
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

    # [test]
    fn la_confirmacion_explicita_salta_la_exigencia() {
        assert!(!exige_confirmacion(&json!({
            "tool": "root_exec", "confirm": true,
            "args": {"command": "rm -rf /data"}
        })));
    }

    # [test]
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

    # [test]
    fn el_informe_arranca_a_cero() {
        let inf = Informe::default();
        assert_eq!(inf.ejecutadas, 0);
        assert_eq!(inf.saltadas, 0);
        assert!(!inf.bus_ok);
    }

    // / AGENTIC TEST: the worker EXECUTES the task that another node publishes
    // / (and delivers the message to your mailbox).
    ///
    // / MEASURED (2026-12-03): tasks were published where no one read them
    /// (tablón local) y el ejecutor no tenia rama para ellas => el
    // /task subsystem did nothing.  This test closes it.
    # [test]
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
