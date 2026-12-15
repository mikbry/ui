//! Keep ordinary child rendering and listener disposal in the owning scope.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use mikui_core::{
    components::popover::{place, Parts},
    geometry::{Point, Rect, Size},
    overlay::{OverlayBinding, OverlayStack, PopoverState},
};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Document, Element, Event, HtmlElement, KeyboardEvent, PointerEvent};

use super::windowed::{listen_for_element, tabbable, TAB_CANDIDATES};
use crate::{
    dialog::{claim_popup_backdrop, popup_claimed_backdrop},
    utils::event_path,
};

thread_local! { static NEXT_ID: Cell<u64> = const { Cell::new(0) }; }

struct Projection {
    trigger: HtmlElement,
    panel: HtmlElement,
    binding: OverlayBinding,
    state: PopoverState,
    stack: OverlayStack,
}

impl Projection {
    fn place(&mut self) -> Result<(), JsValue> {
        let Some(viewport) = self
            .panel
            .owner_document()
            .and_then(|d| d.document_element())
        else {
            return Ok(());
        };
        // Fixed top-layer boxes use viewport coordinates even below transforms.
        // Measure with the scrollbar gutter excluded, before deciding which side fits.
        let style = self.panel.style();
        let width = viewport.client_width();
        let height = viewport.client_height();
        style.set_property("max-width", &format!("{width}px"))?;
        style.set_property("max-height", &format!("{height}px"))?;
        let anchor = self.trigger.get_bounding_client_rect();
        let popup = self.panel.get_bounding_client_rect();
        let rect = place(
            Rect::new(
                Point::new(anchor.x() as f32, anchor.y() as f32),
                Size::new(anchor.width() as f32, anchor.height() as f32),
            ),
            Size::new(popup.width() as f32, popup.height() as f32),
            Size::new(width as f32, height as f32),
            4.0,
        );
        self.stack.set_top_rect(rect);
        style.set_property("left", &format!("{}px", rect.origin.x))?;
        style.set_property("top", &format!("{}px", rect.origin.y))
    }

    fn close(&mut self, restore: bool) -> Result<(), JsValue> {
        self.stack.pop();
        self.state.close();
        self.trigger.set_attribute("aria-expanded", "false")?;
        self.trigger.set_attribute("data-state", "closed")?;
        self.panel.set_attribute("data-state", "closed")?;
        if self.panel.matches(":popover-open")? {
            self.panel.hide_popover()?;
        }
        self.panel.set_hidden(true);
        self.panel.style().set_property("display", "none")?;
        if restore {
            self.trigger.focus()?;
        }
        Ok(())
    }

    fn handle(&mut self, event: &Event) -> Result<(), JsValue> {
        if !self.trigger.is_connected() {
            return Ok(());
        }
        match event.type_().as_str() {
            "click" if !event.default_prevented() => {
                if self.state.is_open() {
                    return self.close(true);
                }
                self.binding.open_popover(
                    &mut self.stack,
                    &mut self.state,
                    Rect::default(),
                    vec![],
                );
                self.trigger.set_attribute("aria-expanded", "true")?;
                self.trigger.set_attribute("data-state", "open")?;
                self.panel.set_attribute("data-state", "open")?;
                self.panel.set_hidden(false);
                self.panel.style().remove_property("display")?;
                self.panel.show_popover()?;
                self.place()?;
                let nodes = self.panel.query_selector_all(TAB_CANDIDATES)?;
                for i in 0..nodes.length() {
                    if let Some(target) = nodes.item(i).and_then(|n| tabbable(n.unchecked_ref())) {
                        return target.focus();
                    }
                }
                self.panel.focus()
            }
            _ if !self.state.is_open() => Ok(()),
            "keydown" => {
                let key = event.unchecked_ref::<KeyboardEvent>();
                if key.key() == "Escape"
                    && !key.is_composing()
                    && !key.default_prevented()
                    && !key.ctrl_key()
                    && !key.meta_key()
                    && !key.alt_key()
                    && self.stack.escape_target().is_some()
                {
                    event.prevent_default();
                    event.stop_propagation();
                    if !key.repeat() {
                        self.close(true)?;
                    }
                }
                Ok(())
            }
            "pointerdown" | "focusin" => {
                if popup_claimed_backdrop(event)
                    || event
                        .dyn_ref::<PointerEvent>()
                        .is_some_and(|p| p.button() != 0)
                    || event_path(event)
                        .any(|n| self.panel.contains(Some(&n)) || self.trigger.contains(Some(&n)))
                {
                    return Ok(());
                }
                self.close(claim_popup_backdrop(event, &self.panel))
            }
            "scroll" | "resize" => self.place(),
            _ => Ok(()),
        }
    }
}

pub(super) fn wire(document: &Document, root: &Element, parts: Parts) -> Result<(), JsValue> {
    let trigger: HtmlElement = root.first_element_child().unwrap().dyn_into()?;
    let panel: HtmlElement = root.last_element_child().unwrap().dyn_into()?;
    let serial = NEXT_ID.with(|next| next.replace(next.get() + 1));
    root.set_attribute("data-slot", "popover")?;
    panel.set_class_name("mikui-popover");
    panel.set_id(&format!("mikui-popover-{serial}"));
    panel.set_attribute("role", "dialog")?;
    panel.set_attribute("data-slot", "popover-content")?;
    panel.set_tab_index(-1);
    panel.set_attribute("popover", "manual")?;
    panel.style().set_css_text("position:fixed;inset:auto;margin:0;padding:0;border:0;width:18rem;overflow:auto;box-sizing:border-box");
    trigger.set_attribute("data-slot", "popover-trigger")?;
    trigger.set_attribute("aria-haspopup", "dialog")?;
    trigger.set_attribute("aria-controls", &panel.id())?;
    let mut projection = Projection {
        trigger: trigger.clone(),
        panel,
        binding: OverlayBinding::new(parts.panel, parts.trigger),
        state: PopoverState::new(),
        stack: OverlayStack::new(),
    };
    projection.close(false)?;
    let projection = Rc::new(RefCell::new(projection));
    let window = document
        .default_view()
        .ok_or_else(|| JsValue::from_str("missing window"))?;
    for (target, name, capture) in [
        (trigger.as_ref(), "click", false),
        (root.as_ref(), "keydown", false),
        (document.as_ref(), "pointerdown", true),
        (document.as_ref(), "focusin", true),
        (document.as_ref(), "scroll", true),
        (window.as_ref(), "resize", false),
    ] {
        let projection = Rc::clone(&projection);
        let listener = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            // Moving focus synchronously dispatches focusin.
            let Ok(mut state) = projection.try_borrow_mut() else {
                return;
            };
            if let Err(error) = state.handle(&event) {
                web_sys::console::error_1(&error);
            }
        });
        listen_for_element(root, target, name, capture, listener)?;
    }
    Ok(())
}
