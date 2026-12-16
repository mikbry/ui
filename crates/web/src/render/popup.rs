//! One dismissal decision per dispatch, shared across independent render roots.
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

use js_sys::{Object, WeakMap};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Document, Element, Event, PointerEvent};

use super::windowed::AttachedListener;
use crate::dialog::{modal_in_path, popup_modal};

thread_local! {
    static LAYERS: RefCell<Vec<Weak<Layer>>> = const { RefCell::new(Vec::new()) };
}

struct Layer {
    document: Document,
    open: RefCell<Vec<(Element, JsValue)>>,
    dispatch: WeakMap,
    press: RefCell<Option<JsValue>>,
    listeners: RefCell<Vec<AttachedListener>>,
}

impl Layer {
    fn for_document(document: &Document) -> Result<Rc<Self>, JsValue> {
        let existing = LAYERS.with_borrow_mut(|layers| {
            layers.retain(|layer| layer.strong_count() > 0);
            layers
                .iter()
                .filter_map(Weak::upgrade)
                .find(|layer| layer.document == *document)
        });
        if let Some(layer) = existing {
            return Ok(layer);
        }
        let window = document
            .default_view()
            .ok_or_else(|| JsValue::from_str("missing window"))?;
        let layer = Rc::new(Self {
            document: document.clone(),
            open: RefCell::default(),
            dispatch: WeakMap::new(),
            press: RefCell::default(),
            listeners: RefCell::default(),
        });
        for name in [
            "pointerdown",
            "focusin",
            "click",
            "pointercancel",
            "keydown",
        ] {
            let weak = Rc::downgrade(&layer);
            let listener = Closure::<dyn Fn(Event)>::new(move |event: Event| {
                if let Some(layer) = weak.upgrade() {
                    layer.snapshot(&event);
                }
            });
            layer
                .listeners
                .borrow_mut()
                .push(AttachedListener::capture(&window, name, listener)?);
        }
        LAYERS.with_borrow_mut(|layers| layers.push(Rc::downgrade(&layer)));
        Ok(layer)
    }

    fn top(&self, event: &Event) -> Option<JsValue> {
        if self.open.borrow().is_empty() {
            return None;
        }
        let modal = modal_in_path(event);
        self.open
            .borrow()
            .iter()
            .rev()
            .find(|(popup, _)| popup.is_connected() && popup_modal(popup) == modal)
            .map(|(_, token)| token.clone())
    }

    // Window capture precedes every document listener. Closing, replacing or
    // reopening a popup during dispatch must never transfer the same press.
    fn snapshot(&self, event: &Event) {
        let owner = match event.type_().as_str() {
            "pointerdown" => {
                let top = self.top(event);
                if event.is_trusted()
                    && event
                        .dyn_ref::<PointerEvent>()
                        .is_some_and(|p| p.is_primary() && p.button() == 0)
                {
                    self.press.replace(top.clone());
                }
                top
            }
            // Native focus movement and a parent trigger's click can follow
            // dismissal before the next press. Leave outside actions intact.
            "focusin" => self.press.borrow().clone().or_else(|| self.top(event)),
            "click" if event.is_trusted() => self.press.take().or_else(|| self.top(event)),
            "click" => return,
            _ => {
                self.press.take();
                return;
            }
        };
        self.dispatch
            .set(event.unchecked_ref(), &owner.unwrap_or(JsValue::NULL));
    }
}

pub(super) struct PopupOwner {
    layer: Rc<Layer>,
    token: RefCell<Option<JsValue>>,
}

impl PopupOwner {
    pub(super) fn new(document: &Document) -> Result<Self, JsValue> {
        Ok(Self {
            layer: Layer::for_document(document)?,
            token: RefCell::default(),
        })
    }

    pub(super) fn open(&self, popup: &Element) {
        // Filtering a list or updating its selection is not a new opening.
        if self.token.borrow().is_none() {
            let token = JsValue::from(Object::new());
            self.layer
                .open
                .borrow_mut()
                .push((popup.clone(), token.clone()));
            self.token.replace(Some(token));
        }
    }

    pub(super) fn close(&self) {
        if let Some(token) = self.token.take() {
            self.layer.open.borrow_mut().retain(|(_, id)| *id != token);
        }
    }

    pub(super) fn owns(&self, event: &Event) -> bool {
        let owner = self.layer.dispatch.get(event.unchecked_ref());
        self.token
            .borrow()
            .as_ref()
            .is_some_and(|token| owner == *token)
    }
}

impl Drop for PopupOwner {
    fn drop(&mut self) {
        self.close();
    }
}
