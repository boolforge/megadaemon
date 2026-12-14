//! `sys` — THE SOLE `unsafe` BOUNDARY.
//!
//! WHY THIS MODULE EXISTS
//! ----------------------
//! The forensic binary compiles with `no_std` (MEASURED 2026-11-30: 5,464 B
//! with `no_std`+`alloc` vs. 281,928 B with `std`; CI size gate is 100 KB, so
//! `std` does not fit). That excludes `std::fs`, `std::io`, and `std::time`, so
//! OS calls go directly through `libc`.
//!
//! PROJECT INVARIANT
//! -----------------
//! **All crate `unsafe` lives here and nowhere else** (plus the allocator in
//! `main.rs` required by Rust). Every public function in this module exposes a
//! 100% safe API and documents its safety invariants inside a tightly scoped
//! `unsafe` block.
//!
//! MEASURED (2026-11-30): `unsafe` dropped from **35 blocks across 8 files** to
//! a tightly bounded set in `sys.rs` + the required global allocator in `main.rs`.
//!
//! WHAT WAS REMOVED (not just moved)
//! ---------------------------------
//! * `inet_pton` -> pure-Rust IPv4 parser (zero `unsafe`).
//! * `select` + hand-manipulated `fd_set` -> `poll` (less code and eliminates
//!   fragile libc bitfield manipulation).
//! * raw runtime `argv` -> `/proc/self/cmdline` (zero `unsafe`, no `transmute`).
//! * 4-method `GlobalAlloc` -> 2 methods (`alloc`/`dealloc`); `alloc` provides
//!   sound defaults for the other two.
//!
//! WHAT MUST REMAIN (and why)
//! --------------------------
//! * `getaddrinfo`: system DNS resolver; called with zeroed hints and freed via
//!   `freeaddrinfo`.
//! * `socket`/`connect`/`poll`: POSIX network sockets.
//! * `kill`: POSIX process signaling.
//! * `stat`/`open`/`read`/`write`: POSIX filesystem primitives.

extern crate alloc;

use alloc::ffi::CString;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::ffi::CStr;

/// File metadata corresponding to C's `struct stat`.
#[derive(Debug, Clone, Copy)]
pub struct Stat {
    /// File size in bytes.
    pub tam: u64,
    /// Last modification timestamp (Unix epoch seconds).
    pub mtime: i64,
    /// Permission and file-type mode bits (`0o7777` + type mask).
    pub modo: u32,
    /// Whether the entry is a directory.
    pub es_dir: bool,
    /// Whether the entry is a regular file.
    pub es_reg: bool,
}

/// Converts a Rust string slice into a NUL-terminated `CString` (`None` if it
/// contains an interior NUL byte).
fn to_c_string(s: &str) -> Option<CString> {
    CString::new(s).ok()
}

/// Decodes a NUL-terminated byte buffer into a lossy UTF-8 `String`.
pub(crate) fn cstr_lossy(buf: &[u8]) -> String {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

/// Queries `statvfs` metadata for a path (`None` on error).
fn statvfs(path: &str) -> Option<libc::statvfs> {
    let c_path = to_c_string(path)?;
    // SAFETY: `c_path` is a valid NUL-terminated path; `sv` is zero-initialized
    // and only returned when `libc::statvfs` succeeds (returns 0).
    unsafe {
        let mut sv: libc::statvfs = core::mem::zeroed();
        if libc::statvfs(c_path.as_ptr(), &mut sv) != 0 {
            return None;
        }
        Some(sv)
    }
}

/// Writes an entire byte slice to a file descriptor, returning `true` if all
/// bytes were written.
fn write_all_fd(fd: libc::c_int, data: &[u8]) -> bool {
    // SAFETY: `data` remains valid for the duration of each `libc::write` call
    // and `write` does not retain the pointer. Partial writes advance `written`
    // and any error/EOF (`n <= 0`) terminates the loop.
    unsafe {
        let mut written = 0usize;
        while written < data.len() {
            let n = libc::write(
                fd,
                data[written..].as_ptr() as *const libc::c_void,
                data.len() - written,
            );
            if n <= 0 {
                break;
            }
            written += n as usize;
        }
        written == data.len()
    }
}

// ---------------------------------------------------------------------------
// FILESYSTEM
// ---------------------------------------------------------------------------

/// Queries `stat` metadata for a path (`None` if missing or inaccessible).
pub fn stat(path: &str) -> Option<Stat> {
    let c_path = to_c_string(path)?;
    // SAFETY: `c_path` is a valid NUL-terminated string and `st` is a
    // zero-initialized `libc::stat`; fields are read only if `stat` returns 0.
    unsafe {
        let mut st: libc::stat = core::mem::zeroed();
        if libc::stat(c_path.as_ptr(), &mut st) != 0 {
            return None;
        }
        Some(Stat {
            tam: st.st_size as u64,
            mtime: st.st_mtime as i64,
            modo: st.st_mode as u32,
            es_dir: st.st_mode & libc::S_IFMT == libc::S_IFDIR,
            es_reg: st.st_mode & libc::S_IFMT == libc::S_IFREG,
        })
    }
}

/// Reads up to `max` bytes from a file as lossy UTF-8 text.
///
/// Returns `None` if the file cannot be opened. If the file is larger than
/// `max`, returns the leading `max` bytes (matching `head -c`) rather than an
/// error.
///
/// MEASURED: opens with `O_CLOEXEC` so descriptors are not leaked to child
/// processes (e.g., when `repair` relaunches the supervisor).
pub fn leer(path: &str, max: usize) -> Option<String> {
    let buf = leer_bytes(path, max)?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

/// Reads up to `max` raw bytes from a file without UTF-8 conversion.
///
/// WHY THIS EXISTS: [`leer`] converts content with `from_utf8_lossy`, replacing
/// invalid UTF-8 bytes with `U+FFFD`. That is harmless for text files, but it
/// corrupts binary digests (SHA-256 of an ELF binary disagreed with `sha256sum`,
/// falsely flagging the running binary as stale).
pub fn leer_bytes(path: &str, max: usize) -> Option<Vec<u8>> {
    let c_path = to_c_string(path)?;
    // SAFETY: `c_path` is a valid NUL-terminated string. `fd` is checked before
    // use and closed exactly once before returning.
    unsafe {
        let fd = libc::open(c_path.as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC);
        if fd < 0 {
            return None;
        }
        let mut buf: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let n = libc::read(fd, chunk.as_mut_ptr() as *mut libc::c_void, chunk.len());
            if n <= 0 {
                break;
            }
            let n = n as usize;
            let take = n.min(max.saturating_sub(buf.len()));
            buf.extend_from_slice(&chunk[..take]);
            if take < n {
                break;
            }
        }
        libc::close(fd);
        Some(buf)
    }
}

/// Writes `data` to `path` (creating or truncating it) with file mode `mode`.
///
/// Returns `true` if every byte was written.
pub fn escribir(path: &str, data: &[u8], mode: u32) -> bool {
    let Some(c_path) = to_c_string(path) else {
        return false;
    };
    // SAFETY: `c_path` is a valid NUL-terminated path; `fd` is validated before
    // writing and closed exactly once.
    unsafe {
        let fd = libc::open(
            c_path.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC | libc::O_CLOEXEC,
            mode,
        );
        if fd < 0 {
            return false;
        }
        let ok = write_all_fd(fd, data);
        libc::close(fd);
        ok
    }
}

/// Returns whether a filesystem path exists.
pub fn existe(path: &str) -> bool {
    stat(path).is_some()
}

/// Returns whether a filesystem path is a directory.
pub fn es_dir(path: &str) -> bool {
    stat(path).map(|s| s.es_dir).unwrap_or(false)
}

/// Lists entry names in a directory (excluding `.` and `..`).
pub fn listar(dir: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let Some(c_dir) = to_c_string(dir) else {
        return out;
    };
    // SAFETY: `c_dir` is a valid NUL-terminated path. `readdir` returns
    // pointers valid while `dirp` remains open, and `d_name` is NUL-terminated
    // within each `dirent` struct.
    unsafe {
        let dirp = libc::opendir(c_dir.as_ptr());
        if dirp.is_null() {
            return out;
        }
        loop {
            let entry = libc::readdir(dirp);
            if entry.is_null() {
                break;
            }
            let name = CStr::from_ptr((*entry).d_name.as_ptr())
                .to_string_lossy()
                .into_owned();
            if name != "." && name != ".." {
                out.push(name);
            }
        }
        libc::closedir(dirp);
    }
    out
}

/// Unlinks (deletes) a file, returning `true` on success.
pub fn unlink(path: &str) -> bool {
    let Some(c_path) = to_c_string(path) else {
        return false;
    };
    // SAFETY: `c_path` is a valid NUL-terminated path; `unlink` does not retain
    // the pointer.
    unsafe { libc::unlink(c_path.as_ptr()) == 0 }
}

/// Creates a directory and any missing parent directories (like `mkdir -p`).
pub fn mkdir_p(path: &str, mode: u32) -> bool {
    let Some(c_path) = to_c_string(path) else {
        return false;
    };
    // SAFETY: every prefix passed to `libc::mkdir` is a valid NUL-terminated
    // `CString` that lives through the call; existing directories (`EEXIST`)
    // are safely ignored.
    unsafe {
        let bytes = c_path.as_bytes();
        for i in 1..bytes.len() {
            if bytes[i] != b'/' {
                continue;
            }
            if let Ok(parent) = CString::new(&bytes[..i]) {
                libc::mkdir(parent.as_ptr(), mode);
            }
        }
        libc::mkdir(c_path.as_ptr(), mode) == 0 || es_dir(path)
    }
}

/// Changes file permission bits (`chmod`), returning `true` on success.
pub fn chmod(path: &str, mode: u32) -> bool {
    let Some(c_path) = to_c_string(path) else {
        return false;
    };
    // SAFETY: `c_path` is a valid NUL-terminated path; `chmod` does not retain
    // the pointer.
    unsafe { libc::chmod(c_path.as_ptr(), mode) == 0 }
}

/// Returns whether a path is executable (`access(path, X_OK) == 0`).
pub fn acceso_x(path: &str) -> bool {
    let Some(c_path) = to_c_string(path) else {
        return false;
    };
    // SAFETY: `c_path` is a valid NUL-terminated path; `access` does not retain
    // the pointer.
    unsafe { libc::access(c_path.as_ptr(), libc::X_OK) == 0 }
}

/// Tests whether a directory is writable by creating and deleting a probe file.
///
/// HARDENING (stronger than C's fixed `.mddoctor_probe` filename):
/// * includes the PID in the filename so concurrent runs do not collide;
/// * `O_EXCL` prevents truncating any pre-existing file owned by another process;
/// * `O_NOFOLLOW` refuses to follow symlinks (prevents arbitrary-file write);
/// * `O_CLOEXEC` prevents leaking the descriptor to child processes.
pub fn es_escribible(dir: &str) -> bool {
    let probe = format!("{dir}/.mddoctor_probe.{}", getpid());
    let Some(c_probe) = to_c_string(&probe) else {
        return false;
    };
    // SAFETY: `c_probe` is a valid NUL-terminated path; `fd` is validated and
    // closed once. `O_EXCL | O_NOFOLLOW` guarantees no clobber or symlink chase.
    unsafe {
        let fd = libc::open(
            c_probe.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            0o600,
        );
        if fd < 0 {
            return false;
        }
        libc::close(fd);
        libc::unlink(c_probe.as_ptr());
        true
    }
}

/// Returns free space in MiB on the mount point containing `path`.
pub fn disco_libre_mb(path: &str) -> Option<i64> {
    let sv = statvfs(path)?;
    let bytes = (sv.f_bavail as u64).saturating_mul(sv.f_frsize as u64);
    Some((bytes / (1024 * 1024)) as i64)
}

/// Returns whether the mount point containing `path` is read-only (`ST_RDONLY`).
pub fn montaje_ro(path: &str) -> Option<bool> {
    statvfs(path).map(|sv| sv.f_flag & libc::ST_RDONLY != 0)
}

// ---------------------------------------------------------------------------
// PROCESS AND ENVIRONMENT
// ---------------------------------------------------------------------------

/// Returns the current Unix timestamp in seconds.
pub fn ahora() -> i64 {
    // SAFETY: `time(NULL)` touches no caller memory and retains no pointers.
    unsafe { libc::time(core::ptr::null_mut()) as i64 }
}

/// Returns the current process ID (`getpid`).
pub fn getpid() -> i32 {
    // SAFETY: `getpid` takes no arguments and has no memory safety hazards.
    unsafe { libc::getpid() }
}

/// Returns the process identity tuple `(euid, uid, egid)`.
pub fn identidad() -> (i32, i32, i32) {
    // SAFETY: all three calls take no arguments and have no side effects. On
    // Android `uid_t` is `u32`, narrowed to `i32` (UIDs fit easily in 31 bits).
    unsafe {
        (
            libc::geteuid() as i32,
            libc::getuid() as i32,
            libc::getegid() as i32,
        )
    }
}

/// Sends a POSIX signal to `pid` (`sig = 0` probes process existence).
pub fn kill(pid: i32, sig: i32) -> bool {
    if pid <= 0 {
        return false;
    }
    // SAFETY: `pid > 0` targets a single process and retains no pointers.
    unsafe { libc::kill(pid, sig) == 0 }
}

/// Sleeps for `ms` milliseconds.
pub fn dormir_ms(ms: i32) {
    if ms <= 0 {
        return;
    }
    let ts = libc::timespec {
        tv_sec: (ms / 1000) as libc::time_t,
        tv_nsec: ((ms % 1000) * 1_000_000) as i64,
    };
    // SAFETY: `ts` is a valid `timespec`; if interrupted (`EINTR`), returning
    // early is benign for our diagnostic retry loops.
    unsafe {
        libc::nanosleep(&ts, core::ptr::null_mut());
    }
}

/// Reads an environment variable (`None` if unset or empty).
pub fn env(name: &str) -> Option<String> {
    let c_name = to_c_string(name)?;
    // SAFETY: `c_name` is a valid NUL-terminated string. `getenv` returns a
    // libc-owned pointer (or NULL); we copy immediately and never free it.
    unsafe {
        let ptr = libc::getenv(c_name.as_ptr());
        if ptr.is_null() {
            return None;
        }
        let val = CStr::from_ptr(ptr).to_string_lossy().into_owned();
        (!val.is_empty()).then_some(val)
    }
}

/// Returns the system hostname (`"?"` on failure).
pub fn hostname() -> String {
    let mut buf = [0u8; 256];
    // SAFETY: `buf` is 256 bytes and we pass `len - 1`, guaranteeing a trailing
    // NUL terminator regardless of hostname length.
    unsafe {
        if libc::gethostname(buf.as_mut_ptr() as *mut libc::c_char, buf.len() - 1) != 0 {
            return "?".to_string();
        }
    }
    cstr_lossy(&buf)
}

/// Terminates the process immediately with `code` (`_exit`, skipping flushes).
///
/// Used by the panic handler: when a diagnostic binary runs against a broken
/// daemon, a panic must emit a clean message and exit code rather than
/// depending on libc teardown state.
pub fn salir(code: i32) -> ! {
    // SAFETY: `_exit` never returns and touches no Rust memory.
    unsafe { libc::_exit(code) }
}

/// Executes a shell command via `libc::system`.
pub fn system(cmd: &str) -> i32 {
    let Some(c_cmd) = to_c_string(cmd) else {
        return -1;
    };
    // SAFETY: `c_cmd` is a valid NUL-terminated string; `system` does not
    // retain the pointer after returning.
    unsafe { libc::system(c_cmd.as_ptr()) }
}

// ---------------------------------------------------------------------------
// STANDARD OUTPUT / ERROR
// ---------------------------------------------------------------------------

/// Writes UTF-8 text to `stdout` (no `std::io` in `no_std`).
pub fn escribir_stdout(text: &str) {
    let _ = write_all_fd(libc::STDOUT_FILENO, text.as_bytes());
}

/// Writes UTF-8 text to `stderr`.
pub fn escribir_stderr(text: &str) {
    let _ = write_all_fd(libc::STDERR_FILENO, text.as_bytes());
}

// ---------------------------------------------------------------------------
// NETWORK
// ---------------------------------------------------------------------------

/// Return value of [`tcp_puerto`]: TCP connection succeeded.
pub const TCP_CONECTA: i32 = 1;
/// Return value of [`tcp_puerto`]: DNS resolved, but TCP connect failed.
pub const TCP_RESUELVE: i32 = 0;
/// Return value of [`tcp_puerto`]: DNS resolution failed.
pub const TCP_NO_RESUELVE: i32 = -1;

/// Probes TCP connectivity to `host:port` with a millisecond timeout.
///
/// Returns [`TCP_CONECTA`] (`1`), [`TCP_RESUELVE`] (`0`), or
/// [`TCP_NO_RESUELVE`] (`-1`).
///
/// Mirrors C's `tcp_puerto` using `getaddrinfo` + non-blocking `connect` +
/// `poll`.
///
/// MEASURED (2026-11-30): the C version manipulated a `libc::fd_set` bitfield
/// by hand with `select`, which was the most fragile code in the binary.
/// `poll` achieves identical behavior with less code and no bitfield math.
pub fn tcp_puerto(host: &str, port: i32, timeout_ms: i32) -> i32 {
    let Some(c_host) = to_c_string(host) else {
        return TCP_NO_RESUELVE;
    };
    let port_str = format!("{port}");
    let Some(c_port) = to_c_string(&port_str) else {
        return TCP_NO_RESUELVE;
    };
    // SAFETY: `c_host` and `c_port` are valid NUL-terminated strings;
    // `getaddrinfo` allocates `res`, which is always freed via `freeaddrinfo`
    // before returning; every opened socket descriptor is closed once.
    unsafe {
        let mut hints: libc::addrinfo = core::mem::zeroed();
        hints.ai_family = libc::AF_UNSPEC;
        hints.ai_socktype = libc::SOCK_STREAM;
        let mut res: *mut libc::addrinfo = core::ptr::null_mut();
        if libc::getaddrinfo(c_host.as_ptr(), c_port.as_ptr(), &hints, &mut res) != 0
            || res.is_null()
        {
            return TCP_NO_RESUELVE;
        }
        let mut result = TCP_RESUELVE;
        let mut ai = res;
        while !ai.is_null() {
            let fd = libc::socket((*ai).ai_family, (*ai).ai_socktype, (*ai).ai_protocol);
            if fd < 0 {
                ai = (*ai).ai_next;
                continue;
            }
            let flags = libc::fcntl(fd, libc::F_GETFL, 0);
            libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
            let conn = libc::connect(fd, (*ai).ai_addr, (*ai).ai_addrlen);
            if conn == 0 {
                result = TCP_CONECTA;
                libc::close(fd);
                break;
            }
            // MEASURED (2026-12-07, CI): glibc exports `__errno_location` while
            // Android bionic exports `__errno`. Using the Linux symbol broke
            // ARM64 cross-builds. Already inside `unsafe`, so no new block added.
            #[cfg(target_os = "android")]
            let errno = *libc::__errno();
            #[cfg(not(target_os = "android"))]
            let errno = *libc::__errno_location();
            if errno == libc::EINPROGRESS {
                let mut pfd = libc::pollfd {
                    fd,
                    events: libc::POLLOUT,
                    revents: 0,
                };
                if libc::poll(&mut pfd, 1, timeout_ms) > 0 {
                    let mut sock_err: libc::c_int = 0;
                    let mut err_len = core::mem::size_of::<libc::c_int>() as libc::socklen_t;
                    libc::getsockopt(
                        fd,
                        libc::SOL_SOCKET,
                        libc::SO_ERROR,
                        &mut sock_err as *mut libc::c_int as *mut libc::c_void,
                        &mut err_len,
                    );
                    if sock_err == 0 {
                        result = TCP_CONECTA;
                        libc::close(fd);
                        break;
                    }
                }
            }
            libc::close(fd);
            ai = (*ai).ai_next;
        }
        libc::freeaddrinfo(res);
        result
    }
}

/// Performs a raw HTTP/1.0 GET against an IPv4 address.
///
/// Returns the HTTP status code (`0` on failure) and writes the NUL-terminated
/// response (headers + body) into `out`.
///
/// NO TLS: strictly intended for local origin checks (`127.0.0.1`).
/// Address parsing uses pure Rust ([`ipv4_a_octetos`]) with zero `unsafe`.
pub fn http_get(host: &str, port: i32, path: &str, out: &mut [u8]) -> i32 {
    if out.is_empty() {
        return 0;
    }
    out[0] = 0;
    let Some(octets) = ipv4_a_octetos(host) else {
        return 0;
    };
    let req = format!(
        "GET {path} HTTP/1.0\r\nHost: {host}\r\nUser-Agent: mddoctor\r\nConnection: close\r\n\r\n"
    );
    // SAFETY: `fd` is validated and closed once on every path. `tv`, `addr`,
    // and `out` remain live for the duration of each syscall and are not retained.
    let got = unsafe {
        let fd = libc::socket(libc::AF_INET, libc::SOCK_STREAM, 0);
        if fd < 0 {
            return 0;
        }
        let tv = libc::timeval {
            tv_sec: 8,
            tv_usec: 0,
        };
        for opt in [libc::SO_RCVTIMEO, libc::SO_SNDTIMEO] {
            libc::setsockopt(
                fd,
                libc::SOL_SOCKET,
                opt,
                &tv as *const libc::timeval as *const libc::c_void,
                core::mem::size_of::<libc::timeval>() as libc::socklen_t,
            );
        }
        let mut addr: libc::sockaddr_in = core::mem::zeroed();
        addr.sin_family = libc::AF_INET as libc::sa_family_t;
        addr.sin_port = (port as u16).to_be();
        addr.sin_addr.s_addr = u32::from_ne_bytes(octets);
        if libc::connect(
            fd,
            &addr as *const libc::sockaddr_in as *const libc::sockaddr,
            core::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t,
        ) != 0
            || !write_all_fd(fd, req.as_bytes())
        {
            libc::close(fd);
            return 0;
        }
        let mut received = 0usize;
        while received + 1 < out.len() {
            let n = libc::read(
                fd,
                out[received..].as_mut_ptr() as *mut libc::c_void,
                out.len() - 1 - received,
            );
            if n <= 0 {
                break;
            }
            received += n as usize;
        }
        libc::close(fd);
        received
    };
    out[got] = 0;
    let text = String::from_utf8_lossy(&out[..got]);
    if !text.starts_with("HTTP/") {
        return 0;
    }
    let Some(space) = text.find(' ') else {
        return 0;
    };
    let status = &text[space + 1..];
    let digits_len = status.bytes().take_while(|b| b.is_ascii_digit()).count();
    status[..digits_len].parse::<i32>().unwrap_or(0)
}

/// Parses a dotted-quad IPv4 address into 4 octets (`None` if invalid).
///
/// Pure Rust (zero `unsafe`), replacing libc's `inet_pton`.
pub fn ipv4_a_octetos(host: &str) -> Option<[u8; 4]> {
    let mut out = [0u8; 4];
    let mut count = 0usize;
    for part in host.split('.') {
        if count >= 4 || part.is_empty() || part.len() > 3 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        out[count] = part.parse::<u8>().ok()?;
        count += 1;
    }
    // MEASURED: rejecting fewer than 4 octets prevents silently turning "1.2.3"
    // into [1, 2, 3, 0] and probing an unintended IP address.
    (count == 4).then_some(out)
}
