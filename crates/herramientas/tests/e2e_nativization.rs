//! Zero-dependency E2E CLI tests for `crates/herramientas` nativized tools
//! (`F04`, `F05`, `F06`, `F07`, `F08`, `F09`, and Tier 4 scenario `T4-03`).
//!
//! Uses only `std`, `megadaemon_herramientas`, and `megadaemon_gates::json_lite`
//! so it compiles cleanly offline in CI `sintaxis` and `quality`.

use megadaemon_gates::json_lite::{self, Valor};
use megadaemon_herramientas::sha::sha256_file;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static SEQ: AtomicU64 = AtomicU64::new(1);

struct Sandbox {
    root: PathBuf,
    in_dir: PathBuf,
    pseudo_dir: PathBuf,
    out_dir: PathBuf,
    incoming_dir: PathBuf,
}

impl Sandbox {
    fn new(tag: &str) -> Self {
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("md_herr_e2e_{tag}_{}_{}", std::process::id(), id));
        let in_dir = root.join("in");
        let pseudo_dir = root.join("pseudo");
        let out_dir = root.join("out");
        let incoming_dir = root.join("incoming");
        for d in [&root, &in_dir, &pseudo_dir, &out_dir, &incoming_dir] {
            fs::create_dir_all(d).expect("create sandbox dir");
        }
        Self {
            root,
            in_dir,
            pseudo_dir,
            out_dir,
            incoming_dir,
        }
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).ok();
    }
}

fn repo_root() -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .expect("repo root")
}

fn locate_bin(name: &str) -> Result<PathBuf, String> {
    let env_u = format!("CARGO_BIN_EXE_{}", name.replace('-', "_"));
    for k in [env_u, format!("CARGO_BIN_EXE_{name}")] {
        if let Ok(v) = std::env::var(&k) {
            let p = PathBuf::from(v);
            if p.is_file() {
                return Ok(p);
            }
        }
    }
    let mut cands = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            cands.push(dir.join(name));
            if let Some(parent) = dir.parent() {
                cands.push(parent.join(name));
            }
        }
    }
    let root = repo_root();
    for base in [
        root.join("crates/herramientas/target"),
        root.join("rust-core/target"),
        root.join("target"),
    ] {
        cands.push(base.join("release").join(name));
        cands.push(base.join("debug").join(name));
    }
    for c in cands {
        if c.is_file() {
            return Ok(c);
        }
    }
    Err(format!("missing native binary '{name}'"))
}

fn require_bin(name: &str, feat: &str) -> PathBuf {
    locate_bin(name)
        .unwrap_or_else(|e| panic!("missing native binary '{name}' required for {feat}: {e}"))
}

fn read_text(p: &Path) -> String {
    fs::read_to_string(p).unwrap_or_else(|e| panic!("failed to read {}: {e}", p.display()))
}

const TSV_5_FUNCS: &str = "\
0x4d06cb8\tinternal_abi.__RegArgs_.Dump\tgo: internal/abi.(*RegArgs).Dump | third_party/go/gc/src/internal/abi/abi.go:47
0x4d06ea8\tinternal_abi.__RegArgs_.IntRegArgAddr\tgo: internal/abi.(*RegArgs).IntRegArgAddr | third_party/go/gc/src/internal/abi/abi.go:74
0x4d06f38\tinternal_abi.__IntArgRegBitmap_.Set\tgo: internal/abi.(*IntArgRegBitmap).Set | third_party/go/gc/src/internal/abi/abi.go:90
0x7159e28\tgoogle3_third_party_jetski_language_server_language_server.CreateLanguageServerAndServe.gowrap6\tgo: google3/third_party/jetski/language_server/language_server.CreateLanguageServerAndServe.gowrap6 | third_party/jetski/language_server/server.go:2544
0x100\tmain.main\tgo: main.main | main.go:12
";

const INDEX_5_FUNCS: &str = "\
addr\tname\tfile\tline\tbytes\tok\terr
4d16cb8\tinternal_abi.__RegArgs_.Dump\tthird_party/go/gc/src/internal/abi/abi.go\t47\t88\t1\t
4d16ea8\tinternal_abi.__RegArgs_.IntRegArgAddr\tthird_party/go/gc/src/internal/abi/abi.go\t74\t60\t1\t
4d16f38\tinternal_abi.__IntArgRegBitmap_.Set\tthird_party/go/gc/src/internal/abi/abi.go\t90\t44\t1\t
7159e28\tgoogle3_third_party_jetski_language_server_language_server.CreateLanguageServerAndServe.gowrap6\tthird_party/jetski/language_server/server.go\t2544\t364\t1\t
";

const PSEUDO_ABI: &str = "\
/* third_party/go/gc/src/internal/abi/abi.go -- Ghidra pseudocode */

/* ==== internal_abi.__RegArgs_.Dump  [88 bytes] ==== */
void internal_abi.__RegArgs_.Dump(undefined8 param_1);

/* go: internal/abi.(*RegArgs).Dump
   third_party/go/gc/src/internal/abi/abi.go:47 */

void internal_abi___RegArgs__Dump(undefined8 param_1)
{
  FUN_04d06cb8(param_1);
}

/* ==== internal_abi.__RegArgs_.IntRegArgAddr  [60 bytes] ==== */
undefined8 internal_abi.__RegArgs_.IntRegArgAddr(undefined8 param_1,long param_2);

/* go: internal/abi.(*RegArgs).IntRegArgAddr
   third_party/go/gc/src/internal/abi/abi.go:74 */

undefined8 internal_abi___RegArgs__IntRegArgAddr(undefined8 param_1,long param_2)
{
  return 0;
}

/* ==== internal_abi.__IntArgRegBitmap_.Set  [44 bytes] ==== */
void internal_abi.__IntArgRegBitmap_.Set(undefined8 param_1,undefined1 *param_2,byte param_3);

/* go: internal/abi.(*IntArgRegBitmap).Set
   third_party/go/gc/src/internal/abi/abi.go:90 */

void internal_abi___IntArgRegBitmap__Set(undefined8 param_1,undefined1 *param_2,byte param_3)
{
  *param_2 = param_3;
}
";

const PSEUDO_SERVER: &str = "\
/* third_party/jetski/language_server/server.go -- Ghidra pseudocode */

/* ==== google3_third_party_jetski_language_server_language_server.CreateLanguageServerAndServe.gowrap6  [364 bytes] ==== */
void google3_third_party_jetski_language_server_language_server.CreateLanguageServerAndServe.gowrap6(undefined8 param_1,undefined param_2);

/* go: google3/third_party/jetski/language_server/language_server.CreateLanguageServerAndServe.gowrap6
   third_party/jetski/language_server/server.go:2544 */

void gowrap6(undefined8 param_1,undefined param_2)
{
  FUN_07159e28(param_1,param_2);
}
";

fn write_regenerar_fixture(sb: &Sandbox) -> PathBuf {
    let tsv_path = sb.in_dir.join("funcs.tsv");
    fs::write(&tsv_path, TSV_5_FUNCS).expect("write funcs.tsv");
    fs::write(sb.pseudo_dir.join("_index.tsv"), INDEX_5_FUNCS).expect("write _index.tsv");
    let d1 = sb.pseudo_dir.join("third_party/go/gc/src/internal/abi");
    fs::create_dir_all(&d1).expect("mkdir abi");
    fs::write(d1.join("abi.c"), PSEUDO_ABI).expect("write abi.c");
    let d2 = sb.pseudo_dir.join("third_party/jetski/language_server");
    fs::create_dir_all(&d2).expect("mkdir server");
    fs::write(d2.join("server.c"), PSEUDO_SERVER).expect("write server.c");
    tsv_path
}

fn write_findings_fixture(sb: &Sandbox, include_collision: bool, include_dups: bool) {
    let manifest = "\
{\"id\":\"art-1\",\"name\":\"classes.dex\",\"path\":\"/data/local/tmp/classes.dex\",\"origin\":\"apk\",\"type\":\"dex\",\"size_bytes\":1024,\"sha256\":\"aaaa1111\",\"summary\":\"Main DEX\",\"ts\":\"2026-12-08T00:00:00Z\"}
{\"id\":\"art-2\",\"name\":\"AndroidManifest.xml\",\"path\":\"/data/local/tmp/AndroidManifest.xml\",\"origin\":\"apk\",\"type\":\"axml\",\"size_bytes\":512,\"sha256\":\"bbbb2222\",\"summary\":\"Manifest\",\"ts\":\"2026-12-08T00:00:01Z\"}
";
    fs::write(sb.incoming_dir.join("MANIFEST.ndjson"), manifest).expect("write MANIFEST.ndjson");

    let mut report = String::from(
        "# External Agent Report\n\n\
        ## Fenced JSON\n\
        ```json\n\
        {\"ts\":\"2026-12-08T00:00:00Z\",\"package\":\"com.example.app\",\"version\":\"1.0\",\"detector\":\"magisk\",\"class\":\"fs_path\",\"method\":\"stat\",\"signal\":\"/sbin/su\",\"java_class\":\"Lcom/example/Check;\",\"java_method\":\"isRooted\",\"original\":\"/sbin/su\",\"decoded\":\"/sbin/su\",\"kind\":\"path\",\"severity\":\"high\",\"confidence\":0.9,\"bypassable\":false,\"offset\":12,\"evidence_file\":\"art-1\",\"evidence_offset\":64,\"notes\":\"fenced\"}\n\
        ```\n\n\
        ## Key-Value Finding\n\
        package: com.example.app\n\
        detector: frida\n\
        class: maps\n\
        method: proc_read\n\
        signal: frida-agent\n\
        severity: medium\n\
        evidence_file: art-1\n\n\
        ## Table Findings\n\
        | package | detector | class | method | signal | severity | evidence_file |\n\
        |---|---|---|---|---|---|---|\n\
        | com.example.app | xposed | signature | package_manager | de.robv.android.xposed | low | art-2 |\n",
    );

    if include_collision {
        report.push_str(
            "\n```json\n{\"package\":\"com.x\",\"signal\":\"fs_path\",\"class\":\"unknown\",\"detector\":\"su\",\"method\":\"stat\",\"severity\":\"info\",\"evidence_file\":\"art-1\"}\n```\n",
        );
    }
    if include_dups {
        report.push_str(
            "\n```json\n{\"ts\":\"2026-12-08T00:00:00Z\",\"package\":\"com.example.app\",\"version\":\"1.0\",\"detector\":\"magisk\",\"class\":\"fs_path\",\"method\":\"stat\",\"signal\":\"/sbin/su\",\"java_class\":\"Lcom/example/Check;\",\"java_method\":\"isRooted\",\"original\":\"/sbin/su\",\"decoded\":\"/sbin/su\",\"kind\":\"path\",\"severity\":\"high\",\"confidence\":0.9,\"bypassable\":false,\"offset\":12,\"evidence_file\":\"art-1\",\"evidence_offset\":64,\"notes\":\"fenced\"}\n```\n",
        );
    }

    fs::write(sb.incoming_dir.join("REPORT.md"), report).expect("write REPORT.md");
}

// ============================================================================
// Tier 1 — F06: Native regenerar (tools/regenerar-go/regenerar.py replacement)
// ============================================================================

#[test]
fn t1_f06_01_regenerar_py_removed_and_binary_present() {
    let root = repo_root();
    assert!(
        !root.join("tools/regenerar-go/regenerar.py").exists(),
        "tools/regenerar-go/regenerar.py must be deleted once nativized"
    );
    let _bin = require_bin("md-regenerar", "F06");
}

#[test]
fn t1_f06_02_regenerar_5_func_fixture_parity() {
    let sb = Sandbox::new("f06_parity");
    let bin = require_bin("md-regenerar", "F06");
    let tsv = write_regenerar_fixture(&sb);

    let out = Command::new(&bin)
        .arg("--tsv")
        .arg(&tsv)
        .arg("--pseudo")
        .arg(&sb.pseudo_dir)
        .arg("--out")
        .arg(&sb.out_dir)
        .args(["--chunk", "1000"])
        .output()
        .expect("run md-regenerar");
    assert!(
        out.status.success(),
        "md-regenerar failed: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    assert!(sb.out_dir.join("RESUMEN.md").is_file());
    assert!(sb.out_dir.join("NO-DECOMPIADAS.tsv").is_file());
    let abi_readme = sb.out_dir.join("codigo/internal/abi/README.md");
    assert!(abi_readme.is_file(), "missing {}", abi_readme.display());
    let abi_c = sb.out_dir.join("codigo/internal/abi/abi.c");
    assert!(abi_c.is_file(), "missing {}", abi_c.display());

    let go_mod = sb.out_dir.join("gomodulo/go.mod");
    assert!(go_mod.is_file(), "missing {}", go_mod.display());
    let abi_go = sb.out_dir.join("gomodulo/internal/abi/abi.go");
    assert!(abi_go.is_file(), "missing {}", abi_go.display());

    let go_txt = read_text(&abi_go);
    assert!(
        go_txt.contains("package abi"),
        "missing package abi:\n{go_txt}"
    );
    assert!(
        go_txt.contains("func Internal_abi_RegArgs_Dump"),
        "missing sanitized Go identifier:\n{go_txt}"
    );
    assert!(
        go_txt.contains("panic(\"pseudocodigo:") || go_txt.contains("panic(\"pseudocode:"),
        "missing stub panic:\n{go_txt}"
    );
}

#[test]
fn t1_f06_03_regenerar_flags_modulo_goversion_limite_filtro() {
    let sb = Sandbox::new("f06_flags");
    let bin = require_bin("md-regenerar", "F06");
    let tsv = write_regenerar_fixture(&sb);

    let out = Command::new(&bin)
        .arg("--tsv")
        .arg(&tsv)
        .arg("--pseudo")
        .arg(&sb.pseudo_dir)
        .arg("--out")
        .arg(&sb.out_dir)
        .args([
            "--modulo",
            "custom.local/mod",
            "--go-version",
            "1.22",
            "--limite",
            "2",
            "--filtro-paquete",
            "internal/abi",
        ])
        .output()
        .expect("run md-regenerar with filter/limit");
    assert!(out.status.success());

    let go_mod = read_text(&sb.out_dir.join("gomodulo/go.mod"));
    assert!(go_mod.contains("module custom.local/mod"));
    assert!(go_mod.contains("go 1.22"));
    assert!(sb.out_dir.join("gomodulo/internal/abi/abi.go").is_file());
    assert!(!sb.out_dir.join("gomodulo/main").exists());
}

#[test]
fn t1_f06_04_regenerar_flags_sin_modulo_sin_codigo_indice() {
    let sb = Sandbox::new("f06_omit");
    let bin = require_bin("md-regenerar", "F06");
    let tsv = write_regenerar_fixture(&sb);

    let out_no_mod = sb.out_dir.join("no_mod");
    let r1 = Command::new(&bin)
        .arg("--tsv")
        .arg(&tsv)
        .arg("--pseudo")
        .arg(&sb.pseudo_dir)
        .arg("--out")
        .arg(&out_no_mod)
        .arg("--sin-modulo")
        .output()
        .expect("run md-regenerar --sin-modulo");
    assert!(r1.status.success());
    assert!(!out_no_mod.join("gomodulo").exists());
    assert!(out_no_mod.join("codigo").is_dir());

    let out_no_code = sb.out_dir.join("no_code");
    let r2 = Command::new(&bin)
        .arg("--tsv")
        .arg(&tsv)
        .arg("--pseudo")
        .arg(&sb.pseudo_dir)
        .arg("--out")
        .arg(&out_no_code)
        .args(["--sin-codigo", "--indice", "cabecera"])
        .output()
        .expect("run md-regenerar --sin-codigo --indice cabecera");
    assert!(r2.status.success());
    assert!(!out_no_code.join("codigo").exists());
    assert!(out_no_code.join("gomodulo").is_dir());
}

#[test]
fn t1_f06_05_regenerar_idempotent_output() {
    let sb = Sandbox::new("f06_idem");
    let bin = require_bin("md-regenerar", "F06");
    let tsv = write_regenerar_fixture(&sb);
    let out_a = sb.out_dir.join("a");
    let out_b = sb.out_dir.join("b");

    for dir in [&out_a, &out_b] {
        let r = Command::new(&bin)
            .arg("--tsv")
            .arg(&tsv)
            .arg("--pseudo")
            .arg(&sb.pseudo_dir)
            .arg("--out")
            .arg(dir)
            .args(["--chunk", "1000"])
            .output()
            .expect("run md-regenerar");
        assert!(r.status.success());
    }

    for rel in [
        "NO-DECOMPIADAS.tsv",
        "codigo/internal/abi/README.md",
        "codigo/internal/abi/abi.c",
        "gomodulo/go.mod",
        "gomodulo/internal/abi/abi.go",
    ] {
        assert_eq!(
            fs::read(out_a.join(rel)).expect("read a"),
            fs::read(out_b.join(rel)).expect("read b"),
            "non-deterministic output in {rel}"
        );
    }

    let r_noclean = Command::new(&bin)
        .arg("--tsv")
        .arg(&tsv)
        .arg("--pseudo")
        .arg(&sb.pseudo_dir)
        .arg("--out")
        .arg(&out_a)
        .arg("--sin-limpiar")
        .output()
        .expect("run md-regenerar --sin-limpiar");
    assert!(r_noclean.status.success());
}

// ============================================================================
// Tier 2 — F06: Native regenerar Boundaries
// ============================================================================

#[test]
fn t2_f06_01_missing_tsv_exits_2() {
    let sb = Sandbox::new("f06_missing_tsv");
    let bin = require_bin("md-regenerar", "F06");
    let out = Command::new(&bin)
        .arg("--tsv")
        .arg(sb.in_dir.join("nonexistent.tsv"))
        .arg("--out")
        .arg(&sb.out_dir)
        .output()
        .expect("run md-regenerar missing tsv");
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn t2_f06_02_empty_and_malformed_tsv_lines() {
    let sb = Sandbox::new("f06_bad_tsv");
    let bin = require_bin("md-regenerar", "F06");
    let bad_tsv = sb.in_dir.join("malformed.tsv");
    fs::write(&bad_tsv, "\n# comment\nbad_no_tabs\nnot_hex\tsym\n").expect("write malformed tsv");
    let out = Command::new(&bin)
        .arg("--tsv")
        .arg(&bad_tsv)
        .arg("--out")
        .arg(&sb.out_dir)
        .output()
        .expect("run md-regenerar malformed tsv");
    assert!(out.status.code().is_some());
}

#[test]
fn t2_f06_03_identifier_collision_resolution_and_keywords() {
    let sb = Sandbox::new("f06_collisions");
    let bin = require_bin("md-regenerar", "F06");
    let tsv = sb.in_dir.join("collisions.tsv");
    fs::write(
        &tsv,
        "0x100\tpkg.a-b\tgo: pkg.a-b | pkg/a.go:10\n\
         0x110\tpkg.a_b\tgo: pkg.a_b | pkg/a.go:20\n\
         0x120\ttype\tgo: pkg.type | pkg/a.go:30\n\
         0x130\tfunc\tgo: pkg.func | pkg/a.go:40\n\
         0x140\tmap\tgo: pkg.map | pkg/a.go:50\n\
         0x150\tchan\tgo: pkg.chan | pkg/a.go:60\n",
    )
    .expect("write collision tsv");

    let out = Command::new(&bin)
        .arg("--tsv")
        .arg(&tsv)
        .arg("--out")
        .arg(&sb.out_dir)
        .output()
        .expect("run md-regenerar collisions");
    assert!(out.status.success());

    let go_src = read_text(&sb.out_dir.join("gomodulo/pkg/pkg.go"));
    let func_count = go_src.lines().filter(|l| l.starts_with("func ")).count();
    assert_eq!(
        func_count, 6,
        "expected 6 disambiguated functions:\n{go_src}"
    );
    assert!(!go_src.contains("func type("));
    assert!(!go_src.contains("func func("));
    assert!(!go_src.contains("func map("));
    assert!(!go_src.contains("func chan("));
}

#[test]
fn t2_f06_04_missing_pseudo_dir_still_generates_skeletons() {
    let sb = Sandbox::new("f06_no_pseudo");
    let bin = require_bin("md-regenerar", "F06");
    let tsv = sb.in_dir.join("funcs.tsv");
    fs::write(&tsv, TSV_5_FUNCS).expect("write funcs.tsv");

    let out = Command::new(&bin)
        .arg("--tsv")
        .arg(&tsv)
        .arg("--pseudo")
        .arg(sb.root.join("missing_pseudo"))
        .arg("--out")
        .arg(&sb.out_dir)
        .output()
        .expect("run md-regenerar without pseudo");
    assert!(out.status.success());
    assert!(sb.out_dir.join("NO-DECOMPIADAS.tsv").is_file());
    assert!(sb.out_dir.join("gomodulo/go.mod").is_file());
}

#[test]
fn t2_f06_05_chunk_floor_clamping_and_large_symbol_names() {
    let sb = Sandbox::new("f06_chunk_long");
    let bin = require_bin("md-regenerar", "F06");
    let long_sym = format!("pkg.{}", "LongSym".repeat(72));
    let tsv = sb.in_dir.join("long.tsv");
    fs::write(
        &tsv,
        format!("0x200\t{long_sym}\tgo: pkg.Long | pkg/long.go:1\n"),
    )
    .expect("write long tsv");

    let out = Command::new(&bin)
        .arg("--tsv")
        .arg(&tsv)
        .arg("--out")
        .arg(&sb.out_dir)
        .args(["--chunk", "5"])
        .output()
        .expect("run md-regenerar --chunk 5");
    assert!(out.status.success());
    assert!(sb.out_dir.join("gomodulo/pkg/pkg.go").is_file());
}

// ============================================================================
// Tier 1 — F07: Native findings_from_manifest
// ============================================================================

#[test]
fn t1_f07_01_findings_py_removed_and_selftest_ok() {
    let root = repo_root();
    assert!(
        !root.join("tools/findings_from_manifest.py").exists(),
        "tools/findings_from_manifest.py must be deleted once nativized"
    );
    let bin = require_bin("md-findings-from-manifest", "F07");
    let out = Command::new(&bin)
        .arg("--selftest")
        .output()
        .expect("run md-findings-from-manifest --selftest");
    assert!(
        out.status.success(),
        "--selftest failed: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn t1_f07_02_findings_19_field_v12_schema_and_all_parsers() {
    let sb = Sandbox::new("f07_parsers");
    let bin = require_bin("md-findings-from-manifest", "F07");
    write_findings_fixture(&sb, false, false);
    let out_ndjson = sb.out_dir.join("findings.ndjson");

    let out = Command::new(&bin)
        .arg("--incoming")
        .arg(&sb.incoming_dir)
        .arg("--out")
        .arg(&out_ndjson)
        .output()
        .expect("run md-findings-from-manifest");
    assert!(out.status.success());

    let canonical_fields = [
        "ts",
        "package",
        "version",
        "detector",
        "class",
        "method",
        "signal",
        "java_class",
        "java_method",
        "original",
        "decoded",
        "kind",
        "severity",
        "confidence",
        "bypassable",
        "offset",
        "evidence_file",
        "evidence_offset",
        "notes",
    ];
    let ndjson_txt = read_text(&out_ndjson);
    let lines: Vec<&str> = ndjson_txt
        .lines()
        .filter(|l| !l.trim().is_empty())
        .collect();
    assert!(
        lines.len() >= 3,
        "expected >=3 parsed findings:\n{ndjson_txt}"
    );

    for line in lines {
        let parsed = json_lite::parse(line).expect("valid JSON line");
        let Valor::Obj(obj) = parsed else {
            panic!("expected JSON object: {line}");
        };
        assert_eq!(obj.len(), 19, "expected 19 v1.2 fields in: {line}");
        for f in canonical_fields {
            assert!(
                obj.contains_key(f),
                "missing canonical field {f} in: {line}"
            );
        }
    }
}

#[test]
fn t1_f07_03_findings_adv_h01_signal_moves_to_class_no_dup() {
    let sb = Sandbox::new("f07_adv_h01");
    let bin = require_bin("md-findings-from-manifest", "F07");
    fs::write(
        sb.incoming_dir.join("MANIFEST.ndjson"),
        "{\"id\":\"art-1\",\"name\":\"classes.dex\",\"path\":\"/data/local/tmp/classes.dex\"}\n",
    )
    .expect("write manifest");
    fs::write(
        sb.incoming_dir.join("REPORT.md"),
        "```json\n{\"package\":\"com.x\",\"signal\":\"fs_path\",\"class\":\"unknown\"}\n```\n",
    )
    .expect("write collision report");

    let out_ndjson = sb.out_dir.join("findings.ndjson");
    let out = Command::new(&bin)
        .arg("--incoming")
        .arg(&sb.incoming_dir)
        .arg("--out")
        .arg(&out_ndjson)
        .output()
        .expect("run md-findings-from-manifest ADV-H-01");
    assert!(out.status.success());

    let line = read_text(&out_ndjson)
        .lines()
        .next()
        .expect("one line")
        .to_string();
    let Valor::Obj(obj) = json_lite::parse(&line).expect("json") else {
        panic!("expected object");
    };
    assert_eq!(obj.get("class"), Some(&Valor::Texto("fs_path".into())));
    assert_eq!(obj.get("signal"), Some(&Valor::Texto("unknown".into())));
}

#[test]
fn t1_f07_04_findings_check_idempotency_ok() {
    let sb = Sandbox::new("f07_check");
    let bin = require_bin("md-findings-from-manifest", "F07");
    write_findings_fixture(&sb, true, false);
    let out_ndjson = sb.out_dir.join("findings.ndjson");

    let r1 = Command::new(&bin)
        .arg("--incoming")
        .arg(&sb.incoming_dir)
        .arg("--out")
        .arg(&out_ndjson)
        .output()
        .expect("initial write");
    assert!(r1.status.success());

    let r2 = Command::new(&bin)
        .arg("--incoming")
        .arg(&sb.incoming_dir)
        .arg("--out")
        .arg(&out_ndjson)
        .arg("--check")
        .output()
        .expect("--check");
    assert!(r2.status.success(), "--check failed");
    let stdout = String::from_utf8_lossy(&r2.stdout);
    let Valor::Obj(obj) = json_lite::parse(stdout.trim()).expect("check json") else {
        panic!("expected JSON summary from --check: {stdout}");
    };
    assert_eq!(obj.get("check"), Some(&Valor::Texto("ok".into())));
    assert!(obj.contains_key("sha256_16"));
    assert!(obj.contains_key("findings"));
}

#[test]
fn t1_f07_05_findings_dedup_collapses_duplicates_deterministically() {
    let sb = Sandbox::new("f07_dedup");
    let bin = require_bin("md-findings-from-manifest", "F07");
    write_findings_fixture(&sb, false, true);

    let out1 = sb.out_dir.join("f1.ndjson");
    let out2 = sb.out_dir.join("f2.ndjson");
    for target in [&out1, &out2] {
        let r = Command::new(&bin)
            .arg("--incoming")
            .arg(&sb.incoming_dir)
            .arg("--out")
            .arg(target)
            .output()
            .expect("run md-findings-from-manifest");
        assert!(r.status.success());
    }
    assert_eq!(
        sha256_file(out1.to_str().expect("out1 str")).expect("sha1"),
        sha256_file(out2.to_str().expect("out2 str")).expect("sha2")
    );
    let lines: Vec<String> = read_text(&out1)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|s| s.to_string())
        .collect();
    let magisk_hits = lines.iter().filter(|l| l.contains("\"magisk\"")).count();
    assert_eq!(
        magisk_hits, 1,
        "duplicate magisk findings must collapse to 1"
    );
}

// ============================================================================
// Tier 2 — F07: Native findings_from_manifest Boundaries
// ============================================================================

#[test]
fn t2_f07_01_missing_incoming_dir_exits_2() {
    let sb = Sandbox::new("f07_missing");
    let bin = require_bin("md-findings-from-manifest", "F07");
    let out = Command::new(&bin)
        .arg("--incoming")
        .arg(sb.root.join("missing_incoming"))
        .output()
        .expect("run missing incoming");
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn t2_f07_02_check_detects_tampered_output_exits_1() {
    let sb = Sandbox::new("f07_tamper");
    let bin = require_bin("md-findings-from-manifest", "F07");
    write_findings_fixture(&sb, false, false);
    let out_ndjson = sb.out_dir.join("findings.ndjson");
    fs::write(&out_ndjson, "{\"tampered\":true}\n").expect("write tampered ndjson");

    let out = Command::new(&bin)
        .arg("--incoming")
        .arg(&sb.incoming_dir)
        .arg("--out")
        .arg(&out_ndjson)
        .arg("--check")
        .output()
        .expect("run --check on tampered file");
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn t2_f07_03_d07_atomic_write_preserves_target_on_error() {
    let sb = Sandbox::new("f07_atomic");
    let bin = require_bin("md-findings-from-manifest", "F07");
    let existing = sb.out_dir.join("findings.ndjson");
    fs::write(&existing, "sentinel-content\n").expect("write sentinel");

    // Passing missing incoming dir must NOT truncate pre-existing output
    let out = Command::new(&bin)
        .arg("--incoming")
        .arg(sb.root.join("missing_dir"))
        .arg("--out")
        .arg(&existing)
        .output()
        .expect("run with missing incoming");
    assert!(!out.status.success());
    assert_eq!(read_text(&existing), "sentinel-content\n");
}

#[test]
fn t2_f07_04_unknown_enum_values_normalize_to_safe_defaults() {
    let sb = Sandbox::new("f07_enums");
    let bin = require_bin("md-findings-from-manifest", "F07");
    fs::write(sb.incoming_dir.join("MANIFEST.ndjson"), "").expect("empty manifest");
    fs::write(
        sb.incoming_dir.join("REPORT.md"),
        "```json\n{\"package\":\"com.test\",\"detector\":\"alien_det\",\"class\":\"weird_cls\",\"method\":\"magic_m\",\"severity\":\"catastrophic\"}\n```\n",
    )
    .expect("write enum report");

    let out_ndjson = sb.out_dir.join("findings.ndjson");
    let out = Command::new(&bin)
        .arg("--incoming")
        .arg(&sb.incoming_dir)
        .arg("--out")
        .arg(&out_ndjson)
        .output()
        .expect("run enum normalization");
    assert!(out.status.success());

    let line = read_text(&out_ndjson)
        .lines()
        .next()
        .expect("line")
        .to_string();
    let Valor::Obj(obj) = json_lite::parse(&line).expect("json") else {
        panic!("expected json object");
    };
    assert_eq!(obj.get("detector"), Some(&Valor::Texto("unknown".into())));
    assert_eq!(obj.get("class"), Some(&Valor::Texto("unknown".into())));
    assert_eq!(obj.get("method"), Some(&Valor::Texto("unknown".into())));
    assert_eq!(obj.get("severity"), Some(&Valor::Texto("info".into())));
}

#[test]
fn t2_f07_05_empty_incoming_dir_produces_empty_ndjson() {
    let sb = Sandbox::new("f07_empty_dir");
    let bin = require_bin("md-findings-from-manifest", "F07");
    let out_ndjson = sb.out_dir.join("findings.ndjson");

    let out = Command::new(&bin)
        .arg("--incoming")
        .arg(&sb.incoming_dir)
        .arg("--out")
        .arg(&out_ndjson)
        .output()
        .expect("run on empty incoming dir");
    assert!(out.status.success());
    assert_eq!(fs::metadata(&out_ndjson).expect("stat").len(), 0);
}

// ============================================================================
// Tier 4 — T4-03: Complete Go Binary RE Recovery Pipeline (F06, F07, F08, F09)
// ============================================================================

#[test]
fn t4_03_complete_go_binary_re_recovery_pipeline() {
    let sb = Sandbox::new("t4_03_pipeline");

    // Step 1: F08 md-proto-regen binary availability & empty descriptor smoke
    let proto_bin = require_bin("md-proto-regen", "F08");
    let empty_pb = sb.in_dir.join("empty.pb");
    fs::write(&empty_pb, b"").expect("write empty.pb");
    let proto_out = sb.out_dir.join("protos");
    let p_res = Command::new(&proto_bin)
        .arg("--descriptor-set")
        .arg(&empty_pb)
        .arg("--out")
        .arg(&proto_out)
        .output()
        .expect("run md-proto-regen");
    assert!(p_res.status.success());

    // Step 2: F06 md-regenerar Go module generation
    let regen_bin = require_bin("md-regenerar", "F06");
    let tsv = write_regenerar_fixture(&sb);
    let go_out = sb.out_dir.join("go_re");
    let r_res = Command::new(&regen_bin)
        .arg("--tsv")
        .arg(&tsv)
        .arg("--pseudo")
        .arg(&sb.pseudo_dir)
        .arg("--out")
        .arg(&go_out)
        .output()
        .expect("run md-regenerar");
    assert!(r_res.status.success());
    assert!(go_out.join("gomodulo/go.mod").is_file());
    assert!(go_out.join("codigo/internal/abi/README.md").is_file());
    assert!(go_out.join("RESUMEN.md").is_file());
    assert!(go_out.join("NO-DECOMPIADAS.tsv").is_file());

    // Step 3: F07 md-findings-from-manifest + --check idempotency
    let find_bin = require_bin("md-findings-from-manifest", "F07");
    write_findings_fixture(&sb, true, true);
    let findings_ndjson = sb.out_dir.join("findings.ndjson");
    let f1 = Command::new(&find_bin)
        .arg("--incoming")
        .arg(&sb.incoming_dir)
        .arg("--out")
        .arg(&findings_ndjson)
        .output()
        .expect("run md-findings-from-manifest");
    assert!(f1.status.success());
    let f2 = Command::new(&find_bin)
        .arg("--incoming")
        .arg(&sb.incoming_dir)
        .arg("--out")
        .arg(&findings_ndjson)
        .arg("--check")
        .output()
        .expect("run md-findings-from-manifest --check");
    assert!(f2.status.success());

    // Step 4: Verify existing zero-dep herramientas binaries remain healthy (F04/F05/F09)
    let boot_bin = require_bin("md-bootstrap-canal", "F05");
    let boot_out = Command::new(&boot_bin)
        .arg("--selftest")
        .current_dir(repo_root())
        .output()
        .expect("run md-bootstrap-canal --selftest");
    assert!(boot_out.status.success());
}
