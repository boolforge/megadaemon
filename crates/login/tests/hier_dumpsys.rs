// ! The SECOND source of the hierarchy: the view hierarchy of the
//! ActivityManager.
//!
// ! MEASURED (2026-12-04, lane login): on the phone of the owner the dump of
//! `uiautomator` writes NOTHING (the ART runtime dies silently in the shell
//! that `su` opens), so the driver reads the views of the ActivityManager
// ! instead.  That source has the class, the flags, the bounds and the
// ! resource id of the views, but NOT their text.

use megadaemon_login::hier;
use megadaemon_login::selector::Selector;

const VIEWS: &str = include_str!("fixtures/dumpsys_chatgpt.xml");
const APP: &str = include_str!("fixtures/app_screen.xml");

# [test]
fn the_hierarchy_of_the_activity_manager_parses() {
    let root = hier::parse(VIEWS).expect("the dump parses");
    // The root is the frame of the screen (like the `hierarchy` of the XML
    // of uiautomator) and its children are the trees of the views.
    assert_eq!(root.class, "hierarchy");
    let activity = root
        .children
        .iter()
        .find(|n| n.class == "android.widget.LinearLayout")
        .expect("the tree of the activity");
    assert!(activity.children.len() >= 2, "the activity has children");
    assert_eq!(activity.children[0].class, "android.view.ViewStub");
    assert_eq!(activity.children[1].class, "android.widget.FrameLayout");
}

# [test]
fn the_bounds_of_a_view_are_read() {
    let root = hier::parse(VIEWS).expect("the dump parses");
    let content = root
        .all()
        .into_iter()
        .find(|n| n.resource_id == "android:id/content")
        .expect("the content of the activity");
    assert_eq!(
        content.bounds,
        hier::Rect {
            left: 0,
            top: 0,
            right: 1440,
            bottom: 3200
        },
        "the bounds of the content"
    );
}

# [test]
fn the_resource_id_of_a_view_is_read() {
    let root = hier::parse(VIEWS).expect("the dump parses");
    let ids: Vec<String> = root
        .all()
        .into_iter()
        .map(|n| n.resource_id.clone())
        .filter(|id| !id.is_empty())
        .collect();
    assert!(
        ids.contains(&"android:id/content".to_string()),
        "the id of the system: {:?}",
        ids
    );
    assert!(
        ids.contains(&"app:id/action_bar_root".to_string()),
        "the id of the app: {:?}",
        ids
    );
}

# [test]
fn the_flags_of_a_view_are_read() {
    let root = hier::parse(VIEWS).expect("the dump parses");
    let stub = root
        .all()
        .into_iter()
        .find(|n| n.resource_id == "android:id/action_mode_bar_stub")
        .expect("the stub of the action bar");
    assert!(!stub.visible, "the stub is gone");
    assert!(stub.enabled, "the stub is enabled");
    let content = root
        .all()
        .into_iter()
        .find(|n| n.resource_id == "android:id/content")
        .expect("the content of the activity");
    assert!(content.visible, "the content is visible");
}

# [test]
fn this_source_has_no_text() {
    let root = hier::parse(VIEWS).expect("the dump parses");
    assert!(
        !root.has_text(),
        "the ActivityManager does not print the text of the views"
    );
}

# [test]
fn a_selector_of_text_does_not_match_without_the_text() {
    let root = hier::parse(VIEWS).expect("the dump parses");
    let selector = Selector::by_text(&["Sign in with Google"]);
    assert!(
        root.find_all_with(&selector, root.has_text()).is_empty(),
        "a selector of text cannot be resolved with this source"
    );
}

# [test]
fn a_selector_of_resource_id_matches_with_both_forms_of_the_id() {
    let root = hier::parse(VIEWS).expect("the dump parses");
    // The XML of uiautomator writes "com.openai.chatgpt:id/action_bar_root"
    // and the ActivityManager writes "app:id/action_bar_root": the name of
    // the id is the same and the two have to match.
    for accepted in ["app:id/action_bar_root", "com.openai.chatgpt:id/action_bar_root", "action_bar_root"] {
        let selector = Selector::by_resource_id(&[accepted]);
        assert!(
            !root.find_all_with(&selector, root.has_text()).is_empty(),
            "the id {} is found",
            accepted
        );
    }
}

# [test]
fn the_first_source_still_has_the_text() {
    let root = hier::parse(APP).expect("the dump parses");
    assert!(
        root.has_text(),
        "the dump of uiautomator has the text of the views"
    );
    let selector = Selector::by_text(&["Sign in with Google"]);
    assert_eq!(
        root.find_all_with(&selector, root.has_text()).len(),
        1,
        "the button of the Google is found"
    );
}

# [test]
fn a_dump_without_views_is_an_error() {
    let error = hier::parse_dumpsys("TASK 1:com.x id=1\n  ACTIVITY com.x/.A\n")
        .expect_err("there is no view");
    assert_eq!(error.code(), "xml_invalid");
}
