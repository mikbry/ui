//! DOM projection of retained modal dialogs through the shared native layer.
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use mikui_core::components::{alert_dialog, dialog};
use mikui_core::overlay::OverlayStack;
use mikui_runtime::{AppTree, Direction, Node, NodeId, NodeKind};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Document, Element, Event, HtmlElement};

use super::windowed::{keep_listener, listen_for_element};
use crate::dialog::{WebDialog, WebDialogLayer};

thread_local! {
    static LAYERS: RefCell<Vec<(Document, Weak<WebDialogLayer>)>> = const { RefCell::new(Vec::new()) };
}

fn layer(document: &Document) -> Result<Rc<WebDialogLayer>, JsValue> {
    LAYERS.with(|layers| {
        let mut layers = layers.borrow_mut();
        layers.retain(|(_, layer)| layer.strong_count() > 0);
        if let Some(layer) = layers
            .iter()
            .find(|(doc, _)| doc == document)
            .and_then(|(_, layer)| layer.upgrade())
        {
            return Ok(layer);
        }
        let next = Cell::new(0);
        let layer = Rc::new(WebDialogLayer::new(
            document,
            Rc::new(RefCell::new(OverlayStack::new())),
            move |_| {
                let index = next.get();
                next.set(index + 1);
                NodeId::from_raw(index, 0)
            },
        )?);
        layers.push((document.clone(), Rc::downgrade(&layer)));
        Ok(layer)
    })
}

pub(super) fn wire(
    document: &Document,
    tree: &AppTree,
    owner: &Rc<RefCell<AppTree>>,
    node: &Node,
    wrapper: &Element,
) -> Result<(), JsValue> {
    let &[trigger_id, _] = node.children.as_slice() else {
        return Ok(());
    };
    if !dialog::is_dialog(tree, trigger_id) {
        return Ok(());
    }
    let Some(NodeKind::Custom { props, .. }) = tree.get(trigger_id).map(|node| &node.kind) else {
        return Ok(());
    };
    let (Some(trigger), Some(content)) =
        (wrapper.first_element_child(), wrapper.last_element_child())
    else {
        return Ok(());
    };
    let trigger = trigger.dyn_into::<HtmlElement>()?;
    content.remove_attribute("hidden")?;
    content.remove_attribute("style")?;
    content.set_class_name("mikui-retained-dialog-body");
    let children = content.children();
    if let Some(title) = children.item(0) {
        title.remove();
    }
    if let Some(description) = children.item(0) {
        description.remove();
    }
    if let Some(close) = content.query_selector(".dialog-corner-close")? {
        close.remove();
    }
    let layer = layer(document)?;
    let title = props["title"].as_str().unwrap_or("Dialog");
    let modal = Rc::new(WebDialog::new(
        &layer,
        title,
        props["description"].as_str(),
        content.clone(),
        Some(trigger.clone()),
    )?);
    let element = modal.element();
    element.class_list().add_1("mikui-retained-dialog")?;
    element.set_attribute("data-slot", "dialog-content")?;
    element.set_attribute("data-width", props["width"].as_str().unwrap_or("default"))?;
    element.set_attribute(
        "dir",
        if tree.direction(trigger_id) == Direction::Rtl {
            "rtl"
        } else {
            "ltr"
        },
    )?;
    element.remove_attribute("style")?;
    let close = modal.close_button();
    element.append_child(&close)?;
    close.set_class_name("btn btn-ghost dialog-corner-close");
    close.set_attribute("aria-label", "Close")?;
    close.set_text_content(Some("×"));
    if props["close_button"] != true {
        close.set_hidden(true);
    }

    let footer_controls = content.query_selector_all(".dialog-dismiss")?;
    for index in 0..footer_controls.length() {
        let Some(control) = footer_controls
            .item(index)
            .and_then(|node| node.dyn_into::<Element>().ok())
        else {
            continue;
        };
        let weak_modal = Rc::downgrade(&modal);
        let close = Closure::<dyn Fn(Event)>::new(move |event: Event| {
            if !event.default_prevented() {
                if let Some(modal) = weak_modal.upgrade() {
                    modal.close();
                }
            }
        });
        listen_for_element(wrapper, control.as_ref(), "click", false, close)?;
    }
    let state = owner.clone();
    let weak_modal = Rc::downgrade(&modal);
    listen_for_element(
        wrapper,
        trigger.as_ref(),
        "click",
        false,
        Closure::<dyn Fn(Event)>::new(move |_| {
            if weak_modal.upgrade().is_some_and(|modal| modal.is_open()) {
                if let Ok(mut state) = state.try_borrow_mut() {
                    alert_dialog::open_alert_dialog(&mut state, trigger_id);
                }
            }
        }),
    )?;
    let state = owner.clone();
    modal.on_close(move |_| {
        if let Ok(mut state) = state.try_borrow_mut() {
            alert_dialog::close_alert_dialog(&mut state, trigger_id);
        }
    });
    keep_listener((layer, modal));
    Ok(())
}
