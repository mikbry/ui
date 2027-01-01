use crate::bridge::{WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable};
use crate::scene::{Quad, Scene, Stroke, Text};
use crate::types::{Color, CornerRadii, Point, Rect, Size, TextAlign};
use crate::walker::HitTestEntry;
use mikui_core::components::chart::model;
use mikui_core::headless::ChartKind;

mod compact;
pub(crate) use compact::ChartTooltipRenderer;

pub(crate) fn measure_tooltip(
    props: &serde_json::Value,
    available: Option<f32>,
) -> mikui_layout::Measured {
    compact::measure_tooltip(props, available)
}

pub(crate) struct ChartRenderer;

pub(crate) fn measure(
    style: &mikui_runtime::ResolvedStyle,
    available: Option<f32>,
    props: &serde_json::Value,
) -> mikui_layout::Measured {
    let width = available.unwrap_or(320.).max(0.);
    let width = mikui_layout::explicit_width_px(style)
        .unwrap_or(width)
        .min(width);
    let series = props["series"].as_array().map_or(0, Vec::len);
    let height = if props["display"].is_object() {
        (width * 0.5625).max(200.0)
            + if props["display"]["summary"].is_string() {
                124.0
            } else {
                0.0
            }
    } else {
        (width * 0.45).clamp(106., 200.) + 66. + 18. * series as f32
    };
    mikui_layout::Measured::new(
        width,
        mikui_layout::explicit_height_px(style).unwrap_or(height),
    )
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(Point::new(x, y), Size::new(w, h))
}

fn fill(scene: &mut Scene, rect: Rect, color: Color, radius: f32) {
    if rect.size.width > 0. && rect.size.height > 0. {
        scene.quad(Quad {
            rect,
            fill: color,
            corner_radii: CornerRadii::all(radius.min(rect.size.width.min(rect.size.height) * 0.5)),
            stroke: None,
        });
    }
}

fn label(ctx: &mut WgpuRenderCtx<'_>, text: String, bounds: Rect, align: TextAlign) {
    let mut style = ctx.theme.body_style();
    style.font_size_px = 12.;
    style.line_height_px = 16.;
    style.align = align;
    style.color = ctx.current_foreground;
    ctx.scene.text(Text {
        rect: bounds,
        content: text,
        style,
    });
}

impl WgpuRenderable for ChartRenderer {
    fn type_name(&self) -> &str {
        "chart"
    }
    fn render(
        &self,
        node: &mikui_runtime::Node,
        props: &serde_json::Value,
        ctx: &mut WgpuRenderCtx<'_>,
    ) -> Result<WgpuRenderOutcome, mikui_core::error::MikuiError> {
        let (Some(size), Some(chart)) = (ctx.resolved_size, model(props)) else {
            return Ok(WgpuRenderOutcome::ChildrenHandled);
        };
        let bounds = Rect::new(Point::new(ctx.content_x, ctx.cursor_y), size);
        if let Some(display) = &chart.display {
            compact::paint(
                ctx,
                node,
                bounds,
                &chart,
                display,
                props["tooltip_dismissed"] == true,
            );
            return Ok(WgpuRenderOutcome::ChildrenHandled);
        }
        let data = &chart.data;
        let x = bounds.origin.x + 5.;
        let y = bounds.origin.y + 4.;
        let width = size.width - 10.;
        let top = y + 42. + 18. * data.series().len() as f32;
        let height = bounds.height_end() - top - 20.;
        if width <= 0. || height <= 0. {
            return Ok(WgpuRenderOutcome::ChildrenHandled);
        }
        let plot = rect(x, top, width, height);
        ctx.scene.push_clip(bounds);
        let ink = ctx.current_foreground;
        if ctx.focused_node == Some(node.id) {
            ctx.scene.quad(Quad {
                rect: bounds,
                fill: Color::TRANSPARENT,
                corner_radii: CornerRadii::all(4.),
                stroke: Some(Stroke {
                    color: ink,
                    width: 2.,
                }),
            });
        }
        label(
            ctx,
            chart.title.clone(),
            rect(x, y, width, 16.),
            TextAlign::Start,
        );
        label(
            ctx,
            data.categories()[chart.selected].clone(),
            rect(x, y + 18., width, 16.),
            TextAlign::Start,
        );
        let band = data.band() * width;
        let zero = top + height * data.y(0.);
        for line in [0.25, 0.5, 0.75] {
            fill(
                ctx.scene,
                rect(x, top + height * line, width, 1.),
                ink.multiply_alpha(0.12),
                0.,
            );
        }
        fill(
            ctx.scene,
            rect(x, zero - 0.5, width, 1.),
            ink.multiply_alpha(0.55),
            0.,
        );
        fill(
            ctx.scene,
            rect(x + band * chart.selected as f32, top, band, height),
            ink.multiply_alpha(0.09),
            0.,
        );
        for (i, category) in data.categories().iter().enumerate() {
            if band >= 28. || i == chart.selected {
                let w = band.max(28.).min(width);
                let left = (width * data.center(i) - w * 0.5).clamp(0., width - w);
                label(
                    ctx,
                    category.chars().take(3).collect(),
                    rect(x + left, plot.height_end() + 1., w, 16.),
                    TextAlign::Center,
                );
            }
        }
        for (column, series) in data.series().iter().enumerate() {
            let mark_color = |row| {
                let [r, g, b] = chart.mark_color(row, column).map(|v| f32::from(v) / 255.);
                Color::from_srgb(r, g, b)
            };
            let color = mark_color(chart.selected);
            let line = y + 36. + column as f32 * 18.;
            fill(ctx.scene, rect(x, line + 4., 8., 8.), color, 2.);
            label(
                ctx,
                format!("{}  {}", series.label, series.values[chart.selected]),
                rect(x + 12., line, (width - 12.).max(0.), 16.),
                TextAlign::Start,
            );
            if chart.kind == ChartKind::Bar {
                for (row, &value) in series.values.iter().enumerate() {
                    let py = top + height * data.y(value);
                    let (left, w) = data.bar(row, column);
                    fill(
                        ctx.scene,
                        rect(x + left * width, py.min(zero), w * width, (py - zero).abs()),
                        mark_color(row),
                        4.,
                    );
                }
            } else {
                let points: Vec<_> = chart
                    .curve
                    .points(data, column)
                    .into_iter()
                    .map(|(px, py)| Point::new(x + px * width, top + py * height))
                    .collect();
                if points.len() > 1 {
                    curve(
                        ctx.scene,
                        plot,
                        &points,
                        color,
                        (chart.kind == ChartKind::Area).then_some(zero),
                    );
                }
                let px = x + data.center(chart.selected) * width;
                let py = top + data.y(series.values[chart.selected]) * height;
                fill(ctx.scene, rect(px - 4., py - 4., 8., 8.), color, 4.);
            }
        }
        ctx.scene.pop_clip();
        ctx.hits.push(HitTestEntry {
            node: node.id,
            rect: plot,
            action: None,
            disabled: false,
            corner_radii: CornerRadii::all(0.),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        });
        Ok(WgpuRenderOutcome::ChildrenHandled)
    }
}

#[cfg(feature = "slug")]
fn curve(scene: &mut Scene, plot: Rect, points: &[Point], color: Color, baseline: Option<f32>) {
    use mikui_vector::{Bounds, FillRule, PathCommand, Vec2, VectorPath};
    // Vector paths are y-up relative to the bottom left of the plot.
    let local = |p: Point| Vec2::new(p.x - plot.origin.x, plot.height_end() - p.y);
    let mut commands = vec![PathCommand::MoveTo(local(points[0]))];
    commands.extend(points[1..].iter().map(|&p| PathCommand::LineTo(local(p))));
    let path = |commands| {
        VectorPath::new(
            commands,
            FillRule::NonZero,
            Bounds::new(Vec2::ZERO, Vec2::new(plot.size.width, plot.size.height)),
        )
    };
    let line = crate::scene::PlacedVectorPath {
        path: path(commands.clone()).into(),
        origin_px: [plot.origin.x, plot.height_end()],
        scale_px_per_unit: 1.,
        stroke: Some(mikui_vector::Stroke::new(2.)),
        stroke_color: color,
        fill_color: None,
    };
    if let Some(zero) = baseline {
        for p in [points.last().unwrap(), &points[0]] {
            commands.push(PathCommand::LineTo(local(Point::new(p.x, zero))));
        }
        commands.push(PathCommand::Close);
        scene.vector_path(crate::scene::PlacedVectorPath {
            path: path(commands).into(),
            stroke: None,
            fill_color: Some(color.multiply_alpha(0.4)),
            ..line
        });
    }
    scene.vector_path(line);
}

#[cfg(not(feature = "slug"))]
fn curve(scene: &mut Scene, _plot: Rect, points: &[Point], color: Color, baseline: Option<f32>) {
    use crate::scene::NodeTransform;
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        if let Some(zero) = baseline {
            // Bitmap has no path pipeline. Integrate the area in vertical
            // strips with the same interpolated endpoints as the stroke.
            let count = dx.ceil().clamp(1., 4096.) as usize;
            let step = dx / count as f32;
            for i in 0..count {
                let y = a.y + dy * (i as f32 + 0.5) / count as f32;
                fill(
                    scene,
                    rect(a.x + i as f32 * step, y.min(zero), step, (zero - y).abs()),
                    color.multiply_alpha(0.4),
                    0.,
                );
            }
        }
        scene.push_transform(NodeTransform {
            pivot: a,
            rotation: dy.atan2(dx),
            scale: 1.,
            opacity: 1.,
        });
        fill(scene, rect(a.x, a.y - 1., dx.hypot(dy), 2.), color, 0.);
        scene.pop_transform();
    }
}

pub fn point_at(
    tree: &mut mikui_runtime::AppTree,
    id: mikui_runtime::NodeId,
    plot: Rect,
    point: Point,
) -> bool {
    use mikui_core::{components::chart::select, headless::ChartSelection};
    let Some(mikui_runtime::NodeKind::Custom { type_name, props }) =
        tree.get(id).map(|node| &node.kind)
    else {
        return false;
    };
    if type_name != "chart" {
        return false;
    }
    let Some(chart) = model(props) else {
        return false;
    };
    if point.y < plot.origin.y || point.y > plot.height_end() {
        return false;
    }
    let rtl = chart.display.is_some() && tree.direction(id) == mikui_runtime::Direction::Rtl;
    let Some(row) = chart.row_at((point.x - plot.origin.x) / plot.size.width, rtl) else {
        return false;
    };
    let changed = row != chart.selected && select(tree, id, ChartSelection::Row(row)).is_some();
    let revived = mikui_core::components::chart::dismiss_tooltip(tree, id, false);
    changed || revived
}

#[cfg(all(test, feature = "gpu-tests", not(target_arch = "wasm32")))]
#[test]
fn chart_native_pixels_follow_the_data_in_each_projection() {
    use crate::{capture_scene_rgba, OffscreenRenderer, WgpuApp, WgpuRendererRegistry};
    use mikui_core::components::{Chart, Mikui};
    use mikui_core::headless::{ChartCurve, ChartData, ChartSeries};

    let backend = if cfg!(target_os = "macos") {
        wgpu::Backend::Metal
    } else {
        wgpu::Backend::Vulkan
    };
    let target = OffscreenRenderer::with_backends(backend.into(), 320, 256).unwrap();
    let data = ChartData::new(
        ["A", "B", "C"],
        vec![ChartSeries::new("x", "Volume", [255, 0, 0], [1., 3., -1.])],
    )
    .unwrap();
    for (kind, curve, midpoint) in [
        (ChartKind::Bar, ChartCurve::Linear, 0.),
        (ChartKind::Line, ChartCurve::Linear, 2.),
        (ChartKind::Area, ChartCurve::Linear, 2.),
        (ChartKind::Line, ChartCurve::Monotone, 2.375),
        (ChartKind::Area, ChartCurve::Natural, 2.5625),
    ] {
        let core = Mikui::new().child(
            Chart::new("Sales", kind, data.clone())
                .curve(curve)
                .nonpositive_bar_color([0, 255, 0]),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        // #1197: captured below with no Slug font, so keep layout on bitmap too.
        app.set_text_system(std::sync::Arc::new(mikui_text::BitmapTextSystem::new()));
        app.set_surface_size(320, 256, 1.);
        app.update_frame();
        let plot = app.hit_test_entries()[0].rect;
        let pixels =
            capture_scene_rgba(&target, app.scene(), app.text_system().as_ref(), None).unwrap();
        let contrast = |x: f32, y: f64| {
            let x = (plot.origin.x + x * plot.size.width) as usize;
            let y = (plot.origin.y + data.y(y) * plot.size.height) as usize;
            let offset = (320 * y + x) * 4;
            i16::from(pixels[offset]) - i16::from(pixels[offset + 1])
        };
        let (a, b, c) = (data.center(0), data.center(1), data.center(2));
        if kind == ChartKind::Bar {
            assert!(contrast(a, 0.5) > 200 && contrast(a, 1.5) < 10);
            assert!(contrast(c, -0.5) < -200 && contrast(c, 1.).abs() < 10);
        } else {
            // Halfway along a rising segment, away from point markers.
            assert!(
                contrast((a + b) * 0.5, midpoint) > 100,
                "missing {kind:?} {curve:?} stroke"
            );
            assert_eq!(contrast((a + b) * 0.5, 0.6) > 10, kind == ChartKind::Area);
        }
    }
}
