//! Banco de verificacion **TIPOS** de `rust-core/src/sys/{proc,ficheros}.rs`.
//!
//! WHY IT EXISTS
//! --------------
//! `tools/verificar-commit.sh` comprueba **formato** y **geometria de
//! modulos**, pero NO los tipos: un error de tipo (un `transmute` con el
//! tipo cambiado, un `libc::WALL` que no existe) sólo lo ve el compilador
//! of the entire crate, which according to the §0 protocol compiles the root (3 GB, 10-15
//! min).
//!
//! Este banco replica el API real de `rust-core/src/sys.rs` y compila SOLO
//! los modulos nuevos con `rustc --emit=metadata` (sin `cargo`, sin enlazar,
//! without the 3 GB): **4 seconds**.
//!
//! MEASURED (2026-11-30): asi se cazaron 3 errores que `main` tenia
//! (`libc::ptrace` con `c_int` donde glibc quiere `c_uint`, `libc::WALL` que
//! no existe en libc 0.2.191, y un `clasificar`/`classificar` mio).
//!
//! Uso:  bash md-gates tipos
#![allow(dead_code, unused_variables, unused_imports, unused_unsafe)]

    use std::fmt;
    use std::io;

    /// Error tipado de la frontera (COPIA del de `rust-core/src/sys.rs`).
    #[derive(Debug)]
    pub enum Error {
        Sys {
            operacion: &'static str,
            causa: io::Error,
        },
        Ruta {
            texto: String,
            causa: std::ffi::NulError,
        },
        SinNul {
            texto: String,
        },
        Ip {
            texto: String,
        },
        Inseguro {
            motivo: String,
        },
        NoUtf8 {
            ruta: String,
        },
    }

    impl fmt::Display for Error {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                Error::Sys { operacion, causa } => write!(f, "{}: {}", operacion, causa),
                Error::Ruta { texto, causa } => write!(f, "ruta {}: {}", texto, causa),
                Error::SinNul { texto } => write!(f, "sin nul {}", texto),
                Error::Ip { texto } => write!(f, "ip {}", texto),
                Error::Inseguro { motivo } => write!(f, "inseguro {}", motivo),
                Error::NoUtf8 { ruta } => write!(f, "{} no utf8", ruta),
            }
        }
    }

    impl std::error::Error for Error {}

    pub type Result<T> = std::result::Result<T, Error>;

    /// Igual que el de `rust-core/src/sys.rs`.
    pub fn ptrace_con_errno(
        peticion: i32,
        pid: i32,
        direccion: u64,
        datos: u64,
    ) -> Result<(i64, i32)> {
        unsafe { *errno_del_hilo() = 0 };
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        let rc = unsafe {
            libc::ptrace(
                peticion as libc::c_uint,
                pid as libc::pid_t,
                direccion as *mut libc::c_void,
                datos as *mut libc::c_void,
            )
        };
        #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
        let rc = unsafe {
            libc::ptrace(
                peticion as libc::c_int,
                pid as libc::pid_t,
                direccion as *mut libc::c_void,
                datos as *mut libc::c_void,
            )
        };
        let errno = unsafe { *errno_del_hilo() };
        Ok((rc as i64, errno))
    }

    fn errno_del_hilo() -> *mut libc::c_int {
        #[cfg(target_os = "android")]
        {
            unsafe { libc::__errno() }
        }
        #[cfg(not(target_os = "android"))]
        {
            unsafe { libc::__errno_location() }
        }
    }

    pub fn esperar_hijo(pid: i32, no_bloqueante: bool) -> Result<Option<(i32, i32)>> {
        let mut status: libc::c_int = 0;
        let flags = if no_bloqueante {
            libc::WNOHANG | libc::__WALL
        } else {
            libc::__WALL
        };
        let rc = unsafe { libc::waitpid(pid, &mut status, flags) };
        if rc < 0 {
            return Err(Error::Sys {
                operacion: "waitpid",
                causa: io::Error::last_os_error(),
            });
        }
        if rc == 0 {
            return Ok(None);
        }
        Ok(Some((rc, status)))
    }


#[path = "../../rust-core/src/sys/proc.rs"]
pub mod proc;
#[path = "../../rust-core/src/sys/ficheros.rs"]
pub mod ficheros;
