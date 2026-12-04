//! `sys` — la **FRONTERA de `unsafe`** del runtime nativo del móvil.
//!
//! LA REGLA (directiva del jefe, 2026-11-30)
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
//!    log salga en hora local, como el del shell).
//!    **Alternativa eliminada**: leer `/etc/localtime` a mano (binario
//!    dependent del tzdata) o lanzar `date` (un fork por línea de log).
//! 2. [`setsid`] — el hijo desacoplado (el daemon y el `cloudflared` NO
//!    deben morir con el supervisor).
//!    **Alternativa eliminada**: `setsid nohup sh -c …` (dos procesos
//!    extra y una línea de comandos con el comando dentro ⇒ el secreto
//!    acabaría en `/proc/*/cmdline`).
//! 3. [`killpg`] — matar al **grupo** de procesos del comando del ciclo
//!    (el `timeout` de toybox mata al proceso, no a sus nietos).
//!    **Alternativa eliminada**: `timeout -k 10 …` (otro binario) o matar
//!    sólo al hijo (dejaba nietos huérfanos ⇒ el backlog se solapaba).

// Este módulo es la ÚNICA excepción al `#![deny(unsafe_code)]` del padre:
// es, precisamente, la frontera.
#![allow(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![allow(clippy::missing_safety_doc)]

/// El desfase de la zona horaria local (segundos) para un instante UNIX.
///
/// MEASURED (2026-11-30): el log del shell salía en **hora local**
/// (`date '+%Y-%m-%d %H:%M:%S'`) ⇒ hay que conservarlo: el diagnóstico
/// lo compara con el `dmesg` y con las capturas del usuario.
///
/// Devuelve `0` si el sistema no puede dar la hora local (⇒ se usa UTC).
pub fn offset_local(epoch: i64) -> i64 {
    // SAFETY: `localtime_r` escribe en `tm` (un `libc::tm` válido, de
    // tamaño suficiente) y devuelve un puntero a ese mismo buffer o `NULL`
    // si no puede convertir.  `epoch` cabe en un `time_t` de 64 bits
    // (Android y Linux x86_64/ARM64 lo tienen de 64 bits) y el buffer `tm`
    // vive toda la llamada.
    unsafe {
        let t: libc::time_t = epoch as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&t, &mut tm).is_null() {
            return 0;
        }
        tm.tm_gmtoff as i64
    }
}

/// Prepara un comando para que su hijo sea su **propio líder de sesión**.
///
/// El hijo queda en su propio grupo de procesos y **no** es hijo del
/// supervisor ⇒ cuando el supervisor muere, el daemon y el túnel siguen
/// vivos (MEASURED 2026-11-23: el `setsid nohup` del shell hacía esto).
///
/// Es seguro: `setsid` sólo cambia la sesión y el grupo del proceso que
/// llama; no toca la memoria ni puede fallar de forma fatal.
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
/// Debe llamarse en un proceso que **no** sea ya líder de un grupo de
/// procesos (si lo fuera, `setsid` devuelve `-1` y no hace nada).  Es
/// `async-signal-safe`.
unsafe fn setsid() {
    // SAFETY: el llamante garantiza el contexto (ver la documentación de
    // `desensillar`); `setsid` no recibe punteros ni toca memoria.
    let _ = unsafe { libc::setsid() };
}

/// Envía una señal a un proceso (o a un **grupo** si `pgid` es negativo).
///
/// Devuelve `true` si la señal se entregó (o si el proceso existe pero no
/// se puede señalar: no se puede distinguir, y el shell tampoco lo
/// distinguía).
pub fn kill_grupo(pgid: i32, sig: i32) -> bool {
    if pgid <= 0 {
        return false;
    }
    // SAFETY: `kill` con un PID negativo manda la señal al grupo de
    // procesos `-pgid`.  No hay punteros ni memoria implicada.
    unsafe { libc::kill(-pgid, sig) == 0 }
}

/// El disco libre (kB) de una ruta.
///
/// El shell lo hacía con `df -k /storage/emulated/0 | awk 'NR==2 {print $4}'`
/// ⇒ **dos forks** por vuelta del supervisor.  Aquí es una llamada al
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
        // El desfase tiene que estar en el rango de los husos reales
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
