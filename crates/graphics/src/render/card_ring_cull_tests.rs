//! A Card's ring lies outside its box. A clip that meets that pixel alone must
//! still draw it. Only the triangle lane is culled: the vector lane, which
//! paints the ring under `slug`, is lowered whatever its clip.

use mikui_core::components::{Card, CardContent, Mikui, Text, View};
use mikui_runtime::NodeKind;
use mikui_style::measured::shadcn_nova::card::ROOT_SHADOWS;

use super::*;
use crate::scene::Primitive;
#[cfg(not(feature = "slug"))]
use crate::types::Point;
#[cfg(not(feature = "slug"))]
use crate::types::Rect;
use crate::types::Size;

#[test]
fn a_clip_that_meets_only_a_cards_ring_keeps_it() {
    // Padded, so that the ring is on the target.
    let app = Mikui::new().child(
        View::new()
            .class("p-4")
            .child(Card::new().content(CardContent::new().child(Text::new("in")))),
    );
    let system = mikui_text::BitmapTextSystem::new();
    let offsets = std::collections::HashMap::new();
    let viewport = Size::new(200.0, 150.0);
    let out = crate::walker::walk_app_tree(
        app.tree(),
        &crate::bridge::WgpuRendererRegistry::with_defaults(),
        &crate::walker::WalkOptions {
            viewport,
            theme: crate::theme::WgpuTheme::default(),
            text_system: &system,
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
        },
    )
    .expect("walk");
    let card = out
        .layouts
        .iter()
        .find(|layout| {
            matches!(
                app.tree().get(layout.node).map(|node| &node.kind),
                Some(NodeKind::Card(_))
            )
        })
        .expect("a card")
        .rect;
    assert!(card.origin.x >= 1.0, "no room for the ring: {card:?}");
    let width = ROOT_SHADOWS[0].spread;
    let outer = card.expand(width);
    let ring = out
        .scene
        .primitives
        .iter()
        .find(|primitive| match primitive {
            Primitive::Quad(quad) => quad.rect == outer,
            #[cfg(feature = "slug")]
            Primitive::VectorPath(path) => path.origin_px == [outer.origin.x, outer.origin.y],
            _ => false,
        })
        .expect("a ring");

    #[cfg(feature = "slug")]
    assert_eq!(scene_vector_paths(std::slice::from_ref(ring)).len(), 1);

    #[cfg(not(feature = "slug"))]
    {
        // The column of pixels just left of the box.
        let beside = Rect::new(
            Point::new(card.origin.x - width, card.origin.y),
            Size::new(width, card.size.height),
        );
        for ratio in [1.0_f32, 2.0] {
            let target = [
                (viewport.width * ratio) as u32,
                (viewport.height * ratio) as u32,
            ];
            let mut clips = Vec::new();
            apply_clip_primitive(
                &Primitive::PushClip(beside),
                &mut clips,
                &mut Vec::new(),
                ratio,
                ratio,
                target[0],
                target[1],
                None,
            );
            let snapped = snap_stroked_quads(std::slice::from_ref(ring), ratio, ratio, None);
            let triangles = tessellate_primitives_with_scale(&snapped, &system, ratio, 1.0);
            let vertices = gui_vertices(&triangles, viewport.width, viewport.height, None);
            assert!(!vertices.is_empty());
            let cull = ClipCull::new(target, false);
            let bounds = std::iter::once(vertex_box(&vertices, target));
            assert!(cull.meets(clips.last().copied(), bounds), "at {ratio}x");
        }
    }
}
