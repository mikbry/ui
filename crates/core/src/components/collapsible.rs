use mikui_runtime::{AppTree, ClassParseError, NodeId, StyleClass};

use super::disclosure;
use super::{Component, LowerToTree, LoweringRegistry};

/// Cross-platform `Collapsible` (#582) — a trigger that shows/hides its
/// content.
///
/// ## Round 4: a `"disclosure_trigger"` `Custom` leaf, not a `Button`
///
/// Earlier rounds lowered the trigger to a plain [`super::Button`] (with
/// `on_press` running the toggle) and omitted the content `View` entirely
/// while closed. Both were real bugs: `mikui_runtime::RuntimeCtx` (all a
/// registered action's closure ever sees) has no tree access at all, so a
/// `Button::on_press` closure can never flip even its *own* node's
/// open/closed state — the trigger only ever worked if the host rebuilt
/// the whole tree itself on every press — and omitting closed content
/// structurally, rather than hiding it, made it permanently unreachable
/// (no keyboard path, no assistive-tech exposure) through the default
/// component API. Now the trigger is a shared [`disclosure`] `Custom` leaf
/// (`type_name = "disclosure_trigger"`, the same one [`super::
/// AccordionItem`] uses — see that module's own doc for why one shared
/// leaf), and every backend's own click/keyboard dispatch calls
/// [`disclosure::toggle_disclosure`] directly, which has real `&mut
/// AppTree` access. The content `View` is now always present in the tree,
/// toggled purely through [`mikui_runtime::AppTree::set_class`]'s
/// `"hidden"` class.
///
/// `on_toggle` still fires a plain `Fn()`, same contract as before, purely
/// as a courtesy to a host that wants to mirror the open/closed state in
/// its *own* external bookkeeping — the tree's own visual correctness no
/// longer depends on it ever being called, let alone acted on by a
/// rebuild.
pub struct Collapsible {
    trigger_label: String,
    open: bool,
    disabled: bool,
    class: String,
    retired: mikui_runtime::tree::Retired,
    content: Vec<Box<dyn Component>>,
    on_toggle: Option<std::rc::Rc<dyn Fn()>>,
}

impl Collapsible {
    pub fn new(trigger_label: impl Into<String>) -> Self {
        Self {
            trigger_label: trigger_label.into(),
            open: false,
            disabled: false,
            class: String::new(),
            retired: Default::default(),
            content: Vec::new(),
            on_toggle: None,
        }
    }

    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Append a content child, rendered only while [`Self::open`] is
    /// `true`.
    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.content.push(Box::new(child));
        self
    }

    /// Fires when the trigger is pressed, regardless of direction — the
    /// caller reads its own external `open` flag (which it owns) to
    /// decide the new value, same contract `Button::on_press` has.
    pub fn on_toggle<F>(mut self, handler: F) -> Self
    where
        F: Fn() + 'static,
    {
        self.on_toggle = Some(std::rc::Rc::new(handler));
        self
    }
}

impl Component for Collapsible {}

impl LowerToTree for Collapsible {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let class = std::mem::take(&mut self.class);
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        let wrapper_id = tree.push_view_unchecked(parent, style);

        let on_toggle_action = self.on_toggle.take().map(|handler| {
            tree.actions_mut().register_local(move |ctx| {
                handler();
                ctx.mark_dirty();
            })
        });

        let (_, content_id) = disclosure::push_disclosure_trigger(
            tree,
            wrapper_id,
            std::mem::take(&mut self.trigger_label),
            self.open,
            self.disabled,
            true,
            on_toggle_action,
        )?;

        registry.lower_children(&mut self.content, &mut self.retired.scope(tree), content_id)?;

        Ok(wrapper_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{disclosure, Mikui, Text};
    use mikui_runtime::NodeKind;
    use std::cell::Cell;
    use std::rc::Rc;

    #[test]
    fn closed_collapsible_keeps_its_content_in_the_tree_but_hidden() {
        let app = Mikui::new().child(
            Collapsible::new("Section")
                .open(false)
                .child(Text::new("content")),
        );

        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = app.tree().get(root.children[0]).unwrap();
        assert!(matches!(wrapper.kind, NodeKind::View(_)));
        assert_eq!(wrapper.children.len(), 2, "trigger + its content, hidden");
        let trigger = app.tree().get(wrapper.children[0]).unwrap();
        assert!(matches!(
            &trigger.kind,
            NodeKind::Custom { type_name, .. } if type_name == "disclosure_trigger"
        ));
        let content = app.tree().get(wrapper.children[1]).unwrap();
        assert!(content.resolved.hidden);
        assert_eq!(content.children.len(), 1);
    }

    #[test]
    fn open_collapsible_shows_its_content() {
        let app = Mikui::new().child(
            Collapsible::new("Section")
                .open(true)
                .child(Text::new("a"))
                .child(Text::new("b")),
        );

        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = app.tree().get(root.children[0]).unwrap();
        assert_eq!(wrapper.children.len(), 2, "trigger + its content view");
        let content = app.tree().get(wrapper.children[1]).unwrap();
        assert!(!content.resolved.hidden);
        assert_eq!(content.children.len(), 2);
        assert!(matches!(
            app.tree().get(content.children[0]).unwrap().kind,
            NodeKind::Text(_)
        ));
    }

    #[test]
    fn on_toggle_fires_via_toggle_disclosure() {
        let fired = Rc::new(Cell::new(0));
        let fired_in = Rc::clone(&fired);
        let mut app = Mikui::new().child(Collapsible::new("Section").on_toggle(move || {
            fired_in.set(fired_in.get() + 1);
        }));

        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = root.children[0];
        let trigger = app.tree().get(wrapper).unwrap().children[0];
        let action = disclosure::toggle_disclosure(app.tree_mut(), trigger)
            .expect("a disclosure_trigger node")
            .expect("on_toggle registers an action");
        app.tree().actions().fire(action);
        assert_eq!(fired.get(), 1);
    }
}
