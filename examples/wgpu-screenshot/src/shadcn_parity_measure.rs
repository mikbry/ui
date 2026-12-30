//! #1214: the measured box and text line of one compared family, taken from
//! the walked layout and the captured scene. No GPU is involved. The same box
//! and string as `MATRIX_FAMILIES` in `examples/shadcn-parity/parity-targets.mjs`.

use mikui_graphics::{NodeLayout, Primitive, Rect, Scene, TextAlign, WgpuTheme};
use mikui_runtime::{AppTree, NodeKind};
use mikui_text::{FontId, HintingMode, LayoutSpec, TextSystem, VariationSettings};

/// The class of the node a family is measured on.
pub fn marker(component: &str) -> Option<&'static str> {
    Some(match component {
        "card" => "parity-card",
        "button" => "parity-btn-focus-target",
        "input" => "parity-input-focus-target",
        "badge" => "parity-badge",
        "scroll" | "scroll-area" => "parity-scroll",
        "toggle" | "toggle-group" => "parity-toggle-group",
        _ => return None,
    })
}

fn line_string(component: &str) -> &'static str {
    match component {
        "card" => "Team members",
        "button" | "input" => "Keyboard focus",
        "badge" => "New",
        "scroll" | "scroll-area" => "Item 01",
        _ => "List",
    }
}

pub struct Measure {
    pub bounds: Rect,
    pub string: String,
    pub line_count: usize,
    pub color: [u8; 3],
    pub font_size: f32,
    /// `"Lato"` when every shaped run uses the registered face for its weight.
    pub font_resolved: &'static str,
    pub measured_box: Rect,
}

fn rect_json(r: Rect) -> String {
    format!(
        "{{\"x\":{},\"y\":{},\"width\":{},\"height\":{}}}",
        r.origin.x, r.origin.y, r.size.width, r.size.height
    )
}

impl Measure {
    pub fn to_json(&self) -> String {
        format!(
            "{{\"box\":{},\"text\":{{\"bounds\":{},\"string\":\"{}\",\"lineCount\":{},\"color\":[{},{},{}],\"fontSize\":{}}},\"fontResolved\":\"{}\"}}",
            rect_json(self.measured_box),
            rect_json(self.bounds),
            self.string.replace('\\', "\\\\").replace('"', "\\\""),
            self.line_count,
            self.color[0],
            self.color[1],
            self.color[2],
            self.font_size,
            self.font_resolved
        )
    }
}

fn contains_center(outer: Rect, inner: Rect) -> bool {
    let x = inner.origin.x + inner.size.width / 2.0;
    let y = inner.origin.y + inner.size.height / 2.0;
    x >= outer.origin.x
        && x <= outer.origin.x + outer.size.width
        && y >= outer.origin.y
        && y <= outer.origin.y + outer.size.height
}

/// The selected segment of a segmented select, as `segmented_select` paints it.
fn highlight(track: Rect, segments: usize, inset: f32) -> Rect {
    let width = track.size.width / segments.max(1) as f32;
    let mut rect = track;
    rect.origin.x += inset;
    rect.origin.y += inset;
    rect.size.width = width - inset * 2.0;
    rect.size.height = track.size.height - inset * 2.0;
    rect
}

/// Measure `component`; `fonts` are the registered regular, medium and bold faces.
pub fn measure(
    component: &str,
    tree: &AppTree,
    layouts: &[NodeLayout],
    scene: &Scene,
    theme: &WgpuTheme,
    text_system: &dyn TextSystem,
    fonts: [Option<FontId>; 3],
) -> Result<Measure, String> {
    let class = marker(component).ok_or_else(|| format!("no measure for {component:?}"))?;
    let node = tree
        .nodes()
        .find(|n| n.class.raw().split_whitespace().any(|c| c == class))
        .ok_or_else(|| format!("{component}: no {class} node"))?;
    let mut measured_box = layouts
        .iter()
        .find(|l| l.node == node.id)
        .map(|l| l.rect)
        .ok_or_else(|| format!("{component}: the {class} node has no layout"))?;
    if let NodeKind::Custom { type_name, props } = &node.kind {
        if type_name == "segmented_select" {
            let segments = props["options"].as_array().map_or(0, Vec::len);
            if segments == 0 {
                return Err(format!("{component}: no segments"));
            }
            measured_box = highlight(
                measured_box,
                segments,
                theme.segmented_select().highlight_inset,
            );
        }
    }

    let string = line_string(component);
    let text = scene
        .primitives
        .iter()
        .find_map(|p| match p {
            Primitive::Text(t) if t.content == string && contains_center(measured_box, t.rect) => {
                Some(t)
            }
            _ => None,
        })
        .ok_or_else(|| format!("{component}: no {string:?} text inside the measured box"))?;

    let weight = format!("{:?}", text.style.weight);
    let face = match weight.as_str() {
        "Medium" => fonts[1].or(fonts[0]),
        "Bold" => fonts[2].or(fonts[0]),
        _ => fonts[0],
    };
    let spec = LayoutSpec {
        base_direction: text.style.base_direction,
        font_id: face.unwrap_or(FontId::BITMAP),
        font_generation: 0,
        font_size_px: text.style.font_size_px,
        line_height_px: text.style.line_height_px.max(text.style.font_size_px),
        align: mikui_text::TextAlign::Start,
        max_lines: None,
        hinting: HintingMode::None,
        variations: VariationSettings::empty(),
        synthesis_flags: 0,
    };
    let runs = text_system.layout(string, &spec, None);
    let advance = runs
        .iter()
        .map(|run| {
            run.origin_x_px
                + run
                    .glyphs
                    .iter()
                    .map(|g| g.x_px + g.x_advance_px)
                    .fold(0.0_f32, f32::max)
        })
        .fold(0.0_f32, f32::max);
    if advance <= 0.0 {
        return Err(format!("{component}: {string:?} shaped to nothing"));
    }
    let font_resolved = if face.is_some() && runs.iter().all(|r| Some(r.font_id) == face) {
        "Lato"
    } else {
        "bitmap fallback"
    };
    // Lines the string takes in the width the scene gives it.
    let line_count = (advance / (text.rect.size.width + 0.5)).ceil().max(1.0) as usize;
    let mut bounds = text.rect;
    bounds.origin.x += match text.style.align {
        TextAlign::Center => (text.rect.size.width - advance) / 2.0,
        TextAlign::End => text.rect.size.width - advance,
        _ => 0.0,
    };
    bounds.size.width = advance;
    bounds.size.height = text.rect.size.height.min(spec.line_height_px);

    let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
    let color = text.style.color;
    Ok(Measure {
        bounds,
        string: string.to_string(),
        line_count,
        color: [byte(color.r), byte(color.g), byte(color.b)],
        font_size: text.style.font_size_px,
        font_resolved,
        measured_box,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::layout::Direction;
    use std::collections::HashMap;

    #[test]
    fn every_compared_family_has_a_box_and_a_one_line_text_inside_it() {
        let text_system = mikui_text::BitmapTextSystem::new();
        let offsets = HashMap::new();
        for component in ["card", "button", "input", "badge", "scroll", "toggle"] {
            let root = shadcn_parity::native_component_root(component, true, Direction::Ltr, 80)
                .expect("supported");
            let core = mikui_core::components::Mikui::new().child(root);
            let theme = shadcn_parity::light_theme();
            let options = mikui_graphics::WalkOptions {
                viewport: mikui_graphics::Size::new(1280.0, 420.0),
                theme,
                text_system: &text_system,
                slug_font_id: None,
                slug_font_id_bold: None,
                slug_font_id_medium: None,
                caret_visible: false,
                focus_ring_fade_delta: 1.0,
                scroll_offsets: &offsets,
                hovered_node: None,
                armed_node: None,
                focused_node: None,
                root_backdrop: None,
                blend_space: mikui_graphics::BlendSpace::Linear,
            };
            let output = mikui_graphics::walk_app_tree(
                core.tree(),
                &mikui_graphics::WgpuRendererRegistry::with_defaults(),
                &options,
            )
            .unwrap();
            let m = measure(
                component,
                core.tree(),
                &output.layouts,
                &output.scene,
                &theme,
                &text_system,
                [None; 3],
            )
            .unwrap_or_else(|err| panic!("{err}"));
            assert_eq!(m.line_count, 1, "{component}");
            assert!(m.measured_box.size.width > 0.0 && m.bounds.size.width > 0.0);
            assert!(contains_center(m.measured_box, m.bounds), "{component}");
        }
    }
}
