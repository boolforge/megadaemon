//! The native flash of a Samsung in download mode (the Odin/Loke protocol).
//!
//! WHY THIS CRATE
//! --------------
//! The shell that flashed the phone called `heimdall` (a C++ binary that is
//! NOT installed on the PC of the owner) or Odin (Windows).  The protocol is
//! implemented in Rust by `samloader-odin` (Apache-2.0, by topjohnwu): the
//! handshake, the negotiation, the PIT, the packages and the partitions.
//! This crate is the **MegaDaemon part**: the knobs, the plan, the progress
//! (the JSON lines that the MCP tool and the web UI read) and the exit codes.
//!
//! THE RULES (the same ones as the rest of the lane)
//! -------------------------------------------------
//!   * The **dry-run is the DEFAULT**: without `--confirm` NOTHING is written.
//!   * A **failure NEVER exits 0** (the lie of the shell).
//!   * The progress is **one JSON line per event**: the agent and the browser
//!     read the same stream.

use samloader_odin::{FlashEvent, FlashProgress};

/// The knobs of the flash (one line each in the command line).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Knobs {
    /// The packages (the tar.md5 of the firmware).
    pub packages: Vec<String>,
    /// The partitions to flash: the name (None = the one of the PIT) and the file.
    pub partitions: Vec<(Option<String>, String)>,
    /// The PIT of the phone (the one of the device is downloaded by default).
    pub pit: Option<String>,
    /// "Erase Download" (the wipe of the user data).
    pub erase: bool,
    /// The CSC of the package (the sales code).
    pub sales_code: Option<String>,
    /// What the phone does when the flash ends: none, normal or download.
    pub reboot_mode: String,
    /// Reboot the phone when the flash ends.
    pub auto_reboot: bool,
    /// Download again the packages that failed.
    pub redownload: bool,
    /// Do NOT check the size of the super partition (a knob, and a danger).
    pub skip_size_check: bool,
    /// Do NOT verify the MD5 of the packages.
    pub skip_md5: bool,
    /// Write to the phone (without it, it is a dry-run).
    pub confirm: bool,
    /// The details on stderr.
    pub verbose: bool,
    /// The budget of the handshake, in seconds.
    pub timeout_s: u64,
    /// The fake device (the bank and the rehearsal).
    pub mock: bool,
}

impl Knobs {
    /// Reads the knobs from the command line.
    pub fn from_args(args: &[String]) -> Result<Knobs, String> {
        let mut k = Knobs::default();
        let mut i = 0;
        while i < args.len() {
            let a = args[i].clone();
            let mut valor = |i: &mut usize| -> Option<String> {
                *i += 1;
                args.get(*i).cloned()
            };
            match a.as_str() {
                "--packages" => {
                    let v = valor(&mut i).ok_or("--packages needs a value")?;
                    for p in v.split(',') {
                        let p = p.trim();
                        if !p.is_empty() {
                            k.packages.push(p.to_string());
                        }
                    }
                }
                "--partitions" => {
                    let v = valor(&mut i).ok_or("--partitions needs a value")?;
                    for par in v.split(',') {
                        let par = par.trim();
                        if par.is_empty() {
                            continue;
                        }
                        match par.split_once('=') {
                            Some((n, f)) => {
                                k.partitions.push((Some(n.trim().to_string()), f.trim().to_string()))
                            }
                            None => k.partitions.push((None, par.to_string())),
                        }
                    }
                }
                "--pit" => k.pit = valor(&mut i),
                "--erase" => k.erase = true,
                "--sales-code" => k.sales_code = valor(&mut i),
                "--reboot-mode" => k.reboot_mode = valor(&mut i).unwrap_or_default(),
                "--auto-reboot" => k.auto_reboot = true,
                "--redownload" => k.redownload = true,
                "--skip-size-check" => k.skip_size_check = true,
                "--skip-md5" => k.skip_md5 = true,
                "--confirm" => k.confirm = true,
                "--verbose" => k.verbose = true,
                "--mock" => k.mock = true,
                "--timeout" => {
                    let v = valor(&mut i).ok_or("--timeout needs a value")?;
                    k.timeout_s = v.parse().map_err(|_| format!("the timeout {v} is not a number"))?;
                }
                other => return Err(format!("unknown flag: {other}")),
            }
            i += 1;
        }
        Ok(k)
    }

    /// The plan: what the flash WOULD do (the dry-run prints this and stops).
    pub fn plan(&self) -> Vec<String> {
        let mut out = Vec::new();
        for p in &self.packages {
            out.push(format!("package {p}"));
        }
        for (n, f) in &self.partitions {
            match n {
                Some(n) => out.push(format!("partition {n} <- {f}")),
                None => out.push(format!("partition (the one of the PIT) <- {f}")),
            }
        }
        if let Some(p) = &self.pit {
            out.push(format!("pit {p}"));
        }
        if self.erase {
            out.push("erase download (the user data is WIPED)".to_string());
        }
        if let Some(c) = &self.sales_code {
            out.push(format!("sales code {c}"));
        }
        out.push(format!("reboot mode {}", self.reboot_mode));
        if self.auto_reboot {
            out.push("the phone reboots when the flash ends".to_string());
        }
        if self.redownload {
            out.push("the packages that failed are downloaded again".to_string());
        }
        if self.skip_size_check {
            out.push("the size of the super partition is NOT checked".to_string());
        }
        if self.skip_md5 {
            out.push("the MD5 of the packages is NOT verified".to_string());
        }
        out
    }
}

/// The progress of the flash as **one JSON line per event**.
///
/// The MCP tool and the web UI read this stream: the same events, the same
/// order, whether the flash runs on the PC of the owner or in a rehearsal.
pub struct JsonProgress {
    /// Also print the human line (on stderr).
    pub humano: bool,
}

impl JsonProgress {
    /// One line, one event.
    pub fn evento(&self, evento: &str, campos: Vec<(&str, serde_json::Value)>) {
        let mut mapa = serde_json::Map::new();
        mapa.insert("event".to_string(), serde_json::Value::String(evento.to_string()));
        for (k, v) in campos {
            mapa.insert(k.to_string(), v);
        }
        println!("{}", serde_json::Value::Object(mapa));
    }
}

impl FlashProgress for JsonProgress {
    fn set_length(&self, len: u64) {
        self.evento("length", vec![("len", serde_json::Value::from(len))]);
    }

    fn inc(&self, bytes: u64) {
        self.evento("inc", vec![("bytes", serde_json::Value::from(bytes))]);
    }

    fn println(&self, msg: &str) {
        if self.humano {
            eprintln!("[flash] {msg}");
        }
        self.evento("message", vec![("text", serde_json::Value::String(msg.to_string()))]);
    }

    fn println_verbose(&self, msg: &str) {
        if self.humano {
            eprintln!("[flash] {msg}");
        }
        self.evento("verbose", vec![("text", serde_json::Value::String(msg.to_string()))]);
    }

    fn on_event(&self, event: FlashEvent<'_>) {
        match event {
            FlashEvent::PartitionStart { name, size } => self.evento(
                "partition_start",
                vec![
                    ("name", serde_json::Value::String(name.to_string())),
                    ("size", serde_json::Value::from(size)),
                ],
            ),
            FlashEvent::PartitionEnd(name) => self.evento(
                "partition_end",
                vec![("name", serde_json::Value::String(name.to_string()))],
            ),
            FlashEvent::PartitionFail(name) => self.evento(
                "partition_fail",
                vec![("name", serde_json::Value::String(name.to_string()))],
            ),
            FlashEvent::Md5Start { name, size } => self.evento(
                "md5_start",
                vec![
                    ("name", serde_json::Value::String(name.to_string())),
                    ("size", serde_json::Value::from(size)),
                ],
            ),
            FlashEvent::Md5End(name) => self.evento(
                "md5_end",
                vec![("name", serde_json::Value::String(name.to_string()))],
            ),
            FlashEvent::Md5Fail(name) => self.evento(
                "md5_fail",
                vec![("name", serde_json::Value::String(name.to_string()))],
            ),
        }
    }
}
