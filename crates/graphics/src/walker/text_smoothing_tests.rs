//! The classes `antialiased` and `subpixel-antialiased`, from the tree to the
//! outlines.

use std::collections::HashMap;
use std::sync::Arc;

use mikui_core::components::popover::{Parts, Popover, Popovers};
use mikui_core::components::Mikui;
use mikui_runtime::{AppTree, NodeId, TextVariant};
use mikui_text::{CompositeTextSystem, FontId, HintingMode};
use mikui_vector::{SlugBlobCache, SlugConfig};
use mikui_vector2d_wgpu::PlacedSlugGlyph;

use super::{
    walk_app_tree, walk_app_tree_cached, walk_app_tree_windowed_with_presentation, WalkCache,
    WalkOptions, WalkOutput,
};
use crate::bridge::WgpuRendererRegistry;
use crate::slug_text::expand_slug_text_in;
use crate::text_smoothing::Weighing;
use crate::theme::WgpuTheme;
use crate::types::{Color, CornerRadii, Point, Primitive, Quad, Rect, Size};
use crate::{BlendSpace, TextSmoothing};

const LATO: &[u8] = include_bytes!("../../../text/tests/fixtures/lato/Lato-Regular.ttf");
const VIEWPORT: Size = Size::new(400.0, 600.0);

struct Fonts {
    system: CompositeTextSystem,
    face: FontId,
    cache: SlugBlobCache,
}

impl Fonts {
    fn new() -> Self {
        let mut system = CompositeTextSystem::new();
        let face = system
            .register_sfnt_face(Arc::from(LATO.to_vec()), 0)
            .expect("Lato registers");
        Self {
            system,
            face,
            cache: SlugBlobCache::new(SlugConfig::new(16, 16, 1)),
        }
    }

    fn options<'a>(&'a self, offsets: &'a HashMap<NodeId, f32>) -> WalkOptions<'a> {
        WalkOptions {
            viewport: VIEWPORT,
            theme: WgpuTheme::light(),
            text_system: &self.system,
            slug_font_id: Some(self.face),
            slug_font_id_bold: Some(self.face),
            slug_font_id_medium: Some(self.face),
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: offsets,
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        }
    }

    fn walk(&self, tree: &AppTree) -> WalkOutput {
        let offsets = HashMap::new();
        walk_app_tree(
            tree,
            &WgpuRendererRegistry::with_defaults(),
            &self.options(&offsets),
        )
        .expect("walk")
    }

    fn glyphs(&mut self, primitives: &[Primitive], weighing: Weighing) -> Vec<PlacedSlugGlyph> {
        let expanded = expand_slug_text_in(
            primitives,
            Some(self.face),
            Some(self.face),
            Some(self.face),
            HintingMode::None,
            1.0,
            &self.system,
            &mut self.cache,
            &mut (),
            weighing,
        );
        assert!(!expanded.iter().any(is_marker), "a marker was handed on");
        expanded
            .into_iter()
            .filter_map(|primitive| match primitive {
                Primitive::SlugGlyph(glyph) => Some(glyph),
                _ => None,
            })
            .collect()
    }

    /// For each glyph of `primitives` drawn with `setting`, whether its outline
    /// is the heavier one. Auto weighs, as on macOS.
    fn heavy(&mut self, primitives: &[Primitive], setting: TextSmoothing) -> Vec<bool> {
        let unmarked: Vec<_> = primitives
            .iter()
            .filter(|primitive| !is_marker(primitive))
            .cloned()
            .collect();
        let weighing = |setting| Weighing {
            setting: Some(setting),
            system_weighs: true,
        };
        let plain = self.glyphs(&unmarked, weighing(TextSmoothing::Antialiased));
        let heavy = self.glyphs(&unmarked, weighing(TextSmoothing::Auto));
        let drawn = self.glyphs(primitives, weighing(setting));
        assert_eq!(drawn.len(), plain.len());
        drawn
            .iter()
            .zip(plain.iter().zip(&heavy))
            .map(|(drawn, (plain, heavy))| {
                assert!(plain.blob != heavy.blob);
                let is_heavy = Arc::ptr_eq(&drawn.blob, &heavy.blob);
                assert!(is_heavy || Arc::ptr_eq(&drawn.blob, &plain.blob));
                is_heavy
            })
            .collect()
    }
}

fn is_marker(primitive: &Primitive) -> bool {
    matches!(
        primitive,
        Primitive::PushTextSmoothing(_) | Primitive::PopTextSmoothing
    )
}

fn view(tree: &mut AppTree, parent: NodeId, class: &str) -> NodeId {
    tree.push_view(parent, class).expect("a view")
}

fn letter(tree: &mut AppTree, parent: NodeId) {
    tree.push_text(parent, "H", TextVariant::Body, "")
        .expect("a text");
}

/// One letter before a part, three in it (the middle one in a part of its
/// own) and one after it.
fn parts(outer: &str, inner: &str) -> AppTree {
    let mut tree = AppTree::new();
    let root = tree.root();
    let column = view(&mut tree, root, "flex flex-col");
    letter(&mut tree, column);
    let part = view(&mut tree, column, outer);
    letter(&mut tree, part);
    let nested = view(&mut tree, part, inner);
    letter(&mut tree, nested);
    letter(&mut tree, part);
    letter(&mut tree, column);
    tree
}

#[test]
fn a_part_has_its_own_setting_and_the_innermost_wins() {
    let mut fonts = Fonts::new();
    let scene = fonts
        .walk(&parts("antialiased", "subpixel-antialiased"))
        .scene;
    let heavy = fonts.heavy(&scene.primitives, TextSmoothing::Auto);
    assert_eq!(heavy, [true, false, true, false, true]);
    let heavy = fonts.heavy(&scene.primitives, TextSmoothing::Antialiased);
    assert_eq!(heavy, [false, false, true, false, false]);
}

#[test]
fn a_scene_without_the_classes_holds_no_marker() {
    let fonts = Fonts::new();
    let plain = fonts.walk(&parts("", "")).scene;
    assert!(!plain.primitives.iter().any(is_marker));
    let marked = fonts.walk(&parts("antialiased", "")).scene;
    assert_eq!(marked.primitives.iter().filter(|p| is_marker(p)).count(), 2);
    let unmarked: Vec<_> = marked
        .primitives
        .into_iter()
        .filter(|p| !is_marker(p))
        .collect();
    assert_eq!(unmarked, plain.primitives);
}

#[test]
fn a_part_kept_from_the_last_walk_keeps_its_markers() {
    let fonts = Fonts::new();
    let tree = parts("antialiased", "subpixel-antialiased");
    let registry = WgpuRendererRegistry::with_defaults();
    let offsets = HashMap::new();
    let mut cache = WalkCache::new();
    let mut walk = || {
        walk_app_tree_cached(&tree, &registry, &fonts.options(&offsets), &mut cache).expect("walk")
    };
    let (first, _) = walk();
    let (second, stats) = walk();
    assert!(stats.reused > 0);
    assert_eq!(first.scene.primitives, fonts.walk(&tree).scene.primitives);
    assert_eq!(second.scene.primitives, first.scene.primitives);
    assert!(second.scene.primitives.iter().any(is_marker));
}

/// The outlines of an open popover, with `antialiased` added to the node that
/// `marked` picks: those of the trigger, then those of the panel.
fn popover(marked: impl Fn(&AppTree, Parts) -> NodeId) -> Vec<bool> {
    let mut fonts = Fonts::new();
    let mut app = Mikui::new().child(Popover::new("H", "H"));
    let tree = app.tree_mut();
    let parts = tree
        .nodes()
        .find_map(|node| Parts::for_trigger(tree, node.id))
        .expect("a popover");
    let node = marked(tree, parts);
    let class = format!(
        "{} antialiased",
        tree.get(node).expect("the node").class.raw()
    );
    tree.set_class(node, &class).expect("a class");
    let mut popovers = Popovers::default();
    popovers.open(tree, parts);
    let offsets = HashMap::new();
    let (out, _) = walk_app_tree_windowed_with_presentation(
        tree,
        &WgpuRendererRegistry::with_defaults(),
        &fonts.options(&offsets),
        Rect::new(Point::new(0.0, 0.0), VIEWPORT),
        Some(&popovers),
        None,
        None,
    )
    .expect("walk");
    fonts.heavy(&out.scene.primitives, TextSmoothing::Auto)
}

#[test]
fn a_panel_painted_elsewhere_has_only_a_class_of_its_own() {
    let on_panel = popover(|_, parts| parts.panel);
    let on_body = popover(|_, parts| parts.body);
    let above = popover(|tree, parts| {
        tree.get(parts.trigger)
            .and_then(|node| node.parent)
            .expect("the popover")
    });
    // The trigger's letter, then the title in the panel.
    assert_eq!(on_panel, [true, false]);
    assert_eq!(on_body, [true, false]);
    assert_eq!(above, [false, true]);
}

fn quad(x: f32, width: f32, fill: Color) -> Quad {
    Quad {
        rect: Rect::new(Point::new(x, 0.0), Size::new(width, 20.0)),
        fill,
        corner_radii: CornerRadii::all(0.0),
        stroke: None,
    }
}

#[test]
fn a_dimmed_group_with_a_part_in_it_is_still_dimmed() {
    let grey = Color::rgb(0.5, 0.5, 0.5);
    let mut painted = [
        Primitive::PushTextSmoothing(TextSmoothing::Antialiased),
        Primitive::Quad(quad(0.0, 40.0, grey)),
        Primitive::PopTextSmoothing,
    ];
    let white = Color::rgb(1.0, 1.0, 1.0);
    assert!(crate::fade::dim_group(&mut painted, 0.5, white));
    let Primitive::Quad(dimmed) = &painted[1] else {
        panic!("the quad moved");
    };
    assert_ne!(dimmed.fill, grey);
}

#[test]
fn a_ring_beside_a_part_still_gets_its_patches() {
    let black = Color::rgb(0.0, 0.0, 0.0);
    let painted = vec![
        Primitive::Quad(quad(0.0, 100.0, black)),
        Primitive::Quad(quad(0.0, 15.0, black)),
    ];
    let ring = quad(10.0, 20.0, black);
    let colour = Color::rgba(0.5, 0.5, 0.5, 0.5);
    let patches = crate::fade::ring_crossings(&painted, ring, colour);
    assert!(!patches.is_empty());
    let mut marked = painted;
    marked.push(Primitive::PushTextSmoothing(TextSmoothing::Antialiased));
    marked.push(Primitive::PopTextSmoothing);
    assert_eq!(crate::fade::ring_crossings(&marked, ring, colour), patches);
}
