//! The names of the entries of a ZIP (`zip` 9).
//!
//! MEASURED (2026-12-08): `zip` 9 returns the name of an entry as a `Result`:
//! it fails when the name is **not valid UTF-8** and it contains a byte that
//! CP437 does not define (`0x81, 0x8D, 0x8F, 0x90, 0x9D`).  `zip` 2 mapped
//! EVERY byte to a character, so it always returned a (garbled) name and the
//! entry was analyzed with it.
//!
//! The policy of the house: an entry whose name cannot be decoded is SKIPPED
//! (an entry without a name cannot be classified by name) and the failure is
//! reported by the callers that have a channel for it.  This module is the ONE
//! place where that policy is written.

use std::io::{Read, Seek};

use zip::read::{ZipArchive, ZipFile};
use zip::result::ZipError;

/// The name of an entry, owned.
///
/// `Err` when the name cannot be decoded (see the module).
pub fn entry_name<R: Read + ?Sized>(entry: &ZipFile<'_, R>) -> Result<String, ZipError> {
    entry.name().map(|n| n.into_owned())
}

/// The name of every entry of the archive.
///
/// The entries whose name cannot be decoded are `Err`: the caller decides
/// what to do with them (skip them, or report them).
pub fn entry_names<R: Read + Seek>(archive: &ZipArchive<R>) -> Vec<Result<String, ZipError>> {
    archive
        .file_names()
        .map(|n| n.map(|n| n.into_owned()))
        .collect()
}

/// The names of the entries that CAN be decoded (the unreadable ones are
/// dropped).
pub fn decoded_names<R: Read + Seek>(archive: &ZipArchive<R>) -> Vec<String> {
    entry_names(archive)
        .into_iter()
        .filter_map(|n| n.ok())
        .collect()
}
