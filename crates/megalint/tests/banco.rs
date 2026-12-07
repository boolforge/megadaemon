//! The bank of megalint: the linter is proved against REAL workflows.
//!
//! WHY A BANK
//! ----------
//! megalint is a BLOCKING gate of the CI, so the linter itself has to be
//! proved: a linter that always passes is a broken gate.  The bank has
//! three parts:
//!
//! 1. the SEMANTICS of the repository (the graph of the jobs, the triggers
//!    and the runners) catch what the engine cannot see;
//! 2. the ENGINE (Truss, 41 rules) fires when it must;
//! 3. the BINARY behaves: a directory is expanded, a broken workflow makes
//!    it exit with 1, a workflow that cannot be read is an error and a tree
//!    without workflows exits with 2.
//!
//! And the workflows of THIS repository are linted: the tree must be clean,
//! or this bank fails (it is the same check the CI runs, in the machine of
//! the developer).

use megadaemon_megalint::{lintar, rutas, tiene_errores};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The binary of the linter, built by cargo for this test.
const BINARY: &str = env!("CARGO_BIN_EXE_md-megalint");

/// A workflow with the triggers, the runner and the timeout: the engine has
/// nothing to say about it.
const CLEAN: &str = r#"name: clean
on:
  push:
    branches: [main]
permissions:
  contents: read
jobs:
  work:
    runs-on: ubuntu-latest
    timeout-minutes: 5
    steps:
      - name: hola
        run: echo hola
"#;

/// A temporary directory of this test.
fn sample_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "md-megalint-bank-{}-{}",
        std::process::id(),
        name
    ));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

/// The findings of a text, as (rule, message).
fn findings(text: &str) -> Vec<(String, String)> {
    lintar("sample.yml", text)
        .into_iter()
        .map(|h| (h.regla, h.mensaje))
        .collect()
}

/// Whether some finding mentions this text.
fn mentions(text: &str, needle: &str) -> bool {
    findings(text)
        .iter()
        .any(|(_, message)| message.contains(needle))
}

// ========================================================================= //
// A. The semantics of the repository
// ========================================================================= //

# [test]
fn a_workflow_without_on_would_never_run() {
    let text = "name: without on\njobs:\n  work:\n    runs-on: ubuntu-latest\n";
    let found = findings(text);
    assert!(
        found.iter().any(|(rule, message)| rule == "megalint/semantics"
            && message.contains("no 'on:' block")),
        "a workflow without 'on:' must be an error: {:?}",
        found
    );
}

# [test]
fn a_job_without_runs_on_is_an_error() {
    let text = "name: without runner\non:\n  push:\njobs:\n  work:\n    steps:\n      - run: echo hi\n";
    let found = findings(text);
    assert!(
        mentions(text, "has no 'runs-on'"),
        "a job without 'runs-on' must be an error: {:?}",
        found
    );
}

# [test]
fn a_needs_that_does_not_resolve_kills_every_run() {
    let text = "name: broken needs\non:\n  push:\njobs:\n  work:\n    needs: ghost\n    runs-on: ubuntu-latest\n";
    let found = findings(text);
    assert!(
        mentions(text, "does NOT exist"),
        "a 'needs' that does not resolve must be an error: {:?}",
        found
    );
}

# [test]
fn a_needs_that_resolves_stays_quiet() {
    let text = "name: good needs\non:\n  push:\njobs:\n  first:\n    runs-on: ubuntu-latest\n  second:\n    needs: first\n    runs-on: ubuntu-latest\n";
    let found = findings(text);
    assert!(
        !mentions(text, "does NOT exist"),
        "a 'needs' that resolves must be quiet: {:?}",
        found
    );
}

// ========================================================================= //
// B. The engine (Truss)
// ========================================================================= //

# [test]
fn every_finding_carries_the_name_of_its_rule() {
    let text = "name: x\non:\n  push:\njobs:\n  work:\n    runs-on: ubuntu-latest\n    steps:\n      - run: echo \"${{ github.event.issue.title }}\"\n";
    let found = findings(text);
    assert!(
        !found.is_empty(),
        "the injection of a script must be reported by the engine"
    );
    assert!(
        found.iter().all(|(rule, _)| !rule.is_empty()),
        "every finding must carry the name of its rule: {:?}",
        found
    );
}

# [test]
fn the_injection_of_an_issue_title_is_a_finding() {
    let text = "name: x\non:\n  push:\njobs:\n  work:\n    runs-on: ubuntu-latest\n    steps:\n      - run: echo \"${{ github.event.issue.title }}\"\n";
    let found = findings(text);
    assert!(
        found.iter().any(|(rule, _)| rule == "script_injection"),
        "the injection of the title of an issue must be reported: {:?}",
        found
    );
}

# [test]
fn a_clean_workflow_produces_no_findings() {
    let found = findings(CLEAN);
    assert!(found.is_empty(), "a clean workflow must be quiet: {:?}", found);
}

// ========================================================================= //
// C. The binary
// ========================================================================= //

# [test]
fn the_binary_expands_a_directory() {
    let d = sample_dir("directory");
    fs::write(
        d.join("broken.yml"),
        "name: broken\njobs:\n  work:\n    steps: []\n",
    )
    .unwrap();
    let out = Command::new(BINARY).arg(&d).output().unwrap();
    assert!(
        !out.status.success(),
        "a workflow without 'on:' must make the binary fail"
    );
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("megalint:") && text.contains("1 file(s)"),
        "the report must say how many files were linted: {}",
        text
    );
    let _ = fs::remove_dir_all(&d);
}

# [test]
fn the_binary_exits_with_zero_on_a_clean_tree() {
    let d = sample_dir("clean");
    fs::write(d.join("good.yml"), CLEAN).unwrap();
    let out = Command::new(BINARY).arg(&d).output().unwrap();
    assert!(
        out.status.success(),
        "a clean tree must give exit code 0: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    let _ = fs::remove_dir_all(&d);
}

# [test]
fn a_workflow_that_cannot_be_read_is_an_error() {
    let out = Command::new(BINARY)
        .arg("/does/not/exist/the/workflow.yml")
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(1),
        "a workflow that cannot be read must be an error, not a silent success"
    );
}

# [test]
fn without_workflows_the_binary_exits_with_two() {
    let d = sample_dir("empty");
    let out = Command::new(BINARY).arg(&d).output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(2),
        "without workflows there is nothing to lint: the code is 2"
    );
    let _ = fs::remove_dir_all(&d);
}

# [test]
fn the_paths_of_an_argument_that_is_not_a_directory_stay() {
    let found = rutas(&["one.yml".to_string(), "two/".to_string()]);
    assert_eq!(found.len(), 2);
}

# [test]
fn a_directory_brings_its_workflows_sorted() {
    let d = sample_dir("sorted");
    fs::write(d.join("b.yml"), "name: b\n").unwrap();
    fs::write(d.join("a.yaml"), "name: a\n").unwrap();
    fs::write(d.join("readme.md"), "not a workflow\n").unwrap();
    let found = rutas(&[d.to_string_lossy().to_string()]);
    let names: Vec<String> = found
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
        .collect();
    assert_eq!(names, vec!["a.yaml".to_string(), "b.yml".to_string()]);
    let _ = fs::remove_dir_all(&d);
}

# [test]
fn a_file_stays_as_it_is() {
    let found = rutas(&["the/file/that/does/not/exist.yml".to_string()]);
    assert_eq!(found.len(), 1);
    assert!(found[0].ends_with("exist.yml"));
}

# [test]
fn a_path_that_does_not_exist_is_kept_so_the_linter_reports_it() {
    // It is NOT dropped: a workflow that is not there must be an error of
    // the gate, not a silent success (the same path with a file that cannot
    // be read gives exit code 1).
    let found = rutas(&["/does/not/exist/at/all".to_string()]);
    assert_eq!(found.len(), 1);
    assert!(found[0].ends_with("all"));
}

// ========================================================================= //
// D. The tree of THIS repository
// ========================================================================= //

/// The workflows of this repository.
fn repo_workflows() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .unwrap();
    let dir = root.join(".github").join("workflows");
    let mut out: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            matches!(
                p.extension().and_then(|x| x.to_str()),
                Some("yml") | Some("yaml")
            )
        })
        .collect();
    out.sort();
    out
}

# [test]
fn the_workflows_of_this_repository_are_clean() {
    let workflows = repo_workflows();
    assert!(!workflows.is_empty(), "the repository must have workflows");
    let mut found: Vec<String> = Vec::new();
    for path in &workflows {
        let text = fs::read_to_string(path).unwrap();
        for h in lintar(&path.display().to_string(), &text) {
            found.push(format!(
                "{}:{}: [{}] {} ({})",
                h.fichero, h.linea, h.severidad, h.mensaje, h.regla
            ));
        }
    }
    assert!(
        found.is_empty(),
        "the workflows of this repository must be clean:\n{}",
        found.join("\n")
    );
}

# [test]
fn the_workflows_of_this_repository_have_no_errors() {
    for path in repo_workflows() {
        let text = fs::read_to_string(&path).unwrap();
        let found = lintar(&path.display().to_string(), &text);
        assert!(
            !tiene_errores(&found),
            "{} has errors: {:?}",
            path.display(),
            found
                .iter()
                .filter(|h| h.severidad == "error")
                .map(|h| h.mensaje.clone())
                .collect::<Vec<_>>()
        );
    }
}
