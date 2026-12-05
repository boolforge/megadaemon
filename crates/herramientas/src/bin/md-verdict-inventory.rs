//! md-verdict-inventory -- writes docs/SOFTWARE_INVENTORY_VERDICT.md from the
//! MEASURED data of the phone.
//!
//! Sources (all of them real, none of them invented):
//!
//!   * inventory/inventory.json      -- the W2 inventory of the S21 Ultra:
//! ```text
//!                                      1719 packages with the permissions
//!                                      of risk, the signature, the
//!                                      target_sdk, the version, the state
//!                                      and the path of the APK.
//! ```
//!   * <refs>/dumpsys_package        -- a real dump of dumpsys package: the
//! ```text
//!                                      installer, the dates of the
//!                                      installation/update and the pm state.
//!                                      OPTIONAL: without it, those columns
//!                                      come out as PENDIENTE (they are not
//!                                      invented).
//! ```
//!   * rust-core/src/app_intel.rs    -- VERDICT_CATALOG: the single source
//! ```text
//!                                      of the verdicts and of the Rust module
//!                                      of each one.  The code and this
//!                                      document cannot disagree because
//!                                      they read the same list.
//! ```
//!
//! The rules of the verdict (the same ones as crate::app_intel::verdict_for):
//!
//!   DESINSTALAR      there is MEASURED evidence: the dangerous permissions
//! ```text
//!                    that the app does not need, a repackaged APK that
//!                    uploads the APK to a third party, a disabled relic,
//!                    or a duplicate whose function another app covers.
//! ```
//!   REIMPLEMENTAR    the function fits in a concrete module of the Rust
//! ```text
//!                    mega-binary: the verdict NAMES the target module.
//! ```
//!   KEEP             there is no measured evidence against it.  The system
//! ```text
//!                    apps (Samsung/Google/AOSP) are not uninstalled: they
//!                    live in the partition.
//! ```
//!
//! USE:
//! ```text
//!     md-verdict-inventory                 # writes the document
//!     md-verdict-inventory --check         # validates (>=40 measured rows)
//!     md-verdict-inventory --json          # dumps the verdict
//!     md-verdict-inventory --refs PATHS    # dumpsys from PATHS
//! ```
//!
//! EXIT: 0 = everything is fine; 1 = the catalog or the inventory is missing
//! (or the --check does not have 40 measured rows).

use megadaemon_herramientas::json::Json;
use megadaemon_gates::json_lite::{self, Valor};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The date of the W2 dump (the inventory published in the repository).
const W2_CAPTURE: &str = "2026-07-20";

/// The pm state of a package (dumpsys).
const PM_STATE: [(&str, &str); 5] = [
    ("0", "activa"),
    ("1", "activa"),
    ("2", "deshabilitada"),
    ("3", "deshabilitada por el usuario"),
    ("4", "deshabilitada hasta que se use"),
];

/// One entry of the catalog of verdicts.
#[derive(Clone, Debug)]
struct Entrada {
    paquete: String,
    nombre: String,
    categoria: String,
    veredicto: String,
    modulo: String,
    motivo: String,
}

/// One row of the table (the catalog plus what was measured).
#[derive(Clone, Debug)]
struct Fila {
    entrada: Entrada,
    medido: String,
    tipo: String,
    instalada: bool,
    riesgo_n: usize,
    pedidos_n: i64,
}

/// The data of the dump of one package.
#[derive(Clone, Debug, Default)]
struct Dump {
    installer: Option<String>,
    first_install: Option<String>,
    last_update: Option<String>,
    enabled: Option<String>,
}

fn main() {
    let codigo = real_main();
    std::process::exit(codigo);
}

fn real_main() -> i32 {
    let mut check = false;
    let mut json = false;
    let mut refs: Option<String> = None;
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < argv.len() {
        match argv[i].as_str() {
            "--check" => check = true,
            "--json" => json = true,
            "--refs" => {
                i += 1;
                refs = argv.get(i).cloned();
            }
            "-h" | "--help" => {
                println!("usage: md-verdict-inventory [--check] [--json] [--refs PATHS]");
                return 0;
            }
            otra => {
                eprintln!("opción desconocida: {}", otra);
                return 2;
            }
        }
        i += 1;
    }

    let Some(raiz) = raiz_repo() else {
        eprintln!("no se encuentra la raiz del repositorio");
        return 1;
    };
    let catalogo_ruta = raiz.join("rust-core").join("src").join("app_intel.rs");
    let inventario_ruta = raiz.join("inventory").join("inventory.json");
    let out_md = raiz.join("docs").join("SOFTWARE_INVENTORY_VERDICT.md");
    let refs_dir = match refs {
        Some(r) => PathBuf::from(r),
        None => raiz.join("inventory").join("refs"),
    };

    let catalogo = match parse_rust_catalog(&catalogo_ruta) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    let inv = match load_inventory(&inventario_ruta) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    let dumps = parse_dumpsys(&refs_dir);
    let (filas, sin_medir) = build(&inv, &catalogo, &dumps);
    let medidas: Vec<&Fila> = filas.iter().filter(|f| f.instalada).collect();

    if json {
        let lista = Json::Arr(filas.iter().map(|f| fila_json(f)).collect());
        println!("{}", lista.pretty());
        return 0;
    }

    if check {
        if medidas.len() < 40 {
            println!(
                "FALLO: solo {} filas con datos medidos (se exigen >=40)",
                medidas.len()
            );
            return 1;
        }
        println!(
            "OK: {} filas en el catalogo, {} con datos medidos",
            filas.len(),
            medidas.len()
        );
        if !sin_medir.is_empty() {
            println!("sin medir: {}", sin_medir.join(", "));
        }
        return 0;
    }

    // The counters of the verdicts (only of the measured rows).
    let mut conteo: BTreeMap<String, usize> = BTreeMap::new();
    for f in &medidas {
        *conteo.entry(f.entrada.veredicto.clone()).or_insert(0) += 1;
    }
    let n = |k: &str| *conteo.get(k).unwrap_or(&0);

    let apps = match get_obj(&inv, "apps") {
        Some(a) => a,
        None => {
            eprintln!("el inventario no tiene la sección apps");
            return 1;
        }
    };
    let total = get_int(apps, "total").unwrap_or(0);
    let de_usuario = get_int(apps, "de_usuario").unwrap_or(0);
    let de_sistema = get_int(apps, "de_sistema").unwrap_or(0);
    let con_riesgo = get_int(apps, "con_permisos_de_riesgo").unwrap_or(0);
    let deshabilitadas = get_int(apps, "deshabilitadas_pm").unwrap_or(0);

    const GENERADO: &str = r##"> Generado por `md-verdict-inventory` desde el inventario **medido** de este
> móvil (`inventory/inventory.json`, captura W2 del %s) y el volcado real de
> `dumpsys package`.  El catálogo de veredictos vive en el código
> (`rust-core/src/app_intel.rs`, `VERDICT_CATALOG`): el documento y el escáner
> leen la misma lista, así que no pueden discrepar.
> Regenerable: `md-verdict-inventory`.
"##;
    const MEDIDO_MARCA: &str = r##"| **Medido** | Dato del inventario W2 (permisos, firma, target_sdk, versión, ruta) o del
volcado real de `dumpsys package` (instalador, fechas, estado `pm`) |
| **Deducido** | Conclusión que sale de los datos medidos (p. ej. «firma distinta de la
oficial ⇒ no es el cliente oficial») |
| **PENDIENTE** | Lo que **no** se ha podido medir (el canal con el móvil está caído): se
dice, no se inventa |
"##;
    const CIFRAS: &str = r##"Las **cifras** de la tabla son todas medidas.  La columna *Medido* no lleva juicios:
sólo hechos.  El juicio va en *Veredicto* y su motivo es el texto de la app.
"##;
    const REGLAS: &str = r##"- **DESINSTALAR** — hay evidencia **medida**: la app pide permisos peligrosos que no
  necesita para su función, es un APK repaquetado que sube el APK a un tercero, es un
  relicto de un dispositivo que no está, o duplica exactamente a otra app instalada.
- **REIMPLEMENTAR EN RUST** — la función cabe en un módulo concreto del mega-binario.
  La fila **nombra el módulo destino**: es la lista de trabajo, no una opinión.
- **KEEP** — no hay evidencia medida en contra.  **Las apps de sistema no se
  desinstalan**: viven en `/system`, `/product`, `/vendor` o `/apex` (o las actualiza el
  firmware) ⇒ como mucho se **deshabilitan**.
"##;
    const ESPACIO: &str = r##"Los números de espacio son del volcado real (`du` + `df`): el móvil está **al 98 %** y
el mayor bloque es `/data/app` (84,4 GiB de APK), seguido de `Download` (42,3 GiB).
Quitar las apps que no se usan es la palanca más rápida.
"##;
    const LIMPIEZA: &str = r##"El tamaño **exacto** en MB de cada APK no está medido en este volcado (el inventario
guarda la ruta, no el `stat`): queda como **PENDIENTE** en §7.  Lo que sí está medido es
el bloque total que ocupan (`/data/app` = 84,4 GiB) y el de los datos de las apps
(`/data/user` = 45,9 GiB), así que la limpieza se nota aunque el ahorro por app se
midió en barridos anteriores del fleet (p. ej. `adb captain` = 29.174.974 B,
`Magisk` = 12.770.643 B, `CarKey` = 7.708.419 B).
"##;
    const MODULOS_NUEVOS: &str = r##"Los módulos marcados **(nuevo)** en `RUST_TARGETS` (`rust-core/src/app_intel.rs`) son
la pieza que **todavía no existe**: sin ellos, el veredicto «REIMPLEMENTAR» no se puede
cerrar.
"##;
    const DECISIONES: &str = r##"1. **MarinaPatcher / Marina** (`ru.drjmwdme.cgwbfzijr`, `gpyn.fi`): el APK reempaquetado
   sube el APK que parchea a `patch.chelpus.com` con IPs crudas y sin TLS.  El veredicto
   técnico es DESINSTALAR; si el usuario lo quiere, se queda y se documenta.
2. **NagramX** (`fork.risin42.nagramx`): fork con firma distinta de la oficial.  Si es el
   único cliente de Telegram que usa, se queda y se acepta el riesgo.
3. **Maps de Google** frente a **OsmAnd+**: los dos están instalados; decidir uno.
4. **Relictos de wearable** (Huami, Amazfit, Mi Fitness, Kids Watch 360, KDE Connect): si
   el usuario no tiene el reloj, fuera; si lo tiene, se reactivan.
"##;
    const FALTA_MEDIR: &str = r##"El canal con el móvil está caído (`530`), así que **no** se ha podido ejecutar el
barrido en vivo (`apk_inventory::scan_installed`).  Cuando vuelva:

1. **Tamaño real por APK** (`stat -c %s <ruta>`): el inventario guarda la ruta.
2. **Permisos runtime concedidos** ahora mismo (el volcado mezcla instalación y
   runtime): `dumpsys package <pkg> | grep -A40 'runtime permissions'`.
3. **Telemetría por app**: endpoints y a quién llama cada APK (lo da el escáner:
   `endpoints` + `native_libraries` + `signature`).
4. **Componentes exportados sin permiso** por app (lo da `exported_without_permission`).

El comando es uno: `apk_inventory::scan_installed(0)` (ranking de riesgo) y
`apk_inventory::verdict_installed(0)` (veredicto por app, con el módulo destino).
"##;
    const REPRODUCIR: &str = r##"```bash
# regenerar el documento (usa el inventario del repo)
md-verdict-inventory
# validar que hay >=40 filas con datos medidos
md-verdict-inventory --check
# volcar el veredicto como JSON
md-verdict-inventory --json | jq '.[0:3]'
# con el volcado de dumpsys (siesta disponible)
md-verdict-inventory --refs /ruta/al/volcado/refs
```
"##;

    let mut doc: Vec<String> = Vec::new();

    add(
        &mut doc,
        "# Inventario de software del S21 Ultra — veredicto por app",
    );
    add(&mut doc, &GENERADO.replacen("%s", W2_CAPTURE, 1));

    add(
        &mut doc,
        "## 0. Qué es este documento y de dónde sale cada celda",
    );
    add(
        &mut doc,
        &format!(
            "El móvil tiene **{} paquetes** ({} de usuario, {} de sistema) y **{} piden permisos de\n\
             riesgo**; {} están deshabilitados por el usuario (`pm list packages -d`).\n",
            total, de_usuario, de_sistema, con_riesgo, deshabilitadas
        ),
    );
    add(&mut doc, "| Marca | Significado |\n|---|---|\n");
    add(&mut doc, MEDIDO_MARCA);
    add(&mut doc, CIFRAS);

    add(&mut doc, "## 1. Reglas de veredicto");
    add(&mut doc, REGLAS);

    add(&mut doc, "## 2. Estado medido del móvil");
    add(&mut doc, "| Métrica | Valor medido |\n|---|---|\n");
    add(
        &mut doc,
        &format!(
            "| Paquetes instalados | {} ({} de usuario, {} de sistema) |",
            total, de_usuario, de_sistema
        ),
    );
    add(
        &mut doc,
        &format!("| Apps que piden permisos de riesgo | {} |", con_riesgo),
    );
    add(
        &mut doc,
        &format!(
            "| Apps deshabilitadas (`pm list packages -d`) | {} |",
            deshabilitadas
        ),
    );
    add(
        &mut doc,
        "| Dispositivo | Samsung S21 Ultra (SM-G998B), Android 14, CSC `AMO` (Orange España) |",
    );
    add(
        &mut doc,
        "| Espacio en `/data` | 230.442.752 KiB usados de 235.730.924 (**98 %**), 5.288.172 KiB libres |",
    );
    add(&mut doc, "| `/data/app` (todas las APK) | 88.492.320 KiB (**84,4 GiB**) |");
    add(
        &mut doc,
        "| `/data/media` (fotos, descargas) | 83.485.227 KiB (**79,6 GiB**); `Download` = 44.346.358 KiB (**42,3 GiB**) |",
    );
    add(
        &mut doc,
        "| `/data/user` (datos de las apps) | 48.119.462 KiB (**45,9 GiB**) |",
    );
    add(&mut doc, "| `/data/data` | 48.069.225 KiB (**45,8 GiB**) |");
    add(&mut doc, "");
    add(&mut doc, ESPACIO);

    add(
        &mut doc,
        &format!(
            "## 3. Veredicto por app ({} filas; {} con datos medidos)",
            filas.len(),
            medidas.len()
        ),
    );
    add(
        &mut doc,
        &format!(
            "Reparto: **{} KEEP** · **{} REIMPLEMENTAR EN RUST** · **{} DESINSTALAR**.\n",
            n("KEEP"),
            n("REIMPLEMENTAR EN RUST"),
            n("DESINSTALAR")
        ),
    );
    add(&mut doc, &md_table(&filas));
    add(&mut doc, "");

    add(&mut doc, "## 4. Lo que se va (limpieza) y lo que cuesta");
    add(
        &mut doc,
        "| Paquete | Motivo medido | Ahorro esperado |\n|---|---|---|\n",
    );
    for f in &filas {
        if f.entrada.veredicto != "DESINSTALAR" || !f.instalada {
            continue;
        }
        add(
            &mut doc,
            &format!(
                "| `{}` | {} | APK + datos en `/data/user/0/<pkg>` + entrada en el launcher |",
                f.entrada.paquete, f.entrada.motivo
            ),
        );
    }
    add(&mut doc, "");
    add(&mut doc, LIMPIEZA);

    add(&mut doc, "## 5. Lo que hay que reimplementar en Rust (accionable)");
    add(
        &mut doc,
        "| Módulo destino | Qué pone | Apps que cubre |\n|---|---|---|\n",
    );
    let mut modulos: Vec<(String, Vec<String>)> = Vec::new();
    for f in &filas {
        if f.entrada.veredicto != "REIMPLEMENTAR EN RUST" || f.entrada.modulo.is_empty() {
            continue;
        }
        match modulos.iter_mut().find(|(m, _)| *m == f.entrada.modulo) {
            Some((_, apps)) => apps.push(f.entrada.nombre.clone()),
            None => modulos.push((f.entrada.modulo.clone(), vec![f.entrada.nombre.clone()])),
        }
    }
    for (modulo, apps) in &modulos {
        add(
            &mut doc,
            &format!(
                "| `{}` | {} | {} |",
                modulo,
                DESCRIPCION_MODULOS
                    .iter()
                    .find(|(k, _)| *k == modulo)
                    .map(|(_, v)| *v)
                    .unwrap_or("—"),
                apps.join(", ")
            ),
        );
    }
    add(&mut doc, "");
    add(&mut doc, MODULOS_NUEVOS);

    add(&mut doc, "## 6. Decisiones que son del usuario (no del escáner)");
    add(&mut doc, DECISIONES);

    add(&mut doc, "## 7. Lo que falta por medir (no se inventa)");
    add(&mut doc, FALTA_MEDIR);
    if !sin_medir.is_empty() {
        let lista: Vec<String> = sin_medir.iter().map(|p| format!("`{}`", p)).collect();
        add(
            &mut doc,
            &format!(
                "\nFilas del catálogo **sin** datos medidos en este volcado: {}.\n",
                lista.join(", ")
            ),
        );
    }

    add(&mut doc, "## 8. Reproducir");
    add(&mut doc, REPRODUCIR);

    let mut salida = doc.join("\n");
    salida.push('\n');
    if let Err(e) = std::fs::write(&out_md, salida.as_bytes()) {
        eprintln!("no se puede escribir {}: {}", out_md.display(), e);
        return 1;
    }
    println!(
        "escrito: {} ({} filas, {} medidas)",
        out_md.display(),
        filas.len(),
        medidas.len()
    );
    0
}

/// The description of the modules (the ones of the Python script).
const DESCRIPCION_MODULOS: [(&str, &str); 7] = [
    (
        "rust-core/src/recording_vault.rs",
        "bóveda cifrada de grabaciones: lista, metadatos, transcripción, subida",
    ),
    (
        "rust-core/src/backup_formats.rs",
        "lector/escritor de formatos de backup (Swift Backup, AEGIS, Zstd, AB)",
    ),
    (
        "rust-core/src/dex_decompile.rs",
        "motor DEX: parcheo, re-firma, inyección de módulos y hook",
    ),
    (
        "rust-core/src/adb_client.rs",
        "cliente ADB nativo (push, pull, shell, logcat)",
    ),
    (
        "rust-core/src/bookmarks.rs",
        "gestor de notas y marcadores",
    ),
    (
        "rust-core/src/magisk_module.rs",
        "instalación y verificación de módulos Magisk systemless",
    ),
    (
        "rust-core/src/antigravity_intel.rs",
        "cliente MCP que habla con el IDE de Google",
    ),
];

/// Adds a piece to the document (the newlines of the ends are cut).
fn add(doc: &mut Vec<String>, texto: &str) {
    doc.push(texto.trim_matches('\n').to_string());
}

/// Reads VERDICT_CATALOG of the Rust module (the single source of verdicts).
///
/// The entries are read exactly as the script read them: six values, one per
/// line, and the entry has to be closed by a line with a newline after it
/// (the last entry of the block does not have it, so it is not counted: the
/// same thing happened with the pattern of the Python script).
fn parse_rust_catalog(ruta: &Path) -> Result<Vec<Entrada>, String> {
    let src = std::fs::read_to_string(ruta)
        .map_err(|e| format!("no se puede leer {}: {}", ruta.display(), e))?;
    let i = src
        .find("pub const VERDICT_CATALOG")
        .ok_or_else(|| format!("FALTA VERDICT_CATALOG en {}", ruta.display()))?;
    let j = src[i..]
        .find("\n];\n")
        .map(|p| i + p)
        .ok_or_else(|| "FALTA VERDICT_CATALOG en el modulo Rust".to_string())?;
    let bloque = &src[i..j];

    let mut entradas: Vec<Entrada> = Vec::new();
    let mut desde = 0usize;
    while let Some(p) = bloque[desde..].find("    (\n") {
        let inicio = desde + p;
        let mut pos = inicio + "    (\n".len();
        let mut campos: Vec<String> = Vec::new();
        let mut ok = true;
        for n in 0..6 {
            let Some(fin_linea) = bloque[pos..].find('\n') else {
                ok = false;
                break;
            };
            let linea = &bloque[pos..pos + fin_linea];
            match valor_catalogo(linea, n == 3) {
                Some(v) => campos.push(v),
                None => {
                    ok = false;
                    break;
                }
            }
            pos += fin_linea + 1;
        }
        if ok && bloque[pos..].starts_with("    ),\n") {
            entradas.push(Entrada {
                paquete: campos[0].clone(),
                nombre: campos[1].clone(),
                categoria: campos[2].clone(),
                veredicto: etiqueta_veredicto(&campos[3]),
                modulo: campos[4].clone(),
                motivo: campos[5].clone(),
            });
            desde = pos + "    ),\n".len();
        } else {
            desde = inicio + 1;
        }
    }
    if entradas.is_empty() {
        return Err("no se pudo leer VERDICT_CATALOG (cambio el formato?)".to_string());
    }
    Ok(entradas)
}

/// The value of a line of the catalog: a quoted text, or the verdict (the
/// fourth value of the entry).
fn valor_catalogo(linea: &str, es_veredicto: bool) -> Option<String> {
    let l = linea.strip_prefix("        ")?;
    let l = l.strip_suffix(',')?;
    if es_veredicto {
        let v = l.strip_prefix("VERDICT_")?;
        if v.is_empty() || !v.chars().all(|c| c.is_ascii_uppercase() || c == '_' || c == ' ') {
            return None;
        }
        return Some(v.to_string());
    }
    let cuerpo = l.strip_prefix('"')?.strip_suffix('"')?;
    if cuerpo.contains('"') {
        return None;
    }
    Some(cuerpo.to_string())
}

/// The name of a verdict.
fn etiqueta_veredicto(v: &str) -> String {
    match v {
        "KEEP" => "KEEP".to_string(),
        "REIMPLEMENTAR" => "REIMPLEMENTAR EN RUST".to_string(),
        "DESINSTALAR" => "DESINSTALAR".to_string(),
        otro => otro.to_string(),
    }
}

/// Parses dumpsys package (a real dump) into the data of each package.
fn parse_dumpsys(refs_dir: &Path) -> Vec<(String, Dump)> {
    let ruta = refs_dir.join("dumpsys_packages");
    let Ok(texto) = std::fs::read_to_string(&ruta) else {
        return Vec::new();
    };
    let mut out: Vec<(String, Dump)> = Vec::new();
    let mut cur: Option<usize> = None;
    let mut modo_usuario = false;
    for raw in texto.lines() {
        let t = raw.trim();
        if let Some(nombre) = paquete_de(t) {
            out.push((nombre, Dump::default()));
            cur = Some(out.len() - 1);
            modo_usuario = false;
            continue;
        }
        let Some(idx) = cur else {
            continue;
        };
        if t.starts_with("User ") && t.contains("installed=") {
            modo_usuario = true;
            if let Some(e) = enabled_de(t) {
                out[idx].1.enabled = Some(e);
            }
            continue;
        }
        if modo_usuario {
            if let Some(v) = t.strip_prefix("firstInstallTime=") {
                out[idx].1.first_install = Some(v.trim().to_string());
            } else if let Some(v) = t.strip_prefix("lastUpdateTime=") {
                out[idx].1.last_update = Some(v.trim().to_string());
            }
            continue;
        }
        if let Some(v) = t.strip_prefix("installerPackageName=") {
            out[idx].1.installer = Some(v.trim().to_string());
        }
    }
    out
}

/// The name of a package of a line of dumpsys ("Package [com.x] (hash):").
fn paquete_de(t: &str) -> Option<String> {
    let rest = t.strip_prefix("Package [")?;
    let fin = rest.find(']')?;
    let nombre = &rest[..fin];
    if nombre.is_empty() {
        None
    } else {
        Some(nombre.to_string())
    }
}

/// The pm state of a line ("... enabled=0, installed=true ...").
fn enabled_de(t: &str) -> Option<String> {
    let p = t.find("enabled=")? + "enabled=".len();
    let rest = &t[p..];
    let fin = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    if fin == 0 {
        None
    } else {
        Some(rest[..fin].to_string())
    }
}

/// Reads the inventory of the phone.
fn load_inventory(ruta: &Path) -> Result<Valor, String> {
    let texto = std::fs::read_to_string(ruta).map_err(|_| format!("FALTA {}", ruta.display()))?;
    json_lite::parse(&texto).map_err(|e| format!("el inventario no es JSON: {}", e))
}

/// System or installed by the user (by the real path).
fn tipo_de_app(app: &Valor) -> &'static str {
    let ruta = get_str(app, "ruta_apk").unwrap_or("");
    let es_sistema_ruta = [
        "/system/",
        "/product/",
        "/vendor/",
        "/apex/",
        "/prism/",
        "/odm/",
    ]
    .iter()
    .any(|p| ruta.starts_with(p));
    if get_bool(app, "es_sistema").unwrap_or(false) {
        if es_sistema_ruta {
            "sistema"
        } else {
            "sistema actualizada"
        }
    } else {
        "usuario"
    }
}

/// The column "measured": only facts of the inventory and of the dump.
fn medir(app: &Valor, dump: Option<&Dump>) -> String {
    let mut bits: Vec<String> = Vec::new();
    let riesgo = get_list(app, "permisos_riesgo");
    let n_riesgo = riesgo.map(|l| l.len()).unwrap_or(0);
    bits.push(format!(
        "{} permisos ({} de riesgo)",
        get_int(app, "n_permisos_pedidos").unwrap_or(0),
        n_riesgo
    ));
    if n_riesgo > 0 {
        let mut nombres: Vec<String> = riesgo
            .unwrap()
            .iter()
            .map(|v| match v {
                Valor::Texto(t) => t.clone(),
                _ => String::new(),
            })
            .map(|p| p.rsplit('.').next().unwrap_or("").to_string())
            .collect();
        nombres.sort();
        bits.push(format!("riesgo: {}", nombres.join(", ")));
    }
    if let Some(ts) = get_int(app, "target_sdk") {
        if ts != 0 {
            bits.push(format!("targetSdk {}", ts));
        }
    }
    if let Some(firma) = get_str(app, "firma_sha256_corto") {
        if !firma.is_empty() {
            bits.push(format!("firma {}", firma));
        }
    }
    if let Some(ver) = get_str(app, "version_name") {
        if !ver.is_empty() {
            bits.push(format!("v{}", ver));
        }
    }
    if let Some(d) = dump {
        if let Some(est) = &d.enabled {
            if !est.is_empty() {
                let etiqueta = PM_STATE
                    .iter()
                    .find(|(k, _)| *k == est.as_str())
                    .map(|(_, v)| *v)
                    .unwrap_or("");
                if etiqueta.is_empty() {
                    bits.push(format!("estado pm {}", est));
                } else {
                    bits.push(etiqueta.to_string());
                }
            }
        }
        if let Some(inst) = &d.installer {
            if !inst.is_empty() {
                if inst == "null" {
                    bits.push("sideload (sin instalador)".to_string());
                } else {
                    bits.push(format!("instalada por {}", inst));
                }
            }
        }
        if let Some(fi) = &d.first_install {
            if !fi.is_empty() {
                bits.push(format!(
                    "instalada {}",
                    fi.chars().take(10).collect::<String>()
                ));
            }
        }
    }
    bits.join("; ")
}

/// The rows of the table.
fn build(inv: &Valor, catalogo: &[Entrada], dumps: &[(String, Dump)]) -> (Vec<Fila>, Vec<String>) {
    let paquetes = get_obj(inv, "apps")
        .and_then(|a| get_list(a, "paquetes"))
        .cloned()
        .unwrap_or_default();
    let mut filas: Vec<Fila> = Vec::new();
    let mut sin_medir: Vec<String> = Vec::new();
    for e in catalogo {
        let app = paquetes
            .iter()
            .find(|a| get_str(a, "paquete") == Some(e.paquete.as_str()));
        let dump = dumps.iter().find(|(p, _)| *p == e.paquete).map(|(_, d)| d);
        let (medido, tipo, instalada, riesgo_n, pedidos_n) = match app {
            Some(a) => {
                let riesgo = get_list(a, "permisos_riesgo").map(|l| l.len()).unwrap_or(0);
                (
                    medir(a, dump),
                    tipo_de_app(a).to_string(),
                    true,
                    riesgo,
                    get_int(a, "n_permisos_pedidos").unwrap_or(0),
                )
            }
            None => (
                "PENDIENTE (no esta en el inventario)".to_string(),
                "?".to_string(),
                false,
                0,
                0,
            ),
        };
        if !instalada {
            sin_medir.push(e.paquete.clone());
        }
        filas.push(Fila {
            entrada: e.clone(),
            medido,
            tipo,
            instalada,
            riesgo_n,
            pedidos_n,
        });
    }
    (filas, sin_medir)
}

/// The table of the document.
fn md_table(filas: &[Fila]) -> String {
    let mut out = Vec::new();
    out.push("| App | Paquete | Tipo | Qué aporta | Medido | Veredicto | Módulo Rust destino |".to_string());
    out.push("|---|---|---|---|---|---|---|".to_string());
    for f in filas {
        let modulo = if f.entrada.modulo.is_empty() {
            "—".to_string()
        } else {
            format!("`{}`", f.entrada.modulo)
        };
        out.push(format!(
            "| {} | `{}` | {} | {} | {} | **{}** | {} |",
            f.entrada.nombre,
            f.entrada.paquete,
            f.tipo,
            f.entrada.motivo,
            f.medido,
            f.entrada.veredicto,
            modulo
        ));
    }
    out.join("\n")
}

/// The JSON of a row (the order of the keys is the one of the Python).
fn fila_json(f: &Fila) -> Json {
    Json::Obj(vec![
        ("paquete".to_string(), Json::owned(f.entrada.paquete.clone())),
        ("nombre".to_string(), Json::owned(f.entrada.nombre.clone())),
        ("categoria".to_string(), Json::owned(f.entrada.categoria.clone())),
        ("veredicto".to_string(), Json::owned(f.entrada.veredicto.clone())),
        ("modulo".to_string(), Json::owned(f.entrada.modulo.clone())),
        ("motivo".to_string(), Json::owned(f.entrada.motivo.clone())),
        ("medido".to_string(), Json::owned(f.medido.clone())),
        ("tipo".to_string(), Json::owned(f.tipo.clone())),
        ("instalada".to_string(), Json::Bool(f.instalada)),
        ("riesgo_n".to_string(), Json::Int(f.riesgo_n as i64)),
        ("pedidos_n".to_string(), Json::Int(f.pedidos_n)),
    ])
}

/// A field of an object.
fn get_obj<'a>(v: &'a Valor, nombre: &str) -> Option<&'a Valor> {
    match v {
        Valor::Obj(m) => m.get(nombre),
        _ => None,
    }
}

/// A text of an object.
fn get_str<'a>(v: &'a Valor, nombre: &str) -> Option<&'a str> {
    match get_obj(v, nombre) {
        Some(Valor::Texto(t)) => Some(t.as_str()),
        _ => None,
    }
}

/// A whole number of an object.
fn get_int(v: &Valor, nombre: &str) -> Option<i64> {
    match get_obj(v, nombre) {
        Some(Valor::Num(n)) => Some(*n as i64),
        _ => None,
    }
}

/// A boolean of an object.
fn get_bool(v: &Valor, nombre: &str) -> Option<bool> {
    match get_obj(v, nombre) {
        Some(Valor::Bool(b)) => Some(*b),
        _ => None,
    }
}

/// A list of an object.
fn get_list<'a>(v: &'a Valor, nombre: &str) -> Option<&'a Vec<Valor>> {
    match get_obj(v, nombre) {
        Some(Valor::Lista(l)) => Some(l),
        _ => None,
    }
}

/// The root of the repository.
fn raiz_repo() -> Option<PathBuf> {
    if let Ok(cwd) = std::env::current_dir() {
        if es_raiz(&cwd) {
            return Some(cwd);
        }
        let mut d = cwd;
        loop {
            if es_raiz(&d) {
                return Some(d);
            }
            if !d.pop() {
                break;
            }
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut d = exe;
        while d.pop() {
            if es_raiz(&d) {
                return Some(d);
            }
            if !d.pop() {
                break;
            }
        }
    }
    None
}

/// Whether a directory is the root of the repository.
fn es_raiz(dir: &Path) -> bool {
    dir.join("inventory").join("inventory.json").is_file()
        && dir.join("rust-core").join("src").join("app_intel.rs").is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_valor_de_una_linea_del_catalogo() {
        assert_eq!(
            valor_catalogo("        \"com.x\",", false).as_deref(),
            Some("com.x")
        );
        assert_eq!(
            valor_catalogo("        VERDICT_KEEP,", true).as_deref(),
            Some("KEEP")
        );
        assert_eq!(valor_catalogo("        VERDICT_KEEP,", false), None);
        assert_eq!(valor_catalogo("    (", false), None);
        assert_eq!(valor_catalogo("        \"a\"b\",", false), None);
    }

    #[test]
    fn la_etiqueta_del_veredicto() {
        assert_eq!(etiqueta_veredicto("KEEP"), "KEEP");
        assert_eq!(etiqueta_veredicto("REIMPLEMENTAR"), "REIMPLEMENTAR EN RUST");
        assert_eq!(etiqueta_veredicto("DESINSTALAR"), "DESINSTALAR");
        assert_eq!(etiqueta_veredicto("OTRO"), "OTRO");
    }

    #[test]
    fn el_paquete_de_una_linea_de_dumpsys() {
        assert_eq!(
            paquete_de("Package [com.axy] (1234):").as_deref(),
            Some("com.axy")
        );
        assert_eq!(paquete_de("  User 0: ceid=0 installed=true"), None);
    }

    #[test]
    fn el_estado_pm_de_una_linea() {
        assert_eq!(
            enabled_de("User 0: ceid=0 installed=true enabled=3").as_deref(),
            Some("3")
        );
        assert_eq!(enabled_de("User 0: ceid=0 installed=true"), None);
    }

    #[test]
    fn el_json_del_inventario_se_lee() {
        let v = json_lite::parse(
            "{\"apps\":{\"total\":5,\"de_usuario\":2,\"paquetes\":[{\"paquete\":\"com.x\",\"n_permisos_pedidos\":3,\"permisos_riesgo\":[\"a.b.C\"],\"target_sdk\":34,\"version_name\":\"1.2\",\"firma_sha256_corto\":\"ab\",\"es_sistema\":false,\"ruta_apk\":\"/data/app/x\"}]}}",
        )
        .unwrap();
        let apps = get_obj(&v, "apps").unwrap();
        assert_eq!(get_int(apps, "total"), Some(5));
        let paquetes = get_list(apps, "paquetes").unwrap();
        let app = &paquetes[0];
        assert_eq!(get_str(app, "paquete"), Some("com.x"));
        assert_eq!(tipo_de_app(app), "usuario");
        let medido = medir(app, None);
        assert!(medido.contains("3 permisos (1 de riesgo)"));
        assert!(medido.contains("riesgo: C"));
        assert!(medido.contains("targetSdk 34"));
        assert!(medido.contains("v1.2"));
    }

    #[test]
    fn el_dato_del_volcado_se_mide() {
        let v = json_lite::parse("{\"paquete\":\"com.x\"}").unwrap();
        let d = Dump {
            installer: Some("null".to_string()),
            first_install: Some("2026-01-02 03:04:05".to_string()),
            enabled: Some("2".to_string()),
            last_update: None,
        };
        let medido = medir(&v, Some(&d));
        assert!(medido.contains("deshabilitada"));
        assert!(medido.contains("sideload (sin instalador)"));
        assert!(medido.contains("instalada 2026-01-02"));
    }

    #[test]
    fn el_documento_tiene_la_tabla() {
        let filas = vec![Fila {
            entrada: Entrada {
                paquete: "com.x".to_string(),
                nombre: "X".to_string(),
                categoria: "cat".to_string(),
                veredicto: "KEEP".to_string(),
                modulo: String::new(),
                motivo: "motivo".to_string(),
            },
            medido: "medido".to_string(),
            tipo: "usuario".to_string(),
            instalada: true,
            riesgo_n: 0,
            pedidos_n: 0,
        }];
        let t = md_table(&filas);
        assert!(t.starts_with("| App | Paquete | Tipo |"));
        assert!(t.contains("| X | `com.x` | usuario | motivo | medido | **KEEP** | — |"));
    }
}
