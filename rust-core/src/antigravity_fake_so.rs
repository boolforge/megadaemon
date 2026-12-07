// ! The instrumented **.so** of Antigravity: a **fake file** that the
// ! daemon generates and puts in place of the original, keeping **with the
// ! original**.
//!
// ! THE PROBLEM (measured on 2026-11-22)
//! ----------------------------------
//! El language server (`liblanguage_server.so`, 181.358.800 B) es el que
// ! talk to the model supplier: he carries within him, as a constant, the
//! URL `https://daily-cloudcode-pa.googleapis.com`.  Para que el tráfico
// ! pass through the MegaDaemon you have to **replace that constant** with a
// ! Local URL of **the SAME length** (so the ELF layout does not change).
//!
// ! WHAT THIS MODULE DOES (and why a "fake file")
//! -------------------------------------------------------
//! El parche "en el sitio" (`antigravity_endpoint::aplicar_endpoint`)
// ! leave the backup **within the app directory**
//! (`runtime/bin/liblanguage_server.so.bak-megadaemon`): la app lo ve, lo
// ! can touch and no one owns the pristine original.
//!
//! Aquí el daemon:
//!
//! 1. **posee el original**: copia el `.so` prístino a su **propio**
//!    directorio (`<state>/agy/lib/liblanguage_server.so.original`) y
// !    write down your sha256.  From there, the original **has the
// !    daemon** (outside the scope of the app).
// ! 2. **make the fake**: the bytes of the **original** with the URL
// !    replaced (same length ⇒ same layout) ⇒
//!    `liblanguage_server.so.fake`.  El falso es un artefacto aparte:
// !    can be inspected, pushed and compared.
// ! 3. **installs the fake ON THE SITE**: it is **written over** the file
// !    of the app **without deleting it first** ⇒ the **inode**, the
// !    SELinux tag, owner and permissions (if deleted and
// !    recreated, the SELinux context would be lost and the app would not be able to
// !    load it).
// ! 4. **restore** when prompted, checking the sha256 of the
// !    original.
//!
// ! DIFFERENCE WITH "ON SITE"
//! -------------------------------
//! | | en el sitio (`aplicar_endpoint`) | **falso** (este módulo) |
//! |---|---|---|
// ! | Pristine copy | inside the app dir | **in the daemon dir** |
// ! | Who owns it | the app | **the daemon** |
//! | Artefacto "falso" separado | no | **sí** (`*.so.fake`) |
//! | Restaurar | copia el `.bak` | copia el **original** y verifica el sha256 |
//!
// ! **NOT VERIFIED on device** (S21 Ultra is down from the
// ! 2026-11-23): The patch itself was already measured by
//! `antigravity_endpoint`; lo nuevo (la propiedad del original, el falso
// ! as artifact and installation on site) could not be tested in
//! el móvil.  Los comandos exactos están en `docs/MITM-SQLITE-Y-PROXY.md`.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// El `.so` del language server, tal como lo carga la app.
pub fn ruta_ls() -> PathBuf {
    crate::antigravity_endpoint::ruta_ls()
}

// / Daemon directory where the original and the fake live.
pub fn dir_daemon() -> PathBuf {
    PathBuf::from(crate::cockpit_server::state_dir()).join("agy/lib")
}

// / The **pristine original**, held by the daemon.
pub fn ruta_original() -> PathBuf {
    dir_daemon().join("liblanguage_server.so.original")
}

// / The **fake** (with the URL replaced): separate and inspectable artifact.
pub fn ruta_falsa() -> PathBuf {
    dir_daemon().join("liblanguage_server.so.fake")
}

// /State of "false" (JSON, 0600).
pub fn ruta_estado() -> PathBuf {
    dir_daemon().join("estado.json")
}

fn sha256_hex(datos: &[u8]) -> String {
    crate::self_update::sha256_hex(datos)
}

// / Build the **fake**: the bytes of the original with the Cloud Code URL
// / replaced by that of the gateway.
///
// / The substitution is **of the SAME length** ⇒ the ELF retains its
// / layout (does not change the size or offsets).
///
/// Devuelve `(bytes, numero_de_cambios)`.
pub fn construir_falso(datos: &[u8], url_destino: &str) -> Result<(Vec<u8>, usize), String> {
    let antes = crate::antigravity_endpoint::CLOUCODE_URL.as_bytes();
    let despues = url_destino.as_bytes();
    if antes.len() != despues.len() {
        return Err(format!(
            "url_destino_invalida: {} bytes ({} are needed)",
            despues.len(),
            antes.len()
        ));
    }
    let mut out = datos.to_vec();
    let mut pos = 0usize;
    let mut cambios = 0usize;
    while pos + antes.len() <= out.len() {
        if out[pos..pos + antes.len()] == *antes {
            out[pos..pos + antes.len()].copy_from_slice(despues);
            cambios += 1;
            pos += antes.len();
        } else {
            pos += 1;
        }
    }
    Ok((out, cambios))
}

// / Plan (does not write anything).
pub fn plan(puerto: u16) -> Value {
    let ruta = ruta_ls();
    let datos = match std::fs::read(&ruta) {
        Ok(d) => d,
        Err(e) => {
            return json!({
                "ok": false,
                "error": e.to_string(),
                "ruta": ruta.to_string_lossy(),
                "nota": "if the LS is somewhere else, it can be moved to runtime/bin/liblanguage_server.so",
            })
        }
    };
    let url = crate::antigravity_endpoint::url_destino(puerto);
    let (_, cambios) = match construir_falso(&datos, &url) {
        Ok(v) => v,
        Err(e) => return json!({ "ok": false, "error": e }),
    };
    json!({
        "ok": true,
        "ruta_app": ruta.to_string_lossy(),
        "bytes": datos.len(),
        "sha256_actual": sha256_hex(&datos),
        "original_del_daemon": ruta_original().to_string_lossy(),
        "falso": ruta_falsa().to_string_lossy(),
        "cambios": cambios,
        "de": crate::antigravity_endpoint::CLOUCODE_URL,
        "a": url,
        "conserva_longitud": url.len() == crate::antigravity_endpoint::CLOUCODE_URL.len(),
        "nota": "MegaDaemon keeps the ORIGINAL (outside the app dir) and puts the FAKE in its place (same inode: it keeps the SELinux label, the owner and the permissions)",
    })
}

// / Activate the fake: the daemon has the original and the app loads the fake.
///
// / Steps:
// / 1. The daemon **copies the original** to its directory (if it did not have one).
// / 2. Make the **fake** from the original (not from the current file,
// / which might already be patched).
// / 3. **Writes it on top** of the app file (same inode).
// / 4. Update the sha256 of the runtime manifest.
pub fn activar(puerto: u16, confirmar: bool) -> Result<Value, String> {
    if !confirmar {
        return Err("confirm_required".to_string());
    }
    let ruta = ruta_ls();
    let datos = std::fs::read(&ruta).map_err(|e| format!("read {}: {e}", ruta.display()))?;

    std::fs::create_dir_all(dir_daemon())
        .map_err(|e| format!("create {}: {e}", dir_daemon().display()))?;

    // 1) The daemon owns the original.
    let original = ruta_original();
    let (sha_original, original_nuevo) = if original.exists() {
        let d =
            std::fs::read(&original).map_err(|e| format!("read {}: {e}", original.display()))?;
        (sha256_hex(&d), false)
    } else {
        std::fs::write(&original, &datos)
            .map_err(|e| format!("write {}: {e}", original.display()))?;
        (sha256_hex(&datos), true)
    };

    // 2) The false, ALWAYS from the original (source of truth).
    let bytes_original =
        std::fs::read(&original).map_err(|e| format!("read {}: {e}", original.display()))?;
    let url = crate::antigravity_endpoint::url_destino(puerto);
    if url.len() != crate::antigravity_endpoint::CLOUCODE_URL.len() {
        return Err(format!(
            "url_destino_invalida: {} bytes ({} are needed)",
            url.len(),
            crate::antigravity_endpoint::CLOUCODE_URL.len()
        ));
    }
    let (falso, cambios) = construir_falso(&bytes_original, &url)?;
    if cambios == 0 {
        return Err(
            "sin_cambios: the original URL does not appear in the original (already patched before?)"
                .to_string(),
        );
    }
    let sha_falsa = sha256_hex(&falso);
    std::fs::write(&ruta_falsa(), &falso)
        .map_err(|e| format!("write {}: {e}", ruta_falsa().display()))?;

    // 3) Installation ON SITE (same inode: tag is preserved
    // SELinux, owner and permissions; delete+recreate would lose them).
    //
    // MEASURED (2026-11-23): `std::fs::write` conserva el dueño ✔, pero el
    // BACKUP (if it did not exist) is created by root ⇒ within the app runtime
    // The app cannot delete it when unpacking and IT DOES NOT START.  It is returned
    // al dueño de la app.
    std::fs::write(&ruta, &falso).map_err(|e| format!("install {}: {e}", ruta.display()))?;
    crate::antigravity_clone::devolver_al_dueno_de_la_app(&ruta);

    // 4) The runtime manifest carries the sha256 of the file.
    let manifiesto = crate::antigravity_endpoint::actualizar_manifesto_publico(&sha_falsa);

    let estado = json!({
        "accion": "activar",
        "ts": ahora(),
        "puerto": puerto,
        "url_destino": url,
        "ruta_app": ruta.to_string_lossy(),
        "original_del_daemon": original.to_string_lossy(),
        "falso": ruta_falsa().to_string_lossy(),
        "sha256_original": sha_original,
        "sha256_falso": sha_falsa,
        "original_nuevo": original_nuevo,
        "cambios": cambios,
        "manifiesto_actualizado": manifiesto,
        // Metadata of the installed file: allows checking in a cycle
        // automatic if the app has restored the original WITHOUT rereading the
        // 181 MB (measured: hashing the .so 3 times takes several seconds and
        // The phone comes with 4 GB of RAM).
        "app_bytes": std::fs::metadata(&ruta).map(|m| m.len()).unwrap_or(0),
        "app_mtime": mtime(&ruta),
    });
    escribir_estado(&estado)?;

    Ok(json!({
        "ok": true,
        "accion": "activar",
        "original_del_daemon": original.to_string_lossy(),
        "falso": ruta_falsa().to_string_lossy(),
        "sha256_original": sha_original,
        "sha256_falso": sha_falsa,
        "cambios": cambios,
        "manifiesto_actualizado": manifiesto,
        "efecto": "the app loads the FAKE (its traffic goes to the local gateway); the ORIGINAL is held by MegaDaemon, out of the app's reach.",
    }))
}

// / Restore the original (byte by byte, verified by sha256).
pub fn desactivar(confirmar: bool) -> Result<Value, String> {
    if !confirmar {
        return Err("confirm_required".to_string());
    }
    let original = ruta_original();
    if !original.exists() {
        return Err("I do not have the original: it cannot be restored".to_string());
    }
    let bytes =
        std::fs::read(&original).map_err(|e| format!("read {}: {e}", original.display()))?;
    let sha = sha256_hex(&bytes);
    let ruta = ruta_ls();
    std::fs::write(&ruta, &bytes).map_err(|e| format!("restore {}: {e}", ruta.display()))?;
    let manifiesto = crate::antigravity_endpoint::actualizar_manifesto_publico(&sha);
    let _ = std::fs::remove_file(ruta_falsa());
    let estado = json!({
        "accion": "desactivar",
        "ts": ahora(),
        "ruta_app": ruta.to_string_lossy(),
        "sha256_original": sha,
        "manifiesto_actualizado": manifiesto,
    });
    escribir_estado(&estado)?;
    Ok(json!({
        "ok": true,
        "accion": "desactivar",
        "sha256_restaurado": sha,
        "manifiesto_actualizado": manifiesto,
        "efecto": "the app loads the ORIGINAL again (the fake is not there any more).",
    }))
}

// / mtime of the file in Unix seconds (0 if it does not exist).
pub fn mtime(ruta: &std::path::Path) -> u64 {
    std::fs::metadata(ruta)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// **Comprobación BARATA**: ¿sigue instalado nuestro `.so` falso?
///
// / Does not read the file: compares (size, mtime) with what was saved at the time
/// instalar.  Si la app restaura su `.so` original, el mtime cambia ⇒
// / we have to re-instrument.  If it didn't change, it's ours.
pub fn instalado_cheap() -> bool {
    let ruta = ruta_ls();
    if !ruta.exists() {
        return false;
    }
    let guardado = leer_estado().unwrap_or(Value::Null);
    let bytes = std::fs::metadata(&ruta).map(|m| m.len()).unwrap_or(0);
    let mt = mtime(&ruta);
    let gb = guardado
        .get("app_bytes")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let gm = guardado
        .get("app_mtime")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    if gb == 0 || gm == 0 {
        // No saved metadata: you can't know without hashing.
        return false;
    }
    // MEASURED (2026-11-23): the file can be intact and still be
    // OBSOLETE: If you change the destination URL (e.g. agent prefix with
    // its secret), the fake one installed has the old URL ⇒ you have to
    // re-patch the 181 MB.  The comparison is of a (cheap) chain.
    let url_actual =
        crate::antigravity_endpoint::url_destino(crate::antigravity_endpoint::PUERTO_GATEWAY);
    let url_guardada = guardado
        .get("url_destino")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if url_guardada != url_actual {
        return false;
    }
    bytes == gb && mt == gm
}

// / Status: what is installed, who has the original and its sha256.
///
/// MEASURED (2026-11-23): hashear las tres copias del `.so` (181 MB cada una)
// / costs several seconds and RAM syringe on a 4 GB mobile.  Now the sha256
/// del `.so` de la app **sólo** se calcula cuando los metadatos indican que
// / something has changed; In the normal case the file is not read.
pub fn estado() -> Value {
    let ruta = ruta_ls();
    let mut guardado = leer_estado().unwrap_or(Value::Null);
    let barato_ok = instalado_cheap();
    // In the normal case (metadata intact) the .so is NOT read.
    let (sha_app, instalado) = if barato_ok {
        (
            guardado
                .get("sha256_falso")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            true,
        )
    } else {
        let s = std::fs::read(&ruta)
            .ok()
            .map(|d| sha256_hex(&d))
            .unwrap_or_default();
        let sf = std::fs::read(ruta_falsa())
            .ok()
            .map(|d| sha256_hex(&d))
            .unwrap_or_default();
        let inst = !s.is_empty() && !sf.is_empty() && s == sf;
        (s, inst)
    };
    let sha_original = guardado
        .get("sha256_original")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let sha_falsa = guardado
        .get("sha256_falso")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let sha_original = if sha_original.is_empty() && !barato_ok {
        std::fs::read(ruta_original())
            .ok()
            .map(|d| sha256_hex(&d))
            .unwrap_or_default()
    } else {
        sha_original
    };
    let sha_falsa = if sha_falsa.is_empty() && !barato_ok {
        std::fs::read(ruta_falsa())
            .ok()
            .map(|d| sha256_hex(&d))
            .unwrap_or_default()
    } else {
        sha_falsa
    };
    // MEASURED (2026-11-23): Endpoint patch reinstalls the endpoint binary
    // app atomically (new file) ⇒ change its mtime ⇒ the
    // cheap check (bytes + mtime) failed and UI painted
    // ".so not applied" although the sha256 of the app binary was IDENTICAL
    // to that of the fake (measured: a25b406f… in both).  When the hash shows
    // that the fake one is installed, the saved metadata is refreshed
    // to make the cheap check valid again (self-repair
    // of the state, without touching the app binary).
    if instalado && !barato_ok {
        let bytes_actual = std::fs::metadata(&ruta).map(|m| m.len()).unwrap_or(0);
        let mt_actual = mtime(&ruta);
        if let Some(obj) = guardado.as_object_mut() {
            if obj.get("app_bytes").and_then(|v| v.as_u64()) != Some(bytes_actual)
                || obj.get("app_mtime").and_then(|v| v.as_u64()) != Some(mt_actual)
            {
                obj.insert("app_bytes".to_string(), json!(bytes_actual));
                obj.insert("app_mtime".to_string(), json!(mt_actual));
                let _ = escribir_estado(&guardado);
            }
        }
    }
    json!({
        "ok": true,
        "ruta_app": ruta.to_string_lossy(),
        "app_existe": ruta.exists(),
        "sha256_app": sha_app,
        "original_del_daemon": {
            "ruta": ruta_original().to_string_lossy(),
            "existe": ruta_original().exists(),
            "sha256": sha_original,
        },
        "falso": {
            "ruta": ruta_falsa().to_string_lossy(),
            "existe": ruta_falsa().exists(),
            "sha256": sha_falsa,
        },
        "falso_instalado": instalado,
        "estado_guardado": guardado,
        "comprobacion_barata": barato_ok,
        "nota": "MegaDaemon owns the ORIGINAL (outside the app dir) and the FAKE is what the app loads.",
    })
}

// / Save state (0600).
fn escribir_estado(v: &Value) -> Result<(), String> {
    let p = ruta_estado();
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    }
    let txt = serde_json::to_string_pretty(v).map_err(|e| format!("serialize: {e}"))?;
    std::fs::write(&p, txt).map_err(|e| format!("escribir {}: {e}", p.display()))?;
    set_0600(&p)?;
    Ok(())
}

// / Read the status.
pub fn leer_estado() -> Option<Value> {
    let txt = std::fs::read_to_string(ruta_estado()).ok()?;
    serde_json::from_str(&txt).ok()
}

fn set_0600(p: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o600))
        .map_err(|e| format!("chmod 0600 {}: {e}", p.display()))
}

fn ahora() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Tool MCP: `antigravity_fake_so`.
pub fn tool_definitions() -> Value {
    json!([
        {
            "name": "antigravity_fake_so",
            "description": "INSTRUMENTS the Antigravity language server binary (liblanguage_server.so) with a FAKE FILE: MegaDaemon keeps the ORIGINAL (outside the app dir, in its own state dir) and puts a fake in its place with the provider URL replaced by the local gateway one (same length => same ELF layout). It is written IN PLACE (same inode) so that the SELinux label, the owner and the permissions are not lost. Actions: plan (writes nothing), activar (requires confirm), desactivar (requires confirm; restores the original and verifies its sha256), estado.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["estado", "plan", "activar", "desactivar"], "default": "estado" },
                    "puerto": { "type": "integer", "description": "Port of the local gateway (default 9090)." },
                    "confirm": { "type": "boolean", "description": "Required to activate/deactivate: they write into the app binary." }
                }
            }
        }
    ])
}

/// CLI + MCP.
pub fn dispatch(name: &str, args: &Value) -> Option<Value> {
    if name != "antigravity_fake_so" {
        return None;
    }
    let s = |k: &str| {
        args.get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let accion = {
        let a = s("action");
        if a.trim().is_empty() {
            "estado".to_string()
        } else {
            a
        }
    };
    let confirm = args
        .get("confirm")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let puerto: u16 = args
        .get("puerto")
        .and_then(|v| v.as_u64())
        .unwrap_or(crate::antigravity_endpoint::PUERTO_GATEWAY as u64) as u16;
    let v = match accion.as_str() {
        "estado" => estado(),
        "plan" => plan(puerto),
        "activar" => match activar(puerto, confirm) {
            Ok(v) => v,
            Err(e) => json!({ "ok": false, "error": e }),
        },
        "desactivar" => match desactivar(confirm) {
            Ok(v) => v,
            Err(e) => json!({ "ok": false, "error": e }),
        },
        _ => json!({
            "ok": false,
            "error": "accion_desconocida",
            "acciones": ["estado", "plan", "activar", "desactivar"],
        }),
    };
    Some(json!({ "tool": "antigravity_fake_so", "accion": accion, "resultado": v }))
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn el_falso_sustituye_la_url_y_conserva_la_longitud() {
        let original = crate::antigravity_endpoint::CLOUCODE_URL.as_bytes();
        let datos = [b"AAA".as_slice(), original, b"BBB"].concat();
        let url = crate::antigravity_endpoint::url_destino(9090);
        let (falso, cambios) = construir_falso(&datos, &url).expect("falso");
        assert_eq!(cambios, 1);
        assert_eq!(falso.len(), datos.len(), "the length cannot change");
        assert!(!falso.windows(original.len()).any(|w| w == original));
        assert!(falso.windows(url.len()).any(|w| w == url.as_bytes()));
    }

    # [test]
    fn una_url_de_otra_longitud_se_rechaza() {
        let datos = crate::antigravity_endpoint::CLOUCODE_URL
            .as_bytes()
            .to_vec();
        let r = construir_falso(&datos, "http://corto");
        assert!(
            r.is_err(),
            "a shorter URL does not do: it changes the layout"
        );
        let e = r.err().unwrap_or_default();
        assert!(e.contains("url_destino_invalida"));
    }

    # [test]
    fn sin_la_url_no_hay_cambios() {
        let datos = b"nothing to see here".to_vec();
        let url = crate::antigravity_endpoint::url_destino(9090);
        let (falso, cambios) = construir_falso(&datos, &url).expect("falso");
        assert_eq!(cambios, 0);
        assert_eq!(falso, datos);
    }

    # [test]
    fn el_plan_no_escribe_nada() {
        // Without the cell phone there is no .so: the plan says so, but it does NOT fail.
        let v = plan(9090);
        assert!(v.get("ok").is_some());
    }
}
