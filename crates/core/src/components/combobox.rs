use mikui_runtime::reconcile::Facts;
use mikui_style::element::{ActionHover, Paint, GHOST_HOVER_FILL};
use std::rc::Rc;

use mikui_runtime::{ActionId, AppTree, ClassParseError, NodeId, NodeKind, StyleClass};
use serde_json::{json, Value};

use super::overlay::{AnchorAlign, PanelPosition};
use super::{Component, LowerToTree, LoweringRegistry};
use crate::geometry::{Point, Rect, Size};
use crate::headless::Combobox as HeadlessCombobox;
use crate::overlay::Side;

pub const TYPE_NAME: &str = "combobox";

/// The chosen and typed values are start values, which the component then owns.
const FACTS: Facts = Facts {
    own_props: &["value", "values", "open", "query", "highlighted"],
    action_props: &["options.*.action"],
    ..Facts::NONE
};

/// The properties that point into the options.
const CHOICES: [&str; 3] = ["value", "values", "highlighted"];

/// Where the reference puts the panel: `gap` below `anchor`, or above it, and
/// as high as the room there. Only the list gives way, down to `reserve` less
/// than the room; `fixed` is the rest of the panel.
pub struct Panel {
    pub anchor: Rect,
    pub gap: f32,
    pub width: f32,
    pub fixed: f32,
    pub list: f32,
    pub reserve: f32,
    pub rtl: bool,
}

impl Panel {
    pub fn place(&self, frame: Rect) -> Rect {
        let mut position = PanelPosition::new(Side::Bottom, AnchorAlign::Start, self.gap);
        position.rtl = self.rtl;
        let natural = Size::new(self.width, self.fixed + self.list);
        let placed = position.place(self.anchor, natural, frame);
        let room = (placed.available_height - self.reserve).max(0.);
        let height = self.fixed + self.list.min(room);
        let top = if placed.side == Side::Top {
            self.anchor.origin.y - self.gap - height
        } else {
            self.anchor.bottom() + self.gap
        };
        Rect::new(
            Point::new(placed.rect.origin.x, top),
            Size::new(self.width, height),
        )
    }
}

/// What tells an option apart across runs of a view. Two groups can each have
/// an option of one label, and two options of a group can differ only in their
/// description.
#[derive(Clone, PartialEq)]
struct Identity {
    group: Option<String>,
    label: String,
    description: Option<String>,
}

impl Identity {
    fn same_name(&self, other: &Self) -> bool {
        self.group == other.group && self.label == other.label
    }
}

/// The options, kept on the node for the next comparison.
#[derive(Clone, PartialEq)]
struct Identities(Vec<Identity>);

/// Where the option at `at` of `old` is in `new`. Equal twins go by their
/// order while their count stays. An option whose description changed is still
/// found by its label when no other has it. `None` rather than another one.
fn find_option(old: &Identities, at: usize, new: &Identities) -> Option<usize> {
    let item = old.0.get(at)?;
    let matching = |list: &Identities, same: &dyn Fn(&Identity) -> bool| -> Vec<usize> {
        let found = list.0.iter().enumerate().filter(|(_, other)| same(other));
        found.map(|(at, _)| at).collect()
    };
    let equals = matching(old, &|other| other == item);
    let found = matching(new, &|other| other == item);
    if !found.is_empty() {
        let nth = equals.iter().position(|&equal| equal == at)?;
        return (found.len() == equals.len()).then(|| found[nth]);
    }
    let named = matching(new, &|other| other.same_name(item));
    let alone = matching(old, &|other| other.same_name(item)).len() == 1;
    (alone && named.len() == 1).then(|| named[0])
}

/// Move each choice to where its option is now, and forget one whose option is
/// gone. A position would name another option. An option that only got another
/// name in its place, as when the language changes, stays chosen, but not
/// highlighted: Enter chooses nothing that was not seen.
fn follow_choices(props: &mut Value, old: &Identities, new: &Identities) {
    let index = |at: &Value| usize::try_from(at.as_u64()?).ok();
    // Every other option is where it was, so a new one is an old one renamed.
    // By name: a new description does not make a moved option a new one.
    let in_place = old.0.len() == new.0.len()
        && (old.0.iter().zip(&new.0)).all(|(old_one, new_one)| {
            old_one.same_name(new_one) || !old.0.iter().any(|other| other.same_name(new_one))
        });
    // A label that is still there names an option that cannot be told apart.
    let renamed = |at: usize| {
        in_place
            && (old.0.get(at)).is_some_and(|item| !new.0.iter().any(|other| other.same_name(item)))
    };
    let find = |at: &Value| {
        let at = index(at)?;
        find_option(old, at, new).or_else(|| renamed(at).then_some(at))
    };
    if !props["value"].is_null() {
        props["value"] = json!(find(&props["value"]));
    }
    if !props["highlighted"].is_null() {
        let at = index(&props["highlighted"]);
        props["highlighted"] = json!(at.and_then(|at| find_option(old, at, new)));
    }
    let mut values = Vec::new();
    for at in props["values"].as_array().into_iter().flatten() {
        if let Some(found) = find(at).filter(|found| !values.contains(found)) {
            values.push(found);
        }
    }
    props["values"] = json!(values);
}

/// The options of a lowered Combobox, to follow choices saved from it over a
/// run of its view.
pub struct Options(Identities);

/// `None` when `id` is no lowered Combobox.
pub fn options(tree: &AppTree, id: NodeId) -> Option<Options> {
    tree.binding::<Identities>(id).cloned().map(Options)
}

/// Move the `value`, `values` and `highlighted` of `saved` from the `old`
/// options to the `new` ones, as a run moves those of the Combobox itself.
pub fn follow_saved_choices(saved: &mut Value, old: &Options, new: &Options) {
    follow_choices(saved, &old.0, &new.0);
}

/// The view's highlight knows nothing of what was typed since. In a list that
/// is filtered by it, highlight as that filter does.
fn highlight_under_query(props: &mut Value) {
    let Some(mut read) = Props::read(props) else {
        return;
    };
    if read.open && read.highlighted.is_some() {
        read.open = false;
        props["highlighted"] = json!(read.model().selected_index());
    }
}

/// Forget the options that a shorter list no longer has.
fn drop_gone_choices(props: &mut Value) {
    let Some(mut read) = Props::read(props) else {
        return;
    };
    let count = read.options.len();
    if read.value.is_some_and(|at| at >= count) {
        read.value = None;
        props["value"] = Value::Null;
    }
    if read.values.iter().any(|&at| at >= count) {
        read.values.retain(|&at| at < count);
        props["values"] = json!(read.values);
    }
    if read.highlighted.is_some_and(|at| at >= count) {
        read.highlighted = None;
        props["highlighted"] = json!(read.model().selected_index());
    }
}

/// Presentation options shared by the DOM and Canvas projections.
#[derive(Clone, Debug, Default)]
pub struct ComboboxAppearance {
    pub nova: bool,
    pub clearable: bool,
    pub invalid: bool,
    pub auto_highlight: bool,
    pub multiple: bool,
    pub popup: bool,
    pub leading_icon: Option<mikui_runtime::IconDocument>,
}

/// A searchable, single-select Combobox for DOM, native WGPU and Console.
/// The AppTree stores the state and owns each enabled option's selection action.
pub struct Combobox {
    props: Props,
    class: String,
    retired: mikui_runtime::tree::Retired,
    on_select: Option<Rc<dyn Fn(usize)>>,
    origin: crate::origin::Origin,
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
    values: Vec<usize>,
    appearance: ComboboxAppearance,
}

struct OptionProps {
    label: String,
    disabled: bool,
    action: Option<ActionId>,
    description: Option<String>,
    group: Option<String>,
}

impl Combobox {
    /// Creates a combobox with an accessible label.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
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
            description: None,
            group: None,
        });
        self
    }

    pub fn item_disabled(mut self, label: impl Into<String>) -> Self {
        self.props.options.push(OptionProps {
            label: label.into(),
            disabled: true,
            action: None,
            description: None,
            group: None,
        });
        self
    }

    pub fn appearance(mut self, appearance: ComboboxAppearance) -> Self {
        self.props.appearance = appearance;
        self
    }

    pub fn values(mut self, values: impl IntoIterator<Item = usize>) -> Self {
        self.props.values = values.into_iter().collect();
        self
    }

    pub fn grouped_item(mut self, group: impl Into<String>, label: impl Into<String>) -> Self {
        self.props.options.push(OptionProps {
            label: label.into(),
            disabled: false,
            action: None,
            description: None,
            group: Some(group.into()),
        });
        self
    }

    pub fn described_item(
        mut self,
        label: impl Into<String>,
        description: impl Into<String>,
    ) -> Self {
        self.props.options.push(OptionProps {
            label: label.into(),
            disabled: false,
            action: None,
            description: Some(description.into()),
            group: None,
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
        let _origin = self.origin.enter();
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
        let mut values = Vec::new();
        for index in props.values.drain(..) {
            if !values.contains(&index)
                && props.options.get(index).is_some_and(|item| !item.disabled)
            {
                values.push(index);
            }
        }
        props.values = values;
        let model = props.model();
        props.value = model.value();
        props.highlighted = model.selected_index();
        let actions = props.options.iter().filter_map(|option| option.action);
        let options: Vec<_> = props
            .options
            .iter()
            .map(|option| {
                json!({"label": option.label, "disabled": option.disabled, "action": option.action,
                "description": option.description, "group": option.group})
            })
            .collect();
        let (config_nova, config_multiple, config_popup) = (
            props.appearance.nova,
            props.appearance.multiple,
            props.appearance.popup,
        );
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
            "values": props.values,
            "nova": props.appearance.nova,
            "clearable": props.appearance.clearable,
            "invalid": props.appearance.invalid,
            "auto_highlight": props.appearance.auto_highlight,
            "multiple": props.appearance.multiple,
            "popup": props.appearance.popup,
            "leading_icon": props.appearance.leading_icon,
        });
        let given = CHOICES.map(|name| config[name].clone());
        let identities = Identities(
            (props.options.iter())
                .map(|option| Identity {
                    group: option.group.clone(),
                    label: option.label.clone(),
                    description: option.description.clone(),
                })
                .collect(),
        );
        let id = tree.push_custom(parent, TYPE_NAME, config, std::mem::take(&mut self.class))?;
        // Store the enabled capabilities. tree_access_semantics masks them
        // using the live disabled flag and any inherited disabled scope.
        tree.set_presentation(
            id,
            mikui_runtime::AccessSemantics {
                role: mikui_runtime::AccessRole::ComboBox,
                name: (!props.label.is_empty()).then_some(props.label),
                focusable: true,
                actions: vec![mikui_runtime::AccessAction::Press],
                ..Default::default()
            },
        );
        if config_nova {
            tree.set_presentation(id, action_hover(config_multiple, config_popup));
        }
        tree.own_actions(id, actions);
        tree.set_facts(id, &FACTS);
        tree.set_binding(id, identities.clone());
        tree.set_before_compare(id, move |live, id, kind| {
            let no_choice = super::had_no_choice(live, id, kind, "options");
            let NodeKind::Custom { props, .. } = kind else {
                return;
            };
            if no_choice {
                for (name, given) in CHOICES.iter().zip(&given) {
                    props[*name] = given.clone();
                }
                highlight_under_query(props);
            } else {
                if let Some(old) = live.binding::<Identities>(id) {
                    follow_choices(props, old, &identities);
                }
                drop_gone_choices(props);
            }
        });
        Ok(id)
    }
}

/// A chip's remove button, the popup's outline trigger, or the ghost
/// trigger and clear buttons of an input group.
fn action_hover(multiple: bool, popup: bool) -> ActionHover {
    use mikui_style::recipe::{Color, Token};
    let ghost = ActionHover {
        foreground: Paint::MutedForeground,
        hover_foreground: Paint::Foreground,
        hover_fill: GHOST_HOVER_FILL,
        rest_opacity: 1.,
    };
    if multiple {
        ActionHover {
            foreground: Paint::Foreground,
            rest_opacity: 0.5,
            ..ghost
        }
    } else if popup {
        ActionHover {
            foreground: Paint::Foreground,
            hover_fill: Paint::Themed {
                light: Color::Token(Token::Muted),
                dark: Color::Tint(Token::Input, 0.5),
            },
            ..ghost
        }
    } else {
        // The reference's chevron keeps its muted ink; only the fill shows.
        ActionHover {
            hover_foreground: Paint::MutedForeground,
            ..ghost
        }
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
                    description: option["description"].as_str().map(str::to_owned),
                    group: option["group"].as_str().map(str::to_owned),
                })
            })
            .collect::<Option<_>>()?;
        Some(Self {
            options,
            values: serde_json::from_value(props["values"].clone()).unwrap_or_default(),
            appearance: ComboboxAppearance {
                nova: props["nova"] == true,
                clearable: props["clearable"] == true,
                invalid: props["invalid"] == true,
                auto_highlight: props["auto_highlight"] == true,
                multiple: props["multiple"] == true,
                popup: props["popup"] == true,
                leading_icon: serde_json::from_value(props["leading_icon"].clone())
                    .ok()
                    .flatten(),
            },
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
        // An open list shows what is stored: a run can take the highlighted
        // option away or disable it, and Enter must not choose another one.
        match self.highlighted {
            Some(index) => {
                if !model.highlight(index) && self.open {
                    model.clear_highlight();
                }
            }
            None if self.open || (self.appearance.nova && !self.appearance.auto_highlight) => {
                model.clear_highlight();
            }
            None => {}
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
            appearance: self.appearance,
            values: self.values,
            metadata: self
                .options
                .into_iter()
                .map(|option| (option.group, option.description))
                .collect(),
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
    pub appearance: ComboboxAppearance,
    pub values: Vec<usize>,
    metadata: Vec<(Option<String>, Option<String>)>,
}

impl Snapshot {
    pub fn is_value(&self, index: usize) -> bool {
        if self.appearance.multiple {
            self.values.contains(&index)
        } else {
            self.model.is_value(index)
        }
    }

    pub fn group(&self, index: usize) -> Option<&str> {
        self.metadata.get(index)?.0.as_deref()
    }

    pub fn description(&self, index: usize) -> Option<&str> {
        self.metadata.get(index)?.1.as_deref()
    }

    pub fn display(&self) -> &str {
        if self.model.is_open() {
            self.model.query()
        } else if self.appearance.multiple {
            ""
        } else {
            self.model
                .value()
                .map_or("", |index| self.model.items()[index].label())
        }
    }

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
    Clear,
    Remove(usize),
    Filter(&'a str),
    Previous,
    Next,
    Confirm,
    Choose(usize),
    /// Move the highlight to a visible, enabled option of the open list.
    Highlight(usize),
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
    let mut config = Props::read(props)?;
    if config.disabled {
        return None;
    }
    let mut model = config.model();
    let was_open = model.is_open();
    let nova = config.appearance.nova;
    let auto = !nova || config.appearance.auto_highlight;
    match interaction {
        Interaction::Open if !was_open => {
            if nova {
                model.set_query("");
            }
            model.open();
            if !auto {
                model.clear_highlight();
            }
        }
        Interaction::Dismiss => model.close(),
        Interaction::Clear => {
            config.values.clear();
            model.clear_value();
            model.set_query("");
            model.close();
        }
        Interaction::Remove(index) => config.values.retain(|&value| value != index),
        Interaction::Filter(query) => {
            if !was_open {
                model.open();
            }
            if model.query() != query {
                model.set_query(query);
            }
            if !auto {
                model.clear_highlight();
            }
        }
        Interaction::Previous if was_open => model.move_up(),
        Interaction::Next if was_open => model.move_down(),
        Interaction::Previous | Interaction::Next => {
            model.open();
            if nova && model.selected_index().is_none() {
                if matches!(interaction, Interaction::Next) {
                    model.move_down();
                } else {
                    model.move_up();
                }
            }
        }
        Interaction::Confirm if was_open => model.confirm(),
        Interaction::Choose(index) if was_open && model.highlight(index) => model.confirm(),
        Interaction::Highlight(index) if was_open => {
            model.highlight(index);
        }
        _ => {}
    }
    let committed = if was_open
        && !model.is_open()
        && matches!(interaction, Interaction::Confirm | Interaction::Choose(_))
    {
        model.value()
    } else {
        None
    };
    if let Some(index) = committed {
        if config.appearance.multiple {
            if config.values.contains(&index) {
                config.values.retain(|&value| value != index);
            } else {
                config.values.push(index);
            }
            model.clear_value();
            model.set_query("");
            model.open();
        } else if nova {
            model.set_query("");
        }
    }
    let action = committed.and_then(|index| config.options[index].action);
    let mut updated = props.clone();
    updated["value"] = json!(model.value());
    updated["values"] = json!(config.values);
    updated["open"] = json!(model.is_open());
    updated["query"] = json!(model.query());
    updated["highlighted"] = json!(model.selected_index());
    tree.set_custom_props(id, &updated);
    Some((config.snapshot(model), action))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_panel_gives_up_list_height_only() {
        let panel = |top| Panel {
            anchor: Rect::new(Point::new(100., top), Size::new(160., 32.)),
            gap: 6.,
            width: 188.,
            fixed: 36.,
            list: 252.,
            reserve: 36.,
            rtl: false,
        };
        let frame = Rect::new(Point::ZERO, Size::new(800., 300.));
        // 123 px below, less above.
        let below = panel(134.).place(frame);
        assert_eq!((below.origin.y, below.size.height), (172., 123.));
        let above = panel(250.).place(frame);
        assert_eq!((above.bottom(), above.size.height), (244., 238.));
    }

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
    fn disabled_combobox_loses_focus_and_actions_until_reenabled() {
        let (mut tree, id) = mount(component().disabled(true));
        for disabled in [true, false, true] {
            let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
                unreachable!()
            };
            let mut props = props.clone();
            props["disabled"] = json!(disabled);
            tree.set_custom_props(id, &props);
            let semantic = mikui_runtime::tree_access_semantics(&tree, tree.get(id).unwrap());
            assert_eq!(semantic.disabled, disabled);
            assert_eq!(semantic.focusable, !disabled);
            assert_eq!(
                semantic
                    .actions
                    .contains(&mikui_runtime::AccessAction::Press),
                !disabled
            );
        }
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
