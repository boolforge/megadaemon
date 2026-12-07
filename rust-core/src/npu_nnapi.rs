//! Samsung NPU FFI Re-Export (NNAPI).
//!
//! La implementación vive en la **frontera de sistema** ([`crate::sys::nnapi`]),
//! que es el único módulo del crate que contiene `unsafe`.  Este fichero
//! maintains the route that the other modules already used
//! (`crate::npu_nnapi::...`) sin tocar ni una llamada.

pub use crate::sys::nnapi::*;
