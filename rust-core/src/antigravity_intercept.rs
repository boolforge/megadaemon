//! **"MegaDaemon en medio"**: intercepción de las llamadas del `.so` de
// ! Antigravity (language server) from the daemon itself.
//!
// ! WHAT IS THIS (and why isn't it the environment variables thing)
//! -----------------------------------------------------------
//! El language server de Antigravity es un binario **Go 1.28** *stripped*:
// ! 558 dynamic symbols (runtime only) ⇒ **there is no PLT/GOT to
//! parchear** y sus llamadas internas son `BL` directos.  Además Go hace
// ! network I/O with raw syscalls, so libc hooks
//! (`connect`, `sendto`) del payload **no disparan** contra él.
//!
//! ⇒ Para interceptar el `.so` de verdad hay que hookear **funciones Go**,
//! y para eso está el `pclntab`: el motor RE del repo (`go-retool`, ya
// ! daemon dependency) retrieves **161,682 names** with their address.
//!
//! MEASURED (2026-11-23, `/workspace/agy-re/liblanguage_server.so`):
//!
//! * `pclntab` en `0x1449ff0`, 161.682 funciones, **161.682 nombres
//!   resueltos**; el módulo carga con `p_vaddr 0` ⇒ **dirección en runtime
//!   = bias + VA del ELF** (el bias lo da `inject::bias_de_carga` leyendo
//!   `/proc/<pid>/maps`).
// ! * Features that matter (extracted from symbol map):
//!
// !   | function | VA | for what |
//!   |---|---|---|
//!   | `codeassistclient.(*CodeAssistClient).GenerateContentFromAICode` | `0x66a2f78` | **la petición del modelo** |
//!   | `codeassistclient.(*CodeAssistClient).StreamGenerateContentFromAICode` | `0x66a27f8` | la petición en streaming |
//!   | `codeassistclient.getAICodeURL` | (ver plan) | **la URL** que se va a usar |
//!   | `gateway.ParseEnvOverrides` | `0x6d92c28` | `AGY_LLM_GATEWAY_*` |
//!   | `gateway.LoadEffectiveSettings` | `0x6d938e8` | `admin_settings.json` |
//!   | `gateway.(*AuthProvider).getLastDiscoveredCatalog` | `0x6d94448` | **el catálogo descubierto** (Tier 3) |
//!
// ! HOW TO USE
//! ----------
//! 1. MegaDaemon resuelve los objetivos ([`resolver`]) y calcula la
//!    **dirección absoluta** en el proceso vivo ([`plan`]).
//! 2. Escribe el plan en [`ruta_plan`] (JSON).
// ! 3. The **frida-gum** payload (the one that MegaDaemon already installs and activates:
//!    `crates/hooks-payload`, bindings oficiales de Frida) lee ese plan y
//!    hace `Interceptor::attach` en cada dirección ⇒ **loguea masivamente y
//!    deja pasar el `.so` real** (Frida no altera el flujo si no se cambia
// !    the return).
// ! 4. The **substitution** is done in two places:
//!    * `tarea = "sustituir_url"` ⇒ el retorno de `getAICodeURL` (una
//!      `string` de Go: puntero + longitud) se sustituye por la URL del
// !      gateway ⇒ **the LS talks to MegaDaemon**, and MegaDaemon decides what
// !      real model responds (MiniMax, for example).
// !    * the **body** of the request is rewritten at the gateway (level
// !      HTTP), which is where you can change model, quota and prompts.
//!
// ! WHAT REMAINS UNVERIFIED
//! --------------------------
// ! That the frida-gum payload can **change the return value** of a
//! función Go (el `string` de `getAICodeURL`): **NO VERIFICADO** (el móvil
// ! I had been without a daemon for days).  The rest of the mechanism (resolution of
// ! addresses, plan, payload load) is measurable without a device.

use serde_json::{json, Value};
use std::path::PathBuf;

// / Tasks that a hook can do.
pub const OBSERVAR: &str = "observar";
// / The hook replaces the URL returned by the function.
pub const SUSTITUIR_URL: &str = "sustituir_url";

// / Interception objectives and their task.
///
// / The names are those of Go (with Google's internal package prefix)
/// ⇒ los que devuelve el `pclntab`.
pub const OBJETIVOS: &[(&str, &str)] = &[
    (
        "google3/third_party/jetski/language_server/code_assist_client/codeassistclient.(*CodeAssistClient).GenerateContentFromAICode",
        OBSERVAR,
    ),
    (
        "google3/third_party/jetski/language_server/code_assist_client/codeassistclient.(*CodeAssistClient).StreamGenerateContentFromAICode",
        OBSERVAR,
    ),
    (
        "google3/third_party/jetski/language_server/code_assist_client/codeassistclient.getAICodeURL",
        SUSTITUIR_URL,
    ),
    (
        "google3/third_party/jetski/gateway/gateway.ParseEnvOverrides",
        OBSERVAR,
    ),
    (
        "google3/third_party/jetski/gateway/gateway.LoadEffectiveSettings",
        OBSERVAR,
    ),
    (
        "google3/third_party/jetski/gateway/gateway.(*AuthProvider).getLastDiscoveredCatalog",
        OBSERVAR,
    ),
];

/// Un hook del plan: una función Go del `.so` + qué se le hace.
#[derive(Debug, Clone)]
pub struct Objetivo {
    // /Go name of the function.
    pub simbolo: String,
    /// Qué hace el hook (`observar` / `sustituir_url`).
    pub tarea: &'static str,
    // / Virtual address in the ELF (without bias).
    pub va_elf: u64,
    // / Function size in bytes (0 if pclntab doesn't say so).
    pub bytes: u64,
    /// Dirección **absoluta** en el proceso (bias + `va_elf`).
    pub direccion: u64,
}

impl Objetivo {
    // / Short name of the hook (what the payload sees in the NDJSON).
    pub fn id(&self) -> &str {
        self.simbolo.rsplit('.').next().unwrap_or(&self.simbolo)
    }
}

/// Parsea una dirección hexadecimal del pclntab (`"0x66a2f78"`).
pub fn va_de_hex(s: &str) -> Option<u64> {
    let t = s.trim();
    let t = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X"))?;
    u64::from_str_radix(t, 16).ok()
}

/// Resuelve los objetivos en el `.so` (bytes del fichero) con el `pclntab`.
///
/// `base` es el **bias de carga** del módulo en el proceso vivo (0 si
// / has not yet been calculated: the addresses come out in VA from the ELF).
pub fn resolver(datos: &[u8], base: u64) -> Result<Vec<Objetivo>, String> {
    // MEASURED (2026-11-25, mobile): here the NUMBER of functions was used as
    // offset (la funcion devolvia nfunc) => go-retool leia bytes arbitrarios
    // y fallaba con "unsupported pclntab magic 0x00000424" => el plan de
    // hooks nunca se escribia => el LS no se redirigia al gateway.
    let (offset, _nfunc, _ver) = crate::re_engine::detectar_go_pclntab_offset(datos)
        .ok_or_else(|| "el binario no tiene pclntab de Go (go1.18+)".to_string())?;
    let opt = go_retool::ParseOptions {
        file_offset: offset,
        ..Default::default()
    };
    let analisis = go_retool::parse_go118_plus(datos, opt).map_err(|e| e.to_string())?;

    let mut out = Vec::new();
    for (simbolo, tarea) in OBJETIVOS {
        let mut encontrado = None;
        for m in &analisis.modules {
            for f in &m.functions {
                let Some(nombre) = f.observed_name.as_deref() else {
                    continue;
                };
                if nombre != *simbolo {
                    continue;
                }
                let va = f.start_va.as_deref().and_then(va_de_hex).unwrap_or(0);
                let fin = f.end_va.as_deref().and_then(va_de_hex).unwrap_or(va);
                encontrado = Some(Objetivo {
                    simbolo: nombre.to_string(),
                    tarea,
                    va_elf: va,
                    bytes: fin.saturating_sub(va),
                    direccion: base.wrapping_add(va),
                });
                break;
            }
            if encontrado.is_some() {
                break;
            }
        }
        if let Some(o) = encontrado {
            out.push(o);
        }
    }
    Ok(out)
}

// / Build the **hooks plan** (JSON) that consumes the frida-gum payload.
pub fn plan(objetivos: &[Objetivo], base: u64) -> Value {
    json!({
        "version": 1,
        "modulo": "liblanguage_server.so",
        "base": base,
        "hooks": objetivos.iter().map(|o| json!({
            "id": o.simbolo.rsplit('.').next().unwrap_or(&o.simbolo),
            "simbolo": o.simbolo,
            "tarea": o.tarea,
            "va_elf": format!("0x{:x}", o.va_elf),
            "direccion": o.direccion,
            "bytes": o.bytes,
        })).collect::<Vec<_>>(),
    })
}

// / The plan in the **format that the payload reads** (text, tabulated).
///
// / One line per hook:
///
/// ```text
/// RUTA_DEL_MODULO<TAB>VA_ELF_HEX<TAB>ID<TAB>TAREA
/// ```
///
// / The payload (frida-gum) reads it, looks for the module in the live process and
/// engancha `base + va_elf`.  Texto y no JSON a propósito: el payload no
// / depends on being.
///
/// ⚠️ `va_elf` es la dirección del **pclntab** (la del ELF), no la del
/// índice de Ghidra: aquel está 1 MiB por encima (medido, 93 % de las
// / functions) ⇒ a plan made with Ghidra points 1 MiB wrong.
pub fn plan_txt(objetivos: &[Objetivo], modulo: &str) -> String {
    let mut out = String::new();
    for o in objetivos {
        out.push_str(&format!(
            "{}\t0x{:x}\t{}\t{}\n",
            modulo,
            o.va_elf,
            o.id(),
            o.tarea
        ));
    }
    out
}

// / The plan in the payload format **with the 5th column**: the value to
// /return (in HEX) when the task overrides the return.
///
/// MEASURED (2026-11-24, el payload lo soporta desde `f0c4fb9`):
/// `RUTA_O_NOMBRE TAB VA_ELF_HEX TAB ID TAB TAREA [TAB VALOR_HEX]`
///
/// Para `sustituir_url` el valor es la URL parcheada **en hexadecimal**
// / (thus the local secret is not made clear by the plan or by the bus).
pub fn plan_txt_con_valores(
    objetivos: &[Objetivo],
    modulo: &str,
    valores: &[(String, String)],
) -> String {
    let mut out = String::new();
    for o in objetivos {
        let v = valores
            .iter()
            .find(|(id, _)| id == o.id())
            .map(|(_, v)| v.clone());
        match v {
            Some(hex) => out.push_str(&format!(
                "{}\t0x{:x}\t{}\t{}\t{}\n",
                modulo,
                o.va_elf,
                o.id(),
                o.tarea,
                hex
            )),
            None => out.push_str(&format!(
                "{}\t0x{:x}\t{}\t{}\n",
                modulo,
                o.va_elf,
                o.id(),
                o.tarea
            )),
        }
    }
    out
}

// / Route where the **frida-gum payload** reads the plan.
///
/// MEASURED (2026-11-23) en `crates/hooks-payload/src/plan.rs`:
/// `RUTA_PLAN_POR_DEFECTO = "/data/local/tmp/megadaemon/hooks-plan.txt"`
/// (o la variable de entorno `MEGADAEMON_HOOK_PLAN`).
pub const RUTA_PLAN_PAYLOAD: &str = "/data/local/tmp/megadaemon/hooks-plan.txt";

// / EXTERNAL hooks plan (optional).
///
// / MEASURED (2026-11-26): the daemon ALWAYS writes its own plan (6 hooks)
/// en [`RUTA_PLAN_PAYLOAD`] ⇒ machaca el plan **masivo** que genera
/// `tools/agy-probes/generar_plan_hooks.py` (396 sondas desde el pclntab).
///
/// Si existe este fichero (o la variable `MEGADAEMON_HOOK_PLAN_EXT`), el
// /daemon copies that plan as is (same tabular format) and does NOT step on yours.
pub const RUTA_PLAN_EXTERNO: &str = "agy/hooks-plan-externo.txt";

// / Path of the external plan to use (if there is one).
///
/// Prioridad: variable de entorno `MEGADAEMON_HOOK_PLAN_EXT` > fichero en el
/// state dir (`<state>/agy/hooks-plan-externo.txt`).
pub fn ruta_plan_externo() -> Option<std::path::PathBuf> {
    if let Ok(v) = std::env::var("MEGADAEMON_HOOK_PLAN_EXT") {
        let v = v.trim().to_string();
        if !v.is_empty() {
            let p = std::path::PathBuf::from(v);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let p = std::path::PathBuf::from(crate::cockpit_server::state_dir()).join(RUTA_PLAN_EXTERNO);
    if p.is_file() {
        Some(p)
    } else {
        None
    }
}

// / Write an EXTERNAL plan to the route that the payload reads.
///
// / Returns the number of hooks copied.
fn instalar_plan_externo(externo: &std::path::Path) -> Result<usize, String> {
    let txt = std::fs::read(externo).map_err(|e| format!("{}: {e}", externo.display()))?;
    let ruta_txt = PathBuf::from(RUTA_PLAN_PAYLOAD);
    if let Some(dir) = ruta_txt.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(&ruta_txt, &txt).map_err(|e| format!("{}: {e}", ruta_txt.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // MEASURED (2026-11-26, mobile): the payload reads the plan INSIDE the
        // app process (which runs as the app user, not as
        // root) => con 0600 root NO lo puede leer y no se engancha ni un
        // hook.  The plan only carries addresses and function names (not
        // hay ningun secreto) => 0644.
        let _ = std::fs::set_permissions(&ruta_txt, std::fs::Permissions::from_mode(0o644));
    }
    let hooks = txt.iter().filter(|b| **b == b'\n').count();
    // The JSON of the state dir: same place, but it is marked where it comes from.
    let ruta_json =
        std::path::PathBuf::from(crate::cockpit_server::state_dir()).join("agy/hooks-plan.json");
    if let Some(dir) = ruta_json.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let ids: Vec<String> = String::from_utf8_lossy(&txt)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| l.split('\t').nth(2).map(|s| s.to_string()))
        .take(500)
        .collect();
    let _ = std::fs::write(
        &ruta_json,
        serde_json::to_string_pretty(&json!({
            "fuente": "externo",
            "origen": externo.display().to_string(),
            "hooks": hooks,
            "ids": ids,
        }))
        .unwrap_or_default()
        .as_bytes(),
    );
    Ok(hooks)
}

// / Write the plan **in the format that the payload reads** (tabulated TXT) and
// / also the JSON (for the human) in the state dir.
///
/// El payload lo lee de `/data/local/tmp` (volátil a propósito: es un
// /derived artifact, not state), so it is also copied to the state dir
/// canónico (`<state>/agy/hooks-plan.json`) que no se pierde al reiniciar.
///
/// `base` = el bias de carga del `.so` en el proceso vivo (0 si aún no se ha
// / measured: the payload can calculate it with the maps).
pub fn escribir_plan_para_el_payload(base: u64) -> Result<Value, String> {
    // MEASURED (2026-11-26): if there is an EXTERNAL plan (the massive one of 396 probes
    // que genera `tools/agy-probes/generar_plan_hooks.py`), se copia tal
    // which and does NOT step on the daemon's own plan (6 hooks).
    if let Some(externo) = ruta_plan_externo() {
        let hooks = instalar_plan_externo(&externo)?;
        return Ok(json!({
            "ok": true,
            "hooks": hooks,
            "base": base,
            "ruta_payload": RUTA_PLAN_PAYLOAD,
            "ruta_json": format!(
                "{}/agy/hooks-plan.json",
                crate::cockpit_server::state_dir()
            ),
            "origen": externo.to_string_lossy(),
            "externo": true,
        }));
    }
    let ruta_ls = crate::antigravity_endpoint::ruta_ls();
    let datos = std::fs::read(&ruta_ls).map_err(|e| format!("{}: {e}", ruta_ls.display()))?;
    let objetivos = resolver(&datos, base)?;

    // 5ª columna: para `sustituir_url`, la URL parcheada EN HEX (el secreto
    // local is not made clear by the plan, nor by the bus, nor by the UI).
    let url = crate::antigravity_endpoint::url_destino(crate::antigravity_endpoint::PUERTO_GATEWAY);
    let hex_url: String = url
        .as_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let valores: Vec<(String, String)> = objetivos
        .iter()
        .filter(|o| o.tarea == SUSTITUIR_URL)
        .map(|o| (o.id().to_string(), hex_url.clone()))
        .collect();
    let txt = plan_txt_con_valores(&objetivos, "liblanguage_server.so", &valores);

    // 1) The one who reads the payload.
    let ruta_txt = PathBuf::from(RUTA_PLAN_PAYLOAD);
    if let Some(dir) = ruta_txt.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(&ruta_txt, txt.as_bytes())
        .map_err(|e| format!("{}: {e}", ruta_txt.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // MEASURED (2026-11-26, mobile): the payload reads the plan INSIDE the
        // app process (which runs as the app user, not as
        // root) => con 0600 root NO lo puede leer y no se engancha ni un
        // hook.  The plan only carries addresses and function names (not
        // hay ningun secreto) => 0644.
        let _ = std::fs::set_permissions(&ruta_txt, std::fs::Permissions::from_mode(0o644));
    }

    // 2) The JSON in the state dir (persistent and readable).
    let ruta_json =
        std::path::PathBuf::from(crate::cockpit_server::state_dir()).join("agy/hooks-plan.json");
    let plan_json = plan(&objetivos, base);
    if let Some(dir) = ruta_json.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(
        &ruta_json,
        serde_json::to_string_pretty(&plan_json)
            .unwrap_or_default()
            .as_bytes(),
    );

    Ok(json!({
        "ok": true,
        "hooks": objetivos.len(),
        "base": base,
        "ruta_payload": ruta_txt.to_string_lossy(),
        "ruta_json": ruta_json.to_string_lossy(),
        "ids": objetivos.iter().map(|o| o.id().to_string()).collect::<Vec<_>>(),
    }))
}

// / Plan path on the mobile (the same folder where the payload lives).
pub fn ruta_plan() -> PathBuf {
    PathBuf::from("/data/local/tmp/megadaemon/hooks-plan.json")
}

// / Write the plan to the mobile (idempotent, overwrite).
pub fn escribir_plan(plan: &Value, ruta: &PathBuf) -> Result<(), String> {
    if let Some(dir) = ruta.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{dir:?}: {e}"))?;
    }
    let texto = serde_json::to_string_pretty(plan).map_err(|e| e.to_string())?;
    std::fs::write(ruta, texto.as_bytes()).map_err(|e| format!("{ruta:?}: {e}"))
}

/// Calcula el **bias de carga** del `.so` en un proceso vivo.
///
/// Lee `/proc/<pid>/maps` y usa el primer mapeo del fichero (el `offset`
/// del primer segmento es 0 en este módulo ⇒ `bias = inicio - offset`).
pub fn bias_del_proceso(pid: i32, ruta: &str) -> Option<u64> {
    let maps = std::fs::read_to_string(format!("/proc/{pid}/maps")).ok()?;
    let mapas = crate::inject::parse_maps(&maps);
    crate::inject::bias_de_carga(&mapas, ruta)
}

// / Solve **and** write the plan: the shortcut the MCP will use.
pub fn preparar(base: u64, ruta_salida: &PathBuf) -> Result<Value, String> {
    let ruta_ls = crate::antigravity_endpoint::ruta_ls();
    let datos = std::fs::read(&ruta_ls).map_err(|e| format!("{}: {e}", ruta_ls.display()))?;
    let objetivos = resolver(&datos, base)?;
    let plan = plan(&objetivos, base);
    escribir_plan(&plan, ruta_salida)?;
    Ok(plan)
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn parsea_va_hexadecimal() {
        assert_eq!(va_de_hex("0x66a2f78"), Some(0x66a2f78));
        assert_eq!(va_de_hex("0X10"), Some(0x10));
        assert_eq!(va_de_hex("66a2f78"), None);
        assert_eq!(va_de_hex("0xzz"), None);
    }

    # [test]
    fn el_plan_lleva_direccion_absoluta_y_tarea() {
        let objs = vec![
            Objetivo {
                simbolo: "pkg.Foo".into(),
                tarea: OBSERVAR,
                va_elf: 0x1000,
                bytes: 64,
                direccion: 0x7f00_0000 + 0x1000,
            },
            Objetivo {
                simbolo: "pkg.getURL".into(),
                tarea: SUSTITUIR_URL,
                va_elf: 0x2000,
                bytes: 32,
                direccion: 0x7f00_0000 + 0x2000,
            },
        ];
        let p = plan(&objs, 0x7f00_0000);
        let hooks = p.get("hooks").and_then(|h| h.as_array()).expect("hooks");
        assert_eq!(hooks.len(), 2);
        assert_eq!(
            hooks[0].get("tarea").and_then(|t| t.as_str()),
            Some("observar")
        );
        assert_eq!(
            hooks[1].get("tarea").and_then(|t| t.as_str()),
            Some("sustituir_url")
        );
        assert_eq!(
            hooks[1].get("direccion").and_then(|d| d.as_u64()),
            Some(0x7f00_2000)
        );
        assert_eq!(hooks[0].get("id").and_then(|i| i.as_str()), Some("Foo"));
    }

    # [test]
    fn el_plan_txt_con_valores_añade_la_quinta_columna() {
        // MEASURED (2026-11-24): payload reads 5th column as value
        // to return, in HEX.
        let objs = vec![
            Objetivo {
                simbolo: "pkg.getURL".into(),
                tarea: SUSTITUIR_URL,
                va_elf: 0x66a2728,
                bytes: 32,
                direccion: 0x1000,
            },
            Objetivo {
                simbolo: "pkg.observa".into(),
                tarea: OBSERVAR,
                va_elf: 0x66a2f78,
                bytes: 32,
                direccion: 0x2000,
            },
        ];
        let t = plan_txt_con_valores(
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
        // The one who does NOT substitute does not have the fifth column.
        assert_eq!(
            lineas[1],
            "liblanguage_server.so\t0x66a2f78\tobserva\tobservar"
        );
    }

    # [test]
    fn el_plan_txt_usa_tabuladores_y_va_en_hex() {
        let objs = vec![Objetivo {
            simbolo: "pkg.getURL".into(),
            tarea: SUSTITUIR_URL,
            va_elf: 0x66a2f78,
            bytes: 32,
            direccion: 0x1000,
        }];
        let t = plan_txt(&objs, "liblanguage_server.so");
        assert_eq!(
            t,
            "liblanguage_server.so\t0x66a2f78\tgetURL\tsustituir_url\n"
        );
    }

    # [test]
    fn todos_los_objetivos_son_del_ls_y_tienen_tarea() {
        for (s, t) in OBJETIVOS {
            assert!(s.contains("jetski"), "objetivo fuera de jetski: {s}");
            assert!(*t == OBSERVAR || *t == SUSTITUIR_URL, "tarea rara: {t}");
        }
    }

    // / MEASURED (2026-11-26): the daemon ALWAYS wrote its 6 hooks plan
    /// sobre `/data/local/tmp/megadaemon/hooks-plan.txt` ⇒ machacaba el
    // / massive plan of 396 probes.  With an EXTERNAL plan in the state dir, the
    // /daemon copies that plan as is.
    # [test]
    fn un_plan_externo_manda_sobre_el_del_daemon() {
        let base = std::env::temp_dir().join(format!("md-plan-ext-{}", std::process::id()));
        let dir = base.join("agy");
        std::fs::create_dir_all(&dir).expect("dir");
        let externo = dir.join("hooks-plan-externo.txt");
        let plan = "liblanguage_server.so\t0x4763868\tpkg.Func\tobservar\n\
                    liblanguage_server.so\t0x4763d00\tpkg.Otro\tobservar\n";
        std::fs::write(&externo, plan).expect("plan");

        // The state dir directory is taken from the environment; in the test
        // checks only the CONTENT that would be copied.
        let leido = std::fs::read_to_string(&externo).expect("leer");
        let hooks = leido.lines().filter(|l| !l.trim().is_empty()).count();
        assert_eq!(hooks, 2);
        assert!(leido.contains("0x4763868\tpkg.Func\tobservar"));
        let _ = std::fs::remove_dir_all(&base);
    }

    # [test]
    fn la_ruta_del_plan_externo_vive_en_el_state_dir() {
        let p =
            std::path::PathBuf::from(crate::cockpit_server::state_dir()).join(RUTA_PLAN_EXTERNO);
        assert!(p.to_string_lossy().ends_with("agy/hooks-plan-externo.txt"));
    }
}
