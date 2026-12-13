//! Native Drawer configuration and scene chrome. The host's
//! [InputRouter](crate::input_router::InputRouter) owns the mounted lifecycle
//! and routes input together with other overlays.

use mikui_core::{
    headless::{DialogClosed, Drawer, Sheet},
    overlay::Side,
};
use mikui_runtime::NodeId;

use crate::{
    input_router::{from_core_rect, to_core_rect, InputRouter},
    sheet::{edge_panel_body_bounds, paint_edge_panel},
    CornerRadii, Point, Quad, Rect, Scene, Size, WgpuTheme,
};

/// Fixed edge and extent in logical pixels for one Drawer opening.
#[derive(Clone, Copy, Debug)]
pub struct WgpuDrawer {
    pub side: Side,
    pub extent: f32,
}

impl Default for WgpuDrawer {
    fn default() -> Self {
        Self {
            side: Side::Bottom,
            extent: 320.0,
        }
    }
}

impl WgpuDrawer {
    pub(crate) fn model(self, node: NodeId) -> Drawer {
        Drawer::new(node).side(self.side).extent(self.extent)
    }

    /// Compute the same resting bounds used by the router, for laying out
    /// the host's controls before opening or refreshing.
    pub fn panel_rect(self, viewport: Rect) -> Option<Rect> {
        Sheet::new()
            .side(self.side)
            .extent(self.extent)
            .panel_rect(to_core_rect(viewport))
            .map(from_core_rect)
    }

    /// Resting content bounds, matching the layout of `paint_drawer`.
    pub fn body_rect(self, viewport: Rect, theme: &WgpuTheme) -> Option<Rect> {
        self.panel_rect(viewport)
            .map(|panel| edge_panel_body_bounds(panel, theme))
    }

    /// The pointer-only grip within the supplied panel bounds.
    pub fn grip_rect(self, panel: Rect) -> Rect {
        let vertical = matches!(self.side, Side::Top | Side::Bottom);
        let width = panel.size.width.min(if vertical { 56.0 } else { 16.0 });
        let height = panel.size.height.min(if vertical { 16.0 } else { 56.0 });
        let x = match self.side {
            Side::Left => panel.size.width - width,
            Side::Right => 0.0,
            _ => (panel.size.width - width) / 2.0,
        };
        let y = match self.side {
            Side::Bottom => 0.0,
            Side::Top => panel.size.height - height,
            _ => (panel.size.height - height) / 2.0,
        };
        Rect::new(
            Point::new(panel.origin.x + x, panel.origin.y + y),
            Size::new(width, height),
        )
    }

    /// Signed outward and orthogonal travel in logical pixels.
    pub(crate) fn distances(self, origin: Point, cursor: Point) -> (f32, f32) {
        let x = cursor.x - origin.x;
        let y = cursor.y - origin.y;
        match self.side {
            Side::Bottom => (y, x),
            Side::Top => (-y, x),
            Side::Right => (x, y),
            Side::Left => (-x, y),
        }
    }

    pub(crate) fn extent_of(self, panel: Rect) -> f32 {
        match self.side {
            Side::Top | Side::Bottom => panel.size.height,
            Side::Left | Side::Right => panel.size.width,
        }
    }
}

/// A dismissal produced by the last routed event. Apply the focus result
/// before application callbacks or another event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WgpuDrawerDismissal {
    Modal(DialogClosed),
    Drag { refocus: Option<NodeId> },
}

impl WgpuDrawerDismissal {
    pub fn refocus(self) -> Option<NodeId> {
        match self {
            Self::Modal(closed) => closed.refocus,
            Self::Drag { refocus } => refocus,
        }
    }
}

/// Paint a mounted Drawer after the content beneath it, in stack order.
/// Returns the content bounds at rest, or translated during a drag.
/// Clip descendant paint to the returned rect intersected with the viewport. Supply resting, clipped hits
/// on open, refresh and route. The grip owns input for the entire drag.
pub fn paint_drawer(
    router: &InputRouter,
    node: NodeId,
    scene: &mut Scene,
    title: &str,
    theme: &WgpuTheme,
) -> Option<Rect> {
    let (drawer, viewport, mut panel, offset) = router.drawer_presentation(node)?;
    match drawer.side {
        Side::Bottom => panel.origin.y += offset,
        Side::Top => panel.origin.y -= offset,
        Side::Right => panel.origin.x += offset,
        Side::Left => panel.origin.x -= offset,
    }
    scene.push_clip(viewport);
    let content = paint_edge_panel(scene, panel, title, theme);
    let grip = drawer.grip_rect(panel);
    let vertical = matches!(drawer.side, Side::Top | Side::Bottom);
    let width = grip.size.width.min(if vertical { 40.0 } else { 4.0 });
    let height = grip.size.height.min(if vertical { 4.0 } else { 40.0 });
    scene.quad(Quad {
        rect: Rect::new(
            Point::new(
                grip.origin.x + (grip.size.width - width) / 2.0,
                grip.origin.y + (grip.size.height - height) / 2.0,
            ),
            Size::new(width, height),
        ),
        fill: theme.body_style().color,
        corner_radii: CornerRadii::all(2.0),
        stroke: None,
    });
    scene.pop_clip();
    Some(content)
}
