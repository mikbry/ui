use std::rc::Rc;

use mikui_runtime::{
    ActionId, AppTree, ButtonDetails, ButtonVariant, ClassParseError, NodeId, NodeKind, StyleClass,
};

pub use mikui_runtime::{ButtonIconPosition, ButtonSize};

use super::{Avatar, Component, LowerToTree, LoweringRegistry};

/// Cross-platform `Button` component.
pub struct Button {
    content: String,
    avatar: Option<Avatar>,
    class: String,
    variant: ButtonVariant,
    on_press: Option<Rc<dyn Fn()>>,
    disabled: bool,
    details: Option<Box<ButtonDetails>>,
}

impl Button {
    pub fn new(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            avatar: None,
            class: String::new(),
            variant: ButtonVariant::Primary,
            on_press: None,
            disabled: false,
            details: None,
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

    fn details(&mut self) -> &mut ButtonDetails {
        self.details.get_or_insert_with(Default::default)
    }

    /// Use explicit text or icon button dimensions.
    pub fn size(mut self, size: ButtonSize) -> Self {
        self.details().size = Some(size);
        self
    }

    /// Make the corners fully rounded.
    pub fn rounded(mut self, rounded: bool) -> Self {
        self.set_rounded(rounded);
        self
    }

    pub(crate) fn set_rounded(&mut self, rounded: bool) {
        self.details().rounded = rounded;
    }

    /// Set an accessible name, for example on an icon-only button.
    pub fn accessible_name(mut self, name: impl Into<String>) -> Self {
        self.details().accessible_name = Some(name.into());
        self
    }

    /// Paint a decorative vector icon in the button's foreground color.
    /// Optional secondary text positioned at the button's inline end.
    pub(crate) fn end_text(mut self, text: impl Into<String>) -> Self {
        self.details().end_text = Some(text.into());
        self
    }

    pub fn icon(mut self, position: ButtonIconPosition, document: mikui_vector::Document) -> Self {
        let details = self.details();
        match position {
            ButtonIconPosition::Start => details.leading_icon = Some(document.into()),
            ButtonIconPosition::End => details.trailing_icon = Some(document.into()),
        }
        self
    }

    /// Show a passive spinner and disable activation while loading.
    pub fn loading(mut self, position: ButtonIconPosition) -> Self {
        self.details().loading = Some(position);
        self
    }

    /// Render this control as an ordinary link in the DOM, with button chrome.
    /// A link uses native navigation, and its normal link keyboard behavior.
    pub fn link(mut self, href: impl Into<String>) -> Self {
        let details = self.details();
        details.href = Some(href.into());
        details.link_new_tab = false;
        self
    }

    /// Open the link in a new browser tab, without an opener or referrer.
    pub fn link_in_new_tab(mut self, href: impl Into<String>) -> Self {
        let details = self.details();
        details.href = Some(href.into());
        details.link_new_tab = true;
        self
    }

    pub(crate) fn has_href(&self) -> bool {
        self.details
            .as_ref()
            .is_some_and(|details| details.href.is_some())
    }

    pub(crate) fn has_name(&self) -> bool {
        !self.content.trim().is_empty()
            || self
                .details
                .as_ref()
                .and_then(|details| details.accessible_name.as_deref())
                .is_some_and(|name| !name.trim().is_empty())
    }

    /// Use an Avatar as the button's visible content, preserving the label as
    /// its accessible name. An empty label falls back to the Avatar's name.
    pub fn avatar_content(mut self, avatar: Avatar) -> Self {
        let label = std::mem::take(&mut self.content);
        let name = if label.is_empty() {
            avatar.name().to_owned()
        } else {
            label
        };
        let details = self.details();
        details.accessible_name.get_or_insert(name);
        details.size.get_or_insert(ButtonSize::Icon);
        self.avatar = Some(avatar.button_content());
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
        self.disabled || self.details.as_ref().is_some_and(|d| d.loading.is_some())
    }

    pub(super) fn into_presentation(self) -> (mikui_runtime::ButtonProps, String) {
        let disabled = self.is_disabled();
        let props = mikui_runtime::ButtonProps {
            label: self.content,
            variant: self.variant,
            on_press: None,
            disabled,
            details: self.details,
        };
        (props, self.class)
    }
}

impl Component for Button {}

impl LowerToTree for Button {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let content = std::mem::take(&mut self.content);
        let class = std::mem::take(&mut self.class);
        let variant = self.variant;
        let on_press = self.on_press.take();
        let disabled = self.is_disabled();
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
        let id = tree.push_button_with_disabled_unchecked(
            parent, content, variant, style, action_id, disabled,
        );
        if let Some(details) = self.details.take() {
            let NodeKind::Button(props) = &mut tree.get_mut(id).unwrap().kind else {
                unreachable!("push_button creates a Button");
            };
            props.details = Some(details);
        }
        if let Some(mut avatar) = self.avatar.take() {
            if let Err(error) = avatar.lower_to_tree(tree, id, registry) {
                tree.remove_node(id);
                return Err(error);
            }
        }
        Ok(id)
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
    fn named_loading_button_keeps_its_size_and_disables_activation() {
        let icon = crate::components::icon::fixture::check_document();
        let mut app = Mikui::new().child(
            Button::new("")
                .accessible_name("Submit")
                .size(ButtonSize::IconXs)
                .rounded(true)
                .icon(ButtonIconPosition::Start, icon)
                .loading(ButtonIconPosition::End)
                .on_press(|| panic!("a loading button must not receive activation")),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];
        assert!(!app.tree_mut().set_button_state(id, "", false));
        let node = app.tree().get(id).unwrap();
        let NodeKind::Button(props) = &node.kind else {
            panic!("expected a Button");
        };
        let details = props.details.as_ref().unwrap();
        assert_eq!(details.size, Some(ButtonSize::IconXs));
        assert!(details.rounded && details.has_start() && details.has_end());
        let semantics = mikui_runtime::access_semantics(node);
        assert_eq!(semantics.name.as_deref(), Some("Submit"));
        assert!(semantics.disabled);
        assert!(!semantics.focusable);
        assert!(semantics.actions.is_empty());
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
