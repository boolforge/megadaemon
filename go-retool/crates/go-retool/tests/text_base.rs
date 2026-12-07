// ! Text base resolution tests (text_base).
//!
//! CONTEXTO MEASURED (2026-11-23, S21 Ultra -> sandbox):
//! Binario real: `liblanguage_server.so` de la IDE Antigravity (Google),
// ! 181,358,800 B, ELF64 AArch64 PIE **stripped**, Go **1.28-20260921-RC02**
// ! (pclntab layout 1.20, minLC=4), with the pclntab **inside
//! `.lrodata`** (offset 0x1449ff0) y **sin** seccion `.gopclntab`.
//!
// ! MEASURED FACTS THIS TEST FIXES:
//! 1. `pcHeader.textStart` vale **0** en una biblioteca compartida: el
// !    linker cannot know the final VA of the text.
//! 2. La base de texto REAL es **0x4d0f0b0** = `moduledata.text`, que se
//!    lee de la seccion `.go.module` del propio binario.
// ! 3. The estimate by sections (smaller ".text*" address) gives
//!    **0x4d06cb8** = `.text.hot`, una seccion de **TAMANO 0** => **error de
// !    0x83F8 bytes** in ALL exported addresses.
// ! 4. REAL ERROR THAT OCCURRED: with 0x4d06cb8, the pseudocode of
//!    `defaultAdminSettingsPathForOS` salia con los nombres de las
// !    tools ("send_message", "manage_inbox", ...) because the
// !    disassembly pointed 0x83F8 bytes before the correct function.
// !    With the real basis, that function references "/etc/antigravity/
//!    admin_settings.json" y `defaultUserSettingsPath` referencia
//!    ".antigravity" + "settings.json" (MEASURED).
// ! 5. TRAP: comparing "go-retool" with "unstrip" does NOT validate anything, because the
// !    two implementations shared the same erroneous heuristic and that is why
// !    They coincide in all 161,682 addresses.  The real validation is the
//!    invariantes del runtime: `base+entryoff[0] == moduledata.minpc` y
//!    `base+sentinel == moduledata.maxpc`.
//!
// ! WHAT IS NOT CLAIMED (NOT VERIFIED):
//! * `unstrip` (Rust) parsea el binario pero con otro layout: por eso hace
// !   It lacks its own parser.
//! * La herramienta de referencia `redress` **NO** soporta este binario
//!   ("no goversion found").

use go_retool::container::{scan_container, text_base_hint, SectionInfo};
use go_retool::moduledata::read_moduledata;

fn sec(name: &str, addr: &str, size: u64) -> SectionInfo {
    SectionInfo {
        name: name.to_string(),
        kind: "text".to_string(),
        section_address: addr.to_string(),
        address_domain: "virtual_address".to_string(),
        size,
        file_offset: Some(addr.to_string()),
        file_size: Some(size),
    }
}

# [test]
fn la_heuristica_por_secciones_sigue_existiendo_pero_se_sabe_equivocada() {
    // Reproduce the MEASURED case of the real Antigravity binary:
    // .text.hot (size 0) goes BEFORE .text, and the estimate is left with
    // .text.hot -> 0x4d06cb8, que es 0x83F8 bytes MENOS que la real
    // (0x4d0f0b0).  This heuristic is ONLY the backup when the binary does not
    // trae `.go.module`.
    let secciones = vec![
        sec(".text.hot", "0x4d06cb8", 0),
        sec(".text", "0x4d0f000", 44_578_320),
        sec(".text.unlikely", "0x7792610", 13_872),
    ];
    assert_eq!(text_base_hint(&secciones), Some(0x4d06cb8));
    assert_ne!(
        text_base_hint(&secciones),
        Some(0x4d0f0b0),
        "la heuristica NO es la base real: por eso el moduledata la pisa"
    );
}

# [test]
fn sin_secciones_de_texto_no_hay_estimacion() {
    assert_eq!(text_base_hint(&[]), None);
    assert_eq!(
        text_base_hint(&[sec(".rodata", "0x1449ff0", 48_129_622)]),
        None
    );
}

# [test]
fn el_binario_real_de_antigravity_da_la_base_medida() {
    // The giant fixture does not fit in the repo: the real binary is checked
    // if it is present in the environment, and if not, it is skipped.
    let ruta = std::path::Path::new("/workspace/agy-re/liblanguage_server.so");
    if !ruta.exists() {
        eprintln!("binario real no presente: test omitido");
        return;
    }
    let bytes = std::fs::read(ruta).expect("leer el binario");
    let rep = scan_container(&bytes).expect("escanear el contenedor");
    // MEASURED: moduledata.text = 0x4d0f0b0 (no la estimacion 0x4d06cb8).
    assert_eq!(
        rep.text_base_hint.as_deref(),
        Some("0x4d0f0b0"),
        "la base de texto medida del binario real"
    );
    assert!(
        rep.text_base_source
            .as_deref()
            .unwrap_or("")
            .contains("moduledata"),
        "la base debe venir del moduledata, no de la heuristica: {:?}",
        rep.text_base_source
    );
    // And the pclntab is located inside .lrodata, not in .gopclntab.
    let cand = rep.pclntab_candidates.first().expect("candidato pclntab");
    assert_eq!(cand.section.as_deref(), Some(".lrodata"));
    assert_eq!(cand.nfunc, 161_682, "numero de funciones MEASURED");
    assert_eq!(cand.names_resolved, 161_682, "los 161.682 nombres se resuelven");
}

# [test]
fn el_moduledata_del_binario_real_cuadra_con_la_base() {
    // Go runtime invariants: the base has to make the
    // The first and last functions fall where the moduledata says.
    let ruta = std::path::Path::new("/workspace/agy-re/liblanguage_server.so");
    if !ruta.exists() {
        eprintln!("binario real no presente: test omitido");
        return;
    }
    let bytes = std::fs::read(ruta).expect("leer el binario");
    let md = read_moduledata(&bytes).expect("moduledata del binario real");
    assert_eq!(md.text, 0x4d0f0b0);
    assert_eq!(md.minpc, 0x4d0f0b0, "minpc == text");
    assert_eq!(md.maxpc, 0x71d0dd1);
    assert!(md.etext > md.text);
    // The heuristic base does NOT comply with the invariants (that is why it was changed).
    assert!(go_retool::moduledata::verify_text_base(&md, 0x4d06cb8, 0, 0x24c1d21).is_err());
    // The real basis YES.
    assert!(
        go_retool::moduledata::verify_text_base(&md, 0x4d0f0b0, 0, 0x24c1d21).is_ok(),
        "con la base real los dos invariantes se cumplen"
    );
}

# [test]
fn el_fixture_go1232_da_la_base_de_su_seccion_text() {
    // Real fixture from the repo (Go 1.23.2 linux/amd64): here there is only one
    // text section, so the estimate should fall into it.
    let ruta = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/fixture-go1.23.2-linux-amd64");
    if !ruta.exists() {
        eprintln!("fixture no presente: test omitido");
        return;
    }
    let bytes = std::fs::read(&ruta).expect("leer el fixture");
    let rep = scan_container(&bytes).expect("escanear el fixture");
    let hint = rep
        .text_base_hint
        .as_deref()
        .and_then(|h| h.strip_prefix("0x"))
        .and_then(|h| u64::from_str_radix(h, 16).ok())
        .expect("base estimada");
    let texto = rep
        .sections
        .iter()
        .find(|s| s.name == ".text")
        .expect("seccion .text");
    let addr_texto = texto
        .section_address
        .strip_prefix("0x")
        .and_then(|h| u64::from_str_radix(h, 16).ok())
        .expect("direccion de .text");
    assert_eq!(hint, addr_texto);
}
