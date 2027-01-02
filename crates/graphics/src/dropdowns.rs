//! Anchored dropdowns and the Context Menu with `entries`, for the canvas and
//! the native window. Graphics paints the panels into the same scene as the
//! trigger, and the headless Dropdown owns both levels of keyboard navigation
//! and command dispatch.
use std::collections::{BTreeMap, HashMap};

use crate::{
    components::{dropdown_panel, dropdown_panel_size, popover_rect, DropdownPanelRow, MenuRow},
    types::rect_contains,
    HitTestEntry, NodeLayout, Point, Rect, Scene, WgpuTheme,
};
use mikui_core::{
    headless::{Dropdown, Focusable, KeyboardInteractable},
    overlay::Side,
};
use mikui_runtime::{IconDocument, NodeId};

use mikui_core::components::context_menu::{self, ContextEntry};

struct CanvasContextMenu {
    /// What the trigger said when `entries` was read.
    source: serde_json::Value,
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
    trigger: NodeId,
    model: Dropdown,
    items: BTreeMap<usize, CanvasDropdownItem>,
    radios: BTreeMap<usize, usize>,
    width: f32,
    align_left: bool,
    context: Option<CanvasContextMenu>,
    geometry: Option<Panels>,
    /// Set from a change of the entries until a frame with them is on screen.
    unshown: Option<Unshown>,
}

/// Entries that changed and that the user has not seen yet.
struct Unshown {
    /// The highlight that was on screen and is still on its entry. Only that
    /// one takes Enter.
    seen: Option<MenuTarget>,
    /// Whether the scene has the new entries. It may not be presented yet.
    painted: bool,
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
            unshown: None,
        }
    }

    pub fn trigger(&self) -> NodeId {
        self.trigger
    }

    fn context(trigger: NodeId, props: &serde_json::Value, rtl: bool) -> Self {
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
            source: props.clone(),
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

    /// Take the entries that a view changed. An open menu stays open. Its
    /// highlight and its submenu follow the entries they were on, else the
    /// first enabled one is highlighted, as at opening. The painted rows are
    /// those of the old entries, so none takes a press until the next paint.
    /// Until a frame is presented, Enter runs only a highlighted entry that is
    /// still there.
    fn refresh(&mut self, props: &serde_json::Value, rtl: bool) {
        let Some(old) = self.context.take() else {
            return;
        };
        let mut new = Self::context(self.trigger, props, rtl);
        let mut entries = Vec::new();
        if let Some(context) = &mut new.context {
            let before = context_menu::read_entries(&old.source["entries"]);
            keep_checks(&before, &old.entries, &mut context.entries);
            context.point = old.point;
            context.command = old.command;
            entries.clone_from(&context.entries);
        }
        if self.model.is_open() {
            new.open(false);
            let mut kept = false;
            let root = self.model.selected_index().and_then(|at| {
                same_entry(old.entries.get(at)?, at, &entries, |index| {
                    !new.model.is_item_disabled(index)
                })
            });
            if let Some(index) = root {
                new.model.select_index(index);
                kept = if self.model.active_submenu().is_some() {
                    new.follow_submenu(self, &old.entries, &entries, index)
                } else {
                    // A branch that became a command, or the reverse, does
                    // something else on Enter.
                    let was = self.model.selected_index();
                    was.is_some_and(|was| self.model.submenu(was).is_some())
                        == new.model.submenu(index).is_some()
                };
            }
            let seen = kept && self.confirmable();
            new.unshown = Some(Unshown {
                seen: new.target().filter(|_| seen),
                painted: false,
            });
        }
        let submenu = new.model.active_submenu();
        new.geometry = self.geometry.take().map(|mut panels| {
            panels.rows.clear();
            panels.child = panels.child.filter(|child| Some(child.owner) == submenu);
            if let Some(child) = &mut panels.child {
                child.rows.clear();
            }
            panels
        });
        *self = new;
    }

    /// The highlighted row of the open level.
    fn target(&self) -> Option<MenuTarget> {
        match self.model.active_submenu() {
            Some(owner) => {
                let row = self.model.submenu(owner)?.selected_index()?;
                Some(MenuTarget::Child(owner, row))
            }
            None => self.model.selected_index().map(MenuTarget::Root),
        }
    }

    /// Whether a key may confirm the highlight. After a change of the entries
    /// and before a frame shows them, only one that the user saw highlighted.
    fn confirmable(&self) -> bool {
        self.unshown
            .as_ref()
            .is_none_or(|unshown| unshown.seen.is_some() && unshown.seen == self.target())
    }

    /// Reopen the submenu of `old` if its owner is now the row `index`.
    /// Returns whether its highlight is still on the same entry.
    fn follow_submenu(
        &mut self,
        old: &Self,
        before: &[ContextEntry],
        entries: &[ContextEntry],
        index: usize,
    ) -> bool {
        let Some(owner) = old.model.active_submenu() else {
            return false;
        };
        let moved = before
            .get(owner)
            .and_then(|was| same_entry(was, owner, entries, |_| true));
        if moved != Some(index) || self.model.submenu(index).is_none() {
            return false;
        }
        self.model.handle_key_down("ArrowRight");
        self.select_edge(false);
        let row = old.model.submenu(owner).and_then(|menu| {
            let at = menu.selected_index()?;
            let menu = self.model.submenu(index)?;
            same_entry(
                before[owner].children.get(at)?,
                at,
                &entries[index].children,
                |row| !menu.is_item_disabled(row),
            )
        });
        if let Some(row) = row {
            self.model.select_submenu_index(index, row);
        }
        row.is_some()
    }

    fn open(&mut self, last: bool) {
        self.unshown = None;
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
        self.unshown = None;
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

    fn enabled(&self, target: MenuTarget) -> bool {
        match target {
            MenuTarget::Root(index) => {
                index < self.model.len() && !self.model.is_item_disabled(index)
            }
            MenuTarget::Child(owner, index) => {
                self.model.active_submenu() == Some(owner)
                    && self
                        .model
                        .submenu(owner)
                        .is_some_and(|menu| index < menu.len() && !menu.is_item_disabled(index))
            }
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
        if let Some(unshown) = &mut self.unshown {
            unshown.painted = true;
        }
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
                crate::Size::new(rect.size.width, rect.size.height),
            )
        } else {
            popover_rect(aligned_anchor, size, Side::Bottom, 4.0, scene.viewport)
        };
        let at = scene.primitives.len();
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
                    crate::Size::new(rect.size.width, rect.size.height),
                )
            } else {
                let row_anchor = Rect::new(
                    Point::new(root.origin.x, rows[owner].origin.y),
                    crate::Size::new(root.size.width, size.height),
                );
                popover_rect(row_anchor, size, Side::Right, 4.0, scene.viewport)
            };
            Some(ChildPanel {
                owner,
                rect,
                at: scene.primitives.len(),
                rows: dropdown_panel(scene, rect, &options, theme, rtl),
            })
        });
        self.geometry = Some(Panels {
            root,
            at,
            rows,
            child,
        });
    }
}

/// Where the entry `was`, at `at` before, is now among the `usable` ones: the
/// same label and kind, and of equal ones the one at the same index. What a
/// view may change of it, as a check or its children, leaves it the same.
fn same_entry(
    was: &ContextEntry,
    at: usize,
    entries: &[ContextEntry],
    usable: impl Fn(usize) -> bool,
) -> Option<usize> {
    use context_menu::ContextEntryKind::Radio;
    let same = |index: usize| {
        entries.get(index).is_some_and(|entry| {
            entry.label == was.label
                && std::mem::discriminant(&entry.kind) == std::mem::discriminant(&was.kind)
                && match (&entry.kind, &was.kind) {
                    (Radio { group: a, .. }, Radio { group: b, .. }) => a == b,
                    _ => true,
                }
        }) && usable(index)
    };
    Some(at)
        .filter(|&index| same(index))
        .or_else(|| (0..entries.len()).find(|&index| same(index)))
}

/// Whether two lists offer the same choices in the same first state.
fn same_choices(a: &[ContextEntry], b: &[ContextEntry]) -> bool {
    use context_menu::ContextEntryKind::{Checkbox, Radio};
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            a.label == b.label
                && a.checked() == b.checked()
                && match (&a.kind, &b.kind) {
                    (Checkbox { controlled: a, .. }, Checkbox { controlled: b, .. }) => a == b,
                    (
                        Radio {
                            group: a,
                            controlled: c,
                            ..
                        },
                        Radio {
                            group: b,
                            controlled: d,
                            ..
                        },
                    ) => a == b && c == d,
                    _ => a.is_checkable() == b.is_checkable(),
                }
        })
}

/// Carry what the user checked over to new entries, at each level whose
/// choices the view left as they were.
fn keep_checks(before: &[ContextEntry], local: &[ContextEntry], new: &mut [ContextEntry]) {
    use context_menu::ContextEntryKind::{Checkbox, Radio};
    let same = same_choices(before, new);
    for ((before, local), new) in before.iter().zip(local).zip(new) {
        if same {
            if let Checkbox { checked, .. } | Radio { checked, .. } = &mut new.kind {
                *checked = local.checked();
            }
        }
        keep_checks(&before.children, &local.children, &mut new.children);
    }
}

/// An open Context Menu, as it was last painted.
#[cfg(native_shell)]
#[allow(dead_code)] // Read where an accessibility host is compiled.
pub(crate) struct OpenContext<'a> {
    pub entries: &'a [ContextEntry],
    pub selected: Option<usize>,
    pub root: OpenPanel<'a>,
    /// The submenu: the row that owns it, its own highlight and its panel.
    pub child: Option<(usize, Option<usize>, OpenPanel<'a>)>,
}

#[cfg(native_shell)]
#[allow(dead_code)] // Read where an accessibility host is compiled.
#[derive(Clone, Copy)]
pub(crate) struct OpenPanel<'a> {
    pub rect: Rect,
    pub rows: &'a [Rect],
    /// The place in the scene where its paint starts.
    pub at: usize,
}

struct Panels {
    root: Rect,
    #[cfg_attr(not(native_shell), allow(dead_code))]
    at: usize,
    rows: Vec<Rect>,
    child: Option<ChildPanel>,
}

struct ChildPanel {
    owner: usize,
    rect: Rect,
    #[cfg_attr(not(native_shell), allow(dead_code))]
    at: usize,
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

/// Every dropdown of one host. At most one is open.
#[derive(Default)]
pub struct Dropdowns {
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
            let rtl = tree.direction(node.id) == mikui_runtime::Direction::Rtl;
            let menu = self
                .menus
                .entry(node.id)
                .or_insert_with(|| CanvasDropdown::context(node.id, props, rtl));
            let stale = menu
                .context
                .as_ref()
                .is_some_and(|context| context.source != *props || context.rtl != rtl);
            if stale {
                menu.refresh(props, rtl);
                // The pressed row may be another one now.
                if let Some((_, _, target)) =
                    self.press.as_mut().filter(|(_, id, _)| *id == node.id)
                {
                    *target = None;
                }
            }
        }
    }

    /// Take entries of the open menu that a view changed and no frame has
    /// shown yet, before input reaches it. Returns whether they had changed.
    #[cfg(native_shell)]
    pub(crate) fn sync_open(&mut self, tree: &mikui_runtime::AppTree) -> bool {
        let stale = self.active.is_some_and(|id| {
            let source = self.menus.get(&id).and_then(|menu| menu.context.as_ref());
            source.is_some_and(|context| {
                let props = tree.get(id).map(|node| &node.kind);
                !matches!(props, Some(mikui_runtime::NodeKind::Custom { props, .. })
                    if *props == context.source)
            })
        });
        if stale {
            self.sync_contexts(tree);
        }
        stale
    }

    pub fn is_trigger(&self, id: NodeId) -> bool {
        self.menus.contains_key(&id)
    }

    /// The trigger of the open menu.
    pub fn open_on(&self) -> Option<NodeId> {
        self.active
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
            "Enter" | " " if !repeat && self.press.is_none() && menu.confirmable() => {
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

    /// Returns whether the highlight or the open submenu changed.
    pub fn pointer_move(&mut self, point: Point) -> bool {
        if self.press.is_some() {
            return false;
        }
        let Some(id) = self.active else { return false };
        let before = self.highlighted();
        if let Some(target) = self.active_panels().and_then(|panels| panels.target(point)) {
            let menu = self.menus.get_mut(&id).unwrap();
            menu.highlight(target);
            if let MenuTarget::Root(index) = target {
                if menu.model.selected_index() == Some(index) {
                    menu.model.handle_key_down("ArrowRight");
                }
            }
        }
        before != self.highlighted()
    }

    /// The highlighted row, and the open submenu's owner and highlighted row.
    #[allow(clippy::type_complexity)]
    fn highlighted(&self) -> Option<(Option<usize>, Option<(usize, Option<usize>)>)> {
        let model = &self.menus.get(&self.active?)?.model;
        let child = model.active_submenu().map(|owner| {
            let selected = model.submenu(owner).and_then(|menu| menu.selected_index());
            (owner, selected)
        });
        Some((model.selected_index(), child))
    }

    /// Whether a submenu of the open menu is open.
    pub fn submenu_open(&self) -> bool {
        self.highlighted().is_some_and(|(_, child)| child.is_some())
    }

    /// The Context Menu open on `id`, once it was painted.
    #[cfg(native_shell)]
    pub(crate) fn open_context_menu(&self, id: NodeId) -> Option<OpenContext<'_>> {
        let menu = self.menus.get(&id).filter(|_| self.active == Some(id))?;
        let (selected, child) = self.highlighted()?;
        let panels = menu.geometry.as_ref()?;
        Some(OpenContext {
            entries: &menu.context.as_ref()?.entries,
            selected,
            root: OpenPanel {
                rect: panels.root,
                rows: &panels.rows,
                at: panels.at,
            },
            child: child.and_then(|(owner, selected)| {
                let panel = panels.child.as_ref().filter(|p| p.owner == owner)?;
                let open = OpenPanel {
                    rect: panel.rect,
                    rows: &panel.rows,
                    at: panel.at,
                };
                Some((owner, selected, open))
            }),
        })
    }

    /// Highlight a row of the open menu, or of its open submenu `owner`, and
    /// with `press` choose it as a click does. Returns whether the row can be.
    #[cfg(native_shell)]
    #[allow(dead_code)] // Called where an accessibility host is compiled.
    pub(crate) fn choose(&mut self, owner: Option<usize>, index: usize, press: bool) -> bool {
        let Some(id) = self.active else { return false };
        let target = owner.map_or(MenuTarget::Root(index), |id| MenuTarget::Child(id, index));
        if !self.menus[&id].enabled(target) {
            return false;
        }
        if press {
            self.activate(id, target);
        } else {
            let menu = self.menus.get_mut(&id).unwrap();
            // The highlight leaves an open submenu for the row that owns it.
            if owner.is_none() {
                menu.model.close_submenu();
            }
            menu.highlight(target);
        }
        true
    }

    fn activate(&mut self, id: NodeId, target: MenuTarget) {
        let menu = self.menus.get_mut(&id).unwrap();
        if !menu.enabled(target) {
            return;
        }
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
                self.activate(id, target);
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

    /// The host calls this once the last painted scene is on screen, not when
    /// it skipped the frame. Until then a key confirms no entry that took the
    /// highlight in a change of the entries.
    pub fn presented(&mut self) {
        let menu = self.active.and_then(|id| self.menus.get_mut(&id));
        if let Some(menu) = menu {
            menu.unshown.take_if(|unshown| unshown.painted);
        }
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
    use crate::Size;
    use mikui_core::headless::MenuList;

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

    #[test]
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

    #[test]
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

    fn refreshed(change: impl FnOnce(&mut Vec<ContextEntry>)) -> CanvasDropdown {
        let mut entries = vec![
            ContextEntry::new("Copy"),
            ContextEntry::new("Grid").checkbox(false, false),
            ContextEntry::new("More").submenu([ContextEntry::new("One"), ContextEntry::new("Two")]),
        ];
        let props = |entries: &[ContextEntry]| {
            use mikui_core::components::{ContextMenu, Mikui};
            let core = Mikui::new().child(ContextMenu::new("T").entries(entries.to_vec()));
            let found = core.tree().nodes().find_map(|node| match &node.kind {
                mikui_runtime::NodeKind::Custom { props, .. } => Some(props.clone()),
                _ => None,
            });
            found.expect("a trigger")
        };
        let mut menu = CanvasDropdown::context(NodeId::from_raw(1, 0), &props(&entries), false);
        menu.open(false);
        menu.highlight(MenuTarget::Root(1));
        menu.confirm();
        menu.highlight(MenuTarget::Root(2));
        menu.model.handle_key_down("ArrowRight");
        menu.highlight(MenuTarget::Child(2, 1));
        change(&mut entries);
        menu.refresh(&props(&entries), false);
        assert!(menu.model.is_open(), "a changed menu stays open");
        menu
    }

    #[test]
    fn changed_entries_keep_the_open_level_the_highlight_and_the_users_checks() {
        let menu = refreshed(|entries| entries[0].shortcut = Some("Ctrl+C".into()));
        assert_eq!(menu.model.active_submenu(), Some(2));
        let row = menu.model.submenu(2).and_then(|menu| menu.selected_index());
        assert_eq!(row, Some(1));
        let context = menu.context.as_ref().unwrap();
        assert!(context.entries[1].checked(), "checked by the user");
        assert_eq!(context.entries[0].shortcut.as_deref(), Some("Ctrl+C"));
    }

    #[test]
    fn a_highlighted_row_that_is_gone_gives_the_highlight_to_the_first() {
        let menu = refreshed(|entries| {
            entries.pop();
        });
        assert_eq!(menu.model.active_submenu(), None);
        assert_eq!(menu.model.selected_index(), Some(0));
    }
}

#[cfg(test)]
#[path = "dropdowns/refresh_tests.rs"]
mod refresh_tests;
