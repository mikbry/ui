//! Bounded standalone projection: shared DatePicker/Calendar policy, existing
//! InputRouter/OverlayStack ownership, and the normal WGPU Calendar painter.
use mikui_core::headless::{
    Calendar, CalendarDate, CalendarRange, CalendarState, DatePicker, Focusable, HeadlessComponent,
};
use mikui_graphics::{
    components::{
        button, calendar, label, popover, popover_rect, CalendarControl, CalendarRegions,
        OverlayBinding,
    },
    input_router::{InputRouter, RouterKey},
    walker::HitTestEntry,
    ButtonSize, ButtonState, ButtonVariant, CornerRadii, Point, Quad, Rect, Scene, Size, WgpuApp,
    WgpuTheme,
};
use mikui_runtime::{AppTree, NodeId};
use std::collections::HashSet;

pub const VIEWPORT: Size = Size::new(800.0, 620.0);
const PANEL: Size = Size::new(360.0, 436.0);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    pub mount: usize,
    pub value: Option<CalendarDate>,
}
struct Mount {
    picker: DatePicker,
    calendar: Calendar,
    trigger: NodeId,
    trigger_visual: Option<Rect>,
    overlay: NodeId,
    previous: NodeId,
    next: NodeId,
    clear: NodeId,
    days: Vec<NodeId>,
    binding: OverlayBinding,
    visible: bool,
    panel: Rect,
    regions: Option<CalendarRegions>,
}
impl Mount {
    fn day(&self) -> NodeId {
        self.days[usize::from(self.calendar.state().active.day() - 1)]
    }
    fn owns(&self, node: NodeId) -> bool {
        node == self.overlay
            || node == self.previous
            || node == self.next
            || node == self.clear
            || self.days.contains(&node)
    }
    fn navigation_disabled(&self, node: Option<NodeId>) -> bool {
        (node == Some(self.previous) && !self.calendar.can_previous())
            || (node == Some(self.next) && !self.calendar.can_next())
    }
    fn owned(&self) -> Vec<NodeId> {
        let mut ids = vec![self.previous, self.day(), self.next, self.clear];
        ids.extend(self.days.iter().copied().filter(|id| *id != self.day()));
        ids
    }
    fn refresh(&self, router: &mut InputRouter) {
        let rect = mikui_core::geometry::Rect::new(
            mikui_core::geometry::Point::new(self.panel.origin.x, self.panel.origin.y),
            mikui_core::geometry::Size::new(self.panel.size.width, self.panel.size.height),
        );
        let entry = self
            .picker
            .entry(self.overlay, Some(self.trigger), rect, self.owned());
        router.push_overlay_with_trigger(
            entry.node,
            self.panel,
            entry.owned,
            entry.dismiss,
            self.trigger,
        );
    }
}

/// Two independent single-month popups and one following host control. All IDs
/// live in one retained arena. No editable text, locale, clock or scrolling.
/// Call scene after every input/structural update; callbacks run on returned data.
pub struct Recipe {
    _ids: AppTree,
    mounts: Vec<Mount>,
    router: InputRouter,
    focus: Option<NodeId>,
    after: NodeId,
    viewport: Size,
    hits: Vec<HitTestEntry>,
    cursor_valid: bool,
    held: HashSet<RouterKey>,
    claimed: HashSet<RouterKey>,
    pub host_actions: usize,
}
impl Default for Recipe {
    fn default() -> Self {
        let mut ids = AppTree::new();
        let mut allocate = || {
            ids.push_custom(ids.root(), "date-picker-region", serde_json::json!({}), "")
                .unwrap()
        };
        let mounts = (0..2)
            .map(|_| {
                let trigger = allocate();
                let overlay = allocate();
                Mount {
                    picker: DatePicker::new(),
                    calendar: Calendar::new(
                        date(1, 31),
                        CalendarRange::new(date(1, 15), date(3, 3)).unwrap(),
                    ),
                    trigger,
                    trigger_visual: None,
                    overlay,
                    previous: allocate(),
                    next: allocate(),
                    clear: allocate(),
                    days: (0..31).map(|_| allocate()).collect(),
                    binding: OverlayBinding::new(overlay, trigger),
                    visible: true,
                    panel: Rect::new(Point::new(0.0, 0.0), PANEL),
                    regions: None,
                }
            })
            .collect();
        let after = allocate();
        let mut r = Self {
            _ids: ids,
            mounts,
            router: InputRouter::new(),
            focus: None,
            after,
            viewport: VIEWPORT,
            hits: Vec::new(),
            cursor_valid: false,
            held: HashSet::new(),
            claimed: HashSet::new(),
            host_actions: 0,
        };
        r.scene(VIEWPORT);
        r
    }
}
fn date(month: u8, day: u8) -> CalendarDate {
    CalendarDate::new(2024, month, day).unwrap()
}
impl Recipe {
    pub fn state(&self, mount: usize) -> CalendarState {
        *self.mounts[mount].calendar.state()
    }
    pub fn is_open(&self, mount: usize) -> bool {
        self.mounts[mount].picker.is_open()
    }
    pub fn focus_is_trigger(&self, mount: usize) -> bool {
        self.focus == Some(self.mounts[mount].trigger)
    }
    pub fn focus_is_after(&self) -> bool {
        self.focus == Some(self.after)
    }
    pub fn gesture_owned(&self) -> bool {
        self.router.gesture_owned()
    }
    pub fn panel_rect(&self, mount: usize) -> Rect {
        self.mounts[mount].panel
    }
    pub fn regions(&self, mount: usize) -> Option<&CalendarRegions> {
        self.mounts[mount].regions.as_ref()
    }
    pub fn trigger_rect(&self, mount: usize) -> Option<Rect> {
        self.rect(self.mounts[mount].trigger)
    }
    pub fn trigger_visual_rect(&self, mount: usize) -> Option<Rect> {
        self.mounts[mount].trigger_visual
    }
    pub fn clear_rect(&self, mount: usize) -> Option<Rect> {
        self.rect(self.mounts[mount].clear)
    }
    fn rect(&self, node: NodeId) -> Option<Rect> {
        self.hits
            .iter()
            .find(|h| h.node == node && !h.disabled)
            .map(|h| h.rect)
    }
    fn set_focus(&mut self, node: Option<NodeId>) {
        self.focus = node.filter(|n| self.rect(*n).is_some());
        self.router.notify_focus_moved(self.focus);
        self.sync_day_focus();
    }
    fn sync_day_focus(&mut self) {
        let top = self.router.top_modal();
        for m in &mut self.mounts {
            m.calendar.blur();
            if m.picker.is_open() && top == Some(m.overlay) && self.focus == Some(m.day()) {
                m.calendar.focus();
            }
        }
    }
    fn restore_focus(&mut self, target: Option<NodeId>) {
        let target = if let Some(m) = self
            .mounts
            .iter()
            .find(|m| Some(m.overlay) == self.router.top_modal())
        {
            target.filter(|n| m.owns(*n)).or(Some(m.day()))
        } else if self.router.top_modal().is_some() {
            self.router.trapped_focus_node()
        } else {
            target
        };
        self.set_focus(target);
    }
    fn sync_dismissals(&mut self) {
        let mut destination = None;
        for m in &mut self.mounts {
            if let Some(d) = m.binding.sync_after_route(&mut self.router) {
                m.picker.close(&mut m.calendar);
                m.regions = None;
                destination = Some(d.refocus);
            }
        }
        if let Some(node) = destination {
            self.restore_focus(node);
        } else if self.router.trapped_focus_node().is_none()
            && self
                .mounts
                .iter()
                .any(|m| Some(m.overlay) == self.router.top_modal())
        {
            // A foreign top entry may have dismissed itself this event.
            // Resume the surviving picker at its live day without replaying
            // that event into it or losing the next Tab's starting position.
            self.restore_focus(self.focus);
        }
        self.sync_day_focus();
    }
    fn close(&mut self, i: usize) {
        let m = &mut self.mounts[i];
        m.picker.close(&mut m.calendar);
        m.regions = None;
        let was_top = self.router.top_modal() == Some(m.overlay);
        let target = m.binding.sync_after_close(&mut self.router);
        if was_top {
            self.restore_focus(target);
        }
        self.sync_day_focus();
    }
    /// Programmatic opening supports covered-owner tests and embedding. Input
    /// activation only opens when no other entry owns the event.
    pub fn open(&mut self, i: usize) -> bool {
        if self.trigger_rect(i).is_none() {
            return false;
        }
        let m = &mut self.mounts[i];
        if !m.picker.open(&mut m.calendar) {
            return false;
        }
        m.refresh(&mut self.router);
        // Paint first so the roving target is a live hit identity.
        self.scene(self.viewport);
        self.set_focus(Some(self.mounts[i].day()));
        true
    }
    pub fn set_visible(&mut self, i: usize, visible: bool) {
        if self.mounts[i].visible == visible {
            return;
        }
        self.cancel_mount_pointer(i);
        self.close(i);
        let m = &mut self.mounts[i];
        m.visible = visible;
        if !visible && self.focus.is_some_and(|n| n == m.trigger || m.owns(n)) {
            self.focus = None;
        }
        self.scene(self.viewport);
    }
    pub fn set_disabled(&mut self, i: usize, disabled: bool) {
        self.cancel_mount_pointer(i);
        let m = &mut self.mounts[i];
        m.picker.set_disabled(&mut m.calendar, disabled);
        if disabled {
            self.close(i);
        }
        self.scene(self.viewport);
    }
    pub fn set_range(&mut self, i: usize, range: CalendarRange) -> Option<Change> {
        self.cancel_mount_pointer(i);
        let m = &mut self.mounts[i];
        let before = m.calendar.selected();
        let day_focused = self.focus == Some(m.day());
        m.calendar.set_range(range);
        if day_focused || m.navigation_disabled(self.focus) {
            self.focus = Some(m.day());
        }
        let change = (before != m.calendar.selected()).then_some(Change {
            mount: i,
            value: m.calendar.selected(),
        });
        self.scene(self.viewport);
        self.set_focus(self.focus);
        change
    }
    pub fn select(&mut self, i: usize, value: Option<CalendarDate>) -> Option<Change> {
        let m = &mut self.mounts[i];
        let before = m.calendar.selected();
        let accepted = match value {
            Some(d) => m.picker.select(&mut m.calendar, d),
            None => m.picker.clear(&mut m.calendar),
        };
        if !accepted {
            return None;
        }
        let change = (before != m.calendar.selected()).then_some(Change {
            mount: i,
            value: m.calendar.selected(),
        });
        self.cancel_mount_pointer(i);
        self.close(i);
        change
    }
    fn cancel_mount_pointer(&mut self, i: usize) {
        let m = &self.mounts[i];
        if self
            .router
            .armed()
            .is_some_and(|n| n == m.trigger || m.owns(n))
        {
            self.cancel_pointer();
        }
    }
    // Insufficient space suspends this owner without inventing an OS blur:
    // pointer ownership and held-key verdicts last until the matching release.
    fn suspend(&mut self) {
        self.cancel_pointer();
        for m in &mut self.mounts {
            m.picker.close(&mut m.calendar);
            m.binding.sync_after_close(&mut self.router);
            m.regions = None;
        }
        self.focus = None;
    }
    pub fn cancel_pointer(&mut self) {
        self.cursor_valid = false;
        self.router.route_cursor_left();
    }
    pub fn focus_lost(&mut self) {
        self.cursor_valid = false;
        self.router.route_focus_lost();
        self.sync_dismissals();
        self.set_focus(None);
        self.held.clear();
    }
    pub fn pointer_move(&mut self, p: Point) {
        self.cursor_valid = true;
        self.router.route_cursor_moved(p.x as f64, p.y as f64);
    }
    pub fn pointer(&mut self, down: bool) -> (bool, Option<Change>) {
        if down && !self.cursor_valid {
            return (
                self.gesture_owned() || self.router.top_modal().is_some(),
                None,
            );
        }
        let result = self.router.route_pointer_input(down, &self.hits, 1.0);
        self.sync_dismissals();
        if down {
            if let Some(node) = self.router.armed() {
                for m in &mut self.mounts {
                    if let Some(day) = m.days.iter().position(|id| *id == node) {
                        if m.picker.is_open() {
                            m.calendar.focus_date(
                                CalendarDate::new(
                                    m.calendar.state().month.year(),
                                    m.calendar.state().month.month(),
                                    day as u8 + 1,
                                )
                                .unwrap(),
                            );
                        }
                    }
                }
                self.set_focus(Some(node));
            }
        }
        let change = result.click.and_then(|h| self.activate(h.node));
        (result.routed.is_consumed(), change)
    }
    fn activate(&mut self, node: NodeId) -> Option<Change> {
        for i in 0..self.mounts.len() {
            let m = &self.mounts[i];
            if !m.visible || m.calendar.is_disabled() {
                continue;
            }
            if node == m.trigger && self.router.top_modal().is_none() {
                self.open(i);
                return None;
            }
            if !m.picker.is_open() || self.router.top_modal() != Some(m.overlay) {
                continue;
            }
            if node == m.clear {
                return self.select(i, None);
            }
            if let Some(day) = m.days.iter().position(|id| *id == node) {
                let month = m.calendar.state().month;
                return self.select(
                    i,
                    CalendarDate::new(month.year(), month.month(), day as u8 + 1),
                );
            }
            let m = &mut self.mounts[i];
            if node == m.previous {
                m.calendar.previous();
            }
            if node == m.next {
                m.calendar.next();
            }
            if node == m.previous || node == m.next {
                let target = if m.navigation_disabled(self.focus) {
                    Some(m.day())
                } else {
                    self.focus
                };
                self.focus = target;
                self.scene(self.viewport);
                self.set_focus(target);
                return None;
            }
        }
        if node == self.after && self.router.top_modal().is_none() {
            self.set_focus(Some(node));
            self.host_actions += 1;
        }
        None
    }
    /// Physical identity owns repeat/release; logical navigation is supplied
    /// only for unmodified input by the host. Enter/Space activate on a fresh
    /// down, with the same router capture lifetime as other native recipes.
    pub fn key(
        &mut self,
        physical: RouterKey,
        logical: Option<&str>,
        down: bool,
        repeat: bool,
        shift: bool,
    ) -> (bool, Option<Change>) {
        self.router.route_modifiers_changed(shift);
        let fresh = down && !repeat && self.held.insert(physical.clone());
        if fresh {
            self.claimed.remove(&physical);
        }
        let was_top = self.router.top_modal();
        // Only the active date participates in Tab. All enabled dates still
        // participate in pointer hit testing and overlay subtree ownership.
        let keyboard_hits: Vec<_> = self
            .hits
            .iter()
            .filter(|h| {
                !self
                    .mounts
                    .iter()
                    .any(|m| m.days.contains(&h.node) && h.node != m.day())
            })
            .cloned()
            .collect();
        let result = self
            .router
            .route_keyboard(physical.clone(), down, repeat, &keyboard_hits);
        self.sync_dismissals();
        let mut consumed = result.routed.is_consumed() || self.claimed.contains(&physical);
        let mut change = None;
        if down && physical == RouterKey::Tab && fresh {
            if self.router.top_modal().is_none() {
                let mut order: Vec<_> = self
                    .mounts
                    .iter()
                    .filter(|m| self.rect(m.trigger).is_some())
                    .map(|m| m.trigger)
                    .collect();
                if self.rect(self.after).is_some() {
                    order.push(self.after);
                }
                if !order.is_empty() {
                    let next = match self.focus.and_then(|f| order.iter().position(|n| *n == f)) {
                        Some(i) if shift => (i + order.len() - 1) % order.len(),
                        Some(i) => (i + 1) % order.len(),
                        None if shift => order.len() - 1,
                        None => 0,
                    };
                    self.set_focus(Some(order[next]));
                    consumed = true;
                }
            } else if let Some(node) = self.router.trapped_focus_node() {
                self.set_focus(Some(node));
            }
        } else if down && physical != RouterKey::Escape && physical != RouterKey::Tab && !shift {
            if was_top.is_some() && self.router.top_modal() == was_top {
                if let Some(i) = self.mounts.iter().position(|m| Some(m.overlay) == was_top) {
                    if let Some(key) = logical {
                        if fresh && matches!(key, "Enter" | " ") {
                            if let Some(node) = self.focus {
                                change = self.activate(node);
                            }
                        } else if !matches!(key, "Enter" | " ")
                            && self.focus == Some(self.mounts[i].day())
                        {
                            self.cancel_pointer();
                            consumed |= self.mounts[i].calendar.navigation_key(key);
                            self.focus = Some(self.mounts[i].day());
                            self.scene(self.viewport);
                            self.set_focus(Some(self.mounts[i].day()));
                        }
                    }
                }
            } else if was_top.is_none()
                && fresh
                && matches!(logical, Some("Enter" | " " | "ArrowDown"))
            {
                if let Some(node) = self.focus.filter(|n| self.rect(*n).is_some()) {
                    if logical != Some("ArrowDown") || self.mounts.iter().any(|m| m.trigger == node)
                    {
                        change = self.activate(node);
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
        (consumed, change)
    }
    pub fn scene(&mut self, viewport: Size) -> Scene {
        if self.viewport != viewport {
            self.cancel_pointer();
        }
        self.viewport = viewport;
        self.hits.clear();
        for m in &mut self.mounts {
            m.regions = None;
            m.trigger_visual = None;
        }
        let mut scene = Scene::new(viewport);
        let theme = WgpuTheme::dark();
        if ![viewport.width, viewport.height]
            .iter()
            .all(|n| n.is_finite() && *n > 0.0)
        {
            self.suspend();
            return scene;
        }
        scene.quad(Quad {
            rect: Rect::new(Point::new(0.0, 0.0), viewport),
            fill: theme.tokens.surface.with_alpha(1.0),
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
        if viewport.width < 760.0 || viewport.height < 560.0 {
            self.suspend();
            return scene;
        }
        label(
            &mut scene,
            Rect::new(Point::new(24.0, 20.0), Size::new(720.0, 28.0)),
            "Date Picker / Gregorian single date",
            theme.title_style(),
        );
        label(
            &mut scene,
            Rect::new(Point::new(24.0, 52.0), Size::new(720.0, 28.0)),
            "Tab; Enter / Space / Down to open; Escape or outside to dismiss",
            theme.body_style(),
        );
        for (i, m) in self.mounts.iter_mut().enumerate() {
            if !m.visible {
                continue;
            }
            let rect = Rect::new(
                Point::new(32.0 + i as f32 * 380.0, viewport.height - 88.0),
                Size::new(280.0, 40.0),
            );
            let text = m
                .calendar
                .selected()
                .map_or_else(|| format!("Choose date {}", i + 1), |d| d.to_string());
            let b = button(
                &mut scene,
                rect,
                &text,
                ButtonVariant::Outline,
                ButtonSize::Default,
                ButtonState::Idle,
                m.calendar.is_disabled(),
                self.focus == Some(m.trigger),
                &theme,
                false,
            );
            m.trigger_visual = Some(b.visual_rect);
            self.hits.push(hit(
                m.trigger,
                b.hit_rect.unwrap_or(b.visual_rect),
                b.hit_rect.is_none(),
            ));
            m.panel = popover_rect(
                rect,
                PANEL,
                mikui_core::overlay::Side::Bottom,
                8.0,
                viewport,
            );
        }
        let b = button(
            &mut scene,
            Rect::new(Point::new(24.0, 100.0), Size::new(240.0, 40.0)),
            &format!("Host action: {}", self.host_actions),
            ButtonVariant::Outline,
            ButtonSize::Default,
            ButtonState::Idle,
            false,
            self.focus == Some(self.after),
            &theme,
            false,
        );
        self.hits.push(hit(self.after, b.hit_rect.unwrap(), false));
        // Paint in stack order. Refresh never promotes a covered entry.
        let top = self.router.top_modal();
        let mut order: Vec<_> = (0..self.mounts.len())
            .filter(|i| self.is_open(*i))
            .collect();
        order.sort_by_key(|i| Some(self.mounts[*i].overlay) == top);
        for i in order {
            let m = &mut self.mounts[i];
            let mut style = theme.panel_compact();
            // Standalone popup coverage must not expose host text through
            // the theme's otherwise translucent HUD panel material.
            style.fill = style.fill.with_alpha(1.0);
            popover(&mut scene, m.panel, style);
            let control = if Some(m.overlay) == top {
                if self.focus == Some(m.previous) {
                    Some(CalendarControl::Previous)
                } else if self.focus == Some(m.next) {
                    Some(CalendarControl::Next)
                } else if self.focus == Some(m.day()) {
                    Some(CalendarControl::Day)
                } else {
                    None
                }
            } else {
                None
            };
            let bounds = Rect::new(
                Point::new(m.panel.origin.x + 12.0, m.panel.origin.y + 12.0),
                Size::new(336.0, 360.0),
            );
            let regions = calendar(&mut scene, bounds, &m.calendar, control, &theme)
                .expect("bounded Calendar");
            self.hits.push(hit(
                m.previous,
                regions
                    .previous
                    .hit_rect
                    .unwrap_or(regions.previous.visual_rect),
                regions.previous.hit_rect.is_none(),
            ));
            // The one roving day lies between Previous and Next in Tab order.
            let active = m.calendar.state().active;
            let mut days = regions.days.clone();
            days.sort_by_key(|d| d.date != active);
            for day in days {
                self.hits.push(hit(
                    m.days[usize::from(day.date.day() - 1)],
                    day.button.hit_rect.unwrap_or(day.button.visual_rect),
                    day.button.hit_rect.is_none(),
                ));
            }
            self.hits.push(hit(
                m.next,
                regions.next.hit_rect.unwrap_or(regions.next.visual_rect),
                regions.next.hit_rect.is_none(),
            ));
            let b = button(
                &mut scene,
                Rect::new(
                    Point::new(bounds.origin.x, bounds.origin.y + 380.0),
                    Size::new(336.0, 32.0),
                ),
                "Clear",
                ButtonVariant::Outline,
                ButtonSize::Default,
                ButtonState::Idle,
                m.calendar.is_disabled(),
                self.focus == Some(m.clear) && Some(m.overlay) == top,
                &theme,
                false,
            );
            self.hits.push(hit(
                m.clear,
                b.hit_rect.unwrap_or(b.visual_rect),
                b.hit_rect.is_none(),
            ));
            m.regions = Some(regions);
            m.refresh(&mut self.router);
        }
        if self.focus.is_some_and(|n| self.rect(n).is_none()) {
            self.focus = None;
        }
        self.sync_day_focus();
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
        transform: None,
    }
}

/// Use an actual registered SFNT face in the default Slug text lane; the
/// opt-out retains the normal bitmap text/triangulated chrome fallback.
pub fn app(scene: Scene) -> WgpuApp {
    let app = WgpuApp::new(scene).with_window_title("Date Picker native / #583");
    #[cfg(feature = "slug")]
    {
        let mut app = app;
        let mut system = mikui_text::CompositeTextSystem::new();
        let font =
            system
                .register_sfnt_face(
                    std::sync::Arc::from(
                        &include_bytes!(
                            "../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf"
                        )[..],
                    ),
                    0,
                )
                .unwrap();
        app.set_text_system(std::sync::Arc::new(system));
        app.set_slug_font_id(Some(font));
        app
    }
    #[cfg(not(feature = "slug"))]
    {
        app
    }
}
#[cfg(test)]
mod tests;
