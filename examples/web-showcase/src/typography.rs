use super::render;
use mikui_web::document;
use showcase_common::{
    typography::{examples, Block},
    CoreMikui,
};
use wasm_bindgen::JsValue;

pub(super) fn mount() -> Result<(), JsValue> {
    let document = document();
    let Some(article) = document.get_element_by_id("typography-preview") else {
        return Ok(());
    };
    for block in examples() {
        let element = match block {
            Block::Text(text) => render(CoreMikui::new().child(text))?,
            Block::Quote(text) => {
                let quote = document.create_element("blockquote")?;
                let content = render(CoreMikui::new().child(text))?;
                quote.append_child(&content)?;
                quote
            }
            Block::List(items) => {
                let list = document.create_element("ul")?;
                for item in items {
                    let li = document.create_element("li")?;
                    li.set_text_content(Some(item));
                    list.append_child(&li)?;
                }
                list
            }
            Block::Table(table) => render(CoreMikui::new().child(*table))?,
        };
        article.append_child(&element)?;
    }
    Ok(())
}
