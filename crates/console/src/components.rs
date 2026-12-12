//! Console-side projection of an [`mikui_runtime::AppTree`].
//!
//! Sprint 4: the console backend now walks the shared runtime tree instead
//! of the old `Vec<Box<dyn Component>>` shape. Layout is still a flat list
//! of [`Line`]s plus the [`Selectable`] records (one per interactive
//! control — `Button` or `MenuList` item) that [`crate::high_level::Mikui`]
//! navigates and renders.
//!
//! Styling decisions come from the *typed* [`TextVariant`] /
//! [`ButtonVariant`] values on each node — never from sniffing raw class
//! strings. The one exception (#269) is the `hover:` state variant: a
//! [`ConsoleButton`] carries its node's already-*parsed* `ResolvedStyle`
//! (never the raw string) purely so `high_level::Mikui::render` can apply a
//! `hover:` color override while that button is the current keyboard
//! selection — a terminal's closest equivalent to mouse hover.
//!
//! ## One cursor across every control (#189 round 3)
//!
//! `Button` and `MenuList` rows used to be tracked separately — buttons in
//! their own `Vec`, menu items carrying a baked-in `selected` flag decided
//! at walk time. That meant a tree with only a `MenuList` had nothing for
//! the run loop to navigate (it gates on "any buttons?"), and a tree mixing
//! both only ever moved the button cursor. [`Selectable`] unifies both
//! kinds into one `Vec` in tree-walk order; [`crate::high_level::Mikui`]
//! keeps a single live cursor over it, so Up/Down/Enter work the same way
//! regardless of which kind of control is currently selected, and "is this
//! row selected" is decided once, at render time, from that one cursor —
//! never baked into a `Line` at walk time.

use mikui_runtime::{
    ActionId, AppTree, ButtonVariant, NodeId, NodeKind, ResolvedStyle, TextVariant,
};

/// Console-side projection of a runtime `Button` node.
///
/// Holds the label, the variant the styling needs, the action id so the
/// navigation loop can fire the registered closure via the tree's
/// `ActionRegistry`, and the node's parsed `style` so `render()` can apply
/// a `hover:` state-variant color override while this button is selected
/// (#269). Carries `node` (the live `NodeId`) for the same reason
/// [`ConsoleTextField`] does — see [`ConsoleButton::node`]'s own doc.
#[derive(Clone, Debug)]
pub struct ConsoleButton {
    /// This button's own runtime tree node identity — review follow-up
    /// to #345. `Mikui::build_layout` reads this (through
    /// [`Selectable::id`]) to re-find the previously-selected control by
    /// *persistent* identity after a rebuild, rather than trusting its
    /// old positional index (or an earlier fix's attempt, a recomputed
    /// traversal ordinal) to still point at the same control. A plain
    /// index drifts whenever an unrelated top-level `ScrollArea` pages to
    /// a differently-sized visible window; a recomputed ordinal (this
    /// field's own predecessor) drifts whenever *any* control anywhere in
    /// the tree is added or removed, even one on a different page of a
    /// different area that was never visible — both bugs were the same
    /// root cause: identity recomputed from the current tree/layout
    /// shape rather than carried by the control itself. `NodeId`'s own
    /// `(index, generation)` slot-arena guard (see its own doc) is
    /// genuinely persistent: it never changes for as long as this
    /// specific node exists, and never collides with a different node
    /// that later reuses the same slot. Also (#582) lets
    /// `high_level::Mikui::is_command_highlighted` recognize this
    /// specific row as the one a `Command`'s own `highlighted` index
    /// currently names, without needing a second parallel way to
    /// identify it.
    pub node: NodeId,
    pub label: String,
    pub variant: ButtonVariant,
    pub on_press: Option<ActionId>,
    pub style: ResolvedStyle,
    /// #245: folded in alongside `mikui-wgpu`/`mikui-web` — a disabled
    /// button's row still renders (dimmed, see `high_level::button_styled_
    /// content`) but [`Selectable::on_activate`] refuses to hand back its
    /// action, the terminal's equivalent of "no hit rect"/"no onclick".
    pub disabled: bool,
    /// Review follow-up (#267): this node's own cascaded opacity (composed
    /// with every ancestor's, same as `walk_children`'s own
    /// `ancestor_opacity`) was below `1.0` at walk time. Unlike `Text`/
    /// `Image`, a `Button` is `Selectable`-indexed and read back by `render`
    /// through the live cursor, not re-flattened fresh every walk purely as
    /// a `Line` — so it can't be wrapped in `Line::Dimmed` the way those two
    /// are (see that variant's own doc for why): `render()` would have to
    /// unwrap it to find the index underneath, defeating the whole point of
    /// a flat `Vec<Line>`. Carrying the flag directly on this struct instead
    /// means `high_level::button_styled_content`'s own `(is_selected,
    /// disabled)`-driven styling is untouched; `render()` just chains
    /// `.dim()` onto whatever it returns, same mechanism `Line::Dimmed`
    /// itself uses.
    pub dimmed: bool,
    /// The top-level `ScrollArea` this control sits inside, if any (#345)
    /// — its own `NodeId`, `None` for a control outside every
    /// `ScrollArea`. Review follow-up: an earlier cut stored the area's
    /// *ordinal* tree-walk position instead, which drifted the same way
    /// `ConsoleButton::node`'s own predecessor (`stable_order`) did —
    /// adding or removing a *sibling* `ScrollArea` shifts every later
    /// area's ordinal even though this control's own area never changed.
    /// A `NodeId` doesn't. `Mikui::sync_focused_scroll_area` reads this
    /// through `Selectable::scroll_area` to move the console's per-area
    /// scroll focus onto whichever area the selection cursor lands in.
    pub scroll_area: Option<NodeId>,
}

/// Console-side projection of a runtime `TextField` node (#312).
///
/// Carries `node` (the live `NodeId`) rather than just a copy of the
/// value — unlike a `Button`'s fire-and-forget `on_press`, the console's
/// typed-input edit loop ([`crate::high_level::Mikui::run`]) mutates this
/// field's `value` on every keystroke via
/// `mikui_runtime::AppTree::set_text_field_value`, so it needs the node
/// identity to write back to, not just a read-time snapshot. `caret` is
/// likewise read straight from the tree (#449) — real mid-string caret
/// placement, driven through `mikui_core::headless::TextEditState`, rather
/// than the pre-#449 append/remove-at-the-end-only edit loop.
#[derive(Clone, Debug)]
pub struct ConsoleTextField {
    pub node: NodeId,
    pub value: String,
    pub caret: usize,
    pub placeholder: String,
    pub disabled: bool,
    pub invalid: bool,
    /// See [`ConsoleButton::dimmed`]'s own doc.
    pub dimmed: bool,
    /// See [`ConsoleButton::scroll_area`]'s own doc.
    pub scroll_area: Option<NodeId>,
}

/// Console-side projection of a `"toggle"` `NodeKind::Custom` node (#580).
///
/// Carries `node` (the live `NodeId`), same reason [`ConsoleTextField`]
/// does: Space/Enter must write the flip back to the tree through
/// `mikui_core::components::toggle::activate`, not just read a
/// construction-time snapshot. Never has a precomputed `on_activate()`
/// action (see that method's own doc) — the action to fire isn't known
/// until `activate` has actually flipped `checked` and picked
/// `on_check_action`/`on_uncheck_action` accordingly.
#[derive(Clone, Debug)]
pub struct ConsoleToggle {
    pub node: NodeId,
    pub label: String,
    pub checked: bool,
    pub disabled: bool,
    /// See [`ConsoleButton::dimmed`]'s own doc.
    pub dimmed: bool,
    /// See [`ConsoleButton::scroll_area`]'s own doc.
    pub scroll_area: Option<NodeId>,
}

/// Console-side projection of a `"slider"` `NodeKind::Custom` node
/// (#580/#598).
///
/// Carries `node`, same reason [`ConsoleToggle`] does: Left/Right write
/// the new value back to the tree through
/// `mikui_core::components::slider::{increment, decrement}`, not just
/// read a construction-time snapshot. Unlike `Toggle`, a `Slider` never
/// has an `ActionId` to fire at all — see `mikui_core::components::
/// Slider`'s own doc for why `on_change` is deliberately absent — so
/// `run()`'s Left/Right handler has nothing to fire, only a value to
/// write and a redraw to force.
///
/// `Up`/`Down` stay bound to inter-control navigation on the console
/// (same as every other row); only `Left`/`Right` adjust this row's
/// value, matching the W3C APG convention of a dedicated key pair for
/// "adjust the control" separate from whatever moves focus — not the
/// headless `Slider::handle_key_down`'s own `ArrowUp`/`ArrowDown`-also-
/// adjust mapping, which only makes sense where arrow keys aren't
/// already claimed for navigation (wgpu/web, once focus-driven keyboard
/// activation reaches a slider there).
#[derive(Clone, Debug)]
pub struct ConsoleSlider {
    pub node: NodeId,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub value: f32,
    pub disabled: bool,
    /// See [`ConsoleButton::dimmed`]'s own doc.
    pub dimmed: bool,
    /// See [`ConsoleButton::scroll_area`]'s own doc.
    pub scroll_area: Option<NodeId>,
}

/// Console-side projection of a `"segmented_select"` `NodeKind::Custom`
/// node (#580/#598) — see [`ConsoleSlider`]'s own doc for the Left/Right-
/// adjusts, Up/Down-navigates split this shares.
#[derive(Clone, Debug)]
pub struct ConsoleSegmentedSelect {
    pub node: NodeId,
    pub options: Vec<String>,
    pub selected: usize,
    pub disabled: bool,
    /// See [`ConsoleButton::dimmed`]'s own doc.
    pub dimmed: bool,
    /// See [`ConsoleButton::scroll_area`]'s own doc.
    pub scroll_area: Option<NodeId>,
}

/// Console-side projection of an `"input_otp"` `NodeKind::Custom` node
/// (#582).
///
/// Carries `node`, same reason [`ConsoleTextField`] does: Enter toggles
/// typed-input edit mode (same flag, same convention — see
/// `crate::high_level::Mikui::run`'s own `editing` doc), and each
/// keystroke while editing writes back to the tree through
/// `mikui_core::components::input_otp::apply_key`, not just a
/// construction-time snapshot. Never has a precomputed `on_activate()`
/// action either, for the same reason [`ConsoleTextField`] doesn't: the
/// action (if any) isn't known until a keystroke actually completes the
/// code, not at Enter-to-edit time.
#[derive(Clone, Debug)]
pub struct ConsoleInputOtp {
    pub node: NodeId,
    pub value: String,
    pub length: usize,
    pub disabled: bool,
    /// See [`ConsoleButton::dimmed`]'s own doc.
    pub dimmed: bool,
    /// See [`ConsoleButton::scroll_area`]'s own doc (review: this field
    /// was missing entirely, so an `InputOtp` inside a `ScrollArea`
    /// could be selected but paging never followed it).
    pub scroll_area: Option<NodeId>,
}

/// Console-side projection of a `Command`'s query box — the
/// `"command_query"` `NodeKind::Custom` node, same shape [`ConsoleInputOtp`]
/// above is (`node` for write-back, Enter toggles typed-input edit mode,
/// no precomputed `on_activate()`). Unlike `InputOtp`, Up/Down *also*
/// work while editing — they move the highlighted item among `Command`'s
/// own sibling `Button` rows (`mikui_core::components::command::
/// move_highlight`), not the console's own global row cursor — and Enter
/// confirms that highlighted item (`confirm_highlighted`) rather than
/// just leaving edit mode, since a `Command` is a list first, a text
/// field second (same reasoning `WgpuApp::apply_focused_command_key`'s
/// own doc gives). The item `Button`/empty-state `Text` rows this filters
/// are ordinary sibling `Selectable`s elsewhere in this same cursor space
/// — `mikui_core::components::command::refilter`'s `AppTree::set_class`
/// writes are what makes `walk_children`'s own `node.resolved.hidden`
/// check (#582 review: it didn't honor `hidden` at all before this) skip
/// a filtered-out one on the very next re-walk, no separate console-side
/// visibility plumbing needed.
#[derive(Clone, Debug)]
pub struct ConsoleCommandQuery {
    pub node: NodeId,
    pub query: String,
    pub placeholder: String,
    pub disabled: bool,
    /// See [`ConsoleButton::dimmed`]'s own doc.
    pub dimmed: bool,
    /// See [`ConsoleButton::scroll_area`]'s own doc (review: this field
    /// was missing entirely).
    pub scroll_area: Option<NodeId>,
}

/// Console-side projection of a `ContextMenu`'s trigger — the
/// `"context_menu_trigger"` `NodeKind::Custom` node (#582). Carries
/// `node` for write-back (`open_context_menu`/`close_context_menu`/
/// `move_highlight`), same reason [`ConsoleCommandQuery`] does. `open`
/// is a read-time snapshot, not live state of its own: `crate::
/// high_level::Mikui::run`'s dedicated "selected row is an open trigger"
/// match arm reads it straight from this struct (via `self.selectables`,
/// rebuilt after every state-changing key) rather than re-querying the
/// tree, the same convention every other `Console*` struct's own fields
/// follow. Unlike `CommandQuery`, there's no separate `self.editing`
/// flag to gate on: `open` *is* the gate, already live tree state with
/// nothing console-side to duplicate it — see `crate::high_level::
/// Mikui::is_item_highlighted`'s own doc for the one place that
/// distinction actually matters.
#[derive(Clone, Debug)]
pub struct ConsoleContextMenuTrigger {
    pub node: NodeId,
    pub label: String,
    pub open: bool,
    pub disabled: bool,
    /// See [`ConsoleButton::dimmed`]'s own doc.
    pub dimmed: bool,
    /// See [`ConsoleButton::scroll_area`]'s own doc (review: this field
    /// was missing entirely).
    pub scroll_area: Option<NodeId>,
}

/// Console-side projection of one `"hover_card_trigger"` `NodeKind::Custom`
/// node (written by `mikui_core::components::HoverCard::lower_to_tree`).
/// Unlike [`ConsoleContextMenuTrigger`], `open` is never written by a key
/// handler here — `crate::high_level::Mikui::sync_hover_cards` derives it
/// every `build_layout` purely from whether this row is the one currently
/// selected (see that method's own doc for why: a terminal has no
/// "hovering" to delay against).
#[derive(Clone, Debug)]
pub struct ConsoleHoverCardTrigger {
    pub node: NodeId,
    pub label: String,
    pub open: bool,
    pub disabled: bool,
    /// See [`ConsoleButton::dimmed`]'s own doc.
    pub dimmed: bool,
    /// See [`ConsoleButton::scroll_area`]'s own doc (review: this field
    /// was missing entirely).
    pub scroll_area: Option<NodeId>,
}

/// Console-side projection of an `AlertDialog`'s trigger — the
/// `"alert_dialog_trigger"` `NodeKind::Custom` node (#672 round 2).
/// Same shape as [`ConsoleContextMenuTrigger`] — `open`/`highlighted`
/// are read-time snapshots of live tree state, with the run loop's own
/// "selected row is an open trigger" guard reading them straight from
/// here, same reason that struct's own doc gives. `highlighted`
/// identifies Cancel (`0`) or Action (`1`) — see `AlertDialog`'s own
/// trigger-prop doc for why the console needs this at all when
/// `mikui-wgpu` doesn't (no real per-`NodeId` Tab focus here).
#[derive(Clone, Debug)]
pub struct ConsoleAlertDialogTrigger {
    pub node: NodeId,
    pub label: String,
    pub open: bool,
    pub highlighted: usize,
    pub disabled: bool,
    /// See [`ConsoleButton::dimmed`]'s own doc.
    pub dimmed: bool,
    /// See [`ConsoleButton::scroll_area`]'s own doc (review: this field
    /// was missing entirely).
    pub scroll_area: Option<NodeId>,
}

/// Console-side projection of a `Collapsible`/`AccordionItem`'s shared
/// trigger — the `"disclosure_trigger"` `NodeKind::Custom` node (#582
/// round 4). Unlike [`ConsoleContextMenuTrigger`], there's no submenu
/// navigation state to carry (no `highlighted`): Enter/Space simply
/// toggles it, same shape [`ConsoleToggle`] already has — `crate::
/// high_level::Mikui::activate_selected` special-cases this variant the
/// same way it already does `Toggle`, calling `mikui_core::components::
/// disclosure::toggle_disclosure` directly rather than reading
/// `on_activate()` (which, same reason `Toggle`'s own doc gives, always
/// returns `None` here).
#[derive(Clone, Debug)]
pub struct ConsoleDisclosureTrigger {
    pub node: NodeId,
    pub label: String,
    pub open: bool,
    pub disabled: bool,
    /// See [`ConsoleButton::dimmed`]'s own doc.
    pub dimmed: bool,
    /// See [`ConsoleButton::scroll_area`]'s own doc (review: this field
    /// was missing entirely).
    pub scroll_area: Option<NodeId>,
}

/// Console-side projection of one row of a `"menu_list"` `NodeKind::Custom`
/// node (written by `mikui_core::components::MenuList::lower_to_tree`).
#[derive(Clone, Debug)]
pub struct ConsoleMenuItem {
    /// The owning `menu_list` node's own `NodeId` — items aren't separate
    /// tree nodes (`MenuList::lower_to_tree` packs them into one Custom
    /// node's `props`), so there's no per-item `NodeId` the way a
    /// `Button`/`TextField`/etc. has one. Paired with `item_index` as
    /// this item's own [`SelectableId::MenuItem`] — see that variant's
    /// own doc.
    pub menu_node: NodeId,
    /// This item's own index within that `MenuList`'s `items` array —
    /// the other half of its [`SelectableId::MenuItem`] identity.
    pub item_index: usize,
    pub label: String,
    /// Action fired on confirm, if the `MenuList` was built with
    /// `.on_select(...)`. One action per item, each closing over its own
    /// fixed index — see `MenuList::on_select`'s doc comment.
    pub on_select: Option<ActionId>,
    /// Whether this item was the `MenuList`'s *construction-time* default
    /// selection (`.selected_index(...)`, or item 0 otherwise). The run
    /// loop reads this exactly once, to seed its live cursor before the
    /// first render — it is not consulted again afterwards.
    pub initial: bool,
    /// See [`ConsoleButton::dimmed`]'s own doc.
    pub dimmed: bool,
    /// See [`ConsoleButton::scroll_area`]'s own doc.
    pub scroll_area: Option<NodeId>,
}

/// A [`Selectable`]'s identity — persistent across any `Mikui::build_layout`
/// rebuild, unlike that control's position in the (re-flattened, re-paged)
/// `Vec<Selectable>` itself. Two earlier cuts of #345's review follow-up
/// both tried deriving identity from something *recomputed on each walk*
/// instead: first a raw positional index (drifted whenever an unrelated
/// `ScrollArea` paged to a differently-sized window), then a traversal
/// ordinal assigned fresh every walk (drifted whenever *any* control
/// anywhere in the tree was added or removed, even one on a hidden page of
/// a different area — the same root cause, just reached a different way).
/// This type carries identity from the tree node itself instead, so it
/// never needs recomputing and is immune to both: a control's own `NodeId`
/// (or, for a `MenuList` item, its owning node's `NodeId` plus its index)
/// doesn't change just because something *else* in the tree changed size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectableId {
    /// `Button`/`TextField`/`Toggle`/`Slider`/`SegmentedSelect`: the
    /// runtime tree node's own `NodeId`. `NodeId`'s own `(index,
    /// generation)` slot-arena guard (see its own doc) is what makes this
    /// safe to compare across rebuilds even if nodes were added or
    /// removed in between — a different node recycling the same slot
    /// index gets a different generation, so it can never be mistaken
    /// for this one.
    Node(NodeId),
    /// A `MenuList` item: the owning `menu_list` node's `NodeId`, plus
    /// this item's index within that menu's own `items` array (see
    /// [`ConsoleMenuItem::menu_node`]/`item_index`'s own doc for why
    /// there's no per-item `NodeId` to use instead).
    MenuItem(NodeId, usize),
}

/// One interactive control, in tree-walk order. [`crate::high_level::Mikui`]
/// keeps a single selection cursor as an index into a `Vec<Selectable>`
/// built by [`walk_tree`], so Up/Down/Enter behave identically whether the
/// row under the cursor is a `Button` or a `MenuList` item.
#[derive(Clone, Debug)]
pub enum Selectable {
    Button(ConsoleButton),
    MenuItem(ConsoleMenuItem),
    TextField(ConsoleTextField),
    Toggle(ConsoleToggle),
    Slider(ConsoleSlider),
    SegmentedSelect(ConsoleSegmentedSelect),
    InputOtp(ConsoleInputOtp),
    CommandQuery(ConsoleCommandQuery),
    ContextMenuTrigger(ConsoleContextMenuTrigger),
    HoverCardTrigger(ConsoleHoverCardTrigger),
    AlertDialogTrigger(ConsoleAlertDialogTrigger),
    DisclosureTrigger(ConsoleDisclosureTrigger),
}

impl Selectable {
    /// The action to fire when this control is confirmed (Enter/Space),
    /// if any was registered. A `TextField` never has one — Enter instead
    /// toggles the run loop's typed-input edit mode (#312), handled
    /// entirely in `crate::high_level::Mikui::run`, not through the
    /// `ActionRegistry`. A `Toggle` never has one either, for a different
    /// reason (see [`ConsoleToggle`]'s own doc): the run loop's
    /// `activate_selected` special-cases it, calling
    /// `mikui_core::components::toggle::activate` instead of reading this.
    /// `Slider`/`SegmentedSelect` never have one either — Left/Right, not
    /// Enter/Space, drive them (see [`ConsoleSlider`]'s own doc), so
    /// `on_activate` is simply a no-op for both.
    pub fn on_activate(&self) -> Option<ActionId> {
        match self {
            Selectable::Button(button) if button.disabled => None,
            Selectable::Button(button) => button.on_press,
            Selectable::MenuItem(item) => item.on_select,
            Selectable::TextField(_) => None,
            Selectable::Toggle(_) => None,
            Selectable::Slider(_) => None,
            Selectable::SegmentedSelect(_) => None,
            Selectable::InputOtp(_) => None,
            Selectable::CommandQuery(_) => None,
            // Enter's meaning (open/confirm) depends on `open`, which
            // `crate::high_level::Mikui::handle_enter`'s own dedicated
            // match arm already branches on before ever reaching
            // `activate_selected` — see that method's own doc.
            Selectable::ContextMenuTrigger(_) => None,
            // Non-interactive: a hover card's own open/closed state is
            // derived purely from selection (`sync_hover_cards`'s own
            // doc), not fired on Enter.
            Selectable::HoverCardTrigger(_) => None,
            // Same reason as `ContextMenuTrigger` just above — `handle_
            // enter`'s own dedicated match arm opens it instead.
            Selectable::AlertDialogTrigger(_) => None,
            // Same reason as `Toggle` just above — `activate_selected`'s
            // own special case calls `disclosure::toggle_disclosure`
            // directly instead.
            Selectable::DisclosureTrigger(_) => None,
        }
    }

    pub fn label(&self) -> &str {
        match self {
            Selectable::Button(button) => &button.label,
            Selectable::MenuItem(item) => &item.label,
            Selectable::TextField(field) => &field.value,
            Selectable::Toggle(toggle) => &toggle.label,
            Selectable::Slider(_) => "",
            Selectable::SegmentedSelect(select) => select
                .options
                .get(select.selected)
                .map(String::as_str)
                .unwrap_or(""),
            Selectable::InputOtp(otp) => &otp.value,
            Selectable::CommandQuery(query) => &query.query,
            Selectable::ContextMenuTrigger(trigger) => &trigger.label,
            Selectable::HoverCardTrigger(trigger) => &trigger.label,
            Selectable::AlertDialogTrigger(trigger) => &trigger.label,
            Selectable::DisclosureTrigger(trigger) => &trigger.label,
        }
    }

    /// Whether Left/Right on this row adjust its own value instead of
    /// moving the selection cursor — see [`ConsoleSlider`]'s own doc for
    /// why this split exists only on the console backend.
    pub fn is_adjustable(&self) -> bool {
        matches!(
            self,
            Selectable::Slider(slider) if !slider.disabled
        ) || matches!(
            self,
            Selectable::SegmentedSelect(select) if !select.disabled
        )
    }

    /// The top-level `ScrollArea` this control lives inside, if any
    /// (#345) — see [`ConsoleButton::scroll_area`]'s own doc.
    /// `Mikui::sync_focused_scroll_area` reads this to follow the unified
    /// selection cursor's per-area scroll focus.
    pub fn scroll_area(&self) -> Option<NodeId> {
        match self {
            Selectable::Button(button) => button.scroll_area,
            Selectable::MenuItem(item) => item.scroll_area,
            Selectable::TextField(field) => field.scroll_area,
            Selectable::Toggle(toggle) => toggle.scroll_area,
            Selectable::Slider(slider) => slider.scroll_area,
            Selectable::SegmentedSelect(select) => select.scroll_area,
            Selectable::InputOtp(otp) => otp.scroll_area,
            Selectable::CommandQuery(query) => query.scroll_area,
            Selectable::ContextMenuTrigger(trigger) => trigger.scroll_area,
            Selectable::HoverCardTrigger(trigger) => trigger.scroll_area,
            Selectable::AlertDialogTrigger(trigger) => trigger.scroll_area,
            Selectable::DisclosureTrigger(trigger) => trigger.scroll_area,
        }
    }

    /// This control's persistent identity — see [`SelectableId`]'s own
    /// doc for what it is and why `Mikui::build_layout` needs it.
    pub fn id(&self) -> SelectableId {
        match self {
            Selectable::Button(button) => SelectableId::Node(button.node),
            Selectable::MenuItem(item) => SelectableId::MenuItem(item.menu_node, item.item_index),
            Selectable::TextField(field) => SelectableId::Node(field.node),
            Selectable::Toggle(toggle) => SelectableId::Node(toggle.node),
            Selectable::Slider(slider) => SelectableId::Node(slider.node),
            Selectable::SegmentedSelect(select) => SelectableId::Node(select.node),
            Selectable::InputOtp(otp) => SelectableId::Node(otp.node),
            Selectable::CommandQuery(query) => SelectableId::Node(query.node),
            Selectable::ContextMenuTrigger(trigger) => SelectableId::Node(trigger.node),
            Selectable::HoverCardTrigger(trigger) => SelectableId::Node(trigger.node),
            Selectable::AlertDialogTrigger(trigger) => SelectableId::Node(trigger.node),
            Selectable::DisclosureTrigger(trigger) => SelectableId::Node(trigger.node),
        }
    }
}

/// One row in the flattened render plan produced from a runtime tree.
///
/// The console backend can't paint nested boxes, so it flattens the tree
/// into a sequence of lines. [`Line::Button`] and [`Line::MenuListItem`]
/// both reference the matching [`Selectable`] in the parent app's unified
/// cursor space by index — "is this row selected" is a render-time
/// comparison against that one live cursor, not data carried on the `Line`
/// itself (#189 round 3: a `Line`-baked `selected` flag can't reflect
/// input that happens after the tree was walked).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Heading(String),
    Body(String),
    Muted(String),
    Spacer,
    Button(usize),
    MenuListItem(usize),
    /// A `TextField` row (#312), referencing its [`Selectable::TextField`]
    /// in the same unified cursor space as `Button`/`MenuListItem` — see
    /// that variant's own doc for why `is this row selected/editing`
    /// stays a render-time comparison rather than something baked in here.
    TextField(usize),
    /// A `Toggle` row (#580), referencing its [`Selectable::Toggle`] in the
    /// same unified cursor space — see that variant's own doc for why
    /// Space/Enter on this row goes through `activate_selected`'s special
    /// case rather than `Selectable::on_activate`.
    Toggle(usize),
    /// A `Slider` row (#580/#598), referencing its [`Selectable::Slider`]
    /// in the same unified cursor space — see that variant's own doc for
    /// why Left/Right (not Up/Down/Space/Enter) adjust it.
    Slider(usize),
    /// A `SegmentedSelect` row (#580/#598), referencing its
    /// [`Selectable::SegmentedSelect`] in the same unified cursor space —
    /// see [`ConsoleSlider`]'s own doc for the same Left/Right-adjusts
    /// split.
    SegmentedSelect(usize),
    /// An `InputOtp` row (#582), referencing its [`Selectable::InputOtp`]
    /// in the same unified cursor space — see that variant's own doc for
    /// why Enter toggles typed-input edit mode the same way
    /// [`Line::TextField`]'s does, rather than going through
    /// `activate_selected`.
    InputOtp(usize),
    /// A `Command`'s query-box row (#582), referencing its
    /// [`Selectable::CommandQuery`] in the same unified cursor space —
    /// see that variant's own doc for why Up/Down work differently here
    /// than any other row (move the highlighted item, not the global
    /// cursor) while editing.
    CommandQuery(usize),
    /// A `ContextMenu`'s trigger row (#582), referencing its
    /// [`Selectable::ContextMenuTrigger`] in the same unified cursor
    /// space — see that variant's own doc for why Up/Down/Enter/Esc work
    /// differently here than any other row while `open`. Its item
    /// `Button` rows are ordinary sibling `Line::Button`s elsewhere in
    /// this same flattened layout, pushed by this same `walk_children`
    /// pass recursing into the content `View` once it's no longer
    /// `hidden` — same "no separate console-side visibility plumbing
    /// needed" mechanism [`Line::CommandQuery`]'s own doc describes.
    ContextMenuTrigger(usize),
    /// A `HoverCard`'s trigger row (#582), referencing its
    /// [`Selectable::HoverCardTrigger`] in the same unified cursor
    /// space. Its own content `Text` row is an ordinary sibling line
    /// elsewhere in this same flattened layout, pushed by this same
    /// `walk_children` pass recursing into the content `View` once
    /// `crate::high_level::Mikui::sync_hover_cards` has cleared its
    /// `hidden` class — same mechanism [`Line::ContextMenuTrigger`]'s
    /// own doc describes, minus any key handling of its own: no
    /// Up/Down/Enter/Esc branch needed, since `open` is derived purely
    /// from selection, never toggled by a keystroke on this row.
    HoverCardTrigger(usize),
    /// An `AlertDialog`'s trigger row (#672 round 2), referencing its
    /// [`Selectable::AlertDialogTrigger`] in the same unified cursor
    /// space — same mechanism [`Line::ContextMenuTrigger`]'s own doc
    /// describes (Up/Down/Enter/Esc work differently here than any
    /// other row while `open`; its title/description `Text` rows and
    /// Cancel/Action `Button` rows are ordinary siblings elsewhere in
    /// this same flattened layout, pushed by this same `walk_children`
    /// pass once the content `View` is no longer `hidden`).
    AlertDialogTrigger(usize),
    /// A `Collapsible`/`AccordionItem`'s shared trigger row (#582 round
    /// 4), referencing its [`Selectable::DisclosureTrigger`] in the same
    /// unified cursor space. No special Up/Down/Esc handling unlike
    /// `ContextMenuTrigger`/`AlertDialogTrigger` above — just Enter/Space
    /// toggling it, same as [`Line::Toggle`]. Its content rows are
    /// ordinary siblings elsewhere in this same flattened layout, pushed
    /// by this same `walk_children` pass once `mikui_core::components::
    /// disclosure::toggle_disclosure` has cleared the content `View`'s
    /// own `hidden` class.
    DisclosureTrigger(usize),
    /// Top border of a `Card` node's bordered box (#270) — the console's
    /// own native primitive for the card chrome every other backend paints
    /// as a filled/stroked rect. Everything between a `CardTop` and its
    /// matching `CardBottom` is the card's flattened children, unindented
    /// — the terminal has no nested-box model, so the border is the only
    /// visual cue, same spirit as `mikui-wgpu`'s pre-#270 `bg-card`
    /// class-driven tint being the only cue there before a real `Card`
    /// node existed.
    CardTop,
    CardBottom,
    /// Documented stub for an `Image` node (#196): the terminal has no
    /// pixel/texture rendering primitive (no sixel/kitty-graphics support
    /// here), so this is the backend-native visual cue ADR 0015 asks for —
    /// a placeholder carrying the image's dimensions, rather than silently
    /// dropping it from the flow.
    Image {
        width: u32,
        height: u32,
    },
    /// Console-native scroll affordance for a `ScrollArea` node (#337): a
    /// flattened `[page/total_pages]` line rather than a real clipped
    /// viewport, per ADR 0015's "no nested-box model" console rule. Printed
    /// immediately after the currently-visible window of the area's
    /// flattened content — see `push_scroll_area_lines`.
    ScrollIndicator {
        page: usize,
        total_pages: usize,
        /// This top-level `ScrollArea`'s own `NodeId`, a stable fact about
        /// *which area this is*, not a snapshot of whether it happens to
        /// be focused right now. Review follow-up: an earlier cut of this
        /// field carried the area's ordinal tree-walk position instead,
        /// which stopped identifying the same area once a sibling
        /// `ScrollArea` was added or removed — exactly the identity bug
        /// `ConsoleButton::node` (see its own doc) was fixed for on the
        /// selection side; this field needed the same fix on the
        /// scroll-focus side. `high_level::Mikui::render` compares this
        /// against the live `ConsoleApp::focused_scroll_area()` fresh on
        /// every render (the same pattern `Line::Button`/
        /// `Line::MenuListItem`/etc. already use for "is this one
        /// selected," never baked into the `Line`) to decide whether to
        /// print the leading "> " marker [`Line::MenuListItem`] already uses
        /// for the selection cursor. Caching a `focused: bool` here instead
        /// — an earlier cut of #345 did exactly that — goes stale the
        /// moment focus changes without a `build_layout()` rebuild (Tab/
        /// Shift-Tab and arrow-key focus-follow both mutate only
        /// `ConsoleApp`, never the tree, so nothing triggers one).
        area: NodeId,
    },
    /// Console-native rendering of a `"badge"` `NodeKind::Custom` node
    /// (#580) — `mikui_core::components::Badge` lowers to the exact same
    /// schema `mikui_wgpu::bridge::builtins::BadgeRenderer` already parses
    /// (#192); this is `mikui-console`'s half of finishing it to 3/3
    /// backends. Non-interactive (no `Selectable` entry, same as
    /// `Line::Image`) — a badge carries no focus/activation state. `size`
    /// is parsed from the node's props but otherwise unused here: the
    /// terminal has no font-size concept, same call `Button`/`Text`
    /// already make for their own variant/size axes.
    Badge {
        label: String,
        variant: ConsoleBadgeVariant,
    },
    /// A content-bearing line wrapped because its source node's `#267`
    /// [`mikui_runtime::Transform::opacity`] was set below `1.0` (via
    /// `AppTree::set_opacity`) — the console's only representable piece of
    /// the per-node rotation/scale/opacity primitive. `walk_children` wraps
    /// any *simple* line's own push in this when the source node's opacity
    /// is less than `1.0` — `Text`/`Image`/`CardTop`/`CardBottom`/`Badge`/
    /// `ScrollIndicator` (review follow-up: originally only `Text`/`Image`
    /// did, the rest stayed fully bright under a faded ancestor; see
    /// `dim_if_transparent`'s own doc for the full list and for why the
    /// `Selectable`-indexed rows — `Button`/`TextField`/`Toggle`/`Slider`/
    /// `SegmentedSelect`/`MenuListItem` — dim through their own struct
    /// field instead of this variant); `high_level::Mikui::render`
    /// unwraps it and chains crossterm's `Attribute::Dim` onto whatever
    /// styling the inner line would otherwise get.
    ///
    /// A `Box` because `Line` is otherwise a flat, unboxed enum and this is
    /// the one variant that wraps another `Line` by value — cheap relative
    /// to the `String`s `walk_tree`/`walk_children` already heap-allocate
    /// building this `Vec<Line>` fresh every walk; this is not the
    /// zero-per-frame-allocation path `AppTree`'s own `set_rotation`/
    /// `set_scale`/`set_opacity` setters guarantee (see that type's doc
    /// comment) — that contract covers mutating the tree, not re-flattening
    /// it into lines for the terminal.
    ///
    /// Terminals have no fractional alpha, so this is a binary cue (dim or
    /// not) rather than a continuous fade — a host animating opacity from
    /// `1.0` to `0.0` sees one visible step here, not a smooth transition.
    /// `0.0` still produces a (maximally dimmed) line rather than dropping
    /// it from the flattened output: doing the latter would shift every
    /// later line's row position, a more surprising behavior change than a
    /// line the host asked to fade out still occupying its row.
    ///
    /// `rotation`/`scale` have **no representable effect in this backend at
    /// all** — not even approximated — and this variant carries nothing for
    /// either. The terminal has no pixel/geometry model (ADR 0015: "there is
    /// no nested-box model"; a `Line` is a fixed-width text row, not
    /// anything with an angle or a scale factor), so there is no sensible
    /// terminal-native cue to invent (box-drawing "tilt" characters or a
    /// resized glyph are not a real rotation/scale and would misrepresent
    /// the primitive rather than document its absence). This is the
    /// documented backend gap issue #267's acceptance criteria explicitly
    /// allows ("console may only meaningfully support opacity/no-op the
    /// others — document the gap explicitly rather than hide it").
    Dimmed(Box<Line>),
}

/// Visual flavour of a [`Line::Badge`] row — mirrors
/// `mikui_wgpu::theme::BadgeVariant` one-for-one (see
/// `mikui_core::components::BadgeVariant`'s own doc for why every backend
/// gets its own copy of this enum rather than a shared one).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsoleBadgeVariant {
    Default,
    Destructive,
    Outline,
    Secondary,
    Ghost,
    Link,
}

/// Parse a `"badge"` node's `variant` prop string into a
/// [`ConsoleBadgeVariant`], falling back to `Default` for an absent or
/// unrecognized value — mirrors
/// `mikui_wgpu::bridge::builtins::badge_variant`'s own fallback exactly.
fn console_badge_variant(s: Option<&str>) -> ConsoleBadgeVariant {
    match s.unwrap_or("default") {
        "destructive" => ConsoleBadgeVariant::Destructive,
        "outline" => ConsoleBadgeVariant::Outline,
        "secondary" => ConsoleBadgeVariant::Secondary,
        "ghost" => ConsoleBadgeVariant::Ghost,
        "link" => ConsoleBadgeVariant::Link,
        _ => ConsoleBadgeVariant::Default,
    }
}

/// The console's view of a `ScrollArea`'s live scroll state (#337, extended
/// per-area by #345) — host-side, never tree data, same as `mikui-wgpu`'s
/// own `HashMap<NodeId, f32>` scroll offsets (see `NodeKind::ScrollArea`'s
/// doc comment).
///
/// `pages` carries one entry per top-level `ScrollArea`, keyed by that
/// area's own `NodeId` — `push_scroll_area_lines` looks up an area's own
/// page by its id, falling back to `page` (the #337-era single global
/// cursor) when `pages` has no entry for that id: every call site that
/// only ever had one `ScrollArea` (or none), which is most of this
/// module's own tests, can keep passing just `page` and never touch
/// `pages` at all. Review follow-up: an earlier cut keyed `pages` by
/// ordinal tree-walk position instead, which silently answered for the
/// *wrong* area the moment a sibling `ScrollArea` was added or removed —
/// a `NodeId` doesn't drift that way. `page_lines` is how many flattened
/// lines make up one page, shared equally by every top-level `ScrollArea`
/// in the frame.
///
/// Carries no notion of *which* area is scroll-focused (#345) — that's a
/// render-time fact compared live against `ConsoleApp::focused_scroll_area()`
/// (see [`Line::ScrollIndicator::area`]'s own doc for why), not something
/// this walk-time struct needs to know at all.
///
/// `Default` yields `page_lines: usize::MAX`, i.e. "show everything on one
/// page" — the right behavior for call sites (most existing tests) that
/// don't care about pagination at all.
#[derive(Clone, Copy, Debug)]
pub struct ScrollWindow<'a> {
    pub page: usize,
    pub page_lines: usize,
    pub pages: &'a [(NodeId, usize)],
}

impl Default for ScrollWindow<'_> {
    fn default() -> Self {
        Self {
            page: 0,
            page_lines: usize::MAX,
            pages: &[],
        }
    }
}

impl ScrollWindow<'_> {
    /// The page top-level `ScrollArea` `area_id` shows — `pages`'s own
    /// entry for it if present, `page` otherwise. See this struct's own
    /// doc for why that fallback keeps every single-area (or no-area) call
    /// site working unchanged.
    fn page_for(&self, area_id: NodeId) -> usize {
        self.pages
            .iter()
            .find(|(id, _)| *id == area_id)
            .map(|(_, page)| *page)
            .unwrap_or(self.page)
    }
}

/// Aggregated pagination facts [`walk_tree`] collects across every *top-
/// level* `ScrollArea` it windows (#337 round 2) — one whose own content is
/// itself not already inside another `ScrollArea`'s window; a nested one
/// renders transparently and contributes nothing here (see
/// `push_scroll_area_lines`'s doc for why).
#[derive(Clone, Debug, Default)]
pub struct ScrollStats {
    /// The largest `total_pages` any one top-level `ScrollArea` reported,
    /// `1` if the tree had none — what a single-area caller clamps its
    /// stored [`ScrollWindow::page`] against, mirroring `mikui-wgpu`'s own
    /// post-layout scroll-offset clamp. See `total_pages_per_area` for the
    /// per-area equivalent a multi-area caller (#345) needs instead.
    pub max_total_pages: usize,
    /// How many top-level `ScrollArea`s were windowed this walk.
    pub scroll_area_count: usize,
    /// Sum, across every top-level `ScrollArea`, of its own *unwindowed*
    /// flattened content line count — i.e. how many lines its content
    /// would take with no pagination applied at all. Lets a caller work
    /// out how many of this frame's lines sit *outside* any `ScrollArea`
    /// (a heading above it, a footer below) by subtracting this (plus
    /// `scroll_area_count`, one `Line::ScrollIndicator` per area) from the
    /// walked layout's own length.
    pub total_scroll_content_lines: usize,
    /// Each top-level `ScrollArea`'s own id and `total_pages`, in
    /// tree-walk order — lets a caller clamp every area's
    /// independently-tracked page against its own real content via
    /// `ConsoleApp::clamp_all_scroll_pages`, not just the single largest
    /// one `max_total_pages` reports, and (via the `NodeId` half) prune
    /// or re-focus an area that no longer exists rather than mistaking a
    /// different area now occupying its old ordinal slot. Review
    /// follow-up: `scroll_area_count` alone can't tell *which* areas are
    /// still present, only how many — carrying each one's own identity
    /// here is what lets `ConsoleApp` track per-area state correctly
    /// across a tree whose `ScrollArea`s come and go.
    pub total_pages_per_area: Vec<(NodeId, usize)>,
}

impl ScrollStats {
    fn record_scroll_area(&mut self, area_id: NodeId, total_pages: usize, total_lines: usize) {
        self.max_total_pages = self.max_total_pages.max(total_pages);
        self.scroll_area_count += 1;
        self.total_scroll_content_lines += total_lines;
        self.total_pages_per_area.push((area_id, total_pages));
    }
}

/// Walk an [`AppTree`] and flatten it into lines + a unified list of
/// interactive controls for the terminal renderer.
///
/// See [`ScrollStats`] for what the return value reports.
pub fn walk_tree(
    tree: &AppTree,
    layout: &mut Vec<Line>,
    selectables: &mut Vec<Selectable>,
    scroll: ScrollWindow,
) -> ScrollStats {
    let mut stats = ScrollStats {
        max_total_pages: 1,
        ..ScrollStats::default()
    };
    let Some(root) = tree.get(tree.root()) else {
        return stats;
    };
    // #267 review follow-up: the root's own `transform.opacity` (settable
    // via `AppTree::set_opacity(tree.root(), ...)`, same as any other
    // node) used to be silently dropped here — this function always
    // seeded the cascade at `1.0` regardless of what the root itself
    // carried, so a root-only opacity change rendered fully visible
    // console output while wgpu/web both dimmed. Seeding with the root's
    // own opacity instead makes it cascade into every descendant exactly
    // the way any other ancestor's opacity already does (see
    // `walk_children`'s own doc on `ancestor_opacity`) — rotation/scale
    // stay the documented no-ops they always were on this backend (see
    // `Line::Dimmed`'s own doc: "rotation/scale have no representable
    // effect in this backend at all").
    walk_children(
        tree,
        &root.children,
        layout,
        selectables,
        Some(scroll),
        // Not yet inside any top-level `ScrollArea` at the root (#345) —
        // see `walk_children`'s own doc on this parameter.
        None,
        &mut stats,
        root.transform.opacity,
    );
    stats
}

/// `scroll` is `Some` while still outside any `ScrollArea` — a `ScrollArea`
/// encountered here is a *top-level* one and gets windowed/paginated
/// (`push_scroll_area_lines`). Once inside one, recursive calls switch it
/// to `None`: a `ScrollArea` nested inside another's window renders fully,
/// transparently, same as a plain `View` — see `push_scroll_area_lines`'s
/// doc for why double-windowing an already-windowed stream is wrong rather
/// than just a rarer case to also paginate.
/// Wrap `line` in [`Line::Dimmed`] when `opacity` is below identity
/// (`1.0`) — the call every *simple* (non-`Selectable`-indexed)
/// content-bearing `Line` push goes through to apply a node's own `#267`
/// opacity: `Text`/`Image`/`CardTop`/`CardBottom`/`Badge`/`ScrollIndicator`.
/// A plain pass-through at `opacity == 1.0` (the default for every node
/// that never calls `AppTree::set_opacity`) keeps every pre-#267 tree
/// producing the exact same `Vec<Line>` it always did — no `Line::Dimmed`
/// ever appears unless a host actually set a non-default opacity.
///
/// Review follow-up: `Button`/`TextField`/`Toggle`/`Slider`/
/// `SegmentedSelect`/`MenuListItem` never go through this — they're
/// `Selectable`-indexed, read back by `render()` through the live cursor
/// rather than re-flattened fresh, so wrapping them here would hide the
/// index `render()` (and `push_scroll_area_lines`'s own remap) needs to
/// find them. Each one's own `ConsoleButton`/etc. struct carries a
/// `dimmed: bool` field instead — see [`ConsoleButton::dimmed`]'s doc.
fn dim_if_transparent(line: Line, opacity: f32) -> Line {
    if opacity < 1.0 {
        Line::Dimmed(Box::new(line))
    } else {
        line
    }
}

/// Review follow-up: `ancestor_opacity` is the product of every ancestor's
/// own `node.transform.opacity` already walked through on the way here
/// (`1.0` at the root, same as an untransformed tree always produced
/// before #267) — console opacity must cascade the same way wgpu/web
/// composite a transformed subtree, so a `View` at opacity `0.5` dims its
/// `Text`/`Image` descendants too, not just a child that happens to carry
/// its own `set_opacity` call. Multiplying (not just comparing) composes
/// correctly across nested transformed ancestors, mirroring
/// `ActiveTransform::compose_local`'s own opacity multiply in `mikui-wgpu`.
#[allow(clippy::too_many_arguments)] // #345 added `area_id`; every argument is load-bearing walk state, same escape hatch as `mikui_wgpu::walker::render_view`/`components::button`.
fn walk_children(
    tree: &AppTree,
    children: &[mikui_runtime::NodeId],
    layout: &mut Vec<Line>,
    selectables: &mut Vec<Selectable>,
    scroll: Option<ScrollWindow>,
    // The top-level `ScrollArea` these children are already inside, if
    // any (#345) — its own `NodeId`, `None` outside every `ScrollArea`.
    // Threaded separately from `scroll` because the two answer different
    // questions once inside one: `scroll` becomes `None` (nothing left
    // to window — see this function's own doc above), but every
    // `Selectable` still pushed in here (by a nested `ScrollArea`
    // rendering transparently, same as a plain `View`) still belongs to
    // the *outer* area for scroll-focus purposes, so `area_id` keeps
    // that outer id rather than also resetting.
    area_id: Option<NodeId>,
    stats: &mut ScrollStats,
    ancestor_opacity: f32,
) {
    for child_id in children {
        let Some(node) = tree.get(*child_id) else {
            continue;
        };
        // #582: a `hidden`-classed node must be as absent here as it is
        // from `mikui-layout`'s flow and `mikui-wgpu`'s own
        // `walk_children` (`walker.rs`'s own `node.resolved.at_viewport(
        // ...).hidden` check) — before this, `set_class(id, "hidden")`
        // (Command's own live-filter mechanism, #582) hid an item on
        // wgpu/web but left it a selectable `Line` here. Plain
        // `node.resolved.hidden`, not `at_viewport`: a terminal has no
        // real "viewport width" to resolve `sm:`/`md:` variants against,
        // so only the unconditional `hidden` utility (no breakpoint
        // prefix) is honored here — a bare `sm:hidden` with no base
        // `hidden` stays visible in this backend, a deliberate, narrower
        // scope than wgpu/web's own responsive behavior.
        if node.resolved.hidden {
            continue;
        }
        let opacity = ancestor_opacity * node.transform.opacity;
        match &node.kind {
            NodeKind::View(_) => {
                walk_children(
                    tree,
                    &node.children,
                    layout,
                    selectables,
                    scroll,
                    area_id,
                    stats,
                    opacity,
                );
            }
            // #337: paginated into fixed-size windows of flattened lines,
            // each followed by a `[page/total_pages]` `Line::ScrollIndicator`
            // — the terminal has no pixel-level viewport to clip against
            // (ADR 0015's "no nested-box model" rule), so this is the
            // console-native affordance in place of a real clipped
            // viewport, same "some backend-native visual cue, not pixel
            // parity" bar `Image`'s `[image WxH]` stub clears. Only while
            // `scroll` is still `Some` (#337 round 2) — see this
            // function's own doc.
            NodeKind::ScrollArea(_) => match scroll {
                Some(window) => {
                    push_scroll_area_lines(
                        tree,
                        &node.children,
                        layout,
                        selectables,
                        window,
                        // This `ScrollArea`'s own identity (#345 review
                        // follow-up) — `*child_id` is exactly this node's
                        // `NodeId` since `node` came from `tree.get(*child_id)`
                        // above.
                        *child_id,
                        stats,
                        opacity,
                    );
                }
                None => {
                    walk_children(
                        tree,
                        &node.children,
                        layout,
                        selectables,
                        None,
                        area_id,
                        stats,
                        opacity,
                    );
                }
            },
            NodeKind::Card(_) => {
                // Review follow-up (#267): the card's own border chrome
                // dims along with everything else under it, not just its
                // children — a faded `Card` used to keep its border at
                // full brightness while every child inside it correctly
                // dimmed.
                layout.push(dim_if_transparent(Line::CardTop, opacity));
                walk_children(
                    tree,
                    &node.children,
                    layout,
                    selectables,
                    scroll,
                    area_id,
                    stats,
                    opacity,
                );
                layout.push(dim_if_transparent(Line::CardBottom, opacity));
            }
            NodeKind::Text(t) => {
                let content = t.content.clone();
                let line = match t.variant {
                    TextVariant::Heading1 | TextVariant::Heading2 | TextVariant::Heading3 => {
                        Line::Heading(content)
                    }
                    TextVariant::Caption | TextVariant::Label => Line::Muted(content),
                    TextVariant::Body | TextVariant::Code => Line::Body(content),
                    _ => Line::Body(content),
                };
                // #267: wrap in `Line::Dimmed` when this node's own opacity,
                // composed with every ancestor's, is below identity — see
                // that variant's doc comment for the console's binary
                // (dim-or-not) opacity cue and why rotation/scale have no
                // equivalent here at all.
                layout.push(dim_if_transparent(line, opacity));
                layout.push(Line::Spacer);
            }
            NodeKind::Button(b) => {
                let index = selectables.len();
                selectables.push(Selectable::Button(ConsoleButton {
                    node: *child_id,
                    label: b.label.clone(),
                    variant: b.variant,
                    on_press: b.on_press,
                    style: node.resolved.clone(),
                    disabled: b.disabled,
                    dimmed: opacity < 1.0,
                    scroll_area: area_id,
                }));
                layout.push(Line::Button(index));
            }
            NodeKind::TextField(f) => {
                let index = selectables.len();
                selectables.push(Selectable::TextField(ConsoleTextField {
                    node: *child_id,
                    value: f.value.clone(),
                    caret: f.caret,
                    placeholder: f.placeholder.clone(),
                    disabled: f.disabled,
                    invalid: f.invalid,
                    dimmed: opacity < 1.0,
                    scroll_area: area_id,
                }));
                layout.push(Line::TextField(index));
            }
            NodeKind::Image(img) => {
                let line = Line::Image {
                    width: img.width,
                    height: img.height,
                };
                layout.push(dim_if_transparent(line, opacity));
                layout.push(Line::Spacer);
            }
            NodeKind::Custom { type_name, props } if type_name == "menu_list" => {
                push_menu_list_lines(props, layout, selectables, opacity, area_id, *child_id);
            }
            NodeKind::Custom { type_name, props } if type_name == "badge" => {
                push_badge_line(props, layout, opacity);
            }
            NodeKind::Custom { type_name, props } if type_name == "toggle" => {
                let index = selectables.len();
                selectables.push(Selectable::Toggle(ConsoleToggle {
                    node: *child_id,
                    label: props
                        .get("label")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    checked: props
                        .get("checked")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                    disabled: props
                        .get("disabled")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                    dimmed: opacity < 1.0,
                    scroll_area: area_id,
                }));
                layout.push(Line::Toggle(index));
            }
            NodeKind::Custom { type_name, props } if type_name == "slider" => {
                let index = selectables.len();
                selectables.push(Selectable::Slider(ConsoleSlider {
                    node: *child_id,
                    min: props.get("min").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                    max: props.get("max").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32,
                    step: props.get("step").and_then(|v| v.as_f64()).unwrap_or(0.1) as f32,
                    value: props.get("value").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                    disabled: props
                        .get("disabled")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                    dimmed: opacity < 1.0,
                    scroll_area: area_id,
                }));
                layout.push(Line::Slider(index));
            }
            NodeKind::Custom { type_name, props } if type_name == "segmented_select" => {
                let index = selectables.len();
                selectables.push(Selectable::SegmentedSelect(ConsoleSegmentedSelect {
                    node: *child_id,
                    options: props
                        .get("options")
                        .and_then(|v| serde_json::from_value(v.clone()).ok())
                        .unwrap_or_default(),
                    selected: props.get("selected").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
                    disabled: props
                        .get("disabled")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                    dimmed: opacity < 1.0,
                    scroll_area: area_id,
                }));
                layout.push(Line::SegmentedSelect(index));
            }
            NodeKind::Custom { type_name, props } if type_name == "input_otp" => {
                let index = selectables.len();
                selectables.push(Selectable::InputOtp(ConsoleInputOtp {
                    node: *child_id,
                    value: props
                        .get("value")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    length: props.get("length").and_then(|v| v.as_u64()).unwrap_or(6) as usize,
                    disabled: props
                        .get("disabled")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                    dimmed: opacity < 1.0,
                    scroll_area: area_id,
                }));
                layout.push(Line::InputOtp(index));
            }
            NodeKind::Custom { type_name, props } if type_name == "command_query" => {
                let index = selectables.len();
                selectables.push(Selectable::CommandQuery(ConsoleCommandQuery {
                    node: *child_id,
                    query: props
                        .get("query")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    placeholder: props
                        .get("placeholder")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    disabled: props
                        .get("disabled")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                    dimmed: opacity < 1.0,
                    scroll_area: area_id,
                }));
                layout.push(Line::CommandQuery(index));
            }
            NodeKind::Custom { type_name, props } if type_name == "context_menu_trigger" => {
                let index = selectables.len();
                selectables.push(Selectable::ContextMenuTrigger(ConsoleContextMenuTrigger {
                    node: *child_id,
                    label: props
                        .get("label")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    open: props.get("open").and_then(|v| v.as_bool()).unwrap_or(false),
                    disabled: props
                        .get("disabled")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                    dimmed: opacity < 1.0,
                    scroll_area: area_id,
                }));
                layout.push(Line::ContextMenuTrigger(index));
            }
            NodeKind::Custom { type_name, props } if type_name == "hover_card_trigger" => {
                let index = selectables.len();
                selectables.push(Selectable::HoverCardTrigger(ConsoleHoverCardTrigger {
                    node: *child_id,
                    label: props
                        .get("label")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    open: props.get("open").and_then(|v| v.as_bool()).unwrap_or(false),
                    disabled: props
                        .get("disabled")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                    dimmed: opacity < 1.0,
                    scroll_area: area_id,
                }));
                layout.push(Line::HoverCardTrigger(index));
            }
            NodeKind::Custom { type_name, props } if type_name == "alert_dialog_trigger" => {
                let index = selectables.len();
                selectables.push(Selectable::AlertDialogTrigger(ConsoleAlertDialogTrigger {
                    node: *child_id,
                    label: props
                        .get("label")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    open: props.get("open").and_then(|v| v.as_bool()).unwrap_or(false),
                    highlighted: props
                        .get("highlighted")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0) as usize,
                    disabled: props
                        .get("disabled")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                    dimmed: opacity < 1.0,
                    scroll_area: area_id,
                }));
                layout.push(Line::AlertDialogTrigger(index));
            }
            NodeKind::Custom { type_name, props } if type_name == "disclosure_trigger" => {
                let index = selectables.len();
                selectables.push(Selectable::DisclosureTrigger(ConsoleDisclosureTrigger {
                    node: *child_id,
                    label: props
                        .get("label")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    open: props.get("open").and_then(|v| v.as_bool()).unwrap_or(false),
                    disabled: props
                        .get("disabled")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                    dimmed: opacity < 1.0,
                    scroll_area: area_id,
                }));
                layout.push(Line::DisclosureTrigger(index));
            }
            NodeKind::Custom { type_name, props } if type_name == "alert" => {
                push_alert_lines(props, layout, opacity);
            }
            NodeKind::Custom { type_name, props } if type_name == "skeleton" => {
                push_skeleton_line(props, layout, opacity);
            }
            NodeKind::Custom { type_name, props } if type_name == "breadcrumb" => {
                push_breadcrumb_line(props, layout, selectables, opacity, area_id, *child_id);
            }
            NodeKind::Root | NodeKind::Custom { .. } => {
                // Root is unreachable here (we started at its children). An
                // unrecognized custom node has no built-in console
                // rendering — Sprint 6+ extension registry will define a
                // general dispatch (`"menu_list"` above is the first
                // special case, added ad hoc rather than waiting on that
                // registry). For now we recurse into any children so a
                // custom container still surfaces its descendents.
                walk_children(
                    tree,
                    &node.children,
                    layout,
                    selectables,
                    scroll,
                    area_id,
                    stats,
                    opacity,
                );
            }
        }
    }
}

/// Flatten a `ScrollArea`'s children (#337), then keep only the lines
/// falling inside `scroll`'s current page, followed by a
/// `Line::ScrollIndicator`.
///
/// Walks the subtree into scratch buffers first — `scoped_selectables`
/// rather than the caller's real `selectables` — so a `Button`/`MenuList`
/// item/`TextField` on a page that *isn't* currently shown never enters the
/// unified cursor space `high_level::Mikui` navigates: a hidden control must
/// not be reachable by Up/Down any more than a hidden `Line` is visible.
/// Only the selectables referenced by the kept window's lines are copied
/// into `selectables` (remapped to their new global index); everything
/// else from this `ScrollArea` is dropped along with its off-window lines.
///
/// The scratch walk passes `None` for its own `scroll` (#337 round 2): a
/// `ScrollArea` nested inside this one must not *also* get windowed. Doing
/// so used to double-paginate — this `ScrollArea`'s own `start..end` slice
/// would re-slice content that was *already* sliced down to one inner
/// page, so a later outer page could land entirely past the inner area's
/// real content (nothing but its lone `ScrollIndicator` line survives, and
/// the rest of the inner area's rows become permanently unreachable). A
/// nested `ScrollArea` instead renders its full flattened content, exactly
/// like a plain `View` — ADR 0015 already frames the console as a flat,
/// no-nested-box-model view, so "doesn't additionally paginate" is a
/// natural reading of that for a `ScrollArea` inside another one's window,
/// not a workaround.
#[allow(clippy::too_many_arguments)] // #345 review follow-up added `area_id`; every argument is load-bearing walk state, same escape hatch as `walk_children`/`mikui_wgpu::walker::render_view`.
fn push_scroll_area_lines(
    tree: &AppTree,
    children: &[mikui_runtime::NodeId],
    layout: &mut Vec<Line>,
    selectables: &mut Vec<Selectable>,
    scroll: ScrollWindow,
    // This `ScrollArea` node's own identity (#345), handed down by the
    // caller (`walk_children`'s own `*child_id`) rather than computed
    // here. Review follow-up: this used to be `stats.scroll_area_count`
    // — this area's ordinal tree-walk position — captured before
    // `record_scroll_area` below increments it, which drifted onto a
    // different area the moment a sibling `ScrollArea` was added or
    // removed. Used both to look up this area's own stored page
    // (`scroll.page_for`) and to tag every `Selectable` its content walk
    // produces as belonging to it.
    area_id: mikui_runtime::NodeId,
    stats: &mut ScrollStats,
    ancestor_opacity: f32,
) {
    let mut content = Vec::new();
    let mut scoped_selectables = Vec::new();
    walk_children(
        tree,
        children,
        &mut content,
        &mut scoped_selectables,
        None,
        Some(area_id),
        stats,
        ancestor_opacity,
    );

    let page_lines = scroll.page_lines.max(1);
    let total_lines = content.len();
    let total_pages = total_lines.div_ceil(page_lines).max(1);
    stats.record_scroll_area(area_id, total_pages, total_lines);

    let page = scroll.page_for(area_id).min(total_pages - 1);
    let start = page * page_lines;
    let end = (start + page_lines).min(total_lines);

    for line in &content[start..end] {
        let remapped = match line {
            Line::Button(i) => remap_selectable(*i, &scoped_selectables, selectables, Line::Button),
            Line::MenuListItem(i) => {
                remap_selectable(*i, &scoped_selectables, selectables, Line::MenuListItem)
            }
            Line::TextField(i) => {
                remap_selectable(*i, &scoped_selectables, selectables, Line::TextField)
            }
            Line::Toggle(i) => remap_selectable(*i, &scoped_selectables, selectables, Line::Toggle),
            Line::Slider(i) => remap_selectable(*i, &scoped_selectables, selectables, Line::Slider),
            Line::SegmentedSelect(i) => {
                remap_selectable(*i, &scoped_selectables, selectables, Line::SegmentedSelect)
            }
            // Review: these five were falling into the `other` catch-all
            // below, unchanged — the local (`scoped_selectables`) index
            // they carried stayed baked into the `Line` even though
            // nothing of theirs was ever copied into the caller's real
            // `selectables`. A control on a page that's actually shown
            // would render with a `Line::*(i)` pointing at whatever
            // unrelated entry happened to sit at index `i` in the real
            // list (or past its end), and the control itself was never
            // reachable by Up/Down at all, same root cause
            // `remap_selectable`'s own doc already fixes for every
            // other interactive row type.
            Line::InputOtp(i) => {
                remap_selectable(*i, &scoped_selectables, selectables, Line::InputOtp)
            }
            Line::CommandQuery(i) => {
                remap_selectable(*i, &scoped_selectables, selectables, Line::CommandQuery)
            }
            Line::ContextMenuTrigger(i) => remap_selectable(
                *i,
                &scoped_selectables,
                selectables,
                Line::ContextMenuTrigger,
            ),
            Line::HoverCardTrigger(i) => {
                remap_selectable(*i, &scoped_selectables, selectables, Line::HoverCardTrigger)
            }
            Line::AlertDialogTrigger(i) => remap_selectable(
                *i,
                &scoped_selectables,
                selectables,
                Line::AlertDialogTrigger,
            ),
            // #582 round 4: same remap every other trigger row above
            // already needs — see this match's own doc for the bug a
            // missing arm here causes.
            Line::DisclosureTrigger(i) => remap_selectable(
                *i,
                &scoped_selectables,
                selectables,
                Line::DisclosureTrigger,
            ),
            other => other.clone(),
        };
        layout.push(remapped);
    }
    layout.push(dim_if_transparent(
        Line::ScrollIndicator {
            page: page + 1,
            total_pages,
            area: area_id,
        },
        ancestor_opacity,
    ));
}

/// Copy `scoped[local_index]` into the caller's real `selectables`,
/// returning a `Line` of the same shape built from `selectables`'s new
/// length — the global index a hidden-until-scrolled-into-view control
/// gets once it actually lands on the visible page.
fn remap_selectable(
    local_index: usize,
    scoped: &[Selectable],
    selectables: &mut Vec<Selectable>,
    make_line: impl Fn(usize) -> Line,
) -> Line {
    let global_index = selectables.len();
    selectables.push(scoped[local_index].clone());
    make_line(global_index)
}

/// Decode a `"menu_list"` [`NodeKind::Custom`] node's `props` (written by
/// `mikui_core::components::MenuList::lower_to_tree`) into one
/// [`ConsoleMenuItem`]/[`Line::MenuListItem`] pair per item.
fn push_menu_list_lines(
    props: &serde_json::Value,
    layout: &mut Vec<Line>,
    selectables: &mut Vec<Selectable>,
    opacity: f32,
    area_id: Option<NodeId>,
    menu_node: NodeId,
) {
    let selected_index = props.get("selected_index").and_then(|v| v.as_u64());
    let items = props
        .get("items")
        .and_then(|v| v.as_array())
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let item_actions = props
        .get("item_actions")
        .and_then(|v| v.as_array())
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    for (local_index, item) in items.iter().enumerate() {
        let label = item.as_str().unwrap_or_default().to_string();
        let on_select = item_actions
            .get(local_index)
            .and_then(|v| serde_json::from_value::<ActionId>(v.clone()).ok());
        let initial = selected_index == Some(local_index as u64);

        let global_index = selectables.len();
        selectables.push(Selectable::MenuItem(ConsoleMenuItem {
            menu_node,
            item_index: local_index,
            label,
            on_select,
            initial,
            dimmed: opacity < 1.0,
            scroll_area: area_id,
        }));
        layout.push(Line::MenuListItem(global_index));
    }
    layout.push(Line::Spacer);
}

/// Push one [`Line::Badge`] row for a `"badge"` `NodeKind::Custom` node
/// (#580). Non-interactive — unlike [`push_menu_list_lines`], this never
/// touches `selectables`.
fn push_badge_line(props: &serde_json::Value, layout: &mut Vec<Line>, opacity: f32) {
    let label = props
        .get("label")
        .and_then(|v| v.as_str())
        .unwrap_or("badge")
        .to_string();
    let variant = console_badge_variant(props.get("variant").and_then(|v| v.as_str()));
    layout.push(dim_if_transparent(Line::Badge { label, variant }, opacity));
}

/// Push lines for an `"alert"` `NodeKind::Custom` node (#582). Terminal has
/// no bordered-box chrome, so this reuses `Line::Heading`/`Line::Muted` —
/// a title line followed by an optional description line, non-interactive.
fn push_alert_lines(props: &serde_json::Value, layout: &mut Vec<Line>, opacity: f32) {
    let title = props
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let variant = props
        .get("variant")
        .and_then(|v| v.as_str())
        .unwrap_or("default");
    let prefix = if variant == "destructive" {
        "[!] "
    } else {
        "[i] "
    };
    layout.push(dim_if_transparent(
        Line::Heading(format!("{prefix}{title}")),
        opacity,
    ));
    if let Some(description) = props
        .get("description")
        .and_then(|v| v.as_str())
        .filter(|d| !d.is_empty())
    {
        layout.push(dim_if_transparent(
            Line::Muted(description.to_string()),
            opacity,
        ));
    }
    layout.push(Line::Spacer);
}

/// Push a line for a `"skeleton"` `NodeKind::Custom` node (#582). The
/// terminal's own "muted placeholder" cue: a `Line::Muted` row of shade
/// blocks, non-interactive (same as `Line::Image`).
fn push_skeleton_line(_props: &serde_json::Value, layout: &mut Vec<Line>, opacity: f32) {
    layout.push(dim_if_transparent(
        Line::Muted("░░░░░░░░░░░░".to_string()),
        opacity,
    ));
}

/// Push a line for a `"breadcrumb"` `NodeKind::Custom` node (#582): a
/// single flattened `Line::Body` row, items joined by `" / "` — the
/// terminal's flat, no-nested-box-model rendering (ADR 0015), same spirit
/// as `Line::ScrollIndicator`'s own flattening. Non-interactive: a real
/// `on_select` navigation needs a pointer/focus model this backend's
/// breadcrumb row doesn't have yet.
/// Push breadcrumb rows for a `"breadcrumb"` `NodeKind::Custom` node
/// (#582). Unlike [`push_badge_line`]/[`push_alert_lines`]/
/// [`push_skeleton_line`], `Breadcrumb::on_select` carries real
/// `item_actions` (same shape [`push_menu_list_lines`]'s own
/// `item_actions` reads), so each non-current item becomes a real
/// [`Selectable::MenuItem`] rather than being flattened into one inert
/// `Line::Body` — a terminal has no mouse to click an `<a>` with, so the
/// keyboard-driven `MenuItem` path `push_menu_list_lines` already
/// established is how a non-current breadcrumb item's action can ever
/// fire here. The current page renders as a plain, non-selectable
/// `Line::Muted` row, same as `push_menu_list_lines` never selects
/// the item it's already on.
fn push_breadcrumb_line(
    props: &serde_json::Value,
    layout: &mut Vec<Line>,
    selectables: &mut Vec<Selectable>,
    opacity: f32,
    area_id: Option<NodeId>,
    breadcrumb_node: NodeId,
) {
    let items: Vec<String> = props
        .get("items")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let current_index = props
        .get("current_index")
        .and_then(|v| v.as_u64())
        .map(|v| v as usize)
        .unwrap_or_else(|| items.len().saturating_sub(1));
    let item_actions = props
        .get("item_actions")
        .and_then(|v| v.as_array())
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    for (index, label) in items.iter().enumerate() {
        if index == current_index {
            layout.push(dim_if_transparent(Line::Muted(label.clone()), opacity));
            continue;
        }
        let on_select = item_actions
            .get(index)
            .and_then(|v| serde_json::from_value::<ActionId>(v.clone()).ok());
        let global_index = selectables.len();
        selectables.push(Selectable::MenuItem(ConsoleMenuItem {
            menu_node: breadcrumb_node,
            item_index: index,
            label: label.clone(),
            on_select,
            initial: false,
            dimmed: opacity < 1.0,
            scroll_area: area_id,
        }));
        layout.push(Line::MenuListItem(global_index));
    }
    layout.push(Line::Spacer);
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::{
        Badge, BadgeVariant, Button, InputOtp, MenuList, Mikui, Text, TextField, View,
    };
    use mikui_core::headless::TextVariant;
    use std::cell::Cell;
    use std::rc::Rc;

    #[test]
    fn walk_tree_preserves_on_press_action() {
        let pressed = Rc::new(Cell::new(0u32));
        let pressed_in = Rc::clone(&pressed);

        let app = Mikui::new().child(Button::new("ok").on_press(move || {
            pressed_in.set(pressed_in.get() + 1);
        }));

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        assert_eq!(selectables.len(), 1);
        let action = selectables[0]
            .on_activate()
            .expect("on_press must be registered");
        app.tree().actions().fire(action);
        app.tree().actions().fire(action);
        assert_eq!(pressed.get(), 2);
    }

    #[test]
    fn walk_tree_recurses_into_nested_views() {
        let pressed = Rc::new(Cell::new(false));
        let pressed_in = Rc::clone(&pressed);

        let app = Mikui::new().child(View::new().child(View::new().child(
            Button::new("deep").on_press(move || {
                pressed_in.set(true);
            }),
        )));

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        assert_eq!(selectables.len(), 1);
        let action = selectables[0].on_activate().expect("on_press");
        app.tree().actions().fire(action);
        assert!(pressed.get());
    }

    #[test]
    fn walk_tree_does_not_dim_a_default_opacity_text_node() {
        // #267: a node that never had its opacity set must produce the
        // exact same plain `Line` as before this feature existed — no
        // `Line::Dimmed` wrapper unless a host actually set one.
        let mut app = Mikui::new().child(Text::new("hp: 100"));
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );
        assert_eq!(layout, vec![Line::Body("hp: 100".into()), Line::Spacer]);

        // Setting it right back to identity makes no difference either —
        // `set_opacity` itself is a no-op there, and `walk_tree` never
        // wraps at `opacity == 1.0` regardless.
        let text_id = app.tree().get(app.tree().root()).unwrap().children[0];
        app.tree_mut().set_opacity(text_id, 1.0);
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );
        assert_eq!(layout, vec![Line::Body("hp: 100".into()), Line::Spacer]);
    }

    #[test]
    fn walk_tree_dims_a_text_node_with_opacity_below_identity() {
        let mut app = Mikui::new().child(Text::new("hp: 10"));
        let text_id = app.tree().get(app.tree().root()).unwrap().children[0];
        app.tree_mut().set_opacity(text_id, 0.4);

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );
        assert_eq!(
            layout,
            vec![
                Line::Dimmed(Box::new(Line::Body("hp: 10".into()))),
                Line::Spacer,
            ]
        );
    }

    #[test]
    fn walk_tree_dims_every_line_when_the_root_itself_has_opacity_below_identity() {
        // #267 review follow-up: `set_opacity` on `tree.root()` is the
        // literal repro the review named ("accepting the call while
        // silently ignoring it is the bug") — before this fix, `walk_tree`
        // always seeded its cascade at `1.0` regardless of what the root
        // itself carried, so this produced the exact same plain `Line`s as
        // `walk_tree_does_not_dim_a_default_opacity_text_node` above, even
        // though wgpu/web both dim a root-opacity scene. The root's own
        // opacity must now cascade exactly like any other ancestor's.
        let mut app = Mikui::new().child(Text::new("hp: 100"));
        let root_id = app.tree().root();
        assert!(app.tree_mut().set_opacity(root_id, 0.0));

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );
        assert_eq!(
            layout,
            vec![
                Line::Dimmed(Box::new(Line::Body("hp: 100".into()))),
                Line::Spacer,
            ]
        );
    }

    #[test]
    fn walk_tree_dims_every_supported_node_kind_under_a_faded_root() {
        // #267 review follow-up: the test above this one only ever
        // exercised a `Text` child, so its name claimed more than it
        // actually checked — `Button`/`TextField`/`Toggle`/`Slider`/
        // `SegmentedSelect`/`Badge`/a `Card`'s own border chrome/`MenuList`
        // items all stayed fully bright under a faded root until this fix,
        // even though a faded `Text`/`Image` already dimmed correctly. One
        // of every affected kind, nested inside a `Card` inside the faded
        // root, proves `walk_tree` now wraps/flags every affected kind —
        // but wrapping alone isn't enough to prove `render()` actually
        // renders a faded one correctly: `Line::Badge` wrapped in
        // `Line::Dimmed` here still made a faded badge vanish outright,
        // since `render()`'s `Line::Dimmed` arm had no styled content to
        // hand back for it (see `simple_line_styled_content` in
        // `high_level.rs`, and its own
        // `a_badge_under_a_faded_ancestor_renders_dimmed_instead_of_vanishing`
        // test for the actual render-level proof).
        use mikui_core::components::{Card, MenuList, SegmentedSelect, Slider, Toggle};

        let mut app = Mikui::new().child(
            Card::new()
                .child(Text::new("hp: 100"))
                .child(Button::new("ok"))
                .child(TextField::new("hi"))
                .child(Toggle::new().label("flag"))
                .child(Slider::new().min(0.0).max(1.0).value(0.5))
                .child(SegmentedSelect::new().option("A").option("B"))
                .child(Badge::new("v1.0"))
                .child(MenuList::new().item("one")),
        );
        let root_id = app.tree().root();
        assert!(app.tree_mut().set_opacity(root_id, 0.25));

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        let mut saw = std::collections::HashSet::new();
        for line in &layout {
            match line {
                Line::Spacer => {}
                Line::Dimmed(inner) => {
                    let key = match inner.as_ref() {
                        Line::CardTop => "card_top",
                        Line::CardBottom => "card_bottom",
                        Line::Badge { .. } => "badge",
                        Line::Body(_) | Line::Heading(_) | Line::Muted(_) => "text",
                        other => panic!("unexpected simple line wrapped in Dimmed: {other:?}"),
                    };
                    saw.insert(key);
                }
                Line::Button(i) => {
                    assert!(matches!(&selectables[*i], Selectable::Button(b) if b.dimmed));
                    saw.insert("button");
                }
                Line::TextField(i) => {
                    assert!(matches!(&selectables[*i], Selectable::TextField(f) if f.dimmed));
                    saw.insert("text_field");
                }
                Line::Toggle(i) => {
                    assert!(matches!(&selectables[*i], Selectable::Toggle(t) if t.dimmed));
                    saw.insert("toggle");
                }
                Line::Slider(i) => {
                    assert!(matches!(&selectables[*i], Selectable::Slider(s) if s.dimmed));
                    saw.insert("slider");
                }
                Line::SegmentedSelect(i) => {
                    assert!(matches!(&selectables[*i], Selectable::SegmentedSelect(s) if s.dimmed));
                    saw.insert("segmented_select");
                }
                Line::MenuListItem(i) => {
                    assert!(matches!(&selectables[*i], Selectable::MenuItem(m) if m.dimmed));
                    saw.insert("menu_item");
                }
                other => panic!(
                    "expected every content-bearing line to be dimmed or Selectable-indexed, got {other:?}"
                ),
            }
        }
        for expected in [
            "card_top",
            "card_bottom",
            "badge",
            "text",
            "button",
            "text_field",
            "toggle",
            "slider",
            "segmented_select",
            "menu_item",
        ] {
            assert!(
                saw.contains(expected),
                "expected to see a dimmed {expected} line in the flattened layout"
            );
        }
    }

    #[test]
    fn walk_tree_cascades_a_views_opacity_to_its_text_and_image_descendants() {
        // Review follow-up: opacity set on an ancestor `View` must dim its
        // descendant `Text`/`Image` rows too, not just a node that calls
        // `set_opacity` on itself directly — matching the way `mikui-wgpu`/
        // `mikui-web` composite a transformed subtree's opacity across its
        // whole descendant chain, not just the node that set it.
        let mut app = Mikui::new().child(View::new().child(Text::new("hp: 10")).child(
            mikui_core::components::Image::from_texture(mikui_runtime::TextureHandle(1), 16, 16),
        ));
        let view_id = app.tree().get(app.tree().root()).unwrap().children[0];
        app.tree_mut().set_opacity(view_id, 0.5);

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );
        assert_eq!(
            layout,
            vec![
                Line::Dimmed(Box::new(Line::Body("hp: 10".into()))),
                Line::Spacer,
                Line::Dimmed(Box::new(Line::Image {
                    width: 16,
                    height: 16
                })),
                Line::Spacer,
            ]
        );
    }

    #[test]
    fn walk_tree_composes_opacity_across_two_nested_transformed_ancestors() {
        // A child under two transformed ancestors sees the *product* of
        // both opacities, not just the nearer one — proves the cascade
        // multiplies rather than overwrites at each level.
        let mut app = Mikui::new().child(View::new().child(View::new().child(Text::new("x"))));
        let outer_id = app.tree().get(app.tree().root()).unwrap().children[0];
        let outer = app.tree().get(outer_id).unwrap();
        let inner_id = outer.children[0];
        app.tree_mut().set_opacity(outer_id, 0.5);
        app.tree_mut().set_opacity(inner_id, 0.5);

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );
        // 0.5 * 0.5 = 0.25, still below identity, so the leaf is dimmed —
        // the binary cue can't distinguish 0.25 from 0.5, but it must not
        // skip dimming just because each individual ancestor's own factor
        // alone wouldn't necessarily have triggered it.
        assert_eq!(
            layout,
            vec![Line::Dimmed(Box::new(Line::Body("x".into()))), Line::Spacer]
        );
    }

    #[test]
    fn walk_tree_dims_an_image_node_with_opacity_below_identity() {
        let mut app = Mikui::new().child(mikui_core::components::Image::from_texture(
            mikui_runtime::TextureHandle(1),
            16,
            16,
        ));
        let image_id = app.tree().get(app.tree().root()).unwrap().children[0];
        app.tree_mut().set_opacity(image_id, 0.0);

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );
        assert_eq!(
            layout,
            vec![
                Line::Dimmed(Box::new(Line::Image {
                    width: 16,
                    height: 16
                })),
                Line::Spacer,
            ]
        );
    }

    #[test]
    fn walk_tree_produces_a_text_field_selectable_carrying_its_node_id() {
        // #312: unlike `Button`, a `TextField` carries its live `NodeId`
        // (so the console's edit loop can write back to it) and never has
        // an action to fire.
        let app = Mikui::new().child(TextField::new("hi").placeholder("Email").invalid(true));

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        assert_eq!(selectables.len(), 1);
        assert!(matches!(layout.as_slice(), [Line::TextField(0)]));
        let Selectable::TextField(field) = &selectables[0] else {
            panic!("expected a TextField selectable")
        };
        assert_eq!(field.value, "hi");
        assert_eq!(
            field.caret,
            "hi".len(),
            "caret defaults to the end, same as TextEditState::new"
        );
        assert_eq!(field.placeholder, "Email");
        assert!(field.invalid);
        assert!(!field.disabled);
        assert_eq!(selectables[0].label(), "hi");
        assert_eq!(
            selectables[0].on_activate(),
            None,
            "a TextField never has an action to fire"
        );

        let node = app.tree().get(field.node);
        assert!(
            node.is_some(),
            "the carried NodeId must resolve in the tree"
        );
    }

    #[test]
    fn walk_tree_produces_an_input_otp_selectable_carrying_its_node_id() {
        // #582: same shape as the TextField test above — a live `NodeId`
        // for the console's own `apply_key` write-back, never a
        // precomputed action.
        let app = Mikui::new().child(InputOtp::new(4).value("12"));

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        assert_eq!(selectables.len(), 1);
        assert!(matches!(layout.as_slice(), [Line::InputOtp(0)]));
        let Selectable::InputOtp(otp) = &selectables[0] else {
            panic!("expected an InputOtp selectable")
        };
        assert_eq!(otp.value, "12");
        assert_eq!(otp.length, 4);
        assert!(!otp.disabled);
        assert_eq!(selectables[0].label(), "12");
        assert_eq!(
            selectables[0].on_activate(),
            None,
            "an InputOtp never has a precomputed action to fire"
        );

        let node = app.tree().get(otp.node);
        assert!(
            node.is_some(),
            "the carried NodeId must resolve in the tree"
        );
    }

    #[test]
    fn walk_tree_produces_a_command_query_selectable_plus_a_button_per_item() {
        use mikui_core::components::Command;

        let app = Mikui::new().child(Command::new().item("Apple").item("Banana"));

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        // query row + 2 item buttons (the empty-state `Text` stays
        // `hidden` since both items match the empty query, so it never
        // produces a `Selectable` or a `Line` at all).
        assert_eq!(selectables.len(), 3);
        assert!(matches!(
            layout.as_slice(),
            [Line::CommandQuery(0), Line::Button(1), Line::Button(2)]
        ));
        let Selectable::CommandQuery(query) = &selectables[0] else {
            panic!("expected a CommandQuery selectable")
        };
        assert_eq!(query.query, "");
        assert!(!query.disabled);
        assert_eq!(
            selectables[0].on_activate(),
            None,
            "a CommandQuery never has a precomputed action to fire"
        );
    }

    #[test]
    fn walk_tree_skips_a_commands_filtered_out_item_button() {
        // #582: `mikui_core::components::command::set_query`'s own
        // `AppTree::set_class` writes must actually make a filtered-out
        // item disappear from this backend's selectable list too, not
        // just `mikui-wgpu`'s/`mikui-layout`'s — this is the regression
        // `walk_tree_skips_a_node_classed_hidden` above exists for,
        // exercised through `Command`'s own real filter path instead of
        // a bare `set_class` call.
        use mikui_core::components::Command;

        let mut app = Mikui::new().child(Command::new().item("Apple").item("Banana"));
        let query_id = {
            let wrapper = app.tree().get(app.tree().root()).unwrap().children[0];
            app.tree().get(wrapper).unwrap().children[0]
        };
        mikui_core::components::command::set_query(app.tree_mut(), query_id, "an");

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        let labels: Vec<&str> = selectables
            .iter()
            .filter_map(|s| match s {
                Selectable::Button(b) => Some(b.label.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(labels, vec!["Banana"]);
    }

    #[test]
    fn walk_tree_skips_a_node_classed_hidden() {
        // #582: `Command`'s own live-filter mechanism (and any future
        // show/hide-in-place component) works by calling `AppTree::
        // set_class(id, "hidden")` on a built-in node after construction
        // — `mikui-layout`/`mikui-wgpu` already drop such a node from
        // flow/paint/hit-testing (`walker.rs`'s own `node.resolved.
        // at_viewport(...).hidden` check); this is the console-side half
        // of that same contract.
        let mut app = Mikui::new()
            .child(Text::new("visible"))
            .child(Text::new("hidden me"));
        let hidden_id = app.tree().get(app.tree().root()).unwrap().children[1];
        app.tree_mut().set_class(hidden_id, "hidden").unwrap();

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        assert!(selectables.is_empty());
        assert_eq!(
            layout,
            vec![Line::Body("visible".to_string()), Line::Spacer]
        );
    }

    #[test]
    fn walk_tree_produces_a_badge_line_with_no_selectable() {
        // #580: a badge is non-interactive — it must never add a
        // `Selectable`, same as `Line::Image`'s own stub.
        let app = Mikui::new().child(Badge::new("v1.0").variant(BadgeVariant::Destructive));

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        assert!(selectables.is_empty());
        assert_eq!(
            layout,
            vec![Line::Badge {
                label: "v1.0".to_string(),
                variant: ConsoleBadgeVariant::Destructive,
            }]
        );
    }

    #[test]
    fn walk_tree_produces_an_alert_as_heading_plus_muted_description() {
        use mikui_core::components::{Alert, AlertVariant};

        let app = Mikui::new().child(
            Alert::new("Heads up!")
                .description("Something needs attention.")
                .variant(AlertVariant::Destructive),
        );

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        assert!(selectables.is_empty(), "an alert is non-interactive");
        assert_eq!(
            layout,
            vec![
                Line::Heading("[!] Heads up!".to_string()),
                Line::Muted("Something needs attention.".to_string()),
                Line::Spacer,
            ]
        );
    }

    #[test]
    fn walk_tree_produces_a_skeleton_as_a_muted_placeholder_line() {
        use mikui_core::components::Skeleton;

        let app = Mikui::new().child(Skeleton::new());

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        assert!(selectables.is_empty());
        assert!(matches!(layout.as_slice(), [Line::Muted(_)]));
    }

    #[test]
    fn walk_tree_renders_non_current_breadcrumb_items_as_selectable_menu_items() {
        use mikui_core::components::Breadcrumb;

        let app = Mikui::new().child(
            Breadcrumb::new()
                .item("Home")
                .item("Products")
                .item("Widget"),
        );

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        // Home + Products as selectable menu items, Widget (current page)
        // as a plain muted row, then the trailing spacer.
        assert_eq!(
            layout,
            vec![
                Line::MenuListItem(0),
                Line::MenuListItem(1),
                Line::Muted("Widget".to_string()),
                Line::Spacer,
            ]
        );
        assert_eq!(selectables.len(), 2);
        let Selectable::MenuItem(home) = &selectables[0] else {
            panic!("expected a MenuItem")
        };
        assert_eq!(home.label, "Home");
        let Selectable::MenuItem(products) = &selectables[1] else {
            panic!("expected a MenuItem")
        };
        assert_eq!(products.label, "Products");
    }

    #[test]
    fn walk_tree_fires_a_breadcrumb_items_on_select_action() {
        use mikui_core::components::Breadcrumb;
        use std::cell::RefCell;

        let selected = Rc::new(RefCell::new(Vec::new()));
        let selected_in = Rc::clone(&selected);
        let app = Mikui::new().child(
            Breadcrumb::new()
                .item("Home")
                .item("Widget")
                .on_select(move |index| selected_in.borrow_mut().push(index)),
        );

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        let Selectable::MenuItem(home) = &selectables[0] else {
            panic!("expected a MenuItem")
        };
        app.tree().actions().fire(home.on_select.unwrap());
        assert_eq!(*selected.borrow(), vec![0]);
    }

    #[test]
    fn badge_with_an_unrecognized_variant_falls_back_to_default() {
        // Mirrors `mikui_wgpu::bridge::builtins::badge_variant`'s own
        // fallback for a malformed/legacy prop value.
        let mut layout = Vec::new();
        push_badge_line(
            &serde_json::json!({"label": "x", "variant": "nonsense"}),
            &mut layout,
            1.0,
        );
        assert_eq!(
            layout,
            vec![Line::Badge {
                label: "x".to_string(),
                variant: ConsoleBadgeVariant::Default,
            }]
        );
    }

    #[test]
    fn walk_tree_produces_a_toggle_selectable_carrying_its_node_id() {
        // #580: like `TextField`, a `Toggle` carries its live `NodeId` (so
        // `activate_selected`'s special case can write back to it) and
        // never has a precomputed action to fire.
        use mikui_core::components::Toggle;

        let app = Mikui::new().child(Toggle::new().label("Airplane mode").checked(true));

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        assert_eq!(selectables.len(), 1);
        assert!(matches!(layout.as_slice(), [Line::Toggle(0)]));
        let Selectable::Toggle(toggle) = &selectables[0] else {
            panic!("expected a Toggle selectable")
        };
        assert_eq!(toggle.label, "Airplane mode");
        assert!(toggle.checked);
        assert!(!toggle.disabled);
        assert_eq!(selectables[0].label(), "Airplane mode");
        assert_eq!(
            selectables[0].on_activate(),
            None,
            "a Toggle never has a precomputed action to fire"
        );

        let node = app.tree().get(toggle.node);
        assert!(
            node.is_some(),
            "the carried NodeId must resolve in the tree"
        );
    }

    #[test]
    fn walk_tree_produces_a_slider_selectable_carrying_its_node_id() {
        // #580/#598: like `Toggle`, a `Slider` carries its live `NodeId`
        // (so `Mikui::adjust_selected` can write back to it) and never
        // has a precomputed action to fire — a `Slider` has no
        // `on_change` at all (see `mikui_core::components::Slider`'s
        // own doc).
        use mikui_core::components::Slider;

        let app = Mikui::new().child(Slider::new().min(0.0).max(10.0).step(1.0).value(4.0));

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        assert_eq!(selectables.len(), 1);
        assert!(matches!(layout.as_slice(), [Line::Slider(0)]));
        let Selectable::Slider(slider) = &selectables[0] else {
            panic!("expected a Slider selectable")
        };
        assert_eq!(slider.min, 0.0);
        assert_eq!(slider.max, 10.0);
        assert_eq!(slider.step, 1.0);
        assert_eq!(slider.value, 4.0);
        assert!(!slider.disabled);
        assert_eq!(
            selectables[0].on_activate(),
            None,
            "a Slider never has an action to fire"
        );
        assert!(app.tree().get(slider.node).is_some());
    }

    #[test]
    fn walk_tree_produces_a_segmented_select_selectable_carrying_its_node_id() {
        use mikui_core::components::SegmentedSelect;

        let app = Mikui::new().child(
            SegmentedSelect::new()
                .option("EN")
                .option("FR")
                .option("DE")
                .selected(1),
        );

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        assert_eq!(selectables.len(), 1);
        assert!(matches!(layout.as_slice(), [Line::SegmentedSelect(0)]));
        let Selectable::SegmentedSelect(select) = &selectables[0] else {
            panic!("expected a SegmentedSelect selectable")
        };
        assert_eq!(select.options, vec!["EN", "FR", "DE"]);
        assert_eq!(select.selected, 1);
        assert!(!select.disabled);
        assert_eq!(
            selectables[0].label(),
            "FR",
            "label() reports the selected option"
        );
        assert_eq!(
            selectables[0].on_activate(),
            None,
            "a SegmentedSelect never has a precomputed action to fire"
        );
        assert!(app.tree().get(select.node).is_some());
    }

    #[test]
    fn text_variant_drives_line_style() {
        let app = Mikui::new().child(
            View::new()
                .child(
                    Text::new("title")
                        .variant(TextVariant::Heading1)
                        .class("text-4xl"),
                )
                .child(
                    Text::new("note")
                        .variant(TextVariant::Caption)
                        .class("text-sm"),
                )
                .child(Text::new("body")),
        );

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        let lines: Vec<&Line> = layout
            .iter()
            .filter(|l| !matches!(l, Line::Spacer))
            .collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(*lines[0], Line::Heading("title".into()));
        assert_eq!(*lines[1], Line::Muted("note".into()));
        assert_eq!(*lines[2], Line::Body("body".into()));
    }

    /// Structural half of issue #189 acceptance criterion #2: every
    /// `MenuList` item must produce a `Line::MenuListItem` referencing a
    /// `Selectable::MenuItem` with the right label, and exactly the item
    /// matching the `MenuList`'s construction-time `selected_index` must
    /// come back with `initial: true` — that's the only thing `walk_tree`
    /// itself decides. Whether a row renders as *currently* selected is a
    /// render-time comparison against the live cursor
    /// (`high_level::Mikui`'s own test, `menu_list_input_moves_the_rendered_
    /// highlight_and_confirms`, covers that end to end).
    #[test]
    fn menu_list_walk_produces_one_selectable_per_item_with_the_right_initial_flag() {
        let app = Mikui::new().child(
            MenuList::new()
                .item("New Game")
                .item("Continue")
                .item("Quit")
                .selected_index(1),
        );

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        let item_lines: Vec<usize> = layout
            .iter()
            .filter_map(|l| match l {
                Line::MenuListItem(index) => Some(*index),
                _ => None,
            })
            .collect();
        assert_eq!(item_lines, vec![0, 1, 2], "one Line per item, in order");

        let menu_items: Vec<&ConsoleMenuItem> = selectables
            .iter()
            .map(|s| match s {
                Selectable::MenuItem(item) => item,
                Selectable::Button(_) => panic!("expected only menu items"),
                Selectable::TextField(_) => panic!("expected only menu items"),
                Selectable::Toggle(_) => panic!("expected only menu items"),
                Selectable::Slider(_) => panic!("expected only menu items"),
                Selectable::SegmentedSelect(_) => panic!("expected only menu items"),
                Selectable::InputOtp(_) => panic!("expected only menu items"),
                Selectable::CommandQuery(_) => panic!("expected only menu items"),
                Selectable::ContextMenuTrigger(_) => panic!("expected only menu items"),
                Selectable::HoverCardTrigger(_) => panic!("expected only menu items"),
                Selectable::AlertDialogTrigger(_) => panic!("expected only menu items"),
                Selectable::DisclosureTrigger(_) => panic!("expected only menu items"),
            })
            .collect();
        assert_eq!(menu_items[0].label, "New Game");
        assert_eq!(menu_items[1].label, "Continue");
        assert_eq!(menu_items[2].label, "Quit");

        assert!(!menu_items[0].initial);
        assert!(
            menu_items[1].initial,
            "selected_index(1) must mark exactly item 1 as the initial selection"
        );
        assert!(!menu_items[2].initial);
    }

    #[test]
    fn menu_list_defaults_initial_to_item_zero() {
        let app = Mikui::new().child(MenuList::new().item("A").item("B").item("C"));

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        let initial_flags: Vec<bool> = selectables
            .iter()
            .map(|s| match s {
                Selectable::MenuItem(item) => item.initial,
                Selectable::Button(_) => panic!("expected only menu items"),
                Selectable::TextField(_) => panic!("expected only menu items"),
                Selectable::Toggle(_) => panic!("expected only menu items"),
                Selectable::Slider(_) => panic!("expected only menu items"),
                Selectable::SegmentedSelect(_) => panic!("expected only menu items"),
                Selectable::InputOtp(_) => panic!("expected only menu items"),
                Selectable::CommandQuery(_) => panic!("expected only menu items"),
                Selectable::ContextMenuTrigger(_) => panic!("expected only menu items"),
                Selectable::HoverCardTrigger(_) => panic!("expected only menu items"),
                Selectable::AlertDialogTrigger(_) => panic!("expected only menu items"),
                Selectable::DisclosureTrigger(_) => panic!("expected only menu items"),
            })
            .collect();
        assert_eq!(initial_flags, vec![true, false, false]);
    }

    #[test]
    fn card_node_wraps_its_children_in_card_top_and_bottom_lines() {
        let app = Mikui::new().child(
            View::new().child(
                mikui_core::components::Card::new()
                    .child(Text::new("inside").variant(TextVariant::Body)),
            ),
        );

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        let top = layout.iter().position(|l| *l == Line::CardTop);
        let bottom = layout.iter().position(|l| *l == Line::CardBottom);
        let body = layout
            .iter()
            .position(|l| matches!(l, Line::Body(t) if t == "inside"));
        assert!(
            matches!((top, body, bottom), (Some(t), Some(b), Some(bot)) if t < b && b < bot),
            "expected CardTop, then the body line, then CardBottom, got {layout:?}"
        );
    }

    #[test]
    fn image_node_renders_as_a_documented_dimension_stub() {
        // #196: the terminal backend has no pixel/texture primitive, so an
        // `Image` node's "render" is a documented `Line::Image` stub
        // carrying its dimensions — see ADR 0015's "some backend-native
        // visual cue, not pixel parity" bar for what counts as rendering.
        let app = Mikui::new().child(mikui_core::components::Image::from_texture(
            mikui_runtime::TextureHandle(7),
            200,
            100,
        ));

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        assert!(layout.contains(&Line::Image {
            width: 200,
            height: 100
        }));
    }

    #[test]
    fn disabled_button_has_no_activatable_action() {
        use std::cell::Cell;
        let pressed = Rc::new(Cell::new(false));
        let pressed_in = Rc::clone(&pressed);

        let app = Mikui::new().child(
            Button::new("Save")
                .disabled(true)
                .on_press(move || pressed_in.set(true)),
        );

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        let Selectable::Button(button) = &selectables[0] else {
            panic!("expected a Button selectable")
        };
        assert!(button.disabled);
        assert!(
            selectables[0].on_activate().is_none(),
            "a disabled button must refuse to hand back its action, even though \
             on_press was set"
        );
    }

    #[test]
    fn menu_list_item_actions_round_trip_through_walk_tree() {
        let fired = Rc::new(Cell::new(None));
        let fired_in = Rc::clone(&fired);

        let app = Mikui::new().child(
            MenuList::new()
                .item("New Game")
                .item("Quit")
                .on_select(move |index| fired_in.set(Some(index))),
        );

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        let quit_action = selectables[1]
            .on_activate()
            .expect("on_select must produce an action for every item");
        app.tree().actions().fire(quit_action);
        assert_eq!(fired.get(), Some(1));
    }

    // ---- #337: ScrollArea pagination ----

    #[test]
    fn scroll_area_content_that_fits_one_page_reports_a_single_page() {
        let app = Mikui::new().child(
            View::new().child(
                mikui_core::components::ScrollArea::new()
                    .child(Button::new("A"))
                    .child(Button::new("B")),
            ),
        );

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        let scroll = ScrollWindow {
            page: 0,
            page_lines: 10,
            ..ScrollWindow::default()
        };
        let stats = walk_tree(app.tree(), &mut layout, &mut selectables, scroll);

        assert_eq!(stats.max_total_pages, 1);
        assert_eq!(selectables.len(), 2, "both buttons fit on the one page");
        assert!(layout.iter().any(|l| matches!(
            l,
            Line::ScrollIndicator {
                page: 1,
                total_pages: 1,
                ..
            }
        )));
    }

    #[test]
    fn scroll_area_pagination_windows_lines_and_reports_the_right_totals() {
        // Four one-line-each Button rows, two per page: page 1 of 2 must
        // show exactly "A"/"B", page 2 of 2 exactly "C"/"D".
        let build = || {
            Mikui::new().child(
                mikui_core::components::ScrollArea::new()
                    .child(Button::new("A"))
                    .child(Button::new("B"))
                    .child(Button::new("C"))
                    .child(Button::new("D")),
            )
        };

        let app = build();
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        let stats = walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow {
                page: 0,
                page_lines: 2,
                ..ScrollWindow::default()
            },
        );
        assert_eq!(stats.max_total_pages, 2);
        let labels: Vec<&str> = selectables.iter().map(|s| s.label()).collect();
        assert_eq!(
            labels,
            vec!["A", "B"],
            "page 1 must show only the first two rows"
        );
        assert!(layout.iter().any(|l| matches!(
            l,
            Line::ScrollIndicator {
                page: 1,
                total_pages: 2,
                ..
            }
        )));

        let app = build();
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow {
                page: 1,
                page_lines: 2,
                ..ScrollWindow::default()
            },
        );
        let labels: Vec<&str> = selectables.iter().map(|s| s.label()).collect();
        assert_eq!(
            labels,
            vec!["C", "D"],
            "page 2 must show only the last two rows"
        );
        assert!(layout.iter().any(|l| matches!(
            l,
            Line::ScrollIndicator {
                page: 2,
                total_pages: 2,
                ..
            }
        )));
    }

    #[test]
    fn scroll_area_page_past_the_end_clamps_to_the_last_page_instead_of_panicking() {
        let app = Mikui::new().child(
            mikui_core::components::ScrollArea::new()
                .child(Button::new("A"))
                .child(Button::new("B")),
        );

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        let stats = walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow {
                page: 99,
                page_lines: 1,
                ..ScrollWindow::default()
            },
        );

        assert_eq!(stats.max_total_pages, 2);
        let labels: Vec<&str> = selectables.iter().map(|s| s.label()).collect();
        assert_eq!(
            labels,
            vec!["B"],
            "an out-of-range page must clamp to the real last page, not panic on an \
             out-of-bounds slice"
        );
        assert!(layout.iter().any(|l| matches!(
            l,
            Line::ScrollIndicator {
                page: 2,
                total_pages: 2,
                ..
            }
        )));
    }

    /// #337 round 2 regression: a `ScrollArea` nested inside another one's
    /// window used to get windowed TWICE — once by its own
    /// `push_scroll_area_lines` call, once again when the outer area
    /// re-sliced that already-sliced content as if it were plain lines.
    /// With two lines per page and four nested buttons A-D, the bug made
    /// outer page 2 show nothing but the (by-then-orphaned) inner
    /// indicator line — C and D became permanently unreachable. The fix:
    /// a nested `ScrollArea` renders its full flattened content
    /// (transparently, like a plain `View`) and only the outer one
    /// paginates.
    #[test]
    fn nested_scroll_area_is_not_double_paginated() {
        let build = || {
            Mikui::new().child(
                mikui_core::components::ScrollArea::new().child(
                    mikui_core::components::ScrollArea::new()
                        .child(Button::new("A"))
                        .child(Button::new("B"))
                        .child(Button::new("C"))
                        .child(Button::new("D")),
                ),
            )
        };
        let scroll_of = |page: usize| ScrollWindow {
            page,
            page_lines: 2,
            ..ScrollWindow::default()
        };

        let app = build();
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        let stats = walk_tree(app.tree(), &mut layout, &mut selectables, scroll_of(0));

        // Exactly one `ScrollIndicator` (the outer area's own) — the inner
        // area must not produce a second one of its own.
        let indicator_count = layout
            .iter()
            .filter(|l| matches!(l, Line::ScrollIndicator { .. }))
            .count();
        assert_eq!(
            indicator_count, 1,
            "a nested ScrollArea must not paginate (and so must not emit its \
             own indicator) independently of its outer ScrollArea"
        );
        let labels: Vec<&str> = selectables.iter().map(|s| s.label()).collect();
        assert_eq!(labels, vec!["A", "B"], "outer page 1 of 2 must show A, B");
        assert_eq!(stats.max_total_pages, 2, "4 rows at 2/page is 2 pages");

        let app = build();
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(app.tree(), &mut layout, &mut selectables, scroll_of(1));

        let labels: Vec<&str> = selectables.iter().map(|s| s.label()).collect();
        assert_eq!(
            labels,
            vec!["C", "D"],
            "outer page 2 of 2 must show the real remaining rows C, D — not just \
             an orphaned inner indicator with C/D unreachable"
        );
        assert_eq!(
            layout
                .iter()
                .filter(|l| matches!(l, Line::ScrollIndicator { .. }))
                .count(),
            1
        );
    }

    /// Regression for a remap-safety concern the review's own "dim every
    /// node type" fix could have introduced: `dimmed` lives on each
    /// `Console*` struct rather than a `Line::Dimmed` wrapper specifically
    /// because `push_scroll_area_lines`'s remap `match` only knows how to
    /// re-home a bare `Line::Button(i)`/etc., not one nested inside a
    /// `Dimmed` (see [`ConsoleButton::dimmed`]'s own doc) — so it must
    /// survive `remap_selectable`'s `scoped[local_index].clone()`
    /// unchanged, on whichever page the button actually lands on.
    #[test]
    fn scroll_area_button_pagination_keeps_dimmed_state_and_remaps_the_right_selectable() {
        let build = || {
            Mikui::new().child(
                View::new().child(
                    mikui_core::components::ScrollArea::new()
                        .child(Button::new("A"))
                        .child(Button::new("B"))
                        .child(Button::new("C"))
                        .child(Button::new("D")),
                ),
            )
        };
        let scroll_of = |page: usize| ScrollWindow {
            page,
            page_lines: 2,
            ..ScrollWindow::default()
        };

        let mut app = build();
        let view_id = app.tree().get(app.tree().root()).unwrap().children[0];
        assert!(app.tree_mut().set_opacity(view_id, 0.5));

        for (page, expected_labels) in [(0, ["A", "B"]), (1, ["C", "D"])] {
            let mut layout = Vec::new();
            let mut selectables = Vec::new();
            walk_tree(app.tree(), &mut layout, &mut selectables, scroll_of(page));

            let labels: Vec<&str> = selectables.iter().map(|s| s.label()).collect();
            assert_eq!(
                labels, expected_labels,
                "page {page} must show the right rows"
            );
            for selectable in &selectables {
                let Selectable::Button(button) = selectable else {
                    panic!("expected a Button selectable")
                };
                assert!(
                    button.dimmed,
                    "page {page}'s button must stay dimmed after the scroll remap"
                );
            }
        }
    }

    /// `push_scroll_area_lines`'s remap `match` must handle `Line::Toggle`
    /// the same way it already does `Line::Button`/`Line::MenuListItem`/
    /// `Line::TextField` — a `Toggle`'s scoped-local index into
    /// `scoped_selectables` is meaningless once copied into the caller's
    /// real `selectables` at a different (global) index. Mirrors
    /// `scroll_area_pagination_windows_lines_and_reports_the_right_totals`'s
    /// own Button-based coverage, but for the kind this bug actually hit.
    #[test]
    fn scroll_area_toggle_pagination_remaps_its_selectable_onto_each_page() {
        use mikui_core::components::Toggle;

        let build = || {
            Mikui::new().child(
                mikui_core::components::ScrollArea::new()
                    .child(Toggle::new().label("A").checked(true))
                    .child(Toggle::new().label("B"))
                    .child(Toggle::new().label("C").checked(true))
                    .child(Toggle::new().label("D")),
            )
        };
        let scroll_of = |page: usize| ScrollWindow {
            page,
            page_lines: 2,
            ..ScrollWindow::default()
        };

        let app = build();
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(app.tree(), &mut layout, &mut selectables, scroll_of(0));
        assert_eq!(
            layout
                .iter()
                .filter(|l| matches!(l, Line::Toggle(_)))
                .count(),
            2,
            "page 1 must emit exactly the two Toggle rows it shows"
        );
        let labels: Vec<&str> = selectables.iter().map(|s| s.label()).collect();
        assert_eq!(labels, vec!["A", "B"], "page 1 must show only A, B");
        for line in &layout {
            if let Line::Toggle(i) = line {
                assert!(
                    selectables.get(*i).is_some(),
                    "a remapped Toggle's global index must resolve in selectables"
                );
            }
        }

        let app = build();
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(app.tree(), &mut layout, &mut selectables, scroll_of(1));
        let labels: Vec<&str> = selectables.iter().map(|s| s.label()).collect();
        assert_eq!(labels, vec!["C", "D"], "page 2 must show only C, D");
        let checked: Vec<bool> = selectables
            .iter()
            .map(|s| {
                let Selectable::Toggle(toggle) = s else {
                    panic!("expected a Toggle selectable")
                };
                toggle.checked
            })
            .collect();
        assert_eq!(
            checked,
            vec![true, false],
            "page 2's remapped selectables must carry C/D's own checked \
             state, not some other row's"
        );
    }

    /// The exact bug reviewers reproduced: before `push_scroll_area_lines`
    /// grew a `Line::Toggle` remap arm, that arm fell through to `other =>
    /// other.clone()`, which kept the `ScrollArea` content's
    /// *scoped-local* index as if it were already a global one — the
    /// inner `Toggle`'s real `Selectable` (pushed into `scoped_selectables`
    /// by the inner `walk_children`, never copied into the caller's real
    /// `selectables`) was silently discarded. An *outside* control placed
    /// before the `ScrollArea` lands at global index 0 — the same index
    /// the inner `ScrollArea`'s own first (and only) interactive child
    /// gets inside its own scoped vec — so the inner row's `Line::Toggle(0)`
    /// pointed straight at the unrelated outside toggle's `Selectable`
    /// instead of its own.
    #[test]
    fn scroll_area_toggle_does_not_collide_with_an_outside_controls_index() {
        use mikui_core::components::Toggle;

        let app = Mikui::new()
            .child(Toggle::new().label("outside").checked(true))
            .child(
                mikui_core::components::ScrollArea::new()
                    .child(Toggle::new().label("inside").checked(false)),
            );

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        assert_eq!(
            selectables.len(),
            2,
            "both the outside and the inside toggle must get their own \
             real, global selectable — the inside one must not be \
             silently discarded"
        );
        let toggle_lines: Vec<usize> = layout
            .iter()
            .filter_map(|l| match l {
                Line::Toggle(i) => Some(*i),
                _ => None,
            })
            .collect();
        assert_eq!(
            toggle_lines.len(),
            2,
            "both toggles must have a Line::Toggle row, each with a distinct \
             remapped global index"
        );
        assert_ne!(
            toggle_lines[0], toggle_lines[1],
            "the inside toggle must not collide with the outside toggle's index"
        );

        let labels: Vec<&str> = toggle_lines
            .iter()
            .map(|i| selectables[*i].label())
            .collect();
        assert_eq!(
            labels,
            vec!["outside", "inside"],
            "each Line::Toggle must resolve to its own matching Selectable, \
             not the other control's"
        );

        let Selectable::Toggle(outside) = &selectables[toggle_lines[0]] else {
            panic!("expected the outside row to be a Toggle selectable")
        };
        let Selectable::Toggle(inside) = &selectables[toggle_lines[1]] else {
            panic!("expected the inside row to be a Toggle selectable")
        };
        assert!(outside.checked, "the outside toggle's own checked state");
        assert!(
            !inside.checked,
            "the inside toggle's own checked state, independent of the \
             outside one"
        );
    }

    /// Same collision `scroll_area_toggle_does_not_collide_with_an_
    /// outside_controls_index` guards against, for `Slider` and
    /// `SegmentedSelect` — `push_scroll_area_lines`'s remap `match` needs
    /// its own arm for each new `Line` variant, or it falls through to
    /// `other => other.clone()` and silently keeps the wrong (scoped-
    /// local) index.
    #[test]
    fn scroll_area_slider_and_segmented_select_do_not_collide_with_an_outside_controls_index() {
        use mikui_core::components::{SegmentedSelect, Slider};

        let app = Mikui::new()
            .child(Slider::new().min(0.0).max(10.0).value(1.0))
            .child(
                mikui_core::components::ScrollArea::new()
                    .child(Slider::new().min(0.0).max(10.0).value(9.0))
                    .child(SegmentedSelect::new().option("A").option("B").selected(1)),
            );

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        assert_eq!(
            selectables.len(),
            3,
            "the outside slider plus both inside controls must each get \
             their own real, global selectable"
        );
        let slider_lines: Vec<usize> = layout
            .iter()
            .filter_map(|l| match l {
                Line::Slider(i) => Some(*i),
                _ => None,
            })
            .collect();
        assert_eq!(
            slider_lines.len(),
            2,
            "both sliders must have a Line::Slider row"
        );
        assert_ne!(
            slider_lines[0], slider_lines[1],
            "the inside slider must not collide with the outside slider's index"
        );
        let Selectable::Slider(outside) = &selectables[slider_lines[0]] else {
            panic!("expected the outside row to be a Slider selectable")
        };
        let Selectable::Slider(inside) = &selectables[slider_lines[1]] else {
            panic!("expected the inside row to be a Slider selectable")
        };
        assert_eq!(outside.value, 1.0, "the outside slider's own value");
        assert_eq!(
            inside.value, 9.0,
            "the inside slider's own value, independent of the outside one"
        );

        let select_line = layout
            .iter()
            .find_map(|l| match l {
                Line::SegmentedSelect(i) => Some(*i),
                _ => None,
            })
            .expect("the inside SegmentedSelect must have a Line::SegmentedSelect row");
        let Selectable::SegmentedSelect(select) = &selectables[select_line] else {
            panic!("expected a SegmentedSelect selectable")
        };
        assert_eq!(select.options, vec!["A", "B"]);
        assert_eq!(select.selected, 1);
    }
}
