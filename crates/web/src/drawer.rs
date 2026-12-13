//! Owned, normal-DOM Drawer with the shared Dialog layer and headless Drawer policy.
use crate::dialog::{WebDialog, WebDialogLayer};
use mikui_core::{
    geometry::{Point, Rect},
    headless::{DialogClosed, DrawerDrag},
    overlay::Side,
};
use mikui_runtime::NodeId;
use wasm_bindgen::JsValue;
use web_sys::{Document, Element, HtmlDialogElement, HtmlElement, PointerEvent};

/// The usual modal close result or a dismissal settled by the Drawer drag policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebDrawerClosed {
    Dialog(DialogClosed),
    Drag { refocus: Option<NodeId> },
}

impl WebDrawerClosed {
    pub(crate) fn refocus(self) -> Option<NodeId> {
        match self {
            Self::Dialog(closed) => closed.refocus,
            Self::Drag { refocus } => refocus,
        }
    }
}

/// A mounted modal edge panel. Share one [`WebDialogLayer`] with surrounding
/// Dialogs and Drawers. Keep the owner alive while mounted. It owns the
/// transferred content and removes the panel and its listeners on drop.
pub struct WebDrawer(WebDialog);

impl WebDrawer {
    /// Mount with a visible title, optional description, and native Close button.
    /// The extent is measured in CSS pixels and clamped to the viewport.
    /// Invalid extents use the headless default (320 CSS pixels).
    pub fn new(
        layer: &WebDialogLayer,
        title: &str,
        description: Option<&str>,
        content: Element,
        trigger: Option<HtmlElement>,
        side: Side,
        extent: f32,
    ) -> Result<Self, JsValue> {
        WebDialog::new_drawer(layer, title, description, content, trigger, side, extent).map(Self)
    }

    pub fn element(&self) -> HtmlDialogElement {
        self.0.element()
    }

    pub fn close_button(&self) -> HtmlElement {
        self.0.close_button()
    }

    pub fn is_open(&self) -> bool {
        self.0.is_open()
    }

    pub fn open(&self) -> Result<bool, JsValue> {
        self.0.open()
    }

    pub fn open_from(&self, trigger: &HtmlElement) -> Result<bool, JsValue> {
        self.0.open_from(trigger)
    }

    pub fn close(&self) -> bool {
        self.0.close()
    }

    /// Refresh geometry and live focus ownership after host changes.
    pub fn refresh(&self) {
        self.0.refresh();
    }

    /// Notifies after committing the close and restoring eligible focus.
    pub fn on_close(&self, callback: impl Fn(WebDrawerClosed) + 'static) {
        self.0.on_modal_close(callback);
    }
}

pub(crate) struct Drag {
    pub(crate) handle: Element,
    pub(crate) pointer: i32,
    start: Point,
    time: f64,
    pub(crate) viewport: Rect,
    pub(crate) top_revision: u64,
    axis_locked: bool,
    rejected: bool,
}

impl Drag {
    pub(crate) fn new(
        handle: &Element,
        pointer: &PointerEvent,
        viewport: Rect,
        top_revision: u64,
    ) -> Self {
        Self {
            handle: handle.clone(),
            pointer: pointer.pointer_id(),
            start: Point::new(pointer.client_x() as f32, pointer.client_y() as f32),
            time: pointer.time_stamp(),
            viewport,
            top_revision,
            axis_locked: false,
            rejected: false,
        }
    }

    pub(crate) fn release(&self, outward_distance: f32, pointer: &PointerEvent) -> DrawerDrag {
        DrawerDrag {
            outward_distance,
            duration_ms: (pointer.time_stamp() - self.time) as f32,
        }
    }

    pub(crate) fn translate(&self, dialog: &HtmlDialogElement, side: Side, outward: Option<f32>) {
        let shift = outward.unwrap_or_default().max(0.0);
        let (x, y) = match side {
            Side::Bottom => (0.0, shift),
            Side::Top => (0.0, -shift),
            Side::Right => (shift, 0.0),
            Side::Left => (-shift, 0.0),
        };
        let _ = dialog
            .style()
            .set_property("translate", &format!("{x}px {y}px"));
    }

    fn distances(&self, side: Side, pointer: &PointerEvent) -> (f32, f32) {
        let x = pointer.client_x() as f32 - self.start.x;
        let y = pointer.client_y() as f32 - self.start.y;
        match side {
            Side::Bottom => (y, x),
            Side::Top => (-y, x),
            Side::Right => (x, y),
            Side::Left => (-x, y),
        }
    }

    pub(crate) fn sample(&mut self, side: Side, pointer: &PointerEvent) -> Option<f32> {
        let (outward, across) = self.distances(side, pointer);
        if !self.axis_locked && outward.abs().max(across.abs()) >= 6.0 {
            self.axis_locked = true;
            self.rejected = outward.abs() <= across.abs();
        }
        (self.axis_locked && !self.rejected).then_some(outward)
    }
}

pub(crate) fn layout_panel(dialog: &HtmlDialogElement, panel: Rect) -> Result<(), JsValue> {
    let style = dialog.style();
    for (name, value) in [
        ("left", panel.origin.x),
        ("top", panel.origin.y),
        ("width", panel.size.width),
        ("height", panel.size.height),
    ] {
        let value = format!("{value}px");
        // The modal layer observes attributes. Avoid notifying it again when
        // geometry already matches the viewport.
        if style.get_property_value(name)? != value {
            style.set_property(name, &value)?;
        }
    }
    Ok(())
}

pub(crate) fn drawer_handle(
    document: &Document,
    dialog: &HtmlDialogElement,
    side: Side,
) -> Result<Element, JsValue> {
    let (name, edge, handle_style) = match side {
        Side::Bottom => (
            "bottom",
            "top",
            "width:64px;height:12px;left:50%;translate:-50% 0",
        ),
        Side::Top => (
            "top",
            "bottom",
            "width:64px;height:12px;left:50%;translate:-50% 0",
        ),
        Side::Right => (
            "right",
            "left",
            "width:12px;height:64px;top:50%;translate:0 -50%",
        ),
        Side::Left => (
            "left",
            "right",
            "width:12px;height:64px;top:50%;translate:0 -50%",
        ),
    };
    dialog.set_attribute("data-side", name)?;
    dialog.set_attribute("style", "position:fixed;inset:auto;margin:0;box-sizing:border-box;max-width:none;max-height:none;overflow:auto;overscroll-behavior:contain;padding:0;border:0;box-shadow:inset 0 0 0 1px var(--border,#ddd);background:var(--background,white);color:var(--foreground,#111)")?;
    let grip = document.create_element("div")?;
    grip.set_attribute("data-drawer-handle", "")?;
    grip.set_attribute("aria-hidden", "true")?;
    grip.set_attribute("style", &format!("position:absolute;{edge}:4px;{handle_style};background:var(--border,#aaa);border-radius:8px;touch-action:none;user-select:none;cursor:grab"))?;
    dialog.append_child(&grip)?;
    Ok(grip)
}
