#![cfg(all(target_arch = "wasm32", feature = "webgpu"))]

use mikui_core::components::{Dialog, Mikui, Popover, Select, SelectOption, View};
use mikui_graphics::{WgpuRendererRegistry, WgpuTheme};
use mikui_web::canvas::{mount, CanvasHandle};
use mikui_web::utils::document;
use serde_json::Value;
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::*;
use web_sys::HtmlCanvasElement;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen(
    inline_js = "export function list_pointer(canvas, type, x, y, buttons) {
    const rect = canvas.getBoundingClientRect();
    canvas.dispatchEvent(new PointerEvent(type, {bubbles:true, cancelable:true,
        pointerId:1, isPrimary:true, pointerType:'mouse', button:0, buttons,
        clientX:rect.left+x, clientY:rect.top+y}));
}
export function list_scroll_partly_out(canvas) {
    canvas.style.marginTop = '100vh';
    canvas.style.marginBottom = '100vh';
    window.scrollTo(0, 0);
    window.scrollBy(0, canvas.getBoundingClientRect().top - (window.innerHeight - 150));
}
export function list_key(canvas, key) {
    const code = key === ' ' ? 'Space' : key.length === 1 ? 'Key' + key.toUpperCase() : key;
    canvas.dispatchEvent(new KeyboardEvent('keydown', {bubbles:true, cancelable:true, key, code}));
    canvas.dispatchEvent(new KeyboardEvent('keyup', {bubbles:true, cancelable:true, key, code}));
}
export function list_wheel(canvas, x, y, deltaY) {
    const rect = canvas.getBoundingClientRect();
    canvas.dispatchEvent(new WheelEvent('wheel', {bubbles:true, cancelable:true,
        clientX:rect.left+x, clientY:rect.top+y, deltaY}));
}"
)]
extern "C" {
    fn list_pointer(canvas: &HtmlCanvasElement, kind: &str, x: f32, y: f32, buttons: u16);
    fn list_key(canvas: &HtmlCanvasElement, key: &str);
    fn list_scroll_partly_out(canvas: &HtmlCanvasElement);
    fn list_wheel(canvas: &HtmlCanvasElement, x: f32, y: f32, delta_y: f32);
}

async fn settle() {
    JsFuture::from(js_sys::Promise::new(&mut |resolve, _| {
        web_sys::window()
            .unwrap()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 60)
            .unwrap();
    }))
    .await
    .unwrap();
}

struct Page {
    canvas: HtmlCanvasElement,
    handle: CanvasHandle,
    chosen: Rc<RefCell<Vec<usize>>>,
}

impl Page {
    fn list(&self) -> Value {
        let lists: Value = serde_json::from_str(&self.handle.debug_select_lists()).unwrap();
        lists[0].clone()
    }

    fn open(&self) -> bool {
        self.list()["open"] == true
    }

    fn highlighted(&self) -> String {
        self.list()["highlighted"].as_str().unwrap_or("").into()
    }

    fn focus(&self) -> String {
        self.list()["focus"].as_str().unwrap().into()
    }

    fn middle(rect: &Value) -> (f32, f32) {
        let at = |i: usize| rect[i].as_f64().unwrap() as f32;
        (at(0) + at(2) / 2., at(1) + at(3) / 2.)
    }

    fn trigger(&self) -> (f32, f32) {
        Self::middle(&self.list()["trigger"])
    }

    fn item(&self, label: &str) -> (f32, f32) {
        let list = self.list();
        let items = list["items"].as_array().unwrap();
        let item = items.iter().find(|item| item["label"] == label).unwrap();
        Self::middle(&item["rect"])
    }

    fn down(&self, (x, y): (f32, f32)) {
        list_pointer(&self.canvas, "pointerdown", x, y, 1);
    }

    fn up(&self, (x, y): (f32, f32)) {
        list_pointer(&self.canvas, "pointerup", x, y, 0);
    }

    fn move_to(&self, (x, y): (f32, f32), buttons: u16) {
        list_pointer(&self.canvas, "pointermove", x, y, buttons);
    }

    fn click(&self, at: (f32, f32)) {
        self.down(at);
        self.up(at);
    }

    fn remove(self) {
        self.canvas.remove();
    }
}

fn select(count: usize, chosen: &Rc<RefCell<Vec<usize>>>, aligned: bool) -> Select {
    let seen = Rc::clone(chosen);
    let names = ["Apple", "Banana", "Carrot"];
    let mut select = Select::new().align_item_with_trigger(aligned);
    for at in 0..count {
        let label = names
            .get(at)
            .map_or_else(|| format!("Number {at}"), |name| (*name).into());
        select = select.item(SelectOption::new(label.clone(), label));
    }
    select.on_change(move |index| seen.borrow_mut().push(index))
}

async fn page(core: impl FnOnce(&Rc<RefCell<Vec<usize>>>) -> Mikui) -> Page {
    let canvas: HtmlCanvasElement = document()
        .create_element("canvas")
        .unwrap()
        .dyn_into()
        .unwrap();
    canvas.set_tab_index(0);
    canvas
        .style()
        .set_css_text("display:block;width:600px;height:400px");
    document().body().unwrap().append_child(&canvas).unwrap();
    let chosen = Rc::new(RefCell::new(Vec::new()));
    let handle = mount(
        canvas.clone(),
        core(&chosen),
        WgpuRendererRegistry::with_defaults(),
        WgpuTheme::default(),
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await
    .unwrap();
    settle().await;
    Page {
        canvas,
        handle,
        chosen,
    }
}

#[wasm_bindgen_test]
async fn the_pointer_opens_on_the_way_down_and_chooses() {
    let page = page(|chosen| Mikui::new().child(select(3, chosen, false))).await;
    let trigger = page.trigger();
    page.down(trigger);
    assert!(page.open(), "open before the release");
    page.up(trigger);
    settle().await;
    assert!(page.open());
    page.move_to(page.item("Banana"), 0);
    assert_eq!(page.highlighted(), "Banana");
    assert_eq!(page.focus(), "option Banana");
    page.click(page.item("Banana"));
    settle().await;
    assert!(!page.open());
    assert_eq!(page.focus(), "trigger");
    assert_eq!(page.list()["shown"], "Banana");
    assert_eq!(*page.chosen.borrow(), [1]);
    // Press, drag to an item, release.
    page.down(page.trigger());
    settle().await;
    let carrot = page.item("Carrot");
    page.move_to(carrot, 1);
    assert_eq!(page.highlighted(), "Carrot");
    page.up(carrot);
    assert!(!page.open());
    assert_eq!(*page.chosen.borrow(), [1, 2]);
    // A press outside closes and chooses nothing.
    page.click(page.trigger());
    settle().await;
    page.click((590., 390.));
    settle().await;
    assert!(!page.open());
    assert_eq!(*page.chosen.borrow(), [1, 2]);
    page.remove();
}

#[wasm_bindgen_test]
async fn keys_open_move_search_choose_and_escape() {
    let page = page(|chosen| Mikui::new().child(select(3, chosen, false))).await;
    page.click(page.trigger());
    settle().await;
    page.click(page.trigger());
    settle().await;
    assert!(!page.open(), "a press on the open trigger closes once");
    list_key(&page.canvas, "ArrowDown");
    settle().await;
    assert!(page.open());
    assert_eq!(page.highlighted(), "Apple");
    list_key(&page.canvas, "ArrowDown");
    assert_eq!(page.highlighted(), "Banana", "one step for one key");
    list_key(&page.canvas, "c");
    assert_eq!(page.highlighted(), "Carrot");
    list_key(&page.canvas, "Enter");
    settle().await;
    assert!(!page.open());
    assert_eq!(*page.chosen.borrow(), [2]);
    assert_eq!(page.focus(), "trigger");
    list_key(&page.canvas, "Enter");
    settle().await;
    assert!(page.open());
    list_key(&page.canvas, "Escape");
    settle().await;
    assert!(!page.open());
    assert_eq!(page.focus(), "trigger");
    assert_eq!(*page.chosen.borrow(), [2]);
    page.remove();
}

#[wasm_bindgen_test]
async fn a_long_list_scrolls_by_wheel_keys_and_its_arrows() {
    let page = page(|chosen| {
        Mikui::new().child(
            View::new()
                .class("pt-40 px-10")
                .child(select(40, chosen, true)),
        )
    })
    .await;
    page.click(page.trigger());
    settle().await;
    assert!(page.open(), "a quick click leaves it open");
    let (x, y) = Page::middle(&page.list()["panel"]);
    let first = page.item("Apple").1;
    list_wheel(&page.canvas, x, y, 120.);
    settle().await;
    let wheeled = page.item("Apple").1;
    assert!(wheeled < first, "the wheel scrolls: {first} {wheeled}");
    // The wheel may have made the panel taller.
    let panel = page.list()["panel"].clone();
    let bottom = (
        x,
        (panel[1].as_f64().unwrap() + panel[3].as_f64().unwrap()) as f32 - 6.,
    );
    page.move_to(bottom, 0);
    for _ in 0..3 {
        settle().await;
    }
    assert!(
        page.item("Apple").1 < wheeled,
        "resting on the arrow goes on"
    );
    page.move_to((590., 390.), 0);
    list_key(&page.canvas, "End");
    settle().await;
    let last = page.item("Number 39").1;
    let end = page.list()["panel"].clone();
    assert!(
        f64::from(last) < end[1].as_f64().unwrap() + end[3].as_f64().unwrap(),
        "the highlight is in view"
    );
    page.remove();
}

#[wasm_bindgen_test]
async fn a_list_in_a_dialog_opens_and_escape_closes_the_list_only() {
    let page = page(|chosen| {
        Mikui::new().child(Dialog::new("Open", "Fruit").child(select(3, chosen, false)))
    })
    .await;
    page.click((20., 16.));
    settle().await;
    page.click(page.trigger());
    settle().await;
    assert!(page.open(), "open in a dialog");
    page.click(page.item("Banana"));
    settle().await;
    assert!(!page.open());
    assert_eq!(*page.chosen.borrow(), [1]);
    list_key(&page.canvas, "ArrowDown");
    settle().await;
    assert!(page.open());
    list_key(&page.canvas, "Escape");
    settle().await;
    assert!(!page.open());
    assert!(!page.list().is_null(), "the dialog stays");
    page.remove();
}

#[wasm_bindgen_test]
async fn one_press_closes_one_layer_around_a_list() {
    let dialog = page(|chosen| {
        Mikui::new().child(Dialog::new("Open", "Fruit").child(select(3, chosen, false)))
    })
    .await;
    dialog.click((20., 16.));
    settle().await;
    for blank in [(590., 390.), (4., 396.)] {
        dialog.click(dialog.trigger());
        settle().await;
        assert!(dialog.open());
        dialog.click(blank);
        settle().await;
        assert!(!dialog.list().is_null(), "the dialog stays {blank:?}");
        assert!(!dialog.open());
    }
    dialog.remove();

    let popover = page(|chosen| {
        Mikui::new().child(Popover::new("Open", "Fruit").child(select(3, chosen, false)))
    })
    .await;
    popover.click((20., 16.));
    settle().await;
    popover.click(popover.trigger());
    settle().await;
    assert!(popover.open(), "open in a popover");
    popover.click((590., 390.));
    settle().await;
    assert!(!popover.list().is_null(), "the popover stays");
    assert!(!popover.open());
    popover.remove();
}

#[wasm_bindgen_test]
async fn a_press_beside_a_list_in_a_dialog_only_closes_it() {
    let page = page(|chosen| {
        Mikui::new().child(
            Dialog::new("Open", "Fruit").child(
                View::new()
                    .class("flex flex-row gap-4")
                    .child(select(3, chosen, false))
                    .child(select(3, chosen, false)),
            ),
        )
    })
    .await;
    page.click((30., 18.));
    settle().await;
    let open = |at: usize| {
        let lists: Value = serde_json::from_str(&page.handle.debug_select_lists()).unwrap();
        lists[at]["open"] == true
    };
    let trigger = |at: usize| {
        let lists: Value = serde_json::from_str(&page.handle.debug_select_lists()).unwrap();
        Page::middle(&lists[at]["trigger"])
    };
    for other in [0, 1] {
        page.click(trigger(0));
        settle().await;
        assert!(open(0), "{other}");
        page.click(trigger(other));
        settle().await;
        assert!(!open(0) && !open(1), "{other}");
        assert!(!page.list().is_null(), "the dialog stays {other}");
    }
    page.remove();
}

#[wasm_bindgen_test]
async fn the_thumb_of_a_list_drags_it_and_chooses_nothing() {
    let page = page(|chosen| Mikui::new().child(select(40, chosen, false))).await;
    page.click(page.trigger());
    settle().await;
    let panel = page.list()["panel"].clone();
    let at = |i: usize| panel[i].as_f64().unwrap() as f32;
    // On the thumb, at the panel's right edge.
    let thumb = (at(0) + at(2) - 5., at(1) + 12.);
    let first = page.item("Apple").1;

    page.click(thumb);
    settle().await;
    assert!(
        page.chosen.borrow().is_empty(),
        "{:?}",
        page.chosen.borrow()
    );
    assert!(page.open(), "a press on the thumb keeps the list");

    page.down(thumb);
    let to = (thumb.0, thumb.1 + 60.);
    page.move_to(to, 1);
    settle().await;
    assert!(page.item("Apple").1 < first, "the thumb scrolls the list");
    page.up(to);
    settle().await;
    assert!(page.open());
    assert!(page.chosen.borrow().is_empty());
    let kept = page.item("Apple").1;
    page.move_to(thumb, 0);
    settle().await;
    assert_eq!(page.item("Apple").1, kept, "the release let go");
    page.remove();
}

#[wasm_bindgen_test]
async fn a_first_press_on_a_canvas_partly_out_of_view_does_not_move_the_page() {
    let page = page(|chosen| Mikui::new().child(select(3, chosen, false))).await;
    list_scroll_partly_out(&page.canvas);
    settle().await;
    let trigger = page.trigger();
    let top = page.canvas.get_bounding_client_rect().top();
    let scroll = web_sys::window().unwrap().scroll_y().unwrap();
    assert!(scroll > 0., "the page is scrolled");
    assert_ne!(
        document().active_element().as_ref(),
        Some(page.canvas.as_ref())
    );
    page.down(trigger);
    settle().await;
    // A pointer that stays still releases at the same place of the window.
    let moved = (top - page.canvas.get_bounding_client_rect().top()) as f32;
    page.up((trigger.0, trigger.1 - moved));
    settle().await;
    assert_eq!(web_sys::window().unwrap().scroll_y().unwrap(), scroll);
    assert!(page.open(), "the list stays open");
    assert_eq!(
        document().active_element().as_ref(),
        Some(page.canvas.as_ref())
    );
    page.remove();
    web_sys::window().unwrap().scroll_to_with_x_and_y(0., 0.);
}
