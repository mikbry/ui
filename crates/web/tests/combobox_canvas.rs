//! A view that runs again for a Combobox of a mounted canvas: real key and
//! pointer events, and `CanvasHandle::update_combobox`.
#![cfg(all(target_arch = "wasm32", feature = "webgpu"))]

use mikui_core::components::{combobox::ComboboxAppearance, Combobox, Mikui, Text, View};
use mikui_graphics::{WgpuRendererRegistry, WgpuTheme};
use mikui_runtime::{Direction, NodeId};
use mikui_web::canvas::{mount, CanvasHandle};
use serde_json::{json, Value};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen(inline_js = "export function combobox_pointer(canvas, type, x, y) {
    const rect = canvas.getBoundingClientRect();
    canvas.dispatchEvent(new PointerEvent(type, {bubbles:true, cancelable:true,
        pointerId:1, isPrimary:true, button:0, buttons:type==='pointerdown'?1:0,
        clientX:rect.left+x, clientY:rect.top+y}));
}
export function combobox_wheel(canvas, x, y, delta) {
    const rect = canvas.getBoundingClientRect();
    canvas.dispatchEvent(new WheelEvent('wheel', {bubbles:true, cancelable:true, deltaY:delta,
        clientX:rect.left+x, clientY:rect.top+y}));
}
export function combobox_key(canvas, key) {
    for (const type of ['keydown', 'keyup'])
        canvas.dispatchEvent(new KeyboardEvent(type, {key, bubbles:true, cancelable:true}));
}")]
extern "C" {
    fn combobox_pointer(canvas: &web_sys::HtmlCanvasElement, kind: &str, x: f64, y: f64);
    fn combobox_key(canvas: &web_sys::HtmlCanvasElement, key: &str);
    fn combobox_wheel(canvas: &web_sys::HtmlCanvasElement, x: f64, y: f64, delta: f64);
}

/// Which run of the view chose, and the option.
type Hits = Rc<RefCell<Vec<(&'static str, usize)>>>;

const OPTIONS: &[&str] = &["Angular", "Astro", "Ember"];

/// A label that starts with `-` is a disabled option.
fn view(run: &'static str, options: &[&str], hits: &Hits) -> Combobox {
    let hits = Rc::clone(hits);
    options
        .iter()
        .fold(Combobox::new("Framework"), |combo, option| {
            match option.strip_prefix('-') {
                Some(label) => combo.item_disabled(label),
                None => combo.item(*option),
            }
        })
        .placeholder(run)
        .on_select(move |at| hits.borrow_mut().push((run, at)))
}

struct Screen {
    canvas: web_sys::HtmlCanvasElement,
    handle: CanvasHandle,
    id: NodeId,
    text: NodeId,
    hits: Hits,
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.canvas.remove();
    }
}

impl Screen {
    async fn mount(combo: Combobox, hits: Hits) -> Self {
        let core = Mikui::new().child(combo).child(Text::new("Beside"));
        let children = &core.tree().get(core.tree().root()).unwrap().children;
        let (id, text) = (children[0], children[1]);
        Self::mount_app(core, id, text, hits).await
    }

    /// Below a space of `space`, so that the list can lack room there.
    async fn mount_low(space: &str, combo: Combobox) -> Self {
        let column = View::new()
            .class("flex flex-col w-full")
            .child(View::new().class(space))
            .child(combo);
        let core = Mikui::new().child(column);
        let id = core.tree().root();
        Self::mount_app(core, id, id, Hits::default()).await
    }

    async fn mount_app(core: Mikui, id: NodeId, text: NodeId, hits: Hits) -> Self {
        let document = mikui_web::utils::document();
        let canvas: web_sys::HtmlCanvasElement = document
            .create_element("canvas")
            .unwrap()
            .dyn_into()
            .unwrap();
        canvas
            .style()
            .set_css_text("width:480px;height:400px;display:block");
        document.body().unwrap().append_child(&canvas).unwrap();
        let handle = mount(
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
        Self {
            canvas,
            handle,
            id,
            text,
            hits,
        }
    }

    /// Focused, with `text` typed and the list open.
    async fn typed(text: &str) -> Self {
        let hits = Hits::default();
        let screen = Self::mount(view("first", OPTIONS, &hits), hits).await;
        screen.canvas.focus().unwrap();
        for letter in text.chars() {
            screen.key(&letter.to_string());
        }
        assert_eq!(screen.state()["open"], true);
        screen
    }

    fn key(&self, key: &str) {
        combobox_key(&self.canvas, key);
    }

    fn update(&self, next: Combobox) {
        self.handle.update_combobox(self.id, next).unwrap();
    }

    fn state(&self) -> Value {
        let all: Value = serde_json::from_str(&self.handle.debug_comboboxes()).unwrap();
        assert_eq!(all.as_array().unwrap().len(), 1, "one editor");
        all[0].clone()
    }

    fn rows(&self) -> Vec<String> {
        let state = self.state();
        let rows = state["rows"].as_array().unwrap().iter();
        rows.map(|row| row["title"].as_str().unwrap().to_owned())
            .collect()
    }

    fn row(&self, title: &str) -> (f64, f64) {
        let state = self.state();
        let mut rows = state["rows"].as_array().unwrap().iter();
        let bounds = &rows.find(|row| row["title"] == title).unwrap()["bounds"];
        let at = |start: &str, size: &str| {
            bounds[start].as_f64().unwrap() + bounds[size].as_f64().unwrap() / 2.
        };
        (at("x", "width"), at("y", "height"))
    }

    fn pointer(&self, kind: &str, (x, y): (f64, f64)) {
        combobox_pointer(&self.canvas, kind, x, y);
    }

    #[track_caller]
    fn assert_editing(&self, text: &str, rows: &[&str]) {
        let state = self.state();
        assert_eq!(state["open"], true);
        assert_eq!(state["input"], text);
        assert_eq!(state["query"], text);
        assert_eq!(self.rows(), rows);
        assert!(self.handle.debug_focused_node_is_some());
    }
}

#[wasm_bindgen_test]
async fn an_open_list_stays_in_the_mounted_canvas_and_typing_goes_on() {
    let screen = Screen::typed("As").await;
    let focused = screen.handle.debug_focused_control();
    for _ in 0..2 {
        screen.update(view("second", OPTIONS, &screen.hits));
        screen.assert_editing("As", &["Astro"]);
    }
    screen.update(view("third", &["Angular", "Astro", "Elm"], &screen.hits));
    screen.assert_editing("As", &["Astro"]);
    // The same text field: the caret is still behind the typed text.
    screen.key("t");
    screen.assert_editing("Ast", &["Astro"]);
    screen.key("Escape");
    assert_eq!(screen.state()["open"], false);
    assert!(screen.rows().is_empty());
    assert!(screen.handle.debug_focused_node_is_some(), "{focused}");
    assert!(screen.hits.borrow().is_empty());
}

#[wasm_bindgen_test]
async fn enter_chooses_the_highlighted_option_through_the_new_handler_or_none() {
    for (options, chosen) in [
        (&["Aurelia", "Angular", "Astro"][..], Some(2)),
        (&["Angular", "Ember"], None),
        (&["Angular", "-Astro", "Ember"], None),
    ] {
        let screen = Screen::typed("Ast").await;
        assert_eq!(screen.state()["active"], 1);
        screen.update(view("second", options, &screen.hits));
        assert_eq!(screen.state()["active"], json!(chosen));
        screen.key("Enter");
        let expected: Vec<_> = chosen.map(|at| ("second", at)).into_iter().collect();
        assert_eq!(*screen.hits.borrow(), expected, "{options:?}");
    }
}

#[wasm_bindgen_test]
async fn a_press_on_an_old_option_chooses_nothing() {
    let screen = Screen::typed("A").await;
    let row = screen.row("Astro");
    screen.pointer("pointerdown", row);
    screen.update(view("second", &["Astro", "Angular"], &screen.hits));
    screen.pointer("pointerup", row);
    assert!(screen.hits.borrow().is_empty());
    screen.assert_editing("A", &["Astro", "Angular"]);
    // A press on what is shown now chooses.
    let row = screen.row("Astro");
    screen.pointer("pointerdown", row);
    screen.pointer("pointerup", row);
    assert_eq!(*screen.hits.borrow(), [("second", 0)]);
}

#[wasm_bindgen_test]
async fn a_press_goes_on_through_an_equal_run_and_chooses_once() {
    let screen = Screen::typed("A").await;
    let row = screen.row("Astro");
    screen.pointer("pointerdown", row);
    screen.update(view("first", OPTIONS, &screen.hits));
    screen.pointer("pointerup", row);
    assert_eq!(*screen.hits.borrow(), [("first", 1)]);
}

#[wasm_bindgen_test]
async fn a_new_empty_message_keeps_the_empty_list_open() {
    let screen = Screen::typed("zz").await;
    screen.assert_editing("zz", &[]);
    screen.update(view("first", OPTIONS, &screen.hits).empty_message("No match"));
    screen.assert_editing("zz", &[]);
}

#[wasm_bindgen_test]
async fn a_disabled_or_hidden_combobox_closes_its_list() {
    let screen = Screen::typed("Ast").await;
    screen.update(view("second", OPTIONS, &screen.hits).disabled(true));
    assert_eq!(screen.state()["open"], false);
    assert!(screen.rows().is_empty());
    let screen = Screen::typed("Ast").await;
    screen.update(view("second", OPTIONS, &screen.hits).class("hidden"));
    assert_eq!(screen.handle.debug_comboboxes(), "[]");
    assert!(!screen.handle.debug_focused_node_is_some());
    // Nothing opens it again.
    screen.update(view("third", OPTIONS, &screen.hits));
    assert_eq!(screen.state()["open"], false);
    assert!(screen.hits.borrow().is_empty());
}

#[wasm_bindgen_test]
async fn another_node_and_a_busy_canvas_are_errors() {
    let hits = Hits::default();
    let slot: Rc<RefCell<Option<(CanvasHandle, NodeId)>>> = Rc::default();
    let refused = Rc::new(RefCell::new(None));
    let (from_handler, result) = (Rc::clone(&slot), Rc::clone(&refused));
    let combo = Combobox::new("Framework")
        .item("Astro")
        .on_select(move |_| {
            let slot = from_handler.borrow();
            let (handle, id) = slot.as_ref().unwrap();
            *result.borrow_mut() =
                Some(handle.update_combobox(*id, Combobox::new("Other")).is_err());
        });
    let screen = Screen::mount(combo, hits).await;
    let other = view("second", OPTIONS, &screen.hits);
    assert!(screen.handle.update_combobox(screen.text, other).is_err());
    *slot.borrow_mut() = Some((screen.handle.clone(), screen.id));
    screen.canvas.focus().unwrap();
    screen.key("A");
    screen.key("Enter");
    assert_eq!(*refused.borrow(), Some(true));
    // The choice went through, and an update after the handler does too.
    assert_eq!(screen.state()["selectedTitle"], "Astro");
    screen.update(view("second", OPTIONS, &screen.hits));
    assert_eq!(screen.state()["selectedTitle"], "Astro");
    slot.borrow_mut().take();
}

#[wasm_bindgen_test]
async fn an_update_that_disables_or_hides_takes_the_keyboard_focus() {
    for hide in [false, true] {
        let screen = Screen::typed("Ast").await;
        let next = view("second", OPTIONS, &screen.hits);
        screen.update(if hide {
            next.class("hidden")
        } else {
            next.disabled(true)
        });
        assert!(!screen.handle.debug_focused_node_is_some(), "{hide}");
        screen.update(view("third", OPTIONS, &screen.hits));
        let before = screen.state();
        assert_eq!(before["open"], false, "{hide}: {before}");
        screen.key("z");
        assert_eq!(screen.state(), before, "{hide}");
        // Focused again, it is typed in as before.
        screen.canvas.blur().unwrap();
        screen.canvas.focus().unwrap();
        screen.key("z");
        assert_eq!(screen.state()["open"], true, "{hide}");
    }
}

/// Reads the canvas when it is dropped, as a handler's captured value may.
struct Probe {
    handle: Rc<RefCell<Option<CanvasHandle>>>,
    dropped: Rc<RefCell<usize>>,
}

impl Drop for Probe {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.borrow().clone() {
            handle.debug_comboboxes();
            *self.dropped.borrow_mut() += 1;
        }
    }
}

#[wasm_bindgen_test]
async fn an_update_drops_captured_values_when_the_canvas_is_free() {
    let handle = Rc::new(RefCell::new(None));
    let dropped = Rc::new(RefCell::new(0));
    let probed = |options: &[&str]| {
        let probe = Probe {
            handle: Rc::clone(&handle),
            dropped: Rc::clone(&dropped),
        };
        view("probed", options, &Hits::default()).on_select(move |_| {
            let _keep = &probe;
        })
    };
    let screen = Screen::mount(probed(OPTIONS), Hits::default()).await;
    let (id, text) = (screen.id, screen.text);
    let shared = screen.handle.clone();
    *handle.borrow_mut() = Some(shared.clone());
    let count = || *dropped.borrow();
    // The old handler, replaced.
    shared.update_combobox(id, probed(OPTIONS)).unwrap();
    assert_eq!(count(), 1);
    assert!(shared.update_combobox(text, probed(OPTIONS)).is_err());
    assert_eq!(count(), 2);
    // With no option to choose, the handler has no use.
    shared
        .update_combobox(id, probed(&["-Angular", "-Astro"]))
        .unwrap();
    assert_eq!(count(), 4);
    handle.borrow_mut().take();
}

// Placement: the reference's panel.
fn nova(items: usize) -> Combobox {
    (0..items).fold(
        Combobox::new("Placed").appearance(ComboboxAppearance {
            nova: true,
            ..Default::default()
        }),
        |combo, at| combo.item(format!("Item {at}")),
    )
}

/// The field's and the painted panel's x, y, width and height.
fn boxes(screen: &Screen) -> ([f64; 4], [f64; 4]) {
    let state = screen.state();
    let read =
        |value: &Value| ["x", "y", "width", "height"].map(|key| value[key].as_f64().unwrap());
    (read(&state["bounds"]), read(&state["panel"]))
}

#[track_caller]
fn assert_px(found: f64, wanted: f64, what: &str) {
    assert!(
        (found - wanted).abs() <= 0.5,
        "{what}: {found}, not {wanted}"
    );
}

async fn opened(space: &str, items: usize) -> Screen {
    let screen = Screen::mount_low(space, nova(items)).await;
    screen.canvas.focus().unwrap();
    screen.key("ArrowDown");
    assert_eq!(screen.state()["open"], true);
    screen
}

#[wasm_bindgen_test]
async fn the_panel_stands_below_the_input_and_is_28_px_wider() {
    let screen = opened("h-4", 5).await;
    let ([x, y, width, height], panel) = boxes(&screen);
    // The field is at the edge: the panel keeps the 5 px of the window.
    assert_px(panel[0], (x + 1.).max(5.), "left");
    assert_px(panel[1], y + height + 6., "top");
    assert_px(panel[2], width - 29.2 + 28., "width");
    assert_px(panel[3], 5. * 28. + 8., "height");
    let row = &screen.state()["rows"][0]["bounds"];
    assert_px(row["height"].as_f64().unwrap(), 28., "row height");
}

#[wasm_bindgen_test]
async fn with_no_room_below_the_panel_goes_above() {
    let screen = opened("h-80", 5).await;
    let ([_, y, ..], panel) = boxes(&screen);
    assert_px(panel[1] + panel[3], y - 6., "bottom");
}

#[wasm_bindgen_test]
async fn the_panel_is_as_high_as_the_room_and_its_cut_row_takes_a_press() {
    let screen = opened("h-40", 20).await;
    let ([_, y, _, height], panel) = boxes(&screen);
    let room = 400. - (y + height) - 6. - 5.;
    assert_px(panel[1], y + height + 6., "top");
    assert_px(panel[3], room - 36., "height");
    let rows = screen.state()["rows"].as_array().unwrap().clone();
    let last = &rows.last().unwrap()["bounds"];
    let shown = last["height"].as_f64().unwrap();
    assert!(shown > 0. && shown < 28., "a cut row, not {shown}");
    assert_px(
        last["y"].as_f64().unwrap() + shown,
        panel[1] + panel[3],
        "the list's end",
    );
}

async fn next_frame() {
    let painted = js_sys::Promise::new(&mut |done, _| {
        let window = web_sys::window().unwrap();
        let second = Closure::once_into_js(move || done.call0(&JsValue::NULL).unwrap());
        let first = Closure::once_into_js(move || {
            let window = web_sys::window().unwrap();
            window
                .request_animation_frame(second.unchecked_ref())
                .unwrap();
        });
        window
            .request_animation_frame(first.unchecked_ref())
            .unwrap();
    });
    wasm_bindgen_futures::JsFuture::from(painted).await.unwrap();
}

/// The titles of the rows the panel shows now.
fn shown(screen: &Screen) -> Vec<String> {
    let rows = screen.state()["rows"].as_array().unwrap().clone();
    rows.iter()
        .map(|row| row["title"].as_str().unwrap().to_owned())
        .collect()
}

/// On a canvas so low that the list is lower than a row with its padding.
async fn every_row_comes_into_view(combo: Combobox, height: u32) {
    let screen = Screen::mount(combo, Hits::default()).await;
    screen
        .canvas
        .style()
        .set_property("height", &format!("{height}px"))
        .unwrap();
    next_frame().await;
    screen.canvas.focus().unwrap();
    screen.key("ArrowDown");
    next_frame().await;
    let titles: Vec<String> = (0..4).map(|at| format!("Item {at}")).collect();
    for step in 0..titles.len() {
        if step > 0 {
            screen.key("ArrowDown");
            next_frame().await;
        }
        let state = screen.state();
        let active = state["active"].as_u64().unwrap() as usize;
        assert!(
            shown(&screen).contains(&titles[active]),
            "the arrow keys leave {} out: {state}",
            titles[active]
        );
    }
    let panel = screen.state()["panel"].clone();
    let at = |key: &str| panel[key].as_f64().unwrap();
    let (x, y) = (at("x") + at("width") / 2.0, at("y") + at("height") / 2.0);
    for (delta, order) in [(-30.0, [3, 2, 1, 0]), (30.0, [0, 1, 2, 3])] {
        // One row at a time, from the end that the wheel turns away from.
        combobox_wheel(&screen.canvas, x, y, -delta * 100.0);
        next_frame().await;
        for (step, index) in order.into_iter().enumerate() {
            if step > 0 {
                combobox_wheel(&screen.canvas, x, y, delta);
                next_frame().await;
            }
            assert!(
                shown(&screen).contains(&titles[index]),
                "the wheel leaves {} out: {}",
                titles[index],
                screen.state()
            );
        }
    }
}

#[wasm_bindgen_test]
async fn a_short_list_scrolls_to_every_row() {
    let combo = (0..4).fold(Combobox::new("Short"), |combo, at| {
        combo.item(format!("Item {at}"))
    });
    every_row_comes_into_view(combo, 70).await;
}

#[wasm_bindgen_test]
async fn a_short_list_scrolls_to_every_row_with_a_description() {
    let combo = (0..4).fold(Combobox::new("Short"), |combo, at| {
        combo.described_item(format!("Item {at}"), "More")
    });
    every_row_comes_into_view(combo, 80).await;
}

#[wasm_bindgen_test]
async fn a_short_list_scrolls_to_every_row_below_a_group_heading() {
    let combo = (0..4).fold(Combobox::new("Short"), |combo, at| {
        combo.grouped_item(format!("Group {at}"), format!("Item {at}"))
    });
    every_row_comes_into_view(combo, 65).await;
}

/// Where `text` is painted in one piece.
fn painted(screen: &Screen, text: &str) -> (f64, f64, f64) {
    let texts: Value = serde_json::from_str(&screen.handle.debug_texts()).unwrap();
    let found = texts.as_array().unwrap().iter();
    let found = found
        .rev()
        .find(|t| t["text"] == text)
        .unwrap_or_else(|| panic!("{text} not in {texts}"));
    let line = &found["lines"][0];
    let at = |i: usize| line[i].as_f64().unwrap();
    (at(1), at(2), found["y"].as_f64().unwrap())
}

/// The text beside the chips or the icon does not start at the box's edge.
#[wasm_bindgen_test]
async fn a_click_beside_chips_or_an_icon_finds_the_character_right_to_left_too() {
    for (direction, multiple) in [
        (Direction::Ltr, true),
        (Direction::Rtl, true),
        (Direction::Ltr, false),
        (Direction::Rtl, false),
    ] {
        let case = format!("{direction:?}, chips: {multiple}");
        let icon = mikui_svg::parse_svg(r#"<svg viewBox="0 0 24 24"><path d="M5 12h14"/></svg>"#)
            .unwrap()
            .into();
        let combo = Combobox::new("Framework")
            .item("Angular")
            .item("Astro")
            .appearance(ComboboxAppearance {
                nova: true,
                multiple,
                leading_icon: (!multiple).then_some(icon),
                ..Default::default()
            });
        let combo = if multiple { combo.values([0]) } else { combo };
        let column = View::new().direction(direction).child(combo);
        let core = Mikui::new().child(column);
        let id = core.tree().root();
        let screen = Screen::mount_app(core, id, id, Hits::default()).await;
        screen.canvas.focus().unwrap();
        for letter in ["s", "k", "-", "."] {
            screen.key(letter);
        }
        next_frame().await;
        assert_eq!(screen.state()["input"], "sk-.", "{case}");
        let (left, right, top) = painted(&screen, "sk-.");
        // Right to left the line shows as ".-sk". Between "s" and "k".
        let quarter = (right - left) / 4.0;
        let x = if direction == Direction::Rtl {
            right - quarter
        } else {
            left + quarter
        };
        screen.pointer("pointerdown", (x, top + 8.));
        screen.pointer("pointerup", (x, top + 8.));
        screen.key("A");
        next_frame().await;
        assert_eq!(screen.state()["input"], "sAk-.", "{case}");
        // Right to left, Left moves forward.
        screen.key("ArrowLeft");
        screen.key("B");
        let typed = if direction == Direction::Rtl {
            "sAkB-."
        } else {
            "sBAk-."
        };
        assert_eq!(screen.state()["input"], typed, "{case}");
    }
}
