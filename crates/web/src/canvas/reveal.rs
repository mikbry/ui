//! Brings what gets the keyboard focus into view through the page, and the
//! line of the caret while typing. The browser scrolls: the page's own scrolling elements, a frame and `scroll-padding`
//! come with it.
//!
//! What scrolls is a probe over the control and its ring, there for the one
//! call. It stands in a box of no size beside the canvas that is positioned, so
//! that it moves with a scrolling element that is not. Scroll margins on the
//! canvas would not do: the browser leaves them behind after the first
//! scrolling element.
//!
//! The focus sentinels around the canvas are in the top layer. The browser
//! scrolls to a sentinel that a Tab reaches, and there `position: fixed` is
//! the window's also inside a box with a `transform`.

use super::{keyboard_focus_rect, CanvasApp, CanvasHandle, PendingKeyOp};
use mikui_graphics::{Point, Rect, Size};
use mikui_runtime::{NodeId, NodeKind};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{
    Element, HtmlCanvasElement, HtmlElement, ScrollBehavior, ScrollIntoViewOptions,
    ScrollLogicalPosition, ScrollToOptions, ShadowRoot,
};

/// What the next update is to bring into view. A press moves nothing: the
/// page would leave from under the pointer. Nor does a scroll of the page,
/// which may move the focus by itself.
#[derive(Default)]
pub(super) struct PageReveal {
    /// Whether the last input was the pointer's, or a scroll.
    by_pointer: bool,
    /// The native element of a control that was pressed, whose focus follows.
    pressed: Option<NodeId>,
    /// The native element that is getting the focus because of the pointer.
    handed: Option<NodeId>,
    /// A button other than the primary is down on the canvas. The focus that
    /// it gives the canvas looks like any other that no primary press gave.
    holding: bool,
    /// A Tab is on its way: what gets the focus before its control, as the
    /// trigger of the list that it closes, is not to show.
    tabbing: bool,
    pending: Option<Target>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    /// The control that has the focus.
    Focus(NodeId),
    /// The caret of an editor.
    Caret(NodeId),
}

impl PageReveal {
    /// The pointer pressed, moved or turned its wheel, or the page scrolled.
    pub(super) fn pointer(&mut self) {
        self.by_pointer = true;
    }

    /// A button other than the primary went down on the canvas.
    pub(super) fn hold(&mut self) {
        self.holding = true;
        self.by_pointer = true;
    }

    /// That press has given its focus.
    pub(super) fn let_go(&mut self) {
        self.holding = false;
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

    /// The canvas is about to focus the native element of `node`, for the
    /// pointer.
    pub(super) fn hand(&mut self, node: NodeId) {
        self.handed = Some(node);
    }

    /// That focus has been given, or never will be.
    pub(super) fn take_back(&mut self) {
        self.handed = None;
    }

    /// A key, or focus that no press gave.
    pub(super) fn keyboard(&mut self) {
        self.by_pointer = false;
    }

    /// The native element of `node` got the focus.
    pub(super) fn native_focus(&mut self, node: NodeId) {
        // A press let go outside the canvas leaves no other sign.
        self.holding = false;
        // A press on another element still waits for its own focus.
        self.by_pointer = self.handed.take() == Some(node) || self.pressed.take() == Some(node);
    }

    /// A key is a Tab, which is now to find its control.
    pub(super) fn tab(&mut self) -> Option<PendingKeyOp> {
        self.tabbing = true;
        Some(PendingKeyOp::Tab)
    }

    /// The Tab has its control, or leaves the canvas.
    pub(super) fn arrive(&mut self) {
        if std::mem::take(&mut self.tabbing) {
            self.pending = None;
        }
    }

    /// The request that is due.
    fn take(&mut self) -> Option<Target> {
        self.pending.take_if(|_| !self.tabbing)
    }

    /// `node` has the focus, or is the row that the keys are on.
    pub(super) fn request(&mut self, node: NodeId) {
        if !self.by_pointer && !self.holding && self.pending != Some(Target::Caret(node)) {
            self.pending = Some(Target::Focus(node));
        }
    }

    /// The text or the caret of the editor `node` changed. An edit counts,
    /// whatever the pointer did last: not every input sends a key.
    fn caret(&mut self, node: NodeId) {
        self.pending = Some(Target::Caret(node));
    }

    /// Whether the last input was not the pointer's.
    pub(super) fn by_keys(&self) -> bool {
        !self.by_pointer
    }

    /// The room a control takes around itself in a scroll area. The pointer
    /// shows no ring, and its click on a control in view scrolls nothing.
    pub(super) fn ring(&self) -> f32 {
        if self.by_pointer {
            0.
        } else {
            RING
        }
    }

    /// The focus was on `before` when an update began.
    pub(super) fn moved(&mut self, before: Option<NodeId>, after: Option<NodeId>) {
        if let Some(node) = after.filter(|_| before != after) {
            self.request(node);
        }
    }
}

const RING: f32 = mikui_style::button::FOCUS_WIDTH as f32;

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

/// Makes `sentinel` a popover, which [`raise`] puts in the top layer. A page's
/// own `::backdrop` style must not paint behind it.
pub(super) fn dress_sentinel(
    document: &web_sys::Document,
    sentinel: &HtmlElement,
) -> Result<(), JsValue> {
    sentinel.set_attribute("popover", "manual")?;
    let style = document.create_element("style")?;
    style.set_text_content(Some(
        "[data-mikui-focus-sentinel]::backdrop{display:none!important}",
    ));
    sentinel.append_child(&style)?;
    Ok(())
}

/// Puts the sentinels in the top layer, where they are not yet: the browser
/// takes them out with the canvas's parent. Elsewhere, and in a browser without
/// popovers, they still work as plain fixed boxes.
pub(super) fn raise(sentinels: &[HtmlElement]) {
    for sentinel in sentinels {
        let _ = sentinel.show_popover();
    }
}

/// Stops a glide that is under way. The browser would go on with it when what
/// is to show next is in view where the page is now. Returns whether one of the
/// scrollers around the canvas is styled to glide.
fn halt_glides(canvas: &HtmlCanvasElement) -> bool {
    let here = ScrollToOptions::new();
    here.set_top(0.);
    here.set_left(0.);
    here.set_behavior(ScrollBehavior::Instant);
    let mut glides = false;
    let mut next: Option<Element> = Some(canvas.clone().into());
    while let Some(element) = next {
        element.scroll_by_with_scroll_to_options(&here);
        glides |= is_smooth(&element);
        next = parent_of(&element).or_else(|| {
            // The frame around the document.
            element
                .owner_document()?
                .default_view()?
                .frame_element()
                .ok()?
        });
    }
    glides
}

/// The box around `element` in its document.
fn parent_of(element: &Element) -> Option<Element> {
    element.parent_element().or_else(|| {
        // The host of a shadow tree.
        let root = element.get_root_node().dyn_into::<ShadowRoot>().ok()?;
        Some(root.host())
    })
}

const ANCHOR: &str = "overflow-anchor";

/// Keeps the browser's scroll anchoring off the boxes around the canvas until
/// dropped. It would follow the canvas as a box beside it moves it, and scroll
/// once more as it goes back to its place.
struct Unanchored(Vec<(HtmlElement, Option<(String, String)>)>);

impl Unanchored {
    fn around(canvas: &HtmlCanvasElement) -> Self {
        let boxes = std::iter::successors(parent_of(canvas), parent_of);
        Self(
            boxes
                .filter_map(|element| element.dyn_into::<HtmlElement>().ok())
                .map(|element| {
                    let style = element.style();
                    // What it had in its own style attribute, if it had one.
                    let had = element.has_attribute("style").then(|| {
                        (
                            style.get_property_value(ANCHOR).unwrap_or_default(),
                            style.get_property_priority(ANCHOR),
                        )
                    });
                    let _ = style.set_property_with_priority(ANCHOR, "none", "important");
                    (element, had)
                })
                .collect(),
        )
    }
}

impl Drop for Unanchored {
    fn drop(&mut self) {
        // Laid out as it is left while anchoring is still off.
        if let Some((element, _)) = self.0.first() {
            let _ = element.offset_height();
        }
        for (element, had) in &self.0 {
            let _ = match had {
                Some((value, priority)) => element
                    .style()
                    .set_property_with_priority(ANCHOR, value, priority),
                None => element.remove_attribute("style"),
            };
        }
    }
}

fn is_smooth(element: &Element) -> bool {
    element
        .owner_document()
        .and_then(|document| document.default_view())
        .and_then(|window| window.get_computed_style(element).ok().flatten())
        .and_then(|style| style.get_property_value("scroll-behavior").ok())
        .is_some_and(|behavior| behavior == "smooth")
}

fn reduced_motion(window: &web_sys::Window) -> bool {
    mikui_runtime::animation::reduced_motion()
        || window
            .match_media("(prefers-reduced-motion: reduce)")
            .ok()
            .flatten()
            .is_some_and(|query| query.matches())
}

thread_local! {
    /// Counts the reveals, so that only the last one looks again.
    static REVEALS: Cell<u32> = const { Cell::new(0) };
}

fn scroll_to(canvas: &HtmlCanvasElement, size: (f32, f32), rect: Rect) {
    let Some(window) = canvas
        .owner_document()
        .and_then(|document| document.default_view())
    else {
        return;
    };
    let reduced = reduced_motion(&window);
    let reveal = REVEALS.get().wrapping_add(1);
    REVEALS.set(reveal);
    let glides = halt_glides(canvas);
    probe_reporting(canvas, size, rect, reduced);
    // Only there: the second look also undoes a scroll that the program does
    // in the same frames.
    if glides && !reduced {
        // A glide goes on for up to a frame after it was told to stop, so what
        // was in view then may not be now.
        let canvas = canvas.clone();
        after_frames(&window, 2, move || {
            if REVEALS.get() == reveal {
                probe_reporting(&canvas, size, rect, reduced);
            }
        });
    }
}

fn after_frames(window: &web_sys::Window, frames: u8, then: impl FnOnce() + 'static) {
    let Some(left) = frames.checked_sub(1) else {
        then();
        return;
    };
    let next = window.clone();
    let callback = Closure::once_into_js(move || after_frames(&next, left, then));
    let _ = window.request_animation_frame(callback.unchecked_ref());
}

fn probe_reporting(canvas: &HtmlCanvasElement, size: (f32, f32), rect: Rect, reduced: bool) {
    if let Err(error) = scroll_probe(canvas, size, rect, reduced) {
        web_sys::console::error_1(&error);
    }
}

/// How many of `own` pixels' size `shown` is. Whole-pixel rounding is none.
fn ratio(shown: f64, own: f64) -> f64 {
    if own > 0. && shown > 0. && (shown - own).abs() >= 1. {
        shown / own
    } else {
        1.
    }
}

/// How the probe starts: no rule of the page for a `div` sizes it, or has its
/// size glide.
const OWN: &str = "all:initial;position:absolute;pointer-events:none";

/// The side of the box that measures a scale.
const MEASURE: f64 = 100.;

/// The scale that shows `MEASURE` pixels as `shown`. Every difference counts:
/// one percent is tens of pixels down a tall canvas.
fn measured_scale(shown: f64) -> f64 {
    if shown.is_finite() && shown > 0. {
        shown / MEASURE
    } else {
        1.
    }
}

/// `size` is what the canvas was laid out in, the pixels of `rect`.
fn scroll_probe(
    canvas: &HtmlCanvasElement,
    size: (f32, f32),
    rect: Rect,
    reduced: bool,
) -> Result<(), JsValue> {
    let (Some(document), Some(parent)) = (canvas.owner_document(), canvas.parent_node()) else {
        return Ok(());
    };
    let Some(window) = document.default_view() else {
        return Ok(());
    };
    let holder = document.create_element("div")?.dyn_into::<HtmlElement>()?;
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
    let unanchored = Unanchored::around(canvas);
    // The canvas before the box goes in, which a parent that shares out its
    // room moves it for, and the box in place: the probe stands where the
    // control is once the box is gone.
    let at = canvas.get_bounding_client_rect();
    parent.insert_before(&holder, canvas.next_sibling().as_ref())?;
    let origin = holder.get_bounding_client_rect();
    // The probe is placed in the pixels beside the canvas, which a scaled
    // ancestor shows larger or smaller and the canvas's own transform does
    // not. A box of a known size there shows by how much, cut off by the
    // holder so that nothing scrolls further for it.
    holder.style().set_property("overflow", "clip")?;
    probe
        .style()
        .set_css_text(&format!("{OWN};width:{MEASURE}px;height:{MEASURE}px"));
    let measured = probe.get_bounding_client_rect();
    holder.style().remove_property("overflow")?;
    let (scale_x, scale_y) = (
        measured_scale(measured.width()),
        measured_scale(measured.height()),
    );
    let x = ratio(at.width(), f64::from(size.0)) / scale_x;
    let y = ratio(at.height(), f64::from(size.1)) / scale_y;
    probe.style().set_css_text(&format!(
        "{OWN};left:{}px;top:{}px;width:{}px;height:{}px;scroll-margin:{margin}",
        (at.left() - origin.left()) / scale_x + f64::from(rect.origin.x) * x,
        (at.top() - origin.top()) / scale_y + f64::from(rect.origin.y) * y,
        f64::from(rect.size.width) * x,
        f64::from(rect.size.height) * y,
    ));
    // Without the preference, the page's own `scroll-behavior` applies.
    let options = ScrollIntoViewOptions::new();
    options.set_block(ScrollLogicalPosition::Nearest);
    options.set_inline(ScrollLogicalPosition::Nearest);
    if reduced {
        options.set_behavior(ScrollBehavior::Instant);
    }
    probe.scroll_into_view_with_scroll_into_view_options(&options);
    holder.remove();
    drop(unanchored);
    Ok(())
}

impl CanvasApp {
    /// The editor `node` was typed in, or its caret was moved by keys. A
    /// write into an editor without the focus reveals nothing.
    pub(super) fn caret_moved(&mut self, node: NodeId) {
        if self.core.tree().focused_text_field() == Some(node) {
            self.reveal.caret(node);
        }
    }

    /// The caret's line in a textarea, which no scroll area of the canvas cuts.
    /// A one-line field is its line.
    fn caret_line_of(&self, node: NodeId) -> Option<Rect> {
        matches!(
            self.core.tree().get(node).map(|node| &node.kind),
            Some(NodeKind::Custom { type_name, .. }) if type_name == "textarea"
        )
        .then_some(self.caret_line)
        .flatten()
        .filter(|_| self.core.tree().focused_text_field() == Some(node))
    }

    /// Scrolls the canvas's own areas to a requested caret, and draws the frame
    /// that the page's reveal then reads.
    pub(super) fn reveal_caret(&mut self) {
        let Some(Target::Caret(node)) = self.reveal.pending else {
            return;
        };
        let moved = match self.caret_line_of(node) {
            Some(line) => self.scroll_rect_into_view(node, line),
            None => self.scroll_control_into_view(node, RING),
        };
        if moved {
            self.rebuild_and_render();
        }
    }

    /// What the page is to show of `target`, in the frame that was drawn last.
    fn reveal_rect(&self, target: Target) -> Option<Rect> {
        // A modal panel follows the window: scrolling the page under it brings
        // nothing closer.
        let tree = self.core.tree();
        if self.overlay_modal_open()
            || !mikui_core::components::alert_dialog::open_trigger_ids(tree).is_empty()
        {
            return None;
        }
        let (node, line) = match target {
            Target::Focus(node) => (node, None),
            Target::Caret(node) => (node, self.caret_line_of(node)),
        };
        let (rect, ring) = match line {
            Some(line) => (line, 0.),
            None => {
                let layout = self.layouts.iter().find(|layout| layout.node == node)?;
                let rect = keyboard_focus_rect(tree, node, layout.rect, &self.theme)?;
                (rect, RING)
            }
        };
        let clips = self
            .ancestor_scroll_areas(node)
            .into_iter()
            // An area that has the focus does not cut off its own ring.
            .filter(|&(area, _)| area != node)
            .map(|(area, outer)| {
                self.scroll_viewports
                    .get(&area)
                    .map_or(outer, |viewport| viewport.rect)
            });
        let (width, height) = self.logical_size;
        let canvas = Rect::new(Point::new(0., 0.), Size::new(width, height));
        // A probe past the canvas would make the page scroll further.
        Some(shown(rect, ring, clips.chain([canvas])))
    }

    /// Carries out the request, once the frame that holds its node is drawn.
    pub(super) fn reveal_in_page(owner: &RefCell<Self>) {
        let Some((canvas, size, rect)) = owner.try_borrow_mut().ok().and_then(|mut app| {
            let target = app.reveal.take()?;
            Some((
                app.canvas.clone(),
                app.logical_size,
                app.reveal_rect(target)?,
            ))
        }) else {
            return;
        };
        // Scrolling runs listeners of the page, which find the app free.
        scroll_to(&canvas, size, rect);
    }

    /// Whether `point` is on the editor that has the focus.
    pub(super) fn on_focused_editor(&self, point: Point) -> bool {
        self.core.tree().focused_text_field().is_some_and(|editor| {
            mikui_graphics::pointer::hit_test(&self.hit_tests, point)
                .is_some_and(|hit| hit.node == editor)
        })
    }

    /// [`CanvasApp::tab_to`] for the focus that the canvas got and hands on to
    /// a control's native element. A right or middle press that gave it stays
    /// the pointer's there.
    pub(super) fn hand_focus_on(owner: &Rc<RefCell<Self>>, node: NodeId) {
        if let Ok(mut app) = owner.try_borrow_mut() {
            if app.reveal.holding {
                app.reveal.press(node);
            }
        }
        Self::tab_to(owner, node);
        if let Ok(mut app) = owner.try_borrow_mut() {
            app.reveal.release(node);
        }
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

/// Test/debug reads for the canvas focus check.
impl CanvasHandle {
    /// The viewports of the scroll areas around the focused control,
    /// innermost first, as x, y, width and height.
    #[doc(hidden)]
    pub fn debug_focused_clips(&self) -> Vec<f32> {
        let app = self.inner.borrow();
        app.interaction
            .focused_node
            .into_iter()
            .flat_map(|id| {
                let mut areas = app.ancestor_scroll_areas(id);
                areas.retain(|&(area, _)| area != id);
                areas
            })
            .flat_map(|(area, outer)| {
                let rect = app
                    .scroll_viewports
                    .get(&area)
                    .map_or(outer, |viewport| viewport.rect);
                [
                    rect.origin.x,
                    rect.origin.y,
                    rect.size.width,
                    rect.size.height,
                ]
            })
            .collect()
    }

    /// The offsets of every scroll area, down and across, in frame order.
    #[doc(hidden)]
    pub fn debug_scroll_offsets(&self) -> Vec<f32> {
        let app = self.inner.borrow();
        app.scroll_areas
            .iter()
            .flat_map(|(id, _)| {
                [
                    &app.interaction.scroll_offsets,
                    &app.interaction.scroll_offsets_x,
                ]
                .map(|offsets| offsets.get(id).copied().unwrap_or(0.))
            })
            .collect()
    }

    /// Whether the caret's blink shows it now.
    #[doc(hidden)]
    pub fn debug_caret_visible(&self) -> bool {
        self.inner.borrow().caret_blink_phase()
    }

    /// The focused editor's text box, painted or not, and its line height:
    /// x, y, width, height, line.
    #[doc(hidden)]
    pub fn debug_focused_text(&self) -> Vec<f32> {
        let focused = self.inner.borrow().interaction.focused_node;
        self.debug_field_paint()
            .into_iter()
            .find(|(node, _)| Some(*node) == focused)
            .and_then(|(_, paint)| {
                let mut found: Vec<f32> = serde_json::from_value(paint["textRect"].clone()).ok()?;
                found.push(serde_json::from_value(paint["line"].clone()).ok()?);
                Some(found)
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
#[path = "reveal_tests.rs"]
mod tests;
