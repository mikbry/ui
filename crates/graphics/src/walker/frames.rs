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
//! This supports built-in View/Card/ScrollArea/Table/Button/Text/TextField/Textarea/Checkbox/Progress/Slider/Chart/Spinner
//! plus named images and the retained Sidebar, Popover, Menubar and Navigation Menu
//! with zero rotation.
//! Other renderers may introduce scopes. They and all rotations fail closed,
//! including quarter turns.
//! No native API, second layout, semantics tree or owner/session authority is
//! added. Hosts must bind this owned snapshot to their tree/window incarnation
//! and publication generation, then convert it through their actual view.

use std::{collections::HashMap, sync::Arc};

use mikui_core::components::view_input::EditorProjection;
use mikui_runtime::{AppTree, NodeId, NodeKind};

use crate::components::ScrollAreaViewport;
use crate::types::{
    ActiveTransform, Affine2, CornerRadii, NodeTransform, Point, Primitive, Rect, Scene, Size,
};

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

/// Where a node's paint starts in the scene.
#[derive(Clone, Copy, Debug)]
struct PaintMark {
    node: NodeId,
    /// A list painted after the card it was lifted out of.
    floating: bool,
    at: usize,
}

/// The marks of one walk, or of one cached subtree, relative to its start.
/// Only a walk that captures a snapshot keeps them.
#[derive(Clone, Debug, Default)]
pub(super) struct PaintMarks {
    kept: bool,
    marks: Vec<PaintMark>,
}

impl PaintMarks {
    pub(super) fn new(kept: bool) -> Self {
        Self {
            kept,
            marks: Vec::new(),
        }
    }

    pub(super) fn len(&self) -> usize {
        self.marks.len()
    }

    #[cfg(all(test, native_shell))]
    pub(super) fn kept(&self) -> bool {
        self.kept
    }

    /// A subtree cached without marks cannot stand in a walk that keeps them.
    pub(super) fn serve(&self, walk: &Self) -> bool {
        self.kept || !walk.kept
    }

    /// `node` is painted next.
    pub(super) fn record(&mut self, node: NodeId, floating: bool, scene: &Scene) {
        if self.kept {
            let at = scene.primitives.len();
            self.marks.push(PaintMark { node, floating, at });
        }
    }

    /// A cached range is appended to `scene` next.
    pub(super) fn replay(&mut self, cached: &Self, scene: &Scene) {
        if self.kept {
            let base = scene.primitives.len();
            self.marks
                .extend(cached.marks.iter().map(|&mark| PaintMark {
                    at: base + mark.at,
                    ..mark
                }));
        }
    }

    /// The marks from `from` on, relative to the primitive `start`.
    pub(super) fn since(&self, from: usize, start: usize) -> Self {
        let marks = self.marks[from..].iter().map(|&mark| PaintMark {
            at: mark.at - start,
            ..mark
        });
        Self {
            kept: self.kept,
            marks: marks.collect(),
        }
    }
}

/// Every clip in force at one place in the scene, on screen.
#[derive(Clone, Debug)]
pub(crate) struct PaintClip {
    rect: Rect,
    /// Rounded masks. One under a rotation counts as its bounding box only.
    rounded: Arc<Vec<(Rect, CornerRadii)>>,
}

#[allow(dead_code)] // Read where an accessibility host is compiled.
impl PaintClip {
    /// The bounds of what shows of `rect`, if anything does.
    pub(crate) fn cut(&self, rect: Rect) -> Option<Rect> {
        let shown = rect.intersect(self.rect);
        (shown.size.width > 0.0
            && shown.size.height > 0.0
            && super::inside_rounded(&self.rounded, shown))
        .then_some(shown)
    }
}

/// Absolute overlay clips bypass their ordinary ancestors' scroll and transforms.
#[derive(Debug)]
pub(super) struct OverlayFrames {
    pub sidebar: Option<NodeId>,
    pub viewport: Rect,
}

/// A tooltip as painted: its node, what shows of it, and the place in the
/// scene where its paint starts.
pub(crate) type PaintedTooltip = (NodeId, Rect, usize);

/// Owned geometry, frozen before the walk's source tree can change.
#[derive(Debug)]
pub struct FrameSnapshot {
    viewport: Size,
    nodes: HashMap<NodeId, Result<Rect, FrameError>>,
    // Only the built-in Combobox may expose its retained editor.
    combobox_geometry: bool,
    navigation_geometry: bool,
    checkbox_geometry: bool,
    textarea_geometry: bool,
    toggle_geometry: [bool; 2],
    slider_geometry: bool,
    progress_geometry: bool,
    chart_geometry: bool,
    menubar_geometry: bool,
    pub(crate) menubar_transforms: HashMap<NodeId, crate::types::Affine2>,
    /// The paint clip on screen around each painted node.
    clips: HashMap<NodeId, PaintClip>,
    /// The same around each list lifted out of its card, where it was painted.
    floating_clips: HashMap<NodeId, PaintClip>,
    /// Transparent editors, by the view that shows each one.
    shown_by: HashMap<NodeId, NodeId>,
    /// Where in the scene each node, and each lifted list, starts to paint.
    painted_at: HashMap<(NodeId, bool), usize>,
    spinner_geometry: bool,
    overlays: OverlayFrames,
    /// Tooltips painted outside the layout, by their tooltip node.
    pub(crate) tooltips: Vec<PaintedTooltip>,
    /// Hover Card previews, painted after the layout.
    pub(crate) hover_cards: Vec<super::hover_card::PaintedCard>,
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

    /// The clip on screen in force where `node` was painted, or its list when
    /// that was lifted out of its card.
    #[allow(dead_code)] // Read where an accessibility host is compiled.
    pub(crate) fn paint_clip(&self, node: NodeId, floating: bool) -> Option<&PaintClip> {
        let node = self.shown_by(node).unwrap_or(node);
        floating
            .then(|| self.floating_clips.get(&node))
            .flatten()
            .or_else(|| self.clips.get(&node))
    }

    /// The view whose frame stands in for this transparent editor's.
    pub(crate) fn shown_by(&self, editor: NodeId) -> Option<NodeId> {
        self.shown_by.get(&editor).copied()
    }

    #[allow(dead_code)] // Read where an accessibility host is compiled.
    pub(crate) fn painted_at(&self, node: NodeId, floating: bool) -> Option<usize> {
        let lifted = floating.then(|| self.painted_at.get(&(node, true)));
        let found = lifted
            .flatten()
            .or_else(|| self.painted_at.get(&(node, false)));
        found.copied()
    }

    /// Read from the finished scene the clip in force at each mark: every open
    /// clip as it stood when pushed, a rotated one as its bounding box.
    pub(super) fn record_clips(&mut self, scene: &Scene, marks: &PaintMarks) {
        let mut marks = marks.marks.clone();
        marks.sort_by_key(|mark| mark.at);
        let mut marks = marks.into_iter().peekable();
        let viewport = Rect::new(Point::new(0.0, 0.0), self.viewport);
        let mut transforms = vec![ActiveTransform::IDENTITY];
        let outermost = PaintClip {
            rect: viewport,
            rounded: Arc::default(),
        };
        let mut clips = vec![outermost.clone()];
        for at in 0..=scene.primitives.len() {
            let active = transforms
                .last()
                .copied()
                .unwrap_or(ActiveTransform::IDENTITY);
            let clip = clips.last().unwrap_or(&outermost).clone();
            while let Some(mark) = marks.next_if(|mark| mark.at == at) {
                self.painted_at.insert((mark.node, mark.floating), at);
                if mark.floating {
                    self.floating_clips.insert(mark.node, clip.clone());
                } else {
                    self.clips.insert(mark.node, clip.clone());
                }
            }
            match scene.primitives.get(at) {
                Some(Primitive::PushTransform(local)) => {
                    transforms.push(active.compose_local(*local));
                }
                Some(Primitive::PopTransform) => {
                    transforms.pop();
                }
                Some(Primitive::PushClip(rect)) => clips.push(PaintClip {
                    rect: active
                        .affine
                        .transform_rect_bounds(*rect)
                        .intersect(clip.rect),
                    ..clip
                }),
                Some(Primitive::PushClipRounded(rect, radii)) => {
                    let Affine2 { a, b, .. } = active.affine;
                    let shown = active.affine.transform_rect_bounds(*rect);
                    let mut rounded = clip.rounded;
                    if b == 0.0 {
                        let scale = a.abs();
                        let radii = CornerRadii {
                            top_left: radii.top_left * scale,
                            top_right: radii.top_right * scale,
                            bottom_right: radii.bottom_right * scale,
                            bottom_left: radii.bottom_left * scale,
                        };
                        Arc::make_mut(&mut rounded).push((shown, radii));
                    }
                    clips.push(PaintClip {
                        rect: shown.intersect(clip.rect),
                        rounded,
                    });
                }
                Some(Primitive::PushSelectionPass(..)) => clips.push(clip),
                Some(Primitive::PopClip) => {
                    clips.pop();
                }
                _ => {}
            }
        }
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
            textarea_geometry: registry.textarea_geometry,
            toggle_geometry: registry.toggle_geometry,
            slider_geometry: registry.slider_geometry,
            progress_geometry: registry.progress_geometry,
            chart_geometry: registry.chart_geometry,
            menubar_geometry,
            menubar_transforms: HashMap::new(),
            clips: HashMap::new(),
            shown_by: HashMap::new(),
            floating_clips: HashMap::new(),
            painted_at: HashMap::new(),
            spinner_geometry: registry.spinner_geometry,
            overlays,
            nodes: HashMap::new(),
            tooltips: Vec::new(),
            hover_cards: Vec::new(),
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
            let (active, clip) = if mikui_runtime::view_geometry::is_overlay(tree, id) {
                let viewport = Rect::new(Point::new(0.0, 0.0), self.viewport);
                let clip = visible(rect.intersect(self.overlays.viewport).intersect(viewport))?;
                (ActiveTransform::IDENTITY, clip)
            } else {
                inherited?
            };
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
                        || (type_name == "textarea" && self.textarea_geometry)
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
                        | NodeKind::TableCaption(_)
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
        // A projected editor is transparent and its view shows the text, as
        // the slots of a one-time code do. Nothing else transparent is shown.
        if let Some(projection) = tree
            .binding::<EditorProjection>(id)
            .filter(|projection| projection.root() == id)
        {
            let editor = projection.editor;
            if self.nodes.get(&editor) == Some(&Err(FrameError::Invisible)) {
                self.nodes.insert(editor, self.get(id));
                self.shown_by.insert(editor, id);
            }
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

#[cfg(test)]
mod tests {
    use super::super::{walk_app_tree_windowed_with_snapshot, WalkCache, WalkOptions, WalkPaint};
    use super::*;
    use mikui_core::components::{Button, Mikui, ScrollArea};

    /// Only a walk that captures a snapshot marks nodes, and a subtree cached
    /// by one that did not is walked again for it.
    #[test]
    fn a_snapshot_has_every_clip_after_a_walk_without_one() {
        let area = ScrollArea::new().class("h-24").child(Button::new("Copy"));
        let mut core = Mikui::new().child(area);
        let button = core
            .tree()
            .nodes()
            .find(|node| matches!(node.kind, NodeKind::Button(_)))
            .unwrap()
            .id;
        let (text_system, offsets) = (mikui_text::BitmapTextSystem::new(), HashMap::new());
        let options = WalkOptions {
            viewport: Size::new(400., 600.),
            theme: crate::theme::WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &offsets,
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: crate::BlendSpace::Linear,
        };
        let registry = crate::bridge::WgpuRendererRegistry::with_defaults();
        let mut cache = WalkCache::new();
        let mut walk = |snapshot: Option<&mut Option<super::super::WalkSnapshot>>| {
            walk_app_tree_windowed_with_snapshot(
                core.tree_mut(),
                &registry,
                &options,
                Some(&mut cache),
                false,
                WalkPaint::default(),
                snapshot,
            )
            .unwrap()
            .1
        };
        walk(None);
        assert!(walk(None).reused > 0);
        let clip = |walked: Option<super::super::WalkSnapshot>| {
            let frames = walked.unwrap().frames;
            frames.paint_clip(button, false).map(|clip| clip.rect)
        };
        let (mut first, mut replayed) = (None, None);
        walk(Some(&mut first));
        assert!(walk(Some(&mut replayed)).reused > 0);
        let first = clip(first).expect("the button's clip");
        assert!(first.size.height <= 96., "{first:?}");
        assert_eq!(clip(replayed), Some(first));
        // Marks do no harm to a walk that has no use for them.
        assert!(walk(None).reused > 0);
    }
}
