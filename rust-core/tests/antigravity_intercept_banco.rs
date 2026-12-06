//! DEEP BANK of the **hook plan** of Antigravity (`antigravity_intercept`).
//!
//! The plan is what the frida-gum payload reads INSIDE the app to attach the
//! hooks to the Go functions of the language server. Its format is a
//! contract with the payload (`crates/hooks-payload`): one TAB separated
//! line per hook, `RUTA\tVA_ELF_HEX\tID\tTAREA` and, for the hooks that
//! substitute the return, a fifth column with the value in HEX.
//!
//! MEASURED (2026-11-23/24/26): the address is the one of the **pclntab**
//! (the one of the ELF), NOT the one of the Ghidra index (that one is 1 MiB
//! higher for 93 % of the functions) and the plan of the daemon must not
//! overwrite the massive external plan.

use megadaemon_core::antigravity_intercept as intercept;
use serde_json::Value;

fn objetivo(simbolo: &str, tarea: &'static str, va_elf: u64, bytes: u64) -> intercept::Objetivo {
    intercept::Objetivo {
        simbolo: simbolo.to_string(),
        tarea,
        va_elf,
        bytes,
        direccion: 0x7f00_0000 + va_elf,
    }
}

// ---------------------------------------------------------------------------
// 1. The hexadecimal addresses of the pclntab
// ---------------------------------------------------------------------------

#[test]
fn the_hexadecimal_address_is_parsed_with_or_without_the_prefix() {
    assert_eq!(intercept::va_de_hex("0x66a2f78"), Some(0x66a2f78));
    assert_eq!(intercept::va_de_hex("0X10"), Some(0x10));
    assert_eq!(intercept::va_de_hex("  0x66a2f78  "), Some(0x66a2f78));
    assert_eq!(
        intercept::va_de_hex("0xFFFFFFFFFFFFFFFF"),
        Some(u64::MAX),
        "the whole range of a u64"
    );
    // Without the prefix it is NOT an address: the pclntab writes it with it.
    assert_eq!(intercept::va_de_hex("0"), None);
}

#[test]
fn an_address_that_is_not_a_hexadecimal_one_is_rejected() {
    // Without the prefix it is NOT an address: the pclntab writes it with it.
    assert_eq!(intercept::va_de_hex("66a2f78"), None);
    assert_eq!(intercept::va_de_hex("0xzz"), None);
    assert_eq!(intercept::va_de_hex("0x"), None);
    assert_eq!(intercept::va_de_hex(""), None);
    assert_eq!(intercept::va_de_hex("-1"), None);
    assert_eq!(intercept::va_de_hex("0x66a2f78 "), Some(0x66a2f78));
}

// ---------------------------------------------------------------------------
// 2. The short identifier of a hook
// ---------------------------------------------------------------------------

#[test]
fn the_short_id_is_the_last_part_of_the_go_name() {
    let o = objetivo(
        "google3/third_party/jetski/language_server/code_assist_client/codeassistclient.(*CodeAssistClient).GenerateContentFromAICode",
        intercept::OBSERVAR,
        0x66a2f78,
        32,
    );
    assert_eq!(o.id(), "GenerateContentFromAICode");
}

#[test]
fn the_short_id_of_a_name_without_a_dot_is_the_name() {
    let o = objetivo("main", intercept::OBSERVAR, 0x1000, 0);
    assert_eq!(o.id(), "main");
}

// ---------------------------------------------------------------------------
// 3. The JSON plan
// ---------------------------------------------------------------------------

#[test]
fn the_json_plan_carries_the_absolute_address_and_the_task() {
    let objs = vec![
        objetivo("pkg.Foo", intercept::OBSERVAR, 0x1000, 64),
        objetivo("pkg.getURL", intercept::SUSTITUIR_URL, 0x2000, 32),
    ];
    let p: Value = intercept::plan(&objs, 0x7f00_0000);
    assert_eq!(p["version"], 1);
    assert_eq!(p["modulo"], "liblanguage_server.so");
    assert_eq!(p["base"], 0x7f00_0000u64);

    let hooks = p["hooks"].as_array().expect("the hooks");
    assert_eq!(hooks.len(), 2);
    assert_eq!(hooks[0]["id"], "Foo");
    assert_eq!(hooks[0]["simbolo"], "pkg.Foo");
    assert_eq!(hooks[0]["tarea"], intercept::OBSERVAR);
    // The address of the ELF travels in HEX (as a string).
    assert_eq!(hooks[0]["va_elf"], "0x1000");
    assert_eq!(hooks[1]["va_elf"], "0x2000");
    // And the absolute one travels as a number.
    assert_eq!(hooks[1]["direccion"], 0x7f00_2000u64);
    assert_eq!(hooks[1]["bytes"], 32);
}

#[test]
fn the_plan_of_nothing_is_an_empty_plan() {
    let p: Value = intercept::plan(&[], 0);
    assert_eq!(p["hooks"].as_array().unwrap().len(), 0);
    assert_eq!(p["base"], 0);
}

#[test]
fn the_plan_of_a_hook_without_a_dot_still_has_an_id() {
    let p: Value = intercept::plan(&[objetivo("main", intercept::OBSERVAR, 0x10, 0)], 0);
    assert_eq!(p["hooks"][0]["id"], "main");
}

// ---------------------------------------------------------------------------
// 4. The text plan (the format that the payload reads)
// ---------------------------------------------------------------------------

#[test]
fn the_text_plan_is_tab_separated_and_ends_with_a_new_line() {
    let objs = vec![objetivo(
        "pkg.getURL",
        intercept::SUSTITUIR_URL,
        0x66a2f78,
        32,
    )];
    let t = intercept::plan_txt(&objs, "liblanguage_server.so");
    assert_eq!(
        t,
        "liblanguage_server.so\t0x66a2f78\tgetURL\tsustituir_url\n"
    );
    let lineas: Vec<&str> = t.lines().collect();
    assert_eq!(lineas.len(), 1);
    assert_eq!(lineas[0].split('\t').count(), 4, "four columns");
}

#[test]
fn the_text_plan_of_nothing_is_empty() {
    assert_eq!(intercept::plan_txt(&[], "mod.so"), "");
}

#[test]
fn the_text_plan_with_values_adds_the_fifth_column() {
    // MEASURED (2026-11-24): the payload reads the fifth column as the value
    // to return, in HEX (so the local secret does not travel in clear).
    let objs = vec![
        objetivo("pkg.getURL", intercept::SUSTITUIR_URL, 0x66a2728, 32),
        objetivo("pkg.observa", intercept::OBSERVAR, 0x66a2f78, 32),
    ];
    let t = intercept::plan_txt_con_valores(
        &objs,
        "liblanguage_server.so",
        &[("getURL".to_string(), "68747470".to_string())],
    );
    let lineas: Vec<&str> = t.lines().collect();
    assert_eq!(lineas.len(), 2);
    assert_eq!(
        lineas[0],
        "liblanguage_server.so\t0x66a2728\tgetURL\tsustituir_url\t68747470"
    );
    // The one that does NOT substitute has no fifth column.
    assert_eq!(
        lineas[1],
        "liblanguage_server.so\t0x66a2f78\tobserva\tobservar"
    );
}

#[test]
fn a_value_of_another_hook_is_ignored() {
    let objs = vec![objetivo("pkg.getURL", intercept::SUSTITUIR_URL, 0x10, 0)];
    let t =
        intercept::plan_txt_con_valores(&objs, "mod.so", &[("otro".to_string(), "00".to_string())]);
    assert_eq!(t, "mod.so\t0x10\tgetURL\tsustituir_url\n");
}

#[test]
fn the_address_of_the_plan_is_always_in_lowercase_hexadecimal() {
    let objs = vec![objetivo("pkg.Foo", intercept::OBSERVAR, 0xDEADBEEF, 0)];
    let t = intercept::plan_txt(&objs, "mod.so");
    assert!(
        t.contains("0xdeadbeef"),
        "the hexadecimal is lower case: {t}"
    );
    assert!(!t.contains("0xDEADBEEF"), "{t}");
}

// ---------------------------------------------------------------------------
// 5. The objectives: the table with the Go functions of the language server
// ---------------------------------------------------------------------------

#[test]
fn every_objective_is_a_function_of_the_language_server() {
    for (simbolo, tarea) in intercept::OBJETIVOS {
        assert!(
            simbolo.contains("jetski"),
            "the objective is not of the LS: {simbolo}"
        );
        assert!(
            *tarea == intercept::OBSERVAR || *tarea == intercept::SUSTITUIR_URL,
            "the task is not one of the two: {tarea}"
        );
    }
}

#[test]
fn exactly_one_objective_substitutes_the_return() {
    let que_sustituyen: Vec<&str> = intercept::OBJETIVOS
        .iter()
        .filter(|(_, tarea)| *tarea == intercept::SUSTITUIR_URL)
        .map(|(s, _)| *s)
        .collect();
    assert_eq!(
        que_sustituyen.len(),
        1,
        "only the URL is substituted: {que_sustituyen:?}"
    );
    assert!(
        que_sustituyen[0].ends_with("getAICodeURL"),
        "{que_sustituyen:?}"
    );
}

#[test]
fn the_generation_of_the_content_is_observed() {
    assert!(intercept::OBJETIVOS
        .iter()
        .any(|(s, _)| s.ends_with("(*CodeAssistClient).GenerateContentFromAICode")));
    assert!(intercept::OBJETIVOS
        .iter()
        .any(|(s, _)| s.ends_with("(*CodeAssistClient).StreamGenerateContentFromAICode")));
}

// ---------------------------------------------------------------------------
// 6. The resolver: what happens with a binary that is not a Go one
// ---------------------------------------------------------------------------

#[test]
fn a_binary_without_a_pclntab_fails_with_a_reason() {
    // MEASURED (2026-11-25): the resolver used to return the NUMBER of
    // functions as the offset and the plan was never written. Now it asks
    // for the offset and says what it could not find.
    let e = intercept::resolver(&[], 0).unwrap_err();
    assert!(
        e.contains("pclntab"),
        "the reason must say what failed: {e}"
    );
}

#[test]
fn a_binary_of_zeros_is_not_a_go_binary() {
    let datos = vec![0u8; 4096];
    let e = intercept::resolver(&datos, 0x1000).unwrap_err();
    assert!(
        e.contains("pclntab"),
        "the reason must say what failed: {e}"
    );
}

// ---------------------------------------------------------------------------
// 7. The paths of the plan
// ---------------------------------------------------------------------------

#[test]
fn the_plan_is_written_in_the_place_that_the_payload_reads() {
    // MEASURED (2026-11-23) in `crates/hooks-payload/src/plan.rs`.
    assert_eq!(
        intercept::RUTA_PLAN_PAYLOAD,
        "/data/local/tmp/megadaemon/hooks-plan.txt"
    );
    assert_eq!(intercept::RUTA_PLAN_EXTERNO, "agy/hooks-plan-externo.txt");
}
