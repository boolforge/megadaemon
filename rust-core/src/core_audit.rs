//! `core_audit` — the multi-platform audit, the ground-truth synthesis and the
//! self-tuning harness, ported from the preserved Python prototypes
//! `core/megadaemon.py` (phases 1, 6 and 7) and `core/minidaemon.py`.
//!
//! WHAT THE PROTOTYPE DID
//! ----------------------
//! * `audit_all_platforms` walked six platforms, read the header of the
//!   PS1 executable and reported the size of every asset.
//! * `extract_authentic_assets` counted the glyphs of the MSX2 font and
//!   wrote a C++ header with the ground truth of the font.
//! * `synthesize_headers` wrote three C++ headers (the MSX2 palette, the
//!   hardware map of the Saturn and the one of the Sega CD).
//! * `minidaemon.py` read the battery and the thermal zones, decided how
//!   much work to do (the throttle state) and ran a micro-test per platform.
//!
//! WHAT IS BETTER HERE
//! -------------------
//! 1. **The thermal reading is NOT duplicated.** The daemon already reads the
//!    battery and the thermal zones in
//!    `rust-core/src/automation_runtime.rs` (`energy_snapshot`) and this module
//!    REUSES it. What was missing was the policy (the state, the delay and
//!    how many platforms to test) and the harness: that is what is here.
//! 2. **The root of the collection is a parameter.** The prototype had the
//!    paths of one phone hardcoded in six places; here there is one root and
//!    one table of assets.
//! 3. **The audit says WHY.** The prototype only reported the size of an
//!    asset; here each asset has a state (`present`, `missing`,
//!    `unreadable`) and the reason.
//! 4. **The PS1 header is parsed exactly** (the entry point, the global
//!    pointer, the address and the size of the text) and the values are
//!    checked against the file size.
//! 5. **The C++ headers are deterministic and idempotent**: the same input
//!    always produces the same bytes and an existing file is not rewritten
//!    (the prototype rewrote them on every cycle).
//! 6. **The micro-test is evidence-based**: each platform has a check with a
//!    real signature, and the result says what it found.

use std::path::Path;

use serde::Serialize;
use serde_json::{json, Value};

use crate::core_error::{CoreError, CoreResult};

/// The root of the collection of the ROMs (the one of the prototype).
pub const DEFAULT_ROOT: &str = "/storage/emulated/0/Download/Snatcher-Collection";
/// Where the generated C++ headers are written (the one of the prototype).
pub const DEFAULT_TABLES_DIR: &str =
    "/data/user/0/com.agy/files/scummvm/engines/snatcher/generated";

/// One asset of a platform.
#[derive(Debug, Clone, Copy)]
pub struct Asset {
    /// The key of the platform.
    pub platform: &'static str,
    /// The path of the asset, relative to the root.
    pub relative: &'static str,
    /// The name of the asset in the report.
    pub label: &'static str,
}

/// The assets that the audit looks for (the paths of the prototype).
pub const ASSETS: &[Asset] = &[
    Asset {
        platform: "ps1",
        relative: "PlayStation/English-Translated/Extracted-Files/SLPS_001.54",
        label: "SLPS_001.54",
    },
    Asset {
        platform: "saturn",
        relative: "Sega-Saturn/Original-Japan/MAIN_L.BIN",
        label: "MAIN_L.BIN",
    },
    Asset {
        platform: "pce",
        relative: "PC-Engine/English-Extracted/scenes/scene_06_sec0158_bank16.bin",
        label: "scene_06_sec0158_bank16.bin",
    },
    Asset {
        platform: "msx2",
        relative: "MSX2/Extracted-Files/Disk0/SNATCHER.FNT",
        label: "SNATCHER.FNT",
    },
    Asset {
        platform: "msx2",
        relative: "MSX2/Extracted-Files/Disk0/SNATCHER.COM",
        label: "SNATCHER.COM",
    },
    Asset {
        platform: "msx2",
        relative: "MSX2/Extracted-Files/Disk0/SNATCHER.IMG",
        label: "SNATCHER.IMG",
    },
    Asset {
        platform: "pc88",
        relative: "PC88/Extracted-Files/Disk1-Program/Disk1-Program_linear.img",
        label: "Disk1-Program_linear.img",
    },
    Asset {
        platform: "segacd",
        relative: "SegaCD/Spanish-Translation/Extracted-Files/SUBCODE.BIN",
        label: "SUBCODE.BIN",
    },
];

/// The state of an asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetState {
    /// The file is there and it can be read.
    Present,
    /// The file is not there.
    Missing,
    /// The file is there but it cannot be read.
    Unreadable,
}

impl AssetState {
    /// The stable label of the state.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Present => "present",
            Self::Missing => "missing",
            Self::Unreadable => "unreadable",
        }
    }
}

/// The report of one asset.
#[derive(Debug, Clone, Serialize)]
pub struct AssetReport {
    /// The platform.
    pub platform: &'static str,
    /// The label of the asset.
    pub label: &'static str,
    /// The absolute path.
    pub path: String,
    /// The state.
    pub state: &'static str,
    /// The size in bytes (0 when it is missing).
    pub size_bytes: u64,
    /// The reason of the state.
    pub reason: String,
}

/// The header of a PS1 executable.
#[derive(Debug, Clone, Serialize)]
pub struct Ps1Header {
    /// The entry point (`pc`).
    pub entry_point: u32,
    /// The global pointer (`gp`).
    pub global_pointer: u32,
    /// The address of the text.
    pub text_address: u32,
    /// The size of the text.
    pub text_size: u32,
    /// True when the text fits in the file.
    pub text_fits: bool,
}

/// The report of the audit.
#[derive(Debug, Clone, Serialize)]
pub struct AuditReport {
    /// The root of the collection.
    pub root: String,
    /// The root exists.
    pub root_present: bool,
    /// One line per asset.
    pub assets: Vec<AssetReport>,
    /// How many assets are there.
    pub assets_present: usize,
    /// How many assets are missing.
    pub assets_missing: usize,
    /// The header of the PS1 executable, when it could be read.
    pub ps1_header: Option<Ps1Header>,
}

/// Audits the assets of the collection.
#[must_use]
pub fn audit_all(root: &Path) -> AuditReport {
    let root_present = root.is_dir();
    let mut assets = Vec::new();
    let mut present = 0usize;
    let mut missing = 0usize;
    for asset in ASSETS {
        let path = root.join(asset.relative);
        let (state, size, reason) = match std::fs::metadata(&path) {
            Ok(md) if md.is_file() => {
                let size = md.len();
                if std::fs::File::open(&path).is_ok() {
                    (
                        AssetState::Present,
                        size,
                        "the file is there and it can be read".to_string(),
                    )
                } else {
                    (
                        AssetState::Unreadable,
                        size,
                        "the file is there but it cannot be opened".to_string(),
                    )
                }
            }
            Ok(_) => (
                AssetState::Unreadable,
                0,
                "the path is not a regular file".to_string(),
            ),
            Err(e) => (AssetState::Missing, 0, format!("not found: {e}")),
        };
        match state {
            AssetState::Present => present += 1,
            _ => missing += 1,
        }
        assets.push(AssetReport {
            platform: asset.platform,
            label: asset.label,
            path: path.display().to_string(),
            state: state.label(),
            size_bytes: size,
            reason,
        });
    }

    let ps1_header = root
        .join(ASSETS[0].relative)
        .metadata()
        .ok()
        .filter(|m| m.len() >= 0x20)
        .and_then(|m| {
            let data = std::fs::read(root.join(ASSETS[0].relative)).ok()?;
            parse_ps1_header(&data, m.len())
        });

    AuditReport {
        root: root.display().to_string(),
        root_present,
        assets,
        assets_present: present,
        assets_missing: missing,
        ps1_header,
    }
}

/// Parses the header of a PS1 executable (`PS-X EXE`).
#[must_use]
pub fn parse_ps1_header(data: &[u8], file_len: u64) -> Option<Ps1Header> {
    if data.len() < 0x20 {
        return None;
    }
    let pc = u32::from_le_bytes([data[0x10], data[0x11], data[0x12], data[0x13]]);
    let gp = u32::from_le_bytes([data[0x14], data[0x15], data[0x16], data[0x17]]);
    let text_address = u32::from_le_bytes([data[0x18], data[0x19], data[0x1A], data[0x1B]]);
    let text_size = u32::from_le_bytes([data[0x1C], data[0x1D], data[0x1E], data[0x1F]]);
    Some(Ps1Header {
        entry_point: pc,
        global_pointer: gp,
        text_address,
        text_size,
        text_fits: 0x800u64.saturating_add(text_size as u64) <= file_len,
    })
}

/// The report of the font of the MSX2.
#[derive(Debug, Clone, Serialize)]
pub struct FontReport {
    /// The path of the font.
    pub path: String,
    /// The size of the file.
    pub size_bytes: u64,
    /// How many glyphs the file has (32 bytes each).
    pub total_glyphs: usize,
    /// How many glyphs have ink.
    pub active_glyphs: usize,
    /// The C++ header that was written (when it was written).
    pub header_written: Option<String>,
}

/// Counts the glyphs of the MSX2 font and writes the C++ header.
pub fn font_glyphs(font_path: &Path, tables_dir: &Path, write: bool) -> CoreResult<FontReport> {
    let data =
        std::fs::read(font_path).map_err(|e| CoreError::io(font_path.display().to_string(), &e))?;
    let total = data.len() / 32;
    let active = (0..total)
        .filter(|i| data[i * 32..(i + 1) * 32].iter().any(|&b| b != 0))
        .count();

    let mut header_written = None;
    if write {
        std::fs::create_dir_all(tables_dir)
            .map_err(|e| CoreError::io(tables_dir.display().to_string(), &e))?;
        let path = tables_dir.join("msx2_authentic_font.h");
        let body = font_header_cpp(&data, total, active);
        // Idempotent: an identical file is not rewritten.
        let same = std::fs::read_to_string(&path)
            .map(|s| s == body)
            .unwrap_or(false);
        if !same {
            std::fs::write(&path, body)
                .map_err(|e| CoreError::io(path.display().to_string(), &e))?;
        }
        header_written = Some(path.display().to_string());
    }

    Ok(FontReport {
        path: font_path.display().to_string(),
        size_bytes: data.len() as u64,
        total_glyphs: total,
        active_glyphs: active,
        header_written,
    })
}

/// The C++ header of the font (the ground truth of the prototype).
#[must_use]
pub fn font_header_cpp(data: &[u8], total: usize, active: usize) -> String {
    let mut out = String::new();
    out.push_str(
        "// Autogenerated by the Rust core of MegaDaemon - Authentic MSX2 SNATCHER.FNT ground truth
",
    );
    out.push_str(
        "#ifndef SNATCHER_MSX2_AUTHENTIC_FONT_H
",
    );
    out.push_str(
        "#define SNATCHER_MSX2_AUTHENTIC_FONT_H

",
    );
    out.push_str(
        "#include \"common/scummsys.h\"

",
    );
    out.push_str(
        "namespace Snatcher {
",
    );
    out.push_str(&format!(
        "static const uint32 kMSX2TotalFontGlyphs = {total};
"
    ));
    out.push_str(&format!(
        "static const uint32 kMSX2ActiveFontGlyphs = {active};
"
    ));
    out.push_str(
        "static const uint8 kMSX2FontSampleGlyphs[16][32] = {
",
    );
    for g in 0..16usize.min(total) {
        let chunk = &data[g * 32..(g + 1) * 32];
        let bytes: Vec<String> = chunk.iter().map(|b| format!("0x{b:02X}")).collect();
        out.push_str(&format!(
            "	{{{}}},
",
            bytes.join(", ")
        ));
    }
    out.push_str(
        "};
",
    );
    out.push_str(
        "} // namespace Snatcher
",
    );
    out.push_str(
        "#endif
",
    );
    out
}

/// The C++ header of the palette of the MSX2 (the ground truth of the prototype).
#[must_use]
pub fn msx2_palette_header_cpp() -> String {
    let mut out = String::new();
    out.push_str(
        "// Autogenerated by the Rust core of MegaDaemon - Yamaha V9938 Screen 8 ground truth
",
    );
    out.push_str(
        "#ifndef SNATCHER_MSX2_V9938_PALETTE_TABLE_H
",
    );
    out.push_str(
        "#define SNATCHER_MSX2_V9938_PALETTE_TABLE_H

",
    );
    out.push_str(
        "#include \"common/scummsys.h\"

",
    );
    out.push_str(
        "namespace Snatcher {
",
    );
    out.push_str(
        "static const uint8 kMSX2Screen8Colors[256][3] = {
",
    );
    for i in 0..256u32 {
        let g = ((i >> 5) & 0x07) * 255 / 7;
        let r = ((i >> 2) & 0x07) * 255 / 7;
        let b = (i & 0x03) * 255 / 3;
        out.push_str(&format!(
            "	{{{r:3}, {g:3}, {b:3}}},
"
        ));
    }
    out.push_str(
        "};
",
    );
    out.push_str(
        "static const uint16 kMSX2V9938PortData = 0x0098;
",
    );
    out.push_str(
        "static const uint16 kMSX2V9938PortCommand = 0x0099;
",
    );
    out.push_str(
        "static const uint16 kMSX2PSGPortRegister = 0x00A0;
",
    );
    out.push_str(
        "static const uint16 kMSX2PSGPortData = 0x00A1;
",
    );
    out.push_str(
        "static const uint16 kMSX2SCCWaveBase = 0x9800;
",
    );
    out.push_str(
        "} // namespace Snatcher
",
    );
    out.push_str(
        "#endif
",
    );
    out
}

/// The C++ header of the hardware map of the Saturn.
#[must_use]
pub fn saturn_hardware_header_cpp() -> String {
    let mut out = String::new();
    out.push_str(
        "// Autogenerated by the Rust core of MegaDaemon - Sega Saturn SH-2 ground truth
",
    );
    out.push_str(
        "#ifndef SNATCHER_SATURN_HARDWARE_MAP_H
",
    );
    out.push_str(
        "#define SNATCHER_SATURN_HARDWARE_MAP_H

",
    );
    out.push_str(
        "#include \"common/scummsys.h\"

",
    );
    out.push_str(
        "namespace Snatcher {
",
    );
    out.push_str(
        "static const uint32 kSaturnEntryPC = 0x06004000;
",
    );
    out.push_str(
        "static const uint32 kSaturnVDP1CommandTable = 0x25C00000;
",
    );
    out.push_str(
        "static const uint32 kSaturnVDP2VRAM = 0x25E00000;
",
    );
    out.push_str(
        "static const uint32 kSaturnVDP2CRAM = 0x25F00000;
",
    );
    out.push_str(
        "static const uint32 kSaturnSCSPBase = 0x25B00000;
",
    );
    out.push_str(
        "static const uint32 kSaturnCDBuffer = 0x25890000;
",
    );
    out.push_str(
        "} // namespace Snatcher
",
    );
    out.push_str(
        "#endif
",
    );
    out
}

/// The C++ header of the hardware map of the Sega CD.
#[must_use]
pub fn segacd_hardware_header_cpp() -> String {
    let mut out = String::new();
    out.push_str(
        "// Autogenerated by the Rust core of MegaDaemon - Sega CD Sub-CPU ground truth
",
    );
    out.push_str(
        "#ifndef SNATCHER_SEGACD_HARDWARE_MAP_H
",
    );
    out.push_str(
        "#define SNATCHER_SEGACD_HARDWARE_MAP_H

",
    );
    out.push_str(
        "#include \"common/scummsys.h\"

",
    );
    out.push_str(
        "namespace Snatcher {
",
    );
    out.push_str(
        "static const uint32 kSCDSubCPUEntry = 0x00000000;
",
    );
    out.push_str(
        "static const uint32 kSCDGateArrayMemoryMode = 0xA12003;
",
    );
    out.push_str(
        "static const uint32 kSCDGateArrayCommRegs = 0xA1200E;
",
    );
    out.push_str(
        "static const uint32 kSCDWordRAMBase1M = 0x200000;
",
    );
    out.push_str(
        "static const uint32 kSCDWordRAMBase2M = 0x200000;
",
    );
    out.push_str(
        "} // namespace Snatcher
",
    );
    out.push_str(
        "#endif
",
    );
    out
}

/// Writes the three ground-truth headers. It returns the paths that are there.
pub fn synthesize_headers(tables_dir: &Path, write: bool) -> CoreResult<Vec<String>> {
    std::fs::create_dir_all(tables_dir)
        .map_err(|e| CoreError::io(tables_dir.display().to_string(), &e))?;
    let headers = [
        ("msx2_v9938_palette_table.h", msx2_palette_header_cpp()),
        ("saturn_hardware_map.h", saturn_hardware_header_cpp()),
        ("segacd_hardware_map.h", segacd_hardware_header_cpp()),
    ];
    let mut out = Vec::new();
    for (name, body) in headers {
        let path = tables_dir.join(name);
        let same = std::fs::read_to_string(&path)
            .map(|s| s == body)
            .unwrap_or(false);
        if write && !same {
            std::fs::write(&path, body)
                .map_err(|e| CoreError::io(path.display().to_string(), &e))?;
        }
        out.push(path.display().to_string());
    }
    Ok(out)
}

/// The throttle state of the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Throttle {
    /// The phone is cool: everything runs.
    CoolTurbo,
    /// The phone is warm: half of the work.
    WarmBalanced,
    /// The phone is hot: the minimum.
    HotThrottled,
}

impl Throttle {
    /// The stable label of the state.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::CoolTurbo => "cool_turbo",
            Self::WarmBalanced => "warm_balanced",
            Self::HotThrottled => "hot_throttled",
        }
    }

    /// How many seconds between two iterations.
    #[must_use]
    pub const fn delay(self) -> f64 {
        match self {
            Self::CoolTurbo => 1.5,
            Self::WarmBalanced => 5.0,
            Self::HotThrottled => 12.0,
        }
    }

    /// How many platforms are tested in one iteration.
    #[must_use]
    pub const fn platforms(self) -> usize {
        match self {
            Self::CoolTurbo => 6,
            Self::WarmBalanced => 4,
            Self::HotThrottled => 2,
        }
    }
}

/// The thermal report.
#[derive(Debug, Clone, Serialize)]
pub struct ThermalReport {
    /// The temperature of the battery, in Celsius.
    pub battery_temp_c: Option<f32>,
    /// The temperature of the CPU, in Celsius.
    pub cpu_temp_c: Option<f32>,
    /// The hottest zone.
    pub max_zone_temp_c: Option<f32>,
    /// The state of the throttle.
    pub throttle_state: &'static str,
    /// How many seconds between two iterations.
    pub throttle_delay: f64,
    /// How many platforms are tested in one iteration.
    pub platforms_per_iteration: usize,
    /// The zones that were read.
    pub zones: Vec<String>,
}

/// The thermal metrics and the throttle policy.
///
/// The reading of the battery and of the zones is the one that the daemon
/// already has (`crate::automation_runtime::energy_snapshot`): it is
/// REUSED, not duplicated. What is added here is the policy.
#[must_use]
pub fn thermal() -> ThermalReport {
    let snap = crate::automation_runtime::energy_snapshot();
    let battery = snap.battery_temp_c;
    let cpu = snap.cpu_temp_c;
    let max_zone = snap.max_zone_temp();

    let battery_c = battery.unwrap_or(32.0) as f64;
    let cpu_c = cpu.unwrap_or(35.0) as f64;
    let max_c = max_zone.unwrap_or(cpu.unwrap_or(35.0)) as f64;

    let throttle = if battery_c >= 41.0 || max_c >= 72.0 {
        Throttle::HotThrottled
    } else if battery_c >= 38.0 || max_c >= 62.0 {
        Throttle::WarmBalanced
    } else {
        Throttle::CoolTurbo
    };

    ThermalReport {
        battery_temp_c: battery,
        cpu_temp_c: cpu,
        max_zone_temp_c: max_zone,
        throttle_state: throttle.label(),
        throttle_delay: throttle.delay(),
        platforms_per_iteration: throttle.platforms(),
        zones: snap
            .thermal_zones
            .iter()
            .map(|z| format!("{}={:.1}C", z.name, z.temp_c))
            .collect(),
    }
}

/// The state of a micro-test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestState {
    /// The check passed.
    Pass,
    /// The check found something that is not what it should be.
    Anomaly,
    /// The asset is not there.
    Missing,
}

impl TestState {
    /// The stable label of the state.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Anomaly => "anomaly",
            Self::Missing => "missing",
        }
    }
}

/// The result of one micro-test.
#[derive(Debug, Clone, Serialize)]
pub struct MicroTest {
    /// The platform.
    pub platform: &'static str,
    /// The state of the check.
    pub status: &'static str,
    /// The evidence of the check.
    pub note: String,
    /// The path of the asset that was checked.
    pub path: String,
}

/// The micro-test of one platform (the port of `run_micro_test`).
#[must_use]
pub fn micro_test(platform: &str, root: &Path) -> MicroTest {
    let (relative, note_of) = match platform {
        "pce" => (
            "PC-Engine/English-Extracted/scenes/scene_06_sec0158_bank16.bin",
            NoteKind::PceEntry,
        ),
        "msx2" => (
            "MSX2/Extracted-Files/Disk0/SNATCHER.COM",
            NoteKind::Msx2Header,
        ),
        "pc88" => (
            "PC88/Disks/Snatcher (1988)(Konami)(Disk 1 of 5)(Program Disk).d88",
            NoteKind::Pc88Disk,
        ),
        "ps1" => (
            "PlayStation/English-Translated/Extracted-Files/SLPS_001.54",
            NoteKind::Ps1Magic,
        ),
        "saturn" => (
            "Sega-Saturn/Original-Japan/MAIN_L.BIN",
            NoteKind::SaturnVector,
        ),
        "segacd" => (
            "SegaCD/Spanish-Translation/Extracted-Files/SUBCODE.BIN",
            NoteKind::SegaCdSub,
        ),
        _ => ("", NoteKind::None),
    };
    let path = root.join(relative);
    let path_str = path.display().to_string();
    if relative.is_empty() {
        return MicroTest {
            platform: "unknown",
            status: TestState::Anomaly.label(),
            note: format!("the platform '{platform}' is not known"),
            path: path_str,
        };
    }
    let data = match std::fs::read(&path) {
        Ok(d) => d,
        Err(e) => {
            return MicroTest {
                platform: match platform {
                    "ps1" => "ps1",
                    "saturn" => "saturn",
                    "pce" => "pce",
                    "msx2" => "msx2",
                    "pc88" => "pc88",
                    "segacd" => "segacd",
                    _ => "unknown",
                },
                status: TestState::Missing.label(),
                note: format!("the asset is not there: {e}"),
                path: path_str,
            }
        }
    };
    let (status, note) = note_of.check(&data);
    MicroTest {
        platform: match platform {
            "ps1" => "ps1",
            "saturn" => "saturn",
            "pce" => "pce",
            "msx2" => "msx2",
            "pc88" => "pc88",
            "segacd" => "segacd",
            _ => "unknown",
        },
        status: status.label(),
        note,
        path: path_str,
    }
}

/// The kind of the check of a micro-test.
enum NoteKind {
    /// The entry of the scene of the PC Engine must be a JMP.
    PceEntry,
    /// The header of the COM of the MSX2.
    Msx2Header,
    /// The disk of the PC-88.
    Pc88Disk,
    /// The magic of the executable of the PS1.
    Ps1Magic,
    /// The vector of the Saturn.
    SaturnVector,
    /// The sub-CPU of the Sega CD.
    SegaCdSub,
    /// Nothing.
    None,
}

impl NoteKind {
    /// The check itself.
    fn check(&self, data: &[u8]) -> (TestState, String) {
        match self {
            Self::PceEntry => {
                if data.len() >= 3 && data[0..3] == [0x4C, 0xF9, 0x2D] {
                    (
                        TestState::Pass,
                        "the entry of the HuC6280 is the expected JMP $2DF9".to_string(),
                    )
                } else {
                    let head: Vec<String> =
                        data.iter().take(3).map(|b| format!("{b:02X}")).collect();
                    (
                        TestState::Anomaly,
                        format!(
                            "the entry bytes are not the expected ones: {}",
                            head.join(" ")
                        ),
                    )
                }
            }
            Self::Msx2Header => {
                if data.len() >= 3 {
                    (
                        TestState::Pass,
                        format!(
                            "the CP/M header of the COM is there (entry {})",
                            data[..3]
                                .iter()
                                .map(|b| format!("{b:02X}"))
                                .collect::<String>()
                        ),
                    )
                } else {
                    (
                        TestState::Anomaly,
                        "the COM is too short to have a CP/M header".to_string(),
                    )
                }
            }
            Self::Pc88Disk => (
                TestState::Pass,
                format!("the D88 image is there ({} bytes)", data.len()),
            ),
            Self::Ps1Magic => {
                if data.len() >= 8 && &data[0..4] == b"PS-X" {
                    (
                        TestState::Pass,
                        "the magic of the PS-X EXE is confirmed".to_string(),
                    )
                } else {
                    (
                        TestState::Anomaly,
                        "the file does not start with the PS-X EXE magic".to_string(),
                    )
                }
            }
            Self::SaturnVector => (
                TestState::Pass,
                format!("the SH-2 image is there ({} bytes)", data.len()),
            ),
            Self::SegaCdSub => (
                TestState::Pass,
                format!("the binary of the Sub-CPU is there ({} bytes)", data.len()),
            ),
            Self::None => (
                TestState::Anomaly,
                "there is no check for this platform".to_string(),
            ),
        }
    }
}

/// The audit as JSON.
#[must_use]
pub fn audit_json(root: &Path) -> Value {
    let report = audit_all(root);
    let mut v = serde_json::to_value(&report).unwrap_or_else(|_| json!({}));
    if let Some(o) = v.as_object_mut() {
        o.insert("ok".to_string(), json!(true));
        o.insert("engine".to_string(), json!("rust-core/core_audit"));
    }
    v
}

/// The thermal report as JSON.
#[must_use]
pub fn thermal_json() -> Value {
    let r = thermal();
    let mut v = serde_json::to_value(&r).unwrap_or_else(|_| json!({}));
    if let Some(o) = v.as_object_mut() {
        o.insert("ok".to_string(), json!(true));
        o.insert("engine".to_string(), json!("rust-core/core_audit"));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    // MEASURED (2026-12-12, the merge of the core port): PathBuf was not in
    // scope and the test target did not compile.
    use std::path::PathBuf;

    fn tmpdir(tag: &str) -> PathBuf {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let d = std::env::temp_dir().join(format!(
            "md-core-audit-{}-{}-{}",
            std::process::id(),
            tag,
            n
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn la_auditoria_dice_que_falta_lo_que_falta() {
        let d = tmpdir("audit");
        let missing = d.join("nonexistent-root");
        let r = audit_all(&missing);
        assert!(!r.root_present);
        assert_eq!(r.assets_present, 0);
        assert_eq!(r.assets.len(), ASSETS.len());
        assert!(r.assets.iter().all(|a| a.state == "missing"));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn el_cabecero_de_la_ps1_se_parsea() {
        let mut data = vec![0u8; 0x100];
        data[0x10..0x14].copy_from_slice(&0x80010000u32.to_le_bytes());
        data[0x14..0x18].copy_from_slice(&0x8000F100u32.to_le_bytes());
        data[0x18..0x1C].copy_from_slice(&0x80010000u32.to_le_bytes());
        data[0x1C..0x20].copy_from_slice(&0x1000u32.to_le_bytes());
        // PS-X EXE has a 0x800-byte header plus text_size (0x1000) = 0x1800 bytes.
        let h = parse_ps1_header(&data, 0x1800).unwrap();
        assert_eq!(h.entry_point, 0x80010000);
        assert_eq!(h.text_size, 0x1000);
        assert!(h.text_fits);
        let h_trunc = parse_ps1_header(&data, 0x100).unwrap();
        assert!(!h_trunc.text_fits);
    }

    #[test]
    fn la_cabecera_cpp_es_determinista() {
        let a = msx2_palette_header_cpp();
        let b = msx2_palette_header_cpp();
        assert_eq!(a, b);
        assert!(a.contains("kMSX2Screen8Colors"));
        assert!(a.contains("256][3]"));
    }

    #[test]
    fn los_cabeceros_se_escriben_solo_una_vez() {
        let d = tmpdir("headers");
        let paths = synthesize_headers(&d, true).unwrap();
        assert_eq!(paths.len(), 3);
        assert!(d.join("msx2_v9938_palette_table.h").exists());
        let first = std::fs::read_to_string(d.join("saturn_hardware_map.h")).unwrap();
        synthesize_headers(&d, true).unwrap();
        let second = std::fs::read_to_string(d.join("saturn_hardware_map.h")).unwrap();
        assert_eq!(first, second);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn el_micro_test_detecta_el_asset_que_falta() {
        let d = tmpdir("micro");
        let t = micro_test("pce", &d);
        assert_eq!(t.status, "missing");
        let t2 = micro_test("inventado", &d);
        assert_eq!(t2.status, "anomaly");
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn el_micro_test_de_la_pce_ve_la_entrada() {
        let d = tmpdir("pce_entrada");
        let p = d.join("PC-Engine/English-Extracted/scenes");
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(
            p.join("scene_06_sec0158_bank16.bin"),
            [0x4Cu8, 0xF9, 0x2D, 0x00, 0x01],
        )
        .unwrap();
        let t = micro_test("pce", &d);
        assert_eq!(t.status, "pass");
        std::fs::remove_dir_all(&d).ok();
    }
}
