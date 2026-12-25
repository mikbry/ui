use std::rc::Rc;

use mikui_runtime::reconcile::Facts;
use mikui_runtime::{ActionId, AppTree, ClassParseError, NodeId, NodeKind};
use serde_json::{json, Value};

use super::{Component, LowerToTree, LoweringRegistry};
pub use crate::headless::{MenubarMenu, MenubarSelection};

mod shared;
pub(super) use shared::switch_from_panel;
pub use shared::{focus_trigger, MenubarPanel};

enum Entry {
    Legacy(MenubarMenu),
    Panel(MenubarPanel),
}

pub const TYPE_NAME: &str = "menubar";

const FACTS: Facts = Facts {
    action_props: &["actions.*.*"],
    ..Facts::NONE
};

/// Horizontal command bar. Use [`Self::dropdown`] for menus composed from
/// shared elements, including nested menus, checkbox and radio items.
pub struct Menubar {
    label: String,
    menus: Vec<Entry>,
    disabled: bool,
    class: String,
    retired: mikui_runtime::tree::Retired,
    on_select: Option<Rc<dyn Fn(MenubarSelection)>>,
    origin: crate::origin::Origin,
}

impl Menubar {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            label: label.into(),
            menus: Vec::new(),
            disabled: false,
            class: String::new(),
            retired: Default::default(),
            on_select: None,
        }
    }

    pub fn menu(mut self, menu: MenubarMenu) -> Self {
        self.menus.push(Entry::Legacy(menu));
        self
    }

    /// Add a panel with retained state and ordinary menu elements.
    pub fn dropdown(mut self, menu: MenubarPanel) -> Self {
        self.menus.push(Entry::Panel(menu));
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

    pub fn on_select(mut self, handler: impl Fn(MenubarSelection) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

impl Component for Menubar {}

impl LowerToTree for Menubar {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let entries = std::mem::take(&mut self.menus);
        if entries.iter().any(|entry| matches!(entry, Entry::Panel(_))) {
            return self.lower_shared(tree, parent, registry, entries);
        }
        let tree = &mut *self.retired.scope(tree);
        let menus = entries
            .into_iter()
            .filter_map(|entry| match entry {
                Entry::Legacy(menu) => {
                    let disabled = self.disabled || menu.is_disabled();
                    Some(menu.disabled(disabled))
                }
                Entry::Panel(_) => None,
            })
            .collect::<Vec<_>>();
        let menu_props: Vec<_> = menus
            .iter()
            .map(|menu| {
                let items: Vec<_> = menu
                    .items()
                    .iter()
                    .map(|item| json!({ "label": item.label(), "disabled": item.is_disabled() }))
                    .collect();
                json!({ "label": menu.label(), "disabled": menu.is_disabled(), "items": items })
            })
            .collect();
        let id = tree.push_custom(
            parent,
            TYPE_NAME,
            json!({ "label": self.label, "menus": menu_props }),
            std::mem::take(&mut self.class),
        )?;
        if let Some(handler) = super::take_handler(tree, &mut self.on_select) {
            let actions: Vec<Vec<Option<ActionId>>> = menus
                .iter()
                .enumerate()
                .map(|(menu, group)| {
                    group
                        .items()
                        .iter()
                        .enumerate()
                        .map(|(item, row)| {
                            if group.is_disabled() || row.is_disabled() {
                                return None;
                            }
                            let handler = Rc::clone(&handler);
                            Some(tree.actions_mut().register_local(move |ctx| {
                                handler(MenubarSelection { menu, item });
                                ctx.mark_dirty();
                            }))
                        })
                        .collect()
                })
                .collect();
            let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
                unreachable!()
            };
            let mut props = props.clone();
            props["actions"] = json!(actions);
            tree.set_custom_props(id, &props);
            tree.own_actions(id, actions.into_iter().flatten().flatten());
            tree.set_facts(id, &FACTS);
        }
        Ok(id)
    }
}

/// Decode the portable configuration for a backend projection.
pub fn model(props: &Value) -> crate::headless::Menubar {
    let menus = props["menus"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|menu| {
            let mut group = MenubarMenu::new(menu["label"].as_str().unwrap_or_default())
                .disabled(menu["disabled"].as_bool().unwrap_or(false));
            for item in menu["items"].as_array().into_iter().flatten() {
                let label = item["label"].as_str().unwrap_or_default();
                group = if item["disabled"].as_bool().unwrap_or(false) {
                    group.item_disabled(label)
                } else {
                    group.item(label)
                };
            }
            group
        })
        .collect();
    crate::headless::Menubar::new(menus)
}

/// Resolve an action from the live tree, using the indices accepted by the model.
pub fn action(tree: &AppTree, id: NodeId, selection: MenubarSelection) -> Option<ActionId> {
    let NodeKind::Custom { type_name, props } = &tree.get(id)?.kind else {
        return None;
    };
    if type_name != TYPE_NAME {
        return None;
    }
    serde_json::from_value(props["actions"][selection.menu][selection.item].clone()).ok()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn lowers_ordered_menus_and_registers_only_enabled_actions() {
        let selected = Rc::new(Cell::new(None));
        let capture = Rc::clone(&selected);
        let app = crate::components::Mikui::new().child(
            Menubar::new("Commands")
                .menu(MenubarMenu::new("File").item_disabled("Open").item("Open"))
                .menu(MenubarMenu::new("Edit").item("Undo").disabled(true))
                .on_select(move |selection| capture.set(Some(selection))),
        );
        let tree = app.tree();
        let id = tree.get(tree.root()).unwrap().children[0];
        let NodeKind::Custom { type_name, props } = &tree.get(id).unwrap().kind else {
            panic!("expected a Menubar Custom node");
        };
        assert_eq!(type_name, TYPE_NAME);
        assert_eq!(props["label"], "Commands");
        assert_eq!(model(props).menus()[0].items()[1].label(), "Open");
        for selection in [
            MenubarSelection { menu: 0, item: 0 },
            MenubarSelection { menu: 1, item: 0 },
            MenubarSelection { menu: 0, item: 7 },
        ] {
            assert!(action(tree, id, selection).is_none());
        }
        let selection = MenubarSelection { menu: 0, item: 1 };
        let ctx = tree.actions().fire(action(tree, id, selection).unwrap());
        assert_eq!(selected.get(), Some(selection));
        assert!(ctx.is_dirty());
    }
}
