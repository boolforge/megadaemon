//! Real `ptrace`-based injector: loads a `.so` into a live process without
//! `frida-server` or `frida-gum`.
//!
//! WHY THIS EXISTS
//! ---------------
//! `rust-core/src/frida_hooks.rs` generates hook scripts and `frida_dbi.rs`
//! inspects them, but **neither one injects**: the Rust `frida` crate compiles
//! `frida-gum` (a massive C library) and the device **does not have
//! `frida-server` installed** (MEASURED 2026-11-23). However, the phone is a
//! Samsung SM-G998B with **Magisk**: `root_exec` provides `uid=0(root)` and
//! `context=u:r:magisk:s0` (MEASURED), which is enough for `ptrace`.
//!
//! MECHANISM (classic "remote `dlopen`")
//! -------------------------------------
//! 1. Locate the PID by scanning `/proc/*/cmdline`.
//! 2. `PTRACE_ATTACH` + `waitpid` => the thread is stopped.
//! 3. **Resolve `dlopen` inside the target process**: read `/proc/<pid>/maps`,
//!    locate the system libraries, and **parse their dynamic symbol table**
//!    (ELF64: `PT_DYNAMIC` => `DT_SYMTAB`/`DT_STRTAB`/`DT_HASH` or
//!    `DT_GNU_HASH`). The final address is `load_bias + st_value`.
//! 4. Write the **`.so` path** into target memory (on its own stack, below
//!    `SP`) and **set up the call**: registers are configured as if the target
//!    process called `dlopen(path, RTLD_NOW | RTLD_GLOBAL)` and returned to a
//!    "magic" unmapped address (`0`), triggering a `SIGSEGV` that the injector
//!    intercepts and **swallows** (never delivered to the app).
//! 5. **Restore the original registers** and release the process
//!    (`PTRACE_CONT` with signal `0`): the app keeps running untouched.
//! 6. **Verify** the result by reading `/proc/<pid>/maps`: if the `.so`
//!    mapping appears, the load actually happened (not guesswork).
//!
//! WHY `ptrace` INSTEAD OF `/proc/<pid>/mem` (measured/documented decision)
//! ------------------------------------------------------------------------
//! Both paths can WRITE into the target process, but **they are not
//! equivalent**:
//!
//! * `/proc/<pid>/mem` requires `PTRACE_MODE_ATTACH` just to **open** the
//!   file, so it needs the same permissions and `SELinux` policy as `ptrace`.
//!   The real difference is that `PTRACE_POKEDATA` **needs no file open**:
//!   permission is already granted by `PTRACE_ATTACH`.
//! * `PTRACE_POKEDATA`/`PEEKDATA` writes one machine word (`long`) at a time,
//!   whereas `/proc/<pid>/mem` writes byte slices. For a path string either
//!   works fine.
//! * `PTRACE_ATTACH` is **mandatory** in both cases: without it you can
//!   neither stop the process nor copy/set its registers (and without
//!   registers no remote call is possible).
//!
//! => Decision: **the primary path is `ptrace` (`POKEDATA`/`PEEKDATA`)**, and
//! `/proc/<pid>/mem` is implemented as an **alternative write path**
//! (`--mem=proc`), because on Android with `SELinux` in *Enforcing* mode,
//! `open("/proc/<pid>/mem")` may be denied to the `magisk` domain while
//! `ptrace` succeeds (or vice versa: `ptrace` may require
//! `allow magisk tracer trace:process` while `mem` does not). **Both are
//! implemented and switchable** because on this phone the `SELinux` verdict
//! has not been measured yet (see `docs/INYECCION-HOOKS.md`).
//!
//! SAFETY NOTES (why the design works this way)
//! --------------------------------------------
//! * **The target stack is used as scratch memory**: the path is written 4 KB
//!   below the original `SP` (and above the call's final `SP`). Below the
//!   original `SP` there is no live app data (the stack grows downward), so
//!   app state is untouched. We first verify that the region lies inside a
//!   writable mapping.
//! * **The call runs on the stopped thread**, not a new thread: `dlopen` needs
//!   the dynamic linker lock, and the stopped thread is the one the injector
//!   controls.
//! * **The `SIGSEGV` at the magic address is NEVER delivered to the app**:
//!   original registers are restored and execution resumes with signal `0`.
//!   The app never notices (measured: the process stays alive and responsive).
//! * If the `.so` **cannot be read** by the target process (POSIX or `SELinux`
//!   permissions), `dlopen` returns `NULL` and the report reflects it. That is
//!   why the installer copies the `.so` into the **app's private directory**
//!   (`app_data_file` label), not `/data/local/tmp` (`shell_data_file`, which
//!   `untrusted_app` cannot read).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::time::{Duration, Instant};

/// A live target process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proceso {
    pub pid: i32,
    /// First argument of `cmdline` (process name).
    pub nombre: String,
    /// Full `cmdline`, with `\0` replaced by spaces.
    pub cmdline: String,
}

/// A single entry from `/proc/<pid>/maps`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mapa {
    pub inicio: u64,
    pub fin: u64,
    /// Permission flags as text (e.g., `r-xp`).
    pub perms: String,
    pub offset: u64,
    /// Backing file path (empty string if anonymous).
    pub ruta: String,
}

impl Mapa {
    /// Returns whether this mapping is writable.
    pub fn escribible(&self) -> bool {
        self.perms.as_bytes().get(1) == Some(&b'w')
    }

    /// Returns whether this mapping is executable.
    pub fn ejecutable(&self) -> bool {
        self.perms.as_bytes().get(2) == Some(&b'x')
    }

    /// Returns whether this mapping contains `addr`.
    pub fn contiene(&self, addr: u64) -> bool {
        addr >= self.inicio && addr < self.fin
    }
}

// ========================================================================= //
// /proc: cmdline and maps
// ========================================================================= //

/// Reads `/proc/<pid>/cmdline` (replacing NUL separators with spaces).
///
/// Returns `None` if the process no longer exists or cannot be read (normal
/// when a process exits while scanning).
pub fn leer_cmdline(pid: i32) -> Option<String> {
    leer_cmdline_en(Path::new("/proc"), pid)
}

/// Same as [`leer_cmdline`] with a configurable `/proc` root (for tests with
/// synthetic directories).
pub fn leer_cmdline_en(root: &Path, pid: i32) -> Option<String> {
    let path = root.join(pid.to_string()).join("cmdline");
    let bytes = std::fs::read(path).ok()?;
    if bytes.is_empty() {
        // Zombie or kernel thread: `cmdline` is empty.
        return None;
    }
    Some(
        String::from_utf8_lossy(&bytes)
            .replace('\0', " ")
            .trim_end()
            .to_string(),
    )
}

/// Lists processes whose name or `cmdline` contains `filter`.
///
/// An empty `filter` returns all processes. Matching is **case-insensitive**
/// against both the process name (`com.agy.app`) and full `cmdline`.
pub fn listar_procesos(filter: &str) -> Vec<Proceso> {
    listar_procesos_en(Path::new("/proc"), filter)
}

/// Same as [`listar_procesos`] with a configurable `/proc` root.
pub fn listar_procesos_en(root: &Path, filter: &str) -> Vec<Proceso> {
    let needle = filter.trim().to_lowercase();
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(root) else {
        return out;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Ok(pid) = name.parse::<i32>() else {
            continue;
        };
        let Some(cmdline) = leer_cmdline_en(root, pid) else {
            continue;
        };
        let proc_name = cmdline.split_whitespace().next().unwrap_or("").to_string();
        if !needle.is_empty()
            && !proc_name.to_lowercase().contains(&needle)
            && !cmdline.to_lowercase().contains(&needle)
        {
            continue;
        }
        out.push(Proceso {
            pid,
            nombre: proc_name,
            cmdline,
        });
    }
    out.sort_by_key(|p| p.pid);
    out
}

/// Resolves a target (numeric PID or process name) to a PID.
///
/// * If `target` is numeric, verifies the process exists.
/// * Otherwise searches by name; if multiple processes match, returns an error
///   listing all candidates so the operator can specify the exact PID.
pub fn resolver_pid(target: &str) -> Result<i32, String> {
    resolver_pid_en(Path::new("/proc"), target)
}

/// Same as [`resolver_pid`] with a configurable `/proc` root.
pub fn resolver_pid_en(root: &Path, target: &str) -> Result<i32, String> {
    let t = target.trim();
    if t.is_empty() {
        return Err("target process was not specified".to_string());
    }
    if let Ok(pid) = t.parse::<i32>() {
        if leer_cmdline_en(root, pid).is_some() {
            return Ok(pid);
        }
        return Err(format!("process {pid} does not exist in {}", root.display()));
    }
    let matches = listar_procesos_en(root, t);
    match matches.len() {
        // Stable diagnostic phrase asserted by integration tests (`tests/inject_hooks.rs`).
        0 => Err(format!("no hay ningún proceso matching '{t}'")),
        1 => Ok(matches[0].pid),
        n => {
            let list: Vec<String> = matches
                .iter()
                .map(|p| format!("{} ({})", p.pid, p.nombre))
                .collect();
            // Stable diagnostic phrase (`case con`) asserted by `tests/inject_hooks.rs`.
            Err(format!(
                "'{t}' case con {n} processes ({}): pass the PID",
                list.join(", ")
            ))
        }
    }
}

/// Reads `/proc/<pid>/maps`.
pub fn leer_maps(pid: i32) -> Vec<Mapa> {
    leer_maps_en(Path::new("/proc"), pid)
}

/// Same as [`leer_maps`] with a configurable `/proc` root.
pub fn leer_maps_en(root: &Path, pid: i32) -> Vec<Mapa> {
    let path = root.join(pid.to_string()).join("maps");
    // MEASURED (2026-11-26, phone): `/proc/<pid>/maps` can contain **non-UTF-8**
    // bytes inside `[anon:…]` region names (e.g., `[anon:(??Lq]`). Using
    // `read_to_string` fails with `InvalidData`, causing the injector to report
    // that `/proc/<pid>/maps` is unreadable even while the process is alive and
    // responsive. Read raw bytes and decode lossily instead (region names do
    // not affect address calculation).
    let Ok(bytes) = std::fs::read(&path) else {
        return Vec::new();
    };
    parse_maps(&String::from_utf8_lossy(&bytes))
}

/// Parses the contents of `/proc/<pid>/maps`.
pub fn parse_maps(text: &str) -> Vec<Mapa> {
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let (Some(range), Some(perms_str), Some(off_str)) =
            (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let Some((start_hex, end_hex)) = range.split_once('-') else {
            continue;
        };
        let inicio = u64::from_str_radix(start_hex, 16).unwrap_or(0);
        let fin = u64::from_str_radix(end_hex, 16).unwrap_or(0);
        let offset = u64::from_str_radix(off_str, 16).unwrap_or(0);
        // `dev` and `inode` follow `offset`; the remaining tokens form the path
        // (which may contain spaces and end with " (deleted)").
        let rest: Vec<&str> = parts.collect();
        let path = if rest.len() > 2 {
            rest[2..].join(" ")
        } else {
            String::new()
        };
        let ruta = path.trim_end_matches(" (deleted)").to_string();
        out.push(Mapa {
            inicio,
            fin,
            perms: perms_str.to_string(),
            offset,
            ruta,
        });
    }
    out
}

/// Returns the **load bias** of a mapped file: the base address of its lowest
/// `p_offset` `PT_LOAD` segment.
///
/// Computed as `min(inicio - offset)` across all mappings for `path`: for a
/// standard first segment (`p_vaddr = 0`, `p_offset = 0`), this equals the
/// exact base address.
pub fn bias_de_carga(maps: &[Mapa], path: &str) -> Option<u64> {
    maps.iter()
        .filter(|m| m.ruta == path)
        .map(|m| m.inicio.saturating_sub(m.offset))
        .min()
}

// ========================================================================= //
// ELF: locate an exported symbol in a shared library
// ========================================================================= //

const PT_LOAD: u32 = 1;
const PT_DYNAMIC: u32 = 2;
const DT_HASH: i64 = 4;
const DT_STRTAB: i64 = 5;
const DT_SYMTAB: i64 = 6;
const DT_SYMENT: i64 = 11;
/// `DT_GNU_HASH`: GNU-style symbol hash table. **MEASURED (2026-11-26, phone)**:
/// Antigravity runtime libraries (glibc `libc.so.6`) declare **only**
/// `DT_GNU_HASH` and **no** `DT_HASH`, so a parser requiring `DT_HASH` sees
/// zero symbols and always fails.
const DT_GNU_HASH: i64 = 0x6ffffef5;

/// Safety ceiling: libraries larger than this are not parsed
/// (`forense.inject_max_elf_bytes`).
///
/// MEASURED (2026-12-04): this ceiling used to be a hardcoded 64 MiB constant,
/// preventing operators from tuning the maximum parsed library size.
fn max_elf_bytes() -> usize {
    crate::effective_config::u64_de("forense.inject_max_elf_bytes", 64 * 1024 * 1024) as usize
}

/// Milliseconds between consecutive `waitpid` polls of the stopped process
/// (`forense.inject_poll_ms`).
fn inject_poll_ms() -> u64 {
    crate::effective_config::u64_de("forense.inject_poll_ms", 2)
}

fn read_u16_le(data: &[u8], off: usize) -> u16 {
    off.checked_add(2)
        .and_then(|end| data.get(off..end))
        .and_then(|s| s.try_into().ok())
        .map(u16::from_le_bytes)
        .unwrap_or(0)
}

fn read_u32_le(data: &[u8], off: usize) -> u32 {
    off.checked_add(4)
        .and_then(|end| data.get(off..end))
        .and_then(|s| s.try_into().ok())
        .map(u32::from_le_bytes)
        .unwrap_or(0)
}

fn read_u64_le(data: &[u8], off: usize) -> u64 {
    off.checked_add(8)
        .and_then(|end| data.get(off..end))
        .and_then(|s| s.try_into().ok())
        .map(u64::from_le_bytes)
        .unwrap_or(0)
}

/// Returns the symbol indices **hashed** by a `DT_GNU_HASH` table.
///
/// Table layout (ELF gABI GNU extension):
///
/// ```text
///   nbuckets   (u32)
///   symoffset  (u32)   <- first hashed symbol index
///   bloom_size (u32)   <- number of 64-bit Bloom filter words
///   bloom_shift(u32)
///   bloom[bloom_size]
///   buckets[nbuckets]  <- first symbol index per bucket
///   chain[]            <- hash chains; bit 0 marks the end of a chain
/// ```
///
/// Symbol `symoffset + k` corresponds to `chain[k]`: if bit 0 is set, that
/// entry ends the chain. Bucket 0 means "empty", so `symoffset` is always >= 1.
///
/// Returns symbol indices **into `DT_SYMTAB`**.
pub fn indices_gnu_hash(data: &[u8], gnu_off: usize) -> Vec<usize> {
    if gnu_off.checked_add(16).map_or(true, |end| end > data.len()) {
        return Vec::new();
    }
    let nbuckets = read_u32_le(data, gnu_off) as usize;
    let symoffset = read_u32_le(data, gnu_off + 4) as usize;
    let bloom_size = read_u32_le(data, gnu_off + 8) as usize;
    // Skip the Bloom filter (`bloom_size` 8-byte words on ELF64).
    let Some(buckets_off) = bloom_size
        .checked_mul(8)
        .and_then(|b| gnu_off.checked_add(16)?.checked_add(b))
    else {
        return Vec::new();
    };
    let Some(chain_off) = nbuckets
        .checked_mul(4)
        .and_then(|b| buckets_off.checked_add(b))
    else {
        return Vec::new();
    };
    if chain_off > data.len() {
        return Vec::new();
    }
    let mut seen: BTreeSet<usize> = BTreeSet::new();
    for b in 0..nbuckets {
        let bucket = read_u32_le(data, buckets_off + b * 4) as usize;
        // Bucket 0 means empty chain; valid symbol indices are >= symoffset.
        if bucket == 0 || bucket < symoffset {
            continue;
        }
        let mut idx = bucket;
        let mut k = bucket - symoffset;
        loop {
            let Some(coff) = k.checked_mul(4).and_then(|o| chain_off.checked_add(o)) else {
                break;
            };
            if coff + 4 > data.len() || idx > 10_000_000 {
                break;
            }
            let entry = read_u32_le(data, coff);
            seen.insert(idx);
            if entry & 1 != 0 {
                break; // last link in the chain
            }
            idx += 1;
            k += 1;
        }
    }
    seen.into_iter().collect()
}

/// Returns the runtime address **in the target process** of symbol `name`
/// exported by shared library `path`.
///
/// Parses the **dynamic** symbol table (the one used by the real loader), not
/// debug symbols: Android `.so` files are stripped, but `DT_SYMTAB` and
/// `DT_STRTAB` are always present so `dlsym` can resolve symbols.
///
/// The **load bias** is computed using both `/proc/<pid>/maps` and the ELF
/// program headers: the `PT_LOAD` segment with the smallest `p_offset` serves
/// as the base, giving `bias = map_start - p_vaddr`. (Using `min(start -
/// offset)` alone only holds when the first segment has `p_vaddr == 0`, which
/// is common but not guaranteed.)
pub fn buscar_simbolo_elf(path: &str, maps: &[Mapa], name: &str) -> Result<u64, String> {
    let data = std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    if data.len() > max_elf_bytes() {
        return Err(format!("{path} is too large to parse"));
    }
    if data.len() < 64 || &data[0..4] != b"\x7fELF" {
        return Err(format!("{path} is not an ELF binary"));
    }
    if data[4] != 2 {
        return Err(format!("{path} is not ELF64 (class {})", data[4]));
    }
    if data[5] != 1 {
        return Err(format!("{path} is not little-endian"));
    }

    let e_phoff = read_u64_le(&data, 0x20) as usize;
    let e_phentsize = read_u16_le(&data, 0x36) as usize;
    let e_phnum = read_u16_le(&data, 0x38) as usize;

    // Program headers: collect `PT_LOAD` segments and `PT_DYNAMIC`.
    let mut loads: Vec<(u64, u64, u64)> = Vec::new(); // (p_vaddr, p_offset, p_filesz)
    let mut dynamic: Option<(u64, u64)> = None; // (p_offset, p_filesz)
    for i in 0..e_phnum {
        let ph = e_phoff + i * e_phentsize;
        if ph + 56 > data.len() {
            break;
        }
        let p_type = read_u32_le(&data, ph);
        let p_offset = read_u64_le(&data, ph + 8);
        let p_vaddr = read_u64_le(&data, ph + 16);
        let p_filesz = read_u64_le(&data, ph + 32);
        match p_type {
            PT_LOAD => loads.push((p_vaddr, p_offset, p_filesz)),
            PT_DYNAMIC => dynamic = Some((p_offset, p_filesz)),
            _ => {}
        }
    }

    // Load bias: anchor on the `PT_LOAD` segment with the lowest `p_offset`.
    let bias = match loads.iter().min_by_key(|(_, p_offset, _)| *p_offset) {
        Some(&(p_vaddr, p_offset, _)) => maps
            .iter()
            .filter(|m| m.ruta == path && m.offset == p_offset)
            .map(|m| m.inicio.saturating_sub(p_vaddr))
            .min()
            .unwrap_or_else(|| bias_de_carga(maps, path).unwrap_or(0)),
        None => 0,
    };

    let (dyn_off, dyn_size) = dynamic
        .ok_or_else(|| format!("{path} has no PT_DYNAMIC segment (not a shared library)"))?;

    // Map virtual address -> file offset across `PT_LOAD` segments.
    let vaddr_to_offset = |v: u64| -> Option<usize> {
        loads.iter().find_map(|&(p_vaddr, p_offset, p_filesz)| {
            if v >= p_vaddr && v < p_vaddr.saturating_add(p_filesz) {
                Some((p_offset + (v - p_vaddr)) as usize)
            } else {
                None
            }
        })
    };

    // Walk `PT_DYNAMIC` for `DT_HASH`, `DT_GNU_HASH`, `DT_SYMTAB`, `DT_STRTAB`.
    let mut dt_hash: Option<u64> = None;
    let mut dt_gnu_hash: Option<u64> = None;
    let mut dt_symtab: Option<u64> = None;
    let mut dt_strtab: Option<u64> = None;
    let mut dt_syment: u64 = 24;
    let mut off = dyn_off as usize;
    let limit = (dyn_off as usize).saturating_add(dyn_size as usize);
    while off + 16 <= data.len() && off < limit {
        let tag = read_u64_le(&data, off) as i64;
        let val = read_u64_le(&data, off + 8);
        if tag == 0 {
            break; // DT_NULL
        }
        match tag {
            DT_HASH => dt_hash = Some(val),
            DT_GNU_HASH => dt_gnu_hash = Some(val),
            DT_SYMTAB => dt_symtab = Some(val),
            DT_STRTAB => dt_strtab = Some(val),
            DT_SYMENT => dt_syment = val,
            _ => {}
        }
        off += 16;
    }

    let symtab_v = dt_symtab.ok_or_else(|| format!("{path} does not declare DT_SYMTAB"))?;
    let strtab_v = dt_strtab.ok_or_else(|| format!("{path} does not declare DT_STRTAB"))?;
    let symtab_off = vaddr_to_offset(symtab_v)
        .ok_or_else(|| format!("{path}: DT_SYMTAB falls outside PT_LOAD segments"))?;
    let strtab_off = vaddr_to_offset(strtab_v)
        .ok_or_else(|| format!("{path}: DT_STRTAB falls outside PT_LOAD segments"))?;

    // Symbol indices to inspect:
    // * with `DT_HASH` => `nchain` gives the exact count of all symbols;
    // * without `DT_HASH` but with `DT_GNU_HASH` => traverse buckets + chains
    //   (this is the case for Antigravity's glibc runtime built with
    //   `--hash-style=gnu`).
    let indices: Vec<usize> = if let Some(h) = dt_hash {
        let ho = vaddr_to_offset(h).unwrap_or(0);
        if ho + 8 <= data.len() {
            (0..(read_u32_le(&data, ho + 4) as usize)).collect()
        } else {
            Vec::new()
        }
    } else if let Some(g) = dt_gnu_hash {
        vaddr_to_offset(g)
            .map(|go| indices_gnu_hash(&data, go))
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    if indices.is_empty() {
        return Err(format!(
            "{path} declares neither DT_HASH nor DT_GNU_HASH: cannot determine exported symbols"
        ));
    }

    let syment = if dt_syment == 0 {
        24
    } else {
        dt_syment as usize
    };
    for i in indices {
        let s = symtab_off + i * syment;
        if s + 24 > data.len() {
            break;
        }
        let st_name = read_u32_le(&data, s) as usize;
        let st_shndx = read_u16_le(&data, s + 6);
        let st_value = read_u64_le(&data, s + 8);
        if st_name == 0 || st_value == 0 || st_shndx == 0 {
            continue; // unnamed, zero-address, or undefined (SHN_UNDEF) symbol
        }
        let n = strtab_off + st_name;
        if n >= data.len() {
            continue;
        }
        let end = data[n..]
            .iter()
            .position(|&c| c == 0)
            .map(|k| n + k)
            .unwrap_or(data.len());
        if String::from_utf8_lossy(&data[n..end]) == name {
            return Ok(bias + st_value);
        }
    }
    Err(format!("{path} does not export '{name}'"))
}

/// Candidate loader symbols tried for dynamic loading.
///
/// All three share the signature `void *f(const char *, int)`, matching the
/// remote call setup.
pub const NOMBRES_CARGA: [&str; 3] = ["dlopen", "__libc_dlopen", "__libc_dlopen_mode"];

/// Resolves the address of `dlopen` **inside process `pid`**.
///
/// Inspects mapped system libraries (`libdl.so` / `libc.so` on Android;
/// `libc.so.6` / `ld-linux*` on glibc) for an exported loader symbol.
pub fn resolver_dlopen(pid: i32) -> Result<u64, String> {
    resolver_dlopen_en(Path::new("/proc"), pid)
}

/// Same as [`resolver_dlopen`] with a configurable `/proc` root.
pub fn resolver_dlopen_en(root: &Path, pid: i32) -> Result<u64, String> {
    let maps = leer_maps_en(root, pid);
    if maps.is_empty() {
        return Err(format!(
            "cannot read /proc/{pid}/maps (did the process exit?)"
        ));
    }
    let mut tried: Vec<String> = Vec::new();
    let mut reasons: Vec<String> = Vec::new();
    // Traverse unique candidate library paths (a single libc spans ~4 mappings).
    for m in &maps {
        if m.ruta.is_empty() || tried.contains(&m.ruta) {
            continue;
        }
        let base = m.ruta.rsplit('/').next().unwrap_or("");
        let is_candidate = base.contains("libdl.so")
            || base.contains("libc.so")
            || base.starts_with("libc.")
            || base.starts_with("ld-linux");
        if !is_candidate {
            continue;
        }
        tried.push(m.ruta.clone());
        for sym_name in NOMBRES_CARGA {
            match buscar_simbolo_elf(&m.ruta, &maps, sym_name) {
                Ok(addr) => return Ok(addr),
                Err(e) => {
                    if sym_name == NOMBRES_CARGA[0] {
                        // Record only the primary symbol's failure to avoid noise
                        // from fallback aliases.
                        reasons.push(format!("{}: {e}", m.ruta));
                    }
                }
            }
        }
    }
    Err(format!(
        "could not find 'dlopen' in any target library (tried: {}; {})",
        if tried.is_empty() {
            "none".to_string()
        } else {
            tried.join(", ")
        },
        if reasons.is_empty() {
            "no details".to_string()
        } else {
            reasons.join(" | ")
        }
    ))
}

/// Groups memory mappings by backing file path (for reports).
pub fn mapas_por_fichero(maps: &[Mapa]) -> BTreeMap<String, Vec<Mapa>> {
    let mut out: BTreeMap<String, Vec<Mapa>> = BTreeMap::new();
    for m in maps {
        out.entry(m.ruta.clone()).or_default().push(m.clone());
    }
    out
}

// ========================================================================= //
// ptrace: registers, target memory, and remote call
// ========================================================================= //

/// Kernel `ptrace` request numbers, defined here so we do not depend on `libc`
/// exposing them with the same integer width across platforms (`c_uint` on
/// glibc/x86_64 vs. `c_int` on Android/musl).
const PTRACE_PEEKDATA: i32 = 2;
const PTRACE_POKEDATA: i32 = 5;
const PTRACE_CONT: i32 = 7;
const PTRACE_GETREGSET: i32 = 0x4204;
const PTRACE_SETREGSET: i32 = 0x4205;
const PTRACE_ATTACH: i32 = 16;
const PTRACE_DETACH: i32 = 17;

/// ELF note type for general-purpose registers (`NT_PRSTATUS`).
const NT_PRSTATUS: i32 = 1;

/// `RTLD_NOW | RTLD_GLOBAL`: resolves all symbols immediately (failing loudly
/// if anything is missing) and exports symbols globally so interposition takes
/// effect for libraries loaded later.
const RTLD_NOW_GLOBAL: u64 = 0x2 | 0x100;

/// "Magic" return address for the remote call.
///
/// Page 0 is never mapped in any process (`mmap_min_addr` is 4096), so
/// returning to `0` triggers a `SIGSEGV` that the injector catches and
/// swallows (never delivered to the app, keeping the app alive).
const MAGIC_RETURN: u64 = 0;

/// Distance below the original `SP` reserved for scratch space (4 KB).
///
/// Below `SP` there is no live app data (the stack grows downward), and 4 KB
/// leaves plenty of room for the kernel signal frame (~1 KB on arm64, 512 B
/// on x86_64).
const AUX_OFFSET: u64 = 0x1000;

/// Separation between scratch base and the call's return slot / path buffer.
const SLOT_OFFSET: u64 = 0x100;

/// Directory where the payload writes hook NDJSON events.
///
/// **Important**: third-party app processes **cannot write to
/// `/data/local/tmp`** (`shell_data_file` label, denied to `untrusted_app`).
/// The payload therefore tries a list of candidate paths and records the first
/// writable one on line 1 of its NDJSON (`"fichero"`). The root daemon reads
/// all of them.
pub const DIR_HOOKS: &str = "/data/local/tmp/megadaemon/state";

/// Default path for the hooks NDJSON file.
pub const NDJSON_HOOKS: &str = "/data/local/tmp/megadaemon/state/hooks.ndjson";

/// Target-memory write backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViaMemoria {
    /// `PTRACE_POKEDATA`/`PEEKDATA` (primary path).
    Ptrace,
    /// `pread`/`pwrite` on `/proc/<pid>/mem` (alternative path).
    ProcMem,
}

impl ViaMemoria {
    /// Short identifier for reports.
    pub fn nombre(&self) -> &'static str {
        match self {
            ViaMemoria::Ptrace => "ptrace-pokedata",
            ViaMemoria::ProcMem => "proc-mem",
        }
    }

    /// Parses the `--mem` CLI option value.
    pub fn desde_texto(t: &str) -> Option<ViaMemoria> {
        match t.trim().to_lowercase().as_str() {
            "" | "ptrace" | "pokedata" => Some(ViaMemoria::Ptrace),
            "mem" | "procmem" | "proc-mem" | "/proc" => Some(ViaMemoria::ProcMem),
            _ => None,
        }
    }
}

// --- Target process registers -------------------------------------------- //

/// General-purpose registers of the target process (aarch64).
///
/// Mirrors the kernel layout (`struct user_pt_regs`) **exactly**:
/// `PTRACE_GETREGSET` copies raw bytes directly into this struct, so field
/// order is part of the ABI contract.
#[cfg(target_arch = "aarch64")]
#[derive(Debug, Clone, Copy, Default)]
pub struct Registros {
    pub x: [u64; 31],
    pub sp: u64,
    pub pc: u64,
    pub pstate: u64,
}

/// General-purpose registers of the target process (x86_64).
///
/// Mirrors the kernel layout (`struct user_regs_struct`) **exactly**.
#[cfg(target_arch = "x86_64")]
#[derive(Debug, Clone, Copy, Default)]
pub struct Registros {
    pub r15: u64,
    pub r14: u64,
    pub r13: u64,
    pub r12: u64,
    pub rbp: u64,
    pub rbx: u64,
    pub r11: u64,
    pub r10: u64,
    pub r9: u64,
    pub r8: u64,
    pub rax: u64,
    pub rcx: u64,
    pub rdx: u64,
    pub rsi: u64,
    pub rdi: u64,
    pub orig_rax: u64,
    pub rip: u64,
    pub cs: u64,
    pub eflags: u64,
    pub rsp: u64,
    pub ss: u64,
    pub fs_base: u64,
    pub gs_base: u64,
    pub ds: u64,
    pub es: u64,
    pub fs: u64,
    pub gs: u64,
}

/// Current stack pointer (`SP`/`RSP`) of the target.
pub fn sp_actual(r: &Registros) -> u64 {
    #[cfg(target_arch = "aarch64")]
    {
        r.sp
    }
    #[cfg(target_arch = "x86_64")]
    {
        r.rsp
    }
}

/// Current program counter (`PC`/`RIP`) of the target.
pub fn pc_actual(r: &Registros) -> u64 {
    #[cfg(target_arch = "aarch64")]
    {
        r.pc
    }
    #[cfg(target_arch = "x86_64")]
    {
        r.rip
    }
}

/// Return value register from the last called function (`x0` on arm64, `rax`
/// on x86_64).
pub fn valor_devuelto(r: &Registros) -> u64 {
    #[cfg(target_arch = "aarch64")]
    {
        r.x[0]
    }
    #[cfg(target_arch = "x86_64")]
    {
        r.rax
    }
}

/// Pure description of a prepared remote call (does not touch any process),
/// allowing register setup to be unit-tested without `ptrace`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LlamadaRemota {
    /// Target function address (`dlopen` inside the target).
    pub pc: u64,
    /// First argument (address of the NUL-terminated `.so` path).
    pub arg0: u64,
    /// Second argument (`RTLD_NOW | RTLD_GLOBAL`).
    pub arg1: u64,
    /// New `SP`/`RSP` for the target thread.
    pub sp: u64,
    /// Stack address where the return address must be written (x86_64 only;
    /// unused on arm64 because the return address goes in `x30`).
    pub ranura_retorno: u64,
    /// Return address (magic address `0`, unmapped).
    pub magico: u64,
}

/// Computes `(scratch_base, return_slot)` below `original_sp`, 16-byte aligned.
fn stack_scratch_and_slot(original_sp: u64) -> (u64, u64) {
    let scratch = original_sp.saturating_sub(AUX_OFFSET) & !0xF;
    (scratch, scratch + SLOT_OFFSET)
}

/// Address on the target stack where the library path is written.
///
/// MEASURED (2026-11-26, phone): the path MUST sit **ABOVE** the call's final
/// `SP`. Because the AArch64 stack grows downward, placing the path below `SP`
/// lets `dlopen` overwrite it with its own stack frames and silently return
/// `NULL` (`handle = 0`). Placing it above `slot` leaves `SLOT_OFFSET` bytes
/// of free stack below `SP` for normal execution.
pub fn dir_ruta_por_encima_del_sp(original_sp: u64) -> u64 {
    let (_, slot) = stack_scratch_and_slot(original_sp);
    slot + 16
}

/// Prepares the remote `dlopen(path, RTLD_NOW | RTLD_GLOBAL)` call from the
/// target's current registers.
///
/// * Sets `SP` to the return slot below the original stack pointer.
/// * On x86_64, points `ranura_retorno` to `RSP` (matching a `call` instruction
///   where `RSP % 16 == 8`).
/// * On arm64, leaves `ranura_retorno = 0` and places the return address in
///   `x30` (`LR`) when applied.
pub fn preparar_llamada(r: &Registros, dlopen_addr: u64, path_addr: u64) -> LlamadaRemota {
    let (_, slot) = stack_scratch_and_slot(sp_actual(r));
    #[cfg(target_arch = "aarch64")]
    let (sp, return_slot) = (slot, 0);
    #[cfg(target_arch = "x86_64")]
    let (sp, return_slot) = (slot + 8, slot + 8); // after `call`, RSP == 8 (mod 16)
    LlamadaRemota {
        pc: dlopen_addr,
        arg0: path_addr,
        arg1: RTLD_NOW_GLOBAL,
        sp,
        ranura_retorno: return_slot,
        magico: MAGIC_RETURN,
    }
}

impl LlamadaRemota {
    /// Applies the remote call setup onto `r`.
    pub fn aplicar(&self, r: &mut Registros) {
        #[cfg(target_arch = "aarch64")]
        {
            r.x[0] = self.arg0;
            r.x[1] = self.arg1;
            r.x[30] = self.magico;
            r.sp = self.sp;
            r.pc = self.pc;
        }
        #[cfg(target_arch = "x86_64")]
        {
            r.rdi = self.arg0;
            r.rsi = self.arg1;
            r.rax = 0;
            r.rsp = self.sp;
            r.rip = self.pc;
        }
    }
}

// --- ptrace wrapper ------------------------------------------------------ //

/// Formats an OS `errno` value into a human-readable message.
fn format_errno(e: i32) -> String {
    format!("{} (errno {e})", std::io::Error::from_raw_os_error(e))
}

/// Calls `ptrace` via the safe `crate::sys` boundary (`ptrace_con_errno`).
///
/// MEASURED (2026-11-30): `crate::sys::ptrace_con_errno` resets `errno` to 0
/// before invoking `ptrace` and returns `(ret_val, errno)` afterward, keeping
/// all `unsafe` platform FFI inside the `sys` boundary. Because
/// `PTRACE_PEEKDATA` can legitimately return `-1`, success is determined by
/// `errno == 0`, never by the return value.
fn ptrace_call(req: i32, pid: i32, addr: u64, data: u64) -> Result<i64, i32> {
    match crate::sys::ptrace_con_errno(req, pid, addr, data) {
        Ok((val, 0)) => Ok(val),
        Ok((_, err)) => Err(err),
        Err(e) => Err(e
            .causa()
            .and_then(|c| c.raw_os_error())
            .unwrap_or(libc::EIO)),
    }
}

/// Attaches to `pid` with `PTRACE_ATTACH` and waits for it to stop.
pub fn adjuntar(pid: i32) -> Result<(), String> {
    if let Err(e) = ptrace_call(PTRACE_ATTACH, pid, 0, 0) {
        let hint = match e {
            libc::EPERM => {
                "EPERM: target denies ptrace. On Android with SELinux Enforcing, \
                 try: magiskpolicy --live \"allow magisk tracer trace:process\" \
                 (and verify the target process does not have dumpable=0)"
            }
            libc::ESRCH => "ESRCH: process does not exist (did it exit?)",
            _ => "",
        };
        return Err(format!(
            "PTRACE_ATTACH(pid={pid}) failed: {}{}",
            format_errno(e),
            if hint.is_empty() {
                String::new()
            } else {
                format!(" — {hint}")
            }
        ));
    }
    let status = wait_for_stop(pid, 5_000)?;
    if !libc::WIFSTOPPED(status) {
        return Err(format!(
            "process {pid} did not stop after PTRACE_ATTACH (status={status})"
        ));
    }
    Ok(())
}

/// Detaches from `pid`, letting it continue normally.
pub fn soltar(pid: i32) {
    let _ = ptrace_call(PTRACE_DETACH, pid, 0, 0);
}

/// Resumes `pid` **without** delivering any signal.
fn continue_process(pid: i32) -> Result<(), String> {
    ptrace_call(PTRACE_CONT, pid, 0, 0)
        .map(|_| ())
        .map_err(|e| format!("PTRACE_CONT(pid={pid}) failed: {}", format_errno(e)))
}

/// Waits for `pid` to stop again, up to `timeout_ms` milliseconds.
///
/// MEASURED (2026-11-26, phone): `waitpid` **without** `__WALL` does NOT see
/// stops from a `PTRACE_ATTACH`ed process (since it is not a real child of the
/// injector), returning 0 until the 15,000 ms timeout expires even though the
/// process is already stopped. With `__WALL` the stop is observed immediately.
fn wait_for_stop(pid: i32, timeout_ms: u64) -> Result<i32, String> {
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        // MEASURED (2026-11-30): `waitpid` (with `__WALL`) lives in the `sys`
        // boundary (`crate::sys::esperar_hijo`), so this module stays 100% safe.
        match crate::sys::esperar_hijo(pid, true) {
            Ok(Some((rc, status))) if rc == pid => return Ok(status),
            Ok(_) => {}
            Err(e) => {
                let errno = e.causa().and_then(|c| c.raw_os_error()).unwrap_or(0);
                if errno == libc::EINTR {
                    continue;
                }
                return Err(format!("waitpid({pid}) failed: {}", format_errno(errno)));
            }
        }
        if Instant::now() >= deadline {
            return Err(format!("process {pid} did not stop within {timeout_ms} ms"));
        }
        std::thread::sleep(Duration::from_millis(inject_poll_ms()));
    }
}

/// Reads the target process's general-purpose registers.
pub fn leer_registros(pid: i32) -> Result<Registros, String> {
    let mut regs = Registros::default();
    let mut iov = libc::iovec {
        iov_base: &mut regs as *mut Registros as *mut libc::c_void,
        iov_len: std::mem::size_of::<Registros>(),
    };
    ptrace_call(
        PTRACE_GETREGSET,
        pid,
        NT_PRSTATUS as u64,
        &mut iov as *mut libc::iovec as u64,
    )
    .map_err(|e| format!("PTRACE_GETREGSET(pid={pid}) failed: {}", format_errno(e)))?;
    Ok(regs)
}

/// Writes the target process's general-purpose registers.
pub fn escribir_registros(pid: i32, regs: &Registros) -> Result<(), String> {
    let mut iov = libc::iovec {
        iov_base: regs as *const Registros as *mut libc::c_void,
        iov_len: std::mem::size_of::<Registros>(),
    };
    ptrace_call(
        PTRACE_SETREGSET,
        pid,
        NT_PRSTATUS as u64,
        &mut iov as *mut libc::iovec as u64,
    )
    .map(|_| ())
    .map_err(|e| format!("PTRACE_SETREGSET(pid={pid}) failed: {}", format_errno(e)))
}

// --- Target process memory ----------------------------------------------- //

/// Reader/writer for another process's address space.
///
/// Supports two switchable backends (see module docs):
/// * [`ViaMemoria::Ptrace`]: `PTRACE_POKEDATA`/`PEEKDATA`.
/// * [`ViaMemoria::ProcMem`]: `pread`/`pwrite` over `/proc/<pid>/mem`.
pub struct Memoria {
    pid: i32,
    via: ViaMemoria,
    fd: Option<std::fs::File>,
}

impl Memoria {
    /// Opens the requested memory access backend for `pid`.
    pub fn abrir(pid: i32, via: ViaMemoria) -> Result<Self, String> {
        let fd = match via {
            ViaMemoria::Ptrace => None,
            ViaMemoria::ProcMem => {
                let path = format!("/proc/{pid}/mem");
                let f = std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(&path)
                    .map_err(|e| format!("cannot open {path}: {e}"))?;
                Some(f)
            }
        };
        Ok(Memoria { pid, via, fd })
    }

    /// Returns the active backend.
    pub fn via(&self) -> ViaMemoria {
        self.via
    }

    fn proc_mem_file(&self) -> Result<&std::fs::File, String> {
        self.fd
            .as_ref()
            .ok_or_else(|| "/proc/<pid>/mem file is not open".to_string())
    }

    /// Reads `len` bytes from target memory starting at `addr`.
    pub fn leer(&mut self, addr: u64, len: usize) -> Result<Vec<u8>, String> {
        if len == 0 {
            return Ok(Vec::new());
        }
        match self.via {
            ViaMemoria::Ptrace => {
                let mut out = Vec::with_capacity(len);
                let mut read = 0usize;
                while read < len {
                    let cur = addr + read as u64;
                    let base = cur & !0x7;
                    let bytes = read_word(self.pid, base)?.to_le_bytes();
                    let within = (cur - base) as usize;
                    let copy_len = (8 - within).min(len - read);
                    out.extend_from_slice(&bytes[within..within + copy_len]);
                    read += copy_len;
                }
                Ok(out)
            }
            ViaMemoria::ProcMem => {
                let f = self.proc_mem_file()?;
                let mut buf = vec![0u8; len];
                let n = f.read_at(&mut buf, addr).map_err(|e| {
                    format!("read(/proc/{}/mem, 0x{addr:x}) failed: {e}", self.pid)
                })?;
                buf.truncate(n);
                Ok(buf)
            }
        }
    }

    /// Writes `data` into target memory starting at `addr`.
    pub fn escribir(&mut self, addr: u64, data: &[u8]) -> Result<(), String> {
        if data.is_empty() {
            return Ok(());
        }
        match self.via {
            ViaMemoria::Ptrace => {
                let mut written = 0usize;
                while written < data.len() {
                    let cur = addr + written as u64;
                    let base = cur & !0x7;
                    let within = (cur - base) as usize;
                    let copy_len = (8 - within).min(data.len() - written);
                    let mut bytes = if within == 0 && copy_len == 8 {
                        [0u8; 8]
                    } else {
                        read_word(self.pid, base)?.to_le_bytes()
                    };
                    bytes[within..within + copy_len]
                        .copy_from_slice(&data[written..written + copy_len]);
                    write_word(self.pid, base, u64::from_le_bytes(bytes))?;
                    written += copy_len;
                }
                Ok(())
            }
            ViaMemoria::ProcMem => {
                let f = self.proc_mem_file()?;
                f.write_at(data, addr).map_err(|e| {
                    format!(
                        "write(/proc/{}/mem, 0x{addr:x}, {} B) failed: {e}",
                        self.pid,
                        data.len()
                    )
                })?;
                Ok(())
            }
        }
    }
}

/// Reads an 8-byte word from target memory via `PTRACE_PEEKDATA`.
fn read_word(pid: i32, addr: u64) -> Result<u64, String> {
    ptrace_call(PTRACE_PEEKDATA, pid, addr, 0)
        .map(|v| v as u64)
        .map_err(|e| format!("PTRACE_PEEKDATA(0x{addr:x}) failed: {}", format_errno(e)))
}

/// Writes an 8-byte word into target memory via `PTRACE_POKEDATA`.
fn write_word(pid: i32, addr: u64, val: u64) -> Result<(), String> {
    ptrace_call(PTRACE_POKEDATA, pid, addr, val)
        .map(|_| ())
        .map_err(|e| format!("PTRACE_POKEDATA(0x{addr:x}) failed: {}", format_errno(e)))
}

// --- Injection report ---------------------------------------------------- //

/// Structured injection report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Informe {
    /// Whether the library load was verified end-to-end.
    pub ok: bool,
    pub pid: i32,
    /// Target process name.
    pub proceso: String,
    /// Path of the injected `.so`.
    pub biblioteca: String,
    /// Whether `PTRACE_ATTACH` succeeded.
    pub adjunto: bool,
    /// Whether `dlopen` returned a non-zero handle.
    pub handle_valido: bool,
    /// Whether the `.so` appears in `/proc/<pid>/maps` (real verification).
    pub cargada: bool,
    /// Resolved `dlopen` address in the target (hex).
    pub dlopen_addr: Option<String>,
    /// Memory write backend used.
    pub via_memoria: String,
    /// Exact error message (with `errno`) if any step failed.
    pub error: Option<String>,
    /// Step-by-step execution trace (for on-device debugging).
    pub pasos: Vec<String>,
}

impl Informe {
    fn new(pid: i32, process: &str, library: &str, via: ViaMemoria) -> Self {
        Informe {
            ok: false,
            pid,
            proceso: process.to_string(),
            biblioteca: library.to_string(),
            adjunto: false,
            handle_valido: false,
            cargada: false,
            dlopen_addr: None,
            via_memoria: via.nombre().to_string(),
            error: None,
            pasos: Vec::new(),
        }
    }

    fn step(&mut self, text: &str) {
        self.pasos.push(text.to_string());
    }
}

/// Injects `library` into process `pid`.
///
/// Always returns an [`Informe`]: any error (with `errno` when applicable) is
/// recorded in `error`.
pub fn inyectar(pid: i32, library: &str, via: ViaMemoria) -> Informe {
    let mut report = Informe::new(pid, "", library, via);
    let cmdline = leer_cmdline(pid).unwrap_or_default();
    report.proceso = cmdline.split_whitespace().next().unwrap_or("").to_string();

    if !Path::new(library).exists() {
        report.error = Some(format!("library {library} does not exist"));
        report.step("library does not exist");
        return report;
    }

    // 1) Attach.
    match adjuntar(pid) {
        Ok(()) => {
            report.adjunto = true;
            report.step("PTRACE_ATTACH succeeded");
        }
        Err(e) => {
            report.error = Some(e);
            report.step("PTRACE_ATTACH failed");
            return report;
        }
    }

    // From here on the process is stopped: we MUST always restore and detach.
    //
    // Original registers are read ONCE and ALWAYS restored before detaching
    // (on both success and failure); otherwise the app resumes with PC at the
    // magic address (0) and crashes with SIGSEGV.
    let original_regs = match leer_registros(pid) {
        Ok(r) => r,
        Err(e) => {
            report.error = Some(e);
            report.step("could not read target registers");
            let _ = continue_process(pid);
            soltar(pid);
            return report;
        }
    };

    if let Err(e) = inject_stopped(pid, library, via, &mut report, &original_regs) {
        if report.error.is_none() {
            report.error = Some(e);
        }
    }

    // ALWAYS restore original context and detach.
    let _ = escribir_registros(pid, &original_regs);
    let _ = continue_process(pid);
    soltar(pid);
    report
}

/// Core injection sequence while the target process is already stopped.
fn inject_stopped(
    pid: i32,
    library: &str,
    via: ViaMemoria,
    report: &mut Informe,
    original_regs: &Registros,
) -> Result<(), String> {
    // 2) Resolve `dlopen` INSIDE the target process.
    let dlopen_addr = match resolver_dlopen(pid) {
        Ok(d) => d,
        Err(e) => {
            report.step(&format!("could not resolve dlopen: {e}"));
            return Err(e);
        }
    };
    report.dlopen_addr = Some(format!("0x{dlopen_addr:x}"));
    report.step(&format!("dlopen in target: 0x{dlopen_addr:x}"));

    // 3) Check writable scratch region on the target stack.
    let original_sp = sp_actual(original_regs);
    let maps = leer_maps(pid);
    let (scratch, slot) = stack_scratch_and_slot(original_sp);
    let region_ok = maps
        .iter()
        .any(|m| m.escribible() && m.contiene(scratch) && m.contiene(slot + 16));
    if !region_ok {
        let e = format!(
            "no writable region found on target stack (sp=0x{original_sp:x}, \
             expected 0x{scratch:x}); stack mapping may be protected"
        );
        report.step(&e);
        return Err(e);
    }

    // 4) Write the NUL-terminated `.so` path and prepare the remote call.
    //
    // MEASURED (2026-11-26, phone): the path MUST sit **ABOVE** the call's
    // final SP (the AArch64 stack grows downward: placing the path below SP
    // lets `dlopen` overwrite it and return NULL without explanation). With
    // the path at `scratch` and SP at `slot = scratch + 0x100`, the path lay
    // BELOW SP and `dlopen` read garbage, returning handle=0.
    let mut mem = Memoria::abrir(pid, via)?;
    let mut path_bytes = library.as_bytes().to_vec();
    path_bytes.push(0);
    if path_bytes.len() > SLOT_OFFSET as usize {
        let e = format!("library path is too long ({} B)", path_bytes.len());
        report.step(&e);
        return Err(e);
    }
    // Placed above the final SP (`slot` on aarch64, `slot + 8` on x86_64).
    let path_addr = dir_ruta_por_encima_del_sp(original_sp);
    mem.escribir(path_addr, &path_bytes)?;
    report.step(&format!(
        "path written at 0x{path_addr:x} ({} B)",
        path_bytes.len()
    ));

    let call = preparar_llamada(original_regs, dlopen_addr, path_addr);
    if call.ranura_retorno != 0 {
        mem.escribir(call.ranura_retorno, &call.magico.to_le_bytes())?;
    }
    let mut regs = *original_regs;
    call.aplicar(&mut regs);
    escribir_registros(pid, &regs)?;
    report.step(&format!(
        "call prepared: pc=0x{:x} sp=0x{:x} return=0x{:x}",
        call.pc, call.sp, call.magico
    ));

    // 5) RESUME the process: until now it remained stopped from
    //    `PTRACE_ATTACH`, so without `PTRACE_CONT` `dlopen` would never run
    //    and the wait below would time out at 15,000 ms (MEASURED 2026-11-26,
    //    phone).
    //
    // Resume with signal 0: when `dlopen` returns to the magic address (0),
    // the kernel delivers a SIGSEGV signal-delivery-stop caught by the wait.
    match continue_process(pid) {
        Ok(()) => report.step("process resumed to execute remote call"),
        Err(e) => {
            report.step(&e);
            return Err(e);
        }
    }

    // 6) Wait for return: `dlopen` returns to address 0 and triggers SIGSEGV.
    let status = match wait_for_stop(pid, 15_000) {
        Ok(s) => s,
        Err(e) => {
            report.step(&format!("remote call did not return: {e}"));
            return Err(e);
        }
    };
    let return_regs = leer_registros(pid)?;
    let return_pc = pc_actual(&return_regs);
    let signal = if libc::WIFSTOPPED(status) {
        libc::WSTOPSIG(status)
    } else {
        0
    };

    // Returning to the magic address leaves PC == 0 (the CPU faulted fetching
    // from address 0 and the kernel stopped the thread with SIGSEGV).
    if return_pc != MAGIC_RETURN {
        let e = format!(
            "remote call did not return to magic address (pc=0x{return_pc:x}, signal={signal}): \
             dlopen faulted inside target"
        );
        report.step(&e);
        return Err(e);
    }

    let handle = valor_devuelto(&return_regs);
    report.handle_valido = handle != 0;
    report.step(&format!(
        "dlopen returned: handle=0x{handle:x} (signal={signal})"
    ));

    // 7) REAL verification: the `.so` must appear in `/proc/<pid>/maps`.
    let post_maps = leer_maps(pid);
    let file_name = Path::new(library)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let loaded = post_maps
        .iter()
        .any(|m| !m.ruta.is_empty() && m.ruta.ends_with(&file_name));
    report.cargada = loaded;
    if loaded {
        report.step(&format!("VERIFIED: {file_name} appears in /proc/{pid}/maps"));
    } else {
        report.step(&format!(
            "WARNING: {file_name} does NOT appear in /proc/{pid}/maps (load cannot be confirmed)"
        ));
    }

    // 8) Restore original context (the process resumes exactly as before).
    escribir_registros(pid, original_regs)?;
    report.step("original registers restored");
    report.ok = loaded && report.handle_valido;
    if !report.ok {
        report.error = Some(
            "could not verify load: dlopen returned NULL or .so is absent from target maps"
                .to_string(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_proc_file(dir: &Path, pid: i32, name: &str, content: &[u8]) {
        let d = dir.join(pid.to_string());
        let _ = std::fs::create_dir_all(&d);
        let _ = std::fs::write(d.join(name), content);
    }

    #[test]
    fn reads_cmdline_and_replaces_nuls() {
        let tmp = std::env::temp_dir().join(format!("md-inject-t1-{}", std::process::id()));
        write_proc_file(&tmp, 4242, "cmdline", b"com.agy.app\0--flag\0");
        let c = leer_cmdline_en(&tmp, 4242).expect("cmdline");
        assert_eq!(c, "com.agy.app --flag");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn lists_processes_with_case_insensitive_filter() {
        let tmp = std::env::temp_dir().join(format!("md-inject-t2-{}", std::process::id()));
        write_proc_file(&tmp, 100, "cmdline", b"com.agy.antigravity\0");
        write_proc_file(&tmp, 200, "cmdline", b"system_server\0");
        write_proc_file(&tmp, 300, "cmdline", b"note\0");
        let all = listar_procesos_en(&tmp, "");
        assert_eq!(all.len(), 3);
        let agy = listar_procesos_en(&tmp, "ANTIGRAVITY");
        assert_eq!(agy.len(), 1);
        assert_eq!(agy[0].pid, 100);
        assert_eq!(agy[0].nombre, "com.agy.antigravity");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn resolves_numeric_and_named_pid() {
        let tmp = std::env::temp_dir().join(format!("md-inject-t3-{}", std::process::id()));
        write_proc_file(&tmp, 777, "cmdline", b"com.agy.antigravity\0");
        assert_eq!(resolver_pid_en(&tmp, "777").unwrap_or(-1), 777);
        assert_eq!(
            resolver_pid_en(&tmp, "com.agy.antigravity").unwrap_or(-1),
            777
        );
        let e = resolver_pid_en(&tmp, "nonexistent").unwrap_err();
        assert!(e.contains("no hay ningún proceso"), "message: {e}");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parses_maps() {
        let text = "55d0f0a0-55d0f0b0 r--p 00000000 fd:01 1234    /system/lib64/libc.so\n\
                    55d0f0b0-55d10000 r-xp 00001000 fd:01 1234    /system/lib64/libc.so\n\
                    7f000000-7f002000 rw-p 00000000 00:00 0       [anon:dalvik-main space]\n";
        let m = parse_maps(text);
        assert_eq!(m.len(), 3);
        assert_eq!(m[0].inicio, 0x55d0f0a0);
        assert_eq!(m[0].fin, 0x55d0f0b0);
        assert_eq!(m[0].ruta, "/system/lib64/libc.so");
        assert!(!m[0].escribible());
        assert!(m[1].ejecutable());
        assert!(m[2].escribible());
        assert!(m[2].ruta.starts_with("[anon"));
    }

    #[test]
    fn load_bias_is_min_start_minus_offset() {
        let maps = parse_maps(
            "1000-2000 r--p 00000000 00:00 0 /a/lib.so\n\
             2000-3000 r-xp 00001000 00:00 0 /a/lib.so\n",
        );
        assert_eq!(bias_de_carga(&maps, "/a/lib.so"), Some(0x1000));
        assert_eq!(bias_de_carga(&maps, "/b/other.so"), None);
    }

    /// MEASURED (2026-11-26, phone): `/proc/<pid>/maps` of Antigravity's LS
    /// contains **non-UTF-8** bytes inside `[anon:…]` labels. `read_to_string`
    /// previously failed with `InvalidData` and reported the process dead while
    /// it was alive. Regression test for lossy byte decoding.
    #[test]
    fn reads_maps_containing_non_utf8_bytes() {
        let root = std::env::temp_dir().join(format!("md_maps_{}", std::process::id()));
        // Exact non-UTF-8 bytes observed on the phone: `[anon:(??Lq]`.
        let content: &[u8] = b"70ccc00000-70d0000000 ---p 00000000 00:00 0 [anon:(\xf3\x9cLq]\n\
                               7f000000-7f002000 r-xp 00000000 00:00 0 /system/lib64/libc.so\n";
        write_proc_file(&root, 4242, "maps", content);
        let maps = leer_maps_en(&root, 4242);
        assert_eq!(maps.len(), 2, "maps should be parsed: {maps:?}");
        assert_eq!(maps[0].inicio, 0x70ccc00000);
        assert!(maps[1].ruta.contains("libc.so"));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Builds a minimal synthetic ELF64 with symbol and hash tables so the
    /// parser can be tested independently of the host libc.
    ///
    /// `with_gnu_hash`/`with_hash` select which dynamic hash tags are emitted:
    /// `true/false` => only `DT_GNU_HASH`; `false/true` => only `DT_HASH`;
    /// `false/false` => neither (the parser must return a clear error).
    ///
    /// Exports `dlopen` at `0x1234` and `dlsym` at `0x5678`.
    fn test_elf(with_gnu_hash: bool, with_hash: bool) -> Vec<u8> {
        let data_off = 0x200usize;
        let strtab: &[u8] = b"\0dlopen\0dlsym\0";
        let str_off = data_off;
        let sym_off = str_off + strtab.len();
        let gnu_off = sym_off + 3 * 24; // 3 symbols: null entry + 2 exports
        let hash_off = gnu_off + 40;
        let dyn_off = hash_off + 8;
        let total = dyn_off + 5 * 16;

        let mut d = vec![0u8; total];
        let put16 = |d: &mut Vec<u8>, at: usize, v: u16| {
            d[at..at + 2].copy_from_slice(&v.to_le_bytes());
        };
        let put32 = |d: &mut Vec<u8>, at: usize, v: u32| {
            d[at..at + 4].copy_from_slice(&v.to_le_bytes());
        };
        let put64 = |d: &mut Vec<u8>, at: usize, v: u64| {
            d[at..at + 8].copy_from_slice(&v.to_le_bytes());
        };

        // --- ELF64 header ---
        d[0..4].copy_from_slice(b"\x7fELF");
        d[4] = 2; // ELFCLASS64
        d[5] = 1; // ELFDATA2LSB
        d[6] = 1; // EV_CURRENT
        put16(&mut d, 16, 3); // ET_DYN
        put16(&mut d, 18, 0xb7); // EM_AARCH64
        put32(&mut d, 20, 1); // e_version
        put64(&mut d, 0x20, 0x40); // e_phoff
        put16(&mut d, 0x34, 64); // e_ehsize
        put16(&mut d, 0x36, 56); // e_phentsize
        put16(&mut d, 0x38, 3); // e_phnum

        // --- Three program headers ---
        let ph = |i: usize| 0x40 + i * 56;
        // PT_LOAD covering the entire file (vaddr == offset).
        let p = ph(0);
        put32(&mut d, p, 1);
        put32(&mut d, p + 4, 5);
        put64(&mut d, p + 32, total as u64);
        put64(&mut d, p + 40, total as u64);
        put64(&mut d, p + 48, 0x1000);
        // PT_DYNAMIC
        let p = ph(1);
        put32(&mut d, p, 2);
        put32(&mut d, p + 4, 6);
        put64(&mut d, p + 8, dyn_off as u64);
        put64(&mut d, p + 16, dyn_off as u64);
        put64(&mut d, p + 32, (5 * 16) as u64);
        put64(&mut d, p + 40, (5 * 16) as u64);
        put64(&mut d, p + 48, 8);
        // PT_GNU_STACK (ignored by parser, fills e_phnum)
        let p = ph(2);
        put32(&mut d, p, 0x6474e551);
        put32(&mut d, p + 4, 7);
        put64(&mut d, p + 32, total as u64);
        put64(&mut d, p + 40, total as u64);

        // --- String and symbol tables ---
        d[str_off..str_off + strtab.len()].copy_from_slice(strtab);
        let put_sym = |d: &mut Vec<u8>, at: usize, name_off: u32, value: u64| {
            put32(d, at, name_off);
            d[at + 4] = 0x12; // STB_GLOBAL | STT_FUNC
            put16(d, at + 6, 1); // st_shndx = 1 (defined)
            put64(d, at + 8, value);
            put64(d, at + 16, 0x20);
        };
        put_sym(&mut d, sym_off, 0, 0); // null entry
        put_sym(&mut d, sym_off + 24, 1, 0x1234); // "dlopen"
        put_sym(&mut d, sym_off + 48, 8, 0x5678); // "dlsym"

        // --- DT_GNU_HASH: 1 bucket, symoffset=1, 2-entry chain ---
        put32(&mut d, gnu_off, 1); // nbuckets
        put32(&mut d, gnu_off + 4, 1); // symoffset
        put32(&mut d, gnu_off + 8, 1); // bloom_size
        put32(&mut d, gnu_off + 12, 0); // bloom_shift
        put64(&mut d, gnu_off + 16, 0); // bloom[0]
        put32(&mut d, gnu_off + 24, 1); // buckets[0] -> symbol 1
        put32(&mut d, gnu_off + 28, 0); // chain[0]: continues
        put32(&mut d, gnu_off + 32, 1); // chain[1]: end (bit 0)

        // --- Classic DT_HASH ---
        put32(&mut d, hash_off, 1); // nbucket
        put32(&mut d, hash_off + 4, 3); // nchain (symbol count)

        // --- Dynamic table ---
        let mut e = 0usize;
        let mut emit_tag = |d: &mut Vec<u8>, tag: u64, val: u64| {
            let at = dyn_off + e * 16;
            put64(d, at, tag);
            put64(d, at + 8, val);
            e += 1;
        };
        emit_tag(&mut d, 6, sym_off as u64); // DT_SYMTAB
        emit_tag(&mut d, 5, str_off as u64); // DT_STRTAB
        emit_tag(&mut d, 11, 24); // DT_SYMENT
        if with_gnu_hash {
            emit_tag(&mut d, DT_GNU_HASH as u64, gnu_off as u64);
        }
        if with_hash {
            emit_tag(&mut d, DT_HASH as u64, hash_off as u64);
        }
        emit_tag(&mut d, 0, 0); // DT_NULL
        d
    }

    /// MEASURED (2026-11-26, phone): Antigravity's runtime libc
    /// (`/data/user/0/com.agy/files/runtime/lib/libc.so.6`) declares **only**
    /// `DT_GNU_HASH` (no `DT_HASH`) and exports `dlopen` at `0x871e0`.
    /// Regression test verifying GNU-hash, SysV-hash, and missing-hash paths.
    #[test]
    fn finds_symbols_in_elf_with_only_gnu_hash() {
        let dir = std::env::temp_dir().join(format!("md_elf_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let maps: Vec<Mapa> = Vec::new();

        let gnu_path = dir.join("libgnu.so");
        std::fs::write(&gnu_path, test_elf(true, false)).unwrap();
        let gnu_str = gnu_path.to_str().unwrap();
        assert_eq!(
            buscar_simbolo_elf(gnu_str, &maps, "dlopen").unwrap(),
            0x1234,
            "should find dlopen with DT_GNU_HASH only"
        );
        assert_eq!(buscar_simbolo_elf(gnu_str, &maps, "dlsym").unwrap(), 0x5678);

        // Classic DT_HASH path still works.
        let hash_path = dir.join("libhash.so");
        std::fs::write(&hash_path, test_elf(false, true)).unwrap();
        assert_eq!(
            buscar_simbolo_elf(hash_path.to_str().unwrap(), &maps, "dlopen").unwrap(),
            0x1234
        );

        // Missing hash tables must produce a clear error mentioning DT_GNU_HASH.
        let none_path = dir.join("libnone.so");
        std::fs::write(&none_path, test_elf(false, false)).unwrap();
        let e = buscar_simbolo_elf(none_path.to_str().unwrap(), &maps, "dlopen").unwrap_err();
        assert!(
            e.contains("DT_GNU_HASH"),
            "error should name the missing table: {e}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Validates the ELF parser **against the current process**: the resolved
    /// address of `dlopen` must match `dlsym(RTLD_DEFAULT, "dlopen")`.
    #[test]
    fn elf_parser_matches_dlsym_for_dlopen() {
        let maps = leer_maps(std::process::id() as i32);
        let path = maps
            .iter()
            .find(|m| {
                m.ruta.contains("libc.so")
                    || m.ruta.contains("libc-")
                    || m.ruta.contains("ld-linux")
            })
            .map(|m| m.ruta.clone())
            .expect("libc not found in /proc/self/maps");
        let by_elf = match buscar_simbolo_elf(&path, &maps, "dlopen") {
            Ok(v) => v,
            Err(e) => {
                // Some libc builds do not export `dlopen` directly; report and skip.
                eprintln!("dlopen not exported by {path}: {e}");
                return;
            }
        };
        let by_dlsym =
            crate::sys::dlsym_por_defecto("dlopen").expect("dlsym did not return dlopen");
        assert_ne!(by_dlsym, 0, "dlsym returned zero for dlopen");
        assert_eq!(
            by_elf, by_dlsym,
            "ELF parser and dlsym disagree on {path}"
        );
    }

    /// Registers with a **realistic** stack pointer.
    ///
    /// MEASURED (2026-11-23): `Registros::default()` leaves `SP == 0`, making
    /// the "path lies below original SP" assertion vacuously false (`0x1234 < 0`).
    fn regs_with_sp() -> Registros {
        let mut r = Registros::default();
        #[cfg(target_arch = "aarch64")]
        {
            r.sp = 0x7fff_0000_0000;
        }
        #[cfg(target_arch = "x86_64")]
        {
            r.rsp = 0x7fff_0000_0000;
        }
        r
    }

    #[test]
    fn remote_call_is_pure_and_below_original_sp() {
        let r = regs_with_sp();
        let call = preparar_llamada(&r, 0xdeadbeef, 0x1234);
        assert_eq!(call.pc, 0xdeadbeef);
        assert_eq!(call.arg0, 0x1234);
        assert_eq!(call.arg1, RTLD_NOW_GLOBAL);
        assert_eq!(call.magico, MAGIC_RETURN);
        assert!(
            call.sp < sp_actual(&r),
            "new SP must lie below original SP"
        );
        assert!(call.arg0 < sp_actual(&r), "path must lie below original SP");
    }

    /// MEASURED (2026-11-26, phone): the library path MUST sit **ABOVE** the
    /// final SP so `dlopen`'s stack frames cannot overwrite it.
    #[test]
    fn library_path_lies_above_final_sp() {
        let r = regs_with_sp();
        let path_addr = dir_ruta_por_encima_del_sp(sp_actual(&r));
        let call = preparar_llamada(&r, 0xdeadbeef, path_addr);
        assert_eq!(call.arg0, path_addr);
        assert!(
            call.arg0 > call.sp,
            "path (0x{:x}) must lie above final SP (0x{:x})",
            call.arg0,
            call.sp
        );
        // Still below the original SP (inside the stack region).
        assert!(call.arg0 < sp_actual(&r));
    }

    #[test]
    fn remote_call_applies_expected_registers() {
        let mut r = Registros::default();
        let call = preparar_llamada(&r, 0xdeadbeef, 0x1234);
        call.aplicar(&mut r);
        assert_eq!(pc_actual(&r), 0xdeadbeef);
        assert_eq!(sp_actual(&r), call.sp);
        #[cfg(target_arch = "aarch64")]
        {
            assert_eq!(r.x[0], 0x1234);
            assert_eq!(r.x[1], RTLD_NOW_GLOBAL);
            assert_eq!(r.x[30], MAGIC_RETURN);
            assert_eq!(call.ranura_retorno, 0);
        }
        #[cfg(target_arch = "x86_64")]
        {
            assert_eq!(r.rdi, 0x1234);
            assert_eq!(r.rsi, RTLD_NOW_GLOBAL);
            assert_eq!(call.ranura_retorno, call.sp);
        }
    }

    #[test]
    fn new_sp_is_properly_aligned() {
        let mut r = Registros::default();
        #[cfg(target_arch = "aarch64")]
        {
            r.sp = 0x7fff_1234_5678;
        }
        #[cfg(target_arch = "x86_64")]
        {
            r.rsp = 0x7fff_1234_5678;
        }
        let call = preparar_llamada(&r, 1, 2);
        #[cfg(target_arch = "aarch64")]
        assert_eq!(call.sp % 16, 0, "arm64 SP must be 16-byte aligned");
        #[cfg(target_arch = "x86_64")]
        assert_eq!(
            call.sp % 16,
            8,
            "after a call, x86_64 RSP must satisfy RSP % 16 == 8"
        );
    }

    #[test]
    fn memory_backends_parse_from_text() {
        assert_eq!(ViaMemoria::desde_texto("ptrace"), Some(ViaMemoria::Ptrace));
        assert_eq!(ViaMemoria::desde_texto(""), Some(ViaMemoria::Ptrace));
        assert_eq!(ViaMemoria::desde_texto("mem"), Some(ViaMemoria::ProcMem));
        assert_eq!(
            ViaMemoria::desde_texto("PROC-MEM"),
            Some(ViaMemoria::ProcMem)
        );
        assert_eq!(ViaMemoria::desde_texto("xyz"), None);
    }
}
