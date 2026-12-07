// ! ENVIRONMENT INTROSPECTION: what permissions this process REALLY has.
//!
//! MEASURED: el shell de Android NO tiene `su` fiable, ni `getcap`, ni
//! `capsh`, ni `ping`, ni `curl`.  Todo esto se lee de `/proc` y `/sys`,
// ! that always exist.  It is the answer to "what can this binary do
//! AQUÍ?".

extern crate alloc;

use crate::hallazgo::{Informe, Veredicto};
use crate::sys;
use crate::util;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

// / The names of the capabilities, IN ORDER (bit 0 = CHOWN).
///
// /MEASURED (in C): the table was a CONTIGUOUS blob and not an array of
// /pointers, because each pointer cost a 24B relocation in
/// `.rela.dyn` (the binary has to be small: it goes to the mobile with a
/// `cat`).  Aquí es un `&[&str]`, que en Rust es un puntero + longitud en
/// `.rodata` (no relocalization on Android: the PIE has them, but the
// /linker resolves them at load time without size cost).
const CAP_NOMBRES: [&str; 32] = [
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

/// Decodifica una máscara de capacidades (`/proc/self/status`).
pub fn capacidades(mask: u64) -> String {
    let mut out = String::new();
    let mut ninguna = true;
    for b in 0..64usize {
        if mask & (1u64 << b) == 0 {
            continue;
        }
        let Some(nm) = CAP_NOMBRES.get(b) else {
            continue;
        };
        ninguna = false;
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(nm);
    }
    if ninguna {
        out.push_str("ninguna");
    }
    out
}

/// El valor hexadecimal de una clave de `/proc/self/status`.
pub fn status_hex(clave: &str) -> Option<u64> {
    let texto = util::leer("/proc/self/status")?;
    status_hex_de_lineas(&texto, clave)
}

/// El valor hexadecimal de una clave en un TEXTO de `/proc/self/status`.
///
/// MEASURED (2026-12-01): el parser estaba metido dentro de `status_hex`, que
// / read the real file ⇒ the bank could not prove it without depending on the
// / platform (in the CI runner, which goes in a container WITHOUT
/// capabilities, `/proc/self/status` does not have the `CapEff` line and the test
// / failed because of the ENVIRONMENT, not because of the code).
pub fn status_hex_de_lineas(texto: &str, clave: &str) -> Option<u64> {
    for linea in texto.lines() {
        if !linea.starts_with(clave) {
            continue;
        }
        let Some(p) = linea.find(':') else {
            return None;
        };
        let valor = linea[p + 1..].trim();
        return u64::from_str_radix(valor, 16).ok();
    }
    None
}

/// El texto de una clave de `/proc/self/status` (`"Seccomp"`, ...).
pub fn status_txt(clave: &str) -> String {
    let Some(texto) = util::leer("/proc/self/status") else {
        return "?".to_string();
    };
    for linea in texto.lines() {
        if !linea.starts_with(clave) {
            continue;
        }
        let Some(p) = linea.find(':') else {
            return "?".to_string();
        };
        return util::trim(&linea[p + 1..]).to_string();
    }
    "?".to_string()
}

/// Mounts: how many are read-only and where are `/system`, `/data` and
/// `/sdcard`.
pub fn montajes() -> String {
    let Some(texto) = util::leer("/proc/mounts") else {
        return "no se pudo leer /proc/mounts".to_string();
    };
    let mut ro = 0usize;
    let mut total = 0usize;
    let mut lista = String::new();
    for linea in texto.lines() {
        let mut partes = linea.split_whitespace();
        let (Some(mp), Some(_fs), Some(opts)) = (partes.next(), partes.next(), partes.next())
        else {
            continue;
        };
        total += 1;
        if opts.contains("ro,") || opts.ends_with(",ro") || opts == "ro" {
            ro += 1;
        }
        if mp == "/system" || mp == "/data" || mp == "/sdcard" {
            let r = if opts.contains("ro") { "ro:" } else { "rw:" };
            lista.push_str(r);
            lista.push_str(mp);
            lista.push(' ');
        }
    }
    let lista = lista.trim_end().to_string();
    format!(
        "{total} montajes, {ro} solo-lectura{}{}",
        if lista.is_empty() { "" } else { ", " },
        lista
    )
}

// / Process limits (open files, stack, memory).
pub fn limites() -> String {
    let Some(texto) = util::leer("/proc/self/limits") else {
        return "no se pudo leer /proc/self/limits".to_string();
    };
    let mut out = String::new();
    for linea in texto.lines() {
        if !(linea.starts_with("Max open files")
            || linea.starts_with("Max stack size")
            || linea.starts_with("Max locked memory"))
        {
            continue;
        }
        let v = linea.trim();
        if !out.is_empty() {
            out.push_str("; ");
        }
        out.push_str(v);
    }
    out
}

// /Does this process have "near-root" capabilities? (CHOWN + FOWNER).
pub fn es_root_efectivo(cap: u64) -> bool {
    cap & (1u64 << 0) != 0 && cap & (1u64 << 3) != 0
}

/// The identity of the process (`euid`, `uid`, `egid`).
pub fn identidad() -> (i32, i32, i32) {
    sys::identidad()
}

/// Los hallazgos de PERMISOS Y ENTORNO (la función `permisos` del C).
///
/// Los compara el tool MCP `doctor`, la Web UI y los scripts: el ORDEN de
// / the findings matter (it is the order in which they are collected).
pub fn permisos(informe: &mut Informe, state_dir: &str) {
    let (euid, uid, _egid) = identidad();
    let v = format!("euid={euid} uid={uid}");
    informe.add(
        "permisos",
        &v,
        if euid == 0 {
            Veredicto::Ok
        } else {
            Veredicto::Aviso
        },
        if euid == 0 {
            "root: se puede actuar en el sistema (ajustes, hooks, reinicios)"
        } else {
            "sin root: los ajustes de sistema y los hooks NO son posibles"
        },
    );

    if let Some(enf) = util::leer("/sys/fs/selinux/enforce") {
        let enf = util::trim(&enf).to_string();
        let perm = enf.starts_with('0');
        informe.add(
            "selinux",
            &enf,
            if perm {
                Veredicto::Ok
            } else {
                Veredicto::Aviso
            },
            if perm {
                "SELinux permisivo: los hooks se pueden poner sin pelea"
            } else {
                "SELinux enforcing: hookear system_server exige el shim de Java (aun no existe)"
            },
        );
    }

    if let Some(ro) = util::montaje_solo_lectura("/system") {
        informe.add(
            "sistema-fs",
            if ro {
                "/system solo lectura"
            } else {
                "/system escribible"
            },
            if ro { Veredicto::Ok } else { Veredicto::Aviso },
            if ro {
                "normal en Android: no se puede tocar el sistema"
            } else {
                "/system escribible: hay Magisk o una imagen modificada"
            },
        );
    }

    // Tools that the environment can really use.
    let herramientas: [(&str, &str, bool); 7] = [
        ("su", "/system/bin/su", true),
        ("magisk", "/sbin/magisk", false),
        ("busybox", "/data/adb/magisk/busybox", false),
        ("curl", "/system/bin/curl", false),
        ("wget", "/system/bin/wget", false),
        ("adb", "/system/bin/adb", false),
        ("termux", "/data/data/com.termux/files/usr/bin/bash", false),
    ];
    let mut faltan = String::new();
    let mut hay = String::new();
    for (n, r, clave) in herramientas.iter() {
        if util::existe(r) {
            hay.push_str(n);
            hay.push(',');
        } else if *clave {
            faltan.push_str(n);
            faltan.push(',');
        }
    }
    if !faltan.is_empty() {
        informe.add(
            "herramientas",
            &faltan,
            Veredicto::Aviso,
            "faltan herramientas clave en el entorno",
        );
    } else {
        informe.add(
            "herramientas",
            if hay.is_empty() { "ninguna" } else { &hay },
            Veredicto::Ok,
            "el entorno tiene lo basico",
        );
    }

    if util::existe(state_dir) {
        let w = util::escribible(state_dir);
        informe.add(
            "estado-escribible",
            if w { "si" } else { "no" },
            if w { Veredicto::Ok } else { Veredicto::Critico },
            if w {
                "el daemon puede escribir su estado"
            } else {
                "el estado NO es escribible: el daemon no arranca"
            },
        );
    }

    // REAL INTROSPECTION OF THE ENVIRONMENT (everything comes from /proc, without getcap or
    // capsh, which do not exist on Android).
    if let Some(cap) = status_hex("CapEff") {
        let caps = capacidades(cap);
        let es_root = es_root_efectivo(cap);
        informe.add(
            "capacidades",
            &caps,
            if es_root {
                Veredicto::Ok
            } else {
                Veredicto::Aviso
            },
            if es_root {
                "el proceso tiene capacidades casi de root"
            } else {
                "capacidades limitadas: no puede tocar el sistema"
            },
        );
    }
    let seccomp = status_txt("Seccomp");
    let nnp = status_txt("NoNewPrivs");
    let v = format!("seccomp={seccomp} no_new_privs={nnp}");
    informe.add(
        "aislamiento",
        &v,
        Veredicto::Ok,
        "sandbox del kernel: seccomp filtra las llamadas al sistema",
    );

    let mont = montajes();
    informe.add(
        "montajes",
        &mont,
        Veredicto::Ok,
        "particiones del sistema y si son escribibles",
    );

    let lim = limites();
    informe.add(
        "limites",
        &lim,
        Veredicto::Ok,
        "limites del proceso (ficheros, pila, memoria)",
    );
}

/// Los linkers de Android (si no hay `linker64`, los binarios ARM64 no
/// arrancan).
pub fn hay_linker_android() -> bool {
    [
        "/system/bin/linker64",
        "/system/bin/linker",
        "/system/xbin/linker64",
    ]
    .iter()
    .any(|r| util::existe(r))
}

// /The system tools that would be found in the directories
/// habituales (la lista del modo `entorno`).
pub fn herramientas_sistema() -> String {
    let herr: [&str; 8] = [
        "su", "magisk", "busybox", "curl", "wget", "pgrep", "pkill", "adb",
    ];
    let dirs: [&str; 3] = ["/system/bin", "/system/xbin", "/data/adb/magisk"];
    let mut lista: Vec<&str> = Vec::new();
    for h in herr.iter() {
        for d in dirs.iter() {
            if util::existe(&format!("{d}/{h}")) {
                lista.push(h);
                break;
            }
        }
    }
    if lista.is_empty() {
        "ninguna de las habituales".to_string()
    } else {
        lista.join(" ")
    }
}
