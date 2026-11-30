//! Frontera de sistema: el único sitio del crate donde puede haber `unsafe`.
//!
//! # La regla
//!
//! Ningún módulo fuera de [`sys`] puede contener `unsafe`. Aquí se resuelve
//! todo lo que la `std` no cubre: `dlopen`/`dlsym`, `flock`, `ioctl`, `mmap`,
//! `localtime_r`, `getuid`, `sysconf`… y **la API que se expone al resto del
//! crate es 100 % segura** (nada de `unsafe fn` en la firma, nada de
//! punteros crudos que el llamante pueda usar mal).
//!
//! # Por qué un módulo y no un `unsafe` suelto por el crate
//!
//! Un `unsafe` disperso por 107 ficheros es imposible de auditar: nadie lo
//! revisa entero. Concentrándolo en un directorio, la revisión es de un
//! directorio, y las invariantes quedan escritas al lado del código que las
//! necesita.
//!
//! # Submódulos
//!
//! * [`ffi`] — la frontera FFI: carga dinámica de librerías, `flock`,
//!   `ioctl`, `mmap`, reloj, identidad. (Lo aporta esta rama.)
//! * `proc` — introspección de procesos (`ptrace`, memoria, prioridades).
//!   (Lo aporta la rama `sys-boundary-2026-11-30`; se integra aquí.)
//!
//! # Reglas que aplica este módulo
//!
//! * **Sin `transmute`**: la resolución de símbolos se hace con
//!   [`libloading`], que encapsula el `dlsym` y su `transmute` interno.
//! * **Sin esperas infinitas**: los bloqueos tienen plazo.
//! * **Errores tipados**: todo devuelve [`std::io::Error`] u `Option`, nunca
//!   aborta el proceso.
//! * **Flags defensivos**: `O_CLOEXEC` y `O_NOFOLLOW` en las aperturas.
//!
//! Cada bloque `unsafe` lleva su comentario `SAFETY:` con la invariante
//! concreta que lo hace correcto.

#![deny(unsafe_op_in_unsafe_fn)]

pub mod ffi;

pub use ffi::*;
