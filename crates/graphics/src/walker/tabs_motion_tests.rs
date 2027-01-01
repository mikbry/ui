//! How `Tabs` move from one state to the next.

use std::collections::HashMap;
use std::time::Duration;

use mikui_core::components::tabs::{self, Orientation, TabItem, Variant};
use mikui_core::components::{Mikui, Tabs};
use mikui_runtime::tree::Retired;
use mikui_runtime::{AppTree, NodeId};
use mikui_style::element::Paint;
use mikui_style::measured::shadcn_nova::tabs_trigger as trigger;
use mikui_text::BitmapTextSystem;

use super::{
    preformatted, walk_app_tree, walk_app_tree_cached, WalkCache, WalkOptions, WalkOutput,
};
use crate::bridge::WgpuRendererRegistry;
use crate::scene::{Primitive, Quad, Shadow};
use crate::theme::WgpuTheme;
use crate::transitions::tests::preference;
use crate::types::{Color, Rect, Size};
use crate::BlendSpace;

#[derive(Clone, Copy, Default)]
struct Input {
    hovered: Option<NodeId>,
    focused: Option<NodeId>,
}

fn with_options<R>(input: Input, walk: impl FnOnce(&WalkOptions<'_>) -> R) -> R {
    let text_system = BitmapTextSystem::new();
    let offsets = HashMap::new();
    walk(&WalkOptions {
        viewport: Size::new(800., 600.),
        theme: WgpuTheme::light(),
        text_system: &text_system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: &offsets,
        hovered_node: input.hovered,
        armed_node: None,
        focused_node: input.focused,
        root_backdrop: None,
        blend_space: BlendSpace::SrgbDirect,
    })
}

/// A host that keeps its moves between frames.
struct Host {
    registry: WgpuRendererRegistry,
    cache: Option<WalkCache>,
}

impl Host {
    fn new() -> Self {
        Self {
            registry: WgpuRendererRegistry::with_defaults(),
            cache: None,
        }
    }

    fn cached() -> Self {
        Self {
            cache: Some(WalkCache::new()),
            ..Self::new()
        }
    }

    fn frame(&mut self, millis: u64, tree: &AppTree, input: Input) -> WalkOutput {
        let now = Duration::from_millis(millis);
        self.registry.transitions.borrow_mut().begin(now);
        let out = with_options(input, |options| match &mut self.cache {
            Some(cache) => {
                walk_app_tree_cached(tree, &self.registry, options, cache)
                    .expect("walk")
                    .0
            }
            None => walk_app_tree(tree, &self.registry, options).expect("walk"),
        });
        self.registry.transitions.borrow_mut().commit();
        out
    }

    fn running(&self) -> bool {
        self.registry.transitions.borrow().running()
    }
}

/// The look of a state, with no move behind it.
fn still(tree: &AppTree, input: Input) -> Vec<Primitive> {
    Host::new().frame(0, tree, input).scene.primitives
}

fn view(variant: Variant) -> Tabs {
    Tabs::new()
        .variant(variant)
        .item(TabItem::new("Alpha"))
        .item(TabItem::new("Beta"))
}

fn tree(view: Tabs) -> AppTree {
    Mikui::new().child(view).into_parts().0
}

fn wrapper(tree: &AppTree) -> NodeId {
    tree.get(tree.root()).unwrap().children[0]
}

fn triggers(tree: &AppTree) -> Vec<NodeId> {
    tabs::read(tree, wrapper(tree)).unwrap().triggers
}

fn rect(output: &WalkOutput, node: NodeId) -> Rect {
    let found = output.layouts.iter().find(|layout| layout.node == node);
    found.expect("laid out").rect
}

fn quad_at(output: &WalkOutput, rect: Rect) -> Option<&Quad> {
    output.scene.primitives.iter().find_map(|p| match p {
        Primitive::Quad(quad) if quad.rect == rect => Some(quad),
        _ => None,
    })
}

fn shadows(output: &WalkOutput, rect: Rect) -> Vec<Shadow> {
    let mut found: Vec<Shadow> = Vec::new();
    for primitive in &output.scene.primitives {
        // A cut shadow is emitted once for each side.
        if let Primitive::Shadow(shadow) = primitive {
            if shadow.rect == rect && !found.contains(shadow) {
                found.push(*shadow);
            }
        }
    }
    found
}

fn text_color(out: &WalkOutput, label: &str) -> Color {
    out.scene
        .primitives
        .iter()
        .find_map(|p| match p {
            Primitive::Text(text) if text.content == label => Some(text.style.color),
            _ => None,
        })
        .expect("painted")
}

fn color(paint: Paint) -> Color {
    preformatted::color(paint, &WgpuTheme::light())
}

fn fill(selected: bool) -> Color {
    color(trigger::root_fill(trigger::Variant::Default, selected))
}

/// Halfway through the measured time.
const HALF: u64 = 1075;
const END: u64 = 1150;

fn share() -> f32 {
    trigger::ROOT_TRANSITION.progress(Duration::from_millis(75))
}

fn between(found: f32, from: f32, to: f32) {
    assert!(
        found > from.min(to) && found < from.max(to),
        "{found} is not between {from} and {to}"
    );
}

#[test]
fn a_first_paint_and_a_trigger_that_appears_are_still() {
    let _lock = preference();
    let mut tree = tree(view(Variant::Default));
    let mut host = Host::new();
    let first = host.frame(0, &tree, Input::default());
    assert_eq!(first.scene.primitives, still(&tree, Input::default()));
    assert!(!host.running());

    let spare = self::tree(view(Variant::Default).item(TabItem::new("Gamma")));
    let (root, spare_root) = (tree.root(), spare.root());
    let mut retired = Retired::default();
    mikui_runtime::reconcile::reconcile(&mut tree, root, spare, spare_root, &mut retired)
        .expect("applies");
    let next = host.frame(1000, &tree, Input::default());
    assert_eq!(next.scene.primitives, still(&tree, Input::default()));
    assert!(!host.running());
}

#[test]
fn a_selection_moves_both_triggers_and_ends_at_the_look_of_the_state() {
    let _lock = preference();
    let mut tree = tree(view(Variant::Default));
    let [old, new] = [triggers(&tree)[0], triggers(&tree)[1]];
    let mut host = Host::new();
    let before = host.frame(0, &tree, Input::default());
    let root = wrapper(&tree);
    tabs::select(&mut tree, root, 1);
    let started = host.frame(1000, &tree, Input::default());
    assert!(host.running());
    // The move starts at what was shown.
    for label in ["Alpha", "Beta"] {
        assert_eq!(text_color(&started, label), text_color(&before, label));
    }

    let half = host.frame(HALF, &tree, Input::default());
    let end = still(&tree, Input::default());
    for (node, from, to) in [(old, true, false), (new, false, true)] {
        let own = rect(&half, node);
        let quad = quad_at(&half, own).expect("on the way");
        between(quad.fill.a, fill(from).a, fill(to).a);
        // White on the way from or to a clear colour, never grey.
        assert!((quad.fill.r - 1.).abs() < 0.01, "{:?}", quad.fill);
        let shown = shadows(&half, own);
        assert_eq!(shown.len(), 2);
        let full = shadows(&before, rect(&before, old));
        for (found, full) in shown.iter().zip(&full) {
            between(found.offset_y, 0., full.offset_y);
            between(found.color.a, 0., full.color.a);
        }
    }
    let settled = host.frame(END, &tree, Input::default());
    assert_eq!(settled.scene.primitives, end);
    assert!(!host.running());
}

#[test]
fn a_return_in_the_middle_starts_at_what_is_shown() {
    let _lock = preference();
    let mut tree = tree(view(Variant::Default));
    let root = wrapper(&tree);
    let mut host = Host::new();
    host.frame(0, &tree, Input::default());
    tabs::select(&mut tree, root, 1);
    host.frame(1000, &tree, Input::default());
    let middle = host.frame(1060, &tree, Input::default());
    tabs::select(&mut tree, root, 0);
    let back = host.frame(1060, &tree, Input::default());
    for node in triggers(&tree) {
        let own = rect(&back, node);
        assert_eq!(
            quad_at(&back, own).unwrap().fill,
            quad_at(&middle, own).unwrap().fill
        );
        assert_eq!(shadows(&back, own), shadows(&middle, own));
    }
    for label in ["Alpha", "Beta"] {
        assert_eq!(text_color(&back, label), text_color(&middle, label));
    }
    assert!(host.running());
    // The way back takes no longer than the way there got.
    let settled = host.frame(1060 + 150, &tree, Input::default());
    assert_eq!(settled.scene.primitives, still(&tree, Input::default()));
    assert!(!host.running());
}

#[test]
fn hover_moves_the_text_colour() {
    let _lock = preference();
    let tree = tree(view(Variant::Default));
    let hovered = Input {
        hovered: Some(triggers(&tree)[1]),
        ..Default::default()
    };
    let mut host = Host::new();
    let rest = host.frame(0, &tree, Input::default());
    host.frame(1000, &tree, hovered);
    let half = host.frame(HALF, &tree, hovered);
    let end = host.frame(END, &tree, hovered);
    assert_eq!(end.scene.primitives, still(&tree, hovered));
    let [from, at, to] = [&rest, &half, &end].map(|out| text_color(out, "Beta"));
    between(at.r, from.r, to.r);
}

#[test]
fn focus_moves_the_ring_the_border_and_the_outline() {
    let _lock = preference();
    let tree = tree(view(Variant::Default));
    let node = triggers(&tree)[1];
    let focused = Input {
        focused: Some(node),
        ..Default::default()
    };
    let mut host = Host::new();
    host.frame(0, &tree, Input::default());
    let started = host.frame(1000, &tree, focused);
    let own = rect(&started, node);
    // The style of the outline changes at once, from the width it had.
    let outline = quad_at(&started, own.expand(3.)).expect("outline");
    assert_eq!(outline.stroke.unwrap().width, 3.);

    let half = host.frame(HALF, &tree, focused);
    let border = quad_at(&half, own).unwrap().stroke.unwrap().color;
    let to = color(trigger::root_border_color(
        trigger::Variant::Default,
        false,
        true,
    ));
    between(border.a, 0., to.a);
    // The ring grows from nothing to its spread, and 3 px to 1 px of outline
    // is cut to a whole pixel.
    assert!(quad_at(&half, own.expand(3. * share())).is_some(), "ring");
    let width = (3. - 2. * share()).floor().max(1.);
    let outline = quad_at(&half, own.expand(width)).expect("outline");
    assert_eq!(outline.stroke.unwrap().width, width);

    let end = host.frame(END, &tree, focused);
    assert_eq!(end.scene.primitives, still(&tree, focused));
    assert!(!host.running());

    // Without focus the outline goes at once and the ring shrinks.
    let left = host.frame(2000, &tree, Input::default());
    assert!(quad_at(&left, own.expand(1.)).is_none());
    assert!(quad_at(&left, own.expand(3.)).is_some(), "ring");
    assert!(host.running());
}

#[test]
fn an_outline_on_its_way_is_cut_to_whole_device_pixels() {
    let _lock = preference();
    let tree = tree(view(Variant::Default));
    let node = triggers(&tree)[1];
    let focused = Input {
        focused: Some(node),
        ..Default::default()
    };
    // A quarter of the way it is between 2.5 and 3 px.
    for (scale, width) in [(1., 2.), (2., 2.5)] {
        let mut host = Host::new();
        host.registry.set_device_pixel_ratio(scale);
        host.frame(0, &tree, Input::default());
        host.frame(1000, &tree, focused);
        let out = host.frame(1037, &tree, focused);
        let own = rect(&out, node);
        let outline = quad_at(&out, own.expand(width)).expect("outline");
        assert_eq!(outline.stroke.unwrap().width, width, "at {scale}x");
    }
}

#[test]
fn the_ring_of_the_selected_trigger_grows_beside_its_drop_shadow() {
    let _lock = preference();
    let tree = tree(view(Variant::Default));
    let node = triggers(&tree)[0];
    let focused = Input {
        focused: Some(node),
        ..Default::default()
    };
    let mut host = Host::new();
    let rest = host.frame(0, &tree, Input::default());
    host.frame(1000, &tree, focused);
    let half = host.frame(HALF, &tree, focused);
    let own = rect(&half, node);
    assert!(quad_at(&half, own.expand(3. * share())).is_some(), "ring");
    assert_eq!(shadows(&half, own).len(), 2);
    assert_eq!(shadows(&half, own), shadows(&rest, own));
}

#[test]
fn a_trigger_fades_as_it_is_disabled() {
    let _lock = preference();
    let off = || view(Variant::Default).item(TabItem::new("Gamma").disabled(true));
    let mut tree = tree(view(Variant::Default).item(TabItem::new("Gamma")));
    let mut host = Host::new();
    let rest = host.frame(0, &tree, Input::default());
    let spare = self::tree(off());
    let (root, spare_root) = (tree.root(), spare.root());
    let mut retired = Retired::default();
    mikui_runtime::reconcile::reconcile(&mut tree, root, spare, spare_root, &mut retired)
        .expect("applies");
    host.frame(1000, &tree, Input::default());
    let half = host.frame(HALF, &tree, Input::default());
    let end = host.frame(END, &tree, Input::default());
    assert_eq!(end.scene.primitives, still(&tree, Input::default()));
    let [from, at, to] = [&rest, &half, &end].map(|out| text_color(out, "Gamma").a);
    between(at, from, to);
}

#[test]
fn the_underline_follows_its_own_transition() {
    let _lock = preference();
    let mut tree = tree(view(Variant::Line));
    let mut host = Host::new();
    host.frame(0, &tree, Input::default());
    let root = wrapper(&tree);
    tabs::select(&mut tree, root, 1);
    host.frame(1000, &tree, Input::default());
    let half = host.frame(HALF, &tree, Input::default());
    let full = color(trigger::UNDERLINE_FILL).a;
    let at = trigger::UNDERLINE_TRANSITION.progress(Duration::from_millis(75));
    let lines = [false, true].map(|new| {
        let node = triggers(&tree)[usize::from(new)];
        let line = super::tabs::underline_rect(rect(&half, node), Orientation::Horizontal, false);
        quad_at(&half, line).expect("underline").fill.a
    });
    assert!((lines[0] - full * (1. - at)).abs() < 1e-4, "{lines:?}");
    assert!((lines[1] - full * at).abs() < 1e-4, "{lines:?}");
}

#[test]
fn the_label_and_the_icon_have_the_moving_colour() {
    let _lock = preference();
    let icon = || {
        mikui_svg::parse_svg(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><path d="M4 4h16v16H4z"/></svg>"#,
        )
        .expect("a valid icon")
    };
    let tree = tree(
        Tabs::new()
            .item(TabItem::new("Alpha"))
            .item(TabItem::new("Beta").icon(icon())),
    );
    let hovered = Input {
        hovered: Some(triggers(&tree)[1]),
        ..Default::default()
    };
    // What the icon is painted with, whichever way it is painted.
    let inked = |out: &WalkOutput, colour: Color| {
        let wanted = format!("{colour:?}");
        out.scene.primitives.iter().any(|p| {
            !matches!(
                p,
                Primitive::Text(_) | Primitive::Quad(_) | Primitive::Shadow(_)
            ) && format!("{p:?}").contains(&wanted)
        })
    };
    let mut host = Host::new();
    let rest = host.frame(0, &tree, Input::default());
    host.frame(1000, &tree, hovered);
    let half = host.frame(HALF, &tree, hovered);
    let [from, at] = [&rest, &half].map(|out| text_color(out, "Beta"));
    assert_ne!(from, at);
    // Without the vector lane no document icon is painted.
    if cfg!(feature = "slug") {
        assert!(inked(&rest, from), "the icon at rest");
        assert!(inked(&half, at), "the icon on the way");
    }
}

#[test]
fn a_cached_walk_is_a_fresh_walk_in_the_middle() {
    let _lock = preference();
    let mut tree = tree(view(Variant::Default));
    let root = wrapper(&tree);
    let (mut kept, mut fresh) = (Host::cached(), Host::new());
    let mut check = |millis, tree: &AppTree| {
        let kept = kept.frame(millis, tree, Input::default()).scene.primitives;
        let fresh = fresh.frame(millis, tree, Input::default()).scene.primitives;
        assert_eq!(kept, fresh, "{millis}");
    };
    check(0, &tree);
    check(10, &tree);
    tabs::select(&mut tree, root, 1);
    for millis in [1000, HALF, 1100, END, 1160] {
        check(millis, &tree);
    }
}

#[test]
fn reduced_motion_is_at_the_end_at_once() {
    let _lock = preference();
    let mut tree = tree(view(Variant::Line));
    let root = wrapper(&tree);
    let mut host = Host::new();
    host.frame(0, &tree, Input::default());
    tabs::select(&mut tree, root, 1);
    mikui_runtime::animation::set_reduced_motion(true);
    let out = host.frame(1000, &tree, Input::default());
    let running = host.running();
    mikui_runtime::animation::set_reduced_motion(false);
    assert_eq!(out.scene.primitives, still(&tree, Input::default()));
    assert!(!running);
}
