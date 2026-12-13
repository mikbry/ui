//! Isolated DOM Dropdown acceptance recipe under #597.
use mikui_core::headless::{Dropdown, MenuList};
use mikui_web::dropdown::{WebDropdown, WebDropdownLayer};
use std::cell::RefCell;
use wasm_bindgen::{prelude::*, JsCast};
thread_local! { static MENUS: RefCell<Vec<Option<WebDropdown>>> = const { RefCell::new(Vec::new()) }; }
#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    let document = web_sys::window().unwrap().document().unwrap();
    let layer = WebDropdownLayer::new(&document)?;
    let mut menus = Vec::new();
    for id in [
        "files",
        "tools",
        "disabled",
        "empty",
        "self-removing",
        "cross-enter",
        "enter-victim",
        "cross-space",
        "space-victim",
        "cross-pointer",
        "pointer-victim",
        "nested",
        "nested-peer",
        "review-actions",
    ] {
        let model = match id {
            "disabled" => Dropdown::builder().item_disabled("Unavailable").build(),
            "empty" => Dropdown::builder().build(),
            "self-removing" => Dropdown::builder()
                .item("Remove this menu")
                .on_select(|_| unmount(4))
                .build(),
            "review-actions" => {
                let focus_after: web_sys::HtmlElement =
                    document.get_element_by_id("after").unwrap().dyn_into()?;
                let index = menus.len();
                Dropdown::builder()
                    .submenu(
                        "Actions",
                        MenuList::builder()
                            .items(["Focus after menus", "Remove this menu"])
                            .on_select(move |i| {
                                record_action("review-actions", i);
                                if i == 0 {
                                    focus_after.focus().unwrap();
                                } else {
                                    unmount(index);
                                }
                            })
                            .build(),
                    )
                    .build()
            }
            "nested" | "nested-peer" => Dropdown::builder()
                .submenu(
                    "Export",
                    MenuList::builder()
                        .item_disabled("Unsupported format")
                        .items(["Copy", "Save and open peer"])
                        .on_select(move |i| {
                            record_action(&format!("{id}-export"), i);
                            if id == "nested" && i == 2 {
                                click_trigger("nested-peer");
                            }
                        })
                        .build(),
                )
                .submenu_disabled(
                    "Unavailable",
                    MenuList::builder().item("Hidden action").build(),
                )
                .item("Print")
                .submenu("Empty", MenuList::builder().build())
                .submenu(
                    "More",
                    MenuList::builder()
                        .item("Duplicate")
                        .on_select(move |i| record_action(&format!("{id}-more"), i))
                        .build(),
                )
                .submenu("All disabled", {
                    let mut menu = MenuList::builder().item_disabled("Unavailable").build();
                    menu.select_index(0);
                    menu
                })
                .on_select(move |i| record_action(id, i))
                .build(),
            "cross-enter" | "cross-space" | "cross-pointer" => Dropdown::builder()
                .item("Remove another menu")
                .item("Remove and open tools")
                .on_select(move |i| {
                    unmount(match id {
                        "cross-enter" => 6,
                        "cross-space" => 8,
                        _ => 10,
                    });
                    record_action(id, i);
                    if i == 1 {
                        // Synchronously activate a different projection while
                        // the confirming projection's listener is still live.
                        click_trigger("tools");
                    }
                })
                .build(),
            _ => Dropdown::builder()
                .item("Open")
                .item_disabled("Delete")
                .item("Duplicate")
                .on_select(move |i| record_action(id, i))
                .build(),
        };
        let menu = WebDropdown::new(&layer, id, model)?;
        menu.element().set_id(id);
        document
            .get_element_by_id("examples")
            .unwrap()
            .append_child(&menu.element())?;
        menus.push(Some(menu));
    }
    MENUS.with(|m| *m.borrow_mut() = menus);
    Ok(())
}

fn click_trigger(id: &str) {
    web_sys::window()
        .unwrap()
        .document()
        .unwrap()
        .query_selector(&format!("#{id} button"))
        .unwrap()
        .unwrap()
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap()
        .click();
}

fn record_action(id: &str, i: usize) {
    let d = web_sys::window().unwrap().document().unwrap();
    let out = d.get_element_by_id("actions").unwrap();
    let before = out.text_content().unwrap_or_default();
    out.set_text_content(Some(&format!("{before}{id}:{i};")));
}
#[wasm_bindgen]
pub fn is_open(index: usize) -> bool {
    MENUS.with(|m| m.borrow()[index].as_ref().is_some_and(WebDropdown::is_open))
}
#[wasm_bindgen]
pub fn selected(index: usize) -> Option<usize> {
    MENUS.with(|m| m.borrow()[index].as_ref().and_then(WebDropdown::selected))
}
#[wasm_bindgen]
pub fn unmount(index: usize) {
    MENUS.with(|m| {
        m.borrow_mut()[index].take();
    });
}
