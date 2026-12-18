#![cfg(all(target_arch = "wasm32", feature = "webgpu"))]

use mikui_core::components::{Button, Mikui, ScrollArea, Toggle, View};
use mikui_graphics::{WgpuRendererRegistry, WgpuTheme};
use mikui_web::canvas::{mount, CanvasHandle};
use mikui_web::utils::document;
use std::cell::RefCell;
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_test::*;
use web_sys::{HtmlCanvasElement, KeyboardEvent, KeyboardEventInit};

wasm_bindgen_test_configure!(run_in_browser);

thread_local! {
    static HANDLE: RefCell<Option<CanvasHandle>> = const { RefCell::new(None) };
    static CHANGES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Also exported for the trusted-key WebDriver companion test.
#[wasm_bindgen]
pub async fn issue_601_mount(canvas: HtmlCanvasElement, windowed: bool) -> Result<(), JsValue> {
    CHANGES.with_borrow_mut(Vec::clear);
    let core = if windowed {
        Mikui::new().child(
            ScrollArea::windowed(80, std::num::NonZeroU32::new(32).unwrap(), |index| {
                Toggle::new()
                    .label(format!("Row {index}"))
                    .on_change(move |checked| {
                        CHANGES.with_borrow_mut(|values| values.push(format!("{index}:{checked}")));
                    })
            })
            .class("h-24"),
        )
    } else {
        Mikui::new()
            .child(Button::new("Before").on_press(|| {}))
            .child(Toggle::new().disabled(true))
            .child(View::new().class("hidden").child(Toggle::new()))
            .child(Toggle::new().label("Handlerless").class("hidden sm:block"))
            .child(Toggle::new().label("Callback").on_change(|checked| {
                CHANGES.with_borrow_mut(|values| values.push(checked.to_string()));
            }))
            .child(Button::new("After").on_press(|| {}))
    };
    let handle = mount(
        canvas,
        core,
        WgpuRendererRegistry::with_defaults(),
        WgpuTheme::default(),
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await
    .map_err(|error| JsValue::from_str(&error.to_string()))?;
    HANDLE.with_borrow_mut(|slot| *slot = Some(handle));
    Ok(())
}

#[wasm_bindgen]
pub fn issue_601_state() -> String {
    HANDLE.with_borrow(|slot| {
        let handle = slot.as_ref().unwrap();
        serde_json::json!({
            "focus": handle.debug_focused_control(),
            "armed": handle.debug_is_armed(),
            "changes": CHANGES.with_borrow(Clone::clone),
        })
        .to_string()
    })
}

fn key(
    canvas: &HtmlCanvasElement,
    event_type: &str,
    value: &str,
    code: &str,
    repeat: bool,
) -> bool {
    let options = KeyboardEventInit::new();
    options.set_key(value);
    options.set_code(code);
    options.set_repeat(repeat);
    options.set_bubbles(true);
    options.set_cancelable(true);
    let event = KeyboardEvent::new_with_keyboard_event_init_dict(event_type, &options).unwrap();
    canvas.dispatch_event(&event).unwrap();
    event.default_prevented()
}

fn state() -> serde_json::Value {
    serde_json::from_str(&issue_601_state()).unwrap()
}

#[wasm_bindgen_test]
async fn canvas_toggle_release_repeat_cancellation_focus_and_modal_priority() {
    let canvas: HtmlCanvasElement = document()
        .create_element("canvas")
        .unwrap()
        .dyn_into()
        .unwrap();
    canvas.style().set_css_text("width:800px;height:300px");
    document().body().unwrap().append_child(&canvas).unwrap();
    issue_601_mount(canvas.clone(), false).await.unwrap();
    canvas.focus().unwrap();
    assert_eq!(state()["focus"], "Button: Before");
    assert!(key(&canvas, "keydown", "Tab", "Tab", false));
    assert_eq!(
        state()["focus"],
        "Toggle: unchecked",
        "disabled and hidden stops are skipped"
    );
    for (value, code) in [(" ", "Space"), ("Enter", "Enter"), ("Enter", "NumpadEnter")] {
        let initial = state()["focus"].clone();
        assert!(key(&canvas, "keydown", value, code, false));
        assert!(key(&canvas, "keydown", value, code, true));
        assert_eq!(state()["focus"], initial);
        assert_eq!(state()["armed"], true);
        key(
            &canvas,
            "keyup",
            value,
            if code == "Space" { "Enter" } else { "Space" },
            false,
        );
        assert_eq!(
            state()["armed"],
            true,
            "unrelated release preserves ownership"
        );
        assert!(key(&canvas, "keyup", value, code, false));
        assert_ne!(state()["focus"], initial, "handlerless release mutates");
        assert_eq!(state()["armed"], false);
        assert!(!key(&canvas, "keyup", value, code, false));
    }
    key(&canvas, "keydown", "Tab", "Tab", false);
    assert_eq!(state()["focus"], "Toggle: unchecked");
    key(&canvas, "keydown", " ", "Space", false);
    key(&canvas, "keydown", " ", "Space", true);
    assert_eq!(state()["changes"], serde_json::json!([]));
    key(&canvas, "keyup", " ", "Space", false);
    assert_eq!(state()["changes"], serde_json::json!(["true"]));

    // A pointer takes ownership of input; losing its stream cannot leave
    // the old keyboard gesture alive for a later release.
    key(&canvas, "keydown", " ", "Space", false);
    canvas
        .dispatch_event(&web_sys::PointerEvent::new("pointerdown").unwrap())
        .unwrap();
    canvas
        .dispatch_event(&web_sys::PointerEvent::new("pointercancel").unwrap())
        .unwrap();
    assert_eq!(state()["armed"], false);
    key(&canvas, "keyup", " ", "Space", false);
    assert_eq!(state()["changes"], serde_json::json!(["true"]));
    canvas.blur().unwrap();
    canvas.focus().unwrap();
    key(&canvas, "keydown", "Tab", "Tab", false);
    key(&canvas, "keydown", "Tab", "Tab", false);

    // Focus away and back cannot resurrect an armed key.
    key(&canvas, "keydown", " ", "Space", false);
    key(&canvas, "keydown", "Tab", "Tab", false);
    key(&canvas, "keyup", " ", "Space", false);
    assert_eq!(state()["changes"], serde_json::json!(["true"]));
    canvas.blur().unwrap();
    canvas.focus().unwrap();
    key(&canvas, "keydown", "Tab", "Tab", false);
    key(&canvas, "keydown", " ", "Space", false);
    key(&canvas, "keydown", "Escape", "Escape", false);
    assert_eq!(state()["armed"], false);
    key(&canvas, "keyup", " ", "Space", false);
    assert_eq!(state()["changes"], serde_json::json!(["true"]));

    canvas.blur().unwrap();
    canvas.focus().unwrap();
    key(&canvas, "keydown", "Tab", "Tab", false);
    key(&canvas, "keydown", " ", "Space", false);
    canvas.blur().unwrap();
    assert_eq!(state()["armed"], false);
    key(&canvas, "keyup", " ", "Space", false);

    canvas.focus().unwrap();
    key(&canvas, "keydown", "Tab", "Tab", false);
    key(&canvas, "keydown", " ", "Space", false);
    HANDLE.with_borrow(|slot| {
        slot.as_ref()
            .unwrap()
            .debug_open_confirm_dialog("Modal owns input")
    });
    assert_eq!(state()["armed"], false);
    key(&canvas, "keyup", " ", "Space", false);
    key(&canvas, "keydown", "Escape", "Escape", false);
    key(&canvas, "keyup", "Escape", "Escape", false);
    assert_eq!(state()["changes"], serde_json::json!(["true"]));
    canvas.remove();
}
