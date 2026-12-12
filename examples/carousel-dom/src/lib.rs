//! Standalone public-API DOM recipe; no renderer registry or shared walker.
use std::cell::RefCell;

use mikui_core::headless::{Carousel, CarouselOrientation};
use mikui_web::carousel::WebCarousel;
use wasm_bindgen::prelude::*;

thread_local! {
    static CAROUSELS: RefCell<Vec<WebCarousel>> = const { RefCell::new(Vec::new()) };
}

#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    let document = web_sys::window().unwrap().document().unwrap();
    let mut owners = Vec::new();
    for (id, count, orientation, looping, disabled) in [
        (
            "horizontal",
            3,
            CarouselOrientation::Horizontal,
            false,
            false,
        ),
        ("vertical", 3, CarouselOrientation::Vertical, true, false),
        ("empty", 0, CarouselOrientation::Horizontal, false, false),
        ("single", 1, CarouselOrientation::Horizontal, false, false),
        ("disabled", 3, CarouselOrientation::Horizontal, false, true),
    ] {
        let mut slides = Vec::new();
        for i in 0..count {
            let slide = document.create_element("div")?;
            let label = document.create_element("label")?;
            label.set_text_content(Some(&format!("{} slide {} notes ", id, i + 1)));
            let input = document.create_element("input")?;
            input.set_attribute("value", "editable")?;
            label.append_child(&input)?;
            slide.append_child(&label)?;
            let button = document.create_element("button")?;
            button.set_attribute("type", "button")?;
            button.set_text_content(Some(&format!("Open slide {}", i + 1)));
            slide.append_child(&button)?;
            slides.push(slide);
        }
        let model = Carousel::builder()
            .orientation(orientation)
            .looping(looping)
            .disabled(disabled)
            .on_change(move |index| {
                let document = web_sys::window().unwrap().document().unwrap();
                document
                    .get_element_by_id("changes")
                    .unwrap()
                    .set_text_content(Some(&format!("{id}:{index:?}")));
            })
            .build();
        let owner = WebCarousel::new(&document, &format!("{id} landscapes"), model, slides)?;
        owner.element().set_id(id);
        document
            .get_element_by_id("examples")
            .unwrap()
            .append_child(&owner.element())?;
        owners.push(owner);
    }
    CAROUSELS.with(|c| *c.borrow_mut() = owners);
    document
        .document_element()
        .unwrap()
        .set_attribute("data-ready", "true")?;
    Ok(())
}

// Host operations also serve as browser probes of the actual Rust owner.
#[wasm_bindgen]
pub fn select(index: usize, slide: usize) -> Result<(), JsValue> {
    CAROUSELS.with(|c| c.borrow()[index].select(slide))
}
#[wasm_bindgen]
pub fn set_disabled(index: usize, disabled: bool) -> Result<(), JsValue> {
    CAROUSELS.with(|c| c.borrow()[index].set_disabled(disabled))
}
#[wasm_bindgen]
pub fn selected(index: usize) -> Option<usize> {
    CAROUSELS.with(|c| c.borrow()[index].selected())
}
#[wasm_bindgen]
pub fn unmount() {
    CAROUSELS.with(|c| c.borrow_mut().clear());
}
