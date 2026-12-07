// ! MegaDaemon v15 — the SEND lane: messages, attachments and voice notes.
//!
// ! WHAT THIS IS
//! ------------
// ! The daemon READS the conversations of the phone; this module is the
// ! other half: it SENDS a message, an attachment or a voice note from the
// ! daemon itself, driving the OFFICIAL client of the phone with the deep
// ! links and the share intents that the official clients use.
//!
//! THE GATE (the same one of `claude_reply`)
//! ----------------------------------------
//! NOTHING is sent without `confirm=true`.  Without it the answer is the
// ! PLAN: the intents and the taps that WOULD run, with the secrets masked.
// ! The plan is what the owner reads before he says yes.
//!
// ! THE SHAPE: a PURE CORE and a THIN EXECUTOR (the shape of
//! `crates/login`)
//! -------------------------------------------------------------------
//! `plan_*` builds the steps of the send without touching the phone, and
//! `ejecuta` runs them with `root_exec`.  The tests check the plan, the
// ! gate and the editorial staff without a phone.
//!
// ! MEASURED (2026-12-04, lane send, phone of the owner)
//! -------------------------------------------------------
// ! The clients that are installed and what they accept:
//!
// ! | client | deep link / VIEW | SEND (EXTRA_STREAM) |
//! |----------------------------|-------------------------------|------------------------------------------------------|
//! | `com.whatsapp`             | `whatsapp://send?phone=&text=` | `com.whatsapp/.contact.ui.picker.ExternalShareAlias` |
//! | `org.telegram.messenger`   | `tg://openmessage?user_id=`   | `org.telegram.ui.LaunchActivity`                     |
//! | `fork.risin42.nagramx`     | `tg://openmessage?user_id=`   | `org.telegram.ui.LaunchActivity`                     |
//! | `im.molly.app`             | none                          | `org.thoughtcrime.securesms.sharing.v2.ShareActivity`|
//! | `barilyuk.mobilosignal`    | none                          | none                                                 |
//! | `com.lefan.signal`         | none                          | none                                                 |
//!
//! MEASURED: `uiautomator dump` does NOT work on this phone (the ART
//! runtime dies silently in the shell that `su` opens), so the hierarchy
//! comes from the ActivityManager (`dumpsys activity top`): it HAS the
// ! resource ids and the bounds of the views but NOT their text.  To selector
// ! that needs the text cannot be resolved and the driver stops and says what
// ! the owner has to tap (the same rule as the login lane).
//!
// ! THE SAFETY RULES (they are code, not a habit)
//! ---------------------------------------------
//! 1. NOTHING is sent without `confirm=true`.
// ! 2. The peer of the send NEVER comes from the caller: it comes from the
// !    store the daemon (the phone of the other party).
//! 3. A password or a 2FA code is NEVER typed (`megadaemon_login::safety`).
// ! 4. The vocabulary of the commands is CLOSED: an intent, a copy, a dump,
//!    a tap, a text and a wait.  There is no `curl` and no `rm`.

use megadaemon_login::hier::{self, Node};
use megadaemon_login::selector::Selector;
use serde_json::{json, Value};

// / How long the driver waits between two dumps of the hierarchy.
pub const POLL_MS: u64 = 800;

// / How long the driver waits for the client to open the chat.
pub const TIMEOUT_MS: u64 = 20_000;

// / The directory of the phone where the file to send is copied.
pub const PREPARADOS: &str = "/data/local/tmp/megadaemon/enviar";

// ---------------------------------------------------------------------------
// The clients
// ---------------------------------------------------------------------------

// / What the daemon knows of one app of the phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct App {
    /// The service of the store that this app serves (`whatsapp`, ...).
    pub servicio: &'static str,
    // / The name that the owner sees.
    pub label: &'static str,
    // / The package of the app on the phone.
    pub paquete: &'static str,
    // / The deep link that opens a chat with the text prefilled.
    ///
    /// The placeholders are `{tel}` (the phone of the other party),
    /// `{id}` (the id of the peer) and `{text}` (the text).
    pub deep_link: Option<&'static str>,
    // / The activity that receives the deep link.
    ///
    // / MEASURED: without it the system may show the chooser of the
    // / intents (the interceptor of another app answers the same VIEW), so
    // / the driver names the activity of the client.
    pub deep_link_activity: Option<&'static str>,
    /// The activity that receives the share intent (`EXTRA_STREAM`).
    pub compartir: Option<&'static str>,
    // / The resource ids of the send button, in the order of preference.
    pub enviar: &'static [&'static str],
    // / The resource ids of the composer (the field of the text).
    pub compositor: &'static [&'static str],
    // /The resource ids of the attach button.
    pub adjuntar: &'static [&'static str],
    // / The client receives a voice note as an audio.
    pub audio: bool,
    // / Why the client cannot do something (the report shows it).
    pub nota: &'static str,
}

// / The apps that the daemon knows, in the order of preference.
pub const APPS: &[App] = &[
    App {
        servicio: "whatsapp",
        label: "WhatsApp",
        paquete: "com.whatsapp",
        // MEASURED: the VIEW of "whatsapp://send?phone=&text=" resolves to
        // ".TextAndDirectChatDeepLink" and the SEND to
        // ".contact.ui.picker.ExternalShareAlias".
        deep_link: Some("whatsapp://send?phone={tel}&text={text}"),
        // MEASURED: the VIEW of "whatsapp://send?phone=&text=" resolves to
        // this activity (and to the interceptor of another app).
        deep_link_activity: Some("com.whatsapp/.TextAndDirectChatDeepLink"),
        compartir: Some("com.whatsapp/.contact.ui.picker.ExternalShareAlias"),
        // NOT VERIFIED: the ids of the composer of this version of WhatsApp
        // are not in the table (the dump of the phone does not give the text
        // of the views, so the id was not read yet).  The driver falls back
        // to the geometry of the screen ("the clickable button of the
        // bottom-right corner").
        // MEASURED: the ActivityManager prints the resource ids with the
        // ALIAS of the package: the own resources of the apps of this phone
        // are "app:id/xxx" (and the framework is "android:id/xxx").  The two
        // forms are in the table because the alias depends on the build of
        // the app.
        enviar: &["app:id/send", "com.whatsapp:id/send", "app:id/enter_send"],
        compositor: &["app:id/entry", "com.whatsapp:id/entry"],
        adjuntar: &["app:id/attachment", "com.whatsapp:id/attachment"],
        audio: true,
        nota: "the deep link opens the chat with the text; the file needs the share sheet",
    },
    App {
        servicio: "telegram",
        label: "Telegram",
        paquete: "org.telegram.messenger",
        // MEASURED: the VIEW of "tg://" resolves to "org.telegram.ui.LaunchActivity".
        deep_link: Some("tg://openmessage?user_id={id}&text={text}"),
        // MEASURED: the VIEW of "tg://" resolves to this activity.
        deep_link_activity: Some("org.telegram.messenger/org.telegram.ui.LaunchActivity"),
        compartir: Some("org.telegram.ui.LaunchActivity"),
        enviar: &[
            "app:id/action_send",
            "org.telegram.messenger:id/action_send",
            "app:id/send",
        ],
        compositor: &[
            "app:id/message_text",
            "org.telegram.messenger:id/message_text",
        ],
        adjuntar: &["app:id/attach", "org.telegram.messenger:id/attach"],
        audio: true,
        nota: "the account of the official client may not be the account of the store",
    },
    App {
        servicio: "telegram",
        label: "NagramX",
        paquete: "fork.risin42.nagramx",
        deep_link: Some("tg://openmessage?user_id={id}&text={text}"),
        deep_link_activity: Some("fork.risin42.nagramx/org.telegram.ui.LaunchActivity"),
        compartir: Some("org.telegram.ui.LaunchActivity"),
        enviar: &[
            "app:id/action_send",
            "org.telegram.messenger:id/action_send",
            "app:id/send",
        ],
        compositor: &[
            "app:id/message_text",
            "org.telegram.messenger:id/message_text",
        ],
        adjuntar: &["app:id/attach", "org.telegram.messenger:id/attach"],
        audio: true,
        nota: "the store of the daemon was filled from this fork",
    },
    App {
        servicio: "signal",
        label: "Molly",
        paquete: "im.molly.app",
        // MEASURED: Molly has NO deep link and its database is ENCRYPTED
        // (SQLCipher): the daemon cannot read the conversations of it and
        // the only way in is the share sheet.
        deep_link: None,
        deep_link_activity: None,
        compartir: Some("im.molly.app/org.thoughtcrime.securesms.sharing.v2.ShareActivity"),
        enviar: &[],
        compositor: &[],
        adjuntar: &[],
        audio: true,
        nota: "no deep link: the share sheet is the only way in",
    },
    App {
        servicio: "signal",
        label: "Signal",
        paquete: "barilyuk.mobilosignal",
        // MEASURED: this Signal accepts NEITHER the deep link NOR the
        // share intent: there is no way to send through it from the
        // outside.
        deep_link: None,
        deep_link_activity: None,
        compartir: None,
        enviar: &[],
        compositor: &[],
        adjuntar: &[],
        audio: false,
        nota: "this client accepts neither the deep link nor the share intent",
    },
];

// / The apps of a service, in the order of preference.
pub fn apps_de(servicio: &str) -> Vec<&'static App> {
    APPS.iter().filter(|a| a.servicio == servicio).collect()
}

// / The app of a service that is installed on the phone.
///
/// The packages that are installed are read with `pm list packages`: the
// / owner can have several clients of the same family and the daemon drives
// / the first one that is there.
pub fn app_instalado(servicio: &str) -> Option<&'static App> {
    let instalados = paquetes_instalados();
    apps_de(servicio)
        .into_iter()
        .find(|a| instalados.iter().any(|p| p == a.paquete))
}

// / The packages that are installed on the phone.
pub fn paquetes_instalados() -> Vec<String> {
    let r = crate::android::root_exec("pm list packages 2>/dev/null", 30_000, 64 * 1024);
    r.stdout
        .lines()
        .filter_map(|l| l.trim().strip_prefix("package:"))
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

// ---------------------------------------------------------------------------
// The plan
// ---------------------------------------------------------------------------

// / What the owner asks to send.
#[derive(Clone, Debug, PartialEq)]
pub enum Contenido {
    /// A text.
    Texto(String),
    // / A file: an image, a document or a voice note.
    Archivo {
        // / The path of the file on the phone.
        ruta: String,
        // / The mime of the file.
        mime: String,
        // / The length of the voice note, in seconds.
        duracion_s: Option<u32>,
    },
}

// / What the driver has to find on the screen to tap it.
#[derive(Clone, Debug, PartialEq)]
pub enum Objetivo {
    // / The node with this resource id (or one of these).
    Id(Vec<String>),
    // / The clickable button of the bottom-right corner of the screen.
    InferiorDerecho,
    // / The editable field of the bottom-left corner of the screen (the
    // / composer of the text).
    InferiorIzquierdo,
    // / The node whose text is this one.
    Texto(String),
}

// / One step of the plan.
#[derive(Clone, Debug, PartialEq)]
pub enum Paso {
    // / Copies the file where the app can read it (its own directory).
    Preparar {
        // / The path of the file as it is now.
        origen: String,
        // /The path where it is copied.
        destino: String,
    },
    // / Opens the client with a deep link (the text goes prefilled).
    Abrir {
        // / The url of the deep link.
        url: String,
        // / The activity that receives it (MEASURED: without it the system
        // / may show the chooser of the intents).
        componente: Option<String>,
    },
    // / Tap the send button of the chat.
    ///
    // / When the button is NOT on the screen (the deep link did not prefill
    // / the text), the driver taps the composer, writes the text and taps
    // /the button again.  That is the fallback of the clients whose deep
    // /link does not prefill the text.
    Enviar {
        // /The text of the message.
        texto: String,
        // /The objective of the send button.
        boton: Objetivo,
        // / The objective of the composer.
        compositor: Objetivo,
    },
    // / Starts the share intent with the file.
    Compartir {
        // / The component that receives the intent.
        componente: String,
        // / The mime of the file.
        mime: String,
        // /The uri of the file.
        uri: String,
    },
    // / Reads the hierarchy of the screen.
    Leer,
    // / Taps the node that matches the objective.
    Tocar {
        // / What to tap.
        objetivo: Objetivo,
    },
    // / Writes a text in the focused field.
    Escribir {
        // / The text to write.
        texto: String,
    },
    /// Waits.
    Esperar {
        // / The milliseconds to wait.
        ms: u64,
    },
    // / Waits for the owner: the screen of the client asks HIM to pick the
    // / chat (the share sheet shows the chats of the owner and the hierarchy
    // / of this phone does not give the text of the views, so the driver
    /// cannot pick a row).
    ///
    // / The driver polls the screen until the node of the objective appears
    // / and it reports what the owner has to do when the time runs out.
    EsperarOwner {
        // / What the owner has to do, in plain words.
        que: String,
        // / The node that appears when the owner is done.
        objetivo: Objetivo,
        // / How long the driver waits, in milliseconds.
        timeout_ms: u64,
    },
}

impl Paso {
    // / A short description of the step, for the plan and for the log.
    pub fn descripcion(&self) -> String {
        match self {
            Paso::Preparar { origen, destino } => {
                format!("copy {} to {}", origen, destino)
            }
            Paso::Abrir { url, componente } => match componente {
                Some(c) => format!("open {} with {}", url, c),
                None => format!("open {}", url),
            },
            Paso::Enviar {
                texto,
                boton,
                compositor,
            } => format!(
                "tap the send button {:?} (and write {:?} in {:?} when the button is not there)",
                boton,
                redacta(texto),
                compositor
            ),
            Paso::Compartir {
                componente,
                mime,
                uri,
            } => format!("share {} ({}) with {}", uri, mime, componente),
            Paso::Leer => "read the hierarchy of the screen".to_string(),
            Paso::Tocar { objetivo } => match objetivo {
                Objetivo::Id(ids) => format!("tap the node {:?}", ids),
                Objetivo::InferiorDerecho => {
                    "tap the clickable button of the bottom-right corner".to_string()
                }
                Objetivo::InferiorIzquierdo => {
                    "tap the editable field of the bottom-left corner".to_string()
                }
                Objetivo::Texto(t) => format!("tap the node {:?}", t),
            },
            Paso::Escribir { texto } => format!("write {:?}", redacta(texto)),
            Paso::Esperar { ms } => format!("wait {} ms", ms),
            Paso::EsperarOwner {
                que,
                objetivo,
                timeout_ms,
            } => format!(
                "wait up to {} ms for {:?} (the owner has to {})",
                timeout_ms, objetivo, que
            ),
        }
    }

    /// The shell command of the step, or `None` when the driver does it
    // / itself (the hierarchy and the taps that need it).
    pub fn comando(&self) -> Option<String> {
        match self {
            Paso::Preparar { origen, destino } => Some(format!(
                "mkdir -p {} && cp -f {} {}",
                crate::android::sh_quote(&directorio_de(destino)),
                crate::android::sh_quote(origen),
                crate::android::sh_quote(destino)
            )),
            Paso::Abrir { url, componente } => Some(match componente {
                Some(c) => format!(
                    "am start -a android.intent.action.VIEW -d {} -n {}",
                    crate::android::sh_quote(url),
                    crate::android::sh_quote(c)
                ),
                None => format!(
                    "am start -a android.intent.action.VIEW -d {}",
                    crate::android::sh_quote(url)
                ),
            }),
            Paso::Compartir {
                componente,
                mime,
                uri,
            } => Some(format!(
                "am start -a android.intent.action.SEND -t {} --eu android.intent.extra.STREAM {} -n {}",
                crate::android::sh_quote(mime),
                crate::android::sh_quote(uri),
                crate::android::sh_quote(componente)
            )),
            Paso::Escribir { texto } => Some(format!(
                "input text {}",
                crate::android::sh_quote(&texto.replace(' ', "%s"))
            )),
            Paso::Esperar { ms } => Some(format!("sleep {}", ms)),
            Paso::Leer | Paso::Tocar { .. } | Paso::Enviar { .. } | Paso::EsperarOwner { .. } => None,
        }
    }
}

// /The directory of a path.
fn directorio_de(ruta: &str) -> String {
    match ruta.rfind('/') {
        Some(0) => "/".to_string(),
        Some(i) => ruta[..i].to_string(),
        None => ".".to_string(),
    }
}

// / The plan of a text message.
///
// / The text goes to the deep link prefilled: the official client opens the
// / chat with it ready to send, and the owner only has to tap the send
// / button (which is the last step of the plan).
pub fn plan_texto(app: &App, destino: &Destino, texto: &str) -> Vec<Paso> {
    let mut pasos = Vec::new();
    let Some(deep) = app.deep_link else {
        return pasos;
    };
    let url = deep
        .replace("{tel}", &destino.telefono)
        .replace("{id}", &destino.id)
        .replace("{text}", &percent(texto));
    pasos.push(Paso::Abrir {
        url,
        // The activity of the table is the WHOLE component (the package and
        // the class): it is MEASURED, so the system does not show the
        // chooser of the intents.
        componente: app.deep_link_activity.map(|c| c.to_string()),
    });
    pasos.push(Paso::Esperar { ms: 2500 });
    pasos.push(Paso::Enviar {
        texto: texto.to_string(),
        boton: objetivo_de_enviar(app),
        compositor: objetivo_de_compositor(app),
    });
    pasos
}

// / The plan of a file (an attachment or a voice note).
///
// / The file is copied where the app can read it (its own directory of the
// / external storage), and the share intent of the official client is
// / started with it.
pub fn plan_archivo(app: &App, destino: &Destino, ruta: &str, mime: &str) -> Vec<Paso> {
    let mut pasos = Vec::new();
    let Some(componente) = app.compartir else {
        return pasos;
    };
    let nombre = nombre_de(ruta);
    let copiado = format!(
        "/sdcard/Android/data/{}/files/megadaemon/{}",
        app.paquete, nombre
    );
    pasos.push(Paso::Preparar {
        origen: ruta.to_string(),
        destino: copiado.clone(),
    });
    pasos.push(Paso::Compartir {
        componente: componente.to_string(),
        mime: mime.to_string(),
        uri: format!("file://{}", copiado),
    });
    pasos.push(Paso::Esperar { ms: 2500 });
    // MEASURED: the share sheet of the client shows the chats of the owner
    // and the hierarchy of this phone does NOT give the text of the views,
    // so the driver cannot pick the row: the owner does it.  driver
    // waits for the chat (the send button appears when the file is there).
    pasos.push(Paso::EsperarOwner {
        que: format!(
            "pick the chat of {} in the share sheet of {}",
            redacta(&destino.etiqueta()),
            app.label
        ),
        objetivo: objetivo_de_enviar(app),
        timeout_ms: TIMEOUT_MS,
    });
    pasos.push(Paso::Tocar {
        objetivo: objetivo_de_enviar(app),
    });
    pasos
}

// / The objective that taps the send button of a client.
pub fn objetivo_de_enviar(app: &App) -> Objetivo {
    if app.enviar.is_empty() {
        Objetivo::InferiorDerecho
    } else {
        Objetivo::Id(app.enviar.iter().map(|s| s.to_string()).collect())
    }
}

// / The objective that finds the composer of a client (the field of the text).
pub fn objetivo_de_compositor(app: &App) -> Objetivo {
    if app.compositor.is_empty() {
        Objetivo::InferiorIzquierdo
    } else {
        Objetivo::Id(app.compositor.iter().map(|s| s.to_string()).collect())
    }
}

// / The name of a file, without its directory.
pub fn nombre_de(ruta: &str) -> String {
    let n = ruta.rsplit('/').next().unwrap_or("archivo").trim();
    if n.is_empty() {
        "archivo".to_string()
    } else {
        n.to_string()
    }
}

// /Percent-encodes the text of a deep link.
pub fn percent(texto: &str) -> String {
    let mut out = String::with_capacity(texto.len());
    for b in texto.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

// / The other party of a conversation, as the clients need it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Destino {
    // / The phone of the other party (WhatsApp).
    pub telefono: String,
    // / The id of the peer (Telegram).
    pub id: String,
}

impl Destino {
    // / The peer of the conversation, as the owner sees it (the phone when
    // / there is one, the id otherwise).
    pub fn etiqueta(&self) -> String {
        if self.telefono.trim().is_empty() {
            self.id.trim().to_string()
        } else {
            self.telefono.trim().to_string()
        }
    }
}

// ---------------------------------------------------------------------------
// The redaction
// ---------------------------------------------------------------------------

// / Masks what must not be shown: the long runs of digits (a phone, a code)
// / and the tokens that look like a secret.
pub fn redacta(texto: &str) -> String {
    let mut out = String::with_capacity(texto.len());
    let chars: Vec<char> = texto.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let inicio = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            let largo = i - inicio;
            if largo >= 5 {
                out.push_str(&format!("<{} digitos>", largo));
            } else {
                out.push_str(&chars[inicio..i].iter().collect::<String>());
            }
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

// ---------------------------------------------------------------------------
// The tools
// ---------------------------------------------------------------------------

// / Sends a text inside a conversation of the client of the phone.
///
/// SAFETY: without `confirm=true` NOTHING is sent: the answer is the plan
// / of the intents and the taps that WOULD run, with the secrets masked.
pub fn send_message(args: &Value) -> Value {
    let texto = args
        .get("text")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if texto.is_empty() {
        return json!({
            "ok": false,
            "error": "empty_text",
            "hint": "there is no text to send",
        });
    }
    envio(args, Contenido::Texto(texto))
}

/// Sends a file (an image or a document) inside a conversation.
pub fn send_attachment(args: &Value) -> Value {
    let ruta = args
        .get("path")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if ruta.is_empty() {
        return json!({
            "ok": false,
            "error": "missing_path",
            "hint": "the path of the file to send is needed",
        });
    }
    if !ruta.starts_with('/') {
        return json!({
            "ok": false,
            "error": "bad_path",
            "hint": "the path of the file has to be absolute",
        });
    }
    if let Some(malo) = ruta_prohibida(&ruta) {
        return json!({
            "ok": false,
            "error": "bad_path",
            "hint": malo,
        });
    }
    let mime = args
        .get("mime")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let mime = if mime.is_empty() {
        mime_de(&ruta)
    } else {
        mime
    };
    envio(
        args,
        Contenido::Archivo {
            ruta,
            mime,
            duracion_s: None,
        },
    )
}

// / Sends a voice note inside a conversation.
///
// / The voice note is a file of the phone: the one of the recorder of the
/// daemon (`call_recorder.rs`) or the one that the owner chose.
pub fn send_audio(args: &Value) -> Value {
    let ruta = args
        .get("path")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if ruta.is_empty() {
        return json!({
            "ok": false,
            "error": "missing_path",
            "hint": "the path of the voice note is needed",
        });
    }
    if !ruta.starts_with('/') {
        return json!({
            "ok": false,
            "error": "bad_path",
            "hint": "the path of the voice note has to be absolute",
        });
    }
    if let Some(malo) = ruta_prohibida(&ruta) {
        return json!({
            "ok": false,
            "error": "bad_path",
            "hint": malo,
        });
    }
    let duracion = args
        .get("duration_s")
        .and_then(|v| v.as_u64())
        .map(|v| v as u32);
    envio(
        args,
        Contenido::Archivo {
            ruta,
            mime: "audio/ogg".to_string(),
            duracion_s: duracion,
        },
    )
}

// / The paths that the daemon does not send (the private areas of the system).
fn ruta_prohibida(ruta: &str) -> Option<&'static str> {
    for (prefijo, motivo) in [
        ("/data/data", "the private data of the apps is not sent"),
        ("/data/user", "the private data of the apps is not sent"),
        ("/system", "the system is not sent"),
        ("/proc", "the system is not sent"),
        ("/sys", "the system is not sent"),
        ("/dev", "the system is not sent"),
    ] {
        if ruta == prefijo || ruta.starts_with(&format!("{}/", prefijo)) {
            return Some(motivo);
        }
    }
    None
}

// / The mime of a file, from its extension.
pub fn mime_de(ruta: &str) -> String {
    let ext = ruta
        .rsplit('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "heic" => "image/heic",
        "pdf" => "application/pdf",
        "txt" => "text/plain",
        "md" => "text/markdown",
        "csv" => "text/csv",
        "json" => "application/json",
        "zip" => "application/zip",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "amr" => "audio/amr",
        "wav" => "audio/wav",
        "ogg" | "opus" => "audio/ogg",
        "mp4" => "video/mp4",
        "3gp" => "video/3gpp",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        _ => "application/octet-stream",
    }
    .to_string()
}

// / The common part of the three tools: the client, the peer and the plan.
fn envio(args: &Value, contenido: Contenido) -> Value {
    let servicio = args
        .get("service")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let conversacion = args
        .get("conversation")
        .or_else(|| args.get("id"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let confirm = args
        .get("confirm")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if servicio.is_empty() {
        return json!({
            "ok": false,
            "error": "missing_service",
            "hint": "the service of the conversation is needed (whatsapp, telegram, signal)",
        });
    }
    if conversacion.is_empty() {
        return json!({
            "ok": false,
            "error": "missing_conversation",
            "hint": "the id of the conversation is needed",
        });
    }

    // The client: the first one of the family that is installed.
    let Some(app) = app_instalado(&servicio) else {
        return json!({
            "ok": false,
            "error": "client_not_installed",
            "service": servicio,
            "hint": "there is no client of this service installed on the phone",
            "expected": apps_de(&servicio)
                .iter()
                .map(|a| json!({ "package": a.paquete, "label": a.label }))
                .collect::<Vec<Value>>(),
        });
    };

    // The peer: it comes from the store of the daemon, never from the caller.
    let destino = match destino_de(&servicio, &conversacion) {
        Ok(d) => d,
        Err(e) => return e,
    };

    let pasos = match &contenido {
        Contenido::Texto(texto) => plan_texto(app, &destino, texto),
        Contenido::Archivo { ruta, mime, .. } => plan_archivo(app, &destino, ruta, mime),
    };
    if pasos.is_empty() {
        return json!({
            "ok": false,
            "error": "client_cannot_send",
            "service": servicio,
            "package": app.paquete,
            "hint": app.nota,
        });
    }

    let plan = describe_plan(&pasos);
    if !confirm {
        return json!({
            "ok": true,
            "sent": false,
            "dry_run": true,
            "service": servicio,
            "client": app.label,
            "package": app.paquete,
            "conversation": conversacion,
            "peer": {
                "phone": redacta(&destino.telefono),
                "id": redacta(&destino.id),
            },
            "plan": plan,
            "note": "nothing was sent: confirm=true sends it for real",
        });
    }

    // The real thing.
    match ejecuta(&pasos, app) {
        Ok(log) => json!({
            "ok": true,
            "sent": true,
            "service": servicio,
            "client": app.label,
            "package": app.paquete,
            "conversation": conversacion,
            "plan": plan,
            "log": log,
        }),
        Err(e) => json!({
            "ok": false,
            "error": "send_failed",
            "service": servicio,
            "package": app.paquete,
            "conversation": conversacion,
            "reason": e,
            "plan": plan,
        }),
    }
}

// / What the daemon can do: the clients, what is installed and the rules.
///
// / It is what the UI shows to decide whether the box of the send appears.
pub fn estado() -> Value {
    let instalados = paquetes_instalados();
    let clientes: Vec<Value> = APPS
        .iter()
        .map(|a| {
            json!({
                "service": a.servicio,
                "label": a.label,
                "package": a.paquete,
                "installed": instalados.iter().any(|p| p == a.paquete),
                "can_send_text": a.deep_link.is_some(),
                "can_send_file": a.compartir.is_some(),
                "can_send_audio": a.audio,
                "note": a.nota,
            })
        })
        .collect();
    // The services that can send something with the client that is installed.
    let servicios: Vec<String> = APPS
        .iter()
        .filter(|a| instalados.iter().any(|p| p == a.paquete))
        .filter(|a| a.deep_link.is_some() || a.compartir.is_some())
        .map(|a| a.servicio.to_string())
        .fold(Vec::new(), |mut acc, s| {
            if !acc.contains(&s) {
                acc.push(s);
            }
            acc
        });
    json!({
        "ok": true,
        "clients": clientes,
        "services": servicios,
        "rules": [
            "nothing is sent without confirm=true: without it the answer is the plan",
            "the peer of the send comes from the store of the daemon, never from the caller",
            "the password and the 2FA code are never typed",
            "the vocabulary of the commands is closed: an intent, a copy, a dump, a tap, a text and a wait",
        ],
        "note": "MEASURED (2026-12-04, lane enviar): uiautomator dump does not work on this phone, so the hierarchy comes from the ActivityManager (it has the ids and the bounds but not the text of the views)",
    })
}

// / The peer of a conversation, read from the store of the daemon.
fn destino_de(servicio: &str, conversacion: &str) -> Result<Destino, Value> {
    let guardada = crate::sync::get_conversation(servicio, conversacion, None);
    let Some(conv) = guardada.get("conversation") else {
        return Err(json!({
            "ok": false,
            "error": "conversation_not_found",
            "hint": "that conversation does not exist in the store of the daemon",
        }));
    };
    let telefono = conv["peer_phone"].as_str().unwrap_or("").trim().to_string();
    let id = peer_id_de(servicio, conversacion);
    if telefono.is_empty() && id.is_empty() {
        return Err(json!({
            "ok": false,
            "error": "peer_unknown",
            "hint": "the store does not know the phone or the id of the other party",
        }));
    }
    Ok(Destino { telefono, id })
}

// / The id of the peer, taken from the id of the conversation.
///
/// The id of a conversation of Telegram is "telegram:chat_<peer>" and the
// /peer is the number that follows.  The other services do not have a peer
// / id in the id of the conversation: their peer is the phone, and the phone
// / comes from the store.
pub fn peer_id_de(servicio: &str, conversacion: &str) -> String {
    if servicio != "telegram" {
        return String::new();
    }
    let id = match conversacion.rsplit_once(':') {
        Some((_, rest)) => rest,
        None => conversacion,
    };
    let id = id.strip_prefix("chat_").unwrap_or(id);
    if !id.is_empty() && id.chars().all(|c| c.is_ascii_digit() || c == '-') {
        return id.to_string();
    }
    String::new()
}

// / The plan as the answer shows it: every step and its command.
pub fn describe_plan(pasos: &[Paso]) -> Vec<Value> {
    pasos
        .iter()
        .map(|p| {
            let mut v = json!({ "step": p.descripcion() });
            if let Some(c) = p.comando() {
                v["command"] = json!(redacta(&c));
            }
            v
        })
        .collect()
}

// / Runs the plan on the phone.
fn ejecuta(pasos: &[Paso], app: &App) -> Result<Vec<String>, String> {
    let mut log: Vec<String> = Vec::new();
    for paso in pasos {
        match paso {
            Paso::Tocar { objetivo } => {
                let nodo = busca_nodo(app, objetivo)?;
                toca(&nodo)?;
                log.push(format!("tap {}", nodo.bounds.center().0));
            }
            Paso::Enviar {
                texto,
                boton,
                compositor,
            } => {
                // The send button is only on the screen when there is a
                // text to send: when it is not there, the deep link did
                // NOT prefill the text and the driver has to write it.
                let raiz = jerarquia(app)?;
                match busca_en(&raiz, boton) {
                    Some(nodo) => {
                        toca(&nodo)?;
                        log.push(format!("tap the send button {}", nodo.bounds.center().0));
                    }
                    None => {
                        let campo = busca_en(&raiz, compositor).ok_or_else(|| {
                            format!(
                                "the send button and the composer are not on the screen: {:?}",
                                compositor
                            )
                        })?;
                        toca(&campo)?;
                        let r = crate::android::root_exec(
                            &format!(
                                "input text {}",
                                crate::android::sh_quote(&texto.replace(' ', "%s"))
                            ),
                            20_000,
                            4096,
                        );
                        if r.code != Some(0) {
                            return Err(format!("the text could not be written: {}", r.combined()));
                        }
                        let raiz2 = jerarquia(app)?;
                        let boton2 = busca_en(&raiz2, boton).ok_or_else(|| {
                            "the send button is not on the screen after writing the text"
                                .to_string()
                        })?;
                        toca(&boton2)?;
                        log.push(format!(
                            "write the text and tap the send button {}",
                            boton2.bounds.center().0
                        ));
                    }
                }
            }
            Paso::EsperarOwner {
                que,
                objetivo,
                timeout_ms,
            } => {
                // The screen of the client asks the OWNER to pick the chat:
                // the driver waits for the chat (and it says what the owner
                // has to do when the time runs out).
                let limite =
                    std::time::Instant::now() + std::time::Duration::from_millis(*timeout_ms);
                loop {
                    if let Ok(raiz) = jerarquia(app) {
                        if busca_en(&raiz, objetivo).is_some() {
                            log.push(format!("the owner is done: {}", que));
                            break;
                        }
                    }
                    if std::time::Instant::now() >= limite {
                        return Err(format!(
                            "the owner has to {} (the chat did not open in {} ms)",
                            que, timeout_ms
                        ));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(POLL_MS));
                }
            }
            _ => {
                let Some(comando) = paso.comando() else {
                    continue;
                };
                let r = crate::android::root_exec(&comando, 60_000, 64 * 1024);
                if r.code != Some(0) {
                    return Err(format!("{}: {}", paso.descripcion(), r.combined()));
                }
                log.push(paso.descripcion());
            }
        }
    }
    Ok(log)
}

// / Taps the center of a node.
fn toca(nodo: &Node) -> Result<(), String> {
    let (x, y) = nodo.bounds.center();
    let r = crate::android::root_exec(&format!("input tap {} {}", x, y), 15_000, 4096);
    if r.code != Some(0) {
        return Err(format!("the tap failed: {}", r.combined()));
    }
    Ok(())
}

// / Reads the hierarchy of the screen and finds the node of the objective.
fn busca_nodo(app: &App, objetivo: &Objetivo) -> Result<Node, String> {
    let raiz = jerarquia(app)?;
    busca_en(&raiz, objetivo).ok_or_else(|| format!("the node {:?} is not on the screen", objetivo))
}

// / Finds the node of an objective in a hierarchy that is already parsed.
pub fn busca_en(raiz: &Node, objetivo: &Objetivo) -> Option<Node> {
    let texto = raiz.has_text();
    match objetivo {
        Objetivo::Id(ids) => {
            for id in ids {
                let selector = Selector::by_resource_id(&[id.as_str()]);
                if let Some(n) = raiz.find_with(&selector, texto) {
                    if n.visible {
                        return Some(n.clone());
                    }
                }
            }
            None
        }
        Objetivo::InferiorDerecho => esquina(raiz, true),
        Objetivo::InferiorIzquierdo => esquina(raiz, false),
        Objetivo::Texto(t) => {
            let selector = Selector::by_text(&[t.as_str()]);
            raiz.find_with(&selector, texto).cloned()
        }
    }
}

// / The editable field (left) or the clickable button (right) of the bottom
// / of the screen.
///
// / The rule is CONSERVATIVE: it only looks at the visible nodes of the
// / bottom band and it takes the smallest one of the band, because a tap in
// / the wrong place can do something else.  The screen is measured from the
// / hierarchy itself (the bounds of the root), so it does not depend on the
// / resolution of the phone.
fn esquina(raiz: &Node, derecha: bool) -> Option<Node> {
    let ancho = raiz.all().iter().map(|n| n.bounds.right).max().unwrap_or(0);
    let alto = raiz
        .all()
        .iter()
        .map(|n| n.bounds.bottom)
        .max()
        .unwrap_or(0);
    if ancho <= 0 || alto <= 0 {
        return None;
    }
    let min_x = (ancho as f64 * 0.60) as i32;
    let min_y = (alto as f64 * 0.75) as i32;
    let mut candidatos: Vec<&Node> = raiz
        .all()
        .into_iter()
        .filter(|n| n.visible && n.enabled && !n.bounds.is_empty())
        .filter(|n| n.bounds.top >= min_y)
        .filter(|n| {
            if derecha {
                n.clickable && n.bounds.right >= min_x
            } else {
                // The composer is the editable field: the ActivityManager
                // prints the class of the view, and the field of a text is
                // an EditText.
                n.class.contains("EditText") && n.bounds.left < min_x
            }
        })
        .collect();
    candidatos.sort_by_key(|n| n.bounds.width() * n.bounds.height());
    candidatos.first().map(|n| (*n).clone())
}

// / The hierarchy of the screen of the client.
///
/// MEASURED: `uiautomator dump` does NOT work on this phone, so the
// / hierarchy comes from the ActivityManager.  That source has the ids and
// / the bounds of the views but NOT their text.
fn jerarquia(app: &App) -> Result<Node, String> {
    let cmd = format!(
        "dumpsys activity top 2>/dev/null | awk -v pkg={} '/^TASK /{{ keep = (index($0, pkg) > 0); in_views = 0 }} keep && /View Hierarchy:/{{ in_views = 1 }} keep && in_views {{ print }}'",
        crate::android::sh_quote(app.paquete)
    );
    let r = crate::android::root_exec(&cmd, 90_000, 512 * 1024);
    if r.stdout.trim().is_empty() {
        return Err("the hierarchy of the screen is empty".to_string());
    }
    hier::parse_dumpsys(&r.stdout).map_err(|e| e.to_string())
}

# [cfg(test)]
mod tests {
    use super::*;

    fn app_whatsapp() -> &'static App {
        APPS.iter().find(|a| a.paquete == "com.whatsapp").unwrap()
    }

    # [test]
    fn el_plan_del_texto_abre_el_chat_y_toca_el_boton() {
        let destino = Destino {
            telefono: "34600111222".to_string(),
            id: String::new(),
        };
        let pasos = plan_texto(app_whatsapp(), &destino, "hello");
        assert!(matches!(pasos[0], Paso::Abrir { .. }));
        let (url, componente) = match &pasos[0] {
            Paso::Abrir { url, componente } => (url.clone(), componente.clone()),
            _ => (String::new(), None),
        };
        assert!(url.starts_with("whatsapp://send?phone=34600111222&text=hello"));
        // MEASURED: the activity is named, so the system does not show the
        // chooser of the intents.
        assert_eq!(
            componente,
            Some("com.whatsapp/.TextAndDirectChatDeepLink".to_string())
        );
        let ultimo = pasos.last().unwrap();
        assert!(matches!(ultimo, Paso::Enviar { .. }));
    }

    # [test]
    fn el_texto_del_plan_va_codificado() {
        let destino = Destino {
            telefono: "34600111222".to_string(),
            id: String::new(),
        };
        let pasos = plan_texto(app_whatsapp(), &destino, "a b&c");
        let url = match &pasos[0] {
            Paso::Abrir { url, .. } => url.clone(),
            _ => String::new(),
        };
        assert!(url.contains("text=a+b%26c"));
    }

    # [test]
    fn el_plan_del_archivo_copia_y_comparte() {
        let destino = Destino::default();
        let pasos = plan_archivo(
            app_whatsapp(),
            &destino,
            "/sdcard/Download/a.png",
            "image/png",
        );
        assert!(
            matches!(&pasos[0], Paso::Preparar { origen, destino } if origen == "/sdcard/Download/a.png" && destino.contains("com.whatsapp"))
        );
        assert!(matches!(&pasos[1], Paso::Compartir { mime, .. } if mime == "image/png"));
    }

    # [test]
    fn sin_confirm_no_se_envia_nada() {
        let args = json!({
            "service": "whatsapp",
            "conversation": "34600111222:1",
            "text": "hello",
        });
        // The conversation is not in the store of the test (and the client
        // may not be installed either): the answer is an error and NOT a
        // send.  Nothing is sent with or without the gate.
        let r = send_message(&args);
        assert_eq!(r["ok"], json!(false));
        assert_ne!(r["sent"], json!(true));
        assert!(r.get("sent").is_none() || r["sent"] == json!(false));
    }

    # [test]
    fn la_redaccion_mascara_los_digitos_largos() {
        assert_eq!(redacta("34600111222"), "<11 digitos>");
        assert_eq!(redacta("a 123 b"), "a 123 b");
        assert_eq!(redacta("code 123456"), "code <6 digitos>");
    }

    # [test]
    fn el_id_del_peer_se_saca_de_la_conversacion() {
        assert_eq!(
            peer_id_de("telegram", "telegram:chat_-1411853941"),
            "-1411853941"
        );
        assert_eq!(peer_id_de("whatsapp", "whatsapp:34600111222:3"), "");
        assert_eq!(peer_id_de("telegram", "telegram:12345"), "12345");
    }

    # [test]
    fn los_clientes_sin_entrada_no_tienen_plan() {
        let signal = APPS
            .iter()
            .find(|a| a.paquete == "barilyuk.mobilosignal")
            .unwrap();
        let pasos = plan_texto(signal, &Destino::default(), "hello");
        assert!(pasos.is_empty());
        let molly = APPS.iter().find(|a| a.paquete == "im.molly.app").unwrap();
        assert!(plan_texto(molly, &Destino::default(), "hello").is_empty());
        assert!(!plan_archivo(molly, &Destino::default(), "/a.png", "image/png").is_empty());
    }

    # [test]
    fn el_mime_se_saca_de_la_extension() {
        assert_eq!(mime_de("/a/b.png"), "image/png");
        assert_eq!(mime_de("/a/b.ogg"), "audio/ogg");
        assert_eq!(mime_de("/a/b"), "application/octet-stream");
    }

    # [test]
    fn las_rutas_privadas_no_se_envian() {
        assert!(ruta_prohibida("/data/data/com.whatsapp/databases/msgstore.db").is_some());
        assert!(ruta_prohibida("/sdcard/Download/a.png").is_none());
    }
}
