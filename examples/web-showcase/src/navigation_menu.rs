use std::cell::RefCell;

use mikui::{HeadlessNavigationMenu, NavigationItem, NavigationLink};
use mikui_web::navigation_menu::WebNavigationMenu;
use wasm_bindgen::{prelude::*, JsCast};

thread_local! {
    static MENUS: RefCell<Vec<WebNavigationMenu>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn mount() -> Result<(), JsValue> {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return Ok(());
    };
    let Some(host) = document.get_element_by_id("navigation-menu-example") else {
        return Ok(());
    };
    if let Some(trigger) = document.query_selector("#app .context-menu-trigger")? {
        if let Some(wrapper) = trigger.parent_element() {
            wrapper.set_id("context-menu-preview");
            wrapper.set_attribute("tabindex", "-1")?;
        }
    }
    let items = vec![
        NavigationItem::Group {
            label: "Learn".into(),
            links: vec![
                NavigationLink::new("Overview", "#navigation-menu-showcase").current(true),
                NavigationLink::new("Resizable panels", "#resizable-preview"),
            ],
        },
        NavigationItem::Group {
            label: "Components".into(),
            links: vec![
                NavigationLink::new("Sidebar", "#sidebar-showcase"),
                NavigationLink::new("Data Table", "#data-table-preview"),
                NavigationLink::new("Kbd", "#kbd-preview"),
                NavigationLink::new("Item", "#item-preview"),
                NavigationLink::new("Field", "#field-preview"),
                NavigationLink::new("Hover Card", "#hover-card-preview"),
                NavigationLink::new("Native Select", "#native-select-preview"),
                NavigationLink::new("Input Group", "#project-name"),
                NavigationLink::new("Typography", "#typography-preview"),
                NavigationLink::new("Avatar", "#avatar-preview"),
                NavigationLink::new("Slider", "#slider-preview"),
                NavigationLink::new("Toggle", "#toggle-preview"),
                NavigationLink::new("Toggle Group", "#toggle-group-preview"),
                NavigationLink::new("Chart", "#chart-preview"),
                NavigationLink::new("Context Menu", "#context-menu-preview"),
            ],
        },
        NavigationItem::Link(NavigationLink::new("Showcase", "#app")),
    ];
    let owner = WebNavigationMenu::new(
        &host.clone().dyn_into()?,
        "Showcase navigation",
        HeadlessNavigationMenu::new(items.clone()),
    )?;
    let rtl_host = document
        .get_element_by_id("navigation-menu-rtl")
        .ok_or_else(|| JsValue::from_str("Navigation Menu requires the RTL example"))?;
    let rtl = WebNavigationMenu::new(
        &rtl_host.dyn_into()?,
        "Right-to-left navigation",
        HeadlessNavigationMenu::new(items),
    )?;
    MENUS.with(|menus| *menus.borrow_mut() = vec![owner, rtl]);
    Ok(())
}

#[wasm_bindgen]
pub fn unmount_navigation_menus() {
    MENUS.with(|menus| menus.borrow_mut().clear());
}
