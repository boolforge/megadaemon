//! Samsung NPU FFI Re-Export (NNAPI).
//!
//! La implementación vive en la **frontera de sistema** ([`crate::sys::nnapi`]),
//! which is the only module in the crate that contains `unsafe`.  This file
//! maintains the route that the other modules already used
//! (`crate::npu_nnapi::...`) sin tocar ni una llamada.

pub use crate::sys::nnapi::*;
