// ! The unit tests of the crate.
//!
// ! NONE of them needs the phone: they check the ABI against the numbers
// ! MEASURED on the live driver of this phone, and they check the parser of
// ! the compiled graph against a synthetic blob.

use crate::abi::*;
use crate::device::graph_request;
use crate::ncp::{MemoryType, NcpError, NcpGraph, NCP_HEADER_SIZE, NCP_MAGIC1, NCP_MAGIC2};

// ---------------------------------------------------------------------------
// The ABI against the live driver
// ---------------------------------------------------------------------------

// / The command codes MEASURED on the live driver of this phone.
///
/// Source: `docs/ANDROID_EXYNOS2100_FINDINGS.md` §1.2 (the probe with a
/// null argument) and `docs/npu_ioctl_table.json` (the table extracted
// / from the vendor userland).
#[cfg(target_pointer_width = "64")]
const MEASURED: [(&str, u32, u32); 9] = [
    ("S_GRAPH", 0x4020_5600, 32),
    ("S_FORMAT", 0x4010_5601, 16),
    ("S_PARAM", 0x4010_5602, 16),
    ("STREAM_ON", 0x0000_5604, 0),
    ("STREAM_OFF", 0x0000_5605, 0),
    ("QBUF", 0x4080_5606, 128),
    ("DQBUF", 0x4080_5607, 128),
    ("PREPARE", 0x4080_5608, 128),
    ("SCHED_PARAM", 0x4008_560a, 8),
];

// / The same commands on a 32 bit build (the driver translates them).
#[cfg(target_pointer_width = "32")]
const MEASURED: [(&str, u32, u32); 9] = [
    ("S_GRAPH", 0x4018_5600, 24),
    ("S_FORMAT", 0x400c_5601, 12),
    ("S_PARAM", 0x4008_5602, 8),
    ("STREAM_ON", 0x0000_5604, 0),
    ("STREAM_OFF", 0x0000_5605, 0),
    ("QBUF", 0x4080_5606, 72),
    ("DQBUF", 0x4080_5607, 72),
    ("PREPARE", 0x4080_5608, 72),
    ("SCHED_PARAM", 0x4008_560a, 8),
];

fn code_of(name: &str) -> u32 {
    VS4L_COMMANDS
        .iter()
        .find(|command| command.name == name)
        .unwrap_or_else(|| panic!("the command {name} is not in the ABI"))
        .code
}

fn size_of_command(name: &str) -> u32 {
    VS4L_COMMANDS
        .iter()
        .find(|command| command.name == name)
        .unwrap_or_else(|| panic!("the command {name} is not in the ABI"))
        .size
}

# [test]
fn the_codes_are_the_ones_measured_on_the_phone() {
    for (name, code, size) in MEASURED {
        assert_eq!(
            code_of(name),
            code,
            "the code of {name} does not match the live driver"
        );
        assert_eq!(
            size_of_command(name),
            size,
            "the size of {name} does not match the live driver"
        );
    }
}

# [test]
fn the_encoding_is_the_linux_one() {
    // The arithmetic of asm-generic/ioctl.h, reproduced.
    assert_eq!(ioc(0, 0x56, 4, 0), 0x0000_5604);
    assert_eq!(ioc(1, 0x56, 0, 32), 0x4020_5600);
    assert_eq!(ioc(1, 0x56, 1, 16), 0x4010_5601);
    assert_eq!(ioc(1, 0x56, 6, 128), 0x4080_5606);
    assert_eq!(ioc(3, b'H' as u32, 0, 16), 0xc010_4800);
}

# [test]
fn the_structures_have_the_size_the_driver_expects() {
    assert_eq!(
        core::mem::size_of::<Vs4lGraph>(),
        size_of_command("S_GRAPH") as usize
    );
    assert_eq!(
        core::mem::size_of::<Vs4lFormatList>(),
        size_of_command("S_FORMAT") as usize
    );
    assert_eq!(
        core::mem::size_of::<Vs4lParamList>(),
        size_of_command("S_PARAM") as usize
    );
    assert_eq!(
        core::mem::size_of::<Vs4lContainerList>(),
        size_of_command("QBUF") as usize
    );
    assert_eq!(
        core::mem::size_of::<Vs4lSchedParam>(),
        size_of_command("SCHED_PARAM") as usize
    );
}

# [test]
fn the_container_list_is_the_layout_the_driver_copies() {
    // The fields the driver reads, at the offsets it expects.
    let list = Vs4lContainerList {
        direction: DIRECTION_IN,
        id: 7,
        index: 0,
        flags: 0,
        timestamp: [libc::timeval {
            tv_sec: 0,
            tv_usec: 0,
        }; 6],
        count: 0,
        containers: core::ptr::null(),
    };
    let base = &list as *const _ as usize;
    assert_eq!(&list.direction as *const _ as usize - base, 0);
    assert_eq!(&list.id as *const _ as usize - base, 4);
    assert_eq!(&list.index as *const _ as usize - base, 8);
    assert_eq!(&list.flags as *const _ as usize - base, 12);
    assert_eq!(&list.timestamp as *const _ as usize - base, 16);
    assert_eq!(&list.count as *const _ as usize - base, 112);
}

# [test]
fn every_command_of_the_abi_is_listed() {
    let names: Vec<&str> = VS4L_COMMANDS.iter().map(|command| command.name).collect();
    for expected in [
        "S_GRAPH",
        "S_FORMAT",
        "S_PARAM",
        "S_CTRL",
        "STREAM_ON",
        "STREAM_OFF",
        "QBUF",
        "DQBUF",
        "PREPARE",
        "UNPREPARE",
        "SCHED_PARAM",
        "PROFILE_ON",
        "PROFILE_OFF",
    ] {
        assert!(names.contains(&expected), "{expected} is missing");
    }
    assert_eq!(VS4L_COMMANDS.len(), 13);
}

# [test]
fn the_graph_request_points_at_the_user_share() {
    let share = DrvUsrShare {
        id: 0,
        ncp_fd: 42,
        ncp_size: 4096,
        ncp_mmap: 0x1000,
    };
    let request = graph_request(&share);
    assert_eq!(request.addr, &share as *const DrvUsrShare as usize);
    assert_eq!(request.size, core::mem::size_of::<DrvUsrShare>() as u32);
    assert_eq!(share.ncp_fd, 42);
}

// ---------------------------------------------------------------------------
// The parser of the compiled graph
// ---------------------------------------------------------------------------

// / Builds a synthetic NCP blob with the given tensors.
fn synthetic_ncp(tensors: &[(u32, u32, u32, u32)]) -> Vec<u8> {
    let address_offset = NCP_HEADER_SIZE as u32;
    let address_count = tensors.len() as u32;
    let memory_offset = address_offset + address_count * 16;
    let total = memory_offset as usize + tensors.len() * 32;
    let mut bytes = vec![0u8; total];

    let put = |bytes: &mut Vec<u8>, index: usize, value: u32| {
        let off = index * 4;
        bytes[off..off + 4].copy_from_slice(&value.to_le_bytes());
    };

    put(&mut bytes, 0, NCP_MAGIC1);
    put(&mut bytes, 1, 24);
    put(&mut bytes, 2, NCP_HEADER_SIZE as u32);
    put(&mut bytes, 12, address_offset);
    put(&mut bytes, 13, address_count);
    put(&mut bytes, 14, memory_offset);
    put(&mut bytes, 15, address_count);
    put(&mut bytes, 35, NCP_MAGIC2);

    for (index, tensor) in tensors.iter().enumerate() {
        let (kind, width, height, channels) = *tensor;
        let address_base = address_offset as usize + index * 16;
        let address = &mut bytes[address_base..address_base + 16];
        address[0..4].copy_from_slice(&(index as u32).to_le_bytes());
        address[4..8].copy_from_slice(&(0x1000u32 + index as u32 * 16).to_le_bytes());
        address[8..12].copy_from_slice(&0u32.to_le_bytes());
        let size = width * height * channels;
        address[12..16].copy_from_slice(&size.to_le_bytes());

        let memory_base = memory_offset as usize + index * 32;
        let memory = &mut bytes[memory_base..memory_base + 32];
        memory[0..4].copy_from_slice(&kind.to_le_bytes());
        memory[4..8].copy_from_slice(&DF_IMAGE_U8.to_le_bytes());
        memory[8..12].copy_from_slice(&width.to_le_bytes());
        memory[12..16].copy_from_slice(&height.to_le_bytes());
        memory[16..20].copy_from_slice(&channels.to_le_bytes());
        memory[20..24].copy_from_slice(&(width * channels).to_le_bytes());
        memory[24..28].copy_from_slice(&(width * channels).to_le_bytes());
        memory[28..32].copy_from_slice(&(index as u32).to_le_bytes());
    }
    bytes
}

# [test]
fn the_parser_reads_the_tensors_of_a_graph() {
    let bytes = synthetic_ncp(&[
        (MemoryType::InFmap as u32, 224, 224, 3),
        (MemoryType::OutFmap as u32, 112, 112, 16),
    ]);
    let graph = NcpGraph::parse(&bytes).expect("the blob is valid");
    assert_eq!(graph.header.magic_number1, NCP_MAGIC1);
    assert_eq!(graph.header.hdr_version, 24);
    assert_eq!(graph.memory_vectors.len(), 2);
    assert_eq!(graph.address_vectors.len(), 2);

    let inputs = graph.inputs();
    assert_eq!(inputs.len(), 1);
    assert_eq!(inputs[0].height, 224);
    assert_eq!(inputs[0].width, 224);
    assert_eq!(inputs[0].channels, 3);
    assert_eq!(inputs[0].bytes, 224 * 224 * 3);

    let outputs = graph.outputs();
    assert_eq!(outputs.len(), 1);
    assert_eq!(outputs[0].channels, 16);
    assert_eq!(outputs[0].bytes, 112 * 112 * 16);
}

# [test]
fn the_parser_rejects_a_blob_without_magic() {
    let mut bytes = synthetic_ncp(&[(MemoryType::InFmap as u32, 8, 8, 1)]);
    bytes[0..4].copy_from_slice(&0u32.to_le_bytes());
    match NcpGraph::parse(&bytes) {
        Err(NcpError::BadMagic { expected, found }) => {
            assert_eq!(expected, NCP_MAGIC1);
            assert_eq!(found, 0);
        }
        other => panic!("the blob should be rejected: {other:?}"),
    }
}

# [test]
fn the_parser_rejects_a_short_blob() {
    let bytes = vec![0u8; 16];
    match NcpGraph::parse(&bytes) {
        Err(NcpError::TooShort { needed, got }) => {
            assert_eq!(needed, NCP_HEADER_SIZE);
            assert_eq!(got, 16);
        }
        other => panic!("the blob should be rejected: {other:?}"),
    }
}

# [test]
fn the_parser_rejects_a_vector_outside_the_blob() {
    let mut bytes = synthetic_ncp(&[(MemoryType::InFmap as u32, 8, 8, 1)]);
    // The memory vector claims 16 entries in a blob that has one.
    bytes[15 * 4..16 * 4].copy_from_slice(&16u32.to_le_bytes());
    match NcpGraph::parse(&bytes) {
        Err(NcpError::OutOfBounds { what, .. }) => assert_eq!(what, "memory vector"),
        other => panic!("the blob should be rejected: {other:?}"),
    }
}

# [test]
fn the_weights_are_counted() {
    let bytes = synthetic_ncp(&[
        (MemoryType::InFmap as u32, 4, 4, 1),
        (MemoryType::Weight as u32, 8, 8, 64),
    ]);
    let graph = NcpGraph::parse(&bytes).expect("the blob is valid");
    assert_eq!(graph.weight_bytes(), 8 * 8 * 64);
    assert_eq!(graph.tensors().len(), 1, "the weights are not tensors");
}
