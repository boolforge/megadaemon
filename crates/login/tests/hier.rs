// ! The parser of the hierarchy and the lookup of the nodes.

use megadaemon_login::hier;
use megadaemon_login::selector::Selector;

const PICKER: &str = include_str!("fixtures/account_picker.xml");
const APP: &str = include_str!("fixtures/app_screen.xml");

# [test]
fn parses_the_tree_of_the_picker() {
    let root = hier::parse(PICKER).expect("the dump parses");
    assert_eq!(root.class, "android.widget.FrameLayout");
    assert_eq!(root.package, "com.google.android.gms");
    assert_eq!(root.children.len(), 4);
    // The account list holds the three accounts.
    let list = root
        .children
        .iter()
        .find(|n| n.resource_id.ends_with("account_list"))
        .expect("the account list is there");
    assert_eq!(list.children.len(), 3);
}

# [test]
fn finds_a_node_by_its_text() {
    let root = hier::parse(PICKER).expect("the dump parses");
    let node = root
        .find(&Selector::by_text(&["owner@example.com"]))
        .expect("the account is there");
    assert_eq!(node.text, "owner@example.com");
    assert_eq!(node.resource_id, "com.google.android.gms:id/account_row_0");
    assert!(node.clickable);
}

# [test]
fn finds_a_node_by_its_resource_id() {
    let root = hier::parse(PICKER).expect("the dump parses");
    let node = root
        .find(&Selector::by_resource_id(&[
            "com.google.android.gms:id/use_other_account",
        ]))
        .expect("the button is there");
    assert_eq!(node.text, "Use another account");
}

# [test]
fn finds_a_node_by_its_content_description() {
    let root = hier::parse(PICKER).expect("the dump parses");
    let mut selector = Selector::by_text(&[]);
    selector.content_descs = vec!["Choose an account".to_string()];
    let node = root.find(&selector).expect("the title is there");
    assert_eq!(node.text, "Choose an account");
}

# [test]
fn the_center_of_the_bounds_is_the_point_to_tap() {
    let root = hier::parse(PICKER).expect("the dump parses");
    let node = root
        .find(&Selector::by_text(&["owner@example.com"]))
        .expect("the account is there");
    assert_eq!(node.bounds.left, 60);
    assert_eq!(node.bounds.top, 420);
    assert_eq!(node.bounds.right, 1020);
    assert_eq!(node.bounds.bottom, 500);
    assert_eq!(node.bounds.center(), (540, 460));
}

# [test]
fn the_escapes_of_the_xml_are_decoded() {
    let root = hier::parse(PICKER).expect("the dump parses");
    let node = root
        .find(&Selector::by_text(&["A & B"]))
        .expect("the escaped text is there");
    assert_eq!(node.text, "A & B");
}

# [test]
fn a_dump_without_a_node_is_an_error() {
    let error = hier::parse("<hierarchy rotation=\"0\"></hierarchy>")
        .expect_err("there is no node");
    assert_eq!(error.code(), "xml_invalid");
}

# [test]
fn the_text_of_the_tree_is_the_sum_of_its_nodes() {
    let root = hier::parse(APP).expect("the dump parses");
    let text = root.combined_text();
    assert!(text.contains("Sign in with Google"));
    assert!(text.contains("Ask Gemini"));
}
