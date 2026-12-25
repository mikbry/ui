//! Bind navigation landmarks to ordinary controls and anchors.
use crate::{
    components::overlay::{self, Bounds, Input},
    headless::{
        link::Link,
        navigation_menu::{
            NavigationItem, NavigationKey, NavigationLink, NavigationMenu, NavigationTarget,
        },
    },
};
use mikui_runtime::reconcile::{Ids, RemapIds};
use mikui_runtime::{AccessSemantics, ActionId, AppTree, Direction, NodeId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Item {
    pub root: NodeId,
    pub control: NodeId,
    pub links: Vec<NodeId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Group {
    items: Vec<Item>,
    model: NavigationMenu,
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
        let remap = |item: &Item| Item {
            root: ids.node(item.root),
            control: ids.node(item.control),
            links: item.links.iter().map(|&id| ids.node(id)).collect(),
        };
        Self {
            items: self.items.iter().map(remap).collect(),
            ..self.clone()
        }
    }
}

pub(super) fn bind(tree: &mut AppTree, root: NodeId, items: Vec<Item>) {
    let model = NavigationMenu::new(
        items
            .iter()
            .map(|item| {
                if item.root == item.control {
                    NavigationItem::Link(destination(tree, item.control))
                } else {
                    NavigationItem::Group {
                        label: name(tree, item.control),
                        links: item.links.iter().map(|&id| destination(tree, id)).collect(),
                    }
                }
            })
            .collect(),
    );
    for item in &items {
        tree.set_binding(item.root, Owner(root));
        tree.declare_ids::<Owner>(item.root);
        overlay::bind_trigger_group(tree, item.control, root);
        for control in std::iter::once(item.control).chain(item.links.iter().copied()) {
            overlay::bind_route(tree, control, item.root, route);
        }
    }
    tree.set_binding(root, Group { items, model });
    tree.declare_ids::<Group>(root);
}

fn destination(tree: &AppTree, target: NodeId) -> NavigationLink {
    if let Some(link) = tree.binding::<Link>(target) {
        NavigationLink::new(&link.name, &link.href)
    } else {
        NavigationLink::new(name(tree, target), "")
    }
}

fn name(tree: &AppTree, target: NodeId) -> String {
    tree.presentation::<AccessSemantics>(target)
        .and_then(|semantics| semantics.name.clone())
        .unwrap_or_default()
}

impl Group {
    fn target(&self, id: NodeId) -> Option<NavigationTarget> {
        self.items.iter().enumerate().find_map(|(group, item)| {
            if item.control == id {
                Some(NavigationTarget::Item(group))
            } else {
                item.links
                    .iter()
                    .position(|&link| id == link)
                    .map(|index| NavigationTarget::Link { group, index })
            }
        })
    }

    fn node(&self, target: NavigationTarget) -> NodeId {
        match target {
            NavigationTarget::Item(index) => self.items[index].control,
            NavigationTarget::Link { group, index } => self.items[group].links[index],
        }
    }
}

fn enabled(tree: &AppTree, id: NodeId) -> bool {
    !tree.inherits_disabled(id)
        && tree
            .get(id)
            .is_some_and(|node| !mikui_runtime::tree_access_semantics(tree, node).disabled)
}

fn visible(tree: &AppTree, items: &[Item], target: NavigationTarget, width: f32) -> bool {
    match target {
        NavigationTarget::Item(index) => {
            let id = items[index].control;
            enabled(tree, id) && !tree.is_hidden_at_viewport(id, width)
        }
        NavigationTarget::Link { group, index } => {
            let item = &items[group];
            let id = item.links[index];
            let Some((_, panel)) = overlay::parts(tree, item.root) else {
                return false;
            };
            enabled(tree, id) && visible(tree, items, NavigationTarget::Item(group), width)
                // A panel starts hidden. Check the link's own layout and
                // wrappers without treating that closed state as an obstacle.
                && std::iter::successors(Some(id), |&node| tree.get(node)?.parent)
                    .take_while(|&node| node != panel)
                    .all(|id| tree.get(id).is_some_and(|node| !node.resolved.at_viewport(width).hidden))
        }
    }
}

fn route(
    tree: &mut AppTree,
    item_root: NodeId,
    id: NodeId,
    input: Input<'_>,
    viewport: Bounds,
    _actions: &mut Vec<ActionId>,
) -> Option<NodeId> {
    // Hover and natural Tab traversal are owned by the shared adapters.
    if matches!(input, Input::Hover | Input::Key("Tab" | "Shift+Tab")) {
        return None;
    }
    let root = tree.binding::<Owner>(item_root)?.0;
    let mut group = tree.binding::<Group>(root)?.clone();
    let target = group.target(id)?;
    let available = |target| visible(tree, &group.items, target, viewport.width);
    if !available(target) {
        return None;
    }
    let open = group
        .items
        .iter()
        .position(|item| overlay::expanded(tree, item.control));
    let preview =
        open.is_some_and(|index| !overlay::hover_anchor_pinned(tree, group.items[index].control));
    group.model.restore_open(open, preview);
    let rtl = tree.direction(root) == Direction::Rtl;
    let outcome = match input {
        Input::Activate | Input::Key("Enter" | " ") => {
            if group.model.link(target).is_some() {
                // The anchor owns activation and does not dismiss the panel.
                return None;
            }
            if matches!(input, Input::Key(_)) {
                group
                    .model
                    .key_visible(target, NavigationKey::Down, rtl, available)
            } else {
                group.model.press(target)
            }
        }
        Input::Key(key) => {
            group
                .model
                .key_visible(target, NavigationKey::from_key(key)?, rtl, available)
        }
        _ => return None,
    };
    if !outcome.handled {
        return None;
    }
    let current = group.model.open_group();
    if open != current {
        if let Some(index) = open {
            overlay::dismiss_hover_anchor(tree, group.items[index].control);
        }
        if let Some(index) = current {
            overlay::open_control(tree, group.items[index].control, viewport)?;
        }
    }
    if let Some(index) = current {
        // Explicit click or keyboard entry persists while moving between
        // the trigger and the panel. Generic mouse dwell stays unpinned.
        overlay::pin_hover_anchor(tree, group.items[index].control);
    }
    let focus = outcome.focus.unwrap_or(target);
    Some(group.node(focus))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{
        Mikui, NavigationMenu as Component, NavigationMenuGroup, NavigationMenuLink,
        NavigationPanel,
    };
    use std::time::Duration;

    const WIDE: Bounds = Bounds {
        x: 0.,
        y: 0.,
        width: 840.,
        height: 600.,
    };
    const NARROW: Bounds = Bounds {
        width: 320.,
        ..WIDE
    };

    fn fixture(direction: Direction) -> (Mikui, NodeId, Vec<Item>) {
        let app = Mikui::new().child(
            Component::new("Navigation")
                .direction(direction)
                .group(NavigationMenuGroup::new("Learn").links([
                    NavigationMenuLink::new("Intro", "#intro"),
                    NavigationMenuLink::new("Install", "#install"),
                ]))
                .group(
                    NavigationMenuGroup::new("Components")
                        .layout(NavigationPanel::Grid)
                        .links([NavigationMenuLink::new("Accordion", "#accordion")]),
                )
                .link(NavigationMenuLink::new("Docs", "#docs")),
        );
        let root = app.tree().get(app.tree().root()).unwrap().children[0];
        let items = app.tree().binding::<Group>(root).unwrap().items.clone();
        (app, root, items)
    }

    #[test]
    fn menu_keys_preserve_native_links_and_restore_trigger_focus() {
        let (mut app, _, items) = fixture(Direction::Ltr);
        let tree = app.tree_mut();
        let learn = items[0].control;
        let [intro, install] = items[0].links[..] else {
            panic!("expected two links")
        };
        assert_eq!(
            overlay::route(tree, learn, Input::Key("ArrowDown"), WIDE),
            Some(intro)
        );
        assert!(overlay::expanded(tree, learn));
        assert!(overlay::hover_anchor_pinned(tree, learn));
        assert_eq!(
            overlay::route(tree, intro, Input::Key("ArrowDown"), WIDE),
            Some(install)
        );
        assert_eq!(
            overlay::route(tree, install, Input::Key("ArrowUp"), WIDE),
            Some(intro)
        );
        assert_eq!(overlay::route(tree, intro, Input::Key("Tab"), WIDE), None);
        assert_eq!(overlay::route(tree, intro, Input::Key("Enter"), WIDE), None);
        assert_eq!(overlay::route(tree, intro, Input::Activate, WIDE), None);
        assert_eq!(tree.binding::<Link>(intro).unwrap().href, "#intro");
        assert!(overlay::expanded(tree, learn));
        assert_eq!(
            overlay::route(tree, intro, Input::Key("Escape"), WIDE),
            Some(learn)
        );
        assert!(!overlay::expanded(tree, learn));
        assert_eq!(
            overlay::route(tree, learn, Input::Activate, WIDE),
            Some(learn)
        );
        assert!(overlay::expanded(tree, learn));
        assert_eq!(
            overlay::route(tree, learn, Input::Activate, WIDE),
            Some(learn)
        );
        assert!(!overlay::expanded(tree, learn));
    }

    #[test]
    fn menu_arrows_skip_hidden_controls_after_resize() {
        let (mut app, root, items) = fixture(Direction::Rtl);
        let tree = app.tree_mut();
        let (learn, components, docs) = (items[0].control, items[1].control, items[2].control);
        assert_eq!(
            overlay::route(tree, learn, Input::Key("ArrowLeft"), WIDE),
            Some(components)
        );
        assert_eq!(overlay::timed_focus_scope(tree, learn), Some(root));
        assert!(overlay::contains(tree, root, docs));
        assert_eq!(
            overlay::route(tree, learn, Input::Key("ArrowLeft"), NARROW),
            Some(docs)
        );
        assert_eq!(
            overlay::route(tree, docs, Input::Key("ArrowLeft"), NARROW),
            Some(docs)
        );
        assert_eq!(overlay::route(tree, docs, Input::Key("Home"), NARROW), None);
        assert_eq!(overlay::route(tree, learn, Input::Key("End"), NARROW), None);
        for key in ["Enter", " "] {
            assert_eq!(
                overlay::route(tree, learn, Input::Key(key), NARROW),
                Some(items[0].links[0])
            );
            overlay::dismiss(tree, false);
        }
    }

    #[test]
    fn keyboard_entry_replaces_an_unrelated_preview_under_a_parked_pointer() {
        let bar = || {
            Component::new("Site").group(
                NavigationMenuGroup::new("Learn")
                    .links([NavigationMenuLink::new("Intro", "#intro")]),
            )
        };
        let mut app = Mikui::new().child(bar()).child(bar());
        let tree = app.tree_mut();
        let [first, second] = overlay::hover_triggers(tree)[..] else {
            panic!("two bars")
        };
        overlay::update_hover_anchor(tree, first, true, Duration::ZERO, WIDE);
        overlay::update_hover_anchor(tree, first, true, Duration::from_millis(100), WIDE);
        assert!(overlay::expanded(tree, first));
        assert!(overlay::route(tree, second, Input::Key("ArrowDown"), WIDE).is_some());
        overlay::update_hover_anchor(tree, first, true, Duration::from_secs(1), WIDE);
        assert!(!overlay::expanded(tree, first));
        assert!(overlay::expanded(tree, second));
    }

    #[test]
    fn disabled_items_links_and_responsive_placement_use_builder_options() {
        let mut app = Mikui::new().child(
            Component::new("Site")
                .direction(Direction::Rtl)
                .align_end(false)
                .open_delay(Duration::ZERO)
                .close_delay(Duration::ZERO)
                .group(
                    NavigationMenuGroup::new("Off")
                        .disabled(true)
                        .links([NavigationMenuLink::new("Hidden", "#hidden")]),
                )
                .group(
                    NavigationMenuGroup::new("Catalogue")
                        .layout(NavigationPanel::Grid)
                        .links([NavigationMenuLink::new("Current", "/current")
                            .current(true)
                            .new_tab(true)]),
                ),
        );
        let tree = app.tree_mut();
        let root = tree.get(tree.root()).unwrap().children[0];
        let items = tree.binding::<Group>(root).unwrap().items.clone();
        let [off, grid] = [items[0].control, items[1].control];
        assert!(!overlay::hover_anchor(tree, off));
        assert_eq!(overlay::route(tree, off, Input::Activate, WIDE), None);
        let link = items[1].links[0];
        assert!(tree.binding::<Link>(link).unwrap().new_tab);
        assert!(tree
            .presentation::<mikui_runtime::view_geometry::ElementAttributes>(link)
            .unwrap()
            .0
            .iter()
            .any(|(key, value)| *key == "aria-current" && value == "page"));
        assert!(overlay::update_hover_anchor(tree, grid, true, Duration::ZERO, WIDE).0);
        let desktop = Bounds {
            width: 1200.,
            ..WIDE
        };
        let mut layer = overlay::layers(tree, desktop)[0];
        assert!(layer.rect.width > overlay::layers(tree, WIDE)[0].rect.width);
        let trigger = Bounds {
            x: 400.,
            y: 30.,
            width: 100.,
            height: 36.,
        };
        overlay::place(tree, &mut layer, desktop, trigger);
        assert_eq!(layer.rect.x, trigger.x);
        let short = Bounds {
            height: 380.,
            ..WIDE
        };
        let trigger = Bounds { y: 198., ..trigger };
        let mut layer = overlay::layers(tree, short)[0];
        overlay::place(tree, &mut layer, short, trigger);
        assert!(layer.rect.height > 0.);
        assert!(layer.rect.y + layer.rect.height < trigger.y);
        assert!(overlay::update_hover_anchor(tree, grid, false, Duration::ZERO, desktop).0);
    }

    #[test]
    fn passive_pointer_preview_uses_generic_dwell() {
        let (mut app, _, items) = fixture(Direction::Ltr);
        let tree = app.tree_mut();
        let learn = items[0].control;
        assert_eq!(overlay::route(tree, learn, Input::Hover, WIDE), None);
        let frame = Duration::from_millis;
        assert_eq!(
            overlay::update_preview(tree, learn, true, false, frame(0), WIDE),
            (false, Some(frame(50)))
        );
        assert!(overlay::update_preview(tree, learn, true, false, frame(50), WIDE).0);
        assert!(!overlay::hover_anchor_pinned(tree, learn));
        assert!(!overlay::update_preview(tree, learn, false, false, frame(51), WIDE).0);
        assert!(overlay::update_preview(tree, learn, false, false, frame(101), WIDE).0);
        assert!(!overlay::expanded(tree, learn));
    }
}
