use mikui_core::error::MikuiError;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

use mikui_runtime::{AppTree, ClassParseError, Node, NodeId};

use super::WgpuResizable;
use crate::{
    CornerRadii, HitTestEntry, Insets, NodeLayout, Point, Rect, Scene, WgpuRenderCtx,
    WgpuRenderOutcome, WgpuRenderable, WgpuTheme,
};

pub(crate) const TYPE_NAME: &str = "resizable";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ResizePointer {
    Mouse(crate::platform::DeviceId),
    Touch(crate::platform::DeviceId, u64),
}

type PaintPanel = dyn Fn(&mut Scene, &WgpuTheme, usize, Rect);

struct Mount {
    split: WgpuResizable<ResizePointer>,
    paint: Box<PaintPanel>,
}

#[derive(Clone, Default)]
pub(crate) struct MountedResizables(Rc<RefCell<HashMap<NodeId, Mount>>>);

impl MountedResizables {
    pub(crate) fn mount(
        &self,
        tree: &mut AppTree,
        parent: NodeId,
        class: impl Into<String>,
        split: WgpuResizable<ResizePointer>,
        paint: impl Fn(&mut Scene, &WgpuTheme, usize, Rect) + 'static,
    ) -> Result<NodeId, ClassParseError> {
        let id = tree.push_custom(parent, TYPE_NAME, serde_json::Value::Null, class)?;
        self.0.borrow_mut().insert(
            id,
            Mount {
                split,
                paint: Box::new(paint),
            },
        );
        Ok(id)
    }

    pub(crate) fn sizes(&self, id: NodeId) -> Option<[f64; 2]> {
        self.0
            .borrow()
            .get(&id)
            .map(|mount| mount.split.model().sizes())
    }

    pub(crate) fn divider_rect(&self, id: NodeId) -> Option<Rect> {
        self.0.borrow().get(&id)?.split.divider_rect()
    }

    pub(crate) fn with_split(
        &self,
        id: NodeId,
        f: impl FnOnce(&mut WgpuResizable<ResizePointer>) -> bool,
    ) -> bool {
        self.0
            .borrow_mut()
            .get_mut(&id)
            .is_some_and(|mount| f(&mut mount.split))
    }

    /// Drop every mount, for a host whose tree was replaced.
    pub(crate) fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    /// Give the keys to the divider of `node`, whether or not it has a ring.
    pub(crate) fn set_focus(&self, node: Option<NodeId>) {
        for (id, mount) in self.0.borrow_mut().iter_mut() {
            mount.split.set_focused(node == Some(*id));
        }
    }

    pub(crate) fn reconcile(&self, tree: &AppTree, layouts: &[NodeLayout]) {
        self.0.borrow_mut().retain(|id, mount| {
            if tree.get(*id).is_none() {
                return false;
            }
            // A scissor can remove the divider hit while the node is still
            // laid out and owns a drag.
            if !layouts.iter().any(|layout| layout.node == *id) {
                mount.split.unmount();
            }
            true
        });
    }
}

impl WgpuRenderable for MountedResizables {
    fn type_name(&self) -> &str {
        TYPE_NAME
    }

    fn container_insets(&self, _node: &Node, _props: &serde_json::Value) -> Option<Insets> {
        Some(Insets::all(0.0))
    }

    fn render(
        &self,
        node: &Node,
        _props: &serde_json::Value,
        ctx: &mut WgpuRenderCtx<'_>,
    ) -> Result<WgpuRenderOutcome, MikuiError> {
        if let Some(mount) = self.0.borrow_mut().get_mut(&node.id) {
            let Some(size) = ctx.resolved_size else {
                mount.split.unmount();
                return Ok(WgpuRenderOutcome::ChildrenHandled);
            };
            let bounds = Rect::new(Point::new(ctx.content_x, ctx.cursor_y), size);
            let mut clip = Rect::new(Point::new(0.0, 0.0), ctx.scene.viewport);
            let mut parent = node.parent;
            while let Some(ancestor) = parent.and_then(|id| ctx.tree.get(id)) {
                if let Some(viewport) = ctx.scroll_viewports.get(&ancestor.id) {
                    clip = clip.intersect(viewport.rect);
                }
                parent = ancestor.parent;
            }
            mount.split.set_bounds(bounds, clip);
            mount.split.set_focused(ctx.focused_node == Some(node.id));
            // #1240: this walk knows its target, so the divider is solved.
            let (blend_space, backdrop) = (ctx.blend_space, ctx.current_background);
            mount.split.paint_for_blend_space(
                ctx.scene,
                ctx.theme,
                blend_space,
                backdrop,
                |scene, index, panel| {
                    (mount.paint)(scene, ctx.theme, index, panel);
                },
            );
            if let Some(rect) = mount
                .split
                .regions()
                .and_then(|regions| regions.divider_hit)
            {
                ctx.hits.push(HitTestEntry {
                    node: node.id,
                    rect,
                    action: None,
                    disabled: false,
                    corner_radii: CornerRadii::all(0.0),
                    clip_rect: None,
                    rounded_clip: None,
                    value_rect: None,
                    transform: None,
                });
            }
        }
        Ok(WgpuRenderOutcome::ChildrenHandled)
    }
}
