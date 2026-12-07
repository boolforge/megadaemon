//! `megadaemon-npu-vs4l` — the Exynos NPU driver, below NNAPI.
//!
// ! WHAT THIS IS
//! ------------
// ! The NPU of a Samsung Galaxy S21 Ultra (Exynos 2100) is driven by the
//! kernel module `exynos-npu`, which exposes the character device
//! `/dev/vertex10` with the `VS4L` ioctl family.  NNAPI is only the
// ! *userland* face of that driver: the same silicon is reachable one level
// ! lower, through the ioctls.
//!
// ! This crate is that lower level, in Rust:
//!
//! * `abi` — the ioctl encoding and the structures of the ABI, with the
// !   sizes and the command codes checked against the values ​​​​MEASURED on the
// !   live driver of this phone.
//! * `device` — a safe client of `/dev/vertex10`: open the node, load a
// !   graph, declare the formats, queue the buffers, run the stream.
//! * `memory` — the ION / dma-buf allocation the driver expects.
//! * `ncp` — a parser of the compiled graph (the NCP blob): it says which
// !   tensors the graph expects and produces, with their shapes.
//!
// ! WHY IT IS A SEPARATE CRATE
//! --------------------------
// ! The daemon crate has 200+ modules and takes 10 minutes and all the RAM
// ! of the machine to build.  A crate about a driver ABI has to build in
// ! seconds, on a laptop, and to have unit tests that do NOT need the phone.
// ! It is its own workspace for that reason (the same rule the forensic
//! crate follows).
//!
// ! REFERENCES (public, and the only ones used here)
//! ------------------------------------------------
// ! * Samsung's published kernel for the Exynos 2100:
//!   `drivers/vision/npu` and `drivers/vision/vision-core/include/vs4l.h`
//!   (repository `xfwdrev/android_kernel_samsung_ex2100`, branch
//!   `rebased-11`).
// ! * The NPU reverse engineering of the Exynos 990 by Maxime Peterlin
// !   (Longterm Security, mirrored by impalabs): the driver, the firmware
// !   and the mailbox.
//!
// ! The layouts and the numbers are reproduced from those sources; no third
// ! party code is copied.

pub mod abi;
pub mod device;
pub mod memory;
pub mod ncp;
pub mod sys;

# [cfg(test)]
mod tests;

pub use abi::{io, ioc, ior, iow, Command, CommandInfo, VS4L_COMMANDS, VS4L_IOCTL_TYPE, VS4L_TYPE};
pub use device::{NpuDevice, ProbeOutcome};
pub use memory::{DmaBuf, HeapKind};
pub use ncp::{MemoryType, NcpError, NcpGraph, NcpHeader, NcpTensor};
