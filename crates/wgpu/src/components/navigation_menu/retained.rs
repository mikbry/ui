//! Retained nodes share the scene projection's control geometry and chrome.

use mikui_runtime::{AppTree, Node, NodeId, NodeKind};
use serde_json::Value;

use super::{control_regions, paint_control, NavigationTarget, ROW};
use crate::bridge::{WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable};
use crate::walker::HitTestEntry;
use crate::{ButtonState, Point, Rect, Size};
use mikui_core::error::MikuiError;

pub(crate) const MENU: &str = "navigation_menu";
pub(crate) const CONTROL: &str = "navigation_control";

pub(crate) fn props<'a>(node: &'a Node, widget: &str) -> Option<&'a Value> {
    match &node.kind {
        NodeKind::Custom { type_name, props } if type_name == widget => Some(props),
        _ => None,
    }
}

pub(crate) fn enabled(node: &Node) -> bool {
    props(node, CONTROL).is_some_and(|props| props["a11y"]["focusable"] == true)
}

fn target(props: &Value) -> Option<NavigationTarget> {
    let group = usize::try_from(props["item"].as_u64()?).ok()?;
    match props["link"].as_u64() {
        Some(index) => Some(NavigationTarget::Link {
            group,
            index: usize::try_from(index).ok()?,
        }),
        None => Some(NavigationTarget::Item(group)),
    }
}

pub(crate) fn place_controls(
    tree: &AppTree,
    geometry: &mut mikui_layout::LayoutResult,
    focused: Option<NodeId>,
    viewport_width: f32,
) {
    let menus: Vec<_> = geometry
        .iter()
        .filter_map(|(id, rect)| {
            let menu = tree.get(id)?;
            Some((menu, props(menu, MENU)?, rect))
        })
        .collect();
    for (menu, menu_props, bounds) in menus {
        let controls: Vec<_> = menu
            .children
            .iter()
            .filter_map(|&id| {
                let node = tree.get(id)?;
                let target = target(props(node, CONTROL)?)?;
                (!node.resolved.at_viewport(viewport_width).hidden).then_some((
                    target,
                    id,
                    enabled(node),
                ))
            })
            .collect();
        let focus = controls
            .iter()
            .find(|(_, id, enabled)| Some(*id) == focused && *enabled)
            .map(|(target, _, _)| *target);
        let count = menu_props["items"].as_u64().unwrap_or_default() as usize;
        let rtl = menu_props["rtl"] == true;
        let regions: std::collections::HashMap<_, _> = control_regions(
            Rect::new(
                Point::new(bounds.origin.x, bounds.origin.y),
                Size::new(bounds.size.width, bounds.size.height),
            ),
            count,
            rtl,
            controls
                .iter()
                .filter(|(_, _, enabled)| *enabled)
                .map(|(target, _, _)| *target),
            focus,
        )
        .into_iter()
        .collect();
        // Keep document order even when wide panels paint below the whole row.
        geometry.insert_leaf_children(
            menu.id,
            controls.into_iter().filter_map(|(target, id, _)| {
                let rect = regions.get(&target)?;
                Some((
                    id,
                    mikui_layout::Rect::new(
                        mikui_layout::Point::new(rect.origin.x, rect.origin.y),
                        mikui_layout::Size::new(rect.size.width, rect.size.height),
                    ),
                ))
            }),
        );
    }
}

pub(crate) struct MenuRenderer;

impl WgpuRenderable for MenuRenderer {
    fn type_name(&self) -> &str {
        MENU
    }

    fn render(
        &self,
        _: &Node,
        _: &Value,
        _: &mut WgpuRenderCtx<'_>,
    ) -> Result<WgpuRenderOutcome, MikuiError> {
        Ok(WgpuRenderOutcome::RecurseChildren)
    }
}

pub(crate) struct ControlRenderer;

impl WgpuRenderable for ControlRenderer {
    fn type_name(&self) -> &str {
        CONTROL
    }

    fn render(
        &self,
        node: &Node,
        props: &Value,
        ctx: &mut WgpuRenderCtx<'_>,
    ) -> Result<WgpuRenderOutcome, MikuiError> {
        let Some(size) = ctx.resolved_size else {
            return Ok(WgpuRenderOutcome::ChildrenHandled);
        };
        let rect = Rect::new(Point::new(ctx.content_x, ctx.cursor_y), size);
        let label = props["a11y"]["name"].as_str().unwrap_or_default();
        let expanded = props["expanded"].as_bool();
        let display = match expanded {
            Some(true) => format!("{label} −"),
            Some(false) => format!("{label} +"),
            None => label.to_owned(),
        };
        let enabled = enabled(node);
        paint_control(
            ctx.scene,
            rect,
            &display,
            expanded == Some(true) || props["current"] == true,
            !enabled,
            ctx.focused_node == Some(node.id),
            if ctx.armed_node == Some(node.id) {
                ButtonState::Active
            } else {
                ButtonState::Idle
            },
            ctx.theme,
        );
        ctx.hits.push(HitTestEntry {
            node: node.id,
            rect,
            action: None,
            disabled: !enabled,
            corner_radii: crate::CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
        });
        Ok(WgpuRenderOutcome::ChildrenHandled)
    }
}

pub(crate) fn measure(
    props: &Value,
    style: &mikui_runtime::ResolvedStyle,
    offered: Option<f32>,
) -> mikui_layout::Measured {
    let rows = props["rows"].as_u64().unwrap_or_default() as f32;
    mikui_layout::Measured::new(
        mikui_layout::explicit_width_px(style)
            .or(offered)
            .unwrap_or(120.0),
        mikui_layout::explicit_height_px(style).unwrap_or(rows * ROW),
    )
}

#[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
pub(crate) mod mount;

#[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
fn control_props(model: &super::NavigationMenu, target: NavigationTarget) -> Value {
    let (item, link_index) = match target {
        NavigationTarget::Item(item) => (item, None),
        NavigationTarget::Link { group, index } => (group, Some(index)),
    };
    let link = model.link(target);
    let disclosure = link.is_none();
    let enabled = model.contains(target);
    serde_json::json!({
        "item": item,
        "link": link_index,
        "expanded": disclosure.then(|| model.open_group() == Some(item)),
        "current": link.is_some_and(|link| link.current),
        "a11y": {
            "role": if disclosure { "button" } else { "link" },
            "name": model.label(target),
            "focusable": enabled,
            "disabled": !enabled,
            "actions": if enabled { &["press"][..] } else { &[][..] },
        },
    })
}
