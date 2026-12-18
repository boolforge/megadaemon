//! The DEFLATE decoder (RFC 1951) and the GZIP wrapper (RFC 1952),
//! with NO dependencies: the descriptors of the protobuf of the original are
//! GZIP-compressed inside its binary, and the contract of the original (every
//! message, every field and every service) lives there.
//!
//! It is the DEFLATE of the reference: the blocks (stored, fixed and
//! dynamic Huffman) and the canonical decoding of the Huffman tables.

/// The reader of the bits (the DEFLATE is a stream of bits, little endian).
struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    acc: u32,
    bits: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        BitReader {
            data,
            pos: 0,
            acc: 0,
            bits: 0,
        }
    }

    /// The next bits (least significant first).
    fn take(&mut self, n: u32) -> Option<u32> {
        while self.bits < n {
            let byte = *self.data.get(self.pos)? as u32;
            self.pos += 1;
            self.acc |= byte << self.bits;
            self.bits += 8;
        }
        let value = self.acc & ((1u32 << n) - 1);
        self.acc >>= n;
        self.bits -= n;
        Some(value)
    }

    /// The next byte, aligned (the stored blocks are byte aligned).
    fn align(&mut self) {
        let drop = self.bits % 8;
        self.acc >>= drop;
        self.bits -= drop;
    }

    /// The next byte, aligned.
    fn byte(&mut self) -> Option<u8> {
        if self.bits >= 8 {
            let value = (self.acc & 0xff) as u8;
            self.acc >>= 8;
            self.bits -= 8;
            Some(value)
        } else {
            self.align();
            let value = *self.data.get(self.pos)?;
            self.pos += 1;
            Some(value)
        }
    }
}

/// A canonical Huffman table.
struct Huffman {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Huffman {
    /// The table of the lengths of the codes (the canonical order).
    fn new(lengths: &[u8]) -> Huffman {
        let mut counts = [0u16; 16];
        for length in lengths {
            counts[*length as usize] += 1;
        }
        counts[0] = 0;
        let mut offsets = [0u16; 16];
        for i in 1..16 {
            offsets[i] = offsets[i - 1] + counts[i - 1];
        }
        let mut symbols = vec![0u16; lengths.len()];
        for (symbol, length) in lengths.iter().enumerate() {
            if *length != 0 {
                symbols[offsets[*length as usize] as usize] = symbol as u16;
                offsets[*length as usize] += 1;
            }
        }
        Huffman { counts, symbols }
    }

    /// The next symbol of the stream.
    fn decode(&self, reader: &mut BitReader) -> Option<u16> {
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0i32;
        for length in 1..16 {
            code |= reader.take(1)? as i32;
            let count = self.counts[length] as i32;
            if code - count < first {
                return self.symbols.get((index + (code - first)) as usize).copied();
            }
            index += count;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        None
    }
}

/// The lengths of the codes of the literal and the length alphabet.
const LENGTH_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LENGTH_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DISTANCE_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DISTANCE_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

/// The DEFLATE stream, inflated.
pub fn inflate(data: &[u8]) -> Option<Vec<u8>> {
    let mut reader = BitReader::new(data);
    let mut out: Vec<u8> = Vec::with_capacity(data.len() * 4);
    loop {
        let final_block = reader.take(1)?;
        let kind = reader.take(2)?;
        match kind {
            0 => {
                reader.align();
                let length = reader.take(16)? as usize;
                let _inverse = reader.take(16)?;
                for _ in 0..length {
                    out.push(reader.byte()?);
                }
            }
            1 => {
                let (literal, distance) = fixed_tables();
                block(&mut reader, &mut out, &literal, &distance)?;
            }
            2 => {
                let (literal, distance) = dynamic_tables(&mut reader)?;
                block(&mut reader, &mut out, &literal, &distance)?;
            }
            _ => return None,
        }
        if final_block == 1 {
            break;
        }
    }
    Some(out)
}

/// The GZIP wrapper of the original: the descriptors of the protobuf are
/// compressed with it.
pub fn gunzip(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 18 || data[0] != 0x1f || data[1] != 0x8b || data[2] != 8 {
        return None;
    }
    let flags = data[3];
    let mut at = 10usize;
    if flags & 4 != 0 {
        let extra = u16::from_le_bytes([data[at], data[at + 1]]) as usize;
        at += 2 + extra;
    }
    if flags & 8 != 0 {
        while *data.get(at)? != 0 {
            at += 1;
        }
        at += 1;
    }
    if flags & 16 != 0 {
        while *data.get(at)? != 0 {
            at += 1;
        }
        at += 1;
    }
    if flags & 2 != 0 {
        at += 2;
    }
    inflate(data.get(at..)?)
}

/// The fixed Huffman tables of the DEFLATE.
fn fixed_tables() -> (Huffman, Huffman) {
    let mut lengths = [0u8; 288];
    for (index, length) in lengths.iter_mut().enumerate() {
        *length = if index < 144 {
            8
        } else if index < 256 {
            9
        } else if index < 280 {
            7
        } else {
            8
        };
    }
    let literal = Huffman::new(&lengths);
    let distance = Huffman::new(&[5u8; 30]);
    (literal, distance)
}

/// The Huffman tables of a dynamic block.
fn dynamic_tables(reader: &mut BitReader) -> Option<(Huffman, Huffman)> {
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let literal_count = reader.take(5)? as usize + 257;
    let distance_count = reader.take(5)? as usize + 1;
    let code_count = reader.take(4)? as usize + 4;
    let mut code_lengths = [0u8; 19];
    for index in 0..code_count {
        code_lengths[ORDER[index]] = reader.take(3)? as u8;
    }
    let code_table = Huffman::new(&code_lengths);
    let mut lengths = vec![0u8; literal_count + distance_count];
    let mut at = 0usize;
    while at < lengths.len() {
        let symbol = code_table.decode(reader)?;
        match symbol {
            0..=15 => {
                lengths[at] = symbol as u8;
                at += 1;
            }
            16 => {
                if at == 0 {
                    return None;
                }
                let previous = lengths[at - 1];
                let repeat = 3 + reader.take(2)? as usize;
                for _ in 0..repeat {
                    if at >= lengths.len() {
                        return None;
                    }
                    lengths[at] = previous;
                    at += 1;
                }
            }
            17 => {
                at += 3 + reader.take(3)? as usize;
            }
            18 => {
                at += 11 + reader.take(7)? as usize;
            }
            _ => return None,
        }
    }
    if at > lengths.len() {
        return None;
    }
    let literal = Huffman::new(&lengths[..literal_count]);
    let distance = Huffman::new(&lengths[literal_count..]);
    Some((literal, distance))
}

/// One block of the DEFLATE.
fn block(
    reader: &mut BitReader,
    out: &mut Vec<u8>,
    literal: &Huffman,
    distance: &Huffman,
) -> Option<()> {
    loop {
        let symbol = literal.decode(reader)?;
        if symbol < 256 {
            out.push(symbol as u8);
            continue;
        }
        if symbol == 256 {
            return Some(());
        }
        let index = symbol as usize - 257;
        if index >= LENGTH_BASE.len() {
            return None;
        }
        let length =
            LENGTH_BASE[index] as usize + reader.take(LENGTH_EXTRA[index] as u32)? as usize;
        let distance_symbol = distance.decode(reader)? as usize;
        if distance_symbol >= DISTANCE_BASE.len() {
            return None;
        }
        let back =
            DISTANCE_BASE[distance_symbol] as usize + reader.take(DISTANCE_EXTRA[distance_symbol] as u32)? as usize;
        if back > out.len() {
            return None;
        }
        let start = out.len() - back;
        for offset in 0..length {
            let byte = out[start + offset];
            out.push(byte);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A GZIP blob of the DEFLATE of a known text (the fixture is the
    /// output of gzip.compress, so the decoder is measured against the
    /// reference).
    #[test]
    fn a_gzip_blob_is_inflated() {
        // MEASURED (2026-12-18): the fixture was a binary file and the
        // rule "*.bin" of .gitignore kept it out of the repository, so the
        // test target of the tool could NOT COMPILE (a missing include_bytes!).
        // The bytes of the reference (gzip.compress of "hello hello hello",
        // 28 bytes) are inline: no binary blob in the tree.
        let blob: &[u8] = &[
            0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x03, 0xcb, 0x48, 0xcd, 0xc9, 0xc9,
            0x57, 0xc8, 0x40, 0x90, 0x00, 0x80, 0x88, 0xf9, 0xe5, 0x11, 0x00, 0x00, 0x00,
        ];
        let out = gunzip(blob).expect("the blob is inflated");
        assert_eq!(String::from_utf8_lossy(&out), "hello hello hello");
    }
}
