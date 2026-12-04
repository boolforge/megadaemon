//! Citations with a digest: every claim of the self-improvement engine points
//! at the file and the line it comes from, with the revision it was computed
//! against. If the revision no longer matches, the citation is NOT served.
//!
//! ORIGIN (reverse-engineering campaign, band 3):
//! `nosliwhtes/ozark-wayfinder-mcp`, `src/tools.rs` — `open_passage`,
//! `digest_of`, `references`.
//! DESTINATION: `rust-core/src/agent_mejora.rs`.
//!
//! IMPORTANT WARNING: THAT REPO **HAS NO LICENSE FILE**. There is no
//! copyright clearance, so **there is no permission to copy** and this is NOT
//! a copy: it is a **REIMPLEMENTATION** of the idea (200-400 lines per idea),
//! written for the daemon with its conventions. The idea that is transplanted
//! is:
//!
//! * a citation is `path:start-end` (plus the Markdown section covering it);
//! * the citation carries the REVISION of the file it was read at (a digest);
//! * if a revision is expected and the current one is not the same, the
//!   citation is STALE and is not served: the engine claims nothing about a
//!   file that has changed;
//! * the passage is cut by lines, with a size cap, and it is reported
//!   honestly when it cannot be (empty, out of range, too large).
//!
//! The revision is computed by the daemon (`self_update::sha256_hex`); this
//! module only COMPARES it, which is where the decision lives.
//!
//! THIS MODULE DOES NOT EDIT `agent_mejora.rs`: it is a piece of its own; the
//! shared module calls it.

/// Cap of bytes in a passage (above it, it is not served).
pub const MAX_PASSAGE_BYTES: usize = 16_000;

/// A citation to a file: path and line range (1-based, both ends included).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Citation {
    /// Path of the file, as it is cited.
    pub path: String,
    /// First cited line (1-based).
    pub start: u64,
    /// Last cited line (1-based, included).
    pub end: u64,
}

impl Citation {
    /// The citation in text: `path:start-end`.
    pub fn text(&self) -> String {
        format!("{}:{}-{}", self.path, self.start, self.end)
    }
}

/// Why a passage cannot be served.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassageStatus {
    /// The passage is served and its revision matches.
    Verified,
    /// The revision is not the one that was expected: the file changed.
    Stale,
    /// The requested line is past the end of the file.
    OutOfRange,
    /// The passage has no content.
    Empty,
    /// The passage is too large to be served at once.
    TooLarge,
}

/// What is handed over when the citation is valid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    /// The citation, already formatted.
    pub citation: Citation,
    /// The content of the passage.
    pub content: String,
    /// Markdown section covering the passage (line and text), if there is one.
    pub section: Option<(usize, String)>,
}

/// Extracts the passage that starts at `start` and has `count` lines.
///
/// Returns the content and the real lines (1-based, inclusive).
pub fn extract_passage(
    lines: &[&str],
    start: u64,
    count: u64,
) -> Result<(String, u64, u64), PassageStatus> {
    if lines.is_empty() {
        return Err(PassageStatus::Empty);
    }
    if start == 0 || start > lines.len() as u64 {
        return Err(PassageStatus::OutOfRange);
    }
    let start_index = (start - 1) as usize;
    let end = start_index.saturating_add(count as usize).min(lines.len());
    let content = lines[start_index..end].join("\n");
    if content.trim().is_empty() {
        return Err(PassageStatus::Empty);
    }
    if content.len() > MAX_PASSAGE_BYTES {
        return Err(PassageStatus::TooLarge);
    }
    Ok((content, start, end as u64))
}

/// Is the expected revision the one the file has now?
///
/// If no specific revision is expected, the current one is accepted: the
/// caller did not ask for an immutability guarantee.
pub fn revision_matches(expected: Option<&str>, actual: &str) -> bool {
    match expected {
        None => true,
        Some(value) => value == actual,
    }
}

/// The Markdown section (heading) that covers the line `before`.
///
/// Returns the line (1-based) and the text of the heading.
pub fn section_above(lines: &[&str], before: usize) -> Option<(usize, String)> {
    let mut found: Option<(usize, String)> = None;
    for (index, line) in lines.iter().enumerate() {
        if index >= before {
            break;
        }
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            let level = trimmed.chars().take_while(|c| *c == '#').count();
            if (1..=6).contains(&level) {
                found = Some((index + 1, trimmed.trim().to_string()));
            }
        }
    }
    found
}

/// Reviews a citation end to end.
///
/// `lines` are the lines of the file ALREADY READ, `current_revision` its
/// digest and `expected_revision` the one that was expected (if any).
pub fn review(
    path: &str,
    lines: &[&str],
    start: u64,
    count: u64,
    expected_revision: Option<&str>,
    current_revision: &str,
) -> Result<Verdict, PassageStatus> {
    if !revision_matches(expected_revision, current_revision) {
        return Err(PassageStatus::Stale);
    }
    let (content, real_start, real_end) = extract_passage(lines, start, count)?;
    let section = section_above(lines, (real_start - 1) as usize);
    Ok(Verdict {
        citation: Citation {
            path: path.to_string(),
            start: real_start,
            end: real_end,
        },
        content,
        section,
    })
}

/// Short revision of a content (64-bit FNV-1a, in hexadecimal).
///
/// It is a COMPARISON revision, not a cryptographic one: it serves to detect
/// that a file changed between two reads. For the cryptographic guarantee, the
/// daemon passes `self_update::sha256_hex`.
pub fn content_revision(content: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in content {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &[&str] = &[
        "# Title",
        "intro text",
        "## Subtitle",
        "line with code",
        "another line",
    ];

    #[test]
    fn the_citation_is_formed_with_path_and_range() {
        let citation = Citation {
            path: "notes/a.md".to_string(),
            start: 3,
            end: 4,
        };
        assert_eq!(citation.text(), "notes/a.md:3-4");
    }

    #[test]
    fn the_passage_comes_out_of_the_requested_range() {
        let (content, start, end) = extract_passage(FILE, 4, 2).expect("passage");
        assert_eq!(content, "line with code\nanother line");
        assert_eq!(start, 4);
        assert_eq!(end, 5);
    }

    #[test]
    fn out_of_range_and_empty_are_reported() {
        assert_eq!(extract_passage(FILE, 99, 2), Err(PassageStatus::OutOfRange));
        assert_eq!(extract_passage(FILE, 0, 2), Err(PassageStatus::OutOfRange));
        assert_eq!(extract_passage(&[], 1, 2), Err(PassageStatus::Empty));
        assert_eq!(extract_passage(&["   "], 1, 1), Err(PassageStatus::Empty));
    }

    #[test]
    fn a_huge_passage_is_not_served() {
        let huge = "x".repeat(MAX_PASSAGE_BYTES + 1);
        assert_eq!(
            extract_passage(&[&huge], 1, 1),
            Err(PassageStatus::TooLarge)
        );
    }

    #[test]
    fn the_expected_revision_decides_if_the_citation_still_holds() {
        assert!(revision_matches(Some("abc"), "abc"));
        assert!(!revision_matches(Some("abc"), "abd"));
        assert!(revision_matches(None, "anything"));
    }

    #[test]
    fn a_stale_citation_is_not_served() {
        let result = review("notes/a.md", FILE, 4, 1, Some("old"), "new");
        assert_eq!(result, Err(PassageStatus::Stale));
    }

    #[test]
    fn a_verified_citation_carries_the_section_that_covers_it() {
        let verdict = review("notes/a.md", FILE, 4, 1, None, "rev").expect("verdict");
        assert_eq!(verdict.citation.text(), "notes/a.md:4-4");
        assert_eq!(verdict.content, "line with code");
        assert_eq!(verdict.section, Some((3, "## Subtitle".to_string())));
    }

    #[test]
    fn the_short_revision_changes_when_the_content_changes() {
        assert_eq!(content_revision(b"hello"), content_revision(b"hello"));
        assert_ne!(content_revision(b"hello"), content_revision(b"hellp"));
        assert_eq!(content_revision(b"hello").len(), 16);
    }
}
