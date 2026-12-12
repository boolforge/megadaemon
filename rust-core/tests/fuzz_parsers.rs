//! Deterministic mutation harness for the parsers of untrusted input.
//!
//! WHAT IT DOES: it feeds mutated, truncated and random bytes to every entry
//! point that parses data the phone does not control, and it asserts three
//! things at once:
//!
//!   1. no PANIC: the panic is caught, the exact input is written to disk and
//!      the bank fails naming the file:line of the fault;
//!   2. no ABORT: a global allocator guard refuses the abusive allocations
//!      (one allocation over 64 MiB, or a total over 512 MiB) and every target
//!      runs in a child process, so the abort is observed and classified
//!      instead of killing the whole bank;
//!   3. no HANG: every target has a wall-clock ceiling enforced by the parent.
//!
//! ZERO NEW DEPENDENCIES: a xorshift64* PRNG written by hand plus the
//! standard library.  The PRNG is seeded from the name of the target and the
//! index of the case, so every failure is reproducible with the same index.
//!
//! USAGE:
//!   cargo test --test fuzz_parsers -- --nocapture
//!
//! The cases that fail are saved under target/fuzz-cases/ as .bin files and
//! the log of every child under target/fuzz-report/.

use std::alloc::{GlobalAlloc, Layout, System};
use std::fs;
use std::io::Write as _;
use std::os::unix::process::ExitStatusExt;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------
// 1. The allocator guard: the ceiling of ONE allocation and of the TOTAL.
// ---------------------------------------------------------------------------

/// Ceiling of ONE allocation.  A parser that asks for 34 GiB in a single
/// Vec::with_capacity is refused here: Rust turns the null into
/// handle_alloc_error, the process aborts and the parent sees the abort.
const MAX_ONE_ALLOC: usize = 64 * 1024 * 1024;

/// Ceiling of the TOTAL allocated by ONE case.
const MAX_TOTAL_ALLOC: u64 = 512 * 1024 * 1024;

static TOTAL_ALLOC: AtomicU64 = AtomicU64::new(0);

struct GuardAlloc;

unsafe impl GlobalAlloc for GuardAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() > MAX_ONE_ALLOC {
            return std::ptr::null_mut();
        }
        TOTAL_ALLOC.fetch_add(layout.size() as u64, Ordering::Relaxed);
        if TOTAL_ALLOC.load(Ordering::Relaxed) > MAX_TOTAL_ALLOC {
            return std::ptr::null_mut();
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if new_size > MAX_ONE_ALLOC {
            return std::ptr::null_mut();
        }
        let delta = new_size.saturating_sub(layout.size()) as u64;
        TOTAL_ALLOC.fetch_add(delta, Ordering::Relaxed);
        if TOTAL_ALLOC.load(Ordering::Relaxed) > MAX_TOTAL_ALLOC {
            return std::ptr::null_mut();
        }
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: GuardAlloc = GuardAlloc;

// ---------------------------------------------------------------------------
// 2. The PRNG: xorshift64*, written by hand (no crate).
// ---------------------------------------------------------------------------

pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng {
            state: if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed },
        }
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next_u64() % n as u64) as usize
        }
    }

    pub fn byte(&mut self) -> u8 {
        (self.next_u64() >> 24) as u8
    }

    pub fn bytes(&mut self, len: usize) -> Vec<u8> {
        let mut v = Vec::with_capacity(len);
        for _ in 0..len {
            v.push(self.byte());
        }
        v
    }
}

/// Bytes that break parsers: the boundaries of the integers.
const INTERESTING: [u8; 12] = [
    0x00, 0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x7f, 0x80, 0xfe, 0xff,
];

// ---------------------------------------------------------------------------
// 3. The mutators.
// ---------------------------------------------------------------------------

/// Applies between 1 and 8 random mutations to the seed.
pub fn mutate(seed: &[u8], rng: &mut Rng) -> Vec<u8> {
    let mut data = seed.to_vec();
    let ops = 1 + rng.below(8);
    for _ in 0..ops {
        if data.is_empty() {
            data.push(rng.byte());
            continue;
        }
        match rng.below(9) {
            0 => {
                let i = rng.below(data.len());
                data[i] ^= 1u8 << rng.below(8);
            }
            1 => {
                let i = rng.below(data.len());
                data[i] = rng.byte();
            }
            2 => {
                let i = rng.below(data.len());
                data[i] = INTERESTING[rng.below(INTERESTING.len())];
            }
            3 => {
                let i = rng.below(data.len());
                data.insert(i, rng.byte());
            }
            4 => {
                let i = rng.below(data.len());
                data.remove(i);
            }
            5 => {
                let i = rng.below(data.len());
                let j = rng.below(data.len());
                data.swap(i, j);
            }
            6 => {
                let n = 1 + rng.below(32);
                let chunk = rng.bytes(n);
                let i = rng.below(data.len());
                data.splice(i..i, chunk);
            }
            7 => {
                let n = rng.below(data.len() + 1);
                data.truncate(n);
            }
            _ => {
                let n = rng.below(64);
                let chunk = rng.bytes(n);
                data.extend_from_slice(&chunk);
            }
        }
    }
    data
}

// ---------------------------------------------------------------------------
// 4. The seeds: structures that the parsers accept, so that the mutations
//    start from a VALID file and not from noise.
// ---------------------------------------------------------------------------

pub fn seeds() -> Vec<Vec<u8>> {
    let mut s: Vec<Vec<u8>> = Vec::new();

    // A DEX header with the canonical magic and no sections.
    let mut dex = vec![0u8; 112];
    dex[0..4].copy_from_slice(b"dex\n");
    dex[4..7].copy_from_slice(b"035");
    dex[36..40].copy_from_slice(&112u32.to_le_bytes());
    dex[40..44].copy_from_slice(&0x1234_5678u32.to_le_bytes());
    dex[56..60].copy_from_slice(&1u32.to_le_bytes());
    dex[60..64].copy_from_slice(&0x70u32.to_le_bytes());
    s.push(dex);

    // A DEX whose class_data announces FOUR BILLION static fields: the
    // classic allocation bomb of a hostile APK.
    let mut bomb = vec![0u8; 112];
    bomb[0..4].copy_from_slice(b"dex\n");
    bomb[4..7].copy_from_slice(b"035");
    bomb[36..40].copy_from_slice(&112u32.to_le_bytes());
    bomb[40..44].copy_from_slice(&0x1234_5678u32.to_le_bytes());
    bomb[96..100].copy_from_slice(&1u32.to_le_bytes());
    bomb[100..104].copy_from_slice(&0x70u32.to_le_bytes());
    let mut class_def = vec![0u8; 32];
    class_def[24..28].copy_from_slice(&0x90u32.to_le_bytes());
    bomb.extend_from_slice(&class_def);
    // class_data_item: uleb128 of 0xFFFFFFFF
    bomb.extend_from_slice(&[0xff, 0xff, 0xff, 0xff, 0x0f]);
    s.push(bomb);

    // An AXML file with a string pool.
    let mut axml: Vec<u8> = Vec::new();
    axml.extend_from_slice(&0x0008_0003u32.to_le_bytes());
    axml.extend_from_slice(&64u32.to_le_bytes());
    axml.extend_from_slice(&0x0001u16.to_le_bytes());
    axml.extend_from_slice(&28u16.to_le_bytes());
    axml.extend_from_slice(&36u32.to_le_bytes());
    axml.extend_from_slice(&1u32.to_le_bytes());
    axml.extend_from_slice(&0u32.to_le_bytes());
    axml.extend_from_slice(&0x0001_0100u32.to_le_bytes());
    axml.extend_from_slice(&32u32.to_le_bytes());
    axml.extend_from_slice(&4u32.to_le_bytes());
    axml.extend_from_slice(&0u32.to_le_bytes());
    s.push(axml);

    // An AXML whose string pool announces FOUR BILLION strings.
    let mut axml_bomb: Vec<u8> = Vec::new();
    axml_bomb.extend_from_slice(&0x0008_0003u32.to_le_bytes());
    axml_bomb.extend_from_slice(&64u32.to_le_bytes());
    axml_bomb.extend_from_slice(&0x0001u16.to_le_bytes());
    axml_bomb.extend_from_slice(&28u16.to_le_bytes());
    axml_bomb.extend_from_slice(&36u32.to_le_bytes());
    axml_bomb.extend_from_slice(&0xffff_ffffu32.to_le_bytes());
    axml_bomb.extend_from_slice(&0u32.to_le_bytes());
    axml_bomb.extend_from_slice(&0x0001_0100u32.to_le_bytes());
    axml_bomb.extend_from_slice(&32u32.to_le_bytes());
    axml_bomb.extend_from_slice(&4u32.to_le_bytes());
    axml_bomb.extend_from_slice(&0u32.to_le_bytes());
    s.push(axml_bomb);

    // A ZIP local file header.
    let mut zip: Vec<u8> = Vec::new();
    zip.extend_from_slice(b"PK\x03\x04");
    zip.extend_from_slice(&20u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0xdead_beefu32.to_le_bytes());
    zip.extend_from_slice(&7u32.to_le_bytes());
    zip.extend_from_slice(&11u32.to_le_bytes());
    zip.extend_from_slice(&5u16.to_le_bytes());
    zip.extend_from_slice(b"a.txt");
    s.push(zip);

    // A GZIP header.
    s.push(vec![0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03]);

    // An ADB message header (CNXN) with no payload.
    let mut adb: Vec<u8> = Vec::new();
    adb.extend_from_slice(&0x4e4f_4341u32.to_le_bytes());
    adb.extend_from_slice(&0x0100_0000u32.to_le_bytes());
    adb.extend_from_slice(&0x0100_0000u32.to_le_bytes());
    adb.extend_from_slice(&0u32.to_le_bytes());
    adb.extend_from_slice(&0u32.to_le_bytes());
    adb.extend_from_slice(&(0x4e4f_4341u32 ^ 0xffff_ffff).to_le_bytes());
    s.push(adb);

    // A +3DOS / D88 header.
    let mut d88: Vec<u8> = Vec::new();
    d88.extend_from_slice(b"MV\x43\x1a");
    d88.extend_from_slice(&0u16.to_le_bytes());
    d88.extend_from_slice(&0u16.to_le_bytes());
    d88.extend_from_slice(&0u16.to_le_bytes());
    d88.extend_from_slice(&0u16.to_le_bytes());
    d88.extend_from_slice(&0u16.to_le_bytes());
    d88.extend_from_slice(&0u16.to_le_bytes());
    d88.extend_from_slice(&0u16.to_le_bytes());
    d88.extend_from_slice(&0u16.to_le_bytes());
    d88.extend_from_slice(&0u16.to_le_bytes());
    d88.extend_from_slice(&0u16.to_le_bytes());
    s.push(d88);

    // An ELF header (magic only, the rest zero).
    let mut elf: Vec<u8> = vec![0u8; 64];
    elf[0..4].copy_from_slice(&[0x7f, b'E', b'L', b'F']);
    elf[4] = 2;
    elf[5] = 1;
    elf[6] = 1;
    s.push(elf);

    // A FAT12 boot sector.
    let mut fat: Vec<u8> = vec![0u8; 512];
    fat[0..3].copy_from_slice(&[0xeb, 0x3c, 0x90]);
    fat[3..11].copy_from_slice(b"MSDOS5.0");
    s.push(fat);

    // A JSON document for the store index.
    s.push(
        b"{\"apps\":[{\"id\":\"a\",\"name\":\"A\",\"version\":\"1\",\"url\":\"https://x/y.apk\",\"sha256\":\"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\"}]}".to_vec(),
    );

    // An NDJSON document for the findings.
    s.push(b"{\"kind\":\"x\",\"severity\":\"y\",\"title\":\"z\",\"evidence\":\"e\"}".to_vec());

    // Plain text.
    s.push(b"Lcom/example/Foo;->bar()V".to_vec());

    s
}

// ---------------------------------------------------------------------------
// 5. The targets: the entry points that parse what the phone does not control.
// ---------------------------------------------------------------------------

pub const TARGETS: &[&str] = &[
    "dex.parse",
    "dex.decompile",
    "dex.ndjson",
    "deob.dex",
    "deob.native",
    "deob.endpoints",
    "inv.axml",
    "inv.dumpsys",
    "inv.paths",
    "inv.b64",
    "fo.axml",
    "fo.elf",
    "fo.strings",
    "daad.unpack",
    "daad.zip",
    "daad.gzip",
    "daad.3dos",
    "daad.p00",
    "daad.tap",
    "daad.tzx",
    "daad.d64",
    "daad.d71",
    "daad.cpc",
    "daad.adf",
    "daad.fat",
    "store.index",
    "store.filename",
    "adb.message",
    "pattern.parse",
    "pattern.scan",
    "kaitai.template",
    "kaitai.mba",
    "entropy.zero",
    "entropy.one",
    "ptr.scan",
    "snap.diff",
    "root.dexstrings",
    "url.valida",
    "channel.url",
    "channel.payload",
];

/// Runs ONE parser over the bytes.  Any panic escapes to the caller.
pub fn run_target(target: &str, data: &[u8]) {
    let text = String::from_utf8_lossy(data).into_owned();
    match target {
        "dex.parse" => {
            let _ = megadaemon_core::dex_decompile::DexFile::parse(data);
        }
        "dex.decompile" => {
            let _ = megadaemon_core::dex_decompile::decompile_dex_bytes(data);
        }
        "dex.ndjson" => {
            let _ = megadaemon_core::dex_decompile::parse_findings_ndjson(&text);
        }
        "deob.dex" => {
            let _ = megadaemon_core::apk_deobfuscator::DexFile::parse(data);
        }
        "deob.native" => {
            let _ = megadaemon_core::apk_deobfuscator::analyze_native("/tmp/fuzz.so", data);
        }
        "deob.endpoints" => {
            let _ = megadaemon_core::apk_deobfuscator::extract_endpoints(&text);
        }
        "inv.axml" => {
            let _ = megadaemon_core::apk_inventory::manifest_axml(data);
        }
        "inv.dumpsys" => {
            let _ = megadaemon_core::apk_inventory::parse_dumpsys_packages(&text);
        }
        "inv.paths" => {
            let _ = megadaemon_core::apk_inventory::parse_package_paths(&text);
        }
        "inv.b64" => {
            let _ = megadaemon_core::apk_inventory::decode_b64(&text);
        }
        "fo.axml" => {
            let _ = megadaemon_core::format_oracle::parse_axml(data);
        }
        "fo.elf" => {
            let _ = megadaemon_core::format_oracle::parse_elf(data);
        }
        "fo.strings" => {
            let _ = megadaemon_core::format_oracle::extract_strings(data, 5);
        }
        "daad.unpack" => {
            let _ = megadaemon_core::daad_unpack::unpack_recursive(data, "f.bin", 3);
        }
        "daad.zip" => {
            let _ = megadaemon_core::daad_unpack::extract_zip(data);
        }
        "daad.gzip" => {
            let _ = megadaemon_core::daad_unpack::extract_gzip(data, "f.gz");
        }
        "daad.3dos" => {
            let _ = megadaemon_core::daad_unpack::peel_plus3dos(data, "f.d88");
        }
        "daad.p00" => {
            let _ = megadaemon_core::daad_unpack::peel_p00(data);
        }
        "daad.tap" => {
            let _ = megadaemon_core::daad_unpack::extract_zx_tap(data);
        }
        "daad.tzx" => {
            let _ = megadaemon_core::daad_unpack::extract_tzx(data);
        }
        "daad.d64" => {
            let _ = megadaemon_core::daad_unpack::extract_d64(data);
        }
        "daad.d71" => {
            let _ = megadaemon_core::daad_unpack::extract_d71(data);
        }
        "daad.cpc" => {
            let _ = megadaemon_core::daad_unpack::extract_cpc_dsk(data);
        }
        "daad.adf" => {
            let _ = megadaemon_core::daad_unpack::extract_adf(data);
        }
        "daad.fat" => {
            let _ = megadaemon_core::daad_unpack::extract_fat12_or_16(data);
        }
        "store.index" => {
            let _ = megadaemon_core::store_manager::parse_index("fuzz", &text);
        }
        "store.filename" => {
            let _ = megadaemon_core::store_manager::sanitize_filename(&text);
        }
        "adb.message" => {
            let _ = megadaemon_core::adb_client::Message::decode(data);
        }
        "pattern.parse" => {
            let _ = megadaemon_core::pattern::parse_aob_pattern(&text);
        }
        "pattern.scan" => {
            let _ = megadaemon_core::pattern::scan_pattern(data, "de ad be ef", 0);
        }
        "kaitai.template" => {
            let _ = megadaemon_core::kaitai_imhex::builtin_template(&text);
        }
        "kaitai.mba" => {
            let _ = megadaemon_core::kaitai_imhex::simplify_mba_expression(&text);
        }
        "entropy.zero" => {
            let _ = megadaemon_core::entropy::scan_entropy(data, 0);
        }
        "entropy.one" => {
            let _ = megadaemon_core::entropy::scan_entropy(data, 1);
        }
        "ptr.scan" => {
            let _ = megadaemon_core::pointers::scan_pointers_32(data, 0x1000, false, 0);
        }
        "snap.diff" => {
            let mut other = data.to_vec();
            other.reverse();
            let _ = megadaemon_core::snapshot::diff_snapshots(data, &other, 0x1000, 0);
        }
        "root.dexstrings" => {
            let _ = megadaemon_core::root_occlusion::dex_strings(data);
        }
        "url.valida" => {
            let _ = megadaemon_core::http_transfer::url_valida(&text);
        }
        "channel.url" => {
            let _ = megadaemon_core::channel::canonical_url(&text, "owner", "repo");
        }
        "channel.payload" => {
            let v = serde_json::json!({ "estado": text, "url": text, "extra": [text] });
            let _ = megadaemon_core::channel::public_payload(&v);
        }
        other => panic!("objetivo desconocido: {}", other),
    }
}

// ---------------------------------------------------------------------------
// 6. The runner: the parent isolates every target in a child process.
// ---------------------------------------------------------------------------

/// The number of cases per target.  It can be reduced with MD_FUZZ_CASES for
/// the slow runs (Miri, the sanitizers), which need a smaller bank.
fn cases() -> usize {
    std::env::var("MD_FUZZ_CASES")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(160)
}

const TARGET_TIMEOUT: Duration = Duration::from_secs(90);

fn report_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("fuzz-report");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn cases_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("fuzz-cases");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// The bytes of ONE case, deterministic for (target, index).
pub fn case_bytes(target: &str, index: usize) -> Vec<u8> {
    let seeds = seeds();
    let seed = &seeds[index % seeds.len()];
    let mut seed_hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in target.as_bytes() {
        seed_hash ^= *b as u64;
        seed_hash = seed_hash.wrapping_mul(0x100_0000_01b3);
    }
    let mut rng = Rng::new(seed_hash ^ (index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    mutate(seed, &mut rng)
}

/// The child: runs the cases of ONE target and dies with the fault.
#[test]
fn md_fuzz_child() {
    if std::env::var("MD_FUZZ_CHILD").is_err() {
        return;
    }
    let target = std::env::var("MD_FUZZ_TARGET").expect("MD_FUZZ_TARGET");
    let log_path = report_dir().join(format!("{}.log", target));
    let mut log = fs::File::create(&log_path).expect("log del hijo");
    let only = std::env::var("MD_FUZZ_CASE").ok();

    let indices: Vec<usize> = match only {
        Some(ref v) => vec![v.parse().unwrap_or(0)],
        None => (0..cases()).collect(),
    };

    for index in indices {
        let data = case_bytes(&target, index);
        if only.is_some() {
            // The reproduction mode: save the input BEFORE running it.
            let path = cases_dir().join(format!("{}-{}.bin", target, index));
            let _ = fs::write(&path, &data);
            let _ = writeln!(log, "repro {} {}", target, index);
            let _ = log.flush();
        } else {
            let _ = writeln!(log, "case {}", index);
            let _ = log.flush();
        }
        TOTAL_ALLOC.store(0, Ordering::Relaxed);
        let owned = data.clone();
        let t = target.clone();
        let outcome = catch_unwind(AssertUnwindSafe(move || {
            run_target(&t, &owned);
        }));
        if outcome.is_err() {
            let path = cases_dir().join(format!("{}-{}.bin", target, index));
            let _ = fs::write(&path, &data);
            let _ = writeln!(log, "PANIC {} {}", target, index);
            let _ = log.flush();
            std::process::exit(3);
        }
    }
    let _ = writeln!(log, "ok {}", target);
    let _ = log.flush();
}

/// The parent: one child per target, with a ceiling of time.
#[test]
fn fuzz_parsers_isolated() {
    let exe = std::env::current_exe().expect("binario del test");
    let mut failures: Vec<String> = Vec::new();
    let mut checked = 0usize;

    for target in TARGETS {
        let mut child = Command::new(&exe)
            .args(["--exact", "md_fuzz_child", "--nocapture", "--test-threads=1"])
            .env("MD_FUZZ_CHILD", "1")
            .env("MD_FUZZ_TARGET", target)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("hijo del banco de fuzzing");

        let started = Instant::now();
        let mut status = None;
        loop {
            match child.try_wait() {
                Ok(Some(s)) => {
                    status = Some(s);
                    break;
                }
                Ok(None) => {
                    if started.elapsed() > TARGET_TIMEOUT {
                        let _ = child.kill();
                        let _ = child.wait();
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(40));
                }
                Err(_) => break,
            }
        }

        let log = fs::read_to_string(report_dir().join(format!("{}.log", target)))
            .unwrap_or_default();
        let last_case = log
            .lines()
            .rev()
            .find_map(|l| l.strip_prefix("case "))
            .and_then(|v| v.trim().parse::<usize>().ok());

        match status {
            Some(s) if s.code() == Some(0) => {
                checked += cases();
            }
            Some(s) if s.code() == Some(3) => {
                checked += cases();
                failures.push(format!("PANIC en {} (caso {:?})", target, last_case));
            }
            Some(s) => {
                checked += cases();
                let signal = s
                    .signal()
                    .map(|v| format!("senal {}", v))
                    .unwrap_or_else(|| format!("codigo {:?}", s.code()));
                failures.push(format!("ABORT en {} ({})", target, signal));
                if let Some(index) = last_case {
                    reproduce(&exe, target, index, &mut failures);
                }
            }
            None => {
                checked += cases();
                failures.push(format!(
                    "COLGADO en {} (ultimo caso {:?}, {} s)",
                    target,
                    last_case,
                    started.elapsed().as_secs()
                ));
                if let Some(index) = last_case {
                    reproduce(&exe, target, index, &mut failures);
                }
            }
        }
    }

    assert!(
        failures.is_empty(),
        "\n{} fallo(s) del banco de fuzzing:\n  {}\n(casos ejecutados: {})",
        failures.len(),
        failures.join("\n  "),
        checked
    );
}

/// Re-runs ONE case in its own child to save the exact input that aborts.
fn reproduce(exe: &Path, target: &str, index: usize, failures: &mut Vec<String>) {
    let mut child = Command::new(exe)
        .args(["--exact", "md_fuzz_child", "--nocapture", "--test-threads=1"])
        .env("MD_FUZZ_CHILD", "1")
        .env("MD_FUZZ_TARGET", target)
        .env("MD_FUZZ_CASE", index.to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("hijo de reproduccion");
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if started.elapsed() > Duration::from_secs(30) {
                    let _ = child.kill();
                    let _ = child.wait();
                    failures.push(format!(
                        "COLGADO en {} caso {} (reproduccion)",
                        target, index
                    ));
                    break;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(_) => break,
        }
    }
    let path = cases_dir().join(format!("{}-{}.bin", target, index));
    if path.exists() {
        failures.push(format!("entrada guardada en {}", path.display()));
    }
}
