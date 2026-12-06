// ! SHA-256, in this crate, with no dependencies.
//!
// ! WHY: the log of the driver identifies the account and the sessions with a
// ! FINGERPRINT (the first 16 hexadecimal characters of the SHA-256), never
// ! with the value itself.  The crate has to build in seconds and offline, so
//! it cannot depend on `sha2` or `ring`, and a fingerprint that cannot be
// ! reproduced is worthless: the SHA-256 is here, with its test vectors.

// / The round constants of the SHA-256.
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

// / The initial state of the SHA-256.
const H0: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

// /The SHA-256 of the bytes.
pub fn sha256(datos: &[u8]) -> [u8; 32] {
    let mut mensaje = datos.to_vec();
    let bits = (datos.len() as u64).wrapping_mul(8);
    mensaje.push(0x80);
    while mensaje.len() % 64 != 56 {
        mensaje.push(0);
    }
    mensaje.extend_from_slice(&bits.to_be_bytes());

    let mut estado = H0;
    for bloque in mensaje.chunks(64) {
        let mut w = [0_u32; 64];
        for (i, palabra) in bloque.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([palabra[0], palabra[1], palabra[2], palabra[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d) = (estado[0], estado[1], estado[2], estado[3]);
        let (mut e, mut f, mut g, mut h) = (estado[4], estado[5], estado[6], estado[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        estado[0] = estado[0].wrapping_add(a);
        estado[1] = estado[1].wrapping_add(b);
        estado[2] = estado[2].wrapping_add(c);
        estado[3] = estado[3].wrapping_add(d);
        estado[4] = estado[4].wrapping_add(e);
        estado[5] = estado[5].wrapping_add(f);
        estado[6] = estado[6].wrapping_add(g);
        estado[7] = estado[7].wrapping_add(h);
    }

    let mut salida = [0_u8; 32];
    for (i, palabra) in estado.iter().enumerate() {
        salida[i * 4..i * 4 + 4].copy_from_slice(&palabra.to_be_bytes());
    }
    salida
}

// / The SHA-256 of a text, in hexadecimal.
pub fn sha256_hex(datos: &[u8]) -> String {
    let digest = sha256(datos);
    let mut out = String::with_capacity(64);
    for byte in digest.iter() {
        out.push_str(&format!("{:02x}", byte));
    }
    out
}

// / The first 16 hexadecimal characters of the SHA-256 of a text.
///
// / This is the FINGERPRINT of a value: it identifies it in the log without
// / showing it.  It is not a secret and it is not a password.
pub fn sha16(texto: &str) -> String {
    sha256_hex(texto.as_bytes()).chars().take(16).collect()
}
