// ! The RECIPES: what to do in each app, as DATA.
//!
// ! A recipe is a list of steps and a step is a selector.  The recipes do not
//! contain code: they are a JSON document (`data/recetas.json`) that is
// ! embedded in the binary and read at startup.
//!
// ! WHY DATA AND NOT CODE: the texts of the buttons change with the version
// ! of the app and with the language of the phone.  When that happens the
// ! answer is to edit the JSON, not to edit the driver and to rebuild it.

use crate::error::Error;
use crate::json::Value;
use crate::selector::Selector;

// / The recipes of the apps, as they travel inside the binary.
pub const RECIPES_JSON: &str = include_str!("../data/recetas.json");

// / The recipe of one app.
#[derive(Clone, Debug, PartialEq)]
pub struct Recipe {
    /// The key of the app (`gemini`, `chatgpt`, ...).
    pub app: String,
    // / The name of the app, for the report.
    pub label: String,
    // / The package of the app on Android (it may be empty: it is NOT
    /// VERIFIED).
    pub package: String,
    // / Was the package MEASURED on the phone?
    ///
    // / MEASURED (2026-12-04, lane login): the package of six of the seven
    /// apps answers to `pm path` on the phone.  The package of Manus is
    // / still empty: the app is not installed.
    pub package_verified: bool,
    // / Is the recipe VERIFIED against the real screen of the phone?
    ///
    /// It is `false` for every recipe until it runs on the phone: the
    // /texts and the selectors are the ones the documentation suggests, not
    // / the ones that were measured.
    pub verified: bool,
    // / What is known about the recipe (and what is NOT).
    pub note: String,
    // / The steps, in order.
    pub steps: Vec<Step>,
}

/// A step of a recipe.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    // /Open the app.
    Launch,
    // / Take a screenshot (the evidence of the step).
    Screenshot {
        // / The name of the file, without the extension.
        name: String,
        // / What the screenshot shows.
        note: String,
    },
    // / Tap the node that matches the selector.
    Tap {
        // / The node to tap.
        selector: Selector,
        // / Why this step is here.
        note: String,
    },
    // / Tap the node if it is there (and go on if it is not).
    TapIfThere {
        // / The node to tap.
        selector: Selector,
        // / Why this step is here.
        note: String,
    },
    // / Write a value in the node that matches the selector.
    Write {
        // / The field to write in.
        selector: Selector,
        // / The value to write.
        value: String,
        // / Why this step is here.
        note: String,
    },
    // /Send a key event.
    Key {
        /// The key code (`KEYCODE_ENTER`).
        code: String,
        // / Why this step is here.
        note: String,
    },
    // / Wait until a node matches the selector (and fail if it never does).
    Wait {
        // / The node to wait for.
        selector: Selector,
        // / How long to wait, in milliseconds.
        timeout_ms: u64,
        // / Why this step is here.
        note: String,
    },
    // / Wait until a node matches the selector, but go on if it never does.
    WaitIfThere {
        // / The node to wait for.
        selector: Selector,
        // / How long to wait, in milliseconds.
        timeout_ms: u64,
        // / Why this step is here.
        note: String,
    },
    // / Wait a fixed time (the screen of the app needs to settle).
    Sleep {
        // / How long to wait, in milliseconds.
        ms: u64,
        // / Why this step is here.
        note: String,
    },
    // / Harvest the session of the apps (the cookies of the WebView, the
    // / tokens of the apps).
    Harvest {
        // / Why this step is here.
        note: String,
    },
}

impl Step {
    // / The name of the type of the step (as it is written in the JSON).
    pub fn kind(&self) -> &'static str {
        match self {
            Step::Launch => "launch",
            Step::Screenshot { .. } => "screenshot",
            Step::Tap { .. } => "tap",
            Step::TapIfThere { .. } => "tap_if_there",
            Step::Write { .. } => "write",
            Step::Key { .. } => "key",
            Step::Wait { .. } => "wait",
            Step::WaitIfThere { .. } => "wait_if_there",
            Step::Sleep { .. } => "sleep",
            Step::Harvest { .. } => "harvest",
        }
    }

    // / A short description of the step, for the log.
    pub fn description(&self) -> String {
        match self {
            Step::Launch => "open the app".to_string(),
            Step::Screenshot { name, .. } => format!("screenshot {}", name),
            Step::Tap { selector, note } => format!("tap {} ({})", selector.description(), note),
            Step::TapIfThere { selector, note } => {
                format!("tap if it is there {} ({})", selector.description(), note)
            }
            Step::Write { selector, note, .. } => {
                format!("write in {} ({})", selector.description(), note)
            }
            Step::Key { code, note } => format!("key {} ({})", code, note),
            Step::Wait { selector, note, .. } => {
                format!("wait for {} ({})", selector.description(), note)
            }
            Step::WaitIfThere { selector, note, .. } => {
                format!("wait if it is there for {} ({})", selector.description(), note)
            }
            Step::Sleep { ms, note } => format!("wait {} ms ({})", ms, note),
            Step::Harvest { note } => format!("harvest the session ({})", note),
        }
    }
}

impl Recipe {
    // / The recipe of an app.
    pub fn for_app<'a>(recipes: &'a [Recipe], app: &str) -> Option<&'a Recipe> {
        let app = app.trim().to_ascii_lowercase();
        recipes
            .iter()
            .find(|r| r.app.to_ascii_lowercase() == app)
    }
}

// / Reads the recipes of the JSON document.
pub fn load_recipes(document: &str) -> Result<Vec<Recipe>, Error> {
    let value = crate::json::parse(document).map_err(Error::Recipe)?;
    let Some(list) = value.get("recipes").and_then(|v| v.as_array()) else {
        return Err(Error::Recipe(
            "the document has no \"recipes\"".to_string(),
        ));
    };
    let mut out = Vec::new();
    for entry in list {
        out.push(read_recipe(entry)?);
    }
    if out.is_empty() {
        return Err(Error::Recipe("there is no recipe".to_string()));
    }
    Ok(out)
}

// / The recipes that travel inside the binary.
pub fn builtin_recipes() -> Result<Vec<Recipe>, Error> {
    load_recipes(RECIPES_JSON)
}

// / Reads one recipe.
fn read_recipe(value: &Value) -> Result<Recipe, Error> {
    let app = text(value, "app").ok_or_else(|| {
        Error::Recipe("a recipe without an \"app\"".to_string())
    })?;
    let label = text(value, "label").unwrap_or_else(|| app.clone());
    let package = text(value, "package").unwrap_or_default();
    let package_verified = value
        .get("package_verified")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let verified = value
        .get("verified")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let note = text(value, "note").unwrap_or_default();
    let steps = value
        .get("steps")
        .and_then(|v| v.as_array())
        .ok_or_else(|| Error::Recipe(format!("the recipe of {} has no \"steps\"", app)))?;
    let mut parsed = Vec::new();
    for step in steps {
        parsed.push(read_step(step, &app)?);
    }
    Ok(Recipe {
        app,
        label,
        package,
        package_verified,
        verified,
        note,
        steps: parsed,
    })
}

// / Reads one step.
fn read_step(value: &Value, app: &str) -> Result<Step, Error> {
    let kind = text(value, "type")
        .ok_or_else(|| Error::Recipe(format!("a step of {} without a \"type\"", app)))?;
    let note = text(value, "note").unwrap_or_default();
    match kind.as_str() {
        "launch" => Ok(Step::Launch),
        "screenshot" => Ok(Step::Screenshot {
            name: text(value, "name").unwrap_or_else(|| "step".to_string()),
            note,
        }),
        "tap" => Ok(Step::Tap {
            selector: read_selector(value, app)?,
            note,
        }),
        "tap_if_there" => Ok(Step::TapIfThere {
            selector: read_selector(value, app)?,
            note,
        }),
        "write" => Ok(Step::Write {
            selector: read_selector(value, app)?,
            value: text(value, "value").unwrap_or_default(),
            note,
        }),
        "key" => Ok(Step::Key {
            code: text(value, "code").unwrap_or_default(),
            note,
        }),
        "wait" => Ok(Step::Wait {
            selector: read_selector(value, app)?,
            timeout_ms: timeout(value),
            note,
        }),
        "wait_if_there" => Ok(Step::WaitIfThere {
            selector: read_selector(value, app)?,
            timeout_ms: timeout(value),
            note,
        }),
        "sleep" => Ok(Step::Sleep {
            ms: value
                .get("ms")
                .and_then(|v| v.as_f64())
                .map(|n| n as u64)
                .unwrap_or(1_000),
            note,
        }),
        "harvest" => Ok(Step::Harvest { note }),
        other => Err(Error::Recipe(format!(
            "the step \"{}\" of {} does not exist",
            other, app
        ))),
    }
}

// / The timeout of a step, in milliseconds.
fn timeout(value: &Value) -> u64 {
    value
        .get("timeout_ms")
        .and_then(|v| v.as_f64())
        .map(|n| n as u64)
        .unwrap_or(20_000)
}

/// Reads a selector.
fn read_selector(value: &Value, app: &str) -> Result<Selector, Error> {
    let Some(raw) = value.get("selector") else {
        return Err(Error::Recipe(format!(
            "a step of {} without a selector",
            app
        )));
    };
    let selector = Selector {
        texts: string_list(raw, "texts", "text"),
        resource_ids: string_list(raw, "resource_ids", "resource_id"),
        content_descs: string_list(raw, "content_descs", "content_desc"),
        classes: string_list(raw, "classes", "class"),
        contains: raw.get("contains").and_then(|v| v.as_bool()).unwrap_or(false),
        index: raw
            .get("index")
            .and_then(|v| v.as_f64())
            .map(|n| n as usize)
            .unwrap_or(0),
    };
    if selector.is_empty() {
        return Err(Error::Recipe(format!("an empty selector in {}", app)));
    }
    Ok(Selector {
        texts: selector
            .texts
            .iter()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect(),
        ..selector
    })
}

// / A list of strings, accepting the plural key and the singular one.
fn string_list(value: &Value, plural: &str, singular: &str) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(v) = value.get(plural) {
        out.extend(v.as_string_list());
    }
    if let Some(v) = value.get(singular) {
        out.extend(v.as_string_list());
    }
    out.retain(|s| !s.is_empty());
    out
}

// / A string of the document.
fn text(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}
