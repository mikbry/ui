//! When a tree Tooltip opens on the Web renderer: by itself when it is
//! attached to a button with `Tooltip::trigger`; otherwise only when its host
//! sets `visible` or attaches a `TooltipBinding`.
#![cfg(target_arch = "wasm32")]

use mikui_core::components::{Button, Mikui, Tooltip};
use mikui_core::geometry::{Point, Rect, Size};
use mikui_core::headless::TooltipState;
use mikui_core::overlay::OverlayStack;
use mikui_runtime::{AppTree, NodeKind};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::tooltip::TooltipBinding;
use std::{cell::RefCell, rc::Rc, time::Duration};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::*;
use web_sys::{Element, Event, HtmlElement};

wasm_bindgen_test_configure!(run_in_browser);

struct Row {
    binding: Option<TooltipBinding>,
    root: Element,
    anchor: HtmlElement,
    bubble: Element,
    _tree: Rc<RefCell<AppTree>>,
}

impl Row {
    fn with_tooltip(tooltip: Tooltip, bind: bool) -> Self {
        let doc = web_sys::window().unwrap().document().unwrap();
        let core = Mikui::new().child(Button::new("Save")).child(tooltip);
        let (tree, _) = core.into_parts();
        let id = tree.get(tree.root()).unwrap().children[1];
        let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
            panic!("second child is not the tooltip")
        };
        let props = props.clone();
        let tree = Rc::new(RefCell::new(tree));
        let root = render_tree(
            &tree.borrow(),
            &doc,
            &WebRendererRegistry::with_defaults(),
            "",
            &tree,
        )
        .unwrap();
        doc.body().unwrap().append_child(&root).unwrap();
        let anchor = root
            .query_selector("button")
            .unwrap()
            .expect("rendered button")
            .dyn_into::<HtmlElement>()
            .unwrap();
        let bubble = root.query_selector("[role=tooltip]").unwrap().unwrap();
        let binding = bind.then(|| {
            TooltipBinding::new(
                anchor.clone().into(),
                bubble.clone(),
                props,
                TooltipState::with_delays(Duration::from_millis(80), Duration::from_millis(40)),
                Rc::new(RefCell::new(OverlayStack::new())),
                id,
            )
            .unwrap()
        });
        Self {
            binding,
            root,
            anchor,
            bubble,
            _tree: tree,
        }
    }

    fn new(bind: bool) -> Self {
        Self::with_tooltip(Tooltip::new("Save the file").anchor(anchor_rect()), bind)
    }

    fn event(&self, name: &str) {
        self.anchor
            .dispatch_event(&Event::new(name).unwrap())
            .unwrap();
    }

    fn shown(&self) -> bool {
        self.bubble
            .unchecked_ref::<HtmlElement>()
            .style()
            .get_property_value("display")
            .unwrap()
            != "none"
    }
}

impl Drop for Row {
    fn drop(&mut self) {
        drop(self.binding.take());
        self.root.remove();
    }
}

fn anchor_rect() -> Rect {
    Rect::new(Point::new(10.0, 10.0), Size::new(80.0, 32.0))
}

async fn sleep(ms: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        web_sys::window()
            .unwrap()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms)
            .unwrap();
    });
    JsFuture::from(promise).await.unwrap();
}

// A tooltip that only follows a button in the tree is not tied to it: its host
// owns the anchor, and may show it with `visible` or its own binding.
#[wasm_bindgen_test(async)]
async fn unattached_tree_tooltip_stays_closed_on_hover_and_focus() {
    let row = Row::new(false);
    assert!(!row.shown());
    row.event("pointerenter");
    row.anchor.focus().unwrap();
    row.event("focus");
    sleep(300).await;
    assert!(!row.shown(), "a tooltip with no trigger opened by itself");
    assert_eq!(row.anchor.get_attribute("aria-describedby"), None);
}

// `Mikui::mount` goes through the same `render_tree` call as above and adds
// no tooltip wiring, so no separate high-level test is needed.

#[wasm_bindgen_test(async)]
async fn bound_tree_tooltip_opens_on_anchor_hover_and_focus() {
    let row = Row::new(true);
    assert!(!row.shown());
    row.event("pointerenter");
    sleep(1000).await;
    assert!(row.shown(), "bound tooltip must open after hover");
    row.event("pointerleave");
    sleep(300).await;
    assert!(!row.shown(), "bound tooltip must close after pointer leave");
    row.anchor.focus().unwrap();
    row.event("focus");
    sleep(300).await;
    assert!(row.shown(), "bound tooltip must open after focus");
}

#[wasm_bindgen_test]
fn visible_tree_tooltip_renders_shown() {
    let shown = Row::with_tooltip(
        Tooltip::new("Save the file")
            .anchor(anchor_rect())
            .visible(true),
        false,
    );
    assert!(shown.shown(), "visible(true) must render shown");
    let hidden = Row::with_tooltip(
        Tooltip::new("Save the file")
            .anchor(anchor_rect())
            .visible(false),
        false,
    );
    assert!(!hidden.shown(), "visible(false) must render hidden");
}

/// A tooltip attached to its button with `Tooltip::trigger`, rendered with no
/// binding made by the test.
struct Attached {
    root: Element,
    button: HtmlElement,
    bubble: HtmlElement,
    _tree: Rc<RefCell<AppTree>>,
}

impl Attached {
    fn new(button: Button) -> Self {
        let doc = web_sys::window().unwrap().document().unwrap();
        let tooltip = Tooltip::new("Save the file").trigger(button);
        let (tree, _) = Mikui::new().child(tooltip).into_parts();
        let tree = Rc::new(RefCell::new(tree));
        let root = render_tree(
            &tree.borrow(),
            &doc,
            &WebRendererRegistry::with_defaults(),
            "",
            &tree,
        )
        .unwrap();
        doc.body().unwrap().append_child(&root).unwrap();
        let find = |selector: &str| {
            root.query_selector(selector)
                .unwrap()
                .expect(selector)
                .dyn_into::<HtmlElement>()
                .unwrap()
        };
        let (button, bubble) = (find("button"), find("[role=tooltip]"));
        Self {
            root,
            button,
            bubble,
            _tree: tree,
        }
    }

    fn event(&self, name: &str) {
        self.button
            .dispatch_event(&Event::new(name).unwrap())
            .unwrap();
    }

    /// Whether the bubble takes up room on the page, whatever hides it.
    fn shown(&self) -> bool {
        self.bubble.offset_width() > 0 && self.bubble.offset_height() > 0
    }
}

impl Drop for Attached {
    fn drop(&mut self) {
        self.root.remove();
    }
}

#[wasm_bindgen_test(async)]
async fn attached_tree_tooltip_opens_on_hover() {
    let row = Attached::new(Button::new("Save"));
    assert!(!row.shown());
    row.event("pointerenter");
    sleep(300).await;
    assert!(row.shown(), "tooltip never opened after hover");
    assert_eq!(row.bubble.text_content().unwrap(), "Save the file");
    row.event("pointerleave");
    sleep(100).await;
    assert!(!row.shown(), "tooltip stayed open after pointer leave");
}

#[wasm_bindgen_test(async)]
async fn attached_tree_tooltip_opens_on_focus() {
    let row = Attached::new(Button::new("Save"));
    assert!(!row.shown());
    row.button.focus().unwrap();
    let doc = web_sys::window().unwrap().document().unwrap();
    assert!(doc.active_element().as_ref() == Some(row.button.as_ref()));
    // A page without window focus moves the active element but sends no event.
    row.event("focus");
    assert!(row.shown(), "tooltip never opened after focus");
    assert_eq!(
        row.button.get_attribute("aria-describedby").as_deref(),
        Some(row.bubble.id().as_str())
    );
    row.event("blur");
    assert!(!row.shown(), "tooltip stayed open after blur");
}

#[wasm_bindgen_test(async)]
async fn attached_tree_tooltip_stays_closed_on_a_disabled_button() {
    let row = Attached::new(Button::new("Save").disabled(true));
    row.event("pointerenter");
    row.event("focus");
    sleep(300).await;
    assert!(!row.shown(), "tooltip opened on a disabled button");
}
