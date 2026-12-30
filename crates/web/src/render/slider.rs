//! The elements of a Slider. A thumb is a div with a visually hidden range
//! input in it, which has the name, the value and the focus.
use mikui_core::components::slider::{self, SliderPart};
use mikui_runtime::{view_geometry::Along, AppTree, NodeId};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Document, Element, HtmlElement, HtmlInputElement, Node, ShadowRoot};

use super::windowed::{keep_listener, on_row_dispose};
pub(super) use mikui_core::components::slider::part;

/// The reference's hidden input, over its thumb instead of fixed to the page.
const HIDDEN: &str = "position:absolute;top:0;left:0;width:100%;height:100%;margin:-1px;\
    padding:0;border:0;overflow:hidden;white-space:nowrap;clip-path:inset(50%);pointer-events:none";

const FALLBACK_STYLE_ID: &str = "mikui-slider-fallback-style";

/// The generated Slider rules of `styles.css`, in a layer of their own. A test
/// below holds the two together.
const FALLBACK_CSS: &str = include_str!("slider_fallback.css");

/// What the page's utility classes and the rest of `styles.css` add: a slider
/// in a flex row has no width without its `w-full`, and reduced motion.
const FALLBACK_EXTRAS: &str = "@layer mikui-slider-fallback{\
    :where([data-mikui-root] :is(.slider-root,.slider-control).w-full){width:100%}\
    :where(:root[data-mikui-reduced-motion] [data-mikui-root] .slider-thumb){transition-property:none}}";

/// Draw sliders on a page that does not load the opt-in stylesheet. The rules
/// are in a layer, and that layer is the document's first, so the stylesheet
/// and any rule of the page win; see `ensure_transformable_box`.
pub(super) fn ensure_fallback_stylesheet(document: &Document) -> Result<(), JsValue> {
    if document.get_element_by_id(FALLBACK_STYLE_ID).is_some() {
        return Ok(());
    }
    let head = document
        .head()
        .ok_or_else(|| JsValue::from_str("document has no <head> for the slider's styles"))?;
    let style = document.create_element("style")?;
    style.set_id(FALLBACK_STYLE_ID);
    style.set_text_content(Some(&format!("{FALLBACK_CSS}{FALLBACK_EXTRAS}")));
    head.insert_before(&style, head.first_child().as_ref())?;
    Ok(())
}

/// Reduced motion inside a shadow root, where no rule sees the page's `:root`.
const FALLBACK_SHADOW_EXTRAS: &str = "@layer mikui-slider-fallback{\
    @media (prefers-reduced-motion:reduce){\
    :where([data-mikui-root] .slider-thumb){transition-property:none}}}";

/// The fallback for a shadow root, which no stylesheet of the document
/// reaches: as its first child, so that the layer is the first there too.
/// Returns whether the rules were added now.
fn ensure_shadow_fallback(shadow: &ShadowRoot) -> Result<bool, JsValue> {
    if shadow.get_element_by_id(FALLBACK_STYLE_ID).is_some() {
        return Ok(false);
    }
    let Some(document) = shadow.owner_document() else {
        return Ok(false);
    };
    let style = document.create_element("style")?;
    style.set_id(FALLBACK_STYLE_ID);
    style.set_text_content(Some(&format!(
        "{FALLBACK_CSS}{FALLBACK_EXTRAS}{FALLBACK_SHADOW_EXTRAS}"
    )));
    shadow.insert_before(&style, shadow.first_child().as_ref())?;
    Ok(true)
}

/// Bring the fallback along when a host puts the slider into a shadow root,
/// at once or later: elements are made before they have a place.
///
/// The thumb has its size inline, so it has one in any layout, and the
/// fallback's border takes 2px of its content box: the observer reports each
/// arrival in a root without the rules, before the browser paints it.
pub(super) fn follow_into_shadow_roots(control: &Element) -> Result<(), JsValue> {
    let Some(thumb) = control.query_selector(":scope > .slider-thumb")? else {
        return Ok(());
    };
    // Held as long as the slider is mounted.
    let mounted = Rc::new(());
    let alive = Rc::downgrade(&mounted);
    let watched = thumb.clone();
    let mut last: Option<Node> = None;
    let arrived = Closure::<dyn FnMut(js_sys::Array, web_sys::ResizeObserver)>::new(
        move |_, observer: web_sys::ResizeObserver| {
            let root = watched.get_root_node();
            if super::shadow_host(&root).is_none() {
                last = None;
                return;
            }
            // Unchecked: the root can be of another window.
            let added = ensure_shadow_fallback(root.unchecked_ref()).unwrap_or_else(|error| {
                web_sys::console::error_1(&error);
                false
            });
            let moved = last.as_ref() != Some(&root);
            last = Some(root);
            if !(added || moved) {
                return;
            }
            // The rules change the size observed here, which the browser would
            // report as an error of the page: look again in the next frame.
            observer.unobserve(&watched);
            let (alive, watched) = (alive.clone(), watched.clone());
            let again = Closure::once_into_js(move || {
                if alive.upgrade().is_some() {
                    observer.observe(&watched);
                }
            });
            let _ = crate::utils::window().request_animation_frame(again.unchecked_ref());
        },
    );
    let Ok(observer) = web_sys::ResizeObserver::new(arrived.as_ref().unchecked_ref()) else {
        return Ok(());
    };
    observer.observe(&thumb);
    on_row_dispose(move || observer.disconnect());
    keep_listener((arrived, mounted));
    Ok(())
}

/// Whether stylesheets alone draw this node, the opt-in one or the fallback:
/// the values the tree has for other renderers are not written inline, where
/// they would win over the rules for hover, press and focus.
pub(super) fn styled(tree: &AppTree, id: NodeId) -> bool {
    part(tree, id).is_some()
}

/// The input of a thumb's element.
pub(super) fn input_of(thumb: &Element) -> Option<HtmlInputElement> {
    thumb.first_element_child()?.dyn_into().ok()
}

pub(super) fn add_input(document: &Document, thumb: &Element) -> Result<(), JsValue> {
    let input = document.create_element("input")?;
    input.set_attribute("type", "range")?;
    input.set_attribute("step", "any")?;
    input.set_attribute("style", HIDDEN)?;
    thumb.append_child(&input)?;
    Ok(())
}

/// The limits, value and state of a thumb's input, from the tree.
pub(super) fn project_input(
    tree: &AppTree,
    thumb: NodeId,
    input: &HtmlInputElement,
) -> Result<(), JsValue> {
    let Some(found) = slider::read(tree, thumb) else {
        return Ok(());
    };
    let Some(index) = found.thumbs.iter().position(|&id| id == thumb) else {
        return Ok(());
    };
    // The limits first: the browser holds a value inside them.
    input.set_attribute("min", &found.min.to_string())?;
    input.set_attribute("max", &found.max.to_string())?;
    let value = found.values[index].to_string();
    // The attribute too, so that a form's reset keeps the value.
    input.set_attribute("value", &value)?;
    input.set_value(&value);
    input.set_disabled(found.disabled);
    Ok(())
}

/// Place an [`Along`] child in its parent.
pub(super) fn place(element: &Element, along: &Along, on_top: bool) -> Result<(), JsValue> {
    let style = element.unchecked_ref::<HtmlElement>().style();
    let (start, length) = along.css();
    let across = format!("{}px", along.across);
    let center = format!("calc(50% - {}px)", along.across / 2.);
    let [from, size, side, breadth] = if along.vertical {
        ["bottom", "height", "left", "width"]
    } else {
        ["inset-inline-start", "width", "top", "height"]
    };
    // The other axis's, after the orientation changed.
    for name in if along.vertical {
        ["inset-inline-start", "top"]
    } else {
        ["bottom", "left"]
    } {
        style.remove_property(name)?;
    }
    style.set_property("position", "absolute")?;
    style.set_property(from, &start)?;
    style.set_property(size, &length)?;
    style.set_property(side, &center)?;
    style.set_property(breadth, &across)?;
    if on_top {
        style.set_property("z-index", "1")?;
    } else {
        style.remove_property("z-index")?;
    }
    Ok(())
}

/// The id of the thumb whose input is `target`, inside `control`'s element.
pub(super) fn thumb_at(
    tree: &AppTree,
    control: NodeId,
    element: &Element,
    target: &Element,
) -> Option<NodeId> {
    let thumb = target.parent_element()?;
    let children = element.children();
    let index = (0..children.length()).find(|&i| children.item(i).as_ref() == Some(&thumb))?;
    let id = *tree.get(control)?.children.get(index as usize)?;
    (part(tree, id) == Some(SliderPart::Thumb)).then_some(id)
}

/// Bring a mounted slider's elements up to the tree: thumbs added or removed,
/// and the classes and places of all its parts.
pub(super) fn sync(
    tree: &AppTree,
    control: NodeId,
    element: &Element,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<(), JsValue> {
    let (Some(node), Some(document)) = (tree.get(control), element.owner_document()) else {
        return Ok(());
    };
    let children = element.children();
    let focused = document.active_element();
    let mut lost = false;
    while children.length() as usize > node.children.len() {
        let Some(last) = children.item(children.length() - 1) else {
            break;
        };
        lost |= focused.as_ref().is_some_and(|at| last.contains(Some(at)));
        last.remove();
    }
    for &id in node.children.iter().skip(children.length() as usize) {
        let thumb = crate::render::render_ordinary_child(tree, id, &document, owner)?;
        element.append_child(&thumb)?;
    }
    let apply = |id: NodeId, element: &Element| -> Result<(), JsValue> {
        if let Some(node) = tree.get(id) {
            if element.class_name() != node.class.raw() {
                element.set_class_name(node.class.raw());
            }
        }
        super::view_geometry::project(tree, id, element)
    };
    if let Some(root) = element.parent_element().zip(node.parent) {
        apply(root.1, &root.0)?;
    }
    apply(control, element)?;
    for (index, &id) in node.children.iter().enumerate() {
        let Some(child) = children.item(index as u32) else {
            continue;
        };
        apply(id, &child)?;
        // The track's one child, the range.
        if let Some((&range, range_element)) = tree
            .get(id)
            .and_then(|track| track.children.first())
            .zip(child.first_element_child())
            .filter(|_| part(tree, id) == Some(SliderPart::Track))
        {
            apply(range, &range_element)?;
        }
    }
    // A removed thumb had the focus: the last one left takes it.
    if lost {
        if let Some(input) = element.last_element_child().and_then(|t| input_of(&t)) {
            let _ = input.focus();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_fallback_is_the_stylesheets_generated_block() {
        let end = "/* generated: slider, end */";
        let block = crate::DEFAULT_COMPONENT_CSS
            .split_once("/* generated: slider, start */")
            .and_then(|(_, rest)| rest.split_once(end))
            .map(|(rules, _)| format!("/* generated: slider, start */{rules}{end}"))
            .unwrap();
        assert_eq!(
            super::FALLBACK_CSS.trim_end(),
            block.replace("@layer mikui-defaults {", "@layer mikui-slider-fallback {"),
            "copy the generated block of styles.css to slider_fallback.css, in its own layer"
        );
    }
}
