use std::rc::Rc;

use mikui_runtime::reconcile::Facts;
use mikui_runtime::{ActionId, AppTree, ClassParseError, NodeId, NodeKind};
use serde_json::json;

use super::{Component, LowerToTree, LoweringRegistry};

/// The two sizes of a [`Switch`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SwitchSize {
    #[default]
    Default,
    Sm,
}

/// Cross-platform `Switch` component.
///
/// Use it for a setting that is on or off. For a button that stays pressed,
/// such as Bold, use [`super::Toggle::pressed`]. [`super::Toggle`] without it
/// is this switch in the default size, so new code has no reason to reach for
/// that. To put help or a validation message with a switch, or to make a choice
/// card of it, give it to a [`super::Field`], which puts the text before it.
/// For text after it, place a [`super::Label::for_id`] beside it and set
/// [`Self::aria_label`] too: Graphics takes no name from a sibling label.
///
/// Lowers to the `"toggle"` [`NodeKind::Custom`] node, which a
/// [`super::Toggle`] without [`super::Toggle::pressed`] lowers to as well, so
/// every backend drives both through [`super::toggle::activate`].
///
/// ```
/// use mikui_core::components::{Mikui, Switch, SwitchSize};
/// let app = Mikui::new()
///     .child(Switch::new().label("Notifications").checked(true))
///     .child(Switch::new().aria_label("Wi-Fi").size(SwitchSize::Sm));
/// ```
pub struct Switch {
    size: SwitchSize,
    checked: bool,
    disabled: bool,
    invalid: bool,
    pub(super) label: String,
    aria_label: String,
    class: String,
    html_id: Option<String>,
    on_change: Option<Rc<dyn Fn(bool)>>,
    origin: crate::origin::Origin,
}

impl Switch {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            size: SwitchSize::Default,
            checked: false,
            disabled: false,
            invalid: false,
            label: String::new(),
            aria_label: String::new(),
            class: String::new(),
            html_id: None,
            on_change: None,
        }
    }

    pub fn size(mut self, size: SwitchSize) -> Self {
        self.size = size;
        self
    }

    /// Whether it starts on. The component owns the value afterwards.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    /// Text after the switch. A press on it toggles the switch.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// The accessible name, in place of the label text.
    pub fn aria_label(mut self, name: impl Into<String>) -> Self {
        self.aria_label = name.into();
        self
    }

    /// The DOM `id` of the control, which a [`super::Label::for_id`] names.
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.html_id = Some(id.into());
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Fires with the new value every time [`super::toggle::activate`] flips
    /// the switch, never on a disabled one.
    pub fn on_change<F>(mut self, handler: F) -> Self
    where
        F: Fn(bool) + 'static,
    {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl Default for Switch {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self::new()
    }
}

impl Component for Switch {
    fn id(&self) -> Option<&str> {
        self.html_id.as_deref()
    }
}

impl LowerToTree for Switch {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        SwitchNode {
            size: self.size,
            checked: self.checked,
            disabled: self.disabled,
            invalid: self.invalid,
            label: std::mem::take(&mut self.label),
            aria_label: std::mem::take(&mut self.aria_label),
            class: std::mem::take(&mut self.class),
            html_id: self.html_id.take(),
            on_change: self.on_change.take(),
        }
        .lower(tree, parent)
    }
}

/// What [`Switch`] and [`super::Toggle`] put in the tree.
pub(super) struct SwitchNode {
    pub size: SwitchSize,
    pub checked: bool,
    pub disabled: bool,
    pub invalid: bool,
    pub label: String,
    pub aria_label: String,
    pub class: String,
    pub html_id: Option<String>,
    pub on_change: Option<Rc<dyn Fn(bool)>>,
}

/// `checked` is a start value, which the component then owns.
const FACTS: Facts = Facts {
    own_props: &["checked"],
    action_props: &["on_check_action", "on_uncheck_action"],
    ..Facts::NONE
};

impl SwitchNode {
    pub(super) fn lower(
        self,
        tree: &mut AppTree,
        parent: NodeId,
    ) -> Result<NodeId, ClassParseError> {
        // Two fixed-value actions, one for each new value: activation returns
        // an action id with no value for a single action to receive.
        let on_check_action: Option<ActionId> = self.on_change.as_ref().map(|handler| {
            let handler = Rc::clone(handler);
            tree.actions_mut().register_local(move |ctx| {
                handler(true);
                ctx.mark_dirty();
            })
        });
        let on_uncheck_action: Option<ActionId> = self.on_change.map(|handler| {
            tree.actions_mut().register_local(move |ctx| {
                handler(false);
                ctx.mark_dirty();
            })
        });

        let mut props = json!({
            "label": self.label,
            "checked": self.checked,
            "disabled": self.disabled,
            "on_check_action": on_check_action,
            "on_uncheck_action": on_uncheck_action,
        });
        if self.size == SwitchSize::Sm {
            props["size"] = json!("sm");
        }
        if self.invalid {
            props["invalid"] = json!(true);
        }
        if !self.aria_label.is_empty() {
            props["aria_label"] = json!(self.aria_label);
        }
        if let Some(id) = self.html_id {
            props["id"] = json!(id);
        }
        let id = tree.push_custom(parent, "toggle", props, self.class)?;
        describe(tree, id);
        tree.own_actions(id, on_check_action.into_iter().chain(on_uncheck_action));
        tree.set_facts(id, &FACTS);
        tree.declare_own::<mikui_runtime::AccessSemantics>(id);
        tree.set_after_run(id, |tree, id, _| describe(tree, id));
        Ok(id)
    }
}

/// What the switch is called and whether it is on, from its properties.
/// [`mikui_runtime::tree_access_semantics`] adds the disabled state from the
/// live properties; semantics cannot say invalid.
/// A Field writes `name`, its own label, which comes first.
pub(super) fn describe(tree: &mut AppTree, id: NodeId) {
    let Some(NodeKind::Custom { type_name, props }) = tree.get(id).map(|node| &node.kind) else {
        return;
    };
    if type_name != "toggle" {
        return;
    }
    let name = ["name", "aria_label", "label"]
        .iter()
        .find_map(|key| props[*key].as_str().filter(|name| !name.is_empty()));
    let semantics = mikui_runtime::AccessSemantics {
        role: mikui_runtime::AccessRole::ToggleButton(props["checked"] == true),
        name: name.map(str::to_owned),
        focusable: true,
        actions: vec![mikui_runtime::AccessAction::Press],
        ..Default::default()
    };
    tree.set_presentation(id, semantics);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{toggle, Mikui, Toggle};
    use std::cell::RefCell;

    fn only(app: &Mikui) -> NodeId {
        app.tree().get(app.tree().root()).unwrap().children[0]
    }

    fn props_of(tree: &AppTree, id: NodeId) -> serde_json::Value {
        let NodeKind::Custom { type_name, props } = &tree.get(id).unwrap().kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(type_name, "toggle");
        props.clone()
    }

    fn semantics(tree: &AppTree, id: NodeId) -> mikui_runtime::AccessSemantics {
        mikui_runtime::tree_access_semantics(tree, tree.get(id).unwrap())
    }

    #[test]
    fn lowers_to_a_toggle_node_with_every_property() {
        let app = Mikui::new().child(
            Switch::new()
                .size(SwitchSize::Sm)
                .checked(true)
                .disabled(true)
                .invalid(true)
                .label("Text")
                .aria_label("Name")
                .id("wifi")
                .class("w-12"),
        );
        let id = only(&app);
        let props = props_of(app.tree(), id);
        assert_eq!(props["size"], "sm");
        assert_eq!(props["checked"], true);
        assert_eq!(props["disabled"], true);
        assert_eq!(props["invalid"], true);
        assert_eq!(props["label"], "Text");
        assert_eq!(props["aria_label"], "Name");
        assert_eq!(props["id"], "wifi");
        assert_eq!(app.tree().get(id).unwrap().class.raw(), "w-12");
    }

    #[test]
    fn a_toggle_without_pressed_lowers_as_a_switch_does() {
        let switch = Mikui::new().child(Switch::new().label("a").checked(true));
        let toggle = Mikui::new().child(
            Toggle::new()
                .label("a")
                .aria_label("only a pressed button has this name")
                .checked(true),
        );
        assert_eq!(
            props_of(switch.tree(), only(&switch)),
            props_of(toggle.tree(), only(&toggle))
        );
        assert_eq!(
            semantics(switch.tree(), only(&switch)),
            semantics(toggle.tree(), only(&toggle))
        );
    }

    #[test]
    fn the_name_is_the_aria_label_then_the_label() {
        for (switch, name) in [
            (Switch::new(), None),
            (Switch::new().label("Text"), Some("Text")),
            (Switch::new().label("Text").aria_label("Name"), Some("Name")),
            (Switch::new().aria_label("Name"), Some("Name")),
        ] {
            let app = Mikui::new().child(switch);
            assert_eq!(semantics(app.tree(), only(&app)).name.as_deref(), name);
        }
    }

    #[test]
    fn disabled_follows_the_live_property() {
        let mut app = Mikui::new().child(Switch::new().disabled(true));
        let id = only(&app);
        let found = semantics(app.tree(), id);
        assert!(found.disabled && !found.focusable && found.actions.is_empty());
        assert!(toggle::activate(app.tree_mut(), id).is_none());
        assert_eq!(props_of(app.tree(), id)["checked"], false);

        let mut props = props_of(app.tree(), id);
        props["disabled"] = json!(false);
        app.tree_mut().set_custom_props(id, &props);
        let found = semantics(app.tree(), id);
        assert!(!found.disabled && found.focusable && !found.actions.is_empty());
    }

    #[test]
    fn activation_keeps_the_new_properties_and_reports_each_value() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let seen_in = Rc::clone(&seen);
        let mut app = Mikui::new().child(
            Switch::new()
                .size(SwitchSize::Sm)
                .invalid(true)
                .aria_label("Name")
                .on_change(move |value| seen_in.borrow_mut().push(value)),
        );
        let id = only(&app);
        for _ in 0..2 {
            let action = toggle::activate(app.tree_mut(), id).unwrap();
            app.tree().actions().fire(action);
        }
        assert_eq!(*seen.borrow(), [true, false]);
        let props = props_of(app.tree(), id);
        assert_eq!(props["size"], "sm");
        assert_eq!(props["invalid"], true);
        assert_eq!(semantics(app.tree(), id).name.as_deref(), Some("Name"));
    }
}
