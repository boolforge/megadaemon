//! The bank of md-flash: the knobs, the plan, the progress and the
//! handshake against the FAKE device (the mock of samloader-odin: no phone,
//! no USB, no network).

use megadaemon_flash::{JsonProgress, Knobs};
use samloader_odin::{create_backend, FlashProgress, OdinConnection, UsbBackendOption};
use std::process::Command;

/// The arguments of a test.
fn args(lista: &[&str]) -> Vec<String> {
    lista.iter().map(|s| s.to_string()).collect()
}

#[test]
fn the_flags_become_the_knobs() {
    let k = Knobs::from_args(&args(&[
        "--packages",
        "a.tar.md5,b.tar.md5",
        "--partitions",
        "boot=boot.img,recovery.img",
        "--pit",
        "phone.pit",
        "--erase",
        "--sales-code",
        "AMO",
        "--reboot-mode",
        "normal",
        "--auto-reboot",
        "--redownload",
        "--skip-size-check",
        "--skip-md5",
        "--confirm",
        "--timeout",
        "30",
    ]))
    .expect("the flags should parse");
    assert_eq!(k.packages, vec!["a.tar.md5", "b.tar.md5"]);
    assert_eq!(k.partitions.len(), 2);
    assert_eq!(k.partitions[0].0, Some("boot".to_string()));
    assert_eq!(k.partitions[1].0, None);
    assert!(k.erase && k.auto_reboot && k.redownload);
    assert!(k.skip_size_check && k.skip_md5 && k.confirm);
    assert_eq!(k.sales_code, Some("AMO".to_string()));
    assert_eq!(k.reboot_mode, "normal");
    assert_eq!(k.timeout_s, 30);
}

#[test]
fn an_unknown_flag_is_an_error() {
    let r = Knobs::from_args(&args(&["--telepatia"]));
    assert!(r.is_err(), "an unknown flag must be an error");
}

#[test]
fn the_plan_says_what_it_would_do() {
    let k = Knobs::from_args(&args(&["--packages", "a.tar.md5", "--erase"])).unwrap();
    let plan = k.plan().join("\n");
    assert!(plan.contains("package a.tar.md5"), "{plan}");
    assert!(plan.contains("erase download"), "{plan}");
}

#[test]
fn the_progress_is_one_json_line_per_event() {
    let p = JsonProgress { humano: false };
    use samloader_odin::FlashEvent;
    p.on_event(FlashEvent::PartitionStart {
        name: "boot",
        size: 42,
    });
    p.on_event(FlashEvent::PartitionEnd("boot"));
    p.on_event(FlashEvent::PartitionFail("recovery"));
}

#[test]
fn the_mock_device_answers_the_handshake() {
    // The MOCK backend of samloader-odin: the protocol without a phone.
    let usb = create_backend(UsbBackendOption::Mock, false, false).expect("the mock backend");
    let mut conexion = OdinConnection::new(usb);
    conexion.init().expect("the handshake should answer");
    let mut sesion = conexion.begin_session().expect("the session should start");
    sesion.end_session().expect("the session should end");
}

#[test]
fn the_dry_run_writes_nothing_and_says_what_it_would_do() {
    // The binary WITHOUT --confirm: the plan and NOTHING else (the phone is
    // not even opened).
    let salida = Command::new(env!("CARGO_BIN_EXE_md-flash"))
        .args(["--packages", "a.tar.md5"])
        .output()
        .expect("the tool should run");
    let texto = String::from_utf8_lossy(&salida.stdout).to_string();
    assert!(salida.status.success(), "the dry-run is not a failure");
    assert!(texto.contains("DRY-RUN"), "{texto}");
    assert!(texto.contains("package a.tar.md5"), "{texto}");
}

#[test]
fn a_failure_is_not_a_success() {
    // The flash WITHOUT the device (and without --confirm it is a dry-run,
    // so the failure has to come from the flags).
    let salida = Command::new(env!("CARGO_BIN_EXE_md-flash"))
        .args(["--telepatia"])
        .output()
        .expect("the tool should run");
    assert!(!salida.status.success(), "a broken command line must NOT exit 0");
}
