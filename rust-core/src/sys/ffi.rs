//! The part of the boundary that **loads system libraries**.
//!
//! MEASURED (2026-11-30, root unification): the `npu_bridge.rs` module
//! called `dlopen` + `dlsym` **by hand** and converted the returned pointer into
//! a function pointer with `std::mem::transmute` (4 `unsafe` blocks and 1
//! `transmute` outside the boundary). That can be done properly: the
//! [`libloading`] (0.8.9) crate already encapsulates `dlopen`/`dlsym`/`dlclose` **and its
//! internal `transmute`**, so here we have ZERO `transmute`s and the
//! invariant is written right next to it.
//!
//! WHY THIS FILE AND NOT `sys.rs`
//! -------------------------------------
//! MEASURED: the branch that proposed it also brought `flock`, `mmap`, `localtime`,
//! `getuid`, `clock_ticks`, and `ioctl` DUPLICATED (under different names) from
//! what the boundary already had (`bloquear_exclusivo`, `hora_local`,
//! `uid_actual`, `ticks_por_segundo`, `ioctl`). Here only what the
//! boundary did **not** have remains: dynamic library loading and CPU
//! affinity. A single implementation of each primitive.
//!
//! RULES
//! ------
//! * Every `unsafe` block has its `SAFETY:` invariant right next to it.
//! * No infinite waits.
//! * Typed errors (`std::io::Error`), never `abort()` or `unwrap()`.

#![deny(unsafe_op_in_unsafe_fn)]

use std::ffi::c_void;
use std::io;

/// System library loaded at runtime.
///
/// Wraps [`libloading::os::unix::Library`], which already handles
/// `dlopen`/`dlsym`/`dlclose` and their invariants. Previously this crate called
/// `dlopen` + `dlsym` by hand and converted the returned pointer into a
/// function pointer with `std::mem::transmute`: there is no longer any `transmute` in
/// this module.
pub struct DynLib {
    /// `None` only after the handle was leaked (see `into_persistida` and the
    /// `Drop` below).
    inner: Option<libloading::os::unix::Library>,
    path: String,
}

impl DynLib {
    /// Loads a library with `RTLD_NOW | RTLD_LOCAL`.
    ///
    /// `RTLD_NOW` is what the previous code used: it forces resolving
    /// **all** symbols on open, so a library with the wrong version
    /// fails on open rather than mid-execution.
    pub fn open(path: &str) -> io::Result<Self> {
        if path.as_bytes().contains(&0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "la ruta de la libreria contiene un NUL",
            ));
        }
        // SAFETY: `path` contains no NUL (checked above) and
        // F-01 (2026-12-08): On Android Bionic, calling dlclose() on any library
        // that transitively links libhwbinder.so (NNAPI/NPU/OpenCL/HAL) unmaps
        // libhwbinder.so while HwBinder:<pid>_ threads are still blocked in
        // ioctl(BINDER_WRITE_READ), causing deterministic SIGSEGV (SEGV_MAPERR).
        // RTLD_NODELETE keeps the mapping pinned for the lifetime of the process.
        let inner = unsafe {
            libloading::os::unix::Library::open(
                Some(path),
                libc::RTLD_NOW | libc::RTLD_LOCAL | libc::RTLD_NODELETE,
            )
        }
        .map_err(|e| io::Error::new(io::ErrorKind::NotFound, e.to_string()))?;
        Ok(Self {
            inner: Some(inner),
            path: path.to_string(),
        })
    }

    /// Resolves a symbol from the library.
    ///
    /// Returns `None` if the library does not expose it (same contract as the
    /// optional `dlsym` used previously).
    ///
    /// **Invariant**: `T` must be the *exact* type of the symbol (an
    /// `extern "C" fn(...)` signature matching the library's). The
    /// size is checked by `libloading` itself
    /// (`ensure_compatible_types`), which returns `SizeMismatch` if `T` does not
    /// have the same size as a pointer.
    pub fn get<T: Copy>(&self, name: &str) -> Option<T> {
        let simbolo = simbolo_nul(name);
        // SAFETY: `simbolo` is a valid NUL-terminated `[u8]` and `T` has
        // the same size as a pointer (checked by `libloading`).
        let sym = unsafe { self.inner.as_ref()?.get::<T>(simbolo.as_slice()) }.ok()?;
        Some(*sym)
    }

    /// Path with which the library was opened.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Consumes the library and leaves it **loaded forever** (`dlclose` is never
    /// called).
    ///
    /// MEASURED (2026-11-30): this is the semantics of the modules that had
    /// called `dlopen` by hand (e.g. `sys/nnapi.rs`): the NPU driver
    /// library remains mapped because the objects it hands out (models,
    /// compilations) may still be alive **after** the backend
    /// drops its wrapper; a `dlclose` at that point would leave dangling
    /// pointers.
    pub fn into_persistida(mut self) -> String {
        // `into_raw` of the `Library` of `libloading`: returns the handle and does
        // NOT call `dlclose` on drop (controlled and documented leak).
        if let Some(inner) = self.inner.take() {
            let _handle = inner.into_raw();
        }
        self.path.clone()
    }

    /// Does the library expose this symbol?
    ///
    /// Used for probes that only want to know if the symbol exists
    /// (they don't call it), without having to invent a function signature.
    pub fn has_symbol(&self, name: &str) -> bool {
        self.simbolo_opaco(name).is_some()
    }

    /// Resolves a symbol and returns its **opaque address** (unconverted).
    ///
    /// MEASURED (2026-11-30): NNAPI backend does not call symbol with a
    /// generic signature, but with the **exact signature** of the Android driver.
    /// That is why the opaque pointer is returned here and the conversion is done by
    /// module that has the signature table (with a sealed trait, so that
    /// the compiler checks the size in the conversion).
    ///
    /// `None` if the library does not expose the symbol.
    pub fn get_opaco(&self, name: &str) -> Option<*mut c_void> {
        self.simbolo_opaco(name)
    }

    /// The address of the symbol, WITHOUT knowing its signature.
    ///
    /// It is the ONE place that resolves a symbol: `has_symbol` only asks
    /// whether it exists and `get_opaco` returns its address.
    fn simbolo_opaco(&self, name: &str) -> Option<*mut c_void> {
        let simbolo = simbolo_nul(name);
        // SAFETY: the returned pointer is not dereferenced here; it is
        // converted by the module that knows the signature.
        // libloading 0.9: `AsSymbolName` is implemented for `&[u8]` (a
        // `&Vec<u8>` does not implement it any more).
        let sym = unsafe { self.inner.as_ref()?.get::<*mut c_void>(simbolo.as_slice()) }.ok()?;
        Some(*sym)
    }
}

/// The library is NEVER unloaded (`dlclose` is never called).
///
/// MEASURED (2026-12-11, the phone): on Android/Bionic, unloading a library
/// that transitively links `libhwbinder.so` (NNAPI, the Exynos NPU HAL, the
/// Mali OpenCL/Vulkan drivers) unmaps `libhwbinder.so` while its resident
/// `HwBinder:<pid>_` threads are still blocked in
/// `ioctl(BINDER_WRITE_READ)`.  When one of those threads wakes up it
/// returns into unmapped memory and the process dies with
/// `SIGSEGV (SEGV_MAPERR)`, `pc == lr == fault_addr` in `<unknown>`.  That is
/// the crash that made the phone unusable (`megadaemon-core cockpit 9090`
/// died every ~25 s).
///
/// The rule of this border: a system library that is opened here stays mapped
/// for the whole life of the process.  `RTLD_NODELETE` (see [`DynLib::open`])
/// pins the mapping, and this `Drop` leaks the handle so `dlclose` is never
/// even called.
impl Drop for DynLib {
    fn drop(&mut self) {
        if let Some(inner) = self.inner.take() {
            // `into_raw` returns the handle WITHOUT closing it: the library
            // stays mapped (that is the whole point of this `Drop`).
            let _handle = inner.into_raw();
        }
    }
}

/// The name of a symbol as `libloading` wants it: the bytes of the name and a
/// NUL at the end.
///
/// MEASURED (2026-12-08): `libloading` 0.9 reads the buffer as it is when it
/// ends in a NUL (`util.rs:16`) and rejects an interior NUL, so the NUL is
/// appended here ONCE for the three resolvers of the library.
fn simbolo_nul(name: &str) -> Vec<u8> {
    let mut simbolo = name.as_bytes().to_vec();
    simbolo.push(0);
    simbolo
}

/// Sets the affinity mask of a process to the indicated cores.
///
/// Returns `true` if the kernel applied it. Indices are bounded by
/// `CPU_SETSIZE`: `CPU_SET` with a larger index would overflow the set.
pub fn set_affinity_cores(pid: i32, cores: &[u32]) -> bool {
    // SAFETY: `set` is a zero-initialized `cpu_set_t` (C POD struct);
    // `CPU_SET` only writes within its bounds (indices checked above), and
    // `sched_setaffinity` reads `size_of::<cpu_set_t>()` bytes from the same buffer.
    unsafe {
        let mut set: libc::cpu_set_t = std::mem::zeroed();
        for core in cores {
            if *core < libc::CPU_SETSIZE as u32 {
                libc::CPU_SET(*core as usize, &mut set);
            }
        }
        libc::sched_setaffinity(pid, std::mem::size_of::<libc::cpu_set_t>(), &set) == 0
    }
}
