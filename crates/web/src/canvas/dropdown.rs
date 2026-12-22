//! Anchored dropdowns for a canvas-mounted button. Graphics paints the panels
//! into the same scene as the trigger, and the headless Dropdown owns both
//! levels of keyboard navigation and command dispatch.
use std::collections::{BTreeMap, HashMap};

use mikui_core::{
    headless::{Dropdown, Focusable, KeyboardInteractable},
    overlay::Side,
};
use mikui_graphics::{
    components::{dropdown_panel, dropdown_panel_size, popover_rect, DropdownPanelRow, MenuRow},
    types::rect_contains,
    HitTestEntry, NodeLayout, Point, Rect, Scene, WgpuTheme,
};
use mikui_runtime::{IconDocument, NodeId};

use mikui_core::components::context_menu::{self, ContextEntry};

struct CanvasContextMenu {
    entries: Vec<ContextEntry>,
    point: Option<Point>,
    side: Side,
    rtl: bool,
    command: Option<usize>,
}

/// Decoration of a root item in a canvas dropdown. Menu actions and disabled
/// states come from the supplied headless model.
#[derive(Default)]
pub struct CanvasDropdownItem {
    pub icon: Option<IconDocument>,
    pub separator_before: bool,
    pub destructive: bool,
}

/// A floating command menu attached to a production button in the canvas tree.
/// The same trigger receives focus again after a selection or Escape.
pub struct CanvasDropdown {
    pub(super) trigger: NodeId,
    model: Dropdown,
    items: BTreeMap<usize, CanvasDropdownItem>,
    radios: BTreeMap<usize, usize>,
    width: f32,
    align_left: bool,
    context: Option<CanvasContextMenu>,
    geometry: Option<Panels>,
}

impl CanvasDropdown {
    pub fn new(trigger: NodeId, mut model: Dropdown) -> Self {
        model.close();
        model.blur();
        Self {
            trigger,
            model,
            items: BTreeMap::new(),
            radios: BTreeMap::new(),
            width: 160.0,
            align_left: false,
            context: None,
            geometry: None,
        }
    }

    pub(super) fn context(trigger: NodeId, props: &serde_json::Value, rtl: bool) -> Self {
        let entries = context_menu::read_entries(&props["entries"]);
        let model = context_menu::context_dropdown(&entries);
        let intrinsic = entries
            .iter()
            .map(|row| {
                let icon = if row.icon.is_some() { 22.0 } else { 0.0 };
                let mark = if row.children.is_empty() && !row.is_checkable() {
                    0.0
                } else {
                    22.0
                };
                let shortcut = row
                    .shortcut
                    .as_ref()
                    .map_or(0.0, |text| 6.0 + text.chars().count() as f32 * 8.0);
                20.0 + row.label.chars().count() as f32 * 7.25 + icon + mark + shortcut
            })
            .fold(144.0, f32::max);
        let mut menu = Self::new(trigger, model).width(
            props["popup_width"]
                .as_f64()
                .map_or(intrinsic, |width| width as f32),
        );
        menu.context = Some(CanvasContextMenu {
            entries,
            point: None,
            side: context_menu::side_from_props(props),
            rtl,
            command: None,
        });
        menu
    }

    /// Set the preferred main popup width in logical pixels.
    pub fn width(mut self, width: f32) -> Self {
        if width.is_finite() && width > 0.0 {
            self.width = width;
        }
        self
    }

    /// Align the main popup with the left edge of its trigger.
    pub fn align_left(mut self) -> Self {
        self.align_left = true;
        self
    }

    pub fn item(mut self, index: usize, decoration: CanvasDropdownItem) -> Self {
        if index < self.model.len() {
            self.items.insert(index, decoration);
        }
        self
    }

    pub fn submenu_radio(mut self, owner: usize, value: usize) -> Self {
        if self
            .model
            .submenu(owner)
            .is_some_and(|menu| value < menu.len())
        {
            self.radios.insert(owner, value);
        }
        self
    }

    fn open(&mut self, last: bool) {
        self.model.open();
        self.model.focus();
        self.select_edge(last);
    }

    fn select_edge(&mut self, last: bool) {
        let owner = self.model.active_submenu();
        let child = owner.and_then(|id| self.model.submenu(id));
        let count = child.map_or(self.model.len(), |menu| menu.len());
        let enabled = |&i: &usize| {
            !child.map_or_else(
                || self.model.is_item_disabled(i),
                |menu| menu.is_item_disabled(i),
            )
        };
        let index = if last {
            (0..count).rfind(enabled)
        } else {
            (0..count).find(enabled)
        };
        if let Some(index) = index {
            self.highlight(
                owner.map_or(MenuTarget::Root(index), |id| MenuTarget::Child(id, index)),
            );
        }
    }

    fn close(&mut self) {
        self.model.close();
        self.model.blur();
        self.geometry = None;
        if let Some(context) = &mut self.context {
            context.point = None;
            context_menu::reset_context_checks(&mut context.entries);
        }
    }

    fn confirm(&mut self) {
        if let Some(owner) = self.model.active_submenu() {
            if let Some(selected) = self
                .model
                .submenu(owner)
                .and_then(|menu| menu.selected_index())
            {
                if let Some(value) = self.radios.get_mut(&owner) {
                    *value = selected;
                }
            }
        }
        if let Some(context) = &mut self.context {
            let command = if let Some(owner) = self.model.active_submenu() {
                self.model
                    .submenu(owner)
                    .and_then(|menu| menu.selected_item())
                    .filter(|item| !item.is_disabled())
                    .map(|_| owner)
            } else {
                self.model.selected_index().filter(|&index| {
                    !self.model.is_item_disabled(index) && self.model.submenu(index).is_none()
                })
            };
            context.command = command;
            let (entries, selection) = if let Some(owner) = self.model.active_submenu() {
                (
                    &mut context.entries[owner].children,
                    self.model
                        .submenu(owner)
                        .and_then(|menu| menu.selected_index()),
                )
            } else {
                (&mut context.entries, self.model.selected_index())
            };
            if selection.is_some_and(|index| context_menu::select_context_entry(entries, index)) {
                return;
            }
        }
        self.model.confirm();
        if !self.model.is_open() {
            self.close();
        }
    }

    fn highlight(&mut self, target: MenuTarget) {
        match target {
            MenuTarget::Root(row) => self.model.select_index(row),
            MenuTarget::Child(owner, row) => {
                self.model.select_submenu_index(owner, row);
            }
        }
    }

    fn paint(&mut self, scene: &mut Scene, theme: &WgpuTheme, anchor: Rect) {
        let roots: Vec<_> = self
            .model
            .items()
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let decoration = self.items.get(&index);
                let context = self
                    .context
                    .as_ref()
                    .and_then(|menu| menu.entries.get(index));
                DropdownPanelRow {
                    row: MenuRow {
                        label: item.label(),
                        disabled: item.is_disabled(),
                        highlighted: self.model.selected_index() == Some(index),
                        committed: context.is_some_and(ContextEntry::checked),
                    },
                    icon: decoration.and_then(|row| row.icon.as_ref()),
                    separator_before: decoration.is_some_and(|row| row.separator_before),
                    destructive: decoration.is_some_and(|row| row.destructive),
                    submenu: self.model.submenu(index).is_some(),
                    radio: context.is_some_and(ContextEntry::is_checkable),
                    context,
                }
            })
            .collect();
        let width = self.width.min(scene.viewport.width);
        let size = dropdown_panel_size(width, &roots);
        let mut aligned_anchor = anchor;
        if !self.align_left {
            aligned_anchor.origin.x = anchor.width_end() - size.width;
        }
        aligned_anchor.size.width = size.width;
        let rtl = self.context.as_ref().is_some_and(|menu| menu.rtl);
        let root = if let Some(menu) = &self.context {
            let point = menu.point.unwrap_or_else(|| anchor.center());
            let point = mikui_core::geometry::Point::new(point.x, point.y);
            let size = mikui_core::geometry::Size::new(size.width, size.height);
            let viewport =
                mikui_core::geometry::Size::new(scene.viewport.width, scene.viewport.height);
            let rect = context_menu::point_menu_rect(point, size, viewport, menu.side, menu.rtl);
            Rect::new(
                Point::new(rect.origin.x, rect.origin.y),
                mikui_graphics::Size::new(rect.size.width, rect.size.height),
            )
        } else {
            popover_rect(aligned_anchor, size, Side::Bottom, 4.0, scene.viewport)
        };
        let rows = dropdown_panel(scene, root, &roots, theme, rtl);
        let child = self.model.active_submenu().and_then(|owner| {
            let menu = self.model.submenu(owner)?;
            let value = self.radios.get(&owner).copied();
            let context = self
                .context
                .as_ref()
                .and_then(|menu| menu.entries.get(owner));
            let options: Vec<_> = menu
                .items()
                .iter()
                .enumerate()
                .map(|(index, item)| DropdownPanelRow {
                    row: MenuRow {
                        label: item.label(),
                        disabled: item.is_disabled(),
                        highlighted: menu.selected_index() == Some(index),
                        committed: value == Some(index),
                    },
                    icon: None,
                    separator_before: false,
                    destructive: false,
                    submenu: false,
                    radio: value.is_some(),
                    context: context.and_then(|entry| entry.children.get(index)),
                })
                .collect();
            let side_space = root.origin.x.max(scene.viewport.width - root.width_end()) - 4.0;
            let preferred = context.and_then(|entry| entry.submenu_width).unwrap_or(128) as f32;
            let child_width = if context.is_some() {
                preferred.min(scene.viewport.width)
            } else {
                preferred.min(width).min(side_space.max(96.0))
            };
            let size = dropdown_panel_size(child_width, &options);
            let rect = if context.is_some() {
                let row = rows[owner];
                let row = mikui_core::geometry::Rect::new(
                    mikui_core::geometry::Point::new(row.origin.x, row.origin.y),
                    mikui_core::geometry::Size::new(row.size.width, row.size.height),
                );
                let viewport =
                    mikui_core::geometry::Size::new(scene.viewport.width, scene.viewport.height);
                let rect = context_menu::context_submenu_rect(
                    row,
                    mikui_core::geometry::Size::new(size.width, size.height),
                    viewport,
                    rtl,
                );
                Rect::new(
                    Point::new(rect.origin.x, rect.origin.y),
                    mikui_graphics::Size::new(rect.size.width, rect.size.height),
                )
            } else {
                let row_anchor = Rect::new(
                    Point::new(root.origin.x, rows[owner].origin.y),
                    mikui_graphics::Size::new(root.size.width, size.height),
                );
                popover_rect(row_anchor, size, Side::Right, 4.0, scene.viewport)
            };
            Some(ChildPanel {
                owner,
                rect,
                rows: dropdown_panel(scene, rect, &options, theme, rtl),
            })
        });
        self.geometry = Some(Panels { root, rows, child });
    }
}

struct Panels {
    root: Rect,
    rows: Vec<Rect>,
    child: Option<ChildPanel>,
}

struct ChildPanel {
    owner: usize,
    rect: Rect,
    rows: Vec<Rect>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MenuTarget {
    Root(usize),
    Child(usize, usize),
}

impl Panels {
    fn contains(&self, point: Point) -> bool {
        rect_contains(self.root, point)
            || self
                .child
                .as_ref()
                .is_some_and(|c| rect_contains(c.rect, point))
    }

    fn target(&self, point: Point) -> Option<MenuTarget> {
        if let Some(child) = self
            .child
            .as_ref()
            .filter(|child| rect_contains(child.rect, point))
        {
            return child
                .rows
                .iter()
                .position(|&rect| rect_contains(rect, point))
                .map(|row| MenuTarget::Child(child.owner, row));
        }
        self.rows
            .iter()
            .position(|&rect| rect_contains(rect, point))
            .map(MenuTarget::Root)
    }
}

#[derive(Default)]
pub(super) struct Dropdowns {
    menus: HashMap<NodeId, CanvasDropdown>,
    active: Option<NodeId>,
    press: Option<(i32, NodeId, Option<MenuTarget>)>,
}

impl Dropdowns {
    pub fn take_context_command(&mut self) -> Option<(NodeId, usize)> {
        self.menus
            .values_mut()
            .find_map(|menu| Some((menu.trigger, menu.context.as_mut()?.command.take()?)))
    }

    pub fn is_context(&self, id: NodeId) -> bool {
        self.menus
            .get(&id)
            .is_some_and(|menu| menu.context.is_some())
    }

    pub fn open_context(&mut self, id: NodeId, point: Point) -> bool {
        if !self.is_context(id) {
            return false;
        }
        self.close();
        let Some(context) = self
            .menus
            .get_mut(&id)
            .and_then(|menu| menu.context.as_mut())
        else {
            return false;
        };
        context.point = Some(point);
        self.open(id, false)
    }

    pub fn sync_contexts(&mut self, tree: &mikui_runtime::AppTree) {
        self.menus.retain(|&id, menu| menu.context.is_none() || tree.get(id).is_some_and(|node| {
            matches!(&node.kind, mikui_runtime::NodeKind::Custom { type_name, props } if type_name == context_menu::RICH_CONTEXT_TRIGGER && props["disabled"] != true)
        }));
        if self.active.is_some_and(|id| !self.menus.contains_key(&id)) {
            self.close();
        }
        for node in tree.nodes() {
            let mikui_runtime::NodeKind::Custom { type_name, props } = &node.kind else {
                continue;
            };
            if type_name != context_menu::RICH_CONTEXT_TRIGGER || props["disabled"] == true {
                continue;
            }
            self.menus.entry(node.id).or_insert_with(|| {
                CanvasDropdown::context(
                    node.id,
                    props,
                    tree.direction(node.id) == mikui_runtime::Direction::Rtl,
                )
            });
        }
    }

    pub fn is_trigger(&self, id: NodeId) -> bool {
        self.menus.contains_key(&id)
    }

    pub fn is_open_on(&self, id: NodeId) -> bool {
        self.active == Some(id)
    }

    pub fn pointer_busy(&self) -> bool {
        self.press.is_some()
    }

    pub fn register(&mut self, menu: CanvasDropdown) {
        if self.active == Some(menu.trigger) {
            self.close();
        }
        self.menus.insert(menu.trigger, menu);
    }

    pub fn toggle(&mut self, trigger: NodeId) -> bool {
        if self.is_context(trigger) {
            return false;
        }
        if self.active == Some(trigger) {
            self.close();
            return true;
        }
        self.open(trigger, false)
    }

    fn open(&mut self, trigger: NodeId, last: bool) -> bool {
        if !self.menus.contains_key(&trigger) {
            return false;
        }
        self.close();
        self.menus.get_mut(&trigger).unwrap().open(last);
        self.active = Some(trigger);
        true
    }

    pub fn close(&mut self) -> bool {
        if let Some(id) = self.active.take() {
            if let Some(menu) = self.menus.get_mut(&id) {
                menu.close();
            }
            return true;
        }
        false
    }

    pub fn focus_changed(&mut self, focus: Option<NodeId>) {
        if self.active != focus {
            self.close();
        }
    }

    pub fn key(&mut self, focus: Option<NodeId>, key: &str, repeat: bool) -> bool {
        let Some(id) = self.active else {
            if matches!(key, "ContextMenu" | "Enter" | " ")
                && focus.is_some_and(|id| self.is_context(id))
            {
                return repeat || self.open(focus.unwrap(), false);
            }
            return matches!(key, "ArrowUp" | "ArrowDown")
                && focus.is_some_and(|id| {
                    if repeat {
                        self.menus.contains_key(&id)
                    } else {
                        self.open(id, key == "ArrowUp")
                    }
                });
        };
        let menu = self.menus.get_mut(&id).unwrap();
        match key {
            "Tab" => {
                self.close();
                return false;
            }
            "Escape" if repeat => {}
            "Escape" if menu.model.active_submenu().is_none() => {
                self.close();
            }
            "Enter" | " " if !repeat && self.press.is_none() => {
                menu.confirm();
            }
            "Home" | "End" => menu.select_edge(key == "End"),
            "ArrowDown" | "ArrowUp" | "ArrowLeft" | "ArrowRight" | "Escape" => {
                let key = if menu.context.as_ref().is_some_and(|menu| menu.rtl) {
                    match key {
                        "ArrowLeft" => "ArrowRight",
                        "ArrowRight" => "ArrowLeft",
                        _ => key,
                    }
                } else {
                    key
                };
                menu.model.handle_key_down(key);
            }
            "Enter" | " " => {}
            _ => return false,
        }
        if !self.menus[&id].model.is_open() {
            self.active = None;
        }
        true
    }

    fn active_panels(&self) -> Option<&Panels> {
        self.menus.get(&self.active?)?.geometry.as_ref()
    }

    pub fn covers_link(&self, rect: Rect) -> bool {
        let overlaps = |panel: Rect| {
            let intersection = panel.intersect(rect);
            intersection.size.width > 0.0 && intersection.size.height > 0.0
        };
        self.active_panels().is_some_and(|panels| {
            overlaps(panels.root)
                || panels
                    .child
                    .as_ref()
                    .is_some_and(|child| overlaps(child.rect))
        })
    }

    pub fn contains(&self, point: Point) -> bool {
        self.active_panels()
            .is_some_and(|panels| panels.contains(point))
    }

    pub fn pointer_move(&mut self, point: Point) {
        if self.press.is_some() {
            return;
        }
        let Some(id) = self.active else { return };
        if let Some(target) = self.active_panels().and_then(|panels| panels.target(point)) {
            let menu = self.menus.get_mut(&id).unwrap();
            menu.highlight(target);
            if let MenuTarget::Root(index) = target {
                if menu.model.selected_index() == Some(index) {
                    menu.model.handle_key_down("ArrowRight");
                }
            }
        }
    }

    pub fn pointer_down(
        &mut self,
        point: Point,
        pointer: i32,
        trigger_hit: Option<NodeId>,
    ) -> bool {
        if self.press.is_some() {
            return true;
        }
        let Some(id) = self.active else { return false };
        if self.contains(point) {
            let target = self.active_panels().and_then(|panels| panels.target(point));
            self.press = Some((pointer, id, target));
            if let Some(target) = target {
                self.menus.get_mut(&id).unwrap().highlight(target);
            }
            return true;
        }
        if trigger_hit != Some(id) {
            self.close();
        }
        false
    }

    pub fn pointer_up(&mut self, point: Point, pointer: i32) -> bool {
        let Some((owner, id, target)) = self.press else {
            return false;
        };
        if owner == pointer {
            self.press = None;
            if let Some(target) = target.filter(|&target| {
                Some(id) == self.active
                    && self.active_panels().and_then(|p| p.target(point)) == Some(target)
            }) {
                let menu = self.menus.get_mut(&id).unwrap();
                let enabled = match target {
                    MenuTarget::Root(index) => !menu.model.is_item_disabled(index),
                    MenuTarget::Child(owner, index) => menu
                        .model
                        .submenu(owner)
                        .is_some_and(|menu| !menu.is_item_disabled(index)),
                };
                if enabled {
                    menu.highlight(target);
                    // A second click on the parent branch keeps its child open.
                    if !matches!(target, MenuTarget::Root(index) if menu.model.active_submenu() == Some(index))
                    {
                        menu.confirm();
                    }
                    if !menu.model.is_open() {
                        self.active = None;
                    }
                }
            }
        }
        true
    }

    pub fn cancel_press(&mut self, pointer: i32) -> bool {
        if self.press.is_some_and(|(owner, _, _)| owner == pointer) {
            self.press = None;
            return true;
        }
        false
    }

    pub fn paint(
        &mut self,
        scene: &mut Scene,
        theme: &WgpuTheme,
        layouts: &[NodeLayout],
        hits: &[HitTestEntry],
    ) {
        let Some(id) = self.active else { return };
        let Some(anchor) = layouts
            .iter()
            .find(|layout| layout.node == id)
            .map(|layout| layout.rect)
        else {
            self.close();
            return;
        };
        if !hits.iter().any(|hit| hit.node == id && !hit.disabled) {
            self.close();
            return;
        }
        self.menus.get_mut(&id).unwrap().paint(scene, theme, anchor);
    }

    pub fn debug(&self, layouts: &[NodeLayout]) -> String {
        let Some(menu) = self
            .active
            .and_then(|id| self.menus.get(&id))
            .or_else(|| self.menus.values().next())
        else {
            return "null".into();
        };
        let rect = |r: Rect| serde_json::json!({"x": r.origin.x, "y": r.origin.y, "width": r.size.width, "height": r.size.height});
        let trigger = layouts
            .iter()
            .find(|layout| layout.node == menu.trigger)
            .map(|layout| rect(layout.rect));
        let rows = |source: &[Rect]| source.iter().copied().map(rect).collect::<Vec<_>>();
        let entry = |entry: &ContextEntry| {
            serde_json::json!({"label":entry.label,"checked":entry.checked(),"disabled":entry.disabled,
            "destructive":entry.destructive,"submenu":!entry.children.is_empty(),"shortcut":entry.shortcut})
        };
        serde_json::json!({
            "open": menu.model.is_open(), "trigger": trigger,
            "selected": menu.model.selected_index(), "checked": menu.radios.values().next(),
            "rows": menu.geometry.as_ref().map(|panel| rows(&panel.rows)),
            "entries": menu.context.as_ref().map(|menu| menu.entries.iter().map(entry).collect::<Vec<_>>()),
            "submenu": menu.geometry.as_ref().and_then(|panel| panel.child.as_ref()).map(|panel| {
                serde_json::json!({"owner": panel.owner, "rows": rows(&panel.rows), "selected": menu.model.submenu(panel.owner).and_then(|menu| menu.selected_index())})
            }),
        }).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::headless::MenuList;
    use mikui_graphics::Size;
    use wasm_bindgen_test::wasm_bindgen_test;

    fn fixture() -> (NodeId, Dropdowns) {
        let trigger = NodeId::from_raw(1, 0);
        let model = Dropdown::builder()
            .item_disabled("Unavailable")
            .item("Archive")
            .submenu(
                "Label As...",
                MenuList::builder().items(["Personal", "Work"]).build(),
            )
            .build();
        let mut dropdowns = Dropdowns::default();
        dropdowns.register(CanvasDropdown::new(trigger, model).submenu_radio(2, 0));
        (trigger, dropdowns)
    }

    fn paint(menus: &mut Dropdowns, trigger: NodeId) -> Rect {
        let anchor = Rect::new(Point::new(240.0, 100.0), Size::new(32.0, 32.0));
        let mut scene = Scene::new(Size::new(320.0, 440.0));
        menus
            .menus
            .get_mut(&trigger)
            .unwrap()
            .paint(&mut scene, &WgpuTheme::default(), anchor);
        assert!(!scene.primitives.is_empty());
        anchor
    }

    #[wasm_bindgen_test]
    fn keyboard_levels_preserve_the_checked_value_and_trigger_focus() {
        let (trigger, mut menus) = fixture();
        assert!(menus.key(Some(trigger), "ArrowDown", false));
        assert_eq!(menus.menus[&trigger].model.selected_index(), Some(1));
        assert!(menus.key(Some(trigger), "End", false));
        assert!(menus.key(Some(trigger), "ArrowRight", false));
        assert!(menus.key(Some(trigger), "End", false));
        assert!(menus.key(Some(trigger), "Enter", false));
        assert_eq!(menus.menus[&trigger].radios.get(&2), Some(&1));
        assert!(menus.active.is_none());
        assert!(menus.toggle(trigger));
        assert!(menus.key(Some(trigger), "End", false));
        assert!(menus.key(Some(trigger), "ArrowRight", false));
        assert!(menus.key(Some(trigger), "Escape", false));
        assert!(menus.is_open_on(trigger));
        assert!(menus.menus[&trigger].model.active_submenu().is_none());
        assert!(menus.key(Some(trigger), "Escape", false));
        assert!(!menus.is_open_on(trigger));
        assert_eq!(menus.menus[&trigger].radios.get(&2), Some(&1));
    }

    #[wasm_bindgen_test]
    fn narrow_panel_aligns_its_end_and_routes_pointer_to_the_flipped_submenu() {
        let (trigger, mut menus) = fixture();
        assert!(menus.toggle(trigger));
        let anchor = paint(&mut menus, trigger);
        let panels = menus.active_panels().unwrap();
        assert_eq!(panels.root.width_end(), anchor.width_end());
        let branch = panels.rows[2].center();
        menus.pointer_move(branch);
        paint(&mut menus, trigger);
        let panels = menus.active_panels().unwrap();
        let child = panels.child.as_ref().unwrap();
        assert!(child.rect.origin.x >= 0.0 && child.rect.width_end() < panels.root.origin.x);
        assert_eq!(child.rect.origin.y, panels.rows[2].origin.y);
        let work = child.rows[1].center();
        assert!(menus.covers_link(child.rows[1]));
        assert!(menus.pointer_down(work, 1, None));
        assert!(menus.pointer_up(work, 2));
        assert!(menus.is_open_on(trigger));
        assert!(menus.pointer_up(work, 1));
        assert!(!menus.is_open_on(trigger));
        assert_eq!(menus.menus[&trigger].radios.get(&2), Some(&1));
    }
}
