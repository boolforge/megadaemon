//! `pc` — el tooling **nativo** del PC (FRENTE 5 + FRENTE 6).
//!
//! QUÉ HAY AQUÍ
//! -----------
//! * [`base`] — las fronteras y los dobles de prueba (traits `Canal`/`Movil`,
//!   `sha256_hex`) que comparten los dos frentes.
//! * [`instalador_pc`] — el tooling que sustituye a los scripts de `deploy/`
//!   que hablan con el móvil por ADB (`instalar`, `recuperar`, `conectar`,
//!   `relay`, `rom`, `backup`, `web`, `adbio`).
//!
//! REGLAS
//! ------
//! * El cliente ADB es el de `crate::adb_client` (ya existía y es correcto:
//!   magic = `comando ^ 0xFFFFFFFF`, CRC JAMCRC con init 0 y SIN xor final).
//!   **No** se reimplementa el protocolo.
//! * Todo lo que habla con el móvil o con la web va por un **trait**
//!   (`Movil`, `Web`, `Canal`, `Descubridor`) ⇒ se prueba en un PC, sin
//!   hardware.

pub use base::*;
pub use instalador_pc::*;

pub mod base;

// MEASURED (2026-11-30): `pc.rs` NO es un `mod.rs`, así que un `#[path]`
// relativo se resolvería contra `src/` (y buscaría `src/instalador_pc.rs`,
// que no existe).  Sin `#[path]`, Rust resuelve el hijo por la RUTA DEL
// MÓDULO (`pc::instalador_pc`) ⇒ `src/pc/instalador_pc.rs`.  Es la misma
// regla que usa `movil.rs` con `mobile::instalador` → `src/movil/instalador.rs`.
pub mod instalador_pc;
