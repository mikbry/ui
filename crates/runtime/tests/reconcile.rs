//! Trial of the comparison: the engine on trees built by hand.

use mikui_runtime::reconcile::{reconcile, Facts, ReconcileError};
use mikui_runtime::rich_text::RichText;
use mikui_runtime::tree::Retired;
use mikui_runtime::{AppTree, NodeId, NodeKind, StyleClass, TableSectionKind, TextVariant};
use serde_json::json;

fn apply(live: &mut AppTree, build: impl FnOnce(&mut AppTree)) -> Result<(), ReconcileError> {
    let mut spare = AppTree::new();
    build(&mut spare);
    let (root, spare_root) = (live.root(), spare.root());
    let mut retired = Retired::default();
    reconcile(live, root, spare, spare_root, &mut retired)
}

fn first_child(tree: &AppTree, id: NodeId) -> NodeId {
    tree.get(id).unwrap().children[0]
}

fn assert_refused(build: impl FnOnce(&mut AppTree), error: ReconcileError) {
    let mut live = AppTree::new();
    live.push_view(live.root(), "kept").unwrap();
    let nodes: Vec<_> = live.nodes().cloned().collect();
    assert_eq!(apply(&mut live, build), Err(error));
    assert_eq!(live.nodes().cloned().collect::<Vec<_>>(), nodes);
    assert_eq!(live.actions().len(), 0);
}

#[test]
fn what_cannot_be_applied_whole_is_refused_before_the_first_write() {
    use ReconcileError::{UnknownId, Unsupported};
    assert_refused(
        |spare| {
            let props = json!({"panel": {"index": 0, "generation": 0}});
            spare.push_custom(spare.root(), "x", props, "").unwrap();
        },
        Unsupported("an id in a property that is not declared"),
    );
    assert_refused(
        |spare| {
            spare.actions_mut().register_local(|_| {});
        },
        Unsupported("an action that no node of the view owns"),
    );
    static PANEL: Facts = Facts {
        node_props: &["panel"],
        ..Facts::NONE
    };
    assert_refused(
        |spare| {
            let props = json!({"panel": {"index": 90, "generation": 0}});
            let id = spare.push_custom(spare.root(), "x", props, "").unwrap();
            spare.set_facts(id, &PANEL);
        },
        UnknownId,
    );
}

#[test]
fn a_declared_node_id_follows_its_node() {
    static PANEL: Facts = Facts {
        node_props: &["panel"],
        ..Facts::NONE
    };
    let build = |tree: &mut AppTree| {
        let root = tree.root();
        let panel = tree.push_view(root, "panel").unwrap();
        let id = tree
            .push_custom(root, "x", json!({ "panel": panel }), "")
            .unwrap();
        tree.set_facts(id, &PANEL);
    };
    let mut live = AppTree::new();
    // Other slots, so that spare and live ids differ.
    let gone = live.push_view(live.root(), "").unwrap();
    live.push_view(live.root(), "other").unwrap();
    live.remove_node(gone);
    apply(&mut live, build).unwrap();
    let children = live.get(live.root()).unwrap().children.clone();
    let NodeKind::Custom { props, .. } = &live.get(children[1]).unwrap().kind else {
        panic!("custom")
    };
    assert_eq!(props["panel"], json!(children[0]));
}

#[test]
fn what_was_attached_while_running_and_the_transform_stay() {
    #[derive(PartialEq)]
    struct FromView;
    #[derive(PartialEq)]
    struct WhileRunning;
    let mut live = AppTree::new();
    apply(&mut live, |spare| {
        let id = spare.push_view(spare.root(), "").unwrap();
        spare.set_binding(id, FromView);
    })
    .unwrap();
    let id = first_child(&live, live.root());
    live.set_binding(id, WhileRunning);
    live.set_opacity(id, 0.5);
    apply(&mut live, |spare| {
        spare.push_view(spare.root(), "").unwrap();
    })
    .unwrap();
    assert!(live.binding::<FromView>(id).is_none());
    assert!(live.binding::<WhileRunning>(id).is_some());
    assert_eq!(live.get(id).unwrap().transform.opacity, 0.5);
}

#[test]
fn rich_text_and_direction_are_compared() {
    fn build(markup: &str, rtl: bool) -> impl FnOnce(&mut AppTree) + '_ {
        move |spare| {
            let view = spare.push_view(spare.root(), "").unwrap();
            spare.set_direction(view, rtl.then_some(mikui_runtime::Direction::Rtl));
            spare.push_rich_text_unchecked(
                view,
                RichText::from_markup(markup),
                TextVariant::Body,
                StyleClass::default(),
            );
        }
    }
    let mut live = AppTree::new();
    apply(&mut live, build("<b>same</b>", false)).unwrap();
    let view = first_child(&live, live.root());
    let text = first_child(&live, view);
    live.clear_dirty();
    apply(&mut live, build("<b>same</b>", false)).unwrap();
    assert!(!live.is_dirty());
    apply(&mut live, build("<em>same</em>", true)).unwrap();
    assert!(live.is_dirty());
    assert_eq!(
        live.local_direction(view),
        Some(mikui_runtime::Direction::Rtl)
    );
    let (_, style) = live.rich_text(text).unwrap().runs().next().unwrap();
    assert!(style.emphasis && !style.strong);
}

#[test]
fn a_class_token_declared_as_own_state_is_kept() {
    static HIDDEN: Facts = Facts {
        own_classes: &["hidden"],
        ..Facts::NONE
    };
    fn build(class: &'static str) -> impl FnOnce(&mut AppTree) {
        move |spare| {
            let id = spare.push_view(spare.root(), class).unwrap();
            spare.set_facts(id, &HIDDEN);
        }
    }
    let mut live = AppTree::new();
    apply(&mut live, build("p-2 hidden")).unwrap();
    let id = first_child(&live, live.root());
    // The component shows itself.
    live.set_class(id, "p-2").unwrap();
    live.clear_dirty();
    apply(&mut live, build("p-2 hidden")).unwrap();
    assert!(!live.is_dirty());
    apply(&mut live, build("p-4 hidden")).unwrap();
    assert_eq!(live.get(id).unwrap().class.raw(), "p-4");
}

/// Header, body and footer are one kind of node. Matched by position, a header
/// that appears takes over the body and its rows. The `Table` builder therefore
/// keys its sections; this is the comparison without that declared fact.
#[test]
fn way_a_cannot_tell_table_sections_apart_without_their_key() {
    fn section(tree: &mut AppTree, table: NodeId, kind: TableSectionKind, text: &str) {
        let section = tree.push_table_section_unchecked(table, kind, StyleClass::default());
        let row = tree.push_table_row(section, "").unwrap();
        tree.push_text(row, text, TextVariant::Body, "").unwrap();
    }
    let mut live = AppTree::new();
    apply(&mut live, |spare| {
        let table = spare.push_table(spare.root(), "").unwrap();
        section(spare, table, TableSectionKind::Body, "body");
    })
    .unwrap();
    let table = first_child(&live, live.root());
    let body_row = first_child(&live, first_child(&live, table));
    apply(&mut live, |spare| {
        let table = spare.push_table(spare.root(), "").unwrap();
        section(spare, table, TableSectionKind::Header, "header");
        section(spare, table, TableSectionKind::Body, "body");
    })
    .unwrap();
    assert_eq!(
        first_child(&live, first_child(&live, table)),
        body_row,
        "wrong: the body's row is now the header's"
    );
}

#[test]
fn two_actions_of_one_purpose_on_a_node_are_refused() {
    assert_refused(
        |spare| {
            let view = spare.push_view(spare.root(), "").unwrap();
            spare.register_node_action(view, |_| {});
            spare.register_node_action(view, |_| {});
        },
        ReconcileError::Unsupported("two actions of one purpose on a node"),
    );
}
