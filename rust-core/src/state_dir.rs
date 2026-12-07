//! Instance state directory: **single source of truth**.
//!
//! ¿POR QUÉ?
//! ---------
//! `cockpit_server::state_dir()` es la ruta que usan el daemon, la bóveda de
//! proveedores (`providers.rs`), el cliente de Drive (`google_auth.rs`) y el
//! motor de backup. Al estar dentro de `cockpit_server` (un módulo de 107 KB
//! which drags half a crate), any binary that wants to use the vault
//! you have to compile the entire daemon.
//!
//! MEASURED 2026-11-22: el binario `md-backup` ARM64 pedía ~2,2 GB al rustc y
//! the OOM killer killed it (6 SIGKILL) in a 3 GB container ⇒ the module
//! is extracted here and `cockpit_server::state_dir()` **delegates** to it ⇒ a single
//! definición, dos usuarios.

/// Default state directory (that of the app on the mobile).
pub const STATE_DIR: &str = "/data/user/0/com.agy/files/megadaemon/state";

/// Default state directory OFF mobile (desktop and CI).
///
/// MEASURED 2026-11-28 (CI run 46106444833): the default was the app path
/// **ANDROID** for all hosts.  In the CI (Linux) that route does not exist and does not
/// es escribible, y los **arneses de integración** (`rust-core/tests/`) enlazan
/// the library **without** `cfg(test)` ⇒ `state_dir()` returned them
/// `/data/user/0/com.agy/...` ⇒ "Permission denied (os error 13)" al guardar
/// the quota status.  Outside of the mobile, the state goes to the user's home.
pub const STATE_DIR_ESCRITORIO: &str = ".local/share/megadaemon/state";

/// Directorio de estado de la instancia.
///
/// * `MEGADAEMON_STATE_DIR` if set (and not empty);
/// * si no, [`STATE_DIR`].
pub fn state_dir() -> String {
    // MEASURED 2026-11-25 (red CI, 3rd time): in the TESTS the status is the
    // temporal por hilo (abajo).  Antes, `devlog::ruta()` usaba esta
    // function ⇒ wrote in the mobile path (`/data/user/0/...`), which in
    // el CI no es escribible ⇒ `append()` fallaba en silencio y el test
    // leía 0 entradas.  En local pasaba (root) y en CI no.
    // MEASURED (2026-12-06, CI): with a `return` inside the `cfg(test)`
    // block, the `state_dir_real()` below was UNREACHABLE code in the test
    // builds (warning `unreachable expression`) and the compiler did not
    // prove that the function returned `String` in both configurations.
    // Now each configuration has its own block as the LAST
    // expression: the return type is checked in both cases.
    #[cfg(test)]
    {
        state_dir_de_test()
    }
    #[cfg(not(test))]
    {
        state_dir_real()
    }
}

/// The REAL state (production): the env var if it is set, if not the host.
///
/// MEASURED 2026-11-28 (CI run 46106444833): on Android (mobile) the status
/// It is the one of the app; on any other host (desktop, CI) is the one on the
/// user, because the app path **does not exist** there.
fn state_dir_real() -> String {
    resolver(std::env::var("MEGADAEMON_STATE_DIR").ok().as_deref())
}

/// State resolution: **pure** (does not read the environment inside), so that
/// can test without touching global variables (which in tests are of the
/// proceso entero y los tests corren en paralelo).
///
/// MEASURED 2026-11-28: env var commands; if it is not there (or is blank), the
/// default depende del host.
pub fn resolver(env: Option<&str>) -> String {
    if let Some(d) = env {
        let d = d.trim();
        if !d.is_empty() {
            return d.to_string();
        }
    }
    default_del_host()
}

/// The host's default: the app on Android, the user's on the rest.
fn default_del_host() -> String {
    if cfg!(target_os = "android") {
        return STATE_DIR.to_string();
    }
    // MEASURED 2026-11-28: sin `$HOME` no hay dónde escribir ⇒ se cae a la
    // app path (which at least is what the rest of the code expects).
    match std::env::var("HOME") {
        Ok(h) if !h.trim().is_empty() => {
            let h = h.trim_end_matches('/');
            format!("{h}/{STATE_DIR_ESCRITORIO}")
        }
        _ => STATE_DIR.to_string(),
    }
}

/// TESTS status: one directory **per test thread**.
///
/// MEASURED 2026-11-25 (CI rojo, run 0d74b89): los tests de Rust corren en
/// parallel within the same process and ALL share the same
/// `state_dir` ⇒ are stepped on.  Measured red: `devlog` read the entry that
/// había escrito otro test (`left: String("masa")`, `right: "prueba"`) y
/// `task_scheduler` saw the task claimed by another test.
///
/// Here the directory is derived from the **thread name**, which in Rust is the
/// test name ⇒ each test has its own state (files, queue,
/// bitácora) y los tests que fijan `MEGADAEMON_STATE_DIR` siguen mandando
/// (esa variable tiene prioridad).
#[cfg(test)]
pub fn state_dir_de_test() -> String {
    // MEASURED 2026-11-25 (CI rojo, dos veces): la env var
    // `MEGADAEMON_STATE_DIR` es GLOBAL AL PROCESO y los tests corren en
    // PARALELO => el test que la fijaba se la quitaba al otro de al lado
    // (`devlog` read 0 entries, `task_scheduler` saw task
    // claimed).  Here the env var is NOT looked at: the status of each test is
    // its temporal, derived from the thread.
    //
    // MEASURED 2026-11-25 (red CI): the DEFAULT state dir is the path of the
    // mobile (`/data/user/0/com.agy/files/megadaemon/state`), which in the CI does not
    // es escribible => "Permission denied (os error 13)".  Los tests viven
    // in a storm, by thread.
    let base = std::env::temp_dir().join(format!("megadaemon-test-{}", std::process::id()));
    // The key is the **ThreadId**, not the name: MEASURED (red CI, 3rd time) the
    // devlog kept crashing intermittently because two threads with the
    // SAME name (or no name) shared the same directory.  He
    // ThreadId is unique; The name is just so that the route is understood.
    let tid = format!("{:?}", std::thread::current().id());
    let tid_limpio: String = tid
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let nombre = std::thread::current().name().unwrap_or("hilo").to_string();
    let nombre_limpio: String = nombre
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    base.join(format!("t-{tid_limpio}-{nombre_limpio}"))
        .to_string_lossy()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_default_es_el_de_la_app_en_android_y_el_del_usuario_en_el_resto() {
        // Sin `MEGADAEMON_STATE_DIR`, EN PRODUCCIÓN el valor es el del móvil.
        // MEASURED 2026-11-25: not in the TESTS (the mobile route is not
        // writeable in the IC and the tests would step on each other) ⇒ the state
        // of a test is its time per thread.
        // MEASURED 2026-11-28 (CI run 46106444833): the default was the path
        // Android for ALL hosts; in Linux (CI) it does not exist ⇒ the
        // arneses de integración fallaban con "Permission denied".
        if cfg!(target_os = "android") {
            assert_eq!(state_dir_real(), STATE_DIR);
        } else {
            let s = state_dir_real();
            assert!(
                s.ends_with(STATE_DIR_ESCRITORIO),
                "fuera del móvil el estado es del usuario: {s}"
            );
            assert!(!s.starts_with("/data/user/0/"), "{s}");
        }
        // And the state of a test is temporary, writable and unique per thread.
        let s = state_dir();
        assert!(
            s.starts_with(std::env::temp_dir().to_str().unwrap_or("/tmp")),
            "{s}"
        );
        assert!(s.contains("megadaemon-test-"), "{s}");
    }

    /// MEASURED (CI run 46106444833): the env var commands any default,
    /// also outside the mobile.  The resolution PURE FUNCTION is tested
    /// (the environment is not touched: in the tests it is global to the process).
    #[test]
    fn la_env_var_manda_sobre_el_default_del_host() {
        assert_eq!(resolver(Some("/tmp/x")), "/tmp/x");
        assert_eq!(resolver(Some("  /tmp/y  ")), "/tmp/y");
        // Blank ⇒ the host default.
        assert_eq!(resolver(Some("   ")), resolver(None));
        assert_eq!(resolver(None), default_del_host());
    }

    /// MEASURED (red CI, 3rd time): two threads with the SAME name shared
    /// the state ⇒ the test read what the other person had written.  With the
    /// ThreadId la clave es única.
    #[test]
    fn el_estado_es_distinto_por_hilo() {
        let a = state_dir();
        let b = std::thread::spawn(|| state_dir()).join().expect("hilo");
        assert_ne!(a, b, "dos hilos no pueden compartir el estado");
    }
}
