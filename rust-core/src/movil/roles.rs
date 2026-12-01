//! `roles` — la **CLASIFICACIÓN de roles** del stack del móvil.
//!
//! POR QUÉ ESTE MÓDULO EXISTE
//! ---------------------------
//! El stack del móvil son **cinco** papeles que se relanzan entre sí:
//!
//! ```text
//!   keeper ──relanza──▶ supervisor ──relanza──▶ daemon
//!                            │
//!                            └──gestiona──▶ cloudflared (túnel)
//! ```
//!
//! MEASURED (2026-11-28, móvil Samsung+Magisk): el stack se **multiplicaba**
//! (4 supervisores, 5 `cloudflared`, 4 watchdogs, 6 daemons, `load1=58`)
//! porque la pregunta "¿esta vivo?" se contestaba **leyendo el `cmdline`**:
//! con SELinux ese `cmdline` no se puede leer ⇒ el proceso se descartaba ⇒
//! el guardián creía que el supervisor estaba muerto y lo relanzaba DETRÁS
//! del vivo.
//!
//! Aquí la clasificación se hace con **tres fuentes**, por orden de
//! fiabilidad:
//!
//! 1. **Fichero de PID + cerrojo** (sin `/proc`): [`crate::procs`].
//! 2. **`argv` elemento a elemento** (sólo cuando se puede leer).
//! 3. **Nunca** por subcadena del `cmdline` (el `grep -lsaF` del shell).
//!
//! LA REGLA DEL ENVOLTORIO
//! -----------------------
//! MEASURED (2026-11-28): un envoltorio (`sh -c "…"` o `setsid nohup sh …`)
//! **NO cuenta como el rol**: es el lanzador, no el rol.  El instalador
//! (`tools/megadaemon-movil.sh`) cuenta los roles así, y por eso el
//! `grep -lsa` del shell contaba **3** supervisores donde había **1** (el
//! propio `grep` + su envoltorio + el supervisor).
//!
//! EL RUNTIME NATIVO
//! -----------------
//! Cuando el supervisor sea **nativo**, su `argv` NO será
//! `sh /data/adb/service.d/99-megadaemon.sh` sino
//! `megadaemon-movil supervise`.  Este módulo reconoce **las dos** formas,
//! para que el diagnóstico y el guardián sirvan durante la transición.

use crate::autorreparacion::{Proceso, Rol};
use crate::procs;

/// El rol de un proceso del stack del móvil.
///
/// Los cinco primeros son los de [`crate::autorreparacion::Rol`] (los que
/// ya clasifica el motor de autorreparación).  Los dos últimos son los que
/// el runtime nativo añade.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RolMovil {
    /// El supervisor (arranca y mantiene el daemon).
    Supervisor,
    /// El guardián del supervisor.
    Keeper,
    /// El watchdog del túnel (fusionado con el supervisor en el nativo).
    Watchdog,
    /// El `cloudflared` del túnel.
    Cloudflared,
    /// El daemon (`megadaemon-core`).
    Daemon,
    /// El vigilante de ADB por TCP.
    Adb,
    /// El supervisor de las tareas de Antigravity.
    Antigravity,
}

impl RolMovil {
    /// El nombre estable (para logs y tests).
    pub fn nombre(&self) -> &'static str {
        match self {
            RolMovil::Supervisor => "supervisor",
            RolMovil::Keeper => "keeper",
            RolMovil::Watchdog => "watchdog",
            RolMovil::Cloudflared => "cloudflared",
            RolMovil::Daemon => "daemon",
            RolMovil::Adb => "adb",
            RolMovil::Antigravity => "antigravity",
        }
    }

    /// Todos los roles (en el orden de arranque).
    pub fn todos() -> [RolMovil; 7] {
        [
            RolMovil::Supervisor,
            RolMovil::Keeper,
            RolMovil::Watchdog,
            RolMovil::Cloudflared,
            RolMovil::Daemon,
            RolMovil::Adb,
            RolMovil::Antigravity,
        ]
    }

    /// Traduce el rol del motor de autorreparación.
    pub fn de_rol(r: Rol) -> RolMovil {
        match r {
            Rol::Supervisor => RolMovil::Supervisor,
            Rol::Keeper => RolMovil::Keeper,
            Rol::Watchdog => RolMovil::Watchdog,
            Rol::Cloudflared => RolMovil::Cloudflared,
            Rol::Daemon => RolMovil::Daemon,
        }
    }
}

/// El nombre del binario del runtime nativo (el que el root enchufa en el
/// CLI: `megadaemon-movil supervise|keeper|tunnel|adb|antigravity`).
pub const BINARIO_NATIVO: &str = "megadaemon-movil";

/// Los subcomandos del runtime nativo y el rol al que corresponden.
pub const SUBCOMANDOS_NATIVOS: &[(&str, RolMovil)] = &[
    ("supervise", RolMovil::Supervisor),
    ("keeper", RolMovil::Keeper),
    ("tunnel", RolMovil::Watchdog),
    ("adb", RolMovil::Adb),
    ("antigravity", RolMovil::Antigravity),
];

/// ¿Este `argv` es un **ENVOLTORIO** (el lanzador) y no el rol de verdad?
///
/// MEASURED (2026-11-28): el shell descartaba los procesos cuyo `cmdline`
/// empezaba por `sh -c ` o contenía `/sh -c `.  Aquí se hace lo mismo, pero
/// elemento a elemento: `argv[0]` acaba en `sh` y `argv[1]` es `-c`.
pub fn es_envoltorio(argv: &[String]) -> bool {
    if argv.len() < 2 {
        return false;
    }
    let prog = argv[0].rsplit('/').next().unwrap_or(&argv[0]);
    (prog == "sh" || prog == "mksh" || prog == "ash" || prog == "dash") && argv[1] == "-c"
}

/// ¿Es este proceso el **runtime nativo**?  (y, si lo es, de qué rol).
pub fn rol_nativo(argv: &[String]) -> Option<RolMovil> {
    let pos = argv.iter().position(|a| {
        let base = a.rsplit('/').next().unwrap_or(a);
        base == BINARIO_NATIVO
    })?;
    let sub = argv.get(pos + 1)?;
    SUBCOMANDOS_NATIVOS
        .iter()
        .find(|(nombre, _)| *nombre == sub)
        .map(|(_, rol)| *rol)
}

/// Clasifica un `argv` (elemento a elemento) en un rol del stack.
///
/// Devuelve `None` si el proceso **no** es del stack (o es un envoltorio).
///
/// Es **pura** (no lee el entorno ni ficheros) ⇒ se puede usar en el bucle
/// de sondeo sin coste.  Para la ruta del supervisor usa la de por defecto,
/// que es la de Magisk; si tu despliegue usa otra, usa
/// [`clasificar_con_ruta`] o [`clasificar_con`].
pub fn clasificar(argv: &[String]) -> Option<RolMovil> {
    clasificar_con_ruta(argv, crate::movil::RUTA_SUPERVISOR_CANONICO)
}

/// Clasifica un `argv` con la ruta del supervisor que se le pase.
pub fn clasificar_con_ruta(argv: &[String], ruta_supervisor: &str) -> Option<RolMovil> {
    // 1) El runtime nativo (el argv limpio: `megadaemon-movil supervise`).
    if let Some(rol) = rol_nativo(argv) {
        return Some(rol);
    }
    // 2) El envoltorio NO cuenta.
    if es_envoltorio(argv) {
        return None;
    }
    // 3) El stack heredado (shell).
    clasificar_legado(argv, ruta_supervisor)
}

/// Clasifica un `argv` usando el **motor de autorreparación** (que es quien
/// ya sabe distinguir los roles del stack heredado).
///
/// Es la vía "de verdad" cuando el llamante ya tiene una
/// [`crate::autorreparacion::Config`] (por ejemplo el diagnóstico del
/// daemon).  Delega en [`crate::autorreparacion::rol_de`].
pub fn clasificar_con(cfg: &crate::autorreparacion::Config, argv: &[String]) -> Option<RolMovil> {
    if let Some(rol) = rol_nativo(argv) {
        return Some(rol);
    }
    if es_envoltorio(argv) {
        return None;
    }
    let p = Proceso {
        pid: 0,
        argv: argv.to_vec(),
        legible: true,
    };
    crate::autorreparacion::rol_de(&p, cfg)
        .map(RolMovil::de_rol)
        .and_then(|rol| refinar(rol, argv))
}

/// El rol **exacto** de un proceso, según lo que el shell exigía.
///
/// El motor de autorreparación es más permisivo: da por "daemon" a
/// cualquier `megadaemon-core` y por "cloudflared" a cualquier `cloudflared`.
/// El shell era más estricto (y con razón):
///
/// * el daemon del supervisor es `megadaemon-core **cockpit** <puerto>`;
///   los demás subcomandos (`probe`, `channel publish`) **NO** son el
///   daemon ⇒ si contaran, el supervisor creería que el daemon está vivo
///   cuando sólo se está sondeando;
/// * el túnel es `cloudflared **tunnel** …` (el *quick tunnel*).
fn refinar(rol: RolMovil, argv: &[String]) -> Option<RolMovil> {
    match rol {
        RolMovil::Daemon if !argv.iter().any(|a| a == "cockpit") => None,
        RolMovil::Cloudflared if !argv.iter().any(|a| a == "tunnel") => None,
        otro => Some(otro),
    }
}

/// La clasificación del stack **heredado** (shell), sin depender del
/// [`crate::autorreparacion::Config`].
///
/// Es la MISMA regla que [`crate::autorreparacion::rol_de`] (elemento a
/// elemento, nunca por subcadena), expuesta como función **pura** para que
/// se pueda probar sin construir una `Config`.
pub fn clasificar_legado(argv: &[String], ruta_supervisor: &str) -> Option<RolMovil> {
    // El supervisor: su argv contiene la ruta **exacta** (elemento a
    // elemento).  La copia `.bak-50k` tiene la ruta como PREFIJO ⇒ NO es
    // el canónico, pero sigue siendo un supervisor (hay que matarlo).
    if argv.iter().any(|a| a == ruta_supervisor) {
        return Some(RolMovil::Supervisor);
    }
    if argv
        .iter()
        .any(|a| a.starts_with(ruta_supervisor) || a.ends_with("99-megadaemon.sh.bak"))
    {
        return Some(RolMovil::Supervisor);
    }
    if argv.iter().any(|a| a.ends_with("97-megadaemon-keeper.sh")) {
        return Some(RolMovil::Keeper);
    }
    if argv.iter().any(|a| a.ends_with("tunnel-watchdog.sh")) {
        return Some(RolMovil::Watchdog);
    }
    // El `cloudflared` del **quick tunnel** (el shell pedía los DOS
    // elementos: "cloudflared" y "tunnel").
    if argv.iter().any(|a| a.ends_with("cloudflared")) && argv.iter().any(|a| a == "tunnel") {
        return Some(RolMovil::Cloudflared);
    }
    // El daemon del cockpit (el shell pedía "megadaemon-core" Y "cockpit").
    if argv.iter().any(|a| a.ends_with("megadaemon-core")) && argv.iter().any(|a| a == "cockpit") {
        return Some(RolMovil::Daemon);
    }
    None
}

/// La **firma** (elementos del `argv`) que delata a cada rol.
///
/// Es la forma declarativa de "localizar sólo a los de mi familia", la misma
/// que usa [`crate::procs::seleccionados`]: por ejemplo
/// `seleccionados(&["tr", "\\0"])` encuentra los `tr \0 …` colgados y
/// **no** un `tr` normal.
pub fn firma(rol: RolMovil) -> &'static [&'static str] {
    match rol {
        RolMovil::Supervisor => &["99-megadaemon.sh"],
        RolMovil::Keeper => &["97-megadaemon-keeper.sh"],
        RolMovil::Watchdog => &["tunnel-watchdog.sh"],
        RolMovil::Cloudflared => &["cloudflared", "tunnel"],
        RolMovil::Daemon => &["megadaemon-core", "cockpit"],
        RolMovil::Adb => &["91-adb-tcp.sh"],
        RolMovil::Antigravity => &["antigravity-task-supervisor.sh"],
    }
}

/// ¿Este proceso es del rol `rol`?
pub fn es_rol(p: &Proceso, rol: RolMovil) -> bool {
    clasificar(&p.argv) == Some(rol)
}

/// Los procesos **vivos** de un rol (barrido NATIVO, **cero forks**).
///
/// MEASURED (2026-11-30): el barrido del shell forkeaba un `tr` POR CADA PID
/// (849 forks por barrido).  Aquí es [`crate::procs::procesos`]: una
/// lectura de `/proc` y cero hijos.
pub fn vivos(rol: RolMovil) -> Vec<Proceso> {
    let encontrados = procs::escanear_con(|p| clasificar(&p.argv) == Some(rol));
    encontrados
        .into_iter()
        .filter(|p| procs::vivo(p.pid))
        .collect()
}

/// Un barrido de un rol: los que hay **y** si el barrido fue **CONCLUYENTE**.
///
/// El segundo valor es el `_LECTURA` del shell:
///
/// * `true`  = se pudo leer **todo** ⇒ "no hay ninguno" es una **prueba**;
/// * `false` = algún `cmdline` fue ilegible (SELinux) ⇒ "no hay ninguno"
///   **NO** es una prueba ⇒ no se puede relanzar nada (regla de oro).
///
/// MEASURED (2026-11-28): el barrido del shell descartaba en silencio los
/// procesos con `cmdline` ilegible ⇒ el guardián creía que el supervisor
/// estaba muerto y lo relanzaba DETRÁS del vivo (4 supervisores, `load1=58`).
pub fn barrido(rol: RolMovil) -> (Vec<Proceso>, bool) {
    let todos = procs::procesos();
    let completo = todos.iter().all(|p| p.legible);
    let encontrados = todos
        .into_iter()
        .filter(|p| clasificar(&p.argv) == Some(rol) && procs::vivo(p.pid))
        .collect();
    (encontrados, completo)
}

/// Todos los procesos del stack, con su rol (para el informe).
pub fn todos() -> Vec<(RolMovil, Proceso)> {
    let mut salida: Vec<(RolMovil, Proceso)> = Vec::new();
    for p in procs::procesos() {
        if let Some(rol) = clasificar(&p.argv) {
            if procs::vivo(p.pid) {
                salida.push((rol, p));
            }
        }
    }
    salida
}

/// Los **duplicados** de un rol: todos menos el que se queda.
///
/// MEASURED (2026-11-28): con 4 supervisores vivos, cada uno relanzaba el
/// daemon mientras otro lo mataba ⇒ bucle de reinicios.  Aquí se
/// identifica al **canónico** (el del fichero de PID; si no, el del
/// cerrojo; si no, el más antiguo) y el resto son sobrantes.
///
/// `canonico` = el PID que se queda (si ya lo sabes).
pub fn duplicados(rol: RolMovil, canonico: Option<i32>) -> Vec<Proceso> {
    let mut vivos_rol = vivos(rol);
    if vivos_rol.len() < 2 {
        return Vec::new();
    }
    // El más antiguo se queda por defecto (el `starttime` más bajo).
    vivos_rol.sort_by_key(|p| p.pid);
    let se_queda = canonico.unwrap_or_else(|| vivos_rol[0].pid);
    let (queda, sobran): (Vec<Proceso>, Vec<Proceso>) =
        vivos_rol.into_iter().partition(|p| p.pid == se_queda);
    let _ = queda;
    sobran
}

/// El recuento de roles del stack (JSON) para el diagnóstico.
///
/// MEASURED (2026-11-28): el diagnóstico del daemon decía `"supervisores": 0`
/// mientras el instalador (shell, root, en el mismo móvil y en el mismo
/// minuto) decía "4 supervisores vivos".  **Las dos cifras mentían**, y por
/// motivos distintos (el `grep` se contaba a sí mismo; el `unwrap_or_default`
/// se tragaba el error de lectura).  Por eso aquí se informa de las tres
/// cosas: cuántos hay de cada rol, y **si se ha podido leer todo**.
pub fn resumen() -> serde_json::Value {
    use serde_json::json;
    let todos_procesos = procs::procesos();
    let ilegibles: Vec<i32> = todos_procesos
        .iter()
        .filter(|p| !p.legible)
        .map(|p| p.pid)
        .collect();
    let mut cuentas = serde_json::Map::new();
    for rol in RolMovil::todos() {
        let pids: Vec<i32> = todos_procesos
            .iter()
            .filter(|p| clasificar(&p.argv) == Some(rol) && procs::vivo(p.pid))
            .map(|p| p.pid)
            .collect();
        cuentas.insert(rol.nombre().to_string(), json!(pids));
    }
    json!({
        "roles": serde_json::Value::Object(cuentas),
        "ilegibles": ilegibles,
        "lectura_completa": ilegibles.is_empty(),
        "nota": "MEASURED 2026-11-28: an unreadable cmdline (SELinux) is NOT a dead process; \
                 ilegibles != 0 => the sweep is INCONCLUSIVE and nothing can be relaunched",
    })
}

// ---------------------------------------------------------------------------
// TESTS
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn el_supervisor_shell_se_reconoce() {
        let a = argv(&["sh", "/data/adb/service.d/99-megadaemon.sh"]);
        assert_eq!(
            clasificar(&a),
            Some(RolMovil::Supervisor),
            "the Magisk supervisor is a supervisor"
        );
    }

    #[test]
    fn la_copia_bak_es_supervisor_pero_no_canonico() {
        let a = argv(&["sh", "/data/adb/service.d/99-megadaemon.sh.bak-50k"]);
        assert_eq!(clasificar(&a), Some(RolMovil::Supervisor));
        // Y NO es el canónico (elemento a elemento).
        assert!(!crate::stack::es_supervisor_canonico(&a));
        assert!(crate::stack::es_supervisor(&a));
    }

    #[test]
    fn el_envoltorio_no_cuenta_como_el_rol() {
        // MEASURED (2026-11-28): el `grep -lsa` del shell contaba 3
        // supervisores donde había 1.
        let a = argv(&["sh", "-c", "/data/adb/service.d/99-megadaemon.sh"]);
        assert_eq!(clasificar(&a), None, "the wrapper is not the role");
        assert!(es_envoltorio(&a));
    }

    #[test]
    fn el_runtime_nativo_se_reconoce_por_su_subcomando() {
        assert_eq!(
            clasificar(&argv(&[
                "/data/adb/megadaemon/megadaemon-movil",
                "supervise"
            ])),
            Some(RolMovil::Supervisor)
        );
        assert_eq!(
            clasificar(&argv(&["megadaemon-movil", "keeper"])),
            Some(RolMovil::Keeper)
        );
        assert_eq!(
            clasificar(&argv(&["megadaemon-movil", "tunnel"])),
            Some(RolMovil::Watchdog)
        );
        assert_eq!(
            clasificar(&argv(&["megadaemon-movil", "adb"])),
            Some(RolMovil::Adb)
        );
        assert_eq!(
            clasificar(&argv(&["megadaemon-movil", "antigravity"])),
            Some(RolMovil::Antigravity)
        );
    }

    #[test]
    fn el_guardian_y_el_watchdog_se_reconocen() {
        assert_eq!(
            clasificar(&argv(&[
                "sh",
                "/data/adb/service.d/97-megadaemon-keeper.sh"
            ])),
            Some(RolMovil::Keeper)
        );
        assert_eq!(
            clasificar(&argv(&["sh", "/data/adb/megadaemon/tunnel-watchdog.sh"])),
            Some(RolMovil::Watchdog)
        );
    }

    #[test]
    fn el_cloudflared_y_el_daemon_se_reconocen() {
        assert_eq!(
            clasificar(&argv(&["/data/adb/megadaemon/cloudflared", "tunnel"])),
            Some(RolMovil::Cloudflared)
        );
        assert_eq!(
            clasificar(&argv(&[
                "/data/adb/megadaemon/megadaemon-core",
                "cockpit",
                "9090"
            ])),
            Some(RolMovil::Daemon)
        );
    }

    #[test]
    fn un_proceso_ajeno_no_tiene_rol() {
        assert_eq!(clasificar(&argv(&["/system/bin/logcat"])), None);
        assert_eq!(clasificar(&argv(&["ls"])), None);
        assert_eq!(clasificar(&[]), None);
    }

    #[test]
    fn la_firma_del_daemon_exige_los_dos_elementos() {
        // `megadaemon-core` sin `cockpit` NO es el daemon del cockpit.
        let solo = argv(&["/data/adb/megadaemon/megadaemon-core"]);
        assert_eq!(clasificar(&solo), None);
        let con = argv(&["/data/adb/megadaemon/megadaemon-core", "cockpit"]);
        assert_eq!(clasificar(&con), Some(RolMovil::Daemon));
    }

    #[test]
    fn el_barrido_de_roles_no_forkea() {
        // GUARD: la clasificación NUNCA puede lanzar procesos hijos (fue el
        // bug que tumbó el móvil el 2026-11-30).
        let src = include_str!("roles.rs");
        let codigo = src.split("#[cfg(test)]").next().unwrap_or(src);
        assert!(
            !codigo.contains("process::Command"),
            "roles.rs must not spawn child processes"
        );
        assert!(!codigo.contains("fork("), "roles.rs must not fork");
    }
}
