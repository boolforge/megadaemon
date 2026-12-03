//! STUB de las macros de derivación de `serde` para el banco de tipos.
//!
//! Compila como crate de macro procedural (`--crate-type proc-macro`) y
//! define `Serialize` y `Deserialize` como derivaciones **vacías**: al banco
//! le importa que la DERIVACIÓN exista y que los tipos encajen, no lo que
//! genere.
//!
//! En el crate real, `serde` usa `serde_derive` (un crate de macro
//! procedural aparte); aquí el stub une las dos cosas en un crate.

extern crate proc_macro;

use proc_macro::TokenStream;

/// Derivación `Serialize` (stub: no genera nada).
#[proc_macro_derive(Serialize, attributes(serde))]
pub fn derive_serialize(_input: TokenStream) -> TokenStream {
    TokenStream::new()
}

/// Derivación `Deserialize` (stub: no genera nada).
#[proc_macro_derive(Deserialize, attributes(serde))]
pub fn derive_deserialize(_input: TokenStream) -> TokenStream {
    TokenStream::new()
}
