use std::rc::Rc;

use mikui_runtime::{ActionId, AppTree, ButtonVariant, ClassParseError, NodeId, StyleClass};

use super::{Component, LowerToTree, LoweringRegistry};

/// Cross-platform `Button` component.
pub struct Button {
    content: String,
    class: String,
    variant: ButtonVariant,
    on_press: Option<Rc<dyn Fn()>>,
    disabled: bool,
}

impl Button {
    pub fn new(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            class: String::new(),
            variant: ButtonVariant::Primary,
            on_press: None,
            disabled: false,
        }
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Mark this button disabled (#245): backends suppress UI activation
    /// even if `on_press` was set. Wgpu and the public web CSS recipe dim
    /// its chrome and keep its painted surface blocking controls beneath it.
    /// Direct action-registry dispatch remains available.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// `on_press` accepts an `Fn()` for ergonomic parity with the v0.4.1 API.
    /// During lowering the closure is wrapped into an `FnMut(&mut RuntimeCtx)`
    /// that calls the user code and then marks the tree dirty — actions
    /// always emit `RequestRedraw` (issue #51 §7).
    pub fn on_press<F>(mut self, handler: F) -> Self
    where
        F: Fn() + 'static,
    {
        self.on_press = Some(Rc::new(handler));
        self
    }

    pub fn content(&self) -> &str {
        &self.content
    }

    pub fn class_name(&self) -> &str {
        &self.class
    }

    pub fn button_variant(&self) -> &ButtonVariant {
        &self.variant
    }

    pub fn on_press_handler(&self) -> &Option<Rc<dyn Fn()>> {
        &self.on_press
    }

    pub fn is_disabled(&self) -> bool {
        self.disabled
    }
}

impl Component for Button {}

impl LowerToTree for Button {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let content = std::mem::take(&mut self.content);
        let class = std::mem::take(&mut self.class);
        let variant = self.variant;
        let on_press = self.on_press.take();
        let disabled = self.disabled;
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        let action_id: Option<ActionId> = on_press.map(|handler| {
            // Wrap the v0.4.1-style `Fn()` into the runtime's
            // `FnMut(&mut RuntimeCtx)` shape. Every action marks the tree
            // dirty + emits RequestRedraw — that's the contract from the
            // issue's §7. Renderers observe the signal on the next frame.
            tree.actions_mut().register_local(move |ctx| {
                handler();
                ctx.mark_dirty();
            })
        });
        Ok(tree.push_button_with_disabled_unchecked(
            parent, content, variant, style, action_id, disabled,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    use mikui_runtime::NodeKind;
    use std::cell::Cell;

    #[test]
    fn button_on_press_registers_an_action_that_marks_dirty() {
        let pressed = Rc::new(Cell::new(false));
        let pressed_in = Rc::clone(&pressed);

        let app = Mikui::new().child(Button::new("ok").on_press(move || pressed_in.set(true)));

        // Walk to the button node + grab its action id.
        let root = app.tree().get(app.tree().root()).unwrap();
        let button = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Button(b) = &button.kind else {
            panic!("expected Button")
        };
        let action = b.on_press.expect("action must be registered");

        let ctx = app.tree().actions().fire(action);
        assert!(pressed.get(), "user closure must fire");
        assert!(ctx.is_dirty(), "every action must mark dirty (§7)");
    }

    #[test]
    fn button_disabled_lowers_into_the_tree() {
        let app = Mikui::new().child(Button::new("Save").disabled(true));
        let root = app.tree().get(app.tree().root()).unwrap();
        let button = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Button(b) = &button.kind else {
            panic!("expected Button")
        };
        assert!(b.disabled);
    }

    #[test]
    fn button_defaults_to_not_disabled() {
        let app = Mikui::new().child(Button::new("Save"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let button = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Button(b) = &button.kind else {
            panic!("expected Button")
        };
        assert!(!b.disabled);
    }
}
