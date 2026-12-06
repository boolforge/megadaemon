// ! How to find a node in the hierarchy.
//!
// ! A selector is a CONJUNCTION of criteria and each criterion is a
// ! DISJUNCTION of alternatives: a node matches when its text is one of the
// ! texts AND its resource id is one of the resource ids (and so on).  TO
// ! criterion that is empty does not filter anything.
//!
// ! The alternatives are what make the recipes survive a wording change:
// ! "Sign in with Google" and "Continue with Google" are the same intent and
// ! both belong to the same list.

use crate::hier::Node;

// / The placeholder of the account of the owner.
///
// / The recipes NEVER hardcode an account: they write this placeholder and
// / the driver replaces it with the account that the owner configured.  If
// / there is no configured account, the driver stops (it never guesses one).
pub const ACCOUNT_PLACEHOLDER: &str = "${cuenta}";

// /How to find a node in the hierarchy.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selector {
    // / The accepted texts of the node.
    pub texts: Vec<String>,
    // / The accepted resource ids of the node.
    pub resource_ids: Vec<String>,
    // / The accepted content descriptions of the node.
    pub content_descs: Vec<String>,
    // / The accepted classes of the node.
    pub classes: Vec<String>,
    /// Match by substring instead of by exact value.
    pub contains: bool,
    // / Which match to take when several matches (0 is the first one).
    pub index: usize,
}

impl Selector {
    // / A selector that only accepts these texts.
    pub fn by_text(texts: &[&str]) -> Self {
        Selector {
            texts: texts.iter().map(|t| t.to_string()).collect(),
            ..Selector::default()
        }
    }

    // / A selector that only accepts these resource ids.
    pub fn by_resource_id(ids: &[&str]) -> Self {
        Selector {
            resource_ids: ids.iter().map(|t| t.to_string()).collect(),
            ..Selector::default()
        }
    }

    // / Does the filter selector anything at all?
    pub fn is_empty(&self) -> bool {
        self.texts.is_empty()
            && self.resource_ids.is_empty()
            && self.content_descs.is_empty()
            && self.classes.is_empty()
    }

    // / Does the node match the selector?
    pub fn matches(&self, node: &Node) -> bool {
        self.matches_with(node, true)
    }

    // / Does the node match the selector, knowing what the source can give?
    ///
    /// `text_available` is FALSE when the hierarchy comes from
    /// `dumpsys activity top`: that source does not print the text of the
    // / views (MEASURED 2026-12-04, lane login).  According to the criteria that the
    // / source CANNOT give is not applied: the selector of the resource id
    // / still works with it.  The criterion of the TEXT is the one that
    // / needs it, and without it the account of the owner cannot be
    // / verified (the driver stops and says what the owner has to tap).
    pub fn matches_with(&self, node: &Node, text_available: bool) -> bool {
        if self.is_empty() {
            return false;
        }
        let text_ok = if text_available {
            matches_one(&self.texts, &node.text, self.contains)
        } else {
            self.texts.is_empty()
        };
        text_ok
            && matches_id(&self.resource_ids, &node.resource_id, self.contains)
            && matches_one(&self.content_descs, &node.content_desc, self.contains)
            && matches_one(&self.classes, &node.class, self.contains)
    }

    // / Does the selector use the placeholder of the account?
    pub fn uses_account(&self) -> bool {
        self.texts
            .iter()
            .chain(self.resource_ids.iter())
            .chain(self.content_descs.iter())
            .any(|v| v.contains(ACCOUNT_PLACEHOLDER))
    }

    // / Replaces the placeholder of the account with the real email.
    pub fn resolve(&self, account: &str) -> Selector {
        Selector {
            texts: resolve_list(&self.texts, account),
            resource_ids: resolve_list(&self.resource_ids, account),
            content_descs: resolve_list(&self.content_descs, account),
            classes: self.classes.clone(),
            contains: self.contains,
            index: self.index,
        }
    }

    // / A short description for the log and for the errors.
    pub fn description(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if !self.texts.is_empty() {
            parts.push(format!("text={:?}", self.texts));
        }
        if !self.resource_ids.is_empty() {
            parts.push(format!("resource-id={:?}", self.resource_ids));
        }
        if !self.content_descs.is_empty() {
            parts.push(format!("content-desc={:?}", self.content_descs));
        }
        if !self.classes.is_empty() {
            parts.push(format!("class={:?}", self.classes));
        }
        if parts.is_empty() {
            return "an empty selector".to_string();
        }
        parts.join(" ")
    }
}

// / Replaces the placeholder in a list of values.
fn resolve_list(values: &[String], account: &str) -> Vec<String> {
    values
        .iter()
        .map(|v| v.replace(ACCOUNT_PLACEHOLDER, account))
        .collect()
}

// / Does one of the accepted values ​​match the real one?
fn matches_one(accepted: &[String], real: &str, contains: bool) -> bool {
    if accepted.is_empty() {
        return true;
    }
    let real = real.trim();
    if real.is_empty() {
        return false;
    }
    accepted.iter().any(|a| {
        if contains {
            real.contains(a.trim())
        } else {
            real == a.trim()
        }
    })
}

// / Does one of the accepted ids match the real one?
///
// / The two sources of the hierarchy do not write the id the same way: the
/// XML of `uiautomator` writes `com.app:id/button` and the
/// ActivityManager writes `app:id/button`.  The NAME of the id (the part
/// after the last `id/`) is the same in the two, so it is compared too.
fn matches_id(accepted: &[String], real: &str, contains: bool) -> bool {
    if accepted.is_empty() {
        return true;
    }
    let real = real.trim();
    if real.is_empty() {
        return false;
    }
    let name = id_name(real);
    accepted.iter().any(|a| {
        let a = a.trim();
        // The NAME of the accepted id is compared too: the two sources do
        // do not write the package of the id.
        let accepted_name = id_name(a);
        if contains {
            real.contains(a) || name.contains(a) || name.contains(accepted_name)
        } else {
            real.eq_ignore_ascii_case(a)
                || name.eq_ignore_ascii_case(a)
                || name.eq_ignore_ascii_case(accepted_name)
        }
    })
}

/// The name of a resource id: `com.app:id/button` gives `button`.
fn id_name(id: &str) -> &str {
    match id.rsplit_once("id/") {
        Some((_, name)) => name,
        None => id,
    }
}
