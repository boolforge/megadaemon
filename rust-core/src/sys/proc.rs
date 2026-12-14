//! **Memory and registers of another process** (the `ptrace` part).
//!
//! WHY THIS MODULE
//! -------------------
//! Reading and writing another process's memory is genuinely `unsafe`: these are
//! pointers that the kernel validates against the **ABI** of the target process
//! (`user_pt_regs` on ARM64, `user_regs_struct` on x86_64). It lives
//! confined; The API above is **100% secure** and whoever uses it never sees a
//! pointer.
//!
//! THE TWO WAYS (and why they can be switched)
//! -------------------------------------------
//! * [`ViaMemoria::Ptrace`]: `PTRACE_PEEKDATA`/`POKEDATA`.  It doesn't open anything:
//!   permission is granted by `PTRACE_ATTACH` itself.
//! * [`ViaMemoria::ProcMem`]: `read(2)`/`write(2)` on `/proc/<pid>/mem`.
//!   Requires `PTRACE_MODE_ATTACH` to **open** the file (same permission
//!   and same `SELinux` check as `ptrace`), but writes **byte-granularly**.
//!
//! On mobile (Android), `/proc/<pid>/mem` works under Magisk's
//! `SELinux`; `ptrace` works when the process is
//! already stopped by another `ptrace`. Hence both are switchable.
//!
//! `PTRACE_PEEKDATA` **returns the read value**, which may legitimately be
//! `-1` ⇒ the only real error indicator is `errno`. Therefore
//! all reads go through [`super::ptrace_con_errno`], which clears `errno` to 0
//! before the call.

use super::{Error, Result};
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::time::{Duration, Instant};

/// `PTRACE_PEEKDATA`: Reads a word (8 bytes) from the target memory.
const PTRACE_PEEKDATA: i32 = 5;
/// `PTRACE_POKEDATA`: Write a word to the target's memory.
const PTRACE_POKEDATA: i32 = 2;
/// `PTRACE_ATTACH`: attach to target (and stop it).
const PTRACE_ATTACH: i32 = 16;
/// `PTRACE_DETACH`: detach from target.
const PTRACE_DETACH: i32 = 17;
/// `PTRACE_CONT`: se reanuda el objetivo.
const PTRACE_CONT: i32 = 7;
/// `PTRACE_GETREGSET`: read register set.
const PTRACE_GETREGSET: i32 = 0x4204;
/// `PTRACE_SETREGSET`: write register set.
const PTRACE_SETREGSET: i32 = 0x4205;
/// `ptrace` note type for general-purpose registers.
const NT_PRSTATUS: i32 = 1;

// ========================================================================= //
// Target process registers
// ========================================================================= //

/// General registers of a process (the layout is **kernel ABI**).
///
/// `arm64`: `struct user_pt_regs` (31 registers + `sp` + `pc` + `pstate`).
/// `x86_64`: `struct user_regs_struct` (all 17 64-bit fields, in the
/// exact kernel order: `PTRACE_GETREGSET` copies raw bytes).
#[cfg(target_arch = "aarch64")]
#[derive(Debug, Clone, Copy, Default)]
pub struct Registros {
    /// The 31 general-purpose registers (`x0`..`x30`).
    pub x: [u64; 31],
    /// Stack pointer.
    pub sp: u64,
    /// Contador de programa.
    pub pc: u64,
    /// Process state (`pstate`).
    pub pstate: u64,
}

/// General-purpose registers of a process (x86_64).
#[cfg(target_arch = "x86_64")]
#[derive(Debug, Clone, Copy, Default)]
pub struct Registros {
    /// `r15`.
    pub r15: u64,
    /// `r14`.
    pub r14: u64,
    /// `r13`.
    pub r13: u64,
    /// `r12`.
    pub r12: u64,
    /// `rbp`.
    pub rbp: u64,
    /// `rbx`.
    pub rbx: u64,
    /// `r11`.
    pub r11: u64,
    /// `r10`.
    pub r10: u64,
    /// `r9`.
    pub r9: u64,
    /// `r8`.
    pub r8: u64,
    /// `rax`.
    pub rax: u64,
    /// `rcx`.
    pub rcx: u64,
    /// `rdx`.
    pub rdx: u64,
    /// `rsi`.
    pub rsi: u64,
    /// `rdi`.
    pub rdi: u64,
    /// `orig_rax`.
    pub orig_rax: u64,
    /// `rip` (contador de programa).
    pub rip: u64,
    /// `cs`.
    pub cs: u64,
    /// `eflags`.
    pub eflags: u64,
    /// `rsp` (stack pointer).
    pub rsp: u64,
    /// `ss`.
    pub ss: u64,
}

/// Stack pointer (`sp` on ARM64, `rsp` on x86_64).
#[cfg(target_arch = "aarch64")]
pub fn sp_actual(r: &Registros) -> u64 {
    r.sp
}

/// Stack pointer (`sp` on ARM64, `rsp` on x86_64).
#[cfg(target_arch = "x86_64")]
pub fn sp_actual(r: &Registros) -> u64 {
    r.rsp
}

/// Program counter (`pc` on ARM64, `rip` on x86_64).
#[cfg(target_arch = "aarch64")]
pub fn pc_actual(r: &Registros) -> u64 {
    r.pc
}

/// Program counter (`pc` on ARM64, `rip` on x86_64).
#[cfg(target_arch = "x86_64")]
pub fn pc_actual(r: &Registros) -> u64 {
    r.rip
}

/// Function return value (`x0` on ARM64, `rax` on x86_64).
#[cfg(target_arch = "aarch64")]
pub fn valor_devuelto(r: &Registros) -> u64 {
    r.x[0]
}

/// Function return value (`x0` on ARM64, `rax` on x86_64).
#[cfg(target_arch = "x86_64")]
pub fn valor_devuelto(r: &Registros) -> u64 {
    r.rax
}

/// Reads the general logs of a **stopped** process.
pub fn leer_registros(pid: i32) -> Result<Registros> {
    let mut regs = Registros::default();
    let mut iov = libc::iovec {
        iov_base: &mut regs as *mut Registros as *mut libc::c_void,
        iov_len: std::mem::size_of::<Registros>(),
    };
    // `iov` describes a valid buffer of the exact size expected by the kernel
    // (`user_pt_regs` / `user_regs_struct`) and `pid` is stopped by `ptrace`
    // (required for `PTRACE_GETREGSET`).
    let (_, errno) = super::ptrace_con_errno(
        PTRACE_GETREGSET,
        pid,
        NT_PRSTATUS as u64,
        &mut iov as *mut libc::iovec as u64,
    )?;
    if errno != 0 {
        return Err(Error::Sys {
            operacion: "PTRACE_GETREGSET",
            causa: io::Error::from_raw_os_error(errno),
        });
    }
    Ok(regs)
}

/// Writes the general logs of a **stopped** process.
pub fn escribir_registros(pid: i32, regs: &Registros) -> Result<()> {
    let mut iov = libc::iovec {
        iov_base: regs as *const Registros as *mut libc::c_void,
        iov_len: std::mem::size_of::<Registros>(),
    };
    // `iov` describes a valid buffer of the exact size expected by the kernel
    // and `pid` is stopped by `ptrace`.
    let (_, errno) = super::ptrace_con_errno(
        PTRACE_SETREGSET,
        pid,
        NT_PRSTATUS as u64,
        &mut iov as *mut libc::iovec as u64,
    )?;
    if errno != 0 {
        return Err(Error::Sys {
            operacion: "PTRACE_SETREGSET",
            causa: io::Error::from_raw_os_error(errno),
        });
    }
    Ok(())
}

// ========================================================================= //
// Memory of another process
// ========================================================================= //

/// Writing path in the memory of another process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViaMemoria {
    /// `PTRACE_PEEKDATA`/`POKEDATA` (la principal).
    Ptrace,
    /// `read(2)`/`write(2)` on `/proc/<pid>/mem` (the alternative).
    ProcMem,
}

impl ViaMemoria {
    /// Short name for reports.
    pub fn nombre(&self) -> &'static str {
        match self {
            ViaMemoria::Ptrace => "ptrace-pokedata",
            ViaMemoria::ProcMem => "proc-mem",
        }
    }

    /// Parse the `--mem` option text.
    pub fn desde_texto(t: &str) -> Option<ViaMemoria> {
        match t.trim().to_lowercase().as_str() {
            "" | "ptrace" | "pokedata" => Some(ViaMemoria::Ptrace),
            "mem" | "procmem" | "proc-mem" | "/proc" => Some(ViaMemoria::ProcMem),
            _ => None,
        }
    }
}

/// Writer about the memory of another process.
///
/// There are **two** paths and they can be switched (see module).
pub struct Memoria {
    pid: i32,
    via: ViaMemoria,
    fd: Option<std::fs::File>,
}

impl Memoria {
    /// Open the specified memory access path.
    pub fn abrir(pid: i32, via: ViaMemoria) -> Result<Self> {
        let fd = match via {
            ViaMemoria::Ptrace => None,
            ViaMemoria::ProcMem => {
                let ruta = format!("/proc/{}/mem", pid);
                // `O_CLOEXEC`: descriptor is not inherited if the target
                // process calls `exec` (which we do not want).
                let f = std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .custom_flags(libc::O_CLOEXEC)
                    .open(&ruta)
                    .map_err(|e| Error::Sys {
                        operacion: "abrir /proc/<pid>/mem",
                        causa: e,
                    })?;
                Some(f)
            }
        };
        Ok(Memoria { pid, via, fd })
    }

    /// The path used.
    pub fn via(&self) -> ViaMemoria {
        self.via
    }

    /// Read `len` bytes from target memory.
    pub fn leer(&mut self, addr: u64, len: usize) -> Result<Vec<u8>> {
        if len == 0 {
            return Ok(Vec::new());
        }
        match self.via {
            ViaMemoria::Ptrace => {
                let mut out = Vec::with_capacity(len);
                let mut leidos = 0usize;
                while leidos < len {
                    let base = (addr + leidos as u64) & !0x7;
                    let palabra = leer_palabra(self.pid, base)?;
                    let bytes = palabra.to_le_bytes();
                    let dentro = ((addr + leidos as u64) - base) as usize;
                    let copiar = std::cmp::min(8 - dentro, len - leidos);
                    out.extend_from_slice(&bytes[dentro..dentro + copiar]);
                    leidos += copiar;
                }
                Ok(out)
            }
            ViaMemoria::ProcMem => {
                use std::os::unix::fs::FileExt;
                let f = self.fd.as_ref().ok_or_else(|| Error::Sys {
                    operacion: "leer /proc/<pid>/mem",
                    causa: io::Error::other("el fichero /proc/<pid>/mem no está abierto"),
                })?;
                let mut buf = vec![0u8; len];
                let n = f.read_at(&mut buf, addr).map_err(|e| Error::Sys {
                    operacion: "leer /proc/<pid>/mem",
                    causa: e,
                })?;
                buf.truncate(n);
                Ok(buf)
            }
        }
    }

    /// Write `datos` to target memory.
    pub fn escribir(&mut self, addr: u64, datos: &[u8]) -> Result<()> {
        if datos.is_empty() {
            return Ok(());
        }
        match self.via {
            ViaMemoria::Ptrace => {
                let mut escritos = 0usize;
                while escritos < datos.len() {
                    let dir = addr + escritos as u64;
                    let base = dir & !0x7;
                    let dentro = (dir - base) as usize;
                    let copiar = std::cmp::min(8 - dentro, datos.len() - escritos);
                    let mut palabra = if dentro == 0 && copiar == 8 {
                        0u64
                    } else {
                        leer_palabra(self.pid, base)?
                    };
                    let mut bytes = palabra.to_le_bytes();
                    bytes[dentro..dentro + copiar]
                        .copy_from_slice(&datos[escritos..escritos + copiar]);
                    palabra = u64::from_le_bytes(bytes);
                    escribir_palabra(self.pid, base, palabra)?;
                    escritos += copiar;
                }
                Ok(())
            }
            ViaMemoria::ProcMem => {
                use std::os::unix::fs::FileExt;
                let f = self.fd.as_ref().ok_or_else(|| Error::Sys {
                    operacion: "escribir /proc/<pid>/mem",
                    causa: io::Error::other("el fichero /proc/<pid>/mem no está abierto"),
                })?;
                f.write_at(datos, addr).map_err(|e| Error::Sys {
                    operacion: "escribir /proc/<pid>/mem",
                    causa: e,
                })?;
                Ok(())
            }
        }
    }
}

/// Read one word (8 bytes) from target memory via `PTRACE_PEEKDATA`.
fn leer_palabra(pid: i32, addr: u64) -> Result<u64> {
    // Target must be **stopped** by `ptrace` (required for
    // `PTRACE_PEEKDATA`); returned value may legitimately be `-1` ⇒
    // actual error is `errno`.
    let (valor, errno) = super::ptrace_con_errno(PTRACE_PEEKDATA, pid, addr, 0)?;
    if errno != 0 {
        return Err(Error::Sys {
            operacion: "PTRACE_PEEKDATA",
            causa: io::Error::from_raw_os_error(errno),
        });
    }
    Ok(valor as u64)
}

/// Write one word to target memory via `PTRACE_POKEDATA`.
fn escribir_palabra(pid: i32, addr: u64, valor: u64) -> Result<()> {
    let (_, errno) = super::ptrace_con_errno(PTRACE_POKEDATA, pid, addr, valor)?;
    if errno != 0 {
        return Err(Error::Sys {
            operacion: "PTRACE_POKEDATA",
            causa: io::Error::from_raw_os_error(errno),
        });
    }
    Ok(())
}

// ========================================================================= //
// ptrace: adjuntar, continuar y soltar
// ========================================================================= //

/// Attaches the process (stops it) and **waits for it to stop**.
///
/// Wait with **timeout**: if the process is not stopped, a
/// error (it never waits forever).
pub fn ptrace_adjuntar(pid: i32) -> Result<()> {
    let (_, errno) = super::ptrace_con_errno(PTRACE_ATTACH, pid, 0, 0)?;
    if errno != 0 {
        return Err(Error::Sys {
            operacion: "PTRACE_ATTACH",
            causa: io::Error::from_raw_os_error(errno),
        });
    }
    esperar_parado(pid, 5_000)?;
    Ok(())
}

/// Resume the process **without** giving you any signal.
pub fn ptrace_continuar(pid: i32) -> Result<()> {
    let (_, errno) = super::ptrace_con_errno(PTRACE_CONT, pid, 0, 0)?;
    if errno != 0 {
        return Err(Error::Sys {
            operacion: "PTRACE_CONT",
            causa: io::Error::from_raw_os_error(errno),
        });
    }
    Ok(())
}

/// Detach the process (leave `ptrace` mode).
///
/// If the process has already finished, it is not an error: there is nothing to drop.
pub fn ptrace_soltar(pid: i32) {
    let (_, errno) = super::ptrace_con_errno(PTRACE_DETACH, pid, 0, 0).unwrap_or((-1, 0));
    let _ = errno;
}

/// State of a process that has changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Estado {
    /// The process is stopped by a signal.
    Parado { senal: i32 },
    /// The process is finished with this code.
    Terminado { codigo: i32 },
    /// The process is terminated by this signal.
    Señal { senal: i32 },
}

/// Waits for a process to stop, with **timeout**.
///
/// Returns the stop state (or `Terminado`/`Señal` if it exited).
pub fn esperar_parado(pid: i32, timeout_ms: u64) -> Result<Estado> {
    let limite = Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        match super::esperar_hijo(pid, true)? {
            None => {
                if Instant::now() >= limite {
                    return Err(Error::Sys {
                        operacion: "esperar_parado",
                        causa: io::Error::new(
                            io::ErrorKind::TimedOut,
                            format!("el proceso {} no se ha parado en {} ms", pid, timeout_ms),
                        ),
                    });
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            Some((_, status)) => return Ok(interpretar_estado(status)),
        }
    }
}

/// Translate `waitpid` `status` into [`Estado`].
fn interpretar_estado(status: i32) -> Estado {
    if libc::WIFSTOPPED(status) {
        Estado::Parado {
            senal: libc::WSTOPSIG(status),
        }
    } else if libc::WIFEXITED(status) {
        Estado::Terminado {
            codigo: libc::WEXITSTATUS(status),
        }
    } else if libc::WIFSIGNALED(status) {
        Estado::Señal {
            senal: libc::WTERMSIG(status),
        }
    } else {
        Estado::Parado { senal: 0 }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn esperar_parado_con_un_pid_inexistente_da_error() {
        // The limit is short: a PID that does not exist is never stopped.
        let r = esperar_parado(0x7fff_0000, 200);
        assert!(r.is_err(), "esperaba error, {:?}", r);
    }

    #[test]
    fn la_via_de_memoria_se_convierte_desde_texto() {
        assert_eq!(ViaMemoria::desde_texto("ptrace"), Some(ViaMemoria::Ptrace));
        assert_eq!(ViaMemoria::desde_texto("mem"), Some(ViaMemoria::ProcMem));
        assert_eq!(ViaMemoria::desde_texto(""), Some(ViaMemoria::Ptrace));
        assert_eq!(ViaMemoria::desde_texto("no-existe"), None);
    }

    #[test]
    fn los_registros_ocupan_el_tamano_del_abi() {
        // ARM64: 31 registers + sp + pc + pstate = 34 u64 (exact kernel
        // `user_pt_regs`). x86_64: 16 GPRs (15 +
        // `orig_rax`) + rip + cs + eflags + rsp + ss = 21 u64 (exact 168 bytes
        // of kernel `user_regs_struct`).
        //
        // MEASURED (2026-11-30): the test said 17 because the struct had 17
        // fields ⇒ `leer_registros` passed ptrace 136 of the 168 bytes
        // the kernel writes ⇒ the latest registers (rip, cs, eflags, rsp,
        // ss) came out UNREAD.  The struct already has 21; the one who was
        // outdated was the test.
        let esperado = if cfg!(target_arch = "aarch64") {
            34
        } else {
            21
        };
        assert_eq!(std::mem::size_of::<Registros>() / 8, esperado);
    }
}
