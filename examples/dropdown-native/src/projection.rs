use std::collections::HashSet;

use mikui_core::{headless::Dropdown, input::Key, overlay::Side};
use mikui_runtime::{AppTree, NodeId};
use mikui_wgpu::{
    components::{button, label, menu_rows, popover_rect, MenuRow, OverlayBinding},
    input_router::{InputRouter, RouteOutcome, RouterKey},
    walker::HitTestEntry,
    ButtonSize, ButtonState, ButtonVariant, CornerRadii, Point, Quad, Rect, Scene, Size, WgpuTheme,
};

/// Dispatch only after dropping the recipe's mutable borrow. No user callback
/// runs while a Dropdown or the shared router is mutably borrowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Action {
    pub mount: usize,
    pub index: usize,
}

struct Mount {
    menu: Dropdown,
    trigger: NodeId,
    overlay: NodeId,
    rows: Vec<NodeId>,
    binding: OverlayBinding,
    visible: bool,
    panel: Rect,
}

impl Mount {
    fn focus_selected(&self, router: &mut InputRouter) -> NodeId {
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
/// At most four rows per mount; intentionally no scrolling or submenus.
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
        let mounts = items
            .into_iter()
            .map(|items| {
                assert!(items.len() <= 4, "bounded recipe: at most four rows");
                let trigger = allocate();
                let overlay = allocate();
                let mut builder = Dropdown::builder();
                let mut rows = Vec::new();
                for (label, disabled) in items {
                    builder = if disabled {
                        builder.item_disabled(label)
                    } else {
                        builder.item(label)
                    };
                    rows.push(allocate());
                }
                Mount {
                    menu: builder.build(),
                    trigger,
                    overlay,
                    rows,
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
        if !visible
            && self
                .router
                .armed()
                .is_some_and(|node| node == m.trigger || m.rows.contains(&node))
        {
            self.cancel_pointer();
        }
        let m = &mut self.mounts[mount];
        m.menu.close();
        m.binding.sync_after_close(&mut self.router);
        if self
            .focus
            .is_some_and(|node| node == m.trigger || node == m.overlay || m.rows.contains(&node))
        {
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
        self.router
            .route_cursor_moved(point.x as f64, point.y as f64)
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
                m.binding.open(&mut self.router, m.panel, m.rows.clone());
                self.focus = Some(m.focus_selected(&mut self.router));
                return None;
            }
            if m.menu.is_open() && self.router.top_modal() == Some(m.overlay) {
                if let Some(row) = m.rows.iter().position(|id| *id == node) {
                    if m.menu.is_item_disabled(row) {
                        return None;
                    }
                    // Dropdown intentionally exposes navigation, not a second
                    // pointer-only selection model. Walk its enabled rows.
                    for _ in 0..m.menu.len() {
                        if m.menu.selected_index() == Some(row) {
                            break;
                        }
                        m.menu.move_down();
                    }
                    m.menu.confirm();
                    self.focus = m.binding.sync_after_close(&mut self.router);
                    return Some(Action {
                        mount: i,
                        index: row,
                    });
                }
            }
        }
        if node == self.after {
            self.focus = Some(node);
            self.host_actions += 1;
        }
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
                for m in &mut self.mounts {
                    if let Some(row) = m.rows.iter().position(|id| *id == node) {
                        for _ in 0..m.menu.len() {
                            if m.menu.selected_index() == Some(row) {
                                break;
                            }
                            m.menu.move_down();
                        }
                    }
                }
            }
        } else if down && physical != RouterKey::Escape && physical != RouterKey::Tab {
            if let Some(top) = was_open.filter(|top| self.router.top_modal() == Some(*top)) {
                if let Some(key) = logical.filter(|key| fresh || matches!(key, Key::Up | Key::Down))
                {
                    for (i, m) in self.mounts.iter_mut().enumerate() {
                        if m.overlay != top {
                            continue;
                        }
                        let selected = m.menu.selected_index();
                        if let Some(focus) =
                            m.binding
                                .confirm_key(&mut self.router, &mut m.menu, key.clone())
                        {
                            self.focus = Some(focus);
                            action = selected.map(|index| Action { mount: i, index });
                        } else if m.menu.is_open() {
                            self.focus = Some(m.focus_selected(&mut self.router));
                        }
                    }
                }
            } else if was_open.is_none()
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
            "Native Dropdown / one level",
            theme.title_style(),
        );
        label(
            &mut scene,
            Rect::new(Point::new(24.0, 52.0), Size::new(590.0, 24.0)),
            "Tab to Actions; Enter / Space / arrows; Escape or outside to dismiss",
            theme.body_style(),
        );
        if let Some(action) = self.last_action {
            let text = format!(
                "Last action: {}",
                self.mounts[action.mount].menu.items()[action.index].label()
            );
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
            let rows: Vec<_> = m
                .menu
                .items()
                .iter()
                .enumerate()
                .map(|(i, item)| MenuRow {
                    label: item.label(),
                    disabled: item.is_disabled(),
                    highlighted: m.menu.is_selected(i),
                    committed: false,
                })
                .collect();
            let body = menu_rows(&mut scene, m.panel, None, &rows, &theme);
            let row_height = theme.body_style().line_height_px + 8.0;
            for (i, row) in rows.iter().enumerate() {
                self.hits.push(hit(
                    m.rows[i],
                    Rect::new(
                        Point::new(body.origin.x, body.origin.y + i as f32 * row_height),
                        Size::new(body.size.width, row_height),
                    ),
                    row.disabled,
                ));
            }
            if rows.is_empty() {
                label(
                    &mut scene,
                    m.panel.inset(theme.panel_compact().padding),
                    "No actions",
                    theme.body_style(),
                );
            }
            m.binding.open(&mut self.router, m.panel, m.rows.clone());
        }
        scene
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
    }
}

#[cfg(test)]
mod tests;
