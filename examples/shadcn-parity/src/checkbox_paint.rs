//! Bounded browser-fixture palette/focus candidate for #276.
//! Keep the built-in Checkbox's input and hit geometry. Indicator changes
//! require a second, explicit opt-in beside the measured palette.
use mikui_core::error::MikuiError;
use mikui_graphics::bridge::{WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable};
use mikui_graphics::walker::HitTestEntry;
use mikui_graphics::{Color, CornerRadii, Point, Quad, Rect, Size, Stroke};
use mikui_runtime::{Node, NodeId};
use std::cell::Cell;

pub(super) struct CheckboxPaint {
    keyboard: Box<dyn Fn() -> bool>,
    last_focus: Cell<Option<NodeId>>,
    visible: Cell<bool>,
    reference_indicator: bool,
}

impl CheckboxPaint {
    pub(super) fn new(keyboard: impl Fn() -> bool + 'static) -> Self {
        Self {
            keyboard: Box::new(keyboard),
            last_focus: Cell::new(None),
            visible: Cell::new(false),
            reference_indicator: false,
        }
    }

    pub(super) fn with_reference_indicator(mut self, enabled: bool) -> Self {
        self.reference_indicator = enabled;
        self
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
        } else if !mixed || self.reference_indicator {
            let input =
                ctx.theme
                    .input_and_blend_space(focused, ctx.blend_space, ctx.current_background);
            style.idle_fill = input.fill;
            style.checked_fill = ctx.theme.tokens.primary;
            // Checked's data selector wins over focus-visible:border-ring.
            style.border = if checked && !mixed {
                ctx.theme.tokens.primary
            } else {
                input.stroke
            };
        }
        let regions = if self.reference_indicator && !disabled {
            // The pinned component renders the same Lucide CheckIcon in
            // Radix's mixed state, but only data-state=checked selects the
            // primary fill/foreground. Do not invent a reference dash.
            if checked && !mixed {
                style.idle_fill = style.checked_fill;
            }
            let regions =
                mikui_graphics::components::checkbox(ctx.scene, rect, false, false, &style);
            if checked || mixed {
                reference_check(
                    ctx.scene,
                    rect,
                    if mixed {
                        ctx.theme.tokens.body_foreground
                    } else {
                        ctx.theme.tokens.primary_foreground
                    },
                );
            }
            regions
        } else {
            mikui_graphics::components::checkbox(ctx.scene, rect, checked, mixed, &style)
        };
        ctx.hits.push(HitTestEntry {
            rect: regions.hit_rect,
            node: node.id,
            action: None,
            disabled,
            corner_radii: CornerRadii::all(style.corner_radius),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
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

fn reference_check(scene: &mut mikui_graphics::Scene, rect: Rect, color: Color) {
    use mikui_vector2d::{Bounds, FillRule, LineCap, LineJoin, PathCommand, Vec2, VectorPath};
    use std::sync::{Arc, OnceLock};
    // lucide-react 0.468.0: <path d="M20 6 9 17l-5-5"/>, viewBox 0 0 24 24,
    // stroke-width=2, round caps/joins. Y-up path, centered 14px SVG box.
    static CHECK: OnceLock<Arc<VectorPath>> = OnceLock::new();
    let path = CHECK.get_or_init(|| {
        Arc::new(VectorPath::new(
            vec![
                PathCommand::MoveTo(Vec2::new(20.0, -6.0)),
                PathCommand::LineTo(Vec2::new(9.0, -17.0)),
                PathCommand::LineTo(Vec2::new(4.0, -12.0)),
            ],
            FillRule::NonZero,
            Bounds::new(Vec2::new(4.0, -17.0), Vec2::new(20.0, -6.0)),
        ))
    });
    scene.vector_path(mikui_graphics::PlacedVectorPath {
        path: path.clone(),
        stroke: Some(mikui_vector2d::Stroke {
            width_px: 2.0,
            cap: LineCap::Round,
            join: LineJoin::Round,
            dash: None,
        }),
        stroke_color: color,
        fill_color: None,
        origin_px: [
            rect.origin.x + (rect.size.width - 14.0) * 0.5,
            rect.origin.y + (rect.size.height - 14.0) * 0.5,
        ],
        scale_px_per_unit: 14.0 / 24.0,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::{Checkbox, Mikui};
    use mikui_graphics::{
        walk_app_tree, BlendSpace, Primitive, WalkOptions, WgpuRendererRegistry, WgpuTheme,
    };
    use mikui_text::BitmapTextSystem;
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
        for (theme, reference) in [
            (WgpuTheme::light(), false),
            (WgpuTheme::light(), true),
            (WgpuTheme::dark(), false),
            (WgpuTheme::dark(), true),
        ] {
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
                            registry.register(
                                CheckboxPaint::new(move || keyboard)
                                    .with_reference_indicator(reference),
                            );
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
                            if (!mixed || reference) && !disabled {
                                assert_eq!(
                                    box_quad.fill,
                                    if checked && !mixed {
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
                                    if checked && !mixed {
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
                            let markers: Vec<_> = after
                                .scene
                                .primitives
                                .iter()
                                .filter_map(|p| {
                                    if let Primitive::VectorPath(path) = p {
                                        Some(path)
                                    } else {
                                        None
                                    }
                                })
                                .collect();
                            assert_eq!(
                                markers.len(),
                                usize::from(reference && !disabled && (checked || mixed))
                            );
                            if let Some(marker) = markers.first() {
                                assert_eq!(
                                    marker.stroke_color,
                                    if mixed {
                                        theme.tokens.body_foreground
                                    } else {
                                        theme.tokens.primary_foreground
                                    }
                                );
                                assert_eq!(marker.fill_color, None);
                                assert_eq!(
                                    marker.origin_px,
                                    [box_quad.rect.origin.x + 1.0, box_quad.rect.origin.y + 1.0]
                                );
                                assert_eq!(marker.scale_px_per_unit, 14.0 / 24.0);
                                let stroke = marker.stroke.as_ref().unwrap();
                                assert_eq!(stroke.width_px, 2.0);
                                assert_eq!(stroke.cap, mikui_vector2d::LineCap::Round);
                                assert_eq!(stroke.join, mikui_vector2d::LineJoin::Round);
                                assert_eq!(
                                    marker.path.commands,
                                    vec![
                                        mikui_vector2d::PathCommand::MoveTo(
                                            mikui_vector2d::Vec2::new(20.0, -6.0)
                                        ),
                                        mikui_vector2d::PathCommand::LineTo(
                                            mikui_vector2d::Vec2::new(9.0, -17.0)
                                        ),
                                        mikui_vector2d::PathCommand::LineTo(
                                            mikui_vector2d::Vec2::new(4.0, -12.0)
                                        ),
                                    ]
                                );
                                assert_eq!(quads.len(), 1 + usize::from(keyboard));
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
