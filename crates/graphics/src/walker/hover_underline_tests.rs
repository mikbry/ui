//! The hover underline as the walker paints it: its place under the shaped
//! text, and glyphs that do not change when it appears.

use std::collections::HashMap;

use mikui_core::components::{
    Accordion, AccordionItem, Badge, BadgeVariant, Button, ButtonSize, Collapsible, Mikui,
    Text as CoreText,
};
use mikui_runtime::{AppTree, ButtonVariant, Direction, NodeId, NodeKind};
use mikui_style::element::{HoverUnderline, Underline};
use mikui_text::{BitmapTextSystem, LayoutSpec, TextSystem};

use super::{walk_app_tree, WalkOptions, WalkOutput};
use crate::bridge::WgpuRendererRegistry;
use crate::scene::{Primitive, Quad, Text};
use crate::theme::WgpuTheme;
use crate::types::{Rect, Size};
use crate::BlendSpace;

const LABEL: &str = "Accessibility settings and keyboard shortcuts for every part";

fn walk(tree: &AppTree, width: f32, hovered: Option<NodeId>) -> WalkOutput {
    let text_system = BitmapTextSystem::new();
    let offsets = HashMap::new();
    let options = WalkOptions {
        viewport: Size::new(width, 600.),
        theme: WgpuTheme::default(),
        text_system: &text_system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: &offsets,
        hovered_node: hovered,
        armed_node: None,
        focused_node: None,
        root_backdrop: None,
        blend_space: BlendSpace::Linear,
    };
    walk_app_tree(tree, &WgpuRendererRegistry::with_defaults(), &options).expect("walk")
}

/// The primitives `hovered` has beyond `rest`, after checking that
/// everything else, glyphs included, is as it was.
fn added(rest: &WalkOutput, hovered: &WalkOutput) -> Vec<Quad> {
    let mut left = rest.scene.primitives.iter().peekable();
    let mut added = Vec::new();
    for primitive in &hovered.scene.primitives {
        if left.peek() == Some(&primitive) {
            left.next();
        } else {
            let Primitive::Quad(quad) = primitive else {
                panic!("only lines may appear on hover: {primitive:?}");
            };
            added.push(*quad);
        }
    }
    assert!(
        left.next().is_none(),
        "hover must not change what was there"
    );
    added
}

/// Each visual line of `content` in `bounds`: baseline and horizontal extent,
/// without the space that ends a wrapped line.
fn visual_lines(content: &str, text: &Text) -> Vec<(f32, f32, f32)> {
    let spec = LayoutSpec {
        font_size_px: text.style.font_size_px,
        line_height_px: text.style.line_height_px,
        align: crate::tessellation::map_align(text.style.align),
        max_lines: Some((text.rect.size.height / text.style.line_height_px).floor() as usize),
        base_direction: text.style.base_direction,
        ..LayoutSpec::default()
    };
    let chars: Vec<char> = content.chars().collect();
    BitmapTextSystem::new()
        .layout(content, &spec, Some(text.rect.size.width))
        .iter()
        .map(|run| {
            let inked: Vec<_> = run
                .glyphs
                .iter()
                .filter(|g| {
                    !chars
                        .get(g.cluster as usize)
                        .is_some_and(|c| c.is_whitespace())
                })
                .collect();
            let start = text.rect.origin.x + run.origin_x_px;
            (
                text.rect.origin.y + run.line_y_baseline_px,
                start + inked.first().unwrap().x_px,
                start + inked.last().unwrap().x_px + inked.last().unwrap().x_advance_px,
            )
        })
        .collect()
}

fn text_of<'a>(output: &'a WalkOutput, content: &str) -> &'a Text {
    output
        .scene
        .primitives
        .iter()
        .find_map(|p| match p {
            Primitive::Text(text) if text.content == content => Some(text),
            _ => None,
        })
        .expect("the label is painted")
}

fn assert_under(lines: &[Quad], text: &Text, offset: f32) {
    let expected = visual_lines(&text.content, text);
    assert_eq!(lines.len(), expected.len(), "one line per visual line");
    for (quad, (baseline, left, right)) in lines.iter().zip(expected) {
        let Rect { origin, size } = quad.rect;
        assert_eq!(origin.y, (baseline + offset).round());
        assert!((origin.x - left).abs() < 0.01, "{origin:?} {left}");
        assert!((size.width - (right - left)).abs() < 0.01);
        assert_eq!(size.height, 1.);
        assert_eq!(quad.fill, text.style.color);
    }
}

fn custom(tree: &AppTree) -> NodeId {
    tree.nodes()
        .find(|node| {
            matches!(&node.kind, NodeKind::Custom { type_name, .. }
                if type_name == "disclosure_trigger")
        })
        .expect("a trigger")
        .id
}

#[test]
fn a_hovered_trigger_underlines_each_wrapped_line_in_both_directions() {
    for direction in [Direction::Ltr, Direction::Rtl] {
        let mut core = Mikui::new()
            .child(Accordion::new().item(AccordionItem::new(LABEL).child(CoreText::new("Panel"))));
        let accordion = core.tree().get(core.tree().root()).unwrap().children[0];
        core.tree_mut().set_direction(accordion, Some(direction));
        assert_eq!(core.tree().direction(accordion), direction);
        let trigger = custom(core.tree());

        let rest = walk(core.tree(), 220., None);
        let hovered = walk(core.tree(), 220., Some(trigger));
        let text = text_of(&hovered, LABEL);
        let lines = added(&rest, &hovered);
        assert!(lines.len() > 1, "the label must wrap: {direction:?}");
        assert_under(&lines, text, 1.);
        assert_eq!(walk(core.tree(), 220., None).scene, rest.scene);
    }
}

#[test]
fn a_disabled_trigger_has_no_underline() {
    let core =
        Mikui::new().child(Accordion::new().item(AccordionItem::new("Closed").disabled(true)));
    let trigger = custom(core.tree());
    let rest = walk(core.tree(), 400., None);
    let hovered = walk(core.tree(), 400., Some(trigger));
    assert!(added(&rest, &hovered).is_empty());
}

#[test]
fn a_hovered_preview_trigger_underlines_at_the_link_offset() {
    let core = Mikui::new().child(Collapsible::new("Show more").text_preview(
        "A long answer that is cut short",
        8,
        "Show less",
    ));
    let trigger = custom(core.tree());
    let rest = walk(core.tree(), 400., None);
    let hovered = walk(core.tree(), 400., Some(trigger));
    assert_under(&added(&rest, &hovered), text_of(&hovered, "Show more"), 4.);
}

#[test]
fn link_button_badge_and_text_lines_sit_the_same_distance_below_the_baseline() {
    let core = Mikui::new()
        .child(
            Button::new("Link button")
                .variant(ButtonVariant::Link)
                .size(ButtonSize::Default),
        )
        .child(
            Badge::new("Link badge")
                .nova()
                .variant(BadgeVariant::Link)
                .link("#"),
        );
    for label in ["Link button", "Link badge"] {
        let rest = walk(core.tree(), 400., None);
        let hit = rest
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Text(text) if text.content == label => Some(text.rect.center()),
                _ => None,
            })
            .unwrap();
        let node = rest
            .hit_tests
            .iter()
            .find(|entry| {
                let Rect { origin, size } = entry.rect;
                (origin.x..origin.x + size.width).contains(&hit.x)
                    && (origin.y..origin.y + size.height).contains(&hit.y)
            })
            .expect("a hit entry")
            .node;
        let hovered = walk(core.tree(), 400., Some(node));
        // A hovered link may also change color, so look for the line itself.
        let text = text_of(&hovered, label);
        let line = hovered
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) if q.rect.size.height == 1. && q.fill == text.style.color => {
                    Some(*q)
                }
                _ => None,
            })
            .expect("a line");
        assert_under(&[line], text, 4.);
    }

    // A Text element's own line, drawn from its positioned glyphs.
    let mut tree = AppTree::new();
    let root = tree.root();
    let text = tree
        .push_text(root, "Linked text", mikui_runtime::TextVariant::Body, "")
        .unwrap();
    tree.set_presentation(text, HoverUnderline(Underline::offset(4.)));
    let rest = walk(&tree, 400., None);
    let hovered = walk(&tree, 400., Some(text));
    let lines = added(&rest, &hovered);
    let baseline = hovered
        .scene
        .primitives
        .iter()
        .find_map(|p| match p {
            Primitive::PositionedText { run, origin, .. } => {
                Some(origin.y + run.line_y_baseline_px)
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].rect.origin.y, (baseline + 4.).round());
}

/// The walk places the line for the scale the host gives the registry.
#[cfg(all(not(target_arch = "wasm32"), feature = "slug"))]
#[test]
fn a_line_is_placed_for_the_registry_s_scale() {
    use mikui_text::{CompositeTextSystem, HintingMode};

    const LATO: &[u8] = include_bytes!("../../../text/tests/fixtures/lato/Lato-Regular.ttf");
    let mut text_system = CompositeTextSystem::new();
    let face = text_system
        .register_sfnt_face(std::sync::Arc::from(LATO), 0)
        .expect("Lato registers");
    let mut tree = AppTree::new();
    let root = tree.root();
    let node = tree
        .push_text(root, "Linked text", mikui_runtime::TextVariant::Body, "")
        .unwrap();
    tree.set_presentation(node, HoverUnderline(Underline::offset(4.)));
    let offsets = HashMap::new();
    let options = WalkOptions {
        viewport: Size::new(400., 600.),
        theme: WgpuTheme::default(),
        text_system: &text_system,
        slug_font_id: Some(face),
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: &offsets,
        hovered_node: Some(node),
        armed_node: None,
        focused_node: None,
        root_backdrop: None,
        blend_space: BlendSpace::Linear,
    };
    for dpr in [1., 2.] {
        let mut registry = WgpuRendererRegistry::with_defaults();
        registry.set_device_pixel_ratio(dpr);
        let output = walk_app_tree(&tree, &registry, &options).expect("walk");
        let line = output
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) if q.rect.size.height == 1. => Some(*q),
                _ => None,
            })
            .expect("a line");
        let glyph = crate::slug_text::expand_slug_text(
            &output.scene.primitives,
            Some(face),
            None,
            None,
            HintingMode::None,
            dpr,
            &text_system,
            &mut mikui_vector::SlugBlobCache::new(mikui_vector::SlugConfig::new(16, 16, 1)),
        )
        .into_iter()
        .find_map(|p| match p {
            Primitive::SlugGlyph(glyph) => Some(glyph.origin_px[1]),
            _ => None,
        })
        .expect("a glyph");
        assert_eq!(
            line.rect.origin.y * dpr,
            (glyph * dpr).round() + 4. * dpr,
            "at {dpr}x"
        );
    }
}

/// With a registered face, the line follows that face's layout, as the render
/// pass paints the label, not the bitmap one.
#[cfg(all(not(target_arch = "wasm32"), feature = "slug"))]
#[test]
fn a_trigger_line_follows_the_registered_medium_face() {
    use crate::bridge::{WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable};
    use mikui_text::CompositeTextSystem;

    const ABEL: &[u8] = include_bytes!("../../../text/tests/fixtures/abel/Abel-Regular.ttf");
    let mut text_system = CompositeTextSystem::new();
    let face = text_system
        .register_sfnt_face(std::sync::Arc::from(ABEL), 0)
        .expect("Abel registers");
    let core = Mikui::new().child(Accordion::new().item(AccordionItem::new("Registered face")));
    let offsets = HashMap::new();
    let options = WalkOptions {
        viewport: Size::new(400., 600.),
        theme: WgpuTheme::default(),
        text_system: &text_system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: Some(face),
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: &offsets,
        hovered_node: Some(custom(core.tree())),
        armed_node: None,
        focused_node: None,
        root_backdrop: None,
        blend_space: BlendSpace::Linear,
    };
    let output = walk_app_tree(
        core.tree(),
        &WgpuRendererRegistry::with_defaults(),
        &options,
    )
    .expect("walk");
    let text = text_of(&output, "Registered face");
    let spec = LayoutSpec {
        font_id: face,
        font_size_px: text.style.font_size_px,
        line_height_px: text.style.line_height_px,
        base_direction: text.style.base_direction,
        ..LayoutSpec::default()
    };
    let runs = text_system.layout(&text.content, &spec, Some(text.rect.size.width));
    let [run] = runs.as_slice() else {
        panic!("one run: {}", runs.len());
    };
    let last = run.glyphs.last().unwrap();
    let width = last.x_px + last.x_advance_px - run.glyphs[0].x_px;
    let line = output
        .scene
        .primitives
        .iter()
        .find_map(|p| match p {
            Primitive::Quad(q) if q.rect.size.height == 1. && q.fill == text.style.color => {
                Some(*q)
            }
            _ => None,
        })
        .expect("a line");
    assert_eq!(
        line.rect.origin.x,
        text.rect.origin.x + run.origin_x_px + run.glyphs[0].x_px
    );
    assert_eq!(
        line.rect.origin.y,
        (text.rect.origin.y + run.line_y_baseline_px + 1.).round()
    );
    assert!((line.rect.size.width - width).abs() < 0.01);

    // A custom renderer before it that walks a tree of its own with the same
    // registry and no registered face does not change the line.
    struct Nested;
    impl WgpuRenderable for Nested {
        fn type_name(&self) -> &str {
            "nested-walk"
        }
        fn render(
            &self,
            _: &mikui_runtime::Node,
            _: &serde_json::Value,
            ctx: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, mikui_core::error::MikuiError> {
            let (text_system, scroll_offsets) = (BitmapTextSystem::new(), HashMap::new());
            let inner = Mikui::new().child(CoreText::new("Inner"));
            let options = WalkOptions {
                viewport: Size::new(100., 100.),
                theme: WgpuTheme::default(),
                text_system: &text_system,
                slug_font_id: None,
                slug_font_id_bold: None,
                slug_font_id_medium: None,
                caret_visible: true,
                focus_ring_fade_delta: 1.0,
                scroll_offsets: &scroll_offsets,
                hovered_node: None,
                armed_node: None,
                focused_node: None,
                root_backdrop: None,
                blend_space: BlendSpace::Linear,
            };
            walk_app_tree(inner.tree(), ctx.registry, &options)?;
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }
    let mut core = core;
    let tree = core.tree_mut();
    let root = tree.root();
    let mut order = tree.get(root).unwrap().children.clone();
    let nested = tree
        .push_custom(root, "nested-walk", serde_json::Value::Null, "")
        .unwrap();
    order.insert(0, nested);
    assert!(tree.reorder_children(root, &order));
    let mut registry = WgpuRendererRegistry::with_defaults();
    registry.register(Nested);
    let output = walk_app_tree(core.tree(), &registry, &options).expect("walk");
    let color = text_of(&output, "Registered face").style.color;
    let after = output
        .scene
        .primitives
        .iter()
        .find_map(|p| match p {
            Primitive::Quad(q) if q.rect.size.height == 1. && q.fill == color => Some(*q),
            _ => None,
        })
        .expect("a line");
    assert_eq!(after.rect.size.width, line.rect.size.width);
}
