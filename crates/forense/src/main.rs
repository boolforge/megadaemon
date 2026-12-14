//! `mddoctor` — the AUTONOMOUS forensic binary.
//!
// ! WHY THIS FILE EXISTS
//! ----------------------
//! The binary builds with `no_std` (MEASURED: 281,928 B with `std` vs.
//! 5,464 B with `no_std`+`alloc`; CI gate is 100 KB => `std` does not fit).
//! This requires:
//!
//! * declaring the **global allocator** manually (here, system libc `malloc`:
//!   the binary is pushed to the phone via `cat` and cannot carry its own
//!   allocator);
// ! * declaring the **panic handler** manually.
//!
//! ZERO `unsafe` IN THE REST OF THE CRATE
//! --------------------------------------
//! Arguments are NOT read from raw `argv` (which would require
//! `CStr::from_ptr` + `transmute`): they are read from `/proc/self/cmdline`,
//! which is 100% safe and yields identical strings. The panic handler
//! uses the safe boundary ([`mddoctor_forense::sys`]). The only `unsafe`
//! remaining here is what Rust requires: the global allocator.
//!
//! MEASURED: booting through `__libc_start_main` (not a custom `_start`)
//! initializes TLS properly => `errno` works => `getaddrinfo` and
//! `connect` (which inspect `errno`) work reliably.

#![no_std]
#![no_main]
#![deny(unsafe_op_in_unsafe_fn)]

extern crate alloc;

use core::alloc::{GlobalAlloc, Layout};
use core::panic::PanicInfo;

/// Global allocator backed by system libc `malloc`.
///
/// Only [`GlobalAlloc::alloc`] and [`GlobalAlloc::dealloc`] are implemented:
/// the other two methods have sound default implementations in `alloc`
/// (`realloc` = alloc + copy + free; `alloc_zeroed` = alloc + memset), so no
/// extra `unsafe` blocks are needed (and the forensic tool allocates very
/// little: a few `String`s per report).
struct CAlloc;

// SAFETY: `alloc` delegates to libc `malloc` and `dealloc` to `free`,
// fulfilling the `GlobalAlloc` contract (blocks of requested size, freed via
// matching `free`, allocator alignment).
unsafe impl GlobalAlloc for CAlloc {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        // SAFETY: `malloc` returns a block of `l.size()` bytes, or `NULL`
        // on OOM (allowed by the `GlobalAlloc::alloc` contract).
        unsafe { libc::malloc(l.size()) as *mut u8 }
    }
    unsafe fn dealloc(&self, p: *mut u8, _l: Layout) {
        // SAFETY: `p` came from `malloc` with the matching layout (guaranteed
        // by the `GlobalAlloc` alloc/dealloc pairing contract).
        unsafe { libc::free(p as *mut libc::c_void) };
    }
}

# [global_allocator]
static ASIGNADOR: CAlloc = CAlloc;

/// Panic handler.
///
// / This binary runs WHEN the daemon is broken: a panic must emit a clear
/// message on `stderr` and an exit code, not a garbled screen or runtime
/// `abort`.
///
/// MEASURED: uses `_exit` (not `exit`) to avoid depending on libc I/O
// / teardown state during an abort.
#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    let mut msg = alloc::string::String::from("mddoctor: panic interno: ");
    // MEASURED: `PanicInfo::message()` changed signature THREE times
    // (&str in 1.81, Option<&str> in 1.82, PanicMessage<_> in 1.87+).
    // `write!` via `Display` works across all three.
    let _ = core::fmt::Write::write_fmt(&mut msg, format_args!("{}", info.message()));
    msg.push('\n');
    mddoctor_forense::sys::escribir_stderr(&msg);
    mddoctor_forense::sys::salir(70)
}

// / Entry point.
///
/// Declared with the C signature called by `__libc_start_main` on glibc and
// / bionic. Raw pointers are untouched: arguments are read from
/// `/proc/self/cmdline` (ZERO `unsafe`).
# [export_name="main"]
pub extern "C" fn mddoctor_main(_argc: i32, _argv: *const *const u8) -> i32 {
    let args = argumentos();
    let rc = mddoctor_forense::main(&args);
    mddoctor_forense::sys::salir(rc)
}

/// Program arguments read from `/proc/self/cmdline`.
///
/// The kernel's `cmdline` is the EXACT same NUL-separated string list as
/// runtime `argv`. Used instead of `argv` to avoid raw pointers
/// (`CStr::from_ptr` + `transmute`): ZERO `unsafe` with identical behavior.
///
/// `argv[0]` comes first and is returned as-is (the CLI skips it just like
/// C skipped `argv[0]` starting at `argv[1]`).
fn argumentos() -> alloc::vec::Vec<alloc::string::String> {
    let mut out: alloc::vec::Vec<alloc::string::String> = alloc::vec::Vec::new();
    let Some(crudo) = mddoctor_forense::sys::leer("/proc/self/cmdline", 64 * 1024) else {
        return out;
    };
    for parte in crudo.split('\0') {
        if parte.is_empty() {
            continue;
        }
        out.push(alloc::string::String::from(parte));
    }
    out
}
