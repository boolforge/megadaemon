// ! A parser of the compiled graph of the NPU (the NCP blob).
//!
// ! The NPU does not run a model: it runs a COMPILED graph, a flat binary
//! that the Samsung compiler (`libsait_npu_compiler.so`) produces.  That
// ! binary is what the driver loads (through the dma-buf of the
//! `VS4L_VERTEXIOC_S_GRAPH` command) and what the firmware executes.
//!
// ! The blob starts with a header that describes itself: the magic numbers,
// ! the version, and the offsets of the vectors that describe the tensors
// ! (the feature maps) and their addresses.  Reading that header is the
// ! cheapest way to know what a graph really asks for: how many inputs, how
// ! many outputs, and their shapes.
//!
// ! Everything in this module is PURE: it reads a byte slice and returns
// ! structures.  It needs neither the phone nor the driver, so it is unit
// ! tested with a synthetic blob.

// / The first magic number of the NCP header.
pub const NCP_MAGIC1: u32 = 0x0C0FFEE0;
// / The second magic number of the NCP header (at its end).
pub const NCP_MAGIC2: u32 = 0xC0DEC0DE;

// / The size of the NCP header, in bytes (37 words).
pub const NCP_HEADER_SIZE: usize = 37 * 4;

// /What a memory vector you describe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum MemoryType {
    /// An input feature map.
    InFmap = 0,
    /// An output feature map.
    OutFmap = 1,
    /// An intermediate feature map.
    ImFmap = 2,
    // /The output plane 0.
    OutPix0 = 3,
    // / The output plan 1.
    OutPix1 = 4,
    // / The output plan 2.
    OutPix2 = 5,
    // / The output plan 3.
    OutPix3 = 6,
    // / The weights of the graph.
    Weight = 7,
    // / The mask of the weights.
    Wmask = 8,
    // / The lookup table.
    Lut = 9,
    // / The body of the graph.
    Ncp = 10,
    // / The golden reference.
    Golden = 11,
    // / The micro code of the NPU.
    Cucode = 12,
    // / The end of the enumeration.
    Max = 13,
}

impl TryFrom<u32> for MemoryType {
    type Error = u32;

    fn try_from(value: u32) -> Result<Self, Self::Error> {
        Ok(match value {
            0 => MemoryType::InFmap,
            1 => MemoryType::OutFmap,
            2 => MemoryType::ImFmap,
            3 => MemoryType::OutPix0,
            4 => MemoryType::OutPix1,
            5 => MemoryType::OutPix2,
            6 => MemoryType::OutPix3,
            7 => MemoryType::Weight,
            8 => MemoryType::Wmask,
            9 => MemoryType::Lut,
            10 => MemoryType::Ncp,
            11 => MemoryType::Golden,
            12 => MemoryType::Cucode,
            13 => MemoryType::Max,
            other => return Err(other),
        })
    }
}

impl MemoryType {
    // / The name of the type, as the header spells it.
    pub fn name(self) -> &'static str {
        match self {
            MemoryType::InFmap => "IN_FMAP",
            MemoryType::OutFmap => "OUT_FMAP",
            MemoryType::ImFmap => "IM_FMAP",
            MemoryType::OutPix0 => "OUT_PIX0",
            MemoryType::OutPix1 => "OUT_PIX1",
            MemoryType::OutPix2 => "OUT_PIX2",
            MemoryType::OutPix3 => "OUT_PIX3",
            MemoryType::Weight => "WEIGHT",
            MemoryType::Wmask => "WMASK",
            MemoryType::Lut => "LUT",
            MemoryType::Ncp => "NCP",
            MemoryType::Golden => "GOLDEN",
            MemoryType::Cucode => "CUCODE",
            MemoryType::Max => "MAX",
        }
    }

    /// `true` when the type is a feature map (a tensor of data).
    pub fn is_feature_map(self) -> bool {
        matches!(
            self,
            MemoryType::InFmap | MemoryType::OutFmap | MemoryType::ImFmap
        )
    }
}

// / The header of an NCP blob.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NcpHeader {
    // / The first magic number.
    pub magic_number1: u32,
    // / The version of the header.
    pub hdr_version: u32,
    // / The total size of the header, in bytes.
    pub hdr_size: u32,
    // / The version of the instruction set.
    pub intrinsic_version: u32,
    // / The identifier of the network.
    pub net_id: u32,
    // / The unique identifier the driver assigns to the session.
    pub unique_id: u32,
    // / The priority of the request.
    pub priority: u32,
    // / The flags of the request.
    pub flags: u32,
    // / The period of the request, in milliseconds.
    pub period: u32,
    // / The workload of the request.
    pub workload: u32,
    // / The total size transferred by the FLC, in bytes.
    pub total_flc_transfer_size: u32,
    // / The total size transferred by the SDMA, in bytes.
    pub total_sdma_transfer_size: u32,
    // / The offset of the vector of addresses.
    pub address_vector_offset: u32,
    // / The number of entries of the vector of addresses.
    pub address_vector_cnt: u32,
    // / The offset of the vector of memories.
    pub memory_vector_offset: u32,
    // / The number of entries of the vector of memories.
    pub memory_vector_cnt: u32,
    // / The offset of the vector of groups.
    pub group_vector_offset: u32,
    // / The number of entries of the vector of groups.
    pub group_vector_cnt: u32,
    // / The offset of the vector of threads.
    pub thread_vector_offset: u32,
    // / The number of entries of the vector of threads.
    pub thread_vector_cnt: u32,
    // / The version of the body.
    pub body_version: u32,
    // / The offset of the body.
    pub body_offset: u32,
    // / The size of the body, in bytes.
    pub body_size: u32,
    // / The offset of the vector of inputs and outputs.
    pub io_vector_offset: u32,
    // / The number of entries of the vector of inputs and outputs.
    pub io_vector_cnt: u32,
    // / The offset of the vector of requests.
    pub rq_vector_offset: u32,
    // / The size of the vector of requests.
    pub rq_vector_size: u32,
    // / The second magic number.
    pub magic_number2: u32,
}

// / One entry of the vector of memories: a tensor of the graph.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MemoryVector {
    // / What the tensor is.
    pub memory_type: u32,
    // / The pixel format (a four character code).
    pub pixel_format: u32,
    // / The width, in pixels.
    pub width: u32,
    // / The height, in pixels.
    pub height: u32,
    // / The number of channels.
    pub channels: u32,
    // / The stride of a row, in bytes.
    pub wstride: u32,
    // / The stride of a channel, in bytes.
    pub cstride: u32,
    // / The index of the entry of the vector of addresses.
    pub address_vector_index: u32,
}

// / One entry of the vector of addresses: where a tensor lives.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AddressVector {
    // / The index of the entry.
    pub index: u32,
    // / The address on the master side (the offset in the blob).
    pub m_addr: u32,
    // / The address on the slave side (the device address).
    pub s_addr: u32,
    // / The size of the buffer, in bytes.
    pub size: u32,
}

// / A tensor of the graph, with its shape and its size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NcpTensor {
    // / What the tensor is.
    pub kind: MemoryType,
    // / The width, in pixels.
    pub width: u32,
    // / The height, in pixels.
    pub height: u32,
    // / The number of channels.
    pub channels: u32,
    // / The stride of a row, in bytes.
    pub wstride: u32,
    // / The stride of a channel, in bytes.
    pub cstride: u32,
    // / The pixel format (a four character code).
    pub pixel_format: u32,
    // / The size of the buffer, in bytes, as the vector of addresses says.
    pub bytes: u32,
}

// / Why a blob is not a valid NCP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NcpError {
    // / The blob is shorter than the header.
    TooShort {
        // / The bytes the parser needs.
        needed: usize,
        // / The bytes the blob has.
        got: usize,
    },
    // / The first magic number is not the expected one.
    BadMagic {
        // / The magic number the parser expected.
        expected: u32,
        // / The magic number the blob has.
        found: u32,
    },
    // / A vector of the header points outside the blob.
    OutOfBounds {
        // / The name of the vector.
        what: &'static str,
        // / The offset the header declares.
        offset: u32,
        // / The number of entries the header declares.
        count: u32,
        // / The size of the blob.
        size: usize,
    },
}

/// A parsed NCP blob.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NcpGraph {
    // / The header of the blob.
    pub header: NcpHeader,
    // / The vector of memories (the tensors).
    pub memory_vectors: Vec<MemoryVector>,
    // / The vector of addresses (the buffers).
    pub address_vectors: Vec<AddressVector>,
}

impl NcpGraph {
    /// Parses an NCP blob.
    pub fn parse(bytes: &[u8]) -> Result<Self, NcpError> {
        if bytes.len() < NCP_HEADER_SIZE {
            return Err(NcpError::TooShort {
                needed: NCP_HEADER_SIZE,
                got: bytes.len(),
            });
        }
        let word = |index: usize| -> u32 {
            let off = index * 4;
            u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
        };
        let header = NcpHeader {
            magic_number1: word(0),
            hdr_version: word(1),
            hdr_size: word(2),
            intrinsic_version: word(3),
            net_id: word(4),
            unique_id: word(5),
            priority: word(6),
            flags: word(7),
            period: word(8),
            workload: word(9),
            total_flc_transfer_size: word(10),
            total_sdma_transfer_size: word(11),
            address_vector_offset: word(12),
            address_vector_cnt: word(13),
            memory_vector_offset: word(14),
            memory_vector_cnt: word(15),
            group_vector_offset: word(16),
            group_vector_cnt: word(17),
            thread_vector_offset: word(18),
            thread_vector_cnt: word(19),
            body_version: word(20),
            body_offset: word(21),
            body_size: word(22),
            io_vector_offset: word(23),
            io_vector_cnt: word(24),
            rq_vector_offset: word(25),
            rq_vector_size: word(26),
            magic_number2: word(35),
        };
        if header.magic_number1 != NCP_MAGIC1 {
            return Err(NcpError::BadMagic {
                expected: NCP_MAGIC1,
                found: header.magic_number1,
            });
        }

        let mut address_vectors = Vec::with_capacity(header.address_vector_cnt as usize);
        for index in 0..header.address_vector_cnt as usize {
            let base = header.address_vector_offset as usize + index * 16;
            if base + 16 > bytes.len() {
                return Err(NcpError::OutOfBounds {
                    what: "address vector",
                    offset: header.address_vector_offset,
                    count: header.address_vector_cnt,
                    size: bytes.len(),
                });
            }
            address_vectors.push(AddressVector {
                index: read_u32(bytes, base),
                m_addr: read_u32(bytes, base + 4),
                s_addr: read_u32(bytes, base + 8),
                size: read_u32(bytes, base + 12),
            });
        }

        let mut memory_vectors = Vec::with_capacity(header.memory_vector_cnt as usize);
        for index in 0..header.memory_vector_cnt as usize {
            let base = header.memory_vector_offset as usize + index * 32;
            if base + 32 > bytes.len() {
                return Err(NcpError::OutOfBounds {
                    what: "memory vector",
                    offset: header.memory_vector_offset,
                    count: header.memory_vector_cnt,
                    size: bytes.len(),
                });
            }
            memory_vectors.push(MemoryVector {
                memory_type: read_u32(bytes, base),
                pixel_format: read_u32(bytes, base + 4),
                width: read_u32(bytes, base + 8),
                height: read_u32(bytes, base + 12),
                channels: read_u32(bytes, base + 16),
                wstride: read_u32(bytes, base + 20),
                cstride: read_u32(bytes, base + 24),
                address_vector_index: read_u32(bytes, base + 28),
            });
        }

        Ok(Self {
            header,
            memory_vectors,
            address_vectors,
        })
    }

    // / The tensors of the graph (the feature maps).
    pub fn tensors(&self) -> Vec<NcpTensor> {
        self.memory_vectors
            .iter()
            .filter_map(|memory| {
                let kind = MemoryType::try_from(memory.memory_type).ok()?;
                if !kind.is_feature_map() {
                    return None;
                }
                let bytes = self
                    .address_vectors
                    .get(memory.address_vector_index as usize)
                    .map(|address| address.size)
                    .unwrap_or(0);
                Some(NcpTensor {
                    kind,
                    width: memory.width,
                    height: memory.height,
                    channels: memory.channels,
                    wstride: memory.wstride,
                    cstride: memory.cstride,
                    pixel_format: memory.pixel_format,
                    bytes,
                })
            })
            .collect()
    }

    // / The inputs of the graph.
    pub fn inputs(&self) -> Vec<NcpTensor> {
        self.tensors()
            .into_iter()
            .filter(|tensor| tensor.kind == MemoryType::InFmap)
            .collect()
    }

    // / The outputs of the graph.
    pub fn outputs(&self) -> Vec<NcpTensor> {
        self.tensors()
            .into_iter()
            .filter(|tensor| tensor.kind == MemoryType::OutFmap)
            .collect()
    }

    // / The number of bytes the weights of the graph occupy.
    pub fn weight_bytes(&self) -> u64 {
        self.memory_vectors
            .iter()
            .filter(|memory| {
                matches!(
                    MemoryType::try_from(memory.memory_type),
                    Ok(MemoryType::Weight) | Ok(MemoryType::Wmask) | Ok(MemoryType::Cucode)
                )
            })
            .filter_map(|memory| {
                self.address_vectors
                    .get(memory.address_vector_index as usize)
                    .map(|address| address.size as u64)
            })
            .sum()
    }
}

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}
