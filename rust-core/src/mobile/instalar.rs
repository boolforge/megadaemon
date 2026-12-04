//! **Instalador nativo** del móvil (porta `deploy/instalador-megadaemon.sh`).
//!
//! QUÉ HACÍA EL SHELL
//! ------------------
//! `deploy/instalador-megadaemon.sh` (802 líneas) era el "instalador único":
//! dejaba el MegaDaemon del usuario (PC + móvil) en un estado conocido y
//! verificado.  Sus ocho pasos:
//!
//! 1. **Credencial unificada**: la key del daemon vive en **un** sitio
//!    (`<state_dir>/megadaemon_api.key`).  Si ese directorio está vacío el
//!    daemon rechaza CUALQUIER key ⇒ 403 a toda la flota (no es caducidad).
//! 2. **Binario ARM64 verificado** desde el release real: sha256 + cabecera
//!    ELF aarch64 + instalación atómica + rollback.
//! 3. **Supervisor persistente** (PPID 1) con `MEGADAEMON_STATE_DIR`.
//! 4. **Un solo cloudflared** y la URL vigente en el fichero canónico.
//! 5. **CSC legal**: la feature de grabación debe ser
//!    `RecordingAllowedByMenu,disclaimer_latin` (con `RecordingAllowed` a
//!    secas la grabación de llamadas es AUTOMÁTICA y SILENCIOSA).
//! 6. Limpieza de procesos basura (sólo lo demostrablemente nuestro).
//! 7. **Arranque automático** (`service.d` de Magisk).
//! 8. Publicación del canal al repo (para que la flota no se ciegue).
//!
//! QUÉ CAMBIA AL PORTARLO
//! ----------------------
//! * El stack se instala desde [`crate::stack::STACK`] (fuente única), no desde
//!   una lista propia: si el stack cambia, el instalador cambia con él.
//! * La descarga y la verificación del binario **NO se reimplementan**: se
//!   delega en [`crate::self_update::aplicar`], que ya descarga, verifica el
//!   SHA-256, **ejecuta `self-test` antes de instalar**, deja el `.prev` y
//!   anota `binario_malo.sha256` para no entrar en bucle.
//! * El CSC ya es nativo (`csc-patch` / `csc-verify`): se invoca al binario,
//!   no se reimplementa el parche OMC.
//! * El inventario de procesos **no forkea por PID** ([`crate::procs`]).
//! * Los secretos **no se imprimen**: sólo su `sha16`.
//!
//! Autor: sesión root de MegaDaemon (2026-11-30).

use std::path::Path;

use crate::repair_environment::{Estado, Veredicto};

use super::{eslabon, veredicto};

/// Modo del instalador.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modo {
    /// Sólo lee: no toca nada (es el modo por defecto del shell).
    Diagnostico,
    /// Arregla de verdad.
    Instalar,
    /// Comprueba la propia lógica sin tocar nada.
    Selftest,
}

/// ¿Dónde se está instalando?
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destino {
    /// Se detecta solo.
    Auto,
    /// En el móvil.
    Movil,
    /// En el PC (el móvil se alcanza por adb: eso lo hace otro frente).
    Pc,
}

/// Opciones del instalador (el equivalente de los flags del shell).
#[derive(Debug, Clone)]
pub struct Opciones {
    /// Modo.
    pub modo: Modo,
    /// Destino.
    pub destino: Destino,
    /// Valor de la feature CSC de grabación.
    ///
    /// MEASURED: el valor por defecto del shell (`RecordingAllowed`) deja la
    /// grabación **automática y silenciosa** ⇒ en España es delito (art. 197
    /// CP) y vulnera el GDPR.  El valor correcto lleva aviso por voz:
    /// `RecordingAllowedByMenu,disclaimer_latin`.
    pub csc_valor: String,
    /// No tocar el CSC.
    pub sin_csc: bool,
    /// Matar también los workers del language server de Antigravity.
    pub purgar_antigravity: bool,
    /// No publicar el canal al repo.
    pub sin_publicar: bool,
    /// Recompilar el ARM64 desde el fuente (sólo tiene sentido en un PC).
    pub build: bool,
    /// ¿Se toca el binario?  (false = diagnóstico y pruebas)
    pub actualizar_binario: bool,
    /// ¿Se reinicia el supervisor?  (false = pruebas)
    pub reiniciar: bool,
    /// Modo simulación (`--dry-run`): se dice qué se haría, pero **no se
    /// mata ningún proceso ni se reinicia nada**.
    pub simular: bool,
}

impl Default for Opciones {
    fn default() -> Self {
        Opciones {
            modo: Modo::Diagnostico,
            destino: Destino::Auto,
            // MEASURED: por defecto el valor **con aviso** (el del shell era el
            // peligroso: grabación automática y silenciosa).
            csc_valor: "RecordingAllowedByMenu,disclaimer_latin".to_string(),
            sin_csc: false,
            purgar_antigravity: false,
            sin_publicar: false,
            build: false,
            actualizar_binario: true,
            reiniciar: true,
            simular: false,
        }
    }
}

/// Lo que se ha matado en la limpieza de procesos.
#[derive(Debug, Clone, Default)]
pub struct Limpieza {
    /// (pid, motivo) de los matados.
    pub matados: Vec<(i32, String)>,
    /// PIDs que se han conservado.
    pub conservados: Vec<i32>,
}

impl Limpieza {
    /// A JSON.
    pub fn a_json(&self) -> serde_json::Value {
        serde_json::json!({
            "matados": self.matados.iter().map(|(p, m)| serde_json::json!({"pid": p, "motivo": m})).collect::<Vec<_>>(),
            "conservados": self.conservados,
            "total_matados": self.matados.len(),
        })
    }
}

/// **INSTALA** (o diagnostica) el móvil.
///
/// Es **idempotente**: instalar dos veces deja EXACTAMENTE el mismo estado.
pub fn instalar(cfg: &super::Config, opts: &Opciones) -> Veredicto {
    match opts.modo {
        Modo::Diagnostico => diagnostics(cfg),
        Modo::Selftest => selftest(cfg),
        Modo::Instalar => instalar_de_verdad(cfg, opts),
    }
}

/// Diagnóstico: **no toca nada**.
pub fn diagnostics(cfg: &super::Config) -> Veredicto {
    let mut eslabones = Vec::new();

    // 1) el daemon
    match super::pid_del_daemon() {
        Some(pid) => eslabones.push(eslabon(
            "daemon",
            Estado::Ok,
            &format!("vivo (pid {pid})"),
            "nada",
            false,
        )),
        None => eslabones.push(eslabon(
            "daemon",
            Estado::Aviso,
            "no hay ningun proceso megadaemon-core",
            "arranca el supervisor (/data/adb/service.d/99-megadaemon.sh)",
            false,
        )),
    }

    // 2) el binario
    let bin = cfg.binario();
    match crate::stack::hash_de(&bin) {
        Some(h) => eslabones.push(eslabon(
            "binario",
            Estado::Ok,
            &format!("{} (sha256 {})", bin.display(), &h[..16.min(h.len())]),
            "nada",
            false,
        )),
        None => eslabones.push(eslabon(
            "binario",
            Estado::Fallo,
            &format!("{} NO existe", bin.display()),
            "instalar una build (auto-actualizador o release)",
            true,
        )),
    }

    // 3) la credencial (sólo su huella: el secreto NO se imprime)
    let key = cfg.ruta_api_key();
    if key.exists() {
        let huella = super::sha16(&std::fs::read_to_string(&key).unwrap_or_default());
        eslabones.push(eslabon(
            "credencial",
            Estado::Ok,
            &format!("presente en {} (sha16 {huella})", key.display()),
            "nada",
            false,
        ));
    } else {
        eslabones.push(eslabon(
            "credencial",
            Estado::Fallo,
            &format!("NO hay API key en {}", key.display()),
            "copiar la key al state_dir (si no, 403 a toda la flota)",
            true,
        ));
    }

    // 4) el stack (la fuente única)
    let estado_stack = crate::stack::estado_json(&crate::stack::Config {
        prefijo: cfg.prefijo.clone(),
        android: cfg.android,
    });
    let desfasados = estado_stack
        .get("desfasados")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    eslabones.push(eslabon(
        "stack",
        if desfasados == 0 {
            Estado::Ok
        } else {
            Estado::Aviso
        },
        &format!("{desfasados} fichero(s) desfasados de {}", cfg.prefijo),
        "reconciliar (stack::reconciliar)",
        false,
    ));

    // 5) el supervisor
    let st = crate::supervisor::estado();
    eslabones.push(eslabon(
        "supervisor",
        if st.get("vigente").and_then(|v| v.as_bool()) == Some(true) {
            Estado::Ok
        } else {
            Estado::Aviso
        },
        &format!(
            "{}",
            st.get("ruta")
                .and_then(|v| v.as_str())
                .unwrap_or(crate::supervisor::RUTA_SERVICE_D)
        ),
        "instalar el supervisor (supervisor::instalar)",
        false,
    ));

    // 6) el túnel
    match super::url_vigente(cfg) {
        Some(u) => eslabones.push(eslabon(
            "tunel",
            Estado::Ok,
            &format!("{u} (sha16 {})", super::sha16(&u)),
            "nada",
            false,
        )),
        None => eslabones.push(eslabon(
            "tunel",
            Estado::Aviso,
            "no se encuentra la URL del tunel",
            "mirar el log del tunel",
            false,
        )),
    }

    veredicto(eslabones)
}

/// Autocomprobación: **no toca nada**.
pub fn selftest(cfg: &super::Config) -> Veredicto {
    let mut eslabones = Vec::new();

    eslabones.push(eslabon(
        "prefijo",
        if Path::new(&cfg.prefijo).exists() {
            Estado::Ok
        } else {
            Estado::Aviso
        },
        &cfg.prefijo,
        "nada",
        false,
    ));

    eslabones.push(eslabon(
        "state_dir",
        if Path::new(&cfg.state_dir).exists() {
            Estado::Ok
        } else {
            Estado::Aviso
        },
        &cfg.state_dir,
        "nada",
        false,
    ));

    // El inventario de procesos TIENE que responder (y sin forkear).
    let n = crate::procs::procesos().len();
    eslabones.push(eslabon(
        "inventario",
        Estado::Ok,
        &format!("{n} proceso(s) leidos sin forkar"),
        "nada",
        false,
    ));

    // El stack embebido tiene que estar completo.
    eslabones.push(eslabon(
        "stack_embebido",
        if crate::stack::STACK.is_empty() {
            Estado::Fallo
        } else {
            Estado::Ok
        },
        &format!("{} entradas", crate::stack::STACK.len()),
        "nada",
        false,
    ));

    veredicto(eslabones)
}

/// La instalación de verdad.
fn instalar_de_verdad(cfg: &super::Config, opts: &Opciones) -> Veredicto {
    let mut eslabones = Vec::new();

    // --- 1) credencial unificada -----------------------------------------
    eslabones.push(paso_credencial(cfg));

    // --- 2) el stack (fuente ÚNICA: crate::stack::STACK) ----------------
    eslabones.push(paso_stack(cfg));

    // --- 3) el binario (delegado en self_update: descarga + sha256 + test)
    if opts.actualizar_binario {
        eslabones.push(paso_binario(cfg));
    } else {
        eslabones.push(eslabon(
            "binario",
            Estado::Ok,
            "no se toca (--sin-binario)",
            "nada",
            false,
        ));
    }

    // --- 4) reinicio del daemon ------------------------------------------
    if opts.reiniciar && !opts.simular {
        crate::stack::reiniciar_supervisor();
        eslabones.push(eslabon(
            "supervisor_reiniciado",
            Estado::Reparado,
            "se ha relanzado el supervisor canonico",
            "nada",
            false,
        ));
    }

    // --- 5) limpieza de procesos basura ----------------------------------
    let limpieza = limpiar_procesos(cfg, opts.purgar_antigravity, opts.simular);
    eslabones.push(eslabon(
        "limpieza",
        if limpieza.matados.is_empty() {
            Estado::Ok
        } else {
            Estado::Reparado
        },
        &format!("{} proceso(s) matados", limpieza.matados.len()),
        "nada",
        false,
    ));

    // --- 6) túnel: la URL en los tres sitios ------------------------------
    eslabones.push(paso_tunel(cfg));

    // --- 7) el canal al repo (para que la flota no se ciegue) -------------
    if opts.sin_publicar {
        eslabones.push(eslabon(
            "canal",
            Estado::Ok,
            "omitido (--sin-publicar)",
            "nada",
            false,
        ));
    } else {
        eslabones.push(paso_canal(cfg));
    }

    // --- 8) CSC: la feature de grabación ---------------------------------
    if opts.sin_csc {
        eslabones.push(eslabon(
            "csc",
            Estado::Ok,
            "omitido (--sin-csc)",
            "nada",
            false,
        ));
    } else {
        eslabones.push(paso_csc(cfg, &opts.csc_valor));
    }

    // --- 9) verificación real ---------------------------------------------
    eslabones.push(paso_verificacion(cfg));

    veredicto(eslabones)
}

/// Paso 1: la credencial en **un solo sitio**.
fn paso_credencial(cfg: &super::Config) -> crate::repair_environment::Eslabon {
    match unificar_credencial(cfg) {
        Ok((origen, huella)) => eslabon(
            "credencial",
            Estado::Reparado,
            &format!("unificada desde {origen} (sha16 {huella})"),
            "nada",
            false,
        ),
        Err(e) => eslabon(
            "credencial",
            Estado::Fallo,
            &e,
            "copiar la key al state_dir (si no, 403 a toda la flota)",
            true,
        ),
    }
}

/// **Unifica la credencial**: busca la API key en los sitios conocidos y la
/// deja en `<state_dir>/megadaemon_api.key` con modo `0600`.
///
/// Devuelve `(origen, sha16)`.  El secreto **nunca** sale de aquí.
pub fn unificar_credencial(cfg: &super::Config) -> Result<(String, String), String> {
    let destino = cfg.ruta_api_key();
    let candidatos = candidatos_de_key(cfg);

    // Ya está donde tiene que estar y con el modo correcto: no se toca.
    if destino.is_file() {
        let contenido = std::fs::read_to_string(&destino).unwrap_or_default();
        if !contenido.trim().is_empty() {
            crate::util_fs::set_mode(&destino, 0o600);
            return Ok((destino.display().to_string(), super::sha16(&contenido)));
        }
    }

    for c in candidatos {
        let Ok(contenido) = std::fs::read_to_string(&c) else {
            continue;
        };
        if contenido.trim().is_empty() {
            continue;
        }
        // MEASURED: se escribe de forma ATÓMICA y con el modo puesto en el
        // momento de crearlo (`write_atomic` lo hace así) ⇒ no hay ni un
        // instante con la key legible por otros.
        crate::util_fs::write_atomic(&destino, contenido.as_bytes(), 0o600)
            .map_err(|e| format!("no se pudo escribir {}: {e}", destino.display()))?;
        return Ok((c.display().to_string(), super::sha16(&contenido)));
    }

    Err(format!(
        "no encuentro la API key en ninguno de los sitios conocidos (state_dir {} incluido)",
        cfg.state_dir
    ))
}

/// Los sitios donde puede estar la API key (en orden de preferencia).
fn candidatos_de_key(cfg: &super::Config) -> Vec<std::path::PathBuf> {
    let mut v = Vec::new();
    let nombres = ["megadaemon_api.key", "megadaemon_api.keys"];
    let dirs = [
        cfg.state_dir.clone(),
        format!("{}/state", cfg.prefijo),
        super::PREFIJO_LEGACY.to_string(),
        format!("{}/state", super::PREFIJO_LEGACY),
    ];
    for d in dirs {
        for n in nombres {
            v.push(Path::new(&d).join(n));
        }
    }
    v
}

/// Paso 2: instala el stack desde [`crate::stack::STACK`].
fn paso_stack(cfg: &super::Config) -> crate::repair_environment::Eslabon {
    let inf = instalar_stack(cfg);
    if inf.ok() {
        eslabon(
            "stack",
            if inf.escritos.is_empty() {
                Estado::Ok
            } else {
                Estado::Reparado
            },
            &format!(
                "{} escrito(s), {} ya ok, {} borrado(s)",
                inf.escritos.len(),
                inf.correctos.len(),
                inf.borrados.len()
            ),
            "nada",
            false,
        )
    } else {
        eslabon(
            "stack",
            Estado::Fallo,
            &format!("{} escritura(s) fallida(s)", inf.fallidos.len()),
            "revisar permisos (hace falta root)",
            true,
        )
    }
}

/// Instala el stack del móvil **desde la lista embebida**.
///
/// Ésta es la **fuente única**: no hay una copia de la lista de ficheros en
/// este módulo.  `STACK` es la que se reconcilia.
pub fn instalar_stack(cfg: &super::Config) -> crate::stack::Informe {
    let sc = crate::stack::Config {
        prefijo: cfg.prefijo.clone(),
        android: cfg.android,
    };
    crate::stack::reconciliar(&sc)
}

/// Paso 3: el binario (delegado en `self_update`, que ya verifica el sha256
/// y ejecuta `self-test` **antes** de instalar).
fn paso_binario(cfg: &super::Config) -> crate::repair_environment::Eslabon {
    let bin = cfg.binario();
    match crate::self_update::aplicar(&bin) {
        Ok(r) => eslabon(
            "binario",
            if r.instalado {
                Estado::Reparado
            } else {
                Estado::Ok
            },
            &r.detalle,
            "nada",
            false,
        ),
        Err(e) => eslabon(
            "binario",
            Estado::Fallo,
            &e,
            "no se instala nada sin verificar (el actual sigue intacto)",
            true,
        ),
    }
}

/// Paso 6: la URL del túnel en los tres sitios (estado, prefijo y sdcard).
fn paso_tunel(cfg: &super::Config) -> crate::repair_environment::Eslabon {
    let Some(url) = super::url_vigente(cfg) else {
        return eslabon(
            "tunel",
            Estado::Aviso,
            "no se encuentra la URL del tunel",
            "mirar el log del tunel",
            false,
        );
    };
    // MEASURED (2026-11-21): el watchdog publicaba la URL en
    // `/data/local/tmp/megadaemon/tunnel.url`, pero el daemon (y la flota)
    // leen `<state_dir>/tunnel.url` ⇒ el "quick" salía VACÍO.  Se escribe en
    // LOS DOS sitios (y en `/sdcard`, que es lo que lee el PC).
    let mut errores: Vec<String> = Vec::new();
    let sdcard = Path::new("/sdcard/megadaemon.url");
    let destinos = [
        cfg.ruta_tunnel_url(),
        Path::new(&cfg.prefijo).join("tunnel.url"),
        // `/sdcard` sólo si YA existe (no se crea: es la tarjeta del móvil).
        sdcard.to_path_buf(),
    ];
    for d in destinos {
        if d.starts_with("/sdcard") && !Path::new("/sdcard").is_dir() {
            continue;
        }
        if let Err(e) = super::escribir_url(&d, &url) {
            errores.push(format!("{}: {e}", d.display()));
        }
    }
    if errores.is_empty() {
        eslabon(
            "tunel",
            Estado::Reparado,
            &format!("URL escrita (sha16 {})", super::sha16(&url)),
            "nada",
            false,
        )
    } else {
        eslabon(
            "tunel",
            Estado::Aviso,
            &format!(
                "URL conocida pero no se pudo escribir en todas partes: {}",
                errores.join("; ")
            ),
            "nada",
            false,
        )
    }
}

/// Paso 7: publica el canal al repo (para que la flota no se ciegue).
///
/// Se delega en el binario (`megadaemon-core channel publish`): la lógica de
/// publicación YA es nativa ([`crate::channel`]) y no se reimplementa aquí.
fn paso_canal(cfg: &super::Config) -> crate::repair_environment::Eslabon {
    let bin = cfg.binario();
    if !bin.is_file() {
        return eslabon(
            "canal",
            Estado::Aviso,
            "no hay binario: no se puede publicar el canal",
            "instalar el binario y reintentar",
            false,
        );
    }
    match std::process::Command::new(&bin)
        .arg("channel")
        .arg("publish")
        .stdin(std::process::Stdio::null())
        .output()
    {
        Ok(o) if o.status.success() => eslabon(
            "canal",
            Estado::Reparado,
            "publicado en el repo (state/channel.json)",
            "nada",
            false,
        ),
        Ok(o) => eslabon(
            "canal",
            Estado::Aviso,
            &format!(
                "la publicacion no confirmo (codigo {}): {}",
                o.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&o.stderr).trim()
            ),
            "mirar el log del daemon",
            false,
        ),
        Err(e) => eslabon(
            "canal",
            Estado::Aviso,
            &format!("no se pudo ejecutar el binario: {e}"),
            "nada",
            false,
        ),
    }
}

/// Paso 8: el CSC (la feature de grabación).
///
/// MEASURED: con `RecordingAllowed` a secas la grabación de llamadas es
/// AUTOMÁTICA y SILENCIOSA (delito en España, art. 197 CP, y vulnera el
/// GDPR).  El motor del parche ya es nativo (`csc-patch`/`csc-verify`): aquí
/// sólo se invoca al binario con el valor pedido.
fn paso_csc(cfg: &super::Config, valor: &str) -> crate::repair_environment::Eslabon {
    let bin = cfg.binario();
    if !bin.is_file() {
        return eslabon(
            "csc",
            Estado::Aviso,
            "no hay binario: no se puede comprobar el CSC",
            "instalar el binario y reintentar",
            false,
        );
    }
    let salida = std::process::Command::new(&bin)
        .arg("csc-patch")
        .arg("--value")
        .arg(valor)
        .arg("--apply")
        .stdin(std::process::Stdio::null())
        .output();
    match salida {
        Ok(o) if o.status.success() => eslabon(
            "csc",
            Estado::Reparado,
            &format!("feature de grabacion = {valor}"),
            "nada",
            false,
        ),
        Ok(o) => eslabon(
            "csc",
            Estado::Aviso,
            &format!(
                "el parche CSC no se pudo aplicar (codigo {}): {}",
                o.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&o.stderr).trim()
            ),
            "revisar el modulo Magisk de CSC",
            false,
        ),
        Err(e) => eslabon(
            "csc",
            Estado::Aviso,
            &format!("no se pudo ejecutar el binario: {e}"),
            "nada",
            false,
        ),
    }
}

/// Paso 9: la verificación real (el puerto del cockpit).
fn paso_verificacion(cfg: &super::Config) -> crate::repair_environment::Eslabon {
    if super::puerto_escuchando(cfg.puerto) {
        eslabon(
            "salud",
            Estado::Ok,
            &format!("127.0.0.1:{} escuchando", cfg.puerto),
            "nada",
            false,
        )
    } else {
        eslabon(
            "salud",
            Estado::Aviso,
            &format!("127.0.0.1:{} NO escucha", cfg.puerto),
            "el supervisor lo relanza; si no, revisar el log",
            false,
        )
    }
}

/// **Limpia los procesos basura**: sólo lo demostrablemente nuestro.
///
/// REGLA (MEASURED 2026-11-30): **nunca** se matan los ascendientes de este
/// proceso (matar al padre deja la instalación a medias y puede tumbar la
/// sesión de Termux).
///
/// Y **nunca se forkea por PID** al recorrer `/proc`: todo el inventario sale
/// de [`crate::procs::procesos`].
///
/// Y sólo se toca lo que es **demostrablemente de esta instalación**:
/// * el daemon: su `argv` lleva el prefijo (`$PREFIX/megadaemon-core`);
/// * las herramientas de una sola ejecución: su `argv` lleva el prefijo o la
///   ruta de Termux (`/data/data/com.termux/`);
/// * cloudflared: su `argv` lleva el prefijo o la ruta de Termux.
///
/// MEASURED (2026-11-30): sin este filtro, un `instalar` en un host que tenga
/// OTROS `megadaemon-core` (otro nodo, otro agente) los mataría: el proceso
/// ajeno no se puede tocar sólo por llamarse igual.
///
/// `simular = true` ⇒ **no se mata nada**, sólo se dice qué se mataría
/// (modo `--dry-run`: es lo que se usa en las pruebas y en el diagnóstico).
pub fn limpiar_procesos(cfg: &super::Config, purgar_antigravity: bool, simular: bool) -> Limpieza {
    let mut out = Limpieza::default();
    let nuestros = super::ancestros();

    // Los procesos que son de esta instalación (y sólo ellos).
    let pids_nuestros = |aguja: &str| -> Vec<i32> {
        super::pids_con_aguja(aguja)
            .into_iter()
            .filter(|pid| proceso_de_esta_instalacion(*pid, &cfg.prefijo))
            .collect()
    };

    let matar = |pid: i32, motivo: &str, out: &mut Limpieza| {
        if nuestros.contains(&pid) {
            return;
        }
        if simular {
            out.matados.push((pid, motivo.to_string()));
            return;
        }
        if crate::procs::senal(pid, crate::procs::SIGKILL) {
            out.matados.push((pid, motivo.to_string()));
        }
    };

    // 1) nuestras herramientas de una sola ejecución: si siguen vivas, están
    //    ATASCADAS.
    let atascadas = [
        "md-clipboard",
        "md-dict",
        "md-lan-listen",
        "npu-probe",
        "adbonly",
        "duckdns-updater",
        "channel-publish",
    ];
    for patron in atascadas {
        for pid in pids_nuestros(patron) {
            matar(
                pid,
                &format!("{patron}: tool de una sola ejecucion atascado"),
                &mut out,
            );
        }
    }

    // 2) cloudflared duplicado: cada uno tiene su hostname y roban tráfico.
    let cfs = pids_nuestros("cloudflared");
    for (i, pid) in cfs.iter().enumerate() {
        if i == 0 {
            out.conservados.push(*pid);
            continue;
        }
        matar(
            *pid,
            "cloudflared sobrante (el hostname cambia en cada uno)",
            &mut out,
        );
    }

    // 3) megadaemon-core duplicado.
    let daemons = pids_nuestros("megadaemon-core");
    for (i, pid) in daemons.iter().enumerate() {
        if i == 0 {
            out.conservados.push(*pid);
            continue;
        }
        matar(*pid, "megadaemon-core duplicado", &mut out);
    }

    // 4) Antigravity: SÓLO con `--purgar-antigravity` (los workers del
    //    language server se relanzan solos; la ventana principal NO se toca).
    if purgar_antigravity {
        for pid in pids_nuestros("language_server") {
            matar(pid, "worker de Antigravity (se relanza solo)", &mut out);
        }
    }

    out
}

/// ¿Este proceso es **de esta instalación**?
///
/// * su `argv` lleva el prefijo (`$PREFIX/megadaemon-core`), o
/// * su `argv` lleva la ruta de Termux (`/data/data/com.termux/`), que es
///   donde viven las herramientas del móvil.
///
/// MEASURED (2026-11-30): sin este filtro, la limpieza podía matar el daemon
/// de OTRO nodo (o de otro agente) que simplementemente se llama igual.
pub fn proceso_de_esta_instalacion(pid: i32, prefijo: &str) -> bool {
    let Some(argv) = crate::procs::cmdline(pid) else {
        return false;
    };
    let prefijo = prefijo.trim_end_matches('/');
    argv.iter().any(|a| {
        (!prefijo.is_empty() && a.contains(prefijo)) || a.contains("/data/data/com.termux/")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    // `pruebas` cuelga del padre (`instalador`), no de `movil`.
    use super::super::pruebas::{foto, nombres, temporal};

    /// Un móvil de mentira: `<tmp>/megadaemon` (prefijo) + `<tmp>/service.d`.
    fn movil_falso(nombre: &str) -> (std::path::PathBuf, super::super::Config) {
        let raiz = temporal(nombre);
        let cfg = super::super::Config::de_prueba(&raiz);
        (raiz, cfg)
    }

    // ------------------------------------------------------------------
    // IDEMPOTENCIA
    // ------------------------------------------------------------------

    /// REGLA DE ORO (la del enunciado): **instalar dos veces deja EXACTAMENTE
    /// el mismo estado**.
    ///
    /// Con el shell esto NO pasaba: `install_service` escribía el fichero
    /// siempre (`cp -f`) y `grep -q … || echo … >> env`里面的 clave se
    /// duplicaba; además el shell dejaba copias `.bak` en `service.d` ⇒
    /// Magisk las ejecutaba como si fueran un segundo supervisor.
    #[test]
    fn instalar_dos_veces_no_cambia_nada() {
        let (raiz, cfg) = movil_falso("instalar-idem");

        let primera = instalar_stack(&cfg);
        assert!(
            primera.ok(),
            "la primera instalacion tiene que ir bien: {:?}",
            primera.fallidos
        );
        assert!(
            !primera.escritos.is_empty(),
            "la primera tiene que escribir algo"
        );

        let foto1 = foto(&raiz);

        let segunda = instalar_stack(&cfg);
        assert!(segunda.ok(), "{:?}", segunda.fallidos);
        assert!(
            segunda.escritos.is_empty(),
            "la segunda instalacion no puede escribir nada: {:?}",
            segunda.escritos
        );
        assert!(
            segunda.borrados.is_empty(),
            "no se puede borrar nada: {:?}",
            segunda.borrados
        );

        let foto2 = foto(&raiz);
        assert_eq!(
            foto1, foto2,
            "instalar dos veces tiene que dejar el MISMO estado"
        );
        let _ = std::fs::remove_dir_all(&raiz);
    }

    // ------------------------------------------------------------------
    // LA FUENTE ÚNICA: `STACK`
    // ------------------------------------------------------------------

    /// El instalador tiene que instalar **exactamente** lo que dice
    /// [`crate::stack::STACK`]: si mañana el stack cambia, el instalador
    /// cambia con él (no hay una lista propia que se pueda desincronizar).
    #[test]
    fn el_instalador_usa_la_lista_stack_y_no_una_copia() {
        let (raiz, cfg) = movil_falso("instalar-stack");
        instalar_stack(&cfg);

        for e in crate::stack::STACK {
            let ruta = e.ruta(&cfg.prefijo);
            let leido = std::fs::read(&ruta)
                .unwrap_or_else(|err| panic!("falta {}: {err}", ruta.display()));
            assert_eq!(
                String::from_utf8_lossy(&leido),
                e.contenido,
                "el contenido instalado no es el de STACK ({})",
                e.origen
            );
            // Y el hash es el esperado (el que calcula `stack::hash_esperado`).
            assert_eq!(
                crate::stack::hash_de(&ruta).as_deref(),
                Some(crate::stack::hash_esperado(e).as_str()),
                "hash inesperado en {}",
                ruta.display()
            );
        }
        let _ = std::fs::remove_dir_all(&raiz);
    }

    // ------------------------------------------------------------------
    // LA RUTA CANÓNICA NO SE DUPLICA
    // ------------------------------------------------------------------

    /// MEASURED (2026-11-28, móvil): una copia `.bak-50k` del supervisor se
    /// quedaba en `/data/adb/service.d/` ⇒ **Magisk la ejecutaba igual** que
    /// al canónico ⇒ dos supervisores peleándose por el daemon y un túnel
    /// `mcp-legacy` relanzado en bucle (12 reinicios/15 min medidos).
    #[test]
    fn la_ruta_canonica_no_se_duplica() {
        let (raiz, cfg) = movil_falso("instalar-dup");

        // Una "copia de seguridad" del supervisor (lo que dejaba el shell).
        let service_d = Path::new(&cfg.service_d);
        std::fs::create_dir_all(service_d).unwrap();
        std::fs::write(
            service_d.join("99-megadaemon.sh.bak-50k"),
            b"#!/system/bin/sh\n",
        )
        .unwrap();
        std::fs::write(
            service_d.join("99-megadaemon.sh"),
            b"#!/system/bin/sh\n# viejo\n",
        )
        .unwrap();

        let inf = instalar_stack(&cfg);
        assert!(inf.ok(), "{:?}", inf.fallidos);

        let en_service_d = nombres(service_d);
        let del_supervisor: Vec<&String> = en_service_d
            .iter()
            .filter(|n| n.starts_with("99-megadaemon"))
            .collect();
        assert_eq!(
            del_supervisor.len(),
            1,
            "sólo puede quedar el supervisor canonico: {en_service_d:?}"
        );
        assert_eq!(del_supervisor[0], "99-megadaemon.sh");
        assert!(
            inf.borrados.iter().any(|b| b.contains(".bak")),
            "la copia tiene que quedar registrada como borrada: {:?}",
            inf.borrados
        );
        let _ = std::fs::remove_dir_all(&raiz);
    }

    // ------------------------------------------------------------------
    // LA CREDENCIAL: un solo sitio, y el secreto NO se imprime
    // ------------------------------------------------------------------

    /// MEASURED (2026-11-23): al mover el estado a la ruta persistente, la key
    /// se quedó en la carpeta vieja ⇒ el daemon arrancaba "sano" pero TODO
    /// quedaba en 403 ("el daemon no tiene ninguna key configurada").
    #[test]
    fn la_credencial_se_unifica_en_un_solo_sitio() {
        let (raiz, mut cfg) = movil_falso("instalar-key");
        // El `state_dir` que usa el daemon de verdad es DISTINTO del sitio
        // viejo (aquí el prefijo).
        cfg.state_dir = raiz.join("estado-real").display().to_string();
        std::fs::create_dir_all(&cfg.state_dir).unwrap();
        std::fs::create_dir_all(Path::new(&cfg.prefijo).join("state")).unwrap();

        // La key está en el sitio VIEJO.
        let viejo = Path::new(&cfg.prefijo).join("state/megadaemon_api.key");
        std::fs::write(&viejo, b"mdaemon_sk_live_ABCDEF0123456789\n").unwrap();

        let (origen, huella) = unificar_credencial(&cfg).expect("se tiene que unificar");
        assert_eq!(origen, viejo.display().to_string());

        // Ahora está en el state_dir que usa el daemon de verdad, con 0600.
        let destino = cfg.ruta_api_key();
        assert!(destino.is_file(), "la key tiene que estar en el state_dir");
        assert_eq!(
            std::fs::read_to_string(&destino).unwrap(),
            "mdaemon_sk_live_ABCDEF0123456789\n"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let modo = std::fs::metadata(&destino).unwrap().permissions().mode() & 0o7777;
            assert_eq!(modo, 0o600, "la key tiene que ser 0600 (modo {modo:o})");
        }
        // La huella NO es el secreto.
        assert_eq!(huella.len(), 16);
        assert!(!huella.contains("mdaemon_sk_live"));
        let _ = std::fs::remove_dir_all(&raiz);
    }

    /// El informe del instalador **no puede** filtrar el secreto.
    #[test]
    fn el_informe_no_filtra_el_secreto() {
        let (raiz, cfg) = movil_falso("instalar-informe");
        std::fs::create_dir_all(&cfg.state_dir).unwrap();
        std::fs::write(cfg.ruta_api_key(), b"mdaemon_sk_live_SECRETO_SECRETO\n").unwrap();

        let v = diagnostics(&cfg);
        let json = v.a_json().to_string();
        assert!(
            !json.contains("SECRETO_SECRETO"),
            "el informe no puede contener la key: {json}"
        );
        assert!(
            json.contains("sha16"),
            "el informe tiene que dar la huella: {json}"
        );
        let _ = std::fs::remove_dir_all(&raiz);
    }

    // ------------------------------------------------------------------
    // LA LIMPIZA: nunca toca nuestros ascendientes
    // ------------------------------------------------------------------

    /// MEASURED (2026-11-21): matar al padre deja el script a medias y puede
    /// tumbar la sesión de Termux.
    #[test]
    fn la_limpieza_no_mata_a_nuestros_ancestros() {
        let (raiz, cfg) = movil_falso("instalar-limpieza");
        // En MODO SIMULACIÓN: no se mata nada (el test no puede tocar los
        // procesos del host).
        let limpieza = limpiar_procesos(&cfg, false, true);
        for (pid, _) in &limpieza.matados {
            assert!(
                !super::super::ancestros().contains(pid),
                "no se puede matar a un ancestrie: {pid}"
            );
        }
        // Y el propio proceso sigue vivo (nadie lo ha tocado).
        assert!(crate::procs::vivo(std::process::id() as i32));
        let _ = std::fs::remove_dir_all(&raiz);
    }
}
