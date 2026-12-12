#![cfg(target_arch = "wasm32")]
//! Browser regression tests for #581 review round 11's second finding:
//!
//! **"DOM Tabs can still skip the active panel when its only control is
//! hidden by CSS."** "A panel with visible text and a button hidden by
//! a host `display: none` rule has no reachable descendant, but
//! `candidate_is_reachable` checks only the HTML `hidden` attribute.
//! The panel therefore gets no `tabindex`, and Tab skips it. The
//! focusability check needs to account for visibility after mount."
//!
//! Unlike every earlier round's "hidden" finding (the bundled `.hidden`
//! class convention, which `render_node` mirrors into a real `hidden`
//! *attribute* an attribute-only check can see), a host's own,
//! arbitrary CSS class carries no DOM-visible trace at all —
//! `mikui_web::render::recheck_tabs_panel_focusability_after_mount` is a
//! *second*, **post-mount** pass over the same decision, run once the
//! tree is actually attached to the live document and `getComputedStyle`
//! can finally resolve a host's own rules. These tests drive the real
//! wiring — `mikui_web::Mikui::run()`, not a bare helper call — since
//! that pass only ever runs from that one call site.
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use mikui_core::components::Tabs;
use mikui_core::prelude::{Button, Text, View};
use mikui_web::utils::document;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

/// Injects `css` into `doc` as a real `<style>` element — same pattern
/// `crates/web/tests/transform_attrs.rs`'s own `inject_default_css`
/// uses, just with an arbitrary host rule instead of this crate's own
/// bundled stylesheet. Returns the `<style>` element so the caller can
/// remove it again once the test is done — every test in this file
/// runs in the same browser page/`<head>`, so a style left behind would
/// otherwise still apply to a *later* test's own, differently-named
/// class the moment two tests ever reused a class name (each test here
/// instead uses its own unique class, belt-and-suspenders against the
/// same leak).
fn inject_host_css(doc: &web_sys::Document, css: &str) -> web_sys::Element {
    let style = doc.create_element("style").expect("create style element");
    style.set_text_content(Some(css));
    doc.head()
        .expect("document head")
        .append_child(&style)
        .expect("append style");
    style
}

/// `mikui_web::high_level::Mikui::new()` hardcodes its root element's id
/// as `"app"` — creates a fresh `<div id="app">` for `Mikui::run()` to
/// mount into, first removing any stale one a previous test in this
/// same browser session left behind (`document.get_element_by_id`
/// resolves to whichever matching id comes first in the DOM, so a
/// leftover would silently steal every later test's mount).
fn fresh_root(doc: &web_sys::Document) -> web_sys::Element {
    if let Some(stale) = doc.get_element_by_id("app") {
        stale.remove();
    }
    let root = doc.create_element("div").expect("create root div");
    root.set_id("app");
    doc.body()
        .expect("document body")
        .append_child(&root)
        .expect("append root");
    root
}

#[wasm_bindgen_test]
fn a_panel_whose_only_button_is_hidden_by_a_host_display_none_rule_still_gets_tabindex_zero() {
    let doc = document();
    let style = inject_host_css(&doc, ".host-hide-display { display: none; }");
    let root = fresh_root(&doc);

    mikui_web::Mikui::new()
        .expect("Mikui::new")
        .child(
            Tabs::new().tab("A", View::new().child(Text::new("a"))).tab(
                "B",
                View::new().child(Text::new("visible text")).child(
                    Button::new("more")
                        .class("host-hide-display")
                        .on_press(|| {}),
                ),
            ),
        )
        .run()
        .expect("run");

    let panels = root
        .query_selector_all("[role=\"tabpanel\"]")
        .expect("query_selector_all");
    assert_eq!(panels.length(), 2, "both tabs must render a panel");
    let panel_b = panels
        .item(1)
        .expect("second panel")
        .dyn_into::<web_sys::Element>()
        .expect("panel is an Element");

    // Panel B is still the *inactive* one at mount (A is selected) —
    // the review's own repro switches to it first, but the fix must
    // grant the Tab stop right away: `apply_tabs_selection` never
    // revisits this decision later, so an inactive panel that doesn't
    // get it now never will.
    assert_eq!(
        panel_b.get_attribute("tabindex").as_deref(),
        Some("0"),
        "the post-mount recheck must grant panel B a Tab stop once its only button \
         is found hidden by the host's own CSS rule, not just the bundled `.hidden` \
         class convention"
    );

    root.remove();
    style.remove();
}

#[wasm_bindgen_test]
fn a_panel_whose_only_button_is_hidden_by_a_host_visibility_hidden_rule_still_gets_tabindex_zero() {
    let doc = document();
    let style = inject_host_css(&doc, ".host-hide-visibility { visibility: hidden; }");
    let root = fresh_root(&doc);

    mikui_web::Mikui::new()
        .expect("Mikui::new")
        .child(
            Tabs::new().tab("A", View::new().child(Text::new("a"))).tab(
                "B",
                View::new().child(Text::new("visible text")).child(
                    Button::new("more")
                        .class("host-hide-visibility")
                        .on_press(|| {}),
                ),
            ),
        )
        .run()
        .expect("run");

    let panels = root
        .query_selector_all("[role=\"tabpanel\"]")
        .expect("query_selector_all");
    let panel_b = panels
        .item(1)
        .expect("second panel")
        .dyn_into::<web_sys::Element>()
        .expect("panel is an Element");

    assert_eq!(
        panel_b.get_attribute("tabindex").as_deref(),
        Some("0"),
        "adversarial self-review of the same finding: `visibility: hidden` drops a \
         control from the tab order exactly like `display: none` does, and must be \
         caught too"
    );

    root.remove();
    style.remove();
}

#[wasm_bindgen_test]
fn a_panel_with_a_visible_button_keeps_its_baseline_tabindex() {
    // Negative control: a panel whose only control is genuinely
    // reachable (no host CSS hiding it) must NOT be handed a redundant
    // `tabindex="0"` by the post-mount pass -- it already has its own
    // real Tab stop via the button itself.
    let doc = document();
    let root = fresh_root(&doc);

    mikui_web::Mikui::new()
        .expect("Mikui::new")
        .child(
            Tabs::new().tab("A", View::new().child(Text::new("a"))).tab(
                "B",
                View::new()
                    .child(Text::new("visible text"))
                    .child(Button::new("more").on_press(|| {})),
            ),
        )
        .run()
        .expect("run");

    let panels = root
        .query_selector_all("[role=\"tabpanel\"]")
        .expect("query_selector_all");
    let panel_b = panels
        .item(1)
        .expect("second panel")
        .dyn_into::<web_sys::Element>()
        .expect("panel is an Element");

    assert_eq!(
        panel_b.get_attribute("tabindex").as_deref(),
        Some("-1"),
        "a panel with a real, unhidden focusable control must keep its generic \
         `View` baseline tabindex (`apply_aria_attributes`'s own `focusable: false` \
         default for a plain View -- round 6/7's `wire_tabs_panel_aria` only ever \
         overwrites that baseline when there's *no* real Tab stop inside) -- the \
         post-mount pass must leave this one alone"
    );

    root.remove();
}

#[wasm_bindgen_test]
fn switching_to_a_panel_whose_button_lost_reachability_after_mount_still_gets_tabindex_zero() {
    // Adversarial self-review, round 11: the post-mount pass above only
    // ever runs once, at `Mikui::run()` time -- it can't see a host
    // stylesheet that finishes loading *after* that, or a class/media-
    // query change made before the user ever switches to this tab.
    // That is exactly "visibility after mount" too, so
    // `apply_tabs_selection` must re-run the same decision on whichever
    // panel a real selection change just attached to the live
    // document -- this test mounts with the button still genuinely
    // reachable (no matching CSS rule exists yet), injects the hiding
    // rule *afterward*, then switches to panel B via a real trigger
    // click and checks the tabindex `apply_tabs_selection`'s own fix
    // leaves behind.
    let doc = document();
    let root = fresh_root(&doc);

    mikui_web::Mikui::new()
        .expect("Mikui::new")
        .child(
            Tabs::new().tab("A", View::new().child(Text::new("a"))).tab(
                "B",
                View::new()
                    .child(Text::new("visible text"))
                    .child(Button::new("more").class("host-late").on_press(|| {})),
            ),
        )
        .run()
        .expect("run");

    let panels = root
        .query_selector_all("[role=\"tabpanel\"]")
        .expect("query_selector_all");
    let panel_b = panels
        .item(1)
        .expect("second panel")
        .dyn_into::<web_sys::Element>()
        .expect("panel is an Element");
    assert_eq!(
        panel_b.get_attribute("tabindex").as_deref(),
        Some("-1"),
        "fixture precondition: at mount, with no matching CSS rule yet, panel B's \
         button is still genuinely reachable"
    );

    // The host's stylesheet finishes loading sometime after `run()` --
    // still well before the user ever switches to this tab.
    let style = inject_host_css(&doc, ".host-late { display: none; }");

    let trigger_b = root
        .query_selector("[role=\"tablist\"] > button:nth-child(2)")
        .expect("query_selector")
        .expect("second trigger")
        .dyn_into::<web_sys::HtmlButtonElement>()
        .expect("trigger is a button");
    trigger_b.click();

    assert_eq!(
        panel_b.get_attribute("tabindex").as_deref(),
        Some("0"),
        "switching to panel B must re-run the focusability decision now that it's \
         actually attached and un-hidden, not keep the stale `-1` the mount-time \
         pass froze in before the host's own rule ever existed"
    );

    root.remove();
    style.remove();
}

#[wasm_bindgen_test]
fn an_initially_active_panels_hidden_view_revealed_by_host_css_does_not_get_a_redundant_tabindex() {
    // Adversarial self-review, round 11: the detached mount-time pass
    // can also be too *strict*, not just too lenient -- an ancestor
    // `View` carrying round 6's own real `hidden` attribute (set
    // whenever its class includes the bare `"hidden"` token, regardless
    // of what else is in that class string) reads as unreachable to
    // `candidate_is_reachable`'s attribute-only walk, even when a host's
    // own CSS rule overrides the UA's `[hidden] { display: none }`
    // default for that exact class -- the entire point of a real,
    // breakpoint-conditional `"hidden sm:block"`-style token. A one-way
    // "only ever add tabindex=0" mount-time pass would leave a
    // redundant panel-level Tab stop sitting next to the button's own
    // real one, for as long as this panel stays active without ever
    // being switched away from and back (unlike a *later* switch, which
    // `apply_tabs_selection`'s own identical reconcile call would fix).
    let doc = document();
    let style = inject_host_css(&doc, ".host-reveal { display: block; }");
    let root = fresh_root(&doc);

    mikui_web::Mikui::new()
        .expect("Mikui::new")
        .child(
            Tabs::new()
                .tab(
                    "A",
                    View::new()
                        .class("hidden host-reveal")
                        .child(Button::new("x").on_press(|| {})),
                )
                .tab("B", View::new().child(Text::new("b"))),
        )
        .run()
        .expect("run");

    let panels = root
        .query_selector_all("[role=\"tabpanel\"]")
        .expect("query_selector_all");
    let panel_a = panels
        .item(0)
        .expect("first panel")
        .dyn_into::<web_sys::Element>()
        .expect("panel is an Element");

    assert_eq!(
        panel_a.get_attribute("tabindex").as_deref(),
        Some("-1"),
        "panel A's button is really reachable once the host's own CSS overrides the \
         `hidden` attribute's UA default -- the mount-time pass must recognize that, \
         not leave a redundant tabindex=0 behind next to the button's own real stop"
    );

    root.remove();
    style.remove();
}

#[wasm_bindgen_test]
fn an_already_active_panels_control_hidden_after_mount_without_switching_tabs_still_gets_tabindex_zero(
) {
    // Change the host CSS after mount while panel A stays selected.
    let doc = document();
    let root = fresh_root(&doc);

    mikui_web::Mikui::new()
        .expect("Mikui::new")
        .child(
            Tabs::new()
                .tab(
                    "A",
                    View::new()
                        .child(Text::new("visible text"))
                        .child(Button::new("x").class("host-after-mount").on_press(|| {})),
                )
                .tab("B", View::new().child(Text::new("b"))),
        )
        .run()
        .expect("run");

    let panels = root
        .query_selector_all("[role=\"tabpanel\"]")
        .expect("query_selector_all");
    let panel_a = panels
        .item(0)
        .expect("first panel")
        .dyn_into::<web_sys::Element>()
        .expect("panel is an Element");

    assert_eq!(
        panel_a.get_attribute("tabindex").as_deref(),
        Some("-1"),
        "precondition: the button is genuinely reachable at mount, so panel A keeps \
         its generic baseline"
    );

    // The responsive breakpoint change itself, well after `run()`, with
    // panel A staying selected throughout -- no trigger click, no
    // `apply_tabs_selection` call at all.
    let style = inject_host_css(
        &doc,
        "@media (min-width: 0px) { .host-after-mount { display: none; } }",
    );

    let trigger_a = root
        .query_selector("[role=\"tablist\"] > button:nth-child(1)")
        .expect("query_selector")
        .expect("first trigger")
        .dyn_into::<web_sys::HtmlButtonElement>()
        .expect("trigger is a button");
    let tab_key = web_sys::KeyboardEventInit::new();
    tab_key.set_key("Tab");
    // A non-bubbling event reaches the document through capture.
    tab_key.set_bubbles(false);
    let event = web_sys::KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &tab_key)
        .expect("build Tab KeyboardEvent");
    trigger_a
        .dispatch_event(&event)
        .expect("dispatch Tab keydown");

    assert_eq!(
        trigger_a.get_attribute("aria-selected").as_deref(),
        Some("true")
    );
    assert_eq!(
        panel_a.get_attribute("tabindex").as_deref(),
        Some("0"),
        "the document's Tab listener must give the still-selected panel a Tab stop"
    );

    root.remove();
    style.remove();
}

#[wasm_bindgen_test]
fn content_visibility_hidden_respects_the_wrapper_display_in_both_tab_directions() {
    let doc = document();
    let root = fresh_root(&doc);
    mikui_web::Mikui::new()
        .expect("Mikui::new")
        .child(
            Tabs::new()
                .tab(
                    "A",
                    View::new().child(Text::new("visible text")).child(
                        View::new()
                            .class("host-skip-tab-content")
                            .child(Button::new("more").on_press(|| {})),
                    ),
                )
                .tab("B", View::new().child(Text::new("b"))),
        )
        .run()
        .expect("run");

    let panel = root
        .query_selector("[role='tabpanel']:not([hidden])")
        .expect("query panel")
        .expect("active panel");
    let wrapper = panel
        .query_selector(".host-skip-tab-content")
        .expect("query wrapper")
        .expect("button wrapper");
    let trigger = root
        .query_selector("[role='tab'][aria-selected='true']")
        .expect("query trigger")
        .expect("active trigger");
    let trailing = doc
        .create_element("button")
        .expect("create trailing button");
    doc.body()
        .expect("document body")
        .append_child(&trailing)
        .expect("append trailing button");

    // The browser harness can dispatch keydowns to the capture listener.
    // Sequential focus traversal requires trusted keyboard input.
    for (source, shift) in [(&trigger, false), (&trailing, true)] {
        let key = web_sys::KeyboardEventInit::new();
        key.set_key("Tab");
        key.set_shift_key(shift);
        key.set_bubbles(true);
        let event = web_sys::KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &key)
            .expect("build Tab keydown");

        assert_eq!(panel.get_attribute("tabindex").as_deref(), Some("-1"));
        let style = inject_host_css(
            &doc,
            ".host-skip-tab-content { content-visibility: hidden; }",
        );
        source.dispatch_event(&event).expect("dispatch Tab keydown");
        assert_eq!(
            panel.get_attribute("tabindex").as_deref(),
            Some("0"),
            "the active panel needs a tab stop with its only button skipped (Shift={shift})"
        );

        wrapper
            .set_attribute("style", "display: inline")
            .expect("make wrapper inline");
        source.dispatch_event(&event).expect("dispatch Tab keydown");
        assert_eq!(
            panel.get_attribute("tabindex").as_deref(),
            Some("-1"),
            "the inline wrapper's button is reachable (Shift={shift})"
        );

        wrapper.remove_attribute("style").expect("restore wrapper");
        source.dispatch_event(&event).expect("dispatch Tab keydown");
        assert_eq!(panel.get_attribute("tabindex").as_deref(), Some("0"));

        style.remove();
        source.dispatch_event(&event).expect("dispatch Tab keydown");
        assert_eq!(panel.get_attribute("tabindex").as_deref(), Some("-1"));
    }

    trailing.remove();
    root.remove();
}

#[wasm_bindgen_test]
fn a_disabled_element_with_an_explicit_tabindex_does_not_count_as_a_real_tab_stop() {
    // #581 review round 12, finding 2: the bare `[tabindex]` arm of
    // `FOCUSABLE_CANDIDATE_SELECTOR` matched any element with a
    // non-"-1" `tabindex`, without checking `disabled` the way every
    // other arm already does. `render_tabs` produces exactly this
    // shape for a disabled, selected trigger: it sets `disabled` on
    // every trigger whenever the whole bar is disabled, with no
    // exception for the active one, and gives the active trigger
    // `tabindex="0"` unconditionally (the roving-tabindex convention,
    // so re-enabling the bar later still lands correctly) -- but a
    // real browser never lets a disabled `<button>` receive focus
    // regardless of its own `tabindex`. A hand-built element with the
    // same two attributes stands in for that exact shape here, as a
    // narrower, more surgical unit test than a real nested `Tabs`
    // (see `a_disabled_selected_nested_tabs_trigger_does_not_count_as_
    // a_real_tab_stop`, below, for the literal, realistic repro): a
    // real nested `Tabs` whose inner panels are all reachable also
    // exercises `wire_tabs_panel_aria`'s own *separate* fallback (an
    // inner panel with no focusable content of its own gets promoted
    // to `tabindex="0"`, itself a real, legitimate Tab stop) at the
    // same time, so it alone doesn't pin down *which* mechanism a
    // passing assertion is actually crediting.
    let doc = document();
    let root = fresh_root(&doc);

    mikui_web::Mikui::new()
        .expect("Mikui::new")
        .child(
            Tabs::new()
                .tab("A", View::new().child(Text::new("a")))
                .tab("B", View::new().child(Text::new("b"))),
        )
        .run()
        .expect("run");

    let panels = root
        .query_selector_all("[role=\"tabpanel\"]")
        .expect("query_selector_all");
    let panel_a = panels
        .item(0)
        .expect("first panel")
        .dyn_into::<web_sys::Element>()
        .expect("panel is an Element");

    assert_eq!(
        panel_a.get_attribute("tabindex").as_deref(),
        Some("0"),
        "precondition: A's panel has only plain text, so it starts as its own Tab stop"
    );

    // Insert the disabled-but-tabindex="0" element directly into the
    // already-mounted, already-active panel -- the exact DOM shape
    // `render_tabs` would give a disabled, selected trigger, without
    // any nested-`Tabs`-specific side effects.
    let fake_disabled_trigger = doc.create_element("button").expect("create button");
    fake_disabled_trigger
        .set_attribute("tabindex", "0")
        .expect("set tabindex");
    fake_disabled_trigger
        .set_attribute("disabled", "")
        .expect("set disabled");
    panel_a
        .append_child(&fake_disabled_trigger)
        .expect("append fake disabled trigger");

    // Switch away and back -- `apply_tabs_selection`'s own reconcile
    // (round 11's two-way fix, shared with the mount-time pass via the
    // same `FOCUSABLE_CANDIDATE_SELECTOR` constant) runs again on panel
    // A, now with the fake disabled trigger present, exactly the way a
    // real disabled nested `Tabs`'s trigger would be evaluated.
    let trigger_b = root
        .query_selector("[role=\"tablist\"] > button:nth-child(2)")
        .expect("query_selector")
        .expect("second trigger")
        .dyn_into::<web_sys::HtmlButtonElement>()
        .expect("trigger is a button");
    trigger_b.click();
    let trigger_a = root
        .query_selector("[role=\"tablist\"] > button:nth-child(1)")
        .expect("query_selector")
        .expect("first trigger")
        .dyn_into::<web_sys::HtmlButtonElement>()
        .expect("trigger is a button");
    trigger_a.click();

    assert_eq!(
        panel_a.get_attribute("tabindex").as_deref(),
        Some("0"),
        "the disabled element is not a real Tab stop despite its own tabindex=\"0\",          so panel A must stay one itself -- otherwise nothing inside it is reachable          by a real keyboard user at all"
    );

    root.remove();
}

#[wasm_bindgen_test]
fn shift_tab_from_below_an_already_active_panel_still_reconciles_its_stale_tabindex() {
    // Shift+Tab can enter the panel from a control outside the app.
    let doc = document();
    let root = fresh_root(&doc);

    mikui_web::Mikui::new()
        .expect("Mikui::new")
        .child(
            Tabs::new()
                .tab(
                    "A",
                    View::new()
                        .child(Text::new("visible text"))
                        .child(Button::new("x").class("host-shift-tab").on_press(|| {})),
                )
                .tab("B", View::new().child(Text::new("b"))),
        )
        .run()
        .expect("run");

    let panels = root
        .query_selector_all("[role=\"tabpanel\"]")
        .expect("query_selector_all");
    let panel_a = panels
        .item(0)
        .expect("first panel")
        .dyn_into::<web_sys::Element>()
        .expect("panel is an Element");

    assert_eq!(
        panel_a.get_attribute("tabindex").as_deref(),
        Some("-1"),
        "precondition: the button is genuinely reachable at mount"
    );

    let style = inject_host_css(&doc, ".host-shift-tab { display: none; }");

    // A trailing element, appended after the whole mounted app, with
    // no relationship to any trigger at all -- the Shift+Tab keydown
    // below is dispatched from here, not from panel A or its trigger.
    let trailing = doc.create_element("button").expect("create button");
    doc.body()
        .expect("document body")
        .append_child(&trailing)
        .expect("append trailing button");

    let shift_tab = web_sys::KeyboardEventInit::new();
    shift_tab.set_key("Tab");
    shift_tab.set_shift_key(true);
    shift_tab.set_bubbles(true);
    let event = web_sys::KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &shift_tab)
        .expect("build Shift+Tab KeyboardEvent");
    trailing
        .dispatch_event(&event)
        .expect("dispatch Shift+Tab keydown");

    assert_eq!(
        panel_a.get_attribute("tabindex").as_deref(),
        Some("0"),
        "a Tab press anywhere on the page, not just on panel A's own trigger, must \
         still reconcile panel A's stale tabindex"
    );

    trailing.remove();
    root.remove();
    style.remove();
}

#[wasm_bindgen_test]
fn a_disabled_selected_nested_tabs_trigger_does_not_count_as_a_real_tab_stop() {
    // #581 review round 12, finding 2's literal repro: "the renderer
    // emits [a disabled, tabindex="0" trigger] for the selected
    // trigger of a disabled nested `Tabs`. If the nested panel is
    // hidden and the outer panel has no other controls, the outer
    // panel loses its Tab stop even though the browser skips the
    // disabled trigger." Hiding the nested `Tabs`'s own panels via
    // host CSS (rather than leaving them reachable, as a plain nested
    // `Tabs` would by default) removes `wire_tabs_panel_aria`'s own
    // *separate* no-focusable-content fallback from the picture --
    // `candidate_is_reachable_after_mount` checks a candidate's own
    // computed `display` on the very first step of its ancestor walk,
    // so a nested panel matching `.host-nested > [role="tabpanel"]`
    // is excluded as a candidate in its own right, regardless of its
    // own fallback `tabindex="0"`. That leaves the disabled, selected
    // trigger as the *only* remaining candidate under the outer panel
    // -- exactly isolating the selector bug this round's other test
    // (`a_disabled_element_with_an_explicit_tabindex_does_not_count_
    // as_a_real_tab_stop`) targets more narrowly.
    let doc = document();
    let style = inject_host_css(
        &doc,
        ".host-nested > [role=\"tabpanel\"] { display: none; }",
    );
    let root = fresh_root(&doc);

    mikui_web::Mikui::new()
        .expect("Mikui::new")
        .child(
            Tabs::new()
                .tab(
                    "A",
                    View::new().child(
                        Tabs::new()
                            .disabled(true)
                            .class("host-nested")
                            .tab("x", View::new().child(Text::new("x")))
                            .tab("y", View::new().child(Text::new("y"))),
                    ),
                )
                .tab("B", View::new().child(Text::new("b"))),
        )
        .run()
        .expect("run");

    let panels = root
        .query_selector_all("[role=\"tabpanel\"]")
        .expect("query_selector_all");
    let outer_panel_a = panels
        .item(0)
        .expect("outer panel A is the first tabpanel in document order")
        .dyn_into::<web_sys::Element>()
        .expect("panel is an Element");

    let nested_trigger = outer_panel_a
        .query_selector("[role=\"tablist\"] > button:nth-child(1)")
        .expect("query_selector")
        .expect("nested active trigger");
    assert_eq!(
        nested_trigger.get_attribute("tabindex").as_deref(),
        Some("0"),
        "precondition: the nested active trigger really does carry tabindex=\"0\""
    );
    assert!(
        nested_trigger.has_attribute("disabled"),
        "precondition: the nested trigger really is disabled"
    );

    assert_eq!(
        outer_panel_a.get_attribute("tabindex").as_deref(),
        Some("0"),
        "the disabled nested trigger is not a real Tab stop, and the host CSS hides \
         the nested panels' own fallback stop too, so the outer panel must become a \
         Tab stop itself -- otherwise nothing inside it is reachable at all"
    );

    root.remove();
    style.remove();
}
