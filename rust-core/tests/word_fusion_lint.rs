//! P2-13 · Lint de fusiones de palabras en comentarios y documentación.
//!
//! A model that writes mixed ES/EN prose leaves artifacts such as
//! `no es unydployer` (= "un" + "deployer").  Un comentario así se propaga a
//! all agents that read the repo, so it is detected in CI.
//!
//! Rules (calibrated against the actual repo corpus, not by eye):
//!
//! * **R1 · CJK glued to ASCII**: a CJK ideogram immediately next to a
//! ASCII letter or digit (without space) ⇒ always error.  Zero false positives.
//! * **R2 · Spanish connector attached to an English-only word**: a token that does NOT
//! is in the ES lexicon, neither in English, nor in the project vocabulary, and
//!   que se puede partir en `conector_español` + `palabra_inglesa` (≥4 letras)
//! ⇒ error **only if it appears only once in the entire corpus** (hapax): a
//!   artefacto de fusión aparece una vez; una palabra real aparece varias.
//! The "English-only" filter is what prevents the ~289 false positives of the
//!   enfoque ingenuo ("aportas" = a+portas, "determina" = de+termina, ...).
//!
//! Design decisions (so as not to break the other agents):
//!
//! * Files **modified in the working tree** are skipped: if another agent
//! is editing mid-PRESS, this lint cannot make the tree red
//! shared.  In CI the tree is clean ⇒ everything is scanned.
//! * Hay una **línea base** (`tests/data/fusion_baseline.txt`): los hallazgos
//! acquaintances are accepted; only the **new** ones fail.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// **Spanish** connectors (and their equivalents) that, attached to a word
/// English, produce a fusion artifact.  Short list on purpose: "sand" +
/// "boxes" = "sandboxes" is not a merge, which is why "sand" is not here.
const CONNECTORS: &[&str] = &[
    "un", "una", "uno", "el", "la", "lo", "los", "las", "al", "del", "de", "en", "y", "o", "no",
    "se", "sin", "con", "por", "para", "que", "debe", "deben", "puede", "pueden", "hay", "esta",
    "está", "ser",
];

/// Domain terms that do not appear in lexicons but are NOT fusions.
const PROJECT_TERMS: &[&str] = &[
    "megadaemon",
    "megadaemon-core",
    "md-coord",
    "md-verify",
    "termux",
    "shizuku",
    "exynos",
    "android",
    "samsung",
    "bootloader",
    "selinux",
    "magisk",
    "keystore",
    "keymaster",
    "keymint",
    "vbmeta",
    "dtbo",
    "ndjson",
    "jsonrpc",
    "mcp",
    "sha",
    "sha256",
    "blake3",
    "uuid",
    "base64",
    "adb",
    "fastboot",
    "regex",
    "openssl",
    "sqlite",
    "wal",
    "shm",
    "apk",
    "aab",
    "dex",
    "smali",
    "elf",
    "xml",
    "yaml",
    "toml",
    "deployer",
    "bootstrapper",
    "watchdog",
    "launcher",
    "payload",
    "handler",
    "supervisor",
];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("rust-core/..")
        .to_path_buf()
}

fn read_lines(p: &Path) -> Option<Vec<String>> {
    fs::read_to_string(p)
        .ok()
        .map(|s| s.lines().map(|l| l.to_string()).collect())
}

fn norm(w: &str) -> String {
    w.chars()
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF)
}

struct Lint {
    es: HashSet<String>,
    en: HashSet<String>,
    vocab: HashSet<String>,
    /// Erasure Neighborhood: Every English word with one less letter.
    /// Allows you to detect "unydployer" (= "un" + "dployer", to "deployer" with the
    /// 'e' food): without this, a fusion with a missing letter will NOT
    /// detecta ni el mejor diccionario.
    del1: HashSet<String>,
}

impl Lint {
    fn load(root: &Path) -> Lint {
        let mut es = HashSet::new();
        let mut en = HashSet::new();
        if let Some(l) = read_lines(&root.join("rust-core/tests/data/lexicon_es.txt")) {
            for w in l {
                let w = norm(w.trim());
                if !w.is_empty() {
                    es.insert(w);
                }
            }
        }
        if let Some(l) = read_lines(&root.join("rust-core/tests/data/lexicon_en.txt")) {
            for w in l {
                let w = norm(w.trim());
                if !w.is_empty() {
                    en.insert(w);
                }
            }
        }
        let mut vocab: HashSet<String> = PROJECT_TERMS.iter().map(|w| norm(w)).collect();
        vocab.extend(project_vocab(root));
        let mut del1: HashSet<String> = HashSet::new();
        for w in en.iter().chain(vocab.iter()) {
            if w.len() >= 5 {
                let b = w.as_bytes();
                for i in 0..b.len() {
                    let mut v = w.clone();
                    v.remove(i);
                    del1.insert(v);
                }
            }
        }
        Lint {
            es,
            en,
            vocab,
            del1,
        }
    }

    fn known(&self, w: &str) -> bool {
        self.es.contains(w) || self.en.contains(w) || self.vocab.contains(w)
    }

    /// A2: is this token a fusion "Spanish connector + English word"?
    /// `freq` = apariciones del token en el corpus (sólo se juzgan los hapax).
    ///
    /// The prefix can be a connector **plus a letter**: the actual artifact is
    /// `unydployer` (= "un" + "y" + "deployer"), no "undeployer".  Se exige que
    /// the token is lowercase in the original: thus the identifiers in
    /// mayúsculas (`NOFOLLOW`) quedan fuera.
    fn is_fusion(&self, token: &str, freq: usize) -> Option<(String, String)> {
        if token.chars().any(|c| c.is_ascii_uppercase()) {
            return None; // identificador, no prosa
        }
        let w = norm(token);
        if w.len() < 4 || freq != 1 || self.known(&w) {
            return None;
        }
        for c in CONNECTORS {
            for extra in 0..=1usize {
                let cut = c.len() + extra;
                if !w.starts_with(c) || w.len() <= cut + 3 {
                    continue;
                }
                // the extra letter can only be a vowel: "uny"+"deployer" yes it is a
                // fusion, but "des"+"crib" is a normal Spanish prefix.
                if extra == 1
                    && !matches!(
                        w.as_bytes()[c.len()],
                        b'a' | b'e' | b'i' | b'o' | b'u' | b'y'
                    )
                {
                    continue;
                }
                let suffix = &w[cut..];
                let englishish = self.en.contains(suffix) || self.vocab.contains(suffix);
                if englishish && !self.es.contains(suffix) {
                    return Some((format!("{}{}", c, &w[c.len()..cut]), suffix.to_string()));
                }
                // R3 · the pasted word has had a letter removed ("dployer" is
                // "deployer" without the 'e').  Only with connector+vowel and words
                // largas: si no, cualquier palabra española terminada cerca de
                // una inglesa ("dependa", "deducen") salta.
                if extra == 1
                    && suffix.len() >= 6
                    && self.del1.contains(suffix)
                    && !self.es.contains(suffix)
                {
                    return Some((format!("{}{}", c, &w[c.len()..cut]), format!("{}~", suffix)));
                }
            }
        }
        None
    }

    /// R1: ideograma CJK pegado a ASCII.
    fn has_cjk_glue(&self, line: &str) -> bool {
        let chars: Vec<char> = line.chars().collect();
        for i in 0..chars.len() {
            if !is_cjk(chars[i]) {
                continue;
            }
            let prev = if i > 0 { Some(chars[i - 1]) } else { None };
            let next = chars.get(i + 1).copied();
            if prev.map(|c| c.is_ascii_alphanumeric()).unwrap_or(false)
                || next.map(|c| c.is_ascii_alphanumeric()).unwrap_or(false)
            {
                return true;
            }
        }
        false
    }
}

/// Vocabulario del propio proyecto: identificadores del código (enteros y
/// partes de snake_case / camelCase).  Así "megadaemon" o "ndjson" no se
/// confused with a merger.
fn project_vocab(root: &Path) -> HashSet<String> {
    let mut set = HashSet::new();
    let mut stack = vec![root.join("rust-core/src")];
    while let Some(dir) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            if !p.extension().map(|x| x == "rs").unwrap_or(false) {
                continue;
            }
            let lines = match read_lines(&p) {
                Some(l) => l,
                None => continue,
            };
            for line in lines {
                // Just the CODE: if the comments were included, every word
                // of a comment would enter the vocabulary and the detector would
                // would override itself (the "unydployer" artifact would be declared
                // "known word" because it is written in the comment).
                for id in code_part(&line).split(|c: char| !(c.is_alphanumeric() || c == '_')) {
                    let id = id.trim_end_matches('_');
                    if id.len() < 3 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                        continue;
                    }
                    set.insert(norm(id));
                    let mut cur = String::new();
                    for ch in id.chars() {
                        if ch == '_' {
                            if cur.len() >= 3 {
                                set.insert(norm(&cur));
                            }
                            cur.clear();
                            continue;
                        }
                        if ch.is_ascii_uppercase() && !cur.is_empty() {
                            if cur.len() >= 3 {
                                set.insert(norm(&cur));
                            }
                            cur.clear();
                        }
                        cur.push(ch);
                    }
                    if cur.len() >= 3 {
                        set.insert(norm(&cur));
                    }
                }
            }
        }
    }
    set
}

/// (file, line, text) of the code and markdown comments.
fn corpus(root: &Path, incluir_corpus: bool) -> Vec<(String, usize, String)> {
    let mut out = Vec::new();
    let mut stack = vec![root.join("rust-core/src")];
    while let Some(dir) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            if !p.extension().map(|x| x == "rs").unwrap_or(false) {
                continue;
            }
            if let Some(lines) = read_lines(&p) {
                for (i, line) in lines.iter().enumerate() {
                    if line.trim_start().starts_with("//") {
                        out.push((rel(root, &p), i + 1, line.clone()));
                    }
                }
            }
        }
    }
    let mut stack = vec![root.join("docs")];
    while let Some(dir) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                // MEASURED (2026-12-01): `docs/corpus/` is a GENERATED corpus
                // (the literal transcripts of the agents' sessions).  It is a
                // HISTORICAL RECORD: by definition it contains the CJK and the
                // word fusions this lint looks for (they are the verbatim
                // traces of the very incidents the lint was born from).
                // Judging it is judging history: rewriting it would falsify
                // the record and the next regeneration would bring it back.
                // It stays out on purpose (like the MEDIDO->MEASURED sweep).
                if !incluir_corpus && p.file_name().map(|n| n == "corpus").unwrap_or(false) {
                    continue;
                }
                stack.push(p);
                continue;
            }
            if p.extension().map(|x| x == "md").unwrap_or(false) {
                if let Some(lines) = read_lines(&p) {
                    for (i, line) in lines.iter().enumerate() {
                        out.push((rel(root, &p), i + 1, line.clone()));
                    }
                }
            }
        }
    }
    out
}

fn rel(root: &Path, p: &Path) -> String {
    p.strip_prefix(root)
        .unwrap_or(p)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Ficheros modificados en el working tree (git) ⇒ se saltan.
fn dirty_files(root: &Path) -> HashSet<String> {
    let mut set = HashSet::new();
    if let Ok(out) = Command::new("git")
        .args(["-C", &root.to_string_lossy(), "status", "--porcelain"])
        .output()
    {
        if out.status.success() {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                if line.len() > 3 {
                    let p = line[3..].trim().to_string();
                    let p = p.split(" -> ").last().unwrap_or(&p).to_string();
                    set.insert(p.trim_matches('"').to_string());
                }
            }
        }
    }
    set
}

fn baseline(root: &Path) -> HashSet<String> {
    let mut set = HashSet::new();
    if let Some(lines) = read_lines(&root.join("rust-core/tests/data/fusion_baseline.txt")) {
        for l in lines {
            let l = l.trim().to_string();
            if l.is_empty() || l.starts_with('#') {
                continue;
            }
            set.insert(l);
        }
    }
    set
}

/// Chops a line into alphanumeric ASCII tokens with its column.
fn tokens(line: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut start = 0usize;
    for (i, c) in line.char_indices() {
        if c.is_ascii_alphanumeric() {
            if cur.is_empty() {
                start = i;
            }
            cur.push(c);
        } else if !cur.is_empty() {
            out.push((start, std::mem::take(&mut cur)));
        }
    }
    if !cur.is_empty() {
        out.push((start, cur));
    }
    out
}

/// Returns the code part of a line: without comments and without literals
/// de cadena.
fn code_part(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut quote: Option<char> = None;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match quote {
            Some(q) => {
                if c == '\\' {
                    chars.next();
                } else if c == q {
                    quote = None;
                }
            }
            None => {
                if c == '"' || c == '\'' {
                    quote = Some(c);
                } else if c == '/' && chars.peek() == Some(&'/') {
                    break;
                } else {
                    out.push(c);
                }
            }
        }
    }
    out
}

/// Stable fragment around the ideogram (for the baseline key).
fn cjk_fragment(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    for i in 0..chars.len() {
        if is_cjk(chars[i]) {
            let a = i.saturating_sub(6);
            let b = (i + 7).min(chars.len());
            // MEASURED (2026-12-02): the key is trimmed too: the baseline file
            // is read with `.trim()`, so a fragment that ENDS in a space could
            // never be baselined (the finding was impossible to silence).
            return chars[a..b].iter().collect::<String>().trim().to_string();
        }
    }
    String::new()
}

#[test]
fn el_lint_detecta_el_artefacto_conocido() {
    // The actual artifact that motivated this rule (voice_runtime.rs:338).
    let root = repo_root();
    let lint = Lint::load(&root);
    let hit = lint.is_fusion("unydployer", 1);
    assert!(
        hit.is_some(),
        "el lint debe detectar 'unydployer' (= un + deployer), no lo hizo"
    );
}

#[test]
fn el_lint_no_dispara_con_palabras_normales() {
    let root = repo_root();
    let lint = Lint::load(&root);
    for w in [
        "determina",
        "aportas",
        "aplicables",
        "arreglada",
        "unified",
        "sandbox",
    ] {
        assert!(
            lint.is_fusion(w, 1).is_none(),
            "falso positivo del lint: {:?} no es una fusión",
            w
        );
    }
    // and a repeated word (non-hapax) is never judged
    assert!(lint.is_fusion("unydployer", 3).is_none());
}

#[test]
fn el_lint_detecta_cjk_pegado() {
    let root = repo_root();
    let lint = Lint::load(&root);
    assert!(lint.has_cjk_glue("un texto 中文conglue pegado"));
    assert!(!lint.has_cjk_glue("un texto en chino 中文 separado"));
}

#[test]
fn no_word_fusions_in_comments_and_docs() {
    let root = repo_root();
    let lint = Lint::load(&root);
    let dirty = dirty_files(&root);
    let base = baseline(&root);
    // MEASURED (2026-12-01): `docs/corpus/` is a GENERATED corpus (the
    // literal transcripts of the agents' sessions): a HISTORICAL RECORD that,
    // by definition, contains the CJK and the fusions this lint looks for (they
    // are the verbatim traces of the very incidents the lint was born from).
    // Judging it is judging history: rewriting it would falsify the record and
    // the next regeneration would bring it back.  It stays OUT of the
    // judgment, but it still COUNTS for the frequencies (a real word appears
    // many times; an artifact appears once - and the corpus is a lot of text).
    let para_contar = corpus(&root, true);
    let para_juzgar = corpus(&root, false);

    let mut freq: HashMap<String, usize> = HashMap::new();
    for (_, _, text) in &para_contar {
        for (_, tok) in tokens(text) {
            *freq.entry(norm(&tok)).or_insert(0) += 1;
        }
    }

    let mut findings: Vec<(String, String)> = Vec::new();
    for (path, line, text) in &para_juzgar {
        if dirty.contains(path) {
            continue; // trabajo en vuelo de otro agente: no lo juzgamos
        }
        if lint.has_cjk_glue(text) {
            let frag = cjk_fragment(text);
            findings.push((
                format!("{}:{}", path, frag),
                format!(
                    "{}:{}: [R1] CJK pegado a ASCII: {}",
                    path,
                    line,
                    text.trim()
                ),
            ));
            continue;
        }
        for (col, tok) in tokens(text) {
            if let Some((c, suffix)) =
                lint.is_fusion(&tok, freq.get(&norm(&tok)).copied().unwrap_or(0))
            {
                findings.push((
                    format!("{}:{}", path, tok),
                    format!(
                        "{}:{}:{}: [R2] fusión {:?} = {:?} + {:?}",
                        path, line, col, tok, c, suffix
                    ),
                ));
            }
        }
    }

    let nuevos: Vec<&String> = findings
        .iter()
        .filter(|(key, _)| !base.contains(key))
        .map(|(_, msg)| msg)
        .collect();

    if !nuevos.is_empty() {
        let mut msg = String::from(
            "\n fusiones de palabras detectadas (P2-13).\n Si el hallazgo es un falso positivo, añade \
             la clave `ruta:token` a rust-core/tests/data/fusion_baseline.txt\n",
        );
        for f in nuevos.iter().take(40) {
            msg.push_str(&format!("  - {}\n", f));
        }
        if nuevos.len() > 40 {
            msg.push_str(&format!("  ... y {} más\n", nuevos.len() - 40));
        }
        panic!("{}", msg);
    }
}
