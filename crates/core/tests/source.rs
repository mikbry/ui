//! The source line of an element (#1332). Kept in development builds only.

#[cfg(debug_assertions)]
mod kept {
    use std::cell::Cell;
    use std::rc::Rc;

    use mikui_core::components::{
        Button, Card, Component, Dialog, Icon, IconLabel, IconStatus, InputGroup, KbdGroup,
        LowerToTree, LoweringRegistry, Mikui, Popover, RadioGroup, Spinner, Text, TextField, View,
    };
    use mikui_runtime::reconcile::reconcile;
    use mikui_runtime::semantics::tree_access_semantics;
    use mikui_runtime::tree::Retired;
    use mikui_runtime::{AppTree, ClassParseError, NodeId, NodeKind};

    fn below(tree: &AppTree, id: NodeId) -> Vec<NodeId> {
        let children = tree.get(id).expect("live").children.iter();
        children
            .flat_map(|&child| std::iter::once(child).chain(below(tree, child)))
            .collect()
    }

    fn nodes(tree: &AppTree) -> Vec<NodeId> {
        below(tree, tree.root())
    }

    /// The line `id` reports, which must be in this file.
    fn line(tree: &AppTree, id: NodeId) -> Option<u32> {
        let source = tree.source(id)?;
        assert_eq!(source.file(), file!());
        Some(source.line())
    }

    fn accessibility(tree: &AppTree) -> Vec<String> {
        nodes(tree)
            .into_iter()
            .map(|id| tree_access_semantics(tree, tree.get(id).expect("live")))
            .map(|semantics| format!("{semantics:?}"))
            .collect()
    }

    #[test]
    fn a_new_source_line_is_reported_and_changes_nothing_else() {
        let calls = Rc::new(Cell::new(0));
        let button = || {
            let calls = Rc::clone(&calls);
            move || calls.set(calls.get() + 1)
        };
        let (first, old) = (Button::new("Go").on_press(button()), line!());
        let (second, new) = (Button::new("Go").on_press(button()), line!());
        assert_ne!(old, new);
        let mut live = Mikui::new().child(first).into_parts().0;
        let spare = Mikui::new().child(second).into_parts().0;
        live.clear_dirty();
        let root = live.root();
        let id = nodes(&live)[0];
        assert_eq!(line(&live, id), Some(old));
        let marks = (live.epoch(), live.subtree_revision(root));
        let revision = live.subtree_revision(id);
        let announced = accessibility(&live);

        let spare_root = spare.root();
        let mut retired = Retired::default();
        let outcome = reconcile(&mut live, root, spare, spare_root, &mut retired).expect("applied");
        drop(retired);

        assert!(!outcome.changed);
        assert_eq!(nodes(&live), [id]);
        assert_eq!(line(&live, id), Some(new));
        assert_eq!((live.epoch(), live.subtree_revision(root)), marks);
        assert_eq!(live.subtree_revision(id), revision);
        assert!(!live.is_dirty());
        assert_eq!(accessibility(&live), announced);
        assert_eq!(calls.get(), 0);
    }

    #[test]
    fn a_part_of_a_composite_reports_the_line_that_called_it() {
        let (text, inner) = (Text::new("Body"), line!());
        let (dialog, outer) = (Dialog::new("Open", "Title").child(text), line!());
        let tree = Mikui::new().child(dialog).into_parts().0;
        let lines: Vec<_> = nodes(&tree)
            .into_iter()
            .map(|id| {
                let body = matches!(&tree.get(id).expect("live").kind,
                    NodeKind::Text(text) if text.content == "Body");
                assert_eq!(line(&tree, id), Some(if body { inner } else { outer }));
                body
            })
            .collect();
        assert!(lines.len() > 3 && lines.contains(&true));
    }

    #[test]
    fn shorthand_constructors_report_their_caller() {
        let (markup, first) = (Text::from_markup("**Bold**"), line!());
        let (default, second) = (View::default(), line!());
        let tree = Mikui::new().child(markup).child(default).into_parts().0;
        let lines: Vec<_> = nodes(&tree).iter().map(|&id| line(&tree, id)).collect();
        assert_eq!(lines, [Some(first), Some(second)]);
    }

    /// Each node made by `component` reports `expected`.
    #[track_caller]
    fn all_report(component: impl Component + 'static, expected: u32) {
        let tree = Mikui::new().child(component).into_parts().0;
        assert!(!nodes(&tree).is_empty());
        for id in nodes(&tree) {
            assert_eq!(line(&tree, id), Some(expected));
        }
    }

    #[test]
    fn constructors_that_call_other_constructors_report_their_caller() {
        let (group, at) = (InputGroup::new(TextField::new("")), line!());
        all_report(group, at);
        let status = IconStatus::Ok;
        let (icon, at) = (Icon::status(status, IconLabel::Decorative), line!());
        all_report(icon, at);
        let (popover, at) = (Popover::with_trigger(Button::new("Open")), line!());
        all_report(popover, at);
        let (fields, at) = (RadioGroup::fields("plan"), line!());
        all_report(fields, at);
        let (keys, at) = (KbdGroup::new(), line!());
        all_report(keys, at);
        let (spinner, at) = (Spinner::default(), line!());
        all_report(spinner, at);
    }

    /// A constructor passed as a function is called by the standard library,
    /// whose lines are not the application's.
    #[test]
    fn a_constructor_passed_as_a_function_reports_no_library_line() {
        let view = ["a"]
            .into_iter()
            .map(Text::new)
            .fold(View::new(), View::child);
        let tree = Mikui::new().child(view).into_parts().0;
        for id in nodes(&tree) {
            assert!(line(&tree, id).is_some());
        }
    }

    struct Own;

    impl Component for Own {}

    impl LowerToTree for Own {
        fn lower_to_tree(
            &mut self,
            tree: &mut AppTree,
            parent: NodeId,
            _: &LoweringRegistry,
        ) -> Result<NodeId, ClassParseError> {
            tree.push_view(parent, "")
        }
    }

    #[test]
    fn an_application_component_reports_no_line_of_the_one_around_it() {
        let (card, outer) = (Card::new().child(Own), line!());
        let tree = Mikui::new().register::<Own>().child(card).into_parts().0;
        let lines: Vec<_> = nodes(&tree).iter().map(|&id| line(&tree, id)).collect();
        assert_eq!(lines.last(), Some(&None));
        assert_eq!(lines.first(), Some(&Some(outer)));
    }
}

#[cfg(not(debug_assertions))]
#[test]
fn release_builds_keep_nothing() {
    assert_eq!(std::mem::size_of::<mikui_core::origin::Origin>(), 0);
    assert_eq!(std::mem::size_of::<mikui_runtime::source::Entered>(), 0);
}
