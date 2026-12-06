// ! The STATE of the login automation: what recipes there are and how
// ! far they are verified.

use crate::recipe::Recipe;

// / What the driver knows about one app.
#[derive(Clone, Debug, PartialEq)]
pub struct AppState {
    // / The key of the app.
    pub app: String,
    // / The name of the app.
    pub label: String,
    // / The package of the app on Android (it may be empty: it is NOT
    /// VERIFIED).
    pub package: String,
    // / Was the package MEASURED on the phone?
    pub package_verified: bool,
    // / Is the recipe verified against the real screen of the phone?
    pub verified: bool,
    // / How many steps the recipe has.
    pub steps: usize,
    // / What is known about the recipe.
    pub note: String,
}

// / The state of every recipe.
pub fn state_of_recipes(recipes: &[Recipe]) -> Vec<AppState> {
    recipes
        .iter()
        .map(|r| AppState {
            app: r.app.clone(),
            label: r.label.clone(),
            package: r.package.clone(),
            package_verified: r.package_verified,
            verified: r.verified,
            steps: r.steps.len(),
            note: r.note.clone(),
        })
        .collect()
}

// / The keys of the apps that have a recipe.
pub fn apps(recipes: &[Recipe]) -> Vec<String> {
    recipes.iter().map(|r| r.app.clone()).collect()
}
