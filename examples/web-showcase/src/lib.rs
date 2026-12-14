#[cfg(target_arch = "wasm32")]
mod data_table;
mod navigation_menu;
#[cfg(target_arch = "wasm32")]
mod resizable;
mod sidebar;
#[cfg(target_arch = "wasm32")]
mod toast;

use showcase_common::create_showcase_ui;
use wasm_bindgen::prelude::*;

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
    mikui::run!(create_showcase_ui, web)?;
    #[cfg(target_arch = "wasm32")]
    data_table::mount()?;
    sidebar::mount()?;
    navigation_menu::mount()
}

#[wasm_bindgen(start)]
pub fn main() {
    if let Err(e) = run_showcase() {
        web_sys::console::log_1(&format!("mikui: Error during initialization: {:?}", e).into());
    }
}
