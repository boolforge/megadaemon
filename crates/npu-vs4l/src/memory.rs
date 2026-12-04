//! The memory the NPU driver expects: ION / dma-buf.
//!
//! The driver of this phone maps the buffers of the NPU with the IOMMU:
//! `dma_buf_get` + `dma_buf_attach` + `dma_buf_map_attachment` +
//! `ion_iovmm_map`.  In other words, the user space hands over a FILE
//! DESCRIPTOR of a dma-buf, not a pointer.
//!
//! Two ways to get one, both in this module:
//!
//! * the modern dma-buf heap (`/dev/dma_heap/system`), which is what
//!   Android has used since the 11;
//! * the legacy Exynos ION (`/dev/ion`), which is what the driver of the
//!   NPU uses internally (`ion_alloc_dmabuf("ion_system_heap", ...)`).
//!
//! The heap id of the legacy path is NOT VERIFIED on this phone: it is a
//! parameter of the call, not a constant of the crate.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::ptr;

/// `DMA_HEAP_IOCTL_ALLOC` = `_IOWR('H', 0x0, struct dma_heap_allocation)`.
pub const DMA_HEAP_IOCTL_ALLOC: u32 = (3 << 30) | (16 << 16) | ((b'H' as u32) << 8) | 0;

/// `ION_IOC_ALLOC` = `_IOWR('I', 0x0, struct ion_allocation)`.
pub const ION_IOC_ALLOC: u32 = (3 << 30) | (24 << 16) | ((b'I' as u32) << 8) | 0;

/// `struct dma_heap_allocation`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct DmaHeapAllocation {
    len: u64,
    fd_flags: u32,
    fd_heap_flags: u32,
}

/// `struct ion_allocation`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct IonAllocation {
    len: usize,
    heap_mask: u32,
    flags: u32,
    fd: i32,
}

/// The heap a buffer is taken from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeapKind {
    /// The modern dma-buf heap: `/dev/dma_heap/<name>`.
    DmaBufHeap(String),
    /// The legacy Exynos ION: `/dev/ion` with the given heap id.
    LegacyIon(u32),
}

/// A dma-buf owned by this process, with its user space mapping.
#[derive(Debug)]
pub struct DmaBuf {
    file: File,
    ptr: *mut u8,
    len: usize,
}

impl DmaBuf {
    /// Allocates a buffer of `len` bytes in the given heap.
    pub fn alloc(heap: &HeapKind, len: usize) -> io::Result<Self> {
        match heap {
            HeapKind::DmaBufHeap(name) => Self::alloc_dma_heap(name, len),
            HeapKind::LegacyIon(heap_id) => Self::alloc_legacy_ion(*heap_id, len),
        }
    }

    /// Allocates a buffer in `/dev/dma_heap/<name>`.
    pub fn alloc_dma_heap(heap: &str, len: usize) -> io::Result<Self> {
        let path = format!("/dev/dma_heap/{heap}");
        let file = OpenOptions::new().read(true).write(true).open(&path)?;
        let mut request = DmaHeapAllocation {
            len: len as u64,
            fd_flags: 0,
            fd_heap_flags: 0,
        };
        // SAFETY: the ioctl writes the descriptor of the new buffer in the
        // structure, which is a plain u32 field.
        let ret = unsafe {
            libc::ioctl(
                file.as_raw_fd(),
                DMA_HEAP_IOCTL_ALLOC as libc::c_ulong,
                &mut request as *mut DmaHeapAllocation as *mut libc::c_void,
            )
        };
        if ret < 0 {
            return Err(io::Error::last_os_error());
        }
        // The kernel dup()ed the descriptor into the structure.
        let fd = request.fd_flags as i32;
        // SAFETY: the descriptor was just created by the kernel.
        let owned = unsafe { OwnedFd::from_raw_fd(fd) };
        Self::from_fd(owned, len)
    }

    /// Allocates a buffer in the legacy Exynos ION (`/dev/ion`).
    pub fn alloc_legacy_ion(heap_id: u32, len: usize) -> io::Result<Self> {
        let file = OpenOptions::new().read(true).write(true).open("/dev/ion")?;
        let mut request = IonAllocation {
            len,
            heap_mask: heap_id,
            flags: 0,
            fd: -1,
        };
        // SAFETY: the ioctl fills the `fd` field with a new descriptor.
        let ret = unsafe {
            libc::ioctl(
                file.as_raw_fd(),
                ION_IOC_ALLOC as libc::c_ulong,
                &mut request as *mut IonAllocation as *mut libc::c_void,
            )
        };
        if ret < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the descriptor was just created by the kernel.
        let owned = unsafe { OwnedFd::from_raw_fd(request.fd) };
        Self::from_fd(owned, len)
    }

    fn from_fd(fd: OwnedFd, len: usize) -> io::Result<Self> {
        // SAFETY: the descriptor is owned by `fd` and stays alive in the
        // struct; the mapping is read/write and shared, like the driver
        // expects for the tensors.
        let ptr = unsafe {
            libc::mmap(
                ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd.as_raw_fd(),
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let file = File::from(fd);
        Ok(Self {
            file,
            ptr: ptr as *mut u8,
            len,
        })
    }

    /// The descriptor of the buffer: this is what goes into the container.
    pub fn fd(&self) -> std::os::fd::RawFd {
        self.file.as_raw_fd()
    }

    /// The user space mapping of the buffer.
    pub fn as_ptr(&self) -> *mut u8 {
        self.ptr
    }

    /// The size of the buffer, in bytes.
    pub fn len(&self) -> usize {
        self.len
    }

    /// `true` when the buffer is empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl Drop for DmaBuf {
    fn drop(&mut self) {
        if !self.ptr.is_null() && self.len > 0 {
            // SAFETY: the mapping was created by `mmap` with this length and
            // it is unmapped exactly once, here.
            unsafe {
                libc::munmap(self.ptr as *mut libc::c_void, self.len);
            }
        }
    }
}
