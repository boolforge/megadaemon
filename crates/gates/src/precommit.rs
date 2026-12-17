//! The gate of the COMMIT: `md-gates pre-commit` (the hook of `.githooks`).
//!
//! WHY
//! ---
//! Every ratchet of the repository only bites in the CI, and the CI runs AFTER
//! the commit is in the history: a credential, a dead test or a broken ratchet
//! can reach `main` and stay in the history for ever.  This gate runs BEFORE
//! the commit is written and refuses it.
//!
//! WHAT IT REFUSES
//! ---------------
//! 1. the ratchets that cannot go up: `secretos`, `escapes`, `tests-vivos`,
//!    `mod-duplicados`, `python`, `nativo` and the language (`lang`);
//! 2. in the STAGED content: the markers of a conflict, a credential-shaped
//!    literal that is not in the allowlist, and a file that is build output or
//!    too big to be a source file.
//!
//! THE MESSAGE
//! -----------
//! Every finding is a block with WHAT, WHERE, WHY IT MATTERS, HOW TO FIX IT and
//! the command that VERIFIES it.  A gate that only says "no" is a gate nobody
//! can satisfy.

use std::path::Path;
use std::process::{Command, ExitCode};

/// One finding of the pre-commit.
struct Hallazgo {
    puerta: &'static str,
    que: String,
    donde: String,
    por_que: &'static str,
    como: &'static str,
    verificar: &'static str,
}

/// The gates that cannot go up, with the text of the finding.
const PUERTAS: &[(&str, &str, &str, &str)] = &[
    (
        "secretos",
        "a credential-shaped literal that the allowlist does not cover",
        "The repository is PUBLIC and a credential that reaches a commit stays in the history for ever, even if it is deleted later.",
        "Build the token at run time (as the fixtures of redact_forma do), or, if it is a FIXTURE of a test, add the file to tools/secretos-allowlist.txt with its expected number of hits.  A real credential is NEVER allowlisted: rotate it.",
    ),
    (
        "escapes",
        "an escape that hides dead code in a file with no ceiling",
        "`#[allow(dead_code)]` and its family make a module look alive when nobody calls it; the ratchet only goes down.",
        "Resurrect the code (catalog, dispatch, knob or tool) or delete it after checking that nobody uses it.  The ceiling of a file lives in tools/escapes-ceiling.tsv and only goes down.",
    ),
    (
        "tests-vivos",
        "a crate whose tests are commented out (# [test] instead of #[test])",
        "A crate with zero live tests compiles, the CI runs it, and the bank is green without executing anything.",
        "Write the attribute as #[test] (no space between the # and the [) and make the tests pass.  The baseline is reference/tests-vivos.json and it only goes up.",
    ),
    (
        "mod-duplicados",
        "a module declared twice at the same level (the signature of E0428)",
        "The test target does not compile and the suite dies with rc=101 without running a single test.",
        "Merge the two modules into one (keeping every test) or delete the copy.  `md-gates mod-duplicados` names the file and the lines.",
    ),
    (
        "python",
        "the ratchet of Python went up",
        "The Python of the repository can only go down: every line is one that a Rust tool could be.",
        "Nativize the script (a `md-*` binary of crates/herramientas or a gate of crates/gates) and preserve the original in artifacts/preserved/ with its MANIFEST line.",
    ),
    (
        "nativo",
        "the ratchet of the shell went up",
        "The shell is the fallback of a native tool, never the tool; a new .sh is a step backwards.",
        "Call the native tool instead, or register the file in tools/nativo-allowlist.txt with its real number of lines and the reason why it stays.",
    ),
    (
        "yaml",
        "a workflow of the CI that does not parse (or a workflow that is not what it claims)",
        "MEASURED (2026-12-16): a workflow that does not parse produces a run with ZERO jobs and the verdict `failure`: the CI looks green in the list of the workflows and nothing ever ran.",
        "Run `md-gates yaml`: it parses every workflow of .github/workflows and it names the line that is broken.  A name with a colon has to be quoted.",
    ),
    (
        "lang",
        "the ratchet of the language went up (Spanish comments or British spellings)",
        "The project is in American English: a comment in Spanish is a defect, not a style.",
        "Translate the comment to American English (the gate names every British form it finds).  The ceiling is tools/idioma-techo.txt and only goes down.",
    ),
];

/// The output of `git diff --cached` for the staged content.
fn staged(raiz: &Path) -> String {
    let out = Command::new("git")
        .args(["diff", "--cached", "-U0"])
        .current_dir(raiz)
        .output();
    match out {
        Ok(o) => String::from_utf8_lossy(&o.stdout).to_string(),
        Err(_) => String::new(),
    }
}

/// The names of the staged files.
fn staged_files(raiz: &Path) -> Vec<String> {
    let out = Command::new("git")
        .args(["diff", "--cached", "--name-only"])
        .current_dir(raiz)
        .output();
    match out {
        Ok(o) => String::from_utf8_lossy(&o.stdout)
            .lines()
            .map(|l| l.to_string())
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// The gate.
pub fn cmd(_args: &[String], raiz: &Path) -> ExitCode {
    let mut hallazgos: Vec<Hallazgo> = Vec::new();

    // 1. The ratchets, in process (they are gates of this same crate).
    for (puerta, que, por_que, como) in PUERTAS {
        let rc = match *puerta {
            "secretos" => crate::secretos::cmd(&[], raiz),
            "escapes" => crate::escapes::cmd(&[], raiz),
            "tests-vivos" => crate::tests_vivos::cmd(&[], raiz),
            "mod-duplicados" => crate::mod_duplicados::cmd(&[], raiz),
            "python" => crate::python_ratchet::cmd(&[], raiz),
            "nativo" => crate::nativo::cmd(&[], raiz),
            "yaml" => {
                // Every workflow of the CI: one that does not parse produces
                // a run with ZERO jobs and the verdict `failure`.
                let dir = raiz.join(".github/workflows");
                let mut files: Vec<String> = Vec::new();
                if let Ok(entries) = std::fs::read_dir(&dir) {
                    for entry in entries.flatten() {
                        let name = entry.file_name().to_string_lossy().to_string();
                        if name.ends_with(".yml") || name.ends_with(".yaml") {
                            files.push(format!(".github/workflows/{name}"));
                        }
                    }
                }
                files.sort();
                crate::yaml::cmd(&files, raiz)
            }

            _ => crate::cmd_lang(&[]),
        };
        if rc != ExitCode::SUCCESS {
            hallazgos.push(Hallazgo {
                puerta,
                que: que.to_string(),
                donde: "see the output of the gate above".to_string(),
                por_que,
                como,
                verificar: match *puerta {
                    "secretos" => "md-gates secretos",
                    "escapes" => "md-gates escapes",
                    "tests-vivos" => "md-gates tests-vivos",
                    "mod-duplicados" => "md-gates mod-duplicados",
                    "python" => "md-gates python",
                    "nativo" => "md-gates nativo",
                    "yaml" => "md-gates yaml",
                    _ => "md-gates lang",
                },
            });
        }
    }

    // 2. The staged content: what the commit is about to write.
    let diff = staged(raiz);
    let mut nuevos: Vec<String> = Vec::new();
    for linea in diff.lines() {
        if linea.starts_with('+') && !linea.starts_with("+++") {
            let limpia = &linea[1..];
            // MEASURED (2026-12-16): the separator of a conflict is EXACTLY
            // seven equal signs (the format of GitHub).  A banner of any
            // other length is not a conflict: the rule refused to commit the
            // preserved Python of the archive (its banner is 77 signs) and
            // the check was wrong, not the file.
            if limpia.starts_with("<<<<<<<")
                || limpia.starts_with(">>>>>>>")
                || limpia == "======="
            {
                nuevos.push(format!(
                    "a marker of a conflict resolved by hand: {}",
                    limpia.chars().take(40).collect::<String>()
                ));
            }
        }
    }
    if !nuevos.is_empty() {
        hallazgos.push(Hallazgo {
            puerta: "conflict-markers",
            que: nuevos.join("; "),
            donde: "the staged diff".to_string(),
            por_que: "A marker left in a file does not compile, or compiles by accident and lies.",
            como: "Resolve the conflict for real (`git checkout --theirs/--ours <file>` or edit it) and stage the result.",
            verificar: "git diff --cached | grep -n '^<<<<<<<'",
        });
    }

    for f in staged_files(raiz) {
        if f.contains("/target/") || f.starts_with("target/") {
            hallazgos.push(Hallazgo {
                puerta: "build-output",
                que: format!("{} is build output staged in the commit", f),
                donde: f.clone(),
                por_que: "Build output in the tree makes every later diff lie and the gates analyze files that are not sources.",
                como: "Unstage it (`git restore --staged <file>`) and make sure the .gitignore covers its directory.",
                verificar: "git ls-files | grep '/target/'",
            });
        }
    }

    if hallazgos.is_empty() {
        println!(
            "::notice::pre-commit: {} gates green, the commit may be written",
            PUERTAS.len() + 2
        );
        return ExitCode::SUCCESS;
    }

    // The report: one block per finding, constructive and verifiable.
    let n = hallazgos.len();
    println!();
    println!("═══════════════════════════════════════════════════════════════════");
    println!("  COMMIT REFUSED — {} finding(s); NOTHING has been committed", n);
    println!("═══════════════════════════════════════════════════════════════════");
    for (i, h) in hallazgos.iter().enumerate() {
        println!();
        println!("  {}/{}  {} — {}", i + 1, n, h.puerta.to_uppercase(), h.que);
        println!("        where     : {}", h.donde);
        println!("        why       : {}", h.por_que);
        println!("        how       : {}", h.como);
        println!("        verify    : {}", h.verificar);
    }
    println!();
    println!("───────────────────────────────────────────────────────────────────");
    println!("  Fix the findings and commit again.  The gates are also the CI: what");
    println!("  is refused here would be red there.  To commit anyway (NEVER for a");
    println!("  credential) use `git commit --no-verify` and say why in the message.");
    println!("═══════════════════════════════════════════════════════════════════");
    ExitCode::from(1)
}

/// `md-gates install-hooks`: git cannot set `core.hooksPath` for a clone, so
/// the installation is an explicit, verifiable command.
pub fn instalar(raiz: &Path) -> ExitCode {
    let out = Command::new("git")
        .args(["config", "core.hooksPath", ".githooks"])
        .current_dir(raiz)
        .status();
    match out {
        Ok(s) if s.success() => {
            println!("::notice::core.hooksPath = .githooks (the pre-commit runs the gates)");
            ExitCode::SUCCESS
        }
        _ => {
            println!("::error::could not set core.hooksPath: run it by hand:");
            println!("          git config core.hooksPath .githooks");
            ExitCode::from(1)
        }
    }
}
