//! Bounded browser-fixture palette/focus candidate for #276.
//! Keep the built-in Checkbox's input, hit geometry and marker shapes.
use mikui_core::error::MikuiError;
use mikui_runtime::{Node, NodeId};
use mikui_wgpu::bridge::{WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable};
use mikui_wgpu::walker::HitTestEntry;
use mikui_wgpu::{Color, CornerRadii, Point, Quad, Rect, Size, Stroke};
use std::cell::Cell;

pub(super) struct CheckboxPaint {
    keyboard: Box<dyn Fn() -> bool>,
    last_focus: Cell<Option<NodeId>>,
    visible: Cell<bool>,
}

impl CheckboxPaint {
    pub(super) fn new(keyboard: impl Fn() -> bool + 'static) -> Self {
        Self {
            keyboard: Box::new(keyboard),
            last_focus: Cell::new(None),
            visible: Cell::new(false),
        }
    }

    fn focus_visible(&self, focused: Option<NodeId>) -> bool {
        // A pointer click on the same keyboard-focused control retains its
        // halo, as Chrome does. Moving to a different control by pointer
        // suppresses it, even though the DOM canvas itself stays focused.
        let same = self.last_focus.replace(focused) == focused;
        let visible = focused.is_some() && ((self.keyboard)() || (same && self.visible.get()));
        self.visible.set(visible);
        visible
    }
}

impl WgpuRenderable for CheckboxPaint {
    fn type_name(&self) -> &str {
        "checkbox"
    }

    fn render(
        &self,
        node: &Node,
        props: &serde_json::Value,
        ctx: &mut WgpuRenderCtx<'_>,
    ) -> Result<WgpuRenderOutcome, MikuiError> {
        let checked = props.get("checked").and_then(|v| v.as_bool()) == Some(true);
        let mixed = props.get("indeterminate").and_then(|v| v.as_bool()) == Some(true);
        let disabled = props.get("disabled").and_then(|v| v.as_bool()) == Some(true);
        // The real walker resolves the existing w-4 h-4 fixture utilities.
        let rect = Rect::new(
            Point::new(ctx.content_x, ctx.cursor_y),
            ctx.resolved_size.unwrap_or(Size::new(18.0, 18.0)),
        );
        let mut style = ctx.theme.checkbox();
        let visible = self.focus_visible(ctx.focused_node);
        let focused = !disabled && ctx.focused_node == Some(node.id) && visible;
        if disabled {
            style.idle_fill = style.idle_fill.multiply_alpha(0.45);
            style.checked_fill = style.checked_fill.multiply_alpha(0.45);
            style.border = style.border.multiply_alpha(0.45);
            style.indicator_fill = style.indicator_fill.multiply_alpha(0.45);
        } else if !mixed {
            let input =
                ctx.theme
                    .input_and_blend_space(focused, ctx.blend_space, ctx.current_background);
            style.idle_fill = input.fill;
            style.checked_fill = ctx.theme.tokens.primary;
            // Checked's data selector wins over focus-visible:border-ring.
            style.border = if checked {
                ctx.theme.tokens.primary
            } else {
                input.stroke
            };
        }
        let regions = mikui_wgpu::components::checkbox(ctx.scene, rect, checked, mixed, &style);
        ctx.hits.push(HitTestEntry {
            rect: regions.hit_rect,
            node: node.id,
            action: None,
            disabled,
            corner_radii: CornerRadii::all(style.corner_radius),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
        });
        ctx.cursor_y = (rect.origin.y + rect.size.height).max(ctx.cursor_y);
        if focused {
            ctx.scene.quad(Quad {
                rect: rect.expand(3.0),
                fill: Color::TRANSPARENT,
                corner_radii: CornerRadii::all(style.corner_radius + 3.0),
                stroke: Some(Stroke {
                    color: ctx.theme.tokens.primary_ring.multiply_alpha(0.5),
                    width: 3.0,
                }),
            });
        }
        Ok(WgpuRenderOutcome::ChildrenHandled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::{Checkbox, Mikui};
    use mikui_text::BitmapTextSystem;
    use mikui_wgpu::{
        walk_app_tree, BlendSpace, Primitive, WalkOptions, WgpuRendererRegistry, WgpuTheme,
    };
    use std::collections::HashMap;

    #[test]
    fn focus_tracks_internal_controls_across_trusted_input_modes() {
        let app = Mikui::new().child(Checkbox::new()).child(Checkbox::new());
        let nodes: Vec<_> = app
            .tree()
            .nodes()
            .filter(|n| {
                matches!(&n.kind,
            mikui_runtime::NodeKind::Custom { type_name, .. } if type_name == "checkbox")
            })
            .map(|n| n.id)
            .collect();
        let keyboard = std::rc::Rc::new(Cell::new(false));
        let mode = keyboard.clone();
        let paint = CheckboxPaint::new(move || mode.get());
        assert!(!paint.focus_visible(None));
        assert!(
            !paint.focus_visible(Some(nodes[0])),
            "pointer enters without halo"
        );
        keyboard.set(true);
        assert!(
            paint.focus_visible(Some(nodes[0])),
            "Space enables keyboard visibility"
        );
        keyboard.set(false);
        assert!(
            paint.focus_visible(Some(nodes[0])),
            "same-control click retains visible focus"
        );
        assert!(
            !paint.focus_visible(Some(nodes[1])),
            "different-control pointer focus hides halo"
        );
        keyboard.set(true);
        assert!(
            paint.focus_visible(Some(nodes[0])),
            "reverse Tab restores halo"
        );
        assert!(!paint.focus_visible(None), "blur resets visibility");
        keyboard.set(false);
        assert!(!paint.focus_visible(Some(nodes[0])));
    }

    #[test]
    fn candidate_preserves_hit_geometry_and_uses_state_border_precedence() {
        for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
            for checked in [false, true] {
                for mixed in [false, true] {
                    for disabled in [false, true] {
                        for keyboard in [false, true] {
                            let app = Mikui::new().child(
                                Checkbox::new()
                                    .checked(checked)
                                    .indeterminate(mixed)
                                    .disabled(disabled)
                                    .class("w-4 h-4"),
                            );
                            let node = app.tree().nodes().find(|n| matches!(&n.kind,
                                mikui_runtime::NodeKind::Custom { type_name, .. } if type_name == "checkbox")).unwrap().id;
                            let text = BitmapTextSystem::new();
                            let offsets = HashMap::new();
                            let options = WalkOptions {
                                viewport: Size::new(200.0, 100.0),
                                theme,
                                text_system: &text,
                                slug_font_id: None,
                                slug_font_id_bold: None,
                                slug_font_id_medium: None,
                                caret_visible: true,
                                focus_ring_fade_delta: 1.0,
                                scroll_offsets: &offsets,
                                hovered_node: None,
                                armed_node: None,
                                focused_node: Some(node),
                                root_backdrop: None,
                                blend_space: BlendSpace::SrgbDirect,
                            };
                            let defaults = WgpuRendererRegistry::with_defaults();
                            let before = walk_app_tree(app.tree(), &defaults, &options).unwrap();
                            let mut registry = WgpuRendererRegistry::with_defaults();
                            registry.register(CheckboxPaint::new(move || keyboard));
                            let after = walk_app_tree(app.tree(), &registry, &options).unwrap();
                            let hit = after.hit_tests.iter().find(|h| h.node == node).unwrap();
                            let original_hit =
                                before.hit_tests.iter().find(|h| h.node == node).unwrap();
                            assert_eq!(hit.rect, original_hit.rect);
                            assert_eq!(hit.rect.size, Size::new(28.0, 28.0));
                            assert_eq!(hit.disabled, disabled);
                            assert_eq!(hit.action, original_hit.action);
                            let quads: Vec<_> = after
                                .scene
                                .primitives
                                .iter()
                                .filter_map(|p| {
                                    if let Primitive::Quad(q) = p {
                                        Some(q)
                                    } else {
                                        None
                                    }
                                })
                                .collect();
                            let box_quad = quads[0];
                            assert_eq!(box_quad.rect.size, Size::new(16.0, 16.0));
                            if !mixed && !disabled {
                                assert_eq!(
                                    box_quad.fill,
                                    if checked {
                                        theme.tokens.primary
                                    } else {
                                        theme
                                            .input_and_blend_space(
                                                keyboard,
                                                BlendSpace::SrgbDirect,
                                                theme.tokens.surface,
                                            )
                                            .fill
                                    }
                                );
                                assert_eq!(
                                    box_quad.stroke.unwrap().color,
                                    if checked {
                                        theme.tokens.primary
                                    } else if keyboard {
                                        theme.tokens.input_focus_stroke
                                    } else {
                                        theme.tokens.input
                                    }
                                );
                            }
                            let rings: Vec<_> = quads
                                .iter()
                                .filter(|q| q.rect == box_quad.rect.expand(3.0))
                                .collect();
                            assert_eq!(rings.len(), usize::from(keyboard && !disabled));
                            if let Some(ring) = rings.first() {
                                assert_eq!(
                                    ring.stroke.unwrap().color,
                                    theme.tokens.primary_ring.multiply_alpha(0.5)
                                );
                                assert_eq!(ring.stroke.unwrap().width, 3.0);
                            }
                            if disabled {
                                assert_eq!(after.scene.primitives, before.scene.primitives);
                            }
                        }
                    }
                }
            }
        }
    }
}
