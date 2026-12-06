// ! The recipes as data: they load, they are marked and they are honest.

use megadaemon_login::recipe::{builtin_recipes, load_recipes, Recipe};
use megadaemon_login::selector::ACCOUNT_PLACEHOLDER;

# [test]
fn the_builtin_recipes_load() {
    let recipes = builtin_recipes().expect("the recipes load");
    assert_eq!(recipes.len(), 7, "one recipe per app of the owner");
    for app in [
        "gemini", "minimax", "grok", "chatgpt", "kimi", "claude", "manus",
    ] {
        assert!(
            Recipe::for_app(&recipes, app).is_some(),
            "there is a recipe for {}",
            app
        );
    }
}

# [test]
fn no_recipe_claims_to_be_verified() {
    let recipes = builtin_recipes().expect("the recipes load");
    for recipe in &recipes {
        assert!(
            !recipe.verified,
            "{} is NOT VERIFIED until it runs on the phone",
            recipe.app
        );
        assert!(
            recipe.note.contains("NOT VERIFIED"),
            "{} says what is not verified",
            recipe.app
        );
    }
}

# [test]
fn the_packages_the_repository_knows_are_the_ones_of_the_recipes() {
    let recipes = builtin_recipes().expect("the recipes load");
    let package = |app: &str| {
        Recipe::for_app(&recipes, app)
            .expect("the recipe is there")
            .package
            .clone()
    };
    // MEASURED 2026-12-04 (lane login): these packages answer to "pm
    // path" on the phone of the owner.
    assert_eq!(package("gemini"), "com.google.android.apps.bard");
    assert_eq!(package("chatgpt"), "com.openai.chatgpt");
    assert_eq!(package("claude"), "com.anthropic.claude");
    assert_eq!(package("kimi"), "com.moonshot.kimichat");
    assert_eq!(package("grok"), "ai.x.grok");
    assert_eq!(package("minimax"), "com.minimax.ai");
    // The app of Manus is NOT INSTALLED on the phone and the id of its
    // package is unknown: the package is empty on purpose.
    assert_eq!(package("manus"), "");
}

# [test]
fn the_package_of_the_installed_apps_is_marked_as_measured() {
    let recipes = builtin_recipes().expect("the recipes load");
    let measured = |app: &str| {
        Recipe::for_app(&recipes, app)
            .expect("the recipe is there")
            .package_verified
    };
    for app in ["gemini", "chatgpt", "claude", "kimi", "grok", "minimax"] {
        assert!(measured(app), "{} has its package MEASURED", app);
    }
    assert!(
        !measured("manus"),
        "the package of Manus is still NOT VERIFIED"
    );
}

# [test]
fn every_recipe_uses_the_placeholder_of_the_account() {
    let recipes = builtin_recipes().expect("the recipes load");
    for recipe in &recipes {
        let uses = recipe.steps.iter().any(|step| {
            let selector = match step {
                megadaemon_login::recipe::Step::Tap { selector, .. }
                | megadaemon_login::recipe::Step::TapIfThere { selector, .. }
                | megadaemon_login::recipe::Step::Write { selector, .. }
                | megadaemon_login::recipe::Step::Wait { selector, .. }
                | megadaemon_login::recipe::Step::WaitIfThere { selector, .. } => Some(selector),
                _ => None,
            };
            selector.map(|s| s.uses_account()).unwrap_or(false)
        });
        assert!(
            uses,
            "{} picks the account with the placeholder, never with a hardcoded email",
            recipe.app
        );
    }
}

# [test]
fn no_recipe_hardcodes_an_email() {
    let document = megadaemon_login::recipe::RECIPES_JSON;
    assert!(
        !document.contains("@gmail.com") && !document.contains("@example.com"),
        "there is no email written in the recipes"
    );
    assert!(
        document.contains(ACCOUNT_PLACEHOLDER),
        "the recipes use the placeholder"
    );
}

# [test]
fn every_recipe_harvests_the_session_at_the_end() {
    let recipes = builtin_recipes().expect("the recipes load");
    for recipe in &recipes {
        let last = recipe.steps.last().expect("the recipe has steps");
        assert!(
            matches!(last, megadaemon_login::recipe::Step::Harvest { .. }),
            "{} ends with the harvest",
            recipe.app
        );
    }
}

# [test]
fn a_broken_document_is_an_error() {
    let error = load_recipes("{\"recipes\": [{\"app\": \"x\"}]}")
        .expect_err("the recipe has no steps");
    assert_eq!(error.code(), "recipe_invalid");
}
