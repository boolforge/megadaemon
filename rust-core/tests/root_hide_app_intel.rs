//! Comprobación de humo de los módulos `root_hide` y `app_intel`.
//!
//! MEASURED (2026-11-27, CI): this file included the modules with
//! `#[path = "../src/root_hide.rs"]`, pero `src/lib.rs` **ya los declara**
//! (`pub mod app_intel;` y `pub mod root_hide;`).  Al re-incluirlos aquí, el
//! módulo se compilaba **dentro del binario de test**, donde `crate::` es el
//! crate del test y NO la biblioteca ⇒ `src/app_intel.rs` rompia con
//!
//! ```text
//! error[E0433]: cannot find `apk_inventory` in the crate root
//!     --> src/app_intel.rs:2738
//! ```
//!
//! y el target de test `root_hide_app_intel` no compilaba (el job de quality
//! fell).  Now the **library** modules are used, which is what
//! recommends the original comment of this file.

use megadaemon_core::{app_intel, root_hide};

/// Smoke Check: The two modules must expose their main API.
#[test]
fn los_dos_modulos_nuevos_estan_cableados() {
    assert!(root_hide::default_profile().denylist_apps.len() >= 10);
    assert!(app_intel::known_profiles().len() >= 12);
}
