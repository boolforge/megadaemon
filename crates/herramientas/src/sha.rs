// ! SHA-256 (and its short fingerprint, sha16), without dependencies.
//!
// ! WHY HERE AND NOT A LIBRARY
//! ---------------------------
// ! The crate has to build offline in seconds, so it cannot depend on
//! `sha2`.  The hash is used to verify the downloads (the bundle of the
// ! release), to fingerprint the secrets (the sha16 of a key, so a secret can
// ! be compared without being shown) and to check the payload of the
//! self-contained installer.
//!
// ! The implementation is the standard one (FIPS 180-4) and it is verified
// ! against the known vectors of the tests.

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

const H0: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

// /The SHA-256 of the bytes.
pub fn sha256(datos: &[u8]) -> [u8; 32] {
    let mut h = H0;
    let mut msg = datos.to_vec();
    let bits = (datos.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());

    for bloque in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                bloque[i * 4],
                bloque[i * 4 + 1],
                bloque[i * 4 + 2],
                bloque[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d) = (h[0], h[1], h[2], h[3]);
        let (mut e, mut f, mut g, mut hh) = (h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for i in 0..8 {
        out[i * 4..i * 4 + 4].copy_from_slice(&h[i].to_be_bytes());
    }
    out
}

// / The SHA-256 of the bytes, in hexadecimal (64 characters).
pub fn sha256_hex(datos: &[u8]) -> String {
    hex(&sha256(datos))
}

// / The SHA-256 of a text, in hexadecimal.
pub fn sha256_hex_str(texto: &str) -> String {
    sha256_hex(texto.as_bytes())
}

// / The short fingerprint of a secret: 16 hexadecimal characters.
///
// / It is the ONLY way a secret is shown: two fingerprints can be compared
// / without ever showing the secret.
pub fn sha16(texto: &str) -> String {
    let mut h = sha256(texto.as_bytes());
    let s = hex(&h);
    h.fill(0);
    s[..16].to_string()
}

// / The bytes in hexadecimal (lowercase).
pub fn hex(datos: &[u8]) -> String {
    let mut s = String::with_capacity(datos.len() * 2);
    for b in datos {
        s.push(char::from_digit((b >> 4) as u32, 16).unwrap_or('0'));
        s.push(char::from_digit((b & 0x0f) as u32, 16).unwrap_or('0'));
    }
    s
}

// / The SHA-256 of a file, read in chunks (the file may be big).
pub fn sha256_file(ruta: &str) -> std::io::Result<String> {
    use std::io::Read;
    let mut f = std::fs::File::open(ruta)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

// / The SHA-256 that accepts the bytes in chunks.
pub struct Sha256 {
    estado: [u32; 8],
    buffer: Vec<u8>,
    bits: u64,
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256 {
    // /A new hash.
    pub fn new() -> Self {
        Sha256 {
            estado: H0,
            buffer: Vec::with_capacity(64),
            bits: 0,
        }
    }

    // /Adds bytes to the hash.
    pub fn update(&mut self, datos: &[u8]) {
        self.bits = self.bits.wrapping_add((datos.len() as u64).wrapping_mul(8));
        self.buffer.extend_from_slice(datos);
        while self.buffer.len() >= 64 {
            let bloque: Vec<u8> = self.buffer.drain(..64).collect();
            self.bloque(&bloque);
        }
    }

    // / The hash of everything that was added.
    pub fn finalize(mut self) -> [u8; 32] {
        let bits = self.bits;
        self.buffer.push(0x80);
        while self.buffer.len() % 64 != 56 {
            self.buffer.push(0);
        }
        self.buffer.extend_from_slice(&bits.to_be_bytes());
        let buffer = std::mem::take(&mut self.buffer);
        for bloque in buffer.chunks(64) {
            self.bloque(bloque);
        }
        let mut out = [0u8; 32];
        for i in 0..8 {
            out[i * 4..i * 4 + 4].copy_from_slice(&self.estado[i].to_be_bytes());
        }
        out
    }

    fn bloque(&mut self, bloque: &[u8]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                bloque[i * 4],
                bloque[i * 4 + 1],
                bloque[i * 4 + 2],
                bloque[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d) = (
            self.estado[0],
            self.estado[1],
            self.estado[2],
            self.estado[3],
        );
        let (mut e, mut f, mut g, mut hh) = (
            self.estado[4],
            self.estado[5],
            self.estado[6],
            self.estado[7],
        );
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        self.estado[0] = self.estado[0].wrapping_add(a);
        self.estado[1] = self.estado[1].wrapping_add(b);
        self.estado[2] = self.estado[2].wrapping_add(c);
        self.estado[3] = self.estado[3].wrapping_add(d);
        self.estado[4] = self.estado[4].wrapping_add(e);
        self.estado[5] = self.estado[5].wrapping_add(f);
        self.estado[6] = self.estado[6].wrapping_add(g);
        self.estado[7] = self.estado[7].wrapping_add(hh);
    }
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn vectores_conocidos() {
        // FIPS 180-4: the empty string and "abc".
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    # [test]
    fn el_hash_por_trozos_es_el_mismo() {
        let datos = vec![7u8; 5000];
        let mut h = Sha256::new();
        for trozo in datos.chunks(37) {
            h.update(trozo);
        }
        assert_eq!(hex(&h.finalize()), sha256_hex(&datos));
    }

    # [test]
    fn la_huella_corta_tiene_16_caracteres() {
        let f = sha16("clave-de-prueba");
        assert_eq!(f.len(), 16);
        assert!(!f.contains("clave"));
        assert_eq!(f, sha16("clave-de-prueba"));
        assert_ne!(f, sha16("otra-clave"));
    }
}
