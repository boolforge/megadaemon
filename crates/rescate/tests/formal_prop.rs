//! Formal-verification lane: the invariants of the SHA-256 verification of
//! a downloaded release (the crate that installs the binary of the daemon).

use megadaemon_rescate::checksum;
use megadaemon_rescate::release::{choose_assets, parse_release, Asset, Release};
use std::path::PathBuf;

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        if n == 0 {
            0
        } else {
            self.next() % n
        }
    }
    fn ascii(&mut self, n: usize) -> String {
        let mut s = String::new();
        for _ in 0..n {
            let c = self.below(95) as u8 + 32;
            s.push(c as char);
        }
        s
    }
}

#[test]
fn el_sha256_coincide_con_los_vectors_del_nist() {
    assert_eq!(
        checksum::sha256_bytes(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        checksum::sha256_bytes(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        checksum::sha256_bytes(b"The quick brown fox jumps over the lazy dog"),
        "d7a8fbb307d7809469ca9abcb0082e4f8d5651e46d3cdb762d02d0bf37c9e592"
    );
}

#[test]
fn solo_una_culexa_de_64_caracteres_es_un_sha256() {
    let mut rng = Rng::new(3);
    for _ in 0..20000 {
        let n = 1 + rng.below(80) as usize;
        let s = rng.ascii(n);
        let esperado = s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit());
        assert_eq!(checksum::is_sha256(&s), esperado, "the string {s:?}");
    }
    assert!(checksum::is_sha256(&"a".repeat(64)));
    assert!(checksum::is_sha256(&"A".repeat(64)));
    assert!(!checksum::is_sha256(&"a".repeat(63)));
    assert!(!checksum::is_sha256(&"a".repeat(65)));
    assert!(!checksum::is_sha256(&"g".repeat(64)));
}

#[test]
fn el_analizador_tolera_los_formatos_pero_no_un_hash_ilegible() {
    let hash = "a".repeat(64);
    // The format of sha256sum: two spaces.
    let c = checksum::parse_checksum(&format!("{hash}  binario")).unwrap();
    assert_eq!(c.sha256, hash);
    assert_eq!(c.file_name.as_deref(), Some("binario"));
    // One space.
    let c = checksum::parse_checksum(&format!("{hash} binario")).unwrap();
    assert_eq!(c.sha256, hash);
    // The marker of the binary mode.
    let c = checksum::parse_checksum(&format!("{hash} *binario")).unwrap();
    assert_eq!(c.file_name.as_deref(), Some("binario"));
    // CRLF.
    let c = checksum::parse_checksum(&format!("{hash}  binario\r\n")).unwrap();
    assert_eq!(c.sha256, hash);
    // A path: only the name matters.
    let c = checksum::parse_checksum(&format!("{hash}  dist/binario")).unwrap();
    assert_eq!(c.file_name.as_deref(), Some("binario"));
    // A hash with no name.
    let c = checksum::parse_checksum(&hash).unwrap();
    assert_eq!(c.sha256, hash);
    assert_eq!(c.file_name, None);
    // Uppercase is normalized.
    let c = checksum::parse_checksum(&format!("{}  binario", "A".repeat(64))).unwrap();
    assert_eq!(c.sha256, "a".repeat(64));
    // A comment is skipped, the first content line wins.
    let c = checksum::parse_checksum(&format!("# un comentario\n\n{hash}  binario")).unwrap();
    assert_eq!(c.sha256, hash);
    // An empty file is an error.
    assert!(checksum::parse_checksum("").is_err());
    assert!(checksum::parse_checksum("# only comments\n").is_err());
    // A hash that is not 64 hexadecimal characters is an ERROR (never accepted).
    assert!(checksum::parse_checksum("abc  binario").is_err());
    assert!(checksum::parse_checksum(&format!("{}  binario", "z".repeat(64))).is_err());
    assert!(checksum::parse_checksum(&format!("{}  binario", "a".repeat(63))).is_err());
}

#[test]
fn la_verificacion_es_exacta_y_falla_cerrada() {
    let datos = b"contenido";
    let bueno = checksum::sha256_bytes(datos);
    assert!(checksum::verify_bytes(datos, &bueno).ok);
    // The expected hash is normalized (trim + case).
    assert!(checksum::verify_bytes(datos, &bueno.to_uppercase()).ok);
    assert!(checksum::verify_bytes(datos, &format!(" {bueno} ")).ok);
    // Any other hash fails.
    assert!(!checksum::verify_bytes(datos, &"0".repeat(64)).ok);
    // An empty expectation fails (it never matches by accident).
    assert!(!checksum::verify_bytes(datos, "").ok);
    // A truncated expectation fails.
    assert!(!checksum::verify_bytes(datos, &bueno[..63]).ok);
}

#[test]
fn el_binario_y_su_checksum_vienen_del_mismo_build() {
    // MEASURED (2026-12-11, the integration): the CI publishes the assets
    // with the TARGET in the name (megadaemon-core-android-arm64-x86_64)
    // and, next to it, the same name with the short commit of the build
    // (...-x86_64-1a2b3c4).  The base of the query therefore carries the target
    // too: that is the name the installer asks for.
    let assets = vec![
        Asset {
            name: "megadaemon-core-android-arm64-x86_64-1a2b3c4".to_string(),
            id: 1,
            url: "u1".to_string(),
            size: 10,
        },
        Asset {
            name: "megadaemon-core-android-arm64-x86_64-1a2b3c4.sha256".to_string(),
            id: 2,
            url: "u2".to_string(),
            size: 10,
        },
        Asset {
            name: "megadaemon-core-android-arm64-x86_64".to_string(),
            id: 3,
            url: "u3".to_string(),
            size: 10,
        },
        Asset {
            name: "megadaemon-core-android-arm64-x86_64.sha256".to_string(),
            id: 4,
            url: "u4".to_string(),
            size: 10,
        },
    ];
    let release = Release {
        tag: "v1a2b3c4".to_string(),
        assets,
    };
    // The exact name wins.
    let elegido = choose_assets(&release, "megadaemon-core-android-arm64-x86_64").unwrap();
    assert_eq!(elegido.binary.name, "megadaemon-core-android-arm64-x86_64");
    assert_eq!(
        elegido.checksum.name,
        "megadaemon-core-android-arm64-x86_64.sha256"
    );
    // Without the exact name, the variant with the short commit wins, and
    // the checksum is the one that carries ITS name.
    let release_sin_exacto = Release {
        tag: "v1a2b3c4".to_string(),
        assets: vec![
            Asset {
                name: "megadaemon-core-android-arm64-x86_64-1a2b3c4".to_string(),
                id: 1,
                url: "u1".to_string(),
                size: 10,
            },
            Asset {
                name: "megadaemon-core-android-arm64-x86_64-1a2b3c4.sha256".to_string(),
                id: 2,
                url: "u2".to_string(),
                size: 10,
            },
        ],
    };
    let elegido = choose_assets(&release_sin_exacto, "megadaemon-core-android-arm64-x86_64")
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        elegido.binary.name,
        "megadaemon-core-android-arm64-x86_64-1a2b3c4"
    );
    assert_eq!(
        elegido.checksum.name,
        "megadaemon-core-android-arm64-x86_64-1a2b3c4.sha256"
    );
    // A release without the checksum is an ERROR (nothing is installed).
    let release = Release {
        tag: "v1".to_string(),
        assets: vec![Asset {
            name: "megadaemon-core-android-arm64".to_string(),
            id: 1,
            url: "u".to_string(),
            size: 0,
        }],
    };
    assert!(choose_assets(&release, "megadaemon-core-android-arm64").is_err());
}

#[test]
fn la_instalacion_no_escribe_nada_con_un_sha_distinto() {
    let dir = std::env::current_dir()
        .unwrap()
        .join("target")
        .join("formal-prop")
        .join("install");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let fuente = dir.join("fuente");
    std::fs::write(&fuente, b"un binario cualquiera").unwrap();
    let sha = checksum::sha256_file(&fuente).unwrap();
    // The right hash: it is installed.
    let destino = dir.join("ok");
    std::fs::create_dir_all(&destino).unwrap();
    let informe = megadaemon_rescate::install::install_atomically(&destino, &fuente, &sha);
    assert!(informe.is_ok(), "{:?}", informe.err());
    // The wrong hash: NOTHING is written.
    let destino2 = dir.join("ko");
    std::fs::create_dir_all(&destino2).unwrap();
    let informe = megadaemon_rescate::install::install_atomically(
        &destino2,
        &fuente,
        &"0".repeat(64),
    );
    assert!(informe.is_err(), "the install accepted a wrong sha256");
    let contenido: Vec<_> = std::fs::read_dir(&destino2).unwrap().flatten().collect();
    assert!(
        contenido.is_empty(),
        "something was written with a wrong sha256: {:?}",
        contenido.len()
    );
}

#[test]
fn el_json_de_la_release_se_lee_sin_panics() {
    let mut rng = Rng::new(9);
    for _ in 0..2000 {
        let n = 1 + rng.below(120) as usize;
        let s = rng.ascii(n);
        let _ = parse_release(&s);
    }
    // A release without assets is a release without assets (not an error).
    let r = parse_release("{\"tag_name\":\"v1\"}").unwrap();
    assert_eq!(r.tag, "v1");
    assert!(r.assets.is_empty());
    // A JSON that is not an object is an error.
    assert!(parse_release("[]").is_err());
    assert!(parse_release("not json").is_err());
}