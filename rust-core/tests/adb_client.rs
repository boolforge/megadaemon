//! ADB client integration tests in pure Rust.
//!
//! El módulo se usa desde la libreria (`use megadaemon_core::adb_client;`).
//! MEASURED el 2026-11-21: antes se copiaba con `#[path = "../src/adb_client.rs"]`;
//! dentro de un arnés `crate::` es la raíz del ARNÉS, así que el `crate::cockpit_server`
//! of the copied module did not resolve (E0433) and **the test target did not compile**
//! => la suite entera moría sin ejecutar ni un test.

