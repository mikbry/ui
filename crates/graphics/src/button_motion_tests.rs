//! The reference's `transition-all` on the canvas Button.

use std::collections::HashMap;
use std::time::Duration;

use mikui_color::{Oklch, Srgb};
use mikui_core::components::{
    Button, ButtonGroup, Calendar, InputGroup, InputGroupAlign, Mikui, TextField, View,
};
#[cfg(feature = "slug")]
use mikui_core::components::{ButtonIconPosition, Kbd};
use mikui_core::headless::CalendarDate;
use mikui_runtime::animation::set_reduced_motion;
use mikui_runtime::{ButtonSize, ButtonVariant, NodeId, NodeKind};
use mikui_style::element::{Foreground, Paint};
use mikui_style::measured::shadcn_nova::button::ROOT_TRANSITION;
use mikui_text::BitmapTextSystem;

use crate::components::BlendSpace;
use crate::scene::{Primitive, Quad};
#[cfg(feature = "slug")]
use crate::theme::button_paint_tests::chevron;
use crate::theme::{css_neutral_fill, recipe_color, srgb_over, WgpuTheme};
use crate::transitions::tests::preference;
use crate::types::{Color, Point, Rect, Size};
use crate::walker::{walk_app_tree_cached, WalkCache, WalkOptions, WalkOutput, WalkStats};
use crate::WgpuRendererRegistry;

/// The end of a move that starts at [`START`].
const START: u64 = 1000;
const HALF: u64 = START + 75;
const END: u64 = START + 150;

struct Page {
    /// Boxed: as in a host, the tree stays where it is while the cache lives.
    core: Box<Mikui>,
    registry: WgpuRendererRegistry,
    cache: WalkCache,
    text_system: BitmapTextSystem,
    theme: WgpuTheme,
    space: BlendSpace,
    hovered: Option<NodeId>,
    armed: Option<NodeId>,
    focused: Option<NodeId>,
}

impl Page {
    fn new(core: Mikui) -> Self {
        Self {
            core: Box::new(core),
            registry: WgpuRendererRegistry::with_defaults(),
            cache: WalkCache::new(),
            text_system: BitmapTextSystem::new(),
            theme: WgpuTheme::dark(),
            space: BlendSpace::Linear,
            hovered: None,
            armed: None,
            focused: None,
        }
    }

    fn one(button: Button) -> Self {
        Self::new(Mikui::new().child(View::new().child(button.on_press(|| {}))))
    }

    fn button(&self, label: &str) -> NodeId {
        let mut nodes = self.core.tree().nodes();
        let node = nodes
            .find(|node| matches!(&node.kind, NodeKind::Button(button) if button.label == label));
        node.expect("the button").id
    }

    fn options(&self) -> WalkOptions<'_> {
        static OFFSETS: std::sync::OnceLock<HashMap<NodeId, f32>> = std::sync::OnceLock::new();
        WalkOptions {
            viewport: Size::new(800., 600.),
            theme: self.theme,
            text_system: &self.text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.,
            scroll_offsets: OFFSETS.get_or_init(HashMap::new),
            hovered_node: self.hovered,
            armed_node: self.armed,
            focused_node: self.focused,
            root_backdrop: None,
            blend_space: self.space,
        }
    }

    fn walk(&mut self) -> (WalkOutput, WalkStats) {
        let mut cache = std::mem::take(&mut self.cache);
        let walked = walk_app_tree_cached(
            self.core.tree(),
            &self.registry,
            &self.options(),
            &mut cache,
        );
        self.cache = cache;
        walked.expect("walk")
    }

    fn frame(&mut self, millis: u64) -> WalkOutput {
        self.registry.begin_frame(Duration::from_millis(millis));
        let output = self.walk().0;
        self.registry.commit_frame();
        output
    }

    /// The same state, walked by a host that has no motion.
    fn settled(&self) -> WalkOutput {
        let registry = WgpuRendererRegistry::with_defaults();
        walk_app_tree_cached(
            self.core.tree(),
            &registry,
            &self.options(),
            &mut WalkCache::new(),
        )
        .expect("walk")
        .0
    }

    /// The app flushes its cache for a change of focus or of a press.
    fn flush(&mut self) {
        self.cache = WalkCache::new();
    }
}

fn button(label: &str) -> Button {
    Button::new(label).size(ButtonSize::Default)
}

fn quads(output: &WalkOutput) -> Vec<Quad> {
    let quads = output.scene.primitives.iter().filter_map(|p| match p {
        Primitive::Quad(quad) => Some(*quad),
        _ => None,
    });
    quads.collect()
}

fn hit(output: &WalkOutput, node: NodeId) -> Rect {
    let hit = output.hit_tests.iter().find(|hit| hit.node == node);
    hit.expect("a hit").rect
}

fn label(output: &WalkOutput, content: &str) -> (Point, Color) {
    let found = output.scene.primitives.iter().find_map(|p| match p {
        Primitive::Text(text) if text.content == content => {
            Some((text.rect.origin, text.style.color))
        }
        _ => None,
    });
    found.expect("the label")
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

/// The fill of the box: the first quad with one.
fn fill(output: &WalkOutput) -> Color {
    let found = quads(output).into_iter().find(|quad| quad.fill.a > 0.);
    found.map_or(Color::TRANSPARENT, |quad| quad.fill)
}

/// The ring: a transparent quad whose stroke reaches outside the box.
fn ring(output: &WalkOutput, node: NodeId) -> Option<Quad> {
    let rect = hit(output, node);
    quads(output)
        .into_iter()
        .find(|quad| quad.rect.size.width > rect.size.width && quad.stroke.is_some())
}

/// Hover the button, and give the settled frames before and after and the one
/// halfway.
fn hovering(page: &mut Page, name: &str) -> [WalkOutput; 3] {
    let before = page.frame(0);
    assert_eq!(before.scene.primitives, page.settled().scene.primitives);
    page.hovered = Some(page.button(name));
    let start = page.frame(START);
    // The first frame shows the old colour, converted to Oklab and back.
    let (was, is) = (fill(&before), fill(&start));
    assert!(
        close(was.r, is.r) && close(was.a, is.a),
        "the start: {is:?}"
    );
    assert!(page.registry.motion_running());
    let half = page.frame(HALF);
    let after = page.frame(END);
    assert_eq!(after.scene.primitives, page.settled().scene.primitives);
    assert!(!page.registry.motion_running());
    [before, half, after]
}

#[test]
fn the_paints_move_and_a_settled_frame_is_what_it_was() {
    let _lock = preference();
    for space in [BlendSpace::Linear, BlendSpace::SrgbDirect] {
        for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
            for variant in [
                ButtonVariant::Primary,
                ButtonVariant::Secondary,
                ButtonVariant::Destructive,
                ButtonVariant::Outline,
                ButtonVariant::Ghost,
            ] {
                let mut page = Page::one(button("Go").variant(variant));
                (page.space, page.theme) = (space, theme);
                let [before, half, after] = hovering(&mut page, "Go");
                let (from, mid, to) = (fill(&before), fill(&half), fill(&after));
                assert_ne!(mid, from, "{variant:?} {space:?}");
                assert_ne!(mid, to, "{variant:?} {space:?}");
            }
        }
    }
}

/// `from` moved toward `to` as far as 75 ms get, mixed as a browser mixes.
pub(crate) fn halfway(from: Color, to: Color) -> Color {
    let lab = |c: Color| {
        let oklch = Oklch::from_srgb(Srgb::new(c.r, c.g, c.b, c.a));
        let (sin, cos) = oklch.h.to_radians().sin_cos();
        let a = oklch.alpha;
        [oklch.l * a, oklch.c * cos * a, oklch.c * sin * a, a]
    };
    let share = ROOT_TRANSITION.progress(Duration::from_millis(75));
    let (from, to) = (lab(from), lab(to));
    let [l, a, b, alpha] = std::array::from_fn(|i| from[i] + (to[i] - from[i]) * share);
    let (l, a, b) = (l / alpha, a / alpha, b / alpha);
    let srgb = Oklch::with_alpha(l, a.hypot(b), b.atan2(a).to_degrees(), alpha).to_srgb();
    Color::rgba(srgb.r, srgb.g, srgb.b, srgb.a)
}

fn same(a: Color, b: Color) -> bool {
    close(a.r, b.r) && close(a.g, b.g) && close(a.b, b.b) && close(a.a, b.a)
}

/// The CSS paint of a state, resolved for the dark theme.
fn recipe(variant: &str, hover: bool) -> (Color, Color) {
    let colors = mikui_style::button::colors(variant, true, false, false);
    let state = if hover { colors.hover } else { colors.idle };
    let tokens = WgpuTheme::dark().tokens;
    (
        recipe_color(state.fill, &tokens),
        recipe_color(state.border, &tokens),
    )
}

#[test]
fn halfway_is_the_css_paints_mixed_and_then_composited() {
    let _lock = preference();
    for space in [BlendSpace::Linear, BlendSpace::SrgbDirect] {
        for (variant, name) in [
            (ButtonVariant::Outline, "outline"),
            (ButtonVariant::Ghost, "ghost"),
            (ButtonVariant::Destructive, "destructive"),
        ] {
            let mut page = Page::one(button("Go").variant(variant));
            page.space = space;
            let go = page.button("Go");
            let under = crate::walker::seed_ambient_background(&page.theme, None);
            let [_, half, _] = hovering(&mut page, "Go");
            let mixed = halfway(recipe(name, false).0, recipe(name, true).0);
            let wanted = if name == "destructive" {
                srgb_over(mixed, under)
            } else {
                css_neutral_fill(mixed, under, space)
            };
            let rect = hit(&half, go);
            let shown = quads(&half)
                .into_iter()
                .find(|quad| quad.rect == rect || rect.size.width - quad.rect.size.width < 3.)
                .expect("the box")
                .fill;
            assert!(
                same(shown, wanted),
                "{name} {space:?}: {shown:?} {wanted:?}"
            );
        }
    }
}

/// The destructive focus border leaving: red over the page, as CSS blends it.
#[test]
fn a_leaving_focus_border_is_composited_halfway() {
    let _lock = preference();
    for space in [BlendSpace::Linear, BlendSpace::SrgbDirect] {
        let mut page = Page::one(button("Go").variant(ButtonVariant::Destructive));
        page.space = space;
        let go = page.button("Go");
        let under = crate::walker::seed_ambient_background(&page.theme, None);
        page.focused = Some(go);
        page.frame(0);
        page.focused = None;
        page.flush();
        page.frame(START);
        let half = page.frame(HALF);
        let colors = mikui_style::button::colors("destructive", true, false, false);
        let tokens = page.theme.tokens;
        let from = recipe_color(colors.focus_border, &tokens);
        let mixed = halfway(from, recipe("destructive", false).1);
        let wanted = srgb_over(mixed, under);
        let rect = hit(&half, go);
        let border = quads(&half)
            .into_iter()
            .filter(|quad| quad.rect == rect)
            .find_map(|quad| quad.stroke)
            .expect("the border")
            .color;
        assert!(same(border, wanted), "{space:?}: {border:?} {wanted:?}");
    }
}

#[test]
fn an_inherited_text_colour_moves_when_the_parent_s_changes() {
    let _lock = preference();
    let mut page = Page::one(button("Go").variant(ButtonVariant::Outline));
    let parent = page
        .core
        .tree()
        .get(page.button("Go"))
        .unwrap()
        .parent
        .unwrap();
    let before = label(&page.frame(0), "Go").1;
    let tone = Foreground(Paint::Primary);
    page.core.tree_mut().set_presentation(parent, tone);
    page.flush();
    page.frame(START);
    let half = label(&page.frame(HALF), "Go").1;
    let after = label(&page.frame(END), "Go").1;
    assert_ne!(before, after);
    assert!(half != before && half != after, "{half:?}");
}

/// The ring lies under the border where the raw fill of the frame is opaque.
#[test]
fn the_ring_goes_under_the_border_by_the_alpha_of_the_frame() {
    let _lock = preference();
    let mut page = Page::one(button("Go"));
    let go = page.button("Go");
    let ring_first = |output: &WalkOutput| {
        let quads = quads(output);
        let rect = hit(output, go);
        quads[0].rect.size.width > rect.size.width
    };
    page.focused = Some(go);
    page.frame(0);
    assert!(ring_first(&page.settled()), "opaque at rest");
    page.hovered = Some(go);
    assert!(ring_first(&page.frame(START)), "still opaque");
    assert!(!ring_first(&page.frame(HALF)), "opaque towards translucent");
    assert!(!ring_first(&page.frame(END)));
    page.hovered = None;
    page.frame(2000);
    assert!(!ring_first(&page.frame(2075)), "translucent towards opaque");
    assert!(
        !ring_first(&page.frame(2112)),
        "nearly opaque is not opaque"
    );
    assert!(ring_first(&page.frame(2150)));
}

#[test]
fn a_ring_fades_in_and_out_by_colour_and_width() {
    let _lock = preference();
    let mut page = Page::one(button("Go").variant(ButtonVariant::Destructive));
    // Keeps the CSS alpha.
    page.space = BlendSpace::SrgbDirect;
    let go = page.button("Go");
    let idle = page.frame(0);
    assert!(ring(&idle, go).is_none());
    page.focused = Some(go);
    page.flush();
    page.frame(START);
    let half = ring(&page.frame(HALF), go).expect("a ring halfway in");
    let full = ring(&page.frame(END), go).expect("a ring");
    let width = |quad: &Quad| quad.rect.size.width;
    assert!(width(&half) < width(&full));
    let alpha = |quad: &Quad| quad.stroke.expect("a stroke").color.a;
    assert!(alpha(&half) < alpha(&full));
    page.focused = None;
    page.flush();
    page.frame(2000);
    let leaving = ring(&page.frame(2075), go).expect("a ring halfway out");
    assert!(width(&leaving) < width(&full));
    let gone = page.frame(2150);
    assert!(ring(&gone, go).is_none());
    assert_eq!(gone.scene.primitives, idle.scene.primitives);
}

#[cfg(feature = "slug")]
#[test]
fn the_press_shift_moves_box_label_and_icon_but_not_the_hit() {
    let _lock = preference();
    let shortcut = button("Go")
        .icon(ButtonIconPosition::Start, chevron())
        .shortcut(Kbd::new("K"));
    let mut page = Page::one(shortcut);
    let go = page.button("Go");
    let at = |output: &WalkOutput| {
        let icon = output.scene.primitives.iter().find_map(|p| match p {
            Primitive::Icon(icon) => Some(icon.rect.origin.y),
            Primitive::VectorPath(path) => Some(path.origin_px[1]),
            _ => None,
        });
        let chrome = quads(output)[0].rect.origin.y;
        (
            chrome,
            label(output, "Go").0.y,
            icon.expect("an icon"),
            label(output, "K").0.y,
        )
    };
    let rest = at(&page.frame(0));
    let area = hit(&page.settled(), go);
    for (start, down) in [(START, true), (2000, false)] {
        page.armed = down.then_some(go);
        page.flush();
        let first = at(&page.frame(start));
        let half = page.frame(start + 75);
        let shown = at(&half);
        let end = at(&page.frame(start + 150));
        let moved = shown.0 - first.0;
        assert!(moved.abs() > 0.1 && moved.abs() < (end.0 - first.0).abs());
        assert!(close(shown.1 - first.1, moved), "label {shown:?}");
        assert!(close(shown.2 - first.2, moved), "icon {shown:?}");
        assert!(close(shown.3 - first.3, moved), "end content {shown:?}");
        assert_eq!(hit(&half, go), area);
    }
    assert_eq!(at(&page.frame(3000)), rest);
}

/// What the DOM gives no transition: no size, inline, and reduced motion.
#[test]
fn the_others_change_at_once() {
    let _lock = preference();
    let inline = button("Go")
        .variant(ButtonVariant::Link)
        .size(ButtonSize::Inline);
    for (still, reduced) in [
        (Button::new("Go"), false),
        (inline, false),
        (button("Go"), true),
    ] {
        set_reduced_motion(reduced);
        let mut page = Page::one(still);
        page.frame(0);
        page.hovered = Some(page.button("Go"));
        let at_once = page.frame(START);
        let running = page.registry.motion_running();
        let settled = page.settled();
        set_reduced_motion(false);
        assert_eq!(at_once.scene.primitives, settled.scene.primitives);
        assert!(!running);
    }
    // The same hover moves a sized Button.
    let mut page = Page::one(button("Go"));
    hovering(&mut page, "Go");
}

#[test]
fn a_button_that_appears_is_there_at_once() {
    let _lock = preference();
    let mut page = Page::one(button("Go"));
    let go = page.button("Go");
    (page.hovered, page.focused, page.armed) = (Some(go), Some(go), Some(go));
    let first = page.frame(0);
    assert_eq!(first.scene.primitives, page.settled().scene.primitives);
    assert!(!page.registry.motion_running());
    // From then on it moves.
    (page.hovered, page.focused, page.armed) = (None, None, None);
    page.flush();
    page.frame(START);
    assert!(page.registry.motion_running());
}

#[test]
fn a_calendar_day_moves() {
    let _lock = preference();
    let date = CalendarDate::new(2026, 3, 4).expect("a date");
    let mut page = Page::new(Mikui::new().child(Calendar::new(date)));
    let day = page.button("10");
    let at = |output: &WalkOutput| {
        let rect = hit(output, day);
        let found = quads(output).into_iter().find(|quad| quad.rect == rect);
        found.expect("the day").fill
    };
    let before = at(&page.frame(0));
    page.hovered = Some(day);
    page.frame(START);
    let half = at(&page.frame(HALF));
    let after = at(&page.frame(END));
    assert_ne!(before, after);
    assert!(half != before && half != after, "{half:?}");
}

#[test]
fn a_button_that_turns_disabled_moves_to_the_faded_look() {
    let _lock = preference();
    let mut page = Page::one(button("Go"));
    page.space = BlendSpace::SrgbDirect;
    let go = page.button("Go");
    page.hovered = Some(go);
    page.frame(0);
    if let NodeKind::Button(props) = &mut page.core.tree_mut().get_mut(go).unwrap().kind {
        props.disabled = true;
    }
    page.core.tree_mut().mark_dirty();
    page.frame(START);
    let half = fill(&page.frame(HALF));
    let after = page.frame(END);
    assert_eq!(after.scene.primitives, page.settled().scene.primitives);
    assert_ne!(half, fill(&after));
}

#[test]
fn a_grouped_action_moves() {
    let _lock = preference();
    let group = InputGroup::new(TextField::new("").placeholder("Name")).action(
        InputGroupAlign::InlineEnd,
        Button::new("Go")
            .variant(ButtonVariant::Ghost)
            .on_press(|| {}),
    );
    let mut page = Page::new(Mikui::new().child(group));
    let go = page.button("Go");
    let before = label(&page.frame(0), "Go").1;
    page.hovered = Some(go);
    page.frame(START);
    let half = label(&page.frame(HALF), "Go").1;
    let after = label(&page.frame(END), "Go").1;
    assert!(half != before && half != after);
}

#[test]
fn after_a_hover_only_what_changes_is_walked() {
    let _lock = preference();
    let list = (0..6).fold(View::new(), |list, i| {
        list.child(View::new().child(button(&format!("b{i}")).on_press(|| {})))
    });
    let mut page = Page::new(Mikui::new().child(list));
    let count = |page: &mut Page, millis| {
        page.registry.begin_frame(Duration::from_millis(millis));
        let stats = page.walk().1;
        page.registry.commit_frame();
        (stats.walked, stats.reused)
    };
    count(&mut page, 0);
    assert_eq!(count(&mut page, 10), (0, 1), "all of the still list");
    page.hovered = Some(page.button("b2"));
    let moving = count(&mut page, START);
    // The list, the Button and the View around it; five rows are replayed.
    assert_eq!(moving, (3, 5));
    assert_eq!(count(&mut page, HALF), moving);
    let end = START + ROOT_TRANSITION.duration.as_millis() as u64;
    assert_eq!(count(&mut page, end), moving);
    assert_eq!(count(&mut page, end + 10), (0, 1));
}

#[test]
fn a_joined_segment_keeps_its_places_halfway() {
    let _lock = preference();
    let segment = |label| {
        button(label)
            .variant(ButtonVariant::Destructive)
            .on_press(|| {})
    };
    let group = ButtonGroup::new()
        .child(segment("First"))
        .child(segment("Go"));
    let mut page = Page::new(Mikui::new().child(View::new().child(group)));
    // Keeps the CSS alpha.
    page.space = BlendSpace::SrgbDirect;
    let go = page.button("Go");
    let places = |output: &WalkOutput| {
        let clips: Vec<_> = output
            .scene
            .primitives
            .iter()
            .filter_map(|primitive| match primitive {
                Primitive::PushClip(rect) => Some(*rect),
                _ => None,
            })
            .collect();
        (hit(output, go), clips, label(output, "Go").0)
    };
    let rest = places(&page.frame(0));
    assert_eq!(rest.1, [rest.0], "the segment without a border is clipped");
    page.focused = Some(go);
    page.flush();
    page.frame(START);
    let half = page.frame(HALF);
    let full = page.frame(END);
    assert_eq!(places(&half), rest);
    assert_eq!(places(&full), rest);
    // Reaching a pixel under the border, with the width the motion gives.
    let width = |output: &WalkOutput| {
        let found = quads(output)
            .into_iter()
            .find(|quad| quad.fill.a == 0. && quad.rect.size.width > rest.0.size.width + 1.);
        found.and_then(|quad| quad.stroke).expect("a ring").width
    };
    assert!(width(&half) > 1. && width(&half) < width(&full));
}
