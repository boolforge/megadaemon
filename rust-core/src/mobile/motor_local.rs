//! El motor local del agente (llama-server), supervisado por el supervisor.
//!
//! POR QUE EXISTE
//! --------------
//! MEASURED (2026-12-03, movil): el supervisor de SHELL tenia una funcion
//! "ensure_llama_server" (arranca el llama-server con su modelo y un
//! keeper) y el supervisor de RUST **no tenia ninguna**.  Como el runtime
//! nativo es el que corre en el movil, el motor local nunca se levantaba:
//! el chat caia a la nube (y si la nube estaba en pausa por cuota, el chat
//! estaba muerto) y el agente no tenia motor propio.
//!
//! Este es el equivalente en Rust, con la diferencia importante: **todo lo
//! que decide se puede testear sin dispositivo** (las rutas candidatas, el
//! modelo, los argumentos y el motivo de cada "no").
//!
//! LAS REGLAS (medidas, no inventadas)
//! -----------------------------------
//! * El LLM local usa el puerto **8081**: el 8080 es el alias del cockpit
//!   (si el llama-server lo toma, el cockpit desaparece del 8080).
//! * Si ya hay algo escuchando en el puerto, **no se toca** (puede ser otro
//!   proceso legitimo).
//! * Si no hay binario, **no es un fallo**: se avisa UNA vez y se sigue (la
//!   cascada de nube es el camino normal).
//! * Si hay binario pero **no hay modelo .gguf**, no se arranca (el
//!   llama-server arrancaria y petaria al cargar el modelo).
//! * El movil va justo de RAM: 4 hilos, contexto 4096, sin GPU.

use std::path::{Path, PathBuf};

/// El puerto del motor local (NO el del cockpit).
pub const PUERTO_LLM_LOCAL: u16 = 8081;

// ---------------------------------------------------------------------------
// THE KNOBS OF THE LOCAL ENGINE
// ---------------------------------------------------------------------------

/// The timeout of the probe of the port of the local engine (milliseconds).
fn timeout_probe_ms() -> u64 {
    crate::effective_config::u64_de("movil.motor_local_timeout_ms", 250)
}

/// The context window of the local engine (0 = the value of the caller).
fn contexto_config() -> u32 {
    crate::effective_config::u64_de("movil.motor_local_contexto", 4096) as u32
}

/// The threads of the local engine (0 = the value of the caller).
fn hilos_config() -> u32 {
    crate::effective_config::u64_de("movil.motor_local_hilos", 4) as u32
}

/// The model that is used when the caller does not choose one.
fn modelo_por_defecto() -> String {
    crate::effective_config::string_de("movil.motor_local_modelo", MODELO_POR_DEFECTO)
}

/// The folders where the binary of the engine may live.
fn binarios_candidatos() -> Vec<String> {
    let v = crate::effective_config::vector_de("movil.motor_local_binarios");
    match v {
        Some(l) if !l.is_empty() => l,
        _ => BINARIOS_CANDIDATOS
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<String>>(),
    }
}

/// The folders where the model of the engine may live.
fn modelos_candidatos() -> Vec<String> {
    let v = crate::effective_config::vector_de("movil.motor_local_modelos");
    match v {
        Some(l) if !l.is_empty() => l,
        _ => MODELOS_CANDIDATOS
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<String>>(),
    }
}

/// Las rutas donde puede estar el binario del motor local.
///
/// El primero es el sandbox de Antigravity (donde vive el runtime real del
/// movil); el segundo, la instalacion propia; el tercero, el legacy.
pub const BINARIOS_CANDIDATOS: &[&str] = &[
    "/data/data/com.agy/files/runtime/bin/llama-server",
    "/data/data/com.agy/files/usr/bin/llama-server",
    "/data/adb/megadaemon/runtime/bin/llama-server",
];

/// Las carpetas donde puede estar el modelo.
pub const MODELOS_CANDIDATOS: &[&str] = &[
    "/data/data/com.agy/files/models",
    "/data/adb/megadaemon/models",
];

/// The default model when one with this name exists.
///
/// MEASURED (2026-12-04, the phone): Qwen3-0.6B is the recommended one (it
/// answers coherently where the 0.5B answered with the error of a tool) and
/// it is installed; the 0.5B stays as the fallback of the resolver.
pub const MODELO_POR_DEFECTO: &str = "Qwen3-0.6B-Q4_K_M.gguf";

/// Que decidio el supervisor respecto al motor local.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// Ya estaba vivo: no se toca nada.
    YaVivo,
    /// No hay binario en el movil: se avisa una vez y se sigue.
    SinBinario(String),
    /// Hay binario pero no hay modelo: no se arranca.
    SinModelo(String),
    /// Se ha arrancado el motor local.
    Arrancado(String),
    /// El arranque fallo (motivo real).
    Fallo(String),
}

impl Decision {
    /// Nombre estable (informes y estado).
    pub fn as_str(&self) -> &'static str {
        match self {
            Decision::YaVivo => "ya_vivo",
            Decision::SinBinario(_) => "sin_binario",
            Decision::SinModelo(_) => "sin_modelo",
            Decision::Arrancado(_) => "arrancado",
            Decision::Fallo(_) => "fallo",
        }
    }

    /// El motivo (vacio si no hay).
    pub fn motivo(&self) -> &str {
        match self {
            Decision::YaVivo => "",
            Decision::SinBinario(m) | Decision::SinModelo(m) | Decision::Fallo(m) => m,
            Decision::Arrancado(m) => m,
        }
    }

    /// El motor local va a estar disponible?
    pub fn disponible(&self) -> bool {
        matches!(self, Decision::YaVivo | Decision::Arrancado(_))
    }
}

/// El binario del motor local, si existe y es ejecutable.
///
/// MEASURED (2026-12-03): se comprueba que sea EJECUTABLE, no solo que
/// exista: un fichero sin permiso de ejecucion hace que el arranque falle
/// con un error incomprensible.
pub fn resolver_binario() -> Option<PathBuf> {
    let candidatos: Vec<String> = binarios_candidatos();
    let refs: Vec<&str> = candidatos.iter().map(|s| s.as_str()).collect();
    resolver_binario_en(&refs)
}

/// Lo mismo, pero con la lista de candidatos (para testearlo).
pub fn resolver_binario_en(candidatos: &[&str]) -> Option<PathBuf> {
    for c in candidatos {
        let p = Path::new(c);
        if es_ejecutable(p) {
            return Some(p.to_path_buf());
        }
    }
    None
}

/// El modelo local, si existe.
///
/// Se prefiere el modelo por defecto (0,5 B) y, si no esta, el primer
/// ".gguf" que aparezca (orden alfabetico: el resultado es estable).
pub fn resolver_modelo() -> Option<PathBuf> {
    let carpetas: Vec<String> = modelos_candidatos();
    let refs: Vec<&str> = carpetas.iter().map(|s| s.as_str()).collect();
    resolver_modelo_en(&refs, &modelo_por_defecto())
}

/// Lo mismo, pero con las carpetas y el modelo por defecto (para testearlo).
pub fn resolver_modelo_en(carpetas: &[&str], por_defecto: &str) -> Option<PathBuf> {
    for dir in carpetas {
        let d = Path::new(dir);
        let preferido = d.join(por_defecto);
        if preferido.is_file() {
            return Some(preferido);
        }
    }
    for dir in carpetas {
        let d = Path::new(dir);
        let Ok(entradas) = std::fs::read_dir(d) else {
            continue;
        };
        let mut cands: Vec<PathBuf> = entradas
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().map(|x| x == "gguf").unwrap_or(false))
            .collect();
        cands.sort();
        if let Some(p) = cands.into_iter().next() {
            return Some(p);
        }
    }
    None
}

/// El fichero existe y es ejecutable?
pub fn es_ejecutable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::metadata(p) {
        Ok(m) => m.is_file() && m.permissions().mode() & 0o111 != 0,
        Err(_) => false,
    }
}

/// Hay algo escuchando en el puerto del motor local?
///
/// Si la respuesta es si, **no se toca nada**: puede ser otro proceso
/// legitimo (o el propio motor, ya arrancado).
pub fn puerto_ocupado(puerto: u16) -> bool {
    use std::net::{SocketAddr, TcpStream};
    use std::time::Duration;
    let addr = format!("127.0.0.1:{}", puerto);
    match addr.parse::<SocketAddr>() {
        Ok(a) => TcpStream::connect_timeout(&a, Duration::from_millis(timeout_probe_ms())).is_ok(),
        Err(_) => false,
    }
}

/// Los argumentos del motor local.
///
/// MEDIDO (2026-12-03): los mismos que usaba el shell en el movil:
/// 4 hilos y contexto 4096 (el movil va justo de RAM) y sin GPU (-ngl 0).
pub fn argumentos(puerto: u16, contexto: u32, hilos: u32) -> Vec<String> {
    // The configuration decides the shape of the engine; 0 means "keep the
    // value of the caller".
    let contexto = if contexto_config() > 0 { contexto_config() } else { contexto };
    let hilos = if hilos_config() > 0 { hilos_config() } else { hilos };
    vec![
        "-m".to_string(),
        "MODELO".to_string(),
        "--host".to_string(),
        "127.0.0.1".to_string(),
        "--port".to_string(),
        puerto.to_string(),
        "-c".to_string(),
        contexto.to_string(),
        "-t".to_string(),
        hilos.to_string(),
        "-ngl".to_string(),
        "0".to_string(),
    ]
}

/// La linea de comando completa (para el log y para los tests).
pub fn linea_comando(bin: &Path, modelo: &Path, puerto: u16, contexto: u32, hilos: u32) -> String {
    let mut parts = vec![bin.to_string_lossy().to_string()];
    for a in argumentos(puerto, contexto, hilos) {
        if a == "MODELO" {
            parts.push(modelo.to_string_lossy().to_string());
        } else {
            parts.push(a);
        }
    }
    parts.join(" ")
}

/// Que se haria, **sin arrancar nada**.
///
/// Es la parte TESTEABLE: la decision se puede comprobar en un movil que no
/// tiene ni binario ni modelo, en un CI y en un portatil.
pub fn decidir(
    puerto_ocupado: bool,
    binario: Option<PathBuf>,
    modelo: Option<PathBuf>,
) -> Decision {
    if puerto_ocupado {
        return Decision::YaVivo;
    }
    let Some(bin) = binario else {
        return Decision::SinBinario(
            "there is no llama-server in this device: the cloud cascade is the normal path"
                .to_string(),
        );
    };
    let Some(modelo) = modelo else {
        return Decision::SinModelo(format!(
            "there is a llama-server ({}) but NO .gguf model: the engine would crash on load",
            bin.to_string_lossy()
        ));
    };
    Decision::Arrancado(linea_comando(&bin, &modelo, PUERTO_LLM_LOCAL, 4096, 4))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tmpdir(nombre: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("md-motor-{}-{}", nombre, std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn sin_binario_no_es_un_fallo_sino_una_decision() {
        // La decision REAL (la que toma el supervisor), no una de mentira:
        // sin binario no es un fallo, la cascada de nube es el camino normal.
        let d = decidir(false, None, None);
        assert_eq!(d.as_str(), "sin_binario");
        assert!(!d.disponible());
        assert!(d.motivo().contains("cloud cascade"), "{}", d.motivo());
    }

    #[test]
    fn sin_modelo_no_se_arranca() {
        let d = Decision::SinModelo("x".into());
        assert_eq!(d.as_str(), "sin_modelo");
        assert!(!d.disponible());
    }

    #[test]
    fn el_puerto_ocupado_no_se_toca() {
        let d = decidir(true, None, None);
        assert_eq!(d, Decision::YaVivo);
        assert!(d.disponible());
    }

    #[test]
    fn sin_binario_la_decision_lo_dice() {
        let d = decidir(false, None, None);
        assert!(matches!(d, Decision::SinBinario(_)));
        assert!(!d.disponible());
    }

    #[test]
    fn sin_modelo_la_decision_lo_dice() {
        let d = decidir(false, Some(PathBuf::from("/x/llama-server")), None);
        assert!(matches!(d, Decision::SinModelo(_)));
        assert!(d.motivo().contains("NO .gguf model"));
    }

    #[test]
    fn con_binario_y_modelo_se_arranca_con_la_linea_correcta() {
        let d = decidir(
            false,
            Some(PathBuf::from("/x/llama-server")),
            Some(PathBuf::from("/x/modelo.gguf")),
        );
        assert!(matches!(d, Decision::Arrancado(_)));
        assert!(d.disponible());
        let linea = d.motivo();
        assert!(linea.contains("-m"));
        assert!(linea.contains("/x/modelo.gguf"));
        assert!(linea.contains("8081"));
        assert!(linea.contains("-c 4096"));
        assert!(linea.contains("-t 4"));
        assert!(linea.contains("-ngl 0"));
    }

    #[test]
    fn el_binario_debe_ser_ejecutable() {
        let d = tmpdir("exec");
        let f = d.join("llama-server");
        fs::write(&f, b"x").unwrap();
        // Sin permiso de ejecucion: NO es un binario valido.
        assert!(!es_ejecutable(&f));
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&f, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(es_ejecutable(&f));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn el_modelo_se_resuelve_por_defecto_o_el_primero() {
        let d = tmpdir("modelo");
        fs::write(d.join("otro.gguf"), b"x").unwrap();
        // MEASURED (2026-12-04): the default is the recommended model (Qwen3-0.6B),
        // so the test creates the file of the default, whatever it is.
        fs::write(d.join(MODELO_POR_DEFECTO), b"x").unwrap();
        let dir = d.to_string_lossy().to_string();
        let p = resolver_modelo_en(&[dir.as_str()], MODELO_POR_DEFECTO).unwrap();
        assert!(p.to_string_lossy().ends_with(MODELO_POR_DEFECTO));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn sin_ningun_modelo_no_hay_modelo() {
        let d = tmpdir("vacio");
        let dir = d.to_string_lossy().to_string();
        assert!(resolver_modelo_en(&[dir.as_str()], MODELO_POR_DEFECTO).is_none());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn el_binario_se_resuelve_de_la_lista() {
        // Los candidatos son RUTAS COMPLETAS del binario (como en el shell:
        // /data/data/com.agy/files/runtime/bin/llama-server, ...).
        let d = tmpdir("bin");
        let f = d.join("llama-server");
        fs::write(&f, b"x").unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&f, fs::Permissions::from_mode(0o755)).unwrap();
        let ruta = f.to_string_lossy().to_string();
        let p = resolver_binario_en(&[ruta.as_str()]).unwrap();
        assert!(p.to_string_lossy().ends_with("llama-server"));
        // Un candidato que no existe NO se inventa.
        assert!(resolver_binario_en(&["/no/existe/llama-server"]).is_none());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn el_puerto_del_motor_no_es_el_del_cockpit() {
        // MEDIDO (2026-12-03): si el motor toma el 8080, el cockpit
        // desaparece de su alias.
        assert_eq!(PUERTO_LLM_LOCAL, 8081);
    }
}
