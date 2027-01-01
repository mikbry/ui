//! Compact presentation of the retained chart, including the series picker.

use mikui_core::components::chart::{
    format_number, ChartDisplay, ChartIndicator, ChartModel, ChartTooltip,
};
use mikui_runtime::{Direction, Node};

use super::{curve, fill, rect};
use crate::bridge::{WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable};
use crate::scene::{Quad, Stroke, Text};
use crate::types::{Color, CornerRadii, FontWeight, Point, Rect, TextAlign};
use crate::walker::HitTestEntry;

const TOOLTIP_WIDTH: f32 = 152.0;
const ROW_HEIGHT: f32 = 20.0;

pub(crate) struct ChartTooltipRenderer;

fn color(rgb: [u8; 3]) -> Color {
    let [r, g, b] = rgb.map(|channel| f32::from(channel) / 255.0);
    Color::from_srgb(r, g, b)
}

fn tooltip_height(payload: &ChartTooltip) -> f32 {
    12.0 + ROW_HEIGHT * (payload.items.len() + usize::from(payload.label.is_some())) as f32
}

pub(super) fn measure_tooltip(
    props: &serde_json::Value,
    available: Option<f32>,
) -> mikui_layout::Measured {
    ChartTooltip::from_props(props).map_or_else(
        || mikui_layout::Measured::new(0.0, 0.0),
        |payload| {
            mikui_layout::Measured::new(
                available.unwrap_or(TOOLTIP_WIDTH).min(TOOLTIP_WIDTH),
                tooltip_height(&payload),
            )
        },
    )
}

impl WgpuRenderable for ChartTooltipRenderer {
    fn type_name(&self) -> &str {
        "chart_tooltip"
    }

    fn render(
        &self,
        node: &Node,
        props: &serde_json::Value,
        ctx: &mut WgpuRenderCtx<'_>,
    ) -> Result<WgpuRenderOutcome, mikui_core::error::MikuiError> {
        if let (Some(size), Some(payload)) = (ctx.resolved_size, ChartTooltip::from_props(props)) {
            let rtl = ctx.tree.direction(node.id) == Direction::Rtl;
            paint_tooltip(
                ctx,
                &payload,
                rect(ctx.content_x, ctx.cursor_y, size.width, size.height),
                rtl,
            );
        }
        Ok(WgpuRenderOutcome::ChildrenHandled)
    }
}

#[derive(Clone, Copy)]
struct LabelStyle {
    size: f32,
    align: TextAlign,
    weight: FontWeight,
    ink: Color,
}

fn label(ctx: &mut WgpuRenderCtx<'_>, value: impl Into<String>, bounds: Rect, recipe: LabelStyle) {
    ctx.scene.text(Text {
        rect: bounds,
        content: value.into(),
        style: crate::types::TextStyle {
            font_size_px: recipe.size,
            line_height_px: bounds.size.height,
            align: recipe.align,
            weight: recipe.weight,
            color: recipe.ink,
            ..ctx.theme.body_style()
        },
    });
}

fn paint_tooltip(ctx: &mut WgpuRenderCtx<'_>, payload: &ChartTooltip, bounds: Rect, rtl: bool) {
    ctx.scene.quad(Quad {
        rect: bounds,
        fill: ctx.theme.tokens.surface,
        corner_radii: CornerRadii::all(8.0),
        stroke: Some(Stroke {
            color: ctx.theme.tokens.border,
            width: 1.0,
        }),
    });
    let mut y = bounds.origin.y + 6.0;
    let x = bounds.origin.x + 10.0;
    let width = (bounds.size.width - 20.0).max(0.0);
    let recipe = LabelStyle {
        size: 12.0,
        align: if rtl {
            TextAlign::End
        } else {
            TextAlign::Start
        },
        weight: FontWeight::Regular,
        ink: ctx.theme.tokens.body_foreground,
    };
    if let Some(title) = &payload.label {
        label(
            ctx,
            title,
            rect(x, y, width, ROW_HEIGHT),
            LabelStyle {
                weight: FontWeight::Medium,
                ..recipe
            },
        );
        y += ROW_HEIGHT;
    }
    let value_width = width.min(42.0);
    let name_width = (width - value_width - 16.0).max(0.0);
    for item in &payload.items {
        let marker_x = if rtl { x + width - 10.0 } else { x };
        let marker = color(item.color);
        match payload.indicator {
            ChartIndicator::Dot => {
                fill(ctx.scene, rect(marker_x, y + 5.0, 10.0, 10.0), marker, 2.0)
            }
            ChartIndicator::Line => fill(
                ctx.scene,
                rect(marker_x + 3.0, y + 3.0, 4.0, 14.0),
                marker,
                2.0,
            ),
            ChartIndicator::Dashed => {
                for offset in [3.0, 8.0, 13.0] {
                    fill(
                        ctx.scene,
                        rect(marker_x + 4.0, y + offset, 2.0, 3.0),
                        marker,
                        0.0,
                    );
                }
            }
        }
        let (name_x, value_x) = if rtl {
            (x + value_width, x)
        } else {
            (x + 16.0, x + width - value_width)
        };
        label(
            ctx,
            &item.name,
            rect(name_x, y, name_width, ROW_HEIGHT),
            LabelStyle {
                ink: ctx.theme.tokens.muted_foreground,
                ..recipe
            },
        );
        label(
            ctx,
            format_number(item.value),
            rect(value_x, y, value_width, ROW_HEIGHT),
            LabelStyle {
                align: TextAlign::End,
                ..recipe
            },
        );
        y += ROW_HEIGHT;
    }
}

fn hit(ctx: &mut WgpuRenderCtx<'_>, node: &Node, bounds: Rect, plot: Option<Rect>) {
    ctx.hits.push(HitTestEntry {
        node: node.id,
        rect: bounds,
        action: None,
        disabled: false,
        corner_radii: CornerRadii::all(0.0),
        clip_rect: None,
        rounded_clip: None,
        transform: None,
        value_rect: plot,
    });
}

fn summary(
    ctx: &mut WgpuRenderCtx<'_>,
    chart: &ChartModel,
    title: &str,
    bounds: Rect,
    picker: Rect,
) {
    let theme = &ctx.theme.tokens;
    let body = LabelStyle {
        size: 14.0,
        align: TextAlign::Start,
        weight: FontWeight::Regular,
        ink: theme.body_foreground,
    };
    label(
        ctx,
        &chart.title,
        rect(
            bounds.origin.x + 16.0,
            bounds.origin.y + 11.0,
            (bounds.size.width - 32.0).max(0.0),
            20.0,
        ),
        LabelStyle {
            weight: FontWeight::Medium,
            ..body
        },
    );
    label(
        ctx,
        title,
        rect(
            bounds.origin.x + 16.0,
            bounds.origin.y + 33.0,
            (bounds.size.width - 32.0).max(0.0),
            20.0,
        ),
        LabelStyle {
            size: 12.0,
            ink: theme.muted_foreground,
            ..body
        },
    );
    let count = chart.data.series().len();
    let width = picker.size.width / count as f32;
    let divider = theme.border;
    let muted = theme.muted_foreground;
    let active = theme.muted.multiply_alpha(0.55);
    for (column, series) in chart.data.series().iter().enumerate() {
        let x = picker.origin.x + column as f32 * width;
        if column == chart.active_series {
            fill(
                ctx.scene,
                rect(x, picker.origin.y, width, picker.size.height),
                active,
                0.0,
            );
        }
        if column > 0 {
            fill(
                ctx.scene,
                rect(x, picker.origin.y, 1.0, picker.size.height),
                divider,
                0.0,
            );
        }
        let inset = width.min(12.0);
        let label_width = (width - inset * 2.0).max(0.0);
        label(
            ctx,
            &series.label,
            rect(x + inset, picker.origin.y + 7.0, label_width, 16.0),
            LabelStyle {
                size: 12.0,
                ink: muted,
                ..body
            },
        );
        label(
            ctx,
            format_number(series.values.iter().sum()),
            rect(x + inset, picker.origin.y + 24.0, label_width, 22.0),
            LabelStyle {
                size: 18.0,
                weight: FontWeight::Bold,
                ..body
            },
        );
    }
    for y in [picker.origin.y, picker.height_end()] {
        fill(
            ctx.scene,
            rect(picker.origin.x, y, picker.size.width, 1.0),
            divider,
            0.0,
        );
    }
}

fn legend(ctx: &mut WgpuRenderCtx<'_>, chart: &ChartModel, bounds: Rect, rtl: bool) {
    let count = chart.data.series().len();
    let width = (bounds.size.width / count as f32).min(80.0);
    let start = bounds.center().x - width * count as f32 * 0.5;
    let y = bounds.origin.y;
    let style = LabelStyle {
        size: 12.0,
        align: if rtl {
            TextAlign::End
        } else {
            TextAlign::Start
        },
        weight: FontWeight::Regular,
        ink: ctx.theme.tokens.body_foreground,
    };
    for (column, series) in chart.data.series().iter().enumerate() {
        let column = if rtl { count - 1 - column } else { column };
        let x = start + width * column as f32;
        let marker_x = if rtl { x + width - 8.0 } else { x };
        fill(
            ctx.scene,
            rect(marker_x, y + 5.0, 8.0, 8.0),
            color(series.color),
            2.0,
        );
        label(
            ctx,
            &series.label,
            rect(
                if rtl { x } else { x + 12.0 },
                y,
                (width - 12.0).max(0.0),
                18.0,
            ),
            style,
        );
    }
}

pub(super) fn paint(
    ctx: &mut WgpuRenderCtx<'_>,
    node: &Node,
    bounds: Rect,
    chart: &ChartModel,
    display: &ChartDisplay,
    tooltip_dismissed: bool,
) {
    let rtl = ctx.tree.direction(node.id) == Direction::Rtl;
    let margin = if display.summary.is_some() { 16.0 } else { 5.0 };
    let x = bounds.origin.x + margin;
    let width = bounds.size.width - 2.0 * margin;
    let top = bounds.origin.y
        + if display.summary.is_some() {
            133.0
        } else {
            5.0
        };
    let height = bounds.height_end()
        - top
        - 5.0
        - if display.axis { 28.0 } else { 0.0 }
        - if display.legend { 20.0 } else { 0.0 };
    if width <= 0.0 || height <= 0.0 {
        return;
    }
    let plot = rect(x, top, width, height);
    let picker = rect(x, bounds.origin.y + 64.0, width, 54.0);
    let data = &chart.data;
    let zero = top + height * data.y(0.0);
    let ink = ctx.theme.tokens.body_foreground;
    let focused = ctx.focused_node == Some(node.id);
    let has_cursor =
        display.tooltip && !tooltip_dismissed && (focused || ctx.hovered_node == Some(node.id));
    let center = x + chart.center(chart.selected, rtl) * width;
    ctx.scene.push_clip(bounds);
    if let Some(description) = &display.summary {
        summary(ctx, chart, description, bounds, picker);
        hit(ctx, node, picker, Some(plot));
    }
    if display.grid {
        for frac in [0.0, 0.25, 0.5, 0.75, 1.0] {
            fill(
                ctx.scene,
                rect(x, top + height * frac, width, 1.0),
                ink.multiply_alpha(0.12),
                0.0,
            );
        }
    }
    if has_cursor {
        let band = data.band() * width;
        fill(
            ctx.scene,
            rect(center - band * 0.5, top, band, height),
            ink.multiply_alpha(0.09),
            0.0,
        );
    }
    for column in chart.visible_series() {
        let series = &data.series()[column];
        if chart.kind == mikui_core::headless::ChartKind::Bar {
            let radius = if display.rounded_bars { 4.0 } else { 0.0 };
            for (row, value) in series.values.iter().enumerate() {
                let (left, bar_width) = chart.bar(row, column, rtl);
                let y = top + data.y(*value) * height;
                fill(
                    ctx.scene,
                    rect(
                        x + left * width,
                        y.min(zero),
                        bar_width * width,
                        (y - zero).abs(),
                    ),
                    color(chart.mark_color(row, column)),
                    radius,
                );
            }
        } else {
            let points: Vec<_> = chart
                .curve
                .points(data, column)
                .into_iter()
                .map(|(px, py)| {
                    Point::new(
                        x + (if rtl { 1.0 - px } else { px }) * width,
                        top + py * height,
                    )
                })
                .collect();
            if points.len() > 1 {
                curve(
                    ctx.scene,
                    plot,
                    &points,
                    color(series.color),
                    (chart.kind == mikui_core::headless::ChartKind::Area).then_some(zero),
                );
            }
        }
    }
    if display.axis {
        let band = width * data.band();
        let stride = (37.0 / band).ceil().max(1.0) as usize;
        let label_width = width.min((band * stride as f32).max(38.0));
        for row in (0..data.categories().len()).step_by(stride) {
            let left = (chart.center(row, rtl) * width - label_width * 0.5)
                .clamp(0.0, width - label_width);
            label(
                ctx,
                chart.tick(row),
                rect(x + left, plot.height_end() + 6.0, label_width, 16.0),
                LabelStyle {
                    size: 12.0,
                    align: TextAlign::Center,
                    weight: FontWeight::Regular,
                    ink: ctx.theme.tokens.muted_foreground,
                },
            );
        }
    }
    if display.legend {
        legend(
            ctx,
            chart,
            rect(x, bounds.height_end() - 23.0, width, 18.0),
            rtl,
        );
    }
    if focused {
        crate::components::button::emit_focus_ring(
            ctx.scene,
            bounds,
            4.0,
            crate::components::halo_color(
                ctx.theme.tokens.primary_ring.multiply_alpha(0.5),
                ctx.current_background,
                ctx.blend_space,
            ),
        );
    }
    if has_cursor {
        let tooltip_width = width.min(TOOLTIP_WIDTH);
        let x = (center + 8.0).min(plot.width_end() - tooltip_width).max(x);
        let payload = chart.tooltip(chart.selected);
        let tooltip_bounds = rect(x, top + 16.0, tooltip_width, tooltip_height(&payload));
        paint_tooltip(ctx, &payload, tooltip_bounds, rtl);
    }
    ctx.scene.pop_clip();
    hit(ctx, node, plot, None);
}
