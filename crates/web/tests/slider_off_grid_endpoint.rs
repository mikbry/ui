#![cfg(target_arch = "wasm32")]
//! Browser regression test for a code-review finding on #580/#598.
//!
//! A native `<input type="range">`'s own value-sanitization algorithm
//! (https://html.spec.whatwg.org/multipage/input.html#range-state-(type=range))
//! snaps an assigned value to the nearest point on the step grid measured
//! from `min` — including the logical `max` itself, when `max - min` isn't
//! an exact multiple of `step`. `mikui_core::headless::Slider::snap`
//! deliberately leaves `min`/`max` untouched (so `End`/a full-width drag can
//! always reach the real endpoints), so `min=0, max=10, step=3` keeps
//! `value=10` reachable in the tree — but before `render_slider`'s fix, the
//! native `<input>` it renders could never actually show or reach that same
//! `10` through any native interaction: dragging all the way right or
//! pressing `End` only ever landed on `9`, the nearest on-grid point, and
//! the control's own `.value` silently diverged from what the rest of the
//! application (and every other backend) considered this slider's value to
//! be.
//!
//! `render_slider`'s fix (#598 review round 2) isn't "use the real `step`
//! unless the grid looks uneven" — an earlier draft classified alignment
//! with an `f32` tolerance heuristic, and that heuristic itself had a real
//! false negative (`min=0, max=10.0005, step=1`: a `0.0005` endpoint gap
//! under its `1e-3`-scaled tolerance, so it called the grid "aligned" and
//! trusted the native `step` anyway, see
//! `a_max_a_hair_past_the_last_even_step_still_reaches_its_real_value`
//! below). The actual fix sets the native element's own `step` to `"any"`
//! *unconditionally* and replays every keyboard/drag interaction through
//! `mikui_core::headless::Slider`'s own entry points instead — there is no
//! "is this grid even?" question left to answer wrong.
//!
//! A `Slider` is now elements with a range input in each thumb, which follows
//! the same rules. A hand-pushed `"slider"` node keeps the input above.
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use mikui_core::components::{slider, Mikui as CoreMikui, Slider};
use mikui_runtime::{AppTree, NodeId};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

/// Mounts a single `Slider` and returns its `<input>` plus the tree it's
/// backed by, so a test can both drive the control and read the
/// application's own authoritative state back out.
fn mount_slider(slider: Slider) -> (web_sys::HtmlInputElement, Rc<RefCell<AppTree>>, NodeId) {
    let core = CoreMikui::new().child(slider);
    let (tree, _unused_registry) = core.into_parts();
    let root_id = tree.get(tree.root()).unwrap().children[0];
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

    let input = wrapper
        .query_selector("input")
        .expect("query_selector")
        .expect("an input element")
        .dyn_into::<web_sys::HtmlInputElement>()
        .expect("input is an HtmlInputElement");

    (input, tree_rc, root_id)
}

fn tree_value(tree: &Rc<RefCell<AppTree>>, id: NodeId) -> f64 {
    let found = slider::read(&tree.borrow(), id).expect("a slider");
    f64::from(found.values[0])
}

#[wasm_bindgen_test]
fn slider_at_an_off_grid_max_renders_the_real_value_not_the_nearest_step() {
    let (input, _tree, _id) = mount_slider(Slider::new().min(0.0).max(10.0).step(3.0).value(10.0));

    assert_eq!(
        input.value_as_number(),
        10.0,
        "the rendered <input type=range> must show the tree's own off-grid \
         max (10), not the nearest on-grid value the browser's own \
         sanitizer would otherwise snap it down to (9)"
    );
    // `render_slider` sets the native element's own `step` to `"any"`
    // unconditionally now (#598 review round 2 — see that function's own
    // doc for why a "is this grid actually even?" classification was
    // dropped rather than fixed again), so this is no longer specific to
    // an uneven grid, but it's still the load-bearing assertion for *this*
    // test: `input.value_as_number()` above only reads back what the DOM
    // itself reports, and a real browser's sanitizer would silently
    // overrule that reported value later (e.g. on the next native
    // interaction) if `step` ever disagreed with it.
    assert_eq!(input.step(), "any");
}

#[wasm_bindgen_test]
fn slider_at_an_on_grid_value_is_unaffected() {
    let (input, _tree, _id) = mount_slider(Slider::new().min(0.0).max(10.0).step(5.0).value(5.0));

    assert_eq!(input.value_as_number(), 5.0);
    // Not "5": `render_slider` never trusts the real `step` for the native
    // element at all any more (every grid, even or not, goes through
    // `step="any"` plus the manual oninput/onkeydown replay) — see that
    // function's own doc.
    assert_eq!(input.step(), "any");
}

/// Regression for #598 review round 2: the grid-alignment *classifier*
/// `render_slider` used to run before committing to `step="any"` was a
/// tolerance heuristic over `f32` arithmetic, and this is a real
/// `min`/`max`/`step` triple it got wrong — `max - min = 10.0005`, one step
/// (`1.0`) short of the nearest grid point below it (`10.0`) by only
/// `0.0005`, under the heuristic's `1e-3`-scaled tolerance, so it called
/// this grid "aligned" and trusted the native `step="1"` — which then
/// silently capped the control at `10.0`, one `0.0005` short of the tree's
/// own real max. Removing the classifier (this crate's `render_slider` now
/// always sets `step="any"`) fixes this not by picking a better tolerance,
/// but by never asking the question at all.
#[wasm_bindgen_test]
fn a_max_a_hair_past_the_last_even_step_still_reaches_its_real_value() {
    let (input, _tree, _id) =
        mount_slider(Slider::new().min(0.0).max(10.0005).step(1.0).value(10.0005));

    assert_eq!(input.value_as_number(), 10.0005);
    assert_eq!(input.step(), "any");
}

/// Regression for a narrower variant of the same bug: `serde_json::
/// json!(f32_value)` widens to `f64` carrying that `f32`'s own binary
/// noise (`0.1_f32` widens to `0.10000000149011612_f64`), so naively
/// formatting `props["value"].as_f64()` (without the `as f32` cast
/// `render_slider` now does first) for the native element's `value`
/// attribute would produce `"1.0000000149..."`-style noise instead of a
/// clean `"0.3"` — visibly wrong even though `step` itself is now a
/// hardcoded `"any"` literal, not derived from any of `min`/`max`/`step`'s
/// own f32 values, so it can no longer be the thing this particular noise
/// corrupts. `.value(0.3)`, not `.value(1.0)`: `1.0` has an exact `f32`
/// representation (no widening noise to speak of either way), so it would
/// pass identically whether or not `render_slider` actually casts to `f32`
/// before formatting — `0.3` doesn't, so this only passes if that cast is
/// really there.
#[wasm_bindgen_test]
fn the_default_point_one_step_configuration_reaches_its_max() {
    let (input, tree, id) = mount_slider(Slider::new().min(0.0).max(1.0).step(0.1).value(0.3));

    assert_eq!(
        input.value(),
        "0.3",
        "formatting f32 noise must not leak into the native element's \
         value attribute"
    );
    assert_eq!(input.step(), "any");

    input.set_value("0.5");
    let event = web_sys::Event::new("input").expect("Event::new");
    input
        .dispatch_event(&event)
        .expect("dispatch_event should succeed");
    assert_eq!(tree_value(&tree, id), 0.5);
    assert_eq!(input.value_as_number(), 0.5);
}

#[wasm_bindgen_test]
fn dragging_to_an_off_grid_max_actually_reaches_it() {
    let (input, tree, id) = mount_slider(Slider::new().min(0.0).max(10.0).step(3.0).value(6.0));

    // Simulate the browser driving a full-right drag: the native control
    // sets its own `.value` to its `max` attribute ("10") and fires
    // `input`, which `render_slider`'s `oninput` listener picks up.
    input.set_value("10");
    let event = web_sys::Event::new("input").expect("Event::new");
    input
        .dispatch_event(&event)
        .expect("dispatch_event should succeed");

    assert_eq!(
        tree_value(&tree, id),
        10.0,
        "a full-right drag must actually land on the off-grid max in the \
         application's own state, not get stuck one step short of it"
    );
    assert_eq!(input.value_as_number(), 10.0);
}

#[wasm_bindgen_test]
fn pressing_end_on_an_off_grid_max_actually_reaches_it() {
    let (input, tree, id) = mount_slider(Slider::new().min(0.0).max(10.0).step(3.0).value(6.0));

    let init = web_sys::KeyboardEventInit::new();
    init.set_key("End");
    let event = web_sys::KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init)
        .expect("KeyboardEvent::new_with_keyboard_event_init_dict");
    input
        .dispatch_event(&event)
        .expect("dispatch_event should succeed");

    assert_eq!(
        tree_value(&tree, id),
        10.0,
        "End must actually land on the off-grid max in the application's \
         own state — with step=\"any\" in effect, the browser's own native \
         End handling no longer agrees with the real step, so render_slider \
         must replay it through mikui_core::components::slider::jump_to_max \
         itself"
    );
    assert_eq!(input.value_as_number(), 10.0);
}

#[wasm_bindgen_test]
fn a_hand_pushed_slider_node_keeps_its_native_input() {
    let mut tree = AppTree::new();
    let props = serde_json::json!({"min": 0.0, "max": 10.0, "step": 3.0, "value": 10.0});
    let root = tree.root();
    let id = tree.push_custom(root, "slider", props, "").unwrap();
    let tree = Rc::new(RefCell::new(tree));
    let wrapper = render_tree(
        &tree.borrow(),
        &document(),
        &WebRendererRegistry::with_defaults(),
        "",
        &tree,
    )
    .expect("render_tree");
    let input = wrapper
        .first_element_child()
        .unwrap()
        .dyn_into::<web_sys::HtmlInputElement>()
        .expect("the node is the input itself");

    assert_eq!(input.value_as_number(), 10.0);
    assert_eq!(input.step(), "any");
    input.set_value("4.4");
    input
        .dispatch_event(&web_sys::Event::new("input").unwrap())
        .unwrap();
    assert_eq!(slider::read(&tree.borrow(), id).unwrap().values, [3.0]);
}
