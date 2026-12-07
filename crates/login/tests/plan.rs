// ! The plan: what a step means for the phone.

use megadaemon_login::account::AccountRef;
use megadaemon_login::hier;
use megadaemon_login::plan::{plan_step, Command, Context};
use megadaemon_login::recipe::Step;
use megadaemon_login::selector::Selector;

const PICKER: &str = include_str!("fixtures/account_picker.xml");
const APP: &str = include_str!("fixtures/app_screen.xml");
const PASSWORD: &str = include_str!("fixtures/password_prompt.xml");

fn ctx() -> Context {
    Context::with_account(
        "com.google.android.apps.bard",
        "gemini",
        Some(AccountRef::from_email("gemini", "owner@example.com")),
    )
}

# [test]
fn a_tap_becomes_the_center_of_the_node() {
    let root = hier::parse(APP).expect("the dump parses");
    let step = Step::Tap {
        selector: Selector::by_text(&["Sign in with Google"]),
        note: "the Google button".to_string(),
    };
    let plan = plan_step(&step, &root, &ctx()).expect("the plan is built");
    assert_eq!(
        plan,
        vec![Command::Tap { x: 540, y: 960 }],
        "the tap is the center of the button"
    );
}

# [test]
fn a_tap_of_a_node_that_is_not_there_is_an_error() {
    let root = hier::parse(APP).expect("the dump parses");
    let step = Step::Tap {
        selector: Selector::by_text(&["Continue with Google"]),
        note: "the Google button".to_string(),
    };
    let error = plan_step(&step, &root, &ctx()).expect_err("the node is not there");
    assert_eq!(error.code(), "node_not_found");
}

# [test]
fn the_account_that_is_tapped_is_the_configured_one() {
    let root = hier::parse(PICKER).expect("the dump parses");
    let step = Step::Tap {
        selector: Selector::by_text(&["${cuenta}"]),
        note: "the account of the owner".to_string(),
    };
    let plan = plan_step(&step, &root, &ctx()).expect("the plan is built");
    assert_eq!(
        plan,
        vec![Command::Tap { x: 540, y: 460 }],
        "the tap is the row of owner@example.com, not the first row"
    );
}

# [test]
fn the_account_is_never_guessed() {
    let root = hier::parse(PICKER).expect("the dump parses");
    let step = Step::Tap {
        selector: Selector::by_text(&["${cuenta}"]),
        note: "the account of the owner".to_string(),
    };
    let other = Context::with_account(
        "com.google.android.apps.bard",
        "gemini",
        Some(AccountRef::from_email("gemini", "nobody@example.com")),
    );
    let error = plan_step(&step, &root, &other).expect_err("the account is not on the screen");
    assert_eq!(error.code(), "wrong_account");
}

# [test]
fn without_a_configured_account_the_driver_stops() {
    let root = hier::parse(PICKER).expect("the dump parses");
    let step = Step::Tap {
        selector: Selector::by_text(&["${cuenta}"]),
        note: "the account of the owner".to_string(),
    };
    let empty = Context::new("com.google.android.apps.bard");
    let error = plan_step(&step, &root, &empty).expect_err("there is no account");
    assert_eq!(error.code(), "no_account_configured");
}

# [test]
fn the_password_field_is_never_written_in() {
    let root = hier::parse(PASSWORD).expect("the dump parses");
    let step = Step::Write {
        selector: Selector::by_resource_id(&["com.google.android.gms:id/password_field"]),
        value: "hunter2".to_string(),
        note: "never".to_string(),
    };
    let error = plan_step(&step, &root, &ctx()).expect_err("it is a password");
    assert_eq!(error.code(), "stopped_for_secret");
    assert!(error.is_stop());
}

// / The programs of a shell template.
///
/// The template is cut at the separators of the shell ("&&", "||" and ";")
/// and NOT at a single "&" or "|": the redirections ("2>&1") would break
// / the cut.
fn programs_of(template: &str) -> Vec<String> {
    let bytes = template.as_bytes();
    let mut parts: Vec<&str> = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b';' {
            parts.push(&template[start..i]);
            i += 1;
            start = i;
            continue;
        }
        if i + 1 < bytes.len() && (&bytes[i..i + 2] == b"&&" || &bytes[i..i + 2] == b"||") {
            parts.push(&template[start..i]);
            i += 2;
            start = i;
            continue;
        }
        i += 1;
    }
    parts.push(&template[start..]);
    parts
        .iter()
        .filter_map(|part| {
            let words: Vec<&str> = part.split_whitespace().collect();
            if words.is_empty() {
                return None;
            }
            // "cmd uiautomator" is one program with two words.
            if words[0] == "cmd" {
                return Some(format!("{} {}", words[0], words.get(1).copied().unwrap_or("")));
            }
            Some(words[0].to_string())
        })
        .collect()
}

# [test]
fn the_commands_only_use_the_allowed_programs() {
    let commands = vec![
        Command::Dump,
        Command::Launch {
            package: "com.google.android.apps.bard".to_string(),
        },
        Command::Tap { x: 1, y: 2 },
        Command::Write {
            value: "owner@example.com".to_string(),
        },
        Command::Key {
            code: "KEYCODE_ENTER".to_string(),
        },
        Command::Screenshot {
            path: "/data/local/tmp/megadaemon/login-evidence/01.png".to_string(),
        },
        Command::DumpViews {
            package: "com.google.android.apps.bard".to_string(),
        },
    ];
    for command in commands {
        let Some((template, _)) = command.template() else {
            continue;
        };
        for program in programs_of(template) {
            assert!(
                megadaemon_login::plan::ALLOWED_PROGRAMS.contains(&program.as_str()),
                "the template runs a program that is not allowed ({}): {}",
                program,
                template
            );
        }
        assert!(
            !template.contains("curl")
                && !template.contains("wget")
                && !template.contains("nc ")
                && !template.contains("rm "),
            "the template sends something or deletes something: {}",
            template
        );
    }
}

# [test]
fn the_screenshot_goes_to_the_evidence_directory() {
    let root = hier::parse(APP).expect("the dump parses");
    let step = Step::Screenshot {
        name: "01-gemini-start".to_string(),
        note: "the evidence".to_string(),
    };
    let plan = plan_step(&step, &root, &ctx()).expect("the plan is built");
    assert_eq!(
        plan,
        vec![Command::Screenshot {
            path: "/data/local/tmp/megadaemon/login-evidence/01-gemini-start.png".to_string(),
        }]
    );
}

# [test]
fn an_optional_tap_of_a_node_that_is_not_there_does_nothing() {
    let root = hier::parse(APP).expect("the dump parses");
    let step = Step::TapIfThere {
        selector: Selector::by_text(&["Next"]),
        note: "the confirm".to_string(),
    };
    let plan = plan_step(&step, &root, &ctx()).expect("the plan is built");
    assert!(plan.is_empty(), "there is nothing to tap");
}

# [test]
fn the_account_is_not_tapped_when_the_screen_cannot_be_checked() {
    // MEASURED (2026-12-04, lane login): the hierarchy of the ActivityManager
    // has no text, so the row of the account cannot be verified.  drivers
    // does NOT tap a row that it cannot check: it stops and says what the
    // owner has to tap.
    const VIEWS: &str = include_str!("fixtures/dumpsys_chatgpt.xml");
    let root = hier::parse(VIEWS).expect("the dump parses");
    let step = Step::Tap {
        selector: Selector::by_text(&["${cuenta}"]),
        note: "the account of the owner".to_string(),
    };
    let error = plan_step(&step, &root, &ctx()).expect_err("it cannot be verified");
    assert_eq!(error.code(), "account_not_verifiable");
    assert!(
        error.to_string().contains("owner"),
        "the error says what the owner has to do: {}",
        error
    );
}
