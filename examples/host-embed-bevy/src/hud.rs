//! The Bevy-independent half of the example: HUD state, layout, hit-testing
//! and `Scene` building (#665).
//!
//! Nothing here names Bevy or wgpu devices, so `cargo test -p host-embed-bevy`
//! exercises the whole input -> state -> scene path in a default build, with
//! no GPU and without compiling the engine. The Bevy half (`app.rs`, behind
//! the `bevy` feature) only feeds this module pointer/keyboard facts and
//! hands the resulting [`Scene`] to [`mikui_wgpu::EmbeddedRenderer`].

use mikui_wgpu::components::{
    badge, counter_chip, glass_panel, label, progress_bar, toggle, ToggleRegions,
};
use mikui_wgpu::{
    BadgeSize, BadgeVariant, Color, CornerRadii, GlassMode, IconId, Point, Quad, Rect, Scene, Size,
    TextVariant, WgpuTheme,
};

/// Menu rows, top to bottom. The index is the row's identity everywhere.
pub const MENU_ITEMS: [&str; 2] = ["Spin the scene", "Dim the light"];

const PANEL_SIZE: Size = Size::new(280.0, 232.0);
const PANEL_MARGIN: f32 = 24.0;
const ROW_HEIGHT: f32 = 36.0;
const ROW_GAP: f32 = 8.0;
const TOGGLE_SIZE: Size = Size::new(44.0, 24.0);

/// Smallest logical viewport in which the whole HUD (top bar, badge and the
/// full panel including its toggle) is visible and non-overlapping. Hosts
/// must not let the window shrink below this.
pub const MIN_VIEWPORT: Size = Size::new(480.0, 320.0);
/// Bottom edge of the always-on top bar (health bar, chip, badge); the panel
/// is never laid out above it.
const TOP_BAR_BOTTOM: f32 = 48.0;

/// What the user has chosen. Owned by the host (Bevy main world) across
/// frames; the renderer is immediate-mode and keeps none of it.
#[derive(Debug, Clone, PartialEq)]
pub struct HudState {
    /// Keyboard/pointer-selected menu row.
    pub selected: usize,
    /// Row under the pointer, if any.
    pub hovered: Option<usize>,
    /// Whether the 3D scene spins (row 0 / the toggle).
    pub spinning: bool,
    /// Whether the scene light is dimmed (row 1).
    pub dimmed: bool,
    /// Whether the panel is shown (`Tab` hides/shows it).
    pub panel_visible: bool,
    /// Seconds since start; drives the health-bar bob.
    pub elapsed_secs: f32,
    /// Last known pointer position (logical px), tracked in event order so a
    /// press is resolved against where the pointer was *when it happened*.
    pub pointer: Option<Point>,
    /// Display scale factor `pointer` is expressed at (logical = physical /
    /// scale). Tracked in event order so a scale change re-expresses the
    /// stored pointer before any later press is hit-tested.
    pub scale: f32,
}

impl Default for HudState {
    fn default() -> Self {
        Self {
            selected: 0,
            hovered: None,
            spinning: true,
            dimmed: false,
            panel_visible: true,
            elapsed_secs: 0.0,
            pointer: None,
            scale: 1.0,
        }
    }
}

/// One input fact, decoded by the host from its own event stream and applied
/// strictly in arrival order via [`HudState::apply`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HudEvent {
    PointerMoved(Point),
    PointerLeft,
    /// Primary button pressed at the last known pointer position.
    PrimaryPressed,
    Key(HudKey),
    /// The logical viewport changed. Later events in the same batch are
    /// resolved against the new layout, earlier ones against the old.
    Resized(Size),
    /// The display scale factor changed. The physical pointer position is
    /// unchanged, so its logical position is rescaled by `old / new`.
    ScaleChanged(f32),
}

/// A keyboard action the host decoded from its own event stream. mikui has
/// no engine-specific key type; the host maps its keys onto these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HudKey {
    Up,
    Down,
    Activate,
    TogglePanel,
}

/// Where everything sits for one viewport — shared by drawing and
/// hit-testing so the two can never disagree.
#[derive(Debug, Clone, PartialEq)]
pub struct HudLayout {
    pub panel: Rect,
    pub rows: [Rect; MENU_ITEMS.len()],
    pub toggle: Rect,
}

impl HudLayout {
    pub fn new(viewport: Size) -> Self {
        let panel = Rect::new(
            Point::new(
                PANEL_MARGIN,
                (viewport.height - PANEL_SIZE.height - PANEL_MARGIN).max(TOP_BAR_BOTTOM),
            ),
            PANEL_SIZE,
        );
        // Content origin: glass padding + title line. Kept as plain
        // constants so layout needs no theme.
        let content_x = panel.origin.x + 16.0;
        let content_w = panel.size.width - 32.0;
        let first_row_y = panel.origin.y + 16.0 + 28.0 + 12.0;
        let rows = std::array::from_fn(|i| {
            Rect::new(
                Point::new(content_x, first_row_y + i as f32 * (ROW_HEIGHT + ROW_GAP)),
                Size::new(content_w, ROW_HEIGHT),
            )
        });
        let toggle_y = rows[MENU_ITEMS.len() - 1].origin.y + ROW_HEIGHT + 20.0;
        let toggle = Rect::new(
            Point::new(content_x + content_w - TOGGLE_SIZE.width, toggle_y),
            TOGGLE_SIZE,
        );
        Self {
            panel,
            rows,
            toggle,
        }
    }

    /// Row index under `point`, if any.
    pub fn row_at(&self, point: Point) -> Option<usize> {
        self.rows.iter().position(|r| rect_contains(*r, point))
    }
}

/// Half-open point-in-rect test (mikui's `Rect` carries no `contains`).
pub fn rect_contains(rect: Rect, point: Point) -> bool {
    point.x >= rect.origin.x
        && point.x < rect.width_end()
        && point.y >= rect.origin.y
        && point.y < rect.height_end()
}

/// Geometry (logical viewport, display scale) the first event of a frame
/// resolves against.
///
/// After a frame has run it is the previous frame's end state. Before that the
/// stored values are only placeholders, so the window's current geometry
/// (`now`) is the truth — except when the batch itself carries a valid
/// [`HudEvent::ScaleChanged`]: the events before it happened at the default
/// 1x scale (what a window reports until the platform says otherwise) with
/// the same physical size, so the batch starts there and the in-order replay
/// rescales it up to `now`.
pub fn batch_start(
    previous: Option<(Size, f32)>,
    now: (Size, f32),
    events: &[HudEvent],
) -> (Size, f32) {
    if let Some(previous) = previous {
        return previous;
    }
    let (viewport, scale) = now;
    let rescaled = events
        .iter()
        .any(|e| matches!(e, HudEvent::ScaleChanged(s) if s.is_finite() && *s > 0.0));
    if rescaled && scale.is_finite() && scale > 0.0 {
        let start = HudState::default().scale;
        let k = scale / start;
        (Size::new(viewport.width * k, viewport.height * k), start)
    } else {
        now
    }
}

/// Logical viewport the HUD is laid out for: the primary window when there is
/// one, otherwise the offscreen render target (headless smoke mode has no
/// window at all). `None` when neither exists yet.
pub fn resolve_viewport(window: Option<Size>, offscreen: Option<(u32, u32)>) -> Option<Size> {
    window.or_else(|| offscreen.map(|(w, h)| Size::new(w as f32, h as f32)))
}

impl HudState {
    fn activate(&mut self, row: usize) {
        match row {
            0 => self.spinning = !self.spinning,
            1 => self.dimmed = !self.dimmed,
            _ => {}
        }
    }

    /// Apply one event. Hosts feed every event of a frame through this in
    /// arrival order; batching never changes which row a press or key hits.
    /// Returns whether the HUD consumed the event.
    pub fn apply(&mut self, viewport: Size, event: HudEvent) -> bool {
        // Resolve the event against the viewport it leaves behind, computed
        // before the scale is overwritten below.
        let viewport = self.viewport_after(viewport, event);
        let consumed = match event {
            HudEvent::Resized(_) => false,
            HudEvent::ScaleChanged(new) => {
                if new.is_finite() && new > 0.0 && self.scale > 0.0 {
                    if let Some(p) = &mut self.pointer {
                        let k = self.scale / new;
                        *p = Point::new(p.x * k, p.y * k);
                    }
                    self.scale = new;
                }
                false
            }
            HudEvent::PointerMoved(p) => {
                self.pointer = Some(p);
                self.pointer_moved(viewport, p)
            }
            HudEvent::PointerLeft => {
                self.pointer = None;
                self.hovered = None;
                false
            }
            HudEvent::PrimaryPressed => match self.pointer {
                Some(p) => self.pointer_pressed(viewport, p),
                None => false,
            },
            HudEvent::Key(key) => self.key(key),
        };
        // Anything (a key hiding/showing the panel, ...) can change what is
        // under a still pointer.
        self.refresh_hover(viewport);
        consumed
    }

    /// The logical viewport once `event` has happened. A resize replaces it;
    /// a display-scale change keeps the physical size, so the logical size
    /// scales by `old / new` even when the host sends no resize event.
    pub fn viewport_after(&self, viewport: Size, event: HudEvent) -> Size {
        match event {
            HudEvent::Resized(size) => size,
            HudEvent::ScaleChanged(new) if new.is_finite() && new > 0.0 && self.scale > 0.0 => {
                let k = self.scale / new;
                Size::new(viewport.width * k, viewport.height * k)
            }
            _ => viewport,
        }
    }

    /// Apply a batch in arrival order, tracking [`HudEvent::Resized`] and
    /// [`HudEvent::ScaleChanged`] so each event sees the viewport that was
    /// current when it happened. Returns the viewport after the last event.
    pub fn apply_all(
        &mut self,
        mut viewport: Size,
        events: impl IntoIterator<Item = HudEvent>,
    ) -> Size {
        for event in events {
            let next = self.viewport_after(viewport, event);
            self.apply(viewport, event);
            viewport = next;
        }
        viewport
    }

    /// Run one host frame: replay `events` from `start` (see [`batch_start`]),
    /// then reconcile with the window's final `scale` (re-expressing the
    /// stored pointer if the scale changed without an event) and re-resolve
    /// hover against `viewport`, the window's final layout.
    pub fn frame(
        &mut self,
        start: (Size, f32),
        events: impl IntoIterator<Item = HudEvent>,
        viewport: Size,
        scale: f32,
    ) {
        self.scale = start.1;
        let end = self.apply_all(start.0, events);
        if self.scale != scale {
            self.apply(end, HudEvent::ScaleChanged(scale));
        }
        self.refresh_hover(viewport);
    }

    /// Recompute hover from the stored pointer against the current layout.
    /// Hosts call this whenever the layout can change without a pointer event
    /// (window resize, panel shown/hidden) — once per frame is enough.
    pub fn refresh_hover(&mut self, viewport: Size) {
        self.hovered = match self.pointer {
            Some(p) if self.panel_visible => HudLayout::new(viewport).row_at(p),
            _ => None,
        };
    }

    /// Pointer moved (logical px) — updates hover. Returns whether the
    /// pointer is over the panel, i.e. the HUD wants to capture it.
    pub fn pointer_moved(&mut self, viewport: Size, position: Point) -> bool {
        if !self.panel_visible {
            self.hovered = None;
            return false;
        }
        let layout = HudLayout::new(viewport);
        self.hovered = layout.row_at(position);
        rect_contains(layout.panel, position)
    }

    /// Primary button pressed at `position`. Returns whether mikui consumed
    /// the click (so the host can keep it away from the game).
    pub fn pointer_pressed(&mut self, viewport: Size, position: Point) -> bool {
        if !self.panel_visible {
            return false;
        }
        let layout = HudLayout::new(viewport);
        if let Some(row) = layout.row_at(position) {
            self.selected = row;
            self.activate(row);
            return true;
        }
        if rect_contains(layout.toggle, position) {
            self.activate(0);
            return true;
        }
        rect_contains(layout.panel, position)
    }

    /// A decoded key. Returns whether it was consumed.
    pub fn key(&mut self, key: HudKey) -> bool {
        if key == HudKey::TogglePanel {
            self.panel_visible = !self.panel_visible;
            self.hovered = None;
            return true;
        }
        if !self.panel_visible {
            return false;
        }
        let n = MENU_ITEMS.len();
        match key {
            HudKey::Up => self.selected = (self.selected + n - 1) % n,
            HudKey::Down => self.selected = (self.selected + 1) % n,
            HudKey::Activate => self.activate(self.selected),
            HudKey::TogglePanel => unreachable!("handled above"),
        }
        true
    }
}

/// Build this frame's HUD. `viewport` is logical px.
pub fn build_scene(viewport: Size, hud: &HudState, theme: &WgpuTheme) -> Scene {
    let mut scene = Scene::new(viewport);

    // Always-on: a bobbing health bar, a score chip and a LIVE badge.
    let health = 0.55 + 0.1 * (hud.elapsed_secs * 0.5).sin();
    let bar = Rect::new(Point::new(24.0, 24.0), Size::new(220.0, 18.0));
    progress_bar(&mut scene, bar, health, &theme.progress_bar());
    counter_chip(
        &mut scene,
        Rect::new(
            Point::new(bar.width_end() + 12.0, 20.0),
            Size::new(96.0, 26.0),
        ),
        IconId(1),
        2480,
        "Score",
        false,
        false,
        &theme.counter_chip(),
    );
    badge(
        &mut scene,
        Rect::new(
            Point::new((viewport.width - 80.0).max(0.0), 24.0),
            Size::new(56.0, 24.0),
        ),
        "LIVE",
        BadgeVariant::Secondary,
        BadgeSize::Sm,
        theme,
    );

    if hud.panel_visible {
        draw_panel(&mut scene, viewport, hud, theme);
    }
    scene
}

fn draw_panel(scene: &mut Scene, viewport: Size, hud: &HudState, theme: &WgpuTheme) {
    let layout = HudLayout::new(viewport);
    let content = glass_panel(
        scene,
        layout.panel,
        theme.glass_panel_style(),
        GlassMode::Solid,
    );
    let title = theme.title_style();
    label(
        scene,
        Rect::new(
            content.origin,
            Size::new(content.size.width, title.line_height_px),
        ),
        "mikui over Bevy",
        title,
    );

    for (i, text) in MENU_ITEMS.iter().enumerate() {
        let row = layout.rows[i];
        let fill = if hud.selected == i {
            Some(Color::rgba(0.4, 0.6, 0.9, 0.35))
        } else if hud.hovered == Some(i) {
            Some(Color::rgba(0.6, 0.6, 0.6, 0.18))
        } else {
            None
        };
        if let Some(fill) = fill {
            scene.quad(Quad {
                rect: row,
                fill,
                corner_radii: CornerRadii::all(8.0),
                stroke: None,
            });
        }
        let style = theme.body_style();
        label(
            scene,
            Rect::new(
                Point::new(
                    row.origin.x + 12.0,
                    row.origin.y + (row.size.height - style.line_height_px) * 0.5,
                ),
                Size::new((row.size.width - 24.0).max(0.0), style.line_height_px),
            ),
            *text,
            style,
        );
    }

    let muted = theme.text_style(TextVariant::Muted);
    label(
        scene,
        Rect::new(
            Point::new(layout.rows[0].origin.x, layout.toggle.origin.y + 2.0),
            Size::new(layout.toggle.origin.x - layout.rows[0].origin.x, 20.0),
        ),
        "Spinning",
        muted,
    );
    let _regions: ToggleRegions = toggle(scene, layout.toggle, hud.spinning, &theme.toggle());
    label(
        scene,
        Rect::new(
            Point::new(layout.rows[0].origin.x, layout.toggle.origin.y + 36.0),
            Size::new(layout.rows[0].size.width, 18.0),
        ),
        "Up/Down + Enter, click, Tab hides",
        theme.text_style(TextVariant::Muted),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEWPORT: Size = Size::new(960.0, 720.0);

    fn center(r: Rect) -> Point {
        Point::new(
            r.origin.x + r.size.width * 0.5,
            r.origin.y + r.size.height * 0.5,
        )
    }

    #[test]
    fn viewport_falls_back_to_offscreen_target_without_a_window() {
        let off = Some((1280, 720));
        assert_eq!(resolve_viewport(None, off), Some(Size::new(1280.0, 720.0)));
        assert_eq!(resolve_viewport(Some(VIEWPORT), off), Some(VIEWPORT));
        assert_eq!(resolve_viewport(None, None), None);
    }

    #[test]
    fn whole_hud_fits_at_the_minimum_viewport() {
        let l = HudLayout::new(MIN_VIEWPORT);
        let inside = |r: Rect| {
            r.origin.x >= 0.0
                && r.origin.y >= 0.0
                && r.width_end() <= MIN_VIEWPORT.width
                && r.height_end() <= MIN_VIEWPORT.height
        };
        assert!(inside(l.panel));
        assert!(l.rows.iter().all(|r| inside(*r)));
        assert!(inside(l.toggle));
        assert!(l.panel.origin.y >= TOP_BAR_BOTTOM, "panel clears top bar");
        // The pointer can reach the toggle at the smallest size.
        let mut hud = HudState::default();
        assert!(hud.pointer_pressed(MIN_VIEWPORT, center(l.toggle)));
        assert!(!hud.spinning);
    }

    #[test]
    fn resize_under_a_still_pointer_refreshes_hover_and_click_target() {
        let mut hud = HudState::default();
        let before = HudLayout::new(VIEWPORT);
        let p = center(before.rows[1]);
        hud.apply(VIEWPORT, HudEvent::PointerMoved(p));
        assert_eq!(hud.hovered, Some(1));
        // Window grows taller: the bottom-anchored panel moves down, so the
        // same pointer position now sits over a different (or no) row.
        let taller = Size::new(VIEWPORT.width, VIEWPORT.height + 60.0);
        let after = HudLayout::new(taller);
        hud.refresh_hover(taller);
        assert_eq!(hud.hovered, after.row_at(p));
        assert_ne!(hud.hovered, Some(1));
        // Highlight and click agree.
        let hovered = hud.hovered;
        hud.apply(taller, HudEvent::PrimaryPressed);
        assert_eq!(hovered, after.row_at(p));
        assert_eq!(hud.dimmed, hovered == Some(1));
    }

    #[test]
    fn click_and_resize_in_one_batch_resolve_in_arrival_order() {
        let small = VIEWPORT;
        let big = Size::new(VIEWPORT.width, VIEWPORT.height + 60.0);
        // A point that is the "dim" row in `small` but not in `big`.
        let p = center(HudLayout::new(small).rows[1]);
        assert_ne!(HudLayout::new(big).row_at(p), Some(1));
        let click = [HudEvent::PointerMoved(p), HudEvent::PrimaryPressed];

        // click, then resize: the click hits the old layout.
        let mut a = HudState::default();
        let end = a.apply_all(small, click.into_iter().chain([HudEvent::Resized(big)]));
        assert_eq!(end, big);
        assert!(a.dimmed, "click resolved against the pre-resize layout");
        assert_eq!(a.hovered, HudLayout::new(big).row_at(p));

        // resize, then click: the click hits the new layout.
        let mut b = HudState::default();
        let end = b.apply_all(small, [HudEvent::Resized(big)].into_iter().chain(click));
        assert_eq!(end, big);
        assert_eq!(b.dimmed, HudLayout::new(big).row_at(p) == Some(1));
        assert!(!b.dimmed);
    }

    #[test]
    fn click_right_after_a_scale_change_hits_the_row_under_the_physical_pointer() {
        // The window moves from a 2x display to a 1x one: the viewport doubles
        // and, the physical pointer being unchanged, its logical position
        // doubles too. Aim at row 1 of the new layout.
        let target = center(HudLayout::new(VIEWPORT).rows[1]);
        let old_logical = Point::new(target.x / 2.0, target.y / 2.0);
        let half = Size::new(VIEWPORT.width / 2.0, VIEWPORT.height / 2.0);
        let mut hud = HudState {
            scale: 2.0,
            ..HudState::default()
        };
        hud.apply(half, HudEvent::PointerMoved(old_logical));
        // A stale (unscaled) pointer would miss every row at the new layout.
        assert_eq!(HudLayout::new(VIEWPORT).row_at(old_logical), None);
        let end = hud.apply_all(
            half,
            [
                HudEvent::ScaleChanged(1.0),
                HudEvent::Resized(VIEWPORT),
                HudEvent::PrimaryPressed,
            ],
        );
        assert_eq!(end, VIEWPORT);
        assert_eq!(hud.pointer, Some(target));
        assert!(hud.dimmed, "click activated row 1");
        assert!(hud.spinning, "row 0 untouched");
        assert_eq!(hud.scale, 1.0);
    }

    #[test]
    fn click_after_a_scale_change_with_no_resize_event_uses_the_rescaled_viewport() {
        // 2x -> 1x: physical size and pointer unchanged, so the logical
        // viewport and pointer both double. No `Resized` event follows.
        let target = center(HudLayout::new(VIEWPORT).rows[1]);
        let half = Size::new(VIEWPORT.width / 2.0, VIEWPORT.height / 2.0);
        let mut hud = HudState {
            scale: 2.0,
            ..HudState::default()
        };
        hud.apply(
            half,
            HudEvent::PointerMoved(Point::new(target.x / 2.0, target.y / 2.0)),
        );
        let end = hud.apply_all(
            half,
            [HudEvent::ScaleChanged(1.0), HudEvent::PrimaryPressed],
        );
        assert_eq!(end, VIEWPORT);
        assert_eq!(hud.pointer, Some(target));
        assert!(hud.dimmed, "click hit row 1 of the rescaled layout");
        assert!(hud.spinning);
        // Hover right after the event itself already uses the new layout.
        let mut hover = HudState {
            scale: 2.0,
            ..HudState::default()
        };
        hover.apply(
            half,
            HudEvent::PointerMoved(Point::new(target.x / 2.0, target.y / 2.0)),
        );
        hover.apply(half, HudEvent::ScaleChanged(1.0));
        assert_eq!(hover.hovered, Some(1));
    }

    #[test]
    fn first_frame_events_resolve_against_the_real_viewport_not_the_placeholder() {
        let placeholder = Size::new(1280.0, 720.0);
        let real = Size::new(1600.0, 1000.0);
        let click = [
            HudEvent::PointerMoved(center(HudLayout::new(real).rows[1])),
            HudEvent::PrimaryPressed,
        ];
        assert_eq!(batch_start(None, (real, 1.0), &click), (real, 1.0));
        assert_eq!(
            batch_start(Some((placeholder, 1.0)), (real, 1.0), &click),
            (placeholder, 1.0)
        );
        assert_ne!(
            HudLayout::new(placeholder).row_at(center(HudLayout::new(real).rows[1])),
            Some(1)
        );
        let mut hud = HudState::default();
        hud.frame((real, 1.0), click, real, 1.0);
        assert!(hud.dimmed);
    }

    #[test]
    fn first_frame_scale_change_starts_the_batch_at_the_pre_change_geometry() {
        let final_viewport = Size::new(640.0, 480.0);
        let events = [
            HudEvent::PointerMoved(Point::new(10.0, 10.0)),
            HudEvent::ScaleChanged(2.0),
        ];
        // Events before the change happened at 1x with the same physical size.
        assert_eq!(
            batch_start(None, (final_viewport, 2.0), &events),
            (Size::new(1280.0, 960.0), 1.0)
        );
        // Invalid scales do not move the baseline.
        let bad = [HudEvent::ScaleChanged(f32::NAN)];
        assert_eq!(
            batch_start(None, (final_viewport, 2.0), &bad),
            (final_viewport, 2.0)
        );
    }

    #[test]
    fn first_frame_move_scale_change_click_hits_the_row_under_the_rescaled_pointer() {
        let final_viewport = Size::new(640.0, 480.0);
        let target = center(HudLayout::new(final_viewport).rows[1]);
        let at_1x = Point::new(target.x * 2.0, target.y * 2.0);
        // Replaying with the final scale (the old behaviour) leaves the pointer
        // at its 1x position and misses.
        assert_ne!(HudLayout::new(final_viewport).row_at(at_1x), Some(1));
        let events = [
            HudEvent::PointerMoved(at_1x),
            HudEvent::ScaleChanged(2.0),
            HudEvent::PrimaryPressed,
        ];
        let start = batch_start(None, (final_viewport, 2.0), &events);
        let mut hud = HudState::default();
        hud.frame(start, events, final_viewport, 2.0);
        assert_eq!(hud.pointer, Some(target));
        assert!(hud.dimmed, "click hit row 1");
        assert_eq!(hud.scale, 2.0);
    }

    #[test]
    fn scale_change_without_an_event_still_rescales_the_pointer() {
        let final_viewport = Size::new(640.0, 480.0);
        let target = center(HudLayout::new(final_viewport).rows[1]);
        let mut hud = HudState {
            pointer: Some(Point::new(target.x * 2.0, target.y * 2.0)),
            ..HudState::default()
        };
        hud.frame((final_viewport, 1.0), [], final_viewport, 2.0);
        assert_eq!(hud.pointer, Some(target));
        assert_eq!(hud.hovered, Some(1));
        assert_eq!(hud.scale, 2.0);
    }

    #[test]
    fn viewport_after_ignores_invalid_scales() {
        let hud = HudState::default();
        for bad in [0.0, -2.0, f32::NAN, f32::INFINITY] {
            assert_eq!(
                hud.viewport_after(VIEWPORT, HudEvent::ScaleChanged(bad)),
                VIEWPORT
            );
        }
    }

    #[test]
    fn invalid_scale_factors_are_ignored() {
        let mut hud = HudState::default();
        hud.apply(VIEWPORT, HudEvent::PointerMoved(Point::new(10.0, 10.0)));
        for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            hud.apply(VIEWPORT, HudEvent::ScaleChanged(bad));
        }
        assert_eq!(hud.scale, 1.0);
        assert_eq!(hud.pointer, Some(Point::new(10.0, 10.0)));
    }

    #[test]
    fn showing_the_panel_under_a_still_pointer_restores_hover() {
        let mut hud = HudState::default();
        let p = center(HudLayout::new(VIEWPORT).rows[0]);
        hud.apply(VIEWPORT, HudEvent::PointerMoved(p));
        hud.apply(VIEWPORT, HudEvent::Key(HudKey::TogglePanel));
        assert_eq!(hud.hovered, None);
        hud.apply(VIEWPORT, HudEvent::Key(HudKey::TogglePanel));
        assert_eq!(hud.hovered, Some(0));
    }

    #[test]
    fn rows_and_toggle_sit_inside_the_panel() {
        let l = HudLayout::new(VIEWPORT);
        for r in l.rows.iter().chain([&l.toggle]) {
            assert!(rect_contains(l.panel, r.origin), "{r:?} origin in panel");
            assert!(r.width_end() <= l.panel.width_end());
            assert!(r.height_end() <= l.panel.height_end());
        }
    }

    #[test]
    fn click_on_row_selects_and_activates_it() {
        let mut hud = HudState::default();
        let l = HudLayout::new(VIEWPORT);
        assert!(hud.pointer_pressed(VIEWPORT, center(l.rows[1])));
        assert_eq!(hud.selected, 1);
        assert!(hud.dimmed);
        assert!(hud.spinning, "row 0 untouched");
    }

    #[test]
    fn click_on_toggle_flips_spinning() {
        let mut hud = HudState::default();
        let l = HudLayout::new(VIEWPORT);
        assert!(hud.pointer_pressed(VIEWPORT, center(l.toggle)));
        assert!(!hud.spinning);
    }

    #[test]
    fn click_outside_the_panel_is_not_consumed() {
        let mut hud = HudState::default();
        assert!(!hud.pointer_pressed(VIEWPORT, Point::new(600.0, 100.0)));
        assert_eq!(hud, HudState::default());
    }

    #[test]
    fn hover_tracks_rows_and_reports_panel_capture() {
        let mut hud = HudState::default();
        let l = HudLayout::new(VIEWPORT);
        assert!(hud.pointer_moved(VIEWPORT, center(l.rows[1])));
        assert_eq!(hud.hovered, Some(1));
        assert!(!hud.pointer_moved(VIEWPORT, Point::new(600.0, 100.0)));
        assert_eq!(hud.hovered, None);
    }

    #[test]
    fn keyboard_navigates_wraps_and_activates() {
        let mut hud = HudState::default();
        assert!(hud.key(HudKey::Up), "wraps to last row");
        assert_eq!(hud.selected, MENU_ITEMS.len() - 1);
        assert!(hud.key(HudKey::Activate));
        assert!(hud.dimmed);
        assert!(hud.key(HudKey::Down));
        assert_eq!(hud.selected, 0);
    }

    #[test]
    fn hidden_panel_ignores_input_but_tab_restores_it() {
        let mut hud = HudState::default();
        assert!(hud.key(HudKey::TogglePanel));
        assert!(!hud.key(HudKey::Down), "key falls through to the game");
        let l = HudLayout::new(VIEWPORT);
        assert!(!hud.pointer_pressed(VIEWPORT, center(l.rows[0])));
        assert!(hud.spinning);
        assert!(hud.key(HudKey::TogglePanel));
        assert!(hud.panel_visible);
    }

    #[test]
    fn press_then_move_in_one_batch_activates_the_pressed_row() {
        let mut hud = HudState::default();
        let l = HudLayout::new(VIEWPORT);
        for e in [
            HudEvent::PointerMoved(center(l.rows[0])),
            HudEvent::PrimaryPressed,
            HudEvent::PointerMoved(center(l.rows[1])),
        ] {
            hud.apply(VIEWPORT, e);
        }
        assert!(!hud.spinning, "row 0 (pressed) toggled");
        assert!(!hud.dimmed, "row 1 (only hovered afterwards) untouched");
        assert_eq!(hud.selected, 0);
        assert_eq!(hud.hovered, Some(1));
    }

    #[test]
    fn move_then_press_in_one_batch_activates_the_new_row() {
        let mut hud = HudState::default();
        let l = HudLayout::new(VIEWPORT);
        for e in [
            HudEvent::PointerMoved(center(l.rows[0])),
            HudEvent::PointerMoved(center(l.rows[1])),
            HudEvent::PrimaryPressed,
        ] {
            hud.apply(VIEWPORT, e);
        }
        assert!(hud.dimmed);
        assert!(hud.spinning);
    }

    #[test]
    fn press_without_a_known_pointer_does_nothing() {
        let mut hud = HudState::default();
        assert!(!hud.apply(VIEWPORT, HudEvent::PrimaryPressed));
        hud.apply(
            VIEWPORT,
            HudEvent::PointerMoved(center(HudLayout::new(VIEWPORT).rows[0])),
        );
        hud.apply(VIEWPORT, HudEvent::PointerLeft);
        assert!(!hud.apply(VIEWPORT, HudEvent::PrimaryPressed));
        assert!(hud.spinning);
    }

    #[test]
    fn activate_then_down_in_one_batch_activates_the_old_row() {
        let mut hud = HudState::default();
        hud.apply(VIEWPORT, HudEvent::Key(HudKey::Activate));
        hud.apply(VIEWPORT, HudEvent::Key(HudKey::Down));
        assert!(!hud.spinning, "Enter hit row 0 before Down moved on");
        assert!(!hud.dimmed);
        assert_eq!(hud.selected, 1);
    }

    #[test]
    fn down_then_activate_in_one_batch_activates_the_new_row() {
        let mut hud = HudState::default();
        hud.apply(VIEWPORT, HudEvent::Key(HudKey::Down));
        hud.apply(VIEWPORT, HudEvent::Key(HudKey::Activate));
        assert!(hud.dimmed);
        assert!(hud.spinning);
    }

    #[test]
    fn scene_draws_more_when_the_panel_is_visible() {
        let theme = WgpuTheme::default();
        let mut hud = HudState::default();
        let shown = build_scene(VIEWPORT, &hud, &theme);
        hud.panel_visible = false;
        let hidden = build_scene(VIEWPORT, &hud, &theme);
        assert!(shown.primitives.len() > hidden.primitives.len());
        assert!(!hidden.primitives.is_empty(), "base HUD always draws");
    }
}
