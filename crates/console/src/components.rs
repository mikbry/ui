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

use std::collections::HashMap;

use mikui_runtime::{
    ActionId, AppTree, ButtonVariant, NodeId, NodeKind, ResolvedStyle, TextVariant,
};

/// Console-side projection of a runtime `Button` node.
///
/// Holds the label, the variant the styling needs, the action id so the
/// navigation loop can fire the registered closure via the tree's
/// `ActionRegistry`, and the node's parsed `style` so `render()` can apply
/// a `hover:` state-variant color override while this button is selected
/// (#269).
#[derive(Clone, Debug)]
pub struct ConsoleButton {
    /// The button's own `NodeId` (#345) — part of [`Selectable::key`]'s
    /// stable identity, so the selection cursor can follow this exact
    /// control across a rebuild (e.g. a sibling `ScrollArea` paging)
    /// instead of silently landing on whatever now occupies its old flat
    /// index.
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
    /// The top-level `ScrollArea` this button is windowed by, if any
    /// (#345) — `None` outside every `ScrollArea`. See [`Selectable::
    /// scroll_area`] for how the console's keyboard cursor uses this to
    /// decide which area PageUp/PageDown targets next.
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
    /// The top-level `ScrollArea` this field is windowed by, if any
    /// (#345) — see [`ConsoleButton::scroll_area`]'s doc for what this
    /// drives.
    pub scroll_area: Option<NodeId>,
}

/// Console-side projection of one row of a `"menu_list"` `NodeKind::Custom`
/// node (written by `mikui_core::components::MenuList::lower_to_tree`).
#[derive(Clone, Debug)]
pub struct ConsoleMenuItem {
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
    /// The parent `MenuList`'s own `NodeId` — a `MenuList` lowers to one
    /// `NodeKind::Custom` node with every item folded into its `props`
    /// (`push_menu_list_lines`), so no item gets its own `NodeId`.
    /// Combined with `index`, this is [`Selectable::key`]'s stable
    /// identity for a menu item (#345).
    pub menu_node: NodeId,
    /// This item's position among its `MenuList`'s items.
    pub index: usize,
    /// The top-level `ScrollArea` this item is windowed by, if any
    /// (#345) — see [`ConsoleButton::scroll_area`]'s doc for what this
    /// drives.
    pub scroll_area: Option<NodeId>,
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
}

impl Selectable {
    /// The action to fire when this control is confirmed (Enter/Space),
    /// if any was registered. A `TextField` never has one — Enter instead
    /// toggles the run loop's typed-input edit mode (#312), handled
    /// entirely in `crate::high_level::Mikui::run`, not through the
    /// `ActionRegistry`.
    pub fn on_activate(&self) -> Option<ActionId> {
        match self {
            Selectable::Button(button) if button.disabled => None,
            Selectable::Button(button) => button.on_press,
            Selectable::MenuItem(item) => item.on_select,
            Selectable::TextField(_) => None,
        }
    }

    pub fn label(&self) -> &str {
        match self {
            Selectable::Button(button) => &button.label,
            Selectable::MenuItem(item) => &item.label,
            Selectable::TextField(field) => &field.value,
        }
    }

    /// Stable identity (#345) — unlike this control's flat index into
    /// `Mikui::selectables`, which shifts whenever a sibling top-level
    /// `ScrollArea` pages to a window with a different number of visible
    /// controls, `key()` names the same underlying tree node (or, for a
    /// `MenuList` item that has no `NodeId` of its own, its parent
    /// `MenuList` plus its item index) across any such rebuild.
    /// `Mikui::build_layout` uses it to put the selection cursor back on
    /// the exact control it was on before a rebuild, rather than whatever
    /// now happens to sit at its old index.
    pub fn key(&self) -> SelectableKey {
        match self {
            Selectable::Button(button) => SelectableKey::Node(button.node),
            Selectable::TextField(field) => SelectableKey::Node(field.node),
            Selectable::MenuItem(item) => SelectableKey::MenuItem(item.menu_node, item.index),
        }
    }

    /// The top-level `ScrollArea` this control is windowed by, if any
    /// (#345) — `None` for a control outside every `ScrollArea`. A
    /// control nested inside a `ScrollArea` that is itself inside another
    /// one reports the *outer* (top-level) area, never the inner one,
    /// matching `push_scroll_area_lines`'s "a nested `ScrollArea` renders
    /// transparently, like a plain `View`" rule — there is no per-area
    /// page for an area that was never windowed.
    ///
    /// `Mikui::sync_focus_from_selection` reads this on every Up/Down/Left/
    /// Right move to decide which area PageUp/PageDown should target next
    /// — the "which `ScrollArea` the keyboard cursor is currently inside"
    /// half of #345's focus model. `Tab`/`BackTab` are the other half,
    /// needed for an area with no interactive content of its own for the
    /// cursor to land on.
    pub fn scroll_area(&self) -> Option<NodeId> {
        match self {
            Selectable::Button(button) => button.scroll_area,
            Selectable::TextField(field) => field.scroll_area,
            Selectable::MenuItem(item) => item.scroll_area,
        }
    }
}

/// [`Selectable::key`]'s stable identity — see that method's doc.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SelectableKey {
    /// A `Button` or `TextField`, identified by its own `NodeId`.
    Node(NodeId),
    /// A `MenuList` item, identified by its parent `MenuList`'s `NodeId`
    /// plus its position among that list's items (a `MenuList` lowers to
    /// one `NodeKind::Custom` node, so individual items have no `NodeId`
    /// of their own — see [`ConsoleMenuItem::menu_node`]).
    MenuItem(NodeId, usize),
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
        /// The `ScrollArea` this indicator belongs to (#345) — lets
        /// `high_level::Mikui::render` compare it against `ConsoleApp::
        /// focused_scroll_area` and mark the focused one distinctly, the
        /// only way to tell which area `Tab`/`PageUp`/`PageDown` currently
        /// target when more than one is on screen.
        node: NodeId,
        page: usize,
        total_pages: usize,
    },
}

/// Shared per-page sizing [`walk_tree`] windows every top-level `ScrollArea`
/// against (#337) — *which* page each area shows is no longer carried here
/// (#345: that's now per-area, keyed by `NodeId`, in the `pages` map
/// `walk_tree` takes separately — see [`crate::app::ConsoleApp`]'s own
/// `scroll_pages`), only how many flattened lines make up one page, shared
/// equally by every top-level `ScrollArea` in the frame (the console has no
/// per-area *sizing* — only per-area *paging* is independent).
///
/// `Default` yields `page_lines: usize::MAX`, i.e. "show everything on one
/// page" — the right behavior for call sites (most existing tests) that
/// don't care about pagination at all.
#[derive(Clone, Copy, Debug)]
pub struct ScrollWindow {
    pub page_lines: usize,
}

impl Default for ScrollWindow {
    fn default() -> Self {
        Self {
            page_lines: usize::MAX,
        }
    }
}

/// Aggregated pagination facts [`walk_tree`] collects across every *top-
/// level* `ScrollArea` it windows (#337 round 2) — one whose own content is
/// itself not already inside another `ScrollArea`'s window; a nested one
/// renders transparently and contributes nothing here (see
/// `push_scroll_area_lines`'s doc for why).
#[derive(Clone, Debug, Default)]
pub struct ScrollStats {
    /// One entry per top-level `ScrollArea` windowed this walk, in walk
    /// order (#345) — each area's own `NodeId` plus the page it actually
    /// rendered (already clamped into `[0, total_pages)`) and its real
    /// `total_pages`. Replaces the old single global `max_total_pages`:
    /// `ConsoleApp::sync_scroll_areas` writes this back wholesale as each
    /// area's own page state, and `Mikui::run`'s `Tab`/`BackTab` handlers
    /// read the `NodeId`s to cycle `ConsoleApp::focused_scroll_area`.
    pub areas: Vec<ScrollAreaPage>,
    /// Sum, across every top-level `ScrollArea`, of its own *unwindowed*
    /// flattened content line count — i.e. how many lines its content
    /// would take with no pagination applied at all. Lets a caller work
    /// out how many of this frame's lines sit *outside* any `ScrollArea`
    /// (a heading above it, a footer below) by subtracting this (plus
    /// `areas.len()`, one `Line::ScrollIndicator` per area) from the
    /// walked layout's own length.
    pub total_scroll_content_lines: usize,
}

impl ScrollStats {
    fn record_scroll_area(
        &mut self,
        node: NodeId,
        page: usize,
        total_pages: usize,
        total_lines: usize,
    ) {
        self.areas.push(ScrollAreaPage {
            node,
            page,
            total_pages,
        });
        self.total_scroll_content_lines += total_lines;
    }
}

/// One top-level `ScrollArea`'s page state as of the last walk (#345) —
/// see [`ScrollStats::areas`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollAreaPage {
    pub node: NodeId,
    pub page: usize,
    pub total_pages: usize,
}

/// Walk an [`AppTree`] and flatten it into lines + a unified list of
/// interactive controls for the terminal renderer.
///
/// `pages` supplies each top-level `ScrollArea`'s requested page, keyed by
/// its `NodeId` (#345) — an area with no entry defaults to page 0, the
/// same default a brand-new area (one `ConsoleApp::scroll_pages` has never
/// seen before) gets. See [`ScrollStats`] for what the return value
/// reports.
pub fn walk_tree(
    tree: &AppTree,
    layout: &mut Vec<Line>,
    selectables: &mut Vec<Selectable>,
    scroll: ScrollWindow,
    pages: &HashMap<NodeId, usize>,
) -> ScrollStats {
    let mut stats = ScrollStats::default();
    let Some(root) = tree.get(tree.root()) else {
        return stats;
    };
    let ctx = WalkCtx {
        tree,
        scroll,
        pages,
    };
    walk_children(&ctx, &root.children, layout, selectables, None, &mut stats);
    stats
}

/// Bundles the three values every recursive `walk_children`/
/// `push_scroll_area_lines` call needs but never changes along the way
/// (`tree`, `scroll`, `pages`) into one reference, rather than threading
/// each separately — keeps those functions under clippy's
/// `too_many_arguments` limit alongside the two values that *do* vary per
/// call (`top_level`) or get mutated (`stats`).
struct WalkCtx<'a> {
    tree: &'a AppTree,
    scroll: ScrollWindow,
    pages: &'a HashMap<NodeId, usize>,
}

/// `top_level` is `None` while still outside any `ScrollArea` — a
/// `ScrollArea` encountered here is itself a *top-level* one and gets
/// windowed/paginated (`push_scroll_area_lines`). Once inside one,
/// recursive calls carry `Some(area_id)` — the enclosing top-level area's
/// own `NodeId` (#345), doing double duty as both "a `ScrollArea`
/// encountered from here on renders fully, transparently, same as a plain
/// `View`" (see `push_scroll_area_lines`'s doc for why double-windowing an
/// already-windowed stream is wrong rather than just a rarer case to also
/// paginate) and "any `Selectable` pushed from here on belongs to
/// `area_id`" ([`Selectable::scroll_area`]) — a control nested two
/// `ScrollArea`s deep still reports the *outer* one, since the inner one
/// was never windowed and so has no page of its own to report into.
fn walk_children(
    ctx: &WalkCtx,
    children: &[mikui_runtime::NodeId],
    layout: &mut Vec<Line>,
    selectables: &mut Vec<Selectable>,
    top_level: Option<NodeId>,
    stats: &mut ScrollStats,
) {
    for child_id in children {
        let Some(node) = ctx.tree.get(*child_id) else {
            continue;
        };
        match &node.kind {
            NodeKind::View(_) => {
                walk_children(ctx, &node.children, layout, selectables, top_level, stats);
            }
            // #337: paginated into fixed-size windows of flattened lines,
            // each followed by a `[page/total_pages]` `Line::ScrollIndicator`
            // — the terminal has no pixel-level viewport to clip against
            // (ADR 0015's "no nested-box model" rule), so this is the
            // console-native affordance in place of a real clipped
            // viewport, same "some backend-native visual cue, not pixel
            // parity" bar `Image`'s `[image WxH]` stub clears. Only while
            // `top_level` is still `None` (#337 round 2) — see this
            // function's own doc.
            NodeKind::ScrollArea(_) => match top_level {
                None => {
                    push_scroll_area_lines(
                        ctx,
                        &node.children,
                        layout,
                        selectables,
                        *child_id,
                        stats,
                    );
                }
                Some(owner) => {
                    walk_children(ctx, &node.children, layout, selectables, Some(owner), stats);
                }
            },
            NodeKind::Card(_) => {
                layout.push(Line::CardTop);
                walk_children(ctx, &node.children, layout, selectables, top_level, stats);
                layout.push(Line::CardBottom);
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
                layout.push(line);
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
                    scroll_area: top_level,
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
                    scroll_area: top_level,
                }));
                layout.push(Line::TextField(index));
            }
            NodeKind::Image(img) => {
                layout.push(Line::Image {
                    width: img.width,
                    height: img.height,
                });
                layout.push(Line::Spacer);
            }
            NodeKind::Custom { type_name, props } if type_name == "menu_list" => {
                push_menu_list_lines(props, layout, selectables, *child_id, top_level);
            }
            NodeKind::Root | NodeKind::Custom { .. } => {
                // Root is unreachable here (we started at its children). An
                // unrecognized custom node has no built-in console
                // rendering — Sprint 6+ extension registry will define a
                // general dispatch (`"menu_list"` above is the first
                // special case, added ad hoc rather than waiting on that
                // registry). For now we recurse into any children so a
                // custom container still surfaces its descendents.
                walk_children(ctx, &node.children, layout, selectables, top_level, stats);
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
/// The scratch walk passes `Some(area_id)` for its own `top_level` (#337
/// round 2, #345): a `ScrollArea` nested inside this one must not *also*
/// get windowed. Doing so used to double-paginate — this `ScrollArea`'s
/// own `start..end` slice would re-slice content that was *already*
/// sliced down to one inner page, so a later outer page could land
/// entirely past the inner area's real content (nothing but its lone
/// `ScrollIndicator` line survives, and the rest of the inner area's rows
/// become permanently unreachable). A nested `ScrollArea` instead renders
/// its full flattened content, exactly like a plain `View` — ADR 0015
/// already frames the console as a flat, no-nested-box-model view, so
/// "doesn't additionally paginate" is a natural reading of that for a
/// `ScrollArea` inside another one's window, not a workaround. `area_id`
/// (rather than `None`) is what makes every control under a doubly-nested
/// `ScrollArea` still report this (outer, actually-windowed) area via
/// [`Selectable::scroll_area`].
fn push_scroll_area_lines(
    ctx: &WalkCtx,
    children: &[mikui_runtime::NodeId],
    layout: &mut Vec<Line>,
    selectables: &mut Vec<Selectable>,
    area_id: NodeId,
    stats: &mut ScrollStats,
) {
    let mut content = Vec::new();
    let mut scoped_selectables = Vec::new();
    walk_children(
        ctx,
        children,
        &mut content,
        &mut scoped_selectables,
        Some(area_id),
        stats,
    );

    let page_lines = ctx.scroll.page_lines.max(1);
    let total_lines = content.len();
    let total_pages = total_lines.div_ceil(page_lines).max(1);
    let requested_page = ctx.pages.get(&area_id).copied().unwrap_or(0);
    let page = requested_page.min(total_pages - 1);
    stats.record_scroll_area(area_id, page, total_pages, total_lines);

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
            other => other.clone(),
        };
        layout.push(remapped);
    }
    layout.push(Line::ScrollIndicator {
        node: area_id,
        page: page + 1,
        total_pages,
    });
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
    menu_node: NodeId,
    scroll_area: Option<NodeId>,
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
            label,
            on_select,
            initial,
            menu_node,
            index: local_index,
            scroll_area,
        }));
        layout.push(Line::MenuListItem(global_index));
    }
    layout.push(Line::Spacer);
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::{Button, MenuList, Mikui, Text, TextField, View};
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
            &HashMap::new(),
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
            &HashMap::new(),
        );

        assert_eq!(selectables.len(), 1);
        let action = selectables[0].on_activate().expect("on_press");
        app.tree().actions().fire(action);
        assert!(pressed.get());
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
            &HashMap::new(),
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
            &HashMap::new(),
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
            &HashMap::new(),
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
            &HashMap::new(),
        );

        let initial_flags: Vec<bool> = selectables
            .iter()
            .map(|s| match s {
                Selectable::MenuItem(item) => item.initial,
                Selectable::Button(_) => panic!("expected only menu items"),
                Selectable::TextField(_) => panic!("expected only menu items"),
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
            &HashMap::new(),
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
            &HashMap::new(),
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
            &HashMap::new(),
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
            &HashMap::new(),
        );

        let quit_action = selectables[1]
            .on_activate()
            .expect("on_select must produce an action for every item");
        app.tree().actions().fire(quit_action);
        assert_eq!(fired.get(), Some(1));
    }

    // ---- #337: ScrollArea pagination ----

    /// Discover a tree's first top-level `ScrollArea`'s `NodeId` via an
    /// unwindowed probe walk (mirrors `high_level::build_layout_for_height`'s
    /// own two-pass shape) — the per-area `pages` map #345 introduced needs
    /// the area's real id, which isn't known until the tree exists.
    fn probe_scroll_area(tree: &AppTree) -> NodeId {
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        let stats = walk_tree(
            tree,
            &mut layout,
            &mut selectables,
            ScrollWindow {
                page_lines: usize::MAX,
            },
            &HashMap::new(),
        );
        stats.areas[0].node
    }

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
        let scroll = ScrollWindow { page_lines: 10 };
        let stats = walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            scroll,
            &HashMap::new(),
        );

        assert_eq!(stats.areas.len(), 1);
        assert_eq!(stats.areas[0].total_pages, 1);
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
        let area = probe_scroll_area(app.tree());
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        let stats = walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow { page_lines: 2 },
            &HashMap::from([(area, 0)]),
        );
        assert_eq!(stats.areas[0].total_pages, 2);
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
        let area = probe_scroll_area(app.tree());
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow { page_lines: 2 },
            &HashMap::from([(area, 1)]),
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
        let area = probe_scroll_area(app.tree());

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        let stats = walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow { page_lines: 1 },
            &HashMap::from([(area, 99)]),
        );

        assert_eq!(stats.areas[0].total_pages, 2);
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

        let app = build();
        let area = probe_scroll_area(app.tree());
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        let stats = walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow { page_lines: 2 },
            &HashMap::from([(area, 0)]),
        );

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
        assert_eq!(stats.areas[0].total_pages, 2, "4 rows at 2/page is 2 pages");
        assert!(
            selectables.iter().all(|s| s.scroll_area() == Some(area)),
            "a control nested two ScrollAreas deep must still report the outer \
             (actually-windowed) area, never the inner, transparent one (#345)"
        );

        let app = build();
        let area = probe_scroll_area(app.tree());
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow { page_lines: 2 },
            &HashMap::from([(area, 1)]),
        );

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

    /// #345: two sibling top-level `ScrollArea`s must page independently —
    /// the whole point of replacing the single global `scroll_page` (#337)
    /// with a per-area `pages` map. Advancing area A's page must not touch
    /// area B's, and vice versa.
    #[test]
    fn sibling_scroll_areas_page_independently() {
        let app = Mikui::new().child(
            View::new()
                .child(
                    mikui_core::components::ScrollArea::new()
                        .child(Button::new("A1"))
                        .child(Button::new("A2")),
                )
                .child(
                    mikui_core::components::ScrollArea::new()
                        .child(Button::new("B1"))
                        .child(Button::new("B2")),
                ),
        );

        let mut probe_layout = Vec::new();
        let mut probe_selectables = Vec::new();
        let probe = walk_tree(
            app.tree(),
            &mut probe_layout,
            &mut probe_selectables,
            ScrollWindow {
                page_lines: usize::MAX,
            },
            &HashMap::new(),
        );
        assert_eq!(probe.areas.len(), 2, "two top-level ScrollAreas");
        let area_a = probe.areas[0].node;
        let area_b = probe.areas[1].node;

        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        let stats = walk_tree(
            app.tree(),
            &mut layout,
            &mut selectables,
            ScrollWindow { page_lines: 1 },
            &HashMap::from([(area_a, 1), (area_b, 0)]),
        );

        let labels: Vec<&str> = selectables.iter().map(|s| s.label()).collect();
        assert_eq!(
            labels,
            vec!["A2", "B1"],
            "area A on page 1 (A2) and area B on page 0 (B1), independently \
             of each other — advancing A must not also advance B"
        );
        assert_eq!(stats.areas[0].node, area_a);
        assert_eq!(stats.areas[0].page, 1);
        assert_eq!(stats.areas[1].node, area_b);
        assert_eq!(stats.areas[1].page, 0);

        assert_eq!(selectables[0].scroll_area(), Some(area_a));
        assert_eq!(selectables[1].scroll_area(), Some(area_b));
    }
}
