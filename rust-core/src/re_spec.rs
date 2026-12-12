//! `re_spec` — the LTO-Decomp architecture specification as a STRUCTURAL model.
//!
//! WHY (this lane)
//! ---------------
//! The distribution package `lto-decomp/` (v3.4) shipped SIX Python checks that
//! SCRAPED the text of the specification with regular expressions
//! (`align.py`, `badges.py`, `conformal.py`, `lint_spec.py`, `overlap.py`,
//! `polarity.py`) and a `verify/checks_output.md` that was a CAPTURED file:
//! the daemon could not run them, the CI could not gate on them, and an agent
//! could not consume them.
//!
//! WHAT THIS MODULE IS
//! -------------------
//! A MODEL of the specification: numbered sections, tables, fenced blocks, the
//! badge grammar, the badges, the obligations, the verification ledger and the
//! architecture profile.  The checks of `re_checks` run against that model and not
//! against the raw text, so a reworded sentence does not break them and a moved
//! section does not hide a dangling reference.
//!
//! PROVENANCE
//! ----------
//! Ported from `lto-decomp/tools/*.py` (the preserved prototype).  Nothing of the
//! prototype is deleted: it stays in `lto-decomp/` as the historical reference.
//!
//! The British-spelling list of the linter is the canonical table of the
//! repository (`megadaemon_gates::lang::BRITANICOS`), so the specification check
//! and the language gate agree by construction.

use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;

// ========================================================================= //
// 1) THE MODEL
// ========================================================================= //

/// How serious a finding is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

/// The outcome of one check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Pass,
    Fail,
    Skipped,
}

/// The kind of a heading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum HeadingKind {
    /// A numbered section (`6.7`).
    Number,
    /// An appendix (`E.4`).
    Appendix,
    /// A heading without a number.
    Plain,
}

/// One heading of the specification with its body.
#[derive(Debug, Clone, Serialize)]
pub struct Section {
    /// The identifier: `6.7` for a numbered section, `E.4` for an appendix.
    pub id: String,
    /// The text of the heading after the identifier.
    pub title: String,
    /// The level of the heading (`##` is 2).
    pub level: usize,
    /// The kind of the heading.
    pub kind: HeadingKind,
    /// The first line of the heading (1 based).
    pub start_line: usize,
    /// The last line of the body (1 based).
    pub end_line: usize,
    /// The body of the section, without the heading.
    pub body: Vec<String>,
}

impl Section {
    /// The body of the section as one string.
    pub fn body_text(&self) -> String {
        self.body.join("\n")
    }

    /// Whether the body of the section holds that text.
    pub fn contains(&self, needle: &str) -> bool {
        self.body_text().contains(needle)
    }
}

/// One markdown table.
#[derive(Debug, Clone, Serialize)]
pub struct Table {
    /// The identifier of the section that holds the table.
    pub section: String,
    /// The header cells.
    pub header: Vec<String>,
    /// The rows, each one with the same number of cells as the header.
    pub rows: Vec<Vec<String>>,
    /// The first line of the table (1 based).
    pub start_line: usize,
    /// The number of columns.
    pub columns: usize,
}

impl Table {
    /// The index of a column by its header name (case insensitive).
    pub fn column_index(&self, name: &str) -> Option<usize> {
        self.header
            .iter()
            .position(|h| h.trim().eq_ignore_ascii_case(name))
    }

    /// A cell of a row, addressed by the header name.
    pub fn cell(&self, row: usize, name: &str) -> Option<&str> {
        let idx = self.column_index(name)?;
        self.rows.get(row)?.get(idx).map(|s| s.as_str())
    }
}

/// One fenced code block.
#[derive(Debug, Clone, Serialize)]
pub struct CodeBlock {
    /// The language of the fence (`text`, `json`, `rust`, `python`, `bash`).
    pub lang: String,
    /// The body of the block.
    pub body: String,
    /// The first line of the block (1 based).
    pub start_line: usize,
    /// The last line of the block (1 based).
    pub end_line: usize,
}

/// One production of the badge grammar (section 10.1).
#[derive(Debug, Clone, Serialize)]
pub struct Production {
    /// The name of the non terminal.
    pub name: String,
    /// The right hand side of the production.
    pub rhs: String,
    /// The line of the production (1 based).
    pub line: usize,
}

/// One provenance badge example (section 10.3).
#[derive(Debug, Clone, Serialize)]
pub struct Badge {
    /// The digest that the badge claims.
    pub claimed_sha256: String,
    /// The plain text whose digest the badge claims.
    pub plaintext: String,
    /// The line of the badge (1 based).
    pub line: usize,
    /// The track of the badge.
    pub track: String,
    /// The formal verdict of the badge.
    pub formal: String,
    /// The guarantee class of the badge.
    pub guarantee: String,
    /// The SMT logics of the badge.
    pub smt: Vec<String>,
}

/// One implementation obligation (section 15.1).
#[derive(Debug, Clone, Serialize)]
pub struct Obligation {
    /// The identifier: `O-1` .. `O-8`.
    pub id: String,
    /// The title of the obligation.
    pub title: String,
    /// The priority: `P0`, `P1` or `P2`.
    pub priority: String,
    /// The acceptance criteria, as one cell.
    pub acceptance: String,
    /// The evidence artifact, as one cell.
    pub evidence: String,
    /// The line of the row (1 based).
    pub line: usize,
}

/// The whole model of the specification.
#[derive(Debug, Clone, Default, Serialize)]
pub struct SpecModel {
    /// The version of the package (`3.4`).
    pub version: String,
    /// The headings with their bodies.
    pub sections: Vec<Section>,
    /// The tables.
    pub tables: Vec<Table>,
    /// The fenced code blocks.
    pub code_blocks: Vec<CodeBlock>,
    /// The productions of the badge grammar.
    pub productions: Vec<Production>,
    /// The badges of section 10.3.
    pub badges: Vec<Badge>,
    /// The obligations of section 15.1.
    pub obligations: Vec<Obligation>,
    /// The identifiers of the verification ledger, in order.
    pub ledger_ids: Vec<String>,
    /// The identifiers of the pre-registered hypotheses, in order.
    pub hypotheses: Vec<String>,
    /// The guarantee classes of the badge grammar.
    pub guarantee_classes: Vec<String>,
    /// The absolute set of the soundness rule 1 (section 10.2).
    pub absolute_set_rule1: Vec<String>,
    /// The absolute set of the closure lemma (section 15.2).
    pub absolute_set_lemma: Vec<String>,
    /// The parameters of the architecture profile (section 20.1).
    pub arch_profile_params: Vec<String>,
    /// The fields of the `ArchProfile` struct of the reference implementation.
    pub arch_profile_fields: Vec<String>,
    /// The layers of the cascade table (section 6.7).
    pub cascade_layers: Vec<String>,
}

impl SpecModel {
    /// The section with that identifier.
    pub fn section(&self, id: &str) -> Option<&Section> {
        self.sections.iter().find(|s| s.id == id)
    }

    /// The table of a section whose header holds that column.
    pub fn table_with_column(&self, section: &str, column: &str) -> Option<&Table> {
        self.tables
            .iter()
            .find(|t| t.section == section && t.column_index(column).is_some())
    }

    /// The code blocks of one language.
    pub fn blocks<'a>(&'a self, lang: &'a str) -> impl Iterator<Item = &'a CodeBlock> + 'a {
        self.code_blocks.iter().filter(move |b| b.lang == lang)
    }
}

// ========================================================================= //
// 2) THE PARSER
// ========================================================================= //

/// The level of a heading and its text, if the line is a heading.
fn heading(line: &str) -> Option<(usize, String)> {
    let trimmed = line.trim_start();
    if !trimmed.starts_with('#') {
        return None;
    }
    let level = trimmed.chars().take_while(|c| *c == '#').count();
    if level == 0 || level > 6 {
        return None;
    }
    let text = trimmed[level..].trim().to_string();
    if text.is_empty() {
        return None;
    }
    Some((level, text))
}

/// The identifier of a heading and its title.
fn heading_id(title: &str) -> (HeadingKind, String, String) {
    if let Some(rest) = title.strip_prefix("Appendix ") {
        let mut it = rest.splitn(2, char::is_whitespace);
        let id = it
            .next()
            .unwrap_or("")
            .trim()
            .trim_end_matches('.')
            .to_string();
        let text = it.next().unwrap_or("").trim().to_string();
        return (HeadingKind::Appendix, id, text);
    }
    if let Some((id, text)) = split_letter_id(title) {
        return (HeadingKind::Appendix, id, text);
    }
    if let Some((id, text)) = split_num_id(title) {
        return (HeadingKind::Number, id, text);
    }
    (HeadingKind::Plain, String::new(), title.to_string())
}

/// Splits `6.7 Cascade` into `6.7` and `Cascade`.
fn split_num_id(title: &str) -> Option<(String, String)> {
    let t = title.trim_start();
    let bytes = t.as_bytes();
    let mut id = String::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if c.is_ascii_digit() {
            id.push(c);
            i += 1;
        } else if c == '.' && !id.is_empty() && !id.ends_with('.') {
            let next = bytes.get(i + 1).map(|b| *b as char);
            match next {
                Some(d) if d.is_ascii_digit() => {
                    id.push('.');
                    i += 1;
                }
                _ => break,
            }
        } else {
            break;
        }
    }
    if id.is_empty() {
        return None;
    }
    let rest = t[id.len()..].trim().trim_start_matches(['.', ' ']).trim();
    Some((id, rest.to_string()))
}

/// Splits `E.4 Verification Ledger` into `E.4` and the title.
fn split_letter_id(title: &str) -> Option<(String, String)> {
    let t = title.trim_start();
    let mut it = t.char_indices();
    let (_, first) = it.next()?;
    if !first.is_ascii_uppercase() {
        return None;
    }
    let (_, dot) = it.next()?;
    if dot != '.' {
        return None;
    }
    let rest = &t[first.len_utf8() + 1..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    let tail = rest[digits.len()..]
        .trim()
        .trim_start_matches(['.', ' '])
        .trim();
    Some((format!("{}.{}", first, digits), tail.to_string()))
}

/// The cells of a table row, honoring the escaped pipe.
fn table_cells(line: &str) -> Vec<String> {
    let trimmed = line.trim();
    let inner = match trimmed.strip_prefix('|') {
        Some(rest) => match rest.strip_suffix('|') {
            Some(r) => r,
            None => rest,
        },
        None => trimmed,
    };
    let mut cells = Vec::new();
    let mut current = String::new();
    let mut escaped = false;
    for c in inner.chars() {
        if escaped {
            if c != '|' {
                current.push('\\');
            }
            current.push(c);
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == '|' {
            cells.push(current.trim().to_string());
            current = String::new();
        } else {
            current.push(c);
        }
    }
    cells.push(current.trim().to_string());
    cells
}

/// Whether a line is the separator of a table.
fn is_separator(line: &str) -> bool {
    let t = line.trim();
    if !t.starts_with('|') {
        return false;
    }
    let cells = table_cells(t);
    !cells.is_empty()
        && cells
            .iter()
            .all(|c| !c.is_empty() && c.chars().all(|ch| matches!(ch, '-' | ':' | ' ')))
}

/// The quoted alternatives of a production.
fn quoted_alternatives(rhs: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    for c in rhs.chars() {
        if c == '"' {
            if in_quotes {
                out.push(std::mem::take(&mut current));
            }
            in_quotes = !in_quotes;
        } else if in_quotes {
            current.push(c);
        }
    }
    out
}

/// The non terminals that a production uses on its right hand side.
pub fn used_nonterminals(rhs: &str) -> Vec<String> {
    let mut stripped = String::new();
    let mut in_quotes = false;
    for c in rhs.chars() {
        if c == '"' {
            in_quotes = !in_quotes;
            continue;
        }
        if !in_quotes {
            stripped.push(c);
        }
    }
    let mut out = Vec::new();
    let mut current = String::new();
    let push = |current: &mut String, out: &mut Vec<String>| {
        if !current.is_empty() && current.starts_with(|c: char| c.is_ascii_alphabetic()) {
            out.push(std::mem::take(current));
        } else {
            current.clear();
        }
    };
    for c in stripped.chars() {
        if c.is_alphanumeric() || c == '_' || c == '-' {
            current.push(c);
        } else {
            push(&mut current, &mut out);
        }
    }
    push(&mut current, &mut out);
    out
}

/// Parses the specification into its model.
pub fn parse_spec(text: &str) -> SpecModel {
    let lines: Vec<&str> = text.lines().collect();
    let mut model = SpecModel::default();
    model.version = detect_version(text);

    // 1) The fenced blocks and the headings.
    let mut blocks: Vec<CodeBlock> = Vec::new();
    let mut heads: Vec<(usize, usize, String)> = Vec::new();
    let mut fence: Option<(String, usize)> = None;
    for (idx, line) in lines.iter().enumerate() {
        match &fence {
            Some((_, body_start)) => {
                if line.trim_start().starts_with("```") {
                    let lang = fence.as_ref().map(|(l, _)| l.clone()).unwrap_or_default();
                    let body = lines[*body_start..idx].join("\n");
                    blocks.push(CodeBlock {
                        lang,
                        body,
                        start_line: *body_start,
                        end_line: idx + 1,
                    });
                    fence = None;
                }
            }
            None => {
                if line.trim_start().starts_with("```") {
                    let lang = line.trim_start().trim_start_matches('`').trim().to_string();
                    fence = Some((lang, idx + 1));
                } else if let Some((level, title)) = heading(line) {
                    heads.push((level, idx + 1, title));
                }
            }
        }
    }
    model.code_blocks = blocks;

    // 2) The sections: the body of a heading ends at the next heading of the
    //    same level or deeper.
    for (pos, (level, line, title)) in heads.iter().enumerate() {
        let (kind, id, text) = heading_id(title);
        let mut end = lines.len();
        for (level2, line2, _) in heads.iter().skip(pos + 1) {
            if *level2 <= *level {
                end = line2.saturating_sub(1);
                break;
            }
        }
        let body: Vec<String> = lines[*line..end.min(lines.len())]
            .iter()
            .map(|l| l.to_string())
            .collect();
        model.sections.push(Section {
            id,
            title: text,
            level: *level,
            kind,
            start_line: *line,
            end_line: end,
            body,
        });
    }

    // 3) The tables: a row followed by a separator opens a table.
    let mut idx = 0usize;
    while idx < lines.len() {
        let line = lines[idx];
        if line.trim_start().starts_with('|')
            && idx + 1 < lines.len()
            && is_separator(lines[idx + 1])
        {
            let header = table_cells(line);
            let columns = header.len();
            let section = model
                .sections
                .iter()
                .filter(|s| s.start_line <= idx + 1)
                .max_by_key(|s| s.start_line)
                .map(|s| s.id.clone())
                .unwrap_or_default();
            let mut rows = Vec::new();
            let mut j = idx + 2;
            while j < lines.len() && lines[j].trim_start().starts_with('|') {
                rows.push(table_cells(lines[j]));
                j += 1;
            }
            model.tables.push(Table {
                section,
                header,
                rows,
                start_line: idx + 1,
                columns,
            });
            idx = j;
        } else {
            idx += 1;
        }
    }

    // 4) The badge grammar: the productions of the section 10.1 block.
    if let Some(block) = model
        .code_blocks
        .iter()
        .find(|b| b.lang == "text" && b.body.contains("guarantee-class"))
    {
        for (n, line) in block.body.lines().enumerate() {
            let l = line.trim();
            if l.is_empty() || l.starts_with('#') {
                continue;
            }
            let Some((name, rhs)) = l.split_once('=') else {
                continue;
            };
            let name = name.trim();
            if name.is_empty()
                || !name
                    .chars()
                    .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
            {
                continue;
            }
            model.productions.push(Production {
                name: name.to_string(),
                rhs: rhs.trim().to_string(),
                line: block.start_line + n + 1,
            });
        }
    }

    // 5) The guarantee classes: the alternatives of the guarantee-class production.
    if let Some(prod) = model
        .productions
        .iter()
        .find(|p| p.name == "guarantee-class")
    {
        model.guarantee_classes = quoted_alternatives(&prod.rhs);
    }

    // 6) The badges of the section 10.3: the digest that every badge claims
    //    and the plain text that the prose of the section names.
    if let Some(section) = model.section("10.3").cloned() {
        let mut claimed: Vec<(String, usize)> = Vec::new();
        for (n, line) in section.body.iter().enumerate() {
            if let Some(pos) = line.find("[CIRX-SHA256: ") {
                let rest = &line[pos + "[CIRX-SHA256: ".len()..];
                if let Some(end) = rest.find(']') {
                    let digest = rest[..end].trim().to_string();
                    if digest.len() == 64 && digest.chars().all(|c| c.is_ascii_hexdigit()) {
                        claimed.push((digest, section.start_line + n));
                    }
                }
            }
        }
        let mut plains: Vec<String> = Vec::new();
        for line in &section.body {
            let mut rest = line.as_str();
            while let Some(open) = rest.find('`') {
                let after = &rest[open + 1..];
                if let Some(close) = after.find('`') {
                    let word = &after[..close];
                    if word.starts_with("example-cirx-") {
                        plains.push(word.to_string());
                    }
                    rest = &after[close + 1..];
                } else {
                    break;
                }
            }
        }
        let track = field_of(&section, "Track").unwrap_or_default();
        let formal = field_of(&section, "Formal").unwrap_or_default();
        let guarantee = field_of(&section, "Guarantee").unwrap_or_default();
        let smt: Vec<String> = field_of(&section, "SMT")
            .map(|v| {
                v.trim_matches(|c| c == '{' || c == '}')
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        for (idx, (digest, line)) in claimed.iter().enumerate() {
            model.badges.push(Badge {
                claimed_sha256: digest.clone(),
                plaintext: plains.get(idx).cloned().unwrap_or_default(),
                line: *line,
                track: track.clone(),
                formal: formal.clone(),
                guarantee: guarantee.clone(),
                smt: smt.clone(),
            });
        }
    }

    // 7) The obligations of the section 15.1.
    if let Some(table) = model
        .tables
        .iter()
        .find(|t| t.section == "15.1" && t.column_index("ID").is_some())
    {
        let id_col = table.column_index("ID").unwrap_or(0);
        let title_col = table.column_index("Obligation").unwrap_or(1);
        let prio_col = table.column_index("Priority").unwrap_or(2);
        let acc_col = table
            .column_index("Acceptance Criteria (must all hold)")
            .or_else(|| table.column_index("Acceptance Criteria"))
            .unwrap_or(3);
        let ev_col = table
            .column_index("Evidence Artifact")
            .or_else(|| table.column_index("Evidence"))
            .unwrap_or(4);
        for row in &table.rows {
            let id = row.get(id_col).cloned().unwrap_or_default();
            if !id.starts_with("O-") {
                continue;
            }
            model.obligations.push(Obligation {
                id,
                title: row.get(title_col).cloned().unwrap_or_default(),
                priority: row.get(prio_col).cloned().unwrap_or_default(),
                acceptance: row.get(acc_col).cloned().unwrap_or_default(),
                evidence: row.get(ev_col).cloned().unwrap_or_default(),
                line: table.start_line,
            });
        }
    }

    // 8) The ledger identifiers and the hypotheses, in the order of the source.
    for line in lines.iter() {
        let t = line.trim();
        let Some(rest) = t.strip_prefix("| ") else {
            continue;
        };
        let first = rest.split('|').next().unwrap_or("").trim();
        let id: String = first
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '-')
            .collect();
        let is_ledger = id.len() > 2
            && (id.starts_with('V') || id.starts_with('L'))
            && id.as_bytes()[1] == b'-'
            && id[2..].chars().all(|c| c.is_ascii_digit());
        if is_ledger && !model.ledger_ids.contains(&id) {
            model.ledger_ids.push(id);
        }
        if first.starts_with("H-") {
            let id: String = first
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '\'' || *c == '\u{2032}')
                .collect();
            if id.len() > 2 && !model.hypotheses.contains(&id) {
                model.hypotheses.push(id);
            }
        }
    }

    // 9) The absolute sets: the rule 1 of the soundness rules and the lemma.
    if let Some(section) = model.section("10.2") {
        model.absolute_set_rule1 =
            extract_braced_set(&section.body_text(), "ABSOLUTE_GUARANTEE_CLASSES");
    }
    if let Some(section) = model.section("15.2") {
        model.absolute_set_lemma = extract_lemma_set(&section.body_text());
    }

    // 10) The architecture profile: the parameters of the section 20.1 and the
    //     fields of the struct of the reference implementation.
    model.arch_profile_params = arch_profile_parameters(&model);
    model.arch_profile_fields = extract_struct_fields(text, "ArchProfile");

    // 11) The layers of the cascade table of the section 6.7.
    if let Some(table) = model
        .tables
        .iter()
        .find(|t| t.section == "6.7" && t.column_index("Layer").is_some())
    {
        let layer_col = table.column_index("Layer").unwrap_or(0);
        for row in &table.rows {
            let layer = row.get(layer_col).cloned().unwrap_or_default();
            if !layer.is_empty() {
                model.cascade_layers.push(layer);
            }
        }
    }

    model
}

/// The value of a badge field in the body of a section.
fn field_of(section: &Section, name: &str) -> Option<String> {
    for line in &section.body {
        let prefix = format!("[{}: ", name);
        if let Some(pos) = line.find(&prefix) {
            let rest = &line[pos + prefix.len()..];
            let end = rest.find(']').unwrap_or(rest.len());
            return Some(rest[..end].trim().to_string());
        }
    }
    None
}

/// The version of the package, as the prose of the document declares it.
fn detect_version(text: &str) -> String {
    for line in text.lines().take(60) {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("**Version") {
            let rest = rest.trim_start_matches(':').trim();
            let v: String = rest
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            if !v.is_empty() {
                return v;
            }
        }
    }
    "3.4".to_string()
}

/// The members of the set that follows the name, in braces.
fn extract_braced_set(text: &str, name: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut from = 0usize;
    while let Some(pos) = text[from..].find(name) {
        let abs = from + pos;
        let after = &text[abs + name.len()..];
        if let Some(open) = after.find('{') {
            if let Some(close) = after[open..].find('}') {
                for part in after[open + 1..open + close].split(',') {
                    let p = part.trim();
                    if !p.is_empty() && p.chars().all(|c| c.is_alphanumeric() || c == '_') {
                        out.push(p.to_string());
                    }
                }
            }
        }
        from = abs + name.len();
        if from >= text.len() {
            break;
        }
    }
    out
}

/// The members of the absolute set of the closure lemma (the `texttt` ones).
fn extract_lemma_set(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut from = 0usize;
    while let Some(pos) = text[from..].find("\\texttt{") {
        let abs = from + pos;
        let after = &text[abs + "\\texttt{".len()..];
        if let Some(close) = after.find('}') {
            // The LaTeX of the specification escapes the underscores
            // (formal\_control\_flow): they are removed before the check.
            let word = after[..close].trim().replace('\\', "");
            if !word.is_empty() && word.chars().all(|c| c.is_alphanumeric() || c == '_') {
                if !out.contains(&word.to_string()) {
                    out.push(word.to_string());
                }
            }
        }
        from = abs + 1;
        if from >= text.len() {
            break;
        }
    }
    out
}

/// The fields of a struct of the reference implementation.
fn extract_struct_fields(text: &str, name: &str) -> Vec<String> {
    let needle = format!("pub struct {} {{", name);
    let mut out = Vec::new();
    let mut from = 0usize;
    while let Some(pos) = text[from..].find(&needle) {
        let abs = from + pos;
        let after = &text[abs + needle.len()..];
        if let Some(close) = after.find('}') {
            for line in after[..close].lines() {
                let t = line.trim();
                if let Some(rest_field) = t.strip_prefix("pub ") {
                    if let Some((field, _)) = rest_field.split_once(':') {
                        let field = field.trim();
                        if !field.is_empty()
                            && field.chars().all(|c| c.is_alphanumeric() || c == '_')
                            && !out.contains(&field.to_string())
                        {
                            out.push(field.to_string());
                        }
                    }
                }
            }
        }
        from = abs + needle.len();
        if from >= text.len() {
            break;
        }
    }
    out
}

// ========================================================================= //
// 3) THE FINDINGS
// ========================================================================= //

/// One finding of the checks.
#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    /// The kind of the record: `finding` or `summary`.
    pub kind: String,
    /// The check that produced it.
    pub check: String,
    /// The identifier of the finding (`OVERLAP`, `LINT-042`, ...).
    pub id: String,
    /// How serious it is.
    pub severity: Severity,
    /// The outcome of the check.
    pub status: Status,
    /// What the finding says.
    pub message: String,
    /// The file of the finding.
    pub file: String,
    /// The line of the finding (0 when the finding is not tied to a line).
    pub line: usize,
    /// The measured data of the finding.
    pub data: Value,
}

impl Finding {
    /// A finding of a check that passed.
    pub fn pass(check: &str, id: &str, message: &str, data: Value) -> Self {
        Finding {
            kind: "finding".into(),
            check: check.into(),
            id: id.into(),
            severity: Severity::Info,
            status: Status::Pass,
            message: message.into(),
            file: String::new(),
            line: 0,
            data,
        }
    }

    /// A finding of a check that failed.
    pub fn fail(check: &str, id: &str, message: &str, data: Value) -> Self {
        Finding {
            kind: "finding".into(),
            check: check.into(),
            id: id.into(),
            severity: Severity::Error,
            status: Status::Fail,
            message: message.into(),
            file: String::new(),
            line: 0,
            data,
        }
    }

    /// A finding of a check that found a deviation but does not fail the gate.
    pub fn warn(
        check: &str,
        id: &str,
        message: &str,
        file: &str,
        line: usize,
        data: Value,
    ) -> Self {
        Finding {
            kind: "finding".into(),
            check: check.into(),
            id: id.into(),
            severity: Severity::Warning,
            status: Status::Fail,
            message: message.into(),
            file: file.into(),
            line,
            data,
        }
    }

    /// An issue of the linter.
    pub fn issue(check: &str, id: &str, message: &str, file: &str, line: usize) -> Self {
        Finding {
            kind: "finding".into(),
            check: check.into(),
            id: id.into(),
            severity: Severity::Error,
            status: Status::Fail,
            message: message.into(),
            file: file.into(),
            line,
            data: Value::Null,
        }
    }
}

/// The report of a run: the findings and the exit code.
#[derive(Debug, Clone, Serialize)]
pub struct RunReport {
    /// The tool that produced the report.
    pub tool: String,
    /// The version of the tool.
    pub version: String,
    /// The specification that was checked.
    pub spec: String,
    /// The digest of the specification.
    pub spec_sha256: String,
    /// The checks that ran.
    pub checks: Vec<String>,
    /// The findings.
    pub findings: Vec<Finding>,
    /// The number of findings with the error severity.
    pub errors: usize,
    /// The number of findings with the warning severity.
    pub warnings: usize,
    /// The milliseconds the run took.
    pub elapsed_ms: u128,
    /// The exit code of the run: 0 clean, 1 with errors, 2 with a usage or IO error.
    pub exit_code: i32,
}

impl RunReport {
    /// The report as NDJSON: one record per line.
    pub fn to_ndjson(&self) -> String {
        let mut out = String::new();
        for finding in &self.findings {
            out.push_str(&serde_json::to_string(finding).unwrap_or_default());
            out.push('\n');
        }
        let summary = json!({
            "kind": "summary",
            "tool": self.tool,
            "version": self.version,
            "spec": self.spec,
            "spec_sha256": self.spec_sha256,
            "checks": self.checks,
            "findings": self.findings.len(),
            "errors": self.errors,
            "warnings": self.warnings,
            "elapsed_ms": self.elapsed_ms,
            "exit_code": self.exit_code,
        });
        out.push_str(&serde_json::to_string(&summary).unwrap_or_default());
        out.push('\n');
        out
    }
}

// ========================================================================= //
// 4) THE RUNNER
// ========================================================================= //

/// The options of a run.
#[derive(Debug, Clone, Default)]
pub struct RunOptions {
    /// The checks to run (all of them when empty).
    pub only: Vec<String>,
    /// Whether a warning fails the gate.
    pub strict: bool,
}

/// The digest of a text, in hexadecimal.
pub fn sha256_hex(text: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    let out = hasher.finalize();
    out.iter().map(|b| format!("{:02x}", b)).collect()
}

/// Runs the checks over a specification and returns the report.
pub fn run_text(spec: &str, name: &str, options: &RunOptions) -> RunReport {
    let started = std::time::Instant::now();
    let model = parse_spec(spec);
    let all: Vec<&str> = crate::re_checks::ALL_CHECKS.to_vec();
    let selected: Vec<&str> = if options.only.is_empty() {
        all.clone()
    } else {
        all.iter()
            .filter(|c| options.only.iter().any(|w| c.contains(w.as_str())))
            .copied()
            .collect()
    };
    let mut findings = Vec::new();
    let mut checks_run = Vec::new();
    for check in &selected {
        checks_run.push(check.to_string());
        findings.extend(crate::re_checks::run_check(check, &model, spec, name));
    }
    let errors = findings
        .iter()
        .filter(|f| f.severity == Severity::Error && f.status == Status::Fail)
        .count();
    let warnings = findings
        .iter()
        .filter(|f| f.severity == Severity::Warning)
        .count();
    RunReport {
        tool: "re-spec-check".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        spec: name.into(),
        spec_sha256: sha256_hex(spec),
        checks: checks_run,
        findings,
        errors,
        warnings,
        elapsed_ms: started.elapsed().as_millis(),
        exit_code: if errors > 0 || (options.strict && warnings > 0) {
            1
        } else {
            0
        },
    }
}

/// Runs the checks over a file of the tree.
pub fn run_file(path: &Path, options: &RunOptions) -> Result<RunReport, String> {
    let spec = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string());
    Ok(run_text(&spec, &name, options))
}

/// The entry point of the subcommand.
pub fn dispatch(args: &[String]) -> i32 {
    let mut path: Option<String> = None;
    let mut only: Vec<String> = Vec::new();
    let mut summary_only = false;
    let mut strict = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--only" => {
                i += 1;
                if let Some(list) = args.get(i) {
                    only.extend(
                        list.split(',')
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty()),
                    );
                }
            }
            "--summary" => summary_only = true,
            "--strict" => strict = true,
            other => {
                if path.is_none() && !other.starts_with("--") {
                    path = Some(other.to_string());
                }
            }
        }
        i += 1;
    }
    let Some(path) = path else {
        eprintln!(
            "usage: megadaemon-core re-spec-check <spec.md> [--only <checks>] [--summary] [--strict]"
        );
        return 2;
    };
    let options = RunOptions { only, strict };
    let report = match run_file(Path::new(&path), &options) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{}", e);
            return 2;
        }
    };
    if summary_only {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "tool": report.tool,
                "spec": report.spec,
                "spec_sha256": report.spec_sha256,
                "checks": report.checks,
                "errors": report.errors,
                "warnings": report.warnings,
                "elapsed_ms": report.elapsed_ms,
                "exit_code": report.exit_code,
            }))
            .unwrap_or_default()
        );
    } else {
        print!("{}", report.to_ndjson());
    }
    report.exit_code
}

/// The obligations of the model, for the context of an agent.
pub fn obligations_context(model: &SpecModel) -> Value {
    let obligations: Vec<Value> = model
        .obligations
        .iter()
        .map(|o| {
            json!({
                "id": o.id,
                "title": o.title,
                "priority": o.priority,
                "acceptance": o.acceptance,
                "evidence": o.evidence,
                "source": format!("section 15.1 line {}", o.line),
            })
        })
        .collect();
    json!({
        "version": model.version,
        "absolute_set": model.absolute_set_lemma,
        "guarantee_classes": model.guarantee_classes,
        "obligations": obligations,
        "discharge_rule": "acceptance criteria + content-addressed evidence + ledger row + zero-issue linter",
    })
}

/// The map of the identifiers of the sections, for the context of an agent.
pub fn section_index(model: &SpecModel) -> BTreeMap<String, String> {
    model
        .sections
        .iter()
        .filter(|s| !s.id.is_empty())
        .map(|s| (s.id.clone(), s.title.clone()))
        .collect()
}

/// The context that an agent receives about the specification: the obligations,
/// the absolute set, the guarantee classes and the map of the sections.
pub fn agent_context(model: &SpecModel) -> Value {
    json!({
        "obligations": obligations_context(model),
        "sections": section_index(model),
        "cascade_layers": model.cascade_layers,
        "ledger_ids": model.ledger_ids,
    })
}

/// The number of a numbered item of a list, if the line opens one.
fn list_item(line: &str) -> Option<u64> {
    let t = line.trim_start();
    let mut digits = String::new();
    for c in t.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
        } else {
            break;
        }
    }
    if digits.is_empty() {
        return None;
    }
    let rest = t[digits.len()..].trim_start();
    if !rest.starts_with('.') {
        return None;
    }
    digits.parse().ok()
}

/// The identifiers that a line names between backticks.
fn backticked_names(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(open) = rest.find('`') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('`') else {
            break;
        };
        let word = after[..close].trim();
        if !word.is_empty()
            && word.starts_with(|c: char| c.is_ascii_lowercase())
            && word
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
        {
            out.push(word.to_string());
        }
        rest = &after[close + 1..];
    }
    out
}

/// The parameters that the section 20.1 declares.
///
/// The prototype looked for a TABLE in the section 20.1 and the document has
/// a LIST: the check of the prototype had nothing to compare and it never
/// reported anything.  Here the parameters are the names that the items 1 to 5
/// of the checklist of the section 20.1.1 declare.
fn arch_profile_parameters(model: &SpecModel) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    // The parameters are the ones that the items 1 to 5 of the checklist of
    // the section 20.1.1 declare: the prose of the section 20.1 names other
    // identifiers (the value that a binary without a profile is reported
    // with) that are NOT parameters of the profile.
    let Some(section) = model.section("20.1.1") else {
        return out;
    };
    for line in &section.body {
        match list_item(line) {
            Some(number) if number <= 5 => {}
            _ => continue,
        }
        for name in backticked_names(line) {
            if name == "semantic_loss" {
                continue;
            }
            if !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out
}
