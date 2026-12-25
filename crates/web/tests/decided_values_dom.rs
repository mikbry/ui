#![cfg(target_arch = "wasm32")]
//! Values the application decides (#1332): the DOM shows them also after a press
//! whose report is ignored. A native checkbox flips before anyone is asked.

use std::cell::RefCell;
use std::rc::Rc;

use mikui_web::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlElement, HtmlInputElement};

wasm_bindgen_test_configure!(run_in_browser);

type Log<T> = Rc<RefCell<Vec<T>>>;

fn mount(content: impl Component + 'static) -> (Element, DomMount) {
    let document = web_sys::window().unwrap().document().unwrap();
    let host = document.create_element("div").unwrap();
    host.set_id("app");
    document.body().unwrap().append_child(&host).unwrap();
    let app = Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    let mount = app.child(content).mount().unwrap();
    (host, mount)
}

fn find<T: JsCast>(host: &Element, selector: &str, index: u32) -> T {
    let found = host.query_selector_all(selector).unwrap().item(index);
    found.expect("rendered").dyn_into().ok().unwrap()
}

#[wasm_bindgen_test]
fn a_decided_checkbox_shows_its_value_after_a_click() {
    for named in [false, true] {
        for on in [false, true] {
            let log: Log<bool> = Log::default();
            let reports = Rc::clone(&log);
            let checkbox = Checkbox::new()
                .checked(on)
                .indeterminate(true)
                .on_change(move |on| reports.borrow_mut().push(on));
            // A name takes the path without retained native updates.
            let checkbox = if named {
                checkbox.accessible_name("Accept")
            } else {
                checkbox
            };
            let (host, _mount) = mount(checkbox);
            let input: HtmlInputElement = find(&host, "input[type=checkbox]", 0);
            for _ in 0..2 {
                input.click();
                assert_eq!(input.checked(), on, "named: {named}");
                assert!(input.indeterminate(), "named: {named}");
            }
            assert_eq!(*log.borrow(), [!on, !on]);
            host.remove();
        }
    }
}

#[wasm_bindgen_test]
fn decided_tabs_and_disclosures_show_their_value_after_a_click() {
    let (chosen, opened): (Log<usize>, Log<bool>) = Default::default();
    let (choose, open) = (Rc::clone(&chosen), Rc::clone(&opened));
    let (host, _mount) = mount(
        View::new()
            .child(
                Tabs::new()
                    .tab("One", Text::new("first"))
                    .tab("Two", Text::new("second"))
                    .selected(0)
                    .on_change(move |index| choose.borrow_mut().push(index)),
            )
            .child(
                Collapsible::new("More")
                    .open(true)
                    .child(Text::new("in"))
                    .on_toggle(move |wanted| open.borrow_mut().push(wanted)),
            ),
    );
    let tab: HtmlElement = find(&host, "[role=tab]", 1);
    let trigger: HtmlElement = find(&host, "button[aria-expanded]", 0);
    for _ in 0..2 {
        tab.click();
        trigger.click();
        let selected = tab.get_attribute("aria-selected");
        assert_eq!(selected.as_deref(), Some("false"));
        let expanded = trigger.get_attribute("aria-expanded");
        assert_eq!(expanded.as_deref(), Some("true"));
    }
    assert_eq!(*chosen.borrow(), [1, 1]);
    assert_eq!(*opened.borrow(), [false, false]);
    host.remove();
}
