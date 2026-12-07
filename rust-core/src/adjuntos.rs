// ! The ATTACHMENTS of the conversations: the extraction, the saving and
// ! the manifest for an LLM.
//!
// ! MEASURED (2026-12-04, the boss): "every attachment of every
// ! conversation (his and the other party's) has to be extracted and saved,
// ! and everything has to be processable by an LLM".
//!
// ! WHAT THIS MODULE DOES:
// !   1) it reads the JSON of an export (Telegram) from the device;
// !   2) it extracts the attachments (the owner's and the other party's) with
//!      the pure module of the crate `megadaemon-login` (no phone, with
// !      tests);
// !   3) it measures every file on the device (sha256 and size) and copies the
// !      ones it can to the attachments directory;
// !   4) it writes the manifest (Markdown and JSONL) WITH THE ACCOUNT of
// !      every conversation: two accounts of the same service never merge.
//!
// ! WHAT IT DOES NOT DO (and it is written in NO-VERIFICADO.md): the
// ! attachments of the conversations of the AI ​​apps (Gemini, ChatGPT, Claude,
// ! Kimi, Grok, MiniMax, Manus) are not on the disk: they live in the web of
// ! each service and its API does not expose the uploaded files.

use megadaemon_login::adjuntos::{attachments_of_export, manifest, manifest_jsonl};
use serde_json::{json, Value};

// / The directory of the attachments of a service and an account.
fn attachments_dir(service: &str, account: &str) -> String {
    let base = std::path::PathBuf::from(crate::cockpit_server::state_dir())
        .join("adjuntos")
        .join(service)
        .join(account.replace('/', "_"));
    base.to_string_lossy().to_string()
}

// / The account that the daemon knows of a service (the one the login registered).
fn account_of_service(service: &str) -> Option<crate::sync_web::CuentaRegistrada> {
    crate::sync_web::cuentas_registradas()
        .into_iter()
        .find(|c| c.service == service)
}

// / The state of the attachments: what there is, what was extracted and
// / what was not.
pub fn state(service: &str) -> Value {
    let account = account_of_service(service);
    let dir = account
        .as_ref()
        .map(|c| attachments_dir(service, &c.id))
        .unwrap_or_default();
    let manifest_file = format!("{}/manifest.md", dir);
    json!({
        "ok": true,
        "service": service,
        "account": account.as_ref().map(|c| json!({
            "id": c.id,
            "kind": c.kind,
            "label": c.label,
            "fingerprint": c.fingerprint,
        })),
        "directory": dir,
        "manifest": manifest_file,
        "note": "the attachments of the AI apps are not on the disk: see NO-VERIFICADO.md",
    })
}

// / Extracts the attachments of an export, saves them and writes the
/// manifest.
///
/// `path` is the folder of the export on the device (the one with
/// `result.json`).
pub fn extract(path: &str, service: &str) -> Value {
    let base = path.trim_end_matches('/');
    let json_path = format!("{}/result.json", base);
    let read = crate::android::fs_read(&json_path, false, 16 * 1024 * 1024);
    let content = read
        .get("content")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if content.is_empty() {
        return json!({
            "ok": false,
            "error": "export_not_found",
            "detail": format!("there is no result.json in {}", base),
        });
    }
    let account = account_of_service(service);
    let label = account
        .as_ref()
        .map(|c| format!("{}::{}", c.service, c.id))
        .unwrap_or_else(|| service.to_string());
    let destination = attachments_dir(
        service,
        &account.as_ref().map(|c| c.id.clone()).unwrap_or_default(),
    );

    let mut attachments = attachments_of_export(&content);
    let mut saved = 0usize;
    for attachment in attachments.iter_mut() {
        attachment.account = label.clone();
        let origin = format!("{}/{}", base, attachment.path);
        // The hash and the size are measured ON THE DEVICE: the bytes do
        // not travel through the MCP.
        let hash = crate::android::root_exec(
            &format!(
                "sha256sum {} 2>/dev/null",
                crate::android::sh_quote(&origin)
            ),
            30_000,
            512,
        );
        let sha = hash
            .stdout
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_string();
        let size = crate::android::root_exec(
            &format!("wc -c < {} 2>/dev/null", crate::android::sh_quote(&origin)),
            30_000,
            512,
        );
        let bytes: u64 = size.stdout.trim().parse().unwrap_or(0);
        if sha.is_empty() {
            attachment.state = megadaemon_login::adjuntos::UNREACHABLE.to_string();
            continue;
        }
        attachment.bytes = bytes;
        attachment.sha256 = sha;
        attachment.state = megadaemon_login::adjuntos::EXTRACTED.to_string();
        // The text of the text attachments: the manifest has to be able
        // to read them.
        if megadaemon_login::adjuntos::is_text(&attachment.mime) {
            let text = crate::android::root_exec(
                &format!(
                    "head -c 4000 {} 2>/dev/null",
                    crate::android::sh_quote(&origin)
                ),
                30_000,
                8192,
            );
            attachment.text = text.stdout.chars().take(4000).collect();
        }
        // The copy: the attachment is saved in the directory of the account.
        let folder = format!(
            "{}/{}",
            destination,
            attachment.conversation.replace('/', "_")
        );
        let copy = crate::android::root_exec(
            &format!(
                "mkdir -p {} && cp -f {} {}",
                crate::android::sh_quote(&folder),
                crate::android::sh_quote(&origin),
                crate::android::sh_quote(&format!("{}/{}", folder, attachment.file_name())),
            ),
            60_000,
            4096,
        );
        if copy.code == Some(0) {
            saved += 1;
        }
    }

    // The manifest: Markdown (for the LLM) and JSONL (for the code).
    let md = manifest(&attachments, &label);
    let jsonl = manifest_jsonl(&attachments);
    let _ = std::fs::create_dir_all(&destination);
    let _ = crate::util_fs::write_atomic(
        std::path::Path::new(&format!("{}/manifest.md", destination)),
        md.as_bytes(),
        0o600,
    );
    let _ = crate::util_fs::write_atomic(
        std::path::Path::new(&format!("{}/manifest.jsonl", destination)),
        jsonl.as_bytes(),
        0o600,
    );

    json!({
        "ok": true,
        "service": service,
        "account": label,
        "attachments": attachments.len(),
        "saved": saved,
        "directory": destination,
        "manifest": format!("{}/manifest.md", destination),
        "detail": attachments
            .iter()
            .map(|a| json!({
                "name": a.file_name(),
                "type": a.mime,
                "bytes": a.bytes,
                "sha256": a.sha256,
                "from": a.from,
                "author": a.author,
                "conversation": a.conversation,
                "state": a.state,
            }))
            .collect::<Vec<Value>>(),
    })
}
