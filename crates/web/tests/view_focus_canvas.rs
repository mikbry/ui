#![cfg(all(target_arch = "wasm32", feature = "webgpu"))]
//! The focus of a group of views in the canvas.
mod view_focus;

use mikui_graphics::{WgpuRendererRegistry, WgpuTheme};
use mikui_runtime::NodeId;
use mikui_web::canvas::CanvasHandle;
use mikui_web::document;
use view_focus::{attach, heard, view};
use wasm_bindgen::{prelude::wasm_bindgen, JsCast};
use wasm_bindgen_test::*;
use web_sys::HtmlCanvasElement;

wasm_bindgen_test_configure!(run_in_browser);

struct Mounted {
    canvas: HtmlCanvasElement,
    handle: CanvasHandle,
    members: Vec<NodeId>,
}

async fn mount(marked: bool) -> Mounted {
    let canvas: HtmlCanvasElement = document()
        .create_element("canvas")
        .unwrap()
        .dyn_into()
        .unwrap();
    canvas
        .style()
        .set_css_text("position:fixed;top:0;left:0;width:400px;height:320px");
    attach(&canvas);
    let (app, members) = view(marked);
    let handle = mikui_web::canvas::mount(
        canvas.clone(),
        app,
        WgpuRendererRegistry::with_defaults(),
        WgpuTheme::default(),
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await
    .unwrap();
    Mounted {
        canvas,
        handle,
        members,
    }
}

thread_local! {
    static TRUSTED: std::cell::RefCell<Option<Mounted>> = const { std::cell::RefCell::new(None) };
}

/// For `view_focus.mjs`, which uses the browser's own input.
/// The runner passes a canvas of its own, which is not used.
#[wasm_bindgen]
pub async fn view_focus_mount(canvas: web_sys::Element, marked: bool) {
    canvas.remove();
    let mounted = mount(marked).await;
    TRUSTED.set(Some(mounted));
}

/// `[focused member, whether it shows the ring, what the view heard]`.
#[wasm_bindgen]
pub fn view_focus_state() -> String {
    TRUSTED.with_borrow(|mounted| {
        let (focused, ring) = mounted.as_ref().unwrap().focus();
        // As the DOM says it: a control that is no member is none.
        let member = focused.filter(|&m| Some(m) != OTHER);
        let ring = member.is_some() && ring.is_some();
        serde_json::json!([member.map(|m| m.to_string()), ring, heard()]).to_string()
    })
}

#[wasm_bindgen]
pub fn view_focus_center(member: usize) -> Vec<f64> {
    let (x, y) = TRUSTED.with_borrow(|mounted| mounted.as_ref().unwrap().center(member));
    vec![x.into(), y.into()]
}

impl Mounted {
    fn key(&self, key: &str, shift: bool) {
        let init = web_sys::KeyboardEventInit::new();
        init.set_key(key);
        init.set_code(if key == " " { "Space" } else { key });
        init.set_shift_key(shift);
        init.set_cancelable(true);
        let event =
            web_sys::KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init).unwrap();
        self.canvas.dispatch_event(&event).unwrap();
    }

    fn center(&self, member: usize) -> (f32, f32) {
        let id = self.members[member];
        self.handle.inspect(|_, layouts| {
            let rect = layouts.iter().find(|l| l.node == id).unwrap().rect;
            (
                rect.origin.x + rect.size.width / 2.,
                rect.origin.y + rect.size.height / 2.,
            )
        })
    }

    fn pointer(&self, kind: &str, (x, y): (f32, f32), pointer: &str, button: i16) {
        let init = web_sys::PointerEventInit::new();
        init.set_pointer_id(if pointer == "touch" { 7 } else { 1 });
        init.set_pointer_type(pointer);
        init.set_client_x(x as i32);
        init.set_client_y(y as i32);
        init.set_button(button);
        init.set_cancelable(true);
        let event = web_sys::PointerEvent::new_with_event_init_dict(kind, &init).unwrap();
        self.canvas.dispatch_event(&event).unwrap();
    }

    /// The focused member, and the member that shows the ring.
    fn focus(&self) -> (Option<usize>, Option<usize>) {
        let at = |id: Option<NodeId>| {
            id.map(|id| {
                self.members
                    .iter()
                    .position(|&m| m == id)
                    .unwrap_or(usize::MAX)
            })
        };
        let (focused, ring) = self.handle.debug_focus();
        (at(focused), at(ring))
    }
}

const NOWHERE: (f32, f32) = (390., 310.);
const NONE: [&str; 0] = [];
/// A control that is no member.
const OTHER: Option<usize> = Some(usize::MAX);

fn both(member: usize) -> (Option<usize>, Option<usize>) {
    (Some(member), Some(member))
}

#[wasm_bindgen_test]
async fn arrows_and_tab_reach_a_disabled_member_which_does_nothing() {
    let m = mount(true).await;
    // Before, then into the group.
    m.key("Tab", false);
    m.key("Tab", false);
    assert_eq!(m.focus(), both(0));
    m.key("ArrowRight", false);
    assert_eq!(m.focus(), both(1));
    m.key("Enter", false);
    m.key(" ", false);
    assert_eq!(m.focus(), both(1));
    m.key("ArrowRight", false);
    assert_eq!(m.focus(), both(2));
    m.key("ArrowLeft", false);
    assert_eq!(m.focus(), both(1));
    m.key("Tab", false);
    assert_eq!(m.focus().0, OTHER);
    m.key("Tab", true);
    assert_eq!(m.focus(), both(1));
    m.key("ArrowRight", true);
    assert_eq!(m.focus(), both(2), "the plain name arrives");
    assert_eq!(heard(), NONE, "the view's own moves and no activation");
}

#[wasm_bindgen_test]
async fn tab_onto_a_stop_that_is_not_the_present_member_is_heard() {
    let m = mount(true).await;
    let members = m.members.clone();
    m.handle.debug_edit_tree(|tree| {
        use mikui_runtime::view_geometry::ElementAttributes;
        for (index, &id) in members.iter().enumerate() {
            let mut attributes = tree.presentation::<ElementAttributes>(id).unwrap().clone();
            for (name, value) in &mut attributes.0 {
                if *name == "tabindex" {
                    *value = if index == 2 { "0" } else { "-1" }.into();
                }
            }
            tree.set_presentation(id, attributes);
        }
    });
    m.key("Tab", false);
    m.key("Tab", false);
    assert_eq!(m.focus(), both(2));
    assert_eq!(heard(), ["focus 2"]);
}

#[wasm_bindgen_test]
async fn a_mouse_moves_the_focus_on_the_way_down_and_shows_no_ring() {
    let m = mount(true).await;
    let (two, three, off) = (m.center(2), m.center(3), m.center(1));
    m.pointer("pointerdown", two, "mouse", 0);
    assert_eq!(m.focus(), (Some(2), None));
    assert_eq!(heard(), ["focus 2"]);
    m.pointer("pointerup", NOWHERE, "mouse", 0);
    assert_eq!(m.focus(), (Some(2), None));
    assert_eq!(heard(), NONE);
    // A click.
    m.pointer("pointerdown", three, "mouse", 0);
    m.pointer("pointerup", three, "mouse", 0);
    assert_eq!(m.focus(), (Some(3), None));
    assert_eq!(heard(), ["focus 3", "activate 3"]);
    // The next key shows the ring, an arrow that moves nothing too.
    m.key("ArrowRight", false);
    assert_eq!(m.focus(), both(3));
    for (key, member, at) in [("Enter", 2, two), (" ", 3, three)] {
        m.pointer("pointerdown", at, "mouse", 0);
        m.pointer("pointerup", at, "mouse", 0);
        assert_eq!(m.focus(), (Some(member), None));
        m.key(key, false);
        assert_eq!(m.focus(), both(member), "{key}");
    }
    heard();
    m.pointer("pointerdown", off, "mouse", 0);
    assert_eq!(m.focus(), (None, None));
    m.pointer("pointerup", off, "mouse", 0);
    assert_eq!(m.focus(), (None, None));
    assert_eq!(heard(), NONE);
}

#[wasm_bindgen_test]
async fn a_right_press_moves_the_focus_and_activates_nothing() {
    let m = mount(true).await;
    let (two, off) = (m.center(2), m.center(1));
    m.pointer("pointerdown", two, "mouse", 2);
    m.pointer("pointerup", two, "mouse", 2);
    assert_eq!(m.focus(), (Some(2), None));
    assert_eq!(heard(), ["focus 2"]);
    m.pointer("pointerdown", off, "mouse", 2);
    assert_eq!(m.focus(), (None, None));
    assert_eq!(heard(), NONE);
}

#[wasm_bindgen_test]
async fn a_tap_focuses_and_activates_and_a_touch_that_moves_away_does_nothing() {
    let m = mount(true).await;
    let (two, three, off) = (m.center(2), m.center(3), m.center(1));
    m.pointer("pointerdown", two, "touch", 0);
    assert_eq!(m.focus(), (None, None), "nothing on the way down");
    assert_eq!(heard(), NONE);
    m.pointer("pointerup", two, "touch", 0);
    assert_eq!(m.focus(), (Some(2), None));
    assert_eq!(heard(), ["focus 2", "activate 2"]);
    // With the ring shown, a touch that moves away leaves it.
    m.key("ArrowRight", false);
    assert_eq!(m.focus(), both(3));
    for start in [three, off] {
        m.pointer("pointerdown", start, "touch", 0);
        m.pointer("pointermove", NOWHERE, "touch", 0);
        m.pointer("pointerup", NOWHERE, "touch", 0);
        assert_eq!(m.focus(), both(3));
        m.pointer("pointerdown", start, "touch", 0);
        m.pointer("pointercancel", NOWHERE, "touch", 0);
        assert_eq!(m.focus(), both(3));
    }
    assert_eq!(heard(), NONE);
    m.pointer("pointerdown", off, "touch", 0);
    m.pointer("pointerup", off, "touch", 0);
    assert_eq!(m.focus(), (None, None));
    assert_eq!(heard(), NONE);
}

#[wasm_bindgen_test]
async fn an_ordinary_group_is_as_before() {
    let m = mount(false).await;
    let (two, off) = (m.center(2), m.center(1));
    m.pointer("pointerdown", two, "mouse", 0);
    assert_eq!(m.focus(), (None, None), "no focus on the way down");
    m.pointer("pointerup", two, "mouse", 0);
    assert_eq!(m.focus().0, Some(2));
    assert_eq!(heard(), ["activate 2"]);
    // The disabled member takes neither the press nor the keys.
    m.key("ArrowLeft", false);
    assert_eq!(m.focus(), both(1), "a view may still move onto it");
    m.key("ArrowLeft", false);
    assert_eq!(m.focus(), both(1), "and no key reaches it");
    m.pointer("pointerdown", off, "mouse", 0);
    m.pointer("pointerup", off, "mouse", 0);
    assert_eq!(heard(), NONE);
}
