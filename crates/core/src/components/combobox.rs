use std::rc::Rc;

use mikui_runtime::{ActionId, AppTree, ClassParseError, NodeId, NodeKind, StyleClass};
use serde_json::{json, Value};

use super::{Component, LowerToTree, LoweringRegistry};
use crate::headless::Combobox as HeadlessCombobox;

pub const TYPE_NAME: &str = "combobox";

/// A searchable, single-select Combobox for DOM, native WGPU and Console.
/// The AppTree stores the state and owns each enabled option's selection action.
pub struct Combobox {
    props: Props,
    class: String,
    retired: mikui_runtime::tree::Retired,
    on_select: Option<Rc<dyn Fn(usize)>>,
}

#[derive(Default)]
struct Props {
    label: String,
    placeholder: String,
    empty_message: String,
    options: Vec<OptionProps>,
    disabled: bool,
    value: Option<usize>,
    open: bool,
    query: String,
    highlighted: Option<usize>,
}

struct OptionProps {
    label: String,
    disabled: bool,
    action: Option<ActionId>,
}

impl Combobox {
    /// Creates a combobox with an accessible label.
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            props: Props {
                label: label.into(),
                placeholder: "Search options…".into(),
                empty_message: "No results found.".into(),
                ..Props::default()
            },
            class: String::new(),
            retired: Default::default(),
            on_select: None,
        }
    }

    pub fn item(mut self, label: impl Into<String>) -> Self {
        self.props.options.push(OptionProps {
            label: label.into(),
            disabled: false,
            action: None,
        });
        self
    }

    pub fn item_disabled(mut self, label: impl Into<String>) -> Self {
        self.props.options.push(OptionProps {
            label: label.into(),
            disabled: true,
            action: None,
        });
        self
    }

    /// Sets the initial value to an enabled item's original index.
    pub fn value(mut self, index: usize) -> Self {
        self.props.value = Some(index);
        self
    }

    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.props.placeholder = placeholder.into();
        self
    }

    pub fn empty_message(mut self, message: impl Into<String>) -> Self {
        self.props.empty_message = message.into();
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.props.disabled = disabled;
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Fires once per confirmed option with its original, unfiltered index.
    pub fn on_select(mut self, handler: impl Fn(usize) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

impl Component for Combobox {}

impl LowerToTree for Combobox {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let tree = &mut *self.retired.scope(tree);
        StyleClass::from_str(&self.class).parse()?;
        let mut props = std::mem::take(&mut self.props);
        if let Some(handler) = super::take_handler(tree, &mut self.on_select) {
            for (index, option) in props.options.iter_mut().enumerate() {
                if !option.disabled {
                    let handler = Rc::clone(&handler);
                    option.action = Some(tree.actions_mut().register_local(move |ctx| {
                        handler(index);
                        ctx.mark_dirty();
                    }));
                }
            }
        }
        let model = props.model();
        props.value = model.value();
        props.highlighted = model.selected_index();
        let actions = props.options.iter().filter_map(|option| option.action);
        let options: Vec<_> = props
            .options
            .iter()
            .map(|option| json!({"label": option.label, "disabled": option.disabled, "action": option.action}))
            .collect();
        let config = json!({
            "options": options,
            "label": props.label,
            "placeholder": props.placeholder,
            "empty_message": props.empty_message,
            "disabled": props.disabled,
            "value": props.value,
            "open": props.open,
            "query": props.query,
            "highlighted": props.highlighted,
        });
        let id = tree.push_custom(parent, TYPE_NAME, config, std::mem::take(&mut self.class))?;
        tree.own_actions(id, actions);
        Ok(id)
    }
}

impl Props {
    fn read(props: &Value) -> Option<Self> {
        let options = props["options"]
            .as_array()?
            .iter()
            .map(|option| {
                Some(OptionProps {
                    label: option["label"].as_str()?.to_owned(),
                    disabled: option["disabled"].as_bool()?,
                    action: serde_json::from_value(option["action"].clone()).ok()?,
                })
            })
            .collect::<Option<_>>()?;
        Some(Self {
            options,
            label: props["label"].as_str()?.to_owned(),
            placeholder: props["placeholder"].as_str()?.to_owned(),
            empty_message: props["empty_message"].as_str()?.to_owned(),
            disabled: props["disabled"].as_bool()?,
            value: props["value"]
                .as_u64()
                .and_then(|i| usize::try_from(i).ok()),
            open: props["open"].as_bool()?,
            query: props["query"].as_str()?.to_owned(),
            highlighted: props["highlighted"]
                .as_u64()
                .and_then(|i| usize::try_from(i).ok()),
        })
    }

    fn model(&self) -> HeadlessCombobox {
        let mut builder = HeadlessCombobox::builder();
        for option in &self.options {
            builder = if option.disabled {
                builder.item_disabled(&option.label)
            } else {
                builder.item(&option.label)
            };
        }
        if let Some(value) = self.value {
            builder = builder.value(value);
        }
        let mut model = builder.build();
        model.set_query(&self.query);
        if self.open {
            model.open();
        }
        if let Some(index) = self.highlighted {
            model.highlight(index);
        }
        model
    }

    fn snapshot(self, model: HeadlessCombobox) -> Snapshot {
        Snapshot {
            model,
            label: self.label,
            placeholder: self.placeholder,
            empty_message: self.empty_message,
            disabled: self.disabled,
        }
    }
}

/// Current Combobox state and presentation strings for a renderer.
pub struct Snapshot {
    pub model: HeadlessCombobox,
    pub label: String,
    pub placeholder: String,
    pub empty_message: String,
    pub disabled: bool,
}

impl Snapshot {
    pub fn from_props(props: &Value) -> Option<Self> {
        let props = Props::read(props)?;
        let model = props.model();
        Some(props.snapshot(model))
    }
}

/// Interactions that a renderer can apply to a Combobox node.
pub enum Interaction<'a> {
    Open,
    Dismiss,
    Filter(&'a str),
    Previous,
    Next,
    Confirm,
    Choose(usize),
}

/// Updates the live node and returns its projection and any action to dispatch.
/// Dispatch the action after releasing the tree borrow.
pub fn interact(
    tree: &mut AppTree,
    id: NodeId,
    interaction: Interaction<'_>,
) -> Option<(Snapshot, Option<ActionId>)> {
    let NodeKind::Custom { type_name, props } = &tree.get(id)?.kind else {
        return None;
    };
    if type_name != TYPE_NAME {
        return None;
    }
    let config = Props::read(props)?;
    if config.disabled {
        return None;
    }

    let mut model = config.model();
    let was_open = model.is_open();
    match interaction {
        Interaction::Open if !was_open => model.open(),
        Interaction::Dismiss => model.close(),
        Interaction::Filter(query) => {
            if !was_open {
                model.open();
            }
            if model.query() != query {
                model.set_query(query);
            }
        }
        Interaction::Previous if was_open => model.move_up(),
        Interaction::Next if was_open => model.move_down(),
        Interaction::Previous | Interaction::Next => model.open(),
        Interaction::Confirm if was_open => model.confirm(),
        Interaction::Choose(index) if was_open && model.highlight(index) => model.confirm(),
        _ => {}
    }
    let action = if was_open && !model.is_open() && !matches!(interaction, Interaction::Dismiss) {
        model.value().and_then(|index| config.options[index].action)
    } else {
        None
    };

    let mut updated = props.clone();
    updated["value"] = json!(model.value());
    updated["open"] = json!(model.is_open());
    updated["query"] = json!(model.query());
    updated["highlighted"] = json!(model.selected_index());
    tree.set_custom_props(id, &updated);
    Some((config.snapshot(model), action))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    use std::cell::RefCell;

    fn mount(component: Combobox) -> (AppTree, NodeId) {
        let (tree, _) = Mikui::new().child(component).into_parts();
        let id = tree.get(tree.root()).unwrap().children[0];
        (tree, id)
    }

    fn component() -> Combobox {
        Combobox::new("Fruit")
            .item("Apple")
            .item_disabled("Apricot")
            .item("Avocado")
            .item("Banana")
    }

    fn state(tree: &AppTree, id: NodeId) -> Snapshot {
        let node = tree.get(id).unwrap();
        let NodeKind::Custom { type_name, props } = &node.kind else {
            panic!("expected Combobox");
        };
        assert_eq!(type_name, TYPE_NAME);
        Snapshot::from_props(props).unwrap()
    }

    #[test]
    fn lowering_registers_configuration_and_validates_initial_value() {
        let (tree, id) = mount(
            component()
                .class("w-full")
                .placeholder("Find fruit")
                .empty_message("No fruit")
                .value(2),
        );
        let snapshot = state(&tree, id);
        assert_eq!(tree.get(id).unwrap().class.raw(), "w-full");
        assert_eq!(snapshot.label, "Fruit");
        assert_eq!(snapshot.placeholder, "Find fruit");
        assert_eq!(snapshot.empty_message, "No fruit");
        assert!(!snapshot.model.is_open());
        assert_eq!(snapshot.model.value(), Some(2));
        for invalid in [1, 4] {
            let (tree, id) = mount(component().value(invalid));
            assert_eq!(state(&tree, id).model.value(), None);
        }
    }

    #[test]
    fn removing_empty_releases_only_its_own_combobox_registrations() {
        use crate::components::Empty;
        use mikui_runtime::tree::Retired;

        let hits = Rc::new(RefCell::new(Vec::new()));
        let calls = Rc::clone(&hits);
        let combo = Combobox::new("Filter")
            .item_disabled("Unavailable")
            .item("Available")
            .on_select(move |i| calls.borrow_mut().push(i));
        let (mut tree, _) = Mikui::new()
            .child(Empty::new("Empty").content(combo))
            .child(component().on_select(|_| {}))
            .into_parts();
        let [empty, sibling] = tree.get(tree.root()).unwrap().children[..] else {
            unreachable!()
        };
        let combo = tree.nodes().find(|node| matches!(&node.kind,
            NodeKind::Custom { type_name, props } if type_name == TYPE_NAME && props["label"] == "Filter"
        )).unwrap().id;
        let choose = |tree: &mut AppTree, id, index| {
            interact(tree, id, Interaction::Open).unwrap();
            interact(tree, id, Interaction::Choose(index))
                .unwrap()
                .1
                .unwrap()
        };
        let stale = choose(&mut tree, combo, 1);
        let live = choose(&mut tree, sibling, 2);
        assert!(tree.fire_action(stale).is_dirty());
        let external = tree.actions_mut().register_remote();
        tree.push_custom(
            empty,
            TYPE_NAME,
            json!({"options":[{"action":external},{"action":live}]}),
            "",
        )
        .unwrap();

        let mut retired = Retired::default();
        retired.scope(&mut tree).remove_node(empty).unwrap();
        assert_eq!(Rc::strong_count(&hits), 2);
        drop(retired);
        assert_eq!(Rc::strong_count(&hits), 1);
        let reused = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
        assert_eq!(reused.index(), stale.index());
        assert!(!tree.fire_action(stale).is_dirty());
        assert_eq!(*hits.borrow(), [1]);
        assert!(tree.fire_action(live).is_dirty());
        assert!(tree.fire_action(reused).is_dirty());
        assert!(tree.actions().contains(external));
    }

    #[test]
    fn filtered_navigation_persists_and_only_confirm_dispatches_an_action() {
        let hits = Rc::new(RefCell::new(Vec::new()));
        let selections = Rc::clone(&hits);
        let (mut tree, id) = mount(component().value(3).on_select(move |i| {
            selections.borrow_mut().push(i);
        }));
        let (snapshot, action) = interact(&mut tree, id, Interaction::Next).unwrap();
        assert_eq!(snapshot.model.selected_index(), Some(3));
        assert!(action.is_none());
        for (interaction, active) in [
            (Interaction::Filter("A"), 0),
            (Interaction::Next, 2),
            (Interaction::Next, 3),
            (Interaction::Next, 0),
            (Interaction::Previous, 3),
            (Interaction::Previous, 2),
        ] {
            let (snapshot, action) = interact(&mut tree, id, interaction).unwrap();
            assert!(action.is_none());
            assert_eq!(snapshot.model.value(), Some(3));
            assert_eq!(snapshot.model.selected_index(), Some(active));
        }
        let (snapshot, action) = interact(&mut tree, id, Interaction::Confirm).unwrap();
        assert_eq!(snapshot.model.value(), Some(2));
        assert!(!snapshot.model.is_open());
        tree.fire_action(action.unwrap());
        assert_eq!(*hits.borrow(), [2]);
        assert!(interact(&mut tree, id, Interaction::Confirm)
            .unwrap()
            .1
            .is_none());
    }

    #[test]
    fn dismissal_keeps_filter_and_value_and_invalid_rows_cannot_commit() {
        let (mut tree, id) = mount(
            component()
                .value(0)
                .on_select(|_| panic!("unexpected action")),
        );
        for interaction in [
            Interaction::Filter("aN"),
            Interaction::Choose(0),
            Interaction::Dismiss,
            Interaction::Open,
        ] {
            assert!(interact(&mut tree, id, interaction).unwrap().1.is_none());
        }
        let snapshot = state(&tree, id);
        assert_eq!(snapshot.model.query(), "aN");
        assert_eq!(snapshot.model.value(), Some(0));
        assert_eq!(snapshot.model.selected_index(), Some(3));
        for interaction in [
            Interaction::Filter("Apr"),
            Interaction::Choose(1),
            Interaction::Confirm,
            Interaction::Filter("missing"),
            Interaction::Confirm,
        ] {
            let (snapshot, action) = interact(&mut tree, id, interaction).unwrap();
            assert!(action.is_none());
            assert!(snapshot.model.is_open());
            assert_eq!(snapshot.model.value(), Some(0));
        }
    }

    #[test]
    fn only_enabled_options_own_actions_and_removing_the_combo_releases_them() {
        let captured = Rc::new(());
        let keep = Rc::clone(&captured);
        let (mut tree, id) = mount(component().on_select(move |_| {
            let _ = &keep;
        }));
        assert_eq!(tree.actions().len(), 3);
        let unrelated = tree.actions_mut().register_local(|_| {});
        interact(&mut tree, id, Interaction::Open).unwrap();
        let (_, action) = interact(&mut tree, id, Interaction::Choose(2)).unwrap();
        let action = action.unwrap();
        assert!(tree.actions().contains(action));
        tree.remove_node(id);
        assert!(!tree.actions().contains(action));
        assert!(tree.actions().contains(unrelated));
        assert_eq!(Rc::strong_count(&captured), 1);
    }

    #[test]
    fn disabled_and_empty_combos_cannot_commit() {
        let (mut tree, id) = mount(component().disabled(true));
        assert!(interact(&mut tree, id, Interaction::Filter("a")).is_none());
        assert!(!state(&tree, id).model.is_open());
        let (mut tree, id) = mount(Combobox::new("Empty"));
        let (snapshot, _) = interact(&mut tree, id, Interaction::Open).unwrap();
        assert!(snapshot.model.is_open());
        let (snapshot, action) = interact(&mut tree, id, Interaction::Confirm).unwrap();
        assert!(snapshot.model.is_open());
        assert!(snapshot.model.value().is_none());
        assert!(action.is_none());
    }
}
