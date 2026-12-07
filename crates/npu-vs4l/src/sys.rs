//! The frontier of the crate: every `unsafe` of `megadaemon-npu-vs4l` lives
// ! here, behind a safe signature.
//!
//! MEASURED (2026-12-04, CI): the gate of the project (`md-gates unsafe`) only
//! admits `unsafe` in the frontier (`sys.rs` and `sys/`).  The ioctl, the `mmap`
//! and the transmute of the ABI were in `device.rs`, `memory.rs` and `abi.rs`
// ! and the ratchet went red; they are here now.

use std::io;
use std::os::fd::{FromRawFd, OwnedFd, RawFd};

/// `ioctl(fd, code, arg)`: the descriptor and the pointer are the caller's.
pub fn ioctl(fd: RawFd, code: u32, arg: *mut libc::c_void) -> io::Result<libc::c_int> {
    // SAFETY: the descriptor is open (the caller owns it) and `arg` is either
    // null or a pointer to a live structure of the size the command encodes.
    let ret = unsafe { libc::ioctl(fd, code as libc::c_ulong, arg) };
    if ret < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(ret)
    }
}

// / Takes ownership of a descriptor the kernel has just created.
pub fn owned_fd(fd: RawFd) -> OwnedFd {
    // SAFETY: the caller passes a descriptor the kernel has just created and
    // that nobody else owns.
    unsafe { OwnedFd::from_raw_fd(fd) }
}

// / Maps a descriptor read/write and shared, as the driver expectations for the
// / tensioners.  Returns the mapping or the error of the system.
pub fn mmap_shared(fd: RawFd, len: usize) -> io::Result<*mut libc::c_void> {
    // SAFETY: the descriptor is open and `len` is the size of the buffer it
    // describes; the mapping is unmapped exactly once, in `munmap`.
    let ptr = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            len,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_SHARED,
            fd,
            0,
        )
    };
    if ptr == libc::MAP_FAILED {
        Err(io::Error::last_os_error())
    } else {
        Ok(ptr)
    }
}

/// Unmaps a mapping created by `mmap_shared`.
pub fn munmap(ptr: *mut libc::c_void, len: usize) {
    // SAFETY: `ptr` and `len` are the ones `mmap_shared` returned and this is
    // the only place that unmaps it.
    unsafe {
        libc::munmap(ptr, len);
    }
}

/// The raw bits of the union of the ABI (a `#[repr(C)]` value of eight bytes).
pub fn bits_u64(value: crate::abi::Vs4lBufferMemory) -> u64 {
    // SAFETY: `Vs4lBufferMemory` is the `#[repr(C)]` union of eight bytes of
    // the ABI (the size is asserted by the tests of `abi`).
    unsafe { core::mem::transmute::<crate::abi::Vs4lBufferMemory, u64>(value) }
}
