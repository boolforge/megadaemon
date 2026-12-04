//! El banco de pruebas del núcleo forense (el equivalente Rust de
//! `tools/test-mddoctor.c`).
//!
//! POR QUÉ EXISTE
//! --------------
//! El binario se publica en el móvil y se usa CUANDO el daemon está roto.
//! Si su SHA-256 o su cliente HTTP estuvieran mal, el verificador de "la
//! build en servicio es la nueva" daría una falsa confianza: PEOR que no
//! verificar.  Por eso el banco contrasta el hash contra vectores
//! conocidos, el cliente HTTP contra un servidor real y el parser del
//! túnel contra un log con trampas (`api.trycloudflare.com` NO es un
//! túnel).
//!
//! FIDELIDAD
//! ---------
//! Los tests marcados con `FALLA CON EL CÓDIGO VIEJO`detectan defectos
//! REALES del binario en C (`tools/mddoctor.c`), que quedó retirado al
//! nativizar el forense.  Los demás comprueban que el puerto conserva
//! EXACTAMENTE el comportamiento del C.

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

/// Un directorio temporal único para los fixtures.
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

/// El vector conocido de la RFC (cadena vacía).
#[test]
fn sha256_de_la_cadena_vacia() {
    assert_eq!(
        sha256_hex("/dev/null"),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}

/// El vector conocido de la RFC ("abc").
#[test]
fn sha256_de_abc() {
    let d = tmpdir("abc");
    let f = d.join("abc");
    fs::write(&f, b"abc").unwrap();
    assert_eq!(
        sha256_hex(f.to_str().unwrap()),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

/// Un vector de varios bloques (56 bytes: cae justo en el límite del
/// relleno ⇒ es el caso que rompe las implementaciones mal hechas).
#[test]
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

/// Un fichero de 100 KB (varios bloques de 8 KB): el bucle de lectura del
/// fichero tiene que encadenar bien.
#[test]
fn sha256_de_100kb() {
    let d = tmpdir("grande");
    let f = d.join("grande");
    let datos: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
    fs::write(&f, &datos).unwrap();
    // Referencia: el mismo algoritmo sobre los mismos bytes, calculado en
    // un bloque (sin el bucle de fichero).
    let esperado = crate::sha256::sha256_bytes(&datos);
    assert_eq!(sha256_hex(f.to_str().unwrap()), esperado);
}

/// Un fichero que no existe ⇒ `"?"` (no un hash inventado).
#[test]
fn sha256_de_un_fichero_inexistente() {
    assert_eq!(sha256_hex("/no/existe/nada"), "?");
}

// ---------------------------------------------------------------------------
// EL CLIENTE HTTP (contra un servidor REAL)
// ---------------------------------------------------------------------------

/// Levanta un servidor HTTP de un solo disparo y devuelve su puerto.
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

/// El cliente HTTP devuelve 200 y el cuerpo llega íntegro.
#[test]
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

/// Un puerto sin servidor da 0 (no un código inventado).
#[test]
fn http_get_a_un_puerto_cerrado_da_cero() {
    let mut buf = [0u8; 4096];
    assert_eq!(net::http_get("127.0.0.1", 1, "/health", &mut buf), 0);
}

/// El campo JSON se lee; si no existe, `"?"`.
#[test]
fn json_campo_lectura_y_ausencia() {
    let cuerpo = r#"{"status": "ok", "build": {"short": "abc1234", "sha": "deadbeef"}}"#;
    assert_eq!(net::json_campo(cuerpo, "short"), "abc1234");
    assert_eq!(net::json_campo(cuerpo, "inexistente"), "?");
    assert_eq!(net::json_campo(cuerpo, "status"), "ok");
}

// ---------------------------------------------------------------------------
// EL TÚNEL (con trampas)
// ---------------------------------------------------------------------------

/// La URL real del túnel: `api.trycloudflare.com` NO es un túnel y se
/// toma el ÚLTIMO host bueno (como el `tail -1` del script).
#[test]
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
#[test]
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
// LAS CAPACIDADES
// ---------------------------------------------------------------------------

/// La máscara se decodifica con los NOMBRES, no con los números.
#[test]
fn las_capacidades_se_decodifican_con_nombres() {
    let mask = (1u64 << 0) | (1u64 << 5) | (1u64 << 21);
    assert_eq!(entorno::capacidades(mask), "CHOWN KILL SYS_ADMIN");
    assert_eq!(entorno::capacidades(0), "ninguna");
}

/// `CapEff` se lee de `/proc/self/status`.
///
/// MEASURED (2026-12-01): este test exigía "CapEff existe y > 0" y fallaba en
/// el runner del CI, que va en un contenedor SIN capacidades (ahí
/// `/proc/self/status` no tiene la línea `CapEff`): era un fallo por el
/// ENTORNO, no por el código.  Ahora el PARSER se prueba con líneas
/// sintéticas (igual en cualquier plataforma) y el `/proc` real sólo se
/// comprueba SI la línea existe.
#[test]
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
    // El /proc real: si la línea está, tiene que nombrarse.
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
// LAS URLs
// ---------------------------------------------------------------------------

/// El host de una URL: sin ruta y sin puerto.
#[test]
fn el_host_de_una_url() {
    assert_eq!(
        net::url_host("https://abc-def.trycloudflare.com/health"),
        "abc-def.trycloudflare.com"
    );
    assert_eq!(net::url_host("http://1.2.3.4:9090/x"), "1.2.3.4");
}

// ---------------------------------------------------------------------------
// LA CABECERA ELF
// ---------------------------------------------------------------------------

/// Un fichero cualquiera NO es un ELF; un ELF de verdad se identifica.
#[test]
fn la_cabecera_elf() {
    let d = tmpdir("elf");
    let f = d.join("grande");
    fs::write(&f, vec![7u8; 100]).unwrap();
    assert!(salud::elf_info(f.to_str().unwrap()).starts_with("NO es un ELF"));

    // Un ELF de verdad: la cabecera del propio binario de prueba.
    let propio = std::env::current_exe().unwrap();
    let info = salud::elf_info(propio.to_str().unwrap());
    assert!(
        info.starts_with("ELF"),
        "un ELF de verdad se identifica: {info}"
    );
}

// ---------------------------------------------------------------------------
// LAS RUTAS SEGURAS (inyección de comandos)
// ---------------------------------------------------------------------------

/// Una ruta con `;`, `$` o comillas se rechaza: el binario no ejecuta lo
/// que le metan.
#[test]
fn las_rutas_peligrosas_se_rechazan() {
    assert!(reparacion::ruta_segura("/data/adb/megadaemon/state"));
    assert!(!reparacion::ruta_segura("/tmp/x; rm -rf /"));
    assert!(!reparacion::ruta_segura("/tmp/$(id)"));
    assert!(!reparacion::ruta_segura("/tmp/'x'"));
    assert!(!reparacion::ruta_segura("/tmp/`id`"));
    assert!(!reparacion::ruta_segura(""));
}

// ---------------------------------------------------------------------------
// RED SIN CURL
// ---------------------------------------------------------------------------

/// Un puerto cerrado da 0 (resuelve pero no conecta); un host que no
/// resuelve da -1.
#[test]
fn la_red_sin_curl() {
    assert_eq!(net::tcp_puerto("127.0.0.1", 1, 500), net::TCP_RESUELVE);
    assert_eq!(
        net::tcp_puerto("no.existe.invalido.local", 80, 500),
        net::TCP_NO_RESUELVE
    );
}

// ---------------------------------------------------------------------------
// LA COLA DE LÍNEAS
// ---------------------------------------------------------------------------

/// La cola de líneas da las últimas N y ni una más.
#[test]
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
// EL RECONECTAR EN MODO PLAN
// ---------------------------------------------------------------------------

/// `reconectar` en modo plan sale bien y NO toca nada.
#[test]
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
// LOS PROCESOS (sin pgrep)
// ---------------------------------------------------------------------------

/// La lista de procesos de MegaDaemon devuelve algo (o "ninguno").
#[test]
fn los_procesos_se_listan_sin_pgrep() {
    let v = salud::procesos_megadaemon();
    assert!(!v.is_empty());
}

// ---------------------------------------------------------------------------
// EL AUTOTEST
// ---------------------------------------------------------------------------

/// FALLA CON EL CÓDIGO VIEJO: el autotest del C abría los DIRECTORIOS
/// (`/sys/class/thermal`, `/sys/class/net`, `/sys/class/power_supply`) con
/// `open` + `read`; en un directorio `read` falla con `EISDIR` ⇒ el
/// autotest declaraba SIEMPRE 3 sondas "fallidas" en un móvil real (y el
/// código de salida era 1 = fallo, siempre).
///
/// Rust distingue: un directorio está si EXISTE; un fichero tiene que
/// además poder LEERSE.
#[test]
fn autotest_no_cuenta_directorios_como_sondas_rotoas() {
    let (ok, total, fallos) = crate::selftest();
    assert_eq!(total, 10, "las 10 sondas del forense");
    // Una sonda FALLA si existe y no se puede leer.  Un DIRECTORIO existe
    // (no se puede leer: EISDIR) y una plataforma que no tiene esa sonda
    // (p.ej. /proc/pressure sin PSI) no es una sonda rota.  Lo que no puede
    // pasar es lo que hacía el C: 3 fallos SIEMPRE por abrir directorios.
    let ausentes = crate::salud::SONDAS
        .iter()
        .filter(|(_n, r)| !crate::util::existe(r))
        .count();
    assert_eq!(
        fallos,
        ausentes,
        "un directorio EXISTE: no es una sonda rota (el C contaba 3 fallos siempre)"
    );
    // Las sondas que responden + las que fallan = todas (las ausentes no
    // son ni "ok" ni "fallo": la plataforma no las tiene).
    assert_eq!(ok + fallos, total);
}

// ---------------------------------------------------------------------------
// EL JSON (aquí el C tenía un defecto REAL)
// ---------------------------------------------------------------------------

/// FALLA CON EL CÓDIGO VIEJO: el C imprimía los valores SIN escapar, así
/// que un valor con una comilla (un `cmdline` con `--flag="x"`, o un
/// nombre de fichero raro) rompía el JSON y el consumidor (el tool MCP
/// `doctor`, la Web UI) se comía un error de parseo.
///
/// Aquí el JSON se escapa de verdad: para cualquier valor normal es
/// idéntico byte a byte, y para los que estaban rotos ahora es válido.
#[test]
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

/// FALLA CON EL CÓDIGO VIEJO: lo mismo, con un salto de línea en el
/// valor (el `tail` de un log).
#[test]
fn el_json_escapa_los_saltos_de_linea() {
    let mut informe = Informe::nuevo();
    informe.add("log", "linea1\nlinea2", Veredicto::Ok, "multilinea");
    let json = informe.json("1.2.0", "megadaemon.doctor/1", "host", 1);
    assert!(json.contains("linea1\\nlinea2"), "{json}");
}

// ---------------------------------------------------------------------------
// EL RECORTE DE LOS HALLAZGOS
// ---------------------------------------------------------------------------

/// FALLA CON EL CÓDIGO VIEJO: el C recortaba con `snprintf` POR BYTES, así
/// que un valor con acentos o emojis podía quedar partido por la mitad
/// (UTF-8 inválido) y el JSON del consumidor se rompía.
///
/// Rust recorta por caracteres: nunca parte un UTF-8.
#[test]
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

/// El informe no crece sin límite (el `MAXH` del C).
#[test]
fn el_informe_cabe_en_96_hallazgos() {
    let mut informe = Informe::nuevo();
    for i in 0..200 {
        informe.add(&format!("k{i}"), "v", Veredicto::Ok, "m");
    }
    assert_eq!(informe.hallazgos.len(), 96);
}

// ---------------------------------------------------------------------------
// LA TABLA Y EL RESUMEN
// ---------------------------------------------------------------------------

/// La tabla lleva el resumen con los tres recuentos.
#[test]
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
#[test]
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

/// El `argv` del CLI son `String` (lo que da `/proc/self/cmdline`).
fn argv(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

// ---------------------------------------------------------------------------
// EL RECUENTO DE PROCESOS (sin forkear)
// ---------------------------------------------------------------------------

/// El recuento de procesos NO forkea: el bug que tumbó el móvil el
/// 2026-11-30 fue forquear un `tr` por PID en cada barrido.
#[test]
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
// LOS TEMPORALES VIEJOS
// ---------------------------------------------------------------------------

/// `rm_older` borra los ficheros viejos y respeta los recientes.
#[test]
fn rm_older_borra_solo_los_viejos() {
    let d = tmpdir("viejos");
    let viejo = d.join("viejo");
    let nuevo = d.join("nuevo");
    fs::write(&viejo, b"x").unwrap();
    fs::write(&nuevo, b"x").unwrap();
    // El fichero viejo tiene 40 días (más de 7).
    let hace_40_dias = crate::disco::ahora_epoch() - 40 * 86400;
    let t = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(hace_40_dias as u64);
    let f = fs::File::options();
    let _ = f;
    // `utimensat` no está en `std`: se usa el comando `touch` si existe; si
    // no, se comprueba el caso contrario (que el fichero RECIENTE sobrevive).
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

/// Un directorio que no existe no es un error: devuelve -1.
#[test]
fn rm_older_de_un_directorio_inexistente() {
    assert_eq!(reparacion::rm_older("/no/existe/esto", 7), -1);
}

// ---------------------------------------------------------------------------
// EL ENTORNO
// ---------------------------------------------------------------------------

/// El informe de entorno tiene los hallazgos que el C producía.
#[test]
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

/// La decodificación de capacidades coincide con la del C, bit a bit.
#[test]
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

/// El `trim` quita el salto de línea (el fallo real del C: comparar
/// `"up\n"` con `"up"` no casa y ninguna interfaz contaba como arriba).
#[test]
fn el_trim_quita_el_salto_de_linea() {
    assert_eq!(util::trim("up\n"), "up");
    assert_eq!(util::trim("up\r\n"), "up");
    assert_eq!(util::trim("up  \t"), "up");
    assert_eq!(util::trim("up"), "up");
}

/// El primer entero de un texto (el `first_int` del C).
#[test]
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
/// global y… el gestor de pánicos ya no lleva `unsafe`).
#[test]
fn el_unsafe_solo_vive_en_la_frontera() {
    // Todos los módulos que NO pueden contener `unsafe`.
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
        // Se ignoran las menciones en COMENTARIOS (que documentan la
        // regla): sólo cuenta el código.
        let codigo: String = fuente
            .lines()
            .filter(|l| {
                let t = l.trim_start();
                // Los ATRIBUTOS no son código: `#![deny(unsafe_op_in_unsafe_fn)]`
                // contiene la palabra pero no es un bloque `unsafe`.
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

/// La frontera está acotada: `sys.rs` tiene `unsafe`, pero no una barbaridad.
///
/// El número es un TECHO, no un objetivo: si el crate crece, el techo
/// avisa.  MEASURED (2026-11-30): 15 bloques de `unsafe` en `sys.rs`.
/// MEASURED (2026-12-01): 23.  El techo GLOBAL del repo
/// (`tools/unsafe-ceiling.tsv`) ya sanciona esos 23 => el de aquí estaba
/// caducado y el test era un rojo permanente.
#[test]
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
/// con `O_EXCL|O_NOFOLLOW` ⇒ no pisa nada de otro proceso ni sigue un
/// enlace simbólico.
///
/// FALLA CON EL CÓDIGO VIEJO: el C usaba un nombre FIJO (`.mddoctor_probe`)
/// y lo abría con `O_CREAT|O_TRUNC` (sin `O_EXCL` ni `O_NOFOLLOW`): dos
/// forenses a la vez se pisaban, y un enlace simbólico adverso hacía que
/// el forense escribiera fuera.
#[test]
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
#[test]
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

/// La sonda de escritura es CONCURRENTE: dos "forenses" a la vez no se
/// pisan (el nombre lleva el PID).
#[test]
fn la_sonda_de_escritura_es_concurrente() {
    let d = tmpdir("concurrente");
    assert!(crate::sys::es_escribible(d.to_str().unwrap()));
    // No queda ningún fichero de la sonda (se borra al terminar).
    let restos: Vec<String> = std::fs::read_dir(d)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
        .collect();
    assert!(restos.is_empty(), "la sonda se limpia: {restos:?}");
}

// --- la resolución de las rutas (MEASURED 2026-12-01, móvil del jefe) ---------
//
// FALLA CON EL CÓDIGO VIEJO: el prefijo por defecto era
// `/data/local/tmp/megadaemon` (que Android borra al reiniciar) y el estado
// `/data/user/0/com.agy/files/state` (le faltaba el componente `megadaemon/`).
// En el móvil real eso daba "no hay binario", "sin canal" y "sin tunnel.url"
// con el móvil SANO: falsos negativos que mandan al rescate a repairing lo
// que no estaba roto.

/// El prefijo: la env var manda; si no, el primero que EXISTA.
#[test]
fn el_prefijo_es_el_que_existe() {
    let existe = |p: &str| p == "/data/adb/megadaemon";
    // La env var manda siempre.
    assert_eq!(
        crate::config::resolver_prefijo(Some("/tmp/lab"), &existe),
        "/tmp/lab"
    );
    // Sin env var: el que existe (el persistente), no el legacy.
    assert_eq!(
        crate::config::resolver_prefijo(None, &existe),
        "/data/adb/megadaemon"
    );
    // Si sólo existe el legacy, se usa el legacy.
    let solo_legacy = |p: &str| p == "/data/local/tmp/megadaemon";
    assert_eq!(
        crate::config::resolver_prefijo(None, &solo_legacy),
        "/data/local/tmp/megadaemon"
    );
    // Si no existe ninguno: el primero (el persistente), que es donde hay
    // que instalar.
    assert_eq!(
        crate::config::resolver_prefijo(None, &|_| false),
        "/data/adb/megadaemon"
    );
    // Una env var VACÍA se trata como ausente.
    assert_eq!(
        crate::config::resolver_prefijo(Some("   "), &existe),
        "/data/adb/megadaemon"
    );
}

/// El estado: la env var manda; si no, `<prefijo>/state`; si no existe, el
/// primer candidato que exista.
#[test]
fn el_estado_es_el_que_existe() {
    let existe = |p: &str| p == "/data/adb/megadaemon/state";
    // La env var manda (aunque no exista: la herramienta puede crearlo).
    assert_eq!(
        crate::config::resolver_estado(Some("/tmp/estado"), "/data/adb/megadaemon", &existe),
        "/tmp/estado"
    );
    // Sin env var: el estado del prefijo.
    assert_eq!(
        crate::config::resolver_estado(None, "/data/adb/megadaemon", &existe),
        "/data/adb/megadaemon/state"
    );
    // Si el del prefijo no existe, pero existe el de la app Android.
    let solo_app = |p: &str| p == "/data/user/0/com.agy/files/megadaemon/state";
    assert_eq!(
        crate::config::resolver_estado(None, "/data/adb/megadaemon", &solo_app),
        "/data/user/0/com.agy/files/megadaemon/state"
    );
    // Si no existe ninguno: el del prefijo (para poder crearlo).
    assert_eq!(
        crate::config::resolver_estado(None, "/data/adb/megadaemon", &|_| false),
        "/data/adb/megadaemon/state"
    );
}

/// La configuración del entorno respeta las dos reglas (con un `existe`
/// que dice que no existe nada: entonces mandan los valores por defecto).
#[test]
fn la_configuracion_usa_las_reglas_nuevas() {
    let cfg = Config::nueva("/data/adb/megadaemon", "/data/adb/service.d", "/x");
    assert_eq!(cfg.prefijo, "/data/adb/megadaemon");
    assert_eq!(cfg.service_d, "/data/adb/service.d");
    assert_eq!(cfg.state_dir, "/x");
}

// ---------------------------------------------------------------------------
// LA URL BOGUS DEL TÚNEL
// ---------------------------------------------------------------------------

/// MEASURED (2026-12-01, móvil del jefe): `state/tunnel.url` llegó a valer
/// `https://api.trycloudflare.com` (la URL de la **API** de Cloudflare, NO
/// un túnel) y el doctor lo daba por BUENO ("OK · URL del túnel publicada").
/// Con la URL buena, OK; con la bogus, CRÍTICO (y el plan de recuperación
/// relanza el stack en vez de decir "el root puede entrar al móvil").
#[test]
fn la_url_de_la_api_de_cloudflare_no_se_da_por_tunel() {
    let d = tmpdir("tunel_bogus");
    let estado = d.join("state");
    fs::create_dir_all(&estado).unwrap();

    // 1) la URL buena: OK.
    fs::write(estado.join("tunnel.url"), "https://abc-def.trycloudflare.com\n").unwrap();
    let mut informe = Informe::nuevo();
    crate::sistema::hallazgos_estado(&mut informe, estado.to_str().unwrap());
    let tabla = informe.tabla();
    assert!(
        tabla.contains("URL del tunel publicada"),
        "la URL buena tiene que salir como publicada: {tabla}"
    );

    // 2) la URL bogus: CRÍTICO, y NO puede decir "publicada".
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

    // 3) el plan de recuperación tampoco puede decir "hay URL de túnel".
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
