//! Instance state directory: **single source of truth**.
//!
//! WHY?
//! ----
//! `cockpit_server::state_dir()` is the path used by the daemon, the provider
//! vault (`providers.rs`), the Drive client (`google_auth.rs`), and the
//! backup engine. Being inside `cockpit_server` (a 107 KB module
//! that drags in half a crate), any binary that wants to use the vault
//! has to compile the entire daemon.
//!
//! MEASURED 2026-11-22: the ARM64 `md-backup` binary asked rustc for ~2.2 GB and
//! the OOM killer killed it (6 SIGKILLs) in a 3 GB container ⇒ the module
//! is extracted here and `cockpit_server::state_dir()` **delegates** to it ⇒ a single
//! definition, two users.

/// Default state directory (that of the app on mobile).
pub const STATE_DIR: &str = "/data/user/0/com.agy/files/megadaemon/state";

/// Default state directory OFF mobile (desktop and CI).
///
/// MEASURED 2026-11-28 (CI run 46106444833): the default was the **ANDROID** app path
/// for all hosts. In CI (Linux) that path does not exist and is not
/// writable, and the **integration harnesses** (`rust-core/tests/`) link
/// the library **without** `cfg(test)` ⇒ `state_dir()` returned
/// `/data/user/0/com.agy/...` ⇒ "Permission denied (os error 13)" when saving
/// quota state. Outside mobile, state goes to the user's home directory.
pub const STATE_DIR_ESCRITORIO: &str = ".local/share/megadaemon/state";

/// Instance state directory.
///
/// * `MEGADAEMON_STATE_DIR` if set (and not empty);
/// * otherwise, [`STATE_DIR`].
pub fn state_dir() -> String {
    // MEASURED 2026-11-25 (red CI, 3rd time): in TESTS the state is the
    // per-thread temp directory (below). Previously, `devlog::ruta()` used this
    // function ⇒ wrote to the mobile path (`/data/user/0/...`), which in
    // CI is not writable ⇒ `append()` failed silently and the test
    // read 0 entries. Locally it passed (root) and in CI it failed.
    // MEASURED (2026-12-06, CI): with a `return` inside the `cfg(test)`
    // block, the `state_dir_real()` below was UNREACHABLE code in test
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

/// The REAL state (production): the env var if it is set, otherwise the host default.
///
/// MEASURED 2026-11-28 (CI run 46106444833): on Android (mobile) the state
/// is the app's; on any other host (desktop, CI) it is the user's,
/// because the app path **does not exist** there.
fn state_dir_real() -> String {
    resolver(std::env::var("MEGADAEMON_STATE_DIR").ok().as_deref())
}

/// State resolution: **pure** (does not read the environment inside), so it
/// can be tested without touching global variables (which in tests are
/// process-wide and tests run in parallel).
///
/// MEASURED 2026-11-28: env var takes precedence; if it is missing (or blank), the
/// default depends on the host.
pub fn resolver(env: Option<&str>) -> String {
    if let Some(d) = env {
        let d = d.trim();
        if !d.is_empty() {
            return d.to_string();
        }
    }
    default_del_host()
}

/// The host's default: the app's on Android, the user's on all other hosts.
fn default_del_host() -> String {
    if cfg!(target_os = "android") {
        return STATE_DIR.to_string();
    }
    // MEASURED 2026-11-28: without `$HOME` there is nowhere to write ⇒ fall back to the
    // app path (which at least is what the rest of the code expects).
    match std::env::var("HOME") {
        Ok(h) if !h.trim().is_empty() => {
            let h = h.trim_end_matches('/');
            format!("{h}/{STATE_DIR_ESCRITORIO}")
        }
        _ => STATE_DIR.to_string(),
    }
}

/// TESTS state: one directory **per test thread**.
///
/// MEASURED 2026-11-25 (red CI, run 0d74b89): Rust tests run in
/// parallel within the same process and ALL share the same
/// `state_dir` ⇒ they step on each other. Measured failure: `devlog` read the entry that
/// another test had written (`left: String("masa")`, `right: "prueba"`) and
/// `task_scheduler` saw the task claimed by another test.
///
/// Here the directory is derived from the **thread name**, which in Rust is the
/// test name ⇒ each test has its own state (files, queue,
/// log) and tests that set `MEGADAEMON_STATE_DIR` still take precedence
/// (that variable has priority).
#[cfg(test)]
pub fn state_dir_de_test() -> String {
    // MEASURED 2026-11-25 (red CI, twice): the env var
    // `MEGADAEMON_STATE_DIR` is PROCESS-GLOBAL and tests run in
    // PARALLEL => the test setting it stole it from the test next to it
    // (`devlog` read 0 entries, `task_scheduler` saw the task
    // claimed). Here the env var is NOT checked: each test's state is
    // its temp dir, derived from the thread.
    //
    // MEASURED 2026-11-25 (red CI): the DEFAULT state dir is the mobile
    // path (`/data/user/0/com.agy/files/megadaemon/state`), which in CI is not
    // writable => "Permission denied (os error 13)". Tests live
    // in a temp dir, per thread.
    let base = std::env::temp_dir().join(format!("megadaemon-test-{}", std::process::id()));
    // The key is the **ThreadId**, not the name: MEASURED (red CI, 3rd time)
    // devlog kept failing intermittently because two threads with the
    // SAME name (or no name) shared the same directory. The
    // ThreadId is unique; the name is only so the path is readable.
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
        // Without `MEGADAEMON_STATE_DIR`, IN PRODUCTION the value is the mobile one.
        // MEASURED 2026-11-25: not in TESTS (the mobile path is not
        // writable in CI and tests would step on each other) ⇒ the state
        // of a test is its temp dir per thread.
        // MEASURED 2026-11-28 (CI run 46106444833): the default was the Android
        // path for ALL hosts; on Linux (CI) it does not exist ⇒ the
        // integration harnesses failed with "Permission denied".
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

    /// MEASURED (CI run 46106444833): the env var overrides any default,
    /// also outside mobile. The PURE resolution function is tested
    /// (the environment is not touched: in tests it is process-global).
    #[test]
    fn la_env_var_manda_sobre_el_default_del_host() {
        assert_eq!(resolver(Some("/tmp/x")), "/tmp/x");
        assert_eq!(resolver(Some("  /tmp/y  ")), "/tmp/y");
        // Blank ⇒ the host default.
        assert_eq!(resolver(Some("   ")), resolver(None));
        assert_eq!(resolver(None), default_del_host());
    }

    /// MEASURED (red CI, 3rd time): two threads with the SAME name shared
    /// state ⇒ the test read what the other thread had written. With
    /// ThreadId the key is unique.
    #[test]
    fn el_estado_es_distinto_por_hilo() {
        let a = state_dir();
        let b = std::thread::spawn(|| state_dir()).join().expect("hilo");
        assert_ne!(a, b, "dos hilos no pueden compartir el estado");
    }
}
