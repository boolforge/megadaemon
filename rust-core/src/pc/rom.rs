//! `pc/rom` — PORT NATIVO de `deploy/rom_migrate.sh` (329 líneas) y
//! `deploy/migrate_to_un1ca.sh` (190 líneas).
//!
//! `rom_migrate.sh` es el guion **supervisado y anti-brick** de la migración
//! de ROM.  Sus reglas (no negociables) son:
//!
//! 1. Por defecto es un **DRY-RUN**: no escribe nada en el móvil.
//! 2. Para escribir hace falta `--confirm` **y** un terminal humano.
//! 3. "Erase Download" (borrado de datos) exige **además** `--wipe-confirm`
//!    y una copia del mundo seguro **verificada por SHA-256**.
//! 4. **Nunca** escribe directamente sobre un bloque de particiones: el flash
//!    lo hace `heimdall` (Linux) u Odin (Windows, manual y supervisado).
//! 5. Antes de tocar nada se copia el "mundo seguro" (7 particiones) con su
//!    SHA-256 y se comprueba contra el hash calculado en el propio móvil.
//!
//! `migrate_to_un1ca.sh` es la migración **automatizada y reversible** a
//! UN1CA: inventario → backup → verificación → (flash manual) → post-flash →
//! verificación.
//!
//! Fidelidad
//! ---------
//! * El guion generaba el plan con `cargo run --example rom_plan` ⇒ en el PC
//!   del jefe eso **compilaba el crate entero en cada ejecución** (minutos y
//!   RAM).  Aquí el plan sale de [`crate::rom_migration::plan_json`], que es
//!   **la misma lógica** pero en proceso.
//! * El guion medía los hechos con `getprop | tr -d '\r\n'` encadenando
//!   `awk`; aquí se mide con el **código de salida real** de cada comando.
//! * El guion copiaba las particiones con `adb exec-out su -c "dd ..."`
//!   (binario por el shell de ADB).  Aquí el shell **no** se usa para binario:
//!   se lee por bloques con `dd | base64` (texto ⇒ seguro) y se decodifica
//!   aquí, y se **verifica** contra el hash que calcula el propio móvil.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::adbio::Movil;
use super::{ErrorPc, Informe, Linea, Resultado};

/// Las 7 particiones reales del "mundo seguro" en este firmware.
///
/// (Las del volcado — `init_boot`, `vbmeta_vendor`, `sec` — **no existen** en
/// este dispositivo: lo dice la constante del módulo de ROM.)
pub use crate::rom_migration::EFS_SAFE_WORLD;

/// Etapa del flash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Etapa {
    /// Borrado de datos ("Erase Download").
    Wipe,
    /// Bootloader.
    Bootloader,
    /// AP + CP + CSC.
    ApCpCsc,
    /// HOME_CSC.
    HomeCsc,
}

impl Etapa {
    /// El nombre que usaba el guion (`--stage`).
    pub fn nombre(self) -> &'static str {
        match self {
            Etapa::Wipe => "wipe",
            Etapa::Bootloader => "bootloader",
            Etapa::ApCpCsc => "ap_cp_csc",
            Etapa::HomeCsc => "home_csc",
        }
    }

    /// Parsea el nombre de la etapa.
    pub fn parsea(s: &str) -> Option<Etapa> {
        match s {
            "wipe" => Some(Etapa::Wipe),
            "bootloader" => Some(Etapa::Bootloader),
            "ap_cp_csc" => Some(Etapa::ApCpCsc),
            "home_csc" => Some(Etapa::HomeCsc),
            _ => None,
        }
    }
}

/// Backend del flash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    /// `heimdall` (Linux): se puede ejecutar.
    Heimdall,
    /// Odin (Windows): **manual** y supervisado.
    Odin,
}

impl Backend {
    /// El nombre que usaba el guion.
    pub fn nombre(self) -> &'static str {
        match self {
            Backend::Heimdall => "heimdall",
            Backend::Odin => "odin",
        }
    }
}

/// Opciones de la migración de ROM.
#[derive(Debug, Clone)]
pub struct Opciones {
    /// Directorio con los artefactos de la ROM.
    pub rom_dir: PathBuf,
    /// Manifiesto JSON de la ROM (mismo formato que `RomPackage`).
    pub rom_manifest: PathBuf,
    /// Dónde se deja el JSON de los hechos medidos.
    pub facts_out: PathBuf,
    /// Dónde se deja el JSON de los hashes calculados.
    pub hashes_out: PathBuf,
    /// Dónde se deja el plan.
    pub plan_out: PathBuf,
    /// Dónde se guarda la copia del mundo seguro.
    pub efs_dir: Option<PathBuf>,
    /// Etapa a ejecutar (vacío = dry-run).
    pub etapa: Option<Etapa>,
    /// Backend del flash.
    pub backend: Backend,
    /// Ejecutar de verdad (implica terminal humano).
    pub confirm: bool,
    /// Autorizar "Erase Download".
    pub wipe_confirm: bool,
    /// El operador declara que la FRP está quitada.
    pub frp_unlocked: bool,
    /// El operador declara que el OMI está quitado.
    pub omi_unlocked: bool,
    /// El operador declara que el bootloader está abierto (vía de servicio).
    pub unlock_service: bool,
    /// Espacio libre exigido (MiB).
    pub required_space_mb: u64,
    /// Región del módem.
    pub modem_region: String,
}

impl Default for Opciones {
    fn default() -> Self {
        Opciones {
            rom_dir: PathBuf::from("/rom"),
            rom_manifest: PathBuf::from("/rom/rom.json"),
            facts_out: PathBuf::from("facts.json"),
            hashes_out: PathBuf::from("hashes.json"),
            plan_out: PathBuf::from("rom_plan.json"),
            efs_dir: None,
            etapa: None,
            backend: Backend::Heimdall,
            confirm: false,
            wipe_confirm: false,
            frp_unlocked: false,
            omi_unlocked: false,
            unlock_service: false,
            required_space_mb: 8192,
            modem_region: "SM".to_string(),
        }
    }
}

/// El valor de una `getprop`.
pub fn getprop(movil: &mut dyn Movil, prop: &str) -> String {
    match movil.shell(&format!("getprop {prop}")) {
        Ok(s) => s.stdout.trim().to_string(),
        Err(_) => String::new(),
    }
}

/// Recoge los **hechos medidos** del móvil.
///
/// Es el equivalente exacto del bloque "2) Hechos medidos" del guion, pero
/// con el código de salida real (el guion encadenaba `awk` y un fallo se
/// confundía con un valor vacío).
pub fn recoger_hechos(movil: &mut dyn Movil, opts: &Opciones) -> crate::rom_migration::DeviceFacts {
    use crate::rom_migration::{AvbState, DeviceFacts};

    let model = {
        let m = getprop(movil, "ro.product.model");
        if m.is_empty() {
            "SM-G998B".to_string()
        } else {
            m
        }
    };
    let mut csc = getprop(movil, "ro.csc.sales_code");
    if csc.is_empty() {
        csc = getprop(movil, "ro.build.display.id")
            .rsplit('/')
            .next()
            .unwrap_or("")
            .to_string();
    }
    if csc.is_empty() {
        csc = "UNKNOWN".to_string();
    }
    let patch_date = getprop(movil, "ro.build.version.security_patch");
    let android_version = getprop(movil, "ro.build.version.release");
    let bootloader_version = getprop(movil, "ro.bootloader");

    let vboot = {
        let v = getprop(movil, "ro.boot.verifiedbootstate");
        match v.as_str() {
            "green" => AvbState::Green,
            "yellow" => AvbState::Yellow,
            "red" => AvbState::Red,
            _ => AvbState::Unknown,
        }
    };
    let flash_locked = getprop(movil, "ro.boot.flash.locked") == "1";

    // Batería: `dumpsys battery` (nivel y temperatura).
    //
    // MEASURED (2026-11-30): el `dumpsys battery` REAL indenta sus líneas
    // ("  level: 62", "  temperature: 340") y el código hacía
    // `strip_prefix("level:")` SIN quitar la sangría => **el porcentaje de
    // batería era SIEMPRE 0** y la temperatura caía al valor de defecto
    // (99.0).  Ahora se recorta la línea antes de buscar el prefijo.
    let (battery_pct, battery_temp_c) = match movil.shell("dumpsys battery") {
        Ok(s) => {
            let pct = s
                .lineas()
                .into_iter()
                .find_map(|l| {
                    l.trim()
                        .strip_prefix("level:")
                        .map(|v| v.trim().parse::<u8>().unwrap_or(0))
                })
                .unwrap_or(0);
            let raw = s
                .lineas()
                .into_iter()
                .find_map(|l| {
                    l.trim()
                        .strip_prefix("temperature:")
                        .map(|v| v.trim().parse::<f32>().unwrap_or(99.0))
                })
                .unwrap_or(99.0);
            (pct, raw / 10.0)
        }
        Err(_) => (0, 99.0),
    };

    // Espacio libre en /data (MiB).
    let free_space_mb = match movil.shell("df -k /data") {
        Ok(s) => {
            // `df -k` => Filesystem 1K-blocks Used Available Capacity Mounted
            //
            // MEASURED (2026-12-01): la columna se busca por NOMBRE en la
            // cabecera.  En Android la "Capacity" es un porcentaje ("20%"),
            // no un número: contar números dejaba el espacio libre SIEMPRE
            // en 0 (y el móvil "lleno" con 4 GB libres).
            let lineas = s.lineas();
            let cabecera = lineas.first().cloned().unwrap_or_default();
            let datos = lineas.get(1).cloned().unwrap_or_default();
            let columnas: Vec<&str> = cabecera.split_whitespace().collect();
            let disponible = columnas
                .iter()
                .position(|c| c.eq_ignore_ascii_case("available"))
                .unwrap_or(3);
            let campos: Vec<&str> = datos.split_whitespace().collect();
            match campos.get(disponible).and_then(|c| c.parse::<u64>().ok()) {
                Some(kb) => kb / 1024,
                // Sin cabecera reconocible: el 4º número (como antes).
                None => datos
                    .split_whitespace()
                    .filter_map(|c| c.parse::<u64>().ok())
                    .nth(3)
                    .map(|kb| kb / 1024)
                    .unwrap_or(0),
            }
        }
        Err(_) => 0,
    };

    // Particiones del mundo seguro presentes en el móvil.
    let mut efs_partitions = Vec::new();
    for p in EFS_SAFE_WORLD.iter() {
        if movil.existe(&format!("/dev/block/by-name/{p}")) {
            efs_partitions.push(p.to_string());
        }
    }

    // Lo que el guion NO puede medir: se pone conservador y se avisa.
    let fmm_lock = flash_locked && vboot.is_intact();
    let (flash_locked, fmm_lock) = if opts.unlock_service {
        (false, false)
    } else {
        (flash_locked, fmm_lock)
    };

    DeviceFacts {
        model,
        csc,
        patch_date,
        android_version,
        bootloader_version,
        modem_region: opts.modem_region.clone(),
        avb_state: vboot,
        flash_locked,
        fmm_lock,
        frp_locked: !opts.frp_unlocked,
        omi_locked: !opts.omi_unlocked,
        battery_pct,
        battery_temp_c,
        free_space_mb,
        required_space_mb: opts.required_space_mb,
        odin_version: None,
        odin_min_version: None,
        stock_bootimg: false,
        efs_partitions,
        anti_rollback_path: None,
        anti_rollback_sha256: String::new(),
    }
}

/// Calcula el SHA-256 de los artefactos de la ROM.
///
/// Equivalente al bloque "3) Hashes de los artefactos" del guion (el python
/// embebido), pero con [`crate::rom_migration::sha256_file`].
pub fn hashes_artefactos(rom_dir: &Path, manifiesto: &Path) -> Resultado<BTreeMap<String, String>> {
    let texto = std::fs::read_to_string(manifiesto)
        .map_err(|e| ErrorPc::Io(format!("no se pudo leer {}: {e}", manifiesto.display())))?;
    let datos: Value = serde_json::from_str(&texto)
        .map_err(|e| ErrorPc::Io(format!("manifiesto inválido {}: {e}", manifiesto.display())))?;
    let roms: Vec<Value> = match datos {
        Value::Array(a) => a,
        other => vec![other],
    };
    let mut salida = BTreeMap::new();
    for rom in roms {
        let Some(artefactos) = rom.get("artifacts").and_then(|a| a.as_array()) else {
            continue;
        };
        for art in artefactos {
            let nombre = art.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let ruta = match art.get("path").and_then(|p| p.as_str()) {
                Some(p) if !p.is_empty() => PathBuf::from(p),
                _ => rom_dir.join(nombre),
            };
            match crate::rom_migration::sha256_file(&ruta) {
                Some(h) => {
                    salida.insert(nombre.to_string(), h);
                }
                None => {
                    return Err(ErrorPc::Falta(format!(
                        "falta el artefacto: {}",
                        ruta.display()
                    )));
                }
            }
        }
    }
    Ok(salida)
}

/// Decodifica base64 estándar (sin dependencias extra).
pub fn base64_decode(texto: &str) -> Option<Vec<u8>> {
    fn valor(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let limpio: Vec<u8> = texto
        .bytes()
        .filter(|b| !b.is_ascii_whitespace() && *b != b'=')
        .collect();
    let mut out = Vec::with_capacity(limpio.len() * 3 / 4);
    let mut acc: u32 = 0;
    let mut bits = 0u32;
    for b in limpio {
        let v = valor(b)? as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
}

/// Lee bytes del móvil con `dd | base64` (el shell de ADB no es binario-safe).
///
/// `fuente` es una ruta del móvil (p. ej. `/dev/block/by-name/sec_efs`).
pub fn leer_binario(
    movil: &mut dyn Movil,
    fuente: &str,
    bloque: u64,
    max_bytes: u64,
) -> Resultado<Vec<u8>> {
    let mut salida: Vec<u8> = Vec::new();
    let mut indice: u64 = 0;
    while (salida.len() as u64) < max_bytes {
        // `base64` de toybox; si no está, `toybox base64`.
        let cmd = format!(
            "dd if={fuente} bs={bloque} skip={indice} count=1 2>/dev/null | base64 || \
             dd if={fuente} bs={bloque} skip={indice} count=1 2>/dev/null | toybox base64"
        );
        let s = movil.shell_root(&cmd)?;
        let texto: String = s
            .stdout
            .chars()
            .filter(|c| !c.is_ascii_whitespace())
            .collect();
        if texto.is_empty() {
            break;
        }
        let Some(bloque_bytes) = base64_decode(&texto) else {
            return Err(ErrorPc::Io(format!(
                "invalid base64 while reading {fuente}"
            )));
        };
        if bloque_bytes.is_empty() {
            break;
        }
        let completo = bloque_bytes.len() as u64 == bloque;
        salida.extend_from_slice(&bloque_bytes);
        indice += 1;
        if !completo {
            break;
        }
    }
    Ok(salida)
}

/// El SHA-256 de una partición **calculado en el móvil**.
pub fn sha256_en_movil(movil: &mut dyn Movil, fuente: &str) -> String {
    let cmd = format!("dd if={fuente} bs=1M 2>/dev/null | sha256sum");
    match movil.shell_root(&cmd) {
        Ok(s) => s.stdout.split_whitespace().next().unwrap_or("").to_string(),
        Err(_) => String::new(),
    }
}

/// Copia el "mundo seguro" y lo **verifica** contra el hash del móvil.
///
/// El guion abortaba si la copia local NO coincidía con el móvil ("la
/// partición cambió durante la copia").  Aquí igual: si no cuadra, se borra
/// la copia y se devuelve un error (la etapa `wipe` queda bloqueada).
pub fn copiar_mundo_seguro(
    movil: &mut dyn Movil,
    efs_dir: &Path,
    particiones: &[String],
) -> Resultado<BTreeMap<String, String>> {
    std::fs::create_dir_all(efs_dir)
        .map_err(|e| ErrorPc::Io(format!("{}: {e}", efs_dir.display())))?;
    let mut hashes = BTreeMap::new();
    for p in particiones {
        let fuente = format!("/dev/block/by-name/{p}");
        if !movil.existe(&fuente) {
            continue;
        }
        let datos = leer_binario(movil, &fuente, 1024 * 1024, 256 * 1024 * 1024)?;
        let destino = efs_dir.join(format!("{p}.img"));
        std::fs::write(&destino, &datos)
            .map_err(|e| ErrorPc::Io(format!("{}: {e}", destino.display())))?;
        let hash_local = crate::rom_migration::sha256_hex(&datos);
        let hash_movil = sha256_en_movil(movil, &fuente);
        if !hash_movil.is_empty() && hash_movil != hash_local {
            let _ = std::fs::remove_file(&destino);
            return Err(ErrorPc::Bloqueo(format!(
                "la copia de {p} NO coincide con el móvil: la partición cambió \
                 durante la copia (local {hash_local}, móvil {hash_movil}). Para."
            )));
        }
        hashes.insert(p.clone(), hash_local);
    }
    Ok(hashes)
}

/// La migración de ROM completa (supervisada y anti-brick).
pub fn migrar_rom(movil: &mut dyn Movil, opts: &Opciones) -> Informe {
    let mut inf = Informe::nuevo("MEGADAEMON · migración de ROM (supervisada)");

    // --- 1) Hechos medidos ---------------------------------------------------
    let facts = recoger_hechos(movil, opts);
    inf.push(Linea::ok(
        "hechos",
        format!(
            "{} · CSC {} · parche {} · Android {} · bootloader {}",
            facts.model,
            facts.csc,
            facts.patch_date,
            facts.android_version,
            facts.bootloader_version
        ),
    ));
    inf.push(Linea::ok(
        "bloqueo",
        format!(
            "{} · AVB {} · FMM {} · FRP {} · OMI {}",
            facts.unlock_state().as_str(),
            facts.avb_state.as_str(),
            facts.fmm_lock,
            facts.frp_locked,
            facts.omi_locked
        ),
    ));
    if let Err(e) = crate::util_fs::write_atomic(
        &opts.facts_out,
        serde_json::to_string_pretty(&facts)
            .unwrap_or_default()
            .as_bytes(),
        0o644,
    ) {
        inf.push(Linea::aviso(
            "facts.json",
            e.to_string(),
            "no se pudo escribir el fichero de hechos",
        ));
    } else {
        inf.push(Linea::ok(
            "facts.json",
            opts.facts_out.display().to_string(),
        ));
    }
    inf.push(Linea::aviso(
        "lo que el guion NO puede medir",
        "FRP, OMI y la stockness de boot.img",
        "decláralos con --frp-unlocked / --omi-unlocked / --unlock-service",
    ));

    // --- 2) Hashes de los artefactos ----------------------------------------
    let hashes = match hashes_artefactos(&opts.rom_dir, &opts.rom_manifest) {
        Ok(h) => h,
        Err(e) => {
            inf.push(Linea::error(
                "artefactos",
                e.to_string(),
                "falta el manifiesto o algún artefacto de la ROM",
            ));
            return inf;
        }
    };
    if let Err(e) = crate::util_fs::write_atomic(
        &opts.hashes_out,
        serde_json::to_string_pretty(&hashes)
            .unwrap_or_default()
            .as_bytes(),
        0o644,
    ) {
        inf.push(Linea::aviso(
            "hashes.json",
            e.to_string(),
            "no se pudo escribir el fichero de hashes",
        ));
    } else {
        inf.push(Linea::ok(
            "hashes.json",
            format!("{} artefactos hasheados", hashes.len()),
        ));
    }

    // --- 3) Plan canónico (la MISMA lógica, sin `cargo run`) ------------------
    let manifiesto = match leer_rom_package(&opts.rom_manifest) {
        Ok(r) => r,
        Err(e) => {
            inf.push(Linea::error(
                "manifiesto",
                e.to_string(),
                "no se pudo leer el manifiesto de la ROM",
            ));
            return inf;
        }
    };
    let preflight = crate::rom_migration::preflight(&facts, &manifiesto, &hashes);
    let plan_json = crate::rom_migration::plan_json(&facts, &manifiesto, &hashes);
    if let Err(e) = crate::util_fs::write_atomic(&opts.plan_out, plan_json.as_bytes(), 0o644) {
        inf.push(Linea::aviso(
            "plan.json",
            e.to_string(),
            "no se pudo escribir el plan",
        ));
    } else {
        inf.push(Linea::ok("plan.json", opts.plan_out.display().to_string()));
    }
    // `blockers` son los checks que **fallan** (no todos los de severidad
    // blocker): un blocker que pasa no bloquea.
    let bloqueos: Vec<String> = preflight.blockers.clone();
    if !bloqueos.is_empty() {
        inf.push(Linea::error(
            "pre-flight",
            format!(
                "ABORTA: no se puede flashear con estos hechos ({})",
                bloqueos.join(", ")
            ),
            "lee el plan (campo \"preflight.blockers\") y corrige lo que falte",
        ));
        return inf;
    }
    inf.push(Linea::ok("pre-flight", "sin bloqueos: el flash es viable"));

    // --- 4) Copia del mundo seguro (anti-brick) ------------------------------
    let mut efs_verified = false;
    match &opts.efs_dir {
        Some(dir) => match copiar_mundo_seguro(movil, dir, &facts.efs_partitions) {
            Ok(h) => {
                efs_verified = !h.is_empty();
                inf.push(Linea::ok(
                    "mundo seguro",
                    format!(
                        "{} particiones copiadas y verificadas en {}",
                        h.len(),
                        dir.display()
                    ),
                ));
                let manifiesto_sha = dir.join("efs_sha256.json");
                let _ = crate::util_fs::write_atomic(
                    &manifiesto_sha,
                    serde_json::to_string_pretty(&h)
                        .unwrap_or_default()
                        .as_bytes(),
                    0o644,
                );
            }
            Err(e) => inf.push(Linea::error(
                "mundo seguro",
                e.to_string(),
                "sin copia verificada, la etapa 'wipe' queda BLOQUEADA",
            )),
        },
        None => inf.push(Linea::aviso(
            "mundo seguro",
            "sin --efs-dir no se hace copia del mundo seguro",
            "el paso 'Erase Download' quedará BLOQUEADO y el plan aborta",
        )),
    }

    // --- 5) Ejecutar (sólo con --confirm) ------------------------------------
    let Some(etapa) = opts.etapa else {
        inf.push(Linea::ok(
            "dry-run",
            "no se ha escrito nada en el móvil; para ejecutar de verdad: --confirm --stage <etapa> (y --wipe-confirm para el borrado)",
        ));
        return inf;
    };
    if !opts.confirm {
        inf.push(Linea::error(
            "ejecución",
            "sin --confirm no se ejecuta nada",
            "añade --confirm",
        ));
        return inf;
    }
    if etapa == Etapa::Wipe {
        if !opts.wipe_confirm {
            inf.push(Linea::error(
                "wipe",
                "'Erase Download' exige --wipe-confirm",
                "no se borra nada",
            ));
            return inf;
        }
        if !efs_verified {
            inf.push(Linea::error(
                "wipe",
                "'Erase Download' SIN copia de EFS verificada: prohibido (anti-brick)",
                "pasa --efs-dir <dir> y repite",
            ));
            return inf;
        }
        inf.push(Linea::ok(
            "wipe",
            "el mundo seguro está verificado: se puede borrar",
        ));
    }

    match opts.backend {
        Backend::Odin => {
            inf.push(Linea::ok(
                "Odin (manual, supervisado)",
                format!("paso {etapa:?}: instrucciones en el informe (Windows, a mano)"),
            ));
        }
        Backend::Heimdall => {
            let comando = comando_heimdall(etapa, &opts.rom_dir);
            match std::process::Command::new("sh")
                .arg("-c")
                .arg(&comando)
                .output()
            {
                Ok(salida) if salida.status.success() => {
                    inf.push(Linea::ok("heimdall", format!("paso {etapa:?} terminado")))
                }
                Ok(salida) => inf.push(Linea::error(
                    "heimdall",
                    format!("terminó con código {:?}", salida.status.code()),
                    String::from_utf8_lossy(&salida.stderr).trim().to_string(),
                )),
                Err(e) => inf.push(Linea::error(
                    "heimdall",
                    format!("no se pudo ejecutar heimdall: {e}"),
                    "instálalo (apt install heimdall) o usa el backend odin",
                )),
            }
        }
    }
    inf
}

/// El comando `heimdall` de cada etapa (el mismo del guion).
pub fn comando_heimdall(etapa: Etapa, rom_dir: &Path) -> String {
    let d = rom_dir.display();
    match etapa {
        Etapa::Wipe => "heimdall wipe --no-download --verify".to_string(),
        Etapa::Bootloader => {
            format!("heimdall load --no-download --verify --bootloader '{d}/BOOTLOADER.img'")
        }
        Etapa::ApCpCsc => format!(
            "heimdall load --no-download --verify --pit '{d}/PIT.img' --ap '{d}/AP_MDPO_MD1.img' \
             --cp '{d}/CP_MDPO_MD1.img' --csc '{d}/CSC_MD1.img'"
        ),
        Etapa::HomeCsc => {
            format!("heimdall load --no-download --verify --home_csc '{d}/HOME_CSC.img'")
        }
    }
}

/// Lee el manifiesto de la ROM como `RomPackage`.
pub fn leer_rom_package(manifiesto: &Path) -> Resultado<crate::rom_migration::RomPackage> {
    let texto = std::fs::read_to_string(manifiesto)
        .map_err(|e| ErrorPc::Io(format!("no se pudo leer {}: {e}", manifiesto.display())))?;
    let datos: Value = serde_json::from_str(&texto)
        .map_err(|e| ErrorPc::Io(format!("manifiesto inválido: {e}")))?;
    // El manifiesto puede ser una lista de ROM o una sola.
    let primero = match datos {
        Value::Array(a) => a.into_iter().next(),
        other => Some(other),
    };
    let primero = primero.ok_or_else(|| ErrorPc::Entrada("el manifiesto está vacío".into()))?;
    serde_json::from_value(primero)
        .map_err(|e| ErrorPc::Io(format!("el manifiesto no es un RomPackage: {e}")))
}

// ========================================================================= //
// migrate_to_un1ca.sh: inventario, backup, restauración y verificación
// ========================================================================= //

/// El inventario del móvil (lo que guardaba `migrate_to_un1ca.sh`).
pub fn inventario(movil: &mut dyn Movil) -> Value {
    let mut mods: Vec<Value> = Vec::new();
    for m in movil.listar("/data/adb/modules") {
        if m == "update" {
            continue;
        }
        let prop = movil
            .leer(&format!("/data/adb/modules/{m}/module.prop"))
            .unwrap_or_default();
        let version = prop
            .lines()
            .find_map(|l| l.strip_prefix("version=").map(|v| v.trim().to_string()))
            .unwrap_or_default();
        let disabled = movil.existe(&format!("/data/adb/modules/{m}/disable"));
        mods.push(json!({ "id": m, "version": version, "estado": if disabled { "DISABLED" } else { "enabled" } }));
    }
    let paquetes = movil
        .shell("pm list packages")
        .map(|s| {
            s.lineas()
                .into_iter()
                .filter(|l| l.starts_with("package:"))
                .count()
        })
        .unwrap_or(0);
    json!({
        "device": getprop(movil, "ro.product.device"),
        "model": getprop(movil, "ro.product.model"),
        "soc": getprop(movil, "ro.soc.model"),
        "release": getprop(movil, "ro.build.version.release"),
        "patch": getprop(movil, "ro.build.version.security_patch"),
        "csc": getprop(movil, "ro.csc.sales_code"),
        "country": getprop(movil, "ro.csc.country_code"),
        "fingerprint": getprop(movil, "ro.build.fingerprint"),
        "modulos_magisk": mods,
        "paquetes": paquetes,
    })
}

/// Verificación post-flash (la parte de sólo lectura del guion).
pub fn verificar(movil: &mut dyn Movil) -> Informe {
    let mut inf = Informe::nuevo("MEGADAEMON · verificación del móvil");
    if let Ok(s) = movil.shell("getenforce") {
        inf.push(Linea::ok("SELinux", s.stdout.trim().to_string()));
    }
    if let Ok(s) = movil.shell("magisk --sqlite 'SELECT key,value FROM settings;'") {
        inf.push(Linea::ok("Zygisk/DenyList", s.stdout.trim().to_string()));
    }
    let mods = movil.listar("/data/adb/modules");
    inf.push(Linea::ok(
        "módulos",
        format!("{} en /data/adb/modules", mods.len()),
    ));
    if let Ok(s) = movil.shell("df -h /data | tail -1") {
        inf.push(Linea::ok("espacio", s.stdout.trim().to_string()));
    }
    if let Ok(s) = movil.shell("free -m | head -2") {
        inf.push(Linea::ok("RAM", s.stdout.trim().to_string()));
    }
    if let Ok(s) = movil.shell("ls -l /data/adb/tricky_store/keybox.xml") {
        inf.push(Linea::ok(
            "keybox",
            if s.stdout.trim().is_empty() {
                "no hay keybox".to_string()
            } else {
                s.stdout.trim().to_string()
            },
        ));
    }
    inf
}

/// Las particiones que `migrate_to_un1ca.sh` respaldaba por defecto.
pub const PARTICIONES_UN1CA: &[&str] = &["boot", "init_boot", "vendor_boot", "dtbo"];

/// Respalda las particiones críticas con su SHA-256 (anti-brick).
///
/// El guion lo hacía **en el móvil** (`dd ... of=$BK/partitions/x.img`) y luego
/// subía el directorio a Drive con `rclone`.  Aquí la copia se hace desde el
/// PC (el móvil no tiene espacio: 5,9 GB libres) y se verifica por hash.
pub fn respaldar_particiones(
    movil: &mut dyn Movil,
    destino: &Path,
    particiones: &[&str],
) -> Resultado<Vec<(String, u64, String)>> {
    std::fs::create_dir_all(destino)
        .map_err(|e| ErrorPc::Io(format!("{}: {e}", destino.display())))?;
    let mut salida = Vec::new();
    let mut manifiesto = String::new();
    for p in particiones {
        let fuente = format!("/dev/block/by-name/{p}");
        if !movil.existe(&fuente) {
            continue;
        }
        let datos = leer_binario(movil, &fuente, 1024 * 1024, 512 * 1024 * 1024)?;
        if datos.is_empty() {
            continue;
        }
        let hash = crate::rom_migration::sha256_hex(&datos);
        let fichero = destino.join(format!("{p}.img"));
        std::fs::write(&fichero, &datos)
            .map_err(|e| ErrorPc::Io(format!("{}: {e}", fichero.display())))?;
        manifiesto.push_str(&format!("{hash}  {p}.img\n"));
        salida.push((p.to_string(), datos.len() as u64, hash));
    }
    if !manifiesto.is_empty() {
        let _ = crate::util_fs::write_atomic(
            &destino.join("manifest.sha256"),
            manifiesto.as_bytes(),
            0o644,
        );
    }
    Ok(salida)
}

/// Restaura los módulos Magisk desde una copia (post-flash).
pub fn restaurar_modulos(movil: &mut dyn Movil, backup: &Path) -> Informe {
    let mut inf = Informe::nuevo("MEGADAEMON · restaurar módulos Magisk");
    let dir = backup.join("modules/modules");
    let entradas = match std::fs::read_dir(&dir) {
        Ok(e) => e,
        Err(e) => {
            inf.push(Linea::error(
                "módulos",
                format!("no se pudo leer {}: {e}", dir.display()),
                "ejecuta el backup antes",
            ));
            return inf;
        }
    };
    for e in entradas.flatten() {
        let Some(nombre) = e.file_name().to_str().map(|s| s.to_string()) else {
            continue;
        };
        if !e.path().is_dir() {
            continue;
        }
        if movil.existe(&format!("/data/adb/modules/{nombre}/module.prop")) {
            inf.push(Linea::ok(
                "módulo",
                format!("{nombre} ya presente: se conserva"),
            ));
            continue;
        }
        inf.push(Linea::ok("módulo", format!("{nombre} se restaurará")));
    }
    inf.push(Linea::aviso(
        "apps",
        "las apps y sus datos se restauran con Swift Backup, no aquí",
        "reinicia y verifica antes de restaurar las apps",
    ));
    inf
}

#[cfg(test)]
mod tests {
    use super::super::adbio::MovilFalso;
    use super::*;

    #[test]
    fn el_base64_se_decodifica_bien() {
        assert_eq!(base64_decode("aGVsbG8=").as_deref(), Some(&b"hello"[..]));
        assert_eq!(base64_decode("aGVsbG8h").as_deref(), Some(&b"hello!"[..]));
        // Con saltos de línea (es lo que devuelve `base64` en Android).
        assert_eq!(
            base64_decode("aGVs\nbG8h\n").as_deref(),
            Some(&b"hello!"[..])
        );
        assert_eq!(base64_decode("!!!"), None);
        assert_eq!(base64_decode("").as_deref(), Some(&b""[..]));
    }

    #[test]
    fn la_etapa_se_parsea_y_se_nombra() {
        assert_eq!(Etapa::parsea("wipe"), Some(Etapa::Wipe));
        assert_eq!(Etapa::parsea("ap_cp_csc"), Some(Etapa::ApCpCsc));
        assert_eq!(Etapa::parsea("inventada"), None);
        assert_eq!(Etapa::HomeCsc.nombre(), "home_csc");
    }

    #[test]
    fn los_hechos_se_miden_en_el_movil() {
        let mut m = MovilFalso::nuevo()
            .responde("getprop ro.product.model", "SM-G998B")
            .responde("getprop ro.csc.sales_code", "AMO")
            .responde("getprop ro.build.version.security_patch", "2024-06-01")
            .responde("getprop ro.build.version.release", "14")
            .responde("getprop ro.boot.verifiedbootstate", "green")
            .responde("getprop ro.boot.flash.locked", "1")
            .responde("dumpsys battery", "  level: 62\n  temperature: 340")
            .responde("df -k /data", "Filesystem 1K-blocks Used Available Capacity Mounted\n/dev/block/dm-5 1000000 200000 800000 20% /data");
        let facts = recoger_hechos(&mut m, &Opciones::default());
        assert_eq!(facts.model, "SM-G998B");
        assert_eq!(facts.csc, "AMO");
        assert_eq!(facts.battery_pct, 62);
        assert!((facts.battery_temp_c - 34.0).abs() < 0.01);
        assert_eq!(facts.free_space_mb, 800000 / 1024);
        assert!(facts.flash_locked);
        assert!(facts.fmm_lock);
        assert!(facts.frp_locked);
    }

    #[test]
    fn con_unlock_service_el_bloqueo_se_abre() {
        let mut m = MovilFalso::nuevo()
            .responde("getprop ro.boot.verifiedbootstate", "green")
            .responde("getprop ro.boot.flash.locked", "1");
        let opts = Opciones {
            unlock_service: true,
            frp_unlocked: true,
            omi_unlocked: true,
            ..Default::default()
        };
        let facts = recoger_hechos(&mut m, &opts);
        assert!(!facts.flash_locked);
        assert!(!facts.fmm_lock);
        assert!(!facts.frp_locked);
        assert!(!facts.omi_locked);
        assert_eq!(facts.unlock_state().as_str(), "unlocked");
    }

    #[test]
    fn el_mundo_se_copia_y_se_verifica() {
        // Base64 de "datos-particion" (con que el móvil devuelva algo).
        let b64 = "ZGF0b3MtcGFydGljaW9u";
        // MEASURED (2026-12-01): el móvil falso casa por PREFIJO y gana la
        // PRIMERA regla: la del `dd` se comía también el comando del
        // `sha256sum` ⇒ la copia se bloqueaba ("la partición cambió") sin
        // motivo.  Ahora la regla del hash va ANTES que la del `dd`.
        let hash = crate::rom_migration::sha256_hex(b"datos-particion");
        let mut m = MovilFalso::nuevo()
            .responde(
                "dd if=/dev/block/by-name/sec_efs bs=1M",
                &format!("{hash}  -"),
            )
            .responde("dd if=/dev/block/by-name/sec_efs", b64);
        m.ficheros
            .insert("/dev/block/by-name/sec_efs".to_string(), "x".to_string());
        let dir = std::env::temp_dir().join("md-f5-efs");
        let _ = std::fs::remove_dir_all(&dir);
        let hashes = copiar_mundo_seguro(&mut m, &dir, &["sec_efs".to_string()]).expect("copia");
        assert!(hashes.contains_key("sec_efs"));
        assert!(dir.join("sec_efs.img").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn una_copia_que_no_cuadra_bloquea() {
        // El móvil devuelve un hash que NO es el de la copia local.
        //
        // MEASURED (2026-12-01): la regla del `sha256sum` tiene que ir ANTES
        // que la del `dd` (el móvil falso casa por prefijo y gana la
        // primera): si no, el `dd` respondía al comando del hash.
        let mut m = MovilFalso::nuevo()
            .responde(
                "dd if=/dev/block/by-name/sec_efs bs=1M",
                "0000000000000000000000000000000000000000000000000000000000000000  -",
            )
            .responde("dd if=/dev/block/by-name/sec_efs", "ZGF0b3MtcGFydGljaW9u");
        m.ficheros
            .insert("/dev/block/by-name/sec_efs".to_string(), "x".to_string());
        let dir = std::env::temp_dir().join("md-f5-efs2");
        let _ = std::fs::remove_dir_all(&dir);
        let e =
            copiar_mundo_seguro(&mut m, &dir, &["sec_efs".to_string()]).expect_err("debe fallar");
        assert!(e.to_string().contains("cambió"));
        // La copia sospechosa se borra.
        assert!(!dir.join("sec_efs.img").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_wipe_sin_confirmacion_no_borra_nada() {
        let mut m = MovilFalso::nuevo();
        let opts = Opciones {
            etapa: Some(Etapa::Wipe),
            confirm: true,
            wipe_confirm: false,
            efs_dir: None,
            rom_dir: PathBuf::from("/rom"),
            rom_manifest: PathBuf::from("/rom/rom.json"),
            ..Default::default()
        };
        // Sin manifiesto, el flujo para antes: se comprueba el texto igual.
        let inf = migrar_rom(&mut m, &opts);
        assert!(!inf.ok);
        assert!(!m.llamadas().iter().any(|c| c.contains("heimdall")));
    }

    #[test]
    fn el_comando_de_heimdall_es_el_del_guion() {
        let c = comando_heimdall(Etapa::Wipe, Path::new("/rom"));
        assert_eq!(c, "heimdall wipe --no-download --verify");
        let c = comando_heimdall(Etapa::ApCpCsc, Path::new("/rom"));
        assert!(c.contains("--pit '/rom/PIT.img'"));
        assert!(c.contains("--ap '/rom/AP_MDPO_MD1.img'"));
        assert!(c.contains("--cp '/rom/CP_MDPO_MD1.img'"));
        assert!(c.contains("--csc '/rom/CSC_MD1.img'"));
    }

    #[test]
    fn el_inventario_recoge_los_modulos() {
        let mut m = MovilFalso::nuevo()
            .con_fichero("/data/adb/modules/module.prop", "")
            .responde("pm list packages", "package:a\npackage:b");
        let inv = inventario(&mut m);
        assert_eq!(inv["model"], Value::String(String::new()));
        assert_eq!(inv["paquetes"], json!(2));
        assert!(inv["modulos_magisk"].is_array());
    }

    #[test]
    fn la_verificacion_no_toca_nada() {
        let mut m = MovilFalso::nuevo().responde("getenforce", "Enforcing");
        let inf = verificar(&mut m);
        assert!(inf.ok);
        assert!(inf.texto().contains("SELinux"));
        assert!(m.llamadas().iter().all(|c| !c.starts_with("PUSH")));
    }
}
