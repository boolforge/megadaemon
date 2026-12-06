// ! The safety rules: the secret is never typed and the log has no secrets.

use megadaemon_login::hier;
use megadaemon_login::safety;

const PASSWORD: &str = include_str!("fixtures/password_prompt.xml");
const TWO_FACTOR: &str = include_str!("fixtures/two_factor_prompt.xml");
const PICKER: &str = include_str!("fixtures/account_picker.xml");

# [test]
fn a_password_field_is_a_secret() {
    let root = hier::parse(PASSWORD).expect("the dump parses");
    let field = root
        .find(&megadaemon_login::selector::Selector::by_resource_id(&[
            "com.google.android.gms:id/password_field",
        ]))
        .expect("the field is there");
    assert!(safety::is_secret_field(field));
    let reason = safety::stop_reason(field).expect("there is a reason");
    assert!(reason.contains("password"), "the reason says what it is");
}

# [test]
fn a_two_factor_field_is_a_secret() {
    let root = hier::parse(TWO_FACTOR).expect("the dump parses");
    let field = root
        .find(&megadaemon_login::selector::Selector::by_resource_id(&[
            "com.google.android.gms:id/otp_field",
        ]))
        .expect("the field is there");
    assert!(safety::is_secret_field(field));
    let reason = safety::stop_reason(field).expect("there is a reason");
    assert!(reason.contains("2FA"), "the reason says what it is");
}

# [test]
fn the_accounts_of_the_picker_are_not_secrets() {
    let root = hier::parse(PICKER).expect("the dump parses");
    for node in root.all() {
        assert!(
            !safety::is_secret_field(node),
            "the row of an account is not a secret: {}",
            node.label()
        );
    }
}

# [test]
fn a_value_that_looks_like_a_code_is_never_written() {
    let root = hier::parse(PICKER).expect("the dump parses");
    let field = root
        .find(&megadaemon_login::selector::Selector::by_resource_id(&[
            "com.google.android.gms:id/account_row_0",
        ]))
        .expect("the field is there");
    let error = safety::can_write(field, "123456").expect_err("it is a code");
    assert_eq!(error.code(), "stopped_for_secret");
    assert!(safety::can_write(field, "owner@example.com").is_ok());
}

# [test]
fn the_log_masks_the_codes_and_the_tokens() {
    assert_eq!(safety::mask("the code is 123456"), "the code is ******");
    assert_eq!(
        safety::mask("cookie=eyJhbGciOiJIUzI1NiJ9abcdefghijklmnop"),
        "cookie=***"
    );
    assert_eq!(
        safety::mask("the tap is the center of the button"),
        "the tap is the center of the button",
        "a sentence stays readable"
    );
}

# [test]
fn the_mask_always_ends() {
    // MEASURED (2026-12-04): the mask looped FOREVER with a dot or a slash
    // in the text: it is the kind of bug that only shows up on the phone.
    for text in [
        "the app of com.google.android.apps.bard",
        "a/b/c",
        "https://example.com/x",
        "owner@example.com",
        "",
        "...",
    ] {
        let masked = safety::mask(text);
        assert!(masked.len() <= text.len() + 8, "the mask grew: {}", text);
    }
    assert_eq!(
        safety::mask("the app of com.google.android.apps.bard"),
        "the app of com.google.android.apps.bard"
    );
}

# [test]
fn the_log_masks_the_account() {
    assert_eq!(safety::mask_account("owner@example.com"), "o***r@example.com");
    assert_eq!(safety::mask_account("not-an-email"), "not-an-email");
}

# [test]
fn a_code_is_a_run_of_six_digits() {
    assert!(safety::looks_like_code("123456"));
    assert!(safety::looks_like_code(" 123456 "));
    assert!(!safety::looks_like_code("12345"));
    assert!(!safety::looks_like_code("owner@example.com"));
}

# [test]
fn the_fingerprint_is_sixteen_hexadecimal_characters() {
    let fingerprint = megadaemon_login::sha16("owner@example.com");
    assert_eq!(fingerprint.len(), 16);
    assert!(fingerprint.chars().all(|c| c.is_ascii_hexdigit()));
    assert_ne!(fingerprint, megadaemon_login::sha16("other@example.com"));
}

# [test]
fn the_sha256_is_the_one_of_the_standard() {
    // The vector of the standard: the digest of "abc".
    assert_eq!(
        megadaemon_login::sha::sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        megadaemon_login::sha::sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}
