// ! The self-tests of the gates: a gate that always passes is a BROKEN gate.
//!
// ! Each self-test builds a FIXTURE that the gate has to REJECT (and, when it
// ! can, one that it has to accept) and checks that the gate really says so.
// ! A gate that cannot fail is a gate that does not work.
//!
//! MEASURED (2026-12-03): the `ui-chromium` job was GREEN without validating
// ! anything (the same mistake, not repeated).

use crate::{
    arnes, diferencial, escapes, higiene, knobs, lang, lex, mod_duplicados, nativo, propietario,
    secretos, sintaxis, tests_vivos, ui, unsafe_gate, yaml,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

// / A temporary directory for the fixtures.
fn tmp(nombre: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("md-selftest-{}-{}", std::process::id(), nombre));
    let _ = fs::remove_dir_all(&base);
    let _ = fs::create_dir_all(&base);
    base
}

/// Writes a file (creating its directory).
fn escribe(base: &Path, rel: &str, texto: &str) {
    let ruta = base.join(rel);
    if let Some(p) = ruta.parent() {
        let _ = fs::create_dir_all(p);
    }
    let _ = fs::write(ruta, texto);
}

// / The self-test of one gate: (name, ok).
pub fn todos(real: &Path) -> Vec<(&'static str, bool)> {
    let mut out: Vec<(&'static str, bool)> = Vec::new();

    // --- the lexer ---------------------------------------------------------
    out.push(("lex", lex::self_test()));

    // --- the escapes: a NEW escape has to be REJECTED ---------------------
    {
        let raiz = tmp("escapes");
        escribe(
            &raiz,
            "rust-core/src/nuevo.rs",
            "#[allow(dead_code)]\nfn sin_llamar() {}\n",
        );
        // Without a ceiling the escape is a NEW one: the gate has to fail.
        let rc = escapes::cmd(&[], &raiz);
        out.push(("escapes-rechaza", rc == ExitCode::from(1)));
        // With the ceiling of that file the SAME tree has to pass.
        escribe(
            &raiz,
            "tools/escapes-ceiling.tsv",
            "# the ceiling\nrust-core/src/nuevo.rs\t1\n",
        );
        let rc = escapes::cmd(&[], &raiz);
        out.push(("escapes-acepta", rc == ExitCode::SUCCESS));
        // A ceiling that is TOO BIG does not break the build: the gate says
        // that it can go down.
        escribe(
            &raiz,
            "tools/escapes-ceiling.tsv",
            "# the ceiling\nrust-core/src/nuevo.rs\t5\n",
        );
        let rc = escapes::cmd(&[], &raiz);
        out.push(("escapes-techo-alto", rc == ExitCode::SUCCESS));
    }

    // --- the gate of the secrets -------------------------------------------
    out.push(("secretos", secretos::self_test()));

    // --- the linter of the workflows ---------------------------------------
    out.push(("yaml", yaml::self_test()));

    // --- the UI: a duplicated id and a broken data-goto -------------------
    {
        let raiz = tmp("ui");
        escribe(
            &raiz,
            "web/cockpit_v2.html",
            "<html><body><section class=\"view\" id=\"view-a\"></section>\
             <section class=\"view\" id=\"view-a\"></section>\
             <button class=\"subnav__btn\" data-view=\"a\" id=\"b1\"></button>\
             <button class=\"tabbar__btn\" data-section=\"s\" id=\"t1\"></button>\
             <button data-goto=\"zz\"></button></body></html>",
        );
        let rc = ui::cmd(&[], &raiz);
        out.push(("ui", rc == ExitCode::from(1)));
        // The same UI without the problems must pass.
        let raiz_ok = tmp("ui-ok");
        escribe(
            &raiz_ok,
            "web/cockpit_v2.html",
            "<html><body><section class=\"view\" id=\"view-a\"></section>\
             <button class=\"subnav__btn\" data-view=\"a\" id=\"b1\"></button>\
             <button class=\"tabbar__btn\" data-section=\"s\" id=\"t1\"></button>\
             </body></html>",
        );
        let rc = ui::cmd(&[], &raiz_ok);
        out.push(("ui-acepta", rc == ExitCode::SUCCESS));
    }

    // --- the nativization: a shell that grows past its ceiling ------------
    {
        let raiz = tmp("nativo");
        escribe(&raiz, "deploy/x.sh", "a\nb\nc\n");
        escribe(
            &raiz,
            "tools/nativo-allowlist.txt",
            "deploy/x.sh|1|pendiente|PRUEBA\n",
        );
        let rc = nativo::cmd(&[], &raiz);
        out.push(("nativo", rc == ExitCode::from(1)));
        // The same shell with the ceiling in its place passes.
        let raiz_ok = tmp("nativo-ok");
        escribe(&raiz_ok, "deploy/x.sh", "a\n");
        escribe(
            &raiz_ok,
            "tools/nativo-allowlist.txt",
            "deploy/x.sh|9|pendiente|PRUEBA\n",
        );
        let rc = nativo::cmd(&[], &raiz_ok);
        out.push(("nativo-acepta", rc == ExitCode::SUCCESS));
    }

    // --- the differential gate: a body that is NOT the original is REJECTED
    //
    // MEASURED (2026-12-18): the gate that admits the bodies of the parasite
    // has to have teeth: it runs the original and the Rust body with the same
    // fake inputs and compares them byte by byte.
    out.push(("diferencial", diferencial::self_test()));

    // --- the unsafe ratchet: a file that grows past its ceiling -----------
    {
        let raiz = tmp("unsafe");
        escribe(
            &raiz,
            "rust-core/src/x.rs",
            "fn f() { unsafe { let p = 1; } }\n",
        );
        escribe(
            &raiz,
            "tools/unsafe-ceiling.tsv",
            "rust-core/src/x.rs\t0\tdueño\n",
        );
        let rc = unsafe_gate::cmd(&[], &raiz);
        out.push(("unsafe", rc == ExitCode::from(1)));
        let raiz_ok = tmp("unsafe-ok");
        escribe(
            &raiz_ok,
            "rust-core/src/x.rs",
            "fn f() { unsafe { let p = 1; } }\n",
        );
        escribe(
            &raiz_ok,
            "tools/unsafe-ceiling.tsv",
            "rust-core/src/x.rs\t9\tdueño\n",
        );
        let rc = unsafe_gate::cmd(&[], &raiz_ok);
        out.push(("unsafe-acepta", rc == ExitCode::SUCCESS));
    }

    // --- the harness: a copy of a module that uses crate:: ----------------
    {
        let raiz = tmp("arnes");
        escribe(
            &raiz,
            "rust-core/tests/t.rs",
            "#[path = \"../src/m.rs\"]\nmod m;\n",
        );
        escribe(&raiz, "rust-core/src/m.rs", "fn f() { crate::algo(); }\n");
        let rc = arnes::cmd(&[], &raiz);
        out.push(("arnes", rc == ExitCode::from(1)));
    }

    // --- the syntax: a file that does not parse ---------------------------
    {
        let raiz = tmp("sintaxis");
        escribe(&raiz, "roto.rs", "fn f( { }\n");
        let rc = sintaxis::cmd(&[], &raiz);
        out.push(("sintaxis", rc == ExitCode::from(1)));
    }

    // --- the type bank: the stubs have to be there ------------------------
    {
        let banco = real.join("tools").join("banco-tipos");
        let ok = banco.join("banco.rs").exists()
            && banco.join("libloading_stub.rs").exists()
            && banco.join("serde_stub.rs").exists()
            && banco.join("serde_derive_stub.rs").exists();
        out.push(("tipos", ok));
    }

    // --- the intellectual property: a literal copy is caught ---------------
    {
        let raiz = tmp("propietario");
        let nuestro = raiz.join("nuestro");
        let terceros = raiz.join("terceros");
        let bloque: String = (0..14)
            .map(|i| "    let valor".to_string() + &i.to_string() + " = " + &i.to_string() + ";\n")
            .collect();
        escribe(
            &nuestro,
            "codigo.rs",
            &("fn principal() {\n".to_string() + &bloque + "}\n"),
        );
        escribe(
            &terceros,
            "copia.rs",
            &("fn principal() {\n".to_string() + &bloque + "}\n"),
        );
        let h = propietario::copias(&nuestro, &terceros);
        out.push(("propietario", !h.is_empty()));
    }

    // --- the intellectual property: the marker in CODE is caught ----------
    // The marker is composed at compile time, so this file does not contain
    // the literal: the self-test uses the constant of the gate (which is the
    // same value at runtime) to build the fixture.
    {
        let m = propietario::MARCADOR_UPSTREAM;
        let comentario = format!("// {:?}", m);
        let codigo = format!("const X: &str = {:?};", m);
        let texto = format!("{}\n{}\n", comentario, codigo);
        let lineas = propietario::menciones_en_codigo(&texto);
        // The comment is attribution (legitimate); the code is a copy.
        out.push(("propietario-marca", lineas == vec![2]));
    }

    // --- the hygiene: a module declared twice and one undeclared ---------
    out.push(("higiene", higiene::self_test()));

    // --- the live tests: a crate whose tests are all commented out --------
    // MEASURED (2026-12-06): 318 tests in 13 crates were left commented out
    // by a copy and nobody noticed: the gate has to FIND that.
    out.push(("tests-vivos", tests_vivos::self_test()));

    // --- the knobs: a documented knob that nobody reads ------------------
    out.push(("knobs", knobs::self_test()));

    // --- the meters: the counters of the unsafe directive ------------------
    {
        let codigo = lex::sin_comentarios(
            "unsafe { } unsafe fn f() {} unsafe impl T {} x.transmute::<u8>(y)",
        );
        let ok = lex::cuenta_bloques_unsafe(&codigo) == 1
            && lex::cuenta_unsafe_fn(&codigo) == 1
            && lex::cuenta_unsafe_impl(&codigo) == 1
            && lex::cuenta_transmute(&codigo) == 1;
        out.push(("medir", ok));
    }

    // --- the language: Spanish comments and British spellings ---------------
    // MEASURED (2026-12-04, the boss): "convert ALL to American English ...
    // massively improve the gate". A gate that always passes is a broken
    // gate: this proves the detector still finds what it has to find.
    {
        let es = lang::detectar("/// el fichero está en la carpeta del móvil");
        let en = lang::detectar("/// this is the file that we read every day");
        out.push(("lang-espanol", es == lang::Idioma::Es && en == lang::Idioma::En));

        // MEASURED (2026-12-07): the two texts were THE SAME STRING, so the
        // test could never pass (`br.len() == 3 && us.is_empty()` is a
        // contradiction) and the British word it looked for was the American
        // one.
        //
        // The British words are built with `concat!` so the gate does not
        // accuse ITSELF of them (the same trick as the markers of the
        // private keys in `secretos.rs`).
        let br = lang::britanismos(&format!(
            "/// The {} of the {} is {}.",
            concat!("col", "our"),
            concat!("beha", "viour"),
            concat!("analy", "sed"),
        ));
        let us = lang::britanismos("/// The color of the behavior is analyzed.");
        out.push((
            "lang-britanico",
            br.len() == 3 && us.is_empty() && br.iter().any(|(_, _, a)| *a == "color"),
        ));

        // A word that CONTAINS the British one is not a finding (the
        // boundary keeps the false positives away).
        let dentro = lang::britanismos(&format!(
            "/// {} and behaviorism are fine.",
            concat!("colo", "urful")
        ));
        out.push(("lang-britanico-limite", dentro.is_empty()));

        // Exact 1-based line numbers across lifetimes, raw strings, and CRLF.
        let tricky = "fn a() -> &'static str {\r\n    let _ = r#\"// fake\"#;\r\n    \"x\"\r\n}\r\n/// line five\r\n";
        let comments = lang::comentarios_rust(tricky);
        out.push((
            "lang-lineas-rust",
            comments.len() == 1 && comments[0] == (5, "line five".to_string()),
        ));

        // UTF-8 shell comments must not panic or mis-slice.
        let sh = "echo \"café\" # comentario en español\n";
        let sh_comments = lang::comentarios_shell(sh);
        out.push((
            "lang-hash-utf8",
            sh_comments.len() == 1 && sh_comments[0].0 == 1,
        ));
    }

    // --- integrated English audit & identifier detection --------------------
    {
        let es_id = !crate::audit_en::spanish_words_in_ident("leer_fichero_movil").is_empty();
        let en_id = crate::audit_en::spanish_words_in_ident("read_config_file").is_empty();
        out.push(("audit-en-idents", es_id && en_id));
    }

    // --- the duplicate modules: two 'mod' at the same level have to be REJECTED
    {
        let raiz = tmp("mod-duplicados");
        escribe(
            &raiz,
            "a.rs",
            "mod tests {\n}\n\n#[cfg(test)]\nmod tests {\n}\n",
        );
        let rc = mod_duplicados::cmd(&[], &raiz);
        out.push(("mod-duplicados-rechaza", rc == ExitCode::from(1)));
        // The same name in TWO files, or nested inside another, is NOT a duplicate.
        let bien = tmp("mod-duplicados-acepta");
        escribe(&bien, "a.rs", "mod tests {\n}\n");
        escribe(&bien, "b.rs", "mod tests {\n}\n");
        escribe(&bien, "c.rs", "mod fuera {\n    mod tests {\n    }\n}\n");
        let rc = mod_duplicados::cmd(&[], &bien);
        out.push(("mod-duplicados-acepta", rc == ExitCode::SUCCESS));
    }

    out
}

/// The command: `md-gates self-test`.
pub fn cmd(_args: &[String], _raiz: &Path) -> ExitCode {
    let todos = todos(_raiz);
    let mut fallos = 0usize;
    for (nombre, ok) in &todos {
        if *ok {
            println!("::notice::self-test {}: OK", nombre);
        } else {
            println!(
                "::error::self-test {}: FALLA (el gate no ve el problema)",
                nombre
            );
            fallos += 1;
        }
    }
    if fallos > 0 {
        println!(
            "SELF-TEST ROTO: {} gate(s) no ven su propio problema",
            fallos
        );
        return ExitCode::from(1);
    }
    println!("::notice::self-test: {} gate(s) con dientes", todos.len());
    ExitCode::SUCCESS
}
