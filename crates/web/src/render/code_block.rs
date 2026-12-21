use super::windowed::listen_for_element;
use mikui_core::{
    components::code_block::{activate, advance},
    platform::PlatformHost,
};
use mikui_runtime::{
    code_block::{CodeAction, CodeContent},
    AppTree, NodeId,
};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Element, Event, HtmlElement};

fn element(tag: &str, slot: &str) -> Result<Element, JsValue> {
    let el = crate::utils::document().create_element(tag)?;
    el.set_attribute("data-slot", slot)?;
    Ok(el)
}

pub(crate) fn perform(tree: &mut AppTree, button: NodeId) -> Option<(NodeId, CodeAction)> {
    let (id, action) = activate(tree, button)?;
    let block = tree.code_block(id)?;
    match action {
        CodeAction::Copy => {
            let _ = crate::platform::WebPlatformHost::new().copy_to_clipboard(&block.value());
        }
        CodeAction::Download => {
            let link = crate::utils::document().create_element("a").ok()?;
            let value = js_sys::encode_uri_component(&block.value());
            link.set_attribute(
                "href",
                &format!("data:text/plain;charset=utf-8,{}", String::from(value)),
            )
            .ok()?;
            link.set_attribute(
                "download",
                block
                    .title
                    .rsplit('/')
                    .next()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("output.txt"),
            )
            .ok()?;
            link.unchecked_ref::<HtmlElement>().click();
        }
        _ => {}
    }
    Some((id, action))
}

fn project(pre: &Element, block: &CodeContent) -> Result<(), JsValue> {
    pre.set_text_content(None);
    pre.set_attribute("data-wrap", if block.wrap { "true" } else { "false" })?;
    let limit = if block.expanded {
        block.expanded_height
    } else {
        block.max_height
    };
    let style = pre.unchecked_ref::<HtmlElement>().style();
    style.set_property(
        "max-height",
        &limit.map_or_else(|| "none".into(), |h| format!("{h}px")),
    )?;
    let collapsed = block.actions.contains(&CodeAction::Expand) && !block.expanded;
    style.set_property("overflow-y", if collapsed { "hidden" } else { "auto" })?;
    let code = element("code", "code-block-code")?;
    let mut remaining = block.revealed.unwrap_or(usize::MAX);
    for (i, line) in block.lines.iter().enumerate() {
        if remaining == 0 {
            break;
        }
        let row = element("span", "code-block-line")?;
        row.set_attribute("data-variant", &format!("{:?}", line.variant))?;
        if let Some(start) = block.first {
            row.set_attribute("data-line", &start.saturating_add(i).to_string())?;
        }
        for (tone, text) in &line.spans {
            if remaining == 0 {
                break;
            }
            let span = crate::utils::document().create_element("span")?;
            span.set_attribute("data-tone", &format!("{tone:?}"))?;
            let slice = text.chars().take(remaining).collect::<String>();
            remaining = remaining.saturating_sub(slice.chars().count());
            span.set_text_content(Some(&slice));
            row.append_child(&span)?;
        }
        remaining = remaining.saturating_sub(1);
        code.append_child(&row)?;
    }
    pre.append_child(&code)?;
    Ok(())
}

pub(super) fn wire(
    root: &Element,
    tree: &AppTree,
    owner: &Rc<RefCell<AppTree>>,
    id: NodeId,
) -> Result<(), JsValue> {
    let Some(block) = tree.code_block(id) else {
        return Ok(());
    };
    let actions = element("div", "code-block-actions")?;
    let footer = element("div", "code-block-footer")?;
    let pre = element("pre", "code-block-content")?;
    pre.set_attribute("tabindex", "0")?;
    pre.set_attribute("dir", "ltr")?;
    pre.set_id(&super::disclosure_content_dom_id(id));
    root.set_attribute("data-slot", "code-block")?;
    root.set_attribute("data-size", if block.small { "sm" } else { "default" })?;
    root.set_attribute(
        "data-variant",
        if block.destructive {
            "destructive"
        } else {
            "default"
        },
    )?;
    project(&pre, block)?;
    for (&button, &action) in tree.get(id).unwrap().children.iter().zip(&block.actions) {
        let control = root
            .first_element_child()
            .ok_or_else(|| JsValue::from_str("Missing CodeBlock action"))?;
        if action == CodeAction::Expand {
            footer.append_child(&control)?;
            control.set_attribute("aria-expanded", &block.expanded.to_string())?;
            control.set_attribute("aria-controls", &pre.id())?;
        } else {
            actions.append_child(&control)?;
            if action == CodeAction::Wrap {
                control.set_attribute("aria-pressed", &block.wrap.to_string())?;
            }
        }
        let target = control.clone();
        let data = owner.clone();
        let body = pre.clone();
        let listener = Closure::<dyn FnMut(Event)>::new(move |_| {
            let Some((id, action)) = perform(&mut data.borrow_mut(), button) else {
                return;
            };
            if matches!(action, CodeAction::Copy | CodeAction::Download) {
                return;
            }
            if let Some(block) = data.borrow().code_block(id) {
                let _ = project(&body, block);
                if action == CodeAction::Expand {
                    target.set_text_content(Some(if block.expanded {
                        "Show less"
                    } else {
                        "Show more"
                    }));
                    let _ = target.set_attribute("aria-expanded", &block.expanded.to_string());
                } else if action == CodeAction::Wrap {
                    let _ = target.set_attribute("aria-pressed", &block.wrap.to_string());
                }
            }
            if action == CodeAction::Replay {
                replay(data.clone(), body.clone(), id);
            }
        });
        listen_for_element(root, &control, "click", false, listener)?;
    }
    if !block.title.is_empty() {
        let header = element("div", "code-block-header")?;
        let title = element("span", "code-block-title")?;
        title.set_text_content(Some(&block.title));
        header.append_child(&title)?;
        header.append_child(&actions)?;
        root.append_child(&header)?;
    } else if actions.has_child_nodes() {
        root.append_child(&actions)?;
    }
    root.append_child(&pre)?;
    if footer.has_child_nodes() {
        root.append_child(&footer)?;
    }
    Ok(())
}

fn replay(tree: Rc<RefCell<AppTree>>, pre: Element, id: NodeId) {
    let tick = Closure::once_into_js(move || {
        if pre.is_connected() && advance(&mut tree.borrow_mut(), id, 3) {
            if let Some(block) = tree.borrow().code_block(id) {
                let _ = project(&pre, block);
            }
            replay(tree, pre, id);
        }
    });
    let _ = crate::utils::window().request_animation_frame(tick.unchecked_ref());
}
