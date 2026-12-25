use std::cell::RefCell;

use mikui_runtime::reconcile::{Facts, Ids};
use mikui_runtime::{ActionId, AppTree, ClassParseError, NodeId, NodeKind, StyleClass};
use serde_json::json;

use crate::headless::Accordion as HeadlessAccordion;

/// `open` is a start value, which the trigger then owns.
const TRIGGER: Facts = Facts {
    own_props: &["open"],
    ..DECIDED_TRIGGER
};

/// The view gives `open`, and with it everything that follows it.
const DECIDED_TRIGGER: Facts = Facts {
    action_props: &["on_toggle_action", "on_close_action"],
    node_props: &["panel", "highlight_root"],
    ..Facts::NONE
};

const PANEL: Facts = Facts {
    own_classes: &["hidden"],
    ..Facts::NONE
};

/// The recipe puts the open highlight in front; a caller's own token stays
/// where the caller wrote it.
const HIGHLIGHT: Facts = Facts {
    own_leading_classes: &["bg-muted"],
    ..Facts::NONE
};

/// The preview's text is written by a press.
const PREVIEW: Facts = Facts {
    own_text: true,
    ..Facts::NONE
};

/// Declare what a comparison must keep of one disclosure's nodes.
pub(crate) fn declare(
    tree: &mut AppTree,
    trigger: NodeId,
    panel: NodeId,
    highlight: Option<NodeId>,
    decided: bool,
) {
    if decided {
        tree.set_facts(trigger, &DECIDED_TRIGGER);
    } else {
        tree.set_facts(trigger, &TRIGGER);
        tree.set_facts(panel, &PANEL);
        if let Some(root) = highlight {
            tree.set_facts(root, &HIGHLIGHT);
        }
    }
    // The panel, the highlight and a preview's text follow the live `open`,
    // also when they or the trigger are new.
    tree.set_after_run(trigger, |tree, trigger, _| {
        let open = is_disclosure_open(tree, trigger);
        write_disclosure_open(tree, trigger, open);
        if let Some(panel) = content_id_of(tree, trigger) {
            set_disclosure_content_open(tree, panel, open);
        }
        sync_highlight(tree, trigger, open);
    });
}

/// Put the open highlight of `trigger`'s root in step with `open`.
fn sync_highlight(tree: &mut AppTree, trigger: NodeId, open: bool) {
    let Some(NodeKind::Custom { props, .. }) = tree.get(trigger).map(|node| &node.kind) else {
        return;
    };
    let root = serde_json::from_value::<NodeId>(props["highlight_root"].clone()).ok();
    let Some((root, node)) = root.and_then(|root| Some((root, tree.get(root)?))) else {
        return;
    };
    // The recipe's token is the first one; a caller's own is further on.
    if (node.class.raw().split_whitespace().next() == Some("bg-muted")) != open {
        let class = mikui_style::collapsible::set_highlight(node.class.raw(), open);
        let _ = tree.set_class(root, &class);
    }
}

/// The preview's text is kept, and written again from the live `open`. A
/// decided one comes from the view.
pub(crate) fn declare_preview(tree: &mut AppTree, text: NodeId, decided: bool) {
    if !decided {
        tree.set_facts(text, &PREVIEW);
    }
}

/// An Accordion after a comparison. A single-open group keeps one item open,
/// preferably one that was already shown. `copy` is what the new handlers count
/// from, so it follows what is shown.
pub(crate) fn settle_group(
    tree: &mut AppTree,
    wrapper: NodeId,
    ids: &Ids,
    multiple: bool,
    copy: Option<&RefCell<Vec<bool>>>,
) {
    let triggers = disclosure_trigger_ids(tree, wrapper);
    if !multiple {
        let open: Vec<_> = triggers
            .iter()
            .copied()
            .filter(|&id| is_disclosure_open(tree, id))
            .collect();
        let kept = open
            .iter()
            .find(|&&id| !ids.is_inserted(id))
            .or(open.first());
        for &id in open.iter().filter(|&id| Some(id) != kept) {
            write_disclosure_open(tree, id, false);
            if let Some(content) = content_id_of(tree, id) {
                set_disclosure_content_open(tree, content, false);
            }
        }
    }
    if let Some(copy) = copy {
        let shown = triggers.iter().map(|&id| is_disclosure_open(tree, id));
        *copy.borrow_mut() = shown.collect();
    }
}

/// Shared `NodeKind::Custom` leaf (`type_name = "disclosure_trigger"`)
/// backing both [`super::Collapsible`] and each [`super::AccordionItem`]'s
/// own trigger (#582 round 4).
///
/// ## Why one Custom leaf, not a `Button::on_press` closure
///
/// `mikui_runtime::RuntimeCtx` (the only thing a registered action's
/// closure ever sees) carries no tree access at all — just `dirty: bool`
/// and `emitted: Vec<RuntimeSignal>` — so a `Button`'s `on_press` closure
/// can never flip its *own* node's `open` prop, let alone a sibling's.
/// [`toggle_disclosure`] is the one place with real `&mut AppTree` access;
/// every backend's own click/keyboard dispatch calls it directly, the same
/// way it already calls [`super::context_menu::open_context_menu`] or
/// [`super::toggle::activate`] — never through an action closure.
///
/// ## Why `multiple` lives on every trigger's own props
///
/// A standalone [`super::Collapsible`] and an [`super::AccordionItem`]
/// both lower to this exact shape, so [`toggle_disclosure`] treats them
/// identically: it reads *every* `"disclosure_trigger"` directly under the
/// pressed one's own wrapper (its siblings), and applies [`next_open`] to
/// all of them. `Collapsible` always stores `multiple: true` — with no
/// siblings to close, the flag is inert — rather than needing a second,
/// `Option`-shaped code path.
///
/// ## Why the content `View` is always present
///
/// Closed content used to be omitted from the tree entirely (round
/// 3-and-earlier's shape), which is structurally invisible to
/// accessibility tooling and to any assistive tech reading the DOM, and —
/// the actual round-4 finding — unreachable: there was no live,
/// self-mutating path that could ever turn it on again without the host
/// rebuilding from scratch. Now the content `View` is pushed unconditionally
/// right after its trigger (mirroring [`super::context_menu::ContextMenu`]'s
/// own trigger-then-content shape) and toggled purely through
/// [`mikui_runtime::AppTree::set_class`]'s `"hidden"` class — every
/// backend already renders `node.resolved.hidden` correctly today, so no
/// backend-specific visibility sync is needed at all.
struct DisclosureState {
    open: bool,
    disabled: bool,
    multiple: bool,
    decided: bool,
    on_toggle_action: Option<ActionId>,
    /// Fired in place of `on_toggle_action` when a press closes the item.
    on_close_action: Option<ActionId>,
}

impl DisclosureState {
    /// The action of a press on this item.
    fn pressed_action(&self) -> Option<ActionId> {
        let close = self.on_close_action.filter(|_| self.open);
        close.or(self.on_toggle_action)
    }
}

fn read_disclosure_state(tree: &AppTree, id: NodeId) -> Option<DisclosureState> {
    let node = tree.get(id)?;
    let NodeKind::Custom { type_name, props } = &node.kind else {
        return None;
    };
    if type_name != "disclosure_trigger" {
        return None;
    }
    let action = |name: &str| {
        let value = props.get(name)?;
        serde_json::from_value(value.clone()).ok()
    };
    Some(DisclosureState {
        open: props.get("open").and_then(|v| v.as_bool()).unwrap_or(false),
        disabled: props
            .get("disabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        multiple: props
            .get("multiple")
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        decided: props["decided"] == true,
        on_toggle_action: action("on_toggle_action"),
        on_close_action: action("on_close_action"),
    })
}

/// The active label, shared by preview, Collapsible and Accordion renderers.
pub fn active_label(props: &serde_json::Value) -> &str {
    if props["open"] == true {
        if let Some(label) = props["preview"]["expanded_label"].as_str() {
            return label;
        }
    }
    props["label"].as_str().unwrap_or("")
}

/// The preceding retained text for a preview disclosure.
pub fn preview_text(props: &serde_json::Value) -> Option<&str> {
    props["preview"][if props["open"] == true {
        "full"
    } else {
        "short"
    }]
    .as_str()
}

fn write_disclosure_open(tree: &mut AppTree, id: NodeId, open: bool) -> bool {
    let Some(node) = tree.get(id) else {
        return false;
    };
    let NodeKind::Custom { props, .. } = &node.kind else {
        return false;
    };
    let mut new_props = props.clone();
    new_props["open"] = json!(open);
    if let Some(text) = preview_text(&new_props) {
        let preceding = tree
            .get(id)
            .and_then(|node| node.parent)
            .and_then(|parent| tree.get(parent))
            .and_then(|parent| {
                parent
                    .children
                    .iter()
                    .position(|&child| child == id)
                    .and_then(|index| index.checked_sub(1))
                    .and_then(|index| parent.children.get(index).copied())
            });
        if let Some(preceding) = preceding {
            tree.set_text(preceding, text);
        }
    }
    tree.set_custom_props(id, &new_props)
}

/// `trigger_id`'s content `View` — its only sibling, pushed right after it
/// by `push_disclosure_trigger`. Same fixed-adjacency shape as
/// [`super::context_menu`]'s own `content_id_of`.
pub fn content_id_of(tree: &AppTree, trigger_id: NodeId) -> Option<NodeId> {
    if let NodeKind::Custom { props, .. } = &tree.get(trigger_id)?.kind {
        if props["composed"] == true {
            let id = serde_json::from_value(props["panel"].clone()).ok()?;
            return tree.get(id).map(|node| node.id);
        }
    }
    let wrapper_id = tree.get(trigger_id)?.parent?;
    let children = tree.get(wrapper_id)?.children.clone();
    let trigger_index = children.iter().position(|&c| c == trigger_id)?;
    children.get(trigger_index + 1).copied()
}

/// A composed disclosure paints with its supplied Button presentation.
pub fn button_presentation(props: &serde_json::Value) -> Option<mikui_runtime::ButtonProps> {
    let active = if props["open"] == true && props["expanded_button"].is_object() {
        &props["expanded_button"]
    } else {
        &props["button"]
    };
    let mut button: mikui_runtime::ButtonProps = serde_json::from_value(active.clone()).ok()?;
    button.disabled = props["disabled"] == true;
    Some(button)
}

pub fn leading_indicator(props: &serde_json::Value) -> Option<mikui_runtime::IconDocument> {
    let index = usize::from(props["open"] == true);
    serde_json::from_value(props["indicator"][index].clone()).ok()
}

/// Every `"disclosure_trigger"` directly under `wrapper_id`, in
/// construction order — a standalone [`super::Collapsible`]'s own wrapper
/// has exactly one; an [`super::Accordion`]'s wrapper has one per item.
fn disclosure_trigger_ids(tree: &AppTree, wrapper_id: NodeId) -> Vec<NodeId> {
    let Some(wrapper) = tree.get(wrapper_id) else {
        return Vec::new();
    };
    wrapper
        .children
        .iter()
        .copied()
        .filter(|&id| read_disclosure_state(tree, id).is_some())
        .collect()
}

/// The open/closed state every item in a disclosure group ends up in after
/// toggling `index`, computed once through [`crate::headless::Accordion`]
/// so [`toggle_disclosure`] (which writes the tree) and the `on_toggle`
/// reporting closure built in [`super::Accordion::lower_to_tree`] (which
/// has no tree access) can never disagree — both call this, never
/// reimplement the single/multiple invariant themselves.
pub(crate) fn next_open(current: &[bool], multiple: bool, index: usize) -> Vec<bool> {
    let mut headless = HeadlessAccordion::builder()
        .multiple(multiple)
        .items_from(current.iter().copied())
        .build();
    headless.toggle(index);
    (0..current.len()).map(|i| headless.is_open(i)).collect()
}

/// The layout-axis-only subset of `class` — `flex`/`flex-col`/`flex-row`/
/// `flex-wrap`/`gap-*`/`space-x-*`/`space-y-*`/`items-*` and their
/// `sm:`/`md:` variants — deliberately never padding, margin, background
/// or `hidden` itself. Used by [`push_disclosure_trigger`] to carry
/// `wrapper_id`'s own gap/direction onto its content `View`: before round
/// 4, every content child lowered directly as the wrapper's own flex
/// child, so a wrapper-level `gap-*`/`flex-col` applied uniformly across
/// `[trigger, child_1, child_2, …]`; now that the content `View` sits one
/// level deeper, it needs the *same* tokens on itself to reproduce that
/// exact spacing between its own children — never the author's whole
/// class, which would also duplicate padding/margin/background onto a
/// second box.
fn layout_axis_tokens(class: &str) -> String {
    class
        .split_whitespace()
        .filter(|token| {
            let bare = token
                .strip_prefix("sm:")
                .or_else(|| token.strip_prefix("md:"))
                .unwrap_or(token);
            bare == "flex"
                || bare == "flex-col"
                || bare == "flex-row"
                || bare == "flex-wrap"
                || bare.starts_with("gap-")
                || bare.starts_with("space-x-")
                || bare.starts_with("space-y-")
                || bare.starts_with("items-")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) struct AccordionAppearance {
    pub divider: bool,
    pub inset: bool,
}

pub(crate) struct Trigger {
    pub label: String,
    pub open: bool,
    pub decided: bool,
    pub disabled: bool,
    pub multiple: bool,
    pub on_toggle_action: Option<ActionId>,
    pub on_close_action: Option<ActionId>,
    pub accordion: Option<AccordionAppearance>,
}

/// The trigger and its panel are adjacent siblings, both retained when closed.
/// Accordion adds its presentation to the same pair Collapsible uses.
pub(crate) fn push_disclosure_trigger(
    tree: &mut AppTree,
    wrapper_id: NodeId,
    trigger: Trigger,
) -> Result<(NodeId, NodeId), ClassParseError> {
    let mut props = json!({
        "label": trigger.label,
        "open": trigger.open,
        "disabled": trigger.disabled,
        "multiple": trigger.multiple,
        "on_toggle_action": trigger.on_toggle_action,
    });
    if let Some(action) = trigger.on_close_action {
        props["on_close_action"] = json!(action);
    }
    if trigger.decided {
        props["decided"] = json!(true);
    }
    let layout_tokens = tree
        .get(wrapper_id)
        .map(|n| layout_axis_tokens(n.class.raw()))
        .unwrap_or_default();
    let mut trigger_tokens = vec!["disclosure-trigger"];
    let mut content_tokens = Vec::new();
    if !layout_tokens.is_empty() {
        content_tokens.push(layout_tokens.as_str());
    }
    let mut hover_underline = None;
    if let Some(appearance) = trigger.accordion {
        let recipe = mikui_style::accordion::accordion(appearance.inset);
        hover_underline = Some(recipe.hover_underline);
        props["accordion"] = json!(true);
        props["accordion_divider"] = json!(appearance.divider);
        props["accordion_inset"] = json!(appearance.inset);
        trigger_tokens.push("accordion-trigger");
        content_tokens.push(recipe.panel);
        if appearance.divider {
            trigger_tokens.push("accordion-divider");
            content_tokens.push("accordion-divider");
        }
    }
    if !trigger.open {
        content_tokens.push("hidden");
    }
    let trigger_id = tree.push_custom(
        wrapper_id,
        "disclosure_trigger",
        props,
        trigger_tokens.join(" "),
    )?;
    let actions = trigger.on_toggle_action.into_iter();
    tree.own_actions(trigger_id, actions.chain(trigger.on_close_action));
    if let Some(underline) = hover_underline {
        tree.set_presentation(trigger_id, underline);
    }

    let content_style = StyleClass::from_str(content_tokens.join(" "));
    let _ = content_style.parse()?;
    let content_id = tree.push_view_unchecked(wrapper_id, content_style);
    declare(tree, trigger_id, content_id, None, trigger.decided);
    Ok((trigger_id, content_id))
}

pub fn is_disclosure_open(tree: &AppTree, id: NodeId) -> bool {
    read_disclosure_state(tree, id).is_some_and(|s| s.open)
}

/// The exact label text a `"disclosure_trigger"` node paints/measures —
/// shared across every backend's own renderer (`mikui-graphics`'s
/// `WgpuLeafMeasure::measure_custom`/`DisclosureTriggerRenderer`,
/// `mikui-web`'s `render_disclosure_trigger`/`sync_disclosure_group`) so
/// the glyph prefix (derived from the *live* `open` prop, never baked
/// into the trigger's own stored `label`) can never drift between
/// measuring, painting and re-syncing. Matches the pre-round-4 `Button`
/// trigger's own `format!("{glyph} {}", label)` exactly, so this round's
/// rearchitecture doesn't also shift the shadcn-parity screenshots.
pub fn disclosure_label(label: &str, open: bool) -> String {
    let glyph = if open { "v" } else { ">" };
    format!("{glyph} {label}")
}

/// Toggles `content_id`'s own `"hidden"` token on/off while preserving
/// every other token already on its class (review, same-class self-
/// review: an earlier version of this function overwrote the whole
/// class with `""`/`"hidden"`, which would silently wipe the
/// [`layout_axis_tokens`] [`push_disclosure_trigger`] seeds it with on
/// the very first toggle).
pub(crate) fn set_disclosure_content_open(tree: &mut AppTree, content_id: NodeId, open: bool) {
    super::view::set_visible(tree, content_id, open);
}

/// Native/console/canvas/web entry point for every disclosure trigger
/// press (#582 round 4). Reads `id`'s whole sibling group under its
/// wrapper, applies `next_open`, writes every changed sibling's `open`
/// prop plus its content `View`'s `"hidden"` class, and returns the
/// pressed trigger's own pre-registered `on_toggle` action for the caller
/// to fire right after (same two-step contract [`super::toggle::activate`]
/// already has).
///
/// `None` means `id` isn't a `"disclosure_trigger"` node, or is disabled —
/// nothing changed, nothing to fire. `Some(action)` means the tree changed
/// (every backend must re-sync/repaint now) and `action` (if present) is
/// what to fire next; a plain [`super::Collapsible`] with no `on_toggle`
/// still returns `Some(None)` here, since the tree still changed.
///
/// A decided disclosure is the exception: nothing changes, its siblings
/// included, and `action` reports what the user asked for.
pub fn toggle_disclosure(tree: &mut AppTree, id: NodeId) -> Option<Option<ActionId>> {
    let state = read_disclosure_state(tree, id)?;
    if state.disabled {
        return None;
    }
    if state.decided {
        return Some(state.pressed_action());
    }

    if let Some(NodeKind::Custom { props, .. }) = tree.get(id).map(|node| &node.kind) {
        if props["composed"] == true {
            let panel = content_id_of(tree, id)?;
            let highlight = serde_json::from_value::<NodeId>(props["highlight_root"].clone()).ok();
            let appearance = highlight.and_then(|root| {
                let current = tree.get(root)?.class.raw();
                Some((
                    root,
                    mikui_style::collapsible::set_highlight(current, !state.open),
                ))
            });
            write_disclosure_open(tree, id, !state.open);
            set_disclosure_content_open(tree, panel, !state.open);
            if let Some((root, class)) = appearance {
                let _ = tree.set_class(root, &class);
            }
            return Some(state.pressed_action());
        }
    }

    let wrapper_id = tree.get(id)?.parent?;
    let siblings = disclosure_trigger_ids(tree, wrapper_id);
    let index = siblings.iter().position(|&sid| sid == id)?;
    let current: Vec<bool> = siblings
        .iter()
        .map(|&sid| read_disclosure_state(tree, sid).is_some_and(|s| s.open))
        .collect();
    let next = next_open(&current, state.multiple, index);

    for (i, &sid) in siblings.iter().enumerate() {
        if next[i] != current[i] {
            write_disclosure_open(tree, sid, next[i]);
            if let Some(content_id) = content_id_of(tree, sid) {
                set_disclosure_content_open(tree, content_id, next[i]);
            }
        }
    }

    Some(state.pressed_action())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{Accordion, AccordionItem, Collapsible, Mikui, Text};

    fn wrapper_id(app: &Mikui) -> NodeId {
        app.tree().get(app.tree().root()).unwrap().children[0]
    }

    fn trigger_id(app: &Mikui, wrapper: NodeId, item_index: usize) -> NodeId {
        app.tree().get(wrapper).unwrap().children[item_index * 2]
    }

    #[test]
    fn toggle_disclosure_opens_a_collapsible_with_no_on_toggle_and_un_hides_its_content() {
        let mut app = Mikui::new().child(
            Collapsible::new("Section")
                .default_open(false)
                .child(Text::new("content")),
        );
        let wrapper = wrapper_id(&app);
        let trigger = trigger_id(&app, wrapper, 0);
        let content = content_id_of(app.tree(), trigger).unwrap();
        assert!(app.tree().get(content).unwrap().resolved.hidden);

        let result = toggle_disclosure(app.tree_mut(), trigger);
        assert_eq!(result, Some(None), "tree changed, no action to fire");
        assert!(is_disclosure_open(app.tree(), trigger));
        assert!(!app.tree().get(content).unwrap().resolved.hidden);
    }

    #[test]
    fn toggle_disclosure_closes_an_open_collapsible_and_hides_its_content_again() {
        let mut app = Mikui::new().child(Collapsible::new("Section").default_open(true));
        let wrapper = wrapper_id(&app);
        let trigger = trigger_id(&app, wrapper, 0);
        toggle_disclosure(app.tree_mut(), trigger);
        assert!(!is_disclosure_open(app.tree(), trigger));
        let content = content_id_of(app.tree(), trigger).unwrap();
        assert!(app.tree().get(content).unwrap().resolved.hidden);
    }

    #[test]
    fn toggle_disclosure_on_a_disabled_collapsible_returns_none() {
        let mut app = Mikui::new().child(Collapsible::new("Section").disabled(true));
        let wrapper = wrapper_id(&app);
        let trigger = trigger_id(&app, wrapper, 0);
        assert_eq!(toggle_disclosure(app.tree_mut(), trigger), None);
        assert!(!is_disclosure_open(app.tree(), trigger));
    }

    #[test]
    fn toggle_disclosure_in_single_mode_closes_every_other_item_and_shows_only_its_own_content() {
        let mut app = Mikui::new().child(
            Accordion::new()
                .item(
                    AccordionItem::new("One")
                        .default_open(true)
                        .child(Text::new("1")),
                )
                .item(AccordionItem::new("Two").child(Text::new("2"))),
        );
        let wrapper = wrapper_id(&app);
        let trigger_one = trigger_id(&app, wrapper, 0);
        let trigger_two = trigger_id(&app, wrapper, 1);

        toggle_disclosure(app.tree_mut(), trigger_two);

        assert!(!is_disclosure_open(app.tree(), trigger_one));
        assert!(is_disclosure_open(app.tree(), trigger_two));
        let content_one = content_id_of(app.tree(), trigger_one).unwrap();
        let content_two = content_id_of(app.tree(), trigger_two).unwrap();
        assert!(app.tree().get(content_one).unwrap().resolved.hidden);
        assert!(!app.tree().get(content_two).unwrap().resolved.hidden);
    }

    #[test]
    fn toggle_disclosure_in_multiple_mode_leaves_other_open_items_alone() {
        let mut app = Mikui::new().child(
            Accordion::new()
                .multiple(true)
                .item(AccordionItem::new("One").default_open(true))
                .item(AccordionItem::new("Two")),
        );
        let wrapper = wrapper_id(&app);
        let trigger_one = trigger_id(&app, wrapper, 0);
        let trigger_two = trigger_id(&app, wrapper, 1);

        toggle_disclosure(app.tree_mut(), trigger_two);

        assert!(is_disclosure_open(app.tree(), trigger_one));
        assert!(is_disclosure_open(app.tree(), trigger_two));
    }

    /// Regression for the exact bug a stale, construction-time-only
    /// snapshot had: pressing item 1 then item 0 then item 0 again must
    /// keep matching the *live* tree state at every step, with no rebuild
    /// in between.
    #[test]
    fn repeated_presses_with_no_rebuild_keep_matching_live_tree_state() {
        let mut app = Mikui::new().child(
            Accordion::new()
                .item(AccordionItem::new("One").default_open(true))
                .item(AccordionItem::new("Two")),
        );
        let wrapper = wrapper_id(&app);
        let trigger_one = trigger_id(&app, wrapper, 0);
        let trigger_two = trigger_id(&app, wrapper, 1);

        toggle_disclosure(app.tree_mut(), trigger_two);
        assert!(!is_disclosure_open(app.tree(), trigger_one));
        assert!(is_disclosure_open(app.tree(), trigger_two));

        toggle_disclosure(app.tree_mut(), trigger_one);
        assert!(is_disclosure_open(app.tree(), trigger_one));
        assert!(!is_disclosure_open(app.tree(), trigger_two));

        toggle_disclosure(app.tree_mut(), trigger_one);
        assert!(!is_disclosure_open(app.tree(), trigger_one));
        assert!(!is_disclosure_open(app.tree(), trigger_two));
    }

    #[test]
    fn next_open_in_single_mode_opening_one_closes_every_other() {
        assert_eq!(
            next_open(&[true, false, false], false, 1),
            vec![false, true, false]
        );
    }

    #[test]
    fn next_open_in_multiple_mode_only_flips_the_pressed_index() {
        assert_eq!(next_open(&[true, false], true, 1), vec![true, true]);
    }

    /// Regression for the layout-parity self-review finding: before
    /// round 4, `.class("flex flex-col gap-2").child(a).child(b)` lowered
    /// `a`/`b` as the wrapper's own direct flex children, so the
    /// wrapper's own `gap-2` applied between them. The content `View`
    /// this round introduces must carry that same `gap`/`flex_column`
    /// onto itself, and keep carrying it across every open/close toggle
    /// (`set_disclosure_content_open` must never clobber it the way an
    /// earlier version of this function, which overwrote the whole class
    /// with `""`/`"hidden"`, would have).
    #[test]
    fn content_view_inherits_the_wrappers_own_gap_and_direction_and_keeps_it_across_toggles() {
        let mut app = Mikui::new().child(
            Collapsible::new("Section")
                .default_open(true)
                .class("flex flex-col gap-2")
                .child(Text::new("a"))
                .child(Text::new("b")),
        );
        let wrapper = wrapper_id(&app);
        let trigger = trigger_id(&app, wrapper, 0);
        let content = content_id_of(app.tree(), trigger).unwrap();

        let assert_layout_preserved = |app: &Mikui| {
            let content_node = app.tree().get(content).unwrap();
            assert_eq!(content_node.resolved.gap, Some(2));
            assert!(content_node.resolved.flex_column);
        };
        assert_layout_preserved(&app);

        toggle_disclosure(app.tree_mut(), trigger);
        assert!(!is_disclosure_open(app.tree(), trigger));
        assert!(app.tree().get(content).unwrap().resolved.hidden);
        assert_layout_preserved(&app);

        toggle_disclosure(app.tree_mut(), trigger);
        assert!(is_disclosure_open(app.tree(), trigger));
        assert!(!app.tree().get(content).unwrap().resolved.hidden);
        assert_layout_preserved(&app);
    }
}
