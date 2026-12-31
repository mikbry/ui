//! Pointer routing for the wgpu backend.
//! Converts winit cursor and mouse events into press, arm, hit-test, and
//! activation behavior over the current frame's interactive regions.
//!
//! Translates raw `winit::WindowEvent`s into a press-to-arm activation
//! model:
//!
//! 1. **Press** at `(x, y)` — hit-test the per-frame `Vec<HitTestEntry>`
//!    in reverse paint order. If the cursor lands on an entry, **arm**
//!    that `NodeId`. Tree-backed Selects arm only their trigger or the
//!    enabled option under the pointer. No action fires yet.
//! 2. **Release** at `(x, y)` — hit-test again. The action fires only if
//!    the release lands on the same armed target. If the release lands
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

#[cfg(native_shell)]
use crate::platform::PhysicalPosition;
#[cfg(native_shell)]
use crate::platform::{ElementState, MouseButton};

use mikui_runtime::{ActionId, AppTree, NodeId, NodeKind};
use mikui_text::{FontId, TextSystem};

use crate::components::{caret_for_x, word_click_byte_at_x};

/// A Button-style release gesture shared by native and WebGPU canvas input.
/// Eligibility is observed at projection and again before release; value and
/// handler changes do not invalidate a held Toggle. A held MenuList captures
/// its selected index and ordered labels; any observed selection/item edit
/// cancels rather than activating a different slot on release.
pub struct KeyboardActivation {
    kind: ActivationKind,
    button: mikui_core::headless::Button,
    menu_selection: Option<(serde_json::Value, usize)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActivationKind {
    Button,
    Toggle,
    ToggleButton,
    MenuList,
    NavigationControl,
}

impl KeyboardActivation {
    fn kind(tree: &AppTree, id: NodeId, width: f32) -> Option<ActivationKind> {
        let open = mikui_core::components::alert_dialog::open_trigger_ids(tree);
        if !open.is_empty()
            && !open.iter().any(|&trigger| {
                mikui_core::components::alert_dialog::trigger_for(tree, id) == Some(trigger)
            })
        {
            return None;
        }
        // Check attachment as well as generation and responsive visibility.
        // Raw node edits are supported: only states observed here matter.
        let mut current = id;
        for _ in 0..tree.len() {
            let node = tree.get(current)?;
            if tree.is_node_hidden_at(node, width) {
                return None;
            }
            if current == tree.root() {
                let node = tree.get(id)?;
                if crate::components::navigation_menu::retained::enabled(node) {
                    return Some(ActivationKind::NavigationControl);
                }
                if mikui_core::components::toggle_group::enabled(tree, id) {
                    return Some(ActivationKind::ToggleButton);
                }
                if mikui_core::headless::button::PressAction::enabled(tree, id).is_some() {
                    return Some(ActivationKind::Button);
                }
                return match &node.kind {
                    NodeKind::Button(b) if !b.disabled && b.on_press.is_some() => {
                        Some(ActivationKind::Button)
                    }
                    NodeKind::Custom { type_name, props }
                        if type_name == "menu_list"
                            && mikui_core::components::menu_list::model(props)
                                .selected_index()
                                .is_some() =>
                    {
                        Some(ActivationKind::MenuList)
                    }
                    NodeKind::Custom { type_name, props }
                        if type_name == "toggle"
                            && !props
                                .get("disabled")
                                .and_then(|v| v.as_bool())
                                .unwrap_or(false) =>
                    {
                        Some(ActivationKind::Toggle)
                    }
                    _ => None,
                };
            }
            let parent = node.parent?;
            if !tree.get(parent)?.children.contains(&current) {
                return None;
            }
            current = parent;
        }
        None
    }

    /// Whether this is an enabled, visible, attached release target.
    pub fn is_actionable(tree: &AppTree, id: NodeId, width: f32) -> bool {
        Self::kind(tree, id, width).is_some()
    }

    /// Arm Enter/Space using the existing headless Button release semantics.
    pub fn new(tree: &AppTree, id: NodeId, width: f32, key: &str) -> Option<Self> {
        use mikui_core::headless::KeyboardInteractable;
        let kind = Self::kind(tree, id, width)?;
        let mut button = mikui_core::headless::Button::builder().build();
        button.handle_key_down(key);
        let menu_selection = if kind == ActivationKind::MenuList {
            let NodeKind::Custom { props, .. } = &tree.get(id)?.kind else {
                return None;
            };
            Some((
                props["items"].clone(),
                mikui_core::components::menu_list::model(props).selected_index()?,
            ))
        } else {
            None
        };
        button.is_pressed().then_some(Self {
            kind,
            button,
            menu_selection,
        })
    }

    /// Reconcile against current identity, eligibility and focus.
    pub fn is_valid(&self, tree: &AppTree, id: NodeId, focus: Option<NodeId>, width: f32) -> bool {
        focus == Some(id) && Self::kind(tree, id, width) == Some(self.kind)
            && self.menu_selection.as_ref().is_none_or(|(items, index)| {
                matches!(tree.get(id).map(|node| &node.kind), Some(NodeKind::Custom { props, .. })
                    if &props["items"] == items
                        && mikui_core::components::menu_list::model(props).selected_index() == Some(*index)
                        && !mikui_core::components::menu_list::item_is_disabled(props, *index))
            })
    }

    /// Commit against live props. `Some(None)` means a handlerless control
    /// activated; `None` means the gesture was cancelled. Dispatch belongs to
    /// the caller so user callbacks run outside any mutable tree borrow.
    pub fn release(
        mut self,
        tree: &mut AppTree,
        id: NodeId,
        focus: Option<NodeId>,
        width: f32,
        key: &str,
    ) -> Option<Option<ActionId>> {
        use mikui_core::headless::KeyboardInteractable;
        if !self.is_valid(tree, id, focus, width) {
            return None;
        }
        self.button.handle_key_up(key);
        if self.button.is_pressed() {
            return None;
        }
        Some(match self.kind {
            ActivationKind::NavigationControl => None,
            ActivationKind::ToggleButton => {
                return mikui_core::components::toggle_group::activate(tree, id)
            }
            ActivationKind::Toggle => mikui_core::components::toggle::activate(tree, id),
            ActivationKind::MenuList => {
                return mikui_core::components::menu_list::activate(
                    tree,
                    id,
                    self.menu_selection?.1,
                )
            }
            ActivationKind::Button => {
                if mikui_core::components::calendar::activate(tree, id).is_some() {
                    return Some(None);
                }
                match &tree.get(id)?.kind {
                    NodeKind::Button(button) => button.on_press,
                    NodeKind::View(_) => Some(mikui_core::headless::button::PressAction::enabled(
                        tree, id,
                    )?),
                    _ => return None,
                }
            }
        })
    }
}
use crate::theme::WgpuTheme;
use crate::types::{rect_contains, rect_contains_rounded, Point, Rect};
use crate::walker::HitTestEntry;

// A Select has one focus stop and separate trigger and option targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PressTarget {
    Node,
    Trigger,
    Option(usize),
    Inert,
}

/// A painted, overflowing choice list. Offsets in host input are logical pixels.
#[derive(Clone, Copy)]
pub struct ChoiceScroll {
    node: NodeId,
    row_height: f32,
    capacity: usize,
    pub offset: f32,
}

impl ChoiceScroll {
    pub fn new(tree: &AppTree, node: NodeId, rect: Rect) -> Option<Self> {
        let row_height = tree
            .presentation::<mikui_style::element::ChoiceField>(node)?
            .row_height;
        let capacity = (rect.size.height / row_height).round() as usize;
        let offset =
            mikui_core::components::select::popup_offset(tree, node, capacity)? * row_height;
        Some(Self {
            node,
            row_height,
            capacity,
            offset,
        })
    }

    pub fn at(tree: &AppTree, hits: &[HitTestEntry], point: Point) -> Option<Self> {
        let hit = hit_test(hits, point)?;
        let rect = hit.value_rect?;
        if !crate::types::rect_contains(rect, hit.local_cursor.unwrap_or(point)) {
            return None;
        }
        Self::new(tree, hit.node, rect)
    }

    pub fn height(self) -> f32 {
        self.capacity as f32 * self.row_height
    }

    pub fn scroll_to(self, tree: &mut AppTree, offset: f32) {
        mikui_core::components::select::scroll_popup(
            tree,
            self.node,
            self.capacity,
            offset / self.row_height,
        );
    }

    pub fn wheel(self, tree: &mut AppTree, delta: crate::WheelDelta) {
        let dy = match delta {
            crate::WheelDelta::Lines(lines) => lines * self.row_height,
            crate::WheelDelta::Pixels(px) => px,
        };
        self.scroll_to(tree, self.offset + dy);
    }
}

/// Where an open Select painted its rows: the top of the first, their height
/// and how many fit. `rect` is the floating list, or the whole control when
/// the list is in flow.
pub(crate) fn select_row_geometry(
    tree: &AppTree,
    node: NodeId,
    props: &serde_json::Value,
    rect: Rect,
) -> (f32, f32, usize) {
    match tree.presentation::<mikui_style::element::ChoiceField>(node) {
        Some(field) => (
            rect.origin.y,
            field.row_height,
            (rect.size.height / field.row_height).round() as usize,
        ),
        None => (
            rect.origin.y + crate::components::select::trigger_height(props),
            crate::components::SELECT_OPTION_ROW_HEIGHT_PX,
            usize::MAX,
        ),
    }
}

fn select_target(
    tree: &AppTree,
    hit: ClickHit,
    props: &serde_json::Value,
    cursor: Point,
) -> PressTarget {
    use mikui_core::components::select::{self, Row};
    let node = hit.node;
    let rect = hit.value_rect.unwrap_or(hit.rect);
    if props["disabled"] == true {
        return PressTarget::Inert;
    }
    let floating = tree
        .presentation::<mikui_style::element::ChoiceField>(node)
        .is_some();
    if floating
        && (hit.value_rect.is_none()
            || props["open"] != true
            || cursor.y < rect.origin.y
            || cursor.y >= rect.height_end())
    {
        return PressTarget::Trigger;
    }
    let (top, row_height, capacity) = select_row_geometry(tree, node, props, rect);
    if !floating && cursor.y < top {
        return PressTarget::Trigger;
    }
    let row = ((cursor.y - top) / row_height) as usize;
    match select::popup_rows(tree, node, props, capacity).nth(row) {
        Some(Row::Option {
            index,
            disabled: false,
            ..
        }) if props["open"] == true => PressTarget::Option(index),
        _ => PressTarget::Inert,
    }
}

fn press_target(tree: Option<&AppTree>, hit: ClickHit, cursor: Point) -> PressTarget {
    let cursor = hit.local_cursor.unwrap_or(cursor);
    match tree
        .and_then(|tree| tree.get(hit.node))
        .map(|node| &node.kind)
    {
        Some(NodeKind::Custom { type_name, props }) if type_name == "select" => tree
            .map_or(PressTarget::Inert, |tree| {
                select_target(tree, hit, props, cursor)
            }),
        Some(NodeKind::Custom { type_name, props })
            if type_name == "chart" && hit.value_rect.is_some() =>
        {
            let count = props["series"].as_array().map_or(0, Vec::len);
            PressTarget::Option(segment_index_at(hit.rect, cursor.x, count))
        }
        _ => PressTarget::Node,
    }
}

/// The control at `point`, and the part of it that a press there would take.
pub(crate) fn part_at(
    hits: &[HitTestEntry],
    point: Point,
    tree: Option<&AppTree>,
) -> Option<(NodeId, PressTarget)> {
    hit_test(hits, point).map(|hit| (hit.node, press_target(tree, hit, point)))
}

/// Latched cursor and press state, shared by native and canvas input.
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
    /// Remember inert presses for focus only. They never arm a click.
    pressed: Option<(NodeId, PressTarget)>,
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
    #[cfg(native_shell)]
    pub fn update_cursor(&mut self, position: PhysicalPosition<f64>) {
        self.physical_pos = Some((position.x, position.y));
        self.cursor_present = true;
    }

    /// Put the latched position back to that of `before`. Whether the cursor is
    /// in the window stays as it is.
    #[cfg(native_shell)]
    pub(crate) fn restore_position(&mut self, before: PointerState) {
        self.physical_pos = before.physical_pos;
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
        let (node, target) = self.pressed?;
        (target != PressTarget::Inert).then_some(node)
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
    pub fn present_cursor(&self, scale_factor: f64) -> Option<Point> {
        self.cursor_present
            .then(|| self.cursor_logical(scale_factor))
            .flatten()
    }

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
        self.on_press_with_tree(hit_entries, cursor, None)
    }

    /// Resolve the pressed part of a composite control in the current tree.
    pub fn on_press_with_tree(
        &mut self,
        hit_entries: &[HitTestEntry],
        cursor: Point,
        tree: Option<&AppTree>,
    ) -> Option<NodeId> {
        self.pressed = part_at(hit_entries, cursor, tree);
        self.armed()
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
        self.on_release_with_tree(hit_entries, cursor, None).1
    }

    /// Return the focus target and the independently eligible click. A drag
    /// between rows stays within the Select without activating either row.
    pub fn on_release_with_tree(
        &mut self,
        hit_entries: &[HitTestEntry],
        cursor: Point,
        tree: Option<&AppTree>,
    ) -> (Option<NodeId>, Option<ClickHit>) {
        let pressed = self.pressed.take();
        let Some(hit) = hit_test(hit_entries, cursor) else {
            return (None, None);
        };
        let Some((node, target)) = pressed.filter(|(node, _)| *node == hit.node) else {
            return (None, None);
        };
        let matches = target != PressTarget::Inert && target == press_target(tree, hit, cursor);
        (Some(node), matches.then_some(hit))
    }

    /// Clear the armed slot without firing. Call from `Escape` press
    /// (user cancel) — and, bundled with [`PointerState::on_cursor_left`],
    /// from `CursorLeft`. Does **not** touch `cursor_present`: Escape
    /// does not move the mouse out of the window, so a hover query must
    /// keep reporting whatever is actually under the cursor.
    pub fn cancel(&mut self) {
        self.pressed = None;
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
        self.pressed = None;
        self.cursor_present = false;
    }

    /// The cursor icon to show for the pointer's current position (#445):
    /// `Default` before the first `CursorMoved`/`pointermove` and after
    /// [`PointerState::on_cursor_left`] (same `cursor_present` guard as
    /// [`PointerState::hovered`], for the same reason — a stale latched
    /// position must not keep reporting whatever it used to sit over once
    /// the pointer has actually left), otherwise [`cursor_for_hit`] at the
    /// latched position. Read-only, like `hovered` — safe to call every
    /// frame regardless of whether anything else in this module's
    /// press-to-arm contract is mid-gesture.
    pub fn cursor_icon(
        &self,
        tree: &AppTree,
        hit_entries: &[HitTestEntry],
        scale_factor: f64,
    ) -> PointerCursor {
        if !self.cursor_present {
            return PointerCursor::Default;
        }
        let Some(cursor) = self.cursor_logical(scale_factor) else {
            return PointerCursor::Default;
        };
        cursor_for_hit(tree, hit_entries, cursor)
    }
}

/// Cursor icon the host (a browser `<canvas>` or a native OS window)
/// should show for whatever's under the pointer (#445): `Text` over a
/// live `TextField`, `Pointer` over any other hit that still carries a
/// live `action` (an enabled `Button`), `Default` everywhere else — a
/// miss, a disabled entry's painted blocker ([`hit_test`] already
/// excludes those from ever reaching here), or an enabled entry with no
/// action (hover-only chrome with nothing to click, e.g. a plain `View`
/// or `ScrollArea` hit purely for its own silhouette).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PointerCursor {
    #[default]
    Default,
    Pointer,
    Text,
}

/// Resolves [`PointerCursor`] for `cursor`'s current hit-test — the pure
/// classification [`PointerState::cursor_icon`] delegates to, shared by
/// both backends (#445): `mikui-web`'s canvas module writes the result
/// through `web_sys`'s CSS `cursor` property, the native `WgpuApp`
/// through `winit::window::Window::set_cursor`. Delegates the hit itself
/// to [`hit_test`] (same reverse-paint-order, disabled-blocks-traversal
/// contract every other pointer routing in this module shares) rather
/// than re-deriving it, so a `TextField`/`Button` cursor can never
/// disagree with what a click at the same point would actually hit.
pub fn cursor_for_hit(
    tree: &AppTree,
    hit_entries: &[HitTestEntry],
    cursor: Point,
) -> PointerCursor {
    let Some(hit) = hit_test(hit_entries, cursor) else {
        return PointerCursor::Default;
    };
    let node_kind = tree.get(hit.node).map(|node| &node.kind);
    if matches!(node_kind, Some(NodeKind::Button(button)) if button.details.as_ref().is_some_and(|d| d.href.is_none()
        && mikui_style::button::sized(d.size.map(mikui_runtime::ButtonSize::as_str), d.has_adornments(), false).is_some()))
    {
        return PointerCursor::Default;
    }
    if matches!(node_kind, Some(NodeKind::TextField(_))) {
        return PointerCursor::Text;
    }
    // #580/#597: a dynamically-activated Custom node's HitTestEntry
    // always carries `action: None` (see `dispatch_custom_click`'s own
    // doc) — the real action/value is resolved at click time, not
    // stored on the hit entry — so `hit.action.is_some()` alone would
    // wrongly show the default cursor over a perfectly clickable one.
    let is_dynamic = matches!(
        node_kind,
        Some(NodeKind::Custom { type_name, .. }) if is_dynamically_activated_custom(type_name)
    );
    if hit.action.is_some()
        || is_dynamic
        || tree
            .get(hit.node)
            .is_some_and(crate::components::navigation_menu::retained::enabled)
    {
        PointerCursor::Pointer
    } else {
        PointerCursor::Default
    }
}

/// `type_name`s of `NodeKind::Custom` nodes whose real activation
/// [`dispatch_custom_click`] resolves dynamically (through the node's own
/// `mikui_core::components::*` core helper) rather than a fixed
/// `HitTestEntry::action` — a `"toggle"`'s outcome depends on which way
/// it's about to flip, a `"segmented_select"`'s on which segment the
/// cursor is over, neither of which a render-time hit entry can carry.
/// [`cursor_for_hit`] and [`dispatch_custom_click`] both delegate to this
/// one predicate so the two can't silently drift apart — the Toggle-only
/// bug the review before this one reproduced (canvas mode fired
/// `click.action` directly instead) was exactly two call sites hand-
/// copying the same `type_name == "toggle"` check and it only being
/// applied to one of them.
fn is_dynamically_activated_custom(type_name: &str) -> bool {
    matches!(
        type_name,
        "toggle"
            | "toggle_button"
            | "menu_list"
            | "checkbox"
            | "segmented_select"
            | "radio_group"
            | "tabs"
            | "chart"
            | "slider"
            | "select"
    )
}

/// Index of the segment at `cursor_x` within a `"segmented_select"`'s
/// whole-track `hit_rect` — a single `HitTestEntry` covers every segment
/// at once (unlike one-entry-per-segment, which would collapse every
/// segment's `ClickHit::node` to the same id anyway, carrying no way to
/// tell them apart), so which segment was actually clicked is worked out
/// here from the release position instead. Clamped to the last option
/// rather than panicking/wrapping when the cursor sits exactly on (or a
/// hair past, from float error) the track's right edge.
fn segment_index_at(hit_rect: Rect, cursor_x: f32, option_count: usize) -> usize {
    if option_count == 0 || hit_rect.size.width <= 0.0 {
        return 0;
    }
    let fraction = ((cursor_x - hit_rect.origin.x) / hit_rect.size.width).clamp(0.0, 1.0);
    ((fraction * option_count as f32) as usize).min(option_count - 1)
}

/// Same reasoning as [`segment_index_at`], for `"radio_group"`'s vertical
/// stack of rows instead of a horizontal track — divides `hit_rect`'s
/// *height* into `option_count` equal rows and clamps the same way.
fn row_index_at(hit_rect: Rect, cursor_y: f32, option_count: usize) -> usize {
    if option_count == 0 || hit_rect.size.height <= 0.0 {
        return 0;
    }
    let fraction = ((cursor_y - hit_rect.origin.y) / hit_rect.size.height).clamp(0.0, 1.0);
    ((fraction * option_count as f32) as usize).min(option_count - 1)
}

/// Route a click on `node` through its own "dynamically activated"
/// Custom-node core helper (`mikui_core::components::toggle::activate`,
/// `segmented_select::select`, …) instead of reading `ClickHit::action` —
/// the real action (or a value write-back with no action at all) depends
/// on where/how the click landed, not something a `HitTestEntry` can
/// carry fixed at render time. `hit_rect`/`cursor` (the matched entry's
/// rect and the release position, both already in `ClickHit`/the
/// release handler) are what a `"segmented_select"` needs to work out
/// *which* segment was clicked — see this module's own `segment_index_at`
/// helper; a `"toggle"` ignores both. Returns `None` when `node` isn't one of this module's
/// dynamically-activated type names — the caller should fall back to its
/// own `click.action` for everything else (`Button`, `MenuList`, …). A
/// `Some(action)` — including `Some(None)`, meaning "activated, but
/// nothing registered to fire" — always means the tree was mutated and
/// is already marked dirty; the caller never needs its own `mark_dirty`
/// call for this path.
///
/// This form accepts an already resolved value rectangle. Native and canvas
/// input should use [`dispatch_custom_hit`] with the original hit whenever
/// the control has separate trigger and value regions.
pub fn dispatch_custom_click(
    tree: &mut AppTree,
    node: NodeId,
    hit_rect: Rect,
    cursor: Point,
) -> Option<Option<ActionId>> {
    // Compatibility for callers supplying an already resolved value area.
    dispatch_custom_hit(
        tree,
        ClickHit {
            node,
            rect: hit_rect,
            value_rect: Some(hit_rect),
            local_cursor: None,
            action: None,
        },
        cursor,
    )
}

/// Preserve the matched region through activation. A trigger and a floating
/// value area can overlap, even though they share a single node and focus stop.
pub fn dispatch_custom_hit(
    tree: &mut AppTree,
    hit: ClickHit,
    cursor: Point,
) -> Option<Option<ActionId>> {
    let node = hit.node;
    let hit_rect = hit.value_rect.unwrap_or(hit.rect);
    let cursor = hit.local_cursor.unwrap_or(cursor);
    if mikui_core::components::calendar::activate(tree, node).is_some() {
        return Some(None);
    }
    let type_name = match tree.get(node).map(|n| &n.kind) {
        Some(NodeKind::Custom { type_name, .. }) if is_dynamically_activated_custom(type_name) => {
            type_name.clone()
        }
        _ => return None,
    };
    let action = match type_name.as_str() {
        "menu_list" => {
            let count = match &tree.get(node)?.kind {
                NodeKind::Custom { props, .. } => props["items"].as_array()?.len(),
                _ => return None,
            };
            let index = row_index_at(hit_rect, cursor.y, count);
            return Some(mikui_core::components::menu_list::activate(tree, node, index).flatten());
        }
        "toggle_button" => return mikui_core::components::toggle_group::activate(tree, node),
        "toggle" => mikui_core::components::toggle::activate(tree, node),
        "checkbox" => mikui_core::components::checkbox::activate(tree, node),
        "segmented_select" => {
            let option_count = match tree.get(node).map(|n| &n.kind) {
                Some(NodeKind::Custom { props, .. }) => props
                    .get("options")
                    .and_then(|v| v.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0),
                _ => 0,
            };
            let index = segment_index_at(hit_rect, cursor.x, option_count);
            mikui_core::components::segmented_select::select(tree, node, index)
        }
        "radio_group" => {
            let option_count = match tree.get(node).map(|n| &n.kind) {
                Some(NodeKind::Custom { props, .. }) => props
                    .get("options")
                    .and_then(|v| v.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0),
                _ => 0,
            };
            let index = row_index_at(hit_rect, cursor.y, option_count);
            mikui_core::components::radio_group::select(tree, node, index)
        }
        // #581: `Tabs`' bar is a horizontal track exactly like
        // `"segmented_select"` above — same `segment_index_at` resolution,
        // just reading the `"labels"` prop and writing back through
        // `mikui_core::components::tabs::select` instead.
        "tabs" => {
            let tab_count = match tree.get(node).map(|n| &n.kind) {
                Some(NodeKind::Custom { props, .. }) => props
                    .get("labels")
                    .and_then(|v| v.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0),
                _ => 0,
            };
            let index = segment_index_at(hit_rect, cursor.x, tab_count);
            mikui_core::components::tabs::select(tree, node, index)
        }
        "select" => {
            use mikui_core::components::select;
            let NodeKind::Custom { props, .. } = &tree.get(node)?.kind else {
                return None;
            };
            match select_target(tree, hit, props, cursor) {
                PressTarget::Trigger => select::toggle(tree, node),
                PressTarget::Option(index) => select::select(tree, node, index),
                _ => None,
            }
        }
        // #580/#598: click-to-position for a `Slider` — the only
        // interaction a host with no drag-tracking of its own (`mikui-
        // web`'s canvas mode) gets; `WgpuApp` additionally layers real
        // press-and-hold drag on top via `begin_slider_drag`/
        // `update_slider_drag`, neither of which goes through this
        // function at all (see those methods' own doc). `Slider` has no
        // action to fire — this always returns `Some(None)`, like
        // `toggle`'s own handler-less case.
        "chart" => {
            if cursor.y < hit_rect.origin.y {
                let Some(NodeKind::Custom { props, .. }) = tree.get(node).map(|node| &node.kind)
                else {
                    return None;
                };
                let count = props["series"].as_array().map_or(0, Vec::len);
                let column = segment_index_at(hit_rect, cursor.x, count);
                mikui_core::components::chart::select_series(tree, node, column);
            } else {
                crate::components::chart::point_at(tree, node, hit_rect, cursor);
            }
            None
        }
        "slider" => {
            let fraction = crate::components::slider_fraction_at(hit_rect, cursor.x);
            mikui_core::components::slider::set_fraction(tree, node, fraction);
            None
        }
        _ => unreachable!(
            "is_dynamically_activated_custom only admits type names this match also handles"
        ),
    };
    tree.mark_dirty();
    Some(action)
}

/// `type_name`s of `NodeKind::Custom` nodes that resolve a *keyboard*
/// keystroke dynamically (through their own `mikui_core::components::*`
/// core helper), the same role [`is_dynamically_activated_custom`] plays
/// for clicks — kept as its own, separate predicate rather than folded
/// into that one, since a type can need one without the other (an
/// `"input_otp"` node is never clicked to resolve an action the way
/// `"toggle"`/`"segmented_select"` are; it only ever needs keys).
#[cfg(native_shell)]
fn is_dynamically_key_activated_custom(type_name: &str) -> bool {
    matches!(type_name, "input_otp")
}

/// Route a keystroke to `node`'s own dynamically-key-activated core
/// helper (today, only `mikui_core::components::input_otp::apply_key`) —
/// the keyboard-input analogue of [`dispatch_custom_click`], called from
/// [`crate::WgpuApp`]'s `KeyboardInput` handling the same way
/// `apply_focused_text_field_key` is, just one step earlier in that
/// `||`-chained dispatch so a focused `"input_otp"` node's keystrokes
/// never fall through to it. `None` when `node` isn't one of this
/// module's dynamically-key-activated type names — the caller should
/// fall back to its own next handler in the chain for everything else.
/// Requires the native winit adapter, as does
/// `apply_focused_text_field_key` itself: `mikui-web`'s WebGPU canvas
/// mode handles Toggle release gestures through [`KeyboardActivation`],
/// but does not yet dispatch `"input_otp"` keystrokes through this helper.
#[cfg(native_shell)]
pub fn dispatch_custom_key(
    tree: &mut AppTree,
    node: NodeId,
    physical_key: crate::platform::PhysicalKey,
    text: Option<&str>,
) -> Option<Option<ActionId>> {
    use crate::platform::{KeyCode, PhysicalKey};

    let type_name = match tree.get(node).map(|n| &n.kind) {
        Some(NodeKind::Custom { type_name, .. })
            if is_dynamically_key_activated_custom(type_name) =>
        {
            type_name.clone()
        }
        _ => return None,
    };
    match type_name.as_str() {
        "input_otp" => {
            let key = match physical_key {
                PhysicalKey::Code(KeyCode::Backspace) => {
                    mikui_core::components::InputOtpKey::Backspace
                }
                _ => {
                    let mut chars = text.unwrap_or("").chars();
                    match (chars.next(), chars.next()) {
                        (Some(ch), None) if !ch.is_control() => {
                            mikui_core::components::InputOtpKey::Insert(ch)
                        }
                        _ => return Some(None),
                    }
                }
            };
            mikui_core::components::input_otp::apply_key(tree, node, key)
        }
        _ => unreachable!(
            "is_dynamically_key_activated_custom only admits type names this match also handles"
        ),
    }
}

/// Convert a raw `winit::ElementState + MouseButton` pair to a typed
/// `Option<ElementState>`, filtering out non-left buttons. Lets the
/// event-loop handler stay terse:
///
/// ```ignore
/// if let Some(state) = left_button_state(button, state) { ... }
/// ```
#[cfg(native_shell)]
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
///
/// `rect` (#580/#598) is the matched `HitTestEntry`'s own rect —
/// `dispatch_custom_click` needs it (alongside the release cursor) to
/// work out *where within the control* a click on a dynamically-
/// activated node like `"segmented_select"` landed, since a single
/// `HitTestEntry` can cover many selectable segments at once and the
/// `action: None` it always carries resolves nothing on its own.
#[derive(Debug, Clone, Copy)]
pub struct ClickHit {
    pub node: NodeId,
    pub action: Option<ActionId>,
    pub rect: Rect,
    /// Copied straight from the matched [`HitTestEntry`]'s own
    /// `value_rect` — see that field's doc. `None` means a caller
    /// computing a click position should measure against `rect` itself.
    pub value_rect: Option<Rect>,
    /// The cursor mapped into the matched entry's own layout space (#1205),
    /// so a caller measuring a position against `rect`/`value_rect` (select
    /// row, segment index, slider fraction) uses the same space the entry
    /// was laid out in. `None` means use the cursor as given.
    pub local_cursor: Option<Point>,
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
    hit_entries
        .iter()
        .rev()
        .find_map(|entry| entry_local_cursor(entry, cursor).map(|local| (entry, local)))
        .filter(|(entry, _)| !entry.disabled)
        .map(|(entry, local)| ClickHit {
            node: entry.node,
            action: entry.action,
            rect: entry.rect,
            value_rect: entry.value_rect,
            local_cursor: entry.transform.is_some().then_some(local),
        })
}

/// Topmost painted hit region, including inert blockers. Input routers use
/// this to consume a blocked gesture without arming or exposing a hover.
///
/// `clip_rect` (#349 review round 3) is a separate, always-hard
/// rectangular bound a `ScrollArea` ancestor may set — tested with a
/// plain [`rect_contains`], never [`rect_contains_rounded`], as a cheap
/// fast-reject ahead of `rounded_clip`'s own, shape-exact test below.
/// `entry.rect`/`entry.corner_radii` are always the entry's true,
/// full-size painted silhouette, tested at their real values independent
/// of how much of it a clip bound actually covers — see
/// [`HitTestEntry::clip_rect`]'s own doc comment for why shrinking either
/// to fit a clip rect is the wrong shape.
///
/// `rounded_clip` (#511 second review round 3) is where a `ScrollArea`
/// ancestor's *real* shape is enforced: `render_scroll_area` clips
/// descendants' paint to a genuinely rounded mask (not a hard rectangular
/// scissor), so a point just outside one of those ancestors' own rounded
/// corners — while still inside `clip_rect`'s plain rectangular bound —
/// must still miss (reproduced: a button scrolled upward inside a
/// `rounded-md` `ScrollArea` still received a click at a corner pixel the
/// render pass's own rounded mask excludes). Every entry in the chain
/// must independently admit `cursor` — see [`HitTestEntry::rounded_clip`]'s
/// own doc comment for why a list of shapes, not one collapsed
/// intersection.
pub fn hit_entry(hit_entries: &[HitTestEntry], cursor: Point) -> Option<&HitTestEntry> {
    hit_entries
        .iter()
        .rev()
        .find(|entry| entry_local_cursor(entry, cursor).is_some())
}

/// The cursor in `entry`'s own layout space (#1205): mapped through the
/// inverse of the transform scopes the entry was painted under, then tested
/// against `rect`/`corner_radii`, `clip_rect` and `rounded_clip`. `None`
/// when the entry is not hit — including when its transform is singular
/// (scaled to zero), which paints nothing and so is never hit.
///
/// Clip bounds are still compared with the untransformed cursor: a
/// `ScrollArea` clip inside a transformed subtree lives in that scope's
/// local space while one outside it lives in screen space, and the entry
/// keeps a single merged bound with no record of which is which.
pub(crate) fn entry_local_cursor(entry: &HitTestEntry, cursor: Point) -> Option<Point> {
    let local = match &entry.transform {
        Some(transform) => transform.inverse()?.apply(cursor),
        None => cursor,
    };
    (entry
        .clip_rect
        .is_none_or(|clip| rect_contains(clip, cursor))
        && rect_contains_rounded(entry.rect, entry.corner_radii, local)
        && entry.rounded_clip.as_deref().is_none_or(|chain| {
            chain
                .iter()
                .all(|(rect, radii)| rect_contains_rounded(*rect, *radii, cursor))
        }))
    .then_some(local)
}

/// Pure pixel-x → caret-byte-offset hit-test for a `TextField` (#446),
/// shared by every backend that drives [`crate::text_edit::TextEditState`]
/// through this crate's `AppTree` contract — `mikui-graphics`'s own native
/// `WgpuApp` and `mikui-web`'s `canvas` module both call this exact
/// function rather than each hand-rolling the same hit-test. `target` is
/// whatever node a pointer event's own hit-test resolved to (`None` on a
/// miss — e.g. [`PointerState::on_press`]'s armed node, or
/// [`PointerState::on_release`]'s [`ClickHit::node`]).
///
/// Resolves to `Some((node, value, caret))` when `target` names a live,
/// enabled `TextField` with a current-frame entry in `hit_entries` —
/// `value` is that field's current text, handed back alongside `caret`
/// so a caller can round-trip both into `AppTree::set_text_field_value`
/// without a second tree lookup. `None` otherwise (missed every
/// `TextField`, the field is disabled, or its hit-test rect is missing —
/// stale id, or hasn't rendered yet).
///
/// Delegates the actual x → byte-offset math to
/// [`crate::components::caret_for_x`] against the *same* `rect`/`style`
/// shape `crate::walker`'s `render_text_field` paints that field with
/// this frame — see that function's own doc for why hard-coding
/// `active: true` is safe regardless of the field's real
/// focus/invalid/disabled state: [`crate::theme::InputStyle::padding`]/
/// `text_style` (the only two fields that affect a glyph x-position)
/// never vary across [`WgpuTheme::input`]'s `active`/invalid/disabled-
/// dimming axes, only fill/stroke/text *colors* do. `viewport_width`
/// (#437) is *not* similarly safe to hard-code, though — it's exactly
/// what picks between `text_style`'s two branches — so this takes the
/// caller's real viewport width and resolves via
/// [`WgpuTheme::input_for_viewport`] instead of the desktop-only
/// [`WgpuTheme::input`], matching whatever width `render_text_field`
/// painted this same field with.
#[allow(clippy::too_many_arguments)] // #437 added `viewport_width`; every argument is load-bearing walk/host state, same escape hatch as `walker::render_view`/`components::button`.
pub fn text_field_caret_hit(
    tree: &AppTree,
    hit_entries: &[HitTestEntry],
    text_system: &dyn TextSystem,
    font_id: FontId,
    theme: &WgpuTheme,
    viewport_width: f32,
    target: Option<NodeId>,
    x: f32,
) -> Option<(NodeId, String, usize)> {
    let node_id = target?;
    let node = tree.get(node_id)?;
    let NodeKind::TextField(field) = &node.kind else {
        return None;
    };
    if field.disabled {
        return None;
    }
    let display = field.display_value();
    let field_rect = hit_entries
        .iter()
        .find(|entry| entry.node == node_id)
        .map(HitTestEntry::value_box)?;
    let style = crate::walker::input_group::editor_style(
        tree,
        node,
        viewport_width,
        theme.input_for_viewport(true, viewport_width),
    );
    let caret = caret_for_x(text_system, &display, font_id, style, field_rect, x);
    Some((node_id, field.value.clone(), field.source_offset(caret)))
}

/// #571: like [`text_field_caret_hit`], but resolves `x` to the clicked
/// glyph's own byte offset via [`crate::components::word_click_byte_at_x`]
/// instead of [`caret_for_x`]'s nearest-*boundary* search —
/// double-click-to-select-word's own question is "which character did
/// the user click", not "which caret position is nearest", and those
/// disagree for a click past a glyph's own midpoint. Same `target`/
/// return contract as `text_field_caret_hit` otherwise: `None` on a
/// miss, a disabled field, or a stale/missing hit-test rect.
#[allow(clippy::too_many_arguments)] // mirrors `text_field_caret_hit`'s own escape hatch — every argument is equally load-bearing here.
pub fn text_field_word_click_hit(
    tree: &AppTree,
    hit_entries: &[HitTestEntry],
    text_system: &dyn TextSystem,
    font_id: FontId,
    theme: &WgpuTheme,
    viewport_width: f32,
    target: Option<NodeId>,
    x: f32,
) -> Option<(NodeId, String, usize)> {
    let node_id = target?;
    let node = tree.get(node_id)?;
    let NodeKind::TextField(field) = &node.kind else {
        return None;
    };
    if field.disabled {
        return None;
    }
    let display = field.display_value();
    let field_rect = hit_entries
        .iter()
        .find(|entry| entry.node == node_id)
        .map(HitTestEntry::value_box)?;
    let style = crate::walker::input_group::editor_style(
        tree,
        node,
        viewport_width,
        theme.input_for_viewport(true, viewport_width),
    );
    let at = word_click_byte_at_x(text_system, &display, font_id, style, field_rect, x);
    Some((node_id, field.value.clone(), field.source_offset(at)))
}

/// Pixel-`(x, y)` → caret byte-offset hit-test for a `"textarea"` Custom
/// node (#581) — the multi-line counterpart of [`text_field_caret_hit`].
/// Unlike that function, this does not delegate to real glyph
/// measurement (`caret_for_x`): `crate::components::textarea`'s own paint
/// pass uses a flat per-char advance-width approximation for the caret
/// (see that module's own doc for why), so the hit-test inverts the exact
/// same approximation rather than a more precise one it then wouldn't
/// agree with. `y` picks the line (`crate::components::
/// byte_offset_for_line_and_column`'s `line_index`); `x` picks the column
/// within it. `None` on a miss, a disabled field, or a stale/missing
/// hit-test rect — same contract as `text_field_caret_hit`.
///
/// Review follow-up: `textarea`'s own paint pass now scrolls its lines up
/// (`components::textarea_scroll_offset_y`) once a focused caret's own
/// line has moved past the last visible row — a click resolving `y`
/// straight against `line_index * line_height` with no offset would
/// disagree with what is actually on screen the instant a box has
/// scrolled: clicking the visibly top-most row would resolve to line 0,
/// not whatever line really scrolled up to occupy that row. This now
/// computes the exact same offset the paint pass did (same `value`,
/// same already-committed `caret`/focus state, same `visible_rows`) and
/// subtracts it back out before inverting `y`, so a click always
/// resolves against whatever line the box is *actually showing*.
///
/// Review follow-up (round 3): the same applies horizontally
/// (`components::textarea_scroll_offset_x`) — a long, unwrapped line
/// scrolled left to keep a focused caret in view shifts `x` too, so a
/// click must subtract that same offset back out before inverting `x`
/// into a column, exactly mirroring the vertical fix above. Column
/// resolution now measures real per-char glyph positions
/// (`crate::editor_line::EditorLine`, via `text_system`/`font_id` —
/// the same real font/shaping `components::textarea`'s own paint pass
/// measures against, not a flat per-char approximation) instead of a
/// uniform `avg_advance`, so a click always resolves to the same column
/// the caret would actually paint at for that position — see
/// `crate::components::textarea`'s own module doc for why the old flat
/// approximation was wrong for a real proportional font.
#[allow(clippy::too_many_arguments)] // Mirrors `text_field_caret_hit`'s own real-glyph-measurement parameter list (text_system/font_id alongside the geometry every hit-test here already takes).
pub fn textarea_caret_hit(
    tree: &AppTree,
    hit_entries: &[HitTestEntry],
    text_system: &dyn mikui_text::TextSystem,
    font_id: mikui_text::FontId,
    theme: &WgpuTheme,
    target: Option<NodeId>,
    x: f32,
    y: f32,
) -> Option<(NodeId, usize)> {
    textarea_caret_hit_for_viewport(
        tree,
        hit_entries,
        text_system,
        font_id,
        theme,
        target,
        x,
        y,
        f32::INFINITY,
    )
}

/// [`textarea_caret_hit`] with the host's real viewport width, so a click
/// resolves against the same line metrics (24px below `md`) the renderer paints.
#[allow(clippy::too_many_arguments)]
pub fn textarea_caret_hit_for_viewport(
    tree: &AppTree,
    hit_entries: &[HitTestEntry],
    text_system: &dyn mikui_text::TextSystem,
    font_id: mikui_text::FontId,
    theme: &WgpuTheme,
    target: Option<NodeId>,
    x: f32,
    y: f32,
    viewport: f32,
) -> Option<(NodeId, usize)> {
    let node_id = target?;
    let (value, caret) = match tree.get(node_id).map(|node| &node.kind) {
        Some(NodeKind::Custom { type_name, props }) if type_name == "textarea" => {
            let disabled = props
                .get("disabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if disabled {
                return None;
            }
            let value = props.get("value").and_then(|v| v.as_str())?.to_string();
            let caret = props.get("caret").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            (value, caret)
        }
        _ => return None,
    };
    let field_rect = hit_entries
        .iter()
        .find(|entry| entry.node == node_id)
        .map(|entry| entry.rect)?;
    let style = crate::walker::input_group::area_style(
        tree,
        tree.get(node_id)?,
        theme,
        viewport,
        theme.input(true),
    );
    let text_rect = field_rect.inset(style.padding);
    let line_height = style
        .text_style
        .line_height_px
        .max(style.text_style.font_size_px);
    let text_style = crate::types::TextStyle {
        align: crate::types::TextAlign::Start,
        color: style.text_color,
        ..style.text_style
    };
    let lines: Vec<&str> = value.split('\n').collect();

    // Same focused-only contract `TextareaRenderer::render`'s own
    // `painted_caret = focused.then_some(caret)` paints with — an
    // unfocused box never auto-scrolled in the first place, so `y`/`x`
    // already resolve against line 0/column 0 with no offset needed.
    let focused = tree.focused_text_field() == Some(node_id);
    let visible_rows = (text_rect.size.height / line_height).floor().max(1.0);
    let scroll_offset_y = crate::components::textarea_scroll_offset_y(
        &value,
        focused.then_some(caret),
        visible_rows,
        line_height,
    );

    let line_count = lines.len();
    // Resolve the row inside the viewport first, as an integer, and only
    // then add the first visible row. The last hittable row is the last one
    // the paint clip (`text_rect`) shows at all, so a partially visible row
    // stays clickable, while padding above or below the clip lands on the
    // nearest visible row, never on one scrolled out of view.
    let line_index = if line_height > 0.0 {
        let last_visible_row =
            ((text_rect.size.height / line_height).ceil() as usize).saturating_sub(1);
        let viewport_row = ((y - text_rect.origin.y).max(0.0) / line_height).floor() as usize;
        let first_visible_row = (scroll_offset_y / line_height).round() as usize;
        first_visible_row + viewport_row.min(last_visible_row)
    } else {
        0
    };
    let line_index = line_index.min(line_count.saturating_sub(1));

    let scroll_x = crate::components::textarea_caret_scroll_x(
        text_system,
        font_id,
        &text_style,
        &value,
        focused.then_some(caret),
        text_rect,
    );
    let line = lines.get(line_index).copied().unwrap_or("");
    let line = crate::editor_line::EditorLine::measure(text_system, line, font_id, &text_style);
    let left = crate::components::line_origin_x(
        text_rect,
        line.width(),
        text_style.base_direction,
        scroll_x,
    );
    let in_line = line.caret_at(x - left);
    let line_start = crate::components::byte_offset_for_line_and_column(&value, line_index, 0);
    let caret = line_start + in_line;
    Some((node_id, caret))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{CornerRadii, Rect, Size};
    use mikui_runtime::ActionId as RtActionId;
    use mikui_runtime::NodeId;

    /// The trigger of the only Select, drawing its options from its props, in
    /// flow, as the caption selects of a Calendar do.
    fn the_select(core: &mut mikui_core::components::Mikui) -> mikui_runtime::NodeId {
        mikui_core::components::overlay::keep_select_inline(core.tree_mut());
        core.tree()
            .nodes()
            .find(|node| matches!(&node.kind, mikui_runtime::NodeKind::Custom { type_name, .. } if type_name == "select"))
            .expect("a select")
            .id
    }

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
            rounded_clip: None,
            value_rect: None,
            transform: None,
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

    /// #511 second review round 3, bug 1: every entry in `rounded_clip`'s
    /// own chain must independently admit the cursor — a point can clear
    /// one ancestor's own rounded corner while still failing another's. A
    /// collapsed single-shape intersection (the render-side `ClipMask`'s
    /// own pre-fix mistake, this round's first bug) can't represent that:
    /// two differently-rounded boxes don't compose into one rounded box
    /// under intersection the way two plain rects do.
    ///
    /// Outer box: 100×100, radius 0 (a plain rect — trivially admits
    /// anything inside its bounds, no rounding to speak of). Inner box:
    /// 20×20, radius 10 (maximal: the box's own inscribed circle) — (1, 1)
    /// sits right in its literal corner, `sqrt(9^2 + 9^2) ≈ 12.73` from
    /// the arc center (10, 10), well outside the 10px radius — the
    /// inner entry alone must reject it even though the outer one, with
    /// no rounding at all, admits it unconditionally.
    #[test]
    fn hit_test_rejects_a_point_outside_any_one_entrys_own_rounded_clip_in_the_chain() {
        use std::sync::Arc;

        let outer = (
            Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 100.0)),
            CornerRadii::all(0.0),
        );
        let inner = (
            Rect::new(Point::new(0.0, 0.0), Size::new(20.0, 20.0)),
            CornerRadii::all(10.0),
        );
        let entries = vec![HitTestEntry {
            rounded_clip: Some(Arc::new(vec![outer, inner])),
            ..entry(0.0, 0.0, 100.0, 100.0, 1)
        }];

        assert!(
            hit_test(&entries, Point::new(1.0, 1.0)).is_none(),
            "a point outside the inner entry's own rounded corner must \
             miss even though the outer entry, unrounded, admits it \
             unconditionally"
        );
        // Sanity: the inner box's own center — inside both entries'
        // shapes (the inner one via its arc, trivially at distance 0) —
        // must still hit.
        assert!(
            hit_test(&entries, Point::new(10.0, 10.0)).is_some(),
            "a point inside every entry in the chain must still hit"
        );

        // Symmetric case: swap which entry carries the restrictive
        // rounding, so a buggy implementation that only ever tests one
        // fixed position in the chain (e.g. always the first, or always
        // the last) fails on at least one of the two arrangements.
        let rounded_outer = (
            Rect::new(Point::new(0.0, 0.0), Size::new(20.0, 20.0)),
            CornerRadii::all(10.0),
        );
        let plain_inner = (
            Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 100.0)),
            CornerRadii::all(0.0),
        );
        let swapped = vec![HitTestEntry {
            rounded_clip: Some(Arc::new(vec![rounded_outer, plain_inner])),
            ..entry(0.0, 0.0, 100.0, 100.0, 1)
        }];
        assert!(
            hit_test(&swapped, Point::new(1.0, 1.0)).is_none(),
            "a point outside the first entry's own rounded corner must \
             still miss when the restrictive entry leads the chain, not \
             just when it trails it"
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

    // ---- #446: shared `text_field_caret_hit` ----

    fn text_field_app() -> (mikui_core::components::Mikui, NodeId) {
        let app = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let field = root.children[0];
        (app, field)
    }

    #[test]
    fn text_field_caret_hit_resolves_a_click_to_the_nearest_byte_offset() {
        let (app, field) = text_field_app();
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(200.0, 20.0));
        let hit_tests = vec![HitTestEntry {
            rect,
            node: field,
            action: None,
            disabled: false,
            corner_radii: CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        }];
        let text_system = mikui_text::BitmapTextSystem::new();
        let theme = crate::theme::WgpuTheme::default();
        let text_rect = rect.inset(theme.input(true).padding);

        // A click right at the text origin must resolve to the very start
        // of "hi" — the regression this issue exists for: before #446,
        // nothing in either backend ever mapped a click's x back to a
        // byte offset at all.
        let (hit_node, value, caret) = text_field_caret_hit(
            app.tree(),
            &hit_tests,
            &text_system,
            FontId::BITMAP,
            &theme,
            800.0,
            Some(field),
            text_rect.origin.x,
        )
        .expect("click on an enabled TextField resolves");
        assert_eq!(hit_node, field);
        assert_eq!(value, "hi");
        assert_eq!(caret, 0);

        // A click well past the field's right edge clamps to end-of-text.
        let (_, _, end_caret) = text_field_caret_hit(
            app.tree(),
            &hit_tests,
            &text_system,
            FontId::BITMAP,
            &theme,
            800.0,
            Some(field),
            text_rect.origin.x + text_rect.size.width + 100.0,
        )
        .expect("click on an enabled TextField resolves");
        assert_eq!(end_caret, "hi".len());
    }

    /// #437: `text_field_caret_hit` must resolve against
    /// [`WgpuTheme::input_for_viewport`]'s real font size for the caller's
    /// viewport, not always the desktop (`md:text-sm`) branch — a click at
    /// the same pixel `x` lands on a different byte offset once the wider
    /// `text-base` glyphs (narrow viewport) shift every later character's
    /// x-position, compared to the narrower `text-sm` glyphs (desktop) this
    /// function hard-coded pre-#437.
    #[test]
    fn text_field_caret_hit_resolves_against_the_callers_viewport_width() {
        let app = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hello world"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let field = root.children[0];
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(200.0, 20.0));
        let hit_tests = vec![HitTestEntry {
            rect,
            node: field,
            action: None,
            disabled: false,
            corner_radii: CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        }];
        let text_system = mikui_text::BitmapTextSystem::new();
        let theme = crate::theme::WgpuTheme::default();
        // Comfortably past the text origin, so the click lands mid-string
        // rather than clamping to either end regardless of font size.
        let click_x = rect.origin.x + theme.input(true).padding.left + 40.0;

        let (_, _, narrow_caret) = text_field_caret_hit(
            app.tree(),
            &hit_tests,
            &text_system,
            FontId::BITMAP,
            &theme,
            320.0,
            Some(field),
            click_x,
        )
        .expect("click on an enabled TextField resolves");
        let (_, _, desktop_caret) = text_field_caret_hit(
            app.tree(),
            &hit_tests,
            &text_system,
            FontId::BITMAP,
            &theme,
            1024.0,
            Some(field),
            click_x,
        )
        .expect("click on an enabled TextField resolves");

        assert_ne!(
            narrow_caret, desktop_caret,
            "the same click x must resolve to a different byte offset once the \
             narrow-viewport text-base font's wider glyphs are the ones measured \
             (narrow={narrow_caret}, desktop={desktop_caret})"
        );
    }

    #[test]
    fn text_field_caret_hit_returns_none_for_a_miss_or_a_disabled_field() {
        let (app, field) = text_field_app();
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(200.0, 20.0));
        let hit_tests = vec![HitTestEntry {
            rect,
            node: field,
            action: None,
            disabled: false,
            corner_radii: CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        }];
        let text_system = mikui_text::BitmapTextSystem::new();
        let theme = crate::theme::WgpuTheme::default();

        // No target at all (the press/drag missed every node).
        assert!(text_field_caret_hit(
            app.tree(),
            &hit_tests,
            &text_system,
            FontId::BITMAP,
            &theme,
            800.0,
            None,
            50.0,
        )
        .is_none());

        // A disabled field never resolves, same as the click-to-focus
        // decision both backends already make.
        let mut disabled_app = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi").disabled(true));
        let disabled_field = disabled_app
            .tree()
            .get(disabled_app.tree().root())
            .unwrap()
            .children[0];
        let disabled_hits = vec![HitTestEntry {
            rect,
            node: disabled_field,
            action: None,
            disabled: false,
            corner_radii: CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        }];
        assert!(text_field_caret_hit(
            disabled_app.tree_mut(),
            &disabled_hits,
            &text_system,
            FontId::BITMAP,
            &theme,
            800.0,
            Some(disabled_field),
            50.0,
        )
        .is_none());

        // A live, enabled target with no current-frame hit-test rect
        // (stale id, or hasn't rendered yet) must not resolve either.
        assert!(text_field_caret_hit(
            app.tree(),
            &[],
            &text_system,
            FontId::BITMAP,
            &theme,
            800.0,
            Some(field),
            50.0,
        )
        .is_none());
    }

    // ---- #445: shared `cursor_for_hit` / `PointerState::cursor_icon` ----

    #[test]
    fn cursor_for_hit_is_text_over_an_enabled_text_field() {
        let (app, field) = text_field_app();
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 20.0));
        let hits = vec![HitTestEntry {
            rect,
            node: field,
            action: None,
            disabled: false,
            corner_radii: CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        }];
        assert_eq!(
            cursor_for_hit(app.tree(), &hits, Point::new(50.0, 10.0)),
            PointerCursor::Text
        );
    }

    #[test]
    fn cursor_for_hit_is_default_over_a_disabled_text_field() {
        let mut disabled_app = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi").disabled(true));
        let field = disabled_app
            .tree()
            .get(disabled_app.tree().root())
            .unwrap()
            .children[0];
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 20.0));
        // `disabled: true` mirrors `render_text_field`'s own
        // `disabled: field.disabled` (#445) — the hit this real frame
        // would ever produce for a disabled field.
        let hits = vec![HitTestEntry {
            rect,
            node: field,
            action: None,
            disabled: true,
            corner_radii: CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        }];
        assert_eq!(
            cursor_for_hit(disabled_app.tree_mut(), &hits, Point::new(50.0, 10.0)),
            PointerCursor::Default,
            "a disabled field's painted blocker must not show the I-beam"
        );
    }

    #[test]
    fn cursor_for_hit_is_pointer_over_an_entry_carrying_an_action() {
        // Any non-`TextField` node works here — `cursor_for_hit` only asks
        // whether the hit's own `action` is set, not which built-in kind
        // it is (a real frame would only ever carry one via an enabled
        // `Button`, but the classification itself doesn't care).
        let (app, _field) = text_field_app();
        let root = app.tree().root();
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 20.0));
        let hits = vec![HitTestEntry {
            rect,
            node: root,
            action: Some(RtActionId::from_raw(1, 0)),
            disabled: false,
            corner_radii: CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        }];
        assert_eq!(
            cursor_for_hit(app.tree(), &hits, Point::new(50.0, 10.0)),
            PointerCursor::Pointer
        );
    }

    #[test]
    fn cursor_for_hit_is_default_on_a_miss_or_an_action_less_hit() {
        let (app, _field) = text_field_app();
        let root = app.tree().root();
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 20.0));
        let hits = vec![HitTestEntry {
            rect,
            node: root,
            action: None,
            disabled: false,
            corner_radii: CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        }];
        assert_eq!(
            cursor_for_hit(app.tree(), &hits, Point::new(50.0, 10.0)),
            PointerCursor::Default,
            "hover-only chrome with no action must not look clickable"
        );
        assert_eq!(
            cursor_for_hit(app.tree(), &hits, Point::new(500.0, 500.0)),
            PointerCursor::Default,
            "a miss must read as Default too"
        );
    }

    #[test]
    fn pointer_state_cursor_icon_is_default_before_the_first_move_and_after_cursor_left() {
        let (app, field) = text_field_app();
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 20.0));
        let hits = vec![HitTestEntry {
            rect,
            node: field,
            action: None,
            disabled: false,
            corner_radii: CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        }];

        let mut p = PointerState::new();
        assert_eq!(
            p.cursor_icon(app.tree(), &hits, 1.0),
            PointerCursor::Default,
            "no cursor has latched yet"
        );

        p.update_cursor_raw(50.0, 10.0);
        assert_eq!(p.cursor_icon(app.tree(), &hits, 1.0), PointerCursor::Text);

        // #294's own `cursor_present` guard, reused here (#445): a stale
        // latched position must stop reading as a hit once the pointer
        // has actually left, even though `cursor_logical` would still
        // happily return that stale position.
        p.on_cursor_left();
        assert_eq!(
            p.cursor_icon(app.tree(), &hits, 1.0),
            PointerCursor::Default,
            "leaving the window must reset the cursor even mid-hover"
        );
    }

    #[test]
    fn segment_index_at_divides_the_track_into_equal_slices_and_clamps() {
        let rect = Rect::new(Point::new(10.0, 0.0), Size::new(300.0, 32.0));
        assert_eq!(segment_index_at(rect, 10.0, 3), 0);
        assert_eq!(segment_index_at(rect, 109.0, 3), 0);
        assert_eq!(segment_index_at(rect, 111.0, 3), 1);
        assert_eq!(segment_index_at(rect, 250.0, 3), 2);
        assert_eq!(
            segment_index_at(rect, 310.0, 3),
            2,
            "must clamp past the right edge rather than panic/overflow"
        );
        assert_eq!(
            segment_index_at(rect, -5.0, 3),
            0,
            "must clamp before the left edge"
        );
    }

    #[test]
    fn segment_index_at_with_zero_options_or_zero_width_never_panics() {
        let zero_width = Rect::new(Point::new(0.0, 0.0), Size::new(0.0, 32.0));
        assert_eq!(segment_index_at(zero_width, 10.0, 3), 0);
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 32.0));
        assert_eq!(segment_index_at(rect, 10.0, 0), 0);
    }

    #[test]
    fn dispatch_custom_click_resolves_a_segmented_select_segment_from_the_cursor() {
        use mikui_core::components::{Mikui as CoreMikui, SegmentedSelect};

        let mut app =
            CoreMikui::new().child(SegmentedSelect::new().option("A").option("B").option("C"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(300.0, 32.0));

        let result = dispatch_custom_click(app.tree_mut(), id, rect, Point::new(250.0, 16.0));
        assert!(
            result.is_some(),
            "segmented_select must be dynamically activated"
        );
        assert_eq!(result.unwrap(), None, "no on_change was registered");

        let NodeKind::Custom { props, .. } = &app.tree().get(id).unwrap().kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(
            props["selected"],
            serde_json::json!(2),
            "a release at x=250 of a 300-wide, 3-option track must land on the third segment"
        );
    }

    #[test]
    fn dispatch_custom_click_resolves_a_tabs_tab_from_the_cursor() {
        use mikui_core::components::{Mikui as CoreMikui, Tabs};
        use mikui_core::prelude::View;

        let mut app = CoreMikui::new().child(
            Tabs::new()
                .tab("A", View::new())
                .tab("B", View::new())
                .tab("C", View::new()),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = root.children[0];
        let bar = app.tree().get(wrapper).unwrap().children[0];
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(300.0, 32.0));

        let result = dispatch_custom_click(app.tree_mut(), bar, rect, Point::new(250.0, 16.0));
        assert!(result.is_some(), "tabs must be dynamically activated");
        assert_eq!(result.unwrap(), None, "no on_change was registered");

        let NodeKind::Custom { props, .. } = &app.tree().get(bar).unwrap().kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(
            props["selected"],
            serde_json::json!(2),
            "a release at x=250 of a 300-wide, 3-tab track must land on the third tab"
        );
        let panels: Vec<_> = app
            .tree()
            .get(wrapper)
            .unwrap()
            .children
            .iter()
            .skip(1)
            .copied()
            .collect();
        assert_eq!(app.tree().get(panels[0]).unwrap().class.raw(), "hidden");
        assert_eq!(app.tree().get(panels[1]).unwrap().class.raw(), "hidden");
        assert_eq!(app.tree().get(panels[2]).unwrap().class.raw(), "");
    }

    #[test]
    fn dispatch_custom_click_on_a_closed_selects_trigger_band_opens_it() {
        use mikui_core::components::{Mikui as CoreMikui, Select};

        let mut app = CoreMikui::new().child(
            Select::new()
                .option("Light")
                .option("Dark")
                .option("System")
                .selected(0),
        );
        let select = the_select(&mut app);
        // Closed: `measure_custom`'s own height is just the trigger's.
        let rect = Rect::new(
            Point::new(0.0, 0.0),
            Size::new(200.0, crate::components::SELECT_TRIGGER_HEIGHT_PX),
        );

        let result = dispatch_custom_click(app.tree_mut(), select, rect, Point::new(100.0, 10.0));
        assert!(result.is_some(), "select must be dynamically activated");

        let NodeKind::Custom { props, .. } = &app.tree().get(select).unwrap().kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(props["open"], serde_json::json!(true));
        assert_eq!(
            props["selected"],
            serde_json::json!(0),
            "opening must not commit anything"
        );
    }

    #[test]
    fn dispatch_custom_click_below_the_trigger_commits_the_option_under_the_cursor() {
        use mikui_core::components::{Mikui as CoreMikui, Select};

        let mut app = CoreMikui::new().child(
            Select::new()
                .option("Light")
                .option("Dark")
                .option("System"),
        );
        let select = the_select(&mut app);
        let trigger_height = crate::components::SELECT_TRIGGER_HEIGHT_PX;
        let row_height = crate::components::SELECT_OPTION_ROW_HEIGHT_PX;
        // Open: `measure_custom`'s own height reserves the trigger plus
        // all 3 option rows.
        let rect = Rect::new(
            Point::new(0.0, 0.0),
            Size::new(200.0, trigger_height + 3.0 * row_height),
        );
        mikui_core::components::select::open(app.tree_mut(), select);

        // A release in the *third* row (index 2), below the trigger.
        let click_y = trigger_height + 2.0 * row_height + row_height * 0.5;
        let result =
            dispatch_custom_click(app.tree_mut(), select, rect, Point::new(100.0, click_y));
        assert!(result.is_some());

        let NodeKind::Custom { props, .. } = &app.tree().get(select).unwrap().kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(
            props["selected"],
            serde_json::json!(2),
            "a release in the third option row must commit index 2"
        );
        assert_eq!(props["open"], serde_json::json!(false));
    }

    #[test]
    fn row_index_at_divides_the_stack_into_equal_rows_and_clamps() {
        let rect = Rect::new(Point::new(0.0, 10.0), Size::new(160.0, 72.0));
        assert_eq!(row_index_at(rect, 10.0, 3), 0);
        assert_eq!(row_index_at(rect, 33.0, 3), 0);
        assert_eq!(row_index_at(rect, 35.0, 3), 1);
        assert_eq!(row_index_at(rect, 70.0, 3), 2);
        assert_eq!(
            row_index_at(rect, 1000.0, 3),
            2,
            "must clamp past the bottom edge rather than panic/overflow"
        );
        assert_eq!(
            row_index_at(rect, -5.0, 3),
            0,
            "must clamp before the top edge"
        );
    }

    #[test]
    fn row_index_at_with_zero_options_or_zero_height_never_panics() {
        let zero_height = Rect::new(Point::new(0.0, 0.0), Size::new(160.0, 0.0));
        assert_eq!(row_index_at(zero_height, 10.0, 3), 0);
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(160.0, 72.0));
        assert_eq!(row_index_at(rect, 10.0, 0), 0);
    }

    #[test]
    fn dispatch_custom_click_resolves_a_radio_group_row_from_the_cursor() {
        use mikui_core::components::{Mikui as CoreMikui, RadioGroup};

        let mut app = CoreMikui::new().child(RadioGroup::new().option("A").option("B").option("C"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(160.0, 72.0));

        let result = dispatch_custom_click(app.tree_mut(), id, rect, Point::new(0.0, 70.0));
        assert!(
            result.is_some(),
            "radio_group must be dynamically activated"
        );
        assert_eq!(result.unwrap(), None, "no on_change was registered");

        let NodeKind::Custom { props, .. } = &app.tree().get(id).unwrap().kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(
            props["selected"],
            serde_json::json!(2),
            "a release at y=70 of a 72-tall, 3-option stack must land on the third row"
        );
    }

    /// Review follow-up: `crate::components::radio_group`'s own paint
    /// pass used to always draw `style.row_height`-tall rows regardless
    /// of the box's real height, while this module's `row_index_at`
    /// divides whatever height `HitTestEntry.rect` carries *evenly*
    /// among `option_count` rows — the same `rect` the renderer passes
    /// to both. An explicit height that doesn't equal
    /// `option_count * style.row_height` (144.0 for 3 options here, vs.
    /// a ~72px default) used to make those two disagree. This paints
    /// through the real `radio_group` function, then resolves a click
    /// on the *painted* second row's own rect through the real
    /// `row_index_at`, confirming they now agree.
    #[test]
    fn row_index_at_agrees_with_radio_group_s_own_painting_at_an_explicit_height() {
        let theme = crate::theme::WgpuTheme::default();
        let style = theme.radio_group();
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(160.0, 144.0));
        let mut scene = crate::types::Scene::new(Size::new(400.0, 300.0));
        let rows = crate::components::radio_group(&mut scene, rect, &["A", "B", "C"], None, &style);

        let row_1_midpoint_y = rows[1].origin.y + rows[1].size.height * 0.5;
        assert_eq!(
            row_index_at(rect, row_1_midpoint_y, 3),
            1,
            "a click on the second painted row's own midpoint must \
             resolve to option index 1, not 0"
        );
    }

    #[test]
    fn dispatch_custom_click_sets_a_sliders_value_from_the_cursor_position() {
        use mikui_core::components::Mikui as CoreMikui;

        let mut app = CoreMikui::new();
        let id = crate::slider_input::push_custom_slider(
            &mut app,
            None,
            serde_json::json!({"max": 10.0, "step": 1.0}),
            "",
        );
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(200.0, 24.0));

        let result = dispatch_custom_click(app.tree_mut(), id, rect, Point::new(150.0, 12.0));
        assert_eq!(
            result,
            Some(None),
            "slider must be dynamically activated with no action to fire"
        );

        let NodeKind::Custom { props, .. } = &app.tree().get(id).unwrap().kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(
            props["value"],
            serde_json::json!(8.0),
            "a click at x=150 of a 200-wide, 0..=10 track lands at \
             fraction 0.75 (value 7.5), rounded to the nearest step (1.0)"
        );
    }

    #[test]
    fn cursor_for_hit_shows_pointer_over_a_slider_despite_no_fixed_action() {
        use mikui_core::components::Mikui as CoreMikui;

        let mut app = CoreMikui::new();
        let id = crate::slider_input::push_custom_slider(
            &mut app,
            None,
            serde_json::json!({"max": 10.0, "value": 5.0}),
            "",
        );
        let hits = vec![entry(0.0, 0.0, 200.0, 24.0, 0)]
            .into_iter()
            .map(|mut e| {
                e.node = id;
                e
            })
            .collect::<Vec<_>>();

        assert_eq!(
            cursor_for_hit(app.tree(), &hits, Point::new(10.0, 10.0)),
            PointerCursor::Pointer
        );
    }

    #[test]
    fn dispatch_custom_click_returns_none_for_a_non_dynamic_node() {
        use mikui_core::components::{Badge, Mikui as CoreMikui};

        let mut app = CoreMikui::new().child(Badge::new("x"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(80.0, 22.0));

        assert!(dispatch_custom_click(app.tree_mut(), id, rect, Point::new(5.0, 5.0)).is_none());
    }

    fn textarea_app(value: &str) -> (mikui_core::components::Mikui, NodeId) {
        let app = mikui_core::components::Mikui::new()
            .child(mikui_core::components::Textarea::new(value));
        let root = app.tree().get(app.tree().root()).unwrap();
        let field = root.children[0];
        (app, field)
    }

    /// Below `md` a grouped textarea paints 24px lines; a click 22px under
    /// the text origin is still on line 0 there, but line 1 on desktop.
    #[test]
    fn grouped_textarea_caret_hit_uses_the_viewport_line_height() {
        use mikui_runtime::NodeKind;
        let app = mikui_core::components::Mikui::new().child(
            mikui_core::components::InputGroup::textarea(mikui_core::components::Textarea::new(
                "a\nb\nc",
            )),
        );
        let field = app
            .tree()
            .nodes()
            .find(|n| matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "textarea"))
            .expect("grouped textarea")
            .id;
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(300.0, 120.0));
        let hit_tests = vec![HitTestEntry {
            rect,
            node: field,
            action: None,
            disabled: false,
            corner_radii: CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        }];
        let theme = crate::theme::WgpuTheme::default();
        let text_system = mikui_text::BitmapTextSystem::new();
        let caret_at = |viewport: f32| {
            let style = crate::walker::input_group::area_style(
                app.tree(),
                app.tree().get(field).unwrap(),
                &theme,
                viewport,
                theme.input(true),
            );
            let origin = rect.inset(style.padding).origin;
            textarea_caret_hit_for_viewport(
                app.tree(),
                &hit_tests,
                &text_system,
                FontId::BITMAP,
                &theme,
                Some(field),
                origin.x + 10_000.0,
                origin.y + 22.0,
                viewport,
            )
            .expect("click on a grouped textarea resolves")
            .1
        };
        assert_eq!(caret_at(390.0), 1, "24px lines: still line 0");
        assert_eq!(caret_at(1280.0), 3, "20px lines: line 1");
    }

    /// A short (`h-8`) grouped editor shows one row. A click in its padding,
    /// below that row, must not resolve to the hidden second line, at either
    /// line height, and a scrolled caret line stays the visible one.
    #[test]
    fn short_grouped_textarea_click_in_padding_stays_on_the_visible_row() {
        use mikui_runtime::NodeKind;
        let mut app = mikui_core::components::Mikui::new().child(
            mikui_core::components::InputGroup::textarea(
                mikui_core::components::Textarea::new("a\nb\nc").class("h-8"),
            ),
        );
        let field = app
            .tree()
            .nodes()
            .find(|n| matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "textarea"))
            .expect("grouped textarea")
            .id;
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(300.0, 32.0));
        let hit_tests = vec![HitTestEntry {
            rect,
            node: field,
            action: None,
            disabled: false,
            corner_radii: CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        }];
        let theme = crate::theme::WgpuTheme::default();
        let text_system = mikui_text::BitmapTextSystem::new();
        let hit = |app: &mikui_core::components::Mikui, viewport: f32, dy: f32| {
            textarea_caret_hit_for_viewport(
                app.tree(),
                &hit_tests,
                &text_system,
                FontId::BITMAP,
                &theme,
                Some(field),
                rect.origin.x + 10_000.0,
                rect.origin.y + dy,
                viewport,
            )
            .expect("click resolves")
            .1
        };
        for viewport in [390.0, 1280.0] {
            // Unfocused, first line: y=30 is padding below the one visible row.
            assert_eq!(hit(&app, viewport, 30.0), 1, "viewport {viewport}");
            assert_eq!(
                hit(&app, viewport, 2.0),
                1,
                "top padding, viewport {viewport}"
            );
        }
        // Focused with the caret on the second line: the visible row is line 1
        // (value offsets a=0..1, b=2..3), still reachable, and the padding
        // below it does not reach line 2.
        if let Some(node) = app.tree_mut().get_mut(field) {
            if let NodeKind::Custom { props, .. } = &mut node.kind {
                props["caret"] = serde_json::json!(3);
            }
        }
        app.tree_mut().focus_text_field(field);
        for viewport in [390.0, 1280.0] {
            assert_eq!(
                hit(&app, viewport, 16.0),
                3,
                "scrolled row, viewport {viewport}"
            );
            assert_eq!(hit(&app, viewport, 30.0), 3, "padding, viewport {viewport}");
        }
    }

    /// Hit rows come from the paint clip: a partially visible row is
    /// clickable, padding lands on the nearest visible row, and none of it
    /// drifts at deep scroll offsets at either line height.
    #[test]
    fn textarea_click_rows_follow_the_paint_clip_including_partial_rows_and_deep_scroll() {
        use mikui_runtime::NodeKind;
        let theme = crate::theme::WgpuTheme::default();
        let text_system = mikui_text::BitmapTextSystem::new();
        let field_of = |app: &mikui_core::components::Mikui| {
            app.tree()
                .nodes()
                .find(|n| matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "textarea"))
                .expect("textarea")
                .id
        };
        let hit = |app: &mikui_core::components::Mikui,
                   field: NodeId,
                   rect: Rect,
                   viewport: f32,
                   dy: f32| {
            let hits = vec![HitTestEntry {
                rect,
                node: field,
                action: None,
                disabled: false,
                corner_radii: CornerRadii::all(0.0),
                clip_rect: None,
                rounded_clip: None,
                value_rect: None,
                transform: None,
            }];
            textarea_caret_hit_for_viewport(
                app.tree(),
                &hits,
                &text_system,
                FontId::BITMAP,
                &theme,
                Some(field),
                rect.origin.x + 10_000.0,
                rect.origin.y + dy,
                viewport,
            )
            .expect("click resolves")
            .1
        };

        // 39px of text viewport at 20px rows: the second row is 19px visible.
        let app = mikui_core::components::Mikui::new().child(
            mikui_core::components::InputGroup::textarea(mikui_core::components::Textarea::new(
                "a\nb\nc",
            )),
        );
        let field = field_of(&app);
        let style = crate::walker::input_group::area_style(
            app.tree(),
            app.tree().get(field).unwrap(),
            &theme,
            1280.0,
            theme.input(true),
        );
        let (top, bottom) = (style.padding.top, style.padding.bottom);
        let rect = Rect::new(
            Point::new(10.0, 10.0),
            Size::new(300.0, 39.0 + top + bottom),
        );
        assert_eq!(hit(&app, field, rect, 1280.0, top + 5.0), 1, "first row");
        assert_eq!(
            hit(&app, field, rect, 1280.0, top + 30.0),
            3,
            "partial second row"
        );
        assert_eq!(
            hit(&app, field, rect, 1280.0, top + 38.9),
            3,
            "bottom of the partial row"
        );
        assert_eq!(
            hit(&app, field, rect, 1280.0, top + 39.0 + bottom),
            3,
            "bottom padding"
        );
        assert_eq!(hit(&app, field, rect, 1280.0, 1.0), 1, "top padding");

        // Deep scroll: one visible row showing row 2000 of 2100.
        let value = (0..2100)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        let start_of_2000: usize = (0..2000).map(|n: usize| n.to_string().len() + 1).sum();
        let end_of_2000 = start_of_2000 + "2000".len();
        for viewport in [1280.0, 390.0] {
            let mut app = mikui_core::components::Mikui::new().child(
                mikui_core::components::InputGroup::textarea(
                    mikui_core::components::Textarea::new(&value).class("h-8"),
                ),
            );
            let field = field_of(&app);
            if let Some(node) = app.tree_mut().get_mut(field) {
                if let NodeKind::Custom { props, .. } = &mut node.kind {
                    props["caret"] = serde_json::json!(start_of_2000);
                }
            }
            app.tree_mut().focus_text_field(field);
            let rect = Rect::new(Point::new(10.0, 10.0), Size::new(300.0, 32.0));
            for dy in [0.5, 10.0, 16.0, 28.0, 31.5] {
                assert_eq!(
                    hit(&app, field, rect, viewport, dy),
                    end_of_2000,
                    "deep scroll, viewport {viewport}, dy {dy}"
                );
            }
        }
    }

    #[test]
    fn textarea_caret_hit_resolves_the_line_from_y_and_the_column_from_x() {
        // A trailing direction mark has no width but is part of the last line.
        let value = "abcd\nxy\nefgh\u{200f}";
        let (app, field) = textarea_app(value);
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(200.0, 80.0));
        let hit_tests = vec![HitTestEntry {
            rect,
            node: field,
            action: None,
            disabled: false,
            corner_radii: CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        }];
        let theme = crate::theme::WgpuTheme::default();
        let style = theme.input(true);
        let text_rect = rect.inset(style.padding);
        let line_height = style
            .text_style
            .line_height_px
            .max(style.text_style.font_size_px);
        let text_system = mikui_text::BitmapTextSystem::new();

        // A click right at the text origin resolves to byte 0 (line 0,
        // column 0).
        let (hit_node, caret) = textarea_caret_hit(
            app.tree(),
            &hit_tests,
            &text_system,
            FontId::BITMAP,
            &theme,
            Some(field),
            text_rect.origin.x,
            text_rect.origin.y,
        )
        .expect("click on an enabled textarea resolves");
        assert_eq!(hit_node, field);
        assert_eq!(caret, 0);

        // A click on line 2's row (y shifted down by one line_height),
        // well past its right edge, clamps to the end of that line ("xy",
        // byte offset 7), not off the end of the whole value.
        let (_, caret) = textarea_caret_hit(
            app.tree(),
            &hit_tests,
            &text_system,
            FontId::BITMAP,
            &theme,
            Some(field),
            text_rect.origin.x + 10_000.0,
            text_rect.origin.y + line_height + 1.0,
        )
        .expect("click on an enabled textarea resolves");
        assert_eq!(caret, 7);

        // A click well below the last line clamps to the last line, not
        // off the end of the value.
        let (_, caret) = textarea_caret_hit(
            app.tree(),
            &hit_tests,
            &text_system,
            FontId::BITMAP,
            &theme,
            Some(field),
            text_rect.origin.x + 10_000.0,
            text_rect.origin.y + 10_000.0,
        )
        .expect("click on an enabled textarea resolves");
        assert_eq!(caret, value.len());
    }

    /// Review follow-up: once a focused caret's own line has scrolled a
    /// box past its last visible row (`textarea`'s own auto-scroll fix),
    /// a click must resolve against whatever line is *actually on
    /// screen*, not against `y` as if the box were still showing line 0
    /// — the disagreement a caret-visibility scroll with no matching
    /// hit-test offset would otherwise introduce.
    #[test]
    fn textarea_caret_hit_accounts_for_the_caret_visibility_auto_scroll() {
        let value = "one\ntwo\nthree\nfour\nfive";
        let (mut app, field) = textarea_app(value);
        assert!(app.tree_mut().focus_text_field(field));
        // Caret at the start of "five" (the last, 5th line).
        let caret_byte = value.len() - "five".len();
        {
            let tree = app.tree_mut();
            let NodeKind::Custom { props, .. } = &mut tree.get_mut(field).unwrap().kind else {
                panic!("expected a Custom textarea node")
            };
            props["caret"] = serde_json::json!(caret_byte);
        }

        let theme = crate::theme::WgpuTheme::default();
        let style = theme.input(true);
        let line_height = style
            .text_style
            .line_height_px
            .max(style.text_style.font_size_px);
        // Tall enough for exactly one visible row.
        let rect = Rect::new(
            Point::new(10.0, 10.0),
            Size::new(
                200.0,
                style.padding.top + style.padding.bottom + line_height + 1.0,
            ),
        );
        let text_rect = rect.inset(style.padding);
        let hit_tests = vec![HitTestEntry {
            rect,
            node: field,
            action: None,
            disabled: false,
            corner_radii: CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        }];

        // A click at the very top of the (one-row) visible box must
        // resolve to "five" — the line that scrolled up to occupy that
        // row — not "one", which the unscrolled box would have shown
        // there before this fix.
        let text_system = mikui_text::BitmapTextSystem::new();
        let (_, resolved_caret) = textarea_caret_hit(
            app.tree(),
            &hit_tests,
            &text_system,
            FontId::BITMAP,
            &theme,
            Some(field),
            text_rect.origin.x,
            text_rect.origin.y,
        )
        .expect("click on a focused, scrolled textarea resolves");
        assert_eq!(
            resolved_caret, caret_byte,
            "a click on the one visible row must resolve to \"five\" \
             (the line that scrolled into view), not \"one\""
        );
    }

    /// Review follow-up: the horizontal counterpart of the test above —
    /// once a focused caret's own column has scrolled a long, unwrapped
    /// line left (`textarea`'s own horizontal auto-scroll fix), a click
    /// must resolve against whatever column is *actually on screen*,
    /// not against `x` as if the box were still showing column 0.
    #[test]
    fn textarea_caret_hit_accounts_for_the_horizontal_auto_scroll() {
        let value = "x".repeat(80);
        let (mut app, field) = textarea_app(&value);
        assert!(app.tree_mut().focus_text_field(field));
        // Caret at the very end of the line.
        let caret_byte = value.len();
        {
            let tree = app.tree_mut();
            let NodeKind::Custom { props, .. } = &mut tree.get_mut(field).unwrap().kind else {
                panic!("expected a Custom textarea node")
            };
            props["caret"] = serde_json::json!(caret_byte);
        }

        let theme = crate::theme::WgpuTheme::default();
        let style = theme.input(true);
        let rect = Rect::new(
            Point::new(10.0, 10.0),
            Size::new(crate::components::TEXTAREA_WIDTH_PX, 80.0),
        );
        let text_rect = rect.inset(style.padding);
        let hit_tests = vec![HitTestEntry {
            rect,
            node: field,
            action: None,
            disabled: false,
            corner_radii: CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        }];

        // A click at the very right edge of the (scrolled) visible box
        // must resolve to the caret's own end-of-line byte offset — the
        // column that scrolled left to occupy that edge — not whatever
        // much-smaller column an unscrolled box would show there.
        let text_system = mikui_text::BitmapTextSystem::new();
        let (_, resolved_caret) = textarea_caret_hit(
            app.tree(),
            &hit_tests,
            &text_system,
            FontId::BITMAP,
            &theme,
            Some(field),
            text_rect.origin.x + text_rect.size.width,
            text_rect.origin.y,
        )
        .expect("click on a focused, horizontally-scrolled textarea resolves");
        assert_eq!(
            resolved_caret, caret_byte,
            "a click at the box's right edge must resolve to the end of \
             the 80-char line (the column that scrolled into view), not \
             some much-earlier column an unscrolled box would show there"
        );
    }

    #[test]
    fn textarea_caret_hit_returns_none_for_a_miss_or_a_disabled_field() {
        let (mut app, field) = textarea_app("ab");
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(200.0, 40.0));
        let hit_tests = vec![HitTestEntry {
            rect,
            node: field,
            action: None,
            disabled: false,
            corner_radii: CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        }];
        let theme = crate::theme::WgpuTheme::default();
        let text_system = mikui_text::BitmapTextSystem::new();

        assert!(textarea_caret_hit(
            app.tree(),
            &hit_tests,
            &text_system,
            FontId::BITMAP,
            &theme,
            None,
            20.0,
            20.0
        )
        .is_none());

        let NodeKind::Custom { props, .. } = &app.tree().get(field).unwrap().kind else {
            panic!("expected a Custom node")
        };
        let mut disabled_props = props.clone();
        disabled_props["disabled"] = serde_json::json!(true);
        app.tree_mut().set_custom_props(field, &disabled_props);
        assert!(textarea_caret_hit(
            app.tree(),
            &hit_tests,
            &text_system,
            FontId::BITMAP,
            &theme,
            Some(field),
            20.0,
            20.0
        )
        .is_none());
    }

    #[test]
    fn cursor_for_hit_shows_pointer_over_a_segmented_select_despite_no_fixed_action() {
        use mikui_core::components::{Mikui as CoreMikui, SegmentedSelect};

        let app = CoreMikui::new().child(SegmentedSelect::new().option("A").option("B"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];
        let hits = vec![entry(0.0, 0.0, 120.0, 32.0, 0)]
            .into_iter()
            .map(|mut e| {
                e.node = id;
                e
            })
            .collect::<Vec<_>>();

        assert_eq!(
            cursor_for_hit(app.tree(), &hits, Point::new(10.0, 10.0)),
            PointerCursor::Pointer
        );
    }
}
