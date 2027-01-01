//! Console-side projection of an [`mikui_runtime::AppTree`].
//!
//! Sprint 4: the console backend now walks the shared runtime tree instead
//! of the old `Vec<Box<dyn Component>>` shape. Layout is still a flat list
//! of [`Line`]s plus the [`Selectable`] records (one per interactive
//! control — `Button` or `MenuList` item) that [`crate::high_level::Mikui`]
//! navigates and renders.
//!
//! Typed [`TextVariant`] and [`ButtonVariant`] values supply row defaults.
//! The walker uses parsed [`ResolvedStyle`] color roles for explicit base
//! colors, and buttons also carry their parsed state variants to rendering.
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

use crate::terminal_text::{clip_to_columns, column_width, display_width, fit_to_width};
use mikui_core::components::slider;
use mikui_core::components::view_input::ViewInput;
use mikui_runtime::{
    table_row_columns, tree_access_semantics, AccessChecked, AccessRole, ActionId, AppTree,
    ButtonVariant, ColorRole, FieldSlot, Node, NodeId, NodeKind, ResolvedStyle, TableSectionKind,
    TextVariant,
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
    /// #245: folded in alongside `mikui-graphics`/`mikui-web` — a disabled
    /// button's row still renders (dimmed, see `high_level::button_styled_
    /// content`) but [`Selectable::on_activate`] refuses to hand back its
    /// action, the terminal's equivalent of "no hit rect"/"no onclick".
    pub disabled: bool,
    /// Review follow-up (#267): this node's own cascaded opacity (composed
    /// with every ancestor's, same as `walk_children`'s own
    /// `ancestor_style.opacity`) was below `1.0` at walk time. Unlike `Text`/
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

/// Console-side projection of a `"checkbox"` `NodeKind::Custom` node
/// (#581) — same "carries its live `NodeId`, no precomputed
/// `on_activate()`" shape as [`ConsoleToggle`], with one addition:
/// `indeterminate`, a display-only flag rendered as `[~]` (vs. `[x]`/`[ ]`
/// for checked/unchecked) but otherwise inert — Space always clears it,
/// same as every other backend (see `mikui_core::headless::Checkbox`'s
/// own doc). Unlike `Toggle`, console's checkbox has no inline label
/// prop of its own (see `mikui_core::components::Checkbox`'s own doc) —
/// callers pair it with a separate `Label`/`Text` row, so this struct
/// carries none.
#[derive(Clone, Debug)]
pub struct ConsoleCheckbox {
    pub node: NodeId,
    pub checked: bool,
    pub indeterminate: bool,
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
/// Slider`'s own doc for why it has no `on_change` — so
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

/// Synchronize the one selected preview, including on resize or page change.
/// A terminal has discrete selection and no hover grace interval.
pub fn select_hover_card(tree: &mut AppTree, selected: Option<NodeId>) -> bool {
    use mikui_core::components::{close_hover_card, hover_card_trigger_ids, open_hover_card};
    let mut changed = false;
    for id in hover_card_trigger_ids(tree) {
        changed |= if Some(id) == selected && mikui_core::components::hover_card::enabled(tree, id)
        {
            open_hover_card(tree, id)
        } else {
            close_hover_card(tree, id)
        };
    }
    changed
}

/// Console-side projection of an `AlertDialog`'s trigger — the
/// `"alert_dialog_trigger"` `NodeKind::Custom` node (#672 round 2).
/// Same shape as [`ConsoleContextMenuTrigger`] — `open`/`highlighted`
/// are read-time snapshots of live tree state, with the run loop's own
/// "selected row is an open trigger" guard reading them straight from
/// here, same reason that struct's own doc gives. `highlighted`
/// identifies Cancel (`0`) or Action (`1`) — see `AlertDialog`'s own
/// trigger-prop doc for why the console needs this at all when
/// `mikui-graphics` doesn't (no real per-`NodeId` Tab focus here).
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

/// Console-side projection of a `"radio_group"` `NodeKind::Custom` node
/// (#581) — same Left/Right-adjusts, Up/Down-navigates split
/// [`ConsoleSegmentedSelect`] shares (the console backend has no
/// separate "move within a visually-vertical widget" gesture; Left/Right
/// is simply this backend's one "adjust the focused control" key pair,
/// independent of the widget's own visual orientation), with the two
/// differences `mikui_core::headless::RadioGroup`'s own doc gives:
/// `selected` is optional, and the adjustment wraps instead of clamping
/// — see `crate::high_level::Mikui::adjust_selected`'s own radio-group
/// arm.
#[derive(Clone, Debug)]
pub struct ConsoleRadioGroup {
    pub node: NodeId,
    pub options: Vec<String>,
    pub selected: Option<usize>,
    pub disabled: bool,
    /// See [`ConsoleButton::dimmed`]'s own doc.
    pub dimmed: bool,
    /// See [`ConsoleButton::scroll_area`]'s own doc.
    pub scroll_area: Option<NodeId>,
}

/// Console-side projection of a `"tabs"` `NodeKind::Custom` bar node
/// (#581) — same Left/Right-adjusts, Up/Down-navigates split
/// [`ConsoleRadioGroup`]/[`ConsoleSegmentedSelect`] share. Unlike
/// `ConsoleRadioGroup`, `selected` is never optional — same reason
/// `mikui_core::headless::Tabs`' own doc gives: a `Tabs` always has an
/// active tab, there is no "nothing selected" state to represent. The
/// panel this bar switches to is a sibling `View` the tree's own
/// `"hidden"` class already shows/hides (see
/// `mikui_core::components::tabs`' doc) — this struct carries no panel
/// reference at all, since `walk_children`'s existing `hidden`-class
/// check (the same one every other backend's `Custom` leaf relies on)
/// handles that for free once `select_next`/`select_previous` writes
/// the new `selected` back and the layout rebuilds.
#[derive(Clone, Debug)]
pub struct ConsoleTabs {
    pub node: NodeId,
    pub labels: Vec<String>,
    pub selected: usize,
    pub disabled: bool,
    /// See [`ConsoleButton::dimmed`]'s own doc.
    pub dimmed: bool,
    /// See [`ConsoleButton::scroll_area`]'s own doc.
    pub scroll_area: Option<NodeId>,
}

/// Select keeps one cursor position. Left/Right cycle immediately.
/// A Select built by a view can also expand grouped rows from the shared tree
/// state.
#[derive(Clone, Debug)]
pub struct ConsoleSelect {
    pub node: NodeId,
    pub options: Vec<String>,
    pub selected: usize,
    pub disabled: bool,
    /// See [`ConsoleButton::dimmed`]'s own doc.
    pub dimmed: bool,
    /// See [`ConsoleButton::scroll_area`]'s own doc.
    pub scroll_area: Option<NodeId>,
}

/// Console-side projection of a `"textarea"` `NodeKind::Custom` node
/// (#581) — carries `node`, same reason [`ConsoleTextField`] does: every
/// edit writes back through `mikui_core::components::textarea::edit`,
/// not just a construction-time snapshot. Unlike [`ConsoleTextField`],
/// this struct carries no `anchor`/`preferred_column` of its own — those
/// only matter to the *live* edit state `edit_selected_textarea` builds
/// fresh from the tree's current props on every key, never to this
/// render-time snapshot (same reasoning `ConsoleTextField`'s own typed-
/// edit loop gives for leaving Shift-extended selection out of scope
/// here: this backend has no modifier-aware key source to drive an
/// `anchor` with anyway).
///
/// `rows` is this box's *fixed* visible height in terminal rows — see
/// [`Line::Textarea`]'s own doc for why one `ConsoleTextarea` backs
/// `rows` separate `Line`s instead of the one-`Line`-per-`Selectable`
/// shape every other row here uses.
#[derive(Clone, Debug)]
pub struct ConsoleTextarea {
    pub node: NodeId,
    pub value: String,
    pub caret: usize,
    pub rows: u32,
    pub placeholder: String,
    pub disabled: bool,
    /// See [`ConsoleButton::dimmed`]'s own doc.
    pub dimmed: bool,
    /// See [`ConsoleButton::scroll_area`]'s own doc.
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

/// The single Console cursor stop for a Menubar's roving triggers.
#[derive(Clone, Debug)]
pub struct ConsoleMenubar {
    pub(crate) node: NodeId,
    pub(crate) label: String,
    pub(crate) scroll_area: Option<NodeId>,
}

/// One interactive control, in tree-walk order. [`crate::high_level::Mikui`]
/// keeps a single selection cursor as an index into a `Vec<Selectable>`
/// built by [`walk_tree`], so Up/Down/Enter behave identically whether the
/// row under the cursor is a `Button` or a `MenuList` item.
#[derive(Clone, Debug)]
pub enum Selectable {
    Button(ConsoleButton),
    MenuItem(ConsoleMenuItem),
    Menubar(ConsoleMenubar),
    TextField(ConsoleTextField),
    Toggle(ConsoleToggle),
    Checkbox(ConsoleCheckbox),
    Chart {
        node: NodeId,
        scroll_area: Option<NodeId>,
        title: String,
    },
    Slider(ConsoleSlider),
    SegmentedSelect(ConsoleSegmentedSelect),
    InputOtp(ConsoleInputOtp),
    CommandQuery(ConsoleCommandQuery),
    ContextMenuTrigger(ConsoleContextMenuTrigger),
    HoverCardTrigger(ConsoleHoverCardTrigger),
    AlertDialogTrigger(ConsoleAlertDialogTrigger),
    DisclosureTrigger(ConsoleDisclosureTrigger),
    RadioGroup(ConsoleRadioGroup),
    Tabs(ConsoleTabs),
    Select(ConsoleSelect),
    Combobox(ConsoleCombobox),
    Textarea(ConsoleTextarea),
    ResizeHandle(resizable::ConsoleResizeHandle),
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
            Selectable::Menubar(_) => None,
            Selectable::TextField(_) => None,
            Selectable::Toggle(_) => None,
            Selectable::Checkbox(_) => None,
            Selectable::Chart { .. } | Selectable::Slider(_) => None,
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
            Selectable::RadioGroup(_) => None,
            Selectable::Tabs(_) => None,
            Selectable::Select(_) | Selectable::Combobox(_) => None,
            Selectable::Textarea(_) | Selectable::ResizeHandle(_) => None,
        }
    }

    pub fn label(&self) -> &str {
        match self {
            Selectable::Button(button) => &button.label,
            Selectable::MenuItem(item) => &item.label,
            Selectable::Menubar(bar) => &bar.label,
            Selectable::TextField(field) => &field.value,
            Selectable::Toggle(toggle) => &toggle.label,
            Selectable::Checkbox(_) => "",
            Selectable::Chart { title, .. } => title,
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
            Selectable::RadioGroup(group) => group
                .selected
                .and_then(|i| group.options.get(i))
                .map(String::as_str)
                .unwrap_or(""),
            Selectable::Tabs(tabs) => tabs
                .labels
                .get(tabs.selected)
                .map(String::as_str)
                .unwrap_or(""),
            Selectable::Select(select) => select
                .options
                .get(select.selected)
                .map(String::as_str)
                .unwrap_or(""),
            Selectable::Textarea(field) => &field.value,
            Selectable::Combobox(field) => field.value.as_deref().unwrap_or(""),
            Selectable::ResizeHandle(_) => "Resize panels",
        }
    }

    /// Whether Left/Right on this row adjust its own value instead of
    /// moving the selection cursor — see [`ConsoleSlider`]'s own doc for
    /// why this split exists only on the console backend.
    pub fn is_adjustable(&self) -> bool {
        matches!(self, Selectable::Chart { .. })
            || matches!(
                self,
                Selectable::Slider(slider) if !slider.disabled
            )
            || matches!(
                self,
                Selectable::SegmentedSelect(select) if !select.disabled
            )
            || matches!(
                self,
                Selectable::RadioGroup(group) if !group.disabled
            )
            || matches!(
                self,
                Selectable::Tabs(tabs) if !tabs.disabled
            )
            || matches!(
                self,
                Selectable::Select(select) if !select.disabled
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
            Selectable::Menubar(bar) => bar.scroll_area,
            Selectable::TextField(field) => field.scroll_area,
            Selectable::Toggle(toggle) => toggle.scroll_area,
            Selectable::Checkbox(checkbox) => checkbox.scroll_area,
            Selectable::Chart { scroll_area, .. } => *scroll_area,
            Selectable::Slider(slider) => slider.scroll_area,
            Selectable::SegmentedSelect(select) => select.scroll_area,
            Selectable::InputOtp(otp) => otp.scroll_area,
            Selectable::CommandQuery(query) => query.scroll_area,
            Selectable::ContextMenuTrigger(trigger) => trigger.scroll_area,
            Selectable::HoverCardTrigger(trigger) => trigger.scroll_area,
            Selectable::AlertDialogTrigger(trigger) => trigger.scroll_area,
            Selectable::DisclosureTrigger(trigger) => trigger.scroll_area,
            Selectable::RadioGroup(group) => group.scroll_area,
            Selectable::Textarea(textarea) => textarea.scroll_area,
            Selectable::ResizeHandle(handle) => handle.scroll_area,
            Selectable::Tabs(tabs) => tabs.scroll_area,
            Selectable::Select(select) => select.scroll_area,
            Selectable::Combobox(field) => field.scroll_area,
        }
    }

    /// This control's persistent identity — see [`SelectableId`]'s own
    /// doc for what it is and why `Mikui::build_layout` needs it.
    pub fn id(&self) -> SelectableId {
        match self {
            Selectable::Button(button) => SelectableId::Node(button.node),
            Selectable::MenuItem(item) => SelectableId::MenuItem(item.menu_node, item.item_index),
            Selectable::Menubar(bar) => SelectableId::Node(bar.node),
            Selectable::TextField(field) => SelectableId::Node(field.node),
            Selectable::Toggle(toggle) => SelectableId::Node(toggle.node),
            Selectable::Checkbox(checkbox) => SelectableId::Node(checkbox.node),
            Selectable::Chart { node, .. } => SelectableId::Node(*node),
            Selectable::Slider(slider) => SelectableId::Node(slider.node),
            Selectable::SegmentedSelect(select) => SelectableId::Node(select.node),
            Selectable::InputOtp(otp) => SelectableId::Node(otp.node),
            Selectable::CommandQuery(query) => SelectableId::Node(query.node),
            Selectable::ContextMenuTrigger(trigger) => SelectableId::Node(trigger.node),
            Selectable::HoverCardTrigger(trigger) => SelectableId::Node(trigger.node),
            Selectable::AlertDialogTrigger(trigger) => SelectableId::Node(trigger.node),
            Selectable::DisclosureTrigger(trigger) => SelectableId::Node(trigger.node),
            Selectable::RadioGroup(group) => SelectableId::Node(group.node),
            Selectable::Textarea(textarea) => SelectableId::Node(textarea.node),
            Selectable::ResizeHandle(handle) => SelectableId::Node(handle.node),
            Selectable::Tabs(tabs) => SelectableId::Node(tabs.node),
            Selectable::Select(select) => SelectableId::Node(select.node),
            Selectable::Combobox(field) => SelectableId::Node(field.node),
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
    ResizeRow(resizable::ResizeRow),
    Heading(String),
    Body(String),
    Muted(String),
    /// Explicit semantic colors on a text or card border row.
    Colored {
        line: Box<Line>,
        background: Option<ColorRole>,
        foreground: Option<ColorRole>,
    },
    Spacer,
    Button(usize),
    /// Adjacent buttons share a row, with None for a decorative divider.
    ButtonGroup(Vec<Option<usize>>),
    MenuListItem(usize),
    /// The trigger row, with a cursor index only when a trigger is enabled.
    Menubar {
        node: NodeId,
        index: Option<usize>,
        dimmed: bool,
    },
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
    /// A `Checkbox` row (#581), referencing its [`Selectable::Checkbox`]
    /// in the same unified cursor space — see that variant's own doc for
    /// why Space (not Enter — see `mikui_core::headless::Checkbox`'s own
    /// doc) on this row goes through `activate_selected`'s special case
    /// rather than `Selectable::on_activate`.
    Checkbox(usize),
    /// A `Slider` row (#580/#598), referencing its [`Selectable::Slider`]
    /// in the same unified cursor space — see that variant's own doc for
    /// why Left/Right (not Up/Down/Space/Enter) adjust it.
    Slider(usize),
    Chart {
        index: usize,
        text: String,
        color: Option<[u8; 3]>,
        dimmed: bool,
    },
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
    /// Selectable trigger followed by a nonselectable preview while open.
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
    /// A `RadioGroup` row (#581), referencing its
    /// [`Selectable::RadioGroup`] in the same unified cursor space — see
    /// [`ConsoleRadioGroup`]'s own doc for the same Left/Right-adjusts
    /// split, plus the wrap-instead-of-clamp and optional-selection
    /// differences from [`Line::SegmentedSelect`].
    RadioGroup(usize),
    /// A `Tabs` bar row (#581), referencing its [`Selectable::Tabs`] in
    /// the same unified cursor space — see [`ConsoleTabs`]'s own doc for
    /// the same Left/Right-adjusts split. The panel this bar switches
    /// to is never its own `Line` — it's a sibling `View`'s ordinary
    /// `Line`s, shown or skipped entirely by `walk_children`'s existing
    /// `hidden`-class check.
    Tabs(usize),
    /// A `Select` row (#581), referencing its [`Selectable::Select`] in
    /// the same unified cursor space — see [`ConsoleSelect`]'s own doc
    /// for why this backend's `Select` never actually opens a disclosure
    /// list, unlike `mikui-graphics`/`mikui-web`'s own renderers for it.
    Select(usize),
    /// One focusable field. Its result window overlays adjacent rows.
    Combobox(usize),
    /// One row of a `Textarea` box (#581): `.0` is its
    /// [`Selectable::Textarea`]'s index in the same unified cursor space
    /// every other row shares; `.1` is this row's own 0-based position
    /// within the box (`0..field.rows`). Unlike every other
    /// `Selectable`-indexed `Line` variant here, which is a strict
    /// one-`Line`-per-`Selectable` pairing, a multi-line `Textarea`
    /// pushes `field.rows` of these sharing one `.0` — `walk_children`'s
    /// own `"textarea"` arm pushes the `Selectable` exactly once, then
    /// one `Line::Textarea(index, row)` per visible row, so Up/Down
    /// within the field (while editing) and the box's own multi-row
    /// caret/highlight (while just selected) both resolve against the
    /// one shared `ConsoleTextarea`, not `rows` independent copies of
    /// it. `push_scroll_area_lines`'s remap keeps that invariant across
    /// a page boundary too — see its own doc for why that one arm needs
    /// a small local cache the other remap arms don't.
    Textarea(usize, u32),
    /// Top border of a `Card` node's bordered box (#270) — the console's
    /// own native primitive for the card chrome every other backend paints
    /// as a filled/stroked rect. Everything between a `CardTop` and its
    /// matching `CardBottom` is the card's flattened children, unindented
    /// — the terminal has no nested-box model, so the border is the only
    /// visual cue, same spirit as `mikui-graphics`'s pre-#270 `bg-card`
    /// class-driven tint being the only cue there before a real `Card`
    /// node existed.
    CardTop,
    CardBottom,
    /// Dimension stub for an image with no text alternative (#196).
    /// A named Avatar uses [`Line::Body`] for its alternative.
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
    /// schema `mikui_graphics::bridge::builtins::BadgeRenderer` already parses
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
    /// Console-native rendering of a `"separator"` `NodeKind::Custom` node
    /// (#581) — a dashed full-width row (orientation has no representable
    /// effect in this backend: a terminal has no second axis to draw a
    /// vertical rule along, same documented "console may only
    /// meaningfully support a subset" gap ADR 0015 allows for `rotation`/
    /// `scale` on [`Line::Dimmed`]). Non-interactive, no `Selectable`
    /// entry, same as [`Line::Badge`].
    Separator,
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
    /// One already width-fitted/padded `Table` header row (#274) — see
    /// `push_table_lines` for the column-width negotiation that produces
    /// it. Carries a fully formatted string so `high_level::render` stays a
    /// dumb printer, same as `Body`/`Muted` above.
    TableHeaderRow(String),
    /// One already width-fitted/padded `Table` body row (#274).
    TableRow(String),
    /// One already width-fitted/padded `Table` footer row (#274).
    TableFooterRow(String),
    /// A full-width horizontal rule separating a `Table`'s header from its
    /// body (#274) — the console's own native primitive for the border
    /// `mikui-graphics`'s `render_table_row` paints and `mikui-web`'s
    /// `<thead>`'s `[&_tr]:border-b` CSS rule draws.
    TableRule(String),
}

/// Visual flavour of a [`Line::Badge`] row — mirrors
/// `mikui_graphics::theme::BadgeVariant` one-for-one (see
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
/// `mikui_graphics::bridge::builtins::badge_variant`'s own fallback exactly.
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
/// per-area by #345) — host-side, never tree data, same as `mikui-graphics`'s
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
    pub(crate) fn page_for(&self, area_id: NodeId) -> usize {
        self.pages
            .iter()
            .find(|(id, _)| *id == area_id)
            .map(|(_, page)| *page)
            .unwrap_or(self.page)
    }
}

/// Aggregated pagination facts [`walk_tree`] collects across every
/// `ScrollArea` it windows.
///
/// A plain `ScrollArea` is windowed only at the top level (#337 round 2);
/// inside another one, or inside a split pane, it renders in full and
/// contributes nothing here (see `push_scroll_area_lines`'s doc for why).
/// A windowed (lazy) `ScrollArea` cannot render in full, so it takes a page
/// of its own wherever it is, keyed by its own id. A nested one is listed in
/// `total_pages_per_area` and `nested_page_rows` only: its lines already
/// belong to the area or pane around it, so it takes no share of the page
/// budget and adds nothing to the counts below.
#[derive(Clone, Debug, Default)]
pub struct ScrollStats {
    /// The largest `total_pages` any one paged `ScrollArea` reported,
    /// `1` if the tree had none — what a single-area caller clamps its
    /// stored [`ScrollWindow::page`] against, mirroring `mikui-graphics`'s own
    /// post-layout scroll-offset clamp. See `total_pages_per_area` for the
    /// per-area equivalent a multi-area caller (#345) needs instead.
    pub max_total_pages: usize,
    /// How many top-level `ScrollArea`s were windowed this walk.
    pub scroll_area_count: usize,
    /// Sum, across every top-level `ScrollArea`, of its own *unwindowed*
    /// flattened content line count — i.e. how many lines its content
    /// would take with no pagination applied at all.
    pub total_scroll_content_lines: usize,
    /// Number of scroll content lines emitted, excluding page indicators.
    pub rendered_scroll_content_lines: usize,
    /// Each paged `ScrollArea`'s own id and `total_pages`, in
    /// tree-walk order (an enclosing area with a single page follows the
    /// areas nested in it, so that PageDown starts on one that can move) — lets a caller clamp every area's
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
    /// The real terminal column count [`walk_tree`] was called with (#274)
    /// — threaded through every recursive `walk_children` call via this
    /// already-mutable accumulator rather than as its own parameter, since
    /// tables and splits use it to negotiate column widths.
    pub term_width: usize,
    /// Maximum content rows available to a split in this viewport.
    pub split_rows: usize,
    /// Whether a visible split was encountered, including at a size too small to draw it.
    pub has_resizable: bool,
    /// First visible floating viewport. It consumes no page or navigation rows.
    pub toast_viewport: Option<NodeId>,
    #[doc(hidden)]
    pub resize_focus: Option<NodeId>,
    #[doc(hidden)]
    pub resize_focus_page: Option<(NodeId, usize)>,
    /// The nested windowed areas, each with its page height in rows when a
    /// split pane fixes it; `None` derives it from the enclosing page.
    #[doc(hidden)]
    pub nested_page_rows: Vec<(NodeId, Option<usize>)>,
    /// Page height of each windowed area in the split pane being walked;
    /// zero while the pane is measured without rows.
    #[doc(hidden)]
    pub pane_rows: usize,
}

impl ScrollStats {
    fn record_scroll_area(
        &mut self,
        area_id: NodeId,
        total_pages: usize,
        total_lines: usize,
        rendered_lines: usize,
    ) {
        self.max_total_pages = self.max_total_pages.max(total_pages);
        self.scroll_area_count += 1;
        self.total_scroll_content_lines =
            self.total_scroll_content_lines.saturating_add(total_lines);
        self.rendered_scroll_content_lines += rendered_lines;
        self.total_pages_per_area.push((area_id, total_pages));
    }

    fn record_nested_area(&mut self, area_id: NodeId, total_pages: usize, rows: Option<usize>) {
        self.max_total_pages = self.max_total_pages.max(total_pages);
        self.total_pages_per_area.push((area_id, total_pages));
        self.nested_page_rows.push((area_id, rows));
    }
}

/// Walk an [`AppTree`] and flatten it into lines + a unified list of
/// interactive controls for the terminal renderer, with no real terminal
/// width to negotiate a `Table`'s columns against (#274 review round 7).
///
/// This is the pre-`Table` (#274) entry point, preserved with its
/// original four-argument signature rather than folding `term_width`
/// into it directly — adding a required parameter to a `pub` function
/// is a breaking change for any downstream caller, even one whose own
/// tree never renders a `Table` at all and so has no `term_width` to
/// give. [`walk_tree_with_width`] is the width-aware variant a caller
/// that *does* render a `Table` — this crate's own `high_level.rs`
/// included — should call instead. A tree with a `Table`, walked
/// through this entry point, still renders (`push_table_lines` degrades
/// to `usize::MAX` — effectively "don't narrow the columns at all"
/// rather than clamp against a width nobody provided), just without
/// AC #3's "never overflows the terminal" guarantee, since there's no
/// terminal width here to guarantee it against.
///
/// Lazy collections use their currently mounted rows. Call
/// [`materialize_windowed_page`] first to render a requested lazy page.
///
/// See [`ScrollStats`] for what the return value reports.
pub fn walk_tree(
    tree: &AppTree,
    layout: &mut Vec<Line>,
    selectables: &mut Vec<Selectable>,
    scroll: ScrollWindow,
) -> ScrollStats {
    walk_tree_with_width(tree, layout, selectables, scroll, usize::MAX)
}

/// [`walk_tree`]'s width-aware variant (#274 review round 7) — the one
/// callers that render a `Table` should use, so `push_table_lines` can
/// negotiate its columns against the real terminal width (AC #3: "never
/// overflows the terminal").
///
/// Lazy collections use their currently mounted rows. Call
/// [`materialize_windowed_page`] first to render a requested lazy page.
///
/// See [`ScrollStats`] for what the return value reports.
pub fn walk_tree_with_width(
    tree: &AppTree,
    layout: &mut Vec<Line>,
    selectables: &mut Vec<Selectable>,
    scroll: ScrollWindow,
    term_width: usize,
) -> ScrollStats {
    walk_tree_with_size(
        tree,
        layout,
        selectables,
        scroll,
        term_width,
        usize::MAX,
        None,
    )
}

pub(crate) fn walk_tree_with_size(
    tree: &AppTree,
    layout: &mut Vec<Line>,
    selectables: &mut Vec<Selectable>,
    scroll: ScrollWindow,
    term_width: usize,
    split_rows: usize,
    resize_focus: Option<NodeId>,
) -> ScrollStats {
    let mut stats = ScrollStats {
        max_total_pages: 1,
        term_width,
        split_rows,
        resize_focus,
        ..ScrollStats::default()
    };
    // A terminal presents a modal as its own page. Walk only that subtree
    // so the cursor and keyboard cannot reach covered controls.
    let scope = mikui_core::components::overlay::navigation_panel(tree).unwrap_or(tree.root());
    let Some(root) = tree.get(scope) else {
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
    // `walk_children`'s own doc on `ancestor_style`) — rotation/scale
    // stay the documented no-ops they always were on this backend (see
    // `Line::Dimmed`'s own doc: "rotation/scale have no representable
    // effect in this backend at all").
    walk_children(
        tree,
        &root.children,
        layout,
        selectables,
        Paging::Top(scroll),
        // Not yet inside any top-level `ScrollArea` at the root (#345) —
        // see `walk_children`'s own doc on this parameter.
        None,
        &mut stats,
        RowStyle::default().for_node(tree, root),
    );
    stats
}

/// Project an open panel separately from the page's scroll window.
pub(crate) fn popover_rows(
    tree: &AppTree,
    body: NodeId,
    width: usize,
    controls: &mut Vec<Selectable>,
) -> Vec<Line> {
    let mut rows = Vec::new();
    let mut stats = ScrollStats {
        term_width: width,
        ..Default::default()
    };
    walk_children(
        tree,
        &[body],
        &mut rows,
        controls,
        Paging::Off,
        None,
        &mut stats,
        RowStyle {
            direction: tree.direction(body),
            ..Default::default()
        },
    );
    rows.retain(|line| !matches!(line, Line::Spacer));
    rows
}

/// Materialize the requested page of each visible lazy collection, nested
/// ones included, before calling [`walk_tree`] or [`walk_tree_with_width`]. Use the same
/// [`ScrollWindow`] for both calls. A row factory error leaves that
/// collection's previous rows mounted and is returned to the caller.
///
/// For a tree behind a `RefCell`, use [`materialize_windowed_page_scoped`]
/// to release discarded callbacks after the borrow ends.
pub fn materialize_windowed_page(
    tree: &mut AppTree,
    scroll: &ScrollWindow<'_>,
) -> Result<(), mikui_runtime::ClassParseError> {
    materialize_windowed_page_scoped(
        &mut mikui_runtime::tree::Retired::default().scope(tree),
        scroll,
    )
}

/// Like [`materialize_windowed_page`], with an explicit retirement owner.
///
/// ```
/// use mikui_console::components::{materialize_windowed_page_scoped, ScrollWindow};
/// use mikui_runtime::{AppTree, tree::Retired};
/// use std::cell::RefCell;
///
/// let owner = RefCell::new(AppTree::new());
/// let scroll = ScrollWindow { page_lines: 8, ..Default::default() };
/// Retired::with_borrow(&owner, |tree, retired| {
///     materialize_windowed_page_scoped(&mut retired.scope(tree), &scroll)
/// }).unwrap();
/// ```
pub fn materialize_windowed_page_scoped(
    tree: &mut mikui_runtime::tree::TreeScope<'_>,
    scroll: &ScrollWindow<'_>,
) -> Result<(), mikui_runtime::ClassParseError> {
    if !tree.has_windowed_rows() || scroll.page_lines == usize::MAX {
        return Ok(());
    }
    let stats = walk_tree(
        tree,
        &mut Vec::new(),
        &mut Vec::new(),
        ScrollWindow {
            page_lines: usize::MAX,
            ..ScrollWindow::default()
        },
    );
    materialize_windowed_areas(tree, scroll, &stats, |_| true)
}

/// Mount the current page of each area of `probe` that `include` accepts.
pub(crate) fn materialize_windowed_areas(
    tree: &mut mikui_runtime::tree::TreeScope<'_>,
    scroll: &ScrollWindow<'_>,
    probe: &ScrollStats,
    include: impl Fn(NodeId) -> bool,
) -> Result<(), mikui_runtime::ClassParseError> {
    for &(area, _) in probe
        .total_pages_per_area
        .iter()
        .filter(|(id, _)| include(*id))
    {
        if let Some(spec) = tree.windowed_rows(area) {
            let page_rows = match probe.nested_page_rows.iter().find(|(id, _)| *id == area) {
                Some((_, rows)) => rows.unwrap_or_else(|| nested_rows(scroll.page_lines)),
                None => scroll.page_lines,
            };
            let (range, _, _) = spec.page(scroll.page_for(area), page_rows);
            tree.sync_windowed_rows(area, range)?;
        }
    }
    Ok(())
}

mod chart;
pub(crate) mod combobox;
pub use combobox::ConsoleCombobox;
mod conversation;
mod item;
mod progress;
pub(crate) mod resizable;
pub(crate) mod retained_layout;

#[derive(Clone, Copy, PartialEq)]
struct RowStyle {
    in_item: bool,
    frame_columns: Option<usize>,
    direction: mikui_runtime::Direction,
    opacity: f32,
    background: Option<ColorRole>,
    foreground: Option<ColorRole>,
}

impl Default for RowStyle {
    fn default() -> Self {
        Self {
            in_item: false,
            frame_columns: None,
            direction: Default::default(),
            opacity: 1.0,
            background: None,
            foreground: None,
        }
    }
}

impl RowStyle {
    fn for_node(self, tree: &AppTree, node: &mikui_runtime::Node) -> Self {
        Self {
            frame_columns: self.frame_columns,
            in_item: self.in_item || node.class.raw().starts_with("mikui-item "),
            direction: tree.local_direction(node.id).unwrap_or(self.direction),
            opacity: self.opacity * node.transform.opacity,
            // The terminal has no translucent fill. Keep the underlying
            // palette so muted descriptions stay readable.
            background: match node.resolved.background {
                Some(ColorRole::Transparent | ColorRole::MutedHalf | ColorRole::Muted) => {
                    self.background
                }
                background => background.or(self.background),
            },
            foreground: node.resolved.foreground.or(self.foreground),
        }
    }

    // Keep graphemes in logical order. The public walk_tree path uses
    // usize::MAX for an unknown terminal width.
    fn align_start(self, text: &str, width: usize) -> String {
        if self.direction == mikui_runtime::Direction::Rtl && u16::try_from(width).is_ok() {
            let pad = width.saturating_sub(column_width(text));
            format!("{}{text}", " ".repeat(pad))
        } else {
            text.to_owned()
        }
    }

    fn apply(self, line: Line) -> Line {
        let line = if self.background.is_some() || self.foreground.is_some() {
            Line::Colored {
                line: Box::new(line),
                background: self.background,
                foreground: self.foreground,
            }
        } else {
            line
        };
        dim_if_transparent(line, self.opacity)
    }
}

/// Where a walk stands with respect to paging.
#[derive(Clone, Copy)]
enum Paging<'a> {
    /// Outside every `ScrollArea` and split pane: a `ScrollArea` met here is
    /// a top-level one and gets windowed (`push_scroll_area_lines`).
    Top(ScrollWindow<'a>),
    /// Inside a `ScrollArea`. A plain one nested here renders in full, same
    /// as a `View` (see `push_scroll_area_lines`'s doc); a windowed one
    /// takes a page that fits the enclosing page with its indicator.
    InArea(ScrollWindow<'a>),
    /// Inside a split pane. As `InArea`, except that the pane's height
    /// bounds a windowed area's page.
    InPane(ScrollWindow<'a>),
    /// Open panels and the single line of a windowed row: no paging.
    Off,
}

/// Page height of a windowed area inside a `ScrollArea` page of `page_lines`,
/// leaving one line for its indicator. `usize::MAX` (the probe) is kept.
fn nested_rows(page_lines: usize) -> usize {
    if page_lines == usize::MAX {
        page_lines
    } else {
        page_lines.saturating_sub(1).max(1)
    }
}

/// Count the visible windowed areas that page within the pane holding `id`.
/// A split nested there has panes, and a height, of its own.
fn windowed_areas(tree: &AppTree, id: NodeId) -> usize {
    if tree.is_hidden_at_viewport(id, f32::INFINITY) {
        0
    } else if tree.windowed_rows(id).is_some() {
        1
    } else {
        tree.get(id).map_or(0, |node| {
            if matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == resizable::TYPE_NAME)
            {
                return 0;
            }
            node.children
                .iter()
                .map(|child| windowed_areas(tree, *child))
                .sum()
        })
    }
}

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

// Field copy stays next to its control. Prefer word boundaries and split
// long tokens only at grapheme boundaries, before scroll pagination.
fn field_lines(text: &str, width: usize, style: RowStyle, layout: &mut Vec<Line>) {
    for line in text.lines() {
        for part in wrap_to_columns(line, width) {
            layout.push(style.apply(Line::Body(style.align_start(part, width))));
        }
    }
}

fn wrap_to_columns(line: &str, width: usize) -> impl Iterator<Item = &str> {
    let mut rest = line.trim();
    std::iter::from_fn(move || {
        let fit = crate::terminal_text::clip_to_columns(rest, width);
        if fit.is_empty() {
            return None;
        }
        let end = if fit.len() == rest.len() || rest[fit.len()..].starts_with(char::is_whitespace) {
            fit.len()
        } else {
            fit.rfind(char::is_whitespace).unwrap_or(fit.len())
        };
        let part = rest[..end].trim_end();
        rest = rest[end..].trim_start();
        Some(part)
    })
}

/// Whether `node` is the caption of a required Field.
fn required_field_label(tree: &AppTree, node: &mikui_runtime::Node) -> bool {
    if tree.field_slot(node.id) != Some(FieldSlot::Label) {
        return false;
    }
    let mut parent = node.parent;
    while let Some(id) = parent {
        match tree.field_slot(id) {
            Some(FieldSlot::Field { required, .. }) => return required,
            _ => parent = tree.get(id).and_then(|node| node.parent),
        }
    }
    false
}

/// Project named ViewInput targets using the same lines as other controls.
/// A roving group contributes one cursor stop while all choices remain visible.
fn project_view_control(
    tree: &AppTree,
    node: &Node,
    layout: &mut Vec<Line>,
    selectables: &mut Vec<Selectable>,
    area: Option<NodeId>,
    style: RowStyle,
    width: usize,
) -> bool {
    let id = node.id;
    let bound = ViewInput::interactive(tree, id) && ViewInput::owner(tree, id, false).is_some();
    if !bound
        && tree
            .presentation::<mikui_runtime::AccessSemantics>(id)
            .is_none()
    {
        return false;
    }
    let semantics = tree_access_semantics(tree, node);
    let checked = match semantics.role {
        AccessRole::Radio(true)
        | AccessRole::ToggleButton(true)
        | AccessRole::Checkbox(AccessChecked::Checked) => "[x] ",
        AccessRole::Radio(false)
        | AccessRole::ToggleButton(false)
        | AccessRole::Checkbox(AccessChecked::Unchecked) => "[ ] ",
        AccessRole::Checkbox(AccessChecked::Mixed) => "[-] ",
        _ => "",
    };
    if !bound && !(semantics.disabled && !checked.is_empty()) {
        return false;
    }
    let Some(name) = semantics
        .name
        .as_deref()
        .or_else(|| mikui_runtime::explicit_accessible_name(tree, id))
    else {
        return false;
    };
    let label = format!("{checked}{name}");
    let attrs = tree.presentation::<mikui_runtime::view_geometry::ElementAttributes>(id);
    let attr = |name| {
        attrs?
            .0
            .iter()
            .find_map(|(key, value)| (*key == name).then_some(value.as_str()))
    };
    let disabled = semantics.disabled || attr("aria-disabled") == Some("true");
    let current = ViewInput::focus_target(tree, id);
    let tab_stop = current.map_or_else(|| attr("tabindex") != Some("-1"), |target| target == id);
    if bound && !disabled && tab_stop {
        let index = selectables.len();
        selectables.push(Selectable::Button(ConsoleButton {
            node: id,
            label,
            variant: ButtonVariant::Ghost,
            on_press: None,
            style: node.resolved.clone(),
            disabled: false,
            dimmed: style.opacity < 1.0,
            scroll_area: area,
        }));
        layout.push(Line::Button(index));
    } else {
        let label = style.align_start(&label, width);
        layout.push(style.apply(if disabled {
            Line::Muted(label)
        } else {
            Line::Body(label)
        }));
    }
    if let Some(description) = semantics.description.as_deref() {
        field_lines(description, width, style, layout);
    }
    true
}

/// `ancestor_style.opacity` is the product of every ancestor's
/// own `node.transform.opacity` already walked through on the way here
/// (`1.0` at the root, same as an untransformed tree always produced
/// before #267) — console opacity must cascade the same way wgpu/web
/// composite a transformed subtree, so a `View` at opacity `0.5` dims its
/// `Text`/`Image` descendants too, not just a child that happens to carry
/// its own `set_opacity` call. Multiplying (not just comparing) composes
/// correctly across nested transformed ancestors, mirroring
/// `ActiveTransform::compose_local`'s own opacity multiply in `mikui-graphics`.
#[allow(clippy::too_many_arguments)] // #345 added `area_id`; every argument is load-bearing walk state, same escape hatch as `mikui_graphics::walker::render_view`/`components::button`.
fn walk_children(
    tree: &AppTree,
    children: &[mikui_runtime::NodeId],
    layout: &mut Vec<Line>,
    selectables: &mut Vec<Selectable>,
    paging: Paging,
    // The top-level `ScrollArea` these children are already inside, if
    // any (#345), with its page height for keeping Field pairs together.
    // Threaded separately from `paging` because the two answer different
    // questions once inside one: `paging` becomes `InArea` (no plain area
    // left to window — see `Paging`), but every
    // `Selectable` still pushed in here (by a nested `ScrollArea`
    // rendering transparently, same as a plain `View`) still belongs to
    // the *outer* area for scroll-focus purposes, so `area_id` keeps
    // that outer id rather than also resetting.
    area: Option<(NodeId, usize)>,
    stats: &mut ScrollStats,
    ancestor_style: RowStyle,
) -> usize {
    let area_id = area.map(|(id, _)| id);
    // End of the label/control pair, excluding help and validation copy.
    let mut pair_end = 0;
    for child_id in children {
        let Some(node) = tree.get(*child_id) else {
            continue;
        };
        // #581: honor the `hidden` utility class — previously ignored
        // entirely on this backend (a pre-existing gap, not something
        // #580 introduced), which `Tabs`' own panel-switching now relies
        // on (see `mikui_core::components::tabs`' doc). The console has
        // no viewport-width axis of its own, so a responsive override
        // (`hidden sm:block`) is deliberately never honored here — only
        // an *unconditional* `hidden` (one that still applies at every
        // width) skips the child, hence the `f32::INFINITY` probe.
        if tree.is_hidden_at_viewport(*child_id, f32::INFINITY) {
            continue;
        }
        let part = tree.field_slot(node.id);
        let mut row_style = ancestor_style.for_node(tree, node);
        let text_width = row_style.frame_columns.unwrap_or(stats.term_width);
        let opacity = row_style.opacity;
        match &node.kind {
            // A focusable popup may route keys before any row is active.
            // Walk its descendants instead of converting its name to a button.
            NodeKind::View(_)
                if mikui_core::components::overlay::routed(tree, *child_id)
                    && !mikui_core::components::overlay::is_panel(tree, *child_id) =>
            {
                let Some(attrs) =
                    tree.presentation::<mikui_runtime::view_geometry::ElementAttributes>(*child_id)
                else {
                    continue;
                };
                let get = |key| {
                    attrs
                        .0
                        .iter()
                        .find(|(k, _)| *k == key)
                        .map(|(_, v)| v.as_str())
                };
                let Some(name) = get("aria-label") else {
                    continue;
                };
                let checked = match get("aria-checked") {
                    Some("true") => "[x] ",
                    Some("false") => "[ ] ",
                    _ => "",
                };
                let branch = if get("aria-haspopup").is_some() {
                    " >"
                } else {
                    ""
                };
                let index = selectables.len();
                selectables.push(Selectable::Button(ConsoleButton {
                    node: *child_id,
                    label: format!("{checked}{name}{branch}"),
                    variant: mikui_runtime::ButtonVariant::Ghost,
                    on_press: None,
                    style: node.resolved.clone(),
                    disabled: get("aria-disabled") == Some("true"),
                    dimmed: opacity < 1.0,
                    scroll_area: area_id,
                }));
                layout.push(Line::Button(index));
            }
            // A Slider's parts draw nothing here: each thumb is one row.
            NodeKind::View(_) if slider_root(tree, *child_id).is_some() => {
                let Some(reading) = slider_root(tree, *child_id) else {
                    continue;
                };
                for (&thumb, &value) in reading.thumbs.iter().zip(&reading.values) {
                    let index = selectables.len();
                    selectables.push(Selectable::Slider(ConsoleSlider {
                        node: thumb,
                        min: reading.min,
                        max: reading.max,
                        step: reading.step,
                        value,
                        disabled: reading.disabled,
                        dimmed: opacity < 1.0,
                        scroll_area: area_id,
                    }));
                    layout.push(Line::Slider(index));
                }
            }
            NodeKind::View(props) => {
                if project_view_control(
                    tree,
                    node,
                    layout,
                    selectables,
                    area_id,
                    row_style,
                    text_width,
                ) {
                    continue;
                }
                // Resolve the frame before wrapping or aligning descendants.
                // Keep the terminal viewport for measuring nested frames.
                let frame = props
                    .aspect_ratio
                    .and_then(|_| ratio_size(tree, *child_id, stats.term_width));
                if let Some((columns, _)) = frame {
                    row_style.frame_columns = Some(
                        row_style
                            .frame_columns
                            .map_or(columns, |outer| outer.min(columns)),
                    );
                }
                let start = layout.len();
                let end = walk_children(
                    tree,
                    &node.children,
                    layout,
                    selectables,
                    paging,
                    area,
                    stats,
                    row_style,
                );
                if part == Some(FieldSlot::Content) {
                    pair_end = pair_end.max(end);
                }
                if matches!(part, Some(FieldSlot::Field { .. })) {
                    if let Some((_, budget)) = area {
                        // Prefer the whole pair. If the editor is taller than
                        // a page with its label, keep at least its first row
                        // with the label and let the other rows paginate.
                        let remaining = budget - start % budget;
                        let mut rows = end.saturating_sub(start);
                        if rows > budget {
                            rows = layout[start..end]
                                .iter()
                                .position(|line| matches!(line, Line::Textarea(_, 0)))
                                .map_or(rows, |first| first + 1);
                        }
                        if rows > remaining && rows <= budget {
                            layout
                                .splice(start..start, std::iter::repeat_n(Line::Spacer, remaining));
                        }
                    }
                    layout.push(Line::Spacer);
                }
                // Each inner group keeps its own lines.
                let holds_group = || {
                    node.children.iter().any(|id| {
                        matches!(
                            tree.get(*id).map(|child| &child.kind),
                            Some(NodeKind::View(props)) if props.button_group.is_some()
                        )
                    })
                };
                if props.button_group.is_some() && !node.resolved.flex_column && !holds_group() {
                    join_buttons(layout, start, selectables, stats.term_width);
                }
                if let Some((columns, rows)) = frame {
                    // Preserve controls and selectable indices. Overflow stays
                    // readable and short content reserves the frame height.
                    for line in &mut layout[start..] {
                        fit_ratio_line(line, columns);
                    }
                    while layout.len() - start < rows {
                        layout.push(dim_if_transparent(Line::Body(" ".repeat(columns)), opacity));
                    }
                }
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
            NodeKind::ScrollArea(_) if tree.windowed_rows(*child_id).is_some() => {
                let spec = tree.windowed_rows(*child_id).expect("windowed area");
                let (window, page_rows) = match paging {
                    Paging::Top(window) => (window, window.page_lines),
                    Paging::InArea(window) => (window, nested_rows(window.page_lines)),
                    Paging::InPane(window) => (window, stats.pane_rows),
                    Paging::Off => continue,
                };
                let in_pane = matches!(paging, Paging::InPane(_));
                let (mut range, page, total_pages) =
                    spec.page(window.page_for(*child_id), page_rows.max(1));
                if page_rows == 0 {
                    range = 0..0;
                }
                // A pane's page height is known to the probe too.
                let probe = !in_pane && window.page_lines == usize::MAX;
                let start = layout.len();
                if !probe {
                    for &(_, row) in tree
                        .mounted_windowed_rows(*child_id)
                        .iter()
                        .filter(|(index, _)| range.contains(index))
                    {
                        let line_start = layout.len();
                        let selectable_start = selectables.len();
                        walk_children(
                            tree,
                            &[row],
                            layout,
                            selectables,
                            Paging::Off,
                            Some((*child_id, 1)),
                            stats,
                            row_style,
                        );
                        // Ordinary text emits a trailing paragraph spacer.
                        if layout.len() == line_start + 2
                            && matches!(layout.last(), Some(Line::Spacer))
                        {
                            layout.pop();
                        }
                        if layout.len() != line_start + 1 {
                            // Each logical item owns exactly one console line.
                            layout.truncate(line_start);
                            selectables.truncate(selectable_start);
                            layout.push(Line::Spacer);
                        }
                    }
                }
                if in_pane {
                    // Hold the page's place before its rows are mounted, so
                    // the probe measures what follows where it will be.
                    layout.resize(layout.len().max(start + range.len()), Line::Spacer);
                }
                if let Paging::Top(_) = paging {
                    stats.record_scroll_area(
                        *child_id,
                        total_pages,
                        spec.count,
                        layout.len() - start,
                    );
                } else {
                    stats.record_nested_area(*child_id, total_pages, in_pane.then_some(page_rows));
                }
                layout.push(row_style.apply(Line::ScrollIndicator {
                    page: page + 1,
                    total_pages,
                    area: *child_id,
                }));
            }
            NodeKind::ScrollArea(_) => match paging {
                Paging::Top(window) => {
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
                        row_style,
                    );
                }
                _ => {
                    walk_children(
                        tree,
                        &node.children,
                        layout,
                        selectables,
                        paging,
                        area,
                        stats,
                        row_style,
                    );
                }
            },
            NodeKind::Card(_) => {
                // Review follow-up (#267): the card's own border chrome
                // dims along with everything else under it, not just its
                // children — a faded `Card` used to keep its border at
                // full brightness while every child inside it correctly
                // dimmed.
                // Keep the frame on one row even on narrow pages. A wrapped
                // corner otherwise overwrites the next label or page indicator.
                let width = stats.term_width;
                let border = |top| {
                    if width < crate::high_level::CARD_BORDER_WIDTH {
                        Line::Muted(crate::high_level::card_border_row(top, width))
                    } else if top {
                        Line::CardTop
                    } else {
                        Line::CardBottom
                    }
                };
                layout.push(row_style.apply(border(true)));
                walk_children(
                    tree,
                    &node.children,
                    layout,
                    selectables,
                    paging,
                    area,
                    stats,
                    row_style,
                );
                layout.push(row_style.apply(border(false)));
            }
            NodeKind::Text(t) if part.is_some() => {
                if required_field_label(tree, node) {
                    field_lines(
                        &format!("{} (required)", t.content),
                        text_width,
                        row_style,
                        layout,
                    );
                } else {
                    field_lines(&t.content, text_width, row_style, layout);
                }
            }
            // Disabled Field controls are visible, but do not consume a
            // cursor position or participate in editing.
            NodeKind::TextField(f) if part == Some(FieldSlot::Control) && f.disabled => {
                let value = cell_display_text(tree, *child_id, &|_| text_width);
                let marker = if f.invalid { "*" } else { "" };
                field_lines(
                    &format!("[{value}]{marker} (disabled)"),
                    text_width,
                    row_style,
                    layout,
                );
            }
            NodeKind::Custom { type_name, props }
                if part == Some(FieldSlot::Control) && props["disabled"] == true =>
            {
                let value = match type_name.as_str() {
                    "checkbox" if props["indeterminate"] == true => "~",
                    "checkbox" if props["checked"] == true => "x",
                    "checkbox" => " ",
                    "textarea" => props["value"]
                        .as_str()
                        .filter(|v| !v.is_empty())
                        .or_else(|| props["placeholder"].as_str())
                        .unwrap_or(""),
                    _ => props["selected"]
                        .as_u64()
                        .and_then(|i| props["options"][i as usize].as_str())
                        .unwrap_or(""),
                };
                let marker = if props["invalid"] == true { "*" } else { "" };
                field_lines(
                    &format!("[{value}]{marker} (disabled)"),
                    text_width,
                    row_style,
                    layout,
                );
            }
            NodeKind::Text(t) if node.class.conversation().is_some() => {
                conversation::lines(tree, node, &t.content, stats.term_width, row_style, layout);
            }
            // An icon in a conversation slot (the marker's icon, or the child
            // of an attachment's media tile) is its fallback glyph in the
            // slot's compact row, in the icon's colour, with no spacer.
            NodeKind::Icon(icon) if conversation_icon_slot(tree, node).is_some() => {
                let slot_node = conversation_icon_slot(tree, node).unwrap();
                let style = icon_row_style(icon, row_style);
                conversation::lines(
                    tree,
                    slot_node,
                    &icon_glyph(icon.fallback),
                    stats.term_width,
                    style,
                    layout,
                );
            }
            NodeKind::Image(_) if node.class.conversation().is_some() => {
                conversation::lines(tree, node, "image", stats.term_width, row_style, layout);
            }
            NodeKind::Text(t) if row_style.in_item => {
                let kind = if node.class.raw().starts_with("mikui-item-title ") {
                    Line::Heading
                } else if t.variant == TextVariant::Caption {
                    Line::Muted
                } else {
                    Line::Body
                };
                item::push_text(layout, &t.content, text_width, kind, row_style);
            }
            NodeKind::Text(t) => {
                // Inline add-ons paint with the editor's spans, including
                // selection. Stacked add-ons keep their own compact row.
                let slot = mikui_core::components::input_group::slot_parent(tree, node);
                if matches!(slot, Some((_, true))) {
                    continue;
                }
                // The trailing `*` on a control already means invalid, so a
                // required Field says so in words on its label.
                let shown = if required_field_label(tree, node) {
                    std::borrow::Cow::Owned(format!("{} (required)", t.content))
                } else {
                    std::borrow::Cow::Borrowed(t.content.as_str())
                };
                let content = if node.class.raw() == "avatar-fallback" {
                    alternative_text(&shown, text_width, row_style)
                } else if node.resolved.text_center {
                    shown.to_string()
                } else {
                    row_style.align_start(&shown, text_width)
                };
                let line = match t.variant {
                    variant if variant.heading_level().is_some() => Line::Heading(content),
                    TextVariant::Caption | TextVariant::Label => Line::Muted(content),
                    TextVariant::Body | TextVariant::Code => Line::Body(content),
                    _ => Line::Body(content),
                };
                // #267: wrap in `Line::Dimmed` when this node's own opacity,
                // composed with every ancestor's, is below identity — see
                // that variant's doc comment for the console's binary
                // (dim-or-not) opacity cue and why rotation/scale have no
                // equivalent here at all.
                layout.push(row_style.apply(line));
                if slot.is_none() {
                    layout.push(Line::Spacer);
                }
            }
            NodeKind::Button(b) if row_style.in_item && (b.disabled || b.on_press.is_none()) => {
                item::push_text(
                    layout,
                    &format!("[{}] (disabled)", b.label),
                    text_width,
                    Line::Muted,
                    row_style,
                );
            }
            NodeKind::Button(b) => {
                let label = if node.class.conversation().is_some() {
                    if stats.term_width <= 6 {
                        // Below the width of the ordinary button chrome, keep
                        // the label readable without an invisible selection.
                        conversation::lines(
                            tree,
                            node,
                            &b.label,
                            stats.term_width,
                            row_style,
                            layout,
                        );
                        continue;
                    }
                    if b.disabled {
                        conversation::lines(
                            tree,
                            node,
                            &format!("[{}] (disabled)", b.label),
                            stats.term_width,
                            RowStyle {
                                opacity: 0.5,
                                ..row_style
                            },
                            layout,
                        );
                        continue;
                    }
                    conversation::label(&b.label, stats.term_width)
                } else if b.label.is_empty() {
                    // An icon-only button shows its accessible name.
                    tree_access_semantics(tree, node).name.unwrap_or_default()
                } else {
                    b.label.clone()
                };
                let index = selectables.len();
                selectables.push(Selectable::Button(ConsoleButton {
                    node: *child_id,
                    label,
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
                    value: f.display_value().into_owned(),
                    caret: f.display_offset(f.caret),
                    placeholder: f.placeholder.clone(),
                    disabled: f.disabled,
                    invalid: f.invalid,
                    dimmed: opacity < 1.0,
                    scroll_area: area_id,
                }));
                layout.push(Line::TextField(index));
            }
            // #1199: an icon is its fallback glyph, in one cell. The row style
            // already carries the foreground text at this place has (this
            // node's own `text-*` class, else the nearest ancestor's), so
            // `IconColor::Text` is exactly a `Text` node's colour; a role
            // replaces it.
            NodeKind::Icon(icon) => {
                let style = icon_row_style(icon, row_style);
                layout.push(style.apply(Line::Body(icon_glyph(icon.fallback))));
                layout.push(Line::Spacer);
            }
            NodeKind::Image(img) => {
                let line = match &img.alt {
                    Some(alt) => {
                        row_style.apply(Line::Body(alternative_text(alt, text_width, row_style)))
                    }
                    None => dim_if_transparent(
                        Line::Image {
                            width: img.width,
                            height: img.height,
                        },
                        opacity,
                    ),
                };
                layout.push(line);
                layout.push(Line::Spacer);
            }
            NodeKind::Custom { type_name, .. }
                if type_name == mikui_core::components::popover::TYPE_NAME => {}
            NodeKind::Custom { type_name, props }
                if type_name == mikui_core::components::menubar::TYPE_NAME =>
            {
                let model = mikui_core::components::menubar::model(props);
                let index = model.active_menu().map(|_| {
                    let index = selectables.len();
                    selectables.push(Selectable::Menubar(ConsoleMenubar {
                        node: *child_id,
                        label: props["label"].as_str().unwrap_or_default().to_owned(),
                        scroll_area: area_id,
                    }));
                    index
                });
                layout.push(Line::Menubar {
                    node: *child_id,
                    index,
                    dimmed: opacity < 1.0,
                });
            }
            NodeKind::Custom { type_name, .. }
                if type_name == crate::toast::ToastViewport::TYPE_NAME =>
            {
                stats.toast_viewport.get_or_insert(*child_id);
            }
            NodeKind::Custom { type_name, .. } if type_name == resizable::TYPE_NAME => {
                stats.has_resizable = true;
                let offset = if area_id.is_some() {
                    0
                } else if matches!(paging, Paging::Top(window) if window.page_lines == usize::MAX) {
                    // The pagination probe measures fixed rows. Earlier scroll areas
                    // will get their own budget after this split has been measured.
                    layout
                        .len()
                        .saturating_sub(stats.rendered_scroll_content_lines)
                        .saturating_sub(stats.scroll_area_count)
                } else {
                    layout.len()
                };
                let size = (stats.term_width, stats.split_rows.saturating_sub(offset));
                let paging = match paging {
                    Paging::Top(window) | Paging::InArea(window) | Paging::InPane(window) => {
                        Paging::InPane(window)
                    }
                    Paging::Off => Paging::Off,
                };
                resizable::push_rows(
                    tree,
                    node,
                    layout,
                    selectables,
                    paging,
                    area_id,
                    size,
                    stats,
                    row_style,
                );
            }
            NodeKind::Custom { type_name, props } if type_name == "menu_list" => {
                push_menu_list_lines(props, layout, selectables, opacity, area_id, *child_id);
            }
            NodeKind::Custom { type_name, props }
                if matches!(type_name.as_str(), "kbd" | "kbd_group") =>
            {
                if let Some(text) = kbd_text(props, stats.term_width) {
                    layout.push(row_style.apply(Line::Body(text)));
                }
            }
            NodeKind::Custom { type_name, props } if type_name == "badge" => {
                push_badge_line(props, layout, opacity);
            }
            NodeKind::Custom { type_name, props } if type_name == "tooltip" => {
                if mikui_core::components::tooltip::visible(props) {
                    layout.push(row_style.apply(Line::Muted(
                        mikui_core::components::tooltip::content(props).to_owned(),
                    )));
                }
            }
            NodeKind::Custom { type_name, .. } if type_name == "separator" => {
                let line = if part == Some(FieldSlot::Separator) {
                    Line::Muted("─".repeat(text_width.min(crate::high_level::CARD_BORDER_WIDTH)))
                } else {
                    Line::Separator
                };
                layout.push(dim_if_transparent(line, opacity));
            }
            NodeKind::Custom { type_name, .. } if type_name == "toggle_group" => {
                if let Some(name) = mikui_runtime::access_semantics(node).name {
                    layout.push(row_style.apply(Line::Body(name)));
                }
                walk_children(
                    tree,
                    &node.children,
                    layout,
                    selectables,
                    paging,
                    area,
                    stats,
                    row_style,
                );
            }
            NodeKind::Custom { type_name, props } if type_name == "toggle_button" => {
                let label = mikui_runtime::access_semantics(node)
                    .name
                    .unwrap_or_default();
                let checked = props["pressed"] == true;
                if !mikui_core::components::toggle_group::enabled(tree, *child_id) {
                    let text = crate::high_level::toggle_plain_text(checked, &label);
                    layout.push(row_style.apply(Line::Muted(format!("{text} (disabled)"))));
                    continue;
                }
                layout.push(Line::Toggle(selectables.len()));
                selectables.push(Selectable::Toggle(ConsoleToggle {
                    node: *child_id,
                    label,
                    checked,
                    disabled: false,
                    dimmed: opacity < 1.0,
                    scroll_area: area_id,
                }));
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
            NodeKind::Custom { type_name, props } if type_name == "checkbox" => {
                let index = selectables.len();
                selectables.push(Selectable::Checkbox(ConsoleCheckbox {
                    node: *child_id,
                    checked: props
                        .get("checked")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                    indeterminate: props
                        .get("indeterminate")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                    disabled: props
                        .get("disabled")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                    dimmed: opacity < 1.0,
                    scroll_area: area_id,
                }));
                layout.push(Line::Checkbox(index));
            }
            NodeKind::Custom { type_name, props } if type_name == "chart" => {
                if let Some(model) = mikui_core::components::chart::model(props) {
                    let index = selectables.len();
                    let width = stats.term_width.saturating_sub(2);
                    let dimmed = opacity < 1.;
                    selectables.push(Selectable::Chart {
                        node: *child_id,
                        scroll_area: area_id,
                        title: model.title.clone(),
                    });
                    layout.push(Line::Chart {
                        index,
                        text: fit_to_width(&model.title, width.min(display_width(&model.title))),
                        color: None,
                        dimmed,
                    });
                    for i in 0..model.data.series().len() {
                        layout.push(Line::Chart {
                            index,
                            text: chart::series_row(&model, i, width),
                            color: Some(model.mark_color(model.selected, i)),
                            dimmed,
                        });
                    }
                }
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
                // Terminal selection is discrete. Project the text immediately
                // below its owner without exposing a second focus target.
                if props["open"] == true && props["disabled"] != true {
                    if let Some(text) = mikui_core::components::hover_card::content(tree, *child_id)
                    {
                        let body = clamp_line_width(sanitize_cell_text(text), stats.term_width);
                        layout.push(dim_if_transparent(Line::Body(body), opacity));
                        layout.push(Line::Spacer);
                    }
                }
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
            NodeKind::Custom { type_name, props } if type_name == "progress" => {
                layout.push(progress::line(node, props, stats.term_width, opacity));
            }
            NodeKind::Custom { type_name, props } if type_name == "skeleton" => {
                push_skeleton_line(props, layout, opacity);
            }
            // A stable text status works with blocking input and retained output.
            // Spend the available columns on the name before adding decoration.
            NodeKind::Custom { type_name, .. }
                if type_name == mikui_core::components::Spinner::TYPE_NAME =>
            {
                let name = mikui_runtime::access_semantics(node).name;
                let text = sanitize_cell_text(
                    name.as_deref()
                        .unwrap_or(mikui_core::components::Spinner::DEFAULT_LABEL),
                );
                let columns = crate::terminal_text::column_width(&text);
                let text = if columns > stats.term_width {
                    crate::terminal_text::fit_to_columns(&text, stats.term_width)
                } else if columns + 3 <= stats.term_width {
                    format!("{text}...")
                } else {
                    text
                };
                layout.push(row_style.apply(Line::Body(text)));
            }
            NodeKind::Custom { type_name, props } if type_name == "breadcrumb" => {
                push_breadcrumb_line(props, layout, selectables, opacity, area_id, *child_id);
            }
            NodeKind::Custom { type_name, props } if type_name == "radio_group" => {
                let index = selectables.len();
                selectables.push(Selectable::RadioGroup(ConsoleRadioGroup {
                    node: *child_id,
                    options: props
                        .get("options")
                        .and_then(|v| serde_json::from_value(v.clone()).ok())
                        .unwrap_or_default(),
                    selected: props
                        .get("selected")
                        .and_then(|v| v.as_u64())
                        .map(|v| v as usize),
                    disabled: props
                        .get("disabled")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                    dimmed: opacity < 1.0,
                    scroll_area: area_id,
                }));
                layout.push(Line::RadioGroup(index));
            }
            NodeKind::Custom { type_name, props } if type_name == "tabs" => {
                let index = selectables.len();
                selectables.push(Selectable::Tabs(ConsoleTabs {
                    node: *child_id,
                    labels: props
                        .get("labels")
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
                layout.push(Line::Tabs(index));
            }
            NodeKind::Custom { type_name, props }
                if type_name == mikui_core::components::combobox::TYPE_NAME =>
            {
                if let Some(field) = ConsoleCombobox::read(*child_id, props, opacity < 1.0, area_id)
                {
                    layout.push(Line::Combobox(selectables.len()));
                    selectables.push(Selectable::Combobox(field));
                }
            }
            NodeKind::Custom { type_name, props } if type_name == "select" => {
                use mikui_core::components::select::{self, Row};
                // Both kinds a view builds open here and show their rows. Only
                // the native one gives up its row while disabled.
                let opens = select::is_native(props) || select::is_list(props);
                if select::is_native(props) && props["disabled"] == true {
                    layout.push(Line::Muted(format!(
                        "  {} (disabled)",
                        select::trigger_label(props)
                    )));
                    continue;
                }
                let index = selectables.len();
                let mut options: Vec<String> =
                    serde_json::from_value(props["options"].clone()).unwrap_or_default();
                let selected = select::selected_index(props).unwrap_or_else(|| {
                    // The prompt is display-only, outside the real option indices.
                    options.push(select::trigger_label(props).to_owned());
                    options.len() - 1
                });
                selectables.push(Selectable::Select(ConsoleSelect {
                    node: *child_id,
                    options,
                    selected,
                    disabled: props["disabled"] == true,
                    dimmed: opacity < 1.0,
                    scroll_area: area_id,
                }));
                layout.push(Line::Select(index));
                if opens && props["open"] == true {
                    for row in select::rows(props) {
                        layout.push(match row {
                            Row::Group(label) => Line::Heading(format!("  {label}")),
                            Row::Option {
                                disabled: true,
                                label,
                                ..
                            } => Line::Muted(format!("    {label} (disabled)")),
                            Row::Option { index, label, .. } => {
                                let cursor = if props["highlighted"] == index {
                                    ">"
                                } else {
                                    " "
                                };
                                let mark = if index == selected { " *" } else { "" };
                                Line::Body(format!("  {cursor} {label}{mark}"))
                            }
                        });
                    }
                }
            }
            NodeKind::Custom { type_name, props } if type_name == "textarea" => {
                let index = selectables.len();
                let rows = props.get("rows").and_then(|v| v.as_u64()).unwrap_or(3) as u32;
                selectables.push(Selectable::Textarea(ConsoleTextarea {
                    node: *child_id,
                    value: props
                        .get("value")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    caret: props.get("caret").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
                    rows,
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
                for row in 0..rows {
                    layout.push(Line::Textarea(index, row));
                }
            }
            // #274: a `Table` consumes its entire subtree itself — see
            // `push_table_lines`. Its `TableSection`/`TableRow`/`TableCell`
            // descendants never reach `walk_children` on their own (they
            // only exist as a `Table`'s children, never a bare tree root),
            // so they fall through to the generic `Custom`-style "recurse
            // into children" arm below if that invariant is ever broken —
            // never silently dropped.
            //
            // Review round 2: `opacity` (this ancestor chain's accumulated
            // `#267` opacity, same value every other arm here passes to
            // `dim_if_transparent`) must reach `push_table_lines` too — an
            // earlier cut dropped it on the floor, so a `Table` under a
            // faded ancestor rendered at full brightness while every
            // sibling around it dimmed.
            // A table prints its own caption.
            NodeKind::TableCaption(_) => {}
            NodeKind::Table(_) => {
                push_table_lines(tree, *child_id, node, layout, stats.term_width, opacity);
            }
            NodeKind::Root
            | NodeKind::Custom { .. }
            | NodeKind::TableSection(_)
            | NodeKind::TableRow(_)
            | NodeKind::TableCell(_) => {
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
                    paging,
                    area,
                    stats,
                    row_style,
                );
            }
        }
        if matches!(part, Some(FieldSlot::Label | FieldSlot::Control)) {
            pair_end = layout.len();
        }
    }
    pair_end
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
/// The scratch walk passes [`Paging::InArea`] (#337 round 2): a plain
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
///
/// A windowed area nested here is the exception: it can only render a page.
/// The enclosing pages are cut from the content holding that page.
#[allow(clippy::too_many_arguments)] // #345 review follow-up added `area_id`; every argument is load-bearing walk state, same escape hatch as `walk_children`/`mikui_graphics::walker::render_view`.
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
    ancestor_style: RowStyle,
) {
    let mut content = Vec::new();
    let mut scoped_selectables = Vec::new();
    let first_nested = stats.total_pages_per_area.len();
    walk_children(
        tree,
        children,
        &mut content,
        &mut scoped_selectables,
        Paging::InArea(scroll),
        Some((area_id, scroll.page_lines.max(1))),
        stats,
        ancestor_style,
    );

    let page_lines = scroll.page_lines.max(1);
    let total_lines = content.len();
    let total_pages = total_lines.div_ceil(page_lines).max(1);

    let mut page = scroll.page_for(area_id).min(total_pages - 1);
    // The projected rows are still unpaged here, so a focus target can
    // select its own page before we discard the other pages' controls.
    if let Some(index) = stats.resize_focus.and_then(|focus| {
        scoped_selectables.iter().position(|control| match control {
            Selectable::ResizeHandle(handle) => handle.node == focus,
            Selectable::Chart { node, .. } => *node == focus,
            Selectable::Button(button) => {
                button.node == focus && mikui_core::components::overlay::routed(tree, focus)
            }
            _ => false,
        })
    }) {
        let focused_page = content
            .iter()
            .enumerate()
            .filter_map(|(row, line)| {
                let readout =
                    matches!(line, Line::Chart { index: chart, color: Some(_), .. } if *chart == index);
                (readout || line.has_divider(index) || line.any_control(|control| control == index))
                    .then_some(row / page_lines)
            })
            .min_by_key(|candidate| candidate.abs_diff(page));
        if let Some(focused_page) = focused_page {
            page = focused_page;
            stats.resize_focus_page = Some((area_id, page));
        }
    }
    let start = page * page_lines;
    let end = start.saturating_add(page_lines).min(total_lines);
    stats.record_scroll_area(area_id, total_pages, total_lines, end - start);
    if total_pages > 1 {
        // Tree order: this area before the ones nested in it.
        stats.total_pages_per_area[first_nested..].rotate_right(1);
    }

    let mut visible: Vec<_> = content.into_iter().skip(start).take(end - start).collect();
    remap_lines(&mut visible, &scoped_selectables, selectables);
    layout.extend(visible);
    layout.push(dim_if_transparent(
        Line::ScrollIndicator {
            page: page + 1,
            total_pages,
            area: area_id,
        },
        ancestor_style.opacity,
    ));
}

/// Keep only controls referenced by visible rows, preserving their logical
/// order and mapping each identity once even if it paints multiple rows.
fn remap_lines(lines: &mut [Line], scoped: &[Selectable], selectables: &mut Vec<Selectable>) {
    let mut indices = vec![None; scoped.len()];
    for line in &mut *lines {
        line.remap_indices(&mut |index| {
            indices[index] = Some(0);
            index
        });
    }
    for (local, mapped) in indices.iter_mut().enumerate() {
        if mapped.is_some() {
            *mapped = Some(selectables.len());
            selectables.push(scoped[local].clone());
        }
    }
    for line in lines {
        line.remap_indices(&mut |index| indices[index].expect("visible row was indexed"));
    }
}

/// A page can still overflow when its minimum one row exceeds the viewport.
/// Drop clipped split rows and keep only their controls that paint on a visible row.
pub(crate) fn clip_resize_rows(
    layout: &mut Vec<Line>,
    selectables: &mut Vec<Selectable>,
    content_rows: usize,
) {
    let Some(overflow) = layout.get(content_rows..) else {
        return;
    };
    if !overflow
        .iter()
        .any(|line| matches!(line, Line::ResizeRow(_)))
    {
        return;
    }

    let mut row = 0;
    layout.retain(|line| {
        let visible = row < content_rows || !matches!(line, Line::ResizeRow(_));
        row += 1;
        visible
    });
    remap_lines(layout, &std::mem::take(selectables), selectables);
}

impl Line {
    fn has_divider(&self, index: usize) -> bool {
        matches!(self, Self::ResizeRow(row) if row.has_divider(index))
    }

    pub(crate) fn any_control(&self, matches: impl Fn(usize) -> bool) -> bool {
        match self {
            Self::ButtonGroup(items) => items.iter().flatten().copied().any(matches),
            _ => self.control_index().is_some_and(matches),
        }
    }

    /// Buttons in a group share one direction. Keep their logical order for
    /// focus and mirror both painting and panel presses around the same axis.
    pub(crate) fn buttons_rtl(&self, tree: &AppTree, controls: &[Selectable]) -> bool {
        let index = match self {
            Self::Button(i) => Some(i),
            Self::ButtonGroup(items) => items.iter().flatten().next(),
            _ => None,
        };
        matches!(index.and_then(|i| controls.get(*i)), Some(Selectable::Button(button))
            if tree.direction(button.node) == mikui_runtime::Direction::Rtl)
    }

    /// Resolve a panel press within the same spans used to join button rows.
    pub(crate) fn control_at(&self, column: usize, controls: &[Selectable]) -> Option<usize> {
        let Self::ButtonGroup(items) = self else {
            let index = self.control_index()?;
            if matches!(self, Self::Button(_))
                && !(4..4 + button_width(&controls[index])).contains(&column)
            {
                return None;
            }
            return Some(index);
        };
        let mut offset = column.checked_sub(4)?;
        for &item in items {
            let width = item.map_or(1, |i| button_width(&controls[i]));
            if offset < width {
                return item;
            }
            offset -= width;
        }
        None
    }

    fn control_index(&self) -> Option<usize> {
        match self {
            Self::Button(i)
            | Self::Combobox(i)
            | Self::TextField(i)
            | Self::Checkbox(i)
            | Self::Toggle(i)
            | Self::Textarea(i, _)
            | Self::InputOtp(i)
            | Self::Select(i)
            | Self::RadioGroup(i)
            | Self::SegmentedSelect(i)
            | Self::Slider(i)
            | Self::Tabs(i)
            | Self::DisclosureTrigger(i)
            | Self::AlertDialogTrigger(i)
            | Self::ContextMenuTrigger(i)
            | Self::CommandQuery(i)
            | Self::MenuListItem(i)
            | Self::HoverCardTrigger(i) => Some(*i),
            Self::Menubar { index, .. } => *index,
            _ => None,
        }
    }

    fn remap_indices(&mut self, remap: &mut impl FnMut(usize) -> usize) {
        let index = match self {
            Self::Button(i)
            | Self::Menubar { index: Some(i), .. }
            | Self::MenuListItem(i)
            | Self::TextField(i)
            | Self::Toggle(i)
            | Self::Checkbox(i)
            | Self::Chart { index: i, .. }
            | Self::Slider(i)
            | Self::SegmentedSelect(i)
            | Self::InputOtp(i)
            | Self::CommandQuery(i)
            | Self::ContextMenuTrigger(i)
            | Self::HoverCardTrigger(i)
            | Self::AlertDialogTrigger(i)
            | Self::DisclosureTrigger(i)
            | Self::RadioGroup(i)
            | Self::Tabs(i)
            | Self::Combobox(i)
            | Self::Select(i)
            | Self::Textarea(i, _) => i,
            Self::ButtonGroup(items) => {
                for index in items.iter_mut().flatten() {
                    *index = remap(*index);
                }
                return;
            }
            Self::ResizeRow(row) => {
                row.remap(remap);
                return;
            }
            _ => return,
        };
        *index = remap(*index);
    }
}

fn button_width(button: &Selectable) -> usize {
    crate::terminal_text::column_width(button.label()) + 4 // "[ label ]"
}

/// Keep the usual stacked Button lines when a narrow terminal would
/// otherwise clip a focusable control. Preserve the ordinary selectables.
fn join_buttons(layout: &mut Vec<Line>, start: usize, selectables: &[Selectable], width: usize) {
    let mut items = Vec::new();
    let mut columns = 4; // Button row indent
    for line in &layout[start..] {
        let line = match line {
            Line::Dimmed(inner) => inner.as_ref(),
            other => other,
        };
        match line {
            Line::Button(i) => {
                columns += button_width(&selectables[*i]);
                items.push(Some(*i));
            }
            Line::Separator => {
                columns += 1;
                items.push(None);
            }
            _ => return,
        }
    }
    if columns <= width.saturating_sub(usize::from(crate::renderer::RESERVED_COLUMNS))
        && items.len() > 1
    {
        layout.truncate(start);
        layout.push(Line::ButtonGroup(items));
    }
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
        if mikui_core::components::menu_list::item_is_disabled(props, local_index) {
            layout.push(Line::Muted(label));
            continue;
        }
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

/// Separates adjacent column cells in a formatted `Table` row — a plain
/// 3-column-wide box-drawing gap, the console's own native primitive for
/// the border `mikui-graphics`/`mikui-web` paint between cells.
const TABLE_COLUMN_SEPARATOR: &str = " │ ";

/// Flatten a `Table` node (#274) into width-fitted `Line::Table*Row`/
/// `Line::TableRule` rows.
///
/// `mikui-layout`'s px-based box budget never reaches the console backend
/// at all (it has no nested-box model to lay out in the first place — see
/// this module's own doc), so column widths here are computed entirely
/// from scratch, against the real terminal character width, rather than
/// reusing any `mikui-layout` result — unlike `mikui-graphics`/`mikui-web`,
/// which both read a `Table`'s already-negotiated column widths straight
/// out of `mikui_layout::flex::layout_table` (#274 review round 3; see
/// `mikui-core`'s `Table` doc comment). Column *alignment* across header/
/// body/footer rows here comes from negotiating every row's widths
/// together, once, before any row is formatted (the loop below) — the
/// terminal-native analogue of what `layout_table` now also does for the
/// px-based backends, not a discipline this module can delegate to an
/// author-applied `w-*`/`flex-1` class the way the console has no
/// equivalent token scale for in the first place.
fn push_table_lines(
    tree: &AppTree,
    table_id: NodeId,
    table_node: &mikui_runtime::Node,
    layout: &mut Vec<Line>,
    term_width: usize,
    opacity: f32,
) {
    struct Section {
        kind: TableSectionKind,
        rows: Vec<Vec<NodeId>>,
    }

    // #274 review round 9: `walk_tree`'s legacy, width-unaware callers
    // degrade `term_width` to `usize::MAX` (see this module's doc on
    // `walk_tree` itself) — a real sentinel for "no terminal width is
    // known," not a real pixel budget. Using it as one anyway (as this
    // function used to) handed F1's grow distribution an effectively
    // infinite budget for any `flex-1` cell to fill; converting that
    // back to columns and summing two or more of them overflowed `usize`
    // and panicked. `viewport_width_px` only ever needs to be *some*
    // finite, plausible value here — it drives breakpoint (`hidden md:*`)
    // and viewport-relative width-class resolution below, not a real
    // render budget — so an unknown terminal width falls back to a
    // conservative assumed one (80 columns, this crate's own
    // documentation's and tests' usual example terminal) instead of
    // `term_width` itself.
    const FALLBACK_TERM_WIDTH_COLUMNS: f32 = 80.0;
    let has_known_width = term_width != usize::MAX;
    // #274 review round 8: `mikui_layout::table_column_widths` (below)
    // only ever negotiates *visible* columns — a `hidden`/responsive
    // `sm:hidden`/`md:table-cell` section/row/cell, resolved against
    // this same `viewport_width_px`, is excluded the same way `mikui-
    // layout`'s own `visible_children` excludes it everywhere else in
    // the tree. This loop must apply the exact same filter at every
    // level, or a hidden cell counted here but not there desyncs this
    // function's own per-row cell index from F1's per-column widths —
    // `widths.resize(column_count, 0)` below would silently paper over
    // the mismatch rather than catch it. Console has no other `hidden`/
    // breakpoint handling anywhere else in this crate — every non-
    // `Table` node is flattened unconditionally — so a `hidden md:*`
    // column is the one way a `Table`'s own rendering can differ by
    // viewport at all on this backend, and `viewport_width_px` (derived
    // from the real terminal width via the same `COLUMN_PX` scale
    // everything else in this function uses) is usually well below a
    // typical `sm`/`md` breakpoint's own pixel threshold — an 80-column
    // terminal is 640px here, narrower than most.
    let viewport_width_px = if has_known_width {
        term_width as f32 * crate::measure::COLUMN_PX
    } else {
        FALLBACK_TERM_WIDTH_COLUMNS * crate::measure::COLUMN_PX
    };
    let is_visible = |id: NodeId| {
        tree.get(id)
            .is_some_and(|n| !n.resolved.at_viewport(viewport_width_px).hidden)
    };

    let caption = table_node.children.iter().copied().find(|&id| {
        is_visible(id)
            && tree
                .get(id)
                .is_some_and(|n| matches!(n.kind, NodeKind::TableCaption(_)))
    });

    let mut sections = Vec::new();
    for &section_id in &table_node.children {
        if !is_visible(section_id) {
            continue;
        }
        let Some(section_node) = tree.get(section_id) else {
            continue;
        };
        let NodeKind::TableSection(props) = &section_node.kind else {
            continue;
        };
        let mut rows = Vec::new();
        for &row_id in &section_node.children {
            if !is_visible(row_id) {
                continue;
            }
            let Some(row_node) = tree.get(row_id) else {
                continue;
            };
            if !matches!(row_node.kind, NodeKind::TableRow(_)) {
                continue;
            }
            let cells = row_node
                .children
                .iter()
                .copied()
                .filter(|&cell_id| is_visible(cell_id))
                .collect();
            rows.push(cells);
        }
        sections.push(Section {
            kind: props.kind,
            rows,
        });
    }

    let column_count = sections
        .iter()
        .flat_map(|s| s.rows.iter())
        .filter_map(|row| table_row_columns(tree, row).last())
        .map(|(_, first, span)| first + span)
        .max()
        .unwrap_or(0);
    if column_count == 0 && caption.is_none() {
        return;
    }

    let sep_width = display_width(TABLE_COLUMN_SEPARATOR);
    let total_sep_width = sep_width * column_count.saturating_sub(1);
    // #274 review round 8: "Route column width distribution for ALL
    // backends through the shared layout engine (F1) so Web, Console and
    // WGPU agree" — this used to be an independent from-scratch
    // negotiation (widest-content-per-column, then shrink the widest
    // column one unit at a time); it now starts from `mikui_layout::
    // table_column_widths`, the exact same column-width algorithm
    // `mikui-graphics` gets for free out of `compute_layout`'s own `layout_
    // table` arm, with `ConsoleMeasure` standing in for a real
    // glyph-shaping measurer and `COLUMN_PX` as the pixels-per-terminal-
    // column unit (see `crate::measure`'s own doc for why both exist and
    // the chosen scale). The separator's own fixed width is reserved up
    // front, outside F1's own budget, the same way it always was — F1
    // only ever sees the space left over for actual cell content, so a
    // `gap-*` class (if any) on top of that reserves a little more than
    // strictly necessary rather than ever double-spending the
    // separator's own space.
    let available_columns = term_width.saturating_sub(total_sep_width);
    let available_px = available_columns as f32 * crate::measure::COLUMN_PX;
    // #274 review round 9: `table_column_widths` expects `available_width`
    // to already be this table's own *resolved* outer box width — the
    // same way an ancestor flex container would have decided it for any
    // other child, honoring the table's own `w-*`/`max-w-*` class first.
    // This function used to hand it `available_px` (the terminal's own
    // ambient budget after reserving separator space) directly, which is
    // only correct for a `Table` with no explicit width class of its own;
    // a `w-20` table on an 80-column terminal negotiated its columns
    // against the full 80 columns instead of 20. `table_outer_width`
    // resolves the table's own box width first — against `available_px`
    // when a real terminal width is known, or this table's own intrinsic
    // (shrink-to-fit) width when it isn't (`walk_tree`'s degraded path;
    // see this function's own `has_known_width`/`FALLBACK_TERM_WIDTH_
    // COLUMNS` doc above) — so a `flex-1` cell there grows to fill its
    // own content-sized box, never an unconstrained one.
    let box_width = mikui_layout::table_outer_width(
        tree,
        &crate::measure::ConsoleMeasure,
        viewport_width_px,
        table_id,
        has_known_width.then_some(available_px),
    );
    let plan_widths = mikui_layout::table_column_widths(
        tree,
        &crate::measure::ConsoleMeasure,
        viewport_width_px,
        table_id,
        box_width,
    );
    // #274 review round 8 adversarial follow-up: an earlier version of
    // this fix took the max of F1's own result against `cell_display_
    // text`'s flattened content width, meaning any cell whose flattened
    // text was wider than F1's negotiated column (true of *any* `max-w-*`
    // cell with enough content, not just the `Image`/multi-child cases
    // the floor was meant to cover) silently widened straight past the
    // ceiling F1 just computed — reintroducing the exact "Console
    // computes its own widths" finding this whole round exists to fix,
    // just for content-driven columns instead of class-driven ones.
    // `measure_image` (on `ConsoleMeasure`) and `fit_to_width`'s own
    // truncation (for a multi-child cell whose flattened, space-joined
    // text is wider than F1's own per-child-direction sizing — a
    // legitimate, recorded console-only difference, not a bug: no
    // floor is needed, since it degrades the same way any other
    // too-narrow cell already does) replace the floor at its actual
    // source instead. `floor()`, not `round()`, converting back to
    // columns: rounding up could nudge a column one column past its
    // real F1 budget, right back into the shrink backstop below for no
    // reason.
    let mut widths: Vec<usize> = plan_widths
        .iter()
        .map(|&w| (w / crate::measure::COLUMN_PX).floor().max(0.0) as usize)
        .collect();
    widths.resize(column_count, 0);

    // F1's own budget negotiation already keeps every column within
    // `available_columns`'s worth of space, modulo float-rounding slop —
    // this loop is now just a backstop for that slop (and for the rare
    // case `table_column_widths` returns fewer columns than this
    // function's own `sections` walk found — see its own doc on
    // `visible_children` filtering), not the primary algorithm it used to
    // be. Same "degrade sensibly rather than overflow" bar issue #274's
    // AC #3 sets either way.
    let mut total: usize = widths.iter().sum();
    while total > available_columns {
        let Some((widest, _)) = widths.iter().enumerate().max_by_key(|&(_, w)| *w) else {
            break;
        };
        if widths[widest] == 0 {
            break;
        }
        widths[widest] -= 1;
        total -= 1;
    }
    // `total_sep_width` alone can still exceed `term_width` (more columns
    // than the terminal has room for even empty cells) — the per-column
    // shrink loop above can't claw that back (it only shrinks cell
    // content, never the fixed separators). This final whole-line clamp is
    // the backstop that keeps the "never overflow the terminal" guarantee
    // (AC #3) even in that degenerate case, at the cost of an uglier
    // mid-separator truncation rather than a clean per-cell one.
    let row_width = (total + total_sep_width).min(term_width);

    // Rows without a visible cell print no line, even under a caption.
    for section in sections.iter().filter(|_| column_count > 0) {
        for row in &section.rows {
            // A cell over several columns takes theirs and the separators
            // between them.
            let mut cells = Vec::with_capacity(row.len());
            let mut taken = Vec::with_capacity(widths.len());
            for (id, first, span) in table_row_columns(tree, row) {
                let width =
                    widths[first..first + span].iter().sum::<usize>() + sep_width * (span - 1);
                cells.push(table_cell_text(tree, id, viewport_width_px, width));
                taken.push(width);
            }
            let used = table_row_columns(tree, row)
                .last()
                .map_or(0, |(_, first, span)| first + span);
            taken.extend_from_slice(&widths[used..]);
            let formatted = clamp_line_width(format_table_row(&cells, &taken), term_width);
            let line = match section.kind {
                TableSectionKind::Header => Line::TableHeaderRow(formatted),
                TableSectionKind::Footer => Line::TableFooterRow(formatted),
                // `Body`, plus any future `#[non_exhaustive]` section kind
                // (cross-crate) — degrades to a plain row, the least
                // surprising default.
                _ => Line::TableRow(formatted),
            };
            // Review round 2: every other content-bearing `Line` this
            // module pushes goes through `dim_if_transparent` — a `Table`
            // skipped it entirely, so it stayed fully bright under a faded
            // ancestor while every sibling around it dimmed.
            layout.push(dim_if_transparent(line, opacity));
        }
        if section.kind == TableSectionKind::Header && !section.rows.is_empty() {
            layout.push(dim_if_transparent(
                Line::TableRule("─".repeat(row_width)),
                opacity,
            ));
        }
    }
    if let Some(caption) = caption {
        // Without columns, the table is as wide as its box.
        let width = if column_count > 0 {
            row_width
        } else {
            ((box_width / crate::measure::COLUMN_PX) as usize).min(term_width)
        };
        let text = sanitize_cell_text(&cell_display_text(tree, caption, &|_| width));
        let before = layout.len();
        for part in wrap_to_columns(&text, width) {
            let pad = " ".repeat(width.saturating_sub(column_width(part)) / 2);
            layout.push(dim_if_transparent(
                Line::Muted(format!("{pad}{part}")),
                opacity,
            ));
        }
        if column_count == 0 && layout.len() == before {
            return;
        }
    }
    layout.push(Line::Spacer);
}

/// Replace every control character (`\n`, `\t`, a bare `\r`, …) in a
/// flattened cell string with a plain space (#274 review round 3).
/// `push_table_lines`'s own width accounting (`display_width`,
/// `fit_to_width`'s column-counting truncation) only holds if every cell
/// is genuinely one printable line — a `"first\nsecond"` cell's embedded
/// newline reached the terminal as a literal cursor move when printed,
/// so the row's own accounted width (`natural = display_width`, which
/// still only sees "first" up to the control byte visually) no longer
/// matched what the terminal actually did with it, corrupting every row
/// printed after it. A space, not an empty string, keeps the two halves
/// from fusing into one unreadable word.
///
/// Takes `&str` (#274 review round 8), not an owned `String`, so
/// `ConsoleMeasure::measure_text` can sanitize a `Text` node's raw
/// content the exact same way before measuring it — unsanitized, a
/// `"first\nsecond"` cell measured 2 columns narrower than its actually-
/// printed `"first second"` (the embedded `\n` has no display width of
/// its own, unlike the single visible space it becomes once
/// sanitized), silently truncating text `push_table_lines`'s own
/// negotiated column had genuine room for.
pub(crate) fn sanitize_cell_text(s: &str) -> String {
    if s.chars().any(|c| c.is_control()) {
        s.chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect()
    } else {
        s.to_string()
    }
}

/// The node whose conversation slot formats an icon's row: the icon itself, or
/// the attachment media tile it is the child of.
fn conversation_icon_slot<'a>(
    tree: &'a AppTree,
    node: &'a mikui_runtime::Node,
) -> Option<&'a mikui_runtime::Node> {
    if node.class.conversation().is_some() {
        return Some(node);
    }
    let parent = node.parent.and_then(|id| tree.get(id))?;
    matches!(
        parent.class.conversation(),
        Some(mikui_runtime::conversation::ConversationSlot::AttachmentMedia { image: false })
    )
    .then_some(parent)
}

/// The row style an icon draws with: the surrounding text colour, or its role.
fn icon_row_style(icon: &mikui_runtime::IconProps, row_style: RowStyle) -> RowStyle {
    match icon.color {
        mikui_runtime::IconColor::Text => row_style,
        mikui_runtime::IconColor::Role(role) => RowStyle {
            foreground: Some(role),
            ..row_style
        },
    }
}

/// The text an `Icon` element's fallback glyph occupies: one cell, or two for a
/// wide character; a control character shows as a space like any cell text.
pub(crate) fn icon_glyph(fallback: char) -> String {
    sanitize_cell_text(&fallback.to_string())
}

// Both Avatar paths occupy a single printable row, even in a narrow terminal.
fn alternative_text(text: &str, columns: usize, style: RowStyle) -> String {
    let text = sanitize_cell_text(text);
    style.align_start(clip_to_columns(&text, columns), columns)
}

/// Truncate `s` to at most `max_width` display columns, leaving it
/// untouched if it already fits — the final backstop `push_table_lines`
/// applies to a fully-formatted row/rule string, see its own comment.
fn clamp_line_width(s: String, max_width: usize) -> String {
    if display_width(s.as_str()) <= max_width {
        s
    } else {
        fit_to_width(&s, max_width)
    }
}

/// Render one row's cells, each padded/truncated to its negotiated column
/// width, joined by [`TABLE_COLUMN_SEPARATOR`].
fn format_table_row(cells: &[String], widths: &[usize]) -> String {
    widths
        .iter()
        .enumerate()
        .map(|(i, &width)| fit_to_width(cells.get(i).map(String::as_str).unwrap_or(""), width))
        .collect::<Vec<_>>()
        .join(TABLE_COLUMN_SEPARATOR)
}

// Shared layout accounts for ancestor width, padding, max-width and shrink.
// Use 8x16 logical-pixel cells and a finite fallback for unknown viewports.
fn ratio_size(tree: &AppTree, id: NodeId, width: usize) -> Option<(usize, usize)> {
    use crate::measure::{ConsoleMeasure, COLUMN_PX};
    let width = if matches!(width, 0 | usize::MAX) {
        80
    } else {
        width
    };
    let rect = mikui_layout::compute_layout(
        tree,
        mikui_layout::Size::new(width as f32 * COLUMN_PX, 0.0),
        &ConsoleMeasure,
    )
    .get(id)?;
    Some((
        (rect.size.width / COLUMN_PX).floor() as usize,
        (rect.size.height / (COLUMN_PX * 2.0)).ceil() as usize,
    ))
}

// Textual lines can fit the ratio frame without changing control identity.
fn fit_ratio_line(line: &mut Line, width: usize) {
    match line {
        Line::Heading(text) | Line::Body(text) | Line::Muted(text) => {
            *text = fit_to_width(text, width);
        }
        Line::Dimmed(inner) | Line::Colored { line: inner, .. } => fit_ratio_line(inner, width),
        _ => {}
    }
}

// A wider row can grow the column past this cell's own bounds. Only
// materialize the local layout for cells that actually paint alternatives.
fn table_cell_text(tree: &AppTree, cell: NodeId, viewport: f32, columns: usize) -> String {
    use crate::measure::{ConsoleMeasure, COLUMN_PX};

    let layout = std::cell::LazyCell::new(|| {
        mikui_layout::flex::table_cell_layout(
            tree,
            &ConsoleMeasure,
            viewport,
            cell,
            columns as f32 * COLUMN_PX,
        )
    });
    let local_width = |id| {
        // An explicitly sized wrapper can itself overflow a capped cell.
        // Limit the leaf to every enclosing box up to the cell.
        let width = std::iter::successors(Some(id), |&id| tree.get(id)?.parent)
            .map_while(|id| layout.get(id).map(|rect| rect.size.width))
            .reduce(f32::min)
            .unwrap_or_default();
        let width = layout
            .text_content_width_px(id)
            .map_or(width, |w| w.min(width));
        (width / COLUMN_PX).floor() as usize
    };
    sanitize_cell_text(&cell_display_text(tree, cell, &local_width))
}

fn slider_root(tree: &AppTree, id: NodeId) -> Option<slider::SliderReading> {
    let reading = slider::read(tree, id)?;
    let control = tree.get(*reading.thumbs.first()?)?.parent?;
    (tree.get(control)?.parent == Some(id)).then_some(reading)
}

/// The text that stands for a `Slider`'s parts in a table cell.
pub(crate) fn slider_text(tree: &AppTree, id: NodeId) -> Option<String> {
    let reading = slider_root(tree, id)?;
    let text = |&value| crate::high_level::slider_plain_text(reading.min, reading.max, value);
    Some(
        reading
            .values
            .iter()
            .map(text)
            .collect::<Vec<_>>()
            .join(" "),
    )
}

/// The name of a thumb that shares its slider with others.
pub(crate) fn thumb_name(tree: &AppTree, id: NodeId) -> Option<&str> {
    let reading = slider::read(tree, id)?;
    (reading.thumbs.len() > 1)
        .then(|| mikui_runtime::explicit_accessible_name(tree, id))
        .flatten()
}

/// Flatten an arbitrary `TableCell` subtree into one display string (#274)
/// — a `Table`'s acceptance criterion is "cell content as arbitrary child
/// nodes, not just strings" (issue #274). Console formats a single string
/// per cell after negotiating column widths. Interactive
/// content (a `Button`/`TextField`) degrades to static bracketed/plain text
/// here — this is a deliberate console-only simplification: the terminal's
/// flat `Line`/`Selectable` model has no concept of a *nested* interactive
/// region inside a single table cell, so a cell-level `Button` can't become
/// its own navigable row without breaking "one row per `Line`". Issue
/// #274's showcase/parity fixtures therefore use text-only cell content.
///
/// Review round 2: a `"badge"` `NodeKind::Custom` node (#580, e.g. a
/// status pill — the natural thing to put in a table cell) stores its text
/// in the `label` *prop*, not a `Text` child the generic fallback arm
/// below can recurse into — `TableCell::new().child(Badge::new("Active"))`
/// silently rendered an empty cell before this. Reuses the same
/// `props.get("label")` extraction `push_badge_line` already does, so a
/// badge inside a table cell reads the same text it would as a bare
/// sibling.
///
/// Review round 3: the same gap existed for `Toggle`/`Slider`/
/// `SegmentedSelect` (each stores its state in `props` too) and `Image`
/// (not text-shaped at all) — a row with a checked toggle, a slider, and
/// an image all rendered as blank cells. Each now reuses the exact plain-
/// text representation its own standalone `Line` rendering already shows
/// (`crate::high_level`'s `*_plain_text` helpers for the three `Custom`
/// kinds and the alternative or `[image WxH]` stub for `Image`),
/// so a cell's fallback can't drift from what that same
/// component renders as a bare sibling. `Button`/`TextField` above are
/// still the one deliberate exception: a cell-level `Button` can't become
/// its own navigable row without breaking "one row per `Line`" (see this
/// function's own opening paragraph), so those two keep their simpler
/// bracketed/plain-value degradation instead.
fn cell_display_text(
    tree: &AppTree,
    node_id: NodeId,
    local_width: &impl Fn(NodeId) -> usize,
) -> String {
    if let Some(text) = slider_text(tree, node_id) {
        return text;
    }
    let Some(node) = tree.get(node_id) else {
        return String::new();
    };
    // Shared by the generic catch-all arm and `Custom`'s own fallback
    // (any `type_name` `custom_node_plain_text` doesn't recognize) — a
    // plain closure rather than two copies of the same walk.
    let walk_children_text = || {
        node.children
            .iter()
            .map(|&child_id| cell_display_text(tree, child_id, local_width))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let alternative = |text: &str| clamp_line_width(sanitize_cell_text(text), local_width(node_id));
    match &node.kind {
        NodeKind::Text(t) if node.class.raw() == "avatar-fallback" => alternative(&t.content),
        NodeKind::Text(t) => t.content.clone(),
        NodeKind::Button(b) => format!("[{}]", b.label),
        NodeKind::TextField(f) => {
            if f.value.is_empty() {
                f.placeholder.clone()
            } else {
                f.display_value().into_owned()
            }
        }
        NodeKind::Custom { type_name, props } => {
            custom_node_plain_text(type_name, props).unwrap_or_else(walk_children_text)
        }
        NodeKind::Icon(icon) => icon_glyph(icon.fallback),
        NodeKind::Image(img) => img
            .alt
            .as_deref()
            .map(alternative)
            .unwrap_or_else(|| format!("[image {}x{}]", img.width, img.height)),
        _ => walk_children_text(),
    }
}

fn kbd_text(props: &serde_json::Value, mut columns: usize) -> Option<String> {
    use mikui_core::components::kbd;
    let mut keys = kbd::labels(props).peekable();
    keys.peek()?;
    let separator = sanitize_cell_text(&format!(" {} ", kbd::separator(props).unwrap_or("+")));
    let separator_width = column_width(&separator);
    let mut text = String::new();
    while let Some(key) = keys.next() {
        if !text.is_empty() {
            if columns <= separator_width {
                text.push('…');
                break;
            }
            text.push_str(&separator);
            columns -= separator_width;
        }
        let cap = sanitize_cell_text(&format!("[{key}]"));
        let width = column_width(&cap);
        // Keep caps whole, reserving room for an ellipsis if more keys follow.
        if width > columns || (width == columns && keys.peek().is_some()) {
            if columns > 0 {
                text.push('…');
            }
            break;
        }
        text.push_str(&cap);
        columns -= width;
    }
    Some(text)
}

/// The plain (unstyled) single-line text a `"badge"`/`"toggle"`/
/// `"slider"`/`"segmented_select"`/`"menu_list"` `NodeKind::Custom` node
/// renders as — `None` for any other `type_name`, so a caller can fall
/// through to its own generic handling instead (#274 review round 8).
/// Shared by [`cell_display_text`]'s own fallback (so a `Table` cell
/// containing one of these shows the same text its standalone `Line`
/// rendering already does — review round 3's original reasoning, now
/// generalized past just the three it started with) *and*
/// [`crate::measure::ConsoleMeasure::measure_custom`] (so the width
/// `mikui-layout`'s column negotiation measures a cell at and the text
/// `cell_display_text` actually prints for it can never drift apart —
/// the review round 8's `MenuList` finding was exactly this kind of
/// drift, just in the *renderer*, not the measurer; the same two-copies
/// risk applies the moment a second caller needs the same text).
pub(crate) fn custom_node_plain_text(type_name: &str, props: &serde_json::Value) -> Option<String> {
    match type_name {
        "kbd" | "kbd_group" => kbd_text(props, usize::MAX),
        "badge" => Some(
            props
                .get("label")
                .and_then(|v| v.as_str())
                .unwrap_or("badge")
                .to_string(),
        ),
        // #274 review round 3: a standalone `Toggle`/`Slider`/
        // `SegmentedSelect` node stores its state in `props`, not a
        // `Text` child — the generic fallback only ever walks children,
        // so a cell containing one of these rendered empty. Reuses the
        // exact plain-text formatting their own standalone `Line`
        // rendering already uses (`crate::high_level`'s `*_plain_text`
        // helpers), so this can't drift from what that component
        // renders as a bare sibling.
        "toggle_button" => Some(crate::high_level::toggle_plain_text(
            props["pressed"] == true,
            props["label"].as_str().unwrap_or_default(),
        )),
        "toggle" => Some(crate::high_level::toggle_plain_text(
            props
                .get("checked")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            props
                .get("label")
                .and_then(|v| v.as_str())
                .unwrap_or_default(),
        )),
        "chart" => mikui_core::components::chart::model(props).map(|m| m.data.tooltip(m.selected)),
        "progress" => Some(progress::plain_text(props, usize::MAX)),
        "slider" => Some(crate::high_level::slider_plain_text(
            props.get("min").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
            props.get("max").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32,
            props.get("value").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
        )),
        "segmented_select" => {
            let options: Vec<String> = props
                .get("options")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let selected = props.get("selected").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            Some(crate::high_level::segmented_select_plain_text(
                &options, selected,
            ))
        }
        // #274 review round 8: a `MenuList` stores its item labels in
        // `props` ("menu_list", written by `MenuList::lower_to_tree`),
        // not a `Text` child — same gap, same fix shape as the three
        // arms above (this was the review's own repro: a `MenuList`
        // with "Open"/"Save" items rendered as `TableRow("")`).
        "menu_list" => {
            let items: Vec<String> = props
                .get("items")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            Some(crate::high_level::menu_list_plain_text(&items))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::{
        Badge, BadgeVariant, Button, InputOtp, MenuList, Mikui, Separator, Text, TextField, View,
    };
    use mikui_core::headless::TextVariant;
    use std::cell::Cell;
    use std::rc::Rc;

    fn field_copy(lines: &[Line]) -> Vec<&str> {
        lines
            .iter()
            .filter_map(|line| match line {
                Line::Colored { line, .. } => match line.as_ref() {
                    Line::Body(text) => Some(text.as_str()),
                    _ => None,
                },
                _ => None,
            })
            .collect()
    }

    #[test]
    fn required_fields_say_so_on_the_label_and_optional_ones_do_not() {
        use mikui_core::components::Field;
        let app = Mikui::new()
            .child(Field::new("Name", TextField::new("")).required(true))
            .child(
                Field::new("Email", TextField::new(""))
                    .required(true)
                    .invalid(true),
            )
            .child(Field::new("Nick", TextField::new("")));
        let mut lines = Vec::new();
        let mut controls = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut lines,
            &mut controls,
            ScrollWindow::default(),
            40,
        );
        let copy = field_copy(&lines);
        assert!(copy.contains(&"Name (required)"), "{copy:?}");
        assert!(copy.contains(&"Email (required)"), "{copy:?}");
        assert!(copy.contains(&"Nick"), "{copy:?}");
        assert!(!copy.iter().any(|line| line.contains("Nick (")), "{copy:?}");
    }

    #[test]
    fn scoped_field_aligns_each_wrapped_line_without_moving_the_next_label() {
        use mikui_core::components::{DirectionProvider, Field};
        use mikui_runtime::Direction;
        let app = Mikui::new()
            .child(
                DirectionProvider::new().dir(Direction::Rtl).child(
                    Field::new("Name", TextField::new(""))
                        .description("Check the domain")
                        .errors(["Required"]),
                ),
            )
            .child(Field::new("Next", TextField::new("")));
        let mut lines = Vec::new();
        let mut controls = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut lines,
            &mut controls,
            ScrollWindow::default(),
            12,
        );
        assert_eq!(controls.len(), 2);
        let copy = field_copy(&lines);
        assert_eq!(
            copy,
            [
                "        Name",
                "   Check the",
                "      domain",
                "    Required",
                "Next"
            ]
        );
    }

    #[test]
    fn narrow_field_card_and_separator_fit_the_available_columns() {
        use mikui_core::components::{Card, Field, FieldGroup};
        let app = Mikui::new().child(
            Card::new().child(
                FieldGroup::new()
                    .child(Field::new("Name", TextField::new("")))
                    .separator(),
            ),
        );
        let mut lines = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut lines,
            &mut Vec::new(),
            ScrollWindow::default(),
            8,
        );
        assert_eq!(lines.first(), Some(&Line::Muted("┌──────┐".into())));
        assert!(lines.contains(&Line::Muted("────────".into())));
        assert_eq!(lines.last(), Some(&Line::Muted("└──────┘".into())));
    }

    #[test]
    fn fields_keep_one_stop_per_live_control_and_show_disabled_values() {
        use mikui_core::components::{Field, FieldGroup, FieldSet, RadioGroup, Select, Textarea};
        let group = || {
            FieldGroup::new()
                .child(Field::new("Bio", Textarea::new("About").rows(2)))
                .child(Field::new(
                    "Language",
                    Select::new().option("French").selected(0),
                ))
                .child(Field::new(
                    "Visibility",
                    RadioGroup::new().option("Private").selected(0),
                ))
        };
        let app = Mikui::new()
            .child(FieldSet::new("Read only", group()).disabled(true))
            .child(group());
        for width in [24, 80] {
            let mut rows = Vec::new();
            let mut stops = Vec::new();
            walk_tree_with_width(
                app.tree(),
                &mut rows,
                &mut stops,
                ScrollWindow::default(),
                width,
            );
            assert!(matches!(
                stops.as_slice(),
                [
                    Selectable::Textarea(_),
                    Selectable::Select(_),
                    Selectable::RadioGroup(_)
                ]
            ));
            for value in ["About", "French", "Private"] {
                assert!(rows.contains(&Line::Body(format!("[{value}] (disabled)"))));
            }
        }
    }

    #[test]
    fn field_pairs_move_together_and_oversized_content_remains_reachable() {
        use mikui_core::components::{Field, FieldGroup, ScrollArea, Textarea};
        let app = Mikui::new().child(
            ScrollArea::new().child(
                FieldGroup::new()
                    .title("Account")
                    .child(
                        Field::new("Name", TextField::new("Ada"))
                            .description("one\ntwo\nthree\nfour"),
                    )
                    .child(Field::new("Bio", Textarea::default().rows(4))),
            ),
        );
        let mut pages = Vec::new();
        let mut stops = Vec::new();
        for page in 0..10 {
            let mut rows = Vec::new();
            let mut controls = Vec::new();
            let stats = walk_tree_with_width(
                app.tree(),
                &mut rows,
                &mut controls,
                ScrollWindow {
                    page,
                    page_lines: 2,
                    ..Default::default()
                },
                36,
            );
            if page == 0 {
                assert!(controls.is_empty());
            }
            if page == 1 {
                assert!(matches!(controls.as_slice(), [Selectable::TextField(_)]));
                assert!(matches!(rows[1], Line::TextField(0)));
            }
            // Only one row remains after the description and spacer.
            if rows.contains(&Line::Textarea(0, 0)) {
                assert!(matches!(&rows[0], Line::Colored { line, .. }
                    if matches!(line.as_ref(), Line::Body(label) if label == "Bio")));
                assert!(matches!(controls.as_slice(), [Selectable::Textarea(_)]));
                assert!(matches!(rows[1], Line::Textarea(0, 0)));
            }
            rows.pop(); // page indicator
            pages.extend(rows);
            stops.extend(controls);
            if page + 1 == stats.max_total_pages {
                break;
            }
        }
        let mut full = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut full,
            &mut Vec::new(),
            ScrollWindow::default(),
            36,
        );
        full.pop();
        assert_eq!(
            pages
                .iter()
                .filter(|l| matches!(l, Line::Textarea(_, _)))
                .count(),
            4
        );
        assert!(stops.iter().any(|s| matches!(s, Selectable::Textarea(_))));
        // Ignore pagination padding and page-local selectable indices.
        for lines in [&mut pages, &mut full] {
            lines.retain(|l| !matches!(l, Line::Spacer));
            for line in lines {
                line.remap_indices(&mut |_| 0);
            }
        }
        assert_eq!(pages, full);
    }

    #[test]
    fn fields_wrap_help_before_pagination_and_skip_disabled_controls() {
        use mikui_core::components::{Checkbox, Field, FieldGroup, FieldSet};
        let app = Mikui::new().child(FieldSet::new(
            "Profile",
            FieldGroup::new()
                .child(
                    Field::new("Email", TextField::new("x"))
                        .description("Check the domain name")
                        .errors(["Required"]),
                )
                .child(Field::new("Locked", Checkbox::new().default_checked(true)).disabled(true))
                .child(Field::new("Digest", Checkbox::new())),
        ));
        for width in [12, 72] {
            let mut lines = Vec::new();
            let mut controls = Vec::new();
            walk_tree_with_width(
                app.tree(),
                &mut lines,
                &mut controls,
                ScrollWindow::default(),
                width,
            );
            assert!(
                matches!(controls.as_slice(), [Selectable::TextField(input), Selectable::Checkbox(_)] if input.invalid)
            );
            assert!(
                lines.contains(&Line::Body("[x]".into()))
                    || lines.contains(&Line::Body("[x] (disabled)".into()))
            );
            let copy = field_copy(&lines);
            assert!(copy.iter().all(|s| display_width(s) <= width));
            assert!(copy.join(" ").contains("Check the domain name Required"));
        }
    }

    #[test]
    fn windowed_pages_inherit_colors_and_opacity_after_eviction() {
        let mut tree = AppTree::new();
        let area = tree
            .push_scroll_area(tree.root(), "bg-card text-muted-foreground")
            .unwrap();
        tree.set_opacity(area, 0.5);
        tree.install_windowed_rows(
            area,
            mikui_runtime::WindowedRows {
                count: 100,
                row_height: std::num::NonZeroU32::new(24).unwrap(),
            },
            |tree, row, index| {
                tree.push_text(row, format!("Row {index}"), TextVariant::Body, "")?;
                Ok(())
            },
        );
        for page in [0, 7] {
            let scroll = ScrollWindow {
                page,
                page_lines: 1,
                ..ScrollWindow::default()
            };
            materialize_windowed_page(&mut tree, &scroll).unwrap();
            let mut lines = Vec::new();
            walk_tree(&tree, &mut lines, &mut Vec::new(), scroll);
            assert_eq!(lines.len(), 2);
            for line in &lines {
                let Line::Dimmed(line) = line else {
                    panic!("the row and indicator inherit opacity");
                };
                assert!(matches!(
                    line.as_ref(),
                    Line::Colored {
                        background: Some(ColorRole::Card),
                        foreground: Some(ColorRole::MutedForeground),
                        ..
                    }
                ));
            }
            assert_eq!(tree.mounted_windowed_rows(area).len(), 1);
            assert_eq!(tree.mounted_windowed_rows(area)[0].0, page);
        }
    }

    #[test]
    fn issue_275_public_walkers_render_a_fresh_requested_page() {
        for with_width in [false, true] {
            let mut tree = AppTree::new();
            let area = tree.push_scroll_area(tree.root(), "").unwrap();
            tree.install_windowed_rows(
                area,
                mikui_runtime::WindowedRows {
                    count: 100,
                    row_height: std::num::NonZeroU32::new(24).unwrap(),
                },
                |tree, row, index| {
                    tree.push_text(row, format!("Row {index}"), TextVariant::Body, "")?;
                    Ok(())
                },
            );
            let pages = [(area, 7)];
            let scroll = ScrollWindow {
                page_lines: 3,
                pages: &pages,
                ..ScrollWindow::default()
            };
            materialize_windowed_page(&mut tree, &scroll).unwrap();
            let mut lines = Vec::new();
            let mut selectables = Vec::new();
            let stats = if with_width {
                walk_tree_with_width(&tree, &mut lines, &mut selectables, scroll, 80)
            } else {
                walk_tree(&tree, &mut lines, &mut selectables, scroll)
            };
            assert_eq!(tree.mounted_windowed_rows(area).len(), 3);
            assert!(lines.contains(&Line::Body("Row 21".into())));
            assert!(lines.contains(&Line::Body("Row 23".into())));
            assert_eq!(stats.total_pages_per_area, [(area, 34)]);
        }
    }

    #[test]
    fn walk_tree_preserves_on_press_action() {
        let pressed = Rc::new(Cell::new(0u32));
        let pressed_in = Rc::clone(&pressed);

        let app = Mikui::new().child(Button::new("ok").on_press(move || {
            pressed_in.set(pressed_in.get() + 1);
        }));

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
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
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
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
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
        );
        assert_eq!(layout, vec![Line::Body("hp: 100".into()), Line::Spacer]);

        // Setting it right back to identity makes no difference either —
        // `set_opacity` itself is a no-op there, and `walk_tree` never
        // wraps at `opacity == 1.0` regardless.
        let text_id = app.tree().get(app.tree().root()).unwrap().children[0];
        app.tree_mut().set_opacity(text_id, 1.0);
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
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
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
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
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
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
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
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
        // `set_opacity` on itself directly — matching the way `mikui-graphics`/
        // `mikui-web` composite a transformed subtree's opacity across its
        // whole descendant chain, not just the node that set it.
        let mut app = Mikui::new().child(View::new().child(Text::new("hp: 10")).child(
            mikui_core::components::Image::from_texture(mikui_runtime::TextureHandle(1), 16, 16),
        ));
        let view_id = app.tree().get(app.tree().root()).unwrap().children[0];
        app.tree_mut().set_opacity(view_id, 0.5);

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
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
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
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
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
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
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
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
        // just `mikui-graphics`'s/`mikui-layout`'s — this is the regression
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
        // — `mikui-layout`/`mikui-graphics` already drop such a node from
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
    fn keyboard_chords_are_literal_nonselectable_rows() {
        use mikui_core::components::{Kbd, KbdGroup};
        let app = Mikui::new()
            .child(Kbd::new("Enter"))
            .child(KbdGroup::new().key("⌘").key("⇧").key("A"))
            .child(KbdGroup::new().key("Ctrl").key("+").separator("then"))
            .child(KbdGroup::new());
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            40,
        );
        assert!(selectables.is_empty());
        assert_eq!(
            layout,
            ["[Enter]", "[⌘] + [⇧] + [A]", "[Ctrl] then [+]"].map(|s| Line::Body(s.into()))
        );
    }

    #[test]
    fn keyboard_chords_fit_whole_caps_and_separators_in_terminal_columns() {
        use mikui_core::components::{Kbd, KbdGroup};
        let app = Mikui::new()
            .child(Kbd::new("e\u{301}界"))
            .child(KbdGroup::new().key("+").key("👩‍💻").separator("then"));
        for (columns, single, chord) in [
            (usize::MAX, "[e\u{301}界]", "[+] then [👩‍💻]"),
            (13, "[e\u{301}界]", "[+] then [👩‍💻]"),
            (12, "[e\u{301}界]", "[+] then …"),
            (5, "[e\u{301}界]", "[+]…"),
            (4, "…", "[+]…"),
            (3, "…", "…"),
            (1, "…", "…"),
            (0, "", ""),
        ] {
            let mut layout = Vec::new();
            let mut selectables = Vec::new();
            walk_tree_with_width(
                app.tree(),
                &mut layout,
                &mut selectables,
                ScrollWindow::default(),
                columns,
            );
            assert!(selectables.is_empty());
            assert_eq!(
                layout,
                [single, chord].map(|s| Line::Body(s.into())),
                "{columns} columns"
            );
        }
    }

    #[test]
    fn walk_tree_produces_a_badge_line_with_no_selectable() {
        // #580: a badge is non-interactive — it must never add a
        // `Selectable`, same as `Line::Image`'s own stub.
        let app = Mikui::new().child(Badge::new("v1.0").variant(BadgeVariant::Destructive));

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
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
    fn spinner_keeps_its_name_in_narrow_rows_without_a_tab_stop() {
        use mikui_core::components::Spinner;

        let app = Mikui::new()
            .child(Spinner::new())
            .child(Spinner::new().label("保存\n中"))
            .child(Spinner::new().class("hidden"));
        for width in 0..=40 {
            let mut rows = Vec::new();
            let mut controls = Vec::new();
            walk_tree_with_width(
                app.tree(),
                &mut rows,
                &mut controls,
                ScrollWindow::default(),
                width,
            );
            assert!(controls.is_empty());
            let [Line::Body(default), Line::Body(custom)] = &rows[..] else {
                panic!("{rows:?}")
            };
            for text in [default, custom] {
                assert!(crate::terminal_text::column_width(text) <= width);
                assert!(!text.contains(char::is_control));
            }
            if width >= 7 {
                assert!(default.starts_with("Loading"));
                assert!(custom.starts_with("保存 中"));
            }
        }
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
    fn label_renders_as_a_muted_line_through_the_existing_text_variant_path() {
        // #581: `Label` is a thin `TextVariant::Label` wrapper (see that
        // component's own doc) — console already maps this variant to
        // `Line::Muted` via the plain `NodeKind::Text` arm above, so no
        // new console code was needed. This proves the full
        // `mikui_core::components::Label` → console path end-to-end,
        // not just the internal variant match.
        let app = Mikui::new().child(mikui_core::components::Label::new("Email"));

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        assert!(selectables.is_empty());
        assert_eq!(layout, vec![Line::Muted("Email".to_string()), Line::Spacer]);
    }

    #[test]
    fn walk_tree_produces_a_separator_line_with_no_selectable() {
        // #581: a separator is non-interactive, mirroring badge's own
        // "stub, no Selectable" shape above.
        let app = Mikui::new().child(Separator::new());

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        assert!(selectables.is_empty());
        assert_eq!(layout, vec![Line::Separator]);
    }

    #[test]
    fn walk_children_skips_a_node_with_the_bare_hidden_class() {
        // #581 fix: console previously ignored the `hidden` utility class
        // entirely — a pre-existing gap, not a #580 regression — which
        // `Tabs`' own panel-switching now relies on. A bare `hidden` (no
        // `sm:`/`md:` override) must be skipped at every width, including
        // the `f32::INFINITY` probe `walk_children` itself uses.
        let app = Mikui::new()
            .child(Text::new("visible"))
            .child(Text::new("gone").class("hidden"));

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
            vec![Line::Body("visible".to_string()), Line::Spacer]
        );
    }

    #[test]
    fn walk_children_does_not_skip_a_responsively_hidden_node() {
        // `hidden sm:block` is hidden only *below* the `sm:` breakpoint —
        // at `f32::INFINITY` the `sm:` override applies, so this node must
        // stay visible (unlike the bare-`hidden` case above).
        let app = Mikui::new().child(Text::new("still here").class("hidden sm:block"));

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
            vec![Line::Body("still here".to_string()), Line::Spacer]
        );
    }

    #[test]
    fn badge_with_an_unrecognized_variant_falls_back_to_default() {
        // Mirrors `mikui_graphics::bridge::builtins::badge_variant`'s own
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
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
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
    fn walk_tree_produces_a_checkbox_selectable_carrying_its_node_id() {
        // #581: like `Toggle`, a `Checkbox` carries its live `NodeId` (so
        // `activate_selected`'s special case can write back to it) and
        // never has a precomputed action to fire.
        use mikui_core::components::Checkbox;

        let app = Mikui::new().child(Checkbox::new().default_checked(true).indeterminate(false));

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        assert_eq!(selectables.len(), 1);
        assert!(matches!(layout.as_slice(), [Line::Checkbox(0)]));
        let Selectable::Checkbox(checkbox) = &selectables[0] else {
            panic!("expected a Checkbox selectable")
        };
        assert!(checkbox.checked);
        assert!(!checkbox.indeterminate);
        assert!(!checkbox.disabled);
        assert_eq!(
            selectables[0].on_activate(),
            None,
            "a Checkbox never has a precomputed action to fire"
        );

        let node = app.tree().get(checkbox.node);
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
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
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
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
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
    fn walk_tree_produces_a_radio_group_selectable_carrying_its_node_id() {
        use mikui_core::components::RadioGroup;

        let app = Mikui::new().child(
            RadioGroup::new()
                .option("Small")
                .option("Medium")
                .option("Large")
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
        assert!(matches!(layout.as_slice(), [Line::RadioGroup(0)]));
        let Selectable::RadioGroup(group) = &selectables[0] else {
            panic!("expected a RadioGroup selectable")
        };
        assert_eq!(group.options, vec!["Small", "Medium", "Large"]);
        assert_eq!(group.selected, Some(1));
        assert!(!group.disabled);
        assert_eq!(
            selectables[0].label(),
            "Medium",
            "label() reports the selected option"
        );
        assert_eq!(
            selectables[0].on_activate(),
            None,
            "a RadioGroup never has a precomputed action to fire"
        );
        assert!(app.tree().get(group.node).is_some());
    }

    #[test]
    fn walk_tree_produces_a_tabs_selectable_and_skips_the_hidden_panel() {
        use mikui_core::components::Tabs;
        use mikui_core::prelude::{Text, View};

        let app = Mikui::new().child(
            Tabs::new()
                .tab("Account", View::new().child(Text::new("account content")))
                .tab("Password", View::new().child(Text::new("password content")))
                .default_selected(1),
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
            1,
            "only the tabs bar is selectable, not its panels' own content"
        );
        assert!(
            matches!(
                layout.as_slice(),
                [Line::Tabs(0), Line::Body(_), Line::Spacer]
            ),
            "layout was {layout:?}, must show only the visible panel's content, \
             not the hidden one's"
        );
        let Selectable::Tabs(tabs) = &selectables[0] else {
            panic!("expected a Tabs selectable")
        };
        assert_eq!(tabs.labels, vec!["Account", "Password"]);
        assert_eq!(tabs.selected, 1);
        assert!(!tabs.disabled);
        assert_eq!(
            selectables[0].label(),
            "Password",
            "label() reports the selected tab"
        );
        assert_eq!(
            selectables[0].on_activate(),
            None,
            "a Tabs bar never has a precomputed action to fire"
        );
        assert!(app.tree().get(tabs.node).is_some());
    }

    #[test]
    fn walk_tree_produces_a_select_selectable_that_cycles_directly() {
        use mikui_core::components::Select;

        let app = Mikui::new().child(
            Select::new()
                .option("Light")
                .option("Dark")
                .option("System")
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
        assert!(matches!(layout.as_slice(), [Line::Select(0)]));
        let Selectable::Select(select) = &selectables[0] else {
            panic!("expected a Select selectable")
        };
        assert_eq!(select.options, vec!["Light", "Dark", "System"]);
        assert_eq!(select.selected, 1);
        assert!(!select.disabled);
        assert_eq!(selectables[0].label(), "Dark");
        assert_eq!(
            selectables[0].on_activate(),
            None,
            "a Select row never has a precomputed action to fire"
        );
        assert!(app.tree().get(select.node).is_some());
    }

    #[test]
    fn walk_tree_produces_a_radio_group_selectable_with_no_selection() {
        use mikui_core::components::RadioGroup;

        let app = Mikui::new().child(RadioGroup::new().option("A").option("B"));

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );

        let Selectable::RadioGroup(group) = &selectables[0] else {
            panic!("expected a RadioGroup selectable")
        };
        assert_eq!(group.selected, None);
        assert_eq!(
            selectables[0].label(),
            "",
            "label() reports empty when nothing is selected"
        );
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
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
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
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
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
                _ => panic!("expected only menu items"),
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
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
        );

        let initial_flags: Vec<bool> = selectables
            .iter()
            .map(|s| match s {
                Selectable::MenuItem(item) => item.initial,
                _ => panic!("expected only menu items"),
            })
            .collect();
        assert_eq!(initial_flags, vec![true, false, false]);
    }

    #[test]
    fn menu_list_disabled_rows_are_visible_but_never_selectable() {
        let app = Mikui::new().child(MenuList::new().item_disabled("Unavailable").item("Play"));
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
        );
        assert!(layout.contains(&Line::Muted("Unavailable".into())));
        assert_eq!(selectables.len(), 1);
        let Selectable::MenuItem(item) = &selectables[0] else {
            panic!("menu item")
        };
        assert_eq!(item.item_index, 1);
        assert!(item.initial);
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
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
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
    fn avatar_alternatives_are_passive_single_rows_at_every_width() {
        use mikui_core::components::{Avatar, Image, TextureHandle};
        let image = || Image::from_texture(TextureHandle(1), 32, 24);
        let label = "A界e\u{301}\nB\x1b";
        let app = Mikui::new()
            .child(Avatar::new(label).image(image()))
            .child(Avatar::new(label))
            .child(image().class("avatar"));
        for (width, expected) in [
            (0, ""),
            (2, "A"),
            (4, "A界e\u{301}"),
            (40, "A界e\u{301} B "),
        ] {
            let mut rows = Vec::new();
            let mut selectables = Vec::new();
            walk_tree_with_width(
                app.tree(),
                &mut rows,
                &mut selectables,
                ScrollWindow::default(),
                width,
            );
            assert!(selectables.is_empty());
            assert_eq!(
                rows,
                [
                    Line::Body(expected.into()),
                    Line::Spacer,
                    Line::Body(expected.into()),
                    Line::Spacer,
                    Line::Image {
                        width: 32,
                        height: 24
                    },
                    Line::Spacer,
                ]
            );
        }
    }

    #[test]
    fn avatar_alternatives_clip_before_rtl_alignment() {
        use mikui_core::components::{Avatar, DirectionProvider, Image, TextureHandle};
        let image = Image::from_texture(TextureHandle(1), 32, 24);
        let app = Mikui::new().child(
            DirectionProvider::new()
                .direction(mikui_runtime::Direction::Rtl)
                .child(Avatar::new("A界").image(image))
                .child(Avatar::new("A界")),
        );
        let mut lines = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut lines,
            &mut Vec::new(),
            ScrollWindow::default(),
            2,
        );
        assert_eq!(
            lines,
            [
                Line::Body(" A".into()),
                Line::Spacer,
                Line::Body(" A".into()),
                Line::Spacer
            ]
        );
    }

    #[test]
    fn avatar_table_cells_measure_the_alternative_instead_of_image_dimensions() {
        use mikui_core::components::{Avatar, Image, Table, TableCell, TableRow, TextureHandle};
        let app = Mikui::new().child(
            Table::new().row(
                TableRow::new()
                    .cell(TableCell::new().child(
                        Avatar::new("Long\nname with 界").image(Image::from_texture(
                            TextureHandle(1),
                            1,
                            1,
                        )),
                    ))
                    .cell(TableCell::new().child(Avatar::new("XY"))),
            ),
        );
        let mut rows = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut rows,
            &mut Vec::new(),
            ScrollWindow::default(),
            40,
        );
        assert!(
            rows.iter().any(|row| matches!(row, Line::TableRow(text)
            if text.contains("Long name with 界") && text.contains("XY"))),
            "{rows:?}"
        );
    }

    #[test]
    fn avatar_table_sizes_styled_images_by_the_bounded_alternative() {
        use crate::measure::{ConsoleMeasure, COLUMN_PX};
        use mikui_core::components::{Avatar, Image, Table, TableCell, TableRow, TextureHandle};
        use mikui_layout::{compute_layout, Size};

        for (image_class, cell_class, expected) in [
            ("w-1", "", "CN"),
            ("w-20", "", "CN"),
            ("w-1", "max-w-2", "…"),
            ("w-1 max-w-2", "", "…"),
        ] {
            let image = Image::from_texture(TextureHandle(1), 32, 32).class(image_class);
            let app = Mikui::new().child(
                Table::new().row(
                    TableRow::new().cell(
                        TableCell::new()
                            .class(cell_class)
                            .child(Avatar::new("CN").image(image)),
                    ),
                ),
            );
            let tree = app.tree();
            let mut rows = Vec::new();
            let mut selectables = Vec::new();
            walk_tree_with_width(
                tree,
                &mut rows,
                &mut selectables,
                ScrollWindow::default(),
                40,
            );
            assert!(selectables.is_empty());
            assert!(rows.contains(&Line::TableRow(expected.into())), "{rows:?}");

            let layout = compute_layout(tree, Size::new(40. * COLUMN_PX, 100.), &ConsoleMeasure);
            let image = tree
                .nodes()
                .find(|node| matches!(node.kind, NodeKind::Image(_)))
                .unwrap();
            assert_eq!(
                layout.get(image.id).unwrap().size.width,
                display_width(expected) as f32 * COLUMN_PX
            );
        }
    }

    #[test]
    fn avatar_table_fits_each_alternative_before_padding_to_the_shared_column() {
        use mikui_core::components::{Avatar, Image, Table, TableCell, TableRow, TextureHandle};

        let row = |image: &str, wrapper: &str, cell: &str| {
            let image = Image::from_texture(TextureHandle(1), 32, 32).class(image);
            let avatar = Avatar::new("CN").class(wrapper).image(image);
            TableRow::new()
                .cell(TableCell::new().class(cell).child(avatar))
                .cell(TableCell::text("x"))
        };
        let app = Mikui::new().child(
            Table::new()
                .row(row("w-1 max-w-2", "", ""))
                .row(row("w-1", "max-w-2", ""))
                .row(row("w-1", "", "max-w-2"))
                .row(row("w-1", "w-20", "max-w-2"))
                .row(row("w-1", "w-4 px-1", ""))
                .row(
                    TableRow::new()
                        .cell(TableCell::new().child(Avatar::new("JD").class("max-w-2")))
                        .cell(TableCell::text("x")),
                )
                .row(row("w-1", "", ""))
                .row(
                    TableRow::new()
                        .cell(TableCell::text("Unbreakable"))
                        .cell(TableCell::text("x")),
                ),
        );
        let mut lines = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut lines,
            &mut selectables,
            ScrollWindow::default(),
            40,
        );
        assert!(selectables.is_empty());
        let rows: Vec<_> = lines
            .iter()
            .filter_map(|line| match line {
                Line::TableRow(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(rows.len(), 8);
        assert_eq!(rows[..6], ["…           │ x"; 6]);
        assert_eq!(rows[6..], ["CN          │ x", "Unbreakable │ x"]);
    }

    #[test]
    fn avatar_table_keeps_initials_when_a_neighbor_can_shrink() {
        use mikui_core::components::{Avatar, Image, Table, TableCell, TableRow, TextureHandle};

        let image = Image::from_texture(TextureHandle(1), 32, 32).class("w-1");
        let app = Mikui::new().child(
            Table::new().row(
                TableRow::new()
                    .cell(TableCell::new().child(Avatar::new("CN").image(image)))
                    .cell(TableCell::text("a b c d e")),
            ),
        );
        let mut rows = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut rows,
            &mut Vec::new(),
            ScrollWindow::default(),
            8,
        );
        assert!(
            rows.contains(&Line::TableRow("CN │ a …".into())),
            "{rows:?}"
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
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
        );

        assert!(layout.contains(&Line::Image {
            width: 200,
            height: 100
        }));
    }

    #[test]
    fn a_group_of_groups_keeps_a_line_per_inner_group() {
        use mikui_core::components::{ButtonGroup, ButtonGroupOrientation};
        let button = |label| Button::new(label).on_press(|| {});
        let one = |label| ButtonGroup::new().child(button(label));
        let app = Mikui::new().child(
            ButtonGroup::new()
                .child(one("A"))
                .child(one("B"))
                .child(ButtonGroup::new().child(button("C")).child(button("D")))
                .child(
                    ButtonGroup::new()
                        .orientation(ButtonGroupOrientation::Vertical)
                        .child(button("E"))
                        .child(button("F")),
                ),
        );
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
        );
        assert_eq!(
            layout,
            [
                Line::Button(0),
                Line::Button(1),
                Line::ButtonGroup(vec![Some(2), Some(3)]),
                Line::Button(4),
                Line::Button(5),
            ]
        );
        let labels: Vec<_> = selectables.iter().map(Selectable::label).collect();
        assert_eq!(labels, ["A", "B", "C", "D", "E", "F"]);
        assert!(selectables.iter().all(|s| s.on_activate().is_some()));
    }

    #[test]
    fn button_group_remaps_each_action_in_a_scroll_area_and_stacks_when_narrow() {
        use mikui_core::components::{ButtonGroup, ButtonGroupOrientation, ScrollArea};
        let app = Mikui::new().child(Button::new("Outside")).child(
            ScrollArea::new()
                .child(
                    ButtonGroup::new()
                        .child(Button::new("Go").on_press(|| {}))
                        .separator()
                        .child(Button::new("Stop").disabled(true).on_press(|| {})),
                )
                .child(
                    ButtonGroup::new()
                        .orientation(ButtonGroupOrientation::Vertical)
                        .child(Button::new("Up"))
                        .child(Button::new("Down")),
                ),
        );
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
        );
        assert_eq!(
            &layout[..4],
            &[
                Line::Button(0),
                Line::ButtonGroup(vec![Some(1), None, Some(2)]),
                Line::Button(3),
                Line::Button(4)
            ]
        );
        assert_eq!(selectables.len(), 5);
        assert_eq!(selectables[1].label(), "Go");
        assert!(selectables[1].on_activate().is_some());
        assert_eq!(selectables[2].label(), "Stop");
        assert!(selectables[2].on_activate().is_none());
        layout.clear();
        selectables.clear();
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            12,
        );
        assert_eq!(
            &layout[1..4],
            &[Line::Button(1), Line::Separator, Line::Button(2)]
        );
    }

    #[test]
    fn a_menus_trigger_is_joined_and_its_action_is_reachable_in_a_group() {
        use mikui_core::components::{overlay, ButtonGroup, DropdownMenu, MenuEntry};
        use std::cell::Cell;
        let calls = Rc::new(Cell::new(0));
        let called = Rc::clone(&calls);
        let mut app = Mikui::new().child(ButtonGroup::new().child(Button::new("Snooze")).child(
            DropdownMenu::new(Button::new("More")).entries([
                MenuEntry::new("Archive").on_select(move || called.set(called.get() + 1)),
            ]),
        ));
        let walk = |app: &Mikui| {
            let mut layout = Vec::new();
            let mut selectables = Vec::new();
            walk_tree_with_width(
                app.tree(),
                &mut layout,
                &mut selectables,
                ScrollWindow::default(),
                80,
            );
            (layout, selectables)
        };
        let node = |selectables: &[Selectable], label: &str| {
            let found = selectables.iter().find(|s| s.label() == label);
            match found.expect(label).id() {
                SelectableId::Node(node) => node,
                _ => panic!("{label} is no node"),
            }
        };
        let (layout, selectables) = walk(&app);
        assert_eq!(layout, [Line::ButtonGroup(vec![Some(0), Some(1)])]);
        let screen = overlay::Bounds {
            x: 0.0,
            y: 0.0,
            width: 80.0,
            height: 24.0,
        };
        let trigger = node(&selectables, "More");
        overlay::activate(app.tree_mut(), trigger, screen).expect("the menu opens");
        let row = node(&walk(&app).1, "Archive");
        overlay::activate(app.tree_mut(), row, screen).expect("the row acts");
        assert_eq!(calls.get(), 1);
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
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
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
    fn menu_list_item_actions_round_trip_through_walk_tree_with_width() {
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
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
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
        let stats = walk_tree_with_width(app.tree(), &mut layout, &mut selectables, scroll, 80);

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
        let stats = walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow {
                page: 0,
                page_lines: 2,
                ..ScrollWindow::default()
            },
            80,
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
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow {
                page: 1,
                page_lines: 2,
                ..ScrollWindow::default()
            },
            80,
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
        let stats = walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow {
                page: 99,
                page_lines: 1,
                ..ScrollWindow::default()
            },
            80,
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
        let stats =
            walk_tree_with_width(app.tree(), &mut layout, &mut selectables, scroll_of(0), 80);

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
        walk_tree_with_width(app.tree(), &mut layout, &mut selectables, scroll_of(1), 80);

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

    // ---- #274: Table ----

    #[test]
    fn table_produces_a_header_row_a_rule_and_aligned_body_rows() {
        use mikui_core::components::{Table, TableCell, TableRow as CoreTableRow};

        let app = Mikui::new().child(
            Table::new()
                .header(
                    CoreTableRow::new()
                        .cell(TableCell::header_text("Name"))
                        .cell(TableCell::header_text("Age")),
                )
                .row(
                    CoreTableRow::new()
                        .cell(TableCell::text("Ada"))
                        .cell(TableCell::text("36")),
                )
                .row(
                    CoreTableRow::new()
                        .cell(TableCell::text("Grace"))
                        .cell(TableCell::text("85")),
                ),
        );

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
        );

        // Widest cell per column: "Grace" (5) and "Age" (3).
        let expected_header = format_table_row(&["Name".into(), "Age".into()], &[5, 3]);
        let expected_row0 = format_table_row(&["Ada".into(), "36".into()], &[5, 3]);
        let expected_row1 = format_table_row(&["Grace".into(), "85".into()], &[5, 3]);

        assert_eq!(
            layout,
            vec![
                Line::TableHeaderRow(expected_header.clone()),
                Line::TableRule("─".repeat(5 + 3 + display_width(TABLE_COLUMN_SEPARATOR))),
                Line::TableRow(expected_row0),
                Line::TableRow(expected_row1),
                Line::Spacer,
            ]
        );
    }

    #[test]
    fn table_footer_row_gets_its_own_line_variant() {
        use mikui_core::components::{Table, TableCell, TableRow as CoreTableRow};

        let app = Mikui::new().child(
            Table::new()
                .row(CoreTableRow::new().cell(TableCell::text("Widget")))
                .footer_row(CoreTableRow::new().cell(TableCell::text("Total"))),
        );

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
        );

        assert!(
            layout.contains(&Line::TableFooterRow("Total ".into())),
            "expected a Line::TableFooterRow carrying the footer's formatted \
             content, got {layout:?}"
        );
    }

    #[test]
    fn a_table_cells_arbitrary_children_flatten_to_display_text() {
        // #274: the contract allows arbitrary child nodes, not just
        // strings — a `Button` inside a cell degrades to bracketed text
        // (see `cell_display_text`'s own doc for why), rather than being
        // silently dropped.
        use mikui_core::components::{Button, Table, TableCell, TableRow as CoreTableRow};

        let app = Mikui::new().child(
            Table::new().row(CoreTableRow::new().cell(TableCell::new().child(Button::new("Edit")))),
        );

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
        );

        assert!(
            layout.contains(&Line::TableRow("[Edit]".into())),
            "expected the button to flatten to bracketed text, got {layout:?}"
        );
    }

    #[test]
    fn walk_tree_preserves_its_pre_table_four_argument_entry_point() {
        // #274 review round 7: adding a required `term_width` parameter
        // to the public `walk_tree` broke every downstream caller that
        // never renders a `Table` at all — even one that correctly
        // upgrades across this crate's version, since Rust has no way
        // to default a new required parameter for an existing call
        // site. `walk_tree` must keep its original four-argument
        // signature; `walk_tree_with_width` is the new width-aware
        // variant a `Table`-rendering caller opts into instead.
        use mikui_core::components::Badge;

        let app = Mikui::new().child(Badge::new("v1.0"));
        let mut via_four_arg_layout = Vec::new();
        let mut via_four_arg_selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut via_four_arg_layout,
            &mut via_four_arg_selectables,
            ScrollWindow::default(),
        );

        let mut via_width_layout = Vec::new();
        let mut via_width_selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut via_width_layout,
            &mut via_width_selectables,
            ScrollWindow::default(),
            usize::MAX,
        );

        assert_eq!(
            via_four_arg_layout, via_width_layout,
            "the four-argument entry point must behave exactly like the \
             width-aware one given no real terminal width to negotiate \
             against"
        );
    }

    #[test]
    fn walk_tree_renders_a_table_unclamped_when_given_no_term_width() {
        // #274 review round 7: a caller using the preserved four-argument
        // `walk_tree` has no `term_width` to give at all — a `Table` in
        // its tree must still render (just without AC #3's "never
        // overflows the terminal" guarantee, since there's no terminal
        // width here to guarantee it against), not panic or silently
        // disappear.
        use mikui_core::components::{Table, TableCell, TableRow as CoreTableRow};

        let app = Mikui::new()
            .child(Table::new().row(CoreTableRow::new().cell(TableCell::text("hello"))));
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
        );
        assert!(
            layout.iter().any(|l| matches!(l, Line::TableRow(_))),
            "a Table must still render through the four-argument entry \
             point, layout={layout:?}"
        );
    }

    #[test]
    fn walk_tree_renders_two_flex_1_cells_without_overflowing_given_no_term_width() {
        // #274 review round 9: `walk_tree`'s legacy, width-unaware path
        // degrades `term_width` to `usize::MAX` and used to hand that
        // straight through to F1 as the table's own available width —
        // two `flex-1` cells then each grew to fill roughly half of an
        // effectively infinite budget, and converting those astronomical
        // pixel widths back to terminal columns and summing them
        // overflowed a `usize` and panicked (confirmed by the review via
        // a real reproduction). `push_table_lines` must instead size the
        // table intrinsically when no real terminal width is known, so a
        // `flex-1` cell grows only to fill its own table's content-sized
        // box, never an unconstrained one — this must not panic, and
        // every rendered column must stay a small, content-plausible
        // width.
        use mikui_core::components::{Table, TableCell, TableRow as CoreTableRow};

        let app = Mikui::new().child(
            Table::new().row(
                CoreTableRow::new()
                    .cell(TableCell::new().class("flex-1").child(Text::new("A")))
                    .cell(TableCell::new().class("flex-1").child(Text::new("B"))),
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

        let row = layout
            .iter()
            .find_map(|line| match line {
                Line::TableRow(s) => Some(s.as_str()),
                _ => None,
            })
            .expect("the table must emit exactly one body row");
        // Exact, not just "small" — each `flex-1` cell's single-char
        // content ("A"/"B") is its own basis under intrinsic sizing (no
        // free space to grow into, per `table_outer_width`'s `None`
        // branch), so the row is exactly "A │ B": one column each side
        // of the column separator, no padding to spare.
        assert_eq!(
            row, "A │ B",
            "two flex-1 cells with no known terminal width must resolve \
             to their own intrinsic content width, got: {row:?}"
        );
    }
    // DEBUG_PROBE_1

    #[test]
    fn a_cell_over_several_columns_takes_them_and_the_separators_between() {
        use mikui_core::components::{Table, TableCell, TableRow as CoreTableRow};

        let row = |texts: &[(&str, u16)]| {
            texts
                .iter()
                .fold(CoreTableRow::new(), |row, &(text, span)| {
                    row.cell(TableCell::text(text).col_span(span))
                })
        };
        let app = Mikui::new().child(
            Table::new()
                .row(row(&[("one", 1), ("two", 1), ("three", 1), ("x", 1)]))
                .row(row(&[("Total", 3), ("9", 1)]))
                .row(row(&[("a", 1), ("spanning text", 2)])),
        );
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
        );
        let rows: Vec<&str> = layout
            .iter()
            .filter_map(|line| match line {
                Line::TableRow(s) => Some(s.as_str()),
                _ => None,
            })
            .collect();
        // It asks for nothing, so its text is cut to the columns it takes,
        // and the columns past a short row stay empty.
        assert_eq!(
            rows,
            [
                "one │ two │ three │ x",
                "Total             │ 9",
                "a   │ spanning t… │  ",
            ]
        );
    }

    #[test]
    fn an_explicit_w_20_table_negotiates_its_columns_against_20_columns_not_the_terminal() {
        // #274 review round 9: `push_table_lines` used to pass the
        // terminal's own ambient budget to `mikui_layout::
        // table_column_widths` as if it were already the table's own
        // resolved box width, ignoring any `w-*`/`max-w-*` class on the
        // `Table` node itself — a `w-20` table (160px = 20 columns at
        // this crate's 8px/column scale) on an 80-column terminal
        // negotiated its columns against the full 80 columns instead of
        // its own 20, rendering a much wider row than the class asked
        // for. `table_outer_width` must resolve the table's own box
        // width (honoring `w-20`, clamped to whatever the terminal
        // actually offers) before columns are negotiated inside it.
        use mikui_core::components::{Table, TableCell, TableRow as CoreTableRow};

        let app = Mikui::new().child(
            Table::new().class("w-20").row(
                CoreTableRow::new()
                    .cell(TableCell::new().class("flex-1").child(Text::new("A")))
                    .cell(TableCell::new().class("flex-1").child(Text::new("B"))),
            ),
        );

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
        );

        let row = layout
            .iter()
            .find_map(|line| match line {
                Line::TableRow(s) => Some(s.as_str()),
                _ => None,
            })
            .expect("the table must emit exactly one body row");
        // Exact, not just "fits in 20" — `w-20` (160px at this crate's
        // 8px/column scale) negotiated down against this table's own
        // padding/separator accounting settles on 13 rendered columns
        // for two even `flex-1` cells (not 20, and nowhere near the
        // terminal's 80); asserting the real string locks that
        // accounting in instead of re-deriving it by eye.
        assert_eq!(
            row, "A     │ B    ",
            "a w-20 table on an 80-column terminal must negotiate its \
             columns against its own 20 columns, not the terminal's 80, \
             got: {row:?}"
        );
        assert_eq!(display_width(row), 13);

        // A too-wide explicit width (wider than the terminal itself)
        // must still clamp to the terminal (AC #3), the same way an
        // unconstrained column would.
        let too_wide_app = Mikui::new().child(
            Table::new().class("w-200").row(
                CoreTableRow::new()
                    .cell(TableCell::new().class("flex-1").child(Text::new("A")))
                    .cell(TableCell::new().class("flex-1").child(Text::new("B"))),
            ),
        );
        let mut too_wide_layout = Vec::new();
        let mut too_wide_selectables = Vec::new();
        walk_tree_with_width(
            too_wide_app.tree(),
            &mut too_wide_layout,
            &mut too_wide_selectables,
            ScrollWindow::default(),
            80,
        );
        for line in &too_wide_layout {
            if let Line::TableRow(s) = line {
                assert!(
                    display_width(s) <= 80,
                    "a w-200 table on an 80-column terminal must still \
                     clamp to 80 columns, got {s:?}"
                );
            }
        }
    }

    #[test]
    fn table_rows_never_exceed_the_given_terminal_width() {
        // Property check for AC #3 ("degrades sensibly rather than
        // overflowing the terminal width") across a realistic sweep of
        // terminal widths, including pathologically narrow ones where even
        // the column separators alone would overflow — the whole-line
        // `clamp_line_width` backstop in `push_table_lines` must hold in
        // every case, not just the common ones the per-column shrink loop
        // handles on its own.
        use mikui_core::components::{Table, TableCell, TableRow as CoreTableRow};

        let build = || {
            Mikui::new().child(
                Table::new()
                    .header(
                        CoreTableRow::new()
                            .cell(TableCell::header_text("Name"))
                            .cell(TableCell::header_text("Email Address"))
                            .cell(TableCell::header_text("Status")),
                    )
                    .row(
                        CoreTableRow::new()
                            .cell(TableCell::text("Ada Lovelace"))
                            .cell(TableCell::text("ada@example.com"))
                            .cell(TableCell::text("Active")),
                    )
                    .row(
                        CoreTableRow::new()
                            .cell(TableCell::text("Grace Hopper"))
                            .cell(TableCell::text("grace@example.com"))
                            .cell(TableCell::text("Active")),
                    ),
            )
        };

        for term_width in 1..=120usize {
            let app = build();
            let mut layout = Vec::new();
            let mut selectables = Vec::new();
            walk_tree_with_width(
                app.tree(),
                &mut layout,
                &mut selectables,
                ScrollWindow::default(),
                term_width,
            );

            for line in &layout {
                let text = match line {
                    Line::TableHeaderRow(s)
                    | Line::TableRow(s)
                    | Line::TableFooterRow(s)
                    | Line::TableRule(s) => Some(s),
                    _ => None,
                };
                if let Some(text) = text {
                    let width = display_width(text.as_str());
                    assert!(
                        width <= term_width,
                        "term_width={term_width} produced a {width}-column-wide \
                         line: {text:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn table_cells_with_an_emoji_variation_selector_never_exceed_the_terminal_width() {
        // #274 review round 5: a base glyph followed by an emoji
        // variation selector (`U+FE0F`) measured as 1 display column
        // when summing the scalar widths (the base's
        // own narrow width, plus 0 for the selector), but every terminal
        // this project targets paints that pair as a double-width emoji
        // glyph. `fit_to_width` truncated `"♥️abc"` to `"♥️…"` in a
        // 2-column terminal by that old accounting, which *measured* as
        // exactly 2 columns but actually painted 3 once the terminal gave
        // the heart its real double-width emoji presentation.
        use mikui_core::components::{Table, TableCell, TableRow as CoreTableRow};

        let build = || {
            Mikui::new().child(Table::new().row(CoreTableRow::new().cell(TableCell::text("♥️abc"))))
        };

        for term_width in 1..=10usize {
            let app = build();
            let mut layout = Vec::new();
            let mut selectables = Vec::new();
            walk_tree_with_width(
                app.tree(),
                &mut layout,
                &mut selectables,
                ScrollWindow::default(),
                term_width,
            );

            for line in &layout {
                if let Line::TableRow(text) = line {
                    let width = display_width(text.as_str());
                    assert!(
                        width <= term_width,
                        "term_width={term_width} produced a {width}-column-wide \
                         line: {text:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn display_width_treats_a_zwj_sequence_and_a_skin_tone_emoji_as_one_double_width_glyph() {
        // #274 review round 6: round 5's variation-selector-only peek
        // still measured "👩‍💻" (WOMAN, ZWJ, PERSONAL COMPUTER) and
        // "👍🏽" (THUMBS UP, skin-tone modifier) one *codepoint* at a
        // time -- 3 and 2 columns respectively under plain per-codepoint
        // summing -- rather than as the one double-width glyph each
        // sequence actually paints as in every terminal this project
        // targets.
        assert_eq!(display_width("👩‍💻"), 2);
        assert_eq!(display_width("👍🏽"), 2);
        assert_eq!(display_width("👩‍💻👍🏽"), 4);
    }

    #[test]
    fn display_width_sums_every_codepoint_in_a_non_emoji_multi_codepoint_cluster() {
        // #274 review round 7: round 6's fix assumed every non-emoji
        // multi-codepoint grapheme cluster was a base glyph plus a
        // zero-width combining accent, and kept only the base's own
        // width -- but Thai's "กำ" (KO KAI + SARA AM) and Devanagari's
        // "का" (KA + vowel sign AA) each form one grapheme cluster
        // whose *second* codepoint still carries its own nonzero
        // display width in the terminal width tables.
        // Dropping it undercounted both as 1 column instead of 2,
        // letting fitted rows drift past the terminal width.
        assert_eq!(display_width("กำ"), 2);
        assert_eq!(display_width("का"), 2);
    }

    #[test]
    fn fit_to_width_never_splits_a_zwj_sequence_mid_cluster() {
        // #274 review round 6: truncating by raw `char` could cut a ZWJ
        // sequence in half, leaving a dangling joiner or base codepoint
        // with no join partner -- the review's own "truncation can also
        // split a sequence" finding.
        let truncated = fit_to_width("👩‍💻abc", 3);
        assert_eq!(
            display_width(&truncated),
            3,
            "truncated={truncated:?} must measure exactly 3 columns"
        );
        assert!(
            truncated.starts_with("👩‍💻") || !truncated.contains('\u{200D}'),
            "must never contain a dangling ZWJ with no join partner: {truncated:?}"
        );

        // When the budget can't even fit the cluster once ellipsis is
        // reserved, the whole cluster must be dropped, not split.
        let too_narrow = fit_to_width("👩‍💻abc", 1);
        assert!(
            !too_narrow.contains('\u{200D}'),
            "a 1-column budget can't fit any part of the cluster: {too_narrow:?}"
        );
    }

    #[test]
    fn table_cells_with_zwj_and_skin_tone_emoji_never_exceed_the_terminal_width() {
        // #274 review round 6: the same end-to-end property the variation-
        // selector regression above checks, for the two other emoji-
        // forming join mechanisms the review flagged.
        use mikui_core::components::{Table, TableCell, TableRow as CoreTableRow};

        let build = || {
            Mikui::new()
                .child(Table::new().row(CoreTableRow::new().cell(TableCell::text("👩‍💻👍🏽xy"))))
        };

        for term_width in 1..=10usize {
            let app = build();
            let mut layout = Vec::new();
            let mut selectables = Vec::new();
            walk_tree_with_width(
                app.tree(),
                &mut layout,
                &mut selectables,
                ScrollWindow::default(),
                term_width,
            );

            for line in &layout {
                if let Line::TableRow(text) = line {
                    let width = display_width(text.as_str());
                    assert!(
                        width <= term_width,
                        "term_width={term_width} produced a {width}-column-wide \
                         line: {text:?}"
                    );
                }
            }
        }
    }

    fn captioned(app: &Mikui, width: usize) -> Vec<String> {
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            width,
        );
        layout
            .iter()
            .map(|line| match line {
                Line::TableRow(s) => format!("row     {s}"),
                Line::Muted(s) => format!("caption {s}"),
                other => format!("{other:?}"),
            })
            .collect()
    }

    fn invoices(caption: impl Into<mikui_core::components::TableCaption>) -> Mikui {
        use mikui_core::components::{Table, TableCell, TableRow as CoreTableRow};

        Mikui::new().child(
            Table::new()
                .caption(caption)
                .row(CoreTableRow::new().cell(TableCell::text("abcdefghij"))),
        )
    }

    #[test]
    fn a_tables_caption_is_centred_under_its_rows() {
        assert_eq!(
            captioned(&invoices("Paid"), 10),
            ["row     abcdefghij", "caption    Paid", "Spacer"]
        );
    }

    #[test]
    fn a_long_caption_wraps_within_the_table() {
        assert_eq!(
            captioned(&invoices("Recent invoices of ours, unquestionably"), 10),
            [
                "row     abcdefghij",
                "caption   Recent",
                "caption  invoices",
                "caption  of ours,",
                "caption unquestion",
                "caption    ably",
                "Spacer",
            ]
        );
    }

    #[test]
    fn a_captions_wide_characters_take_two_columns() {
        assert_eq!(
            captioned(&invoices("請求書 一覧表示中"), 10),
            [
                "row     abcdefghij",
                "caption   請求書",
                "caption 一覧表示中",
                "Spacer",
            ]
        );
    }

    #[test]
    fn a_caption_with_an_unknown_terminal_width_stays_within_the_table() {
        let lines = captioned(&invoices("Paid"), usize::MAX);
        assert_eq!(lines[1], "caption    Paid", "{lines:?}");
    }

    #[test]
    fn a_table_with_only_a_caption_prints_it() {
        use mikui_core::components::Table;

        let app = Mikui::new().child(Table::new().caption("Paid"));
        assert_eq!(captioned(&app, 10), ["caption    Paid", "Spacer"]);
        let empty = Mikui::new().child(Table::new().caption(""));
        assert_eq!(captioned(&empty, 10), Vec::<String>::new());
    }

    #[test]
    fn a_captioned_table_without_a_visible_cell_prints_only_its_caption() {
        use mikui_core::components::{Table, TableRow as CoreTableRow};

        let app = |caption: &str| {
            Mikui::new().child(
                Table::new()
                    .header(CoreTableRow::new())
                    .row(CoreTableRow::new())
                    .caption(caption),
            )
        };
        assert_eq!(captioned(&app("Paid"), 10), ["caption    Paid", "Spacer"]);
        assert_eq!(captioned(&app(""), 10), Vec::<String>::new());
    }

    #[test]
    fn a_hidden_caption_prints_nothing() {
        use mikui_core::components::{Table, TableCaption};

        // 10 columns are 80px, below `md`.
        for class in ["hidden", "hidden md:block"] {
            let caption = || TableCaption::text("Paid").class(class);
            assert_eq!(
                captioned(&invoices(caption()), 10),
                ["row     abcdefghij", "Spacer"]
            );
            let alone = Mikui::new().child(Table::new().caption(caption()));
            assert_eq!(captioned(&alone, 10), Vec::<String>::new());
        }
    }

    #[test]
    fn a_dimmed_tables_caption_is_dimmed() {
        let mut app = invoices("Paid");
        let table = app.tree().get(app.tree().root()).unwrap().children[0];
        app.tree_mut().set_opacity(table, 0.5);
        assert!(captioned(&app, 10)[1].starts_with("Dimmed(Muted("));
    }

    #[test]
    fn an_empty_table_produces_no_lines() {
        use mikui_core::components::Table;

        let app = Mikui::new().child(Table::new());

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
        );

        assert!(
            layout.is_empty(),
            "a Table with no rows at all must not emit any lines, got {layout:?}"
        );
    }

    #[test]
    fn a_table_cells_badge_child_flattens_to_its_label_not_an_empty_cell() {
        // Review round 2: `cell_display_text`'s generic fallback only
        // recurses into children — a `"badge"` `NodeKind::Custom` node
        // (#580) stores its text in a `label` prop instead, so
        // `TableCell::new().child(Badge::new("Active"))` rendered an empty
        // cell before this fix (it has no `Text` child for the fallback to
        // find).
        use mikui_core::components::{Badge, Table, TableCell, TableRow as CoreTableRow};

        let app = Mikui::new().child(
            Table::new().row(
                CoreTableRow::new()
                    .cell(TableCell::text("Ada"))
                    .cell(TableCell::new().child(Badge::new("Active"))),
            ),
        );

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
        );

        let expected = format_table_row(&["Ada".into(), "Active".into()], &[3, 6]);
        assert!(
            layout.contains(&Line::TableRow(expected)),
            "expected the badge's own label to appear in its cell, got {layout:?}"
        );
    }

    #[test]
    fn a_dimmed_ancestors_table_rows_and_rule_come_back_wrapped_in_line_dimmed() {
        // Review round 2: `push_table_lines` dropped the accumulated `#267`
        // opacity on the floor — a `Table` under a faded ancestor rendered
        // at full brightness while every sibling around it dimmed. Every
        // other content-bearing `Line` this module pushes (`Text`/`Image`/
        // `Badge`/etc.) already goes through `dim_if_transparent`; a
        // `Table`'s header/body/footer rows and its header/body rule must
        // too.
        use mikui_core::components::{Table, TableCell, TableRow as CoreTableRow};

        let mut app = Mikui::new().child(
            Table::new()
                .header(CoreTableRow::new().cell(TableCell::header_text("Name")))
                .row(CoreTableRow::new().cell(TableCell::text("Ada"))),
        );
        let table_id = app.tree().get(app.tree().root()).unwrap().children[0];
        app.tree_mut().set_opacity(table_id, 0.5);

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
        );

        assert!(
            layout
                .iter()
                .all(|line| matches!(line, Line::Dimmed(_) | Line::Spacer)),
            "every table line under a faded ancestor must come back wrapped \
             in Line::Dimmed, got {layout:?}"
        );
        assert!(layout
            .iter()
            .any(|line| matches!(line, Line::Dimmed(inner) if matches!(inner.as_ref(), Line::TableHeaderRow(_)))));
        assert!(layout
            .iter()
            .any(|line| matches!(line, Line::Dimmed(inner) if matches!(inner.as_ref(), Line::TableRule(_)))));
        assert!(layout
            .iter()
            .any(|line| matches!(line, Line::Dimmed(inner) if matches!(inner.as_ref(), Line::TableRow(_)))));
    }

    #[test]
    fn cross_row_column_widths_are_negotiated_once_across_every_row_not_per_row() {
        // The console's own column negotiation (#274's AC #2/#3, since
        // `mikui-layout`'s px-based box budget never reaches here — see
        // `push_table_lines`'s own doc comment): every row's widths get
        // negotiated together, once, before any row is formatted — the
        // terminal-native analogue of what `mikui_layout::flex::
        // layout_table` (review round 3) now does for the px-based
        // backends. A short cell in one row and a long cell in the same
        // column of another row must still both come back padded/
        // truncated to the exact same negotiated width.
        use mikui_core::components::{Table, TableCell, TableRow as CoreTableRow};

        let app = Mikui::new().child(
            Table::new()
                .header(
                    CoreTableRow::new()
                        .cell(TableCell::header_text("Name"))
                        .cell(TableCell::header_text("Status")),
                )
                .row(
                    CoreTableRow::new()
                        .cell(TableCell::text("Al"))
                        .cell(TableCell::text("Active")),
                )
                .row(
                    CoreTableRow::new()
                        .cell(TableCell::text("Alexandria Hopkins"))
                        .cell(TableCell::text("Invited")),
                ),
        );

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            120,
        );

        let separator_at = |line: &str| line.find(TABLE_COLUMN_SEPARATOR).unwrap();
        let rows: Vec<&str> = layout
            .iter()
            .filter_map(|line| match line {
                Line::TableHeaderRow(s) | Line::TableRow(s) => Some(s.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(rows.len(), 3, "header + two body rows");

        let first_column_width = separator_at(rows[0]);
        for row in &rows[1..] {
            assert_eq!(
                separator_at(row),
                first_column_width,
                "every row's first column must share the one negotiated width, \
                 not size itself independently: {rows:?}"
            );
        }
        // The widest cell in column 0 is "Alexandria Hopkins" (18 columns)
        // — every row's separator must land there, including the header's
        // much shorter "Name".
        assert_eq!(first_column_width, 18);
    }

    #[test]
    fn a_table_row_shows_toggle_slider_segmented_select_and_image_content_not_blank_cells() {
        // Review round 3: `cell_display_text`'s fallback only ever walked
        // children, so `Toggle`/`Slider`/`SegmentedSelect` (state lives in
        // props) and `Image` (not text at all) all rendered as empty
        // cells. Mirrors the review's own reproduction row: a checked
        // toggle labelled "Enabled", a slider at 42, and an image.
        use mikui_core::components::{
            Image, SegmentedSelect, Slider, Table, TableCell, TableRow as CoreTableRow, Toggle,
        };

        let app = Mikui::new().child(
            Table::new().row(
                CoreTableRow::new()
                    .cell(TableCell::new().child(Toggle::new().label("Enabled").checked(true)))
                    .cell(TableCell::new().child(Slider::new().min(0.0).max(100.0).value(42.0)))
                    .cell(
                        TableCell::new()
                            .child(mikui_core::components::Progress::new("Copy").value(25.0)),
                    )
                    .cell(
                        TableCell::new()
                            .child(SegmentedSelect::new().option("A").option("B").selected(1)),
                    )
                    .cell(TableCell::new().child(Image::from_texture(
                        mikui_runtime::TextureHandle(1),
                        16,
                        8,
                    ))),
            ),
        );

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            120,
        );

        let row = layout
            .iter()
            .find_map(|line| match line {
                Line::TableRow(s) => Some(s.as_str()),
                _ => None,
            })
            .expect("the table must emit exactly one body row");

        assert!(row.contains("Copy [") && row.contains("25%"), "{row}");
        assert!(
            row.contains("[x] Enabled"),
            "the toggle's checked state and label must appear, got {row:?}"
        );
        assert!(
            row.contains("42"),
            "the slider's value must appear, got {row:?}"
        );
        assert!(
            row.contains("[B]"),
            "the segmented select's selected option must appear, got {row:?}"
        );
        assert!(
            row.contains("[image 16x8]"),
            "the image's dimensions must appear, got {row:?}"
        );
    }

    #[test]
    fn a_flex_1_column_grows_to_fill_leftover_terminal_width_like_wgpu_would() {
        // #274 review round 8: "The column-sizing acceptance criterion
        // also remains unresolved... Route sizing through F1" — before
        // this round, `push_table_lines` computed its own widths purely
        // from cell *content*, with no concept of `flex-1`/`w-*`/
        // `shrink-0` at all, so a `flex-1` column never grew past its own
        // tiny content width the way the exact same tree already does on
        // `mikui-graphics` (and now, via `mikui_layout::table_column_widths`,
        // here too). Two columns: a one-character `flex-1` cell and a
        // fixed `w-10` (40px = 5 columns at this crate's 8px/column
        // scale) cell, in a terminal wide enough that the `flex-1`
        // column must visibly grow to absorb the difference rather than
        // sitting flush against its own 1-character content.
        use mikui_core::components::{Table, TableCell, TableRow as CoreTableRow};

        let app = Mikui::new().child(
            Table::new().row(
                CoreTableRow::new()
                    .cell(TableCell::new().class("flex-1").child(Text::new("A")))
                    .cell(TableCell::new().class("w-10").child(Text::new("B"))),
            ),
        );

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        // 30-column terminal, one 3-column separator between the two
        // cells reserved first (see `push_table_lines`'s own comment) —
        // 27 columns of content budget, split as `w-10`'s fixed 5 columns
        // plus `flex-1`'s remaining 22.
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            30,
        );

        let row = layout
            .iter()
            .find_map(|line| match line {
                Line::TableRow(s) => Some(s.as_str()),
                _ => None,
            })
            .expect("the table must emit exactly one body row");
        let (col0, rest) = row
            .split_once(TABLE_COLUMN_SEPARATOR)
            .expect("two columns must be separated by the table's own separator");

        assert_eq!(
            col0,
            format!("A{}", " ".repeat(21)),
            "the flex-1 column must grow to 22 columns (1-char content \
             plus 21 columns of grown space), not stay at its own \
             1-character content width, got column 0 = {col0:?}"
        );
        assert_eq!(
            rest, "B    ",
            "the w-10 column must render at its own fixed 5 columns \
             (40px / 8px-per-column), got column 1 = {rest:?}"
        );
    }

    #[test]
    fn a_max_w_10_cells_column_stays_at_its_5_column_ceiling_even_with_wide_content() {
        // #274 review round 8 adversarial follow-up: an earlier version
        // of this fix widened F1's own per-column result back out to
        // whatever `cell_display_text`'s flattened string needed (a
        // `max(F1, content)` floor, meant only to cover `Image`'s own
        // real-pixel-vs-stub mismatch) — but that floor just as easily
        // widened straight past a genuine `max-w-*` ceiling the moment a
        // cell's own text was wider than it, silently reintroducing the
        // review's own "Console computes its own widths" finding for
        // this case too. A `max-w-10` cell (40px = 5 columns at this
        // crate's 8px/column scale) holding a 16-character word, in a
        // terminal with ample room, must still render at 5 columns, not
        // 16.
        use mikui_core::components::{Table, TableCell, TableRow as CoreTableRow};

        let app = Mikui::new().child(
            Table::new().row(
                CoreTableRow::new().cell(
                    TableCell::new()
                        .class("max-w-10")
                        .child(Text::new("XXXXXXXXXXXXXXXX")),
                ),
            ),
        );
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
        );
        let row = layout
            .iter()
            .find_map(|line| match line {
                Line::TableRow(s) => Some(s.as_str()),
                _ => None,
            })
            .expect("the table must emit exactly one body row");
        assert_eq!(
            display_width(row),
            5,
            "the max-w-10 cell's one column must stay at its own 5-column \
             ceiling even though its content is wider, got {row:?}"
        );
    }

    #[test]
    fn a_plain_table_in_a_wide_terminal_keeps_its_columns_at_their_content() {
        use mikui_core::components::{Table, TableCell, TableRow as CoreTableRow};

        let row = |cells: [&str; 3]| {
            cells.iter().fold(CoreTableRow::new(), |row, text| {
                row.cell(TableCell::new().child(Text::new(*text)))
            })
        };
        let app = Mikui::new().child(
            Table::new()
                .header(row(["Name", "Role", "Id"]))
                .row(row(["Ada Lovelace", "Owner", "1"]))
                .row(row(["Grace", "Member", "200"])),
        );
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            120,
        );
        let lines: Vec<&str> = layout
            .iter()
            .filter_map(|line| match line {
                Line::TableHeaderRow(s) | Line::TableRow(s) | Line::TableRule(s) => {
                    Some(s.as_str())
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            lines,
            [
                "Name         │ Role   │ Id ",
                "───────────────────────────",
                "Ada Lovelace │ Owner  │ 1  ",
                "Grace        │ Member │ 200",
            ]
        );
    }

    #[test]
    fn a_table_with_a_header_a_footer_and_a_long_text_prints_the_same_lines() {
        use mikui_core::components::{Table, TableCell, TableRow as CoreTableRow};

        let row = |cells: [&str; 2]| {
            cells.iter().fold(CoreTableRow::new(), |row, text| {
                row.cell(TableCell::new().child(Text::new(*text)))
            })
        };
        let app = Mikui::new().child(
            Table::new()
                .header(row(["Name", "Note"]))
                .row(row([
                    "Ada",
                    "wrote the first program for an engine that was never built",
                ]))
                .footer_row(row(["Total", "1"])),
        );
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            40,
        );
        let lines: Vec<String> = layout
            .iter()
            .map(|line| match line {
                Line::TableHeaderRow(s) => format!("header {s}"),
                Line::TableRow(s) => format!("row    {s}"),
                Line::TableRule(s) => format!("rule   {s}"),
                Line::TableFooterRow(s) => format!("footer {s}"),
                other => format!("{other:?}"),
            })
            .collect();
        assert_eq!(
            lines,
            [
                "header Name  │ Note                            ",
                "rule   ────────────────────────────────────────",
                "row    Ada   │ wrote the first program for an …",
                "footer Total │ 1                               ",
                "Spacer",
            ]
        );
    }

    #[test]
    fn console_table_column_widths_agree_with_compute_layouts_own_cell_widths() {
        // #274 review round 8: the acceptance criterion's own wording —
        // "so Web, Console and WGPU agree" — checked end to end through
        // the real rendering path (`walk_tree_with_width` →
        // `push_table_lines`, not `table_column_widths` called directly
        // the same way `push_table_lines` itself does, which could never
        // catch a bug *inside* `push_table_lines`'s own use of that
        // result — e.g. the round-8 adversarial follow-up's `max(F1,
        // content)` floor, which this exact test (before being rewritten
        // this way) passed right through). A two-column table, one
        // narrow terminal (forces real shrinking, not just the easy
        // unconstrained-grow case), compared against `compute_layout` —
        // an independent reference computed from the table's `NodeId`
        // directly, not by re-deriving it from `table_column_widths`.
        use mikui_core::components::{Table, TableCell, TableRow as CoreTableRow};
        use mikui_layout::{compute_layout, Size};

        let app = Mikui::new().child(
            Table::new().row(
                CoreTableRow::new()
                    .cell(TableCell::new().child(Text::new("a long first column of text")))
                    .cell(TableCell::new().child(Text::new("a long second column of text"))),
            ),
        );
        let tree = app.tree();
        let table_id = tree.get(tree.root()).expect("root must exist").children[0];

        let available_columns = 30usize;
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            tree,
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            available_columns,
        );
        let row = layout
            .iter()
            .find_map(|line| match line {
                Line::TableRow(s) => Some(s.as_str()),
                _ => None,
            })
            .expect("the table must emit exactly one body row");
        let via_push_table_lines: Vec<usize> = row
            .split(TABLE_COLUMN_SEPARATOR)
            .map(display_width)
            .collect();

        // Independent reference: `compute_layout` directly, against the
        // real terminal width (`available_columns`, minus the one
        // separator's own reserved space — the same budget `push_table_
        // lines` itself negotiates against), with no call through
        // `table_column_widths` at all.
        let sep_width = display_width(TABLE_COLUMN_SEPARATOR);
        let available_px = (available_columns - sep_width) as f32 * crate::measure::COLUMN_PX;
        let layout_result = compute_layout(
            tree,
            Size::new(available_px, 600.0),
            &crate::measure::ConsoleMeasure,
        );
        let table_node = tree.get(table_id).expect("table must exist");
        let section_id = table_node.children[0];
        let row_id = tree.get(section_id).expect("section must exist").children[0];
        let row_node = tree.get(row_id).expect("row must exist");
        let via_compute_layout: Vec<usize> = row_node
            .children
            .iter()
            .map(|&cell_id| {
                (layout_result.get(cell_id).unwrap().size.width / crate::measure::COLUMN_PX).floor()
                    as usize
            })
            .collect();

        assert_eq!(
            via_push_table_lines, via_compute_layout,
            "the columns push_table_lines actually renders must match \
             compute_layout's own independently-derived cell widths \
             (floored to whole columns), given the identical measurer"
        );
    }

    #[test]
    fn a_table_cell_containing_a_menu_list_shows_its_items_not_a_blank_cell() {
        // #274 review round 8: same class of gap as round 3's toggle/
        // slider/segmented_select fix — `MenuList` stores its item
        // labels in `props` ("menu_list"), not a `Text` child, so
        // `cell_display_text`'s children-walking fallback rendered it
        // as an empty string. Reproduces the review's own repro
        // exactly: a MenuList with "Open" and "Save" items, standalone
        // first (to confirm the baseline still works) then inside a
        // Table cell.
        use mikui_core::components::{MenuList, Table, TableCell, TableRow as CoreTableRow};

        let standalone = Mikui::new().child(MenuList::new().item("Open").item("Save"));
        let mut standalone_layout = Vec::new();
        let mut standalone_selectables = Vec::new();
        walk_tree_with_width(
            standalone.tree(),
            &mut standalone_layout,
            &mut standalone_selectables,
            ScrollWindow::default(),
            80,
        );
        assert_eq!(
            standalone_selectables.len(),
            2,
            "a standalone MenuList must still render both items as \
             selectable rows"
        );

        let app = Mikui::new().child(
            Table::new().row(
                CoreTableRow::new()
                    .cell(TableCell::new().child(MenuList::new().item("Open").item("Save"))),
            ),
        );
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
        );

        let row = layout
            .iter()
            .find_map(|line| match line {
                Line::TableRow(s) => Some(s.as_str()),
                _ => None,
            })
            .expect("the table must emit exactly one body row");
        assert!(
            row.contains("Open") && row.contains("Save"),
            "both menu items must appear in the cell's flattened text, \
             got {row:?}"
        );
    }

    #[test]
    fn a_multiline_cell_value_is_sanitized_to_one_printable_line() {
        // Review round 3 (P2): a cell's flattened text can contain
        // whatever control characters its source `Text` content does —
        // `push_table_lines` printed a literal embedded newline/tab,
        // moving the terminal cursor and corrupting every row's alignment
        // after it, even though its *measured* width only ever accounted
        // for the printable prefix.
        use mikui_core::components::{Table, TableCell, TableRow as CoreTableRow};

        let app = Mikui::new().child(
            Table::new().row(
                CoreTableRow::new()
                    .cell(TableCell::text("first\nsecond"))
                    .cell(TableCell::text("a\tb")),
            ),
        );

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            120,
        );

        let row = layout
            .iter()
            .find_map(|line| match line {
                Line::TableRow(s) => Some(s.as_str()),
                _ => None,
            })
            .expect("the table must emit exactly one body row");

        assert!(
            !row.chars().any(|c| c.is_control()),
            "a table row must never contain a raw control character, got {row:?}"
        );
        assert!(
            row.contains("first second"),
            "the newline must become a space, not vanish or split the row, got {row:?}"
        );
        assert!(
            row.contains("a b"),
            "the tab must become a space too, got {row:?}"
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
            walk_tree_with_width(
                app.tree(),
                &mut layout,
                &mut selectables,
                scroll_of(page),
                80,
            );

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
        walk_tree_with_width(app.tree(), &mut layout, &mut selectables, scroll_of(0), 80);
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
        walk_tree_with_width(app.tree(), &mut layout, &mut selectables, scroll_of(1), 80);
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
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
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

    /// Same collision class `scroll_area_toggle_does_not_collide_with_an_
    /// outside_controls_index` guards against (#581: `push_scroll_area_
    /// lines`'s remap `match` must also carry a `Line::Checkbox` arm).
    #[test]
    fn scroll_area_checkbox_does_not_collide_with_an_outside_controls_index() {
        use mikui_core::components::Checkbox;

        let app = Mikui::new()
            .child(Checkbox::new().default_checked(true))
            .child(
                mikui_core::components::ScrollArea::new()
                    .child(Checkbox::new().default_checked(false)),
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
            "both the outside and the inside checkbox must get their own \
             real, global selectable"
        );
        let checkbox_lines: Vec<usize> = layout
            .iter()
            .filter_map(|l| match l {
                Line::Checkbox(i) => Some(*i),
                _ => None,
            })
            .collect();
        assert_eq!(checkbox_lines.len(), 2);
        assert_ne!(
            checkbox_lines[0], checkbox_lines[1],
            "the inside checkbox must not collide with the outside checkbox's index"
        );

        let Selectable::Checkbox(outside) = &selectables[checkbox_lines[0]] else {
            panic!("expected the outside row to be a Checkbox selectable")
        };
        let Selectable::Checkbox(inside) = &selectables[checkbox_lines[1]] else {
            panic!("expected the inside row to be a Checkbox selectable")
        };
        assert!(outside.checked);
        assert!(!inside.checked);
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
        walk_tree_with_width(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            80,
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

    #[test]
    fn walk_children_builds_one_textarea_selectable_with_one_line_per_row() {
        use mikui_core::components::Textarea;

        let app = Mikui::new().child(Textarea::new("abc").rows(3).placeholder("Type here"));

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
            1,
            "a multi-row Textarea must still be exactly one Selectable"
        );
        let Selectable::Textarea(field) = &selectables[0] else {
            panic!("expected a Textarea selectable")
        };
        assert_eq!(field.value, "abc");
        assert_eq!(field.caret, "abc".len());
        assert_eq!(field.rows, 3);
        assert_eq!(field.placeholder, "Type here");
        assert!(!field.disabled);

        let rows: Vec<(usize, u32)> = layout
            .iter()
            .filter_map(|l| match l {
                Line::Textarea(index, row) => Some((*index, *row)),
                _ => None,
            })
            .collect();
        assert_eq!(
            rows,
            vec![(0, 0), (0, 1), (0, 2)],
            "exactly `rows` lines, all sharing the same selectable index, in order"
        );
    }

    /// Same collision `scroll_area_checkbox_does_not_collide_with_an_
    /// outside_controls_index` guards against, for `Textarea` — plus the
    /// extra invariant that a multi-row `Textarea`'s remap must not split
    /// its own rows into separate selectables (see `Line::Textarea`'s own
    /// doc and `push_scroll_area_lines`'s `textarea_remap` cache).
    #[test]
    fn scroll_area_textarea_does_not_collide_with_an_outside_controls_index() {
        use mikui_core::components::Textarea;

        let app = Mikui::new().child(Textarea::new("outside").rows(2)).child(
            mikui_core::components::ScrollArea::new().child(Textarea::new("inside").rows(2)),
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
            "both the outside and the inside textarea must get their own \
             real, global selectable — the inside one's rows must not \
             fragment into more than one"
        );
        let textarea_lines: Vec<usize> = layout
            .iter()
            .filter_map(|l| match l {
                Line::Textarea(i, _) => Some(*i),
                _ => None,
            })
            .collect();
        assert_eq!(
            textarea_lines,
            vec![0, 0, 1, 1],
            "2 rows per textarea, each pair sharing one index"
        );

        let Selectable::Textarea(outside) = &selectables[0] else {
            panic!("expected the outside row to be a Textarea selectable")
        };
        let Selectable::Textarea(inside) = &selectables[1] else {
            panic!("expected the inside row to be a Textarea selectable")
        };
        assert_eq!(outside.value, "outside");
        assert_eq!(inside.value, "inside");
    }

    /// Same collision `scroll_area_checkbox_does_not_collide_with_an_
    /// outside_controls_index` guards against, for `Tabs` and `Select`
    /// (review follow-up: `push_scroll_area_lines`'s remap `match` was
    /// missing both arms, so either variant inside a `ScrollArea` fell
    /// through to `other => other.clone()`, kept its scoped-local index
    /// as if already global, and either resolved to the wrong
    /// `Selectable` or panicked once that index ran past `selectables`'s
    /// real length).
    #[test]
    fn scroll_area_tabs_and_select_do_not_collide_with_an_outside_controls_index() {
        use mikui_core::components::{Select, Tabs};
        use mikui_core::prelude::{Text, View};

        let app = Mikui::new()
            .child(
                Tabs::new()
                    .tab("Account", View::new().child(Text::new("account")))
                    .tab("Password", View::new().child(Text::new("password"))),
            )
            .child(
                mikui_core::components::ScrollArea::new()
                    .child(
                        Tabs::new()
                            .tab("General", View::new().child(Text::new("general")))
                            .tab("Advanced", View::new().child(Text::new("advanced")))
                            .default_selected(1),
                    )
                    .child(
                        Select::new()
                            .option("Light")
                            .option("Dark")
                            .option("System")
                            .selected(2),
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

        assert_eq!(
            selectables.len(),
            3,
            "the outside tabs bar plus both inside controls must each get \
             their own real, global selectable"
        );
        let tabs_lines: Vec<usize> = layout
            .iter()
            .filter_map(|l| match l {
                Line::Tabs(i) => Some(*i),
                _ => None,
            })
            .collect();
        assert_eq!(
            tabs_lines.len(),
            2,
            "both tabs bars must have a Line::Tabs row"
        );
        assert_ne!(
            tabs_lines[0], tabs_lines[1],
            "the inside tabs bar must not collide with the outside one's index"
        );
        let Selectable::Tabs(outside) = &selectables[tabs_lines[0]] else {
            panic!("expected the outside row to be a Tabs selectable")
        };
        let Selectable::Tabs(inside) = &selectables[tabs_lines[1]] else {
            panic!("expected the inside row to be a Tabs selectable")
        };
        assert_eq!(outside.labels, vec!["Account", "Password"]);
        assert_eq!(outside.selected, 0);
        assert_eq!(inside.labels, vec!["General", "Advanced"]);
        assert_eq!(
            inside.selected, 1,
            "the inside tabs bar's own selection, independent of the outside one"
        );

        let select_line = layout
            .iter()
            .find_map(|l| match l {
                Line::Select(i) => Some(*i),
                _ => None,
            })
            .expect("the inside Select must have a Line::Select row");
        assert!(
            selectables.get(select_line).is_some(),
            "a remapped Select's global index must resolve in selectables"
        );
        let Selectable::Select(select) = &selectables[select_line] else {
            panic!("expected a Select selectable")
        };
        assert_eq!(select.options, vec!["Light", "Dark", "System"]);
        assert_eq!(select.selected, 2);
    }
}
