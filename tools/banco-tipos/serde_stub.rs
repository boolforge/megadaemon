//! STUB de `serde` para el banco de tipos (NO es la librería real).
//!
//! `rust-core/src/inject.rs` deriva `Serialize`/`Deserialize` en un struct
//! (`#[derive(Debug, Clone, Serialize, Deserialize)]`).  En este sandbox no
//! hay el `.rlib` de `serde` (ni de `serde_derive`), así que el banco
//! compiles against this stub: the bypass macro **generates nothing**, and
//! That's why the struct does not implement the traits.
//!
//! Da igual para lo que el banco comprueba (TIPOS): `inject.rs` no llama a
//! ninguna función de `serde` con ese struct, sólo lo deriva.
//!
//! ⚠️ Si `inject.rs` empezara a USAR `serde` (no sólo a derivarlo), este
//! stub would fall short and the bank would say so (type error).

pub use serde_derive_stub::{Deserialize, Serialize};

/// Trait de serialización (stub).
pub trait Serialize {
    /// Serializa a texto (stub: devuelve vacío).
    fn serialize_stub(&self) -> String {
        String::new()
    }
}

/// Trait de deserialización (stub).
pub trait Deserialize: Sized {
    /// Deserializes from text (stub: always fails).
    fn deserialize_stub(_texto: &str) -> Result<Self, ()> {
        Err(())
    }
}
