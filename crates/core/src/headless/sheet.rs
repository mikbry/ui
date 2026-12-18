//! An edge-aligned modal Dialog. Hosts own mounting, focus and input; Sheet
//! supplies bounded geometry and the existing overlay dismissal policy.
use std::sync::Arc;

use crate::{
    geometry::{Point, Rect, Size},
    overlay::{DismissOn, OverlayEntry, PopoverState, Side},
};
use mikui_runtime::NodeId;

/// A fixed panel thickness in host units (CSS/logical pixels, terminal cells).
/// Right, 320 units by default. Physical edges are independent of text direction.
pub struct Sheet {
    open: PopoverState,
    side: Side,
    extent: f32,
    trigger_disabled: bool,
    on_change: Option<Arc<dyn Fn(bool) + Send + Sync>>,
}

impl Default for Sheet {
    fn default() -> Self {
        Self {
            open: PopoverState::new(),
            side: Side::Right,
            extent: 320.0,
            trigger_disabled: false,
            on_change: None,
        }
    }
}

impl Sheet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn side(mut self, side: Side) -> Self {
        self.side = side;
        self
    }

    /// Configured physical panel edge, independent of text direction.
    pub fn panel_side(&self) -> Side {
        self.side
    }

    /// Non-finite/non-positive values fall back to 320. The panel always fits
    /// the supplied viewport. There is no drag, snap point or motion API.
    pub fn extent(mut self, extent: f32) -> Self {
        if extent.is_finite() && extent > 0.0 {
            self.extent = extent;
        }
        self
    }

    pub fn on_open_change(mut self, callback: impl Fn(bool) + Send + Sync + 'static) -> Self {
        self.on_change = Some(Arc::new(callback));
        self
    }

    /// Swap the open-change callback, returning the previous one. Hosts that
    /// must notify after releasing their own state (the browser projection)
    /// take the callback out and re-deliver its values once that state is
    /// released.
    #[allow(clippy::type_complexity)]
    pub fn replace_on_open_change(
        &mut self,
        callback: Option<Arc<dyn Fn(bool) + Send + Sync>>,
    ) -> Option<Arc<dyn Fn(bool) + Send + Sync>> {
        std::mem::replace(&mut self.on_change, callback)
    }

    pub fn set_trigger_disabled(&mut self, disabled: bool) {
        self.trigger_disabled = disabled;
    }

    pub fn trigger_disabled(&self) -> bool {
        self.trigger_disabled
    }

    pub fn is_open(&self) -> bool {
        self.open.is_open()
    }

    /// Trigger activation is blocked while disabled. Host opening remains
    /// available, including when there is no trigger at all.
    pub fn activate_trigger(&mut self) -> bool {
        !self.trigger_disabled && self.open()
    }

    pub fn open(&mut self) -> bool {
        self.set_open(true)
    }

    pub fn close(&mut self) -> bool {
        self.set_open(false)
    }

    fn set_open(&mut self, open: bool) -> bool {
        if open == self.is_open() {
            return false;
        }
        if open {
            self.open.open();
        } else {
            self.open.close();
        }
        if let Some(callback) = &self.on_change {
            callback(open);
        }
        true
    }

    /// Invalid or empty viewports have no panel. Offset viewports retain their
    /// origin. Geometry is available while closed for host layout planning.
    pub fn panel_rect(&self, viewport: Rect) -> Option<Rect> {
        let Rect { origin, size } = viewport;
        if ![
            origin.x,
            origin.y,
            size.width,
            size.height,
            viewport.right(),
            viewport.bottom(),
        ]
        .iter()
        .all(|n| n.is_finite())
            || size.width <= 0.0
            || size.height <= 0.0
        {
            return None;
        }
        let (x, y, width, height) = match self.side {
            Side::Left => (origin.x, origin.y, self.extent.min(size.width), size.height),
            Side::Right => {
                let width = self.extent.min(size.width);
                (viewport.right() - width, origin.y, width, size.height)
            }
            Side::Top => (origin.x, origin.y, size.width, self.extent.min(size.height)),
            Side::Bottom => {
                let height = self.extent.min(size.height);
                (origin.x, viewport.bottom() - height, size.width, height)
            }
        };
        Some(Rect::new(Point::new(x, y), Size::new(width, height)))
    }

    /// Reuse Dialog's identity-based ownership, outside press/Escape dismissal
    /// and modal focus policy. Only enabled, mounted controls belong in `owned`.
    pub fn entry(
        &self,
        node: NodeId,
        trigger: Option<NodeId>,
        viewport: Rect,
        owned: Vec<NodeId>,
    ) -> Option<OverlayEntry> {
        Some(OverlayEntry {
            node,
            trigger,
            rect: self.panel_rect(viewport)?,
            owned,
            dismiss: DismissOn::modal(),
            modal: true,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::OverlayStack;
    use std::sync::Mutex;

    #[test]
    fn edges_clamp_to_offset_viewport_and_reject_invalid_bounds() {
        let viewport = Rect::new(Point::new(10.0, 20.0), Size::new(600.0, 400.0));
        for (side, expected) in [
            (
                Side::Right,
                Rect::new(Point::new(510.0, 20.0), Size::new(100.0, 400.0)),
            ),
            (
                Side::Left,
                Rect::new(Point::new(10.0, 20.0), Size::new(100.0, 400.0)),
            ),
            (
                Side::Top,
                Rect::new(Point::new(10.0, 20.0), Size::new(600.0, 100.0)),
            ),
            (
                Side::Bottom,
                Rect::new(Point::new(10.0, 320.0), Size::new(600.0, 100.0)),
            ),
        ] {
            assert_eq!(
                Sheet::new().side(side).extent(100.0).panel_rect(viewport),
                Some(expected)
            );
            assert_eq!(
                Sheet::new().side(side).extent(900.0).panel_rect(viewport),
                Some(viewport)
            );
        }
        for width in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert!(Sheet::new()
                .panel_rect(Rect::new(Point::ZERO, Size::new(width, 10.0)))
                .is_none());
        }
        for extent in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(
                Sheet::new().extent(extent).panel_rect(viewport),
                Sheet::new().panel_rect(viewport)
            );
        }
    }

    #[test]
    fn transitions_are_idempotent_and_disabled_only_gates_trigger() {
        let changes = Arc::new(Mutex::new(Vec::new()));
        let output = changes.clone();
        let mut sheet = Sheet::new().on_open_change(move |open| output.lock().unwrap().push(open));
        sheet.set_trigger_disabled(true);
        assert!(!sheet.activate_trigger());
        assert!(sheet.open());
        assert!(!sheet.open());
        assert!(sheet.close());
        assert!(!sheet.close());
        sheet.set_trigger_disabled(false);
        assert!(sheet.activate_trigger());
        assert_eq!(*changes.lock().unwrap(), [true, false, true]);
    }

    #[test]
    fn sheet_uses_dialog_ownership_and_topmost_dismissal_contract() {
        let node = NodeId::from_raw(1, 0);
        let child = NodeId::from_raw(2, 0);
        let viewport = Rect::new(Point::ZERO, Size::new(800.0, 600.0));
        let mut stack = OverlayStack::new();
        stack.push(
            Sheet::new()
                .entry(node, None, viewport, vec![child])
                .unwrap(),
        );
        assert_eq!(stack.escape_target(), Some(node));
        assert!(!stack.focus_loss_dismisses(None));
        assert!(stack.outside_press_dismisses(Point::ZERO, None));
        assert!(!stack.outside_press_dismisses(Point::new(700.0, 100.0), None));
        assert!(!stack.outside_press_dismisses(Point::ZERO, Some(child)));
        assert_eq!(stack.remove(node).unwrap().trigger, None);
        assert!(stack.is_empty());
    }
}
