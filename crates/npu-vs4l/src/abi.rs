//! The VS4L ABI of the Samsung Exynos NPU driver (`/dev/vertex10`).
//!
// ! The ioctl encoding is the Linux one, so it is reproducible in one line:
//!
//! ```text
//! code = (dir << 30) | (size << 16) | (type << 8) | nr
//! ```
//!
//! with `type = 'V' = 0x56`.  The `size` is NOT advisory: it is the size
// ! of the structure the driver copies from the user, so it must match the
// ! Rust structure byte for byte.
//!
//! MEASURED on the phone (see `docs/ANDROID_EXYNOS2100_FINDINGS.md` §1.2):
// ! the live driver of the Exynos 2100 answers the probe of a command
// ! WITHOUT an argument with the size it expects, and that size is exactly
// ! the one of the structure below.  The unit tests of this crate check the
// ! Rust layout against those measured numbers, so a change on either side
// ! breaks the build instead of breaking the phone.

use core::mem::size_of;

/// The ioctl type byte of the vision family: `'V'` (0x56).
pub const VS4L_TYPE: u32 = b'V' as u32;
// / Alias ​​​​kept for the callers that prefer the vendor spelling.
pub const VS4L_IOCTL_TYPE: u32 = VS4L_TYPE;

// / No direction (the command carries no data).
pub const IOC_NONE: u32 = 0;
/// User to kernel.
pub const IOC_WRITE: u32 = 1;
/// Kernel to user.
pub const IOC_READ: u32 = 2;
/// Both directions.
pub const IOC_READ_WRITE: u32 = 3;

// / The Linux ioctl encoding.
#[inline]
pub const fn ioc(dir: u32, ty: u32, nr: u32, size: u32) -> u32 {
    (dir << 30) | (size << 16) | (ty << 8) | nr
}

/// `_IOR('V', nr, size)`.
pub const fn ior(nr: u32, size: u32) -> u32 {
    ioc(IOC_READ, VS4L_TYPE, nr, size)
}

/// `_IOW('V', nr, size)`.
pub const fn iow(nr: u32, size: u32) -> u32 {
    ioc(IOC_WRITE, VS4L_TYPE, nr, size)
}

/// `_IO('V', nr)`.
pub const fn io(nr: u32) -> u32 {
    ioc(IOC_NONE, VS4L_TYPE, nr, 0)
}

// ---------------------------------------------------------------------------
// The structures
// ---------------------------------------------------------------------------

/// `struct vs4l_graph` — the payload of `VS4L_VERTEXIOC_S_GRAPH`.
///
// / On the Exynos 2100 the driver does NOT read the tensor description from
/// here: `addr` points to a `DrvUsrShare`, which carries the dma-buf
// / descriptor of the compiled graph.  The rest of the fields are the
// / information scheduling of the request.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Vs4lGraph {
    // / The identifier the driver assigns to the session.
    pub id: u32,
    // / The priority of the request.
    pub priority: u32,
    // / The period of the request, in milliseconds.
    pub time: u32,
    /// The flags of the graph (see `Vs4lGraphFlag`).
    pub flags: u32,
    // / The size of the data, in bytes.
    pub size: u32,
    /// The user pointer to the payload (`DrvUsrShare` on this SoC).
    pub addr: usize,
}

/// The flags of `Vs4lGraph::flags`.
pub mod graph_flag {
    // / The graph has a fixed shape.
    pub const FIXED: u32 = 1 << 0;
    // / The graph is shared among the subchains.
    pub const SHARED_AMONG_SUBCHAINS: u32 = 1 << 1;
    // / The sharing among subchains is preferred.
    pub const SHARING_AMONG_SUBCHAINS_PREFERRED: u32 = 1 << 2;
    // / The graph is shared among the tasks.
    pub const SHARED_AMONG_TASKS: u32 = 1 << 3;
    // / The sharing among tasks is preferred.
    pub const SHARING_AMONG_TASKS_PREFERRED: u32 = 1 << 4;
    // / The latency balancing is disabled.
    pub const DSBL_LATENCY_BALANCING: u32 = 1 << 5;
}

/// `struct vs4l_format` — the description of one tensor of the graph.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Vs4lFormat {
    // / The target of the format (the subchain).
    pub target: u32,
    /// The format code (a `VS4L_DF_*` four character code).
    pub format: u32,
    // / The plane of the tensor.
    pub plane: u32,
    // / The width, in pixels.
    pub width: u32,
    // / The height, in pixels.
    pub height: u32,
    // / The stride of a row, in bytes.
    pub stride: u32,
    // / The stride of a channel, in bytes.
    pub cstride: u32,
    // / The number of channels.
    pub channels: u32,
    /// The pixel format (a `VS4L_DF_*` four character code).
    pub pixel_format: u32,
}

/// The four character code of a pixel format: `VS4L_DF_IMAGE_U8`.
pub const fn fourcc(a: u8, b: u8, c: u8, d: u8) -> u32 {
    (a as u32) | ((b as u32) << 8) | ((c as u32) << 16) | ((d as u32) << 24)
}

/// `VS4L_DF_IMAGE_U8`: 8 bits per channel, unsigned.
pub const DF_IMAGE_U8: u32 = fourcc(b'U', b'0', b'0', b'8');
/// `VS4L_DF_IMAGE_U16`: 16 bits per channel, unsigned.
pub const DF_IMAGE_U16: u32 = fourcc(b'U', b'0', b'1', b'6');
/// `VS4L_DF_IMAGE_U32`: 32 bits per channel, unsigned.
pub const DF_IMAGE_U32: u32 = fourcc(b'U', b'0', b'3', b'2');
/// `VS4L_DF_IMAGE_S16`: 16 bits per channel, signed.
pub const DF_IMAGE_S16: u32 = fourcc(b'S', b'0', b'1', b'6');
/// `VS4L_DF_IMAGE_S32`: 32 bits per channel, signed.
pub const DF_IMAGE_S32: u32 = fourcc(b'S', b'0', b'3', b'2');
/// `VS4L_DF_IMAGE_NPU`: the native format of the NPU.
pub const DF_IMAGE_NPU: u32 = fourcc(b'N', b'P', b'U', b'0');

/// `struct vs4l_format_list` — the payload of `VS4L_VERTEXIOC_S_FORMAT`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct Vs4lFormatList {
    /// `VS4L_DIRECTION_IN` or `VS4L_DIRECTION_OT`.
    pub direction: u32,
    /// The number of entries of `formats`.
    pub count: u32,
    // / The pointer to the array of formats.
    pub formats: *const Vs4lFormat,
}

// / The direction of a format list: the inputs of the graph.
pub const DIRECTION_IN: u32 = 1;
// / The direction of a format list: the outputs of the graph.
pub const DIRECTION_OUT: u32 = 2;

/// `struct vs4l_param` — one runtime parameter of the NPU.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Vs4lParam {
    /// The parameter id (see `param_id`).
    pub target: u32,
    // / The user pointer to the value.
    pub addr: usize,
    // / The offset of the value inside the buffer.
    pub offset: u32,
    // / The size of the value, in bytes.
    pub size: u32,
}

/// `struct vs4l_param_list` — the payload of `VS4L_VERTEXIOC_S_PARAM`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct Vs4lParamList {
    /// The number of entries of `params`.
    pub count: u32,
    // / The pointer to the array of parameters.
    pub params: *const Vs4lParam,
}

/// The ids of the runtime parameters of the NPU (`npu-vs4l.h`).
pub mod param_id {
    // /The UTC of the firmware load.
    pub const FW_UTC_LOAD: u32 = 0x780000;
    // /The UTC of the firmware execution.
    pub const FW_UTC_EXECUTE: u32 = 0x780001;
    // / The QoS of the NPU cores.
    pub const QOS_NPU: u32 = 0x880000;
    // / The QoS of the memory interface.
    pub const QOS_MIF: u32 = 0x880001;
    // / The QoS of the interrupts.
    pub const QOS_INT: u32 = 0x880002;
    // / The QoS of the DMA.
    pub const QOS_DNC: u32 = 0x880003;
    // /The QoS of the cluster 0.
    pub const QOS_CL0: u32 = 0x890000;
    // / The QoS of the cluster 1.
    pub const QOS_CL1: u32 = 0x890001;
    // / The QoS of the cluster 2.
    pub const QOS_CL2: u32 = 0x890002;
    // / The CPU affinity of the NPU worker.
    pub const CPU_AFF: u32 = 0x890003;
    // / The performance mode of the NPU.
    pub const PERF_MODE: u32 = 0x900000;
    // / The priority of the request.
    pub const PRIORITY: u32 = 0x900001;
    // / The throughput of the firmware.
    pub const TPF: u32 = 0x900002;
}

/// `struct vs4l_ctrl` — the payload of `VS4L_VERTEXIOC_S_CTRL`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Vs4lCtrl {
    // / The control id.
    pub ctrl: u32,
    // / The value of the control.
    pub value: u32,
}

/// `struct vs4l_sched_param` — the payload of
/// `VS4L_VERTEXIOC_SCHED_PARAM`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Vs4lSchedParam {
    // / The priority of the worker.
    pub priority: u32,
    /// The NPU core the worker is pinned to (`NPU_BOUND_UNBOUND` = any).
    pub bound_id: u32,
}

/// The value of `bound_id` that leaves the worker unpinned.
pub const NPU_BOUND_UNBOUND: u32 = 0xFFFF;

/// `struct vs4l_roi` — the region of interest of a buffer.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Vs4lRoi {
    // / The left coordinate.
    pub x: u32,
    // / The top coordinate.
    pub y: u32,
    // / The width.
    pub w: u32,
    // / The height.
    pub h: u32,
}

/// `struct vs4l_buffer` — one buffer of a container.
///
// / The memory is a union: either a user pointer (the driver pins it) or a
// / dma-buf descriptor (the driver maps it with the IOMMU).  The NPU of
// / this phone is driven with dma-bufs.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct Vs4lBuffer {
    // / The region of interest.
    pub roi: Vs4lRoi,
    // / The memory of the buffer: a user pointer or a file descriptor.
    pub memory: Vs4lBufferMemory,
    /// Reserved.
    pub reserved: usize,
}

/// The union `{ unsigned long userptr; __s32 fd; }`.
#[repr(C)]
#[derive(Clone, Copy)]
pub union Vs4lBufferMemory {
    /// A user space pointer.
    pub userptr: usize,
    // / The file descriptor of a dma-buf.
    pub fd: i32,
}

impl core::fmt::Debug for Vs4lBufferMemory {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        // The union has two members; the one that is meaningful depends on
        // the memory model of the container, so the raw bits are printed.
        write!(formatter, "{:016x}", crate::sys::bits_u64(*self))
    }
}

/// `struct vs4l_container` — a group of buffers with one memory model.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct Vs4lContainer {
    /// The type of the container (`vs4l_buffer_type`).
    pub container_type: u32,
    // /The target (the subchain).
    pub target: u32,
    /// The memory model (`vs4l_memory`).
    pub memory: u32,
    /// Reserved.
    pub reserved: [u32; 4],
    // /The number of buffers.
    pub count: u32,
    // / The pointer to the array of buffers.
    pub buffers: *const Vs4lBuffer,
}

// / The memory model: the buffers are user space pointers.
pub const MEMORY_USERPTR: u32 = 1;
// / The memory model: the buffers are virtual addresses of the driver.
pub const MEMORY_VIRTPTR: u32 = 2;
// / The memory model: the buffers are dma-buf file descriptors.
pub const MEMORY_DMABUF: u32 = 3;

/// The flags of a container list (`vs4l_cl_flag`).
pub mod cl_flag {
    // / The container carries a timestamp.
    pub const TIMESTAMP: u32 = 1 << 0;
    // / The container is a preparation request.
    pub const PREPARE: u32 = 8;
    // / The container is invalid.
    pub const INVALID: u32 = 1 << 2;
    // / The container is done.
    pub const DONE: u32 = 1 << 3;
}

/// `struct vs4l_container_list` — the payload of `VS4L_VERTEXIOC_QBUF`,
/// `DQBUF`, `PREPARE` and `UNPREPARE`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct Vs4lContainerList {
    // / The direction of the containers.
    pub direction: u32,
    // /The identifier of the request.
    pub id: u32,
    // /The index of the request.
    pub index: u32,
    /// The flags (see `cl_flag`).
    pub flags: u32,
    // /The timestamps of the request.
    pub timestamp: [libc::timeval; 6],
    // / The number of containers.
    pub count: u32,
    // / The pointer to the array of containers.
    pub containers: *const Vs4lContainer,
}

/// `struct vs4l_profiler` — the payload of
/// `VS4L_VERTEXIOC_PROFILE_ON` and `VS4L_VERTEXIOC_PROFILE_OFF`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct Vs4lProfiler {
    // / The verbosity of the profiler.
    pub level: u8,
    // / The pointer to the root of the profiler tree.
    pub node: *mut core::ffi::c_void,
}

/// `struct drv_usr_share` — the payload that `Vs4lGraph::addr` points to
// / on the Exynos 2100.
///
/// The driver copies it from the user space, fills `id` with the unique id
// / of the session, copies it back and then maps the dma-buf described by
/// `ncp_fd` / `ncp_size`.  That dma-buf holds the COMPILED GRAPH (the NCP
// /blob), not the tensors.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DrvUsrShare {
    // /The identifier of the session; the driver writes it back.
    pub id: u32,
    // / The file descriptor of the dma-buf with the compiled graph.
    pub ncp_fd: i32,
    // / The size of the compiled graph, in bytes.
    pub ncp_size: u32,
    // / The user space mapping of the compiled graph.
    pub ncp_mmap: usize,
}

/// The user API version of the driver of this phone (`drv_usr_if.h`).
pub const USER_API_VERSION: u32 = 4;

// ---------------------------------------------------------------------------
// The commands
// ---------------------------------------------------------------------------

/// `VS4L_VERTEXIOC_S_GRAPH`: load the compiled graph.
pub const S_GRAPH: u32 = iow(0, size_of::<Vs4lGraph>() as u32);
/// `VS4L_VERTEXIOC_S_FORMAT`: declare the tensors of the graph.
pub const S_FORMAT: u32 = iow(1, size_of::<Vs4lFormatList>() as u32);
/// `VS4L_VERTEXIOC_S_PARAM`: set the runtime parameters of the NPU.
pub const S_PARAM: u32 = iow(2, size_of::<Vs4lParamList>() as u32);
/// `VS4L_VERTEXIOC_S_CTRL`: set a control of the NPU.
pub const S_CTRL: u32 = iow(3, size_of::<Vs4lCtrl>() as u32);
/// `VS4L_VERTEXIOC_STREAM_ON`: start the stream of the graph.
pub const STREAM_ON: u32 = io(4);
/// `VS4L_VERTEXIOC_STREAM_OFF`: stop the stream of the graph.
pub const STREAM_OFF: u32 = io(5);
/// `VS4L_VERTEXIOC_QBUF`: queue the buffers of a request.
pub const QBUF: u32 = iow(6, size_of::<Vs4lContainerList>() as u32);
/// `VS4L_VERTEXIOC_DQBUF`: dequeue the completed buffers.
pub const DQBUF: u32 = iow(7, size_of::<Vs4lContainerList>() as u32);
/// `VS4L_VERTEXIOC_PREPARE`: prepare the buffers of a request.
pub const PREPARE: u32 = iow(8, size_of::<Vs4lContainerList>() as u32);
/// `VS4L_VERTEXIOC_UNPREPARE`: release the buffers of a request.
pub const UNPREPARE: u32 = iow(9, size_of::<Vs4lContainerList>() as u32);
/// `VS4L_VERTEXIOC_SCHED_PARAM`: pin the NPU worker.
pub const SCHED_PARAM: u32 = iow(10, size_of::<Vs4lSchedParam>() as u32);
/// `VS4L_VERTEXIOC_PROFILE_ON`: start the profiler of the NPU.
pub const PROFILE_ON: u32 = iow(11, size_of::<Vs4lProfiler>() as u32);
/// `VS4L_VERTEXIOC_PROFILE_OFF`: stop the profiler of the NPU.
pub const PROFILE_OFF: u32 = iow(12, size_of::<Vs4lProfiler>() as u32);

// /One command of the vertex device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandInfo {
    // / The name of the command, as the driver spells it.
    pub name: &'static str,
    // / The ioctl code.
    pub code: u32,
    // / The size of the payload the driver copies, in bytes.
    pub size: u32,
    /// `true` when the command carries a payload.
    pub has_payload: bool,
}

// / The commands of the vertex device, in the order of their number.
pub const VS4L_COMMANDS: [CommandInfo; 13] = [
    CommandInfo {
        name: "S_GRAPH",
        code: S_GRAPH,
        size: size_of::<Vs4lGraph>() as u32,
        has_payload: true,
    },
    CommandInfo {
        name: "S_FORMAT",
        code: S_FORMAT,
        size: size_of::<Vs4lFormatList>() as u32,
        has_payload: true,
    },
    CommandInfo {
        name: "S_PARAM",
        code: S_PARAM,
        size: size_of::<Vs4lParamList>() as u32,
        has_payload: true,
    },
    CommandInfo {
        name: "S_CTRL",
        code: S_CTRL,
        size: size_of::<Vs4lCtrl>() as u32,
        has_payload: true,
    },
    CommandInfo {
        name: "STREAM_ON",
        code: STREAM_ON,
        size: 0,
        has_payload: false,
    },
    CommandInfo {
        name: "STREAM_OFF",
        code: STREAM_OFF,
        size: 0,
        has_payload: false,
    },
    CommandInfo {
        name: "QBUF",
        code: QBUF,
        size: size_of::<Vs4lContainerList>() as u32,
        has_payload: true,
    },
    CommandInfo {
        name: "DQBUF",
        code: DQBUF,
        size: size_of::<Vs4lContainerList>() as u32,
        has_payload: true,
    },
    CommandInfo {
        name: "PREPARE",
        code: PREPARE,
        size: size_of::<Vs4lContainerList>() as u32,
        has_payload: true,
    },
    CommandInfo {
        name: "UNPREPARE",
        code: UNPREPARE,
        size: size_of::<Vs4lContainerList>() as u32,
        has_payload: true,
    },
    CommandInfo {
        name: "SCHED_PARAM",
        code: SCHED_PARAM,
        size: size_of::<Vs4lSchedParam>() as u32,
        has_payload: true,
    },
    CommandInfo {
        name: "PROFILE_ON",
        code: PROFILE_ON,
        size: size_of::<Vs4lProfiler>() as u32,
        has_payload: true,
    },
    CommandInfo {
        name: "PROFILE_OFF",
        code: PROFILE_OFF,
        size: size_of::<Vs4lProfiler>() as u32,
        has_payload: true,
    },
];

// /One command of the vertex device.
pub type Command = CommandInfo;

# [cfg(test)]
mod layout {
    use super::*;

    // / The sizes of the structures, per pointer width.
    ///
    // / The right column is the size MEASURED on the live driver of this
    // / phone (the driver answers the probe of a command with the size it
    // /expects).  The left column is what this crate computes.
    # [test]
    fn the_sizes_are_the_ones_the_driver_expects() {
        #[cfg(target_pointer_width = "64")]
        let measured: [(u32, u32); 9] = [
            (S_GRAPH, 32),
            (S_FORMAT, 16),
            (S_PARAM, 16),
            (S_CTRL, 8),
            (QBUF, 128),
            (DQBUF, 128),
            (PREPARE, 128),
            (UNPREPARE, 128),
            (SCHED_PARAM, 8),
        ];
        #[cfg(target_pointer_width = "32")]
        let measured: [(u32, u32); 9] = [
            (S_GRAPH, 24),
            (S_FORMAT, 12),
            (S_PARAM, 8),
            (S_CTRL, 8),
            (QBUF, 72),
            (DQBUF, 72),
            (PREPARE, 72),
            (UNPREPARE, 72),
            (SCHED_PARAM, 8),
        ];
        for (code, size) in measured {
            assert_eq!(
                code >> 16 & 0x3FFF,
                size,
                "the encoded size does not match the measured size"
            );
        }
    }
}
