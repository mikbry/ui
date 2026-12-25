use mikui_runtime::{AppTree, ClassParseError, NodeId};

use super::{Component, LowerToTree, LoweringRegistry, View};
use crate::layout::Direction;

/// The shadcn Direction provider, lowered to one ordinary scoped View.
/// `direction` wins over `dir` regardless of call order. With neither,
/// children inherit their enclosing scope (LTR at the root).
///
/// ```
/// use mikui_core::prelude::*;
/// let app = Mikui::new().child(
///     DirectionProvider::new().direction(Direction::Rtl)
///         .child(Text::new("طلب 42"))
///         .child(View::new().direction(Direction::Ltr).child(Text::new("INV-42"))),
/// );
/// ```
pub struct DirectionProvider {
    view: View,
    has_direction: bool,
    origin: crate::origin::Origin,
}

impl Default for DirectionProvider {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self {
            view: Default::default(),
            has_direction: Default::default(),
            origin: crate::origin::Origin::caller(),
        }
    }
}

impl DirectionProvider {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn dir(mut self, dir: Direction) -> Self {
        if !self.has_direction {
            self.view = self.view.direction(dir);
        }
        self
    }

    pub fn direction(mut self, direction: Direction) -> Self {
        self.has_direction = true;
        self.view = self.view.direction(direction);
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.view = self.view.class(class);
        self
    }

    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.view = self.view.child(child);
        self
    }
}

impl Component for DirectionProvider {}

impl LowerToTree for DirectionProvider {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        // The View owns retired child callbacks until the builder drops,
        // which may be after the caller releases a retained tree borrow.
        self.view.lower_to_tree(tree, parent, registry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{Button, Mikui, Text};
    use Direction::{Ltr, Rtl};

    #[test]
    fn provider_keeps_discarded_callbacks_until_the_builder_drops() {
        use crate::components::Menubar;
        use std::rc::Rc;

        let capture = Rc::new(());
        let weak = Rc::downgrade(&capture);
        let mut provider = DirectionProvider::new().dir(Ltr).direction(Rtl).child(
            Menubar::new("Empty").on_select(move |_| {
                let _ = &capture;
            }),
        );
        let mut tree = AppTree::new();
        let root = tree.root();
        let scope = provider
            .lower_to_tree(&mut tree, root, &LoweringRegistry::with_defaults())
            .unwrap();
        assert_eq!(tree.direction(scope), Rtl);
        assert!(weak.upgrade().is_some());
        drop(provider);
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn nearest_scope_wins_without_replacing_controls_or_leaking_to_siblings() {
        let mut app = Mikui::new()
            .child(
                DirectionProvider::new()
                    .direction(Rtl)
                    .dir(Ltr)
                    .child(DirectionProvider::new().child(Text::new("طلب 42")))
                    .child(
                        DirectionProvider::new()
                            .dir(Ltr)
                            .child(Button::new("Pay").on_press(|| {})),
                    )
                    .child(Text::new("Total")),
            )
            .child(Text::new("Outside"));
        let tree = app.tree_mut();
        let [outer, outside] = tree.get(tree.root()).unwrap().children[..] else {
            panic!()
        };
        let [inherited, inner, after] = tree.get(outer).unwrap().children[..] else {
            panic!()
        };
        let button = tree.get(inner).unwrap().children[0];
        let saved = tree.get(button).unwrap().clone();
        assert_eq!(
            tree.direction(tree.get(inherited).unwrap().children[0]),
            Rtl
        );
        assert_eq!(tree.direction(after), Rtl);
        assert_eq!(tree.direction(button), Ltr);
        assert_eq!(tree.direction(outside), Ltr);
        assert_eq!(tree.direction_scope(outside), None);
        let before = tree.subtree_revision(outer);
        assert!(!tree.set_direction(inner, Some(Ltr)));
        assert!(!tree.set_direction(button, Some(Rtl)));
        assert_eq!(tree.subtree_revision(outer), before);
        assert!(tree.set_direction(inner, None));
        assert_ne!(tree.subtree_revision(outer), before);
        assert_eq!(tree.direction(button), Rtl);
        assert_eq!(tree.get(button), Some(&saved));
        tree.remove_node(outer);
        assert!(!tree.set_direction(outer, Some(Ltr)));
    }
}
