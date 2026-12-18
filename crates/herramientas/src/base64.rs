// ! Base64 (the standard alphabet), without dependencies.
//!
//! WHY IT IS HERE
//! --------------
//! The upload of a binary to the phone travels as base64 inside a command
//! (`printf %s <base64> | base64 -d`): the phone has no `base64` binary and
//! the command is ONE argument (128 KB of limit).
//!
//! The download of a file from the phone (`fs_read`) answers with base64
//! too.  The decoder is LENIENT like the Python one (`base64.b64decode`
//! without `validate`): the characters that are not of the alphabet (the
//! line breaks of a JSON answer) are ignored, and the padding is checked.

const ALFABETO: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

// / The base64 of the bytes (with the padding, no line breaks).
pub fn encode(datos: &[u8]) -> String {
    let mut out = String::with_capacity((datos.len() + 2) / 3 * 4);
    for trozo in datos.chunks(3) {
        let b0 = trozo[0] as u32;
        let b1 = *trozo.get(1).unwrap_or(&0) as u32;
        let b2 = *trozo.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALFABETO[((n >> 18) & 63) as usize] as char);
        out.push(ALFABETO[((n >> 12) & 63) as usize] as char);
        if trozo.len() > 1 {
            out.push(ALFABETO[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if trozo.len() > 2 {
            out.push(ALFABETO[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

// / The bytes of a base64 text (the characters that are not of the alphabet
// are ignored, like the Python decoder without `validate`).
pub fn decode(texto: &str) -> Result<Vec<u8>, String> {
    let mut simbolos: Vec<u8> = Vec::with_capacity(texto.len());
    let mut relleno = 0usize;
    for c in texto.chars() {
        if c == '=' {
            relleno += 1;
            continue;
        }
        if c.is_ascii_whitespace() {
            continue;
        }
        let v = match c {
            'A'..='Z' => c as u8 - b'A',
            'a'..='z' => c as u8 - b'a' + 26,
            '0'..='9' => c as u8 - b'0' + 52,
            '+' => 62,
            '/' => 63,
            _ => continue,
        };
        if relleno > 0 {
            return Err("Invalid base64-encoded string: data after padding".to_string());
        }
        simbolos.push(v);
    }
    if relleno > 2 {
        return Err("Invalid base64-encoded string: too much padding".to_string());
    }
    if simbolos.len() % 4 == 1 {
        return Err(
            "Invalid base64-encoded string: number of data characters cannot be 1 more than a multiple of 4"
                .to_string(),
        );
    }
    let mut out = Vec::with_capacity(simbolos.len() / 4 * 3);
    for trozo in simbolos.chunks(4) {
        let mut n: u32 = 0;
        for (i, v) in trozo.iter().enumerate() {
            n |= (*v as u32) << (18 - 6 * i);
        }
        out.push((n >> 16) as u8);
        if trozo.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if trozo.len() > 3 {
            out.push(n as u8);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_vectores_del_estandar() {
        assert_eq!(encode(b""), "");
        assert_eq!(encode(b"f"), "Zg==");
        assert_eq!(encode(b"fo"), "Zm8=");
        assert_eq!(encode(b"foo"), "Zm9v");
        assert_eq!(encode(b"foob"), "Zm9vYg==");
        assert_eq!(encode(b"fooba"), "Zm9vYmE=");
        assert_eq!(encode(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn el_viaje_de_vuelta() {
        let datos = b"the quick brown fox jumps over the lazy dog";
        assert_eq!(decode(&encode(datos)).unwrap(), datos);
    }

    #[test]
    fn el_decodificador_ignora_los_saltos() {
        assert_eq!(decode("Zm9v\nYmFy").unwrap(), b"foobar");
    }

    #[test]
    fn el_decodificador_rechaza_el_relleno_malo() {
        assert!(decode("Z").is_err());
        assert!(decode("Zg===").is_err());
    }
}
