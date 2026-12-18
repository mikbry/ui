//! Contained, manual DOM projection of the headless Carousel (#583).
//!
//! Keep the returned owner alive while mounted. Dropping it removes listeners
//! and detaches its region. Slides must be distinct, host-owned elements; only
//! the selected slide is attached, excluding other slides from tab order and
//! accessibility. No timers, gestures, animation or shared-tree integration.
use std::{cell::RefCell, rc::Rc};

use crate::deferred::Deferred;
use mikui_core::headless::{Carousel, CarouselOrientation, Focusable, HeadlessComponent};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Document, Element, Event, EventTarget, HtmlElement, KeyboardEvent};

struct Projection {
    carousel: Carousel,
    root: HtmlElement,
    navigation: HtmlElement,
    viewport: Element,
    previous: Element,
    next: Element,
    slides: Vec<Element>,
}

impl Projection {
    fn sync(&mut self) -> Result<(), JsValue> {
        self.previous.set_attribute(
            "aria-disabled",
            &(!self.carousel.can_previous()).to_string(),
        )?;
        self.next
            .set_attribute("aria-disabled", &(!self.carousel.can_next()).to_string())?;
        self.navigation
            .set_attribute("aria-disabled", &self.carousel.is_disabled().to_string())?;
        let selected = self.carousel.selected().map(|i| &self.slides[i]);
        let current = self.viewport.first_element_child();
        if current.as_ref() != selected {
            // Return focus before detaching a slide containing the active element.
            if self
                .root
                .owner_document()
                .and_then(|d| d.active_element())
                .is_some_and(|active| self.viewport.contains(Some(&active)))
            {
                self.carousel.focus();
                self.navigation.focus()?;
            }
            self.viewport.set_text_content(None);
            if let Some(slide) = selected {
                self.viewport.append_child(slide)?;
            }
        }
        Ok(())
    }
}

type Listener = (EventTarget, &'static str, Closure<dyn FnMut(Event)>);

/// An owned DOM region backed by an existing headless [`Carousel`].
///
/// Previous/next use `aria-disabled` and remain in tab order at boundaries,
/// preserving focus after activation. The headless model blocks unavailable
/// actions. Arrow/Home/End handling belongs only to the navigation surface;
/// descendant inputs, links and buttons retain native keyboard behavior.
/// Modified keys and Tab are always browser-owned. Orientation is conveyed by
/// navigation instructions and `data-orientation` (groups have no ARIA
/// orientation attribute). The constructor takes a plain-text region name;
/// control labels, slide positions and instructions currently use English.
pub struct WebCarousel {
    projection: Rc<RefCell<Projection>>,
    listeners: Vec<Listener>,
    // The change callback is delivered only after the projection borrow is
    // released, so it can read this owner back (#1181).
    notify: Rc<Deferred<Option<usize>>>,
}

impl WebCarousel {
    /// Normalize the supplied model's slide count to `slides.len()`, retaining
    /// selection, orientation, looping, disabled state and change callback.
    /// `label` names the carousel without repeating its role description.
    pub fn new(
        document: &Document,
        label: &str,
        mut carousel: Carousel,
        slides: Vec<Element>,
    ) -> Result<Self, JsValue> {
        carousel.set_slide_count(slides.len());
        carousel.blur();
        // Installed after `set_slide_count`, which may notify during construction.
        let user = carousel
            .replace_on_change(None)
            .map(Rc::<dyn Fn(Option<usize>)>::from);
        let (notify, push) = Deferred::new(user);
        carousel.replace_on_change(Some(Box::new(push)));
        let root: HtmlElement = document.create_element("section")?.dyn_into()?;
        root.set_attribute("role", "region")?;
        root.set_attribute("aria-roledescription", "carousel")?;
        root.set_attribute("aria-label", label)?;
        root.set_class_name("mikui-carousel");
        let vertical = carousel.state().orientation == CarouselOrientation::Vertical;
        root.set_attribute(
            "data-orientation",
            if vertical { "vertical" } else { "horizontal" },
        )?;
        let navigation: HtmlElement = document.create_element("div")?.dyn_into()?;
        navigation.set_attribute("role", "group")?;
        navigation.set_attribute("tabindex", "0")?;
        navigation.set_attribute(
            "aria-label",
            if vertical {
                "Slide navigation: use Up and Down arrows, Home or End"
            } else {
                "Slide navigation: use Left and Right arrows, Home or End"
            },
        )?;
        navigation.set_class_name("mikui-carousel-navigation");
        let previous = document.create_element("button")?;
        previous.set_attribute("type", "button")?;
        previous.set_text_content(Some("Previous slide"));
        let next = document.create_element("button")?;
        next.set_attribute("type", "button")?;
        next.set_text_content(Some("Next slide"));
        let viewport = document.create_element("div")?;
        viewport.set_class_name("mikui-carousel-viewport");
        viewport.set_attribute("aria-live", "polite")?;
        viewport.set_attribute("aria-atomic", "true")?;
        for (i, slide) in slides.iter().enumerate() {
            slide.set_attribute("role", "group")?;
            slide.set_attribute("aria-roledescription", "slide")?;
            slide.set_attribute("aria-label", &format!("{} of {}", i + 1, slides.len()))?;
            // Host elements are transferred into this projection, including any
            // pre-existing mount. Inactive slides must not stay elsewhere in DOM.
            slide.remove();
        }
        navigation.append_child(&previous)?;
        navigation.append_child(&next)?;
        root.append_child(&navigation)?;
        root.append_child(&viewport)?;
        let projection = Rc::new(RefCell::new(Projection {
            carousel,
            root,
            navigation,
            viewport,
            previous,
            next,
            slides,
        }));
        projection.borrow_mut().sync()?;
        let mut owner = Self {
            projection,
            listeners: Vec::new(),
            notify,
        };
        for (name, action) in [("focus", 0), ("blur", 1), ("keydown", 2)] {
            let target: EventTarget = owner.projection.borrow().navigation.clone().into();
            owner.listen(target, name, move |p, event| match action {
                0 => p.carousel.focus(),
                1 => p.carousel.blur(),
                _ => {
                    if event.target() != event.current_target() {
                        return;
                    }
                    let Some(key) = event.dyn_ref::<KeyboardEvent>() else {
                        return;
                    };
                    if key.alt_key() || key.ctrl_key() || key.meta_key() || key.shift_key() {
                        return;
                    }
                    if p.carousel.navigation_key(&key.key()) {
                        event.prevent_default();
                    }
                }
            })?;
        }
        for forward in [false, true] {
            let target: EventTarget = {
                let p = owner.projection.borrow();
                if forward {
                    p.next.clone().into()
                } else {
                    p.previous.clone().into()
                }
            };
            owner.listen(target, "click", move |p, _| {
                if forward {
                    p.carousel.next();
                } else {
                    p.carousel.previous();
                }
            })?;
        }
        Ok(owner)
    }

    fn listen(
        &mut self,
        target: EventTarget,
        name: &'static str,
        action: impl Fn(&mut Projection, &Event) + 'static,
    ) -> Result<(), JsValue> {
        let weak = Rc::downgrade(&self.projection);
        let notify = self.notify.clone();
        let callback = Closure::wrap(Box::new(move |event: Event| {
            if let Some(projection) = weak.upgrade() {
                // Focus recovery during sync can synchronously dispatch focus/blur.
                // The model has already been focused in that case.
                let Ok(mut p) = projection.try_borrow_mut() else {
                    return;
                };
                action(&mut p, &event);
                if let Err(error) = p.sync() {
                    web_sys::console::error_1(&error);
                }
                drop(p);
                notify.flush();
            }
        }) as Box<dyn FnMut(Event)>);
        target.add_event_listener_with_callback(name, callback.as_ref().unchecked_ref())?;
        self.listeners.push((target, name, callback));
        Ok(())
    }

    pub fn element(&self) -> HtmlElement {
        self.projection.borrow().root.clone()
    }
    pub fn selected(&self) -> Option<usize> {
        self.projection.borrow().carousel.selected()
    }
    /// Selection initiated by a host returns focus to navigation if it would
    /// otherwise detach a focused descendant. Control activation retains focus.
    pub fn select(&self, index: usize) -> Result<(), JsValue> {
        let mut p = self.projection.borrow_mut();
        p.carousel.select(index);
        let synced = p.sync();
        drop(p);
        self.notify.flush();
        synced
    }
    pub fn set_disabled(&self, disabled: bool) -> Result<(), JsValue> {
        let mut p = self.projection.borrow_mut();
        p.carousel.set_disabled(disabled);
        p.sync()
    }
}

impl Drop for WebCarousel {
    fn drop(&mut self) {
        for (target, name, callback) in &self.listeners {
            let _ =
                target.remove_event_listener_with_callback(name, callback.as_ref().unchecked_ref());
        }
        self.projection.borrow().root.remove();
    }
}
