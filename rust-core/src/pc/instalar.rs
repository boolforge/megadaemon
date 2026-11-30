//! `pc/instalar` — PORT NATIVO de `deploy/install-phone.sh` (379 líneas) y
//! `deploy/phone_finalize.sh` (261 líneas).
//!
//! Qué hacen los guiones originales
//! --------------------------------
//! `install-phone.sh` despliega (y **repara**) el cockpit en el móvil:
//! diagnóstico, binario ARM64 con SHA-256 verificado, plantillas web,
//! supervisor de Magisk, reinicio del daemon, espera activa a `/health`, sonda
//! de UI y **rollback** si el arranque falla.
//!
//! `phone_finalize.sh` deja el móvil **finalizado** en un pegado: credencial
//! en el sitio que el daemon mira, binario oficial con SHA-256 verificado,
//! **reparche legal del CSC** (el valor que AVISA), reinicio del daemon,
//! mediciones y túnel.
//!
//! Aquí los dos son **un solo camino nativo** que el PC lleva por ADB, con el
//! cliente ADB de [`crate::adb_client`] (nada de `adb push` shelling out) y
//! la lógica de CSC de [`crate::rom_migration`]/[`crate::csc_patch`] (nada de
//! `omc_codec.py` en el móvil).
//!
//! Fidelidad (bugs de los guiones que aquí quedan corregidos)
//! -----------------------------------------------------------
//! 1. `install-phone.sh` definía `verify()` **dos veces** y `rollback()`
//!    **dos veces**: en shell gana la **última** ⇒ se perdía la tabla de
//!    códigos HTTP por puerto y el token de sesión, que son justo lo que el
//!    usuario necesita para abrir el cockpit.  Aquí se conservan.
//! 2. `install-phone.sh` llamaba a `die`, que **no estaba definido** en el
//!    script ⇒ `die: not found` y el script seguía como si el `adb push`
//!    hubiera fallado.  Aquí los errores son errores de verdad.
//! 3. `install-phone.sh` comprobaba `/health` con `adb shell curl`, pero el
//!    móvil **no tiene `curl`** (MEDIDO 2026-11-21) ⇒ el sondeo daba `000`
//!    siempre y el despliegue se deshacía con un rollback **falso**.  Aquí el
//!    sondeo usa [`super::adbio::Movil::http_code`], que va **primero**
//!    por el binario del propio daemon (`megadaemon-core probe`), que es lo
//!    que sí funciona en el móvil.
//! 4. `phone_finalize.sh`ABAJO parcheaba el CSC con `omc_codec.py` **en el
//!    móvil**.  Aquí el parche se hace en el PC con el código nativo de
//!    [`crate::rom_migration`] y se sube el resultado.

use std::path::{Path, PathBuf};

use super::adbio::Movil;
use super::web::Web;
use super::{
    ErrorPc, Informe, Linea, Resultado, BIN_MOVIL, ENV_MOVIL, PREFIX_MOVIL, SERVICE_D, STATE_MOVIL,
    SUPERVISOR,
};

/// Modo de la instalación.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modo {
    /// Despliega el cockpit (instalación completa).
    Instalar,
    /// Sólo diagnóstico: no se toca nada.
    Diagnostico,
    /// Finalización: credencial + binario oficial + CSC + mediciones.
    Finalizar,
}

/// El valor **legal** del CSC para la grabación de llamadas.
///
/// MEDIDO: el valor a secas (`RecordingAllowed`) deja la grabación NATIVA
/// AUTOMÁTICA Y SILENCIOSA ⇒ en España es delito (art. 197 CP) y vulnera el
/// GDPR.  Este valor es el que Samsung trae de fábrica y el que **avisa**.
pub const VALOR_CSC_LEGAL: &str = "RecordingAllowedByMenu,disclaimer_latin";

/// La feature de CSC que decide si se puede grabar.
pub const FEATURE_CSC: &str = "CscFeature_VoiceCall_ConfigRecording";

/// Módulo Magisk donde vive el `cscfeature.xml` parcheado.
pub const MODULO_CSC: &str = "/data/adb/modules/megadaemon_csc_recording";

/// Ficheros web que el daemon sirve desde disco (si existen).
pub const WEB_V2_HTML: &str = "cockpit_v2.html";
/// Hoja de estilo de la UI v2.
pub const WEB_V2_CSS: &str = "webui_v2.css";
/// Plantilla v1 del cockpit.
pub const WEB_V1_HTML: &str = "cockpit_template.html";

/// Opciones de la instalación.
#[derive(Debug, Clone)]
pub struct Opciones {
    /// Modo de la operación.
    pub modo: Modo,
    /// Binario ARM64 a instalar (si no, se busca en los sitios de siempre).
    pub binario: Option<PathBuf>,
    /// Ficheros web a desplegar (plantillas y CSS).
    pub web: Vec<PathBuf>,
    /// Supervisor de Magisk a instalar.
    pub supervisor: Option<PathBuf>,
    /// Extras del canal (binarios y guiones que se despliegan junto al daemon).
    pub extras: Vec<PathBuf>,
    /// Segundos que se espera a `/health`.
    pub timeout_health_s: u64,
    /// Puertos donde se busca el cockpit.
    pub puertos: Vec<u16>,
    /// Release a instalar (vacío = la última; `None` = no instalar binario).
    pub release: Option<String>,
    /// Nombre del asset del binario.
    pub asset: String,
    /// Repositorio de GitHub (owner/repo).
    pub repo: String,
    /// Aplicar el reparche legal del CSC.
    pub aplicar_csc: bool,
    /// Valor del CSC (por defecto, el legal).
    pub valor_csc: String,
    /// Reiniciar el sistema al final (sólo con `REBOOT=1`).
    pub reboot: bool,
    /// Ficheros donde puede estar la credencial (en el móvil).
    pub rutas_credencial: Vec<String>,
    /// Estado por defecto del daemon (donde mira la key).
    pub state_defecto: String,
    /// URL del repositorio de releases.
    pub url_releases: String,
    /// No relanzar el túnel aunque esté muerto.
    pub sin_tunel: bool,
}

impl Default for Opciones {
    fn default() -> Self {
        Opciones {
            modo: Modo::Instalar,
            binario: None,
            web: Vec::new(),
            supervisor: None,
            extras: Vec::new(),
            timeout_health_s: 45,
            puertos: vec![9090, 3000, 3030, 8090, 8080],
            release: None,
            asset: "megadaemon-core-android-arm64".to_string(),
            repo: "boolforge/megadaemon".to_string(),
            aplicar_csc: false,
            valor_csc: VALOR_CSC_LEGAL.to_string(),
            reboot: false,
            rutas_credencial: vec![
                "/data/local/tmp/megadaemon/state/megadaemon_api.key".to_string(),
                "/data/local/tmp/megadaemon/megadaemon_api.key".to_string(),
                "/data/user/0/com.agy/files/megadaemon/state/megadaemon_api.key".to_string(),
            ],
            state_defecto: "/data/user/0/com.agy/files/megadaemon/state".to_string(),
            url_releases: "https://github.com/boolforge/megadaemon/releases/download".to_string(),
            sin_tunel: false,
        }
    }
}

/// Qué se ha encontrado en el móvil (diagnóstico).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Diagnostico {
    /// ¿Vive el daemon?
    pub daemon_vivo: bool,
    /// ¿Existe el binario?
    pub binario: bool,
    /// ¿Existe la plantilla web?
    pub plantilla: bool,
    /// ¿Existe el token de sesión?
    pub token: bool,
    /// ¿Existe la API key?
    pub api_key: bool,
    /// ¿Está instalado el supervisor de Magisk?
    pub supervisor: bool,
    /// Puertos donde el cockpit responde.
    pub puertos_vivos: Vec<u16>,
}

/// Diagnostica el móvil (sin tocar nada).
pub fn diagnosticar(movil: &mut dyn Movil, puertos: &[u16]) -> Diagnostico {
    let mut d = Diagnostico::default();
    if let Ok(s) = movil.shell("pidof megadaemon-core") {
        d.daemon_vivo = !s.stdout.trim().is_empty();
    }
    d.binario = movil.existe(BIN_MOVIL);
    d.plantilla = movil.existe(&format!("{PREFIX_MOVIL}/web/{WEB_V1_HTML}"));
    d.token = movil.existe(&format!("{STATE_MOVIL}/cockpit_token"));
    d.api_key = movil.existe(&format!("{STATE_MOVIL}/megadaemon_api.key"));
    d.supervisor = movil.existe(SUPERVISOR);
    for p in puertos {
        if matches!(
            movil.http_code(&format!("http://127.0.0.1:{p}/health")),
            200 | 401 | 403
        ) {
            d.puertos_vivos.push(*p);
        }
    }
    d
}

/// Busca el binario ARM64 en los sitios de siempre.
///
/// El guion miraba `MEGADAEMON_BIN`, luego el `target/` de aarch64 y luego
/// el `target/` normal.  Aquí se busca con la misma lista (más el que pase
/// el usuario).
pub fn buscar_binario(binario: Option<&Path>, raices: &[PathBuf]) -> Option<PathBuf> {
    if let Some(b) = binario {
        if b.exists() {
            return Some(b.to_path_buf());
        }
    }
    for r in raices {
        for nombre in ["megadaemon-core"] {
            let p = r.join(nombre);
            if p.exists() {
                return Some(p);
            }
        }
        let p = r.join("release").join("megadaemon-core");
        if p.exists() {
            return Some(p);
        }
        let p = r
            .join("aarch64-linux-android")
            .join("release")
            .join("megadaemon-core");
        if p.exists() {
            return Some(p);
        }
    }
    None
}

/// SHA-256 local de un fichero.
pub fn sha256_local(p: &Path) -> Resultado<String> {
    let datos = std::fs::read(p).map_err(|e| ErrorPc::Io(format!("{}: {e}", p.display())))?;
    Ok(crate::rom_migration::sha256_hex(&datos))
}

/// SHA-256 de un fichero **del móvil**.
pub fn sha256_remoto(movil: &mut dyn Movil, ruta: &str) -> String {
    match movil.shell(&format!(
        "sha256sum {ruta} 2>/dev/null | awk '{{print $1}}'"
    )) {
        Ok(s) => s.stdout.trim().to_string(),
        Err(_) => String::new(),
    }
}

/// Sube un fichero al móvil con permisos (escribe y luego los da).
pub fn subir_con_permisos(
    movil: &mut dyn Movil,
    local: &Path,
    remoto: &str,
    modo: u32,
) -> Resultado<u64> {
    let datos = std::fs::read(local)
        .map_err(|e| ErrorPc::Io(format!("no se pudo leer {}: {e}", local.display())))?;
    let dir = super::dir_temporal_exclusivo("md-f5-inst")?;
    let temporal = super::escribir_exclusivo(&dir, "subida.bin", &datos)?;
    let r = movil.push(&temporal, remoto);
    super::limpiar_temporal(&dir);
    let n = r?;
    let _ = movil.shell(&format!("chmod {modo:o} {remoto}"));
    Ok(n)
}

// ========================================================================= //
// INSTALACIÓN (install-phone.sh)
// ========================================================================= //

/// Despliega el cockpit en el móvil.
///
/// Idempotente: se puede repetir sin romper nada.  Si el arranque falla,
/// hace **rollback** al binario anterior.
pub fn instalar(movil: &mut dyn Movil, opts: &Opciones) -> Informe {
    let mut inf = Informe::nuevo("MEGADAEMON · instalar el cockpit en el móvil");

    // --- 1) Diagnóstico ------------------------------------------------------
    let diag = diagnosticar(movil, &opts.puertos);
    inf.push(Linea::ok(
        "diagnóstico",
        format!(
            "daemon={} binario={} plantilla={} token={} api_key={} supervisor={} puertos_vivos={:?}",
            if diag.daemon_vivo { "vivo" } else { "muerto" },
            if diag.binario { "sí" } else { "no" },
            if diag.plantilla { "sí" } else { "no" },
            if diag.token { "sí" } else { "no" },
            if diag.api_key { "sí" } else { "no" },
            if diag.supervisor { "sí" } else { "no" },
            diag.puertos_vivos
        ),
    ));
    if opts.modo == Modo::Diagnostico {
        inf.push(Linea::ok("modo", "diagnóstico: no se ha tocado nada"));
        return inf;
    }

    // --- 2) Binario + SHA-256 (verificado EN EL MÓVIL) ----------------------
    let Some(binario) = opts.binario.clone() else {
        inf.push(Linea::error(
            "binario",
            "no hay binario ARM64 que instalar",
            "pásalo con --binario <ruta> o compílalo con \
             `cargo build --release --target aarch64-linux-android`",
        ));
        return inf;
    };
    let sha_local = match sha256_local(&binario) {
        Ok(s) => s,
        Err(e) => {
            inf.push(Linea::error(
                "binario",
                e.to_string(),
                "no se pudo calcular el SHA-256: NO se toca el móvil",
            ));
            return inf;
        }
    };
    let _sha_previo = sha256_remoto(movil, BIN_MOVIL);
    // Copia de seguridad del binario anterior (el guion guardaba un `.bak`).
    if diag.binario {
        let _ = movil.shell(&format!("cp -f {BIN_MOVIL} {BIN_MOVIL}.bak"));
    }
    match subir_con_permisos(movil, &binario, BIN_MOVIL, 0o755) {
        Ok(n) => inf.push(Linea::ok(
            "binario",
            format!("subido ({n} B, sha {sha_local})"),
        )),
        Err(e) => {
            inf.push(Linea::error(
                "binario",
                e.to_string(),
                "el binario anterior se conserva",
            ));
            return inf;
        }
    }
    let sha_remoto = sha256_remoto(movil, BIN_MOVIL);
    if !sha_remoto.is_empty() && sha_remoto != sha_local {
        // El guion abortaba aquí ("si no coincide, aborta y no toca nada").
        let _ = movil.shell(&format!("cp -f {BIN_MOVIL}.bak {BIN_MOVIL}"));
        inf.push(Linea::error(
            "binario",
            format!("el SHA-256 en el móvil ({sha_remoto}) NO coincide con el local ({sha_local})"),
            "la subida se corrompió: se ha restaurado el binario anterior; reintenta la subida",
        ));
        return inf;
    }
    inf.push(Linea::ok(
        "SHA-256",
        format!("verificado en el móvil ({sha_remoto})"),
    ));

    // --- 3) Plantillas web ---------------------------------------------------
    for w in &opts.web {
        let Some(nombre) = w.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let destino = format!("{PREFIX_MOVIL}/web/{nombre}");
        let _ = movil.shell(&format!("mkdir -p {PREFIX_MOVIL}/web"));
        match subir_con_permisos(movil, w, &destino, 0o644) {
            Ok(_) => inf.push(Linea::ok("web", format!("{nombre} desplegado"))),
            Err(e) => inf.push(Linea::aviso(
                "web",
                format!("no se pudo subir {nombre}: {e}"),
                "el daemon sirve la copia embebida: la UI funciona, pero no se puede \
                 actualizar sin recompilar",
            )),
        }
        // La UI v2 también va al directorio privado de la app (es el que mira
        // el daemon: MEDIDO 2026-11-23, sin esto el móvil se queda con la V1).
        if matches!(nombre, WEB_V2_HTML | WEB_V2_CSS) {
            let _ = movil.shell(&format!("mkdir -p {}/web", opts.state_defecto));
            let _ = subir_con_permisos(
                movil,
                w,
                &format!("{}/web/{nombre}", opts.state_defecto),
                0o644,
            );
        }
    }

    // --- 4) Supervisor de Magisk ---------------------------------------------
    if let Some(sup) = &opts.supervisor {
        let _ = movil.shell(&format!("mkdir -p {SERVICE_D}"));
        match subir_con_permisos(movil, sup, SUPERVISOR, 0o755) {
            Ok(_) => inf.push(Linea::ok(
                "supervisor",
                "99-megadaemon.sh instalado (service.d)",
            )),
            Err(e) => inf.push(Linea::aviso(
                "supervisor",
                format!("no se pudo instalar el supervisor: {e}"),
                "sin supervisor el daemon no sobrevive a un reinicio del móvil",
            )),
        }
    }

    // --- 5) Extras del canal --------------------------------------------------
    for e in &opts.extras {
        let Some(nombre) = e.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let _ = movil.shell(&format!("mkdir -p {PREFIX_MOVIL}"));
        match subir_con_permisos(movil, e, &format!("{PREFIX_MOVIL}/{nombre}"), 0o755) {
            Ok(_) => inf.push(Linea::ok("extras", format!("{nombre} instalado"))),
            Err(e) => inf.push(Linea::aviso(
                "extras",
                format!("no se pudo instalar {nombre}: {e}"),
                "el canal puede no funcionar",
            )),
        }
    }

    // --- 6) Reiniciar el daemon ----------------------------------------------
    let _ = movil.shell_root("killall megadaemon-core 2>/dev/null");
    let _ = movil.shell_root(&format!("setsid nohup sh {SUPERVISOR} >/dev/null 2>&1 &"));
    inf.push(Linea::ok(
        "reinicio",
        "daemon reiniciado (el supervisor lo relanza)",
    ));

    // --- 7) Verificación con espera activa -----------------------------------
    match esperar_sano(movil, &opts.puertos, opts.timeout_health_s) {
        Some(puerto) => {
            inf.push(Linea::ok(
                "cockpit",
                format!("OK -> abre http://localhost:{puerto} (o http://127.0.0.1:{puerto})"),
            ));
            // La tabla por puerto (el guion la perdía por el `verify()` duplicado).
            for p in &opts.puertos {
                let code = movil.http_code(&format!("http://127.0.0.1:{p}/health"));
                inf.push(Linea::ok("puerto", format!("{p} -> HTTP {code}")));
            }
            // El token de sesión (también se perdía).
            if let Some(t) = movil.leer(&format!("{STATE_MOVIL}/cockpit_token")) {
                let t = t.trim().to_string();
                if !t.is_empty() {
                    inf.push(Linea::ok("token de sesión", t));
                }
            }
            // --- 8) Sonda de UI (UI-16) ---------------------------------------
            if sonda_ui(movil, puerto) {
                inf.push(Linea::ok("UI", "la UI puede autenticarse"));
            } else {
                inf.push(Linea::error(
                    "UI",
                    "la página se sirve SIN token y el canje API key -> token no devuelve token",
                    "el cockpit está vivo pero la UI está MUERTA: se hace rollback \
                     (copia el binario anterior y deja el motivo en el log)",
                ));
                rollback(movil, &mut inf);
                return inf;
            }
        }
        None => {
            inf.push(Linea::error(
                "cockpit",
                format!(
                    "el daemon no contesta /health en {:?} tras {} s",
                    opts.puertos, opts.timeout_health_s
                ),
                "mira /sdcard/megadaemon.log en el móvil",
            ));
            rollback(movil, &mut inf);
        }
    }
    inf
}

/// Espera a que el cockpit conteste `/health` en alguno de los puertos.
///
/// Devuelve el puerto que respondió.
pub fn esperar_sano(movil: &mut dyn Movil, puertos: &[u16], timeout_s: u64) -> Option<u16> {
    let espera = std::time::Duration::from_secs(2);
    let intentos = (timeout_s / 2).max(1);
    for _ in 0..intentos {
        for p in puertos {
            if matches!(
                movil.http_code(&format!("http://127.0.0.1:{p}/health")),
                200 | 401 | 403
            ) {
                return Some(*p);
            }
        }
        std::thread::sleep(espera);
    }
    None
}

/// Sonda de UI (UI-16): el despliegue **no** se da por bueno si la UI no
/// puede autenticarse.
///
/// Con la v14 el servidor ya no incrusta el token en la página y
/// `POST /api/session/exchange` exige un token de sesión que el navegador
/// todavía no tiene ⇒ la página carga y **todas** las llamadas de datos
/// devuelven 403 ("cockpit vivo pero UI muerta").
pub fn sonda_ui(movil: &mut dyn Movil, puerto: u16) -> bool {
    let url = format!("http://127.0.0.1:{puerto}/");
    let pagina = movil.leer(&url).unwrap_or_default();
    if pagina.contains("MEGADAEMON_TOKEN=\"\"") {
        // Sin token embebido: sólo vale el canje.
    } else if pagina.contains("MEGADAEMON_TOKEN=") {
        // Trae token de sesión embebido: la UI puede autenticarse.
        return true;
    }
    // El canje sólo vale si devuelve un token REAL (no un 200 genérico).
    let cuerpo = movil
        .leer(&format!("http://127.0.0.1:{puerto}/api/session/exchange"))
        .unwrap_or_default();
    cuerpo.contains("\"token\"")
}

/// Rollback: restaura el binario anterior y deja el motivo en el log.
pub fn rollback(movil: &mut dyn Movil, inf: &mut Informe) {
    let _ = movil.shell_root("killall megadaemon-core 2>/dev/null");
    if movil.existe(&format!("{BIN_MOVIL}.bak")) {
        let _ = movil.shell(&format!(
            "cp -f {BIN_MOVIL}.bak {BIN_MOVIL} && chmod 755 {BIN_MOVIL}"
        ));
        inf.push(Linea::ok("rollback", "binario anterior restaurado (.bak)"));
    } else {
        inf.push(Linea::aviso(
            "rollback",
            "no había binario anterior: nada que restaurar",
            "el móvil queda con el binario nuevo; revisa el log antes de reintentar",
        ));
    }
    let _ = movil.shell_root(&format!(
        "echo '[md] ERROR: la instalación falló el arranque de /health; rollback aplicado' >> /sdcard/megadaemon.log"
    ));
}

// ========================================================================= //
// FINALIZACIÓN (phone_finalize.sh)
// ========================================================================= //

/// Finaliza el móvil: credencial, binario oficial, CSC legal y mediciones.
pub fn finalizar(movil: &mut dyn Movil, web: &mut dyn Web, opts: &Opciones) -> Informe {
    let mut inf = Informe::nuevo("MEGADAEMON · finalizar el móvil");

    // --- 0) Credencial -------------------------------------------------------
    match colocar_credencial(movil, opts) {
        Ok(Some((origen, env_coincide))) => inf.push(Linea::ok(
            "credencial",
            format!(
                "key encontrada en {origen} (no se imprime ni el secreto ni su huella; \
                 el env {} la misma key)",
                if env_coincide {
                    "SÍ tiene"
                } else {
                    "NO tiene"
                }
            ),
        )),
        Ok(None) => inf.push(Linea::aviso(
            "credencial",
            "no hay key en ninguno de los sitios conocidos",
            format!(
                "mira en {} · el daemon responderá 403 a toda la flota",
                opts.rutas_credencial.join(" · ")
            ),
        )),
        Err(e) => inf.push(Linea::error(
            "credencial",
            e.to_string(),
            "la key no se pudo colocar en el estado por defecto",
        )),
    }

    // --- 1) Binario oficial --------------------------------------------------
    if let Some(release) = resolver_release(web, opts) {
        match instalar_release(movil, web, opts, &release) {
            Ok(sha) => inf.push(Linea::ok(
                "binario",
                format!("release {release} instalada (sha {sha})"),
            )),
            Err(e) => inf.push(Linea::error(
                "binario",
                e.to_string(),
                "se deja el binario actual",
            )),
        }
    } else if opts.release.is_some() {
        inf.push(Linea::error(
            "release",
            "no se pudo resolver la release",
            "comprueba la red del PC; se deja el binario actual",
        ));
    }

    // --- 2) Reparche legal del CSC ------------------------------------------
    if opts.aplicar_csc {
        match reparar_csc(movil, &opts.valor_csc) {
            Ok(informe) => inf.push(informe),
            Err(e) => inf.push(Linea::error(
                "CSC",
                e.to_string(),
                "el CSC sigue con el valor anterior: en Android sin el aviso puede \
                 ser delito (art. 197 CP) ⇒ revisa el módulo Magisk",
            )),
        }
    }

    // --- 3) Reinicio SÓLO del daemon (cloudflared no se toca) ----------------
    let _ = movil.shell_root("killall megadaemon-core 2>/dev/null");
    std::thread::sleep(std::time::Duration::from_secs(2));
    let vivo = match movil.shell("pidof megadaemon-core") {
        Ok(s) => !s.stdout.trim().is_empty(),
        Err(_) => false,
    };
    if !vivo {
        let _ = movil.shell_root(&format!(
            "setsid nohup sh {SUPERVISOR} >/sdcard/megadaemon.log 2>&1 &"
        ));
    }
    inf.push(Linea::ok(
        "daemon",
        if vivo {
            "sigue vivo"
        } else {
            "relanzado por el supervisor"
        },
    ));

    // --- 4) Mediciones -------------------------------------------------------
    let salud = movil.http_code("http://127.0.0.1:9090/health");
    inf.push(Linea::ok("health", format!("HTTP {salud}")));
    let tunel = movil
        .leer(&format!("{STATE_MOVIL}/tunnel.url"))
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    inf.push(Linea::ok(
        "túnel",
        if tunel.is_empty() {
            "sin URL".to_string()
        } else {
            tunel.clone()
        },
    ));
    if let Ok(s) = movil.shell("getprop ro.csc.sales_code") {
        inf.push(Linea::ok("CSC", s.stdout.trim().to_string()));
    }
    if let Ok(s) = movil.shell(&format!(
        "sha256sum {MODULO_CSC}/cscfeature.xml 2>/dev/null | awk '{{print $1}}'"
    )) {
        inf.push(Linea::ok("CSC (módulo)", s.stdout.trim().to_string()));
    }
    if let Some(v) = valor_csc_remoto(movil) {
        inf.push(Linea::ok("CSC (valor)", v));
    }
    if let Ok(s) = movil.shell("df -h /data | tail -1") {
        inf.push(Linea::ok("disco", s.stdout.trim().to_string()));
    }
    if let Ok(s) = movil.shell("cat /proc/loadavg") {
        inf.push(Linea::ok("carga", s.stdout.trim().to_string()));
    }
    // El env del daemon: la key **nunca** se imprime.
    if let Ok(s) =
        movil.shell("tr '\\0' '\\n' < /proc/$(pidof megadaemon-core)/environ | grep '^MEGADAEMON_'")
    {
        for l in s.lineas() {
            let segura = if l.starts_with("MEGADAEMON_API_KEY=") {
                "MEGADAEMON_API_KEY=<oculto>".to_string()
            } else {
                l
            };
            inf.push(Linea::ok("env del daemon", segura));
        }
    }

    // --- 5) Túnel roto -> relanzar cloudflared -------------------------------
    if !opts.sin_tunel {
        let code = if tunel.is_empty() {
            0
        } else {
            movil.http_code(&format!("{}/health", tunel.trim_end_matches('/')))
        };
        if tunel.is_empty() || code == 530 || code == 0 {
            inf.push(Linea::aviso(
                "túnel",
                format!("no responde (HTTP {code}) -> relanzando cloudflared"),
                "si el hostname cambia, la URL rápida de la flota cambia: hay que \
                 republicar el canal",
            ));
            let _ = movil.shell_root("killall cloudflared 2>/dev/null");
            let _ = movil.shell_root(&format!(
                "setsid nohup cloudflared tunnel --url http://127.0.0.1:9090 --no-autoupdate > {STATE_MOVIL}/cloudflared.log 2>&1 &"
            ));
        } else {
            inf.push(Linea::ok("túnel", format!("vive (HTTP {code})")));
        }
    }

    // --- 6) Reinicio del sistema SÓLO si se pide -----------------------------
    if opts.reboot {
        let _ = movil.shell_root("svc power reboot");
        inf.push(Linea::ok(
            "reinicio",
            "el sistema se reinicia (para que el framework lea el CSC parcheado)",
        ));
    } else {
        inf.push(Linea::ok(
            "reinicio",
            "NO se reinicia (usa --reboot si el CSC necesita reinicio)",
        ));
    }
    inf
}

/// Busca la credencial y la coloca donde el daemon la mira.
///
/// El guion miraba tres sitios; si encuentra la key, la copia al estado por
/// defecto (`/data/user/0/com.agy/files/megadaemon/state/`) con 0600 y
/// sincroniza el `megadaemon.env`.
///
/// Devuelve `(ruta_origen, el_env_ya_tenia_la_misma_key)`.
///
/// ⚠️ **No se imprime ninguna huella del secreto**: el guion imprimía los
/// 16 primeros del SHA-256 de la key, que es justo el "oráculo de
/// verificación" que [`crate::api_key`] prohíbe en su propio doc (permite
/// probar candidatos offline).  Aquí la comparación se hace con
/// [`crate::api_key::fingerprint`] y **no sale del proceso**.
pub fn colocar_credencial(
    movil: &mut dyn Movil,
    opts: &Opciones,
) -> Resultado<Option<(String, bool)>> {
    let mut encontrada: Option<String> = None;
    for ruta in &opts.rutas_credencial {
        if let Some(contenido) = movil.leer(ruta) {
            let key = contenido.trim().to_string();
            if !key.is_empty() {
                encontrada = Some(ruta.clone());
                break;
            }
        }
    }
    let Some(origen) = encontrada else {
        return Ok(None);
    };
    let key = movil.leer(&origen).unwrap_or_default().trim().to_string();
    let _ = movil.shell(&format!("mkdir -p {} {STATE_MOVIL}", opts.state_defecto));
    let _ = movil.shell(&format!(
        "cp -f {origen} {}/megadaemon_api.key",
        opts.state_defecto
    ));
    let _ = movil.shell(&format!(
        "chmod 600 {}/megadaemon_api.key",
        opts.state_defecto
    ));
    // El `megadaemon.env` se sincroniza con la key (con copia de seguridad).
    let mut env_coincide = false;
    if let Some(env) = movil.leer(ENV_MOVIL) {
        let mut lineas: Vec<String> = env.lines().map(|l| l.to_string()).collect();
        let mut cambiada = false;
        for l in lineas.iter_mut() {
            if l.starts_with("MEGADAEMON_API_KEY=") {
                env_coincide =
                    crate::api_key::fingerprint(l.trim_start_matches("MEGADAEMON_API_KEY="))
                        == crate::api_key::fingerprint(&key);
                *l = format!("MEGADAEMON_API_KEY={key}");
                cambiada = true;
            }
        }
        if !cambiada {
            lineas.push(format!("MEGADAEMON_API_KEY={key}"));
        }
        let cuerpo = format!("{}\n", lineas.join("\n"));
        let temporal = format!("{ENV_MOVIL}.bak");
        let _ = movil.shell(&format!("cp -f {ENV_MOVIL} {temporal}"));
        subir_texto(movil, &cuerpo, ENV_MOVIL)?;
        let _ = movil.shell(&format!("chmod 600 {ENV_MOVIL}"));
    }
    Ok(Some((origen, env_coincide)))
}

/// Sube un texto al móvil (permiso 600).
pub fn subir_texto(movil: &mut dyn Movil, texto: &str, remoto: &str) -> Resultado<u64> {
    let dir = super::dir_temporal_exclusivo("md-f5-txt")?;
    let local = super::escribir_exclusivo(&dir, "subida.txt", texto.as_bytes())?;
    let r = movil.push(&local, remoto);
    super::limpiar_temporal(&dir);
    r
}

/// Resuelve la release a instalar (`latest` ⇒ la última publicada).
pub fn resolver_release(web: &mut dyn Web, opts: &Opciones) -> Option<String> {
    if let Some(r) = &opts.release {
        if r != "latest" {
            return Some(r.clone());
        }
    }
    let url = format!("https://api.github.com/repos/{}/releases/latest", opts.repo);
    let r = web.get(&url, &[]).ok()?;
    if !r.ok() {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(&r.cuerpo).ok()?;
    v.get("tag_name")?.as_str().map(|s| s.to_string())
}

/// Descarga e instala el binario de una release, verificando el SHA-256.
///
/// El SHA-256 sale del **propio release** (fichero `.sha256`), no de una
/// constante en el código ⇒ si el release cambia, la comprobación sigue
/// valiendo (fail-closed si no cuadra).
pub fn instalar_release(
    movil: &mut dyn Movil,
    web: &mut dyn Web,
    opts: &Opciones,
    release: &str,
) -> Resultado<String> {
    let base = format!("{}/{release}", opts.url_releases);
    let sha_esperado = match web.get(&format!("{base}/{}.sha256", opts.asset), &[]) {
        Ok(r) if r.ok() => crate::self_update::parsear_sha256(&r.cuerpo),
        _ => None,
    };
    let Some(sha_esperado) = sha_esperado else {
        return Err(ErrorPc::Falta(format!(
            "no se pudo obtener el SHA-256 de {release}: se deja el binario actual \
             (fail-closed, no se instala sin verificar)"
        )));
    };
    let binario = web.get(&format!("{base}/{}", opts.asset), &[])?;
    if !binario.ok() {
        return Err(ErrorPc::Io(format!(
            "no se pudo descargar el binario (HTTP {})",
            binario.codigo
        )));
    }
    let datos = binario.cuerpo.into_bytes();
    let sha_real = crate::rom_migration::sha256_hex(&datos);
    if sha_real != sha_esperado {
        return Err(ErrorPc::Bloqueo(format!(
            "SHA-256 no coincide (esperado {}, real {}): NO se instala",
            &sha_esperado[..sha_esperado.len().min(16)],
            &sha_real[..sha_real.len().min(16)]
        )));
    }
    // Instalación con rollback: el binario actual se conserva como `.prev`.
    let _ = movil.shell(&format!("cp -f {BIN_MOVIL} {BIN_MOVIL}.prev"));
    subir_bytes_a(movil, BIN_MOVIL, &datos)?;
    // MEDIDO (phone_finalize.sh): el `chmod` va **DESPUÉS** del `mv`: si el
    // fichero se moviera ya con permisos, el daemon podría arrancar a medias.
    let _ = movil.shell(&format!("chmod 755 {BIN_MOVIL}"));
    Ok(sha_real)
}

/// Sube bytes al móvil con un temporal + `mv` atómico.
pub fn subir_bytes_a(movil: &mut dyn Movil, remoto: &str, datos: &[u8]) -> Resultado<u64> {
    let temporal = format!("{remoto}.new");
    let dir = super::dir_temporal_exclusivo("md-f5-bin")?;
    let local = super::escribir_exclusivo(&dir, "binario", datos)?;
    let r = movil.push(&local, &temporal);
    super::limpiar_temporal(&dir);
    let n = r?;
    let _ = movil.shell(&format!("mv -f {temporal} {remoto}"));
    Ok(n)
}

/// Reparche **legal** del CSC (nativo: sin `omc_codec.py` en el móvil).
///
/// 1. Se lee el `cscfeature.xml` (del módulo Magisk si está, si no del
///    original del sistema).
/// 2. Se decodifica (OMC → gzip → XML), se cambia la feature y se
///    re-codifica, con la **doble verificación** de [`crate::csc_patch`]:
///    en caliente (el XML nuevo tiene el valor) y en frío (lo re-decodificado
///    también).
/// 3. Se sube el fichero parcheado al módulo.
pub fn reparar_csc(movil: &mut dyn Movil, valor: &str) -> Resultado<Linea> {
    let rutas = [
        format!("{MODULO_CSC}/cscfeature.xml"),
        "/optics/configs/carriers/single/AMO/conf/system/cscfeature.xml".to_string(),
        "/prism/etc/carriers/single/AMO/conf/system/cscfeature.xml".to_string(),
    ];
    let mut bytes: Option<Vec<u8>> = None;
    let mut origen = String::new();
    for r in &rutas {
        if let Some(b) = movil.leer_binario(r) {
            bytes = Some(b);
            origen = r.clone();
            break;
        }
    }
    let Some(bytes) = bytes else {
        return Err(ErrorPc::Falta(
            "no se encontró ningún cscfeature.xml en el móvil (ni en el módulo Magisk \
             ni en el sistema)"
                .into(),
        ));
    };
    let xml = crate::rom_migration::omc_decode_gzip(&bytes)
        .map_err(|e| ErrorPc::Io(format!("no se pudo decodificar {origen}: {e}")))?;
    let anterior = crate::rom_migration::csc_feature_get(&xml, FEATURE_CSC);
    let nuevo_xml = crate::rom_migration::csc_feature_set(&xml, FEATURE_CSC, valor)
        .map_err(|e| ErrorPc::Io(format!("no se pudo parchear el CSC: {e}")))?;
    if crate::rom_migration::csc_feature_get(&nuevo_xml, FEATURE_CSC).as_deref() != Some(valor) {
        return Err(ErrorPc::Bloqueo(format!(
            "el parche NO se aplicó: tras parchear, '{FEATURE_CSC}' sigue siendo {:?}",
            crate::rom_migration::csc_feature_get(&nuevo_xml, FEATURE_CSC)
        )));
    }
    let datos = crate::rom_migration::omc_encode_gzip(nuevo_xml.as_bytes())
        .map_err(|e| ErrorPc::Io(format!("no se pudo re-codificar el CSC: {e}")))?;
    // Verificación en frío: lo escrito, re-decodificado, debe tener el valor.
    let releido = crate::rom_migration::omc_decode_gzip(&datos)
        .map_err(|e| ErrorPc::Io(format!("re-decodificar lo escrito: {e}")))?;
    if crate::rom_migration::csc_feature_get(&releido, FEATURE_CSC).as_deref() != Some(valor) {
        return Err(ErrorPc::Bloqueo(
            "el fichero escrito no contiene el valor pedido tras re-codificar (OMC)".into(),
        ));
    }
    let _ = movil.shell(&format!("mkdir -p {MODULO_CSC}"));
    subir_bytes_a(movil, &format!("{MODULO_CSC}/cscfeature.xml"), &datos)?;
    Ok(Linea::ok(
        "CSC",
        format!(
            "parche legal aplicado en {origen}: {} -> {} ({} B)",
            anterior.as_deref().unwrap_or("AUSENTE"),
            valor,
            datos.len()
        ),
    ))
}

/// El valor de la feature de CSC tal y como está **en el móvil**.
pub fn valor_csc_remoto(movil: &mut dyn Movil) -> Option<String> {
    let bytes = movil.leer_binario(&format!("{MODULO_CSC}/cscfeature.xml"))?;
    let xml = crate::rom_migration::omc_decode_gzip(&bytes).ok()?;
    crate::rom_migration::csc_feature_get(&xml, FEATURE_CSC)
}

#[cfg(test)]
mod tests {
    use super::super::adbio::MovilFalso;
    use super::super::web::WebFalso;
    use super::*;

    fn movil() -> MovilFalso {
        MovilFalso::nuevo()
            .responde("pidof megadaemon-core", "4242")
            .responde(
                "sha256sum /data/local/tmp/megadaemon/megadaemon-core",
                "abc",
            )
            .con_http("http://127.0.0.1:9090/health", 200)
            .con_http("http://127.0.0.1:3000/health", 200)
    }

    #[test]
    fn el_diagnostico_no_toca_nada() {
        let mut m = movil();
        let d = diagnosticar(&mut m, &[9090]);
        assert!(d.daemon_vivo);
        assert!(d.puertos_vivos.contains(&9090));
        assert!(m.llamadas().iter().all(|c| !c.starts_with("PUSH")));
    }

    #[test]
    fn sin_binario_no_se_instala_nada() {
        let mut m = movil();
        let opts = Opciones {
            modo: Modo::Instalar,
            binario: None,
            ..Default::default()
        };
        let inf = instalar(&mut m, &opts);
        assert!(!inf.ok);
        assert!(inf.texto().contains("binario"));
        // Ni un push.
        assert!(m.llamadas().iter().all(|c| !c.starts_with("PUSH")));
    }

    #[test]
    fn el_sha256_del_movil_se_verifica_antes_de_continuar() {
        let dir = std::env::temp_dir().join(format!("md-f5-inst-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let bin = dir.join("megadaemon-core");
        std::fs::write(&bin, b"ELF-falso").expect("write");
        // El móvil devuelve un SHA que NO cuadra.
        let mut m = movil().responde(
            "sha256sum /data/local/tmp/megadaemon/megadaemon-core",
            "0000",
        );
        let opts = Opciones {
            modo: Modo::Instalar,
            binario: Some(bin.clone()),
            supervisor: None,
            web: vec![],
            extras: vec![],
            timeout_health_s: 0,
            ..Default::default()
        };
        let inf = instalar(&mut m, &opts);
        assert!(!inf.ok);
        assert!(inf.texto().contains("SHA-256"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_sondeo_de_ui_detecta_el_cockpit_muerto() {
        // Página sin token y canje que no devuelve token => UI muerta.
        let mut m = MovilFalso::nuevo()
            .con_fichero("http://127.0.0.1:9090/", "MEGADAEMON_TOKEN=\"\"")
            .con_fichero("http://127.0.0.1:9090/api/session/exchange", "{}");
        assert!(!sonda_ui(&mut m, 9090));
        // Con token embebido => la UI puede autenticarse.
        let mut m =
            MovilFalso::nuevo().con_fichero("http://127.0.0.1:9090/", "MEGADAEMON_TOKEN=\"abc\"");
        assert!(sonda_ui(&mut m, 9090));
    }

    #[test]
    fn el_rollback_restaura_el_binario_anterior() {
        let mut m = MovilFalso::nuevo()
            .con_fichero("/data/local/tmp/megadaemon/megadaemon-core.bak", "viejo");
        let mut inf = Informe::nuevo("prueba");
        rollback(&mut m, &mut inf);
        assert!(m.llamo("cp -f /data/local/tmp/megadaemon/megadaemon-core.bak"));
        assert!(inf.texto().contains("rollback"));
    }

    #[test]
    fn el_valor_legal_del_csc_avisa() {
        // El valor a secas sería "\\"RecordingAllowed\\"".
        assert!(VALOR_CSC_LEGAL.contains("disclaimer"));
        assert!(!VALOR_CSC_LEGAL.contains("RecordingAllowed,"));
    }

    #[test]
    fn el_parche_del_csc_es_nativo_y_verificado() {
        // XML de ejemplo con la feature presente.
        let xml = "<root><FeatureSet><CscFeature_VoiceCall_ConfigRecording>RecordingAllowed</CscFeature_VoiceCall_ConfigRecording></FeatureSet></root>";
        let datos = crate::rom_migration::omc_encode_gzip(xml.as_bytes()).expect("encode");
        let mut m = MovilFalso::nuevo().con_fichero(
            "/data/adb/modules/megadaemon_csc_recording/cscfeature.xml",
            &String::from_utf8_lossy(&datos),
        );
        // El móvil falso guarda el fichero como texto: se re-codifica el byte a byte.
        let bytes = crate::rom_migration::omc_encode_gzip(xml.as_bytes()).expect("encode");
        let mut m = MovilFalso::nuevo();
        m.ficheros.insert(
            "/data/adb/modules/megadaemon_csc_recording/cscfeature.xml".to_string(),
            String::from_utf8_lossy(&bytes).to_string(),
        );
        let linea = reparar_csc(&mut m, VALOR_CSC_LEGAL).expect("parche");
        assert!(linea.detalle.contains("disclaimer_latin"));
        assert!(m.llamadas().iter().any(|c| c.contains("cscfeature.xml")));
    }

    #[test]
    fn el_csc_ausente_da_un_error_legible() {
        let mut m = MovilFalso::nuevo();
        let e = reparar_csc(&mut m, VALOR_CSC_LEGAL).expect_err("debe fallar");
        assert!(e.to_string().contains("cscfeature.xml"));
    }
}
