//! The SHELL of the local engine: which PATH it runs with (pure, with no
//! dependencies).
//!
//! MEASURED (2026-12-04, the phone SM-G998B): the engine (llama-server +
//! the ReAct loop of SEERE) runs the commands that the model asks for in a
//! shell whose PATH was /system/bin:/system/xbin.  The app has its own
//! tools in /data/data/com.agy/files/usr/bin (git 2.56.0, curl), but the
//! shell could not see them:
//!
//!     $ sh -c 'git status'
//!     sh: git: inaccessible or not found        (rc=127)
//!
//! The engine turned that error into the ANSWER of the model
//! (ERR_RC127:/system/bin/sh: git: inaccessible or not found [SRC:1]).
//! Two fixes, one in each place:
//!
//! 1. the shell runs with the PATH of the app (this module);
//! 2. the engine does not deliver the error of a tool as an answer
//!    (local_degradacion).

/// The folders where the app keeps its own tools.
///
/// MEASURED (2026-12-04, the phone): /data/data/com.agy/files/usr/bin
/// holds git (2.56.0) and curl; /data/user/0/com.agy/files/usr/bin is
/// the same folder through the path of the user; the runtime/bin folder
/// holds the bridges (llama-server, llama-bench).
pub const CARPETAS_DEL_APP: &[&str] = &[
    "/data/data/com.agy/files/usr/bin",
    "/data/user/0/com.agy/files/usr/bin",
    "/data/data/com.agy/files/runtime/bin",
];

/// The folders of the system (always the last ones).
pub const CARPETAS_DEL_SISTEMA: &[&str] = &["/system/bin", "/system/xbin"];

/// The PATH of the shell of the engine (pure, testable).
///
/// The folders of the app come FIRST: they have the tools that the model
/// asks for; the folders of the system are the fallback.
pub fn path_del_motor() -> String {
    let mut partes: Vec<String> = Vec::new();
    for d in CARPETAS_DEL_APP.iter().chain(CARPETAS_DEL_SISTEMA.iter()) {
        if !partes.iter().any(|p| p == d) {
            partes.push((*d).to_string());
        }
    }
    partes.join(":")
}

/// The command with the PATH of the engine in front.
///
/// `su -c` RESETS the environment (the PATH of root), so the PATH of the
/// engine has to travel INSIDE the command.  It is an export and not a
/// prefix so that a compound command (a; b) keeps working.
pub fn comando_con_path(cmd: &str, path: &str) -> String {
    format!("export PATH={}; {}", path, cmd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_path_del_motor_tiene_las_carpetas_de_la_app() {
        let p = path_del_motor();
        assert!(
            p.starts_with("/data/data/com.agy/files/usr/bin:"),
            "the tools of the app come first: {}",
            p
        );
        assert!(p.ends_with("/system/bin:/system/xbin"), "{}", p);
    }

    #[test]
    fn el_path_no_repite_ninguna_carpeta() {
        let p = path_del_motor();
        let carpetas: Vec<&str> = p.split(':').collect();
        let total = carpetas.len();
        let mut unicas: Vec<&str> = Vec::new();
        for c in &carpetas {
            if !unicas.contains(c) {
                unicas.push(c);
            }
        }
        assert_eq!(unicas.len(), total, "{}", p);
    }

    #[test]
    fn el_comando_lleva_el_path_dentro() {
        let c = comando_con_path("git status", "/a:/b");
        assert!(c.starts_with("export PATH=/a:/b; "), "{}", c);
        assert!(c.ends_with("git status"), "{}", c);
    }

    #[test]
    fn el_comando_compuesto_sobrevive() {
        let c = comando_con_path("id; free -m", "/a:/b");
        assert!(c.ends_with("id; free -m"), "{}", c);
    }
}
