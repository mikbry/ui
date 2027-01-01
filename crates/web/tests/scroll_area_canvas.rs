#![cfg(all(target_arch = "wasm32", feature = "webgpu"))]
//! The wheel, the bars and a finger on a canvas `ScrollArea`, with dispatched
//! events.
use mikui_core::components::context_menu::ContextEntry;
use mikui_core::components::{
    slider, AlertDialog, Button, Combobox, ContextMenu, Dialog, Mikui, ScrollArea, Select, Slider,
    Tabs, TextField, View,
};
use mikui_graphics::{Point, WgpuRendererRegistry, WgpuTheme};
use mikui_runtime::view_geometry::Frameless;
use mikui_runtime::{Direction, NodeId, NodeKind, TextFieldKind};
use mikui_web::{canvas::CanvasHandle, document};
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_test::*;
use web_sys::HtmlCanvasElement;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen(inline_js = "
export function wheel(canvas, clientX, clientY, deltaX, deltaY, deltaMode, shiftKey, ctrlKey) {
    const event = new WheelEvent('wheel', {clientX, clientY, deltaX, deltaY, deltaMode, shiftKey, ctrlKey, bubbles: true, cancelable: true});
    canvas.dispatchEvent(event);
    return event.defaultPrevented;
}
export function pointer(canvas, type, clientX, clientY, pointerId, buttons) {
    const event = new PointerEvent(type, {clientX, clientY, pointerId, buttons, button: 0, isPrimary: true, bubbles: true, cancelable: true});
    canvas.dispatchEvent(event);
    return event.defaultPrevented;
}
export function arrowDown() {
    document.activeElement.dispatchEvent(new KeyboardEvent('keydown', {key: 'ArrowDown', bubbles: true, cancelable: true}));
}
export function press(key, modifier) {
    const event = new KeyboardEvent('keydown', {key, shiftKey: modifier === 'shift', ctrlKey: modifier === 'ctrl', altKey: modifier === 'alt', metaKey: modifier === 'meta', bubbles: true, cancelable: true});
    document.activeElement.dispatchEvent(event);
    return event.defaultPrevented;
}
export function under(x, y) { return document.elementFromPoint(x, y)?.tagName ?? ''; }
export function element(x, y) { return document.elementFromPoint(x, y); }
export function finger(target, type, clientX, clientY, pointerId) {
    target.dispatchEvent(new PointerEvent(type, {clientX, clientY, pointerId, pointerType: 'touch', buttons: type === 'pointerup' || type === 'pointercancel' ? 0 : 1, button: 0, isPrimary: true, bubbles: true, cancelable: true}));
}
export function touchMove(target, clientX, clientY, fingers) {
    const touches = Array.from({length: fingers}, (_, identifier) => new Touch({identifier, target, clientX, clientY}));
    const event = new TouchEvent('touchmove', {touches, bubbles: true, cancelable: true});
    target.dispatchEvent(event);
    return event.defaultPrevented;
}
// Whether the click of a finger reaches the page. It must not leave the test page.
export function tapReaches(target, pointerId) {
    let reached = false;
    const seen = event => { reached = true; event.preventDefault(); };
    document.addEventListener('click', seen);
    target.dispatchEvent(new PointerEvent('click', {pointerId, pointerType: 'touch', bubbles: true, cancelable: true}));
    document.removeEventListener('click', seen);
    return reached;
}
")]
extern "C" {
    #[allow(clippy::too_many_arguments)]
    fn wheel(
        canvas: &HtmlCanvasElement,
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
        mode: u32,
        shift: bool,
        ctrl: bool,
    ) -> bool;
    fn pointer(
        canvas: &HtmlCanvasElement,
        kind: &str,
        x: f64,
        y: f64,
        id: i32,
        buttons: u16,
    ) -> bool;
    fn under(x: f64, y: f64) -> String;
    fn element(x: f64, y: f64) -> web_sys::Element;
    fn finger(target: &web_sys::Element, kind: &str, x: f64, y: f64, id: i32);
    #[wasm_bindgen(js_name = touchMove)]
    fn touch_move(target: &web_sys::Element, x: f64, y: f64, fingers: u32) -> bool;
    /// A keydown on the focused element; true if it was taken.
    fn press(key: &str, modifier: &str) -> bool;
    #[wasm_bindgen(js_name = tapReaches)]
    fn tap_reaches(target: &web_sys::Element, pointer: i32) -> bool;
    #[wasm_bindgen(js_name = arrowDown)]
    fn arrow_down();
}

struct Mounted {
    canvas: HtmlCanvasElement,
    handle: CanvasHandle,
}

impl Drop for Mounted {
    fn drop(&mut self) {
        self.canvas.remove();
    }
}

async fn mounted(core: Mikui) -> Mounted {
    let canvas: HtmlCanvasElement = document()
        .create_element("canvas")
        .unwrap()
        .dyn_into()
        .unwrap();
    canvas
        .style()
        .set_css_text("position:fixed;top:0;left:0;width:600px;height:600px");
    document().body().unwrap().append_child(&canvas).unwrap();
    let handle = mikui_web::canvas::mount(
        canvas.clone(),
        core,
        WgpuRendererRegistry::with_defaults(),
        WgpuTheme::default(),
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await
    .unwrap();
    Mounted { canvas, handle }
}

/// Position and size, as `debug_scrollbars` states them.
#[derive(Clone, Copy, Debug)]
struct Area {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Area {
    fn of(value: &serde_json::Value) -> Self {
        let part = |name: &str| value[name].as_f64().unwrap();
        Self {
            x: part("x"),
            y: part("y"),
            width: part("width"),
            height: part("height"),
        }
    }

    fn center(self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }
}

#[derive(Clone, Copy, Debug)]
struct Bar {
    viewport: Area,
    track: Area,
    thumb: Area,
}

impl Mounted {
    /// The areas, the larger first.
    fn areas(&self) -> Vec<NodeId> {
        self.handle.inspect(|tree, layouts| {
            let mut areas: Vec<_> = layouts
                .iter()
                .filter(|layout| {
                    matches!(
                        tree.get(layout.node).map(|node| &node.kind),
                        Some(NodeKind::ScrollArea(_))
                    )
                })
                .map(|layout| {
                    (
                        layout.rect.size.width * layout.rect.size.height,
                        layout.node,
                    )
                })
                .collect();
            areas.sort_by(|a, b| b.0.total_cmp(&a.0));
            areas.into_iter().map(|(_, id)| id).collect()
        })
    }

    fn offsets(&self, id: NodeId) -> (f32, f32) {
        (
            self.handle.debug_scroll_offset_x(id),
            self.handle.debug_scroll_offset(id),
        )
    }

    fn bars(&self) -> Vec<Bar> {
        let bars: serde_json::Value =
            serde_json::from_str(&self.handle.debug_scrollbars()).unwrap();
        bars.as_array()
            .unwrap()
            .iter()
            .map(|bar| Bar {
                viewport: Area::of(&bar["box"]),
                track: Area::of(&bar["track"]),
                thumb: Area::of(&bar["thumb"]),
            })
            .collect()
    }

    /// The bar of the box `width` wide, along `y` or along `x`.
    fn bar(&self, width: f64, vertical: bool) -> Bar {
        self.bars()
            .into_iter()
            .find(|bar| {
                (bar.viewport.width - width).abs() < 3.0
                    && (bar.track.height > bar.track.width) == vertical
            })
            .expect("a bar")
    }

    fn wheel(&self, at: (f64, f64), dx: f64, dy: f64) -> bool {
        wheel(&self.canvas, at.0, at.1, dx, dy, 0, false, false)
    }

    fn down(&self, at: (f64, f64), id: i32) -> bool {
        pointer(&self.canvas, "pointerdown", at.0, at.1, id, 1)
    }

    fn drag(&self, at: (f64, f64), id: i32) {
        pointer(&self.canvas, "pointermove", at.0, at.1, id, 1);
    }

    fn up(&self, at: (f64, f64), id: i32) {
        pointer(&self.canvas, "pointerup", at.0, at.1, id, 0);
    }

    fn click(&self, at: (f64, f64)) {
        self.down(at, 1);
        self.up(at, 1);
    }

    fn center_of(&self, find: impl Fn(&NodeKind) -> bool) -> (f64, f64) {
        self.handle.inspect(|tree, layouts| {
            let rect = layouts
                .iter()
                .find(|layout| tree.get(layout.node).is_some_and(|node| find(&node.kind)))
                .expect("a node")
                .rect;
            (
                f64::from(rect.origin.x + rect.size.width / 2.0),
                f64::from(rect.origin.y + rect.size.height / 2.0),
            )
        })
    }
}

fn both_axes() -> ScrollArea {
    ScrollArea::new()
        .class("w-48 h-72")
        .horizontal_scrollbar()
        .child(View::new().class("w-125 h-150 shrink-0"))
}

fn nested() -> Mikui {
    Mikui::new().child(
        ScrollArea::new()
            .class("w-64 h-64")
            .horizontal_scrollbar()
            .child(
                ScrollArea::new()
                    .class("w-48 h-24 shrink-0")
                    .horizontal_scrollbar()
                    .child(View::new().class("w-100 h-50 shrink-0")),
            )
            .child(View::new().class("w-100 h-150 shrink-0")),
    )
}

#[wasm_bindgen_test]
async fn delta_x_moves_the_horizontal_offset_and_delta_y_does_not() {
    let area = ScrollArea::new()
        .class("w-96 h-40")
        .child(View::new().class("w-225 h-150 shrink-0"));
    let page = mounted(Mikui::new().child(area)).await;
    let id = page.areas()[0];
    page.wheel((32.0, 24.0), 100.0, 0.0);
    assert_eq!(page.offsets(id), (100.0, 0.0));
    page.wheel((32.0, 24.0), 0.0, 50.0);
    assert_eq!(page.offsets(id), (100.0, 50.0));
    page.wheel((32.0, 24.0), -500.0, 0.0);
    assert_eq!(page.offsets(id), (0.0, 50.0));
}

#[wasm_bindgen_test]
async fn each_axis_of_a_wheel_goes_to_the_first_area_that_can_move() {
    let page = mounted(nested()).await;
    let [outer, inner] = page.areas()[..] else {
        panic!("two areas")
    };
    let at = (20.0, 20.0);
    assert!(page.wheel(at, 0.0, 30.0));
    assert_eq!(page.offsets(inner), (0.0, 30.0));
    // The one that moves takes all of it.
    assert!(page.wheel(at, 0.0, 1000.0));
    let end = page.offsets(inner).1;
    assert_eq!(page.offsets(outer), (0.0, 0.0));
    // At its edge the next one takes it.
    assert!(page.wheel(at, 0.0, 30.0));
    assert_eq!(page.offsets(inner), (0.0, end));
    assert_eq!(page.offsets(outer), (0.0, 30.0));
    // Ctrl zooms the page.
    assert!(!wheel(
        &page.canvas,
        at.0,
        at.1,
        10.0,
        -10.0,
        0,
        false,
        true
    ));
    assert_eq!(page.offsets(inner), (0.0, end));
    // Shift turns a lone y sideways.
    assert!(wheel(&page.canvas, at.0, at.1, 0.0, 25.0, 0, true, false));
    assert_eq!(page.offsets(inner), (25.0, end));
    // A page is the size of the area that takes it.
    page.wheel(at, -1000.0, -1000.0);
    let viewport = page.bar(page.bar_width(), true).viewport;
    assert!(wheel(&page.canvas, at.0, at.1, 0.0, 0.5, 2, false, false));
    assert!((f64::from(page.offsets(inner).1) - viewport.height / 2.0).abs() < 0.5);
}

impl Mounted {
    /// The width of the inner box of [`nested`].
    fn bar_width(&self) -> f64 {
        self.bars()
            .iter()
            .map(|bar| bar.viewport.width)
            .fold(f64::MAX, f64::min)
    }
}

#[wasm_bindgen_test]
async fn the_smaller_axis_of_a_diagonal_wheel_is_not_taken_alone() {
    let area = ScrollArea::new()
        .class("w-48 h-24")
        .horizontal_scrollbar()
        .child(View::new().class("w-100 h-10 shrink-0"));
    let page = mounted(Mikui::new().child(area)).await;
    let id = page.areas()[0];
    assert!(!page.wheel((20.0, 20.0), 1.0, 30.0));
    assert_eq!(page.offsets(id), (0.0, 0.0));
    assert!(page.wheel((20.0, 20.0), 30.0, 1.0));
    assert_eq!(page.offsets(id), (30.0, 0.0));
}

#[wasm_bindgen_test]
async fn over_a_bar_the_other_axis_starts_at_the_parent() {
    let page = mounted(nested()).await;
    let [outer, inner] = page.areas()[..] else {
        panic!("two areas")
    };
    let width = page.bar_width();
    assert!(page.wheel(page.bar(width, true).track.center(), 20.0, 30.0));
    assert_eq!(page.offsets(inner), (0.0, 30.0));
    assert_eq!(page.offsets(outer), (20.0, 0.0));
    page.wheel((20.0, 20.0), -1000.0, -1000.0);
    page.wheel(page.bar(width, false).track.center(), 20.0, 30.0);
    assert_eq!(page.offsets(inner), (20.0, 0.0));
    assert_eq!(page.offsets(outer).1, 30.0);
}

#[wasm_bindgen_test]
async fn a_press_and_a_drag_on_a_bar_scroll_in_both_directions() {
    for (direction, sign) in [(Direction::Ltr, 1.0), (Direction::Rtl, -1.0)] {
        let page =
            mounted(Mikui::new().child(View::new().direction(direction).child(both_axes()))).await;
        let id = page.areas()[0];
        let width = page.bars()[0].viewport.width;
        for vertical in [true, false] {
            let offset = || {
                let (x, y) = page.offsets(id);
                if vertical {
                    y
                } else {
                    x
                }
            };
            let toward = if vertical { 1.0 } else { sign };
            let moved = |from: (f64, f64), by: f64| {
                if vertical {
                    (from.0, from.1 + by)
                } else {
                    (from.0 + toward * by, from.1)
                }
            };
            // The track, past the thumb.
            let bar = page.bar(width, vertical);
            let press = moved(bar.thumb.center(), 80.0);
            assert!(page.down(press, 1), "the press is claimed");
            let at_press = offset();
            assert!(at_press > 100.0, "{at_press}");
            let thumb = page.bar(width, vertical).thumb.center();
            assert!((thumb.0 - press.0).abs() + (thumb.1 - press.1).abs() < 1.5 + 5.0);
            // Another pointer neither presses, moves nor releases it.
            assert!(!page.down(moved(press, -80.0), 2));
            page.drag(moved(press, -80.0), 2);
            page.up(press, 2);
            assert_eq!(offset(), at_press);
            page.drag(moved(press, 20.0), 1);
            let dragged = offset();
            assert!(dragged > at_press);
            page.up(moved(press, 20.0), 1);
            page.drag(moved(press, -40.0), 1);
            assert_eq!(offset(), dragged);
            // The thumb: nothing until the pointer moves.
            let grip = page.bar(width, vertical).thumb.center();
            page.down(grip, 1);
            assert_eq!(offset(), dragged);
            page.drag(moved(grip, -30.0), 1);
            let back = offset();
            assert!(back < dragged);
            // A move without the button ends it.
            pointer(&page.canvas, "pointermove", grip.0, grip.1, 1, 0);
            page.drag(moved(grip, -60.0), 1);
            assert_eq!(offset(), back);
            for end in ["pointercancel", "lostpointercapture"] {
                let grip = page.bar(width, vertical).thumb.center();
                page.down(grip, 1);
                pointer(&page.canvas, end, grip.0, grip.1, 1, 0);
                page.drag(moved(grip, -20.0), 1);
                assert_eq!(offset(), back, "{end}");
            }
        }
    }
}

#[wasm_bindgen_test]
async fn a_press_on_a_bar_keeps_the_focus_and_the_selection() {
    let core = Mikui::new()
        .child(TextField::new("Name").value("alpha beta"))
        .child(both_axes());
    let page = mounted(core).await;
    let field = page.center_of(|kind| matches!(kind, NodeKind::TextField(_)));
    // Twice: a word is selected.
    page.click(field);
    page.click(field);
    let state = || {
        page.handle.inspect(|tree, _| {
            let id = tree.focused_text_field().expect("a focused field");
            format!("{id:?} {:?}", tree.get(id).unwrap().kind)
        })
    };
    let before = state();
    let focused = document().active_element();
    let bar = page.bar(page.bars()[0].viewport.width, true);
    let grip = bar.thumb.center();
    assert!(page.down(grip, 1));
    page.drag((grip.0, grip.1 + 40.0), 1);
    page.up((grip.0, grip.1 + 40.0), 1);
    assert!(page.offsets(page.areas()[0]).1 > 0.0);
    assert_eq!(state(), before);
    assert_eq!(document().active_element(), focused);
}

#[wasm_bindgen_test]
async fn a_bar_that_goes_during_a_drag_lets_the_gesture_end_without_a_click() {
    let page = mounted(Mikui::new().child(both_axes())).await;
    let id = page.areas()[0];
    let grip = page.bar(page.bars()[0].viewport.width, true).thumb.center();
    page.down(grip, 1);
    page.drag((grip.0, grip.1 + 40.0), 1);
    let child = page
        .handle
        .inspect(|tree, _| tree.get(id).unwrap().children[0]);
    page.handle.debug_edit_tree(|tree| {
        tree.remove_node(child);
    });
    assert!(page.bars().is_empty());
    page.drag((grip.0, grip.1 + 80.0), 1);
    page.up((grip.0, grip.1 + 80.0), 1);
    assert_eq!(page.offsets(id), (0.0, 0.0));
    assert!(!page.handle.debug_is_armed());
}

#[wasm_bindgen_test]
async fn a_select_under_a_bar_does_not_open_and_an_open_list_covers_one() {
    let select = || Select::new().option("One").option("Two").option("Three");
    let core = Mikui::new().child(
        ScrollArea::new()
            .class("w-48 h-24")
            .child(select().class("w-full shrink-0"))
            .child(View::new().class("h-150 shrink-0")),
    );
    let page = mounted(core).await;
    let kind = || {
        page.handle.inspect(|tree, _| {
            let select = tree.nodes().find(|node| {
                matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "select")
            });
            format!("{:?}", select.unwrap().kind)
        })
    };
    let closed = kind();
    let trigger = page.center_of(
        |kind| matches!(kind, NodeKind::Custom { type_name, .. } if type_name == "select"),
    );
    let track = page.bars()[0].track;
    let on_bar = (track.center().0, trigger.1);
    page.click(on_bar);
    assert_eq!(kind(), closed, "the bar has the press");
    drop(page);

    let core = Mikui::new()
        .child(select().class("w-48"))
        .child(both_axes());
    let page = mounted(core).await;
    let id = page.areas()[0];
    let track = page.bar(page.bars()[0].viewport.width, true).track;
    let trigger = page.center_of(
        |kind| matches!(kind, NodeKind::Custom { type_name, .. } if type_name == "select"),
    );
    page.click(trigger);
    let at = (track.center().0, track.y + 6.0);
    let list = page.handle.inspect(|tree, layouts| {
        let (_, panel) =
            mikui_graphics::select_host::open_list(tree, layouts).expect("an open list");
        layouts
            .iter()
            .find(|layout| layout.node == panel)
            .unwrap()
            .rect
    });
    assert!(
        mikui_graphics::rect_contains(list, Point::new(at.0 as f32, at.1 as f32)),
        "the list covers the bar: {list:?} {at:?}"
    );
    page.down(at, 1);
    page.drag((at.0, at.1 + 40.0), 1);
    page.up((at.0, at.1 + 40.0), 1);
    assert_eq!(page.offsets(id), (0.0, 0.0), "the list has the press");
}

#[wasm_bindgen_test]
async fn a_press_on_a_bar_closes_an_open_combobox() {
    let core = Mikui::new().child(
        View::new()
            .class("flex flex-row items-start gap-8")
            .child(
                ScrollArea::new()
                    .class("w-48 h-24")
                    .child(View::new().class("h-150 shrink-0")),
            )
            .child(Combobox::new("Fruit").item("Apple").item("Pear")),
    );
    let page = mounted(core).await;
    let id = page.areas()[0];
    let state = || -> serde_json::Value {
        let all: serde_json::Value = serde_json::from_str(&page.handle.debug_comboboxes()).unwrap();
        all[0].clone()
    };
    let open = || {
        page.click(page.center_of(|kind| matches!(kind, NodeKind::TextField(_))));
        if state()["open"] != true {
            arrow_down();
        }
        assert_eq!(state()["open"], true);
    };
    open();
    let grip = page.bars()[0].thumb.center();
    assert!(
        grip.0 < state()["panel"]["x"].as_f64().unwrap(),
        "the popup leaves the bar free"
    );
    assert!(page.down(grip, 1));
    page.drag((grip.0, grip.1 + 20.0), 1);
    page.up((grip.0, grip.1 + 20.0), 1);
    assert_eq!(state()["open"], false, "the press closes the popup");
    assert!(page.offsets(id).1 > 0.0);
}

#[wasm_bindgen_test]
async fn a_bar_in_a_dialog_drags_and_a_release_outside_lets_go() {
    let core = Mikui::new().child(Dialog::new("Open", "Title").child(both_axes()));
    let page = mounted(core).await;
    page.click(page.center_of(|kind| {
        matches!(kind, NodeKind::Custom { type_name, .. } if type_name == "alert_dialog_trigger")
    }));
    let id = page.areas()[0];
    let grip = page.bar(page.bars()[0].viewport.width, true).thumb.center();
    assert!(page.down(grip, 1));
    page.drag((grip.0, grip.1 + 40.0), 1);
    let dragged = page.offsets(id).1;
    assert!(dragged > 0.0);
    page.up((2.0, 2.0), 1);
    assert_eq!(page.areas(), [id], "the dialog stays open");
    let held = page.offsets(id);
    page.drag((grip.0, grip.1 + 80.0), 1);
    assert_eq!(page.offsets(id), held);
}

#[wasm_bindgen_test]
async fn a_bar_behind_an_alert_dialog_takes_nothing() {
    let core = Mikui::new()
        .child(
            ScrollArea::new()
                .class("w-48 h-24")
                .child(View::new().class("h-150 shrink-0")),
        )
        .child(AlertDialog::new("Delete"));
    let page = mounted(core).await;
    let id = page.areas()[0];
    let grip = page.bars()[0].thumb.center();
    page.click(page.center_of(|kind| {
        matches!(kind, NodeKind::Custom { type_name, .. } if type_name == "alert_dialog_trigger")
    }));
    let open = || {
        page.handle.inspect(|tree, _| {
            !mikui_core::components::alert_dialog::open_trigger_ids(tree).is_empty()
        })
    };
    assert!(open());
    assert!(!page.down(grip, 1), "the bar leaves the press");
    page.drag((grip.0, grip.1 + 40.0), 1);
    page.up((grip.0, grip.1 + 40.0), 1);
    assert_eq!(page.offsets(id), (0.0, 0.0));
    assert!(open());
}

#[wasm_bindgen_test]
async fn a_link_and_a_file_input_leave_the_bars_over_them_the_pointer() {
    let core = Mikui::new().child(
        ScrollArea::new()
            .class("w-48 h-24")
            .child(Button::new("Docs").link("#docs").class("w-full shrink-0"))
            .child(
                TextField::new("")
                    .kind(TextFieldKind::File)
                    .class("w-full shrink-0"),
            )
            .child(Button::new("Save").on_press(|| {}).class("w-full shrink-0"))
            .child(View::new().class("h-150 shrink-0")),
    );
    let page = mounted(core).await;
    let link = page.center_of(|kind| matches!(kind, NodeKind::Button(_)));
    let track = page.bars()[0].track;
    assert_eq!(under(link.0, link.1), "A");
    assert_eq!(under(track.center().0, link.1), "CANVAS");
    let file = page.center_of(|kind| matches!(kind, NodeKind::TextField(_)));
    assert_eq!(under(file.0, file.1), "INPUT");
    assert_eq!(under(track.center().0, file.1), "CANVAS");
    // The cursor over a bar is the default one.
    let button = page.handle.inspect(|tree, layouts| {
        let rect = layouts
            .iter()
            .rfind(|layout| {
                matches!(
                    tree.get(layout.node).map(|node| &node.kind),
                    Some(NodeKind::Button(_))
                )
            })
            .unwrap()
            .rect;
        f64::from(rect.origin.y + rect.size.height / 2.0)
    });
    let cursor = || {
        page.canvas
            .style()
            .get_property_value("cursor")
            .unwrap_or_default()
    };
    pointer(&page.canvas, "pointermove", link.0, button, 1, 0);
    assert_eq!(cursor(), "pointer");
    pointer(&page.canvas, "pointermove", track.center().0, button, 1, 0);
    assert_eq!(cursor(), "default");
}

/// One area over 500 px, focused by Tab.
async fn focused_wide(direction: Direction) -> Mounted {
    let area = ScrollArea::new()
        .class("w-48 h-24")
        .child(View::new().class("w-125 h-12 shrink-0"));
    let page = mounted(Mikui::new().child(View::new().direction(direction).child(area))).await;
    page.canvas.focus().unwrap();
    press("Tab", "");
    page
}

#[wasm_bindgen_test]
async fn left_and_right_move_the_focused_area_as_the_screen_does() {
    for (direction, away, back) in [
        (Direction::Ltr, "ArrowRight", "ArrowLeft"),
        (Direction::Rtl, "ArrowLeft", "ArrowRight"),
    ] {
        let page = focused_wide(direction).await;
        let id = page.areas()[0];
        assert!(!press(back, ""), "at the start");
        for modifier in ["shift", "ctrl", "alt", "meta"] {
            assert!(!press(away, modifier), "{modifier}");
        }
        assert_eq!(page.offsets(id), (0.0, 0.0));
        assert!(press(away, ""));
        let step = page.offsets(id).0;
        assert!(step > 0.0);
        assert!(press(away, ""));
        assert!(press(back, ""));
        assert_eq!(page.offsets(id).0, step);
        for _ in 0..40 {
            press(away, "");
        }
        assert_eq!(page.offsets(id).0, 310.0);
        assert!(!press(away, ""), "at the end");
    }
}

#[wasm_bindgen_test]
async fn a_text_field_and_tabs_keep_left_and_right() {
    let content = View::new()
        .child(TextField::new("a").class("w-24"))
        .child(Tabs::new().tab("One", View::new()))
        .child(View::new().class("w-125 h-12 shrink-0"));
    let area = ScrollArea::new().class("w-48 h-72").child(content);
    let page = mounted(Mikui::new().child(area)).await;
    let id = page.areas()[0];
    page.canvas.focus().unwrap();
    // The focus of the canvas is on the area: then the field, then the tabs.
    press("Tab", "");
    for key in ["ArrowLeft", "ArrowRight", "ArrowRight", "ArrowRight"] {
        press(key, "");
    }
    assert_eq!(page.offsets(id).0, 0.0, "the field");
    press("Tab", "");
    for key in ["ArrowRight", "ArrowLeft"] {
        assert!(press(key, ""), "the tabs take {key}");
    }
    assert_eq!(page.offsets(id).0, 0.0, "the tabs");
}

#[wasm_bindgen_test]
async fn a_slider_keeps_left_and_right_also_at_its_end() {
    let content = View::new()
        .child(Slider::new().max(3.0).step(1.0).value(1.0).class("w-24"))
        .child(View::new().class("w-125 h-12 shrink-0"));
    let area = ScrollArea::new().class("w-48 h-72").child(content);
    let page = mounted(Mikui::new().child(area)).await;
    let id = page.areas()[0];
    let value = || {
        page.handle.inspect(|tree, _| {
            let slider = tree
                .nodes()
                .find_map(|node| slider::read(tree, node.id))
                .unwrap();
            slider.values[0]
        })
    };
    page.canvas.focus().unwrap();
    // The area, then the thumb.
    press("Tab", "");
    press("Tab", "");
    for (key, expected) in [
        ("ArrowRight", 2.0),
        ("ArrowRight", 3.0),
        ("ArrowRight", 3.0),
        ("ArrowLeft", 2.0),
    ] {
        assert!(press(key, ""), "the slider takes {key}");
        assert_eq!(value(), expected, "{key}");
        assert_eq!(page.offsets(id), (0.0, 0.0), "{key}");
    }
}

/// A button `class` wide, 400 px of content on each side of it.
fn between(class: &str) -> View {
    View::new()
        .class("flex flex-row shrink-0")
        .child(View::new().class("w-100 h-8 shrink-0"))
        .child(
            Button::new("Go")
                .on_press(|| {})
                .class(format!("{class} h-8 shrink-0")),
        )
        .child(View::new().class("w-100 h-8 shrink-0"))
}

fn wide_area() -> ScrollArea {
    ScrollArea::new().class("w-48 h-24 shrink-0")
}

#[wasm_bindgen_test]
async fn tab_brings_a_target_into_view_sideways() {
    // The far side of the target's ring, seen from the inline start, or its
    // near side when it is wider than the viewport.
    for (direction, class, expected) in [
        (Direction::Ltr, "w-12", 261.0),
        (Direction::Rtl, "w-12", 261.0),
        (Direction::Ltr, "w-64", 397.0),
        (Direction::Rtl, "w-64", 397.0),
    ] {
        let area = wide_area().child(between(class));
        let page = mounted(Mikui::new().child(View::new().direction(direction).child(area))).await;
        let id = page.areas()[0];
        page.canvas.focus().unwrap();
        press("Tab", "");
        press("Tab", "");
        assert_eq!(page.offsets(id), (expected, 0.0), "{direction:?} {class}");
    }
}

#[wasm_bindgen_test]
async fn tab_moves_every_area_around_the_target() {
    let inner = wide_area().child(between("w-12"));
    let outer = ScrollArea::new().class("w-32 h-32").child(
        View::new()
            .class("flex flex-row shrink-0")
            .child(View::new().class("w-100 h-8 shrink-0"))
            .child(inner),
    );
    let page = mounted(Mikui::new().child(outer)).await;
    // By box size: the inner one is the larger.
    let [inner, outer] = page.areas()[..] else {
        panic!("two areas")
    };
    page.canvas.focus().unwrap();
    for _ in 0..3 {
        press("Tab", "");
    }
    assert_eq!(page.offsets(inner).0, 261.0);
    // The button's ring now ends where the inner area does, 592 along the outer
    // one.
    let outer_x = page.offsets(outer).0;
    assert!(outer_x > 400.0, "{outer_x}");
}

#[wasm_bindgen_test]
async fn a_row_that_scrolls_itself_is_not_counted_twice() {
    let mut group = View::new().class("flex flex-row w-64 overflow-x-auto shrink-0");
    for label in ["a", "b", "c", "d"] {
        group = group.child(
            Button::new(label)
                .on_press(|| {})
                .class("w-32 h-8 shrink-0"),
        );
    }
    let area = wide_area().child(
        View::new()
            .class("flex flex-row shrink-0")
            .child(group)
            .child(View::new().class("w-150 h-8 shrink-0")),
    );
    let page = mounted(Mikui::new().child(area)).await;
    let id = page.areas()[0];
    page.canvas.focus().unwrap();
    for _ in 0..5 {
        press("Tab", "");
    }
    // The last button ends at the row's end, 256 along the content, and its
    // ring 3 further.
    assert_eq!(page.offsets(id).0, 69.0);
}

#[wasm_bindgen_test]
async fn a_dialog_panel_still_moves_down_to_an_area_that_moves_sideways() {
    let content = View::new()
        .child(View::new().class("h-200 shrink-0"))
        .child(wide_area().child(between("w-12")));
    let core = Mikui::new().child(Dialog::new("Open", "Edit").scrollable(true).child(content));
    let page = mounted(core).await;
    page.click(page.center_of(|kind| {
        matches!(kind, NodeKind::Custom { type_name, .. } if type_name == "alert_dialog_trigger")
    }));
    let areas = page.areas();
    let built_in = |id: NodeId| {
        page.handle
            .inspect(|tree, _| tree.presentation::<Frameless>(id).is_some())
    };
    let inner = *areas.iter().find(|&&id| !built_in(id)).expect("the area");
    let panel = *areas.iter().find(|&&id| built_in(id)).expect("the panel");
    page.canvas.focus().unwrap();
    for _ in 0..8 {
        if page.offsets(inner).0 > 0.0 {
            break;
        }
        press("Tab", "");
    }
    assert_eq!(page.offsets(inner).0, 261.0);
    assert!(page.offsets(panel).1 > 0.0, "the panel did not move");
}

/// A finger from `from` by `by`, moved as a browser does: the pointer, then
/// the touch. Returns whether the browser is kept from panning.
fn slide(target: &web_sys::Element, from: (f64, f64), by: (f64, f64), id: i32) -> bool {
    let (x, y) = (from.0 + by.0, from.1 + by.1);
    finger(target, "pointermove", x, y, id);
    touch_move(target, x, y, 1)
}

#[wasm_bindgen_test]
async fn a_finger_pans_both_axes_and_a_tap_stays_a_tap() {
    for (direction, sign) in [(Direction::Ltr, 1.0), (Direction::Rtl, -1.0)] {
        let pressed = std::rc::Rc::new(std::cell::Cell::new(0));
        let count = pressed.clone();
        let area = ScrollArea::new()
            .class("w-48 h-72")
            .horizontal_scrollbar()
            .child(
                View::new().class("w-125 h-150 shrink-0").child(
                    Button::new("Press")
                        .on_press(move || count.set(count.get() + 1))
                        .class("w-full h-24"),
                ),
            );
        let page = mounted(Mikui::new().child(View::new().direction(direction).child(area))).await;
        let id = page.areas()[0];
        // The button is wider than the view.
        let view = page.bars()[0].viewport;
        let y = page.center_of(|kind| matches!(kind, NodeKind::Button(_))).1;
        let at = (view.center().0, y);
        let canvas: &web_sys::Element = &page.canvas;
        // 6 px is a tap, and the browser gets nothing to pan with.
        finger(canvas, "pointerdown", at.0, at.1, 5);
        slide(canvas, at, (0.0, -6.0), 5);
        finger(canvas, "pointerup", at.0, at.1 - 6.0, 5);
        assert_eq!((page.offsets(id), pressed.get()), ((0.0, 0.0), 1));
        // Towards the inline end and up, from the first move on.
        finger(canvas, "pointerdown", at.0, at.1, 6);
        assert!(slide(canvas, at, (-2.0 * sign, -3.0), 6), "{direction:?}");
        assert!(slide(canvas, at, (-10.0 * sign, -30.0), 6));
        assert_eq!(page.offsets(id), (10.0, 30.0), "{direction:?}");
        // A second finger neither pans nor ends the first.
        finger(canvas, "pointerdown", at.0, at.1, 7);
        finger(canvas, "pointermove", at.0, at.1 - 80.0, 7);
        finger(canvas, "pointerup", at.0, at.1 - 80.0, 7);
        assert_eq!(page.offsets(id), (10.0, 30.0));
        // Back under the finger's start: no tap any more.
        slide(canvas, at, (0.0, 0.0), 6);
        finger(canvas, "pointerup", at.0, at.1, 6);
        assert_eq!((page.offsets(id), pressed.get()), ((0.0, 0.0), 1));
        page.click(at);
        assert_eq!(pressed.get(), 2);
    }
}

#[wasm_bindgen_test]
async fn a_finger_that_no_area_can_take_stays_the_browsers() {
    let page = mounted(Mikui::new().child(both_axes())).await;
    let id = page.areas()[0];
    let canvas: &web_sys::Element = &page.canvas;
    let inside = page.bars()[0].viewport.center();
    // At the top a pull down is the page's, also after the finger turns.
    finger(canvas, "pointerdown", inside.0, inside.1, 3);
    assert!(!slide(canvas, inside, (0.0, 3.0), 3));
    assert!(!slide(canvas, inside, (0.0, -40.0), 3));
    assert_eq!(page.offsets(id), (0.0, 0.0));
    finger(canvas, "pointercancel", inside.0, inside.1, 3);
    // Outside an area, on a bar, and with two fingers.
    let outside = (500.0, 500.0);
    finger(canvas, "pointerdown", outside.0, outside.1, 4);
    assert!(!slide(canvas, outside, (0.0, -40.0), 4));
    finger(canvas, "pointerup", outside.0, outside.1 - 40.0, 4);
    finger(canvas, "pointerdown", inside.0, inside.1, 5);
    assert!(!touch_move(canvas, inside.0, inside.1 - 3.0, 2));
    finger(canvas, "pointerdown", inside.0 + 20.0, inside.1, 6);
    finger(canvas, "pointermove", inside.0, inside.1 - 40.0, 5);
    assert_eq!(page.offsets(id), (0.0, 0.0), "a pinch");
    finger(canvas, "pointerup", inside.0, inside.1, 5);
    finger(canvas, "pointerup", inside.0, inside.1, 6);
    // A cancelled pan stays where it is.
    finger(canvas, "pointerdown", inside.0, inside.1, 8);
    assert!(slide(canvas, inside, (0.0, -40.0), 8));
    finger(canvas, "pointercancel", inside.0, inside.1 - 40.0, 8);
    finger(canvas, "pointermove", inside.0, inside.1 - 90.0, 8);
    assert_eq!(page.offsets(id), (0.0, 40.0));
}

#[wasm_bindgen_test]
async fn a_finger_pans_from_a_link_without_following_it() {
    let core = Mikui::new().child(
        ScrollArea::new()
            .class("w-48 h-24")
            .child(
                Button::new("Docs")
                    .link("#docs")
                    .class("w-full h-12 shrink-0"),
            )
            .child(View::new().class("h-150 shrink-0")),
    );
    let page = mounted(core).await;
    let id = page.areas()[0];
    let at = page.center_of(|kind| matches!(kind, NodeKind::Button(_)));
    let link = element(at.0, at.1);
    assert_eq!(link.tag_name(), "A");
    finger(&link, "pointerdown", at.0, at.1, 9);
    assert!(slide(&link, at, (0.0, -3.0), 9));
    assert!(slide(&link, at, (0.0, -12.0), 9));
    finger(&link, "pointerup", at.0, at.1 - 12.0, 9);
    assert_eq!(page.offsets(id), (0.0, 12.0));
    assert!(!tap_reaches(&link, 9), "a pan is no click");
    let at = (at.0, 10.0);
    let link = element(at.0, at.1);
    finger(&link, "pointerdown", at.0, at.1, 10);
    finger(&link, "pointerup", at.0, at.1, 10);
    assert!(tap_reaches(&link, 10), "the next tap is one");
}

#[wasm_bindgen_test]
async fn a_finger_pans_a_drawn_area_in_a_dialog_once() {
    let core = Mikui::new().child(Dialog::new("Open", "Title").child(both_axes()));
    let page = mounted(core).await;
    page.click(page.center_of(|kind| {
        matches!(kind, NodeKind::Custom { type_name, .. } if type_name == "alert_dialog_trigger")
    }));
    let id = page.areas()[0];
    let at = page
        .bar(page.bars()[0].viewport.width, true)
        .viewport
        .center();
    let canvas: &web_sys::Element = &page.canvas;
    finger(canvas, "pointerdown", at.0, at.1, 2);
    assert!(slide(canvas, at, (0.0, -3.0), 2));
    for by in [-20.0, -50.0] {
        slide(canvas, at, (0.0, by), 2);
        assert_eq!(page.offsets(id), (0.0, -by as f32));
    }
    finger(canvas, "pointerup", at.0, at.1 - 50.0, 2);
    assert_eq!(page.areas(), [id], "the dialog stays open");
    // And the next tap is heard.
    page.click((2.0, 2.0));
    assert!(page.areas().is_empty());
}

#[wasm_bindgen_test]
async fn a_finger_behind_an_alert_dialog_stays_the_browsers() {
    let core = Mikui::new()
        .child(
            ScrollArea::new()
                .class("w-48 h-24")
                .child(View::new().class("h-150 shrink-0")),
        )
        .child(AlertDialog::new("Delete"));
    let page = mounted(core).await;
    let id = page.areas()[0];
    let at = page.bars()[0].viewport.center();
    page.click(page.center_of(|kind| {
        matches!(kind, NodeKind::Custom { type_name, .. } if type_name == "alert_dialog_trigger")
    }));
    let canvas: &web_sys::Element = &page.canvas;
    finger(canvas, "pointerdown", at.0, at.1, 4);
    assert!(!slide(canvas, at, (0.0, -40.0), 4));
    assert_eq!(page.offsets(id), (0.0, 0.0));
}

#[wasm_bindgen_test]
async fn a_hold_that_opens_a_menu_ends_the_pan() {
    let core = Mikui::new().child(
        ScrollArea::new()
            .class("w-48 h-24")
            .child(
                ContextMenu::new("Options")
                    .entries([ContextEntry::new("Copy")])
                    .class("w-full shrink-0"),
            )
            .child(View::new().class("h-150 shrink-0")),
    );
    let page = mounted(core).await;
    let id = page.areas()[0];
    let view = page.bars()[0].viewport;
    let at = (view.center().0, view.y + 12.0);
    let canvas: &web_sys::Element = &page.canvas;
    finger(canvas, "pointerdown", at.0, at.1, 4);
    let held = js_sys::Promise::new(&mut |resolve, _| {
        web_sys::window()
            .unwrap()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 600)
            .unwrap();
    });
    wasm_bindgen_futures::JsFuture::from(held).await.unwrap();
    assert_eq!(page.areas().len(), 1);
    assert!(
        !slide(canvas, at, (0.0, -40.0), 4),
        "the menu has the finger"
    );
    assert_eq!(page.offsets(id), (0.0, 0.0));
    finger(canvas, "pointerup", at.0, at.1 - 40.0, 4);
}

#[wasm_bindgen_test]
async fn a_pan_from_a_link_that_leaves_the_view_ends() {
    let core = Mikui::new().child(
        ScrollArea::new()
            .class("w-48 h-24")
            .child(Button::new("Docs").link("#docs").class("w-full shrink-0"))
            .child(View::new().class("h-150 shrink-0")),
    );
    let page = mounted(core).await;
    let id = page.areas()[0];
    let at = page.center_of(|kind| matches!(kind, NodeKind::Button(_)));
    let link = element(at.0, at.1);
    finger(&link, "pointerdown", at.0, at.1, 9);
    assert!(slide(&link, at, (0.0, -60.0), 9));
    // The capture cannot move here, and no release will come.
    finger(&link, "lostpointercapture", at.0, at.1 - 60.0, 9);
    let canvas: &web_sys::Element = &page.canvas;
    let from = (at.0, at.1 + 60.0);
    finger(canvas, "pointerdown", from.0, from.1, 10);
    slide(canvas, from, (0.0, -20.0), 10);
    assert_eq!(page.offsets(id), (0.0, 80.0));
}
