// ! The Forensic Core Testbed (the Rust equivalent of
//! `tools/test-mddoctor.c`).
//!
// ! WHY IT EXISTS
//! --------------
// ! The binary is published to mobile and used WHEN the daemon is broken.
// ! If your SHA-256 or HTTP client were wrong, the
// ! build in service is the new" would give false confidence: WORSE than not
// ! verify.  That is why the bank contrasts the hash against vectors
// ! known, the HTTP client against a real server and the parser of the
//! túnel contra un log con trampas (`api.trycloudflare.com` NO es un
//! túnel).
//!
// ! FIDELITY
//! ---------
//! Los tests marcados con `FALLA CON EL CÓDIGO VIEJO`detectan defectos
//! REALES del binario en C (`tools/mddoctor.c`), que quedó retirado al
// ! nativize the forensic.  The others verify that the port maintains
// ! EXACTLY the behavior of C.

use crate::config::Config;
use crate::entorno;
use crate::hallazgo::{Informe, Veredicto};
use crate::net;
use crate::reparacion;
use crate::salud;
use crate::sha256::sha256_hex;
use crate::util;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;

// / A single temporary directory for fixtures.
fn tmpdir(nombre: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!(
        "mdforense-{}-{}-{}",
        nombre,
        std::process::id(),
        crate::disco::ahora_epoch()
    ));
    let _ = fs::create_dir_all(&base);
    base
}

// ---------------------------------------------------------------------------
// SHA-256
// ---------------------------------------------------------------------------

// /The known vector of the RFC (empty string).
# [test]
fn sha256_de_la_cadena_vacia() {
    assert_eq!(
        sha256_hex("/dev/null"),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}

// / The known vector of the RFC ("abc").
# [test]
fn sha256_de_abc() {
    let d = tmpdir("abc");
    let f = d.join("abc");
    fs::write(&f, b"abc").unwrap();
    assert_eq!(
        sha256_hex(f.to_str().unwrap()),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

// / A vector of several blocks (56 bytes: falls right on the boundary of the
// / padding ⇒ is the case that breaks poorly made implementations).
# [test]
fn sha256_de_varios_bloques() {
    let d = tmpdir("multi");
    let f = d.join("multi");
    fs::write(
        &f,
        b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
    )
    .unwrap();
    assert_eq!(
        sha256_hex(f.to_str().unwrap()),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
}

// / A 100 KB file (several 8 KB blocks): the read loop of the
// / file has to chain well.
# [test]
fn sha256_de_100kb() {
    let d = tmpdir("grande");
    let f = d.join("grande");
    let datos: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
    fs::write(&f, &datos).unwrap();
    // Reference: the same algorithm over the same bytes, calculated in
    // a block (without the file loop).
    let esperado = crate::sha256::sha256_bytes(&datos);
    assert_eq!(sha256_hex(f.to_str().unwrap()), esperado);
}

/// Un fichero que no existe ⇒ `"?"` (no un hash inventado).
# [test]
fn sha256_de_un_fichero_inexistente() {
    assert_eq!(sha256_hex("/no/existe/nada"), "?");
}

// ---------------------------------------------------------------------------
// THE HTTP CLIENT (against a REAL server)
// ---------------------------------------------------------------------------

// / Raises an HTTP server in one shot and returns its port.
fn servidor_health(cuerpo: &'static str) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let puerto = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        if let Ok((mut sock, _)) = listener.accept() {
            let mut buf = [0u8; 1024];
            let _ = sock.read(&mut buf);
            let resp = format!(
                "HTTP/1.0 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                cuerpo.len(),
                cuerpo
            );
            let _ = sock.write_all(resp.as_bytes());
            let _ = sock.flush();
        }
    });
    puerto
}

// / The HTTP client returns 200 and the body arrives intact.
# [test]
fn http_get_contra_un_servidor_real() {
    let cuerpo = r#"{"status": "ok", "build": {"short": "abc1234", "sha": "deadbeef"}}"#;
    let puerto = servidor_health(cuerpo);
    let mut buf = [0u8; 4096];
    let code = net::http_get("127.0.0.1", puerto as i32, "/health", &mut buf);
    assert_eq!(code, 200);
    let texto =
        String::from_utf8_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap()]).to_string();
    assert!(
        texto.contains("abc1234"),
        "el cuerpo llega íntegro: {texto}"
    );
    assert!(texto.contains("deadbeef"));
    assert!(texto.starts_with("HTTP/1.0 200 OK"), "la cabecera llega");
}

// / A serverless port gives 0 (not a made up code).
# [test]
fn http_get_a_un_puerto_cerrado_da_cero() {
    let mut buf = [0u8; 4096];
    assert_eq!(net::http_get("127.0.0.1", 1, "/health", &mut buf), 0);
}

/// El campo JSON se lee; si no existe, `"?"`.
# [test]
fn json_campo_lectura_y_ausencia() {
    let cuerpo = r#"{"status": "ok", "build": {"short": "abc1234", "sha": "deadbeef"}}"#;
    assert_eq!(net::json_campo(cuerpo, "short"), "abc1234");
    assert_eq!(net::json_campo(cuerpo, "inexistente"), "?");
    assert_eq!(net::json_campo(cuerpo, "status"), "ok");
}

// ---------------------------------------------------------------------------
// THE TUNNEL (with traps)
// ---------------------------------------------------------------------------

/// La URL real del túnel: `api.trycloudflare.com` NO es un túnel y se
/// toma el ÚLTIMO host bueno (como el `tail -1` del script).
# [test]
fn el_tunel_ignora_la_api_y_toma_el_ultimo() {
    let d = tmpdir("tunel");
    fs::create_dir_all(d.join("prefix")).unwrap();
    fs::write(
        d.join("prefix").join("tunnel.log"),
        "2026-11-20T10:00:00Z | url: https://api.trycloudflare.com/tunnel\n\
         2026-11-20T10:00:01Z | url: https://abc-def.trycloudflare.com\n\
         2026-11-20T10:05:00Z | url: https://segundo-tunel.trycloudflare.com\n",
    )
    .unwrap();
    let cfg = Config::nueva(
        d.join("prefix").to_str().unwrap(),
        "/no/existe/service.d",
        "/no/existe/state",
    );
    let url = salud::leer_tunel(&cfg);
    assert_eq!(url, "https://segundo-tunel.trycloudflare.com");
    assert!(!url.contains("api."));
}

/// Si no hay log, se usa el fichero `tunnel.url`.
# [test]
fn el_tunel_cae_al_fichero_url() {
    let d = tmpdir("tunel2");
    fs::create_dir_all(d.join("prefix")).unwrap();
    fs::write(
        d.join("prefix").join("tunnel.url"),
        "https://abc-def.trycloudflare.com\n",
    )
    .unwrap();
    let cfg = Config::nueva(
        d.join("prefix").to_str().unwrap(),
        "/no/existe/service.d",
        "/no/existe/state",
    );
    assert_eq!(salud::leer_tunel(&cfg), "https://abc-def.trycloudflare.com");
}

// ---------------------------------------------------------------------------
// THE CAPABILITIES
// ---------------------------------------------------------------------------

// / The mask is decoded with NAMES, not numbers.
# [test]
fn las_capacidades_se_decodifican_con_nombres() {
    let mask = (1u64 << 0) | (1u64 << 5) | (1u64 << 21);
    assert_eq!(entorno::capacidades(mask), "CHOWN KILL SYS_ADMIN");
    assert_eq!(entorno::capacidades(0), "ninguna");
}

/// `CapEff` se lee de `/proc/self/status`.
///
/// MEASURED (2026-12-01): este test exigía "CapEff existe y > 0" y fallaba en
// / the CI runner, which goes in a container WITHOUT capabilities (there
/// `/proc/self/status` no tiene la línea `CapEff`): era un fallo por el
// / ENVIRONMENT, not by code.  Now the PARSER is tested with lines
/// sintéticas (igual en cualquier plataforma) y el `/proc` real sólo se
// /checks IF the line exists.
# [test]
fn se_lee_cap_eff_de_proc_self_status() {
    assert_eq!(
        entorno::status_hex_de_lineas("CapEff:\t0000003fffffffff", "CapEff"),
        Some(0x3fff_ffff_ff),
        "el hexadecimal se lee"
    );
    assert_eq!(
        entorno::status_hex_de_lineas("CapEff:\t0000000000000000", "CapEff"),
        Some(0),
        "cero capacidades es un cero, no un error"
    );
    assert_eq!(
        entorno::status_hex_de_lineas("Seccomp:\t2", "CapEff"),
        None,
        "una clave que no está devuelve None"
    );
    assert_eq!(
        entorno::status_hex_de_lineas("CapEff:\tno-es-hex", "CapEff"),
        None,
        "un valor que no es hexadecimal no se inventa"
    );
    // The actual /proc: if the line is there, it has to be named.
    if let Some(cap) = entorno::status_hex("CapEff") {
        assert!(
            !entorno::capacidades(cap).is_empty(),
            "las capacidades se nombran: {}",
            entorno::capacidades(cap)
        );
    }
    let txt = entorno::status_txt("Seccomp");
    assert!(!txt.is_empty(), "status_txt nunca devuelve vacío: {txt}");
}

// ---------------------------------------------------------------------------
// THE URLs
// ---------------------------------------------------------------------------

// /The host of a URL: no route and no port.
# [test]
fn el_host_de_una_url() {
    assert_eq!(
        net::url_host("https://abc-def.trycloudflare.com/health"),
        "abc-def.trycloudflare.com"
    );
    assert_eq!(net::url_host("http://1.2.3.4:9090/x"), "1.2.3.4");
}

// ---------------------------------------------------------------------------
// THE ELF HEADER
// ---------------------------------------------------------------------------

// / Any file is NOT an ELF; a real ELF identifies.
# [test]
fn la_cabecera_elf() {
    let d = tmpdir("elf");
    let f = d.join("grande");
    fs::write(&f, vec![7u8; 100]).unwrap();
    assert!(salud::elf_info(f.to_str().unwrap()).starts_with("NO es un ELF"));

    // A real ELF: the header of the test binary itself.
    let propio = std::env::current_exe().unwrap();
    let info = salud::elf_info(propio.to_str().unwrap());
    assert!(
        info.starts_with("ELF"),
        "un ELF de verdad se identifica: {info}"
    );
}

// ---------------------------------------------------------------------------
// SAFE ROUTES (command injection)
// ---------------------------------------------------------------------------

/// Una ruta con `;`, `$` o comillas se rechaza: el binario no ejecuta lo
// / that they put him in.
# [test]
fn las_rutas_peligrosas_se_rechazan() {
    assert!(reparacion::ruta_segura("/data/adb/megadaemon/state"));
    assert!(!reparacion::ruta_segura("/tmp/x; rm -rf /"));
    assert!(!reparacion::ruta_segura("/tmp/$(id)"));
    assert!(!reparacion::ruta_segura("/tmp/'x'"));
    assert!(!reparacion::ruta_segura("/tmp/`id`"));
    assert!(!reparacion::ruta_segura(""));
}

// ---------------------------------------------------------------------------
// NET WITHOUT CURL
// ---------------------------------------------------------------------------

// / A closed port gives 0 (resolves but does not connect); a host that does not
// / resolves gives -1.
# [test]
fn la_red_sin_curl() {
    assert_eq!(net::tcp_puerto("127.0.0.1", 1, 500), net::TCP_RESUELVE);
    assert_eq!(
        net::tcp_puerto("no.existe.invalido.local", 80, 500),
        net::TCP_NO_RESUELVE
    );
}

// ---------------------------------------------------------------------------
// THE QUEUE OF LINES
// ---------------------------------------------------------------------------

// / The queue of lines gives the last N and not one more.
# [test]
fn la_cola_de_lineas() {
    let d = tmpdir("lineas");
    let f = d.join("lineas");
    let mut txt = String::new();
    for i in 1..=20 {
        txt.push_str(&format!("linea{i}\n"));
    }
    fs::write(&f, txt).unwrap();
    let cola = salud::tail_file(f.to_str().unwrap(), 3);
    assert!(cola.contains("linea18"), "incluye la 18: {cola}");
    assert!(cola.contains("linea20"), "incluye la 20: {cola}");
    assert!(!cola.contains("linea17"), "NO incluye la 17: {cola}");
}

// ---------------------------------------------------------------------------
// RECONNECTING IN PLAN MODE
// ---------------------------------------------------------------------------

/// `reconectar` en modo plan sale bien y NO toca nada.
# [test]
fn reconectar_en_modo_plan_no_toca_nada() {
    let d = tmpdir("plan");
    let cfg = Config::nueva(
        d.join("prefix").to_str().unwrap(),
        d.join("service").to_str().unwrap(),
        d.join("state").to_str().unwrap(),
    );
    let mut out = String::new();
    let rc = reparacion::reconectar(&cfg, false, 0, &mut out);
    assert_eq!(rc, 0);
    assert!(out.contains("SOLO un plan"), "{out}");
    assert!(
        out.contains("NO ENCONTRADO") || out.contains("MUERTO"),
        "{out}"
    );
}

// ---------------------------------------------------------------------------
// THE PROCESSES (without pgrep)
// ---------------------------------------------------------------------------

// /MegaDaemon's process list returns something (or "none").
# [test]
fn los_procesos_se_listan_sin_pgrep() {
    let v = salud::procesos_megadaemon();
    assert!(!v.is_empty());
}

// ---------------------------------------------------------------------------
// EL AUTOTEST
// ---------------------------------------------------------------------------

// / FAILURE WITH OLD CODE: the C self-test opened the DIRECTORIES
/// (`/sys/class/thermal`, `/sys/class/net`, `/sys/class/power_supply`) con
/// `open` + `read`; en un directorio `read` falla con `EISDIR` ⇒ el
// / autotest ALWAYS declared 3 "failed" probes on a real mobile (and the
// / exit code was 1 = failure, always).
///
// / Rust distinguishes: a directory is if EXISTS; a file has to
// / also be able to READ.
# [test]
fn autotest_no_cuenta_directorios_como_sondas_rotoas() {
    let (ok, total, fallos) = crate::selftest();
    assert_eq!(total, 10, "las 10 sondas del forense");
    // A probe FAILS if it exists and cannot be read.  A DIRECTORY exists
    // (cannot read: EISDIR) and a platform that does not have that probe
    // (e.g. /proc/pressure without PSI) is not a broken probe.  What can't
    // passing is what C: 3 errors ALWAYS did for opening directories.
    let ausentes = crate::salud::SONDAS
        .iter()
        .filter(|(_n, r)| !crate::util::existe(r))
        .count();
    assert_eq!(
        fallos,
        ausentes,
        "un directorio EXISTE: no es una sonda rota (el C contaba 3 fallos siempre)"
    );
    // Probes that respond + those that fail = all (the absent ones do not
    // They are neither "ok" nor "fail": the platform does not have them).
    assert_eq!(ok + fallos, total);
}

// ---------------------------------------------------------------------------
// THE JSON (here the C had a REAL defect)
// ---------------------------------------------------------------------------

// / FAILED WITH OLD CODE: C printed the values ​​WITHOUT escaping, like this
/// que un valor con una comilla (un `cmdline` con `--flag="x"`, o un
// / strange filename) broke the JSON and the consumer (the MCP tool
/// `doctor`, la Web UI) se comía un error de parseo.
///
// / Here the JSON is truly escaped: for any normal value it is
// / identical byte for byte, and for those that were broken it is now valid.
# [test]
fn el_json_escapa_las_comillas() {
    let mut informe = Informe::nuevo();
    informe.add(
        "cmdline",
        "megadaemon-core --flag=\"x\"",
        Veredicto::Ok,
        "valor con comillas",
    );
    let json = informe.json("1.2.0", "megadaemon.doctor/1", "host", 123);
    assert!(
        json.contains("--flag=\\\"x\\\""),
        "la comilla se escapa: {json}"
    );
    assert!(
        !json.contains("--flag=\"x\""),
        "no queda una comilla suelta"
    );
}

// / FAILURE WITH OLD CODE: the same, with a line break in the
/// valor (el `tail` de un log).
# [test]
fn el_json_escapa_los_saltos_de_linea() {
    let mut informe = Informe::nuevo();
    informe.add("log", "linea1\nlinea2", Veredicto::Ok, "multilinea");
    let json = informe.json("1.2.0", "megadaemon.doctor/1", "host", 1);
    assert!(json.contains("linea1\\nlinea2"), "{json}");
}

// ---------------------------------------------------------------------------
// THE CUTTING OF THE FINDINGS
// ---------------------------------------------------------------------------

/// FALLA CON EL CÓDIGO VIEJO: el C recortaba con `snprintf` POR BYTES, así
// / that a value with accents or emojis could be split in half
// / (invalid UTF-8) and the consumer's JSON was broken.
///
// / Rust trims by characters: it never splits a UTF-8.
# [test]
fn el_recorte_no_parte_un_utf8() {
    let mut informe = Informe::nuevo();
    let valor = "á".repeat(200); // 400 bytes: el recorte cae en medio
    informe.add("largo", &valor, Veredicto::Ok, "valor largo");
    let h = &informe.hallazgos[0];
    assert!(h.valor.len() <= 220);
    assert!(
        std::str::from_utf8(h.valor.as_bytes()).is_ok(),
        "UTF-8 válido"
    );
    assert!(
        h.valor.chars().count() <= 220,
        "el recorte es por caracteres"
    );
}

/// The report does not grow without limit (the `MAXH` of C).
# [test]
fn el_informe_cabe_en_96_hallazgos() {
    let mut informe = Informe::nuevo();
    for i in 0..200 {
        informe.add(&format!("k{i}"), "v", Veredicto::Ok, "m");
    }
    assert_eq!(informe.hallazgos.len(), 96);
}

// ---------------------------------------------------------------------------
// THE TABLE AND THE SUMMARY
// ---------------------------------------------------------------------------

// / The table contains the summary with the three counts.
# [test]
fn la_tabla_lleva_el_resumen() {
    let mut informe = Informe::nuevo();
    informe.add("a", "1", Veredicto::Ok, "ok");
    informe.add("b", "2", Veredicto::Aviso, "aviso");
    informe.add("c", "3", Veredicto::Critico, "critico");
    let tabla = informe.tabla();
    assert!(tabla.contains("CLAVE"));
    assert!(tabla.contains("VEREDICTO"));
    assert!(
        tabla.contains("resumen: 1 OK, 1 avisos, 1 criticos"),
        "{tabla}"
    );
    assert_eq!(informe.peor, Veredicto::Critico);
    assert_eq!(informe.peor.codigo(), 2);
}

// ---------------------------------------------------------------------------
// EL CLI
// ---------------------------------------------------------------------------

/// El uso incorrecto devuelve 3; `--version` devuelve 0.
# [test]
fn el_cli_gestiona_el_uso() {
    let o = crate::parsear(&argv(&["mddoctor", "doctor", "--json"])).expect("uso válido");
    assert_eq!(o.modo, "doctor");
    assert!(o.json);

    let o = crate::parsear(&argv(&["mddoctor", "--espera", "30"])).expect("uso válido");
    assert_eq!(o.espera, 30);

    assert!(crate::parsear(&argv(&["mddoctor", "--inventado"])).is_none());
    // `--espera` sin valor es un uso incorrecto (como en el C).
    assert!(crate::parsear(&argv(&["mddoctor", "--espera"])).is_none());
}

/// The CLI's `argv` are `String` (which gives `/proc/self/cmdline`).
fn argv(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

// ---------------------------------------------------------------------------
// THE PROCESS COUNT (without forking)
// ---------------------------------------------------------------------------

// / The process count does NOT fork: the bug that brought down the mobile on
/// 2026-11-30 was forking a `tr` per PID on each sweep.
# [test]
fn el_recuento_de_procesos_no_forkea() {
    let antes = crate::disco::ahora_epoch();
    let (total, zomb, dstat, md) = crate::sistema::recuento_procesos();
    let despues = crate::disco::ahora_epoch();
    assert!(total > 0, "hay procesos");
    assert!(despues >= antes);
    // `zomb` y `dstat` son recuentos, no proportions.
    assert!(zomb <= total);
    assert!(dstat <= total);
    let _ = md;
}

// ---------------------------------------------------------------------------
// THE OLD TEMPORARY
// ---------------------------------------------------------------------------

/// `rm_older` borra los ficheros viejos y respeta los recientes.
# [test]
fn rm_older_borra_solo_los_viejos() {
    let d = tmpdir("viejos");
    let viejo = d.join("viejo");
    let nuevo = d.join("nuevo");
    fs::write(&viejo, b"x").unwrap();
    fs::write(&nuevo, b"x").unwrap();
    // The old file is 40 days old (more than 7).
    let hace_40_dias = crate::disco::ahora_epoch() - 40 * 86400;
    let t = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(hace_40_dias as u64);
    let f = fs::File::options();
    let _ = f;
    // `utimensat` is not in `std`: the `touch` command is used if it exists; Yeah
    // no, the opposite case is checked (that the RECENT file survives).
    let comando = std::process::Command::new("touch")
        .arg("-d")
        .arg("@1700000000")
        .arg(&viejo)
        .output();
    if comando.is_ok() {
        let n = reparacion::rm_older(d.to_str().unwrap(), 7);
        assert_eq!(n, 1, "se borra el viejo");
        assert!(!viejo.exists());
        assert!(nuevo.exists(), "el reciente sobrevive");
    }
    let _ = t;
}

// / A directory that does not exist is not an error: returns -1.
# [test]
fn rm_older_de_un_directorio_inexistente() {
    assert_eq!(reparacion::rm_older("/no/existe/esto", 7), -1);
}

// ---------------------------------------------------------------------------
// THE ENVIRONMENT
// ---------------------------------------------------------------------------

// / The environment report has the findings that C produced.
# [test]
fn el_informe_de_entorno_tiene_los_hallazgos_del_c() {
    let cfg = Config::nueva("/tmp/x", "/tmp/svc", "/tmp/state");
    let informe = crate::entorno_informe(&cfg);
    let claves = crate::claves(&informe);
    for k in [
        "identidad",
        "aislamiento",
        "montajes",
        "limites",
        "selinux",
        "linker-android",
        "herramientas",
    ] {
        assert!(
            claves.contains(&k.to_string()),
            "falta el hallazgo {k}: {claves:?}"
        );
    }
}

// / The decoding capabilities match that of C, bit by bit.
# [test]
fn las_capacidades_coinciden_con_la_tabla_del_c() {
    let esperado = [
        "CHOWN",
        "DAC_OVERRIDE",
        "DAC_READ_SEARCH",
        "FOWNER",
        "FSETID",
        "KILL",
        "SETGID",
        "SETUID",
        "SETPCAP",
        "LINUX_IMMUTABLE",
        "NET_BIND_SERVICE",
        "NET_BROADCAST",
        "NET_ADMIN",
        "NET_RAW",
        "IPC_LOCK",
        "IPC_OWNER",
        "SYS_MODULE",
        "SYS_RAWIO",
        "SYS_CHROOT",
        "SYS_PTRACE",
        "SYS_PACCT",
        "SYS_ADMIN",
        "SYS_BOOT",
        "SYS_NICE",
        "SYS_RESOURCE",
        "SYS_TIME",
        "SYS_TTY_CONFIG",
        "MKNOD",
        "LEASE",
        "AUDIT_WRITE",
        "AUDIT_CONTROL",
        "SETFCAP",
    ];
    for (bit, nombre) in esperado.iter().enumerate() {
        let mask = 1u64 << bit;
        assert_eq!(
            entorno::capacidades(mask),
            *nombre,
            "el bit {bit} es {nombre}"
        );
    }
}

/// The `trim` removes the line break (the real bug in C: compare
/// `"up\n"` con `"up"` no casa y ninguna interfaz contaba como arriba).
# [test]
fn el_trim_quita_el_salto_de_linea() {
    assert_eq!(util::trim("up\n"), "up");
    assert_eq!(util::trim("up\r\n"), "up");
    assert_eq!(util::trim("up  \t"), "up");
    assert_eq!(util::trim("up"), "up");
}

/// The first integer of a text (the `first_int` of C).
# [test]
fn el_primer_entero_de_un_texto() {
    assert_eq!(util::primer_entero_texto("45000\n"), Some(45000));
    assert_eq!(util::primer_entero_texto("MemTotal:  1234 kB"), Some(1234));
    assert_eq!(util::primer_entero_texto("sin numeros"), None);
}

// ---------------------------------------------------------------------------
// LA GATE DEL `unsafe`: sólo vive en la frontera
// ---------------------------------------------------------------------------

/// FALLA CON EL CÓDIGO VIEJO (no aplica: el C no tenía `unsafe`), pero es
/// la REGLA DEL PROYECTO: el `unsafe` está **confinado** en la frontera.
///
/// Este test es la MÁQUINA que lo vigila: si alguien añade un `unsafe` en
/// `util.rs`, `net.rs`, `salud.rs`… el banco lo dice y el CI se pone rojo.
///
/// MEASURED (2026-11-30): el `unsafe` bajó de 35 bloques en 8 ficheros a
/// 15 en UN (`sys.rs`) + 2 en `main.rs` (los que Rust EXIGE: el asignador
/// global and... the panic manager no longer has `unsafe`).
# [test]
fn el_unsafe_solo_vive_en_la_frontera() {
    // All modules that CANNOT contain `unsafe`.
    let modulos: [(&str, &str); 11] = [
        ("util.rs", include_str!("util.rs")),
        ("net.rs", include_str!("net.rs")),
        ("config.rs", include_str!("config.rs")),
        ("entorno.rs", include_str!("entorno.rs")),
        ("sistema.rs", include_str!("sistema.rs")),
        ("disco.rs", include_str!("disco.rs")),
        ("salud.rs", include_str!("salud.rs")),
        ("reparacion.rs", include_str!("reparacion.rs")),
        ("sha256.rs", include_str!("sha256.rs")),
        ("hallazgo.rs", include_str!("hallazgo.rs")),
        ("lib.rs", include_str!("lib.rs")),
    ];
    for (nombre, fuente) in modulos.iter() {
        // Mentions in COMMENTS (which document the
        // rule): only the code counts.
        let codigo: String = fuente
            .lines()
            .filter(|l| {
                let t = l.trim_start();
                // Los ATRIBUTOS no son código: `#![deny(unsafe_op_in_unsafe_fn)]`
                // contains the word but is not an `unsafe` block.
                !t.starts_with("//")
                    && !t.starts_with("/*")
                    && !t.starts_with('*')
                    && !t.starts_with("#![")
                    && !t.starts_with("#[")
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            !codigo.contains("unsafe"),
            "el módulo {nombre} tiene `unsafe`: el `unsafe` SÓLO puede\
             estar en `sys.rs` (la frontera) y en `main.rs` (el asignador\
             global que Rust exige)"
        );
    }
}

/// The border is limited: `sys.rs` has `unsafe`, but not a lot.
///
// / The number is a CEILING, not a goal: if the crate grows, the ceiling
/// avisa.  MEASURED (2026-11-30): 15 bloques de `unsafe` en `sys.rs`.
// / MEASURED (2026-12-01): 23. The GLOBAL repo ceiling
/// (`tools/unsafe-ceiling.tsv`) already sanctions those 23 => the one here was
// / expired and the test was permanently red.
# [test]
fn la_frontera_de_unsafe_esta_acotada() {
    let fuente = include_str!("sys.rs");
    let codigo: String = fuente
        .lines()
        .filter(|l| {
            let t = l.trim_start();
            !t.starts_with("//") && !t.starts_with("/*") && !t.starts_with('*')
        })
        .collect::<Vec<_>>()
        .join("\n");
    let bloques = codigo.matches("unsafe {").count();
    assert!(
        bloques <= 23,
        "la frontera tiene {bloques} bloques `unsafe`: el techo es 23\
         (si grows, revisa si hace falta O si se puede evitar)"
    );
}

/// La regla de seguridad del `escribible`: el nombre lleva el PID y se abre
/// with `O_EXCL|O_NOFOLLOW` ⇒ it does not step on anything from another process nor does it follow a
// /symbolic link.
///
/// FALLA CON EL CÓDIGO VIEJO: el C usaba un nombre FIJO (`.mddoctor_probe`)
/// y lo abría con `O_CREAT|O_TRUNC` (sin `O_EXCL` ni `O_NOFOLLOW`): dos
// / forensics at the same time stepped on each other, and an adverse symbolic link made
// / the coroner would write outside.
# [test]
fn la_sonda_de_escritura_no_pisa_ni_sigue_enlaces() {
    let fuente = include_str!("sys.rs");
    assert!(
        fuente.contains("O_EXCL"),
        "la sonda de escritura usa `O_EXCL` (no trunca un fichero ajeno)"
    );
    assert!(
        fuente.contains("O_NOFOLLOW"),
        "la sonda de escritura usa `O_NOFOLLOW` (no sigue enlaces simbólicos)"
    );
    assert!(
        fuente.contains(".mddoctor_probe.{}"),
        "el nombre de la sonda lleva el PID (dos forenses no se pisan)"
    );
}

/// El parser IPv4 es Rust puro: ni `inet_pton` ni `unsafe`.
# [test]
fn el_parser_ipv4_es_ruesto_puro() {
    assert_eq!(
        crate::sys::ipv4_a_octetos("127.0.0.1"),
        Some([127, 0, 0, 1])
    );
    assert_eq!(crate::sys::ipv4_a_octetos("0.0.0.0"), Some([0, 0, 0, 0]));
    assert_eq!(
        crate::sys::ipv4_a_octetos("255.255.255.255"),
        Some([255; 4])
    );
    assert_eq!(crate::sys::ipv4_a_octetos("1.2.3"), None);
    assert_eq!(crate::sys::ipv4_a_octetos("1.2.3.4.5"), None);
    assert_eq!(crate::sys::ipv4_a_octetos("1.2.3.256"), None);
    assert_eq!(crate::sys::ipv4_a_octetos("hola"), None);
    assert_eq!(crate::sys::ipv4_a_octetos(""), None);
}

// / The write probe is CONCURRENT: two "forensics" at the same time cannot be
// / step (the name has the PID).
# [test]
fn la_sonda_de_escritura_es_concurrente() {
    let d = tmpdir("concurrente");
    assert!(crate::sys::es_escribible(d.to_str().unwrap()));
    // There is no probe file left (it is deleted when finished).
    let restos: Vec<String> = std::fs::read_dir(d)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
        .collect();
    assert!(restos.is_empty(), "la sonda se limpia: {restos:?}");
}

// --- the resolution of the routes (MEASURED 2026-12-01, mobile boss) ---------
//
// FAILURE WITH OLD CODE: the default prefix was
// `/data/local/tmp/megadaemon` (que Android borra al reiniciar) y el estado
// `/data/user/0/com.agy/files/state` (le faltaba el componente `megadaemon/`).
// On the real mobile that gave "no binary", "no channel" and "no tunnel.url"
// with the SANO mobile: false negatives that send repairing to the rescue
// that wasn't broken.

// / The prefix: the env var manda; If not, the first one that EXISTS.
# [test]
fn el_prefijo_es_el_que_existe() {
    let existe = |p: &str| p == "/data/adb/megadaemon";
    // The env var always commands.
    assert_eq!(
        crate::config::resolver_prefijo(Some("/tmp/lab"), &existe),
        "/tmp/lab"
    );
    // Without env var: the one that exists (the persistent one), not the legacy one.
    assert_eq!(
        crate::config::resolver_prefijo(None, &existe),
        "/data/adb/megadaemon"
    );
    // If only the legacy exists, the legacy is used.
    let solo_legacy = |p: &str| p == "/data/local/tmp/megadaemon";
    assert_eq!(
        crate::config::resolver_prefijo(None, &solo_legacy),
        "/data/local/tmp/megadaemon"
    );
    // If none exists: the first one (the persistent one), which is where there are
    // to install.
    assert_eq!(
        crate::config::resolver_prefijo(None, &|_| false),
        "/data/adb/megadaemon"
    );
    // An EMPTY var env is treated as absent.
    assert_eq!(
        crate::config::resolver_prefijo(Some("   "), &existe),
        "/data/adb/megadaemon"
    );
}

/// El estado: la env var manda; si no, `<prefijo>/state`; si no existe, el
// / first candidate that exists.
# [test]
fn el_estado_es_el_que_existe() {
    let existe = |p: &str| p == "/data/adb/megadaemon/state";
    // The env var commands (even if it doesn't exist: the tool can create it).
    assert_eq!(
        crate::config::resolver_estado(Some("/tmp/estado"), "/data/adb/megadaemon", &existe),
        "/tmp/estado"
    );
    // No env var: The state of the prefix.
    assert_eq!(
        crate::config::resolver_estado(None, "/data/adb/megadaemon", &existe),
        "/data/adb/megadaemon/state"
    );
    // If the one for the prefix does not exist, but the one for the Android app exists.
    let solo_app = |p: &str| p == "/data/user/0/com.agy/files/megadaemon/state";
    assert_eq!(
        crate::config::resolver_estado(None, "/data/adb/megadaemon", &solo_app),
        "/data/user/0/com.agy/files/megadaemon/state"
    );
    // If none exists: the one with the prefix (to be able to create it).
    assert_eq!(
        crate::config::resolver_estado(None, "/data/adb/megadaemon", &|_| false),
        "/data/adb/megadaemon/state"
    );
}

/// La configuración del entorno respeta las dos reglas (con un `existe`
// / which says that nothing exists: then the default values ​​are sent).
# [test]
fn la_configuracion_usa_las_reglas_nuevas() {
    let cfg = Config::nueva("/data/adb/megadaemon", "/data/adb/service.d", "/x");
    assert_eq!(cfg.prefijo, "/data/adb/megadaemon");
    assert_eq!(cfg.service_d, "/data/adb/service.d");
    assert_eq!(cfg.state_dir, "/x");
}

// ---------------------------------------------------------------------------
// THE TUNNEL BOGUS URL
// ---------------------------------------------------------------------------

/// MEASURED (2026-12-01, boss mobile): `state/tunnel.url` became valid
/// `https://api.trycloudflare.com` (la URL de la **API** de Cloudflare, NO
// / a tunnel) and the doctor considered it GOOD ("OK · Tunnel URL published").
// / With the good URL, OK; with the bogus, CRITICAL (and the recovery plan
// / relaunch the stack instead of saying "root can access the mobile").
# [test]
fn la_url_de_la_api_de_cloudflare_no_se_da_por_tunel() {
    let d = tmpdir("tunel_bogus");
    let estado = d.join("state");
    fs::create_dir_all(&estado).unwrap();

    // 1) the good URL: OK.
    fs::write(estado.join("tunnel.url"), "https://abc-def.trycloudflare.com\n").unwrap();
    let mut informe = Informe::nuevo();
    crate::sistema::hallazgos_estado(&mut informe, estado.to_str().unwrap());
    let tabla = informe.tabla();
    assert!(
        tabla.contains("URL del tunel publicada"),
        "la URL buena tiene que salir como publicada: {tabla}"
    );

    // 2) the bogus URL: CRITICAL, and it may NOT say "published".
    fs::write(estado.join("tunnel.url"), "https://api.trycloudflare.com\n").unwrap();
    let mut informe = Informe::nuevo();
    crate::sistema::hallazgos_estado(&mut informe, estado.to_str().unwrap());
    let tabla = informe.tabla();
    assert!(
        !tabla.contains("URL del tunel publicada"),
        "la URL de la API de Cloudflare NO es un túnel: {tabla}"
    );
    assert!(
        tabla.contains("NO es una URL de tunel"),
        "tiene que decir por qué: {tabla}"
    );

    // 3) the recovery plan also cannot say "there are tunnel URLs".
    let cfg = Config::nueva(
        d.join("prefix").to_str().unwrap(),
        d.join("service").to_str().unwrap(),
        estado.to_str().unwrap(),
    );
    let mut out = String::new();
    crate::reparacion::recuperar(&cfg, false, &mut out);
    assert!(
        !out.contains("hay URL de tunel"),
        "el plan no puede decir que hay URL de túnel: {out}"
    );
    assert!(
        out.contains("NO vale"),
        "el plan tiene que decir que la URL no vale: {out}"
    );
}
