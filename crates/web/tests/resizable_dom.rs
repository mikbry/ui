#![cfg(target_arch = "wasm32")]

use js_sys::Function;
use mikui_web::resizable::WebResizable;
use mikui_web::{document, HeadlessResizable, PanelLimits, ResizableOrientation};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};
use web_sys::{Element, HtmlInputElement, KeyboardEvent, KeyboardEventInit};

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn connected_content_can_dispatch_during_reparenting() {
    let document = document();
    let primary: Element = Function::new_no_args(
        r#"
        customElements.define('resizable-reparent-probe', class extends HTMLElement {
            disconnectedCallback() {
                const separator = this.closest('.mikui-resizable')?.querySelector('[role=separator]');
                if (!separator) return;
                let errors = 0;
                const onError = () => { errors++; };
                window.addEventListener('error', onError);
                try {
                    const event = new KeyboardEvent('keydown', { key: 'End', cancelable: true });
                    this.dataset.dispatched = String(separator.dispatchEvent(event));
                } finally {
                    window.removeEventListener('error', onError);
                    this.dataset.errors = String(errors);
                }
            }
        });
        const content = document.createElement('resizable-reparent-probe');
        document.body.appendChild(content);
        return content;
        "#,
    )
    .call0(&JsValue::UNDEFINED)
    .unwrap()
    .dyn_into()
    .unwrap();
    assert!(primary.is_connected());

    let input: HtmlInputElement = document
        .create_element("input")
        .unwrap()
        .dyn_into()
        .unwrap();
    primary.append_child(&input).unwrap();
    input.set_value("Keep my draft");
    input.set_selection_range(1, 4).unwrap();

    let model = HeadlessResizable::new(
        ResizableOrientation::Horizontal,
        50.0,
        PanelLimits {
            min: 20.0,
            max: 80.0,
        },
        PanelLimits {
            min: 20.0,
            max: 80.0,
        },
    )
    .unwrap();
    let secondary = document.create_element("p").unwrap();
    let split = WebResizable::new(&document, "Draft", model, [primary.clone(), secondary]).unwrap();
    document
        .body()
        .unwrap()
        .append_child(&split.element())
        .unwrap();

    assert_eq!(
        primary.get_attribute("data-dispatched").as_deref(),
        Some("true")
    );
    assert_eq!(primary.get_attribute("data-errors").as_deref(), Some("0"));
    assert_eq!(split.sizes(), [50.0, 50.0]);

    let separator = split
        .element()
        .query_selector("[role=separator]")
        .unwrap()
        .unwrap();
    let options = KeyboardEventInit::new();
    options.set_key("End");
    options.set_cancelable(true);
    let event = KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &options).unwrap();
    assert!(!separator.dispatch_event(&event).unwrap());
    assert_eq!(split.sizes(), [80.0, 20.0]);
    assert!(split.element().contains(Some(&primary)));
    assert_eq!(primary.first_element_child(), Some(input.clone().into()));
    assert_eq!(input.value(), "Keep my draft");
    assert_eq!(input.selection_start().unwrap(), Some(1));
    assert_eq!(input.selection_end().unwrap(), Some(4));
}
