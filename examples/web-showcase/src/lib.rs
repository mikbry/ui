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

use showcase_common::create_showcase_ui;
use wasm_bindgen::prelude::*;

pub fn run_showcase() -> Result<(), JsValue> {
    web_sys::console::log_1(&"mikui: Creating web app...".into());
    mikui::run!(create_showcase_ui, web)?;
    #[cfg(target_arch = "wasm32")]
    data_table::mount()?;
    #[cfg(target_arch = "wasm32")]
    item::mount()?;
    sidebar::mount()?;
    navigation_menu::mount()
}

#[wasm_bindgen(start)]
pub fn main() {
    if let Err(e) = run_showcase() {
        web_sys::console::log_1(&format!("mikui: Error during initialization: {:?}", e).into());
    }
}
