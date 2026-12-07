//! `sys` — la **FRONTERA de `unsafe`** del runtime nativo del móvil.
//!
//! THE RULE (chief directive, 2026-11-30)
//! -----------------------------------------
//! * **Todo** el `unsafe` del frente vive **aquí** y **nada más**.
//! * La API de este módulo es **100 % segura** por encima: los demás
//!   módulos llaman a funciones normales y no saben que hay `libc`
//!   debajo.
//! * El `unsafe` es **mínimo**: tres llamadas al sistema, nada más.
//! * Cada función que lo necesita lleva su bloque `unsafe { }` explícito
//!   y su sección `# Safety` con las invariantes al lado.
//!
//! LAS TRES LLAMADAS
//! -----------------
//! 1. [`localtime_r`] — el desfase de la zona horaria local (para que el
//! log exits in local time, like the shell time).
//!    **Alternativa eliminada**: leer `/etc/localtime` a mano (binario
//!    dependent del tzdata) o lanzar `date` (un fork por línea de log).
//! 2. [`setsid`] — el hijo desacoplado (el daemon y el `cloudflared` NO
//! They must die with the supervisor).
//!    **Alternativa eliminada**: `setsid nohup sh -c …` (dos procesos
//! extra and a command line with the command inside ⇒ the secret
//!    acabaría en `/proc/*/cmdline`).
//! 3. [`killpg`] — matar al **grupo** de procesos del comando del ciclo
//!    (el `timeout` de toybox mata al proceso, no a sus nietos).
//!    **Alternativa eliminada**: `timeout -k 10 …` (otro binario) o matar
//! only the son (he left orphaned grandchildren ⇒ the backlog overlapped).

// Este módulo es la ÚNICA excepción al `#![deny(unsafe_code)]` del padre:
// es, precisamente, la frontera.
#![allow(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![allow(clippy::missing_safety_doc)]

/// The local time zone offset (seconds) for a UNIX instant.
///
/// MEASURED (2026-11-30): the shell log came out in **local time**
/// (`date '+%Y-%m-%d %H:%M:%S'`) ⇒ hay que conservarlo: el diagnóstico
/// lo compara con el `dmesg` y con las capturas del usuario.
///
/// Devuelve `0` si el sistema no puede dar la hora local (⇒ se usa UTC).
pub fn offset_local(epoch: i64) -> i64 {
    // SAFETY: `localtime_r` escribe en `tm` (un `libc::tm` válido, de
    // tamaño suficiente) y devuelve un puntero a ese mismo buffer o `NULL`
    // si no puede convertir.  `epoch` cabe en un `time_t` de 64 bits
    // (Android y Linux x86_64/ARM64 lo tienen de 64 bits) y el buffer `tm`
    // live the entire call.
    unsafe {
        let t: libc::time_t = epoch as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&t, &mut tm).is_null() {
            return 0;
        }
        tm.tm_gmtoff as i64
    }
}

/// Prepare a command for your child to be their **own session leader**.
///
/// The child remains in its own process group and is **not** a child of the
/// supervisor ⇒ when the supervisor dies, the daemon and tunnel continue
/// vivos (MEASURED 2026-11-23: el `setsid nohup` del shell hacía esto).
///
/// Es seguro: `setsid` sólo cambia la sesión y el grupo del proceso que
/// calls; It does not touch memory nor can it fail fatally.
pub fn desensillar(cmd: &mut std::process::Command) {
    use std::os::unix::process::CommandExt;
    // SAFETY: `pre_exec` corre en el hijo, entre `fork` y `exec`.  La
    // función que se le pasa sólo llama a `setsid`, que es
    // `async-signal-safe` (no asigna memoria, no toma bloqueos) ⇒ es
    // válida en ese punto.  Si devolviera un error, `Command::spawn`
    // aborta el hijo con un error claro (no se ejecuta el `exec`).
    unsafe {
        cmd.pre_exec(|| {
            setsid();
            Ok(())
        });
    }
}

/// `setsid`: el proceso que llama pasa a ser líder de una sesión nueva.
///
/// # Safety
///
/// Should be called on a process that is **not** already the leader of a group of
/// procesos (si lo fuera, `setsid` devuelve `-1` y no hace nada).  Es
/// `async-signal-safe`.
unsafe fn setsid() {
    // SAFETY: The caller guarantees the context (see the documentation for
    // `desensillar`); `setsid` no recibe punteros ni toca memoria.
    let _ = unsafe { libc::setsid() };
}

/// Envía una señal a un proceso (o a un **grupo** si `pgid` es negativo).
///
/// Devuelve `true` si la señal se entregó (o si el proceso existe pero no
/// can be pointed out: it cannot be distinguished, and neither can the shell
/// distinguía).
pub fn kill_grupo(pgid: i32, sig: i32) -> bool {
    if pgid <= 0 {
        return false;
    }
    // SAFETY: `kill` con un PID negativo manda la señal al grupo de
    // procesos `-pgid`.  No hay punteros ni memoria implicada.
    unsafe { libc::kill(-pgid, sig) == 0 }
}

/// The free disk (kB) of a path.
///
/// El shell lo hacía con `df -k /storage/emulated/0 | awk 'NR==2 {print $4}'`
/// ⇒ **two forks** per supervisor turn.  Here is a call to
/// sistema (cero forks).
pub fn disco_libre_kb(ruta: &str) -> Option<i64> {
    let c = std::ffi::CString::new(ruta).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c` es un `CString` válido (con su NUL final) y vivo durante
    // la llamada; `st` es un `libc::statvfs` correctamente alineado y de
    // tamaño suficiente, y `statvfs` lo rellena por completo si devuelve 0.
    let rc = unsafe { libc::statvfs(c.as_ptr(), &mut st) };
    if rc != 0 {
        return None;
    }
    Some(st.f_bavail as i64 * st.f_frsize as i64 / 1024)
}

// ---------------------------------------------------------------------------
// TESTS
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_desfase_local_es_un_numero() {
        let o = offset_local(1_793_685_728);
        // The offset must be within the range of the real zones
        // (-12 h … +14 h).
        assert!(
            (-43_200..=50_400).contains(&o),
            "desfase local fuera de rango: {o}"
        );
    }

    #[test]
    fn kill_grupo_ignora_los_pgids_invalidos() {
        assert!(!kill_grupo(0, crate::procs::SIGKILL));
        assert!(!kill_grupo(-3, crate::procs::SIGKILL));
    }
}
