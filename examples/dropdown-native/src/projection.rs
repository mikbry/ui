use std::collections::HashSet;

use mikui_core::{
    headless::{Dropdown, MenuList, MenuListItem},
    input::Key,
    overlay::{DismissOn, Side},
};
use mikui_graphics::{
    components::{button, label, menu_rows, popover_rect, MenuRow, OverlayBinding},
    input_router::{InputRouter, RouteOutcome, RouterKey},
    walker::HitTestEntry,
    ButtonSize, ButtonState, ButtonVariant, CornerRadii, Point, Quad, Rect, Scene, Size, WgpuTheme,
};
use mikui_runtime::{AppTree, NodeId};

/// Dispatch only after dropping the recipe's mutable borrow. No user callback
/// runs while a Dropdown or the shared router is mutably borrowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Action {
    pub mount: usize,
    /// The root row that owns a child action. Root leaves have no owner.
    pub owner: Option<usize>,
    pub index: usize,
}

struct Popup {
    node: NodeId,
    rows: Vec<NodeId>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Row {
    owner: Option<usize>,
    index: usize,
}

struct Mount {
    menu: Dropdown,
    trigger: NodeId,
    overlay: NodeId,
    rows: Vec<NodeId>,
    submenus: Vec<Option<Popup>>,
    binding: OverlayBinding,
    visible: bool,
    panel: Rect,
}

impl Mount {
    fn active_popup(&self) -> Option<&Popup> {
        self.menu
            .active_submenu()
            .and_then(|owner| self.submenus[owner].as_ref())
    }

    fn selected_row(&self) -> Option<Row> {
        let owner = self.menu.active_submenu();
        let index = match owner {
            Some(owner) => self.menu.submenu(owner)?.selected_index()?,
            None => self.menu.selected_index()?,
        };
        Some(Row { owner, index })
    }

    fn row_at(&self, node: NodeId) -> Option<Row> {
        if let Some(owner) = self.menu.active_submenu() {
            if let Some(index) = self.active_popup()?.rows.iter().position(|&id| id == node) {
                return Some(Row {
                    owner: Some(owner),
                    index,
                });
            }
        }
        let index = self.rows.iter().position(|&id| id == node)?;
        Some(Row { owner: None, index })
    }

    fn select_row(&mut self, row: Row) -> bool {
        if let Some(owner) = row.owner {
            return self.menu.select_submenu_index(owner, row.index);
        }
        if self.menu.is_item_disabled(row.index) {
            return false;
        }
        self.menu.select_index(row.index);
        true
    }

    fn owns(&self, node: NodeId) -> bool {
        node == self.trigger
            || node == self.overlay
            || self.rows.contains(&node)
            || self
                .submenus
                .iter()
                .flatten()
                .any(|popup| popup.node == node || popup.rows.contains(&node))
    }

    fn sync_overlay(&self, router: &mut InputRouter) {
        let mut owned = self.rows.clone();
        let child = self.active_popup();
        if let Some(popup) = child {
            owned.push(popup.node);
            owned.extend(&popup.rows);
        }
        // Both panels form one dismissal scope. A child panel's inert hit
        // covers its padding without treating the gap as inside the menu.
        router.push_overlay_with_trigger(
            self.overlay,
            self.panel,
            owned,
            DismissOn {
                escape: child.is_none(),
                ..DismissOn::popover()
            },
            self.trigger,
        );
    }

    fn focus_selected(&self, router: &mut InputRouter) -> NodeId {
        if let Some(popup) = self.active_popup() {
            if let Some(row) = self.selected_row() {
                let node = popup.rows[row.index];
                router.notify_focus_moved(Some(node));
                return node;
            }
            // An empty/all-disabled child still owns keyboard navigation.
            // Start Tab traversal at its owner in the root.
            router.notify_focus_moved(Some(self.rows[self.menu.active_submenu().unwrap()]));
            return popup.node;
        }
        if let Some(row) = self.menu.selected_index() {
            let node = self.rows[row];
            router.notify_focus_moved(Some(node));
            node
        } else {
            // Empty/all-disabled panels have no router-focusable row.
            self.overlay
        }
    }
}

/// Two independent mounts in one host router, with a following host button.
/// Geometry is logical pixels. The host routes each event exactly once and
/// calls `scene` after input/resize. Mount IDs belong to one retained arena.
/// At most four rows per panel and one submenu depth, with no scrolling.
pub struct Recipe {
    _ids: AppTree,
    mounts: Vec<Mount>,
    router: InputRouter,
    focus: Option<NodeId>,
    after: NodeId,
    hits: Vec<HitTestEntry>,
    viewport: Size,
    cursor_valid: bool,
    held: HashSet<RouterKey>,
    claimed: HashSet<RouterKey>,
    pub host_actions: usize,
    pub last_action: Option<Action>,
}

impl Default for Recipe {
    fn default() -> Self {
        Self::new([
            vec![
                ("Duplicate", false),
                ("Rename (disabled)", true),
                ("Archive", false),
            ],
            vec![("Copy link", false), ("Delete (disabled)", true)],
        ])
    }
}

impl Recipe {
    pub fn new(items: [Vec<(&str, bool)>; 2]) -> Self {
        Self::from_models(items.map(|items| {
            items
                .into_iter()
                .fold(Dropdown::builder(), |builder, (label, disabled)| {
                    if disabled {
                        builder.item_disabled(label)
                    } else {
                        builder.item(label)
                    }
                })
                .build()
        }))
    }

    /// The native showcase fixture, with independent branches on both mounts.
    pub fn nested() -> Self {
        Self::from_models([
            Dropdown::builder()
                .item("Duplicate")
                .submenu(
                    "Move to",
                    MenuList::builder()
                        .item("Personal")
                        .item_disabled("Team (disabled)")
                        .item("Shared")
                        .build(),
                )
                .item("Archive")
                .build(),
            Dropdown::builder()
                .item("Copy link")
                .submenu(
                    "Share with",
                    MenuList::builder().item("Editors").item("Viewers").build(),
                )
                .submenu_disabled("Restricted", MenuList::builder().item("Owner").build())
                .build(),
        ])
    }

    fn from_models(models: [Dropdown; 2]) -> Self {
        let mut ids = AppTree::new();
        let mut allocate = || {
            ids.push_custom(
                ids.root(),
                "dropdown-native-region",
                serde_json::json!({}),
                "",
            )
            .expect("region")
        };
        let mounts = models
            .into_iter()
            .map(|menu| {
                assert!(menu.len() <= 4, "bounded recipe: at most four rows");
                let trigger = allocate();
                let overlay = allocate();
                let rows = (0..menu.len()).map(|_| allocate()).collect();
                let submenus = (0..menu.len())
                    .map(|owner| {
                        let child = menu.submenu(owner)?;
                        assert!(child.len() <= 4, "bounded recipe: at most four rows");
                        Some(Popup {
                            node: allocate(),
                            rows: (0..child.len()).map(|_| allocate()).collect(),
                        })
                    })
                    .collect();
                Mount {
                    menu,
                    trigger,
                    overlay,
                    rows,
                    submenus,
                    binding: OverlayBinding::new(overlay, trigger),
                    visible: true,
                    panel: Rect::new(Point::new(0.0, 0.0), Size::new(0.0, 0.0)),
                }
            })
            .collect();
        let after = allocate();
        let mut recipe = Self {
            _ids: ids,
            mounts,
            router: InputRouter::new(),
            focus: None,
            after,
            hits: Vec::new(),
            viewport: Size::new(640.0, 360.0),
            cursor_valid: false,
            held: HashSet::new(),
            claimed: HashSet::new(),
            host_actions: 0,
            last_action: None,
        };
        recipe.scene(recipe.viewport);
        recipe
    }

    pub fn is_open(&self, mount: usize) -> bool {
        self.mounts[mount].menu.is_open()
    }
    pub fn selected(&self, mount: usize) -> Option<usize> {
        self.mounts[mount].menu.selected_index()
    }
    pub fn focus_is_trigger(&self, mount: usize) -> bool {
        self.focus == Some(self.mounts[mount].trigger)
    }
    pub fn gesture_owned(&self) -> bool {
        self.router.gesture_owned()
    }
    pub fn overlay_open(&self) -> bool {
        self.router.top_modal().is_some()
    }
    pub fn trigger_rect(&self, mount: usize) -> Option<Rect> {
        self.rect(self.mounts[mount].trigger)
    }
    pub fn row_rect(&self, mount: usize, row: usize) -> Option<Rect> {
        self.rect(self.mounts[mount].rows[row])
    }
    pub fn panel_rect(&self, mount: usize) -> Rect {
        self.mounts[mount].panel
    }
    pub fn active_submenu(&self, mount: usize) -> Option<usize> {
        self.mounts[mount].menu.active_submenu()
    }
    pub fn submenu_panel_rect(&self, mount: usize) -> Option<Rect> {
        self.rect(self.mounts[mount].active_popup()?.node)
    }
    pub fn submenu_row_rect(&self, mount: usize, row: usize) -> Option<Rect> {
        self.rect(*self.mounts[mount].active_popup()?.rows.get(row)?)
    }
    pub fn action_label(&self, action: Action) -> &str {
        let menu = &self.mounts[action.mount].menu;
        let items = match action.owner {
            Some(owner) => menu.submenu(owner).unwrap().items(),
            None => menu.items(),
        };
        items[action.index].label()
    }
    fn rect(&self, node: NodeId) -> Option<Rect> {
        self.hits.iter().find(|h| h.node == node).map(|h| h.rect)
    }

    /// Unmount/hide is explicit in this immediate-mode recipe. Remove this
    /// binding by identity and cancel the current gesture before dropping hits.
    /// A later mount requires a fresh press; queued releases cannot activate it.
    pub fn set_visible(&mut self, mount: usize, visible: bool) {
        if self.mounts[mount].visible == visible {
            return;
        }
        let m = &self.mounts[mount];
        if !visible && self.router.armed().is_some_and(|node| m.owns(node)) {
            self.cancel_pointer();
        }
        let m = &mut self.mounts[mount];
        m.menu.close();
        m.binding.sync_after_close(&mut self.router);
        if self.focus.is_some_and(|node| m.owns(node)) {
            self.focus = None;
        }
        m.visible = visible;
        self.scene(self.viewport);
    }

    pub fn cancel_pointer(&mut self) {
        self.cursor_valid = false;
        self.router.route_cursor_left();
    }

    /// OS blur cancels presses and closes via the router's focus-loss contract.
    pub fn focus_lost(&mut self) {
        self.cursor_valid = false;
        self.router.route_focus_lost();
        self.sync_dismissals();
        self.focus = None;
        // Releases may land in another application. A non-repeat press after
        // blur starts a new gesture; repeats remain non-fresh. Keep claimed
        // verdicts until release or a fresh press, as the router does.
        self.held.clear();
    }

    fn sync_dismissals(&mut self) {
        for m in &mut self.mounts {
            if let Some(dismissal) = m.binding.sync_after_route(&mut self.router) {
                m.menu.close();
                self.focus = dismissal.refocus;
            }
        }
    }

    pub fn pointer_move(&mut self, point: Point) -> RouteOutcome {
        self.cursor_valid = true;
        let outcome = self
            .router
            .route_cursor_moved(point.x as f64, point.y as f64);
        if let Some(m) = self
            .mounts
            .iter_mut()
            .find(|m| self.router.top_modal() == Some(m.overlay))
        {
            // Resolve hits in paint order, including disabled rows and the
            // child panel's padding. Hover only within the active level.
            if let Some(row) = mikui_graphics::pointer::hit_test(&self.hits, point)
                .and_then(|hit| m.row_at(hit.node))
                .filter(|row| row.owner == m.menu.active_submenu())
            {
                if m.select_row(row) {
                    self.focus = Some(m.focus_selected(&mut self.router));
                }
            }
        }
        outcome
    }

    pub fn pointer(&mut self, down: bool) -> (bool, Option<Action>) {
        if down && !self.cursor_valid {
            return (self.router.gesture_owned() || self.overlay_open(), None);
        }
        let outcome = self.router.route_pointer_input(down, &self.hits, 1.0);
        self.sync_dismissals();
        let action = outcome.click.and_then(|hit| self.activate(hit.node));
        (outcome.routed.is_consumed(), action)
    }

    fn activate(&mut self, node: NodeId) -> Option<Action> {
        for (i, m) in self.mounts.iter_mut().enumerate() {
            if !m.visible {
                continue;
            }
            if node == m.trigger && self.router.top_modal().is_none() {
                m.menu.open();
                m.sync_overlay(&mut self.router);
                self.focus = Some(m.focus_selected(&mut self.router));
                return None;
            }
            if m.menu.is_open() && self.router.top_modal() == Some(m.overlay) {
                if let Some(row) = m.row_at(node) {
                    if !m.select_row(row) {
                        return None;
                    }
                    // Clicking the already-open branch never confirms its
                    // currently highlighted child.
                    if row.owner.is_none() && m.menu.active_submenu() == Some(row.index) {
                        self.focus = Some(m.focus_selected(&mut self.router));
                        return None;
                    }
                    return Self::menu_key(m, i, Key::Enter, &mut self.router, &mut self.focus);
                }
            }
        }
        if node == self.after {
            self.focus = Some(node);
            self.host_actions += 1;
        }
        None
    }

    fn menu_key(
        m: &mut Mount,
        mount: usize,
        key: Key,
        router: &mut InputRouter,
        focus: &mut Option<NodeId>,
    ) -> Option<Action> {
        let selected = m.selected_row();
        let activation = key.is_activation();
        let child = m.menu.active_submenu();
        if let Some(trigger) = m.binding.confirm_key(router, &mut m.menu, key) {
            *focus = Some(trigger);
            return selected.filter(|_| activation).map(|row| Action {
                mount,
                owner: row.owner,
                index: row.index,
            });
        }
        if m.menu.active_submenu() != child {
            m.sync_overlay(router);
        }
        *focus = Some(m.focus_selected(router));
        None
    }

    /// Physical identity is distinct from logical menu content. Router verdicts
    /// own repeats/releases. The host additionally owns closed-trigger keys,
    /// which InputRouter deliberately leaves to the host's normal focus policy.
    pub fn key(
        &mut self,
        physical: RouterKey,
        logical: Option<Key>,
        down: bool,
        repeat: bool,
        shift: bool,
    ) -> (bool, Option<Action>) {
        self.router.route_modifiers_changed(shift);
        let fresh = down && !repeat && self.held.insert(physical.clone());
        if fresh {
            self.claimed.remove(&physical);
        }
        // Escape and Tab have router-level effects. Replay the verdict for
        // duplicate presses, including repeats whose initial press was lost.
        if down && !fresh && matches!(physical, RouterKey::Escape | RouterKey::Tab) {
            return (self.claimed.contains(&physical), None);
        }
        let was_open = self.router.top_modal();
        let outcome = self
            .router
            .route_keyboard(physical.clone(), down, repeat, &self.hits);
        self.sync_dismissals();
        let mut action = None;
        let mut consumed = outcome.routed.is_consumed() || self.claimed.contains(&physical);
        if down && physical == RouterKey::Tab && fresh {
            if was_open.is_none() || self.router.top_modal().is_none() {
                let mut order: Vec<_> = self
                    .mounts
                    .iter()
                    .filter(|m| m.visible && self.hits.iter().any(|h| h.node == m.trigger))
                    .map(|m| m.trigger)
                    .collect();
                if !self.hits.is_empty() {
                    order.push(self.after);
                }
                if !order.is_empty() {
                    let next = match self
                        .focus
                        .and_then(|f| order.iter().position(|id| *id == f))
                    {
                        Some(i) if shift => (i + order.len() - 1) % order.len(),
                        Some(i) => (i + 1) % order.len(),
                        None if shift => order.len() - 1,
                        None => 0,
                    };
                    self.focus = Some(order[next]);
                    consumed = true;
                }
            } else if let Some(node) = self.router.trapped_focus_node() {
                self.focus = Some(node);
                if let Some(m) = self.mounts.iter_mut().find(|m| was_open == Some(m.overlay)) {
                    if let Some(row) = m.row_at(node) {
                        if row.owner.is_none() && m.menu.active_submenu().is_some() {
                            m.menu.close_submenu();
                            m.sync_overlay(&mut self.router);
                        }
                        m.select_row(row);
                    }
                }
            }
        } else if down && physical != RouterKey::Tab {
            if let Some(top) = was_open.filter(|top| self.router.top_modal() == Some(*top)) {
                let key = if physical == RouterKey::Escape {
                    Some(Key::Escape)
                } else {
                    logical.filter(|key| fresh || matches!(key, Key::Up | Key::Down))
                };
                if let Some(key) = key {
                    if let Some((i, m)) = self
                        .mounts
                        .iter_mut()
                        .enumerate()
                        .find(|(_, m)| m.overlay == top)
                    {
                        action = Self::menu_key(m, i, key, &mut self.router, &mut self.focus);
                    }
                }
            } else if was_open.is_none()
                && physical != RouterKey::Escape
                && fresh
                && matches!(logical, Some(Key::Enter | Key::Space | Key::Down))
            {
                if let Some(node) = self
                    .focus
                    .filter(|id| self.hits.iter().any(|h| h.node == *id))
                {
                    if logical.as_ref().is_some_and(Key::is_activation)
                        || (logical == Some(Key::Down)
                            && self.mounts.iter().any(|m| m.trigger == node))
                    {
                        action = self.activate(node);
                        consumed = true;
                    }
                }
            }
        }
        if down && consumed {
            self.claimed.insert(physical.clone());
        }
        if !down {
            self.held.remove(&physical);
            self.claimed.remove(&physical);
        }
        (consumed, action)
    }

    pub fn scene(&mut self, viewport: Size) -> Scene {
        if self.viewport != viewport {
            self.cancel_pointer();
        }
        self.viewport = viewport;
        self.hits.clear();
        let mut scene = Scene::new(viewport);
        let theme = WgpuTheme::dark();
        scene.quad(Quad {
            rect: Rect::new(Point::new(0.0, 0.0), viewport),
            fill: theme.tokens.surface,
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
        // A bounded recipe: no clipped/invisible controls remain interactive.
        if viewport.width < 560.0 || viewport.height < 260.0 {
            self.focus_lost();
            return scene;
        }
        label(
            &mut scene,
            Rect::new(Point::new(24.0, 20.0), Size::new(580.0, 28.0)),
            "Native Dropdown",
            theme.title_style(),
        );
        label(
            &mut scene,
            Rect::new(Point::new(24.0, 52.0), Size::new(590.0, 24.0)),
            "Tab to Actions. Use arrows to navigate and Enter to choose.",
            theme.body_style(),
        );
        if let Some(action) = self.last_action {
            let text = format!("Last action: {}", self.action_label(action));
            label(
                &mut scene,
                Rect::new(Point::new(24.0, 100.0), Size::new(500.0, 24.0)),
                &text,
                theme.body_style(),
            );
        }
        for (i, m) in self.mounts.iter_mut().enumerate() {
            if !m.visible {
                continue;
            }
            let rect = Rect::new(
                Point::new(32.0 + i as f32 * 270.0, viewport.height * 0.5),
                Size::new(208.0, 40.0),
            );
            let regions = button(
                &mut scene,
                rect,
                if i == 0 { "Actions A" } else { "Actions B" },
                ButtonVariant::Outline,
                ButtonSize::Default,
                ButtonState::Idle,
                false,
                self.focus == Some(m.trigger),
                &theme,
                false,
            );
            self.hits
                .push(hit(m.trigger, regions.hit_rect.unwrap(), false));
            let padding = theme.panel_compact().padding;
            let row_height = theme.body_style().line_height_px + 8.0;
            m.panel = popover_rect(
                rect,
                Size::new(
                    224.0,
                    row_height * m.menu.len().max(1) as f32 + padding.top + padding.bottom,
                ),
                Side::Bottom,
                6.0,
                viewport,
            );
        }
        let rect = Rect::new(
            Point::new(viewport.width - 240.0, viewport.height - 60.0),
            Size::new(208.0, 40.0),
        );
        let regions = button(
            &mut scene,
            rect,
            &format!("Host action: {}", self.host_actions),
            ButtonVariant::Outline,
            ButtonSize::Default,
            ButtonState::Idle,
            false,
            self.focus == Some(self.after),
            &theme,
            false,
        );
        self.hits
            .push(hit(self.after, regions.hit_rect.unwrap(), false));
        // Floating panels are painted last; following host content stays put.
        for m in &mut self.mounts {
            if !m.visible || !m.menu.is_open() {
                continue;
            }
            let start = self.hits.len();
            paint_menu(
                &mut scene,
                &mut self.hits,
                m.panel,
                m.menu.items(),
                &m.rows,
                m.menu.selected_index(),
                &theme,
            );
            for (index, row) in self.hits[start..].iter().enumerate() {
                if m.submenus[index].is_some() {
                    let mut style = theme.body_style();
                    style.color = if row.disabled {
                        theme.tokens.muted_foreground.with_alpha(0.5)
                    } else if m.menu.is_selected(index) {
                        theme.tokens.accent_foreground
                    } else {
                        style.color
                    };
                    label(
                        &mut scene,
                        Rect::new(
                            Point::new(
                                row.rect.origin.x + row.rect.size.width - 22.0,
                                row.rect.origin.y + 4.0,
                            ),
                            Size::new(14.0, style.line_height_px),
                        ),
                        ">",
                        style,
                    );
                }
            }
            if let Some(owner) = m.menu.active_submenu() {
                let popup = m.active_popup().unwrap();
                let child = m.menu.submenu(owner).unwrap();
                let row = self.hits[start + owner].rect;
                let anchor = Rect::new(
                    Point::new(m.panel.origin.x, row.origin.y),
                    Size::new(m.panel.size.width, row.size.height),
                );
                let padding = theme.panel_compact().padding;
                let row_height = theme.body_style().line_height_px + 8.0;
                let panel = popover_rect(
                    anchor,
                    Size::new(
                        m.panel.size.width,
                        row_height * child.len().max(1) as f32 + padding.top + padding.bottom,
                    ),
                    Side::Right,
                    4.0,
                    viewport,
                );
                let mut child_hits = vec![hit(popup.node, panel, true)];
                paint_menu(
                    &mut scene,
                    &mut child_hits,
                    panel,
                    child.items(),
                    &popup.rows,
                    child.selected_index(),
                    &theme,
                );
                // Match DOM Tab order: the visible child follows its owner.
                self.hits
                    .splice(start + owner + 1..start + owner + 1, child_hits);
            }
            m.sync_overlay(&mut self.router);
        }
        scene
    }
}

fn paint_menu(
    scene: &mut Scene,
    hits: &mut Vec<HitTestEntry>,
    panel: Rect,
    items: &[MenuListItem],
    nodes: &[NodeId],
    selected: Option<usize>,
    theme: &WgpuTheme,
) {
    let rows: Vec<_> = items
        .iter()
        .enumerate()
        .map(|(i, item)| MenuRow {
            label: item.label(),
            disabled: item.is_disabled(),
            highlighted: selected == Some(i),
            committed: false,
        })
        .collect();
    let body = menu_rows(scene, panel, None, &rows, theme);
    let row_height = theme.body_style().line_height_px + 8.0;
    for (i, (&node, row)) in nodes.iter().zip(&rows).enumerate() {
        hits.push(hit(
            node,
            Rect::new(
                Point::new(body.origin.x, body.origin.y + i as f32 * row_height),
                Size::new(body.size.width, row_height),
            ),
            row.disabled,
        ));
    }
    if rows.is_empty() {
        label(scene, body, "No actions", theme.body_style());
    }
}

fn hit(node: NodeId, rect: Rect, disabled: bool) -> HitTestEntry {
    HitTestEntry {
        node,
        rect,
        action: None,
        disabled,
        corner_radii: CornerRadii::all(4.0),
        clip_rect: None,
        rounded_clip: None,
        value_rect: None,
        transform: None,
    }
}

#[cfg(test)]
mod tests;
