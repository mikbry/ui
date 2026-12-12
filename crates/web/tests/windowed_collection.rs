#![cfg(target_arch = "wasm32")]

use std::{
    cell::{Cell, RefCell},
    num::NonZeroU32,
    rc::Rc,
};

use mikui_core::components::{Button, Mikui, ScrollArea};
use mikui_web::render::{refresh_windowed_collections, render_tree, WebRendererRegistry};
use mikui_web::utils::{document, window};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::*;
use web_sys::{Event, HtmlElement};

wasm_bindgen_test_configure!(run_in_browser);

async fn next_frame() {
    JsFuture::from(js_sys::Promise::new(&mut |resolve, _| {
        window().request_animation_frame(&resolve).unwrap();
    }))
    .await
    .unwrap();
}

#[wasm_bindgen_test]
async fn issue_275_browser_keeps_the_native_extent_and_reuses_dom_rows() {
    let calls = Rc::new(Cell::new(0));
    let count = Rc::clone(&calls);
    let last_clicked = Rc::new(Cell::new(None));
    let clicks = Rc::clone(&last_clicked);
    let core = Mikui::new().child(ScrollArea::windowed(
        10_000,
        NonZeroU32::new(24).unwrap(),
        move |index| {
            count.set(count.get() + 1);
            let clicks = Rc::clone(&clicks);
            Button::new(format!("Row {index}"))
                .class("row")
                .on_press(move || clicks.set(Some(index)))
        },
    ));
    let (tree, _) = core.into_parts();
    let area_id = tree.get(tree.root()).unwrap().children[0];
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
    let area: HtmlElement = wrapper.first_element_child().unwrap().dyn_into().unwrap();
    area.set_attribute(
        "style",
        "box-sizing:border-box;height:100px;width:320px;overflow-y:auto;padding:4px 0",
    )
    .unwrap();
    document.body().unwrap().append_child(&wrapper).unwrap();

    next_frame().await;
    next_frame().await;
    assert_eq!(area.scroll_height(), 240_008);
    assert_eq!(calls.get(), 6);
    let initial_owners = Rc::strong_count(&owner);
    let retained = area.query_selector_all(".row").unwrap().item(2).unwrap();

    area.set_scroll_top(24);
    area.dispatch_event(&Event::new("scroll").unwrap()).unwrap();
    assert_eq!(calls.get(), 7);
    let next = area.query_selector_all(".row").unwrap().item(2).unwrap();
    assert!(retained.is_same_node(Some(&next)));
    next.dyn_into::<HtmlElement>().unwrap().click();
    assert_eq!(last_clicked.get(), Some(2));

    area.set_scroll_top(i32::MAX);
    area.dispatch_event(&Event::new("scroll").unwrap()).unwrap();
    assert_eq!(
        area.scroll_top(),
        area.scroll_height() - area.client_height()
    );
    let last = area.query_selector_all(".row").unwrap();
    assert_eq!(last.length(), 6);
    assert_eq!(
        last.item(5).unwrap().text_content().as_deref(),
        Some("Row 9999")
    );
    assert_eq!(calls.get(), 13);
    assert_eq!(Rc::strong_count(&owner), initial_owners);

    area.style().set_property("height", "148px").unwrap();
    next_frame().await;
    next_frame().await;
    assert_eq!(area.query_selector_all(".row").unwrap().length(), 8);
    assert_eq!(calls.get(), 15);

    owner.borrow_mut().set_windowed_count(area_id, 3);
    refresh_windowed_collections(&owner).unwrap();
    assert_eq!(area.scroll_top(), 0);
    assert_eq!(area.query_selector_all(".row").unwrap().length(), 3);
    assert_eq!(
        area.query_selector_all(".row")
            .unwrap()
            .item(2)
            .unwrap()
            .text_content()
            .as_deref(),
        Some("Row 2")
    );
    wrapper.remove();
}
