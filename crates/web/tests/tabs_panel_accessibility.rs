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
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use std::cell::RefCell;
use std::rc::Rc;

use mikui_core::components::{Mikui as CoreMikui, Tabs};
use mikui_core::prelude::{Text, View};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

/// Build a tree with one three-tab `Tabs` (A/B/C, A selected), render it
/// into a wrapper appended to `<body>` — **without** `DEFAULT_COMPONENT_CSS`
/// injected at all, so only the real `hidden` attribute (not the opt-in
/// stylesheet's `.hidden` class rule) can be doing any hiding — and return
/// `(triggers, panels)` in tab order.
fn mount_tabs_tree() -> (
    Vec<web_sys::HtmlButtonElement>,
    Vec<web_sys::HtmlDivElement>,
) {
    let core = CoreMikui::new().child(
        Tabs::new()
            .tab("A", View::new().child(Text::new("a")))
            .tab("B", View::new().child(Text::new("b")))
            .tab("C", View::new().child(Text::new("c"))),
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
