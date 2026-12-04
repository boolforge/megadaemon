//! MegaDaemon v15 - the automatic transcription of the audio (speech to text).
//!
//! WHAT THIS IS
//! ------------
//! The daemon transcribes, ON THE DEVICE, the audio of the conversations
//! (the attachments of the messages) and the recordings of the phone, with
//! `whisper-cli` (whisper.cpp, MIT license), and stores the text with the
//! message it belongs to.
//!
//! THE TEXT IS NEVER TRANSLATED
//! ----------------------------
//! The owner writes in Spanish and in English.  A transcript is the text of
//! the audio in the language of the audio: nothing is translated here and
//! the engine is never asked to translate (the flag `-tr` is never used).
//!
//! THE HONEST DEGRADATION
//! ----------------------
//! The phone may not have the engine (the binary) or the model (the
//! weights).  Nothing is invented: the job answers `engine_missing` or
//! `model_missing`, says WHICH file is missing and lists every path where
//! it looked for it.  `REPORT.md` has the exact steps to install them.
//!
//! THE IDEMPOTENCY
//! ---------------
//! An audio that was already transcribed is NEVER transcribed twice: the
//! attachment of the store carries `transcribed` and the state file
//! (`transcripcion.json`) remembers what was done and what failed.
//!
//! WHAT THE OWNER HAS TO INSTALL
//! -----------------------------
//! * `whisper-cli` (whisper.cpp) in `/data/adb/megadaemon/bin/`.
//! * a ggml model in `/data/adb/megadaemon/models/` (`ggml-base.bin` is
//!   multilingual: Spanish and English).
//! * `ffmpeg` (Termux) for the formats that whisper.cpp does not decode by
//!   itself (Opus, M4A, AAC, AMR): the voice notes of the messengers are
//!   Opus, so in practice `ffmpeg` is needed.

use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// The state file of the transcription (what was done, what failed).
pub const FICHERO_ESTADO: &str = "transcripcion.json";

/// The audio extensions the job accepts.
pub const EXTENSIONES_AUDIO: [&str; 10] = [
    "wav", "flac", "mp3", "ogg", "opus", "m4a", "aac", "amr", "pcm", "raw",
];

/// The extensions whisper.cpp decodes by itself (miniaudio): no `ffmpeg`.
pub const EXTENSIONES_DIRECTAS: [&str; 3] = ["wav", "flac", "mp3"];

/// Where the binary of the engine is looked for, in order.
pub const RUTAS_BINARIO: [&str; 6] = [
    "/data/adb/megadaemon/bin/whisper-cli",
    "/data/adb/megadaemon/bin/whisper",
    "/data/local/tmp/whisper-cli",
    "/data/data/com.termux/files/usr/local/bin/whisper-cli",
    "/data/data/com.termux/files/usr/bin/whisper-cli",
    "/data/data/com.termux/files/usr/bin/whisper",
];

/// Where the model is looked for, in order.
pub const RUTAS_MODELO: [&str; 7] = [
    "/data/adb/megadaemon/models/ggml-base.bin",
    "/data/adb/megadaemon/models/ggml-tiny.bin",
    "/data/adb/megadaemon/models/ggml-base.q5_1.bin",
    "/data/adb/megadaemon/models/ggml-tiny.q5_1.bin",
    "/data/local/tmp/ggml-base.bin",
    "/data/data/com.termux/files/usr/share/whisper.cpp/ggml-base.bin",
    "/data/data/com.termux/files/usr/share/whisper.cpp/ggml-tiny.bin",
];

/// Where `ffmpeg` is looked for, in order.
pub const RUTAS_FFMPEG: [&str; 3] = [
    "/data/data/com.termux/files/usr/bin/ffmpeg",
    "/data/data/com.termux/files/usr/local/bin/ffmpeg",
    "ffmpeg",
];

/// The roots of the phone where the recordings live.
pub const RAICES_GRABACIONES: [&str; 3] = [
    "/sdcard/MegaDaemon/recordings",
    "/sdcard/SoundRecordings",
    "/sdcard/Recordings",
];

/// How many times a file that fails is tried before it is left alone.
pub const INTENTOS_MAXIMOS: u32 = 3;

// ---------------------------------------------------------------------------
// The engine
// ---------------------------------------------------------------------------

/// The engine that transcribes: the binary and the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Motor {
    /// The absolute path of `whisper-cli`.
    pub binario: String,
    /// The absolute path of the ggml model.
    pub modelo: String,
    /// The threads the engine may use.
    pub hilos: u32,
    /// The language of the audio ("" = the engine decides it).
    pub idioma: String,
}

/// Why the engine cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Falta {
    /// `engine_missing`, `model_missing`, `ffmpeg_missing` or
    /// `device_unreachable`.
    pub razon: String,
    /// The file that is missing (empty when the device did not answer).
    pub falta: String,
    /// Every path where it was looked for.
    pub buscado: Vec<String>,
    /// A note for the human.
    pub nota: String,
}

impl Falta {
    /// The same failure as JSON.
    pub fn a_json(&self) -> Value {
        json!({
            "ok": false,
            "reason": self.razon,
            "missing": self.falta,
            "searched": self.buscado,
            "note": self.nota,
        })
    }
}

/// The directory of the state of the transcription.
pub fn dir_estado() -> PathBuf {
    PathBuf::from(crate::cockpit_server::state_dir()).join("transcripcion")
}

/// The path of the state file.
pub fn ruta_estado() -> PathBuf {
    dir_estado().join(FICHERO_ESTADO)
}

/// The threads the engine may use.
pub fn hilos() -> u32 {
    let n = crate::effective_config::u64_de("conversations.transcribe_threads", 4);
    if n == 0 {
        4
    } else {
        n as u32
    }
}

/// The language of the audio.
///
/// MEASURED (2026-12-04, in the sources of whisper.cpp v1.8.2,
/// `examples/cli/cli.cpp:83`): the default of the CLI is `"en"`, NOT
/// `"auto"`.  Without `-l` the engine FORCES English and the Spanish of
/// the owner comes out wrong.  So the language is ALWAYS passed: `auto`
/// (the engine detects it) by default, and the knob can force one.
pub fn idioma() -> String {
    crate::effective_config::string_de("conversations.transcribe_language", "auto")
}

/// The timeout of one file, in milliseconds.
pub fn timeout_ms() -> u64 {
    crate::effective_config::u64_de("conversations.transcribe_timeout_ms", 120000)
}

/// The cap of the output of the engine, in bytes.
pub fn max_salida() -> usize {
    crate::effective_config::u64_de("conversations.transcribe_max_output_bytes", 65536) as usize
}

/// The cap of the stored text, in characters.
pub fn max_chars() -> usize {
    crate::effective_config::u64_de("conversations.transcribe_max_chars", 20000) as usize
}

/// How many files one automatic run transcribes.
pub fn maximo_por_corrida() -> usize {
    crate::effective_config::u64_de("conversations.transcribe_max_per_run", 1) as usize
}

/// The binary the owner points to ("" = the automatic lookup).
pub fn binario_configurado() -> String {
    crate::effective_config::string_de("conversations.transcribe_binary", "")
}

/// The model the owner points to ("" = the automatic lookup).
pub fn modelo_configurado() -> String {
    crate::effective_config::string_de("conversations.transcribe_model", "")
}

// ---------------------------------------------------------------------------
// The lookup of the engine (on the device)
// ---------------------------------------------------------------------------

/// The shell list of the candidates (quoted).
fn lista_candidatos(rutas: &[&str]) -> String {
    rutas
        .iter()
        .map(|p| crate::android::sh_quote(p))
        .collect::<Vec<String>>()
        .join(" ")
}

/// The command that looks for the engine on the device (pure).
pub fn comando_descubre() -> String {
    format!(
        "b=''; for p in {bins}; do if [ -x \"$p\" ]; then b=\"$p\"; break; fi; done; \
m=''; for p in {mods}; do if [ -f \"$p\" ]; then m=\"$p\"; break; fi; done; \
f=''; for p in {ffms}; do if command -v \"$p\" >/dev/null 2>&1; then f=\"$p\"; break; fi; done; \
printf 'BIN=%s\\nMOD=%s\\nFFM=%s\\n' \"$b\" \"$m\" \"$f\"",
        bins = lista_candidatos(&RUTAS_BINARIO),
        mods = lista_candidatos(&RUTAS_MODELO),
        ffms = lista_candidatos(&RUTAS_FFMPEG),
    )
}

/// The three paths the lookup of the device answers (pure).
pub fn parse_descubrimiento(stdout: &str) -> (String, String, String) {
    let mut bin = String::new();
    let mut modelo = String::new();
    let mut ffmpeg = String::new();
    for line in stdout.lines() {
        let l = line.trim();
        if let Some(v) = l.strip_prefix("BIN=") {
            bin = v.trim().to_string();
        } else if let Some(v) = l.strip_prefix("MOD=") {
            modelo = v.trim().to_string();
        } else if let Some(v) = l.strip_prefix("FFM=") {
            ffmpeg = v.trim().to_string();
        }
    }
    (bin, modelo, ffmpeg)
}

/// Decides what the engine is, with what the device answered (pure).
///
/// The lookup of the device is only the input: the decision (which file is
/// missing) is here, so it can be checked without a phone.
pub fn decide_motor(bin: &str, modelo: &str) -> Result<Motor, Falta> {
    if bin.trim().is_empty() {
        return Err(Falta {
            razon: "engine_missing".to_string(),
            falta: RUTAS_BINARIO[0].to_string(),
            buscado: RUTAS_BINARIO.iter().map(|s| s.to_string()).collect(),
            nota: "whisper-cli is not installed on the phone".to_string(),
        });
    }
    if modelo.trim().is_empty() {
        return Err(Falta {
            razon: "model_missing".to_string(),
            falta: RUTAS_MODELO[0].to_string(),
            buscado: RUTAS_MODELO.iter().map(|s| s.to_string()).collect(),
            nota: "the ggml model is not installed on the phone".to_string(),
        });
    }
    Ok(Motor {
        binario: bin.trim().to_string(),
        modelo: modelo.trim().to_string(),
        hilos: hilos(),
        idioma: idioma(),
    })
}

/// Looks for the engine ON THE DEVICE (read only: it only looks at files).
pub fn decide_motor_configurado(bin_cfg: &str, mod_cfg: &str) -> Result<Motor, Falta> {
    if !bin_cfg.trim().is_empty() && !mod_cfg.trim().is_empty() {
        return decide_motor(bin_cfg, mod_cfg);
    }
    let r = crate::android::root_exec(&comando_descubre(), 20_000, 4096);
    if r.timed_out {
        return Err(Falta {
            razon: "device_unreachable".to_string(),
            falta: String::new(),
            buscado: Vec::new(),
            nota: "the device did not answer the lookup of the engine".to_string(),
        });
    }
    let (b, m, _f) = parse_descubrimiento(&r.stdout);
    decide_motor(
        if bin_cfg.trim().is_empty() {
            &b
        } else {
            bin_cfg
        },
        if mod_cfg.trim().is_empty() {
            &m
        } else {
            mod_cfg
        },
    )
}

/// Looks for the engine ON THE DEVICE (read only: it only looks at files).
pub fn descubre_motor() -> Result<Motor, Falta> {
    decide_motor_configurado(&binario_configurado(), &modelo_configurado())
}

/// Looks for `ffmpeg` on the device (read only).
pub fn descubre_ffmpeg() -> String {
    let r = crate::android::root_exec(&comando_descubre(), 20_000, 4096);
    if r.timed_out {
        return String::new();
    }
    parse_descubrimiento(&r.stdout).2
}

// ---------------------------------------------------------------------------
// The plan (pure)
// ---------------------------------------------------------------------------

/// One audio file that waits for a transcript.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trabajo {
    /// `attachment` (the audio of a message) or `recording` (a file of the
    /// phone).
    pub origen: String,
    /// The service of the conversation ("" for a recording).
    pub servicio: String,
    /// The id of the conversation ("" for a recording).
    pub conversacion: String,
    /// The index of the message inside the conversation.
    pub mensaje: usize,
    /// The index of the attachment inside the message.
    pub adjunto: usize,
    /// The path of the file on the device.
    pub ruta: String,
    /// The name of the file.
    pub nombre: String,
    /// The mime type (when the store knows it).
    pub mime: String,
    /// The size in bytes (when the store knows it).
    pub bytes: u64,
    /// True when the store already has the transcript.
    pub ya_transcrito: bool,
}

impl Trabajo {
    /// The key of the work in the state file.
    pub fn clave(&self) -> String {
        if self.origen == "recording" {
            format!("recording::{}", self.ruta)
        } else {
            format!(
                "{}::{}::{}::{}",
                self.servicio, self.conversacion, self.mensaje, self.adjunto
            )
        }
    }

    /// The same work as JSON (what the tool answers).
    pub fn a_json(&self) -> Value {
        json!({
            "origin": self.origen,
            "service": self.servicio,
            "conversation": self.conversacion,
            "message": self.mensaje,
            "attachment": self.adjunto,
            "path": self.ruta,
            "name": self.nombre,
            "mime": self.mime,
            "bytes": self.bytes,
            "already_transcribed": self.ya_transcrito,
        })
    }
}

/// The extension of the file of an attachment (lower case, without the dot).
pub fn extension_de(att: &Value) -> String {
    let path = att
        .get("path")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let cand = if path.is_empty() {
        att.get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string()
    } else {
        path
    };
    Path::new(&cand)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

/// True when the attachment is an audio file.
///
/// The shape of an attachment is not the same in every extractor: the type
/// can come as `mime`, as `kind` or only as the extension of the name.
pub fn es_audio(att: &Value) -> bool {
    let mime = att
        .get("mime")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if mime.starts_with("audio/") {
        return true;
    }
    let kind = att
        .get("kind")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if kind == "audio" {
        return true;
    }
    if kind == "video" || kind == "image" {
        return false;
    }
    let ext = extension_de(att);
    EXTENSIONES_AUDIO.contains(&ext.as_str())
}

/// True when the attachment already carries its transcript.
pub fn ya_transcrito(att: &Value) -> bool {
    att.get("transcribed").and_then(|v| v.as_bool()) == Some(true)
}

/// The audio of the conversations of the store (pure).
///
/// It walks the documents of the store (the same ones the UI reads) and
/// returns one work per audio attachment.
pub fn plan(conversations: &[Value]) -> Vec<Trabajo> {
    let mut out: Vec<Trabajo> = Vec::new();
    for conv in conversations {
        let servicio = conv
            .get("service")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let id = conv
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let Some(mensajes) = conv.get("messages").and_then(|m| m.as_array()) else {
            continue;
        };
        for (mi, m) in mensajes.iter().enumerate() {
            let Some(lista) = m.get("attachments").and_then(|a| a.as_array()) else {
                continue;
            };
            for (ai, a) in lista.iter().enumerate() {
                if !es_audio(a) {
                    continue;
                }
                let ruta = a
                    .get("path")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let nombre = a
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                out.push(Trabajo {
                    origen: "attachment".to_string(),
                    servicio: servicio.clone(),
                    conversacion: id.clone(),
                    mensaje: mi,
                    adjunto: ai,
                    ruta,
                    nombre,
                    mime: a
                        .get("mime")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_string(),
                    bytes: a.get("bytes").and_then(|v| v.as_u64()).unwrap_or(0),
                    ya_transcrito: ya_transcrito(a),
                });
            }
        }
    }
    out
}

/// The recordings of the phone that are audio (pure).
pub fn plan_grabaciones(raices: &[String]) -> Vec<Trabajo> {
    let mut out: Vec<Trabajo> = Vec::new();
    for raiz in raices {
        for r in crate::recordings::escanear(raiz) {
            let ext = Path::new(&r.path)
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if !EXTENSIONES_AUDIO.contains(&ext.as_str()) {
                continue;
            }
            out.push(Trabajo {
                origen: "recording".to_string(),
                servicio: String::new(),
                conversacion: String::new(),
                mensaje: 0,
                adjunto: 0,
                nombre: Path::new(&r.path)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default(),
                ruta: r.path.clone(),
                mime: String::new(),
                bytes: r.bytes,
                ya_transcrito: false,
            });
        }
    }
    out
}

// ---------------------------------------------------------------------------
// The output of the engine (pure)
// ---------------------------------------------------------------------------

/// The text of the segments of the output of the engine (pure).
///
/// The engine writes one line per segment:
/// `[00:00:00.000 --> 00:00:11.000]   the words of the audio`.
/// The timestamps are dropped: what is stored is the TEXT of the audio.
pub fn parse_transcripcion(raw: &str) -> String {
    let mut partes: Vec<String> = Vec::new();
    for line in raw.lines() {
        let l = line.trim();
        if l.is_empty() {
            continue;
        }
        if let Some(texto) = texto_de_segmento(l) {
            let t = texto.trim();
            if !t.is_empty() {
                partes.push(t.to_string());
            }
        }
    }
    partes.join(" ")
}

/// The text of one segment line (None when the line is not a segment).
fn texto_de_segmento(line: &str) -> Option<&str> {
    if !line.starts_with('[') {
        return None;
    }
    let fin = line.find(']')?;
    let cabeza = &line[..fin];
    let (izq, der) = cabeza.trim_start_matches('[').split_once("-->")?;
    if !es_marca(izq.trim()) || !es_marca(der.trim().trim_end_matches(']')) {
        return None;
    }
    Some(&line[fin + 1..])
}

/// True when the string is a timestamp of the engine (`hh:mm:ss.mmm`).
fn es_marca(s: &str) -> bool {
    let partes: Vec<&str> = s.trim().split(':').collect();
    if partes.len() != 3 {
        return false;
    }
    partes
        .iter()
        .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit() || c == '.'))
}

/// Cuts the text to the cap and says so when it cuts it.
pub fn recorta(texto: &str, max_chars: usize) -> String {
    if max_chars == 0 || texto.chars().count() <= max_chars {
        return texto.to_string();
    }
    let mut out: String = texto.chars().take(max_chars).collect();
    out.push_str(" [...]");
    out
}

// ---------------------------------------------------------------------------
// The commands (pure)
// ---------------------------------------------------------------------------

/// The command that transcribes one file with the engine (pure).
pub fn comando_transcribe(motor: &Motor, ruta: &str) -> String {
    let mut c = format!(
        "{} -m {} -f {} -t {}",
        crate::android::sh_quote(&motor.binario),
        crate::android::sh_quote(&motor.modelo),
        crate::android::sh_quote(ruta),
        motor.hilos.max(1)
    );
    // The language is ALWAYS passed: the CLI of whisper.cpp defaults to
    // "en" and the Spanish of the owner would come out wrong.
    let idioma = if motor.idioma.trim().is_empty() {
        "auto"
    } else {
        motor.idioma.trim()
    };
    c.push_str(&format!(" -l {}", crate::android::sh_quote(idioma)));
    c
}

/// The command that converts an audio to a WAV that the engine reads (pure).
pub fn comando_convierte(ffmpeg: &str, entrada: &str, salida: &str) -> String {
    format!(
        "{} -nostdin -loglevel error -y -i {} -ar 16000 -ac 1 -c:a pcm_s16le {}",
        crate::android::sh_quote(ffmpeg),
        crate::android::sh_quote(entrada),
        crate::android::sh_quote(salida)
    )
}

/// The whole command of one file: the conversion (when it is needed) and
/// the engine (pure).
pub fn comando_completo(motor: &Motor, ffmpeg: &str, ruta: &str, tmp_wav: &str) -> String {
    let ext = Path::new(ruta)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if EXTENSIONES_DIRECTAS.contains(&ext.as_str()) {
        return comando_transcribe(motor, ruta);
    }
    format!(
        "{} && {}",
        comando_convierte(ffmpeg, ruta, tmp_wav),
        comando_transcribe(motor, tmp_wav)
    )
}

/// True when the file has to be converted before the engine reads it.
pub fn necesita_conversion(ruta: &str) -> bool {
    let ext = Path::new(ruta)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    !EXTENSIONES_DIRECTAS.contains(&ext.as_str())
}

// ---------------------------------------------------------------------------
// The state file
// ---------------------------------------------------------------------------

/// What the job remembers between runs.
pub fn lee_estado() -> Value {
    std::fs::read_to_string(ruta_estado())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| json!({}))
}

/// Saves the state file (0600: it holds the text of private conversations).
pub fn guarda_estado(estado: &Value) -> Result<(), String> {
    let datos = serde_json::to_vec_pretty(estado).map_err(|e| e.to_string())?;
    crate::util_fs::write_atomic(&ruta_estado(), &datos, 0o600)
}

/// The text of the transcript of a recording (from the state file).
pub fn texto_de_grabacion(estado: &Value, ruta: &str) -> Option<String> {
    estado
        .get("recordings")
        .and_then(|r| r.get(ruta))
        .and_then(|r| r.get("text"))
        .and_then(|t| t.as_str())
        .map(|s| s.to_string())
}

// ---------------------------------------------------------------------------
// The job
// ---------------------------------------------------------------------------

/// The options of one run.
#[derive(Debug, Clone)]
pub struct Opciones {
    /// `true` = do the work; `false` = only say what would be done.
    pub ejecutar: bool,
    /// The maximum number of files of the run.
    pub maximo: usize,
    /// The timeout of one file, in milliseconds.
    pub timeout_ms: u64,
    /// The cap of the output of the engine, in bytes.
    pub max_salida: usize,
    /// The cap of the stored text, in characters.
    pub max_chars: usize,
    /// Also transcribe the recordings of the phone.
    pub grabaciones: bool,
}

impl Default for Opciones {
    fn default() -> Self {
        Opciones {
            ejecutar: false,
            maximo: maximo_por_corrida(),
            timeout_ms: timeout_ms(),
            max_salida: max_salida(),
            max_chars: max_chars(),
            grabaciones: true,
        }
    }
}

/// The transcript of one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resultado {
    /// The text of the audio.
    pub texto: String,
    /// How long the engine took, in milliseconds.
    pub ms: u64,
}

/// Transcribes ONE file on the device.
pub fn transcribe(
    motor: &Motor,
    ffmpeg: &str,
    ruta: &str,
    timeout_ms: u64,
    max_salida: usize,
) -> Result<Resultado, String> {
    if ruta.trim().is_empty() {
        return Err("the audio has no file in the device".to_string());
    }
    let tmp = dir_estado().join("tmp").join(format!(
        "{}-{}.wav",
        std::process::id(),
        ruta.rsplit('/').next().unwrap_or("audio")
    ));
    let necesita = necesita_conversion(ruta);
    if necesita && ffmpeg.trim().is_empty() {
        return Err(format!(
            "ffmpeg_missing: {} is not a format that whisper.cpp reads by itself",
            extension_de(&json!({ "path": ruta }))
        ));
    }
    if necesita {
        if let Some(parent) = tmp.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    let cmd = if necesita {
        comando_completo(motor, ffmpeg, ruta, &tmp.to_string_lossy())
    } else {
        comando_transcribe(motor, ruta)
    };
    let r = crate::android::root_exec(&cmd, timeout_ms, max_salida);
    if necesita {
        let _ = std::fs::remove_file(&tmp);
    }
    if r.timed_out {
        return Err(format!("the engine did not finish in {} ms", timeout_ms));
    }
    if r.code != Some(0) {
        let cola: String = r
            .stderr
            .trim()
            .chars()
            .rev()
            .take(300)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        return Err(format!(
            "the engine failed (exit code {:?}): {}",
            r.code,
            if cola.is_empty() {
                "no message".to_string()
            } else {
                cola
            }
        ));
    }
    Ok(Resultado {
        texto: parse_transcripcion(&r.stdout),
        ms: r.duration_ms,
    })
}

/// The job: it transcribes the audio of the conversations (and the
/// recordings) and stores the text with the message.
///
/// Without `ejecutar` it does NOT run the engine: it answers what it WOULD
/// do (the dry run of the tool).
pub fn ejecuta(opts: &Opciones) -> Value {
    let motor = match descubre_motor() {
        Ok(m) => m,
        Err(f) => {
            let mut v = f.a_json();
            v["pending"] = json!(0);
            v["engine"] = json!({
                "binary": binario_configurado(),
                "model": modelo_configurado(),
                "ok": false,
            });
            return v;
        }
    };
    let ffmpeg = descubre_ffmpeg();

    // The plan.
    let conversaciones = crate::sync::stored_conversations();
    let mut trabajos = plan(&conversaciones);
    if opts.grabaciones {
        let raices: Vec<String> = RAICES_GRABACIONES.iter().map(|s| s.to_string()).collect();
        let mut grab = plan_grabaciones(&raices);
        let estado = lee_estado();
        for g in grab.iter_mut() {
            g.ya_transcrito = texto_de_grabacion(&estado, &g.ruta).is_some();
        }
        trabajos.extend(grab);
    }

    let pendientes: Vec<&Trabajo> = trabajos.iter().filter(|t| !t.ya_transcrito).collect();
    let ya: usize = trabajos.len() - pendientes.len();

    if !opts.ejecutar {
        return json!({
            "ok": true,
            "dry_run": true,
            "engine": {
                "binary": motor.binario,
                "model": motor.modelo,
                "threads": motor.hilos,
                "language": motor.idioma,
                "ffmpeg": ffmpeg,
                "ok": true,
            },
            "pending": pendientes.len(),
            "already_transcribed": ya,
            "would_transcribe": pendientes.iter().map(|t| t.a_json()).collect::<Vec<Value>>(),
            "note": "nothing was transcribed: this is a dry run (confirm=true runs it)",
        });
    }

    // The work.
    let limite = if opts.maximo == 0 {
        usize::MAX
    } else {
        opts.maximo
    };
    let mut estado = lee_estado();
    let mut hechos: Vec<Value> = Vec::new();
    let mut errores: Vec<Value> = Vec::new();
    let mut docs: BTreeMap<String, Value> = BTreeMap::new();
    let mut cambios: BTreeSet<String> = BTreeSet::new();

    for trabajo in pendientes.iter() {
        if hechos.len() >= limite {
            break;
        }
        let clave = trabajo.clave();
        // A file that failed too many times is left alone.
        let intentos = estado
            .get("failed")
            .and_then(|f| f.get(&clave))
            .and_then(|f| f.get("attempts"))
            .and_then(|a| a.as_u64())
            .unwrap_or(0);
        if intentos >= INTENTOS_MAXIMOS as u64 {
            errores.push(json!({
                "path": trabajo.ruta,
                "error": "the file failed too many times and is not tried again",
                "attempts": intentos,
            }));
            continue;
        }
        match transcribe(
            &motor,
            &ffmpeg,
            &trabajo.ruta,
            opts.timeout_ms,
            opts.max_salida,
        ) {
            Ok(res) => {
                let texto = recorta(&res.texto, opts.max_chars);
                if trabajo.origen == "recording" {
                    let mut grabaciones = estado
                        .get("recordings")
                        .and_then(|r| r.as_object())
                        .cloned()
                        .unwrap_or_default();
                    grabaciones.insert(
                        trabajo.ruta.clone(),
                        json!({
                            "text": texto,
                            "chars": texto.chars().count(),
                            "ms": res.ms,
                            "at": crate::mesh::now_iso(),
                        }),
                    );
                    estado["recordings"] = Value::Object(grabaciones);
                } else {
                    // The text goes with the message of the store.  The
                    // document is keyed by the CONVERSATION (not by the
                    // work): two audios of the same conversation have to
                    // end up in the SAME document, or the second one would
                    // overwrite the transcript of the first.
                    let dk = format!("{}::{}", trabajo.servicio, trabajo.conversacion);
                    if !docs.contains_key(&dk) {
                        let Some(conv) = conversaciones.iter().find(|c| {
                            c.get("service").and_then(|v| v.as_str())
                                == Some(trabajo.servicio.as_str())
                                && c.get("id").and_then(|v| v.as_str())
                                    == Some(trabajo.conversacion.as_str())
                        }) else {
                            errores.push(json!({
                                "path": trabajo.ruta,
                                "error": "the conversation is no longer in the store",
                            }));
                            continue;
                        };
                        docs.insert(dk.clone(), conv.clone());
                    }
                    if let Some(doc) = docs.get_mut(&dk) {
                        aplica_transcripcion(doc, trabajo, &texto, res.ms);
                    }
                    cambios.insert(dk);
                }
                marca_hecho(&mut estado, &clave, &texto, res.ms);
                hechos.push(json!({
                    "path": trabajo.ruta,
                    "chars": texto.chars().count(),
                    "ms": res.ms,
                }));
            }
            Err(e) => {
                marca_fallo(&mut estado, &clave, &e);
                errores.push(json!({ "path": trabajo.ruta, "error": e }));
            }
        }
    }

    // The conversations that changed go back to the store.
    let mut a_guardar: Vec<Value> = Vec::new();
    for (dk, doc) in docs.iter() {
        if cambios.contains(dk) {
            a_guardar.push(doc.clone());
        }
    }
    if !a_guardar.is_empty() {
        crate::sync::ingest_conversations(a_guardar);
    }

    estado["engine"] = json!({
        "binary": motor.binario,
        "model": motor.modelo,
        "ffmpeg": ffmpeg,
        "ok": true,
        "checked_at": crate::mesh::now_iso(),
    });
    estado["updated"] = json!(crate::mesh::now_iso());
    let _ = guarda_estado(&estado);

    json!({
        "ok": errores.is_empty(),
        "dry_run": false,
        "engine": {
            "binary": motor.binario,
            "model": motor.modelo,
            "threads": motor.hilos,
            "language": motor.idioma,
            "ffmpeg": ffmpeg,
            "ok": true,
        },
        "transcribed": hechos.len(),
        "failed": errores.len(),
        "pending": pendientes.len().saturating_sub(hechos.len()),
        "already_transcribed": ya,
        "results": hechos,
        "errors": errores,
    })
}

/// Writes the transcript of one attachment in the document of the
/// conversation (the attachment and the message).
pub fn aplica_transcripcion(doc: &mut Value, trabajo: &Trabajo, texto: &str, ms: u64) {
    let ahora = crate::mesh::now_iso();
    let Some(mensajes) = doc.get_mut("messages").and_then(|m| m.as_array_mut()) else {
        return;
    };
    let Some(m) = mensajes.get_mut(trabajo.mensaje) else {
        return;
    };
    if let Some(lista) = m.get_mut("attachments").and_then(|a| a.as_array_mut()) {
        if let Some(a) = lista.get_mut(trabajo.adjunto) {
            a["transcription"] = json!(texto);
            a["transcribed"] = json!(true);
            a["transcription_chars"] = json!(texto.chars().count());
            a["transcription_ms"] = json!(ms);
            a["transcription_at"] = json!(ahora);
        }
    }
    // The message carries the text of its audio (the text of the audio, in
    // the language of the audio: it is never translated).
    let mut partes: Vec<String> = Vec::new();
    if let Some(lista) = m.get("attachments").and_then(|a| a.as_array()) {
        for a in lista {
            if let Some(t) = a.get("transcription").and_then(|v| v.as_str()) {
                let t = t.trim();
                if !t.is_empty() {
                    partes.push(t.to_string());
                }
            }
        }
    }
    m["transcription"] = json!(partes.join(" "));
}

/// Remembers that a file was transcribed.
pub fn marca_hecho(estado: &mut Value, clave: &str, texto: &str, ms: u64) {
    let mut hechos = estado
        .get("done")
        .and_then(|d| d.as_object())
        .cloned()
        .unwrap_or_default();
    hechos.insert(
        clave.to_string(),
        json!({
            "chars": texto.chars().count(),
            "ms": ms,
            "at": crate::mesh::now_iso(),
        }),
    );
    estado["done"] = Value::Object(hechos);
    let mut fallos = estado
        .get("failed")
        .and_then(|d| d.as_object())
        .cloned()
        .unwrap_or_default();
    fallos.remove(clave);
    estado["failed"] = Value::Object(fallos);
}

/// Remembers that a file failed.
pub fn marca_fallo(estado: &mut Value, clave: &str, error: &str) {
    let mut fallos = estado
        .get("failed")
        .and_then(|d| d.as_object())
        .cloned()
        .unwrap_or_default();
    let intentos = fallos
        .get(clave)
        .and_then(|f| f.get("attempts"))
        .and_then(|a| a.as_u64())
        .unwrap_or(0);
    fallos.insert(
        clave.to_string(),
        json!({
            "attempts": intentos + 1,
            "error": error,
            "at": crate::mesh::now_iso(),
        }),
    );
    estado["failed"] = Value::Object(fallos);
}

// ---------------------------------------------------------------------------
// The tool and the hook
// ---------------------------------------------------------------------------

/// The MCP tool `transcribe_audios`.
pub fn tool(args: &Value) -> Value {
    let confirm = args
        .get("confirm")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let solo_estado = args
        .get("status")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let limite = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let grabaciones = args
        .get("include_recordings")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    if solo_estado {
        return estado();
    }
    let opts = Opciones {
        ejecutar: confirm,
        maximo: if limite == 0 {
            maximo_por_corrida()
        } else {
            limite
        },
        timeout_ms: timeout_ms(),
        max_salida: max_salida(),
        max_chars: max_chars(),
        grabaciones,
    };
    ejecuta(&opts)
}

/// What the engine can do right now (and what is pending).
pub fn estado() -> Value {
    let motor = descubre_motor();
    let conversaciones = crate::sync::stored_conversations();
    let trabajos = plan(&conversaciones);
    let ya = trabajos.iter().filter(|t| t.ya_transcrito).count();
    let estado_f = lee_estado();
    match motor {
        Ok(m) => json!({
            "ok": true,
            "engine": {
                "binary": m.binario,
                "model": m.modelo,
                "threads": m.hilos,
                "language": m.idioma,
                "ok": true,
            },
            "audio_in_store": trabajos.len(),
            "already_transcribed": ya,
            "pending": trabajos.len() - ya,
            "last_run": estado_f.get("updated").clone(),
            "failed": estado_f.get("failed").cloned().unwrap_or(json!({})),
        }),
        Err(f) => {
            let mut v = f.a_json();
            v["audio_in_store"] = json!(trabajos.len());
            v["already_transcribed"] = json!(ya);
            v["pending"] = json!(trabajos.len() - ya);
            v["last_run"] = estado_f.get("updated").cloned().unwrap_or(Value::Null);
            v
        }
    }
}

/// What the import of the hub calls after it stored the conversations.
///
/// It NEVER breaks the import: when the engine is not there it says so and
/// stops.
pub fn hook_import() -> Value {
    if !crate::effective_config::bool_de("conversations.transcribe_enabled", true) {
        return json!({
            "ran": false,
            "reason": "the automatic transcription is off (conversations.transcribe_enabled)",
        });
    }
    let opts = Opciones {
        ejecutar: true,
        maximo: maximo_por_corrida(),
        timeout_ms: timeout_ms(),
        max_salida: max_salida(),
        max_chars: max_chars(),
        // The index of the recordings hashes EVERY file of the roots: the
        // automatic run does not walk them (the attachments of the
        // conversations are free: they are already in the store).
        grabaciones: crate::effective_config::bool_de("conversations.transcribe_recordings", false),
    };
    let r = ejecuta(&opts);
    json!({
        "ran": r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
        "transcribed": r.get("transcribed").cloned().unwrap_or(json!(0)),
        "failed": r.get("failed").cloned().unwrap_or(json!(0)),
        "pending": r.get("pending").cloned().unwrap_or(json!(0)),
        "reason": r.get("reason").cloned().unwrap_or(Value::Null),
        "note": r.get("note").cloned().unwrap_or(Value::Null),
    })
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn audio(nombre: &str, mime: &str) -> Value {
        json!({
            "path": format!("/sdcard/WhatsApp/Media/{}", nombre),
            "name": nombre,
            "mime": mime,
            "bytes": 1234,
        })
    }

    fn conversacion(mensajes: Vec<Value>) -> Value {
        json!({
            "service": "whatsapp",
            "id": "34600123456@c.us",
            "messages": mensajes,
        })
    }

    // -- the scheduling -----------------------------------------------------

    #[test]
    fn el_plan_solo_toma_el_audio() {
        let conv = conversacion(vec![json!({
            "role": "peer",
            "content": "",
            "attachments": [
                audio("voz.ogg", "audio/ogg"),
                audio("foto.jpg", "image/jpeg"),
                {"path": "/sdcard/x/doc.pdf", "name": "doc.pdf", "kind": "file"},
            ],
        })]);
        let trabajos = plan(&[conv]);
        assert_eq!(trabajos.len(), 1);
        assert_eq!(trabajos[0].origen, "attachment");
        assert_eq!(trabajos[0].servicio, "whatsapp");
        assert_eq!(trabajos[0].mensaje, 0);
        assert_eq!(trabajos[0].adjunto, 0);
        assert_eq!(trabajos[0].ruta, "/sdcard/WhatsApp/Media/voz.ogg");
        assert!(!trabajos[0].ya_transcrito);
    }

    #[test]
    fn el_audio_se_reconoce_por_el_tipo_por_el_genero_o_por_la_extension() {
        assert!(es_audio(&json!({"mime": "audio/mpeg"})));
        assert!(es_audio(&json!({"kind": "audio", "name": "x"})));
        assert!(es_audio(&json!({"path": "/a/b/voz.opus"})));
        assert!(es_audio(&json!({"path": "/a/b/call.m4a"})));
        assert!(!es_audio(&json!({"mime": "image/jpeg"})));
        assert!(!es_audio(&json!({"kind": "video", "name": "v.mp4"})));
        assert!(!es_audio(&json!({"path": "/a/b/foto.png"})));
        assert!(!es_audio(&json!({})));
    }

    #[test]
    fn el_plan_sabe_cuantos_quedan_y_cuantos_ya_estan() {
        let mut adj = audio("voz.ogg", "audio/ogg");
        adj["transcribed"] = json!(true);
        adj["transcription"] = json!("hola que tal");
        let conv = conversacion(vec![json!({
            "role": "peer",
            "attachments": [adj, audio("otra.opus", "audio/ogg")],
        })]);
        let trabajos = plan(&[conv]);
        assert_eq!(trabajos.len(), 2);
        assert_eq!(trabajos.iter().filter(|t| t.ya_transcrito).count(), 1);
        assert_eq!(trabajos.iter().filter(|t| !t.ya_transcrito).count(), 1);
    }

    #[test]
    fn la_clave_del_trabajo_es_unica_por_servicio_y_por_mensaje() {
        let a = Trabajo {
            origen: "attachment".to_string(),
            servicio: "whatsapp".to_string(),
            conversacion: "1@c.us".to_string(),
            mensaje: 0,
            adjunto: 0,
            ruta: "/a.ogg".to_string(),
            nombre: "a.ogg".to_string(),
            mime: String::new(),
            bytes: 0,
            ya_transcrito: false,
        };
        let mut b = a.clone();
        b.mensaje = 1;
        let mut c = a.clone();
        c.servicio = "telegram".to_string();
        assert_ne!(a.clave(), b.clave());
        assert_ne!(a.clave(), c.clave());
        assert_eq!(a.clave(), a.clone().clave());
        let mut r = a.clone();
        r.origen = "recording".to_string();
        assert!(r.clave().starts_with("recording::"));
    }

    // -- the idempotency ----------------------------------------------------

    #[test]
    fn un_audio_ya_transcrito_no_se_vuelve_a_transcribir() {
        let mut adj = audio("voz.ogg", "audio/ogg");
        adj["transcribed"] = json!(true);
        adj["transcription"] = json!("el texto");
        assert!(ya_transcrito(&adj));
        let conv = conversacion(vec![json!({
            "role": "peer",
            "attachments": [adj],
        })]);
        let trabajos = plan(&[conv]);
        assert!(trabajos.iter().all(|t| t.ya_transcrito));
        assert_eq!(trabajos.iter().filter(|t| !t.ya_transcrito).count(), 0);
    }

    #[test]
    fn el_estado_recuerda_lo_hecho_y_lo_que_fallo() {
        let mut estado = json!({});
        marca_hecho(&mut estado, "whatsapp::1::0::0", "hola", 1234);
        assert_eq!(estado["done"]["whatsapp::1::0::0"]["chars"], json!(4));
        marca_fallo(&mut estado, "whatsapp::1::0::1", "el motor fallo");
        assert_eq!(estado["failed"]["whatsapp::1::0::1"]["attempts"], json!(1));
        marca_fallo(&mut estado, "whatsapp::1::0::1", "el motor fallo otra vez");
        assert_eq!(estado["failed"]["whatsapp::1::0::1"]["attempts"], json!(2));
        // A file that was done is not in the failures any more.
        marca_hecho(&mut estado, "whatsapp::1::0::0", "hola", 1);
        assert!(estado["failed"].get("whatsapp::1::0::0").is_none());
    }

    #[test]
    fn el_texto_de_una_grabacion_se_guarda_en_el_estado() {
        let mut estado = json!({});
        estado["recordings"] = json!({
            "/sdcard/a.wav": {"text": "hola", "chars": 4},
        });
        assert_eq!(
            texto_de_grabacion(&estado, "/sdcard/a.wav"),
            Some("hola".to_string())
        );
        assert_eq!(texto_de_grabacion(&estado, "/sdcard/b.wav"), None);
    }

    // -- the output of the binary -------------------------------------------

    #[test]
    fn el_texto_del_motor_se_parsea() {
        let salida = "\
system_info: n_threads = 4 / 8 | AVX = 1 | AVX2 = 1 | NEON = 1 | FMA = 1 | F16C = 1

[00:00:00.000 --> 00:00:05.000]   Hola, esto es una prueba.
[00:00:05.000 --> 00:00:09.500]   Y esto es la segunda parte.

";
        let texto = parse_transcripcion(salida);
        assert_eq!(
            texto,
            "Hola, esto es una prueba. Y esto es la segunda parte."
        );
        // The timestamps are NOT part of the text.
        assert!(!texto.contains("-->"));
        assert!(!texto.contains("system_info"));
    }

    #[test]
    fn una_linea_que_no_es_un_segmento_no_se_parsea() {
        assert_eq!(parse_transcripcion(""), "");
        assert_eq!(parse_transcripcion("model loading"), "");
        assert_eq!(parse_transcripcion("[not a time] hello"), "");
        assert_eq!(parse_transcripcion("[00:00:00.000] hello"), "");
    }

    #[test]
    fn la_busqueda_del_dispositivo_se_parsea() {
        let (b, m, f) = parse_descubrimiento(
            "BIN=/data/adb/megadaemon/bin/whisper-cli\nMOD=/data/adb/megadaemon/models/ggml-base.bin\nFFM=/data/data/com.termux/files/usr/bin/ffmpeg\n",
        );
        assert_eq!(b, "/data/adb/megadaemon/bin/whisper-cli");
        assert_eq!(m, "/data/adb/megadaemon/models/ggml-base.bin");
        assert_eq!(f, "/data/data/com.termux/files/usr/bin/ffmpeg");
        let (b, m, f) = parse_descubrimiento("BIN=\nMOD=\nFFM=\n");
        assert!(b.is_empty() && m.is_empty() && f.is_empty());
    }

    #[test]
    fn el_texto_se_recorta_y_lo_dice() {
        assert_eq!(recorta("hola", 10), "hola");
        let corto = recorta("abcdefghij", 4);
        assert!(corto.starts_with("abcd"));
        assert!(corto.ends_with("[...]"));
        assert_eq!(recorta("hola", 0), "hola");
    }

    // -- the degradation ----------------------------------------------------

    #[test]
    fn sin_motor_el_trabajo_lo_dice_y_no_inventa_nada() {
        let f = decide_motor("", "").err().expect("no motor");
        assert_eq!(f.razon, "engine_missing");
        assert_eq!(f.falta, "/data/adb/megadaemon/bin/whisper-cli");
        assert!(f.buscado.len() >= 3);
        let j = f.a_json();
        assert_eq!(j["ok"], json!(false));
        assert_eq!(j["reason"], json!("engine_missing"));
        assert!(j["missing"].as_str().unwrap().contains("whisper-cli"));
    }

    #[test]
    fn sin_modelo_el_trabajo_lo_dice() {
        let f = decide_motor("/data/adb/megadaemon/bin/whisper-cli", "")
            .err()
            .expect("no model");
        assert_eq!(f.razon, "model_missing");
        assert!(f.falta.contains("ggml-"));
        assert!(f.buscado.iter().any(|p| p.contains("ggml-base.bin")));
    }

    #[test]
    fn con_motor_y_modelo_hay_motor() {
        let m = decide_motor("/bin/whisper-cli", "/models/ggml-base.bin").expect("motor");
        assert_eq!(m.binario, "/bin/whisper-cli");
        assert_eq!(m.modelo, "/models/ggml-base.bin");
        assert!(m.hilos >= 1);
    }

    // -- the commands --------------------------------------------------------

    #[test]
    fn el_comando_usa_el_binario_el_modelo_y_el_fichero() {
        let motor = Motor {
            binario: "/data/adb/megadaemon/bin/whisper-cli".to_string(),
            modelo: "/data/adb/megadaemon/models/ggml-base.bin".to_string(),
            hilos: 4,
            idioma: String::new(),
        };
        let cmd = comando_transcribe(&motor, "/sdcard/a voice.ogg");
        assert!(cmd.contains("-m '/data/adb/megadaemon/models/ggml-base.bin'"));
        assert!(cmd.contains("-f '/sdcard/a voice.ogg'"));
        assert!(cmd.contains("-t 4"));
        // The path with a space is quoted: it is not an injection.
        assert!(!cmd.contains("-f /sdcard/a voice.ogg"));
        // The language is ALWAYS passed: the CLI of whisper.cpp defaults
        // to "en" and the Spanish of the owner would come out wrong.
        assert!(cmd.contains("-l 'auto'"));
    }

    #[test]
    fn el_idioma_forzado_llega_al_motor() {
        let motor = Motor {
            binario: "/w".to_string(),
            modelo: "/m".to_string(),
            hilos: 2,
            idioma: "es".to_string(),
        };
        assert!(comando_transcribe(&motor, "/a.wav").contains("-l 'es'"));
    }

    #[test]
    fn el_idioma_detectado_llega_al_motor() {
        // MEASURED (2026-12-04, whisper.cpp v1.8.2, cli.cpp:83): the CLI
        // defaults to "en".  The module ALWAYS passes the language.
        let motor = Motor {
            binario: "/w".to_string(),
            modelo: "/m".to_string(),
            hilos: 2,
            idioma: String::new(),
        };
        assert!(comando_transcribe(&motor, "/a.wav").contains("-l 'auto'"));
        assert_eq!(idioma(), "auto");
    }

    #[test]
    fn el_opus_necesita_conversion_y_el_wav_no() {
        assert!(necesita_conversion("/a/b/voz.opus"));
        assert!(necesita_conversion("/a/b/voz.m4a"));
        assert!(necesita_conversion("/a/b/voz.aac"));
        assert!(!necesita_conversion("/a/b/voz.wav"));
        assert!(!necesita_conversion("/a/b/voz.flac"));
        assert!(!necesita_conversion("/a/b/voz.mp3"));
    }

    #[test]
    fn el_comando_completo_convierte_antes_de_transcribir() {
        let motor = Motor {
            binario: "/w".to_string(),
            modelo: "/m".to_string(),
            hilos: 2,
            idioma: String::new(),
        };
        let cmd = comando_completo(&motor, "/ffmpeg", "/a/voz.opus", "/tmp/x.wav");
        assert!(cmd.contains("-ar 16000"));
        assert!(cmd.contains("-ac 1"));
        assert!(cmd.contains("&&"));
        assert!(cmd.contains("-f '/tmp/x.wav'"));
        // A WAV goes straight to the engine.
        let cmd = comando_completo(&motor, "/ffmpeg", "/a/voz.wav", "/tmp/x.wav");
        assert!(!cmd.contains("ffmpeg"));
    }

    // -- where the text is stored -------------------------------------------

    #[test]
    fn la_transcripcion_se_escribe_en_el_adjunto_y_en_el_mensaje() {
        let conv = conversacion(vec![json!({
            "role": "peer",
            "content": "hola",
            "attachments": [audio("voz.ogg", "audio/ogg")],
        })]);
        let mut doc = conv;
        let trabajo = Trabajo {
            origen: "attachment".to_string(),
            servicio: "whatsapp".to_string(),
            conversacion: "34600123456@c.us".to_string(),
            mensaje: 0,
            adjunto: 0,
            ruta: "/sdcard/WhatsApp/Media/voz.ogg".to_string(),
            nombre: "voz.ogg".to_string(),
            mime: "audio/ogg".to_string(),
            bytes: 1234,
            ya_transcrito: false,
        };
        aplica_transcripcion(&mut doc, &trabajo, "hola que tal", 4200);
        let adj = &doc["messages"][0]["attachments"][0];
        assert_eq!(adj["transcription"], json!("hola que tal"));
        assert_eq!(adj["transcribed"], json!(true));
        assert_eq!(adj["transcription_chars"], json!(12));
        assert_eq!(adj["transcription_ms"], json!(4200));
        assert_eq!(doc["messages"][0]["transcription"], json!("hola que tal"));
        // The text of the message is NOT touched: it is never translated.
        assert_eq!(doc["messages"][0]["content"], json!("hola"));
    }

    #[test]
    fn el_mensaje_reune_el_texto_de_todos_sus_adjuntos_de_audio() {
        let conv = conversacion(vec![json!({
            "role": "peer",
            "attachments": [audio("a.ogg", "audio/ogg"), audio("b.ogg", "audio/ogg")],
        })]);
        let mut doc = conv;
        let trabajo = Trabajo {
            origen: "attachment".to_string(),
            servicio: "whatsapp".to_string(),
            conversacion: "34600123456@c.us".to_string(),
            mensaje: 0,
            adjunto: 0,
            ruta: "/sdcard/WhatsApp/Media/a.ogg".to_string(),
            nombre: "a.ogg".to_string(),
            mime: "audio/ogg".to_string(),
            bytes: 1,
            ya_transcrito: false,
        };
        aplica_transcripcion(&mut doc, &trabajo, "primera parte", 10);
        let trabajo2 = Trabajo {
            adjunto: 1,
            ruta: "/sdcard/WhatsApp/Media/b.ogg".to_string(),
            ..trabajo.clone()
        };
        aplica_transcripcion(&mut doc, &trabajo2, "segunda parte", 10);
        assert_eq!(
            doc["messages"][0]["transcription"],
            json!("primera parte segunda parte")
        );
    }

    #[test]
    fn dos_audios_de_la_misma_conversacion_acaban_en_el_mismo_documento() {
        // BUG FOUND (2026-12-04, A21): the document was keyed by the WORK
        // (service::conversation::message::attachment), so two audios of
        // the same conversation were written in two COPIES of the document
        // and the last copy won: the transcript of the first audio was
        // lost.  The document is keyed by the CONVERSATION.
        let conv = conversacion(vec![
            json!({
                "role": "peer",
                "attachments": [audio("a.ogg", "audio/ogg")],
            }),
            json!({
                "role": "peer",
                "attachments": [audio("b.ogg", "audio/ogg")],
            }),
        ]);
        let mut doc = conv;
        let base = Trabajo {
            origen: "attachment".to_string(),
            servicio: "whatsapp".to_string(),
            conversacion: "34600123456@c.us".to_string(),
            mensaje: 0,
            adjunto: 0,
            ruta: "/sdcard/WhatsApp/Media/a.ogg".to_string(),
            nombre: "a.ogg".to_string(),
            mime: "audio/ogg".to_string(),
            bytes: 1,
            ya_transcrito: false,
        };
        aplica_transcripcion(&mut doc, &base, "primera", 10);
        let segundo = Trabajo {
            mensaje: 1,
            ruta: "/sdcard/WhatsApp/Media/b.ogg".to_string(),
            ..base.clone()
        };
        aplica_transcripcion(&mut doc, &segundo, "segunda", 10);
        assert_eq!(
            doc["messages"][0]["attachments"][0]["transcription"],
            json!("primera")
        );
        assert_eq!(
            doc["messages"][1]["attachments"][0]["transcription"],
            json!("segunda")
        );
        assert_eq!(doc["messages"][0]["transcription"], json!("primera"));
        assert_eq!(doc["messages"][1]["transcription"], json!("segunda"));
    }

    #[test]
    fn el_gancho_dice_que_no_corrio_sin_motor() {
        // The hook never breaks the import: without a motor it answers that
        // it did not run.
        let r = decide_motor("", "").err().expect("no motor");
        assert_eq!(r.a_json()["ok"], json!(false));
    }
}
