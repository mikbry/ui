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
    /// that later reuses the same slot.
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

/// Console-side projection of a `"select"` `NodeKind::Custom` node
/// (#581). Unlike `mikui-wgpu`/`mikui-web`, which give `Select` a real
/// disclosure list (an in-flow expanding list / a native `<select>`
/// respectively), this backend has no mouse and no floating popover to
/// open — so, like [`ConsoleRadioGroup`]/[`ConsoleSegmentedSelect`]
/// above, it renders as a single cycling row: Left/Right calls
/// `mikui_core::components::select::select_next`/`select_previous`
/// directly, which always commits immediately and never opens a list at
/// all (see that function's own doc). This struct therefore carries no
/// `open`/`highlighted` field — this backend never sets either to
/// anything but their already-closed defaults.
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
    Checkbox(ConsoleCheckbox),
    Slider(ConsoleSlider),
    SegmentedSelect(ConsoleSegmentedSelect),
    RadioGroup(ConsoleRadioGroup),
    Tabs(ConsoleTabs),
    Select(ConsoleSelect),
    Textarea(ConsoleTextarea),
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
            Selectable::Checkbox(_) => None,
            Selectable::Slider(_) => None,
            Selectable::SegmentedSelect(_) => None,
            Selectable::RadioGroup(_) => None,
            Selectable::Tabs(_) => None,
            Selectable::Select(_) => None,
            Selectable::Textarea(_) => None,
        }
    }

    pub fn label(&self) -> &str {
        match self {
            Selectable::Button(button) => &button.label,
            Selectable::MenuItem(item) => &item.label,
            Selectable::TextField(field) => &field.value,
            Selectable::Toggle(toggle) => &toggle.label,
            Selectable::Checkbox(_) => "",
            Selectable::Slider(_) => "",
            Selectable::SegmentedSelect(select) => select
                .options
                .get(select.selected)
                .map(String::as_str)
                .unwrap_or(""),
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
        ) || matches!(
            self,
            Selectable::RadioGroup(group) if !group.disabled
        ) || matches!(
            self,
            Selectable::Tabs(tabs) if !tabs.disabled
        ) || matches!(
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
            Selectable::TextField(field) => field.scroll_area,
            Selectable::Toggle(toggle) => toggle.scroll_area,
            Selectable::Checkbox(checkbox) => checkbox.scroll_area,
            Selectable::Slider(slider) => slider.scroll_area,
            Selectable::SegmentedSelect(select) => select.scroll_area,
            Selectable::RadioGroup(group) => group.scroll_area,
            Selectable::Textarea(textarea) => textarea.scroll_area,
            Selectable::Tabs(tabs) => tabs.scroll_area,
            Selectable::Select(select) => select.scroll_area,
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
            Selectable::Checkbox(checkbox) => SelectableId::Node(checkbox.node),
            Selectable::Slider(slider) => SelectableId::Node(slider.node),
            Selectable::SegmentedSelect(select) => SelectableId::Node(select.node),
            Selectable::RadioGroup(group) => SelectableId::Node(group.node),
            Selectable::Textarea(textarea) => SelectableId::Node(textarea.node),
            Selectable::Tabs(tabs) => SelectableId::Node(tabs.node),
            Selectable::Select(select) => SelectableId::Node(select.node),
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
    /// A `SegmentedSelect` row (#580/#598), referencing its
    /// [`Selectable::SegmentedSelect`] in the same unified cursor space —
    /// see [`ConsoleSlider`]'s own doc for the same Left/Right-adjusts
    /// split.
    SegmentedSelect(usize),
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
    /// list, unlike `mikui-wgpu`/`mikui-web`'s own renderers for it.
    Select(usize),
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
            NodeKind::Custom { type_name, .. } if type_name == "separator" => {
                layout.push(dim_if_transparent(Line::Separator, opacity));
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
            NodeKind::Custom { type_name, props } if type_name == "select" => {
                let index = selectables.len();
                selectables.push(Selectable::Select(ConsoleSelect {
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
                layout.push(Line::Select(index));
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

    // #581: unlike every other `Line`-to-`Selectable` pairing here, a
    // `Textarea`'s `rows` lines all share one local index (see
    // `Line::Textarea`'s own doc) — a plain per-line `remap_selectable`
    // call would push a fresh copy of that one `ConsoleTextarea` into
    // `selectables` for every row, splitting what must stay one shared
    // control into `rows` unrelated ones. This cache remaps a given
    // local index to its new global one exactly once, on that
    // `Textarea`'s first row, and every later row of the same control
    // (on the same page — this cache lives only for the duration of one
    // `push_scroll_area_lines` call) reuses it.
    let mut textarea_remap: std::collections::HashMap<usize, usize> =
        std::collections::HashMap::new();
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
            Line::Checkbox(i) => {
                remap_selectable(*i, &scoped_selectables, selectables, Line::Checkbox)
            }
            Line::Slider(i) => remap_selectable(*i, &scoped_selectables, selectables, Line::Slider),
            Line::SegmentedSelect(i) => {
                remap_selectable(*i, &scoped_selectables, selectables, Line::SegmentedSelect)
            }
            Line::RadioGroup(i) => {
                remap_selectable(*i, &scoped_selectables, selectables, Line::RadioGroup)
            }
            Line::Tabs(i) => remap_selectable(*i, &scoped_selectables, selectables, Line::Tabs),
            Line::Select(i) => remap_selectable(*i, &scoped_selectables, selectables, Line::Select),
            Line::Textarea(i, row) => {
                let global_index = *textarea_remap.entry(*i).or_insert_with(|| {
                    let global_index = selectables.len();
                    selectables.push(scoped_selectables[*i].clone());
                    global_index
                });
                Line::Textarea(global_index, *row)
            }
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

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::{
        Badge, BadgeVariant, Button, MenuList, Mikui, Separator, Text, TextField, View,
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
    fn walk_tree_produces_a_checkbox_selectable_carrying_its_node_id() {
        // #581: like `Toggle`, a `Checkbox` carries its live `NodeId` (so
        // `activate_selected`'s special case can write back to it) and
        // never has a precomputed action to fire.
        use mikui_core::components::Checkbox;

        let app = Mikui::new().child(Checkbox::new().checked(true).indeterminate(false));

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
                Selectable::Checkbox(_) => panic!("expected only menu items"),
                Selectable::Slider(_) => panic!("expected only menu items"),
                Selectable::SegmentedSelect(_) => panic!("expected only menu items"),
                Selectable::RadioGroup(_) => panic!("expected only menu items"),
                Selectable::Tabs(_) => panic!("expected only menu items"),
                Selectable::Select(_) => panic!("expected only menu items"),
                Selectable::Textarea(_) => panic!("expected only menu items"),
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
                Selectable::Checkbox(_) => panic!("expected only menu items"),
                Selectable::Slider(_) => panic!("expected only menu items"),
                Selectable::SegmentedSelect(_) => panic!("expected only menu items"),
                Selectable::RadioGroup(_) => panic!("expected only menu items"),
                Selectable::Tabs(_) => panic!("expected only menu items"),
                Selectable::Select(_) => panic!("expected only menu items"),
                Selectable::Textarea(_) => panic!("expected only menu items"),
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

    /// Same collision class `scroll_area_toggle_does_not_collide_with_an_
    /// outside_controls_index` guards against (#581: `push_scroll_area_
    /// lines`'s remap `match` must also carry a `Line::Checkbox` arm).
    #[test]
    fn scroll_area_checkbox_does_not_collide_with_an_outside_controls_index() {
        use mikui_core::components::Checkbox;

        let app = Mikui::new()
            .child(Checkbox::new().checked(true))
            .child(mikui_core::components::ScrollArea::new().child(Checkbox::new().checked(false)));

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
                            .selected(1),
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
