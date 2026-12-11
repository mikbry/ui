use mikui_runtime::{AppTree, ButtonVariant, ClassParseError, NodeId, StyleClass};

use super::{Button, Component, LowerToTree, LoweringRegistry};

/// Cross-platform `Collapsible` (#582) — a trigger that shows/hides its
/// content.
///
/// `mikui_layout` treats every [`NodeKind::Custom`](mikui_runtime::NodeKind::Custom)
/// node as a leaf (see [`crate::components::Badge`]'s doc on why a new
/// `NodeKind` variant is avoided, and `crates/layout/src/flex.rs`'s own
/// `natural_width`/`natural_height` match arms, which only recurse into
/// `View`/`Card`/`ScrollArea`/`Root`) — a `Custom` node's children never
/// get a layout pass of their own. `Collapsible`'s content is arbitrary,
/// caller-supplied components, so it cannot be a `Custom` leaf; instead
/// this is pure composition over [`super::View`]/[`Button`], the same
/// zero-new-backend-code shape [`super::Avatar`] uses: a [`Button`]
/// trigger (reusing its already-3-backend-wired `on_press`, prefixed with
/// a `▸`/`▾` disclosure glyph) followed by the content children, included
/// only when `open` is `true`.
///
/// Like [`super::TextField`] (see that type's own doc on why it has no
/// `on_change`), there is no live, self-mutating open/close state inside
/// the tree: `on_toggle` fires a plain `Fn()` the same way `Button::
/// on_press` does, and the caller is expected to flip its own external
/// `open` state and rebuild — the same "host owns the state, UI is
/// rebuilt from it" idiom `examples/native-showcase`'s own `theme_toggle_
/// flag` already demonstrates.
pub struct Collapsible {
    trigger_label: String,
    open: bool,
    disabled: bool,
    class: String,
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
    /// decide the new value, same contract [`Button::on_press`] has.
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

        let glyph = if self.open { "v" } else { ">" };
        let mut trigger = Button::new(format!("{glyph} {}", self.trigger_label))
            .variant(ButtonVariant::Ghost)
            .disabled(self.disabled);
        if let Some(on_toggle) = self.on_toggle.take() {
            trigger = trigger.on_press(move || on_toggle());
        }
        registry.lower_boxed(Box::new(trigger), tree, wrapper_id)?;

        if self.open {
            for child in std::mem::take(&mut self.content) {
                registry.lower_boxed(child, tree, wrapper_id)?;
            }
        }

        Ok(wrapper_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{Mikui, Text};
    use mikui_runtime::NodeKind;
    use std::cell::Cell;
    use std::rc::Rc;

    #[test]
    fn closed_collapsible_renders_only_the_trigger() {
        let app = Mikui::new().child(
            Collapsible::new("Section")
                .open(false)
                .child(Text::new("content")),
        );

        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = app.tree().get(root.children[0]).unwrap();
        assert!(matches!(wrapper.kind, NodeKind::View(_)));
        assert_eq!(wrapper.children.len(), 1, "trigger only, content hidden");
        let trigger = app.tree().get(wrapper.children[0]).unwrap();
        let NodeKind::Button(button) = &trigger.kind else {
            panic!("expected a Button trigger")
        };
        assert_eq!(button.label, "> Section");
    }

    #[test]
    fn open_collapsible_renders_the_trigger_and_its_content() {
        let app = Mikui::new().child(
            Collapsible::new("Section")
                .open(true)
                .child(Text::new("a"))
                .child(Text::new("b")),
        );

        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = app.tree().get(root.children[0]).unwrap();
        assert_eq!(wrapper.children.len(), 3, "trigger + two content children");
        let trigger = app.tree().get(wrapper.children[0]).unwrap();
        let NodeKind::Button(button) = &trigger.kind else {
            panic!("expected a Button trigger")
        };
        assert_eq!(button.label, "v Section");
        assert!(matches!(
            app.tree().get(wrapper.children[1]).unwrap().kind,
            NodeKind::Text(_)
        ));
    }

    #[test]
    fn on_toggle_fires_when_the_trigger_is_pressed() {
        let fired = Rc::new(Cell::new(0));
        let fired_in = Rc::clone(&fired);
        let app = Mikui::new().child(Collapsible::new("Section").on_toggle(move || {
            fired_in.set(fired_in.get() + 1);
        }));

        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = app.tree().get(root.children[0]).unwrap();
        let trigger = app.tree().get(wrapper.children[0]).unwrap();
        let NodeKind::Button(button) = &trigger.kind else {
            panic!("expected a Button trigger")
        };
        let action = button.on_press.expect("on_toggle registers an action");
        app.tree().actions().fire(action);
        assert_eq!(fired.get(), 1);
    }
}
