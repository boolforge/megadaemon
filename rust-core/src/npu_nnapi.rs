//! Reexportación de la FFI del NPU de Samsung (NNAPI).
//!
//! La implementación vive en la **frontera de sistema** ([`crate::sys::nnapi`]),
//! que es el único módulo del crate que contiene `unsafe`.  Este fichero
//! mantiene la ruta que ya usaban los demás módulos
//! (`crate::npu_nnapi::...`) sin tocar ni una llamada.

pub use crate::sys::nnapi::*;
