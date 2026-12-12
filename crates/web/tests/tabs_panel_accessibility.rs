#![cfg(target_arch = "wasm32")]
//! Browser regression tests for two PR #662 round 6 review findings
//! (#581):
//!
//! 1. **"DOM Tabs show every panel when the host omits the opt-in
//!    stylesheet and has no `.hidden` rule."** `Tabs::lower_to_tree`
//!    marks every non-selected panel with the bare `"hidden"` class
//!    token, but that token only ever hides anything through
//!    `mikui-web`'s own *opt-in* `DEFAULT_COMPONENT_CSS` (`styles.css`'s
//!    `:where(.hidden) { display: none }` rule) — a host that mounts
//!    this tree without also including that stylesheet renders every
//!    panel visible at once, with every control inside an inactive one
//!    still reachable by Tab. `render_node`'s `NodeKind::View` arm now
//!    also sets the real `hidden` *attribute* (browser-default
//!    `display: none`, independent of any author CSS) whenever a panel
//!    carries the bare `"hidden"` class, and `apply_tabs_selection`
//!    keeps it in sync on every later selection change.
//! 2. **"DOM Tabs expose `tab`/`tablist` roles, but their panels are
//!    plain `div`s with no accessible relationship to the triggers."**
//!    `wire_tabs_panel_aria` now gives every panel `role="tabpanel"`, a
//!    unique `id`, and an `aria-labelledby` pointing at its own trigger
//!    — which in turn gets a unique `id` and an `aria-controls` pointing
//!    back at the panel, mirroring the W3C APG "Tabs" pattern.
//!
//! Plus two round 7 findings on the same two files:
//!
//! 3. **"DOM Tabs generate duplicate IDs when two independently mounted
//!    apps allocate the same tab node ID."** `tabs_trigger_id`/
//!    `tabs_panel_id` now fold in the owning `AppTree`'s own heap
//!    address (`render_radio_group`'s own `mount_id` fix), so two
//!    separate mounts' ids never collide and never resolve into each
//!    other's DOM subtree.
//! 4. **"Pressing Tab from a DOM tab trigger skips panels whose content
//!    is plain text."** `wire_tabs_panel_aria` now also gives the panel
//!    itself `tabindex="0"` whenever it has no focusable content of its
//!    own (W3C APG "Tabs" pattern), via the new
//!    `panel_has_focusable_content` helper.
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use std::cell::RefCell;
use std::rc::Rc;

use mikui_core::components::{Mikui as CoreMikui, Tabs};
use mikui_core::prelude::{Button, Text, View};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

/// Build a tree with one three-tab `Tabs` (A/B plain text, C a `Button`
/// -- round 7's "panel has focusable content" case, see
/// [`a_panel_with_no_focusable_content_gets_tabindex_zero_but_one_with_a_button_does_not`]
/// -- A selected), render it into a wrapper appended to `<body>` — **without**
/// `DEFAULT_COMPONENT_CSS` injected at all, so only the real `hidden`
/// attribute (not the opt-in stylesheet's `.hidden` class rule) can be
/// doing any hiding — and return `(triggers, panels)` in tab order.
fn mount_tabs_tree() -> (
    Vec<web_sys::HtmlButtonElement>,
    Vec<web_sys::HtmlDivElement>,
) {
    let core = CoreMikui::new().child(
        Tabs::new()
            .tab("A", View::new().child(Text::new("a")))
            .tab("B", View::new().child(Text::new("b")))
            .tab(
                "C",
                View::new().child(Button::new("click me").on_press(|| {})),
            ),
    );
    let (tree, _unused_registry) = core.into_parts();
    let tree_rc = Rc::new(RefCell::new(tree));

    let doc = document();
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };
    doc.body()
        .expect("document body")
        .append_child(&wrapper)
        .expect("append wrapper");

    let triggers: Vec<web_sys::HtmlButtonElement> = (1..=3)
        .map(|i| {
            wrapper
                .query_selector(&format!(".tabs-list > button:nth-child({i})"))
                .expect("query_selector")
                .expect("a trigger button")
                .dyn_into::<web_sys::HtmlButtonElement>()
                .expect("trigger is an HtmlButtonElement")
        })
        .collect();
    // Panels are *the bar's own parent's* later children (index 0 is the
    // bar itself) — `Tabs::lower_to_tree` mounts the bar and every panel
    // as siblings under one `"tabs"`-internal wrapper `View`, which is
    // itself nested a level below `render_tree`'s own outer `wrapper` —
    // same structural convention `apply_tabs_selection`'s own doc
    // describes and relies on.
    let bar = wrapper
        .query_selector(".tabs-list")
        .expect("query_selector")
        .expect("a tabs-list bar");
    let tabs_wrapper = bar.parent_element().expect("the tabs-internal wrapper");
    let panel_nodes = tabs_wrapper.children();
    let panels: Vec<web_sys::HtmlDivElement> = (1..panel_nodes.length())
        .map(|i| {
            panel_nodes
                .item(i)
                .expect("a panel div")
                .dyn_into::<web_sys::HtmlDivElement>()
                .expect("panel is an HtmlDivElement")
        })
        .collect();
    assert_eq!(triggers.len(), 3, "fixture precondition: three triggers");
    assert_eq!(panels.len(), 3, "fixture precondition: three panels");
    (triggers, panels)
}

#[wasm_bindgen_test]
fn an_inactive_panel_carries_the_real_hidden_attribute_not_just_the_css_class() {
    let (_triggers, panels) = mount_tabs_tree();

    assert!(
        !panels[0].has_attribute("hidden"),
        "A is selected -- its panel must not be hidden"
    );
    assert!(
        panels[1].has_attribute("hidden"),
        "B is unselected -- its panel must carry the real `hidden` attribute, \
         not rely solely on the opt-in `.hidden` CSS class"
    );
    assert!(
        panels[2].has_attribute("hidden"),
        "C is unselected -- its panel must carry the real `hidden` attribute too"
    );
}

#[wasm_bindgen_test]
fn the_hidden_attribute_follows_selection_on_an_arrow_key_change() {
    let (triggers, panels) = mount_tabs_tree();

    let right = web_sys::KeyboardEventInit::new();
    right.set_key("ArrowRight");
    let event = web_sys::KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &right)
        .expect("build ArrowRight KeyboardEvent");
    triggers[0]
        .dispatch_event(&event)
        .expect("dispatch ArrowRight");

    assert!(
        panels[0].has_attribute("hidden"),
        "A is no longer selected -- its panel must become hidden"
    );
    assert!(
        !panels[1].has_attribute("hidden"),
        "B is now selected -- its panel must become visible"
    );
    assert!(
        panels[2].has_attribute("hidden"),
        "C is still unselected -- its panel must stay hidden"
    );
}

#[wasm_bindgen_test]
fn each_panel_gets_tabpanel_role_and_is_labelled_by_its_own_trigger() {
    let (triggers, panels) = mount_tabs_tree();

    for (trigger, panel) in triggers.iter().zip(panels.iter()) {
        assert_eq!(
            panel.get_attribute("role"),
            Some("tabpanel".to_string()),
            "every Tabs panel must carry role=\"tabpanel\""
        );
        let panel_id = panel.id();
        assert!(!panel_id.is_empty(), "every panel must have a real id");
        assert_eq!(
            trigger.get_attribute("aria-controls"),
            Some(panel_id.clone()),
            "the trigger's aria-controls must point at its own panel's id"
        );
        let trigger_id = trigger.id();
        assert!(!trigger_id.is_empty(), "every trigger must have a real id");
        assert_eq!(
            panel.get_attribute("aria-labelledby"),
            Some(trigger_id),
            "the panel's aria-labelledby must point back at its own trigger's id"
        );
    }

    // Every trigger/panel id pair must be unique -- not just internally
    // consistent per-pair, but distinct from every other tab's pair too.
    let panel_ids: Vec<String> = panels.iter().map(|p| p.id()).collect();
    let trigger_ids: Vec<String> = triggers.iter().map(|t| t.id()).collect();
    assert_eq!(
        panel_ids
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        panel_ids.len(),
        "panel ids must all be distinct"
    );
    assert_eq!(
        trigger_ids
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        trigger_ids.len(),
        "trigger ids must all be distinct"
    );
}

/// #581 review round 7: "Pressing Tab from a DOM tab trigger skips
/// panels whose content is plain text, including the Account and
/// Password panels in the showcase." A and B's panels hold only plain
/// `Text` -- nothing inside them a Tab keystroke can ever land on -- so
/// `wire_tabs_panel_aria`'s own `panel_has_focusable_content` check must
/// give *them* `tabindex="0"`. C's panel holds a real `Button`, which is
/// already its own Tab stop (W3C APG: don't double up a panel that
/// already has focusable content).
#[wasm_bindgen_test]
fn a_panel_with_no_focusable_content_gets_tabindex_zero_but_one_with_a_button_does_not() {
    let (_triggers, panels) = mount_tabs_tree();

    assert_eq!(
        panels[0].get_attribute("tabindex"),
        Some("0".to_string()),
        "A's panel has only plain text -- it must become its own Tab stop"
    );
    assert_eq!(
        panels[1].get_attribute("tabindex"),
        Some("0".to_string()),
        "B's panel has only plain text -- it must become its own Tab stop too"
    );
    // C's panel already has a focusable Button inside it, so
    // `panel_has_focusable_content` must leave its baseline `tabindex`
    // (every plain `View` gets "-1" from `aria_attributes`'s own
    // `focusable: false` default -- see `mikui_a11y::aria_attributes`,
    // not something this test's own fix sets) untouched rather than
    // promoting it to "0" and making the panel a *second*, redundant
    // Tab stop alongside its own Button.
    assert_eq!(
        panels[2].get_attribute("tabindex"),
        Some("-1".to_string()),
        "C's panel must not become its own Tab stop (tabindex=\"0\") when \
         it already has a focusable Button inside it"
    );
}

/// #581 review round 8: "DOM Tabs can still skip the active panel. A
/// panel with visible text and a button inside a hidden View matches
/// `panel_has_focusable_content`, so the panel gets no Tab stop even
/// though the browser skips the hidden button." Builds a tab whose
/// content is visible text *plus* a `Button` nested inside a second,
/// bare-`"hidden"`-classed `View` — real-browser-hidden, the same way
/// [`mount_tabs_tree`]'s own `hidden` panels are, via `render_node`'s
/// `NodeKind::View` arm (round 6) setting the real `hidden` attribute.
/// Mounted **without** `DEFAULT_COMPONENT_CSS` too, so only that real
/// attribute (never the opt-in CSS class) can be doing any hiding — a
/// pre-fix `panel_has_focusable_content` ignoring it entirely would
/// still "find" the button via plain DOM structure.
fn mount_tabs_tree_with_a_hidden_button_in_one_panel() -> (
    Vec<web_sys::HtmlButtonElement>,
    Vec<web_sys::HtmlDivElement>,
) {
    let core = CoreMikui::new().child(
        Tabs::new()
            .tab(
                "D",
                View::new().child(Text::new("visible text")).child(
                    View::new()
                        .class("hidden")
                        .child(Button::new("click me").on_press(|| {})),
                ),
            )
            .tab("A", View::new().child(Text::new("a"))),
    );
    let (tree, _unused_registry) = core.into_parts();
    let tree_rc = Rc::new(RefCell::new(tree));

    let doc = document();
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };
    doc.body()
        .expect("document body")
        .append_child(&wrapper)
        .expect("append wrapper");

    let triggers: Vec<web_sys::HtmlButtonElement> = (1..=2)
        .map(|i| {
            wrapper
                .query_selector(&format!(".tabs-list > button:nth-child({i})"))
                .expect("query_selector")
                .expect("a trigger button")
                .dyn_into::<web_sys::HtmlButtonElement>()
                .expect("trigger is an HtmlButtonElement")
        })
        .collect();
    let bar = wrapper
        .query_selector(".tabs-list")
        .expect("query_selector")
        .expect("a tabs-list bar");
    let tabs_wrapper = bar.parent_element().expect("the tabs-internal wrapper");
    let panel_nodes = tabs_wrapper.children();
    let panels: Vec<web_sys::HtmlDivElement> = (1..panel_nodes.length())
        .map(|i| {
            panel_nodes
                .item(i)
                .expect("a panel div")
                .dyn_into::<web_sys::HtmlDivElement>()
                .expect("panel is an HtmlDivElement")
        })
        .collect();
    assert_eq!(triggers.len(), 2, "fixture precondition: two triggers");
    assert_eq!(panels.len(), 2, "fixture precondition: two panels");
    (triggers, panels)
}

#[wasm_bindgen_test]
fn a_panel_whose_only_button_sits_inside_a_hidden_view_still_gets_tabindex_zero() {
    let (_triggers, panels) = mount_tabs_tree_with_a_hidden_button_in_one_panel();

    let button_in_d = panels[0]
        .query_selector("button")
        .expect("query_selector")
        .expect("D's button must still exist in the DOM, just inside a hidden ancestor");
    assert!(
        button_in_d
            .parent_element()
            .expect("button's immediate parent View")
            .has_attribute("hidden"),
        "fixture precondition: the button's own parent View must carry the real \
         hidden attribute, not the panel itself"
    );
    assert!(
        !panels[0].has_attribute("hidden"),
        "fixture precondition: D is selected -- the panel itself must not be hidden, \
         only the inner View wrapping its button"
    );

    assert_eq!(
        panels[0].get_attribute("tabindex"),
        Some("0".to_string()),
        "D's only button is unreachable (nested inside a hidden View), so the panel \
         must still become its own Tab stop -- a browser Tab press would otherwise \
         skip D's content entirely despite its visible text"
    );
}

/// #581 review round 9: "Put visible text in the active panel and its
/// only button inside `View::new().class("hidden flex-col")`. The
/// bundled stylesheet hides the button's ancestor, but
/// `panel_has_focusable_content` only checks for the `hidden` HTML
/// attribute." Same shape as round 8's
/// [`mount_tabs_tree_with_a_hidden_button_in_one_panel`], but with a
/// *compound* class (`"hidden flex-col"`) -- before this round's fix,
/// `render_node`'s own `NodeKind::View` arm only ever set the real
/// `hidden` attribute for a class string that was *exactly* `"hidden"`,
/// so a compound class matched the bundled stylesheet's `.hidden` CSS
/// rule (token membership) but never got the attribute at all. No
/// `DEFAULT_COMPONENT_CSS` injection needed here, same as
/// [`mount_tabs_tree`] -- this fix is attribute-based, not CSS-based.
fn mount_tabs_tree_with_a_compound_class_hidden_button_in_one_panel() -> (
    Vec<web_sys::HtmlButtonElement>,
    Vec<web_sys::HtmlDivElement>,
) {
    let core = CoreMikui::new().child(
        Tabs::new()
            .tab(
                "D",
                View::new().child(Text::new("visible text")).child(
                    View::new()
                        .class("hidden flex-col")
                        .child(Button::new("click me").on_press(|| {})),
                ),
            )
            .tab("A", View::new().child(Text::new("a"))),
    );
    let (tree, _unused_registry) = core.into_parts();
    let tree_rc = Rc::new(RefCell::new(tree));

    let doc = document();
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };
    doc.body()
        .expect("document body")
        .append_child(&wrapper)
        .expect("append wrapper");

    let triggers: Vec<web_sys::HtmlButtonElement> = (1..=2)
        .map(|i| {
            wrapper
                .query_selector(&format!(".tabs-list > button:nth-child({i})"))
                .expect("query_selector")
                .expect("a trigger button")
                .dyn_into::<web_sys::HtmlButtonElement>()
                .expect("trigger is an HtmlButtonElement")
        })
        .collect();
    let bar = wrapper
        .query_selector(".tabs-list")
        .expect("query_selector")
        .expect("a tabs-list bar");
    let tabs_wrapper = bar.parent_element().expect("the tabs-internal wrapper");
    let panel_nodes = tabs_wrapper.children();
    let panels: Vec<web_sys::HtmlDivElement> = (1..panel_nodes.length())
        .map(|i| {
            panel_nodes
                .item(i)
                .expect("a panel div")
                .dyn_into::<web_sys::HtmlDivElement>()
                .expect("panel is an HtmlDivElement")
        })
        .collect();
    assert_eq!(triggers.len(), 2, "fixture precondition: two triggers");
    assert_eq!(panels.len(), 2, "fixture precondition: two panels");
    (triggers, panels)
}

#[wasm_bindgen_test]
fn a_panel_whose_only_button_sits_inside_a_compound_class_hidden_view_still_gets_tabindex_zero() {
    let (_triggers, panels) = mount_tabs_tree_with_a_compound_class_hidden_button_in_one_panel();

    let button_in_d = panels[0]
        .query_selector("button")
        .expect("query_selector")
        .expect("D's button must still exist in the DOM, just inside a hidden ancestor");
    let button_parent = button_in_d
        .parent_element()
        .expect("button's immediate parent View");
    assert_eq!(
        button_parent.class_name(),
        "hidden flex-col",
        "fixture precondition: the button's parent View keeps its full, compound class"
    );
    assert!(
        button_parent.has_attribute("hidden"),
        "the compound \"hidden flex-col\" class must still set the real hidden \
         attribute -- \"hidden\" is one of its class tokens, matching the bundled \
         stylesheet's own `.hidden` CSS selector's token-membership semantics, not \
         just a class string that happens to equal \"hidden\" exactly"
    );
    assert!(
        !panels[0].has_attribute("hidden"),
        "fixture precondition: D is selected -- the panel itself must not be hidden"
    );

    assert_eq!(
        panels[0].get_attribute("tabindex"),
        Some("0".to_string()),
        "D's only button is unreachable (hidden via a compound class), so the panel \
         must still become its own Tab stop"
    );
}

/// #581 review round 10: "DOM Tabs can skip a panel that contains
/// visible text and a `Button::new(\"More\").class(\"hidden\")` as its
/// only control. The bundled stylesheet hides the button, but only
/// `View` nodes receive the `hidden` HTML attribute." Unlike
/// [`mount_tabs_tree_with_a_hidden_button_in_one_panel`]'s hidden
/// *wrapping View*, this is the `Button` itself carrying the `"hidden"`
/// class directly -- round 9's own fix lived inside `render_node`'s
/// `NodeKind::View` arm, so it never reached a non-`View` node kind at
/// all.
fn mount_tabs_tree_with_a_directly_hidden_button_in_one_panel() -> (
    Vec<web_sys::HtmlButtonElement>,
    Vec<web_sys::HtmlDivElement>,
) {
    let core = CoreMikui::new().child(
        Tabs::new()
            .tab(
                "D",
                View::new()
                    .child(Text::new("visible text"))
                    .child(Button::new("More").class("hidden").on_press(|| {})),
            )
            .tab("A", View::new().child(Text::new("a"))),
    );
    let (tree, _unused_registry) = core.into_parts();
    let tree_rc = Rc::new(RefCell::new(tree));

    let doc = document();
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };
    doc.body()
        .expect("document body")
        .append_child(&wrapper)
        .expect("append wrapper");

    let triggers: Vec<web_sys::HtmlButtonElement> = (1..=2)
        .map(|i| {
            wrapper
                .query_selector(&format!(".tabs-list > button:nth-child({i})"))
                .expect("query_selector")
                .expect("a trigger button")
                .dyn_into::<web_sys::HtmlButtonElement>()
                .expect("trigger is an HtmlButtonElement")
        })
        .collect();
    let bar = wrapper
        .query_selector(".tabs-list")
        .expect("query_selector")
        .expect("a tabs-list bar");
    let tabs_wrapper = bar.parent_element().expect("the tabs-internal wrapper");
    let panel_nodes = tabs_wrapper.children();
    let panels: Vec<web_sys::HtmlDivElement> = (1..panel_nodes.length())
        .map(|i| {
            panel_nodes
                .item(i)
                .expect("a panel div")
                .dyn_into::<web_sys::HtmlDivElement>()
                .expect("panel is an HtmlDivElement")
        })
        .collect();
    assert_eq!(triggers.len(), 2, "fixture precondition: two triggers");
    assert_eq!(panels.len(), 2, "fixture precondition: two panels");
    (triggers, panels)
}

#[wasm_bindgen_test]
fn a_panel_whose_only_button_is_directly_classed_hidden_still_gets_tabindex_zero() {
    let (_triggers, panels) = mount_tabs_tree_with_a_directly_hidden_button_in_one_panel();

    let button_in_d = panels[0]
        .query_selector("button")
        .expect("query_selector")
        .expect("D's button must still exist in the DOM");
    assert!(
        button_in_d
            .class_name()
            .split_whitespace()
            .any(|t| t == "hidden"),
        "fixture precondition: the button itself, not a wrapper, carries the hidden \
         class token: {:?}",
        button_in_d.class_name()
    );
    assert!(
        button_in_d.has_attribute("hidden"),
        "a Button directly classed \"hidden\" must get the real hidden attribute too, \
         not just a View that happens to carry the same class"
    );
    assert!(
        !panels[0].has_attribute("hidden"),
        "fixture precondition: D is selected -- the panel itself must not be hidden"
    );

    assert_eq!(
        panels[0].get_attribute("tabindex"),
        Some("0".to_string()),
        "D's only button is unreachable (directly hidden), so the panel must still \
         become its own Tab stop"
    );
}

/// #581 review round 7: "DOM Tabs generate duplicate IDs when two
/// independently mounted apps allocate the same tab node ID. The second
/// app's aria-controls and aria-labelledby can then resolve to elements
/// in the first app." Mounts two entirely separate `Mikui` trees (same
/// as [`mount_tabs_tree`] does once, just twice, each with its own
/// `Rc<RefCell<AppTree>>`) and confirms every id either mount generates
/// is globally unique, and that each mount's own `aria-controls`/
/// `aria-labelledby` resolve only within its own subtree.
#[wasm_bindgen_test]
fn two_independently_mounted_tabs_trees_never_collide_on_ids() {
    let (triggers_a, panels_a) = mount_tabs_tree();
    let (triggers_b, panels_b) = mount_tabs_tree();

    let mut all_ids: Vec<String> = Vec::new();
    for t in triggers_a.iter().chain(triggers_b.iter()) {
        all_ids.push(t.id());
    }
    for p in panels_a.iter().chain(panels_b.iter()) {
        all_ids.push(p.id());
    }
    assert_eq!(
        all_ids.len(),
        12,
        "fixture precondition: two 3-tab mounts, 6 triggers + 6 panels"
    );
    assert_eq!(
        all_ids
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        all_ids.len(),
        "every id generated by either mount must be globally unique -- a \
         second mount must never reallocate the first mount's own ids"
    );

    let doc = document();
    for (triggers, panels) in [(&triggers_a, &panels_a), (&triggers_b, &panels_b)] {
        for (trigger, panel) in triggers.iter().zip(panels.iter()) {
            let panel_id = panel.id();
            let resolved = doc
                .get_element_by_id(&panel_id)
                .expect("aria-controls id must resolve to a real element");
            assert!(
                resolved.is_same_node(Some(panel.as_ref())),
                "a mount's trigger's aria-controls must resolve to *its own* \
                 panel, never the other mount's same-indexed panel"
            );
            let trigger_id = trigger.id();
            let resolved_trigger = doc
                .get_element_by_id(&trigger_id)
                .expect("aria-labelledby id must resolve to a real element");
            assert!(
                resolved_trigger.is_same_node(Some(trigger.as_ref())),
                "a mount's panel's aria-labelledby must resolve to *its own* \
                 trigger, never the other mount's same-indexed trigger"
            );
        }
    }
}
