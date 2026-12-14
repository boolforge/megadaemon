//! MegaDaemon v13.4 — Telecom: calls, SMS, and inbox reading.
//!
//! This module defines **abstracted provider layers** for the
//! harness telephony. The reason is practical: the mobile (Galaxy S21 Ultra,
//! Exynos 2100, Android 14, Magisk Kitsune) is only available occasionally
//! when, so the logic to check—retries with backoff,
//! OTP extraction, anti-spam filter—tested on PC with vendors
//! **simulated** providers, without network and without actually sleeping.
//!
//! ## Scope (of the project, not a moral)
//!
//! *This is all for the **user's own device** and their **own
//!   contacts/consent**: test calls, retries, SMS to own
//! own, reading own mailbox, reading OTP of own accounts and a
//!   **defensive anti-spam filter** (classify and block *incoming* items).
//! * **Not** it is a campaign tool: there is no mass sending to third parties or
//! automated call to strangers. That is out of reach.
//!
//! ## The three provider layers
//!
//! | Provider          | What it does                                    | Real status          |
//! |-------------------|-------------------------------------------------|----------------------|
//! | [`AmTelecom`]     | `am start ... CALL` / `SENDTO` (Android intents)| requires `CALL_PHONE`|
//! | [`IsmsTelecom`]   | `service call isms` (root)                      | **UNVERIFIED** on Android 14 |
//! | [`ContentTelecom`] | mailbox by `content query` (root) | the way that does work as root |
//! | [`SimTelecom`]    | simulated provider (tests and simulation mode)  | deterministic        |
//!
//! ## Golden rule: NEVER fabricate "sent"
//!
//! An `am start` intent **does not** tell if the SMS went out or if the call was
//! connected: it only says the command ran. That is why
//! results carry `status` (what is actually known) and `verified`
//! (`false` while no one has measured it on the mobile). The textual detail
//! Always explain where the information comes from.
//!
//! ## Clock injection
//!
//! The retry policy uses an injectable [`Clock`]: in simulation
//! [`SimClock`] **does not sleep**, it only records waits. That makes tests
//! deterministic and fast.

use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Default timeout of device commands (ms).
pub const DEFAULT_TIMEOUT_MS: u64 = 30_000;

// ---------------------------------------------------------------------------
// Command execution (injectable: the tests DO NOT touch the mobile)
// ---------------------------------------------------------------------------

/// Raw result of running a command line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandOutput {
    /// Standard output.
    pub stdout: String,
    /// Standard error.
    pub stderr: String,
    /// Exit code (`None` if the process died by signal or did not start).
    pub code: Option<i32>,
}

impl CommandOutput {
    /// Constructor for the mock provider.
    pub fn new(stdout: &str, stderr: &str, code: Option<i32>) -> Self {
        CommandOutput {
            stdout: stdout.to_string(),
            stderr: stderr.to_string(),
            code,
        }
    }

    /// Error output (empty if none).
    pub fn ok(code: i32) -> Self {
        CommandOutput {
            stdout: String::new(),
            stderr: String::new(),
            code: Some(code),
        }
    }

    /// Did you end up with code 0?
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }

    /// Combined text (stdout + stderr) to enter the error details.
    pub fn combined(&self) -> String {
        let s = self.stdout.trim();
        let e = self.stderr.trim();
        match (s.is_empty(), e.is_empty()) {
            (true, true) => String::new(),
            (false, true) => s.to_string(),
            (true, false) => e.to_string(),
            (false, false) => format!("{s} | {e}"),
        }
    }
}

/// Command-line executor.
///
/// Real implementation uses `su -mm -c` (Magisk root) or `sh -c` (user
/// shell). Tests use [`ScriptedRunner`], which returns prepared
/// prepared and **saves the executed orders** to be able to affirm them.
pub trait CommandRunner: std::fmt::Debug {
    /// Run a command line and return stdout/stderr/code.
    fn run(&self, command: &str) -> CommandOutput;
}

/// Real executor **with root** (`su -mm -c`).
///
/// `su -mm` (full mount namespace) is what allows touching
/// `/data/data/...` and Android content providers.
#[derive(Debug, Clone)]
pub struct RootShellRunner {
    /// Per-command timeout (ms).
    pub timeout_ms: u64,
}

impl RootShellRunner {
    /// Runner root with the default timeout.
    pub fn new() -> Self {
        RootShellRunner {
            timeout_ms: DEFAULT_TIMEOUT_MS,
        }
    }
}

impl Default for RootShellRunner {
    fn default() -> Self {
        Self::new()
    }
}

impl CommandRunner for RootShellRunner {
    fn run(&self, command: &str) -> CommandOutput {
        run_process("su", &["-mm", "-c", command], self.timeout_ms)
    }
}

/// Real executor **without root** (`sh -c`).
///
/// Useful for `am start`: call intents are usually handled by the user
/// shell, not root (NOT VERIFIED on mobile: you have to measure it).
#[derive(Debug, Clone)]
pub struct PlainShellRunner {
    /// Per-command timeout (ms).
    pub timeout_ms: u64,
}

impl PlainShellRunner {
    /// Runner shell with default timeout.
    pub fn new() -> Self {
        PlainShellRunner {
            timeout_ms: DEFAULT_TIMEOUT_MS,
        }
    }
}

impl Default for PlainShellRunner {
    fn default() -> Self {
        Self::new()
    }
}

impl CommandRunner for PlainShellRunner {
    fn run(&self, command: &str) -> CommandOutput {
        run_process("sh", &["-c", command], self.timeout_ms)
    }
}

/// Prepared response for [`ScriptedRunner`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptedResponse {
    /// Simulated standard output.
    pub stdout: String,
    /// Simulated standard error.
    pub stderr: String,
    /// Simulated exit code.
    pub code: Option<i32>,
}

impl ScriptedResponse {
    /// Success response (code 0) with the given output.
    pub fn ok(stdout: &str) -> Self {
        ScriptedResponse {
            stdout: stdout.to_string(),
            stderr: String::new(),
            code: Some(0),
        }
    }

    /// Error response with given code and text.
    pub fn fail(code: i32, stderr: &str) -> Self {
        ScriptedResponse {
            stdout: String::new(),
            stderr: stderr.to_string(),
            code: Some(code),
        }
    }
}

/// Simulated runner: responds with a prepared list and **records the
/// orders**. It is the one used by the tests and the harness simulation mode.
///
/// The registry is a shared `Rc`: the runner can be cloned before
/// moving it into the provider and still inspect executed commands.
#[derive(Debug, Default, Clone)]
pub struct ScriptedRunner {
    responses: RefCell<VecDeque<ScriptedResponse>>,
    log: std::rc::Rc<RefCell<Vec<String>>>,
}

impl ScriptedRunner {
    /// Empty runner (no responses: everything exits with code 0 and empty).
    pub fn new() -> Self {
        ScriptedRunner::default()
    }

    /// Runner with a list of answers that are consumed in order.
    pub fn with(responses: Vec<ScriptedResponse>) -> Self {
        ScriptedRunner {
            responses: RefCell::new(responses.into()),
            log: std::rc::Rc::new(RefCell::new(Vec::new())),
        }
    }

    /// Add an answer to the end of the list.
    pub fn push(&self, response: ScriptedResponse) {
        self.responses.borrow_mut().push_back(response);
    }

    /// Executed commands, in order.
    pub fn commands(&self) -> Vec<String> {
        self.log.borrow().clone()
    }
}

impl CommandRunner for ScriptedRunner {
    fn run(&self, command: &str) -> CommandOutput {
        self.log.borrow_mut().push(command.to_string());
        let mut q = self.responses.borrow_mut();
        match q.pop_front() {
            Some(r) => CommandOutput {
                stdout: r.stdout,
                stderr: r.stderr,
                code: r.code,
            },
            // No answers: the last one (or an empty success) is repeated.
            None => CommandOutput {
                stdout: String::new(),
                stderr: String::new(),
                code: Some(0),
            },
        }
    }
}

/// Run a real process with timeout (used by real runners).
fn run_process(program: &str, args: &[&str], timeout_ms: u64) -> CommandOutput {
    let child = match Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            return CommandOutput {
                stdout: String::new(),
                stderr: format!("no se pudo ejecutar '{program}': {e}"),
                code: None,
            }
        }
    };
    // `wait_timeout` is not in std: a waiting thread and a channel are used.
    let (tx, rx) = std::sync::mpsc::channel::<CommandOutput>();
    let handle = std::thread::spawn(move || {
        let out = child.wait_with_output();
        let out = match out {
            Ok(o) => o,
            Err(e) => {
                let _ = tx.send(CommandOutput {
                    stdout: String::new(),
                    stderr: format!("wait falló: {e}"),
                    code: None,
                });
                return;
            }
        };
        let _ = tx.send(CommandOutput {
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            code: out.status.code(),
        });
    });
    match rx.recv_timeout(Duration::from_millis(timeout_ms.max(1))) {
        Ok(o) => {
            let _ = handle.join();
            o
        }
        Err(_) => CommandOutput {
            stdout: String::new(),
            stderr: format!("timeout de {timeout_ms} ms ejecutando '{program}'"),
            code: None,
        },
    }
}

// ---------------------------------------------------------------------------
// Results: what is ACTUALLY known
// ---------------------------------------------------------------------------

/// Actual state of a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CallStatus {
    /// The doorbell is ringing (only the caller knows).
    Ring,
    /// The line is busy.
    Busy,
    /// Nobody answers.
    NoAnswer,
    /// Answered.
    Answered,
    /// Rejected by the other side.
    Rejected,
    /// Technical failure (could not dial/network failed).
    Failed,
    /// **Unknown**: The command does not expose the result of the call.
    Unknown,
}

impl CallStatus {
    /// Legible label (stable, for logs and for breakdown).
    pub fn label(&self) -> &'static str {
        match self {
            CallStatus::Ring => "ring",
            CallStatus::Busy => "busy",
            CallStatus::NoAnswer => "no_answer",
            CallStatus::Answered => "answered",
            CallStatus::Rejected => "rejected",
            CallStatus::Failed => "failed",
            CallStatus::Unknown => "unknown",
        }
    }
}

/// Result of a call.
///
/// `ok` means "**the action ran without a technical error**" (the intent
/// launched). What actually happened is in `status`; and `verified` says whether
/// that status is **measured** (`false` = UNVERIFIED on the phone).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CallOutcome {
    /// Number called.
    pub number: String,
    /// Known actual status.
    pub status: CallStatus,
    /// The action was executed without technical error.
    pub ok: bool,
    /// Textual explanation (where the state comes from).
    pub detail: String,
    /// Transaction identifier, if provided by the backend.
    pub transaction_id: Option<String>,
    /// Measured duration of attempt (ms), if measured.
    pub duration_ms: Option<u64>,
    /// Status is confirmed by a real measurement on the device.
    pub verified: bool,
}

impl CallOutcome {
    /// Builder with sensible defaults.
    pub fn new(number: &str, status: CallStatus, ok: bool, detail: &str) -> Self {
        CallOutcome {
            number: number.to_string(),
            status,
            ok,
            detail: detail.to_string(),
            transaction_id: None,
            duration_ms: None,
            verified: false,
        }
    }

    /// Mark the result as verified on the device.
    pub fn verified(mut self, verified: bool) -> Self {
        self.verified = verified;
        self
    }

    /// Assigns a transaction identifier.
    pub fn with_transaction(mut self, tx: &str) -> Self {
        self.transaction_id = Some(tx.to_string());
        self
    }
}

/// Actual status of an SMS send.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SmsStatus {
    /// Left the device (confirmed, e.g. appeared in `content://sms/sent`).
    Sent,
    /// Confirmed by the operator (not available with the providers here).
    Delivered,
    /// Queued by the system, without confirmation of departure.
    Queued,
    /// **Only composer opened**: message has NOT been sent.
    ComposerOpened,
    /// Technical failure.
    Failed,
    /// **Unknown**: the backend does not expose the result.
    Unknown,
}

impl SmsStatus {
    /// Legible label (stable, for logs and for breakdown).
    pub fn label(&self) -> &'static str {
        match self {
            SmsStatus::Sent => "sent",
            SmsStatus::Delivered => "delivered",
            SmsStatus::Queued => "queued",
            SmsStatus::ComposerOpened => "composer_opened",
            SmsStatus::Failed => "failed",
            SmsStatus::Unknown => "unknown",
        }
    }
}

/// Result of an SMS send.
///
/// Same as calls: `ok` = "action ran without a technical error",
/// `status` = what is actually known, `verified` = whether measured.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SmsOutcome {
    /// Destination.
    pub number: String,
    /// Known actual status.
    pub status: SmsStatus,
    /// The action was executed without technical error.
    pub ok: bool,
    /// Textual explanation.
    pub detail: String,
    /// Transaction identifier (e.g. the `_id` of the row in `sent`).
    pub transaction_id: Option<String>,
    /// Status is confirmed by real measurement.
    pub verified: bool,
}

impl SmsOutcome {
    /// Builder with sensible defaults.
    pub fn new(number: &str, status: SmsStatus, ok: bool, detail: &str) -> Self {
        SmsOutcome {
            number: number.to_string(),
            status,
            ok,
            detail: detail.to_string(),
            transaction_id: None,
            verified: false,
        }
    }

    /// Mark the result as verified.
    pub fn verified(mut self, verified: bool) -> Self {
        self.verified = verified;
        self
    }

    /// Assigns a transaction identifier.
    pub fn with_transaction(mut self, tx: &str) -> Self {
        self.transaction_id = Some(tx.to_string());
        self
    }
}

/// A message from the mailbox (text SMS/MMS).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SmsMessage {
    /// Message identifier (`_id` from the content provider).
    pub id: String,
    /// Sender (or recipient, depending on the type of row).
    pub sender: String,
    /// Message body.
    pub body: String,
    /// Timestamp in epoch **milliseconds**.
    pub timestamp: i64,
    /// Has the user read it?
    pub read: bool,
    /// Provider queue type (`1` = inbound, `2` = outbound).
    pub sms_type: i64,
}

impl SmsMessage {
    /// Constructor with essential fields.
    pub fn new(id: &str, sender: &str, body: &str, timestamp: i64) -> Self {
        SmsMessage {
            id: id.to_string(),
            sender: sender.to_string(),
            body: body.to_string(),
            timestamp,
            read: false,
            sms_type: 1,
        }
    }
}

// ---------------------------------------------------------------------------
// The provider trait
// ---------------------------------------------------------------------------

/// Provider layer: everything the harness needs from the "phone".
///
/// Implementations: [`AmTelecom`] (intents), [`IsmsTelecom`] (root),
/// [`ContentTelecom`] (content provider), and [`SimTelecom`] (simulated).
pub trait TelecomProvider {
    /// Dials a number.
    fn place_call(&self, numero: &str) -> Result<CallOutcome, String>;

    /// Sends an SMS.
    fn send_sms(&self, numero: &str, texto: &str) -> Result<SmsOutcome, String>;

    /// Reads the inbox (the `limite` most recent messages).
    fn read_inbox(&self, limite: usize) -> Result<Vec<SmsMessage>, String>;
}

// ---------------------------------------------------------------------------
// Number and shell utilities
// ---------------------------------------------------------------------------

/// Normalizes a number: leaves only digits and a leading `+`.
///
/// `+34 600 11 22 33` -> `+34600112233`. Returns `None` if the result does not
/// It looks like a telephone (4..=15 digits).
pub fn normalize_number(numero: &str) -> Option<String> {
    let mut out = String::new();
    let mut plus = false;
    for (i, c) in numero.trim().chars().enumerate() {
        match c {
            '+' if i == 0 => plus = true,
            '0'..='9' => out.push(c),
            ' ' | '-' | '(' | ')' | '.' | '\u{00a0}' => {}
            _ => return None,
        }
    }
    if out.len() < 4 || out.len() > 15 {
        return None;
    }
    if plus {
        Some(format!("+{out}"))
    } else {
        Some(out)
    }
}

/// Quotes a string for inclusion in a shell command line (`sh -c`).
pub fn shell_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for c in s.chars() {
        if c == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(c);
        }
    }
    out.push('\'');
    out
}

// ---------------------------------------------------------------------------
// AmTelecom: Android intents (`am start`)
// ---------------------------------------------------------------------------

/// Provider based on Android intents (`am start`).
///
/// * **Call**: `am start -a android.intent.action.CALL -d tel:<num>`.
///   Requires `CALL_PHONE` permission (without it, Android 14 denies the intent:
///   `SecurityException` / `Permission Denial`) and normally must be run as
/// serve the *shell* user, not root.
/// * **SMS**: `am start -a android.intent.action.SENDTO -d sms:<num>` **opens the
/// composer**: DOES NOT send. Therefore the result is
///   [`SmsStatus::ComposerOpened`] with `ok = false`. Never reports "sent".
/// * **Inbox**: does not read it (use [`ContentTelecom`]).
#[derive(Debug)]
pub struct AmTelecom {
    runner: Box<dyn CommandRunner>,
}

impl AmTelecom {
    /// Provider with an injected runner (tests or simulation mode).
    pub fn new(runner: Box<dyn CommandRunner>) -> Self {
        AmTelecom { runner }
    }

    /// Provider with root (`su -mm -c`).
    pub fn root() -> Self {
        AmTelecom::new(Box::new(RootShellRunner::new()))
    }

    /// Provider with plain shell (`sh -c`).
    pub fn shell() -> Self {
        AmTelecom::new(Box::new(PlainShellRunner::new()))
    }

    /// Exact command to dial a number.
    pub fn call_command(numero: &str) -> Result<String, String> {
        let n = normalize_number(numero).ok_or_else(|| format!("número inválido: '{numero}'"))?;
        Ok(format!("am start -a android.intent.action.CALL -d tel:{n}"))
    }

    /// Exact command to open the SMS composer with the text set.
    pub fn sms_command(numero: &str, texto: &str) -> Result<String, String> {
        let n = normalize_number(numero).ok_or_else(|| format!("número inválido: '{numero}'"))?;
        Ok(format!(
            "am start -a android.intent.action.SENDTO -d sms:{n} --es android.intent.extra.TEXT {}",
            shell_quote(texto)
        ))
    }
}

impl TelecomProvider for AmTelecom {
    fn place_call(&self, numero: &str) -> Result<CallOutcome, String> {
        let cmd = AmTelecom::call_command(numero)?;
        let out = self.runner.run(&cmd);
        if out.success() {
            // `am start` does not return the result of the call: only the
            // intent was launched. The permission needed is documented.
            Ok(CallOutcome::new(
                numero,
                CallStatus::Unknown,
                true,
                "intent CALL lanzado (am terminó con 0); el resultado de la llamada \
                 NO lo expone `am`. Requiere el permiso CALL_PHONE en el móvil \
                 (NO VERIFICADO: falta medirlo en el dispositivo).",
            ))
        } else {
            Ok(CallOutcome::new(
                numero,
                CallStatus::Failed,
                false,
                &format!(
                    "`am start` falló (código {:?}): {}",
                    out.code,
                    out.combined()
                ),
            ))
        }
    }

    fn send_sms(&self, numero: &str, texto: &str) -> Result<SmsOutcome, String> {
        let cmd = AmTelecom::sms_command(numero, texto)?;
        let out = self.runner.run(&cmd);
        if out.success() {
            // The composer opens with the text set: the sending is done by the
            // user by clicking "send". To say "sent" here would be a lie.
            Ok(SmsOutcome::new(
                numero,
                SmsStatus::ComposerOpened,
                false,
                "se abrió el compositor de SMS con el número y el texto (SENDTO); \
                 el mensaje NO se ha enviado: falta que el usuario pulse enviar.",
            ))
        } else {
            Ok(SmsOutcome::new(
                numero,
                SmsStatus::Failed,
                false,
                &format!(
                    "`am start SENDTO` falló (código {:?}): {}",
                    out.code,
                    out.combined()
                ),
            ))
        }
    }

    fn read_inbox(&self, _limite: usize) -> Result<Vec<SmsMessage>, String> {
        Err("AmTelecom no lee el buzón: usa ContentTelecom (content query)".to_string())
    }
}

// ---------------------------------------------------------------------------
// IsmsTelecom: `service call isms` (root) — UNVERIFIED on Android 14
// ---------------------------------------------------------------------------

/// Provider that sends SMS via the `isms` Binder (`service call isms`).
///
/// **NOT VERIFIED on Android 14**: Binder `isms` may not exist, may
/// have changed transaction number or you can reject the call
/// (`SecurityException`). The result is **never** assumed good: without
/// verification in the `sent` folder, status is [`SmsStatus::Unknown`] with
/// `ok = false`.
///
/// The way to verify sending (if `service call` works) is to read
/// `content://sms/sent` and find the row with the same body and recipient:
/// that `_id` is the **real transaction identifier**.
#[derive(Debug)]
pub struct IsmsTelecom {
    runner: Box<dyn CommandRunner>,
    /// Transaction number for the `isms` Binder (UNVERIFIED: adjust by measuring).
    pub transaction: i32,
    /// Verify sending by reading `content://sms/sent` after the `service call`.
    pub verify_with_sent_folder: bool,
}

impl IsmsTelecom {
    /// Provider with an injected runner.
    pub fn new(runner: Box<dyn CommandRunner>) -> Self {
        IsmsTelecom {
            runner,
            transaction: 4,
            verify_with_sent_folder: true,
        }
    }

    /// Provider with root.
    pub fn root() -> Self {
        IsmsTelecom::new(Box::new(RootShellRunner::new()))
    }

    /// Exact sending command (to be able to measure it on the mobile).
    ///
    /// Format matches `SmsManager$Icc.sendTextMessage`:
    /// `service call isms <tx> i32 1 s16 "<text>" s16 "<number>" i32 0 i32 0`.
    /// If it doesn't work on your mobile, the transaction number is the first thing you
    /// must change (`IsmsTelecom::transaction`).
    pub fn send_command(&self, numero: &str, texto: &str) -> Result<String, String> {
        let n = normalize_number(numero).ok_or_else(|| format!("número inválido: '{numero}'"))?;
        Ok(format!(
            "service call isms {} i32 1 s16 {} s16 {} i32 0 i32 0",
            self.transaction,
            shell_quote(texto),
            shell_quote(&n)
        ))
    }
}

impl TelecomProvider for IsmsTelecom {
    fn place_call(&self, numero: &str) -> Result<CallOutcome, String> {
        let _ = numero;
        Err("IsmsTelecom no marca llamadas: usa AmTelecom (am start CALL)".to_string())
    }

    fn send_sms(&self, numero: &str, texto: &str) -> Result<SmsOutcome, String> {
        let cmd = self.send_command(numero, texto)?;
        let out = self.runner.run(&cmd);
        if !out.success() {
            return Ok(SmsOutcome::new(
                numero,
                SmsStatus::Failed,
                false,
                &format!(
                    "`service call isms` falló (código {:?}): {} — NO VERIFICADO en Android 14 \
                     (el Binder isms puede no existir o pedir otro número de transacción)",
                    out.code,
                    out.combined()
                ),
            ));
        }

        // The `service call` does not say if the message went out: it looks in `sent`.
        if self.verify_with_sent_folder {
            let query = sent_query_command();
            let res = self.runner.run(&query);
            if res.success() {
                if let Some(id) = find_sent_row(&res.stdout, numero, texto) {
                    return Ok(SmsOutcome::new(
                        numero,
                        SmsStatus::Sent,
                        true,
                        "fila encontrada en content://sms/sent: el mensaje salió del dispositivo",
                    )
                    .with_transaction(&id)
                    .verified(true));
                }
            }
        }

        Ok(SmsOutcome::new(
            numero,
            SmsStatus::Unknown,
            false,
            "`service call isms` terminó con 0 pero no hay confirmación de salida \
             (no apareció en content://sms/sent). NO VERIFICADO en Android 14.",
        ))
    }

    fn read_inbox(&self, _limite: usize) -> Result<Vec<SmsMessage>, String> {
        Err("IsmsTelecom no lee el buzón: usa ContentTelecom (content query)".to_string())
    }
}

/// Query command for the sent folder.
pub fn sent_query_command() -> String {
    "content query --uri content://sms/sent --projection _id:address:body:date".to_string()
}

/// Searches `content://sms/sent` output for the row with that recipient and
/// body, and returns its `_id` (real transaction identifier).
pub fn find_sent_row(raw: &str, numero: &str, texto: &str) -> Option<String> {
    let n = normalize_number(numero);
    for m in parse_content_sms(raw, usize::MAX) {
        let addr_ok = match &n {
            Some(nn) => normalize_number(&m.sender).as_deref() == Some(nn.as_str()),
            None => false,
        };
        if addr_ok && m.body.trim() == texto.trim() {
            return Some(m.id);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// ContentTelecom: the mailbox by content provider (the way that does work)
// ---------------------------------------------------------------------------

/// Provider that reads the mailbox with the Android content provider.
///
/// `content query --uri content://sms/inbox` **as root** is the path that
/// works on this phone (the daemon already uses it in `messaging.rs` for
/// `content://sms`). Does not dial calls or send SMS.
#[derive(Debug)]
pub struct ContentTelecom {
    runner: Box<dyn CommandRunner>,
}

impl ContentTelecom {
    /// Provider with an injected runner.
    pub fn new(runner: Box<dyn CommandRunner>) -> Self {
        ContentTelecom { runner }
    }

    /// Provider with root (`su -mm -c`).
    pub fn root() -> Self {
        ContentTelecom::new(Box::new(RootShellRunner::new()))
    }

    /// Exact command to read the mailbox.
    pub fn inbox_command() -> String {
        "content query --uri content://sms/inbox --projection _id:address:body:date:type:read"
            .to_string()
    }
}

impl TelecomProvider for ContentTelecom {
    fn place_call(&self, numero: &str) -> Result<CallOutcome, String> {
        let _ = numero;
        Err("ContentTelecom no marca llamadas: usa AmTelecom (am start CALL)".to_string())
    }

    fn send_sms(&self, numero: &str, texto: &str) -> Result<SmsOutcome, String> {
        let _ = (numero, texto);
        Err(
            "ContentTelecom no envía SMS: usa AmTelecom (compositor) o IsmsTelecom (root)"
                .to_string(),
        )
    }

    fn read_inbox(&self, limite: usize) -> Result<Vec<SmsMessage>, String> {
        let out = self.runner.run(&ContentTelecom::inbox_command());
        if !out.success() {
            return Err(format!(
                "`content query content://sms/inbox` falló (código {:?}): {}",
                out.code,
                out.combined()
            ));
        }
        Ok(parse_content_sms(&out.stdout, limite))
    }
}

/// Converts the output of `content query` to mailbox messages.
///
/// Real provider format:
///
/// ```text
/// Row: 0 _id=3, address=+34600111222, body=hola, date=1712345678000, type=1, read=1
/// ```
///
/// Returns the **most recent** `limite` messages (sorted by date
/// descending).
pub fn parse_content_sms(raw: &str, limite: usize) -> Vec<SmsMessage> {
    const KEYS: &[&str] = &["_id", "address", "body", "date", "type", "read"];
    let mut starts: Vec<usize> = Vec::new();
    let mut from = 0usize;
    while let Some(p) = raw[from..].find("Row: ") {
        starts.push(from + p);
        from = from + p + 5;
    }
    let mut out: Vec<SmsMessage> = Vec::new();
    for (i, s) in starts.iter().enumerate() {
        let end = starts.get(i + 1).copied().unwrap_or(raw.len());
        if end <= *s {
            continue;
        }
        let row = &raw[*s..end];
        let f = extract_row_fields(row, KEYS);
        if f.is_empty() {
            continue;
        }
        let body = f.get("body").cloned().unwrap_or_default();
        let address = f
            .get("address")
            .cloned()
            .unwrap_or_default()
            .trim()
            .to_string();
        if body.trim().is_empty() && address.is_empty() {
            continue;
        }
        let mut date = f
            .get("date")
            .and_then(|d| d.trim().parse::<i64>().ok())
            .unwrap_or(0);
        // Some providers give seconds instead of milliseconds.
        if date > 0 && date < 100_000_000_000 {
            date *= 1000;
        }
        out.push(SmsMessage {
            id: f.get("_id").cloned().unwrap_or_default().trim().to_string(),
            sender: address,
            body,
            timestamp: date,
            read: f
                .get("read")
                .map(|v| v.trim() == "1" || v.trim().eq_ignore_ascii_case("true"))
                .unwrap_or(false),
            sms_type: f
                .get("type")
                .and_then(|v| v.trim().parse::<i64>().ok())
                .unwrap_or(1),
        });
    }
    out.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
    if limite == 0 || limite == usize::MAX {
        return out;
    }
    out.truncate(limite);
    out
}

/// Extracts `key=value` fields from a `content query` row.
///
/// Robust against bodies with commas: only cuts in known keys.
fn extract_row_fields(row: &str, keys: &[&str]) -> HashMap<String, String> {
    let mut positions: Vec<(usize, &str)> = Vec::new();
    for key in keys {
        let pat = format!("{key}=");
        let mut from = 0usize;
        while let Some(p) = row[from..].find(pat.as_str()) {
            let abs = from + p;
            let prev_ok = abs == 0
                || !matches!(
                    row.as_bytes()[abs - 1],
                    b'_' | b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9'
                );
            if prev_ok {
                positions.push((abs, key));
            }
            from = abs + pat.len();
        }
    }
    positions.sort_by_key(|(p, _)| *p);
    let mut out: HashMap<String, String> = HashMap::new();
    for (i, (pos, key)) in positions.iter().enumerate() {
        let vstart = pos + key.len() + 1;
        let vend = positions.get(i + 1).map(|(p, _)| *p).unwrap_or(row.len());
        if vstart > vend {
            continue;
        }
        let mut value = row[vstart..vend].trim().to_string();
        if value.ends_with(',') {
            value.pop();
            value = value.trim_end().to_string();
        }
        out.insert((*key).to_string(), value);
    }
    out
}

// ---------------------------------------------------------------------------
// SimTelecom: simulated provider
// ---------------------------------------------------------------------------

/// Simulated provider: returns scripted results and records what is
/// asks. It is the one used by the tests and the harness simulation mode.
#[derive(Debug, Default)]
pub struct SimTelecom {
    calls: RefCell<VecDeque<Result<CallOutcome, String>>>,
    sms: RefCell<VecDeque<Result<SmsOutcome, String>>>,
    inbox: RefCell<Vec<SmsMessage>>,
    call_log: RefCell<Vec<String>>,
    sms_log: RefCell<Vec<(String, String)>>,
}

impl SimTelecom {
    /// Empty provider (everything fails with "no script").
    pub fn new() -> Self {
        SimTelecom::default()
    }

    /// Enqueues a call result.
    pub fn push_call(&self, outcome: CallOutcome) {
        self.calls.borrow_mut().push_back(Ok(outcome));
    }

    /// Enqueues a permanent call error.
    pub fn push_call_error(&self, error: &str) {
        self.calls.borrow_mut().push_back(Err(error.to_string()));
    }

    /// Enqueues an SMS result.
    pub fn push_sms(&self, outcome: SmsOutcome) {
        self.sms.borrow_mut().push_back(Ok(outcome));
    }

    /// Enqueues a permanent SMS error.
    pub fn push_sms_error(&self, error: &str) {
        self.sms.borrow_mut().push_back(Err(error.to_string()));
    }

    /// Sets the mailbox that `read_inbox` will return.
    pub fn set_inbox(&self, msgs: Vec<SmsMessage>) {
        *self.inbox.borrow_mut() = msgs;
    }

    /// Numbers that have been tried to call, in order.
    pub fn calls_made(&self) -> Vec<String> {
        self.call_log.borrow().clone()
    }

    /// Sent SMS messages (destination, text), in order.
    pub fn sms_sent(&self) -> Vec<(String, String)> {
        self.sms_log.borrow().clone()
    }
}

impl TelecomProvider for SimTelecom {
    fn place_call(&self, numero: &str) -> Result<CallOutcome, String> {
        self.call_log.borrow_mut().push(numero.to_string());
        match self.calls.borrow_mut().pop_front() {
            Some(r) => r,
            None => Err("SimTelecom: no hay guion de llamadas".to_string()),
        }
    }

    fn send_sms(&self, numero: &str, texto: &str) -> Result<SmsOutcome, String> {
        self.sms_log
            .borrow_mut()
            .push((numero.to_string(), texto.to_string()));
        match self.sms.borrow_mut().pop_front() {
            Some(r) => r,
            None => Err("SimTelecom: no hay guion de SMS".to_string()),
        }
    }

    fn read_inbox(&self, limite: usize) -> Result<Vec<SmsMessage>, String> {
        let inbox = self.inbox.borrow();
        let mut v = inbox.clone();
        v.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
        v.truncate(limite);
        Ok(v)
    }
}

// ---------------------------------------------------------------------------
// Retry policy (automatic redial)
// ---------------------------------------------------------------------------

/// Reason why a call can be retried.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RetryCondition {
    /// The line is busy.
    Busy,
    /// Nobody answers.
    NoAnswer,
    /// Temporary failure (network, signal).
    TemporaryFailure,
}

impl RetryCondition {
    /// Human-readable label.
    pub fn label(&self) -> &'static str {
        match self {
            RetryCondition::Busy => "busy",
            RetryCondition::NoAnswer => "no_answer",
            RetryCondition::TemporaryFailure => "temporary_failure",
        }
    }
}

/// Retry policy with exponential backoff and cap.
///
/// `attempts` counts **total attempts** (1 = no retry). Wait before
/// attempt *n* is `initial_delay_ms * backoff_factor^(n-1)`, capped
/// at `max_delay_ms`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RetryPolicy {
    /// Total attempts, INCLUDING the first.
    pub attempts: u32,
    /// Initial delay in ms.
    pub initial_delay_ms: u64,
    /// Maximum delay cap in ms.
    pub max_delay_ms: u64,
    /// Reasons for retrying.
    pub retry_on: Vec<RetryCondition>,
    /// Multiplicative backoff factor (2 = x2, 3 = x3).
    pub backoff_factor: u32,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        RetryPolicy {
            attempts: 3,
            initial_delay_ms: 5_000,
            max_delay_ms: 60_000,
            retry_on: vec![
                RetryCondition::Busy,
                RetryCondition::NoAnswer,
                RetryCondition::TemporaryFailure,
            ],
            backoff_factor: 2,
        }
    }
}

impl RetryPolicy {
    /// Never retry policy.
    pub fn none() -> Self {
        RetryPolicy {
            attempts: 1,
            ..RetryPolicy::default()
        }
    }

    /// Delay (ms) before attempt `attempt_index + 1` (1 = after the first).
    pub fn delay_ms(&self, attempt_index: u32) -> u64 {
        if attempt_index == 0 {
            return 0;
        }
        let factor = self.backoff_factor.max(1) as u64;
        let mut delay = self.initial_delay_ms;
        for _ in 1..attempt_index {
            delay = delay.saturating_mul(factor);
            if delay >= self.max_delay_ms {
                return self.max_delay_ms;
            }
        }
        delay.min(self.max_delay_ms)
    }

    /// Retry condition that corresponds to a call state.
    pub fn condition_for(&self, status: CallStatus) -> Option<RetryCondition> {
        match status {
            CallStatus::Busy => Some(RetryCondition::Busy),
            CallStatus::NoAnswer => Some(RetryCondition::NoAnswer),
            CallStatus::Failed => Some(RetryCondition::TemporaryFailure),
            _ => None,
        }
    }

    /// Does this status ask for retry per policy?
    pub fn should_retry(&self, status: CallStatus) -> bool {
        match self.condition_for(status) {
            Some(c) => self.retry_on.contains(&c),
            None => false,
        }
    }
}

// ---------------------------------------------------------------------------
// Injectable clock
// ---------------------------------------------------------------------------

/// Injectable clock: simulation **never actually sleeps**.
pub trait Clock {
    /// Right now, in epoch milliseconds.
    fn now_ms(&self) -> i64;
    /// Wait (in simulation mode you only write down and advance the clock).
    fn sleep_ms(&mut self, ms: u64);
}

/// Real clock (`SystemTime` + `thread::sleep`).
#[derive(Debug, Clone, Copy, Default)]
pub struct RealClock;

impl Clock for RealClock {
    fn now_ms(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    }

    fn sleep_ms(&mut self, ms: u64) {
        if ms > 0 {
            std::thread::sleep(Duration::from_millis(ms));
        }
    }
}

/// Simulated clock: records the waits and adds them to the clock, without sleeping.
#[derive(Debug, Clone)]
pub struct SimClock {
    /// Initial instant (epoch ms).
    pub base: i64,
    /// Current instant (ms epoch), advances with waits.
    pub now: i64,
    /// Recorded waits, in order.
    pub sleeps: Vec<u64>,
}

impl SimClock {
    /// Simulated clock starting at `base`.
    pub fn new(base: i64) -> Self {
        SimClock {
            base,
            now: base,
            sleeps: Vec::new(),
        }
    }

    /// Total waited (sum of all waits).
    pub fn total_slept_ms(&self) -> u64 {
        self.sleeps.iter().sum()
    }
}

impl Default for SimClock {
    fn default() -> Self {
        SimClock::new(1_700_000_000_000)
    }
}

impl Clock for SimClock {
    fn now_ms(&self) -> i64 {
        self.now
    }

    fn sleep_ms(&mut self, ms: u64) {
        self.sleeps.push(ms);
        self.now = self.now.saturating_add(ms as i64);
    }
}

// ---------------------------------------------------------------------------
// Call log (CallLog)
// ---------------------------------------------------------------------------

/// A call attempt, with its retry reason.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CallAttempt {
    /// Attempt number (1 = first).
    pub attempt: u32,
    /// Number dialed.
    pub number: String,
    /// Attempt timestamp (epoch ms).
    pub timestamp: i64,
    /// Attempt duration (ms).
    pub duration_ms: u64,
    /// Actual status of the attempt.
    pub status: CallStatus,
    /// The action was executed without technical error.
    pub ok: bool,
    /// Textual detail of the result.
    pub detail: String,
    /// Why it will be retried (if applicable).
    pub retry_reason: Option<String>,
    /// Transaction identifier, if any.
    pub transaction_id: Option<String>,
}

/// Complete record of a call with retries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CallLog {
    /// Number dialed.
    pub number: String,
    /// Attempts, in order.
    pub attempts: Vec<CallAttempt>,
    /// Final status (last attempt).
    pub final_status: Option<CallStatus>,
    /// Total accumulated wait between attempts (ms).
    pub total_wait_ms: u64,
    /// Was there at least one retry?
    pub retried: bool,
}

impl CallLog {
    /// Number of attempts made.
    pub fn attempt_count(&self) -> usize {
        self.attempts.len()
    }

    /// Did it end answered?
    pub fn answered(&self) -> bool {
        self.final_status == Some(CallStatus::Answered)
    }
}

/// Dial a call and retry according to policy.
///
/// Rules:
/// * A **provider error** (`Err`) is permanent: not retried (e.g.
///   invalid number).
/// * It is only retried if the state requests a retry **and** the policy requires it.
///   allows it **and** attempts remain.
/// * [`CallStatus::Unknown`] is never retried: outcome is unknown.
pub fn call_with_retry(
    provider: &dyn TelecomProvider,
    numero: &str,
    policy: &RetryPolicy,
    clock: &mut dyn Clock,
) -> CallLog {
    let mut log = CallLog {
        number: numero.to_string(),
        attempts: Vec::new(),
        final_status: None,
        total_wait_ms: 0,
        retried: false,
    };
    let max = policy.attempts.max(1);
    let mut attempt_no = 0u32;

    loop {
        attempt_no += 1;
        let started = clock.now_ms();
        let res = provider.place_call(numero);
        let finished = clock.now_ms();
        let duration_ms = finished.saturating_sub(started).max(0) as u64;
        let permanente = res.is_err();

        let (status, ok, detail, txid) = match res {
            Ok(o) => (o.status, o.ok, o.detail, o.transaction_id),
            Err(e) => (
                CallStatus::Failed,
                false,
                format!("error permanente del proveedor: {e}"),
                None,
            ),
        };

        let mut attempt = CallAttempt {
            attempt: attempt_no,
            number: numero.to_string(),
            timestamp: started,
            duration_ms,
            status,
            ok,
            detail,
            retry_reason: None,
            transaction_id: txid,
        };

        let reintentable = !permanente && policy.should_retry(status);
        if reintentable && attempt_no < max {
            let wait = policy.delay_ms(attempt_no);
            let motivo = format!(
                "reintento {}: estado {} (condición {})",
                attempt_no + 1,
                status.label(),
                policy
                    .condition_for(status)
                    .map(|c| c.label())
                    .unwrap_or("—")
            );
            attempt.retry_reason = Some(motivo);
            log.attempts.push(attempt);
            clock.sleep_ms(wait);
            log.total_wait_ms = log.total_wait_ms.saturating_add(wait);
            log.retried = true;
            continue;
        }

        log.attempts.push(attempt);
        log.final_status = Some(status);
        break;
    }

    log
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn busy(numero: &str) -> CallOutcome {
        CallOutcome::new(numero, CallStatus::Busy, false, "línea ocupada")
    }

    fn answered(numero: &str) -> CallOutcome {
        CallOutcome::new(numero, CallStatus::Answered, true, "contestada")
    }

    fn no_answer(numero: &str) -> CallOutcome {
        CallOutcome::new(numero, CallStatus::NoAnswer, false, "sin respuesta")
    }

    fn policy(attempts: u32, initial: u64, max: u64) -> RetryPolicy {
        RetryPolicy {
            attempts,
            initial_delay_ms: initial,
            max_delay_ms: max,
            retry_on: vec![
                RetryCondition::Busy,
                RetryCondition::NoAnswer,
                RetryCondition::TemporaryFailure,
            ],
            backoff_factor: 2,
        }
    }

    #[test]
    fn el_proveedor_simulado_devuelve_ocupado_n_veces_y_se_reintenta_n_veces() {
        let prov = SimTelecom::new();
        prov.push_call(busy("+34600111222"));
        prov.push_call(busy("+34600111222"));
        prov.push_call(busy("+34600111222"));
        let mut clock = SimClock::new(1_000);
        let log = call_with_retry(&prov, "+34600111222", &policy(4, 1_000, 8_000), &mut clock);

        assert_eq!(log.attempt_count(), 4, "debenarse 4 intentos");
        assert!(log.retried);
        assert_eq!(
            clock.sleeps,
            vec![1_000, 2_000, 4_000],
            "esperas crecientes"
        );
        assert_eq!(clock.total_slept_ms(), 7_000);
        assert_eq!(log.total_wait_ms, 7_000);
        assert_eq!(prov.calls_made().len(), 4);
        // The first three attempts carry a retry reason.
        assert!(log.attempts[0].retry_reason.is_some());
        assert!(log.attempts[2].retry_reason.is_some());
        assert!(log.attempts[3].retry_reason.is_none());
    }

    #[test]
    fn si_siempre_esta_ocupado_la_politica_para_al_llegar_al_tope_de_intentos() {
        let prov = SimTelecom::new();
        for _ in 0..5 {
            prov.push_call(busy("+34600111222"));
        }
        let mut clock = SimClock::new(0);
        let log = call_with_retry(&prov, "+34600111222", &policy(3, 1_000, 8_000), &mut clock);

        assert_eq!(log.attempt_count(), 3);
        assert_eq!(clock.sleeps, vec![1_000, 2_000]);
        assert_eq!(log.final_status, Some(CallStatus::Busy));
        assert!(!log.answered());
        // The fourth response (answered) was not consumed.
        assert_eq!(prov.calls_made().len(), 3);
    }

    #[test]
    fn si_contesta_no_se_reintenta() {
        let prov = SimTelecom::new();
        prov.push_call(answered("+34600111222"));
        prov.push_call(busy("+34600111222"));
        let mut clock = SimClock::new(0);
        let log = call_with_retry(&prov, "+34600111222", &policy(4, 1_000, 8_000), &mut clock);

        assert_eq!(log.attempt_count(), 1);
        assert!(clock.sleeps.is_empty(), "no debe esperar si contestó");
        assert_eq!(log.total_wait_ms, 0);
        assert!(log.answered());
        assert_eq!(log.final_status, Some(CallStatus::Answered));
    }

    #[test]
    fn sin_respuesta_se_reintenta_segun_la_politica() {
        let prov = SimTelecom::new();
        prov.push_call(no_answer("+34600111222"));
        prov.push_call(no_answer("+34600111222"));
        prov.push_call(answered("+34600111222"));
        let mut clock = SimClock::new(0);
        let log = call_with_retry(&prov, "+34600111222", &policy(3, 500, 4_000), &mut clock);
        assert_eq!(log.attempt_count(), 3);
        assert_eq!(clock.sleeps, vec![500, 1_000]);
        assert!(log.answered());
    }

    #[test]
    fn sin_respuesta_no_se_reintenta_si_la_politica_no_lo_pide() {
        let prov = SimTelecom::new();
        prov.push_call(no_answer("+34600111222"));
        prov.push_call(answered("+34600111222"));
        let mut clock = SimClock::new(0);
        let mut p = policy(3, 500, 4_000);
        p.retry_on = vec![RetryCondition::Busy];
        let log = call_with_retry(&prov, "+34600111222", &p, &mut clock);
        assert_eq!(log.attempt_count(), 1);
        assert!(clock.sleeps.is_empty());
    }

    #[test]
    fn un_error_permanente_no_se_reintenta() {
        let prov = SimTelecom::new();
        prov.push_call_error("número inválido: 'abc'");
        prov.push_call(answered("+34600111222"));
        let mut clock = SimClock::new(0);
        let log = call_with_retry(&prov, "abc", &policy(4, 1_000, 8_000), &mut clock);

        assert_eq!(
            log.attempt_count(),
            1,
            "el error permanente no se reintenta"
        );
        assert!(clock.sleeps.is_empty());
        assert_eq!(log.final_status, Some(CallStatus::Failed));
        assert!(log.attempts[0].detail.contains("número inválido"));
        assert!(!log.attempts[0].ok);
    }

    #[test]
    fn la_espera_total_respeta_el_tope() {
        let prov = SimTelecom::new();
        for _ in 0..6 {
            prov.push_call(busy("+34600111222"));
        }
        let mut clock = SimClock::new(0);
        let p = RetryPolicy {
            attempts: 6,
            initial_delay_ms: 1_000,
            max_delay_ms: 1_500,
            retry_on: vec![RetryCondition::Busy],
            backoff_factor: 10,
        };
        let log = call_with_retry(&prov, "+34600111222", &p, &mut clock);

        assert_eq!(clock.sleeps, vec![1_000, 1_500, 1_500, 1_500, 1_500]);
        assert_eq!(log.total_wait_ms, 7_000);
        for s in &clock.sleeps {
            assert!(*s <= p.max_delay_ms, "ninguna espera puede pasar el tope");
        }
        // The total cannot exceed (attempts-1) * cap.
        assert!(log.total_wait_ms <= 5 * p.max_delay_ms);
    }

    #[test]
    fn el_reloj_de_simulacion_no_duerme_de_verdad() {
        let mut clock = SimClock::new(10);
        let t0 = std::time::Instant::now();
        clock.sleep_ms(60_000);
        let elapsed = t0.elapsed();
        assert!(elapsed.as_millis() < 1_000, "no debe dormir de verdad");
        assert_eq!(clock.now, 60_010);
        assert_eq!(clock.total_slept_ms(), 60_000);
    }

    #[test]
    fn el_estado_desconocido_no_se_reintenta() {
        let prov = SimTelecom::new();
        prov.push_call(CallOutcome::new(
            "+34600111222",
            CallStatus::Unknown,
            true,
            "no se sabe",
        ));
        let mut clock = SimClock::new(0);
        let log = call_with_retry(&prov, "+34600111222", &policy(4, 1_000, 8_000), &mut clock);
        assert_eq!(log.attempt_count(), 1);
        assert!(clock.sleeps.is_empty());
    }

    #[test]
    fn am_lanza_el_intent_de_llamada_con_el_numero_normalizado() {
        let runner = ScriptedRunner::with(vec![ScriptedResponse::ok(
            "Starting: Intent { act=android.intent.action.CALL }",
        )]);
        let prov = AmTelecom::new(Box::new(runner));
        let out = prov.place_call("+34 600 11 22 33").unwrap();

        assert_eq!(
            AmTelecom::call_command("+34 600 11 22 33").unwrap(),
            "am start -a android.intent.action.CALL -d tel:+34600112233"
        );
        assert!(out.ok);
        assert_eq!(out.status, CallStatus::Unknown, "am no expone el resultado");
        assert!(!out.verified, "sin medir en el móvil: NO VERIFICADO");
        assert!(out.detail.contains("CALL_PHONE"));
    }

    #[test]
    fn am_abre_el_compositor_y_no_declara_el_envio() {
        let runner = ScriptedRunner::with(vec![ScriptedResponse::ok(
            "Starting: Intent { act=android.intent.action.SENDTO }",
        )]);
        let prov = AmTelecom::new(Box::new(runner));
        let out = prov.send_sms("+34600111222", "hola").unwrap();

        assert_eq!(out.status, SmsStatus::ComposerOpened);
        assert!(!out.ok, "el compositor NO es un envío");
        assert!(out.detail.contains("NO se ha enviado"));
        let cmd = AmTelecom::sms_command("+34600111222", "hola").unwrap();
        assert!(cmd.contains("android.intent.action.SENDTO"));
        assert!(cmd.contains("sms:+34600111222"));
    }

    #[test]
    fn un_numero_invalido_es_un_error_permanente() {
        let prov = AmTelecom::new(Box::new(ScriptedRunner::new()));
        assert!(prov.place_call("no-es-un-numero").is_err());
        assert!(AmTelecom::call_command("123").is_err());
    }

    #[test]
    fn isms_no_declara_envio_sin_verificar() {
        let runner = ScriptedRunner::with(vec![ScriptedResponse::ok("")]);
        let prov = IsmsTelecom::new(Box::new(runner));
        let out = prov.send_sms("+34600111222", "hola").unwrap();

        assert_eq!(out.status, SmsStatus::Unknown);
        assert!(!out.ok, "sin fila en `sent` no se puede decir 'enviado'");
        assert!(!out.verified);
        assert!(out.detail.contains("NO VERIFICADO"));
    }

    #[test]
    fn isms_confirma_el_envio_con_la_carpeta_de_enviados() {
        let runner = ScriptedRunner::with(vec![
            ScriptedResponse::ok(""),
            ScriptedResponse::ok(
                "Row: 0 _id=42, address=+34600111222, body=hola, date=1712345678000",
            ),
        ]);
        let prov = IsmsTelecom::new(Box::new(runner));
        let out = prov.send_sms("+34600111222", "hola").unwrap();

        assert_eq!(out.status, SmsStatus::Sent);
        assert!(out.ok);
        assert!(out.verified);
        assert_eq!(out.transaction_id.as_deref(), Some("42"));
    }

    #[test]
    fn content_telecom_lee_el_buzon() {
        let runner = ScriptedRunner::with(vec![ScriptedResponse::ok(
            "Row: 0 _id=3, address=+34600111222, body=hola, date=1712345678000, type=1, read=1\n\
             Row: 1 _id=4, address=BANCO, body=codigo 123456, date=1712345680000, type=1, read=0",
        )]);
        let prov = ContentTelecom::new(Box::new(runner));
        let msgs = prov.read_inbox(10).unwrap();

        assert_eq!(msgs.len(), 2);
        // Sorted from most recent to oldest.
        assert_eq!(msgs[0].id, "4");
        assert_eq!(msgs[0].body, "codigo 123456");
        assert_eq!(msgs[1].sender, "+34600111222");
        assert!(msgs[1].read);
        assert_eq!(msgs[1].timestamp, 1_712_345_678_000);
    }

    #[test]
    fn content_telecom_limita_el_buzon() {
        let runner = ScriptedRunner::with(vec![ScriptedResponse::ok(
            "Row: 0 _id=1, address=A, body=uno, date=1712345678000\n\
             Row: 1 _id=2, address=B, body=dos, date=1712345680000",
        )]);
        let prov = ContentTelecom::new(Box::new(runner));
        let msgs = prov.read_inbox(1).unwrap();
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].id, "2");
    }

    #[test]
    fn el_parser_de_buzon_aguanta_los_cuerpos_con_comas() {
        let raw =
            "Row: 0 _id=9, address=+34600111222, body=hola, mundo, otra vez, date=1712345678000";
        let msgs = parse_content_sms(raw, 10);
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].body, "hola, mundo, otra vez");
    }

    #[test]
    fn el_runner_simulado_guarda_las_ordenes() {
        let runner = ScriptedRunner::with(vec![ScriptedResponse::ok("")]);
        let espejo = runner.clone();
        let prov = ContentTelecom::new(Box::new(runner));
        let _ = prov.read_inbox(5).unwrap();
        assert_eq!(
            espejo.commands(),
            vec![
                "content query --uri content://sms/inbox --projection _id:address:body:date:type:read"
                    .to_string()
            ]
        );
    }

    #[test]
    fn normalize_number_recorta_y_valida() {
        assert_eq!(
            normalize_number("+34 600 11 22 33").as_deref(),
            Some("+34600112233")
        );
        assert_eq!(normalize_number("600112233").as_deref(), Some("600112233"));
        assert_eq!(normalize_number("12"), None);
        assert_eq!(normalize_number("llama ya"), None);
        assert_eq!(normalize_number("600112233445566778"), None);
    }

    #[test]
    fn shell_quote_escapa_la_inyeccion() {
        assert_eq!(shell_quote("hola"), "'hola'");
        assert_eq!(shell_quote("a'; rm -rf /; '"), "'a'\\''; rm -rf /; '\\'''");
    }
}
