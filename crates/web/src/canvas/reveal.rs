//! Brings what gets the keyboard focus into view through the page. The browser
//! scrolls: the page's own scrolling elements, a frame and `scroll-padding`
//! come with it.
//!
//! What scrolls is a probe over the control and its ring, there for the one
//! call. It stands in a box of no size beside the canvas that is positioned, so
//! that it moves with a scrolling element that is not. Scroll margins on the
//! canvas would not do: the browser leaves them behind after the first
//! scrolling element.

use super::{keyboard_focus_rect, CanvasApp, CanvasHandle};
use mikui_graphics::{Point, Rect, Size};
use mikui_runtime::NodeId;
use std::cell::RefCell;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{HtmlCanvasElement, HtmlElement, ScrollIntoViewOptions, ScrollLogicalPosition};

/// What the next update is to bring into view. A press moves nothing: the
/// page would leave from under the pointer. Nor does a scroll of the page,
/// which may move the focus by itself.
#[derive(Default)]
pub(super) struct PageReveal {
    /// Whether the last input was the pointer's, or a scroll.
    by_pointer: bool,
    /// The native element of a control that was pressed, whose focus follows.
    pressed: Option<NodeId>,
    pending: Option<NodeId>,
}

impl PageReveal {
    /// The pointer pressed, moved or turned its wheel, or the page scrolled.
    pub(super) fn pointer(&mut self) {
        self.by_pointer = true;
    }

    /// The pointer pressed the native element of `node`.
    pub(super) fn press(&mut self, node: NodeId) {
        self.pressed = Some(node);
        self.by_pointer = true;
    }

    /// The press on `node` gives no focus any more.
    pub(super) fn release(&mut self, node: NodeId) {
        self.pressed = self.pressed.filter(|&pressed| pressed != node);
    }

    /// A key, or focus that no press gave.
    pub(super) fn keyboard(&mut self) {
        self.by_pointer = false;
    }

    /// The native element of `node` got the focus.
    pub(super) fn native_focus(&mut self, node: NodeId) {
        self.by_pointer = self.pressed.take() == Some(node);
    }

    /// `node` has the focus, or is the row that the keys are on.
    pub(super) fn request(&mut self, node: NodeId) {
        if !self.by_pointer {
            self.pending = Some(node);
        }
    }

    /// The focus was on `before` when an update began.
    pub(super) fn moved(&mut self, before: Option<NodeId>, after: Option<NodeId>) {
        if let Some(node) = after.filter(|_| before != after) {
            self.request(node);
        }
    }
}

/// `rect` with its ring, less what the canvas's own scroll areas cut off.
fn shown(rect: Rect, ring: f32, clips: impl IntoIterator<Item = Rect>) -> Rect {
    let ringed = rect.expand(ring);
    clips.into_iter().fold(ringed, |rect, clip| {
        let inside = rect.intersect(clip);
        if inside.size.width > 0. && inside.size.height > 0. {
            inside
        } else {
            rect
        }
    })
}

fn scroll_to(canvas: &HtmlCanvasElement, rect: Rect) {
    if let Err(error) = scroll_probe(canvas, rect) {
        web_sys::console::error_1(&error);
    }
}

fn scroll_probe(canvas: &HtmlCanvasElement, rect: Rect) -> Result<(), JsValue> {
    let (Some(document), Some(parent)) = (canvas.owner_document(), canvas.parent_node()) else {
        return Ok(());
    };
    let Some(window) = document.default_view() else {
        return Ok(());
    };
    let holder = document.create_element("div")?;
    holder.set_attribute("aria-hidden", "true")?;
    holder.set_attribute(
        "style",
        "position:relative;display:block;flex:none;align-self:flex-start;\
         width:0;height:0;margin:0;padding:0;border:0;pointer-events:none",
    )?;
    let probe = document.create_element("div")?.dyn_into::<HtmlElement>()?;
    holder.append_child(&probe)?;
    // What the canvas asks for around itself holds for what is in it.
    let margin = window
        .get_computed_style(canvas)?
        .map(|style| style.get_property_value("scroll-margin"))
        .transpose()?
        .unwrap_or_default();
    parent.insert_before(&holder, canvas.next_sibling().as_ref())?;
    // Measured with the box in place, which a gap around it can move.
    let at = canvas.get_bounding_client_rect();
    let origin = holder.get_bounding_client_rect();
    probe.style().set_css_text(&format!(
        "position:absolute;left:{}px;top:{}px;width:{}px;height:{}px;scroll-margin:{margin}",
        at.left() - origin.left() + f64::from(rect.origin.x),
        at.top() - origin.top() + f64::from(rect.origin.y),
        rect.size.width,
        rect.size.height,
    ));
    // The page's own `scroll-behavior` applies.
    let options = ScrollIntoViewOptions::new();
    options.set_block(ScrollLogicalPosition::Nearest);
    options.set_inline(ScrollLogicalPosition::Nearest);
    probe.scroll_into_view_with_scroll_into_view_options(&options);
    holder.remove();
    Ok(())
}

impl CanvasApp {
    /// Where `node` is in the frame that was drawn last.
    fn reveal_rect(&self, node: NodeId) -> Option<Rect> {
        // A modal panel follows the window: scrolling the page under it brings
        // nothing closer.
        let tree = self.core.tree();
        if self.overlay_modal_open()
            || !mikui_core::components::alert_dialog::open_trigger_ids(tree).is_empty()
        {
            return None;
        }
        let layout = self.layouts.iter().find(|layout| layout.node == node)?;
        let rect = keyboard_focus_rect(self.core.tree(), node, layout.rect, &self.theme)?;
        let clips = self
            .ancestor_scroll_areas(node)
            .into_iter()
            .map(|(area, outer)| {
                self.scroll_viewports
                    .get(&area)
                    .map_or(outer, |viewport| viewport.rect)
            });
        let (width, height) = self.logical_size;
        let canvas = Rect::new(Point::new(0., 0.), Size::new(width, height));
        let ring = mikui_style::button::FOCUS_WIDTH as f32;
        // A probe past the canvas would make the page scroll further.
        Some(shown(rect, ring, clips.chain([canvas])))
    }

    /// Carries out the request, once the frame that holds its node is drawn.
    pub(super) fn reveal_in_page(owner: &RefCell<Self>) {
        let Some((canvas, rect)) = owner.try_borrow_mut().ok().and_then(|mut app| {
            let node = app.reveal.pending.take()?;
            Some((app.canvas.clone(), app.reveal_rect(node)?))
        }) else {
            return;
        };
        // Scrolling runs listeners of the page, which find the app free.
        scroll_to(&canvas, rect);
    }
}

impl CanvasHandle {
    /// Test/debug box of the focused control in canvas CSS pixels, without
    /// its ring.
    #[doc(hidden)]
    pub fn debug_focused_rect(&self) -> Option<[f32; 4]> {
        let app = self.inner.borrow();
        let id = app.interaction.focused_node?;
        let layout = app.layouts.iter().find(|layout| layout.node == id)?;
        let rect = keyboard_focus_rect(app.core.tree(), id, layout.rect, &app.theme)?;
        Some([
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect::new(Point::new(x, y), Size::new(width, height))
    }

    #[wasm_bindgen_test]
    fn a_key_reveals_and_a_press_does_not() {
        let node = mikui_runtime::AppTree::new().root();
        let mut reveal = PageReveal::default();
        reveal.moved(None, Some(node));
        assert_eq!(reveal.pending.take(), Some(node));
        reveal.moved(Some(node), Some(node));
        reveal.moved(Some(node), None);
        assert_eq!(reveal.pending, None, "no new focus");
        reveal.pointer();
        reveal.moved(None, Some(node));
        reveal.request(node);
        assert_eq!(reveal.pending, None, "the pointer's focus");
        reveal.keyboard();
        reveal.request(node);
        assert_eq!(reveal.pending.take(), Some(node));
    }

    #[wasm_bindgen_test]
    fn the_focus_of_a_pressed_native_element_is_the_pointers() {
        let node = mikui_runtime::AppTree::new().root();
        let mut reveal = PageReveal::default();
        reveal.press(node);
        reveal.native_focus(node);
        reveal.request(node);
        assert_eq!(reveal.pending, None);
        // Only the focus that the press gave.
        reveal.native_focus(node);
        reveal.request(node);
        assert_eq!(reveal.pending.take(), Some(node));
        reveal.press(node);
        reveal.release(node);
        reveal.native_focus(node);
        reveal.request(node);
        assert_eq!(reveal.pending, Some(node));
    }

    #[wasm_bindgen_test]
    fn the_ring_is_shown_as_far_as_the_scroll_areas_show_it() {
        let control = rect(10., 100., 80., 30.);
        assert_eq!(shown(control, 3., []), rect(7., 97., 86., 36.));
        let area = rect(0., 0., 200., 110.);
        assert_eq!(shown(control, 3., [area]), rect(7., 97., 86., 13.));
        // Wholly outside: the area is scrolled after this, not the page alone.
        let above = rect(0., 0., 200., 50.);
        assert_eq!(shown(control, 3., [above]), rect(7., 97., 86., 36.));
    }
}
