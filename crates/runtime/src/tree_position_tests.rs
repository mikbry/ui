//! The running count behind [`AppTree::position_among_unkeyed`].

use super::*;

#[test]
fn counting_on_gives_what_counting_from_the_start_gives() {
    fn check(tree: &AppTree, parent: NodeId, skip: usize) {
        let children = tree.get(parent).unwrap().children.clone();
        let free = |id: NodeId| tree.nodes[id.index as usize].key.is_none();
        // In turn, and then back to an earlier one.
        for (at, &id) in children
            .iter()
            .enumerate()
            .skip(skip)
            .chain(children.iter().enumerate().skip(skip).take(2))
        {
            let kind = crate::reconcile::kind_of(tree.get(id).unwrap());
            let expected = children[skip..at]
                .iter()
                .filter(|&&other| free(other))
                .filter(|&&other| crate::reconcile::kind_of(tree.get(other).unwrap()) == kind)
                .count();
            let got = tree.position_among_unkeyed(parent, id, skip);
            assert_eq!(got, expected, "child {at} after {skip}");
        }
    }
    let mut tree = AppTree::new();
    let list = tree.push_view(tree.root(), "").unwrap();
    let mut made = Vec::new();
    for i in 0..12 {
        made.push(if i % 3 == 0 {
            tree.push_text(list, "text", TextVariant::Body, "").unwrap()
        } else {
            tree.push_view(list, "").unwrap()
        });
        check(&tree, list, 0);
    }
    check(&tree, list, 3);
    check(&tree, list, 0);
    // A key that comes late, and a child that goes.
    tree.set_key(made[1], crate::reconcile::NodeKey::Number(1));
    check(&tree, list, 0);
    tree.remove_node(made[2]);
    check(&tree, list, 0);
    tree.remove_node(made[11]);
    tree.push_view(list, "").unwrap();
    check(&tree, list, 0);
}

/// A counted child changes places with one that is not counted yet, and the
/// last child that was counted stays where it is.
#[test]
fn counting_on_after_children_changed_places_starts_again() {
    for through_get_mut in [false, true] {
        let mut tree = AppTree::new();
        let list = tree.push_view(tree.root(), "").unwrap();
        let view = tree.push_view(list, "").unwrap();
        let body = TextVariant::Body;
        let texts = ["one", "two"].map(|text| tree.push_text(list, text, body, "").unwrap());
        let last = tree.push_view(list, "").unwrap();
        assert_eq!(tree.position_among_unkeyed(list, texts[1], 0), 1);
        let order = [texts[1], texts[0], view, last];
        if through_get_mut {
            tree.get_mut(list).unwrap().children = order.to_vec();
        } else {
            assert!(tree.reorder_children(list, &order));
        }
        assert_eq!(tree.position_among_unkeyed(list, last, 0), 1);
    }
}

/// Writing the parent's style, key or props does not touch its list, so the
/// count goes on. Starting again for each child would cost the square.
#[test]
fn writes_that_leave_the_children_alone_keep_the_count() {
    let mut tree = AppTree::new();
    let list = tree.push_view(tree.root(), "").unwrap();
    let first = tree.push_view(list, "").unwrap();
    let second = tree.push_view(list, "").unwrap();
    assert_eq!(tree.position_among_unkeyed(list, second, 0), 1);
    let kept = |tree: &AppTree| {
        let counted = tree.counted.borrow();
        counted.get(&list).map(|counted| counted.next)
    };
    assert!(tree.set_class(list, "flex gap-2").unwrap());
    assert_eq!(kept(&tree), Some(1), "after set_class");
    assert!(tree.set_opacity(list, 0.5));
    assert_eq!(kept(&tree), Some(1), "after set_opacity");
    let third = tree.push_view(list, "").unwrap();
    assert_eq!(kept(&tree), Some(1), "after another child");
    assert_eq!(tree.position_among_unkeyed(list, third, 0), 2);
    assert!(tree.reorder_children(list, &[third, first, second]));
    assert_eq!(kept(&tree), None, "after a reorder");
}
