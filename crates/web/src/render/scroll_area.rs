//! A framed Scroll Area in the DOM: a root, a viewport the browser scrolls,
//! and drawn bars. `Frameless` areas are one element and are not handled here.

use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Document, Element, HtmlElement};

use super::shadow_including_contains;

const ROOT: &str = "scroll-area-framed";
const VIEWPORT: &str = "scroll-area-viewport";

/// The element that holds a node's children.
pub(crate) fn children_holder(element: &Element) -> Element {
    element
        .first_element_child()
        .filter(|child| {
            element.class_list().contains(ROOT) && child.class_list().contains(VIEWPORT)
        })
        .unwrap_or_else(|| element.clone())
}

/// The viewport is a framed area's Tab stop, not its root.
pub(super) fn move_tab_stop(element: &Element) -> Result<(), JsValue> {
    if element.class_list().contains(ROOT) {
        if let Some(index) = element.get_attribute("tabindex") {
            children_holder(element).set_attribute("tabindex", &index)?;
            element.remove_attribute("tabindex")?;
        }
    }
    Ok(())
}

/// Splits a caller's class into the root's and the viewport's: what lays out
/// children or acts on the scrolling box goes to the viewport.
pub(super) fn split_classes(class: &str) -> (String, String) {
    let reveals = class.split_whitespace().any(|t| parts(t).1 == "hidden");
    let (mut root, mut viewport) = (Vec::new(), Vec::new());
    for token in class.split_whitespace() {
        let (variant, utility) = parts(token);
        // An inline display also sets how the root sits among its siblings.
        let inline = matches!(utility, "inline-flex" | "inline-grid" | "inline-block");
        let display = matches!(utility, "flex" | "grid" | "block" | "flow-root");
        if inline {
            root.push(format!("{variant}inline-flex"));
            viewport.push(token.to_owned());
        } else if display || lays_out_children(variant, utility) {
            // The root must stay a flex column, also when a variant shows it.
            if display && reveals {
                root.push(format!("{variant}flex"));
            }
            viewport.push(token.to_owned());
        } else {
            root.push(token.to_owned());
        }
    }
    (root.join(" "), viewport.join(" "))
}

/// `md:!p-4` is the variant `md:` and the utility `p-4`.
fn parts(token: &str) -> (&str, &str) {
    let mut depth = 0i32;
    let mut at = 0;
    for (index, c) in token.char_indices() {
        match c {
            '[' | '(' => depth += 1,
            ']' | ')' => depth -= 1,
            ':' if depth == 0 => at = index + 1,
            _ => {}
        }
    }
    let utility = token[at..].trim_matches('!').trim_start_matches('-');
    (&token[..at], utility)
}

fn lays_out_children(variant: &str, utility: &str) -> bool {
    const PREFIXES: [&str; 29] = [
        "flex-col",
        "flex-row",
        "flex-wrap",
        "flex-nowrap",
        "grid-",
        "gap-",
        "space-",
        "items-",
        "justify-",
        "content-",
        "place-content-",
        "place-items-",
        "auto-cols-",
        "auto-rows-",
        "divide-",
        "p-",
        "px-",
        "py-",
        "pt-",
        "pr-",
        "pb-",
        "pl-",
        "ps-",
        "pe-",
        "overscroll-",
        "scroll-p",
        "scroll-smooth",
        "scroll-auto",
        "snap-",
    ];
    // A variant that selects children: `*:`, `[&>p]:`, `[&_a]:`.
    let children = variant.contains('*') || variant.contains("[&>") || variant.contains("[&_");
    // These place the area or an item, not its children.
    let own = utility.starts_with("justify-self-")
        || utility.starts_with("content-[")
        || matches!(utility, "snap-start" | "snap-end" | "snap-center");
    children || (!own && PREFIXES.iter().any(|prefix| utility.starts_with(prefix)))
}

/// Writes a class change of a live area to its two elements. Returns `false`
/// for an element that is not a framed area.
pub(super) fn change_class(element: &Element, previous: &str, next: &str) -> Result<bool, JsValue> {
    if !element.class_list().contains(ROOT) {
        return Ok(false);
    }
    let (old_root, old_viewport) = split_classes(previous);
    let (new_root, new_viewport) = split_classes(next);
    for (element, old, new) in [
        (element.clone(), old_root, new_root),
        (children_holder(element), old_viewport, new_viewport),
    ] {
        let classes = element.class_list();
        for class in old.split_whitespace() {
            if !new.split_whitespace().any(|token| token == class) {
                classes.remove_1(class)?;
            }
        }
        for class in new.split_whitespace() {
            classes.add_1(class)?;
        }
    }
    Ok(true)
}

/// Gives `root` its classes and its viewport.
pub(super) fn build(root: &Element, class: &str, document: &Document) -> Result<Element, JsValue> {
    let (own, inner) = split_classes(class);
    root.set_class_name(format!("scroll-area {ROOT} {own}").trim_end());
    root.set_attribute("data-slot", "scroll-area")?;
    let viewport = document.create_element("div")?;
    viewport.set_class_name(format!("{VIEWPORT} {inner}").trim_end());
    viewport.set_attribute("data-slot", "scroll-area-viewport")?;
    root.append_child(&viewport)?;
    Ok(viewport)
}

/// Thumb start and length on a track `bar` long. The offset is from the
/// inline start or the top.
fn thumb(bar: f64, viewport: f64, content: f64, offset: f64) -> (f64, f64) {
    let length = (bar.min(viewport - 2.) * viewport / content).max(16.);
    let ratio = (offset / (content - viewport)).clamp(0., 1.);
    (1. + (bar - length - 2.) * ratio, length)
}

#[derive(Clone)]
struct Bar {
    track: HtmlElement,
    thumb: HtmlElement,
}

impl Bar {
    fn build(root: &Element, orientation: &str, document: &Document) -> Result<Self, JsValue> {
        let element = |slot: &str| -> Result<HtmlElement, JsValue> {
            let element = document.create_element("div")?;
            element.set_class_name(slot);
            element.set_attribute("data-slot", slot)?;
            Ok(element.unchecked_into())
        };
        let track = element("scroll-area-scrollbar")?;
        track.set_attribute("data-orientation", orientation)?;
        track.set_attribute("aria-hidden", "true")?;
        track.style().set_property("display", "none")?;
        let thumb = element("scroll-area-thumb")?;
        track.append_child(&thumb)?;
        root.append_child(&track)?;
        Ok(Self { track, thumb })
    }

    fn show(&self, shown: bool) {
        let display = if shown { "" } else { "none" };
        let _ = self.track.style().set_property("display", display);
    }
}

fn update(viewport: &Element, vertical: &Bar, horizontal: Option<&Bar>) {
    let height = f64::from(viewport.client_height());
    let width = f64::from(viewport.client_width());
    let content_height = f64::from(viewport.scroll_height());
    let content_width = f64::from(viewport.scroll_width());
    let down = content_height - height > 0.5;
    let across = horizontal.is_some() && content_width - width > 0.5;
    vertical.show(down);
    if down {
        let (start, length) = thumb(height, height, content_height, viewport.scroll_top().into());
        let style = vertical.thumb.style();
        let _ = style.set_property("top", &format!("{start}px"));
        let _ = style.set_property("height", &format!("{length}px"));
    }
    let Some(horizontal) = horizontal else {
        return;
    };
    horizontal.show(across);
    if across {
        // Only this track stops short of the corner.
        let corner = if down { 10. } else { 0. };
        let _ = horizontal
            .track
            .style()
            .set_property("inset-inline-end", &format!("{corner}px"));
        // `scrollLeft` runs negative right to left.
        let offset = f64::from(viewport.scroll_left()).abs();
        let (start, length) = thumb(width - corner, width, content_width, offset);
        let style = horizontal.thumb.style();
        let _ = style.set_property("inset-inline-start", &format!("{start}px"));
        let _ = style.set_property("width", &format!("{length}px"));
    }
}

struct Subscription {
    root: Element,
    viewport: Element,
    resize: web_sys::ResizeObserver,
    mutation: web_sys::MutationObserver,
    listener: Closure<dyn FnMut(web_sys::Event)>,
    _on_resize: Closure<dyn FnMut(js_sys::Array, web_sys::ResizeObserver)>,
    _on_mutation: Closure<dyn FnMut(js_sys::Array, web_sys::MutationObserver)>,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.resize.disconnect();
        self.mutation.disconnect();
        for event in ["scroll", "load"] {
            let _ = self.viewport.remove_event_listener_with_callback_and_bool(
                event,
                self.listener.as_ref().unchecked_ref(),
                true,
            );
        }
    }
}

thread_local! {
    static SUBSCRIPTIONS: RefCell<Vec<Subscription>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn dispose(root: &Element) {
    // Drop outside the borrow: a destructor may dispose another area.
    let disposed: Vec<_> = SUBSCRIPTIONS.with_borrow_mut(|subscriptions| {
        subscriptions
            .extract_if(.., |s| shadow_including_contains(root, &s.root))
            .collect()
    });
    drop(disposed);
}

fn observe_sizes(resize: &web_sys::ResizeObserver, viewport: &Element) {
    resize.disconnect();
    resize.observe(viewport);
    for child in super::element_children(viewport) {
        resize.observe(&child);
    }
}

/// Adds the bars and keeps them in step with the viewport and its content.
pub(super) fn observe(
    root: &Element,
    viewport: &Element,
    horizontal_scrollbar: bool,
    document: &Document,
) -> Result<(), JsValue> {
    let vertical = Bar::build(root, "vertical", document)?;
    let horizontal = horizontal_scrollbar
        .then(|| Bar::build(root, "horizontal", document))
        .transpose()?;
    let refresh: Rc<dyn Fn()> = Rc::new({
        let viewport = viewport.clone();
        move || update(&viewport, &vertical, horizontal.as_ref())
    });
    let listener = Closure::<dyn FnMut(web_sys::Event)>::new({
        let refresh = Rc::clone(&refresh);
        move |_| refresh()
    });
    let on_resize = Closure::<dyn FnMut(js_sys::Array, web_sys::ResizeObserver)>::new({
        let refresh = Rc::clone(&refresh);
        let root = root.clone();
        let mut was_connected = false;
        move |_, _| {
            if root.is_connected() {
                was_connected = true;
                refresh();
            } else if was_connected {
                dispose(&root);
            }
        }
    });
    let resize = web_sys::ResizeObserver::new(on_resize.as_ref().unchecked_ref())?;
    let on_mutation = Closure::<dyn FnMut(js_sys::Array, web_sys::MutationObserver)>::new({
        let refresh = Rc::clone(&refresh);
        let viewport = viewport.clone();
        let resize = resize.clone();
        move |records: js_sys::Array, _| {
            let children_changed = records.iter().any(|record| {
                let record: web_sys::MutationRecord = record.unchecked_into();
                record.type_() == "childList"
                    && record
                        .target()
                        .is_some_and(|target| viewport.is_same_node(Some(&target)))
            });
            if children_changed {
                observe_sizes(&resize, &viewport);
            }
            refresh();
        }
    });
    let mutation = web_sys::MutationObserver::new(on_mutation.as_ref().unchecked_ref())?;
    // Text or a positioned box can overflow without any box changing size.
    let options = web_sys::MutationObserverInit::new();
    options.set_child_list(true);
    options.set_subtree(true);
    options.set_character_data(true);
    options.set_attributes(true);
    mutation.observe_with_options(viewport, &options)?;
    // `scroll` and `load` do not bubble; capture also sees a child's `load`.
    for event in ["scroll", "load"] {
        viewport.add_event_listener_with_callback_and_bool(
            event,
            listener.as_ref().unchecked_ref(),
            true,
        )?;
    }
    observe_sizes(&resize, viewport);
    SUBSCRIPTIONS.with_borrow_mut(|subscriptions| {
        subscriptions.push(Subscription {
            root: root.clone(),
            viewport: viewport.clone(),
            resize,
            mutation,
            listener,
            _on_resize: on_resize,
            _on_mutation: on_mutation,
        });
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{split_classes, thumb};

    fn near(actual: (f64, f64), place: f64, length: f64) {
        assert!(
            (actual.0 - place).abs() < 0.1 && (actual.1 - length).abs() < 0.1,
            "{actual:?} is not ({place}, {length})"
        );
    }

    // Places are inside the track.
    #[test]
    fn the_thumb_matches_the_measured_reference() {
        // Demo: 286 tall, content 1912.
        near(thumb(286., 286., 1912., 0.), 1., 42.5);
        near(thumb(286., 286., 1912., 100.), 15.9, 42.5);
        near(thumb(286., 286., 1912., 1626.), 242.5, 42.5);
        // Horizontal: 382 wide, content 964.
        near(thumb(382., 382., 964., 0.), 1., 150.6);
        near(thumb(382., 382., 964., 582.), 230.4, 150.6);
        // Both bars: 190x286, content 500x600.
        near(thumb(286., 286., 600., 314.), 149.6, 135.4);
        near(thumb(180., 190., 500., 0.), 1., 68.4);
        near(thumb(180., 190., 500., 310.), 110.6, 68.4);
        // The shortest thumb.
        near(thumb(286., 286., 20000., 19714.), 269., 16.);
    }

    #[test]
    fn layout_tokens_go_to_the_viewport() {
        let (root, viewport) = split_classes(
            "h-72 w-48 shrink-0 rounded-md border flex-1 self-end justify-self-end \
             pointer-events-none overflow-hidden text-sm snap-start flex flex-col gap-4 \
             md:p-4 rtl:items-end !px-2 [&>p]:mt-2 *:border-b snap-x scroll-p-2 justify-center",
        );
        assert_eq!(
            root,
            "h-72 w-48 shrink-0 rounded-md border flex-1 self-end justify-self-end \
             pointer-events-none overflow-hidden text-sm snap-start"
        );
        assert_eq!(
            viewport,
            "flex flex-col gap-4 md:p-4 rtl:items-end !px-2 [&>p]:mt-2 *:border-b snap-x \
             scroll-p-2 justify-center"
        );
    }

    #[test]
    fn a_variant_that_shows_a_hidden_area_reaches_the_root() {
        assert_eq!(
            split_classes("hidden md:flex md:flex-row"),
            ("hidden md:flex".into(), "md:flex md:flex-row".into())
        );
        assert_eq!(
            split_classes("hidden lg:grid"),
            ("hidden lg:flex".into(), "lg:grid".into())
        );
        assert_eq!(
            split_classes("inline-flex"),
            ("inline-flex".into(), "inline-flex".into())
        );
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
mod browser_tests {
    use super::{build, change_class, children_holder};
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    fn a_later_class_splits_again() {
        let document = crate::utils::document();
        let root = document.create_element("div").unwrap();
        build(&root, "h-72 p-4", &document).unwrap();
        assert!(change_class(&root, "h-72 p-4", "h-48 gap-2").unwrap());
        assert_eq!(root.class_name(), "scroll-area scroll-area-framed h-48");
        assert_eq!(
            children_holder(&root).class_name(),
            "scroll-area-viewport gap-2"
        );
        let plain = document.create_element("div").unwrap();
        assert!(!change_class(&plain, "", "p-4").unwrap());
        assert_eq!(children_holder(&plain), plain);
    }
}
