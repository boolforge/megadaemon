//! **Memoria y registros de otro proceso** (la parte de `ptrace`).
//!
//! POR QUÉ ESTE MÓDULO
//! -------------------
//! Leer y escribir la memoria de otro proceso es `unsafe` de verdad: son
//! punteros que el kernel valida contra el **ABI** del proceso objetivo
//! (`user_pt_regs` en ARM64, `user_regs_struct` en x86_64).  Aquí vive
//! confinado; la API de arriba es **100 % segura** y quien la usa nunca ve un
//! puntero.
//!
//! LAS DOS VÍAS (y por qué se pueden conmutar)
//! -------------------------------------------
//! * [`ViaMemoria::Ptrace`]: `PTRACE_PEEKDATA`/`POKEDATA`.  No abre nada: el
//!   permiso lo da el propio `PTRACE_ATTACH`.
//! * [`ViaMemoria::ProcMem`]: `read(2)`/`write(2)` sobre `/proc/<pid>/mem`.
//!   Exige `PTRACE_MODE_ATTACH` para **abrir** el fichero (el mismo permiso
//!   y el mismo `SELinux` que `ptrace`), pero escribe **a byte**.
//!
//! En el móvil (Android) la vía `/proc/<pid>/mem` es la que funciona con el
//! `SELinux` de Magisk; la de `ptrace` es la que funciona cuando el proceso
//! ya está parado por otro `ptrace`.  Por eso las dos, conmutables.
//!
//! `PTRACE_PEEKDATA` **devuelve el valor leído**, y ese valor puede ser
//! legítimamente `-1` ⇒ el único indicador de error real es `errno`.  Por eso
//! toda la lectura pasa por [`super::ptrace_con_errno`], que pone `errno` a 0
//! antes de la llamada.

use super::{Error, Result};
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::time::{Duration, Instant};

/// `PTRACE_PEEKDATA`: lee una palabra (8 bytes) de la memoria del objetivo.
const PTRACE_PEEKDATA: i32 = 5;
/// `PTRACE_POKEDATA`: escribe una palabra en la memoria del objetivo.
const PTRACE_POKEDATA: i32 = 2;
/// `PTRACE_ATTACH`: se adjunta al objetivo (y lo para).
const PTRACE_ATTACH: i32 = 16;
/// `PTRACE_DETACH`: se suelta el objetivo.
const PTRACE_DETACH: i32 = 17;
/// `PTRACE_CONT`: se reanuda el objetivo.
const PTRACE_CONT: i32 = 7;
/// `PTRACE_GETREGSET`: lee el juego de registros.
const PTRACE_GETREGSET: i32 = 0x4204;
/// `PTRACE_SETREGSET`: escribe el juego de registros.
const PTRACE_SETREGSET: i32 = 0x4205;
/// Tipo de nota de `ptrace` con los registros generales.
const NT_PRSTATUS: i32 = 1;

// ========================================================================= //
// Registros del proceso objetivo
// ========================================================================= //

/// Registros generales de un proceso (el layout es **ABI del kernel**).
///
/// `arm64`: `struct user_pt_regs` (31 registros + `sp` + `pc` + `pstate`).
/// `x86_64`: `struct user_regs_struct` (los 17 campos de 64 bits, en el
/// orden exacto del kernel: `PTRACE_GETREGSET` copia bytes crudos).
#[cfg(target_arch = "aarch64")]
#[derive(Debug, Clone, Copy, Default)]
pub struct Registros {
    /// Los 31 registros de propósito general (`x0`..`x30`).
    pub x: [u64; 31],
    /// Puntero de pila.
    pub sp: u64,
    /// Contador de programa.
    pub pc: u64,
    /// Estado del proceso (`pstate`).
    pub pstate: u64,
}

/// Registros generales de un proceso (x86_64).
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
    /// `rsp` (puntero de pila).
    pub rsp: u64,
    /// `ss`.
    pub ss: u64,
}

/// Puntero de pila (`sp` en ARM64, `rsp` en x86_64).
#[cfg(target_arch = "aarch64")]
pub fn sp_actual(r: &Registros) -> u64 {
    r.sp
}

/// Puntero de pila (`sp` en ARM64, `rsp` en x86_64).
#[cfg(target_arch = "x86_64")]
pub fn sp_actual(r: &Registros) -> u64 {
    r.rsp
}

/// Contador de programa (`pc` en ARM64, `rip` en x86_64).
#[cfg(target_arch = "aarch64")]
pub fn pc_actual(r: &Registros) -> u64 {
    r.pc
}

/// Contador de programa (`pc` en ARM64, `rip` en x86_64).
#[cfg(target_arch = "x86_64")]
pub fn pc_actual(r: &Registros) -> u64 {
    r.rip
}

/// Valor de retorno de la función (`x0` en ARM64, `rax` en x86_64).
#[cfg(target_arch = "aarch64")]
pub fn valor_devuelto(r: &Registros) -> u64 {
    r.x[0]
}

/// Valor de retorno de la función (`x0` en ARM64, `rax` en x86_64).
#[cfg(target_arch = "x86_64")]
pub fn valor_devuelto(r: &Registros) -> u64 {
    r.rax
}

/// Lee los registros generales de un proceso **parado**.
pub fn leer_registros(pid: i32) -> Result<Registros> {
    let mut regs = Registros::default();
    let mut iov = libc::iovec {
        iov_base: &mut regs as *mut Registros as *mut libc::c_void,
        iov_len: std::mem::size_of::<Registros>(),
    };
    // `iov` describe un buffer válido del tamaño exacto que espera el kernel
    // (`user_pt_regs` / `user_regs_struct`) y `pid` está parado por `ptrace`
    // (obligatorio para `PTRACE_GETREGSET`).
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

/// Escribe los registros generales de un proceso **parado**.
pub fn escribir_registros(pid: i32, regs: &Registros) -> Result<()> {
    let mut iov = libc::iovec {
        iov_base: regs as *const Registros as *mut libc::c_void,
        iov_len: std::mem::size_of::<Registros>(),
    };
    // `iov` describe un buffer válido del tamaño exacto que espera el kernel
    // y `pid` está parado por `ptrace`.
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
// Memoria de otro proceso
// ========================================================================= //

/// Vía de escritura en la memoria de otro proceso.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViaMemoria {
    /// `PTRACE_PEEKDATA`/`POKEDATA` (la principal).
    Ptrace,
    /// `read(2)`/`write(2)` sobre `/proc/<pid>/mem` (la alternativa).
    ProcMem,
}

impl ViaMemoria {
    /// Nombre corto para los informes.
    pub fn nombre(&self) -> &'static str {
        match self {
            ViaMemoria::Ptrace => "ptrace-pokedata",
            ViaMemoria::ProcMem => "proc-mem",
        }
    }

    /// Convierte el texto de la opción `--mem`.
    pub fn desde_texto(t: &str) -> Option<ViaMemoria> {
        match t.trim().to_lowercase().as_str() {
            "" | "ptrace" | "pokedata" => Some(ViaMemoria::Ptrace),
            "mem" | "procmem" | "proc-mem" | "/proc" => Some(ViaMemoria::ProcMem),
            _ => None,
        }
    }
}

/// Escritor sobre la memoria de otro proceso.
///
/// Hay **dos** vías y se pueden conmutar (ver el módulo).
pub struct Memoria {
    pid: i32,
    via: ViaMemoria,
    fd: Option<std::fs::File>,
}

impl Memoria {
    /// Abre la vía de escritura indicada.
    pub fn abrir(pid: i32, via: ViaMemoria) -> Result<Self> {
        let fd = match via {
            ViaMemoria::Ptrace => None,
            ViaMemoria::ProcMem => {
                let ruta = format!("/proc/{}/mem", pid);
                // `O_CLOEXEC`: el descriptor no se hereda si el proceso
                // objetivo hace `exec` (y no queremos eso).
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

    /// La vía usada.
    pub fn via(&self) -> ViaMemoria {
        self.via
    }

    /// Lee `len` bytes de la memoria del objetivo.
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

    /// Escribe `datos` en la memoria del objetivo.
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

/// Lee una palabra (8 bytes) de la memoria del objetivo con `PTRACE_PEEKDATA`.
fn leer_palabra(pid: i32, addr: u64) -> Result<u64> {
    // El proceso tiene que estar **parado** por `ptrace` (obligatorio para
    // `PTRACE_PEEKDATA`); el valor devuelto puede ser `-1` legítimamente ⇒
    // el error real es el `errno`.
    let (valor, errno) = super::ptrace_con_errno(PTRACE_PEEKDATA, pid, addr, 0)?;
    if errno != 0 {
        return Err(Error::Sys {
            operacion: "PTRACE_PEEKDATA",
            causa: io::Error::from_raw_os_error(errno),
        });
    }
    Ok(valor as u64)
}

/// Escribe una palabra en la memoria del objetivo con `PTRACE_POKEDATA`.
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

/// Adjunta el proceso (lo para) y **espera a que se detenga**.
///
/// Espera con **tope de tiempo**: si el proceso no se para, se devuelve un
/// error (nunca se queda esperando para siempre).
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

/// Reanuda el proceso **sin** entregarle ninguna señal.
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

/// Suelta el proceso (deja de estar en modo `ptrace`).
///
/// Si el proceso ya terminó, no es un error: no hay nada que soltar.
pub fn ptrace_soltar(pid: i32) {
    let (_, errno) = super::ptrace_con_errno(PTRACE_DETACH, pid, 0, 0).unwrap_or((-1, 0));
    let _ = errno;
}

/// Estado de un proceso que ha cambiado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Estado {
    /// El proceso está parado por una señal.
    Parado { senal: i32 },
    /// El proceso ha terminado con este código.
    Terminado { codigo: i32 },
    /// El proceso ha terminado por esta señal.
    Señal { senal: i32 },
}

/// Espera a que un proceso se detenga, con **tope de tiempo**.
///
/// Devuelve el estado con el que paró (o `Terminado`/`Señal` si murió).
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

/// Traduce el `status` de `waitpid` a [`Estado`].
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
        // El tope es corto: un PID que no existe no se para nunca.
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
        // ARM64: 31 registros + sp + pc + pstate = 34 u64 (el
        // `user_pt_regs` del kernel, EXACTO).  x86_64: 16 GPR (los 15 + el
        // `orig_rax`) + rip + cs + eflags + rsp + ss = 21 u64 (los 168 bytes
        // del `user_regs_struct` del kernel, EXACTO).
        //
        // MEASURED (2026-11-30): el test decía 17 porque el struct tenía 17
        // campos ⇒ `leer_registros` pasaba a ptrace 136 bytes de los 168 que
        // el kernel escribe ⇒ los últimos registros (rip, cs, eflags, rsp,
        // ss) salían SIN LEER.  El struct ya tiene los 21; el que estaba
        // caducado era el test.
        let esperado = if cfg!(target_arch = "aarch64") {
            34
        } else {
            21
        };
        assert_eq!(std::mem::size_of::<Registros>() / 8, esperado);
    }
}
