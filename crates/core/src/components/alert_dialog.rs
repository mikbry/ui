use std::rc::Rc;

use mikui_runtime::reconcile::Facts;
use mikui_runtime::{AppTree, ButtonVariant, ClassParseError, NodeId, NodeKind, StyleClass};
use serde_json::json;

use super::{Button, ButtonSize, Component, Icon, LowerToTree, LoweringRegistry, Text, View};

/// The width and layout of an alert dialog panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum AlertDialogSize {
    #[default]
    Default,
    Sm,
}

impl AlertDialogSize {
    fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Sm => "sm",
        }
    }
}

/// Whether a dialog is open, and its highlight, are its own state.
const TRIGGER: Facts = Facts {
    own_props: &["open", "highlighted"],
    ..Facts::NONE
};

const PANEL: Facts = Facts {
    own_classes: &["hidden"],
    ..Facts::NONE
};

/// Declare what a comparison must keep of one dialog's nodes.
pub(super) fn declare(tree: &mut AppTree, trigger: NodeId, panel: NodeId) {
    tree.set_facts(trigger, &TRIGGER);
    tree.set_facts(panel, &PANEL);
}

struct DescriptionLink {
    before: String,
    label: String,
    href: String,
    after: String,
}

/// Cross-platform `Alert Dialog` (#582) — shadcn's `alert-dialog.tsx`.
///
/// ## Why a label-only trigger, same reasoning as `ContextMenu`/`HoverCard`
///
/// Same argument as those two: `mikui-graphics` hit-tests by walking a
/// per-frame `Vec<HitTestEntry>`, which only `Button`/`TextField`/a few
/// `Custom` leaves ever push one into — a plain `View`/`Text` wrapping
/// arbitrary content pushes none. So, like them, the trigger is its own
/// `"alert_dialog_trigger"` `Custom` leaf (a label, painted like a
/// `Button`), not arbitrary wrapped content.
///
/// ## Why Cancel/Action are real `Button`s with an `on_press` of their
/// own, always — even with no caller-supplied callback
///
/// Unlike `ContextMenu`'s items (whose `on_press` is `None` unless the
/// caller supplied one via `on_select`), both buttons here are *always*
/// actionable: a `Button` with `on_press: None` never reaches the
/// keyboard Enter/Space activation path at all (`WgpuApp::
/// focused_actionable_button` only returns a focused `Button` whose own
/// `on_press` is `Some`) — and Cancel must still be Enter/Space-
/// reachable even when the caller gave it nothing to do beyond closing
/// the dialog. So both always wrap a closure (a no-op if the caller
/// didn't supply one via [`AlertDialog::on_cancel`]/[`AlertDialog::
/// on_action`]), giving every backend one uniform "a `Button` inside an
/// open dialog's content just fired — close the dialog" rule to apply
/// after click/Enter/Space on Cancel or on an action configured to close,
/// regardless of whether the caller supplied a callback.
///
/// ## Why closing isn't done inside either button's own `on_press`
///
/// Same reasoning as `ContextMenu`'s own doc on this: a `Button`'s
/// `on_press` closure has no tree access to call [`close_alert_dialog`]
/// with. Each backend's own input-handling code closes the dialog right
/// after firing whichever of the two buttons the click/keypress landed
/// on — see [`trigger_for`], [`cancel_button_id`], [`action_button_id`].
///
/// ## Scope decisions (#672 round 2)
///
/// - An explicit size selects themed modal panel chrome. Existing callers
///   without a size or media retain the in-flow content and its original
///   input behavior. Both presentations keep the whole content subtree
///   mounted and restore trigger focus when the dialog is dismissed.
/// - No nested/stacked alert dialogs — each backend's own "while any
///   dialog is open" input restriction assumes at most one open at once
///   (same single-dialog assumption a real modal UI almost always has in
///   practice); opening a second while one is already open is undefined
///   rather than explicitly guarded against.
/// - A real `AlertDialogCancel` never carries an action in Radix either
///   (it's "just close"); `cancel_label` defaults to `"Cancel"` and
///   `action_label` to `"Continue"`, shadcn's own `alert-dialog.tsx`
///   demo defaults.
pub struct AlertDialog {
    trigger_label: String,
    title: String,
    description: String,
    description_link: Option<DescriptionLink>,
    size: Option<AlertDialogSize>,
    trigger_variant: Option<ButtonVariant>,
    cancel_variant: ButtonVariant,
    action_variant: ButtonVariant,
    action_closes: bool,
    media: Option<Icon>,
    media_destructive: bool,
    cancel_label: String,
    action_label: String,
    class: String,
    retired: mikui_runtime::tree::Retired,
    disabled: bool,
    on_cancel: Option<Rc<dyn Fn()>>,
    on_action: Option<Rc<dyn Fn()>>,
    origin: crate::origin::Origin,
}

impl AlertDialog {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(trigger_label: impl Into<String>) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            trigger_label: trigger_label.into(),
            title: String::new(),
            description: String::new(),
            description_link: None,
            size: None,
            trigger_variant: None,
            cancel_variant: ButtonVariant::Outline,
            action_variant: ButtonVariant::Primary,
            action_closes: true,
            media: None,
            media_destructive: false,
            cancel_label: "Cancel".to_string(),
            action_label: "Continue".to_string(),
            class: String::new(),
            retired: Default::default(),
            disabled: false,
            on_cancel: None,
            on_action: None,
        }
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self.description_link = None;
        self
    }

    /// Place a semantic link inside the description, between two text runs.
    pub fn description_link(
        mut self,
        before: impl Into<String>,
        label: impl Into<String>,
        href: impl Into<String>,
        after: impl Into<String>,
    ) -> Self {
        let link = DescriptionLink {
            before: before.into(),
            label: label.into(),
            href: href.into(),
            after: after.into(),
        };
        self.description = format!("{}{}{}", link.before, link.label, link.after);
        self.description_link = Some(link);
        self
    }

    /// Use the themed modal panel layout at the requested size.
    pub fn size(mut self, size: AlertDialogSize) -> Self {
        self.size = Some(size);
        self
    }

    pub fn trigger_variant(mut self, variant: ButtonVariant) -> Self {
        self.trigger_variant = Some(variant);
        self
    }

    pub fn cancel_variant(mut self, variant: ButtonVariant) -> Self {
        self.cancel_variant = variant;
        self
    }

    pub fn action_variant(mut self, variant: ButtonVariant) -> Self {
        self.action_variant = variant;
        self
    }

    /// Choose whether activating the action also closes the dialog. Cancel
    /// and Escape always close, and the action callback always runs on activation.
    pub fn action_closes(mut self, closes: bool) -> Self {
        self.action_closes = closes;
        self
    }

    /// Show an icon in the dialog's header media slot.
    pub fn media(mut self, icon: Icon) -> Self {
        self.media = Some(icon);
        self
    }

    /// Use the destructive color treatment for the media slot.
    pub fn media_destructive(mut self, destructive: bool) -> Self {
        self.media_destructive = destructive;
        self
    }

    pub fn cancel_label(mut self, label: impl Into<String>) -> Self {
        self.cancel_label = label.into();
        self
    }

    pub fn action_label(mut self, label: impl Into<String>) -> Self {
        self.action_label = label.into();
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Fires when Cancel is activated, in addition to the dialog closing
    /// (every backend closes it regardless of whether this is set — see
    /// this module's own doc).
    pub fn on_cancel<F>(mut self, handler: F) -> Self
    where
        F: Fn() + 'static,
    {
        self.on_cancel = Some(Rc::new(handler));
        self
    }

    /// Fires when Action is activated. The dialog closes unless
    /// [`Self::action_closes`] was set to `false`.
    pub fn on_action<F>(mut self, handler: F) -> Self
    where
        F: Fn() + 'static,
    {
        self.on_action = Some(Rc::new(handler));
        self
    }
}

impl Component for AlertDialog {}

impl LowerToTree for AlertDialog {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let tree = &mut *self.retired.scope(tree);
        let class = std::mem::take(&mut self.class);
        let trigger_label = std::mem::take(&mut self.trigger_label);
        let title = std::mem::take(&mut self.title);
        let description = std::mem::take(&mut self.description);
        let cancel_label = std::mem::take(&mut self.cancel_label);
        let action_label = std::mem::take(&mut self.action_label);
        let disabled = self.disabled;
        let on_cancel = super::take_handler(tree, &mut self.on_cancel);
        let on_action = super::take_handler(tree, &mut self.on_action);

        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        let wrapper_id = tree.push_view_unchecked(parent, style);

        let size = self
            .size
            .or_else(|| self.media.as_ref().map(|_| AlertDialogSize::Default));
        let use_panel = size.is_some();
        let trigger_variant = self.trigger_variant.unwrap_or(if use_panel {
            ButtonVariant::Outline
        } else {
            ButtonVariant::Ghost
        });
        let description_link = self.description_link.take();
        let trigger_props = json!({
            "label": trigger_label,
            "open": false,
            "panel_size": size.map(AlertDialogSize::as_str),
            "variant": trigger_variant,
            "action_closes": self.action_closes,
            "description_link": description_link.as_ref().map(|link| json!({
                "before": link.before,
                "label": link.label,
                "href": link.href,
                "after": link.after,
            })),
            // `mikui-console`'s own equivalent of `mikui-graphics`'s real
            // Tab-focus trap between the two real `Button` nodes (#672
            // round 2) — the console's cursor model has no per-`NodeId`
            // Tab focus of its own (see `ContextMenu`'s own `highlighted`
            // prop for the established precedent this mirrors); `0` =
            // Cancel, `1` = Action. Unused by `mikui-graphics`/`mikui-web`.
            "highlighted": 0,
            "disabled": disabled,
        });
        let trigger = tree.push_custom(
            wrapper_id,
            "alert_dialog_trigger",
            trigger_props,
            "alert-dialog-trigger",
        )?;

        let content_class = match size {
            Some(AlertDialogSize::Default) => "alert-dialog-panel hidden",
            Some(AlertDialogSize::Sm) => "alert-dialog-panel alert-dialog-panel-sm hidden",
            None => "hidden",
        };
        let content_style = StyleClass::from_str(content_class.to_owned());
        let _ = content_style.parse()?;
        let content_id = tree.push_view_unchecked(wrapper_id, content_style);
        declare(tree, trigger, content_id);
        tree.set_presentation(content_id, mikui_style::element::Scrim::MODAL);
        tree.set_presentation(content_id, mikui_style::modal::FRAME);
        if use_panel {
            tree.set_presentation(content_id, mikui_runtime::view_geometry::OutOfFlow);
            if matches!(size, Some(AlertDialogSize::Sm)) {
                tree.set_presentation(content_id, mikui_runtime::view_geometry::EqualActions);
            }
        }
        // Fixed child order ([`AlertDialog`]'s own doc on why both
        // buttons always carry an `on_press`) — `cancel_button_id`/
        // `action_button_id` read `children[2]`/`children[3]` by this
        // exact position, same fixed-shape convention `content_id_of`
        // itself already relies on.
        let title = Text::new(title);
        let description = Text::new(description);
        let (title, description) = if use_panel {
            (
                title
                    .variant(mikui_runtime::TextVariant::Heading2)
                    .class("alert-dialog-title text-base text-center font-medium"),
                description
                    .class("alert-dialog-description text-sm text-center text-muted-foreground"),
            )
        } else {
            (title, description)
        };
        registry.lower_boxed(Box::new(title), tree, content_id)?;
        let description = registry.lower_boxed(Box::new(description), tree, content_id)?;
        if use_panel {
            tree.set_presentation(description, mikui_style::element::BalancedText::BELOW_MD);
        }
        let cancel_button = Button::new(cancel_label)
            .variant(self.cancel_variant)
            .on_press(move || {
                if let Some(cb) = &on_cancel {
                    cb();
                }
            });
        let cancel_button = if use_panel {
            cancel_button.size(ButtonSize::Default)
        } else {
            cancel_button
        };
        registry.lower_boxed(Box::new(cancel_button), tree, content_id)?;
        let action_button = Button::new(action_label)
            .variant(self.action_variant)
            .on_press(move || {
                if let Some(cb) = &on_action {
                    cb();
                }
            });
        let action_button = if use_panel {
            action_button.size(ButtonSize::Default)
        } else {
            action_button
        };
        registry.lower_boxed(Box::new(action_button), tree, content_id)?;
        if let Some(icon) = self.media.take() {
            let class = if self.media_destructive {
                "alert-dialog-media alert-dialog-media-destructive flex items-center justify-center w-10 h-10"
            } else {
                "alert-dialog-media flex items-center justify-center w-10 h-10"
            };
            // As shadcn's `[&_svg:not([class*='size-'])]:size-6`.
            let icon = icon.default_size(mikui_style::modal::ALERT_DIALOG.icon_size as u32);
            let media = View::new().class(class).child(icon);
            let id = registry.lower_boxed(Box::new(media), tree, content_id)?;
            tree.set_presentation(id, mikui_runtime::view_geometry::CenterInline);
        }
        if let Some(link) = description_link {
            let description_link = Button::new(link.label)
                .class("alert-dialog-description-link")
                .variant(ButtonVariant::Link)
                .size(ButtonSize::Sm)
                .link(link.href);
            registry.lower_boxed(Box::new(description_link), tree, content_id)?;
        }

        Ok(wrapper_id)
    }
}

struct TriggerState {
    open: bool,
    disabled: bool,
    highlighted: usize,
}

fn read_trigger_state(tree: &AppTree, id: NodeId) -> Option<TriggerState> {
    let node = tree.get(id)?;
    let NodeKind::Custom { type_name, props } = &node.kind else {
        return None;
    };
    if type_name != "alert_dialog_trigger" {
        return None;
    }
    Some(TriggerState {
        open: props.get("open").and_then(|v| v.as_bool()).unwrap_or(false),
        disabled: props
            .get("disabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        highlighted: props
            .get("highlighted")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as usize,
    })
}

/// `trigger_id`'s content `View` — its only child, pushed right after it
/// in [`AlertDialog`]'s own `lower_to_tree`. Same shape as `ContextMenu`'s/
/// `HoverCard`'s own `content_id_of`.
fn content_id_of(tree: &AppTree, trigger_id: NodeId) -> Option<NodeId> {
    let wrapper_id = tree.get(trigger_id)?.parent?;
    let children = tree.get(wrapper_id)?.children.clone();
    let trigger_index = children.iter().position(|&c| c == trigger_id)?;
    children.get(trigger_index + 1).copied()
}

/// The Cancel `Button`'s `NodeId` — content `View`'s 3rd child (index 2),
/// fixed by [`AlertDialog::lower_to_tree`]'s own child order.
pub fn cancel_button_id(tree: &AppTree, trigger_id: NodeId) -> Option<NodeId> {
    content_id_of(tree, trigger_id).and_then(|id| tree.get(id)?.children.get(2).copied())
}

/// The Action `Button`'s `NodeId` — content `View`'s 4th child (index 3).
pub fn action_button_id(tree: &AppTree, trigger_id: NodeId) -> Option<NodeId> {
    content_id_of(tree, trigger_id).and_then(|id| tree.get(id)?.children.get(3).copied())
}

/// The optional hyperlink in the dialog's description.
pub fn description_link_id(tree: &AppTree, trigger_id: NodeId) -> Option<NodeId> {
    let content = tree.get(content_id_of(tree, trigger_id)?)?;
    content.children.iter().copied().find(|&id| {
        tree.get(id).is_some_and(|node| {
            matches!(&node.kind, NodeKind::Button(props) if props.details.as_ref().is_some_and(|details| details.href.is_some()))
                && node.class.raw().split_whitespace().any(|token| token == "alert-dialog-description-link")
        })
    })
}

/// Whether activating a dialog button also dismisses the modal.
pub fn should_close_after_button(tree: &AppTree, trigger_id: NodeId, button_id: NodeId) -> bool {
    let Some(NodeKind::Custom { type_name, props }) = tree.get(trigger_id).map(|node| &node.kind)
    else {
        return false;
    };
    if props["dialog"] == true {
        return super::dialog::dismisses(tree, trigger_id, button_id);
    }
    type_name == "alert_dialog_trigger"
        && (cancel_button_id(tree, trigger_id) == Some(button_id)
            || (props["action_closes"].as_bool().unwrap_or(true)
                && action_button_id(tree, trigger_id) == Some(button_id)))
}

fn write_trigger_props(tree: &mut AppTree, id: NodeId, open: bool, highlighted: usize) -> bool {
    let Some(node) = tree.get(id) else {
        return false;
    };
    let NodeKind::Custom { props, .. } = &node.kind else {
        return false;
    };
    let mut new_props = props.clone();
    new_props["open"] = json!(open);
    new_props["highlighted"] = json!(highlighted);
    tree.set_custom_props(id, &new_props)
}

/// Opens `trigger_id`'s dialog (resets the highlight to Cancel, index
/// `0` — same "always reopen pointed at the safe default" convention
/// `ContextMenu::open_context_menu` already follows). `false` if
/// `trigger_id` isn't an `"alert_dialog_trigger"` node, is disabled, or
/// is already open.
pub fn open_alert_dialog(tree: &mut AppTree, trigger_id: NodeId) -> bool {
    let Some(state) = read_trigger_state(tree, trigger_id) else {
        return false;
    };
    if state.disabled || state.open {
        return false;
    }
    let changed = write_trigger_props(tree, trigger_id, true, 0);
    if changed {
        if let Some(content_id) = content_id_of(tree, trigger_id) {
            super::disclosure::set_disclosure_content_open(tree, content_id, true);
        }
    }
    changed
}

/// Closes `trigger_id`'s dialog. `false` if it isn't an
/// `"alert_dialog_trigger"` node or is already closed — safe to call
/// unconditionally.
pub fn close_alert_dialog(tree: &mut AppTree, trigger_id: NodeId) -> bool {
    let Some(state) = read_trigger_state(tree, trigger_id) else {
        return false;
    };
    if !state.open {
        return false;
    }
    let changed = write_trigger_props(tree, trigger_id, false, state.highlighted);
    if changed {
        if let Some(content_id) = content_id_of(tree, trigger_id) {
            super::disclosure::set_disclosure_content_open(tree, content_id, false);
        }
    }
    changed
}

pub fn is_alert_dialog_open(tree: &AppTree, trigger_id: NodeId) -> bool {
    read_trigger_state(tree, trigger_id).is_some_and(|s| s.open)
}

/// `mikui-console`'s own navigation (#672 round 2 — see the trigger's
/// own `highlighted` prop doc): move the highlighted button by `delta`
/// (`-1`/`+1`), wrapping between Cancel (`0`) and Action (`1`). No-op on
/// a closed dialog.
pub fn move_highlight(tree: &mut AppTree, trigger_id: NodeId, delta: i32) -> bool {
    let Some(state) = read_trigger_state(tree, trigger_id) else {
        return false;
    };
    if !state.open {
        return false;
    }
    let next = (state.highlighted as i32 + delta).rem_euclid(2) as usize;
    if next == state.highlighted {
        return false;
    }
    write_trigger_props(tree, trigger_id, state.open, next)
}

/// `mikui-console`'s own `highlighted`-button lookup — `None` means
/// `trigger_id` isn't an `"alert_dialog_trigger"` node or the dialog is
/// closed (nothing to confirm); otherwise the Cancel or Action
/// `NodeId` the trigger's own `highlighted` index currently names.
pub fn highlighted_button_id(tree: &AppTree, trigger_id: NodeId) -> Option<NodeId> {
    let state = read_trigger_state(tree, trigger_id)?;
    if !state.open {
        return None;
    }
    if state.highlighted == 0 {
        cancel_button_id(tree, trigger_id)
    } else {
        action_button_id(tree, trigger_id)
    }
}

/// Given the content `View` (or anything inside it — the title, the
/// description, Cancel, or Action) or the trigger leaf itself, returns
/// the `"alert_dialog_trigger"` node id — same fixed two-hop walk as
/// `ContextMenu::trigger_for`/`HoverCard::trigger_for`, for the same
/// reason (this exact tree shape is the only one `AlertDialog::
/// lower_to_tree` ever builds).
pub fn trigger_for(tree: &AppTree, node: NodeId) -> Option<NodeId> {
    if read_trigger_state(tree, node).is_some() {
        return Some(node);
    }
    let mut current = node;
    loop {
        let parent = tree.get(current)?.parent?;
        if let Some(&first_child) = tree.get(parent)?.children.first() {
            if read_trigger_state(tree, first_child).is_some()
                && tree.get(parent)?.children.get(1) == Some(&current)
            {
                return Some(first_child);
            }
        }
        current = parent;
    }
}

/// Every currently-open `AlertDialog` trigger, anywhere in the tree —
/// same shape as `ContextMenu::open_trigger_ids`. Backends use this to
/// find the (at most one, per this module's own "Scope decisions") open
/// dialog to restrict Tab order/outside clicks to, or to force-close on
/// Escape.
pub fn open_trigger_ids(tree: &AppTree) -> Vec<NodeId> {
    tree.nodes()
        .filter(|n| {
            matches!(&n.kind, NodeKind::Custom { type_name, props }
                if type_name == "alert_dialog_trigger"
                    && props.get("open").and_then(|v| v.as_bool()).unwrap_or(false))
        })
        .map(|n| n.id)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;

    fn trigger_id(app: &Mikui) -> NodeId {
        let wrapper = app.tree().get(app.tree().root()).unwrap().children[0];
        app.tree().get(wrapper).unwrap().children[0]
    }

    #[test]
    fn styled_dialog_keeps_the_panel_and_optional_link_across_open_and_close() {
        let mut app = Mikui::new().child(
            AlertDialog::new("Delete")
                .size(AlertDialogSize::Sm)
                .description_link("Review ", "Settings", "#", " before deleting.")
                .action_variant(ButtonVariant::Destructive)
                .action_closes(false),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        let children = &app.tree().get(root.children[0]).unwrap().children;
        let (trigger, content) = (children[0], children[1]);
        assert!(open_alert_dialog(app.tree_mut(), trigger));
        let tree = app.tree();
        let panel = tree.get(content).unwrap();
        assert_eq!(
            panel.class.raw(),
            "alert-dialog-panel alert-dialog-panel-sm"
        );
        let cancel = cancel_button_id(tree, trigger).unwrap();
        let action = action_button_id(tree, trigger).unwrap();
        assert!(should_close_after_button(tree, trigger, cancel));
        assert!(!should_close_after_button(tree, trigger, action));
        let NodeKind::Button(props) = &tree.get(action).unwrap().kind else {
            panic!("expected action button")
        };
        assert_eq!(props.variant, ButtonVariant::Destructive);
        assert_eq!(description_link_id(tree, trigger), Some(panel.children[4]));
        let NodeKind::Button(link) = &tree.get(panel.children[4]).unwrap().kind else {
            panic!("expected a link")
        };
        assert_eq!(
            link.details
                .as_ref()
                .and_then(|details| details.href.as_deref()),
            Some("#")
        );
        assert!(close_alert_dialog(app.tree_mut(), trigger));
        assert_eq!(
            app.tree().get(content).unwrap().class.raw(),
            "alert-dialog-panel alert-dialog-panel-sm hidden"
        );
    }

    #[test]
    fn lowers_a_trigger_leaf_and_a_hidden_content_view_with_title_description_and_two_buttons() {
        let app = Mikui::new().child(
            AlertDialog::new("Delete")
                .title("Are you sure?")
                .description("This cannot be undone."),
        );
        let wrapper = app.tree().get(app.tree().root()).unwrap().children[0];
        let wrapper_node = app.tree().get(wrapper).unwrap();
        assert_eq!(wrapper_node.children.len(), 2);
        assert!(matches!(
            app.tree().get(wrapper_node.children[0]).unwrap().kind,
            NodeKind::Custom { ref type_name, .. } if type_name == "alert_dialog_trigger"
        ));
        let content = wrapper_node.children[1];
        let content_node = app.tree().get(content).unwrap();
        assert!(content_node.resolved.hidden);
        assert_eq!(content_node.children.len(), 4);
        assert!(matches!(
            app.tree().get(content_node.children[2]).unwrap().kind,
            NodeKind::Button(_)
        ));
        assert!(matches!(
            app.tree().get(content_node.children[3]).unwrap().kind,
            NodeKind::Button(_)
        ));
    }

    #[test]
    fn open_shows_the_content_view_and_close_hides_it_again() {
        let mut app = Mikui::new().child(AlertDialog::new("Delete"));
        let id = trigger_id(&app);
        assert!(open_alert_dialog(app.tree_mut(), id));
        assert!(is_alert_dialog_open(app.tree(), id));
        let content = content_id_of(app.tree(), id).unwrap();
        assert!(!app.tree().get(content).unwrap().resolved.hidden);

        assert!(close_alert_dialog(app.tree_mut(), id));
        assert!(!is_alert_dialog_open(app.tree(), id));
        assert!(app.tree().get(content).unwrap().resolved.hidden);
    }

    #[test]
    fn opening_an_already_open_dialog_is_a_no_op() {
        let mut app = Mikui::new().child(AlertDialog::new("Delete"));
        let id = trigger_id(&app);
        assert!(open_alert_dialog(app.tree_mut(), id));
        assert!(!open_alert_dialog(app.tree_mut(), id));
    }

    #[test]
    fn closing_an_already_closed_dialog_is_a_no_op() {
        let mut app = Mikui::new().child(AlertDialog::new("Delete"));
        let id = trigger_id(&app);
        assert!(!close_alert_dialog(app.tree_mut(), id));
    }

    #[test]
    fn disabled_trigger_ignores_open() {
        let mut app = Mikui::new().child(AlertDialog::new("Delete").disabled(true));
        let id = trigger_id(&app);
        assert!(!open_alert_dialog(app.tree_mut(), id));
        assert!(!is_alert_dialog_open(app.tree(), id));
    }

    #[test]
    fn move_highlight_wraps_between_cancel_and_action() {
        let mut app = Mikui::new().child(AlertDialog::new("Delete"));
        let id = trigger_id(&app);
        open_alert_dialog(app.tree_mut(), id);
        assert_eq!(
            highlighted_button_id(app.tree(), id),
            cancel_button_id(app.tree(), id)
        );

        assert!(move_highlight(app.tree_mut(), id, 1));
        assert_eq!(
            highlighted_button_id(app.tree(), id),
            action_button_id(app.tree(), id)
        );

        assert!(move_highlight(app.tree_mut(), id, 1));
        assert_eq!(
            highlighted_button_id(app.tree(), id),
            cancel_button_id(app.tree(), id),
            "must wrap back to Cancel"
        );

        assert!(move_highlight(app.tree_mut(), id, -1));
        assert_eq!(
            highlighted_button_id(app.tree(), id),
            action_button_id(app.tree(), id),
            "must wrap backwards to Action"
        );
    }

    #[test]
    fn move_highlight_is_a_no_op_while_closed() {
        let mut app = Mikui::new().child(AlertDialog::new("Delete"));
        let id = trigger_id(&app);
        assert!(!move_highlight(app.tree_mut(), id, 1));
    }

    #[test]
    fn highlighted_button_id_is_none_while_closed() {
        let app = Mikui::new().child(AlertDialog::new("Delete"));
        let id = trigger_id(&app);
        assert_eq!(highlighted_button_id(app.tree(), id), None);
    }

    #[test]
    fn opening_resets_the_highlight_to_cancel() {
        let mut app = Mikui::new().child(AlertDialog::new("Delete"));
        let id = trigger_id(&app);
        open_alert_dialog(app.tree_mut(), id);
        move_highlight(app.tree_mut(), id, 1);
        close_alert_dialog(app.tree_mut(), id);
        open_alert_dialog(app.tree_mut(), id);
        assert_eq!(
            highlighted_button_id(app.tree(), id),
            cancel_button_id(app.tree(), id)
        );
    }

    #[test]
    fn cancel_and_action_button_ids_resolve_to_the_fixed_content_positions() {
        let app = Mikui::new().child(AlertDialog::new("Delete"));
        let id = trigger_id(&app);
        let content = content_id_of(app.tree(), id).unwrap();
        let children = &app.tree().get(content).unwrap().children;
        assert_eq!(cancel_button_id(app.tree(), id), Some(children[2]));
        assert_eq!(action_button_id(app.tree(), id), Some(children[3]));
    }

    #[test]
    fn trigger_for_resolves_from_either_button_the_content_view_or_the_trigger_itself() {
        let app = Mikui::new().child(AlertDialog::new("Delete"));
        let id = trigger_id(&app);
        let content = content_id_of(app.tree(), id).unwrap();
        let cancel = cancel_button_id(app.tree(), id).unwrap();
        let action = action_button_id(app.tree(), id).unwrap();
        assert_eq!(trigger_for(app.tree(), id), Some(id));
        assert_eq!(trigger_for(app.tree(), content), Some(id));
        assert_eq!(trigger_for(app.tree(), cancel), Some(id));
        assert_eq!(trigger_for(app.tree(), action), Some(id));
    }

    #[test]
    fn trigger_for_on_an_unrelated_node_returns_none() {
        let app = Mikui::new()
            .child(AlertDialog::new("Delete"))
            .child(crate::components::Text::new("unrelated"));
        let unrelated = app.tree().get(app.tree().root()).unwrap().children[1];
        assert_eq!(trigger_for(app.tree(), unrelated), None);
    }

    #[test]
    fn open_trigger_ids_finds_only_the_open_one() {
        let mut app = Mikui::new().child(AlertDialog::new("Delete"));
        let id = trigger_id(&app);
        assert_eq!(open_trigger_ids(app.tree()), Vec::new());
        open_alert_dialog(app.tree_mut(), id);
        assert_eq!(open_trigger_ids(app.tree()), vec![id]);
        close_alert_dialog(app.tree_mut(), id);
        assert_eq!(open_trigger_ids(app.tree()), Vec::new());
    }

    #[test]
    fn cancel_always_fires_its_own_press_even_with_no_caller_supplied_handler() {
        let app = Mikui::new().child(AlertDialog::new("Delete"));
        let id = trigger_id(&app);
        let cancel = cancel_button_id(app.tree(), id).unwrap();
        let NodeKind::Button(b) = &app.tree().get(cancel).unwrap().kind else {
            panic!("expected a Button")
        };
        // Doesn't panic, and resolves to a real action — see this
        // module's own doc on why Cancel is always actionable.
        let action = b.on_press.expect("Cancel must always carry an on_press");
        app.tree().actions().fire(action);
    }

    #[test]
    fn action_fires_the_callers_on_action_handler() {
        use std::cell::RefCell;

        let fired = Rc::new(RefCell::new(false));
        let fired_in = Rc::clone(&fired);
        let app = Mikui::new().child(AlertDialog::new("Delete").on_action(move || {
            *fired_in.borrow_mut() = true;
        }));
        let id = trigger_id(&app);
        let action_button = action_button_id(app.tree(), id).unwrap();
        let NodeKind::Button(b) = &app.tree().get(action_button).unwrap().kind else {
            panic!("expected a Button")
        };
        app.tree().actions().fire(b.on_press.unwrap());
        assert!(*fired.borrow());
    }

    #[test]
    fn cancel_fires_the_callers_on_cancel_handler() {
        use std::cell::RefCell;

        let fired = Rc::new(RefCell::new(false));
        let fired_in = Rc::clone(&fired);
        let app = Mikui::new().child(AlertDialog::new("Delete").on_cancel(move || {
            *fired_in.borrow_mut() = true;
        }));
        let id = trigger_id(&app);
        let cancel_button = cancel_button_id(app.tree(), id).unwrap();
        let NodeKind::Button(b) = &app.tree().get(cancel_button).unwrap().kind else {
            panic!("expected a Button")
        };
        app.tree().actions().fire(b.on_press.unwrap());
        assert!(*fired.borrow());
    }

    #[test]
    fn the_panel_sets_balanced_text_and_the_media_icon_size() {
        use super::super::{Icon, IconLabel};
        let icon = |size: Option<u32>| {
            let icon = Icon::from_document(
                super::super::icon::fixture::check_document(),
                IconLabel::Decorative,
            );
            match size {
                Some(size) => icon.size(size),
                None => icon,
            }
        };
        for (given, expected) in [(None, 24), (Some(20), 20), (Some(16), 16)] {
            let (tree, _) = Mikui::new()
                .child(AlertDialog::new("Delete").media(icon(given)))
                .into_parts();
            let sizes: Vec<_> = tree
                .nodes()
                .filter_map(|node| match &node.kind {
                    NodeKind::Icon(props) => Some(props.size),
                    _ => None,
                })
                .collect();
            assert_eq!(sizes, [expected]);
            let balanced: Vec<_> = tree
                .nodes()
                .filter_map(|node| {
                    tree.presentation::<mikui_style::element::BalancedText>(node.id)
                        .map(|balanced| (node.class.raw().to_owned(), *balanced))
                })
                .collect();
            assert_eq!(balanced.len(), 1);
            assert!(balanced[0].0.contains("alert-dialog-description"));
            assert_eq!(balanced[0].1, mikui_style::element::BalancedText::BELOW_MD);
        }
    }
}
