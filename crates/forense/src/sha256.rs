//! SHA-256 (implementación propia, como la del C).
//!
//! POR QUÉ A MANO Y NO CON `sha2`
//! -----------------------------
//! El gate del CI es de 100 KB y el crate sólo puede depender de `libc`:
//! la crate `sha2` arrastra `digest` + `generic-array` + `typenum` (y su
//! tabla de constantes) por un hash que son 80 líneas.
//!
//! MEASURED (2026-11-27, en el C): el SHA-256 de 64 MB tardaba 1.261 ms con
//! `-O2`; aquí se compila con `opt-level = 3` + LTO, así que el camino
//! caliente es el mismo o mejor.

extern crate alloc;

use alloc::string::{String, ToString};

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

/// El estado del hash.
#[derive(Clone)]
pub struct Sha256 {
    h: [u32; 8],
    bits: u64,
    buf: [u8; 64],
    n: usize,
}

impl Sha256 {
    /// Un hash nuevo.
    pub fn nuevo() -> Sha256 {
        Sha256 {
            h: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            bits: 0,
            buf: [0u8; 64],
            n: 0,
        }
    }

    /// Absorbe un bloque de 64 bytes.
    pub fn bloque(&mut self, p: &[u8]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = ((p[i * 4] as u32) << 24)
                | ((p[i * 4 + 1] as u32) << 16)
                | ((p[i * 4 + 2] as u32) << 8)
                | (p[i * 4 + 3] as u32);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d) = (self.h[0], self.h[1], self.h[2], self.h[3]);
        let (mut e, mut f, mut g, mut hh) = (self.h[4], self.h[5], self.h[6], self.h[7]);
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
        self.h[0] = self.h[0].wrapping_add(a);
        self.h[1] = self.h[1].wrapping_add(b);
        self.h[2] = self.h[2].wrapping_add(c);
        self.h[3] = self.h[3].wrapping_add(d);
        self.h[4] = self.h[4].wrapping_add(e);
        self.h[5] = self.h[5].wrapping_add(f);
        self.h[6] = self.h[6].wrapping_add(g);
        self.h[7] = self.h[7].wrapping_add(hh);
    }

    /// Absorbe una cadena de bytes.
    pub fn update(&mut self, datos: &[u8]) {
        for b in datos {
            self.buf[self.n] = *b;
            self.n += 1;
            self.bits = self.bits.wrapping_add(8);
            if self.n == 64 {
                let bloque = self.buf;
                self.bloque(&bloque);
                self.n = 0;
            }
        }
    }

    /// Finaliza y devuelve el hash en hexadecimal.
    pub fn finalizar(mut self) -> String {
        let bits = self.bits;
        self.buf[self.n] = 0x80;
        self.n += 1;
        if self.n > 56 {
            while self.n < 64 {
                self.buf[self.n] = 0;
                self.n += 1;
            }
            let bloque = self.buf;
            self.bloque(&bloque);
            self.n = 0;
        }
        while self.n < 56 {
            self.buf[self.n] = 0;
            self.n += 1;
        }
        for i in 0..8 {
            self.buf[56 + i] = (bits >> (56 - 8 * i)) as u8;
        }
        let bloque = self.buf;
        self.bloque(&bloque);
        let mut hex = String::with_capacity(64);
        for v in self.h.iter() {
            for j in 0..4 {
                let b = ((v >> (24 - 8 * j)) & 0xff) as u8;
                hex.push(char::from_digit((b >> 4) as u32, 16).unwrap_or('0'));
                hex.push(char::from_digit((b & 15) as u32, 16).unwrap_or('0'));
            }
        }
        hex
    }
}

/// El SHA-256 de un fichero, en hexadecimal.
///
/// Devuelve `"?"` si no se puede leer (como el C): sirve para COMPARAR el
/// binario que corre en el móvil con el `.sha256` que publica el CI.
pub fn sha256_hex(ruta: &str) -> String {
    // La lectura del fichero va por la frontera segura (`sys`): este
    // módulo NO toca `unsafe`.
    // Los bytes CRUDOS: con `leer` (que devuelve `String`) el hash de un
    // binario salía distinto del de `sha256sum` (MEASURED: el forense
    // declaraba "el binario en servicio no es el nuevo" SIEMPRE).
    let Some(datos) = crate::sys::leer_bytes(ruta, 64 * 1024 * 1024) else {
        return "?".to_string();
    };
    sha256_bytes(&datos)
}

/// El SHA-256 de un trozo de bytes (para los tests).
pub fn sha256_bytes(datos: &[u8]) -> String {
    let mut s = Sha256::nuevo();
    s.update(datos);
    s.finalizar()
}

/// El SHA-256 de un texto (para los tests).
pub fn sha256_texto(texto: &str) -> String {
    sha256_bytes(texto.as_bytes())
}
