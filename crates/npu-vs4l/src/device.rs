//! A safe client of the NPU node (`/dev/vertex10`).
//!
//! The node is a character device with the `exynos-npu` driver.  On the
//! phone of this project it is mode 0644 and owned by `system:system`, so
//! an unprivileged app can open it (that is a security finding of its own,
//! documented in `docs/ANDROID_EXYNOS2100_FINDINGS.md` §1.4).
//!
//! The client here is deliberately thin: it encodes the ABI of `abi` and
//! nothing else.  Every call returns the raw result of the driver, so a
//! caller can tell an emergency recovery from a bad parameter.

use std::fs::OpenOptions;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::ptr;

use crate::abi::{
    self, CommandInfo, DrvUsrShare, Vs4lContainerList, Vs4lCtrl, Vs4lFormatList, Vs4lGraph,
    Vs4lParamList, Vs4lProfiler, Vs4lSchedParam,
};

/// The default node of the NPU of the Exynos 2100.
pub const DEFAULT_NODE: &str = "/dev/vertex10";

/// The answer of the driver to a probe of a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeOutcome {
    /// The driver answered with the size of the payload it expects.
    Size(u32),
    /// The driver refused the command with this errno.
    Refused(i32),
}

/// An open handle of the NPU node.
#[derive(Debug)]
pub struct NpuDevice {
    fd: OwnedFd,
    node: String,
}

impl NpuDevice {
    /// Opens the NPU node.
    pub fn open(node: &str) -> io::Result<Self> {
        let file = OpenOptions::new().read(true).write(true).open(node)?;
        Ok(Self {
            fd: file.into(),
            node: node.to_string(),
        })
    }

    /// Opens the default node of this SoC.
    pub fn open_default() -> io::Result<Self> {
        Self::open(DEFAULT_NODE)
    }

    /// The path of the node.
    pub fn node(&self) -> &str {
        &self.node
    }

    /// The raw descriptor.
    pub fn as_raw_fd(&self) -> std::os::fd::RawFd {
        self.fd.as_raw_fd()
    }

    fn ioctl(&self, code: u32, arg: *mut libc::c_void) -> io::Result<libc::c_int> {
        // SAFETY: the descriptor is owned by this struct and the argument is
        // either null or a pointer to a live structure of the size the
        // command encodes.
        let ret = unsafe { libc::ioctl(self.fd.as_raw_fd(), code as libc::c_ulong, arg) };
        if ret < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(ret)
        }
    }

    /// Asks the driver what a command expects, WITHOUT sending a payload.
    ///
    /// This is the probe MEASURED on the phone: with a null argument the
    /// driver answers with the size of the structure it would copy.  A
    /// command that does not exist answers EINVAL.  It is the cheapest way
    /// to know what this kernel supports, and it needs no root.
    pub fn probe(&self, command: &CommandInfo) -> ProbeOutcome {
        match self.ioctl(command.code, ptr::null_mut()) {
            Ok(size) if size >= 0 => ProbeOutcome::Size(size as u32),
            Ok(_) => ProbeOutcome::Refused(libc::EINVAL),
            Err(err) => ProbeOutcome::Refused(err.raw_os_error().unwrap_or(libc::EINVAL)),
        }
    }

    /// Probes every command of the ABI.
    pub fn probe_all(&self) -> Vec<(CommandInfo, ProbeOutcome)> {
        abi::VS4L_COMMANDS
            .iter()
            .map(|command| (*command, self.probe(command)))
            .collect()
    }

    /// `VS4L_VERTEXIOC_S_GRAPH`: loads the compiled graph.
    ///
    /// The `addr` field of the graph must point to a `DrvUsrShare` whose
    /// `ncp_fd` is the dma-buf of the NCP blob.
    pub fn s_graph(&self, graph: &Vs4lGraph) -> io::Result<()> {
        self.ioctl(abi::S_GRAPH, graph as *const Vs4lGraph as *mut libc::c_void)?;
        Ok(())
    }

    /// `VS4L_VERTEXIOC_S_FORMAT`: declares the tensors of the graph.
    pub fn s_format(&self, list: &Vs4lFormatList) -> io::Result<()> {
        self.ioctl(
            abi::S_FORMAT,
            list as *const Vs4lFormatList as *mut libc::c_void,
        )?;
        Ok(())
    }

    /// `VS4L_VERTEXIOC_S_PARAM`: sets the runtime parameters of the NPU.
    pub fn s_param(&self, list: &Vs4lParamList) -> io::Result<()> {
        self.ioctl(
            abi::S_PARAM,
            list as *const Vs4lParamList as *mut libc::c_void,
        )?;
        Ok(())
    }

    /// `VS4L_VERTEXIOC_S_CTRL`: sets a control of the NPU.
    pub fn s_ctrl(&self, ctrl: &Vs4lCtrl) -> io::Result<()> {
        self.ioctl(abi::S_CTRL, ctrl as *const Vs4lCtrl as *mut libc::c_void)?;
        Ok(())
    }

    /// `VS4L_VERTEXIOC_SCHED_PARAM`: pins the NPU worker to a core.
    pub fn sched_param(&self, param: &Vs4lSchedParam) -> io::Result<()> {
        self.ioctl(
            abi::SCHED_PARAM,
            param as *const Vs4lSchedParam as *mut libc::c_void,
        )?;
        Ok(())
    }

    /// `VS4L_VERTEXIOC_QBUF`: queues the buffers of a request.
    pub fn qbuf(&self, list: &Vs4lContainerList) -> io::Result<()> {
        self.ioctl(
            abi::QBUF,
            list as *const Vs4lContainerList as *mut libc::c_void,
        )?;
        Ok(())
    }

    /// `VS4L_VERTEXIOC_DQBUF`: dequeues the completed buffers.
    pub fn dqbuf(&self, list: &Vs4lContainerList) -> io::Result<()> {
        self.ioctl(
            abi::DQBUF,
            list as *const Vs4lContainerList as *mut libc::c_void,
        )?;
        Ok(())
    }

    /// `VS4L_VERTEXIOC_PREPARE`: prepares the buffers of a request.
    pub fn prepare(&self, list: &Vs4lContainerList) -> io::Result<()> {
        self.ioctl(
            abi::PREPARE,
            list as *const Vs4lContainerList as *mut libc::c_void,
        )?;
        Ok(())
    }

    /// `VS4L_VERTEXIOC_UNPREPARE`: releases the buffers of a request.
    pub fn unprepare(&self, list: &Vs4lContainerList) -> io::Result<()> {
        self.ioctl(
            abi::UNPREPARE,
            list as *const Vs4lContainerList as *mut libc::c_void,
        )?;
        Ok(())
    }

    /// `VS4L_VERTEXIOC_STREAM_ON`: starts the stream of the graph.
    pub fn stream_on(&self) -> io::Result<()> {
        self.ioctl(abi::STREAM_ON, ptr::null_mut())?;
        Ok(())
    }

    /// `VS4L_VERTEXIOC_STREAM_OFF`: stops the stream of the graph.
    pub fn stream_off(&self) -> io::Result<()> {
        self.ioctl(abi::STREAM_OFF, ptr::null_mut())?;
        Ok(())
    }

    /// `VS4L_VERTEXIOC_PROFILE_ON`: starts the profiler of the NPU.
    pub fn profile_on(&self, profile: &Vs4lProfiler) -> io::Result<()> {
        self.ioctl(
            abi::PROFILE_ON,
            profile as *const Vs4lProfiler as *mut libc::c_void,
        )?;
        Ok(())
    }

    /// `VS4L_VERTEXIOC_PROFILE_OFF`: stops the profiler of the NPU.
    pub fn profile_off(&self, profile: &Vs4lProfiler) -> io::Result<()> {
        self.ioctl(
            abi::PROFILE_OFF,
            profile as *const Vs4lProfiler as *mut libc::c_void,
        )?;
        Ok(())
    }
}

/// Builds the `Vs4lGraph` that loads a compiled graph.
///
/// The Exynos 2100 does NOT take the description of the tensors in this
/// structure: `addr` points to a `DrvUsrShare`, and the driver copies it
/// from the user space, fills `id` with the unique id of the session,
/// copies it back and maps the dma-buf of the NCP blob.
pub fn graph_request(share: &DrvUsrShare) -> Vs4lGraph {
    Vs4lGraph {
        id: 0,
        priority: 0,
        time: 0,
        flags: 0,
        size: core::mem::size_of::<DrvUsrShare>() as u32,
        addr: share as *const DrvUsrShare as usize,
    }
}
