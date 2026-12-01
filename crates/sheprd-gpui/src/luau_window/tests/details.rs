//! The details pane's notice for a workspace on a shared main checkout.
use super::Data;
use moonframe::moonframe_core::{Node, Roots, Workspace};

fn texts<'a>(node: &'a Node, found: &mut Vec<&'a str>) {
    match node {
        Node::Text(text) => found.push(&text.text),
        Node::Stack(stack) => {
            for child in &stack.children {
                texts(child, found);
            }
        }
        _ => {}
    }
}

fn shown(shared: Option<&str>) -> Vec<String> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("moonframe/app");
    let mut workspace = Workspace::open(Roots::new([root]), true);
    let mut row = vec![
        ("id", "w9".into()),
        ("endpoint", "local".into()),
        ("label", "relay fix".into()),
        ("focused", true.into()),
        ("shared_with", "sheprd".into()),
    ];
    if let Some(shared) = shared {
        row.push(("shared_checkout", shared.into()));
    }
    workspace.set_host(
        "sheprd",
        Data::map([
            ("workspaces", Data::List(vec![Data::map(row)])),
            ("agents", Data::List(Vec::new())),
        ]),
    );
    workspace.flush();
    let slot = workspace
        .slot("details")
        .unwrap_or_else(|| panic!("missing the details mod"));
    assert!(slot.error().is_none(), "{:?}", slot.error());
    let mut found = Vec::new();
    texts(
        slot.view().unwrap_or_else(|| panic!("missing its view")),
        &mut found,
    );
    found.into_iter().map(str::to_owned).collect()
}

#[test]
fn a_shared_checkout_says_so_and_offers_a_worktree() {
    for shared in ["checkout", "contended"] {
        let shown = shown(Some(shared));
        assert!(
            shown.iter().any(|text| text == "Not a linked worktree"),
            "{shown:?}"
        );
        assert!(
            shown.iter().any(|text| text.contains("sheprd")),
            "{shown:?}"
        );
        assert!(
            shown.iter().any(|text| text == "New worktree…"),
            "{shown:?}"
        );
    }
    let plain = shown(None);
    assert!(
        !plain.iter().any(|text| text == "Not a linked worktree"),
        "{plain:?}"
    );
}
