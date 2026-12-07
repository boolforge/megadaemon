//! `core_entropy` — the Shannon entropy & structure classifier, ported from
//! the preserved Python prototype `core/entropy.py` (v5.0) and made faster,
//! stricter and more useful on the phone.
//!
//! WHAT THE PROTOTYPE DID
//! ----------------------
//! `core/entropy.py` walked a buffer in blocks, computed the Shannon entropy
//! of every block with a 256-element Python list (allocated once per block)
//! and classified it in five buckets (padding, pointer table, code/text,
//! graphics/PCM, compressed or encrypted).
//!
//! WHAT IS BETTER HERE
//! -------------------
//! 1. **It reads the WHOLE file.** The prototype read only the first 512 KB
//!    (`f.read(512 * 1024)`) and computed the global entropy over the first
//!    64 KB, so a 700 MB PS1 image was classified by its first megabyte.
//!    Here the file is streamed in ONE pass and the global histogram covers
//!    every byte that was read.
//! 2. **One pass, two histograms.** The global histogram and the block
//!    histograms are accumulated in the same traversal: one read, one pass.
//!    (The prototype re-read the data per block through Python slices.)
//! 3. **The chi-square test** (new): encrypted data and uniform-but-not-random
//!    data have the same entropy; the chi-square against the uniform
//!    distribution tells them apart.
//! 4. **The measured compression ratio** (new): the entropy predicts how much
//!    the data will shrink and the measured ratio (zlib, `flate2`, already
//!    a dependency of the crate) confirms it. A blob that has a high entropy
//!    AND does not compress is encrypted; a blob with a high entropy that
//!    compresses is merely dense.
//! 5. **The byte histogram** (new): the most frequent bytes and the ratio of
//!    zero/printable bytes say far more about a blob than its entropy alone.
//! 6. **No allocation per block**, no exception-shaped control flow and a
//!    structured error for every failure (see `core_error`).
//!
//! The thresholds of the classification are the ones of the prototype (they
//! are part of its contract). The pre-existing `rust-core/src/entropy.rs`
//! uses a different set (0.5 / 3.5 / 6.8 / 7.4); this module keeps the
//! prototype's set on purpose, so the two engines can be compared.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

use serde::Serialize;
use serde_json::{json, Value};

use crate::core_error::{CoreError, CoreResult};

/// A block that is mostly zeroes (or a single repeated byte).
pub const CATEGORY_PADDING: &str = "PADDING_NULL";
/// A block that looks like a table of addresses.
pub const CATEGORY_POINTER_TABLE: &str = "STRUCT_POINTER_TABLE";
/// Machine code or plain text.
pub const CATEGORY_CODE: &str = "CODE_OR_TEXT";
/// Uncompressed graphics or PCM audio.
pub const CATEGORY_GRAPHICS: &str = "PLANAR_GFX_OR_PCM";
/// Compressed or encrypted data.
pub const CATEGORY_COMPRESSED: &str = "COMPRESSED_OR_ENCRYPTED";

/// The smallest block that the classifier accepts (the prototype used 64).
pub const MIN_BLOCK_SIZE: usize = 64;
/// The default block size.
pub const DEFAULT_BLOCK_SIZE: usize = 1024;
/// How many bytes of the head are used for the "head" entropy (the prototype
/// used 64 KB).
pub const HEAD_WINDOW: usize = 64 * 1024;
/// The cap of the compression sample (the ratio is measured on the head).
pub const COMPRESSION_SAMPLE: usize = 2 * 1024 * 1024;

/// The options of the classifier.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// The size of the blocks.
    pub block_size: usize,
    /// How many blocks are kept in the report (the counters cover all of them).
    pub max_blocks: usize,
    /// How many of the most frequent bytes are reported.
    pub top_bytes: usize,
    /// Whether the compression ratio is measured (it costs a zlib pass).
    pub measure_compression: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            block_size: DEFAULT_BLOCK_SIZE,
            max_blocks: 128,
            top_bytes: 8,
            measure_compression: true,
        }
    }
}

impl Options {
    /// The options with the block size and the report size of the prototype.
    #[must_use]
    pub fn with_block_size(block_size: usize) -> Self {
        Self {
            block_size: block_size.max(MIN_BLOCK_SIZE),
            ..Self::default()
        }
    }
}

/// One block of the map.
#[derive(Debug, Clone, Serialize)]
pub struct EntropyBlock {
    /// The offset of the block inside the file.
    pub offset: u64,
    /// The size of the block in bytes.
    pub size: usize,
    /// The Shannon entropy in bits per byte (0.0 to 8.0).
    pub entropy: f64,
    /// The classification of the block.
    pub category: &'static str,
}

/// The whole profile of a file or a buffer.
#[derive(Debug, Clone, Serialize)]
pub struct EntropyProfile {
    /// The path of the file (absent for a buffer).
    pub file_path: Option<String>,
    /// The bytes that were scanned.
    pub bytes_scanned: u64,
    /// The Shannon entropy of every scanned byte.
    pub global_entropy: f64,
    /// The Shannon entropy of the first 64 KB (comparable with the prototype).
    pub head_entropy: f64,
    /// The classification of the global entropy.
    pub global_category: &'static str,
    /// The size of the blocks.
    pub block_size: usize,
    /// How many blocks the file has.
    pub blocks_total: u64,
    /// How many blocks are in the report.
    pub blocks_reported: usize,
    /// How many blocks of each category (covers every block, not only the
    /// reported ones).
    pub categories: BTreeMap<&'static str, u64>,
    /// The chi-square against the uniform distribution. Small means uniform.
    pub chi_square: f64,
    /// True when the data passes the chi-square test at p=0.99.
    pub looks_uniform: bool,
    /// The ratio of zero bytes.
    pub null_ratio: f64,
    /// The ratio of printable ASCII bytes.
    pub printable_ratio: f64,
    /// The measured compression ratio (output/input). None when it was not
    /// measured or when there was nothing to measure.
    pub compression_ratio: Option<f64>,
    /// How many bytes were used for the compression measurement.
    pub compression_sample_bytes: u64,
    /// The most frequent bytes, with their share of the file.
    pub top_bytes: Vec<ByteShare>,
    /// The blocks that are reported (at most `max_blocks`).
    pub blocks: Vec<EntropyBlock>,
}

/// The share of one byte value.
#[derive(Debug, Clone, Serialize)]
pub struct ByteShare {
    /// The byte value.
    pub value: u8,
    /// How many times it appears.
    pub count: u64,
    /// Its share of the scanned bytes (0.0 to 1.0).
    pub ratio: f64,
}

/// The Shannon entropy of a buffer, in bits per byte (0.0 to 8.0).
#[must_use]
pub fn entropy_of(data: &[u8]) -> f64 {
    if data.is_empty() {
        return 0.0;
    }
    let mut freq = [0u64; 256];
    for &b in data {
        freq[b as usize] += 1;
    }
    entropy_from_histogram(&freq, data.len() as u64)
}

/// The Shannon entropy out of a histogram and a length.
fn entropy_from_histogram(freq: &[u64; 256], len: u64) -> f64 {
    if len == 0 {
        return 0.0;
    }
    let len_f = len as f64;
    let mut acc = 0.0f64;
    for &c in freq.iter() {
        if c > 0 {
            let p = c as f64 / len_f;
            acc -= p * p.log2();
        }
    }
    acc
}

/// The classification of an entropy value (the thresholds of the prototype).
#[must_use]
pub fn classify(entropy: f64) -> &'static str {
    if entropy < 1.0 {
        CATEGORY_PADDING
    } else if entropy < 3.5 {
        CATEGORY_POINTER_TABLE
    } else if entropy <= 5.2 {
        CATEGORY_CODE
    } else if entropy <= 7.0 {
        CATEGORY_GRAPHICS
    } else {
        CATEGORY_COMPRESSED
    }
}

/// The chi-square of a buffer against the uniform distribution.
///
/// Small values (near zero) mean the bytes are evenly distributed. The
/// decision threshold for a 255-degree-of-freedom test at p=0.99 is 310.457.
#[must_use]
pub fn chi_square_uniformity(data: &[u8]) -> f64 {
    if data.is_empty() {
        return 0.0;
    }
    let mut freq = [0u64; 256];
    for &b in data {
        freq[b as usize] += 1;
    }
    let expected = data.len() as f64 / 256.0;
    let mut acc = 0.0f64;
    for &c in freq.iter() {
        let d = c as f64 - expected;
        acc += d * d / expected;
    }
    acc
}

/// The chi-square threshold of the uniform test (255 degrees of freedom,
/// p=0.99).
pub const CHI_SQUARE_UNIFORM_LIMIT: f64 = 310.457;

/// Whether a chi-square value passes the uniform test.
#[must_use]
pub fn looks_uniform(chi_square: f64) -> bool {
    chi_square <= CHI_SQUARE_UNIFORM_LIMIT
}

/// The measured compression ratio of a buffer with zlib (output/input).
fn compression_ratio(data: &[u8]) -> Option<f64> {
    use flate2::write::ZlibEncoder;
    use flate2::Compression;
    use std::io::Write;

    if data.is_empty() {
        return None;
    }
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    if enc.write_all(data).is_err() {
        return None;
    }
    match enc.finish() {
        Ok(out) => Some(out.len() as f64 / data.len() as f64),
        Err(_) => None,
    }
}

/// The profile of a buffer that is already in memory.
#[must_use]
pub fn profile_bytes(data: &[u8], opts: &Options) -> EntropyProfile {
    let block_size = opts.block_size.max(MIN_BLOCK_SIZE);
    let mut global = [0u64; 256];
    for &b in data {
        global[b as usize] += 1;
    }
    let total = data.len() as u64;

    let mut categories: BTreeMap<&'static str, u64> = BTreeMap::new();
    for c in [
        CATEGORY_PADDING,
        CATEGORY_POINTER_TABLE,
        CATEGORY_CODE,
        CATEGORY_GRAPHICS,
        CATEGORY_COMPRESSED,
    ] {
        categories.insert(c, 0);
    }

    let mut blocks: Vec<EntropyBlock> = Vec::new();
    let mut freq = [0u64; 256];
    let mut offset = 0usize;
    let mut blocks_total = 0u64;
    for chunk in data.chunks(block_size) {
        for &b in chunk {
            freq[b as usize] += 1;
        }
        let e = entropy_from_histogram(&freq, chunk.len() as u64);
        let cat = classify(e);
        *categories.entry(cat).or_insert(0) += 1;
        blocks_total += 1;
        if blocks.len() < opts.max_blocks {
            blocks.push(EntropyBlock {
                offset: offset as u64,
                size: chunk.len(),
                entropy: round4(e),
                category: cat,
            });
        }
        offset += chunk.len();
        freq.fill(0);
    }

    let head = &data[..data.len().min(HEAD_WINDOW)];
    let head_entropy = entropy_of(head);
    let global_entropy = entropy_from_histogram(&global, total);
    let chi = chi_square_uniformity(data);

    let mut nulls = 0u64;
    let mut printables = 0u64;
    for &b in data {
        if b == 0 {
            nulls += 1;
        }
        if (0x20..=0x7E).contains(&b) {
            printables += 1;
        }
    }

    let sample = &data[..data.len().min(COMPRESSION_SAMPLE)];
    let ratio = if opts.measure_compression {
        compression_ratio(sample)
    } else {
        None
    };

    let mut counts: Vec<(u8, u64)> = global
        .iter()
        .enumerate()
        .filter(|(_, &c)| c > 0)
        .map(|(i, &c)| (i as u8, c))
        .collect();
    counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    counts.truncate(opts.top_bytes);
    let top_bytes = counts
        .into_iter()
        .map(|(value, count)| ByteShare {
            value,
            count,
            ratio: if total == 0 {
                0.0
            } else {
                count as f64 / total as f64
            },
        })
        .collect();

    EntropyProfile {
        file_path: None,
        bytes_scanned: total,
        global_entropy: round4(global_entropy),
        head_entropy: round4(head_entropy),
        global_category: classify(global_entropy),
        block_size,
        blocks_total,
        blocks_reported: blocks.len(),
        categories,
        chi_square: round4(chi),
        looks_uniform: looks_uniform(chi),
        null_ratio: ratio_of(nulls, total),
        printable_ratio: ratio_of(printables, total),
        compression_ratio: ratio.map(|r| (r * 1000.0).round() / 1000.0),
        compression_sample_bytes: sample.len() as u64,
        top_bytes,
        blocks,
    }
}

/// The profile of a file, read in ONE streaming pass.
pub fn profile_file(path: &Path, opts: &Options) -> CoreResult<EntropyProfile> {
    let meta =
        std::fs::metadata(path).map_err(|e| CoreError::io(path.display().to_string(), &e))?;
    if !meta.is_file() {
        return Err(CoreError::Invalid(format!(
            "not a regular file: {}",
            path.display()
        )));
    }
    let file =
        std::fs::File::open(path).map_err(|e| CoreError::io(path.display().to_string(), &e))?;
    let mut reader = std::io::BufReader::with_capacity(1 << 20, file);

    let block_size = opts.block_size.max(MIN_BLOCK_SIZE);
    let mut global = [0u64; 256];
    let mut freq = [0u64; 256];
    let mut categories: BTreeMap<&'static str, u64> = BTreeMap::new();
    for c in [
        CATEGORY_PADDING,
        CATEGORY_POINTER_TABLE,
        CATEGORY_CODE,
        CATEGORY_GRAPHICS,
        CATEGORY_COMPRESSED,
    ] {
        categories.insert(c, 0);
    }

    let mut blocks: Vec<EntropyBlock> = Vec::new();
    let mut carry: Vec<u8> = Vec::with_capacity(block_size * 2);
    let mut total = 0u64;
    let mut offset = 0u64;
    let mut blocks_total = 0u64;
    let mut nulls = 0u64;
    let mut printables = 0u64;
    let mut head: Vec<u8> = Vec::new();
    let mut sample: Vec<u8> = Vec::new();
    let mut chunk = vec![0u8; 1 << 20];

    loop {
        let n = reader
            .read(&mut chunk)
            .map_err(|e| CoreError::io(path.display().to_string(), &e))?;
        if n == 0 {
            break;
        }
        let part = &chunk[..n];
        total += n as u64;
        for &b in part {
            global[b as usize] += 1;
            if b == 0 {
                nulls += 1;
            }
            if (0x20..=0x7E).contains(&b) {
                printables += 1;
            }
        }
        if head.len() < HEAD_WINDOW {
            let want = HEAD_WINDOW - head.len();
            head.extend_from_slice(&part[..want.min(n)]);
        }
        if sample.len() < COMPRESSION_SAMPLE {
            let want = COMPRESSION_SAMPLE - sample.len();
            sample.extend_from_slice(&part[..want.min(n)]);
        }

        carry.extend_from_slice(part);
        let mut consumed = 0usize;
        while carry.len() - consumed >= block_size {
            let block = &carry[consumed..consumed + block_size];
            for &b in block {
                freq[b as usize] += 1;
            }
            let e = entropy_from_histogram(&freq, block.len() as u64);
            let cat = classify(e);
            *categories.entry(cat).or_insert(0) += 1;
            blocks_total += 1;
            if blocks.len() < opts.max_blocks {
                blocks.push(EntropyBlock {
                    offset,
                    size: block.len(),
                    entropy: round4(e),
                    category: cat,
                });
            }
            offset += block.len() as u64;
            consumed += block.len();
            freq.fill(0);
        }
        if consumed > 0 {
            carry.drain(..consumed);
        }
    }

    // The last (short) block counts too: the prototype did the same.
    if !carry.is_empty() {
        for &b in &carry {
            freq[b as usize] += 1;
        }
        let e = entropy_from_histogram(&freq, carry.len() as u64);
        let cat = classify(e);
        *categories.entry(cat).or_insert(0) += 1;
        blocks_total += 1;
        if blocks.len() < opts.max_blocks {
            blocks.push(EntropyBlock {
                offset,
                size: carry.len(),
                entropy: round4(e),
                category: cat,
            });
        }
    }

    let global_entropy = entropy_from_histogram(&global, total);
    let head_entropy = entropy_of(&head);
    let chi = chi_square_uniformity(&sample);
    let ratio = if opts.measure_compression {
        compression_ratio(&sample)
    } else {
        None
    };

    let mut counts: Vec<(u8, u64)> = global
        .iter()
        .enumerate()
        .filter(|(_, &c)| c > 0)
        .map(|(i, &c)| (i as u8, c))
        .collect();
    counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    counts.truncate(opts.top_bytes);
    let top_bytes = counts
        .into_iter()
        .map(|(value, count)| ByteShare {
            value,
            count,
            ratio: ratio_of(count, total),
        })
        .collect();

    Ok(EntropyProfile {
        file_path: Some(path.display().to_string()),
        bytes_scanned: total,
        global_entropy: round4(global_entropy),
        head_entropy: round4(head_entropy),
        global_category: classify(global_entropy),
        block_size,
        blocks_total,
        blocks_reported: blocks.len(),
        categories,
        chi_square: round4(chi),
        looks_uniform: looks_uniform(chi),
        null_ratio: ratio_of(nulls, total),
        printable_ratio: ratio_of(printables, total),
        compression_ratio: ratio.map(|r| (r * 1000.0).round() / 1000.0),
        compression_sample_bytes: sample.len() as u64,
        top_bytes,
        blocks,
    })
}

/// The profile of a file as JSON (the envelope is the one of `core_error`).
pub fn profile_file_json(path: &Path, opts: &Options) -> Value {
    match profile_file(path, opts) {
        Ok(p) => {
            let mut v = serde_json::to_value(&p).unwrap_or_else(|_| json!({}));
            if let Some(o) = v.as_object_mut() {
                o.insert("ok".to_string(), json!(true));
                o.insert("engine".to_string(), json!("rust-core/core_entropy"));
            }
            v
        }
        Err(e) => e.to_json(),
    }
}

/// The share of two counts.
fn ratio_of(part: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        ((part as f64 / total as f64) * 10_000.0).round() / 10_000.0
    }
}

/// Rounds to four decimals (the precision of the prototype).
fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_entropia_de_un_bucle_es_cero() {
        assert_eq!(entropy_of(&[0u8; 4096]), 0.0);
    }

    #[test]
    fn la_entropia_de_un_alfabeto_es_ocho() {
        let data: Vec<u8> = (0..=255u8).cycle().take(256 * 8).collect();
        let e = entropy_of(&data);
        assert!((e - 8.0).abs() < 0.0001, "entropy was {e}");
    }

    #[test]
    fn la_clasificacion_cumple_los_umbrales_del_prototipo() {
        assert_eq!(classify(0.5), CATEGORY_PADDING);
        assert_eq!(classify(2.0), CATEGORY_POINTER_TABLE);
        assert_eq!(classify(5.2), CATEGORY_CODE);
        assert_eq!(classify(6.0), CATEGORY_GRAPHICS);
        assert_eq!(classify(7.5), CATEGORY_COMPRESSED);
    }

    #[test]
    fn el_chi_cuadrado_distingue_el_ruido_del_texto() {
        let noise: Vec<u8> = (0..=255u8).cycle().take(256 * 64).collect();
        let text = vec![b'A'; 16_384];
        assert!(looks_uniform(chi_square_uniformity(&noise)));
        assert!(!looks_uniform(chi_square_uniformity(&text)));
    }

    #[test]
    fn el_perfil_de_un_buffer_cuenta_los_bloques() {
        let data = vec![0x41u8; 4096];
        let p = profile_bytes(&data, &Options::with_block_size(1024));
        assert_eq!(p.blocks_total, 4);
        assert_eq!(p.bytes_scanned, 4096);
        assert_eq!(p.global_category, CATEGORY_PADDING);
        assert_eq!(p.categories[CATEGORY_PADDING], 4);
    }

    #[test]
    fn el_perfil_de_un_fichero_usa_el_tamano_real() {
        let dir = std::env::temp_dir().join(format!("md-entropia-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("datos.bin");
        let mut data = vec![0u8; 100_000];
        data.extend(std::iter::repeat(b'Z').take(60_000));
        std::fs::write(&path, &data).unwrap();
        let p = profile_file(&path, &Options::with_block_size(1024)).unwrap();
        assert_eq!(p.bytes_scanned, 160_000);
        assert!(p.blocks_total >= 156);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn un_fichero_que_no_existe_es_un_error_estructurado() {
        let e =
            profile_file(Path::new("/no/existe/este/fichero"), &Options::default()).unwrap_err();
        assert_eq!(e.code(), "not_found");
    }
}
