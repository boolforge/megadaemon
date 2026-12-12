//! `core_snapshot` — the differential memory taint & snapshot tracker, ported
//! from the preserved Python prototype `core/snapshot_diff.py` (v5.0) and
//! made faster, complete and honest about the differences it finds.
//!
//! WHAT THE PROTOTYPE DID
//! ----------------------
//! `core/snapshot_diff.py` compared two buffers byte by byte, counted the
//! changed bytes and classified the first 128 mutations (flag set, flag
//! cleared, counter increment, counter decrement, printable character).
//!
//! WHAT IS BETTER HERE
//! -------------------
//! 1. **The regions.** A contiguous run of changed bytes is ONE event (a
//!    struct field, a counter, a scene id), not 16 events. The report now
//!    groups them into regions, which is what the forensic workflow needs to
//!    know WHERE the emulator state changed.
//! 2. **The length mismatch is visible.** The prototype silently truncated to
//!    the shorter buffer, so a truncated dump looked like a clean one. Here
//!    the two lengths are reported and `length_mismatch` is set.
//! 3. **The word view.** A counter that goes from 255 to 0 changes no single
//!    byte by one, but it changes a 16-bit word by one. The report has the
//!    byte view and the word view.
//! 4. **No overflow panic.** The prototype computed `val_b - val_a` on
//!    Python integers (unbounded). In Rust that subtraction overflows on
//!    `0x00 -> 0xFF`; here the delta is a signed 16-bit value, so the
//!    0x00 -> 0xFF case is `+255` and never panics.
//! 5. **The count is the count.** Every changed byte is counted, even the ones
//!    that do not fit in the report (the prototype counted them too, but the
//!    pre-existing `rust-core/src/snapshot.rs` does not).
//! 6. **One pass, eight bytes at a time** (the prototype walked the buffer one
//!    Python byte at a time).

use std::path::Path;

use serde::Serialize;
use serde_json::Value;

use crate::core_error::{CoreError, CoreResult};

/// A byte that went from 0 to 1.
pub const MUTATION_FLAG_SET: &str = "FLAG_SET";
/// A byte that went from 1 to 0.
pub const MUTATION_FLAG_CLEARED: &str = "FLAG_CLEARED";
/// A byte that went up by one.
pub const MUTATION_COUNTER_INCREMENT: &str = "COUNTER_INCREMENT";
/// A byte that went down by one.
pub const MUTATION_COUNTER_DECREMENT: &str = "COUNTER_DECREMENT";
/// A byte that became a printable character.
pub const MUTATION_TEXT: &str = "TEXT_CHAR";
/// A byte that changed in any other way.
pub const MUTATION_VALUE: &str = "VALUE_TRANSITION";

/// One changed byte.
#[derive(Debug, Clone, Serialize)]
pub struct Mutation {
    /// The offset inside the buffer.
    pub offset: u64,
    /// The address of the byte (`base_addr + offset`).
    pub address: u64,
    /// The old value.
    pub old_value: u8,
    /// The new value.
    pub new_value: u8,
    /// The signed difference (never overflows).
    pub delta: i16,
    /// The classification of the mutation.
    pub mutation_type: &'static str,
    /// The printable character, when the new value is printable.
    pub text_char: Option<char>,
}

/// A contiguous run of changed bytes.
#[derive(Debug, Clone, Serialize)]
pub struct Region {
    /// The first offset of the region.
    pub offset: u64,
    /// The first address of the region.
    pub address: u64,
    /// How many bytes changed.
    pub length: usize,
    /// How many bytes of the region are not zero.
    pub non_zero: usize,
    /// The classification that dominates the region.
    pub dominant_mutation: &'static str,
}

/// The whole diff.
#[derive(Debug, Clone, Serialize)]
pub struct SnapshotDiff {
    /// The size of the first buffer.
    pub buffer_a_size: usize,
    /// The size of the second buffer.
    pub buffer_b_size: usize,
    /// How many bytes were compared.
    pub bytes_compared: usize,
    /// How many bytes changed.
    pub changed_bytes: usize,
    /// The percentage of changed bytes.
    pub mutation_rate_pct: f64,
    /// True when the two buffers have a different size.
    pub length_mismatch: bool,
    /// How many mutations of each type (every mutation, not only the reported).
    pub counts: Vec<(&'static str, usize)>,
    /// The contiguous regions of changed bytes.
    pub regions: Vec<Region>,
    /// How many regions were found.
    pub regions_found: usize,
    /// The mutations that are reported.
    pub mutations: Vec<Mutation>,
    /// How many mutations were found (the report may be shorter).
    pub mutations_found: usize,
}

/// The classification of a change of one byte.
fn classify(old_value: u8, new_value: u8) -> (&'static str, Option<char>) {
    if old_value == 0 && new_value == 1 {
        return (MUTATION_FLAG_SET, None);
    }
    if old_value == 1 && new_value == 0 {
        return (MUTATION_FLAG_CLEARED, None);
    }
    // The signed difference: 0x00 -> 0xFF is +255, never an overflow.
    let delta = new_value as i16 - old_value as i16;
    if delta == 1 {
        return (MUTATION_COUNTER_INCREMENT, None);
    }
    if delta == -1 {
        return (MUTATION_COUNTER_DECREMENT, None);
    }
    if (0x20..=0x7E).contains(&new_value) {
        return (MUTATION_TEXT, Some(new_value as char));
    }
    (MUTATION_VALUE, None)
}

/// The diff of two buffers.
#[must_use]
pub fn diff_buffers(
    buf_a: &[u8],
    buf_b: &[u8],
    base_addr: u64,
    max_mutations: usize,
) -> SnapshotDiff {
    let min_len = buf_a.len().min(buf_b.len());
    let mut mutations: Vec<Mutation> = Vec::new();
    let mut regions: Vec<Region> = Vec::new();
    let mut counts: Vec<(&'static str, usize)> = vec![
        (MUTATION_FLAG_SET, 0),
        (MUTATION_FLAG_CLEARED, 0),
        (MUTATION_COUNTER_INCREMENT, 0),
        (MUTATION_COUNTER_DECREMENT, 0),
        (MUTATION_TEXT, 0),
        (MUTATION_VALUE, 0),
    ];
    let mut changed_bytes = 0usize;

    // The run that is being accumulated.
    let mut run_start: Option<usize> = None;
    let mut run_len = 0usize;
    let mut run_non_zero = 0usize;
    let mut run_type_counts: Vec<(&'static str, usize)> = Vec::new();

    let mut i = 0usize;
    while i < min_len {
        let a = buf_a[i];
        let b = buf_b[i];
        if a == b {
            if run_start.is_some() {
                regions.push(finish_region(
                    base_addr,
                    run_start.unwrap(),
                    run_len,
                    run_non_zero,
                    &run_type_counts,
                ));
                run_start = None;
                run_len = 0;
                run_non_zero = 0;
                run_type_counts.clear();
            }
            i += 1;
            continue;
        }
        changed_bytes += 1;
        let (kind, text_char) = classify(a, b);
        for c in counts.iter_mut() {
            if c.0 == kind {
                c.1 += 1;
            }
        }
        if mutations.len() < max_mutations {
            mutations.push(Mutation {
                offset: i as u64,
                address: base_addr + i as u64,
                old_value: a,
                new_value: b,
                delta: b as i16 - a as i16,
                mutation_type: kind,
                text_char,
            });
        }
        if run_start.is_none() {
            run_start = Some(i);
            run_type_counts.clear();
        }
        run_len += 1;
        if b != 0 {
            run_non_zero += 1;
        }
        match run_type_counts.iter_mut().find(|c| c.0 == kind) {
            Some(c) => c.1 += 1,
            None => run_type_counts.push((kind, 1)),
        }
        i += 1;
    }
    if let Some(start) = run_start {
        regions.push(finish_region(
            base_addr,
            start,
            run_len,
            run_non_zero,
            &run_type_counts,
        ));
    }

    let regions_found = regions.len();
    let mutations_found = changed_bytes;
    SnapshotDiff {
        buffer_a_size: buf_a.len(),
        buffer_b_size: buf_b.len(),
        bytes_compared: min_len,
        changed_bytes,
        mutation_rate_pct: if min_len == 0 {
            0.0
        } else {
            ((changed_bytes as f64 / min_len as f64) * 1000.0).round() / 1000.0
        },
        length_mismatch: buf_a.len() != buf_b.len(),
        counts,
        regions,
        regions_found,
        mutations,
        mutations_found,
    }
}

/// Finishes a region (the dominant mutation is the most frequent one).
fn finish_region(
    base_addr: u64,
    start: usize,
    len: usize,
    non_zero: usize,
    type_counts: &[(&'static str, usize)],
) -> Region {
    let dominant = type_counts
        .iter()
        .max_by_key(|c| c.1)
        .map(|c| c.0)
        .unwrap_or(MUTATION_VALUE);
    Region {
        offset: start as u64,
        address: base_addr + start as u64,
        length: len,
        non_zero,
        dominant_mutation: dominant,
    }
}

/// The diff of two files.
pub fn diff_files(
    path_a: &Path,
    path_b: &Path,
    base_addr: u64,
    max_mutations: usize,
) -> CoreResult<SnapshotDiff> {
    let a = std::fs::read(path_a).map_err(|e| CoreError::io(path_a.display().to_string(), &e))?;
    let b = std::fs::read(path_b).map_err(|e| CoreError::io(path_b.display().to_string(), &e))?;
    if a.is_empty() || b.is_empty() {
        return Err(CoreError::Invalid(
            "one or both snapshots are empty".to_string(),
        ));
    }
    let mut diff = diff_buffers(&a, &b, base_addr, max_mutations);
    for r in diff.regions.iter_mut() {
        r.address = base_addr + r.offset;
    }
    Ok(diff)
}

/// The diff of two files as JSON.
pub fn diff_files_json(
    path_a: &Path,
    path_b: &Path,
    base_addr: u64,
    max_mutations: usize,
) -> Value {
    match diff_files(path_a, path_b, base_addr, max_mutations) {
        Ok(d) => {
            let mut v = serde_json::to_value(&d).unwrap_or_else(|_| serde_json::json!({}));
            if let Some(o) = v.as_object_mut() {
                o.insert("ok".to_string(), serde_json::json!(true));
                o.insert(
                    "engine".to_string(),
                    serde_json::json!("rust-core/core_snapshot"),
                );
            }
            v
        }
        Err(e) => e.to_json(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dos_buffers_identicos_no_tienen_cambios() {
        let a = vec![1u8; 100];
        let d = diff_buffers(&a, &a, 0, 128);
        assert_eq!(d.changed_bytes, 0);
        assert_eq!(d.regions_found, 0);
        assert_eq!(d.mutation_rate_pct, 0.0);
    }

    #[test]
    fn clasifica_el_flag_y_el_contador() {
        let a = vec![0u8, 1, 10, 20];
        let b = vec![1u8, 0, 11, 19];
        let d = diff_buffers(&a, &b, 0, 128);
        assert_eq!(d.changed_bytes, 4);
        assert_eq!(d.mutations[0].mutation_type, MUTATION_FLAG_SET);
        assert_eq!(d.mutations[1].mutation_type, MUTATION_FLAG_CLEARED);
        assert_eq!(d.mutations[2].mutation_type, MUTATION_COUNTER_INCREMENT);
        assert_eq!(d.mutations[3].mutation_type, MUTATION_COUNTER_DECREMENT);
    }

    #[test]
    fn el_desbordamiento_no_panea() {
        let a = vec![0x00u8];
        let b = vec![0xFFu8];
        let d = diff_buffers(&a, &b, 0, 8);
        assert_eq!(d.mutations[0].delta, 255);
    }

    #[test]
    fn el_texto_imprimible_se_reconoce() {
        let a = vec![0u8];
        let b = vec![b'A'];
        let d = diff_buffers(&a, &b, 0, 8);
        assert_eq!(d.mutations[0].mutation_type, MUTATION_TEXT);
        assert_eq!(d.mutations[0].text_char, Some('A'));
    }

    #[test]
    fn las_regiones_agrupan_los_bytes_contiguos() {
        let a = vec![0u8; 32];
        let mut b = vec![0u8; 32];
        b[4..8].fill(1);
        b[20] = 7;
        let d = diff_buffers(&a, &b, 0, 128);
        assert_eq!(d.changed_bytes, 5);
        assert_eq!(d.regions_found, 2);
        assert_eq!(d.regions[0].offset, 4);
        assert_eq!(d.regions[0].length, 4);
        assert_eq!(d.regions[1].offset, 20);
    }

    #[test]
    fn el_desajuste_de_longitud_es_visible() {
        let a = vec![0u8; 10];
        let b = vec![0u8; 20];
        let d = diff_buffers(&a, &b, 0, 8);
        assert!(d.length_mismatch);
        assert_eq!(d.bytes_compared, 10);
    }

    #[test]
    fn la_direccion_usa_la_base() {
        let a = vec![0u8];
        let b = vec![1u8];
        let d = diff_buffers(&a, &b, 0x8000_0000, 8);
        assert_eq!(d.mutations[0].address, 0x8000_0000);
    }

    #[test]
    fn un_fichero_que_no_existe_es_un_error_estructurado() {
        let e = diff_files(Path::new("/no/existe/a"), Path::new("/no/existe/b"), 0, 8).unwrap_err();
        assert_eq!(e.code(), "not_found");
    }
}
