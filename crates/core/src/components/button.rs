use std::rc::Rc;

use mikui_runtime::view_geometry::{ElementAttributes, InlineEndContent, ViewGeometry};
use mikui_runtime::{
    ActionId, AppTree, ButtonDetails, ButtonVariant, ClassParseError, NodeId, NodeKind, StyleClass,
};

pub use mikui_runtime::{ButtonIconPosition, ButtonSize};

use super::{element_command, Avatar, Component, Kbd, LowerToTree, LoweringRegistry};

/// Cross-platform `Button` component.
pub struct Button {
    content: String,
    title: Option<String>,
    avatar: Option<Avatar>,
    shortcut: Option<Box<Kbd>>,
    class: String,
    variant: ButtonVariant,
    on_press: Option<Rc<dyn Fn()>>,
    disabled: bool,
    invalid: bool,
    full_width: bool,
    submit: bool,
    placeholder: bool,
    command: Option<element_command::ButtonCommand>,
    feedback_icon: Option<(ButtonIconPosition, mikui_runtime::IconDocument)>,
    details: Option<Box<ButtonDetails>>,
    origin: crate::origin::Origin,
}

impl Button {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(content: impl Into<String>) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            content: content.into(),
            title: None,
            avatar: None,
            shortcut: None,
            class: String::new(),
            variant: ButtonVariant::Primary,
            on_press: None,
            disabled: false,
            invalid: false,
            full_width: false,
            submit: false,
            placeholder: false,
            command: None,
            feedback_icon: None,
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

    /// Fill the available inline width while keeping the button's chosen size.
    pub fn full_width(mut self, full_width: bool) -> Self {
        self.full_width = full_width;
        self
    }

    /// Write the label and icons in the muted colour, as a picker's trigger
    /// does while nothing is chosen.
    pub fn placeholder(mut self, empty: bool) -> Self {
        self.placeholder = empty;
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

    /// Optional advisory text for hosts that support a native title.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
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

    /// Keep the padding of a text Button on the sides that hold an icon.
    ///
    /// By default an icon makes the padding on its side smaller. With this, the
    /// icon keeps its place, its size and the gap to the label, and both sides
    /// keep the full padding. A loading spinner is not affected.
    ///
    /// ```
    /// use mikui_core::components::{icon::glyph, Button, ButtonIconPosition};
    ///
    /// let done = Button::new("Done")
    ///     .icon(ButtonIconPosition::Start, glyph::check_document())
    ///     .keep_text_padding();
    /// ```
    pub fn keep_text_padding(mut self) -> Self {
        self.details().keep_text_padding = true;
        self
    }

    /// Display a passive shortcut hint at the inline end of the button.
    pub fn shortcut(mut self, key: Kbd) -> Self {
        self.avatar = None;
        self.shortcut = Some(Box::new(key.inline()));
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
        self.shortcut = None;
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

    /// Mark this button invalid: it carries `aria-invalid="true"`, and a
    /// Button with a size, an icon, a spinner or a shortcut takes the invalid
    /// border and ring. One with none of these keeps the theme's own look, as
    /// does [`ButtonSize::Inline`]. A Button inside an invalid
    /// [Field](super::Field) is not invalid by itself.
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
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

    /// Make this the submit control for an enclosing [Form](super::Form).
    /// A link retains navigation semantics.
    /// So far the form is sent only on the Web (#1447); elsewhere use
    /// [`Button::on_press`].
    pub fn submit(mut self) -> Self {
        self.submit = true;
        self
    }

    /// Request a platform clipboard write when the button is activated.
    pub fn copy_text(mut self, text: impl Into<String>) -> Self {
        self.command = Some(element_command::ButtonCommand::Copy(text.into()));
        self
    }

    /// Toggle a persistent pressed state on each activation.
    pub fn toggle_pressed(mut self, pressed: bool) -> Self {
        self.command = Some(element_command::ButtonCommand::Toggle(pressed));
        self
    }

    /// Replace the configured icon while pressed or after a successful copy.
    pub fn feedback_icon(
        mut self,
        position: ButtonIconPosition,
        document: mikui_vector::Document,
    ) -> Self {
        self.feedback_icon = Some((position, document.into()));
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

    pub(super) fn is_invalid(&self) -> bool {
        self.invalid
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
        let _origin = self.origin.enter();
        if self.shortcut.is_some() {
            self.details().size.get_or_insert(ButtonSize::Default);
        }
        let content = std::mem::take(&mut self.content);
        let class = std::mem::take(&mut self.class);
        let variant = self.variant;
        let on_press = self.on_press.take();
        let disabled = self.is_disabled();
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        let submit = self.submit && !self.has_href();
        let command = self.command.take().filter(|_| !self.has_href());
        let action_id: Option<ActionId> =
            (submit || on_press.is_some() || command.is_some()).then(|| {
                // Wrap the v0.4.1-style `Fn()` into the runtime's
                // `FnMut(&mut RuntimeCtx)` shape. Every action marks the tree
                // dirty + emits RequestRedraw — that's the contract from the
                // issue's §7. Renderers observe the signal on the next frame.
                tree.actions_mut().register_local(move |ctx| {
                    if let Some(handler) = &on_press {
                        handler();
                    }
                    ctx.mark_dirty();
                })
            });
        let id = tree.push_button_with_disabled_unchecked(
            parent, content, variant, style, action_id, disabled,
        );
        let mut attributes = Vec::new();
        if let Some(title) = self.title.take() {
            attributes.push(("title", title));
        }
        if self.invalid {
            attributes.push(("aria-invalid", "true".into()));
        }
        if !attributes.is_empty() {
            tree.set_presentation(id, ElementAttributes(attributes));
        }
        if self.full_width {
            tree.set_presentation(
                id,
                ViewGeometry {
                    full_width: true,
                    ..Default::default()
                },
            );
        }
        if submit {
            tree.set_binding(id, crate::headless::form::Role::Submit);
        }
        if self.placeholder {
            let muted = mikui_style::element::Paint::MutedForeground;
            tree.set_presentation(id, mikui_style::element::Foreground(muted));
            tree.set_presentation(id, mikui_style::element::HoverForeground(muted));
        }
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
        if let Some(mut shortcut) = self.shortcut.take() {
            let child = match shortcut.lower_to_tree(tree, id, registry) {
                Ok(child) => child,
                Err(error) => {
                    tree.remove_node(id);
                    return Err(error);
                }
            };
            let NodeKind::Button(props) = &tree.get(id).expect("new button").kind else {
                unreachable!("push_button creates a Button");
            };
            let details = props.details.as_ref().expect("shortcut uses sized button");
            let size = details.size.unwrap_or_default().as_str();
            let metrics = mikui_style::button::button(size, details.href.is_some());
            let gap = if props.label.is_empty() && !details.has_adornments() {
                0
            } else {
                metrics.gap
            };
            tree.set_presentation(
                id,
                InlineEndContent {
                    child,
                    gap,
                    padding: metrics.icon_padding,
                    border: metrics.border,
                    padding_reduction: metrics.padding_for(details.has_end())
                        - metrics.icon_padding,
                },
            );
            tree.declare_ids::<InlineEndContent>(id);
        }
        if let Some(command) = command {
            element_command::bind_button(tree, id, command, self.feedback_icon.take());
        }
        Ok(id)
    }
}

/// Set the attributes an owner gives its trigger or close button, keeping the
/// Button's own `title` and `aria-invalid`.
pub(crate) fn set_owner_attributes(
    tree: &mut AppTree,
    id: NodeId,
    owner: Vec<(&'static str, String)>,
) {
    let mut attributes = tree
        .presentation::<ElementAttributes>(id)
        .map_or_else(Vec::new, |own| own.0.clone());
    attributes.retain(|(name, _)| matches!(*name, "title" | "aria-invalid"));
    attributes.extend(owner);
    tree.set_presentation(id, ElementAttributes(attributes));
}

/// Give an inline link inside a description its underline and hover colour.
pub(crate) fn description_link(tree: &mut mikui_runtime::AppTree, id: mikui_runtime::NodeId) {
    let (line, rest, hover) = mikui_style::button::DESCRIPTION_LINK;
    let Some(node) = tree.get(id) else { return };
    let children = node.children.clone();
    if matches!(&node.kind, mikui_runtime::NodeKind::Button(b)
        if b.variant == mikui_runtime::ButtonVariant::Link)
    {
        tree.set_presentation(id, line);
        tree.set_presentation(id, rest);
        tree.set_presentation(id, hover);
    }
    for child in children {
        description_link(tree, child);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_placeholder_is_written_in_the_muted_colour() {
        use super::super::Mikui;
        use mikui_style::element::{Foreground, HoverForeground, Paint};
        let (tree, _) = Mikui::new()
            .child(super::Button::new("Pick").placeholder(true))
            .child(super::Button::new("Done").placeholder(false))
            .into_parts();
        let ids = tree.get(tree.root()).unwrap().children.clone();
        let tone = |id| {
            (
                tree.presentation::<Foreground>(id).map(|tone| tone.0),
                tree.presentation::<HoverForeground>(id).map(|tone| tone.0),
            )
        };
        let muted = Some(Paint::MutedForeground);
        assert_eq!(tone(ids[0]), (muted, muted));
        assert_eq!(tone(ids[1]), (None, None));
    }

    use super::*;
    use crate::components::{icon::glyph, Mikui};
    use mikui_runtime::NodeKind;
    use std::cell::Cell;

    #[test]
    fn shortcut_is_passive_and_does_not_replace_the_button_label() {
        use crate::components::view_input::{InlineElement, Passive};
        use mikui_runtime::{tree_access_semantics, AccessRole};

        let app = Mikui::new().child(
            Button::new("Accept")
                .shortcut(Kbd::new("⏎"))
                .on_press(|| {}),
        );
        let tree = app.tree();
        let id = tree.get(tree.root()).unwrap().children[0];
        let button = tree.get(id).unwrap();
        let content = tree.presentation::<InlineEndContent>(id).unwrap();
        assert_eq!(button.children, [content.child]);
        let semantics = tree_access_semantics(tree, button);
        assert_eq!(semantics.role, AccessRole::Button);
        assert_eq!(semantics.name.as_deref(), Some("Accept"));
        assert!(semantics.focusable);
        assert!(tree.presentation::<Passive>(content.child).is_some());
        assert!(matches!(
            tree.presentation::<InlineElement>(content.child),
            Some(InlineElement::Keyboard)
        ));
        let cap = tree.get(content.child).unwrap();
        assert!(!tree_access_semantics(tree, cap).focusable);
        assert!(
            matches!(&tree.get(cap.children[0]).unwrap().kind, NodeKind::Text(text) if text.content == "⏎")
        );
    }

    #[test]
    fn toggle_command_projects_button_semantics_and_the_feedback_icon() {
        use element_command::{dispatch, ButtonState};
        let idle: mikui_runtime::IconDocument = glyph::chevron_document(false).into();
        let active: mikui_runtime::IconDocument = glyph::check_document().into();
        let mut app = Mikui::new().child(
            Button::new("Favorite")
                .icon(ButtonIconPosition::Start, idle.document().clone())
                .feedback_icon(ButtonIconPosition::Start, active.document().clone())
                .toggle_pressed(false),
        );
        let tree = app.tree_mut();
        let id = tree.get(tree.root()).unwrap().children[0];
        for (pressed, icon) in [(true, active), (false, idle)] {
            assert_eq!(dispatch(tree, id).unwrap().changed, Some(id));
            assert_eq!(
                tree.presentation::<ButtonState>(id).unwrap().pressed,
                Some(pressed)
            );
            let NodeKind::Button(props) = &tree.get(id).unwrap().kind else {
                unreachable!()
            };
            assert_eq!(
                props.details.as_ref().unwrap().leading_icon.as_ref(),
                Some(&icon)
            );
        }
        tree.set_button_state(id, "Favorite", true);
        assert!(dispatch(tree, id).is_none());
    }

    #[test]
    fn copy_feedback_expires_without_accepting_stale_requests() {
        use element_command::{confirm_copy, dispatch, expire_copy, CopyState, Effect};
        let mut app = Mikui::new().child(Button::new("Copy").copy_text("example"));
        let tree = app.tree_mut();
        let id = tree.get(tree.root()).unwrap().children[0];
        let request = |tree: &mut AppTree| {
            let Effect::CopyWithFeedback { text, request } = dispatch(tree, id).unwrap().effect
            else {
                panic!("expected clipboard effect")
            };
            assert_eq!(text, "example");
            request
        };
        let first = request(tree);
        let second = request(tree);
        assert!(!tree.presentation::<CopyState>(id).unwrap().copied);
        assert!(!confirm_copy(tree, first));
        assert!(confirm_copy(tree, second));
        assert!(tree.presentation::<CopyState>(id).unwrap().copied);
        let third = request(tree);
        assert!(confirm_copy(tree, third));
        assert!(!expire_copy(tree, second));
        assert!(tree.presentation::<CopyState>(id).unwrap().copied);
        assert!(expire_copy(tree, third));
        assert!(!tree.presentation::<CopyState>(id).unwrap().copied);
        tree.remove_node(id).unwrap();
        assert!(!confirm_copy(tree, third));
    }

    #[test]
    fn only_an_invalid_button_says_so_and_keeps_its_title() {
        let app = Mikui::new()
            .child(Button::new("Bad").title("Why").invalid(true))
            .child(Button::new("Good").invalid(false))
            .child(
                Button::new("Again")
                    .invalid(true)
                    .invalid(false)
                    .title("Why"),
            );
        let tree = app.tree();
        let attributes: Vec<_> = tree
            .get(tree.root())
            .unwrap()
            .children
            .iter()
            .map(|&id| {
                tree.presentation::<ElementAttributes>(id)
                    .map(|all| all.0.clone())
            })
            .collect();
        let title = ("title", "Why".to_owned());
        let invalid = ("aria-invalid", "true".to_owned());
        assert_eq!(
            attributes,
            [Some(vec![title.clone(), invalid]), None, Some(vec![title])]
        );
    }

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
