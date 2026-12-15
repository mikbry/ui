#[cfg(target_arch = "wasm32")]
mod data_table;
#[cfg(target_arch = "wasm32")]
mod item;
mod navigation_menu;
#[cfg(target_arch = "wasm32")]
mod resizable;
mod sidebar;
#[cfg(target_arch = "wasm32")]
mod toast;
#[cfg(target_arch = "wasm32")]
mod typography;

use showcase_common::create_showcase_ui;
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
fn render(core: showcase_common::CoreMikui) -> Result<web_sys::Element, JsValue> {
    use mikui_web::{document, render::render_tree, WebRendererRegistry};
    use std::{cell::RefCell, rc::Rc};

    let owner = Rc::new(RefCell::new(core.into_parts().0));
    let tree = owner.borrow();
    render_tree(
        &tree,
        &document(),
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
}

pub fn run_showcase() -> Result<(), JsValue> {
    web_sys::console::log_1(&"mikui: Creating web app...".into());
    if web_sys::window()
        .is_some_and(|window| window.location().search().as_deref() == Ok("?popover"))
    {
        mikui::run!(
            || Ok::<_, mikui::MikuiError>(
                mikui::Mikui::new()?.child(showcase_common::popover_section())
            ),
            web
        )?;
        return Ok(());
    }
    #[cfg(target_arch = "wasm32")]
    if mikui_web::document()
        .get_element_by_id("direction-example")
        .is_some()
    {
        return mikui_web::Mikui::new_in("direction-example")?
            .child(showcase_common::direction_section())
            .run();
    }
    mikui::run!(create_showcase_ui, web)?;
    #[cfg(target_arch = "wasm32")]
    {
        data_table::mount()?;
        item::mount()?;
        if let Some(host) = mikui_web::document().get_element_by_id("kbd-example") {
            let core = showcase_common::CoreMikui::new().child(showcase_common::kbd::recipe());
            let preview = render(core)?;
            host.append_child(&preview)?;
        }
        typography::mount()?;
    }
    sidebar::mount()?;
    navigation_menu::mount()
}

#[wasm_bindgen(start)]
pub fn main() {
    if let Err(e) = run_showcase() {
        web_sys::console::log_1(&format!("mikui: Error during initialization: {:?}", e).into());
    }
}
