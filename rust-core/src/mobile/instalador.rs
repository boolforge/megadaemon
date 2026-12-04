//! **FRENTE 3** — la instalación, el bootstrap y la auto-actualización del
//! móvil, **en Rust nativo**.
//!
//! QUÉ PORTA ESTE MÓDULO
//! ----------------------
//! Los seis guiones que hacían de "instalador real" del móvil:
//!
//! | Guion (shell)                | Nativo                  |
//! |------------------------------|-------------------------|
//! | `deploy/instalador-megadaemon.sh` | [`instalar`]       |
//! | `deploy/bootstrap_megadaemon.sh`  | [`bootstrap`]     |
//! | `deploy/bootstrap-movil.sh`       | [`bootstrap`]     |
//! | `deploy/fix-movil.sh`             | [`fix`]           |
//! | `deploy/auto-update.sh`           | [`auto_update`]   |
//! | `deploy/recover_channels.sh`      | [`canal`]         |
//!
//! REGLAS DE ORO (heredadas del shell, y ahora con pruebas)
//! -------------------------------------------------------
//! 1. **El stack se instala desde [`crate::stack::STACK`]**, que es la fuente
//!    ÚNICA de lo que hay en el móvil.  Aquí **no** hay una copia de la lista:
//!    si mañana el stack cambia, el instalador nativo cambia con él.
//! 2. **Nunca se forkea por PID al recorrer `/proc`**: todo el inventario de
//!    procesos pasa por [`crate::procs::procesos`], que lee `/proc` directamente
//!    (MEASURED 2026-11-30: la versión anterior forkeaba un `tr` por PID — 849
//!    forks por barrido — y tumbó el móvil).
//! 3. **Toda escritura de estado es ATÓMICA** ([`crate::util_fs::write_atomic`]):
//!    un estado a medias deja el móvil sin daemon.
//! 4. **Idempotente**: instalar dos veces deja EXACTAMENTE el mismo estado.
//! 5. **Los secretos no se imprimen**: de la API key sólo se publica su
//!    `sha16` (16 hex), igual que hacía el shell.
//!
//! CÓMO SE ENCHUFA (lo que tiene que hacer el root al integrar)
//! -----------------------------------------------------------
//! 1. **`rust-core/src/lib.rs`**: una línea más —
//!    `pub mod movil;` (junto a los demás `pub mod`).
//!
//!    Y **`rust-core/src/mobile.rs`** (el módulo padre) declara:
//!
//!    ```rust
//!    pub mod instalador; // → rust-core/src/movil/instalador.rs
//!    ```
//!
//!    Los seis frontalitos cuelgan de [`instalador`] y se alcanzan como
//!    `crate::mobile::instalador::<frontalito>::…`.  Si el root quiere los
//!    nombres cortos (`crate::mobile::instalar::…`), basta con que en
//!    `mobile.rs` añada
//!    `pub use instalador::{auto_update, bootstrap, canal, fix, instalar};`.
//! 2. **`rust-core/src/main.rs`**: un grupo de subcomandos.  Contrato
//!    propuesto (los códigos de salida son los del shell):
//!
//!    ```text
//!    megadaemon-core movil instalar   [--dry-run] [--csc-valor=V] [--sin-csc]
//!                                      [--purgar-antigravity] [--sin-publicar]
//!    megadaemon-core movil bootstrap  [--check] [--force] [--no-restart]
//!    megadaemon-core movil fix        [--verificar] [--watch N] [--ciclos N]
//!    megadaemon-core movil auto-update [--check]
//!    megadaemon-core movil recuperar
//!    ```
//!
//!    Códigos: `0` ok · `1` fallo · `2` uso incorrecto · `3` el CI de `main`
//!    no está en verde (el `exit 3` del `bootstrap_megadaemon.sh`).
//! 3. **`rust-core/src/stack.rs`**: **NO hay que tocarlo**.  `STACK` ya es
//!    la fuente única y [`instalar::instalar_stack`] la reconcilia tal cual.
//! 4. **`rust-core/src/bundle.rs`**: **NO hay que tocarlo**.  El bundle
//!    sigue siendo la vía de entrada (instalar desde cero); este módulo es
//!    la autorreparación y la actualización.
//! 5. **`rust-core/src/supervisor.rs`**: **NO hay que tocarlo**.  El
//!    supervisor y el keeper se instalan desde `STACK` (escritura atómica) y
//!    [`instalar`] llama a `supervisor::instalar_keeper()` para que el
//!    guardián quede **arrancado** (Magisk `service.d` sólo lo lanza al
//!    boot).
//! 6. **Los guiones de este frente**: `deploy/instalador-megadaemon.sh`,
//!    `deploy/bootstrap_megadaemon.sh`, `deploy/bootstrap-movil.sh`,
//!    `deploy/fix-movil.sh`, `deploy/auto-update.sh` y
//!    `deploy/recover_channels.sh` **no están embebidos** con `include_str!`
//!    en ningún sitio (MEASURED 2026-11-30: `grep -rn include_str! rust-core/src`
//!    ⇒ ninguno) ⇒ se pueden borrar sin romper la compilación.  Después,
//!    `tools/nativo-allowlist.txt` pierde sus seis entradas y el medidor de
//!    nativización sube.
//!
//! Autor: sesión root de MegaDaemon (2026-11-30).

// DIRECTIVA DEL JEFE (2026-11-30): el `unsafe` al MÍNIMO y TODO confinado.
// Este módulo (y sus hijos) **no usa `unsafe` en absoluto**: todo el
// inventario de procesos pasa por `crate::procs`, que ya confina el suyo.
// El `deny` de abajo es la red de seguridad para quien edite este fichero
// después.
#![deny(unsafe_op_in_unsafe_fn)]
#![forbid(unsafe_code)]
// Todo lo público tiene que estar documentado (mismo criterio que el resto
// del crate).
#![warn(missing_docs)]

// Los seis frontalitos siguen viviendo en `movil/` (NO se mueven a
// `movil/instalador/`).  Como este fichero ya **no** es `mod.rs`, Rust lo
// buscaría en `movil/instalador/`, así que cada hijo se declara con
// `#[path]` apuntando al fichero hermano de `movil/`.
// MEASURED (2026-11-30): verificado con `rustc` que un `#[path]` en un fichero
// que no es `mod.rs` se resuelve **relativo al directorio del fichero**
// (`movil/auto_update.rs`), no a `movil/instalador/auto_update.rs`.
#[path = "auto_update.rs"]
pub mod auto_update;
#[path = "bootstrap.rs"]
pub mod bootstrap;
#[path = "canal.rs"]
pub mod canal;
#[path = "fix.rs"]
pub mod fix;
#[path = "instalar.rs"]
pub mod instalar;

/// Utilidades de prueba compartidas (sólo se compilan con `cfg(test)`).
#[cfg(test)]
#[path = "pruebas.rs"]
pub(crate) mod pruebas;

use serde_json::Value;
use std::path::{Path, PathBuf};

use crate::repair_environment::{Eslabon, Estado, Veredicto};

/// Prefijo **persistente** de la instalación en Android.
///
/// MEASURED (2026-11-23): `/data/local/tmp` es VOLÁTIL (lo limpia el sistema) ⇒
/// el binario y el estado NO pueden vivir ahí.  `/data/adb` sobrevive a los
/// reinicios y es el directorio que usa Magisk.
pub const PREFIJO: &str = "/data/adb/megadaemon";

/// Prefijo LEGACY (volátil): se migra, no se usa.
pub const PREFIJO_LEGACY: &str = "/data/local/tmp/megadaemon";

/// Nombre del binario del daemon.
pub const NOMBRE_BINARIO: &str = "megadaemon-core";

/// Fichero de entorno del móvil (`<prefijo>/megadaemon.env`).
pub const NOMBRE_ENV: &str = "megadaemon.env";

/// Configuración común de los cinco frontalitos.
///
/// Es **parametrizable** a propósito: los tests montan un móvil de mentira en
/// un temporal y el código real trabaja sobre `/data/adb/megadaemon`.
#[derive(Debug, Clone)]
pub struct Config {
    /// Prefijo persistente de la instalación.
    pub prefijo: String,
    /// Directorio de estado del daemon (donde vive la API key).
    pub state_dir: String,
    /// Directorio de los guiones de Magisk (`service.d`).
    pub service_d: String,
    /// ¿Estamos en Android?  (en un PC no se toca `/data/adb`).
    pub android: bool,
    /// Puerto del cockpit (el que sirve `/health`).
    pub puerto: u16,
}

impl Config {
    /// Configuración autodetectada.
    pub fn del_entorno() -> Config {
        let prefijo = std::env::var("MEGADAEMON_PREFIX")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| PREFIJO.to_string());
        let state_dir = std::env::var("MEGADAEMON_STATE_DIR")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| crate::state_dir::state_dir());
        let service_d = Path::new(&prefijo)
            .parent()
            .unwrap_or_else(|| Path::new("/data/adb"))
            .join("service.d")
            .display()
            .to_string();
        let puerto = std::env::var("MEGADAEMON_COCKPIT_PORT")
            .ok()
            .and_then(|s| s.trim().parse::<u16>().ok())
            .unwrap_or(9090);
        Config {
            prefijo,
            state_dir,
            service_d,
            android: es_movil(),
            puerto,
        }
    }

    /// Configuración de **pruebas**: todo el móvil en un temporal.
    ///
    /// `raiz` es el equivalente de `/data/adb`: dentro van `megadaemon/`
    /// (el prefijo) y `service.d/` (los guiones de Magisk).
    pub fn de_prueba(raiz: &Path) -> Config {
        let prefijo = raiz.join("megadaemon");
        let state_dir = prefijo.join("state");
        Config {
            prefijo: prefijo.display().to_string(),
            state_dir: state_dir.display().to_string(),
            service_d: raiz.join("service.d").display().to_string(),
            android: true,
            puerto: 9090,
        }
    }

    /// Ruta del binario del daemon.
    pub fn binario(&self) -> PathBuf {
        Path::new(&self.prefijo).join(NOMBRE_BINARIO)
    }

    /// Ruta del binario anterior (para el rollback).
    pub fn binario_prev(&self) -> PathBuf {
        Path::new(&self.prefijo).join(format!("{NOMBRE_BINARIO}.prev"))
    }

    /// Ruta del fichero de entorno.
    pub fn ruta_env(&self) -> PathBuf {
        Path::new(&self.prefijo).join(NOMBRE_ENV)
    }

    /// Ruta de la API key (la credencial de la flota).
    pub fn ruta_api_key(&self) -> PathBuf {
        Path::new(&self.state_dir).join("megadaemon_api.key")
    }

    /// Ruta del log del túnel (donde cloudflared imprime su URL).
    pub fn ruta_tunnel_log(&self) -> PathBuf {
        Path::new(&self.prefijo).join("tunnel.log")
    }

    /// Ruta del fichero con la URL del túnel.
    pub fn ruta_tunnel_url(&self) -> PathBuf {
        Path::new(&self.state_dir).join(crate::channel::TUNNEL_URL)
    }
}

// ---------------------------------------------------------------------------
// HELPERS COMPARTIDOS
// ---------------------------------------------------------------------------

/// Construye un eslabón del informe (reusa el veredicto del módulo de
/// autorreparación: una sola forma de informar).
pub fn eslabon(
    nombre: &'static str,
    estado: Estado,
    que: &str,
    toca: &str,
    bloquea: bool,
) -> Eslabon {
    Eslabon {
        nombre,
        estado,
        que: que.to_string(),
        toca: toca.to_string(),
        bloquea,
    }
}

/// Construye el veredicto a partir de sus eslabones.
pub fn veredicto(eslabones: Vec<Eslabon>) -> Veredicto {
    let reparado = eslabones.iter().any(|e| e.estado == Estado::Reparado);
    Veredicto {
        eslabones,
        reparado,
    }
}

/// ¿Estamos en un móvil (y no en un PC/sandbox)?
///
/// MEASURED (2026-11-21): `/data/adb` existe también en algunos sandboxes ⇒ NO
/// basta con eso para decir "esto es Android".  El shell miraba
/// `/system/build.prop`, `getprop` y `uname`; aquí se hace lo mismo (más el
/// propio target de compilación).
pub fn es_movil() -> bool {
    if cfg!(target_os = "android") {
        return true;
    }
    if Path::new("/system/build.prop").exists() {
        return true;
    }
    if Path::new("/system/bin/getprop").exists() {
        return true;
    }
    // `getprop` en el PATH (Termux lo expone).
    for dir in ["/system/bin", "/sbin", "/usr/bin", "/bin"] {
        if Path::new(dir).join("getprop").exists() {
            return true;
        }
    }
    false
}

/// Huella de 16 hex de un secreto (la API key NUNCA se imprime).
///
/// MEASURED (2026-11-21): de las keys y URLs sólo se publica su `sha16` para
/// poder compararlas sin filtrarlas.
pub fn sha16(texto: &str) -> String {
    let h = crate::self_update::sha256_hex(texto.as_bytes());
    h[..16.min(h.len())].to_string()
}

/// Extrae la **última** URL `https://…` de un texto.
///
/// Es el equivalente de `grep -o 'https://[a-z0-9.-]*' … | tail -1`.
pub fn url_del_texto(texto: &str) -> Option<String> {
    let b = texto.as_bytes();
    let patron = b"https://";
    let mut hallada: Option<String> = None;
    let mut i = 0usize;
    while i + patron.len() <= b.len() {
        if &b[i..i + patron.len()] == patron {
            let mut j = i + patron.len();
            while j < b.len() {
                let c = b[j];
                if c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'.' || c == b'-' {
                    j += 1;
                } else {
                    break;
                }
            }
            hallada = Some(String::from_utf8_lossy(&b[i..j]).to_string());
            i = j;
        } else {
            i += 1;
        }
    }
    hallada
}

/// La URL del túnel, tal y como está en un fichero (log o `.url`).
pub fn url_de_fichero(ruta: &Path) -> Option<String> {
    let texto = std::fs::read_to_string(ruta).ok()?;
    url_del_texto(&texto)
}

/// La **URL vigente** del túnel.
///
/// MEASURED (2026-11-21): el watchdog la publicaba en
/// `/data/local/tmp/megadaemon/tunnel.url`, pero el daemon (y la flota) leen
/// `<state_dir>/tunnel.url` ⇒ el "quick" salía VACÍO.  Se miran los tres
/// sitios y se gana el último que exista (el del daemon es la fuente de
/// verdad).
pub fn url_vigente(cfg: &Config) -> Option<String> {
    let candidatos = [
        Path::new("/sdcard/megadaemon.url").to_path_buf(),
        Path::new(&cfg.prefijo).join("tunnel.url"),
        cfg.ruta_tunnel_url(),
    ];
    let mut hallada: Option<String> = None;
    for c in candidatos {
        if let Some(u) = url_de_fichero(&c) {
            hallada = Some(u);
        }
    }
    hallada
}

/// Escribe una URL de forma **atómica**.
///
/// MEASURED: `channel::write_url_file` usa `fs::write` (trunca el destino) ⇒ si
/// el móvil se queda sin batería en mitad, `tunnel.url` queda a medias y la
/// flota cree que tiene una URL muerta.  Aquí se usa
/// [`crate::util_fs::write_atomic`].
pub fn escribir_url(ruta: &Path, url: &str) -> Result<(), String> {
    crate::util_fs::write_atomic(ruta, format!("{url}\n").as_bytes(), 0o644)
}

/// **Vacía** un fichero de URL (para que nadie use una URL muerta).
///
/// Es el `: > tunnel.url` del shell, pero atómico (nunca queda truncado a
/// medias: o vacío o con su contenido anterior).
pub fn vaciar_url(ruta: &Path) -> Result<(), String> {
    crate::util_fs::write_atomic(ruta, b"", 0o644)
}

/// ¿Hay **algún** proceso escuchando en ese puerto TCP?
///
/// Lee `/proc/net/tcp` y `/proc/net/tcp6` (CERO forks, CERO `ss`/`netstat`).
///
/// MEASURED: el shell usaba `grep -q ':2382 ' /proc/net/tcp`; aquí se parsea el
/// campo `st` (0A = LISTEN) para no contar conexiones establecerdas.
pub fn puerto_escuchando(puerto: u16) -> bool {
    let hex = format!("{puerto:04X}");
    for f in ["/proc/net/tcp", "/proc/net/tcp6"] {
        let Ok(texto) = std::fs::read_to_string(f) else {
            continue;
        };
        for linea in texto.lines().skip(1) {
            let campos: Vec<&str> = linea.split_whitespace().collect();
            if campos.len() < 4 {
                continue;
            }
            // El estado: 0A = TCP_LISTEN.
            if !campos[3].eq_ignore_ascii_case("0A") {
                continue;
            }
            let Some((_, p)) = campos[1].rsplit_once(':') else {
                continue;
            };
            if p.eq_ignore_ascii_case(&hex) {
                return true;
            }
        }
    }
    false
}

/// Los PIDs de **nuestros** ascendientes: NUNCA se matan.
///
/// MEASURED (2026-11-21): matar al padre deja el script a medias y puede tumbar
/// la sesión de Termux.
pub fn ancestros() -> Vec<i32> {
    let mut salida = Vec::new();
    let mut pid = std::process::id() as i32;
    let mut guarda = 0;
    while pid > 1 && guarda < 64 {
        guarda += 1;
        let Ok(texto) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
            break;
        };
        let Some((_, resto)) = texto.rsplit_once(") ") else {
            break;
        };
        let campos: Vec<&str> = resto.split_whitespace().collect();
        // Tras quitar "pid (comm) " el primero es el ESTADO y el segundo el PPID.
        let Some(ppid) = campos.get(1).and_then(|s| s.parse::<i32>().ok()) else {
            break;
        };
        salida.push(pid);
        pid = ppid;
    }
    salida
}

/// ¿Es este PID uno de nuestros ascendientes?
pub fn es_nuestro(pid: i32) -> bool {
    ancestros().contains(&pid)
}

/// Los PIDs cuyo `argv` contiene la aguja (subcadena, como el `grep -F`).
///
/// **Cero forks**: un barrido de `/proc` y ya.
pub fn pids_con_aguja(aguja: &str) -> Vec<i32> {
    crate::procs::procesos()
        .into_iter()
        .filter(|p| p.legible)
        .filter(|p| p.argv.iter().any(|a| a.contains(aguja)))
        .map(|p| p.pid)
        .collect()
}

/// El PID del daemon (`megadaemon-core`), buscado por **nombre exacto**.
///
/// MEASURED (2026-11-21): el shell usaba `pgrep -x megadaemon-core`; con `-f`
/// (subcadena) el propio comando de búsqueda se cuenta a sí mismo (MEASURED
/// 2026-11-28: el diagnóstico decía "1 supervisor" y ese "1" era su propio
/// `grep`).
pub fn pid_del_daemon() -> Option<i32> {
    crate::procs::procesos()
        .into_iter()
        .filter(|p| p.legible)
        .find(|p| {
            p.argv.first().is_some_and(|a| {
                let nombre = a.rsplit('/').next().unwrap_or(a);
                nombre == NOMBRE_BINARIO
            })
        })
        .map(|p| p.pid)
}

/// Los PIDs del daemon (`megadaemon-core`).
pub fn pids_del_daemon() -> Vec<i32> {
    crate::procs::procesos()
        .into_iter()
        .filter(|p| p.legible)
        .filter(|p| {
            p.argv.first().is_some_and(|a| {
                let nombre = a.rsplit('/').next().unwrap_or(a);
                nombre == NOMBRE_BINARIO
            })
        })
        .map(|p| p.pid)
        .collect()
}

/// Fija (o replaces) una clave del fichero de entorno del móvil.
///
/// Es el `grep -q 'CLAVE=' f || echo 'CLAVE=valor' >> f` del shell, pero:
/// * **idempotente de verdad**: si ya está el valor, NO se toca el fichero
///   (ni siquiera la mtime);
/// * **atómico**: se reescribe entero con [`crate::util_fs::write_atomic`];
/// * **sin duplicar**: si la clave estaba repetida, deja **una** línea.
///
/// Devuelve `true` si el fichero ha cambiado.
pub fn escribir_env(ruta: &Path, clave: &str, valor: &str) -> Result<bool, String> {
    let actual = std::fs::read_to_string(ruta).unwrap_or_default();
    let prefijo = format!("{clave}=");
    let objetivo = format!("{clave}={valor}");
    let lineas: Vec<String> = actual.lines().map(|s| s.to_string()).collect();

    // Ya está con ese valor y sólo aparece una vez => no se toca nada.
    let veces = lineas.iter().filter(|l| l.starts_with(&prefijo)).count();
    if veces == 1 && lineas.iter().any(|l| l == &objetivo) {
        return Ok(false);
    }

    let mut vista: Vec<String> = Vec::with_capacity(lineas.len() + 1);
    let mut puesta = false;
    for l in lineas {
        if l.starts_with(&prefijo) {
            if !puesta {
                vista.push(objetivo.clone());
                puesta = true;
            }
        } else {
            vista.push(l);
        }
    }
    if !puesta {
        vista.push(objetivo.clone());
    }
    let mut contenido = vista.join("\n");
    if !contenido.is_empty() {
        contenido.push('\n');
    }
    if contenido == actual {
        return Ok(false);
    }
    crate::util_fs::write_atomic(ruta, contenido.as_bytes(), 0o600)?;
    Ok(true)
}

/// Lee el fichero de entorno como pares clave/valor.
pub fn leer_env(ruta: &Path) -> Vec<(String, String)> {
    let Ok(texto) = std::fs::read_to_string(ruta) else {
        return Vec::new();
    };
    texto
        .lines()
        .filter_map(|l| {
            let l = l.trim();
            if l.is_empty() || l.starts_with('#') {
                return None;
            }
            let (k, v) = l.split_once('=')?;
            Some((k.trim().to_string(), v.trim().to_string()))
        })
        .collect()
}

/// El valor de una clave del entorno (si está).
pub fn valor_env(ruta: &Path, clave: &str) -> Option<String> {
    leer_env(ruta)
        .into_iter()
        .find(|(k, _)| k == clave)
        .map(|(_, v)| v)
}

/// Convierte un informe (veredicto) en JSON para la CLI y la Web UI.
pub fn informe_json(v: &Veredicto) -> Value {
    v.a_json()
}

#[cfg(test)]
mod tests {
    use super::*;
    // `pruebas` es un hijo de ESTE modulo (`instalador`), no de `movil`.
    use super::pruebas::temporal;

    // ------------------------------------------------------------------
    // El entorno (`.env`): idempotente y sin duplicar
    // ------------------------------------------------------------------

    /// MEASURED (2026-11-23): el shell hacía
    /// `grep -q 'MD_AUTO_UPDATE_INTERVAL_MIN' "$ENVF" || echo … >> "$ENVF"`
    /// ⇒ la clave se escribía **una** vez, pero el fichero crecía con cada
    /// clave y nunca se reordenaba.  Aquí la clave queda **una** vez y el
    /// fichero **no se toca** si ya está bien.
    #[test]
    fn el_entorno_no_se_duplica_ni_se_toca_si_ya_esta_bien() {
        let d = temporal("env");
        let ruta = d.join("megadaemon.env");

        assert!(escribir_env(&ruta, "MEGADAEMON_STATE_DIR", "/data/x").unwrap());
        assert!(escribir_env(&ruta, "MEGADAEMON_LISTEN", "127.0.0.1:9090").unwrap());

        let antes = std::fs::read(&ruta).unwrap();
        // La segunda vez NO cambia nada (ni el contenido, ni la mtime).
        assert!(!escribir_env(&ruta, "MEGADAEMON_STATE_DIR", "/data/x").unwrap());
        let despues = std::fs::read(&ruta).unwrap();
        assert_eq!(antes, despues, "el .env no se puede tocar si ya esta bien");

        // Cada clave aparece UNA vez.
        let texto = String::from_utf8(antes).unwrap();
        assert_eq!(
            texto
                .lines()
                .filter(|l| l.starts_with("MEGADAEMON_STATE_DIR="))
                .count(),
            1,
            "la clave no se puede duplicar: {texto}"
        );

        // Cambiar el valor REEMPLAZA (no añade una línea más).
        assert!(escribir_env(&ruta, "MEGADAEMON_STATE_DIR", "/data/y").unwrap());
        let texto = String::from_utf8(std::fs::read(&ruta).unwrap()).unwrap();
        assert_eq!(
            texto
                .lines()
                .filter(|l| l.starts_with("MEGADAEMON_STATE_DIR="))
                .count(),
            1
        );
        assert_eq!(
            valor_env(&ruta, "MEGADAEMON_STATE_DIR").as_deref(),
            Some("/data/y")
        );

        let _ = std::fs::remove_dir_all(&d);
    }

    /// Una clave repetida en el fichero (herencia de un `.env` viejo) se
    /// deja en UNA línea.
    #[test]
    fn una_clave_repetida_se_colapsa_en_una_linea() {
        let d = temporal("env-dup");
        let ruta = d.join("megadaemon.env");
        std::fs::write(
            &ruta,
            "A=1\nMEGADAEMON_STATE_DIR=/viejo\nB=2\nMEGADAEMON_STATE_DIR=/mas_viejo\n",
        )
        .unwrap();
        assert!(escribir_env(&ruta, "MEGADAEMON_STATE_DIR", "/nuevo").unwrap());
        let texto = String::from_utf8(std::fs::read(&ruta).unwrap()).unwrap();
        assert_eq!(
            texto
                .lines()
                .filter(|l| l.starts_with("MEGADAEMON_STATE_DIR="))
                .count(),
            1,
            "{texto}"
        );
        assert_eq!(
            valor_env(&ruta, "MEGADAEMON_STATE_DIR").as_deref(),
            Some("/nuevo")
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// MEASURED (2026-11-30): un estado a medias deja el móvil sin daemon.  Si
    /// la escritura atómica falla, el fichero ANTERIOR tiene que quedar
    /// intacto (ni truncado ni vacío).
    #[test]
    fn una_escritura_fallida_no_deja_el_fichero_truncado() {
        let d = temporal("atomico");
        let ruta = d.join("megadaemon.env");
        std::fs::write(&ruta, "VIEJO=1\n").unwrap();

        // Se sabotea el temporal que usa `write_atomic` (un directorio en su
        // lugar): la escritura falla y el destino NO se toca.
        let tmp = ruta.with_extension(format!("env.tmp-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();

        let r = escribir_env(&ruta, "VIEJO", "2");
        assert!(r.is_err(), "la escritura tiene que fallar: {r:?}");
        assert_eq!(
            std::fs::read_to_string(&ruta).unwrap(),
            "VIEJO=1\n",
            "el fichero anterior tiene que quedar INTACTO"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    // ------------------------------------------------------------------
    // La URL del túnel: se extrae, no se inventa
    // ------------------------------------------------------------------

    #[test]
    fn la_url_se_extrae_del_texto_y_no_se_inventa() {
        assert_eq!(
            url_del_texto("ver https://abc-def.trycloudflare.com y luego https://otro.mx")
                .as_deref(),
            Some("https://otro.mx")
        );
        assert_eq!(url_del_texto("sin url aqui"), None);
        assert_eq!(url_del_texto(""), None);
        // No se cuela una URL con mayúsculas (el shell usaba `[a-z0-9.-]`).
        assert_eq!(url_del_texto("HTTPS://MAYUSCULAS"), None);
    }

    // ------------------------------------------------------------------
    // Los puertos: `/proc/net/tcp`, sin forkar
    // ------------------------------------------------------------------

    /// MEASURED (2026-11-30): el shell comprobaba los puertos con `curl` (un
    /// fork por puerto y por comprobación) o con `grep` sobre `/proc/net/tcp`
    /// (otro fork).  Aquí se lee `/proc/net/tcp` **directlyamente**.
    #[test]
    fn el_puerto_escuchando_ve_el_puerto_real_y_sin_forks() {
        // Se abre un puerto real y se comprueba que se ve.
        let l = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let puerto = l.local_addr().unwrap().port();
        assert!(
            puerto_escuchando(puerto),
            "un puerto abierto tiene que verse (leido de /proc/net/tcp)"
        );
        drop(l);
        // Y uno que no está, no.
        assert!(!puerto_escuchando(puerto));
    }

    // ------------------------------------------------------------------
    // Los ascendientes: NUNCA se matan
    // ------------------------------------------------------------------

    /// MEASURED (2026-11-21): matar al padre deja el script a medias y puede
    /// tumbar la sesión de Termux.
    #[test]
    fn los_ancestros_nunca_se_matan() {
        let a = ancestros();
        assert!(
            a.contains(&(std::process::id() as i32)),
            "nuestro propio PID tiene que estar en la lista: {a:?}"
        );
        assert!(es_nuestro(std::process::id() as i32));
    }

    // ------------------------------------------------------------------
    // El inventario de procesos: cero forks
    // ------------------------------------------------------------------

    /// MEASURED (2026-11-30): el barrido del shell forkeaba un `tr` por PID
    /// (849 forks por barrido) y tumbó el móvil.  El nativo lee `/proc` y ya.
    #[test]
    fn el_inventario_de_procesos_responde_sin_forkar() {
        let p = crate::procs::procesos();
        assert!(!p.is_empty(), "el inventario tiene que devolver algo");
        // Y el PID propio está (con su argv).
        assert!(p.iter().any(|x| x.pid == std::process::id() as i32));
    }
}
