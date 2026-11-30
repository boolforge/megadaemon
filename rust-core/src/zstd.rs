//! Reexportación del envoltorio de **zstd** (la biblioteca del sistema).
//!
//! La FFI vive en la **frontera de sistema** ([`crate::sys::zstd`]), que es el
//! único módulo del crate que contiene `unsafe`.  Este fichero mantiene la
//! ruta que ya usaban los demás módulos (`crate::zstd::...`) sin tocar ni una
//! llamada.

pub use crate::sys::zstd::*;
