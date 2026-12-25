use super::view::Structure;
use std::rc::Rc;

use mikui_runtime::{ActionId, AppTree, ClassParseError, NodeId};
use serde_json::json;

use super::{
    Button, ButtonSize, Component, Icon, IconColor, LowerToTree, LoweringRegistry, Text, View,
};
use mikui_runtime::{ButtonVariant, ColorRole};

/// A composed navigation trail. Links use native navigation, and a menu
/// trigger stays a normal Button with its own keyboard and pointer behavior.
pub struct BreadcrumbList(View);

impl BreadcrumbList {
    pub fn link(self, label: impl Into<String>, href: impl Into<String>) -> Self {
        self.control(
            Button::new(label)
                .variant(ButtonVariant::Link)
                .size(ButtonSize::Inline)
                .link(href),
        )
    }

    /// Insert a menu trigger or another interactive item.
    pub fn control(self, button: Button) -> Self {
        Self(
            self.0.child(
                View::new()
                    .structure(Structure::ListItem, &[("data-slot", "breadcrumb-item")])
                    .class("breadcrumb-item flex items-center")
                    .child(button),
            ),
        )
    }

    pub fn separator(self, icon: Icon) -> Self {
        Self(
            self.0.child(
                View::new()
                    .structure(
                        Structure::ListItem,
                        &[
                            ("data-slot", "breadcrumb-separator"),
                            ("role", "presentation"),
                            ("aria-hidden", "true"),
                        ],
                    )
                    .class("breadcrumb-separator flex items-center")
                    .child(
                        icon.size(14)
                            .color(IconColor::Role(ColorRole::MutedForeground)),
                    ),
            ),
        )
    }

    pub fn ellipsis(self, icon: Icon) -> Self {
        Self(
            self.0.child(
                View::new()
                    .structure(
                        Structure::ListItem,
                        &[
                            ("data-slot", "breadcrumb-ellipsis"),
                            ("role", "presentation"),
                            ("aria-hidden", "true"),
                        ],
                    )
                    .class("breadcrumb-ellipsis flex items-center justify-center w-5 h-5")
                    .child(
                        icon.size(16)
                            .color(IconColor::Role(ColorRole::MutedForeground)),
                    ),
            ),
        )
    }

    /// Finish the trail with the current page. It never has a click target.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn page(self, label: impl Into<String>) -> View {
        let page = View::new()
            .structure(Structure::ListItem, &[("data-slot", "breadcrumb-item")])
            .class("breadcrumb-item flex items-center")
            .child(
                View::new()
                    .structure(
                        Structure::Span,
                        &[
                            ("data-slot", "breadcrumb-page"),
                            ("role", "link"),
                            ("aria-current", "page"),
                            ("aria-disabled", "true"),
                        ],
                    )
                    .class("breadcrumb-page")
                    .child(Text::new(label).class("text-sm")),
            );
        View::new()
            .structure(
                Structure::Navigation,
                &[("data-slot", "breadcrumb"), ("aria-label", "breadcrumb")],
            )
            .class("breadcrumb-nav")
            .child(self.0.child(page))
    }
}

/// Cross-platform `Breadcrumb` (#582) — a trail of items with the last one
/// marked as the current page (shadcn's `breadcrumb.tsx`: every item but
/// the last is a link, the last is a plain `BreadcrumbPage`).
///
/// Like [`super::MenuList`], lowers through
/// [`NodeKind::Custom`](mikui_runtime::NodeKind::Custom) (`type_name =
/// "breadcrumb"`), with one fixed-outcome [`ActionId`] per non-current
/// item registered only if `.on_select(...)` was set — the same "bake the
/// outcome into the registered closure" trick `MenuList::on_select` uses.
pub struct Breadcrumb {
    items: Vec<String>,
    class: String,
    retired: mikui_runtime::tree::Retired,
    on_select: Option<Rc<dyn Fn(usize)>>,
    origin: crate::origin::Origin,
}

impl Breadcrumb {
    /// Build a trail with arbitrary separators, controls and linked items.
    pub fn list() -> BreadcrumbList {
        BreadcrumbList(
            View::new()
                .structure(Structure::OrderedList, &[("data-slot", "breadcrumb-list")])
                .class("breadcrumb-trail flex flex-wrap items-center gap-1"),
        )
    }

    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            items: Vec::new(),
            class: String::new(),
            retired: Default::default(),
            on_select: None,
        }
    }

    pub fn item(mut self, label: impl Into<String>) -> Self {
        self.items.push(label.into());
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Fires with a non-current item's index when a backend activates it.
    /// Never registered for the last item (the current page, never a
    /// link).
    pub fn on_select<F>(mut self, handler: F) -> Self
    where
        F: Fn(usize) + 'static,
    {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

impl Default for Breadcrumb {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self::new()
    }
}

impl Component for Breadcrumb {}

impl LowerToTree for Breadcrumb {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let tree = &mut *self.retired.scope(tree);
        let items = std::mem::take(&mut self.items);
        let class = std::mem::take(&mut self.class);
        let on_select = super::take_handler(tree, &mut self.on_select);
        let last = items.len().saturating_sub(1);

        let item_actions: Vec<Option<ActionId>> = items
            .iter()
            .enumerate()
            .map(|(index, _)| {
                if index == last {
                    return None;
                }
                on_select.as_ref().map(|handler| {
                    let handler = Rc::clone(handler);
                    tree.actions_mut().register_local(move |ctx| {
                        handler(index);
                        ctx.mark_dirty();
                    })
                })
            })
            .collect();

        let props = json!({
            "items": items,
            "current_index": last,
            "item_actions": item_actions,
        });
        let id = tree.push_custom(parent, "breadcrumb", props, class)?;
        if last > 0 {
            tree.set_presentation(id, super::view_input::ContainsLink);
        }
        tree.own_actions(id, item_actions.into_iter().flatten());
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    use mikui_runtime::NodeKind;
    use std::cell::RefCell;

    #[test]
    fn breadcrumb_lowers_to_a_custom_node_with_items_and_current_index() {
        let app = Mikui::new().child(
            Breadcrumb::new()
                .item("Home")
                .item("Products")
                .item("Widget"),
        );

        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { type_name, props } = &node.kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(type_name, "breadcrumb");
        assert_eq!(
            props["items"],
            serde_json::json!(["Home", "Products", "Widget"])
        );
        assert_eq!(props["current_index"], serde_json::json!(2));
    }

    #[test]
    fn breadcrumb_never_registers_an_action_for_the_current_page() {
        let fired = Rc::new(RefCell::new(Vec::new()));
        let fired_in = Rc::clone(&fired);
        let app = Mikui::new().child(
            Breadcrumb::new()
                .item("Home")
                .item("Widget")
                .on_select(move |index| fired_in.borrow_mut().push(index)),
        );

        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { props, .. } = &node.kind else {
            panic!("expected a Custom node")
        };
        let item_actions = props["item_actions"].as_array().unwrap();
        assert!(!item_actions[0].is_null(), "Home must get an action");
        assert!(
            item_actions[1].is_null(),
            "the current page must never get an action"
        );

        let home_action: ActionId = serde_json::from_value(item_actions[0].clone()).unwrap();
        app.tree().actions().fire(home_action);
        assert_eq!(*fired.borrow(), vec![0]);
    }

    #[test]
    fn breadcrumb_without_on_select_has_no_item_actions() {
        let app = Mikui::new().child(Breadcrumb::new().item("Home").item("Widget"));

        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { props, .. } = &node.kind else {
            panic!("expected a Custom node")
        };
        assert!(props["item_actions"]
            .as_array()
            .unwrap()
            .iter()
            .all(|v| v.is_null()));
    }
}
