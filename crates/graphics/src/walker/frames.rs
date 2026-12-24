//! Bounded rectangular frame projection for the opt-in same-layout snapshot.
//!
//! Coordinates remain top-left scene logical units. Apply each node's scale
//! about its post-scroll border-box center (root: viewport center), compose
//! ancestor-first using the renderer's `ActiveTransform`, then intersect with
//! each scroll viewport transformed at the scope where its clip was pushed,
//! and finally the scene viewport. Scroll displacement is already in layout;
//! it must not be subtracted again. Rounded masks are represented by their
//! rectangular envelopes, like an AX frame, not by a hit-test silhouette.
//!
//! This supports built-in View/Card/ScrollArea/Table/Button/Text/TextField/Checkbox/Progress/Slider/Chart/Spinner
//! plus named images and the retained Sidebar, Popover, Menubar and Navigation Menu
//! with zero rotation.
//! Other renderers may introduce scopes. They and all rotations fail closed,
//! including quarter turns.
//! No native API, second layout, semantics tree or owner/session authority is
//! added. Hosts must bind this owned snapshot to their tree/window incarnation
//! and publication generation, then convert it through their actual view.

use std::collections::HashMap;

use mikui_runtime::{view_geometry::OutOfFlow, AppTree, NodeId, NodeKind};

use crate::components::ScrollAreaViewport;
use crate::types::{ActiveTransform, NodeTransform, Point, Rect, Size};

/// Absence or a geometry case this bounded projection cannot advertise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// Hidden, omitted, removed, stale-generation or unknown node.
    MissingLayout,
    /// No rectangular area survives scene/scroll clipping or zero scale.
    FullyClipped,
    /// The node or an ancestor is fully transparent.
    Invisible,
    /// Only zero-rotation axis-aligned scale scopes are supported here.
    UnsupportedRotation,
    /// A renderer outside the explicitly bounded built-in set is involved.
    UnsupportedRenderer,
    /// Invalid geometry, including non-finite arithmetic.
    InvalidGeometry,
}

/// Absolute overlay clips bypass their ordinary ancestors' scroll and transforms.
#[derive(Debug)]
pub(super) struct OverlayFrames {
    pub sidebar: Option<NodeId>,
    pub viewport: Rect,
}

/// Owned geometry, frozen before the walk's source tree can change.
#[derive(Debug)]
pub struct FrameSnapshot {
    viewport: Size,
    nodes: HashMap<NodeId, Result<Rect, FrameError>>,
    // Only the built-in Combobox may expose its retained editor.
    combobox_geometry: bool,
    navigation_geometry: bool,
    checkbox_geometry: bool,
    toggle_geometry: [bool; 2],
    slider_geometry: bool,
    progress_geometry: bool,
    chart_geometry: bool,
    menubar_geometry: bool,
    pub(crate) menubar_transforms: HashMap<NodeId, crate::types::Affine2>,
    /// The clip on screen around each node, a renderer with no frame included.
    /// Nothing under such a renderer, or under a rotation, has one.
    pub(crate) clips: HashMap<NodeId, Rect>,
    spinner_geometry: bool,
    overlays: OverlayFrames,
    /// Tooltips painted outside the layout, by their tooltip node.
    pub(crate) tooltips: Vec<(NodeId, Rect)>,
}
impl FrameSnapshot {
    pub fn viewport(&self) -> Size {
        self.viewport
    }

    /// Visible rectangular envelope, without DPI/backing-pixel rounding.
    /// Failure must not be replaced with raw layout bounds by a native host.
    pub fn get(&self, id: NodeId) -> Result<Rect, FrameError> {
        self.nodes
            .get(&id)
            .copied()
            .unwrap_or(Err(FrameError::MissingLayout))
    }

    pub(super) fn capture(
        tree: &AppTree,
        layout: &mikui_layout::LayoutResult,
        scroll: &HashMap<NodeId, ScrollAreaViewport>,
        viewport: Size,
        registry: &crate::WgpuRendererRegistry,
        menubar_geometry: bool,
        overlays: OverlayFrames,
    ) -> Self {
        let mut out = Self {
            viewport,
            combobox_geometry: registry.combobox_geometry,
            navigation_geometry: registry.has_navigation_geometry(),
            checkbox_geometry: registry.checkbox_geometry,
            toggle_geometry: registry.toggle_geometry,
            slider_geometry: registry.slider_geometry,
            progress_geometry: registry.progress_geometry,
            chart_geometry: registry.chart_geometry,
            menubar_geometry,
            menubar_transforms: HashMap::new(),
            clips: HashMap::new(),
            spinner_geometry: registry.spinner_geometry,
            overlays,
            nodes: HashMap::new(),
            tooltips: Vec::new(),
        };
        let clip = Rect::new(Point::new(0.0, 0.0), viewport);
        out.visit(
            tree,
            layout,
            scroll,
            tree.root(),
            visible(clip).map(|clip| (ActiveTransform::IDENTITY, clip)),
        );
        out
    }

    fn visit(
        &mut self,
        tree: &AppTree,
        layout: &mikui_layout::LayoutResult,
        scroll: &HashMap<NodeId, ScrollAreaViewport>,
        id: NodeId,
        inherited: Result<(ActiveTransform, Rect), FrameError>,
    ) {
        let Some(node) = tree.get(id) else { return };
        let root = id == tree.root();
        let rect = if root {
            Rect::new(Point::new(0.0, 0.0), self.viewport)
        } else {
            let Some(rect) = super::node_rect(layout, id) else {
                return;
            };
            rect
        };
        let state = (|| {
            use crate::components::navigation_menu::retained::{CONTROL, MENU};
            // Both overlay passes paint after popping the root transform,
            // with a fresh clip at the panel's window bounds.
            if self.overlays.sidebar == Some(id)
                || matches!(&node.kind, NodeKind::Custom { type_name, .. }
                    if type_name == mikui_core::components::popover::TYPE_NAME)
            {
                let viewport = Rect::new(Point::new(0.0, 0.0), self.viewport);
                return visible(rect.intersect(viewport))
                    .map(|clip| (ActiveTransform::IDENTITY, clip));
            }
            let (active, clip) = if tree.presentation::<OutOfFlow>(id).is_some() {
                let viewport = Rect::new(Point::new(0.0, 0.0), self.viewport);
                let clip = visible(rect.intersect(self.overlays.viewport).intersect(viewport))?;
                (ActiveTransform::IDENTITY, clip)
            } else {
                inherited?
            };
            self.clips.insert(id, clip);
            let panel = matches!(&node.kind, NodeKind::Custom { type_name, .. }
                if type_name == crate::sidebar::PANEL);
            let supported_navigation = self.navigation_geometry
                && matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == MENU || type_name == CONTROL);
            let is_combobox = |node: &mikui_runtime::Node| {
                matches!(&node.kind, NodeKind::Custom { type_name, .. }
                    if type_name == mikui_core::components::combobox::TYPE_NAME)
            };
            let supported_combo = self.combobox_geometry
                && (is_combobox(node)
                    || matches!(node.kind, NodeKind::TextField(_))
                        && node
                            .parent
                            .and_then(|id| tree.get(id))
                            .is_some_and(is_combobox));
            // Only the built-in leaf paints the layout box. Raw absolute
            // overrides can move paint independently of that box.
            let supported_leaf = node.children.is_empty()
                && matches!(&node.kind, NodeKind::Custom { type_name, props }
                    if ((type_name == "checkbox" && self.checkbox_geometry)
                        || (type_name == "slider" && self.slider_geometry)
                        || (type_name == "progress" && self.progress_geometry)
                        || (type_name == "chart" && self.chart_geometry))
                        && props.is_object() && !props["x"].is_number() && !props["y"].is_number());
            let menubar = self.menubar_geometry
                && matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == mikui_core::components::menubar::TYPE_NAME);
            let supported_toggle = matches!(&node.kind, NodeKind::Custom {type_name,..}
                if (type_name=="toggle_group" && self.toggle_geometry[0])
                || (type_name=="toggle_button" && self.toggle_geometry[1] && node.children.is_empty()));
            // The arc rotates inside a fixed square. Only the leaf box
            // contributes a frame, independent of the current phase.
            let supported_spinner = self.spinner_geometry
                && node.children.is_empty()
                && matches!(&node.kind, NodeKind::Custom { type_name, .. }
                    if type_name == mikui_core::components::Spinner::TYPE_NAME);
            // Avatar fit changes UVs inside the same layout box. Unnamed
            // images retain the existing unsupported-frame behavior.
            let named_image = node.children.is_empty()
                && matches!(&node.kind, NodeKind::Image(img)
                    if img.alt.as_deref().is_some_and(|alt| !alt.is_empty()));
            // A named icon is a leaf that paints inside its own layout box.
            // A decorative one never reaches an accessibility bridge, so its
            // frame is not needed and stays unsupported.
            let named_icon = node.children.is_empty()
                && matches!(&node.kind, NodeKind::Icon(icon)
                    if matches!(&icon.label, mikui_runtime::IconLabel::Named(name) if !name.is_empty()));
            if !panel
                && !named_image
                && !named_icon
                && !supported_spinner
                && !supported_toggle
                && !menubar
                && !supported_navigation
                && !supported_leaf
                && !supported_combo
                && !matches!(
                    node.kind,
                    NodeKind::Root
                        | NodeKind::View(_)
                        | NodeKind::Card(_)
                        | NodeKind::ScrollArea(_)
                        // Table structure paints as ordinary flex boxes and row borders.
                        | NodeKind::Table(_)
                        | NodeKind::TableSection(_)
                        | NodeKind::TableRow(_)
                        | NodeKind::TableCell(_)
                        | NodeKind::Button(_)
                        | NodeKind::Text(_)
                        | NodeKind::TextField(_)
                )
            {
                return Err(FrameError::UnsupportedRenderer);
            }
            let t = node.transform;
            if !finite(rect)
                || !finite(clip)
                || !t.rotation.is_finite()
                || !t.scale.is_finite()
                || !t.opacity.is_finite()
            {
                return Err(FrameError::InvalidGeometry);
            }
            if t.rotation != 0.0 {
                return Err(FrameError::UnsupportedRotation);
            }
            let active = active.compose_local(NodeTransform {
                pivot: rect.center(),
                rotation: t.rotation,
                scale: t.scale,
                opacity: t.opacity,
            });
            if active.opacity <= 0.0 {
                return Err(FrameError::Invisible);
            }
            if !finite(active.affine.transform_rect_bounds(rect)) {
                return Err(FrameError::InvalidGeometry);
            }
            if menubar {
                self.menubar_transforms.insert(id, active.affine);
            }
            Ok((active, clip))
        })();
        if !root {
            self.nodes.insert(
                id,
                state.and_then(|(active, clip)| {
                    visible(active.affine.transform_rect_bounds(rect).intersect(clip))
                }),
            );
        }
        // A parent's own box can be offscreen while an overflowing child is
        // visible. Only a ScrollArea narrows its descendants' inherited clip.
        let children = state.and_then(|(active, clip)| {
            if let Some(viewport) = scroll.get(&id) {
                let clip = clip.intersect(active.affine.transform_rect_bounds(viewport.rect));
                visible(clip).map(|clip| (active, clip))
            } else {
                Ok((active, clip))
            }
        });
        for &child in &node.children {
            self.visit(tree, layout, scroll, child, children);
        }
    }
}
fn finite(rect: Rect) -> bool {
    [
        rect.origin.x,
        rect.origin.y,
        rect.size.width,
        rect.size.height,
        rect.width_end(),
        rect.height_end(),
    ]
    .iter()
    .all(|v| v.is_finite())
}
fn visible(rect: Rect) -> Result<Rect, FrameError> {
    if !finite(rect) {
        Err(FrameError::InvalidGeometry)
    } else if rect.size.width <= 0.0 || rect.size.height <= 0.0 {
        Err(FrameError::FullyClipped)
    } else {
        Ok(rect)
    }
}
