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
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use mikui_core::components::{Mikui as CoreMikui, Slider};
use mikui_runtime::{AppTree, NodeId, NodeKind};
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
    let tree = tree.borrow();
    let node = tree.get(id).expect("node still in the tree");
    let NodeKind::Custom { props, .. } = &node.kind else {
        panic!("expected a Custom node")
    };
    props.get("value").and_then(|v| v.as_f64()).unwrap_or(0.0)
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
    // The grid is uneven here (10 isn't a multiple of 3 from 0), so `step`
    // stays `"any"` permanently by design (`step_grid_is_uneven`'s own
    // doc) — re-tightening it back to the real step would re-run the
    // browser's own sanitizer and silently snap the value away from 10
    // again.
    assert_eq!(input.step(), "any");
}

#[wasm_bindgen_test]
fn slider_at_an_on_grid_value_is_unaffected() {
    let (input, _tree, _id) = mount_slider(Slider::new().min(0.0).max(10.0).step(5.0).value(5.0));

    assert_eq!(input.value_as_number(), 5.0);
    assert_eq!(input.step(), "5");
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
