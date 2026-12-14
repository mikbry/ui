#![cfg(target_arch = "wasm32")]

use std::{cell::RefCell, rc::Rc};

use mikui_core::components::{Menubar, MenubarMenu, MenubarSelection, Mikui};
use mikui_web::{
    render::{dispose_windowed_collections, render_tree, WebRendererRegistry},
    utils::document,
};
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlElement, KeyboardEvent, KeyboardEventInit};

wasm_bindgen_test_configure!(run_in_browser);

fn element(root: &Element, selector: &str) -> HtmlElement {
    root.query_selector(selector)
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap()
}

fn press(target: &HtmlElement, key: &str) {
    let init = KeyboardEventInit::new();
    init.set_key(key);
    init.set_bubbles(true);
    init.set_cancelable(true);
    let event = KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init).unwrap();
    target.dispatch_event(&event).unwrap();
}

#[wasm_bindgen_test]
fn menubar_actions_can_reenter_tree_and_dispose_one_mounted_bar() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let callback = Rc::clone(&calls);
    let reenter = Rc::new(RefCell::new(None::<Box<dyn Fn()>>));
    let on_select = Rc::clone(&reenter);
    let app = Mikui::new()
        .child(
            Menubar::new("First")
                .menu(MenubarMenu::new("File").item("Open"))
                .on_select(move |selection| {
                    callback.borrow_mut().push(selection);
                    if let Some(reenter) = on_select.borrow().as_ref() {
                        reenter();
                    }
                }),
        )
        .child(Menubar::new("Second").menu(MenubarMenu::new("File").item("Open")));
    let (tree, _) = app.into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let document = document();
    let wrapper = render_tree(
        &owner.borrow(),
        &document,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    document.body().unwrap().append_child(&wrapper).unwrap();

    let first = element(&wrapper, "[aria-label='First']");
    let second = element(&wrapper, "[aria-label='Second']");
    let first_trigger = element(&first, ".mikui-menubar-trigger");
    let second_trigger = element(&second, ".mikui-menubar-trigger");
    assert_ne!(
        first_trigger.get_attribute("aria-controls"),
        second_trigger.get_attribute("aria-controls")
    );
    let first_popup = element(&first, "[role='menu']");
    let second_popup = element(&second, "[role='menu']");
    assert!(first_popup.hidden());
    assert!(second_popup.hidden());

    let tree = Rc::downgrade(&owner);
    let first_to_dispose = first.clone();
    *reenter.borrow_mut() = Some(Box::new(move || {
        tree.upgrade().unwrap().borrow_mut().mark_dirty();
        dispose_windowed_collections(&first_to_dispose);
    }));
    drop(owner);
    first_trigger.focus().unwrap();
    press(&first_trigger, "Enter");
    let row = element(&first_popup, "[role='menuitem']");
    assert!(!first_popup.hidden());
    assert_eq!(document.active_element().unwrap(), row.clone().into());
    press(&row, "Enter");
    assert_eq!(&*calls.borrow(), &[MenubarSelection { menu: 0, item: 0 }]);
    assert!(first_popup.hidden());

    first_trigger.click();
    assert!(first_popup.hidden(), "disposed trigger is inert");
    second_trigger.click();
    assert!(!second_popup.hidden(), "peer bar still owns its input");
    dispose_windowed_collections(&wrapper);
    wrapper.remove();
}
