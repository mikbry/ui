//! Pointer routing for the wgpu backend.
//! Converts winit cursor and mouse events into press, arm, hit-test, and
//! activation behavior over the current frame's interactive regions.
//!
//! Translates raw `winit::WindowEvent`s into a press-to-arm activation
//! model:
//!
//! 1. **Press** at `(x, y)` — hit-test the per-frame `Vec<HitTestEntry>`
//!    in reverse paint order. If the cursor lands on an entry, **arm**
//!    that `NodeId`. No action fires yet.
//! 2. **Release** at `(x, y)` — hit-test again. The action fires only if
//!    the release lands on the *same* armed node. If the release lands
//!    elsewhere (or on no node), the armed state clears without firing.
//! 3. **`CursorLeft`** — cursor exited the window: clear armed state
//!    without firing (the user moved off and the press is cancelled).
//! 4. **`Escape` key press** — user-driven cancel: clear armed state
//!    without firing.
//!
//! This is the contract Codex round-10 Q4 ratified. A simpler
//! "fire-on-release-wherever-cursor-is" shape was explicitly rejected —
//! it disables drag-cancel, the standard desktop affordance.
//!
//! The cursor itself is latched from `WindowEvent::CursorMoved`
//! (`MouseInput` events do not carry a position, only the button +
//! state). Logical/physical DPI conversion uses `window.scale_factor()`.
//!
//! Action firing is **never** invoked while holding a borrow on the
//! `AppTree` or the registry (Sprint 4 anti-pattern carry-forward):
//! callers consume [`ClickHit`]'s cloned `ActionId` *after* dropping the
//! per-frame hit vector borrow.

#[cfg(not(target_arch = "wasm32"))]
use winit::dpi::PhysicalPosition;
#[cfg(not(target_arch = "wasm32"))]
use winit::event::{ElementState, MouseButton};

use mikui_runtime::{ActionId, NodeId};

use crate::types::{rect_contains, rect_contains_rounded, Point};
use crate::walker::HitTestEntry;

/// Pointer-state machine. One instance owned by `WgpuApp`; updated each
/// frame from the winit event stream.
///
/// The state machine is intentionally tiny: a latched cursor (for DPI
/// conversion + first-frame guard) and an `armed: Option<NodeId>` slot.
/// Everything else — fire/no-fire/cancel — is derived from those two
/// fields plus the hit-test outcome at each event.
#[derive(Debug, Default, Clone, Copy)]
pub struct PointerState {
    /// Most recent cursor position in *physical* pixels. `None` until the
    /// first `CursorMoved` event lands — wgpu apps that get a click on
    /// the very first frame before any cursor motion would otherwise
    /// dereference a default-initialised origin. Deliberately **not**
    /// cleared on `CursorLeft`: a `MouseInput::Released` that arrives
    /// before any new `CursorMoved` (the cursor left mid-drag and the
    /// button comes up outside the window) still needs this latched
    /// position to resolve the gesture-ownership contract (review
    /// P2#1) — see [`PointerState::cursor_present`] for the flag that
    /// *does* track whether the cursor is actually inside the window.
    physical_pos: Option<(f64, f64)>,
    /// Node armed by the most recent press, awaiting release. `None`
    /// between releases, after a cancellation, and at startup. Cleared
    /// on release (regardless of fire/no-fire), on `CursorLeft`, and on
    /// `Escape` press.
    armed: Option<NodeId>,
    /// Whether the cursor is currently known to be inside the window
    /// (#192, tooltip hover trigger). Set on `update_cursor`/
    /// `update_cursor_raw`; cleared by [`PointerState::on_cursor_left`].
    /// Distinct from `physical_pos.is_some()` — see that field's doc for
    /// why the two must not be conflated.
    cursor_present: bool,
}

impl PointerState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Update the latched cursor position. Call from `WindowEvent::CursorMoved`.
    /// `winit` only emits `CursorMoved` while the pointer is inside the
    /// window, so this also marks the cursor present again after a prior
    /// `CursorLeft`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn update_cursor(&mut self, position: PhysicalPosition<f64>) {
        self.physical_pos = Some((position.x, position.y));
        self.cursor_present = true;
    }

    /// Convenience updater for tests that don't want to depend on winit
    /// types — both arms feed the same internal state.
    pub fn update_cursor_raw(&mut self, x: f64, y: f64) {
        self.physical_pos = Some((x, y));
        self.cursor_present = true;
    }

    /// Whether the cursor is currently known to be inside the window.
    /// `false` before the first `CursorMoved` and after `CursorLeft`
    /// (via [`PointerState::on_cursor_left`]), even though
    /// [`PointerState::cursor_logical`] may still return the stale
    /// last-known position for in-flight gesture math.
    pub fn is_cursor_present(&self) -> bool {
        self.cursor_present
    }

    pub fn cursor_logical(&self, scale_factor: f64) -> Option<Point> {
        let (x, y) = self.physical_pos?;
        let scale = scale_factor.max(f64::EPSILON);
        Some(Point::new((x / scale) as f32, (y / scale) as f32))
    }

    /// Currently-armed node, if any. Exposed for diagnostics + tests;
    /// production callers should route through [`PointerState::on_press`]
    /// / [`PointerState::on_release`] / [`PointerState::cancel`].
    pub fn armed(&self) -> Option<NodeId> {
        self.armed
    }

    /// Node currently under the latched cursor, if any — a read-only
    /// hit-test (#192, tooltip hover trigger). Unlike
    /// [`PointerState::on_press`] / [`PointerState::on_release`], this
    /// mutates nothing: calling it any number of times in a frame (a
    /// tooltip anchor check alongside the normal press-to-arm routing) is
    /// side-effect-free, so the Codex round-10 Q4 press-to-arm contract
    /// stays untouched. Returns `None` before the first `CursorMoved`,
    /// whenever the cursor is over empty space, and — critically — after
    /// a `CursorLeft` ([`PointerState::on_cursor_left`]): without the
    /// `cursor_present` check, this would otherwise keep reporting the
    /// last node the (now-stale) latched position happened to sit over,
    /// showing a tooltip for a control the mouse has actually left.
    pub fn hovered(&self, hit_entries: &[HitTestEntry], scale_factor: f64) -> Option<NodeId> {
        if !self.cursor_present {
            return None;
        }
        let cursor = self.cursor_logical(scale_factor)?;
        hit_test(hit_entries, cursor).map(|hit| hit.node)
    }

    /// Press handler. Hit-tests `hit_entries` at `cursor` in reverse
    /// paint order and arms the topmost matching node. Returns the
    /// armed `NodeId` if the press landed on an interactive region;
    /// `None` if it landed on empty space (in which case the previously
    /// armed node, if any, is also cleared — a press on empty space
    /// cancels a stale arm).
    ///
    /// Never fires an action: per Codex round-10 Q4, activation happens
    /// on release-inside-same-node, not on press.
    pub fn on_press(&mut self, hit_entries: &[HitTestEntry], cursor: Point) -> Option<NodeId> {
        let hit = hit_test(hit_entries, cursor);
        self.armed = hit.map(|h| h.node);
        self.armed
    }

    /// Release handler. Hit-tests `hit_entries` at `cursor` and returns
    /// `Some(ClickHit)` *only if* the release lands on the same node
    /// armed by the matching press. Any other shape — release on a
    /// different node, release on empty space, release with no prior
    /// press — returns `None`.
    ///
    /// The armed slot clears unconditionally on release, win or lose,
    /// so the next event starts fresh.
    pub fn on_release(&mut self, hit_entries: &[HitTestEntry], cursor: Point) -> Option<ClickHit> {
        let armed = self.armed.take();
        let hit = hit_test(hit_entries, cursor)?;
        if armed == Some(hit.node) {
            Some(hit)
        } else {
            None
        }
    }

    /// Clear the armed slot without firing. Call from `Escape` press
    /// (user cancel) — and, bundled with [`PointerState::on_cursor_left`],
    /// from `CursorLeft`. Does **not** touch `cursor_present`: Escape
    /// does not move the mouse out of the window, so a hover query must
    /// keep reporting whatever is actually under the cursor.
    pub fn cancel(&mut self) {
        self.armed = None;
    }

    /// Mouse left the window entirely. Clears the armed slot (no fire —
    /// same as [`PointerState::cancel`]) **and** marks the cursor
    /// absent, so [`PointerState::hovered`] stops reporting a stale hover
    /// once the pointer has actually left. Deliberately leaves
    /// `physical_pos` itself untouched — see that field's doc for why a
    /// release that arrives before the next `CursorMoved` still needs it
    /// (review P2#1, gesture ownership is a separate, unaffected
    /// concern from hover).
    pub fn on_cursor_left(&mut self) {
        self.armed = None;
        self.cursor_present = false;
    }
}

/// Convert a raw `winit::ElementState + MouseButton` pair to a typed
/// `Option<ElementState>`, filtering out non-left buttons. Lets the
/// event-loop handler stay terse:
///
/// ```ignore
/// if let Some(state) = left_button_state(button, state) { ... }
/// ```
#[cfg(not(target_arch = "wasm32"))]
pub fn left_button_state(button: MouseButton, state: ElementState) -> Option<ElementState> {
    (button == MouseButton::Left).then_some(state)
}

/// Result of a hit-test that found a target. The caller fires `action`
/// through the tree's `ActionRegistry`. Held separately from
/// [`HitTestEntry`] so the caller doesn't accidentally re-borrow the
/// per-frame vec while running the action closure (anti-pattern
/// carry-forward from Sprint 4).
///
/// Field names mirror the round-10 §"Concrete Shape" sketch's
/// [`HitTestEntry`] (`node`, `action`).
#[derive(Debug, Clone, Copy)]
pub struct ClickHit {
    pub node: NodeId,
    pub action: Option<ActionId>,
}

/// Reverse paint-order hit-test. Iterates `hit_entries` from the end
/// (latest-painted = topmost) and returns the first containing entry, if
/// any. A disabled entry stops traversal and returns `None`, so controls
/// beneath its painted silhouette cannot hover or activate.
///
/// Uses [`rect_contains_rounded`] rather than a plain bounding-box test
/// (#176): a rounded control's rendered silhouette is chamfered at the
/// corners, and a plain rect test would register a hit in the
/// triangular sliver the renderer never paints. Carrying `corner_radii`
/// on [`HitTestEntry`] keeps the hit region pixel-exact to what's drawn.
///
/// Cloning the `ActionId` out of the entry lets the caller drop the
/// `&[HitTestEntry]` borrow before invoking the action, avoiding any
/// chance of borrowing the per-frame vec across an action that itself
/// rebuilds the tree.
pub fn hit_test(hit_entries: &[HitTestEntry], cursor: Point) -> Option<ClickHit> {
    hit_entry(hit_entries, cursor)
        .filter(|entry| !entry.disabled)
        .map(|entry| ClickHit {
            node: entry.node,
            action: entry.action,
        })
}

/// Topmost painted hit region, including inert blockers. Input routers use
/// this to consume a blocked gesture without arming or exposing a hover.
///
/// `clip_rect` (#349 review round 3) is a separate, always-hard
/// rectangular bound a `ScrollArea` ancestor may set — tested with a
/// plain [`rect_contains`], never [`rect_contains_rounded`], since a clip
/// edge is never meant to look rounded regardless of how the silhouette
/// itself is shaped. `entry.rect`/`entry.corner_radii` are always the
/// entry's true, full-size painted silhouette, tested at their real
/// values independent of how much of it a clip bound actually covers —
/// see [`HitTestEntry::clip_rect`]'s own doc comment for why shrinking
/// either to fit a clip rect is the wrong shape.
pub(crate) fn hit_entry(hit_entries: &[HitTestEntry], cursor: Point) -> Option<&HitTestEntry> {
    hit_entries.iter().rev().find(|entry| {
        entry
            .clip_rect
            .is_none_or(|clip| rect_contains(clip, cursor))
            && rect_contains_rounded(entry.rect, entry.corner_radii, cursor)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{CornerRadii, Rect, Size};
    use mikui_runtime::ActionId as RtActionId;
    use mikui_runtime::NodeId;

    fn entry_with_action(
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        idx: u32,
        action: Option<RtActionId>,
    ) -> HitTestEntry {
        HitTestEntry {
            disabled: false,
            rect: Rect::new(Point::new(x, y), Size::new(w, h)),
            node: NodeId::from_raw(idx, 0),
            action,
            corner_radii: CornerRadii::all(0.0),
            clip_rect: None,
        }
    }

    fn entry(x: f32, y: f32, w: f32, h: f32, idx: u32) -> HitTestEntry {
        entry_with_action(x, y, w, h, idx, None)
    }

    fn entry_with_radius(x: f32, y: f32, w: f32, h: f32, idx: u32, radius: f32) -> HitTestEntry {
        HitTestEntry {
            disabled: false,
            corner_radii: CornerRadii::all(radius),
            ..entry(x, y, w, h, idx)
        }
    }

    /// Like [`entry_with_radius`], but with a `clip_rect` set (#349 review
    /// round 3) — for tests that need a `ScrollArea` ancestor's clip bound
    /// distinct from the entry's own real, painted rect/radii.
    fn entry_with_radius_and_clip(
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        idx: u32,
        radius: f32,
        clip_rect: Rect,
    ) -> HitTestEntry {
        HitTestEntry {
            clip_rect: Some(clip_rect),
            ..entry_with_radius(x, y, w, h, idx, radius)
        }
    }

    #[test]
    fn cursor_logical_scales_by_dpi() {
        let mut p = PointerState::new();
        p.update_cursor_raw(200.0, 100.0);
        let logical = p.cursor_logical(2.0).expect("cursor set");
        assert_eq!(logical, Point::new(100.0, 50.0));
    }

    #[test]
    fn cursor_logical_is_none_before_first_move() {
        let p = PointerState::new();
        assert!(p.cursor_logical(1.0).is_none());
    }

    #[test]
    fn hit_test_returns_none_when_cursor_misses_every_rect() {
        let entries = vec![entry(0.0, 0.0, 10.0, 10.0, 1)];
        assert!(hit_test(&entries, Point::new(50.0, 50.0)).is_none());
    }

    #[test]
    fn hit_test_picks_topmost_on_overlap() {
        // Two overlapping buttons; the second one was painted later
        // (further down the vec) so the reverse iterator must surface it.
        let entries = vec![
            entry(0.0, 0.0, 100.0, 100.0, 1),
            entry(20.0, 20.0, 40.0, 40.0, 2),
        ];
        let hit = hit_test(&entries, Point::new(30.0, 30.0)).expect("inside both");
        assert_eq!(hit.node, NodeId::from_raw(2, 0));
    }

    #[test]
    fn hit_test_rejects_rounded_corner_clip_zone() {
        // #176: a 40x40 button with a 20px corner radius must not register
        // a hit in the triangular sliver the renderer chamfers away from
        // the top-left quarter-circle, even though it's inside the plain
        // bounding box.
        let entries = vec![entry_with_radius(0.0, 0.0, 40.0, 40.0, 1, 20.0)];
        assert!(
            hit_test(&entries, Point::new(2.0, 2.0)).is_none(),
            "clipped-off corner pixel must miss"
        );
        assert!(
            hit_test(&entries, Point::new(20.0, 20.0)).is_some(),
            "the control's center must still hit"
        );
    }

    /// #349 review round 3, shallow-clip repro: a control barely clipped
    /// by a `ScrollArea` ancestor's box must still reject a click in its
    /// *real* corner's chamfered-off sliver, even though that sliver sits
    /// right next to the clip boundary. An earlier (round 2) fix shrank
    /// the entry's `rect` to the clip intersection and zeroed only the
    /// corners on edges that got clipped — correct in spirit, but
    /// `rect_contains_rounded`'s own `max_r` clamp still ran against that
    /// *shrunk* rect's height, so a corner only 1px into the clip (almost
    /// entirely still painted-rounded) got its exclusion zone computed
    /// against a near-zero-height rect instead of its real size,
    /// wrongly admitting clicks like this one.
    ///
    /// Reviewer's confirmed repro: a 100×36 control with an 8px radius,
    /// spanning y=29..65 (so only its bottom 1px is clipped by a box
    /// ending at y=64) — a click at (0.5, 63.5), 0.5px into the real
    /// corner, 1.5px shy of the clip boundary, must still miss.
    #[test]
    fn hit_test_rejects_a_barely_clipped_controls_real_corner_sliver() {
        let clip_rect = Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 64.0));
        let entries = vec![entry_with_radius_and_clip(
            0.0, 29.0, 100.0, 36.0, 1, 8.0, clip_rect,
        )];
        assert!(
            hit_test(&entries, Point::new(0.5, 63.5)).is_none(),
            "a click in the real corner's chamfered sliver must miss even \
             though the control is barely clipped there"
        );
        // Sanity: the control is still hit-testable at all (not dropped
        // entirely) — its center, well inside both the clip and the
        // rounded shape, must hit.
        assert!(
            hit_test(&entries, Point::new(50.0, 47.0)).is_some(),
            "the barely-clipped control's own center must still hit"
        );
    }

    /// #349 review round 3, deep-clip repro: an *untouched* corner's real
    /// radius must not shrink just because most of the control got
    /// clipped away elsewhere. The round-2 fix above shrank `rect` itself
    /// to the clip intersection before testing — so `rect_contains_rounded`'s
    /// `max_r = min(rect.width, rect.height) * 0.5` clamp was computed
    /// against the short *remaining visible band*, not the control's real
    /// size, shrinking even a corner the clip never touched.
    ///
    /// A 40×80 control with an 8px top-left radius, clipped down to an
    /// 8px-tall visible band at its (unclipped) top — if hit-tested
    /// against that 8px-tall shrunk rect, `max_r` clamps to
    /// `min(40, 8) * 0.5 = 4`, not the real 8, moving the corner's own
    /// exclusion circle inward. A click at (5.0, 0.5) sits outside the
    /// real 8px circle (a genuine miss) but outside the *clamped* 4px
    /// corner-box test entirely too (`5.0 >= 4.0`), which skips the
    /// exclusion check altogether and wrongly falls through to a hit.
    #[test]
    fn hit_test_does_not_shrink_an_untouched_corners_radius_by_the_clips_remaining_band() {
        let clip_rect = Rect::new(Point::new(0.0, 0.0), Size::new(40.0, 8.0));
        let entries = vec![entry_with_radius_and_clip(
            0.0, 0.0, 40.0, 80.0, 1, 8.0, clip_rect,
        )];
        assert!(
            hit_test(&entries, Point::new(5.0, 0.5)).is_none(),
            "a click just outside the real (unshrunk) top-left corner's \
             circle must miss, not fall through a radius clamped to the \
             clip's short remaining band"
        );
    }

    #[test]
    fn hit_test_falls_through_to_underlying_when_overlap_misses() {
        let entries = vec![
            entry(0.0, 0.0, 100.0, 100.0, 1),
            entry(80.0, 80.0, 10.0, 10.0, 2),
        ];
        let hit = hit_test(&entries, Point::new(30.0, 30.0)).expect("inside outer only");
        assert_eq!(hit.node, NodeId::from_raw(1, 0));
    }

    // ---- hover query (#192 tooltip trigger) ----

    #[test]
    fn hovered_is_none_before_first_cursor_move() {
        let entries = vec![entry(0.0, 0.0, 100.0, 100.0, 1)];
        let p = PointerState::new();
        assert!(p.hovered(&entries, 1.0).is_none());
    }

    #[test]
    fn hovered_returns_node_under_cursor() {
        let entries = vec![entry(0.0, 0.0, 100.0, 100.0, 1)];
        let mut p = PointerState::new();
        p.update_cursor_raw(50.0, 50.0);
        assert_eq!(p.hovered(&entries, 1.0), Some(NodeId::from_raw(1, 0)));
    }

    #[test]
    fn hovered_is_none_over_empty_space() {
        let entries = vec![entry(0.0, 0.0, 50.0, 50.0, 1)];
        let mut p = PointerState::new();
        p.update_cursor_raw(500.0, 500.0);
        assert!(p.hovered(&entries, 1.0).is_none());
    }

    #[test]
    fn hovered_does_not_arm_or_disturb_the_press_state() {
        // A tooltip anchor check must be a pure query — it must not arm a
        // node the way `on_press` does, or a later release could fire a
        // click the user never pressed.
        let entries = vec![entry(0.0, 0.0, 100.0, 100.0, 1)];
        let mut p = PointerState::new();
        p.update_cursor_raw(50.0, 50.0);
        p.hovered(&entries, 1.0);
        assert!(p.armed().is_none());
    }

    #[test]
    fn hovered_is_none_after_cursor_left() {
        // Without the `cursor_present` flag, `hovered()` would keep
        // reporting the node under the *stale* latched position even
        // after the mouse has actually left the window.
        let entries = vec![entry(0.0, 0.0, 100.0, 100.0, 1)];
        let mut p = PointerState::new();
        p.update_cursor_raw(50.0, 50.0);
        assert_eq!(p.hovered(&entries, 1.0), Some(NodeId::from_raw(1, 0)));

        p.on_cursor_left();
        assert!(
            p.hovered(&entries, 1.0).is_none(),
            "a tooltip must not keep showing once the cursor has left the window"
        );
    }

    #[test]
    fn on_cursor_left_keeps_the_latched_position_for_gesture_math() {
        // `cursor_logical` (what press/release math reads) must stay
        // available after `CursorLeft` — only the hover-facing
        // `cursor_present` flag changes. See `PointerState::physical_pos`'s
        // doc for why: a release arriving before the next `CursorMoved`
        // still needs the last-known position to resolve gesture
        // ownership (review P2#1).
        let mut p = PointerState::new();
        p.update_cursor_raw(50.0, 50.0);
        p.on_cursor_left();
        assert_eq!(p.cursor_logical(1.0), Some(Point::new(50.0, 50.0)));
    }

    #[test]
    fn cancel_does_not_clear_cursor_presence() {
        // `cancel()` is also the Escape-key path, which does not move
        // the mouse out of the window — a hover query must keep
        // reflecting reality, unlike after a real `CursorLeft`.
        let entries = vec![entry(0.0, 0.0, 100.0, 100.0, 1)];
        let mut p = PointerState::new();
        p.update_cursor_raw(50.0, 50.0);
        p.cancel();
        assert_eq!(p.hovered(&entries, 1.0), Some(NodeId::from_raw(1, 0)));
    }

    #[test]
    fn is_cursor_present_tracks_move_and_leave() {
        let mut p = PointerState::new();
        assert!(!p.is_cursor_present());
        p.update_cursor_raw(1.0, 1.0);
        assert!(p.is_cursor_present());
        p.on_cursor_left();
        assert!(!p.is_cursor_present());
    }

    // ---- press-to-arm state machine (Codex round-10 Q4 contract) ----

    #[test]
    fn arm_release_same_node_fires() {
        let entries = vec![entry(0.0, 0.0, 100.0, 100.0, 1)];
        let mut p = PointerState::new();
        let armed = p.on_press(&entries, Point::new(50.0, 50.0));
        assert_eq!(armed, Some(NodeId::from_raw(1, 0)));
        let click = p
            .on_release(&entries, Point::new(60.0, 60.0))
            .expect("release on armed node fires");
        assert_eq!(click.node, NodeId::from_raw(1, 0));
        assert!(p.armed().is_none(), "release clears the armed slot");
    }

    #[test]
    fn arm_release_different_node_no_fire() {
        let entries = vec![
            entry(0.0, 0.0, 50.0, 50.0, 1),
            entry(100.0, 100.0, 50.0, 50.0, 2),
        ];
        let mut p = PointerState::new();
        let armed = p.on_press(&entries, Point::new(20.0, 20.0));
        assert_eq!(armed, Some(NodeId::from_raw(1, 0)));
        let click = p.on_release(&entries, Point::new(120.0, 120.0));
        assert!(click.is_none(), "release on different node must not fire");
        assert!(p.armed().is_none(), "release clears the armed slot");
    }

    #[test]
    fn arm_release_on_empty_space_no_fire() {
        let entries = vec![entry(0.0, 0.0, 50.0, 50.0, 1)];
        let mut p = PointerState::new();
        p.on_press(&entries, Point::new(20.0, 20.0));
        let click = p.on_release(&entries, Point::new(200.0, 200.0));
        assert!(click.is_none(), "release on empty space must not fire");
        assert!(p.armed().is_none());
    }

    #[test]
    fn arm_cursor_leave_no_fire() {
        let entries = vec![entry(0.0, 0.0, 100.0, 100.0, 1)];
        let mut p = PointerState::new();
        p.on_press(&entries, Point::new(50.0, 50.0));
        // Mouse leaves the window before release.
        p.cancel();
        assert!(p.armed().is_none(), "CursorLeft cancels the armed slot");
        // A subsequent release (when the user re-enters and releases the
        // button somewhere) must NOT fire.
        let click = p.on_release(&entries, Point::new(50.0, 50.0));
        assert!(
            click.is_none(),
            "release after cancel must not fire even if cursor lands on the previously armed node"
        );
    }

    #[test]
    fn arm_escape_no_fire() {
        let entries = vec![entry(0.0, 0.0, 100.0, 100.0, 1)];
        let mut p = PointerState::new();
        p.on_press(&entries, Point::new(50.0, 50.0));
        // User presses Escape — host calls cancel() from the keyboard handler.
        p.cancel();
        assert!(p.armed().is_none());
        let click = p.on_release(&entries, Point::new(50.0, 50.0));
        assert!(
            click.is_none(),
            "Escape-cancelled press must not fire on release"
        );
    }

    #[test]
    fn release_with_no_arm_no_fire() {
        let entries = vec![entry(0.0, 0.0, 100.0, 100.0, 1)];
        let mut p = PointerState::new();
        // No prior press; e.g. mouse re-enters the window with the button
        // held and the OS surfaces a release.
        let click = p.on_release(&entries, Point::new(50.0, 50.0));
        assert!(click.is_none(), "release with no armed node must not fire");
    }

    #[test]
    fn press_on_empty_space_clears_stale_arm() {
        // Defensive: if a previous press armed a node and (somehow) no
        // release was seen, a new press on empty space should clear the
        // stale arm so a later release cannot fire it.
        let entries = vec![entry(0.0, 0.0, 50.0, 50.0, 1)];
        let mut p = PointerState::new();
        p.on_press(&entries, Point::new(20.0, 20.0));
        let armed = p.on_press(&entries, Point::new(200.0, 200.0));
        assert!(armed.is_none());
        assert!(p.armed().is_none());
    }
}
