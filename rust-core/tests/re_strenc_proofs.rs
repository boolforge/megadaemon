//! Pruebas del descifrado de strings (`re_strenc`).
//!
//! What is proven: that the engine recovers the plain text **from the text
//! encryption**, and that the round trip test **fails** when it should fail
//! (i.e. an untested decryption is not published as plaintext).

use megadaemon_core::re_strenc::{
    decrypt, detect, encrypt, printable_ratio, prove, DetectOptions, Transform,
};

fn opts() -> DetectOptions {
    DetectOptions {
        min_len: 6,
        max_keys: 8,
        min_printable: 0.9,
        max_bytes: 1 << 20,
    }
}

#[test]
fn la_ida_y_vuelta_es_exacta() {
    let texto = b"password=admin123";
    for t in [
        Transform::XorByte(0x5a),
        Transform::AddByte(0x11),
        Transform::XorRolling(0x07),
        Transform::RolXor { rot: 3, key: 0x22 },
    ] {
        let cifrado = encrypt(texto, &t);
        assert_ne!(cifrado, texto.to_vec());
        let (proof, plano) = prove(&cifrado, &t);
        assert!(proof.round_trip, "{}: {proof:?}", t.label());
        assert!(proof.passed, "{}: {proof:?}", t.label());
        assert_eq!(plano, texto.to_vec());
    }
}

#[test]
fn detecta_un_string_cifrado_con_xor() {
    let texto = b"com.agy.app/MODEL_PLACEHOLDER_M319";
    let cifrado = encrypt(texto, &Transform::XorByte(0x5a));
    // It is mixed with noise so that the detector has to find the spread.
    let mut datos = vec![0x00u8; 64];
    datos.extend_from_slice(&cifrado);
    datos.extend_from_slice(&[0x00u8; 32]);

    let r = detect(&datos, &opts());
    let hit = r
        .found
        .iter()
        .find(|s| s.plaintext.contains("MODEL_PLACEHOLDER"))
        .expect("deberia encontrar el string cifrado");
    assert!(hit.plaintext.contains("com.agy.app"));
    assert!(hit.printable_ratio > 0.9);
    assert_eq!(hit.transform, Transform::XorByte(0x5a));
}

#[test]
fn detecta_un_string_cifrado_con_suma() {
    let texto = b"custom_models.json";
    let cifrado = encrypt(texto, &Transform::AddByte(0x33));
    let mut datos = vec![0xffu8; 32];
    datos.extend_from_slice(&cifrado);

    let r = detect(&datos, &opts());
    assert!(
        r.found
            .iter()
            .any(|s| s.plaintext.contains("custom_models")),
        "no lo encontro: {:?}",
        r.found
    );
}

#[test]
fn una_clave_equivocada_no_recupera_el_texto_original() {
    // HONEST LIMIT: the test certifies that the transformation is involutive and
    // that the text is valid, but NOT that the key is the only one possible
    // (`'a'^1 == 'b'` ⇒ una clave cercana tambien da texto imprimible).  Lo que
    // If it can be demanded, it is that it NOT recover the original text.
    let texto = b"secreto-de-prueba";
    let cifrado = encrypt(texto, &Transform::XorByte(0x5a));
    let (proof, plano) = prove(&cifrado, &Transform::XorByte(0x5b));
    assert_ne!(
        plano,
        texto.to_vec(),
        "la clave equivocada no puede dar el original"
    );
    // The round trip is fulfilled (XOR is involutive) ⇒ that is why the test
    // It also declares that it is not the only possible key.
    assert!(proof.round_trip);
}

#[test]
fn una_clave_lejana_no_pasa_la_prueba() {
    let texto = b"secreto-de-prueba";
    let cifrado = encrypt(texto, &Transform::XorByte(0x5a));
    let (proof, _) = prove(&cifrado, &Transform::XorByte(0x00));
    assert!(!proof.passed, "{proof:?}");
}

#[test]
fn la_proporcion_imprimible_se_mide() {
    assert_eq!(printable_ratio(b"hola mundo"), 1.0);
    assert!(printable_ratio(&[0x00, 0x01, 0x02, 0x03]) < 0.5);
}

#[test]
fn el_bloque_se_corta_y_se_declara() {
    let datos = vec![0u8; 5000];
    let o = DetectOptions {
        max_bytes: 1024,
        ..opts()
    };
    let r = detect(&datos, &o);
    assert!(r.truncated);
    assert_eq!(r.scanned_bytes, 1024);
}

#[test]
fn el_descifrado_es_la_inversa_del_cifrado() {
    let texto = b"rot-xor";
    let t = Transform::RolXor { rot: 5, key: 0x99 };
    assert_eq!(decrypt(&encrypt(texto, &t), &t), texto.to_vec());
}
