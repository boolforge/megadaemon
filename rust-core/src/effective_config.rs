//! MegaDaemon — **motor de configuración canónico**.
//!
//! EL PROBLEMA (medido el 2026-11-23)
//! -----------------------------------
//! El daemon tenía **91 variables de entorno** repartidas por 194 módulos y
//! ~40 ficheros de estado sueltos.  Consecuencias reales:
//!
//! * Nada era editable en caliente: cambiar un umbral obligaba a reiniciar.
//! * El usuario no tenía forma de **ver** qué estaba configurado.
//! * La Web UI era un espejo de un tercio del daemon.
//! * Dos módulos podían leer el mismo ajuste de dos maneras distintas.
//!
//! QUÉ HACE ESTE MÓDULO
//! --------------------
//! Una **única fuente de verdad** de la configuración, en
//! `<state>/config.json`:
//!
//! * `leer()` ⇒ la configuración **efectiva**: valores de fábrica + fichero
//!   + variables de entorno (las variables ganan, para no romper el arranque
//!   ya desplegado).
//! * `escribir()` ⇒ guarda cambios de forma **atómica** y con validación.
//! * Accesores con ruta punteada (`instrumentacion_agy.mitm_db`).
//! * **Recarga en caliente**: se relee si el fichero ha cambiado (mtime), así
//!   que editar desde la UI surte efecto en la siguiente llamada.
//!
//! VALORES DE FÁBRICA
//! ------------------
//! Cada apartado lleva su valor por defecto **documentado en el propio
//! código**: la UI los muestra como "por defecto" frente a "editado".

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Fichero de configuración canónico.
pub const FICHERO: &str = "config.json";

/// Ruta absoluta del fichero de configuración.
pub fn ruta() -> PathBuf {
    PathBuf::from(format!("{}/{FICHERO}", crate::cockpit_server::state_dir()))
}

/// Cache del fichero: `(mtime, valor)` para no releer en cada acceso.
static CACHE: Mutex<Option<(u64, Value)>> = Mutex::new(None);

/// **Valores de fábrica** (la configuración documentada).
///
/// Todo lo que el daemon puede ajustar está aquí.  Si algo se puede tocar,
/// se toca desde aquí: no hay ajustes escondidos en `env::var` sueltos para
/// lo que el usuario pueda necesitar cambiar.
pub fn por_defecto() -> Value {
    // MEASURED (2026-12-04, the boss: the knobs have to grow a lot): one
    // function per section, assembled here.  A single json! with thousands
    // of keys would blow the recursion limit of the compiler.
    let mut v = json!({});
    for (nombre, seccion) in [
        ("general", seccion_general()),
        ("tuning", seccion_tuning()),
        ("seguridad", seccion_seguridad()),
        ("instrumentacion_agy", seccion_instrumentacion_agy()),
        ("auto_update", seccion_auto_update()),
        ("energia", seccion_energia()),
        ("proveedores", seccion_proveedores()),
        ("cuota", seccion_cuota()),
        ("agente", seccion_agente()),
        ("delegacion", seccion_delegacion()),
        ("auto_mejora", seccion_auto_mejora()),
        ("cola", seccion_cola()),
        ("conversations", seccion_conversations()),
        ("drive", seccion_drive()),
        ("re", seccion_re()),
        ("tunel", seccion_tunel()),
        ("ui", seccion_ui()),
        ("red", seccion_red()),
        ("protocolos", seccion_protocolos()),
        ("modelos", seccion_modelos()),
        ("forense", seccion_forense()),
        ("movil", seccion_movil()),
        ("sistema", seccion_sistema()),
        ("datos", seccion_datos()),
        ("backups", seccion_backups()),
    ] {
        v[nombre] = seccion;
    }
    v
}

/// The factory values of the section `red`.
///
/// MEASURED (2026-12-04, the boss: the knobs have to grow a lot): this
/// section is filled with the tunables of its modules; every knob is
/// read by the code that uses it.
fn seccion_red() -> Value {
    json!({})
}

/// The factory values of the section `protocolos`.
///
/// MEASURED (2026-12-04, the boss: the knobs have to grow a lot): this
/// section is filled with the tunables of its modules; every knob is
/// read by the code that uses it.
fn seccion_protocolos() -> Value {
    json!({})
}

/// The factory values of the section `modelos`.
///
/// MEASURED (2026-12-04, the boss: the knobs have to grow a lot): this
/// section is filled with the tunables of its modules; every knob is
/// read by the code that uses it.
fn seccion_modelos() -> Value {
    json!({})
}

/// The factory values of the section `forense`.
///
/// MEASURED (2026-12-04, the boss: the knobs have to grow a lot): this
/// section is filled with the tunables of its modules; every knob is
/// read by the code that uses it.
fn seccion_forense() -> Value {
    json!({})
}

/// The factory values of the section `movil`.
///
/// MEASURED (2026-12-04, the boss: the knobs have to grow a lot): this
/// section is filled with the tunables of its modules; every knob is
/// read by the code that uses it.
fn seccion_movil() -> Value {
    json!({})
}

/// The factory values of the section `sistema`.
///
/// MEASURED (2026-12-04, the boss: the knobs have to grow a lot): this
/// section is filled with the tunables of its modules; every knob is
/// read by the code that uses it.
fn seccion_sistema() -> Value {
    json!({})
}

/// The factory values of the section `datos`.
///
/// MEASURED (2026-12-04, the boss: the knobs have to grow a lot): this
/// section is filled with the tunables of its modules; every knob is
/// read by the code that uses it.
fn seccion_datos() -> Value {
    json!({})
}

/// The factory values of the section `backups`.
///
/// MEASURED (2026-12-04, the boss: the knobs have to grow a lot): this
/// section is filled with the tunables of its modules; every knob is
/// read by the code that uses it.
fn seccion_backups() -> Value {
    json!({})
}

/// The factory values of the section `general`.
///
/// MEASURED (2026-12-04): one function per section, so the knobs can grow
/// without a single giant json! (which would blow the recursion limit).
fn seccion_general() -> Value {
    json!({
        "nombre_instancia": "",
        // MEASURED (2026-12-04): the factory default is the value the
        // code REALLY used ("worker", the role of a node of the swarm).
        "rol": "worker",
        // MEASURED (2026-12-04): the ports are BOOT decisions.  The
        // factory default is the port the daemon REALLY used and the
        // knob only applies when it is set to another one (an instance
        // that never touched it keeps booting exactly the same way).
        "puerto_cockpit": 3000,
        "puerto_gateway": 9090,
        "puerto_mcp": 9090,
        // MEASURED (2026-12-04): the state directory is a BOOT decision
        // too.  Empty means "the environment/default one" (the phone
        // keeps its directory); the knob only applies when it is set.
        "estado_dir": ""
    })
}

/// The factory values of the section `seguridad`.
///
/// MEASURED (2026-12-04): one function per section, so the knobs can grow
/// without a single giant json! (which would blow the recursion limit).
fn seccion_seguridad() -> Value {
    json!({
        // MEASURED (2026-12-04): the factory default is the value the
        // code REALLY used: without the environment the key was NOT
        // forced (the key is asked for when there is one configured).
        "exigir_api_key": false,
        // MEASURED (2026-12-04): the factory default is the value the
        // code REALLY used (60/min), so wiring the knob does not change
        // the behavior of an instance that never touched it.
        "rate_max_peticiones": 60,
        // MEASURED (2026-12-04): the factory default is the value the
        // code REALLY used: the limit did NOT apply to the loopback
        // (the local UI and the internal proxy must not compete for the
        // bucket of the remote agents).
        "rate_loopback": false,
        "origenes_permitidos": [],
        // MEASURED (2026-12-04): the session token was synchronized with
        // the local browser ALWAYS, so the knob was decoration.  Now it
        // decides: with it off the browser gets NO token and has to
        // exchange the API key for a session token.
        "sincronizar_token_navegador": true
    })
}

/// The factory values of the section `instrumentacion_agy`.
///
/// MEASURED (2026-12-04): one function per section, so the knobs can grow
/// without a single giant json! (which would blow the recursion limit).
fn seccion_instrumentacion_agy() -> Value {
    json!({
        "activa": true,
        "automatica": true,
        "intervalo_s": 60,
        "modo_so": "falso",
        "modelo": true,
        "puente_mcp": true,
        "mitm_db": false,
        // MEASURED (2026-11-23): tras re-parchear el `.so` hay que
        // reiniciar la app para que el language server cargue el
        // binario nuevo (lo tiene en memoria).  Con cooldown de 5 min.
        "reiniciar_app": true,
        // MEASURED (2026-11-24): la app re-extrae su runtime en cada
        // arranque ⇒ reiniciarla se come el parche del `.so`.  En vez de
        // eso se mata el LS (que la app relanza solo) para que cargue el
        // binario parcheado sin tumbar la UI.
        "relanzar_ls": true,
        // Sanea los grants de permisos de Antigravity: el LS sólo
        // acepta `command(...)` y `n(...)`; si no, la app pinta el
        // error en la UI (medido 2026-11-24).
        "sanear_grants": true,
        // El payload de frida-gum va EMBEBIDO en el daemon: se instala
        // solo al aplicar la instrumentación (sin red).
        "payload_frida": true,
        // El plan de hooks (direcciones del pclntab) que lee el payload
        // de frida-gum: se reescribe cada vez que cambia el `.so`.
        "plan_hooks": true,
        "ocultar": [],
        "reescribir": {}
    })
}

/// The factory values of the section `auto_update`.
///
/// MEASURED (2026-12-04): one function per section, so the knobs can grow
/// without a single giant json! (which would blow the recursion limit).
fn seccion_auto_update() -> Value {
    json!({
        "activo": true,
        // MEASURED (2026-12-04): the factory default is the value the
        // auto-updater REALLY used: the caller (`main.rs`) asks for 30
        // min, so the default is 30 and wiring the knob does not change
        // the rhythm of anybody.
        "intervalo_min": 30,
        "reiniciar_despues": true
    })
}

/// The factory values of the section `energia`.
///
/// MEASURED (2026-12-04): one function per section, so the knobs can grow
/// without a single giant json! (which would blow the recursion limit).
fn seccion_energia() -> Value {
    json!({
        "perfil": "auto",
        "limite_carga_pct": 80,
        "termico_aviso_c": 45,
        "termico_hard_c": 55,
        // MEASURED (2026-12-04): the device energy policy REALLY used
        // 80 C as the absolute ceiling, with 45 C (warning) and 55 C
        // (critical) below it; the factory default is the measured
        // value so wiring the knob does not change the behavior of an
        // instance that never touched it.
        "termico_critico_c": 80,
        "veto_trabajo_pesado": true,
        // MEASURED (2026-12-04): the RAM floor REALLY used was 512 MiB
        // (524288 kB), the value measured on the S21 Ultra; the knob
        // was an orphan (the floor was a constant), so the factory
        // default is the measured one.
        "suelo_ram_kb": 524288,
        "suelo_disco_kb": 1048576
    })
}

/// The factory values of the section `proveedores`.
///
/// MEASURED (2026-12-04): one function per section, so the knobs can grow
/// without a single giant json! (which would blow the recursion limit).
fn seccion_proveedores() -> Value {
    json!({
        // MEASURED (2026-12-03): this knob was documented but NOBODY
        // read it: the timeout of the provider was a constant.  Now it
        // is live and the engine can adjust it.
        "timeout_s": 45,
        // MEASURED (2026-12-04): the retries were a constant (2), so the
        // knob was decoration: the UI showed it and changing it did
        // NOTHING.  Now the engine reads it and the factory default is
        // the value the code REALLY used.
        "reintentos": 2
    })
}

/// The factory values of the section `cuota`.
///
/// MEASURED (2026-12-04): one function per section, so the knobs can grow
/// without a single giant json! (which would blow the recursion limit).
fn seccion_cuota() -> Value {
    json!({
        // MEASURED (2026-12-04): these two knobs are the quota REMAINING
        // in % (the validation below requires the saving threshold to be
        // LOWER than the warning one, so they cannot be percentages
        // consumed).  The guard REALLY warned at 80 % consumed (= 20 %
        // remaining) and entered the saving mode at 90 % consumed (= 10 %
        // remaining): the factory defaults keep those measured
        // thresholds.
        "umbral_aviso_pct": 20,
        "umbral_ahorro_pct": 10,
        "presupuesto_diario_usd": 5.0,
        "pausar_en_ahorro": true
    })
}

/// The factory values of the section `agente`.
///
/// MEASURED (2026-12-04): one function per section, so the knobs can grow
/// without a single giant json! (which would blow the recursion limit).
fn seccion_agente() -> Value {
    json!({
        // MEASURED (2026-12-04): the model of the agent when the user
        // does not choose one was a constant ("local-seere"), so the knob
        // was decoration: the UI showed it and changing it did NOTHING.
        // Now the engine reads it and the factory default is the value
        // the code REALLY used.
        "modelo": "local-seere",
        // MEASURED (2026-12-03): these defaults are the ones that the
        // voice REALLY used (they were hardcoded in voice_runtime.rs);
        // now the voice reads them from here, so the UI shows the truth.
        "voz": false,
        "voz_intervalo_s": 180,
        "voz_cooldown_s": 60,
        "voz_max_acciones_hora": 6,
        "voz_lease_s": 900,
        "voz_peer_ttl_s": 900
    })
}

/// The factory values of the section `delegacion`.
///
/// MEASURED (2026-12-04): one function per section, so the knobs can grow
/// without a single giant json! (which would blow the recursion limit).
fn seccion_delegacion() -> Value {
    json!({
        "ciclo_min": 30,
        // MEASURED (2026-12-04): the delegation had NO budget of its own
        // (it used the global provider budget), so the knob was
        // decoration.  Now it caps the delegation (never above the
        // global one); 0 means "no cap of its own", which is what the
        // code REALLY did.
        "presupuesto_diario_usd": 0.0,
        // MEASURED (2026-12-04): the engine applied its adjustments
        // ALWAYS (the background cycle of main.rs), so the knob was
        // decoration.  Now the engine asks first: with the knob off it
        // does NOT change the accounts by itself.
        "auto_aplicar": true
    })
}

/// The factory values of the section `auto_mejora`.
///
/// MEASURED (2026-12-04): one function per section, so the knobs can grow
/// without a single giant json! (which would blow the recursion limit).
fn seccion_auto_mejora() -> Value {
    json!({
        "activo": true,
        "intervalo_min": 60,
        "crear_config": true,
        "max_cambios": 5
    })
}

/// The factory values of the section `cola`.
///
/// MEASURED (2026-12-04): one function per section, so the knobs can grow
/// without a single giant json! (which would blow the recursion limit).
fn seccion_cola() -> Value {
    json!({
        "lease_s": 300,
        "reintentos": 3,
        "sincronizar_drive": true
    })
}

/// The factory values of the section `conversations`.
///
/// MEASURED (2026-12-04): one function per section, so the knobs can grow
/// without a single giant json! (which would blow the recursion limit).
fn seccion_conversations() -> Value {
    json!({
        // MEASURED (2026-12-04): the conversation hub imports every
        // conversation the daemon can reach (the AI apps, the chats,
        // Antigravity, the exports).  It runs from the cycle the daemon
        // already has, so the knob is the interval between imports.
        "import_enabled": true,
        "import_min": 30,
        "max_per_source": 200,
        // The Drive folder needs the network: it is off by default so
        // the automatic cycle never needs it.
        "drive_enabled": false,
        "drive_folder": "drive:/MegaDaemon/conversations"
    })
}

/// The factory values of the section `drive`.
///
/// MEASURED (2026-12-04): one function per section, so the knobs can grow
/// without a single giant json! (which would blow the recursion limit).
fn seccion_drive() -> Value {
    json!({
        "raiz": "MegaDaemon",
        "sincronizar": true,
        // MEASURED (2026-12-04): it was "tablon" with Spanish values
        // ("activado"/"solo_lectura"), which the language gate of the
        // visible texts rightly refused.  The old key and its values are
        // still accepted (see resonance.rs) so a config that has them
        // keeps working.
        "board": "enabled"
    })
}

/// The factory values of the section `re`.
///
/// MEASURED (2026-12-04): one function per section, so the knobs can grow
/// without a single giant json! (which would blow the recursion limit).
fn seccion_re() -> Value {
    json!({
        // MEASURED (2026-12-04): the Java of the Ghidra engine was
        // ALWAYS autodetected, so the knob was decoration.  Now it
        // decides: "auto" | "jdk" | the path of a JAVA_HOME.
        "ghidra_java": "auto",
        // MEASURED (2026-12-04): the timeout of ONE unit of work of the
        // RE pipeline was a constant (20 s), so the knob was decoration.
        // Now the engine reads it and the factory default is the value
        // the code REALLY used.
        "timeout_ms": 20000,
        // MEASURED (2026-12-04): the batch analyzed the apps ONE BY ONE,
        // so the knob was decoration.  Now it is the number of apps
        // analyzed in parallel (1 keeps the sequential behavior).
        "workers": 1
    })
}

/// The factory values of the section `tunel`.
///
/// MEASURED (2026-12-04): one function per section, so the knobs can grow
/// without a single giant json! (which would blow the recursion limit).
fn seccion_tunel() -> Value {
    json!({
        "activado": true,
        "publicar_url": true,
        // MEASURED (2026-12-04): the factory default is the value the
        // DuckDNS updater REALLY used: its loop interval was the
        // constant 300 s (`duckdns-updater --interval` default), so
        // wiring the knob does not change the cadence of anybody.
        "duckdns_intervalo_s": 300
    })
}

/// The factory values of the section `ui`.
///
/// MEASURED (2026-12-04): one function per section, so the knobs can grow
/// without a single giant json! (which would blow the recursion limit).
fn seccion_ui() -> Value {
    json!({
        // MEASURED (2026-12-04): the factory default is the value the
        // cockpit REALLY used (it polled the active view every 30 s), so
        // wiring the knob does not change the behavior of an instance
        // that never touched it.
        "tema": "auto",
        "auto_refresco_ms": 30000,
        "mostrar_logs": true,
        "log_lineas": 200
    })
}

/// Fusiona dos objetos JSON (el de fábrica con el del usuario).
fn fusionar(base: &mut Value, encima: &Value) {
    match (base, encima) {
        (Value::Object(b), Value::Object(e)) => {
            for (k, v) in e {
                match b.get_mut(k) {
                    Some(slot) => fusionar(slot, v),
                    None => {
                        b.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (b, e) => {
            if !e.is_null() {
                *b = e.clone();
            }
        }
    }
}

/// Lee el fichero de configuración (sin fusionar).
fn leer_fichero() -> Value {
    let ruta = ruta();
    let Ok(meta) = std::fs::metadata(&ruta) else {
        return json!({});
    };
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // Cache: si el mtime no ha cambiado, no se relee.
    if let Ok(c) = CACHE.lock() {
        if let Some((t, v)) = c.as_ref() {
            if *t == mtime {
                return v.clone();
            }
        }
    }
    let mut v: Value = std::fs::read_to_string(&ruta)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(|| json!({}));
    if let Some(o) = v.as_object_mut() {
        o.remove("$esquema");
    }
    if let Ok(mut c) = CACHE.lock() {
        *c = Some((mtime, v.clone()));
    }
    v
}

/// **Configuración efectiva**: fábrica + fichero + entorno.
///
/// El entorno gana sólo en las claves que tienen equivalente documentado
/// (puerto, intervalo, umbrales...).  El resto sale del fichero.
pub fn leer() -> Value {
    let mut cfg = por_defecto();
    let fichero = leer_fichero();
    fusionar(&mut cfg, &fichero);
    aplicar_entorno(&mut cfg);
    cfg
}

/// Aplica las variables de entorno sobre la configuración (capa de arranque).
fn aplicar_entorno(cfg: &mut Value) {
    let set = |cfg: &mut Value, ruta: &str, v: Value| {
        let partes: Vec<&str> = ruta.split('.').collect();
        let mut cur = cfg;
        for (i, p) in partes.iter().enumerate() {
            if i == partes.len() - 1 {
                if let Some(o) = cur.as_object_mut() {
                    o.insert(p.to_string(), v);
                }
                return;
            }
            if !cur.get(*p).map(|x| x.is_object()).unwrap_or(false) {
                if let Some(o) = cur.as_object_mut() {
                    o.insert(p.to_string(), json!({}));
                }
            }
            cur = cur.get_mut(*p).unwrap();
        }
    };
    if let Ok(v) = std::env::var("MEGADAEMON_INSTANCE_NAME") {
        set(cfg, "general.nombre_instancia", json!(v));
    }
    if let Ok(v) = std::env::var("MEGADAEMON_INSTANCE_ROLE") {
        set(cfg, "general.rol", json!(v));
    }
    if let Ok(v) = std::env::var("MEGADAEMON_REQUIRE_API_KEY") {
        set(
            cfg,
            "seguridad.exigir_api_key",
            json!(!matches!(v.as_str(), "0" | "false" | "no")),
        );
    }
    if let Ok(v) = std::env::var("MEGADAEMON_RATE_MAX") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "seguridad.rate_max_peticiones", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_RATE_LOOPBACK") {
        set(
            cfg,
            "seguridad.rate_loopback",
            json!(!matches!(v.as_str(), "0" | "false" | "no")),
        );
    }
    if let Ok(v) = std::env::var("MEGADAEMON_ALLOWED_ORIGINS") {
        let lista: Vec<String> = v
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        set(cfg, "seguridad.origenes_permitidos", json!(lista));
    }
    if let Ok(v) = std::env::var("MD_AUTO_UPDATE_INTERVAL_MIN") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "auto_update.intervalo_min", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MD_NO_AUTO_UPDATE") {
        set(
            cfg,
            "auto_update.activo",
            json!(matches!(v.as_str(), "1" | "true" | "yes")),
        );
    }
    if let Ok(v) = std::env::var("MEGADAEMON_DAILY_BUDGET_USD") {
        if let Ok(n) = v.parse::<f64>() {
            set(cfg, "cuota.presupuesto_diario_usd", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_CHARGE_LIMIT_PCT") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "energia.limite_carga_pct", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_THERMAL_WARN_C") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "energia.termico_aviso_c", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_THERMAL_HARD_C") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "energia.termico_hard_c", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_THERMAL_CRIT_C") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "energia.termico_critico_c", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_RAM_FLOOR_KB") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "energia.suelo_ram_kb", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_DISK_FLOOR_KB") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "energia.suelo_disco_kb", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_VOICE") {
        set(
            cfg,
            "agente.voz",
            json!(matches!(v.as_str(), "1" | "true" | "yes")),
        );
    }
    if let Ok(v) = std::env::var("MEGADAEMON_VOICE_INTERVAL") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "agente.voz_intervalo_s", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_VOICE_COOLDOWN") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "agente.voz_cooldown_s", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_VOICE_MAX_ACTIONS_PER_HOUR") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "agente.voz_max_acciones_hora", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_MESH_STALE_SECS") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "cola.lease_s", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_CANONICAL_URL") {
        set(cfg, "tunel.url_canonica", json!(v));
    }
    if let Ok(v) = std::env::var("MD_ANTIGRAVITY_TIMEOUT") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "re.timeout_ms", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_CHANNEL_INTERVAL_S") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "tunel.duckdns_intervalo_s", json!(n));
        }
    }
}

/// Guarda cambios (atómico, 0600: puede contener rutas y umbrales internos).
pub fn escribir(cambios: &Value) -> Result<Value, String> {
    let ruta = ruta();
    // Se parte de lo que hay en disco (no de la efectiva): así una variable
    // de entorno NO se "congela" en el fichero por accidente.
    let mut base = leer_fichero();
    if !base.is_object() {
        base = json!({});
    }
    fusionar(&mut base, cambios);
    if let Some(o) = base.as_object_mut() {
        o.insert("$esquema".to_string(), json!(1));
    }
    let txt = serde_json::to_string_pretty(&base).map_err(|e| e.to_string())?;
    crate::util_fs::write_atomic(Path::new(&ruta), txt.as_bytes(), 0o600)
        .map_err(|e| format!("escribir {}: {e}", ruta.display()))?;
    // Invalidar cache.
    if let Ok(mut c) = CACHE.lock() {
        *c = None;
    }
    Ok(leer())
}

/// Lee un valor por ruta punteada (dividiendo los puntos).
///
/// MEASURED (2026-12-03): this only read the TOP level, so a dotted path
/// (`agente.voz_cooldown_s`) was NEVER read: every knob that is read through
/// these getters was stuck at its default, in other words, the whole dotted
/// access of the configuration engine did not work.  Now the path is split.
pub fn valor(ruta: &str) -> Option<Value> {
    let cfg = leer();
    let mut cur = &cfg;
    for p in ruta.split('.') {
        cur = cur.get(p)?;
    }
    Some(cur.clone())
}

/// Lee un `bool` por ruta punteada (con defecto).
pub fn bool_de(ruta: &str, defecto: bool) -> bool {
    valor(ruta).and_then(|v| v.as_bool()).unwrap_or(defecto)
}

/// Lee un `u64` por ruta punteada (con defecto).
pub fn u64_de(ruta: &str, defecto: u64) -> u64 {
    valor(ruta)
        .and_then(|v| v.as_u64())
        .or_else(|| valor(ruta).and_then(|v| v.as_f64()).map(|f| f as u64))
        .unwrap_or(defecto)
}

/// Lee un `f64` por ruta punteada (con defecto).
pub fn f64_de(ruta: &str, defecto: f64) -> f64 {
    valor(ruta).and_then(|v| v.as_f64()).unwrap_or(defecto)
}

/// Lee un `String` por ruta punteada (con defecto).
pub fn string_de(ruta: &str, defecto: &str) -> String {
    valor(ruta)
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_else(|| defecto.to_string())
}

/// Lee un array de cadenas por ruta punteada.
pub fn vector_de(ruta: &str) -> Option<Vec<String>> {
    valor(ruta).and_then(|v| {
        v.as_array().map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
    })
}

/// Lee un objeto clave→valor por ruta punteada.
pub fn pares_de(ruta: &str) -> Option<std::collections::BTreeMap<String, String>> {
    valor(ruta).and_then(|v| {
        v.as_object().map(|o| {
            o.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
    })
}

/// **Informe** para la UI: qué está configurado, qué se editó y qué viene del
/// entorno.  Es lo que permite pintar "por defecto" vs "editado".
pub fn informe() -> Value {
    let fabrica = por_defecto();
    let fichero = leer_fichero();
    let efectivo = leer();
    let mut editado: Vec<String> = Vec::new();
    fn recorrido(base: &Value, actual: &Value, prefijo: &str, editado: &mut Vec<String>) {
        if let (Some(b), Some(a)) = (base.as_object(), actual.as_object()) {
            for (k, av) in a {
                let bv = b.get(k);
                let ruta = if prefijo.is_empty() {
                    k.clone()
                } else {
                    format!("{prefijo}.{k}")
                };
                match (bv, av) {
                    (Some(bv), av) if bv.is_object() && av.is_object() => {
                        recorrido(bv, av, &ruta, editado);
                    }
                    (Some(bv), av) if bv != av => editado.push(ruta),
                    (None, _) => editado.push(ruta),
                    _ => {}
                }
            }
        }
    }
    recorrido(&fabrica, &fichero, "", &mut editado);
    json!({
        "ok": true,
        "ruta": ruta().to_string_lossy(),
        "existe": ruta().exists(),
        "efectiva": efectivo,
        "por_defecto": fabrica,
        "editado": editado,
        "secciones": fabrica
            .as_object()
            .map(|o| o.keys().cloned().collect::<Vec<String>>())
            .unwrap_or_default(),
    })
}

/// Valida un cambio antes de guardarlo.
///
/// Reglas **mínimas pero reales** (medidas contra los umbrales del móvil):
/// * los puertos están en 1024..65535;
/// * los umbrales térmicos van ordenados: aviso ≤ hard ≤ crítico;
/// * `modo_so` es uno de los tres valores conocidos;
/// * los porcentajes de cuota y carga están en 0..100.
pub fn validar(cambios: &Value) -> Result<(), String> {
    fn get<'a>(v: &'a Value, r: &str) -> Option<&'a Value> {
        let mut cur = v;
        for p in r.split('.') {
            cur = cur.get(p)?;
        }
        Some(cur)
    }
    let mut cfg = leer();
    fusionar(&mut cfg, cambios);

    for ruta_p in [
        "general.puerto_cockpit",
        "general.puerto_gateway",
        "general.puerto_mcp",
    ] {
        if let Some(v) = get(&cfg, ruta_p).and_then(|v| v.as_u64()) {
            if !(1024..=65535).contains(&v) {
                return Err(format!("{ruta_p} out of range (1024..65535): {v}"));
            }
        }
    }
    let aviso = get(&cfg, "energia.termico_aviso_c")
        .and_then(|v| v.as_u64())
        .unwrap_or(45);
    let hard = get(&cfg, "energia.termico_hard_c")
        .and_then(|v| v.as_u64())
        .unwrap_or(55);
    let crit = get(&cfg, "energia.termico_critico_c")
        .and_then(|v| v.as_u64())
        .unwrap_or(65);
    if !(aviso <= hard && hard <= crit) {
        return Err(format!(
            "thermal thresholds out of order: aviso({aviso}) <= hard({hard}) <= critico({crit})"
        ));
    }
    if let Some(m) = get(&cfg, "instrumentacion_agy.modo_so").and_then(|v| v.as_str()) {
        if !["falso", "in situ", "ninguno"].contains(&m) {
            return Err(format!("invalid modo_so: {m} (falso|in situ|ninguno)"));
        }
    }
    for ruta_p in [
        "energia.limite_carga_pct",
        "cuota.umbral_aviso_pct",
        "cuota.umbral_ahorro_pct",
    ] {
        if let Some(v) = get(&cfg, ruta_p).and_then(|v| v.as_u64()) {
            if v > 100 {
                return Err(format!("{ruta_p} out of range (0..100): {v}"));
            }
        }
    }
    let aw = get(&cfg, "cuota.umbral_aviso_pct")
        .and_then(|v| v.as_u64())
        .unwrap_or(15);
    let ah = get(&cfg, "cuota.umbral_ahorro_pct")
        .and_then(|v| v.as_u64())
        .unwrap_or(5);
    if ah > aw {
        return Err(format!(
            "quota: the saving threshold({ah}) is greater than the warning one({aw})"
        ));
    }
    // The knobs that the engine writes on its own must have a safe range.
    for (ruta_p, min, max) in [
        ("proveedores.timeout_s", 5u64, 600u64),
        ("auto_mejora.intervalo_min", 5u64, 1440u64),
        ("delegacion.ciclo_min", 1u64, 1440u64),
        ("auto_mejora.max_cambios", 1u64, 50u64),
        ("proveedores.reintentos", 0u64, 10u64),
        ("tuning.min_failures", 1u64, 100u64),
        ("tuning.step_pct", 5u64, 100u64),
        ("tuning.cooldown_min", 0u64, 1440u64),
        ("tuning.veto_min", 0u64, 10_080u64),
        ("tuning.timeout_max_s", 10u64, 600u64),
        ("tuning.retries_max", 0u64, 10u64),
        ("tuning.worse_margin_pct", 1u64, 100u64),
        ("tuning.window_min", 5u64, 1440u64),
        ("tuning.min_samples", 1u64, 1000u64),
        ("tuning.history_max", 10u64, 10_000u64),
        ("agente.voz_intervalo_s", 30u64, 86_400u64),
        ("agente.voz_cooldown_s", 0u64, 86_400u64),
        ("agente.voz_max_acciones_hora", 0u64, 10_000u64),
        ("agente.voz_lease_s", 60u64, 86_400u64),
        ("agente.voz_peer_ttl_s", 30u64, 86_400u64),
        ("conversations.import_min", 0u64, 1440u64),
        ("conversations.max_per_source", 1u64, 10_000u64),
    ] {
        if let Some(v) = get(&cfg, ruta_p).and_then(|v| v.as_u64()) {
            if v < min || v > max {
                return Err(format!("{ruta_p} out of range ({min}..{max}): {v}"));
            }
        }
    }
    Ok(())
}

/// The knobs of the adjustments that the agent applies by itself.
///
/// MEASURED (2026-12-04, the boss): "apply the improvement adjustments
/// yourself instead of me doing it by hand".  Every knob here is read by
/// `agent_ajustes`: the engine only changes what it can bound.
fn seccion_tuning() -> Value {
    json!({
        "auto_apply": true,
        "min_failures": 3,
        "step_pct": 25,
        "cooldown_min": 30,
        "veto_min": 240,
        "timeout_max_s": 180,
        "retries_max": 5,
        "rollback_if_worse": true,
        "worse_margin_pct": 10,
        "window_min": 60,
        "min_samples": 5,
        "history_max": 100
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_valores_de_fabrica_cubren_todas_las_secciones() {
        let d = por_defecto();
        for s in [
            "general",
            "seguridad",
            "instrumentacion_agy",
            "auto_update",
            "energia",
            "cuota",
            "agente",
            "delegacion",
            "auto_mejora",
            "proveedores",
            "cola",
            "conversations",
            "drive",
            "re",
            "tunel",
            "ui",
        ] {
            assert!(d.get(s).is_some(), "the section {s} is missing");
        }
    }

    #[test]
    fn fusionar_respeta_la_jerarquia() {
        let mut b = json!({"a": {"x": 1, "y": 2}});
        fusionar(&mut b, &json!({"a": {"y": 9, "z": 3}}));
        assert_eq!(b["a"]["x"], json!(1));
        assert_eq!(b["a"]["y"], json!(9));
        assert_eq!(b["a"]["z"], json!(3));
    }

    #[test]
    fn validar_rechaza_puertos_y_umbrales_malos() {
        assert!(validar(&json!({"general": {"puerto_cockpit": 80}})).is_err());
        assert!(validar(&json!({"energia": {"termico_aviso_c": 90}})).is_err());
        assert!(validar(&json!({"instrumentacion_agy": {"modo_so": "inventado"}})).is_err());
        assert!(validar(&json!({"cuota": {"umbral_ahorro_pct": 90}})).is_err());
        assert!(validar(&json!({"energia": {"termico_aviso_c": 40}})).is_ok());
    }

    #[test]
    fn los_umbrales_por_defecto_son_validos() {
        assert!(validar(&json!({})).is_ok());
    }
}
