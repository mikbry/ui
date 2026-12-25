//! Bind the shared trigger group to anchored action menus.

use mikui_runtime::reconcile::{Ids, RemapIds};
use std::rc::Rc;

use mikui_runtime::{
    view_geometry::{DisabledScope, ElementAttributes, ViewGeometry},
    AccessAction, AccessRole, AccessSemantics, ActionId, AppTree, ClassParseError, Direction,
    NodeId, StyleClass, TextVariant,
};
use mikui_style::{
    element::{AnchorAlignmentOffset, ExpandedFill, HoverFill},
    menubar::{menubar, MenubarRecipe},
};

use super::{Entry, Menubar, MenubarMenu, MenubarSelection};
use crate::{
    components::{
        dropdown_menu::{
            input::{self as dropdown_input, InitialFocus},
            MenuContent, MenuEntry, MenuWidth,
        },
        overlay::{self, Bounds, Input},
        view_input::{InlineElement, Passive},
        LoweringRegistry,
    },
    headless::menubar::RovingBar,
};

/// One top-level trigger and its anchored entries.
#[derive(Default)]
pub struct MenubarPanel {
    label: String,
    disabled: bool,
    content: MenuContent,
}

impl MenubarPanel {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            ..Self::default()
        }
    }

    pub fn entries(mut self, entries: impl IntoIterator<Item = MenuEntry>) -> Self {
        self.content.entries.extend(entries);
        self
    }

    pub fn width(mut self, width: MenuWidth) -> Self {
        self.content.width = width;
        self
    }

    /// Select physical end alignment. The default follows reading direction.
    pub fn align_end(mut self, end: bool) -> Self {
        self.content.end = Some(end);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl From<MenubarMenu> for MenubarPanel {
    fn from(menu: MenubarMenu) -> Self {
        Self::new(menu.label())
            .disabled(menu.is_disabled())
            .entries(
                menu.items()
                    .iter()
                    .map(|item| MenuEntry::new(item.label()).disabled(item.is_disabled())),
            )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Trigger {
    root: NodeId,
    control: NodeId,
    label: String,
    disabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Group {
    model: RovingBar,
    triggers: Vec<Trigger>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Owner(NodeId);

impl RemapIds for Owner {
    fn remap_ids(&self, ids: &Ids) -> Self {
        Self(ids.node(self.0))
    }
}

impl RemapIds for Group {
    fn remap_ids(&self, ids: &Ids) -> Self {
        let remap = |trigger: &Trigger| Trigger {
            root: ids.node(trigger.root),
            control: ids.node(trigger.control),
            ..trigger.clone()
        };
        Self {
            triggers: self.triggers.iter().map(remap).collect(),
            ..self.clone()
        }
    }
}

impl Menubar {
    pub(super) fn lower_shared(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
        entries: Vec<Entry>,
    ) -> Result<NodeId, ClassParseError> {
        let mut tree = self.retired.scope(tree);
        let style = menubar();
        let authored = StyleClass::from_str(&self.class).parse()?;
        let root = tree.push_view(parent, format!("{} {}", style.root, self.class))?;
        tree.set_presentation(root, Passive);
        tree.set_presentation(root, style.surface);
        tree.set_presentation(
            root,
            ElementAttributes(vec![
                ("role", "menubar".into()),
                ("aria-label", self.label.clone()),
                ("aria-orientation", "horizontal".into()),
                ("aria-disabled", self.disabled.to_string()),
                ("data-slot", "menubar".into()),
            ]),
        );
        tree.set_presentation(
            root,
            AccessSemantics {
                role: AccessRole::Group,
                name: Some(self.label.clone()),
                disabled: self.disabled,
                ..Default::default()
            },
        );
        tree.set_presentation(
            root,
            ViewGeometry {
                full_width: authored.width.is_none(),
                max_width: authored.width.is_none().then_some(style.max_width),
                height: (authored.height.is_none() && !authored.height_auto)
                    .then_some(style.height),
                padding: authored.padding.is_none().then_some(style.padding),
                gap: authored.gap.is_none().then_some(style.gap),
                ..Default::default()
            },
        );
        if self.disabled {
            tree.set_presentation(root, DisabledScope);
        }
        let on_select = crate::components::take_handler(&mut tree, &mut self.on_select);
        let result = tree.with_owned_actions(root, |tree| {
            let triggers = entries
                .into_iter()
                .enumerate()
                .map(|(index, entry)| {
                    let mut panel = match entry {
                        Entry::Legacy(menu) => menu.into(),
                        Entry::Panel(panel) => panel,
                    };
                    if let Some(callback) = &on_select {
                        for (item, entry) in panel
                            .content
                            .entries
                            .iter_mut()
                            .filter(|e| e.command())
                            .enumerate()
                        {
                            let callback = Rc::clone(callback);
                            entry.append_action(move || {
                                callback(MenubarSelection { menu: index, item })
                            });
                        }
                    }
                    lower_panel(tree, registry, root, &style, panel)
                })
                .collect::<Result<Vec<_>, _>>()?;
            let active = triggers
                .iter()
                .position(|trigger| !trigger.disabled && !tree.inherits_disabled(trigger.control));
            project(
                tree,
                root,
                Group {
                    model: RovingBar { active },
                    triggers,
                },
            );
            Ok(root)
        });
        if result.is_err() {
            tree.remove_node(root);
        }
        result
    }
}

fn lower_panel(
    tree: &mut AppTree,
    registry: &LoweringRegistry,
    group: NodeId,
    style: &MenubarRecipe,
    mut panel: MenubarPanel,
) -> Result<Trigger, ClassParseError> {
    let root = tree.push_view(group, style.menu.root)?;
    tree.set_presentation(root, Passive);
    tree.set_presentation(
        root,
        ElementAttributes(vec![("data-slot", "menubar-menu".into())]),
    );
    let control = tree.push_view(root, style.trigger)?;
    tree.set_presentation(control, style.trigger_surface);
    tree.set_presentation(control, AnchorAlignmentOffset(style.align_offset));
    tree.set_presentation(
        control,
        ViewGeometry {
            height: Some(style.trigger_height),
            padding_inline: Some(style.trigger_inset),
            ..Default::default()
        },
    );
    let disabled = panel.disabled || tree.inherits_disabled(control);
    if !disabled {
        tree.set_presentation(control, HoverFill(style.trigger_highlight));
        tree.set_presentation(control, ExpandedFill(style.trigger_highlight));
    }
    let text_style = if disabled {
        style.disabled_label
    } else {
        style.label
    };
    let label = tree.push_text(control, &panel.label, TextVariant::Body, text_style)?;
    tree.set_presentation(label, Passive);
    tree.set_presentation(label, InlineElement::Span);
    overlay::bind_route(tree, control, root, route_trigger);
    overlay::bind_trigger_group(tree, control, group);
    tree.set_binding(root, Owner(group));
    tree.declare_ids::<Owner>(root);
    panel
        .content
        .lower_in_bar(tree, registry, root, control, style, &panel.label)?;
    Ok(Trigger {
        root,
        control,
        label: panel.label,
        disabled: panel.disabled,
    })
}

fn project(tree: &mut AppTree, root: NodeId, group: Group) {
    for (index, trigger) in group.triggers.iter().enumerate() {
        let disabled = trigger.disabled || tree.inherits_disabled(trigger.control);
        let tab = group.model.active == Some(index) && !disabled;
        tree.set_presentation(
            trigger.control,
            ElementAttributes(vec![
                ("role", "menuitem".into()),
                ("aria-label", trigger.label.clone()),
                ("aria-haspopup", "menu".into()),
                ("aria-disabled", disabled.to_string()),
                ("tabindex", if tab { "0" } else { "-1" }.into()),
                ("data-slot", "menubar-trigger".into()),
            ]),
        );
        tree.set_presentation(
            trigger.control,
            AccessSemantics {
                role: AccessRole::Button,
                name: Some(trigger.label.clone()),
                disabled,
                focusable: tab,
                actions: if disabled {
                    vec![]
                } else {
                    vec![AccessAction::Press]
                },
                ..Default::default()
            },
        );
    }
    tree.set_binding(root, group);
    tree.declare_ids::<Group>(root);
}

fn enabled(tree: &AppTree, group: &Group, width: f32) -> Vec<bool> {
    group
        .triggers
        .iter()
        .map(|trigger| {
            !trigger.disabled
                && !tree.inherits_disabled(trigger.control)
                && !tree.is_hidden_at_viewport(trigger.control, width)
        })
        .collect()
}

fn open_index(tree: &AppTree, group: &Group, viewport: Bounds) -> Option<usize> {
    overlay::layers(tree, viewport)
        .iter()
        .rev()
        .find_map(|layer| {
            group
                .triggers
                .iter()
                .position(|trigger| trigger.root == layer.root)
        })
}

#[derive(Clone, Copy)]
enum Destination {
    Trigger,
    Menu(InitialFocus),
}

fn focus(
    tree: &mut AppTree,
    root: NodeId,
    mut group: Group,
    index: usize,
    destination: Destination,
    viewport: Bounds,
) -> Option<NodeId> {
    let trigger = group.triggers.get(index)?;
    let menu_root = trigger.root;
    let control = trigger.control;
    let focused = match destination {
        Destination::Trigger => control,
        Destination::Menu(initial) => {
            if overlay::layers(tree, viewport).last().is_some_and(|layer| {
                overlay::anchored(tree, layer.panel)
                    && layer.root != menu_root
                    && !overlay::contains(tree, layer.panel, control)
            }) {
                overlay::dismiss(tree, true);
            }
            dropdown_input::open(tree, menu_root, initial, viewport)?
        }
    };
    group.model.active = Some(index);
    project(tree, root, group);
    Some(focused)
}

fn route_trigger(
    tree: &mut AppTree,
    menu_root: NodeId,
    target: NodeId,
    input: Input<'_>,
    viewport: Bounds,
    _actions: &mut Vec<ActionId>,
) -> Option<NodeId> {
    let root = tree.binding::<Owner>(menu_root)?.0;
    let mut group = tree.binding::<Group>(root)?.clone();
    let index = group
        .triggers
        .iter()
        .position(|trigger| trigger.control == target)?;
    let enabled = enabled(tree, &group, viewport.width);
    if !enabled[index] {
        return None;
    }
    group.model.active = Some(index);
    let open = open_index(tree, &group, viewport);
    let (index, destination) = match input {
        Input::Hover if open.is_some_and(|open| open != index) => {
            (index, Destination::Menu(InitialFocus::Panel))
        }
        Input::Activate | Input::Key("Enter" | " ") if open == Some(index) => {
            overlay::dismiss(tree, true)?;
            (index, Destination::Trigger)
        }
        Input::Key("Escape" | "Tab") if open.is_some() => {
            overlay::dismiss(tree, true)?;
            (index, Destination::Trigger)
        }
        Input::Activate => (index, Destination::Menu(InitialFocus::Panel)),
        Input::Key("Enter" | " " | "ArrowDown") => (index, Destination::Menu(InitialFocus::First)),
        Input::Key("ArrowUp") => (index, Destination::Menu(InitialFocus::Last)),
        Input::Key(key) => (
            group
                .model
                .target(key, tree.direction(root) == Direction::Rtl, &enabled)?,
            if open.is_some() {
                Destination::Menu(InitialFocus::First)
            } else {
                Destination::Trigger
            },
        ),
        Input::Hover => return None,
    };
    focus(tree, root, group, index, destination, viewport)
}

/// Move the roving Tab stop to the trigger `control`, for a focus request
/// from assistive technology. An open menu moves with it, as with the arrow
/// keys; a closed one stays closed. Returns what takes focus, or `None` for a
/// disabled trigger or an element that is not a trigger.
pub fn focus_trigger(tree: &mut AppTree, control: NodeId, viewport: Bounds) -> Option<NodeId> {
    let menu_root = tree.get(control)?.parent?;
    let root = tree.binding::<Owner>(menu_root)?.0;
    let group = tree.binding::<Group>(root)?.clone();
    let index = group
        .triggers
        .iter()
        .position(|trigger| trigger.control == control)?;
    if !enabled(tree, &group, viewport.width)[index] {
        return None;
    }
    let destination = match open_index(tree, &group, viewport) {
        Some(open) if open != index => Destination::Menu(InitialFocus::Panel),
        _ => Destination::Trigger,
    };
    focus(tree, root, group, index, destination, viewport)
}

pub(in crate::components) fn switch_from_panel(
    tree: &mut AppTree,
    menu_root: NodeId,
    key: &str,
    viewport: Bounds,
) -> Option<NodeId> {
    let root = tree.binding::<Owner>(menu_root)?.0;
    let group = tree.binding::<Group>(root)?.clone();
    let index = group.model.target(
        key,
        tree.direction(root) == Direction::Rtl,
        &enabled(tree, &group, viewport.width),
    )?;
    if group.model.active == Some(index) {
        return None;
    }
    focus(
        tree,
        root,
        group,
        index,
        Destination::Menu(InitialFocus::Panel),
        viewport,
    )
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use crate::components::{Mikui, View};
    use mikui_runtime::NodeKind;
    use mikui_style::element::AnchorIntrinsicWidth;

    use super::*;

    const FRAME: Bounds = Bounds {
        x: 0.,
        y: 0.,
        width: 400.,
        height: 600.,
    };

    fn attribute<'a>(tree: &'a AppTree, id: NodeId, key: &str) -> Option<&'a str> {
        tree.presentation::<ElementAttributes>(id)?
            .0
            .iter()
            .find_map(|(name, value)| (*name == key).then_some(value.as_str()))
    }

    fn by_label(tree: &AppTree, label: &str) -> NodeId {
        tree.nodes()
            .find(|node| attribute(tree, node.id, "aria-label") == Some(label))
            .unwrap()
            .id
    }

    fn route(tree: &mut AppTree, id: NodeId, input: Input<'_>) -> NodeId {
        overlay::route(tree, id, input, FRAME).unwrap()
    }

    #[test]
    fn menubar_roves_one_tab_stop_and_switches_an_open_branch() {
        let mut app = Mikui::new().child(
            Menubar::new("Commands")
                .dropdown(
                    MenubarPanel::new("File")
                        .entries([MenuEntry::new("Share").submenu([MenuEntry::new("Email")])]),
                )
                .dropdown(MenubarPanel::new("Disabled").disabled(true))
                .menu(MenubarMenu::new("Edit").item("Undo").item("Redo")),
        );
        let tree = app.tree_mut();
        let file = by_label(tree, "File");
        let edit = by_label(tree, "Edit");
        let disabled = by_label(tree, "Disabled");
        let share = by_label(tree, "Share");
        let email = by_label(tree, "Email");
        let undo = by_label(tree, "Undo");
        let redo = by_label(tree, "Redo");
        assert!(tree
            .nodes()
            .all(|node| !matches!(node.kind, NodeKind::Custom { .. })));
        assert!(overlay::peer_triggers(tree, file, edit));
        let root = by_label(tree, "Commands");
        assert_eq!(attribute(tree, root, "role"), Some("menubar"));
        assert_eq!(attribute(tree, file, "tabindex"), Some("0"));
        assert_eq!(attribute(tree, disabled, "tabindex"), Some("-1"));
        assert_eq!(attribute(tree, disabled, "aria-disabled"), Some("true"));
        assert_eq!(overlay::route(tree, disabled, Input::Activate, FRAME), None);
        assert_eq!(overlay::route(tree, edit, Input::Hover, FRAME), None);
        assert_eq!(route(tree, file, Input::Key("ArrowRight")), edit);
        assert!(overlay::layers(tree, FRAME).is_empty());
        assert_eq!(attribute(tree, file, "tabindex"), Some("-1"));
        assert_eq!(attribute(tree, edit, "tabindex"), Some("0"));
        assert_eq!(route(tree, edit, Input::Key("ArrowUp")), redo);
        let layers = overlay::layers(tree, FRAME);
        assert_eq!(layers[0].trigger, edit);
        assert_eq!(
            tree.presentation::<AnchorIntrinsicWidth>(layers[0].panel)
                .unwrap()
                .min,
            144.
        );
        let panel = route(tree, file, Input::Hover);
        assert_eq!(attribute(tree, panel, "role"), Some("menu"));
        assert_eq!(attribute(tree, share, "tabindex"), Some("-1"));
        assert_eq!(route(tree, panel, Input::Key("ArrowDown")), share);
        assert_eq!(route(tree, share, Input::Key("ArrowRight")), email);
        assert_eq!(overlay::layers(tree, FRAME).len(), 2);
        assert_eq!(route(tree, email, Input::Key("ArrowLeft")), share);
        assert_eq!(overlay::layers(tree, FRAME).len(), 1);
        let panel = route(tree, share, Input::Key("ArrowLeft"));
        assert_eq!(attribute(tree, panel, "role"), Some("menu"));
        assert_eq!(route(tree, panel, Input::Key("ArrowDown")), undo);
        assert_eq!(route(tree, undo, Input::Key("Tab")), edit);
        assert!(overlay::layers(tree, FRAME).is_empty());
        assert_eq!(attribute(tree, edit, "tabindex"), Some("0"));
    }

    #[test]
    fn menubar_rtl_empty_menu_keeps_keys_and_disabled_bar_has_no_tab_stop() {
        let mut app = Mikui::new().child(
            View::new().direction(Direction::Rtl).child(
                Menubar::new("Commands")
                    .dropdown(
                        MenubarPanel::new("File")
                            .entries([MenuEntry::new("Disabled").disabled(true)]),
                    )
                    .dropdown(MenubarPanel::new("Edit").entries([MenuEntry::new("Undo")])),
            ),
        );
        let tree = app.tree_mut();
        let file = by_label(tree, "File");
        let edit = by_label(tree, "Edit");
        let undo = by_label(tree, "Undo");
        assert_eq!(route(tree, file, Input::Key("ArrowLeft")), edit);
        assert_eq!(route(tree, edit, Input::Key("Home")), file);
        let empty = route(tree, file, Input::Key("ArrowDown"));
        assert_eq!(attribute(tree, empty, "role"), Some("menu"));
        let panel = route(tree, empty, Input::Key("ArrowLeft"));
        assert_eq!(attribute(tree, panel, "role"), Some("menu"));
        assert_eq!(route(tree, panel, Input::Key("ArrowDown")), undo);
        assert_eq!(route(tree, undo, Input::Key("Escape")), edit);
        assert!(overlay::layers(tree, FRAME).is_empty());

        let mut disabled = Mikui::new().child(
            Menubar::new("Commands")
                .disabled(true)
                .dropdown(MenubarPanel::new("File").entries([MenuEntry::new("Save")])),
        );
        let tree = disabled.tree_mut();
        let file = by_label(tree, "File");
        assert_eq!(attribute(tree, file, "tabindex"), Some("-1"));
        assert_eq!(attribute(tree, file, "aria-disabled"), Some("true"));
        assert_eq!(overlay::route(tree, file, Input::Activate, FRAME), None);
    }

    #[test]
    fn menubar_names_each_popup_after_its_own_trigger() {
        let mut app = Mikui::new().child(
            Menubar::new("Commands").dropdown(
                MenubarPanel::new("File").entries([MenuEntry::new("Share")
                    .submenu([MenuEntry::new("Export").submenu([MenuEntry::new("Image")])])]),
            ),
        );
        let tree = app.tree_mut();
        let file = by_label(tree, "File");
        let share = route(tree, file, Input::Key("ArrowDown"));
        let export = route(tree, share, Input::Key("ArrowRight"));
        route(tree, export, Input::Key("ArrowRight"));

        let names = overlay::layers(tree, FRAME)
            .iter()
            .map(|layer| {
                assert_eq!(attribute(tree, layer.panel, "role"), Some("menu"));
                let name = attribute(tree, layer.panel, "aria-label");
                assert_eq!(name, attribute(tree, layer.trigger, "aria-label"));
                name.unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(names, ["File", "Share", "Export"]);
    }

    #[test]
    fn menubar_keeps_fixed_radio_selection_and_only_reports_actual_changes() {
        let changes = Rc::new(RefCell::new(Vec::new()));
        let report = |item| {
            let changes = Rc::clone(&changes);
            move |value| changes.borrow_mut().push((item, value))
        };
        let mut app = Mikui::new().child(
            Menubar::new("Commands").dropdown(
                MenubarPanel::new("View").entries([
                    MenuEntry::new("Initially checked").radio("locked", true),
                    MenuEntry::new("Fixed")
                        .radio("locked", true)
                        .fixed_check()
                        .on_checked_change(report("fixed")),
                    MenuEntry::new("Blocked peer")
                        .radio("locked", false)
                        .on_checked_change(report("blocked")),
                    MenuEntry::separator(),
                    MenuEntry::new("Fixed unchecked")
                        .radio("editable", false)
                        .fixed_check(),
                    MenuEntry::new("Initial option").radio("editable", true),
                    MenuEntry::new("Editable peer")
                        .radio("editable", false)
                        .on_checked_change(report("editable")),
                ]),
            ),
        );
        let tree = app.tree_mut();
        let view = by_label(tree, "View");
        route(tree, view, Input::Activate);
        let fixed = by_label(tree, "Fixed");
        let blocked = by_label(tree, "Blocked peer");
        assert_eq!(
            attribute(tree, by_label(tree, "Initially checked"), "aria-checked"),
            Some("false")
        );
        assert_eq!(route(tree, blocked, Input::Activate), blocked);
        assert_eq!(route(tree, blocked, Input::Key("Enter")), blocked);
        assert_eq!(route(tree, fixed, Input::Activate), fixed);
        assert_eq!(attribute(tree, fixed, "aria-checked"), Some("true"));
        assert_eq!(attribute(tree, blocked, "aria-checked"), Some("false"));
        assert!(changes.borrow().is_empty());

        let editable = by_label(tree, "Editable peer");
        assert_eq!(route(tree, editable, Input::Activate), editable);
        assert_eq!(route(tree, editable, Input::Key(" ")), editable);
        assert_eq!(attribute(tree, editable, "aria-checked"), Some("true"));
        assert_eq!(
            attribute(tree, by_label(tree, "Initial option"), "aria-checked"),
            Some("false")
        );
        assert_eq!(
            attribute(tree, by_label(tree, "Fixed unchecked"), "aria-checked"),
            Some("false")
        );
        assert_eq!(*changes.borrow(), [("editable", true)]);
    }

    #[test]
    fn menubar_check_and_radio_rows_keep_state_and_defer_application_actions() {
        let selected = Rc::new(RefCell::new(Vec::new()));
        let checked = Rc::clone(&selected);
        let mut app = Mikui::new().child(
            Menubar::new("Commands").dropdown(
                MenubarPanel::new("View")
                    .width(MenuWidth::ExtraLarge)
                    .entries([
                        MenuEntry::new("Editable")
                            .checkbox(false)
                            .on_checked_change(move |on| checked.borrow_mut().push(on)),
                        MenuEntry::new("Fixed").checkbox(true).fixed_check(),
                        MenuEntry::separator(),
                        MenuEntry::new("A").radio("profile", true),
                        MenuEntry::new("B").radio("profile", false),
                        MenuEntry::new("Reload").inset().shortcut("⌘R"),
                    ]),
            ),
        );
        let tree = app.tree_mut();
        let view = by_label(tree, "View");
        let editable = by_label(tree, "Editable");
        let fixed = by_label(tree, "Fixed");
        let a = by_label(tree, "A");
        let b = by_label(tree, "B");
        let reload = by_label(tree, "Reload");
        let panel = route(tree, view, Input::Activate);
        assert_eq!(attribute(tree, panel, "role"), Some("menu"));
        assert!(overlay::anchor_auto_height(tree, panel));
        let viewport = tree.get(panel).unwrap().children[0];
        assert_eq!(tree.get(viewport).unwrap().children.len(), 1);
        assert_eq!(
            tree.presentation::<ViewGeometry>(editable).unwrap().height,
            None
        );
        assert_eq!(attribute(tree, editable, "tabindex"), Some("-1"));
        assert_eq!(route(tree, panel, Input::Key("e")), editable);
        assert_eq!(overlay::layers(tree, FRAME)[0].rect.width, 256.);
        let mut actions = Vec::new();
        overlay::route_deferred(tree, editable, Input::Key(" "), FRAME, &mut actions);
        assert_eq!(attribute(tree, editable, "aria-checked"), Some("true"));
        assert!(selected.borrow().is_empty());
        for action in actions {
            tree.fire_action(action);
        }
        assert_eq!(*selected.borrow(), [true]);
        assert_eq!(route(tree, fixed, Input::Activate), fixed);
        assert_eq!(attribute(tree, fixed, "aria-checked"), Some("true"));
        assert_eq!(route(tree, b, Input::Key("Enter")), b);
        assert_eq!(attribute(tree, b, "aria-checked"), Some("true"));
        assert_eq!(attribute(tree, a, "aria-checked"), Some("false"));
        assert_eq!(attribute(tree, reload, "data-inset"), Some("true"));
        assert_eq!(route(tree, reload, Input::Activate), view);
        assert_eq!(route(tree, view, Input::Activate), panel);
        assert_eq!(attribute(tree, b, "aria-checked"), Some("true"));
    }
}
