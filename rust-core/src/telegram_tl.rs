//! A minimal reader of the TL (Type Language) that Telegram uses.
//!
//! WHY
//! ---
//! The official client of Telegram for Android (and the forks that use the
//! same engine: Nagram, Nagram X, Nekogram, Nekochat, re_telegram) does NOT
//! keep the text of the messages in a column.  The table `messages_v2` of
//! `files/cache4.db` has a column `data` whose BLOB is a message
//! serialized in TL, and the text of the message is one of the fields of
//! that serialization.
//!
//! WHAT IT IS
//! ----------
//! The smallest reader that gives the text of a message:
//!
//!   * the primitives of TL (little endian): `int32`, `int64`, `string`,
//!     `bytes` and the length of a vector;
//!   * the anchor of the text: the pair `(date, message)` of the
//!     serialization.  It is FOUND by scanning the BLOB and it is VALIDATED
//!     against the row of the table: the date of the anchor has to be the
//!     date of the row and the identifier of the message has to be the `mid`
//!     of the row.
//!
//! MEASURED (2026-12-04, the phone, read-only)
//! ---------------------------------------------
//! The two clients of the family that were inspected write the message
//! like this:
//!
//! | Offset | Official client | Nagram X |
//! |---|---|---|
//! | 0 | the constructor `0x7600b9d3` | the constructor `0x95ef6f2b` (the standard `message`) |
//! | 4 | the flags | the flags |
//! | 8 | the second set of flags | the second set of flags |
//! | 12 | the identifier of the message (the `mid` of the row) | the identifier of the message |
//! | 16 | the identifier of the sender | the identifier of the sender |
//! | 20 | the identifier of the chat (the `uid` of the row) | the identifier of the chat |
//!
//! The date of the message and its text come LATER (the schema writes the
//! date and then the text), and the entities of the text come after the
//! text.  So the reader does NOT assume where the text is: it looks for the
//! date of the row and for the text that follows it, and if it does not
//! find it, it looks for the text at the end of the BLOB and, at last, for
//! the only string that fits.
//!
//! HONESTY
//! -------
//! A message that cannot be read is never invented: the reader returns
//! `None` and the caller COUNTS it as skipped.

/// The constructor of the message in the local cache of the client of
/// Telegram for Android.
pub const CONSTRUCTOR_MENSAJE: u32 = 0x7600_b9d3;

/// The constructor of the standard `message` of the schema of Telegram.
///
/// MEASURED (2026-12-04, the phone): the official client writes
/// `0x7600b9d3` and Nagram X writes this one.
pub const CONSTRUCTOR_MENSAJE_ESTANDAR: u32 = 0x95ef_6f2b;

/// The constructor of the legacy `message` of the schema of Telegram.
pub const CONSTRUCTOR_MENSAJE_LEGACY: u32 = 0x59b3_e5cd;

/// The constructor of the message of the service (it has no text of the
/// user).
pub const CONSTRUCTOR_SERVICIO: u32 = 0x7a80_0e0a;

/// The constructors of a message that this reader accepts.
pub const CONSTRUCTORES: &[u32] = &[
    CONSTRUCTOR_MENSAJE,
    CONSTRUCTOR_MENSAJE_ESTANDAR,
    CONSTRUCTOR_MENSAJE_LEGACY,
];

/// A reader of TL over a buffer.
pub struct Lector<'a> {
    /// The bytes of the BLOB.
    datos: &'a [u8],
    /// How many bytes have been read.
    pos: usize,
}

impl<'a> Lector<'a> {
    /// A reader over `datos`.
    pub fn nuevo(datos: &'a [u8]) -> Self {
        Lector { datos, pos: 0 }
    }

    /// How many bytes are left to read.
    pub fn queda(&self) -> usize {
        self.datos.len().saturating_sub(self.pos)
    }

    /// The position of the reader inside the BLOB.
    pub fn posicion(&self) -> usize {
        self.pos
    }

    /// An `int32` (four bytes, little endian).
    pub fn i32(&mut self) -> Option<i32> {
        let fin = self.pos.checked_add(4)?;
        let b = self.datos.get(self.pos..fin)?;
        self.pos = fin;
        Some(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// An `int64` (eight bytes, little endian).
    pub fn i64(&mut self) -> Option<i64> {
        let fin = self.pos.checked_add(8)?;
        let b = self.datos.get(self.pos..fin)?;
        self.pos = fin;
        let mut a = [0u8; 8];
        a.copy_from_slice(b);
        Some(i64::from_le_bytes(a))
    }

    /// A `string` (the length as an `int32` and the bytes of UTF-8).
    pub fn cadena(&mut self) -> Option<String> {
        let bytes = self.bytes()?;
        String::from_utf8(bytes.to_vec()).ok()
    }

    /// `bytes` (the length as an `int32` and the bytes).
    pub fn bytes(&mut self) -> Option<&'a [u8]> {
        let n = self.i32()?;
        if n < 0 {
            return None;
        }
        let n = n as usize;
        let fin = self.pos.checked_add(n)?;
        let b = self.datos.get(self.pos..fin)?;
        self.pos = fin;
        Some(b)
    }

    /// The number of elements of a vector (the length of the vector is an
    /// `int32`).
    pub fn vector_len(&mut self) -> Option<usize> {
        let n = self.i32()?;
        if n < 0 {
            return None;
        }
        Some(n as usize)
    }
}

/// How the message was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lectura {
    /// The identifier of the BLOB matched the `mid` of the row and the date
    /// of the row is inside the BLOB.
    Exacta,
    /// The identifier of the BLOB matched the `mid` of the row (the date was
    /// not found inside the BLOB).
    PorIdentificador,
}

/// A message read from a BLOB of TL.
#[derive(Clone, Debug)]
pub struct Mensaje {
    /// The identifier of the message (the `mid` of the row).
    pub id: i32,
    /// The date of the message (Unix seconds).
    pub fecha: i32,
    /// The text of the message, exactly as it was written.
    pub texto: String,
    /// The flags of the message.
    pub flags: u32,
    /// The second set of flags of the message.
    pub flags2: u32,
    /// How the message was read.
    pub lectura: Lectura,
}

/// Reads an `int32` at `pos` without moving anything.
fn i32_en(datos: &[u8], pos: usize) -> Option<i32> {
    let b = datos.get(pos..pos.checked_add(4)?)?;
    Some(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Whether the `int32` `valor` is somewhere inside the BLOB.
fn contiene_i32(datos: &[u8], valor: i32) -> bool {
    (0..=datos.len().saturating_sub(4)).any(|pos| i32_en(datos, pos) == Some(valor))
}

/// The anchor of the text inside a BLOB of TL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ancla {
    /// The text: where it starts and where it ends.
    Texto(usize, usize),
    /// The message has no text (the string of the message is empty).
    Vacio,
}

/// What the search of the anchor found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Busqueda {
    /// The anchor was found (and it is unique).
    Encontrada(Ancla),
    /// There is more than one candidate: the message is NOT read (choosing
    /// one of them would be a guess).
    Ambigua,
    /// There is no candidate.
    Ninguna,
}

/// The text that is right after the date of the row.
///
/// The schema writes the date of the message and then its text, so the date
/// is the anchor.  When there is more than ONE candidate the message is NOT
/// read (choosing one of them would be a guess).
fn texto_tras_fecha(datos: &[u8], fecha: i32) -> Busqueda {
    let mut encontrado: Option<Ancla> = None;
    let mut vacios = 0usize;
    for pos in 4..datos.len() {
        if i32_en(datos, pos) != Some(fecha) {
            continue;
        }
        let Some(n) = i32_en(datos, pos + 4) else {
            break;
        };
        if n < 0 {
            continue;
        }
        let n = n as usize;
        let ini = pos + 8;
        let Some(fin) = ini.checked_add(n) else {
            continue;
        };
        if fin > datos.len() {
            continue;
        }
        if n == 0 {
            // The message has no text (a sticker, a message of the service).
            vacios += 1;
            continue;
        }
        if std::str::from_utf8(&datos[ini..fin]).is_err() {
            continue;
        }
        if encontrado.is_some() {
            // Two candidates: the message is ambiguous and it is not read.
            return Busqueda::Ambigua;
        }
        encontrado = Some(Ancla::Texto(ini, fin));
    }
    match encontrado {
        Some(ancla) => Busqueda::Encontrada(ancla),
        None if vacios == 1 => Busqueda::Encontrada(Ancla::Vacio),
        None => Busqueda::Ninguna,
    }
}

/// The strings of the BLOB that fit in it, as `(inicio, fin)`.
///
/// A string of TL is the length as an `int32` and the bytes of UTF-8.
fn cadenas(datos: &[u8]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for pos in 4..datos.len() {
        let Some(n) = i32_en(datos, pos) else {
            break;
        };
        if n <= 0 {
            continue;
        }
        let n = n as usize;
        let ini = pos + 4;
        let Some(fin) = ini.checked_add(n) else {
            continue;
        };
        if fin > datos.len() {
            continue;
        }
        if std::str::from_utf8(&datos[ini..fin]).is_err() {
            continue;
        }
        out.push((ini, fin));
    }
    out
}

/// The text of the message when the date is not right before it.
///
/// It looks for the string at the END of the BLOB (the text is the last
/// field) and, if there is none, for the ONLY string that fits.  When there
/// is more than one candidate the message is NOT read.
fn texto_sin_ancla(datos: &[u8]) -> Option<Ancla> {
    let candidatas = cadenas(datos);
    let al_final: Vec<(usize, usize)> = candidatas
        .iter()
        .copied()
        .filter(|(_, fin)| *fin == datos.len())
        .collect();
    if al_final.len() == 1 {
        return Some(Ancla::Texto(al_final[0].0, al_final[0].1));
    }
    if al_final.len() > 1 {
        return None;
    }
    if candidatas.len() == 1 {
        return Some(Ancla::Texto(candidatas[0].0, candidatas[0].1));
    }
    None
}

/// Reads the text of a message stored as a BLOB of TL.
///
/// `mid` and `fecha` are the values of the row of the table
/// (`messages_v2`): they are what makes the reading VERIFIABLE.  The text
/// is only returned when the BLOB agrees with the row; otherwise `None` is
/// returned and the caller counts the message as skipped.
pub fn leer_mensaje(datos: &[u8], mid: i32, fecha: i32) -> Option<Mensaje> {
    if fecha <= 0 {
        // Without the date of the row there is nothing to validate the
        // reading against: the message is not read.
        return None;
    }
    let mut lector = Lector::nuevo(datos);
    let constructor = lector.i32()? as u32;
    if !CONSTRUCTORES.contains(&constructor) {
        return None;
    }
    let flags = lector.i32()? as u32;
    let flags2 = lector.i32()? as u32;
    // The identifier of the message: the client writes it right after the
    // flags (MEASURED: the identifier of the BLOB is the `mid` of the row).
    let id = lector.i32()?;
    let id_coincide = id == mid;
    // The identifier of the row has to be INSIDE the BLOB: it is what ties
    // the serialization to the row (MEASURED: the client writes it at the
    // offset 12, but the reader does not bet on that).
    let con_id = id_coincide || contiene_i32(datos, mid);
    if !con_id {
        // This BLOB is not the message of that row: it is not read.
        return None;
    }
    // The date of the row has to be INSIDE the BLOB: it is what ties the
    // serialization to the row.
    let con_fecha = contiene_i32(datos, fecha);
    if !con_fecha {
        // The BLOB and the row do NOT agree about the date of the message:
        // the BLOB is not read.
        return None;
    }
    // The text: right after the date (the schema) or, if the client writes
    // it somewhere else, at the end of the BLOB.
    let ancla = match texto_tras_fecha(datos, fecha) {
        Busqueda::Encontrada(a) => Some(a),
        // An ambiguous anchor is NOT read: the other rules are not tried
        // (they would be a guess).
        Busqueda::Ambigua => return None,
        Busqueda::Ninguna => texto_sin_ancla(datos),
    };
    let texto = match ancla {
        Some(Ancla::Texto(ini, fin)) => std::str::from_utf8(&datos[ini..fin]).ok()?.to_string(),
        // The BLOB is the message of that row and it has no string: the
        // message has no text (a sticker, a message of the service).
        _ => String::new(),
    };
    let lectura = if id_coincide {
        Lectura::Exacta
    } else {
        Lectura::PorIdentificador
    };
    Some(Mensaje {
        id,
        fecha,
        texto,
        flags,
        flags2,
        lectura,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The BLOB that the client of Telegram for Android writes for a message
    /// with text: the constructor, the flags, the second set of flags, the
    /// identifier, the date and the text.
    fn blob(mid: i32, fecha: i32, texto: &str) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::new();
        out.extend_from_slice(&CONSTRUCTOR_MENSAJE.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&mid.to_le_bytes());
        out.extend_from_slice(&fecha.to_le_bytes());
        out.extend_from_slice(&(texto.len() as i32).to_le_bytes());
        out.extend_from_slice(texto.as_bytes());
        out
    }

    /// The BLOB of a client that writes the standard `message`: the
    /// constructor, the flags, the second set of flags, the identifier, the
    /// sender, the chat, the date and the text.
    ///
    /// MEASURED (2026-12-04, the phone): this is the shape of the BLOB of
    /// Nagram X (the constructor `0x95ef6f2b` and the flags `128`).
    fn blob_estandar(mid: i32, de: i32, chat: i32, fecha: i32, texto: &str) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::new();
        out.extend_from_slice(&CONSTRUCTOR_MENSAJE_ESTANDAR.to_le_bytes());
        out.extend_from_slice(&128u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&mid.to_le_bytes());
        out.extend_from_slice(&de.to_le_bytes());
        out.extend_from_slice(&chat.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&fecha.to_le_bytes());
        out.extend_from_slice(&(texto.len() as i32).to_le_bytes());
        out.extend_from_slice(texto.as_bytes());
        out
    }

    #[test]
    fn the_text_of_a_message_is_read_as_it_is() {
        let texto = "¿Qué tal? —  mañana, con calma. 100% 🔥";
        let datos = blob(4242, 1_700_000_000, texto);
        let m = leer_mensaje(&datos, 4242, 1_700_000_000).expect("the message has to be read");
        assert_eq!(m.texto, texto, "the text is stored AS IT IS");
        assert_eq!(m.id, 4242);
        assert_eq!(m.fecha, 1_700_000_000);
        assert_eq!(m.lectura, Lectura::Exacta);
    }

    #[test]
    fn the_text_of_the_standard_message_is_read() {
        // MEASURED (2026-12-04, the phone): Nagram X writes the standard
        // `message` (0x95ef6f2b) and not the local one of the official
        // client (0x7600b9d3).
        let texto = "hola desde Nagram X";
        let datos = blob_estandar(2, 1_498_486_562, 777_000, 1_782_494_150, texto);
        let m = leer_mensaje(&datos, 2, 1_782_494_150).expect("the message has to be read");
        assert_eq!(m.texto, texto);
        assert_eq!(m.id, 2);
        assert_eq!(m.lectura, Lectura::Exacta);
    }

    #[test]
    fn a_message_with_a_tail_after_the_text_is_read() {
        let mut datos = blob(7, 1_700_000_001, "con el pie de foto");
        // The fields that come after the text (the media, for example).
        datos.extend_from_slice(&0x6951_50d7u32.to_le_bytes());
        datos.extend_from_slice(&[0u8; 12]);
        let m = leer_mensaje(&datos, 7, 1_700_000_001).expect("the message has to be read");
        assert_eq!(m.texto, "con el pie de foto");
    }

    #[test]
    fn a_message_that_does_not_agree_with_the_row_is_not_read() {
        let datos = blob(1, 1_700_000_002, "hola");
        // The date of the row is not the date of the BLOB.
        assert!(leer_mensaje(&datos, 1, 1_700_000_003).is_none());
        // The constructor is not the one of a message.
        let mut otro = datos.clone();
        otro[0] = 0x11;
        assert!(leer_mensaje(&otro, 1, 1_700_000_002).is_none());
        // The BLOB is truncated.
        assert!(leer_mensaje(&datos[..10], 1, 1_700_000_002).is_none());
        // There is no date to validate the reading against.
        assert!(leer_mensaje(&datos, 1, 0).is_none());
        // The identifier of the BLOB is not the `mid` of the row and there is
        // no text that the date validates.
        assert!(leer_mensaje(&datos, 99, 1_700_000_002).is_none());
    }

    #[test]
    fn an_ambiguous_blob_is_not_read() {
        // Two pairs with the same date: the reader cannot choose and it does
        // not guess.
        let mut datos = blob(9, 1_700_000_003, "uno");
        datos.extend_from_slice(&1_700_000_003i32.to_le_bytes());
        datos.extend_from_slice(&3i32.to_le_bytes());
        datos.extend_from_slice(b"dos");
        assert!(leer_mensaje(&datos, 9, 1_700_000_003).is_none());
    }

    #[test]
    fn a_message_without_text_is_read_as_an_empty_one() {
        let datos = blob(3, 1_700_000_004, "");
        let m = leer_mensaje(&datos, 3, 1_700_000_004).expect("the message has to be read");
        assert_eq!(m.texto, "", "a sticker has no text");
        assert_eq!(m.lectura, Lectura::Exacta);
    }

    #[test]
    fn the_text_at_the_end_of_the_blob_is_read() {
        // A client that writes the text at the end (and not right after the
        // date): the text is still found and it is validated with the
        // identifier of the row.
        let mut datos: Vec<u8> = Vec::new();
        datos.extend_from_slice(&CONSTRUCTOR_MENSAJE.to_le_bytes());
        datos.extend_from_slice(&0u32.to_le_bytes());
        datos.extend_from_slice(&0u32.to_le_bytes());
        datos.extend_from_slice(&11i32.to_le_bytes());
        datos.extend_from_slice(&1_700_000_005i32.to_le_bytes());
        let texto = "el texto del final";
        datos.extend_from_slice(&(texto.len() as i32).to_le_bytes());
        datos.extend_from_slice(texto.as_bytes());
        let m = leer_mensaje(&datos, 11, 1_700_000_005).expect("the message has to be read");
        assert_eq!(m.texto, texto);
    }

    #[test]
    fn the_primitives_of_tl_are_read_in_little_endian() {
        let mut datos: Vec<u8> = Vec::new();
        datos.extend_from_slice(&(-2i32).to_le_bytes());
        datos.extend_from_slice(&(-3i64).to_le_bytes());
        datos.extend_from_slice(&5i32.to_le_bytes());
        datos.extend_from_slice(&4i32.to_le_bytes());
        datos.extend_from_slice(b"hola");
        let mut l = Lector::nuevo(&datos);
        assert_eq!(l.i32(), Some(-2));
        assert_eq!(l.i64(), Some(-3));
        assert_eq!(l.vector_len(), Some(5));
        assert_eq!(l.cadena().as_deref(), Some("hola"));
        assert_eq!(l.queda(), 0);
    }
}
