//! `procs` — la unidad **nativa** de gestión de procesos de MegaDaemon.
//!
//! WHY THIS MODULE EXISTS
//! ---------------------------
//! The mobile stack had **four** copies of the same shell block
//! (`>>> BLOQUE PID-FILES`), una por script: `99-megadaemon.sh`,
//! `97-megadaemon-keeper.sh`, `98-cloudflared.sh` y `tunnel-watchdog.sh`.
//! Cada copia traía:
//!
//! * `pid_proc_info` — identidad del proceso SIN cmdline (starttime + estado);
//! * `pid_escribe` / `pid_estado` — ficheros de PID;
//! * `lock_estado` / `lock_toma` / `lock_suelta` — cerrojos de exclusión;
//! * `proc_pids_scan` / `proc_pids` — barrido de `/proc`.
//!
//! MEASURED (2026-11-30, mobile): **that sweep was the cause of the drowning**. The
//! versión antigua forkeaba **un `tr` por PID** (849 forks por barrido, 4
//! scripts, cada 60 s) y dejó el móvil con `load1 = 26`, dos `tr` colgados al
//! 97 % de CPU y **el daemon muerto**. La regla que queda escrita aquí:
//! **nunca forkear por PID al recorrer `/proc`**.
//!
//! QUÉ APORTA
//! ----------
//! * Un barrido = **una** lectura de `/proc` y **cero** procesos hijos.
//! * La lectura del `cmdline` está **acotada** a [`MAX_CMDLINE`] bytes, como
//!   el `head -c 4096` del shell (un `cmdline` gigante no se lee entero).
//! * The lock retains **the SAME file format** as the shell
//!   (`"<pid> <starttime>"`, creación atómica) ⇒ el runtime nativo y el
//! legacy are respected **mutually** during the transition.
//! * Matar exige **firma verificada**: [`matar_con`] / [`matar_firmados`].
//!   Nunca se toca un proceso ajeno (el patrón de `matar_tr_colgados`).
//!
//! Es la **fuente única**: `self_repair::SistemaReal::procesos()` delega
//! aquí, y el runtime nativo (`megadaemon-movil`) lo usará en vez de repetir
//! la lógica en shell.

use crate::self_repair::Proceso;
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::path::Path;

/// Tope de bytes leídos de un `cmdline`.
///
/// MEASURED (2026-11-30): el shell usa `head -c 4096`; el mismo tope aquí
/// evita leer un `cmdline` desmedido.
pub const MAX_CMDLINE: usize = 4096;

/// `SIGKILL`. El shell mata con `kill -9` (`matar_pid` del one-liner).
pub const SIGKILL: i32 = 9;
/// `SIGTERM`.
pub const SIGTERM: i32 = 15;

// ---------------------------------------------------------------------------
// LECTURA DE /proc
// ---------------------------------------------------------------------------

/// Lee un fichero **acotado** a `tope` bytes.
///
/// Devuelve `None` si no se puede abrir. Si el fichero es más largo, se
/// devuelve **el principio** (no un error): es lo que hace `head -c`.
fn leer_acotado(ruta: &Path, tope: usize) -> Option<Vec<u8>> {
    let mut f = File::open(ruta).ok()?;
    let mut buf: Vec<u8> = Vec::new();
    let mut trozo = [0u8; 1024];
    loop {
        if buf.len() >= tope {
            break;
        }
        let n = match f.read(&mut trozo) {
            Ok(n) => n,
            Err(_) => break,
        };
        if n == 0 {
            break;
        }
        let quedan = tope - buf.len();
        let tomar = n.min(quedan);
        buf.extend_from_slice(&trozo[..tomar]);
        if tomar < n {
            break;
        }
    }
    Some(buf)
}

/// El `starttime` (campo 22 de `/proc/<pid>/stat`) y el estado (campo 3).
///
/// MEASURED (2026-11-30): el `comm` de un proceso puede llevar paréntesis
/// dentro, así que hay que quitar **hasta el ÚLTIMO** `") "`, igual que
/// hacía el shell con `${_pi_s##*) }`.
pub fn info_proceso(pid: i32) -> Option<(u64, char)> {
    let texto = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (_, resto) = texto.rsplit_once(") ")?;
    let campos: Vec<&str> = resto.split_whitespace().collect();
    // After removing "pid (comm) " the first field is the STATUS (field 3 of the
    // stat) ⇒ el starttime (campo 22) es el índice 19.
    if campos.len() < 20 {
        return None;
    }
    let starttime = campos[19].parse::<u64>().ok()?;
    let estado = campos[0].chars().next()?;
    Some((starttime, estado))
}

/// El `argv` de un proceso (NUL-separado), con la lectura acotada.
///
/// `None` si no se puede leer (p. ej. por SELinux): eso **NO** significa que
/// el proceso esté muerto.
pub fn cmdline(pid: i32) -> Option<Vec<String>> {
    let bytes = leer_acotado(Path::new(&format!("/proc/{pid}/cmdline")), MAX_CMDLINE)?;
    Some(
        bytes
            .split(|c| *c == 0)
            .filter(|s| !s.is_empty())
            .map(|s| String::from_utf8_lossy(s).to_string())
            .collect(),
    )
}

/// ¿Existe el proceso? (el directorio `/proc/<pid>`).
pub fn existe(pid: i32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

/// Envía una señal a un PID. `sig = 0` sólo pregunta si existe.
pub fn senal(pid: i32, sig: i32) -> bool {
    if pid <= 0 {
        return false;
    }
    // La señal la manda la frontera de sistema (`sys`): es el único módulo
    // del crate que toca `unsafe`.
    crate::sys::enviar_senal(pid, sig)
}

/// Is the process alive?
///
/// MEASURED (2026-11-28): with SELinux it may not be possible to signal even if it exists
/// ⇒ se combina la existencia de `/proc/<pid>` con la señal 0.
pub fn vivo(pid: i32) -> bool {
    existe(pid) && senal(pid, 0)
}

// ---------------------------------------------------------------------------
// EL BARRIDO (CERO FORKS)
// ---------------------------------------------------------------------------

/// **Un** barrido de `/proc`: todos los procesos, con su `argv`.
///
/// Cero procesos hijos: se lee `/proc` directamente. Los `cmdline` que no se
/// pueden leer se devuelven como [`Proceso::ilegible`], que **no** significa
/// "muerto".
pub fn procesos() -> Vec<Proceso> {
    let mut salida: Vec<Proceso> = Vec::new();
    let Ok(entradas) = std::fs::read_dir("/proc") else {
        return salida;
    };
    for entrada in entradas.flatten() {
        let nombre = entrada.file_name().to_string_lossy().to_string();
        if !nombre.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Ok(pid) = nombre.parse::<i32>() else {
            continue;
        };
        match cmdline(pid) {
            Some(argv) => salida.push(Proceso {
                pid,
                argv,
                legible: true,
            }),
            None => salida.push(Proceso::ilegible(pid)),
        }
    }
    salida
}

/// Los procesos cuyo `argv` contiene `patron` (subcadena, en cualquier
/// elemento).
///
/// Es el equivalente nativo del `grep -lsaF` del shell, **sin** forkear un
/// `grep` por barrido.
pub fn escanear(patron: &str) -> Vec<Proceso> {
    escanear_con(|p| p.argv.iter().any(|a| a.contains(patron)))
}

/// The processes that satisfy a predicate.
///
/// Allows you to reuse classifiers that already exist, for example
/// `stack::es_supervisor_canonico(&p.argv)`.
pub fn escanear_con<F: Fn(&Proceso) -> bool>(f: F) -> Vec<Proceso> {
    procesos().into_iter().filter(|p| f(p)).collect()
}

// ---------------------------------------------------------------------------
// FICHEROS DE PID
// ---------------------------------------------------------------------------

/// Status of a PID file.
///
/// Los mismos cuatro casos que el shell (`pid_estado`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoPid {
    /// El PID existe y es **nuestro** (mismo `starttime`).
    Vivo,
    /// The PID no longer exists (or is a zombie, or has been recycled).
    Muerto,
    /// The file exists but cannot be interpreted.
    Inconcluyente,
    /// There is no file.
    SinRegistro,
}

/// Escribe el fichero de PID **de forma atómica** (a `.tmp` y `rename`).
///
/// El contenido es `"<pid> <starttime>"`: el mismo formato que el shell, con
/// el `starttime` para poder distinguir un PID reciclado de nuestro proceso.
pub fn pid_escribe(ruta: &Path, pid: i32) -> Result<(), String> {
    if pid <= 0 {
        return Err(format!("pid invalido: {pid}"));
    }
    let (starttime, _) = info_proceso(pid).unwrap_or((0, '?'));
    let contenido = format!("{pid} {starttime}\n");
    crate::util_fs::write_atomic(ruta, contenido.as_bytes(), 0o644)
}

/// Lee `(pid, starttime)` de un fichero de PID.
pub fn pid_lee(ruta: &Path) -> Option<(i32, u64)> {
    let texto = std::fs::read_to_string(ruta).ok()?;
    let pid = texto.split_whitespace().next()?.parse::<i32>().ok()?;
    let starttime = texto
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    Some((pid, starttime))
}

/// The state of what the PID file points to.
///
/// Réplica exacta de `pid_estado` del shell, incluidas sus decisiones:
/// un zombi cuenta como muerto; un `starttime` ausente hace el veredicto
/// **inconcluyente** (no se afirma que esté muerto lo que no se sabe).
pub fn pid_estado(ruta: &Path) -> EstadoPid {
    if !ruta.exists() {
        return EstadoPid::SinRegistro;
    }
    let Ok(texto) = std::fs::read_to_string(ruta) else {
        return EstadoPid::Inconcluyente;
    };
    let mut partes = texto.split_whitespace();
    let Some(pid) = partes.next().and_then(|p| p.parse::<i32>().ok()) else {
        return EstadoPid::Inconcluyente;
    };
    let starttime = partes
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    if !senal(pid, 0) {
        // Si `/proc/<pid>` sigue ahí, el proceso existe pero no se puede
        // point(permissions): CANNOT be claimed to be dead.
        return if existe(pid) {
            EstadoPid::Inconcluyente
        } else {
            EstadoPid::Muerto
        };
    }
    let Some((ahora, estado)) = info_proceso(pid) else {
        return EstadoPid::Inconcluyente;
    };
    // A zombie no longer does anything: it counts as dead.
    if estado == 'Z' || estado == 'z' {
        return EstadoPid::Muerto;
    }
    if starttime == 0 {
        return EstadoPid::Inconcluyente;
    }
    if ahora == starttime {
        EstadoPid::Vivo
    } else {
        // The PID has been recycled: it is another process.
        EstadoPid::Muerto
    }
}

// ---------------------------------------------------------------------------
// CERROJOS DE EXCLUSIÓN
// ---------------------------------------------------------------------------

/// State of a lock (same three cases as the shell).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoCerrojo {
    /// It has a **live** process.
    Vivo,
    /// It is free (or the owner has died).
    Libre,
    /// **You can't tell** ⇒ don't touch it (golden rule of the shell).
    Desconocido,
}

/// Resultado de intentar tomar un cerrojo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toma {
    /// Tomado por nosotros.
    Tomado,
    /// Another living actor has it.
    Ocupado,
    /// You cannot know if someone has it ⇒ **it is not touched**.
    Desconocido,
}

/// Estado del cerrojo de `ruta`.
///
/// Réplica de `lock_estado` del shell. La regla de oro se conserva: si no se
/// can tell who has the lock, the verdict is **Unknown**, and a
/// cerrojo Desconocido **jamás** se roba.
pub fn lock_estado(ruta: &Path) -> EstadoCerrojo {
    if !ruta.exists() {
        return EstadoCerrojo::Libre;
    }
    let Ok(texto) = std::fs::read_to_string(ruta) else {
        return EstadoCerrojo::Desconocido;
    };
    let mut partes = texto.split_whitespace();
    let Some(pid) = partes.next().and_then(|p| p.parse::<i32>().ok()) else {
        return EstadoCerrojo::Desconocido;
    };
    let starttime = partes
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    if !senal(pid, 0) {
        // Si `/proc/<pid>` sigue ahí pero no se puede señalar: inconclusive.
        return if existe(pid) {
            EstadoCerrojo::Desconocido
        } else {
            EstadoCerrojo::Libre
        };
    }
    if starttime == 0 {
        return EstadoCerrojo::Desconocido;
    }
    match info_proceso(pid) {
        Some((ahora, _)) if ahora == starttime => EstadoCerrojo::Vivo,
        // The PID has been recycled: the latch is truly free.
        _ => EstadoCerrojo::Libre,
    }
}

/// Toma el cerrojo de `ruta`.
///
/// La creación es **atómica** (`O_CREAT|O_EXCL`, equivalente al `set -C` del
/// shell): two actors cannot take the same position.
///
/// Only a lock that is **free** or contains **junk** is stolen (a
/// file without valid PID). If the lock has a valid PID and cannot be
/// comprobar quién lo tiene, se devuelve [`Toma::Desconocido`] y **no se
/// toca**.
pub fn lock_toma(ruta: &Path) -> Toma {
    match lock_estado(ruta) {
        EstadoCerrojo::Vivo => return Toma::Ocupado,
        EstadoCerrojo::Desconocido => {
            // It is only stolen if the file is GARBAGE (does not have a valid PID).
            let Ok(texto) = std::fs::read_to_string(ruta) else {
                return Toma::Desconocido;
            };
            let pid_txt = texto.split_whitespace().next().unwrap_or("");
            if pid_txt.parse::<i32>().is_ok() {
                return Toma::Desconocido;
            }
            // basura => se puede robar.
        }
        EstadoCerrojo::Libre => {}
    }
    // El fichero viejo se borra ANTES (el `O_EXCL` no pisa).
    let _ = std::fs::remove_file(ruta);
    let (starttime, _) = info_proceso(std::process::id() as i32).unwrap_or((0, '?'));
    let contenido = format!("{} {starttime}\n", std::process::id());
    match OpenOptions::new().write(true).create_new(true).open(ruta) {
        Ok(mut f) => {
            use std::io::Write;
            if f.write_all(contenido.as_bytes()).is_err() {
                let _ = std::fs::remove_file(ruta);
                return Toma::Desconocido;
            }
            Toma::Tomado
        }
        // Another actor took it in between: decides his status.
        Err(_) => match lock_estado(ruta) {
            EstadoCerrojo::Vivo => Toma::Ocupado,
            _ => Toma::Desconocido,
        },
    }
}

/// Release the lock, **only if it's ours**.
pub fn lock_suelta(ruta: &Path) -> bool {
    let Ok(texto) = std::fs::read_to_string(ruta) else {
        return false;
    };
    let pid_txt = texto.split_whitespace().next().unwrap_or("");
    if pid_txt.parse::<i32>().ok() == Some(std::process::id() as i32) {
        let _ = std::fs::remove_file(ruta);
        true
    } else {
        false
    }
}

// ---------------------------------------------------------------------------
// KILL (ALWAYS WITH VERIFIED SIGNATURE)
// ---------------------------------------------------------------------------

/// Kills (SIGKILL) the processes that satisfy the predicate and returns their PIDs.
///
/// MEASURED (2026-11-30): el shell mata con `kill -9` (`matar_pid` del
/// one-liner); aquí se replica ese comportamiento.
pub fn matar_con<F: Fn(&Proceso) -> bool>(f: F) -> Vec<i32> {
    let mut muertos: Vec<i32> = Vec::new();
    for p in escanear_con(f) {
        if senal(p.pid, SIGKILL) {
            muertos.push(p.pid);
        }
    }
    muertos
}

/// Los procesos cuyo `argv` contiene **todos** los elementos de `firma`.
///
/// It is the declarative form of "locate only those in my family": for
/// ejemplo `seleccionados(&["tr", "\\0"])` encuentra los `tr \0 …` colgados y
/// **no** un `tr` normal (que no lleva `\0`).
///
/// **pure** selection: it doesn't kill anything. Killing is a separate and explicit step
/// ([`matar_firmados`]).
pub fn seleccionados(firma: &[&str]) -> Vec<Proceso> {
    escanear_con(|p| firma.iter().all(|f| p.argv.iter().any(|a| a == f)))
}

/// Mata (SIGKILL) los procesos cuyo `argv` contiene **todos** los elementos de
/// `firma` y devuelve sus PIDs.
///
/// MEASURED (2026-11-30): el shell mata con `kill -9` (`matar_pid` del
/// one-liner); aquí se replica ese comportamiento.
pub fn matar_firmados(firma: &[&str]) -> Vec<i32> {
    let mut muertos: Vec<i32> = Vec::new();
    for p in seleccionados(firma) {
        if senal(p.pid, SIGKILL) {
            muertos.push(p.pid);
        }
    }
    muertos
}

// ---------------------------------------------------------------------------
// TESTS
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temporal(nombre: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "md-procs-{}-{}-{}",
            std::process::id(),
            nombre,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    // --- EL BARRIDO -------------------------------------------------------

    #[test]
    fn el_barrido_encuentra_nuestro_propio_proceso() {
        let mio = std::process::id() as i32;
        let encontrado = procesos().into_iter().find(|p| p.pid == mio);
        assert!(encontrado.is_some(), "el barrido debe verse a sí mismo");
        let encontrado = encontrado.unwrap();
        assert!(encontrado.legible, "nuestro cmdline debe ser legible");
        assert!(
            !encontrado.argv.is_empty(),
            "el argv propio no puede estar vacío"
        );
        // The argv[0] must be the current executable.
        let exe = std::env::current_exe().expect("current_exe");
        let nombre = exe
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        assert!(
            encontrado.argv.iter().any(|a| a.contains(&nombre)),
            "el argv propio debe contener el nombre del ejecutable ({nombre}): {:?}",
            encontrado.argv
        );
    }

    #[test]
    fn el_barrido_no_devuelve_pids_basura() {
        for p in procesos() {
            assert!(p.pid > 0, "pid invalido: {}", p.pid);
        }
    }

    #[test]
    fn el_barrido_es_consistente_con_el_barrido_manual() {
        // `escanear_con` debe ser un FILTRO de `procesos()`, no otra lectura.
        let total = procesos().len();
        let filtrado = escanear_con(|_| true).len();
        assert_eq!(total, filtrado, "escanear_con debe filtrar el barrido");
    }

    #[test]
    fn escanear_no_encuentra_lo_que_no_existe() {
        let r = escanear("md-esto-no-existe-nunca-987654321");
        assert!(r.is_empty(), "no debe encontrar nada: {:?}", r.len());
    }

    #[test]
    fn el_barrido_no_lanza_procesos_hijos() {
        // GUARD: Sweep can NEVER fork. It was the bug that brought down the
        // móvil el 2026-11-30 (un `tr` por PID, 849 forks por barrido).
        // You only look at the CODE: the testing module does launch processes to
        // purpose, and should not trigger the guard.
        let src = include_str!("procs.rs");
        let codigo = src.split("#[cfg(test)]").next().unwrap_or(src);
        assert!(
            !codigo.contains("process::Command"),
            "procs.rs no debe lanzar procesos hijos"
        );
        assert!(!codigo.contains("fork("), "procs.rs no debe forkear");
    }

    // --- LA LECTURA ACOTADA ----------------------------------------------

    #[test]
    fn la_lectura_del_cmdline_esta_acotada() {
        let dir = temporal("acotada");
        let ruta = dir.join("grande");
        let grande = vec![b'x'; MAX_CMDLINE * 3];
        std::fs::write(&ruta, &grande).unwrap();
        let leido = leer_acotado(&ruta, MAX_CMDLINE).unwrap();
        assert_eq!(leido.len(), MAX_CMDLINE, "la lectura debe cortarse");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn la_lectura_acotada_devuelve_el_principio() {
        let dir = temporal("principio");
        let ruta = dir.join("mixto");
        std::fs::write(&ruta, b"abc").unwrap();
        assert_eq!(leeder(&ruta), b"abc".to_vec());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn leeder(ruta: &Path) -> Vec<u8> {
        leer_acotado(ruta, MAX_CMDLINE).unwrap_or_default()
    }

    // --- IDENTIDAD --------------------------------------------------------

    #[test]
    fn info_proceso_lee_el_starttime_y_el_estado() {
        let mio = std::process::id() as i32;
        let (starttime, estado) = info_proceso(mio).expect("debe leer su propio stat");
        assert!(starttime > 0, "starttime debe ser > 0: {starttime}");
        assert!(
            estado.is_ascii_alphabetic(),
            "estado debe ser una letra: {estado}"
        );
    }

    #[test]
    fn info_proceso_de_un_pid_inexistente_da_none() {
        assert!(info_proceso(999_999_999).is_none());
    }

    // --- FICHEROS DE PID --------------------------------------------------

    #[test]
    fn el_fichero_de_pid_se_escribe_y_se_lee() {
        let dir = temporal("pidfile");
        let ruta = dir.join("daemon.pid");
        let mio = std::process::id() as i32;
        pid_escribe(&ruta, mio).unwrap();
        let (pid, starttime) = pid_lee(&ruta).unwrap();
        assert_eq!(pid, mio);
        let (ahora, _) = info_proceso(mio).unwrap();
        assert_eq!(starttime, ahora, "el starttime debe ser el real");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_fichero_de_pid_presente_y_nuestro_dice_vivo() {
        let dir = temporal("pidvivo");
        let ruta = dir.join("vivo.pid");
        pid_escribe(&ruta, std::process::id() as i32).unwrap();
        assert_eq!(pid_estado(&ruta), EstadoPid::Vivo);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn un_pid_fallecido_dice_muerto() {
        let dir = temporal("pidmuerto");
        let ruta = dir.join("muerto.pid");
        // PID 999,999,999 does not exist: it is dead and can be asserted.
        std::fs::write(&ruta, "999999999 12345\n").unwrap();
        assert_eq!(pid_estado(&ruta), EstadoPid::Muerto);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn un_pid_reciclado_dice_muerto() {
        let dir = temporal("pidreciclado");
        let ruta = dir.join("reciclado.pid");
        // Our PID, but with a starttime that is not ours.
        let mio = std::process::id() as i32;
        std::fs::write(&ruta, format!("{mio} 1\n")).unwrap();
        assert_eq!(pid_estado(&ruta), EstadoPid::Muerto);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn un_fichero_de_pid_ilegible_dice_inconcluyente() {
        let dir = temporal("pidilegible");
        let ruta = dir.join("ilegible.pid");
        std::fs::write(&ruta, "no-es-un-pid\n").unwrap();
        assert_eq!(pid_estado(&ruta), EstadoPid::Inconcluyente);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sin_fichero_de_pid_dice_sin_registro() {
        let dir = temporal("pidsin");
        assert_eq!(pid_estado(&dir.join("nada.pid")), EstadoPid::SinRegistro);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // --- CERROJOS ---------------------------------------------------------

    #[test]
    fn el_cerrojo_se_toma_y_se_suelta() {
        let dir = temporal("cerrojo");
        let ruta = dir.join("lock");
        assert_eq!(lock_estado(&ruta), EstadoCerrojo::Libre);
        assert_eq!(lock_toma(&ruta), Toma::Tomado);
        assert_eq!(lock_estado(&ruta), EstadoCerrojo::Vivo);
        // A second actor CANNOT take it.
        assert_eq!(lock_toma(&ruta), Toma::Ocupado);
        assert!(lock_suelta(&ruta), "soltar el nuestro debe funcionar");
        assert_eq!(lock_estado(&ruta), EstadoCerrojo::Libre);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn soltar_un_cerrojo_ajeno_no_lo_toca() {
        let dir = temporal("cerrojoajeno");
        let ruta = dir.join("lock");
        // Un PID válido que no existe => cerrojo LIBRE, pero no es nuestro.
        std::fs::write(&ruta, "999999999 12345\n").unwrap();
        assert!(!lock_suelta(&ruta), "no se suelta el cerrojo de otro");
        assert!(ruta.exists(), "el fichero debe seguir ahí");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn un_cerrojo_con_pid_valido_que_no_se_puede_comprobar_no_se_roba() {
        let dir = temporal("cerrojodesconocido");
        let ruta = dir.join("lock");
        // Our own PID (exists and can be pointed) but with starttime 0
        // => no se puede confirmar quién lo tiene => Desconocido.
        let mio = std::process::id() as i32;
        let contenido = format!("{mio} 0\n");
        std::fs::write(&ruta, &contenido).unwrap();
        assert_eq!(lock_estado(&ruta), EstadoCerrojo::Desconocido);
        assert_eq!(lock_toma(&ruta), Toma::Desconocido);
        // And the file must remain intact.
        assert_eq!(
            std::fs::read_to_string(&ruta).unwrap(),
            contenido,
            "un cerrojo desconocido NO se toca"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn un_cerrojo_de_un_titular_muerto_esta_libre() {
        // The shell returns "free" if the holder no longer exists: is the case
        // normal after a mobile restart (the lock remained on disk).
        let dir = temporal("cerrojomuerto");
        let ruta = dir.join("lock");
        std::fs::write(&ruta, "999999999 12345\n").unwrap();
        assert_eq!(lock_estado(&ruta), EstadoCerrojo::Libre);
        assert_eq!(
            lock_toma(&ruta),
            Toma::Tomado,
            "un cerrojo muerto se puede tomar"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn un_cerrojo_con_basura_se_puede_robar() {
        let dir = temporal("cerroj Basura");
        let ruta = dir.join("lock");
        std::fs::write(&ruta, "basura\n").unwrap();
        assert_eq!(lock_estado(&ruta), EstadoCerrojo::Desconocido);
        assert_eq!(lock_toma(&ruta), Toma::Tomado, "la basura se puede robar");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_cerrojo_usa_el_mismo_formato_que_el_shell() {
        let dir = temporal("formato");
        let ruta = dir.join("lock");
        lock_toma(&ruta);
        let texto = std::fs::read_to_string(&ruta).unwrap();
        let mut partes = texto.split_whitespace();
        let pid: i32 = partes.next().unwrap().parse().unwrap();
        let starttime: u64 = partes.next().unwrap().parse().unwrap();
        assert_eq!(pid, std::process::id() as i32);
        assert_eq!(starttime, info_proceso(pid).unwrap().0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // --- MATAR CON FIRMA --------------------------------------------------

    #[test]
    fn la_firma_selecciona_solo_a_sus_propios() {
        // Un `sleep` con una duración inconfundible: su argv es
        // ["sleep", "987654"], and there is no other like it on the machine.
        let mut hijo = std::process::Command::new("sleep")
            .arg("987654")
            .spawn()
            .expect("debe poder lanzar sleep");
        // Da tiempo a que aparezca en /proc.
        std::thread::sleep(std::time::Duration::from_millis(300));

        // The exact signature finds him, and only him.
        let mios = seleccionados(&["sleep", "987654"]);
        assert_eq!(mios.len(), 1, "la firma debe ser única: {mios:?}");
        assert_eq!(mios[0].pid, hijo.id() as i32);

        // A signature that does not exist does NOT find anything (and does not touch anyone).
        assert!(seleccionados(&["md-marca-que-no-existe"]).is_empty());

        // Y matar con esa firma SÍ lo mata.
        let muertos = matar_firmados(&["sleep", "987654"]);
        assert_eq!(muertos, vec![hijo.id() as i32]);
        let _ = hijo.wait();
    }
}
