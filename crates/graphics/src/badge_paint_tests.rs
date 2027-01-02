//! The canvas's measured Badge.

use std::collections::HashMap;
use std::time::Duration;

use mikui_core::components::{
    Badge, BadgeVariant, Button, ButtonIconPosition, Field, Mikui, ScrollArea, TextField, View,
};
use mikui_runtime::animation::set_reduced_motion;
use mikui_runtime::{NodeId, NodeKind};
use mikui_style::element::{Foreground, Inheritable, Paint};
use mikui_style::measured::shadcn_nova::badge::{self as measured, Variant};
use mikui_style::recipe::{Color as Named, Token};
use mikui_text::{layout_width_px, CompositeTextSystem, FontId};

use crate::button_motion_tests::halfway;
use crate::components::{halo_color, measure_label_width, BlendSpace};
use crate::tessellation::snap_box;
use crate::theme::button_paint_tests::chevron;
use crate::theme::{css_neutral_fill, recipe_color, srgb_over, WgpuTheme};
use crate::transitions::tests::preference;
use crate::types::{Color, Point, Primitive, Quad, Rect, Size, Text};
use crate::walker::seed_ambient_background;
use crate::walker::{walk_app_tree_cached, WalkCache, WalkOptions, WalkOutput, WalkStats};
use crate::WgpuRendererRegistry;

/// A face whose advances are fractions of a pixel.
fn faces() -> (CompositeTextSystem, FontId) {
    let bytes: &[u8] = include_bytes!("../../text/tests/fixtures/lato/Lato-Regular.ttf");
    let mut system = CompositeTextSystem::new();
    let font = system
        .register_sfnt_face(bytes.to_vec().into(), 0)
        .expect("Lato registers");
    (system, font)
}

struct Page {
    /// Boxed: as in a host, the tree stays where it is while the cache lives.
    core: Box<Mikui>,
    registry: WgpuRendererRegistry,
    cache: WalkCache,
    text_system: CompositeTextSystem,
    font: FontId,
    theme: WgpuTheme,
    space: BlendSpace,
    hovered: Option<NodeId>,
    focused: Option<NodeId>,
}

impl Page {
    fn new(view: View) -> Self {
        let (text_system, font) = faces();
        Self {
            core: Box::new(Mikui::new().child(view)),
            registry: WgpuRendererRegistry::with_defaults(),
            cache: WalkCache::new(),
            text_system,
            font,
            theme: WgpuTheme::dark(),
            space: BlendSpace::Linear,
            hovered: None,
            focused: None,
        }
    }

    fn badges(&self) -> Vec<NodeId> {
        let nodes = self.core.tree().nodes().filter(
            |node| matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "badge"),
        );
        nodes.map(|node| node.id).collect()
    }

    fn options(&self) -> WalkOptions<'_> {
        static OFFSETS: std::sync::OnceLock<HashMap<NodeId, f32>> = std::sync::OnceLock::new();
        WalkOptions {
            viewport: Size::new(800., 600.),
            theme: self.theme,
            text_system: &self.text_system,
            slug_font_id: Some(self.font),
            slug_font_id_bold: Some(self.font),
            slug_font_id_medium: Some(self.font),
            caret_visible: true,
            focus_ring_fade_delta: 1.,
            scroll_offsets: OFFSETS.get_or_init(HashMap::new),
            hovered_node: self.hovered,
            armed_node: None,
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

    /// The same state, walked by a host that has no motion and no cache.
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

    fn focus(&mut self, node: NodeId) {
        self.focused = Some(node);
    }

    fn width(&self, label: &str) -> f32 {
        let recipe = mikui_style::badge::badge();
        let (size, line) = (recipe.font_size as f32, recipe.line_height as f32);
        measure_label_width(&self.text_system, self.font, size, line, label)
    }
}

fn place(output: &WalkOutput, node: NodeId) -> Rect {
    let found = output.layouts.iter().find(|layout| layout.node == node);
    found.expect("a place").rect
}

fn text<'a>(output: &'a WalkOutput, content: &str) -> &'a Text {
    let found = output.scene.primitives.iter().find_map(|p| match p {
        Primitive::Text(text) if text.content == content => Some(text),
        _ => None,
    });
    found.expect("the label")
}

fn row(badges: impl IntoIterator<Item = Badge>) -> View {
    let row = View::new().class("flex flex-row items-center gap-2");
    badges.into_iter().fold(row, View::child)
}

#[test]
fn a_badge_is_as_wide_as_its_label_and_chrome() {
    let labels = ["Badge", "Secondary", "Destructive", "Outline"];
    let mut page = Page::new(row(labels.map(|label| Badge::new(label).nova())));
    let output = page.frame(0);
    let recipe = mikui_style::badge::badge();
    let chrome = (recipe.inset(false) * 2) as f32;
    let mut next: Option<f32> = None;
    for (label, node) in labels.into_iter().zip(page.badges()) {
        let rect = place(&output, node);
        // A browser's layout unit is 1/64 px, rounded up.
        let wanted = layout_width_px(page.width(label)) + chrome;
        assert!(
            (rect.size.width - wanted).abs() < 1e-3,
            "{label}: {rect:?}, wanted {wanted}"
        );
        if let Some(x) = next {
            assert!((rect.origin.x - x).abs() < 1e-3, "{label}: {rect:?}");
        }
        next = Some(rect.width_end() + 8.);
    }
}

#[test]
fn no_label_is_narrower_than_itself() {
    let letters = "AVTWaifjlmnoy .-0123456789";
    let labels: Vec<String> = (1..=letters.len())
        .flat_map(|end| {
            (0..end)
                .step_by(3)
                .map(move |from| letters[from..end].to_owned())
        })
        .collect();
    for adorned in [false, true] {
        for chunk in labels.chunks(8) {
            let badges = chunk.iter().map(|label| {
                let badge = Badge::new(label.clone()).nova();
                if adorned {
                    badge.icon(ButtonIconPosition::Start, chevron())
                } else {
                    badge
                }
            });
            let mut page = Page::new(View::new().child(row(badges)));
            let output = page.frame(0);
            for label in chunk {
                let given = text(&output, label).rect.size.width;
                assert!(
                    given >= page.width(label),
                    "{label:?}: {given} < {}",
                    page.width(label)
                );
            }
        }
    }
}

const END: u64 = 1150;

const VARIANTS: [(BadgeVariant, Variant); 6] = [
    (BadgeVariant::Default, Variant::Default),
    (BadgeVariant::Secondary, Variant::Secondary),
    (BadgeVariant::Destructive, Variant::Destructive),
    (BadgeVariant::Outline, Variant::Outline),
    (BadgeVariant::Ghost, Variant::Ghost),
    (BadgeVariant::Link, Variant::Link),
];

fn themed(page: &Page, paint: mikui_style::element::Paint) -> Color {
    let Paint::Themed { light, dark } = paint else {
        panic!("a themed paint")
    };
    let dark_theme = page.theme == WgpuTheme::dark();
    recipe_color(if dark_theme { dark } else { light }, &page.theme.tokens)
}

fn one(badge: Badge) -> Page {
    Page::new(View::new().child(badge))
}

fn quads(output: &WalkOutput) -> impl Iterator<Item = &Quad> {
    output.scene.primitives.iter().filter_map(|p| match p {
        Primitive::Quad(quad) => Some(quad),
        _ => None,
    })
}

/// The quad whose rect is `outset` outside the badge's painted box.
fn around(output: &WalkOutput, node: NodeId, outset: f32) -> Option<Quad> {
    let rect = snap_box(place(output, node), 1., 1.).expect("a box");
    let rect = rect.expand(outset);
    quads(output).find(|quad| quad.rect == rect).copied()
}

fn under(page: &Page) -> Color {
    seed_ambient_background(&page.theme, None)
}

#[test]
fn the_box_of_a_badge_at_a_fractional_place_is_on_device_pixels() {
    for ratio in [1.0_f32, 2.0] {
        let mut page = Page::new(row(
            ["Badge", "Secondary"].map(|label| Badge::new(label).nova())
        ));
        page.registry.set_device_pixel_ratio(ratio);
        let output = page.frame(0);
        let node = page.badges()[1];
        let rect = place(&output, node);
        assert!(
            (rect.origin.x * ratio).fract() > 0.01,
            "not fractional: {rect:?}"
        );
        // The default Badge has no border, so nothing else moves its fill.
        let quad = quads(&output)
            .find(|quad| (quad.rect.origin.x - rect.origin.x).abs() < 1.)
            .expect("the box");
        assert!(quad.stroke.is_none(), "{quad:?}");
        for edge in [quad.rect.origin.x, quad.rect.width_end()] {
            let device = edge * ratio;
            assert!((device - device.round()).abs() < 1e-3, "{ratio}: {quad:?}");
        }
        assert!((quad.rect.origin.x - rect.origin.x).abs() <= 0.5 / ratio);
        // The label keeps the layout's width.
        let chrome = (mikui_style::badge::badge().inset(false) * 2) as f32;
        let label = text(&output, "Secondary").rect.size.width;
        assert!((label - (rect.size.width - chrome)).abs() < 1e-3);
    }
}

#[test]
fn the_radius_follows_the_theme_up_to_a_pill() {
    let mut page = one(Badge::new("New").nova());
    let node = page.badges()[0];
    let recipe = mikui_style::badge::badge();
    for theme_radius in [2.0, page.theme.tokens.spacing.radius_relaxed, 40.] {
        page.theme.tokens.spacing.radius_relaxed = theme_radius;
        let output = page.frame(0);
        let quad = around(&output, node, 0.).expect("the box");
        let wanted = recipe.radius_px(theme_radius);
        assert_eq!(quad.corner_radii.top_left, wanted, "{theme_radius}");
    }
    assert!(recipe.radius_px(2.0) < recipe.height as f32 / 2.0);
    assert_eq!(recipe.radius_px(40.), recipe.height as f32 / 2.0);
}

/// The reference clips no background, so a translucent border shows the
/// badge's own fill, not what is around the badge.
#[test]
fn a_translucent_border_lies_over_the_fill() {
    let palette = mikui_style::badge::BadgePalette::BLUE;
    let mut page = one(Badge::new("New")
        .variant(BadgeVariant::Outline)
        .palette(palette));
    let output = page.frame(0);
    let stroke = around(&output, page.badges()[0], 0.)
        .and_then(|quad| quad.stroke)
        .expect("a border");
    let [r, g, b] = palette.dark.background;
    let fill = recipe_color(Named::Srgb([r, g, b]), &page.theme.tokens);
    let border = themed(&page, measured::root_border_color(Variant::Outline, false));
    assert!(border.a < 1.0, "{border:?}");
    let wanted = css_neutral_fill(border, srgb_over(fill, under(&page)), page.space);
    assert_eq!(stroke.color, wanted);
}

#[test]
fn an_invalid_badge_has_its_border_and_rings_only_with_focus() {
    let recipe = mikui_style::badge::badge();
    let width = recipe.focus_width as f32;
    for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
        for (variant, measured_variant) in VARIANTS {
            let mut page = one(Badge::new("New").variant(variant).invalid(true).link("#"));
            page.theme = theme;
            let node = page.badges()[0];
            for focused in [false, true] {
                if focused {
                    page.focus(node);
                }
                let output = page.settled();
                let at = format!("{variant:?} focused={focused}");
                let border = around(&output, node, 0.)
                    .and_then(|quad| quad.stroke)
                    .expect("a border");
                let named = measured::link_border_color(measured_variant, true, focused);
                let mut expected = themed(&page, named);
                if focused {
                    // The browser's ring paints the border too, in the colour of
                    // a valid link's ring.
                    let valid = measured::link_shadows(Variant::Default, false, true);
                    expected = srgb_over(themed(&page, valid[0].color), expected);
                }
                assert_eq!(border.color, expected, "{at}");
                let ring = around(&output, node, width).and_then(|quad| quad.stroke);
                let wanted = measured::link_shadows(measured_variant, true, focused)
                    .first()
                    .map(|shadow| {
                        let color = themed(&page, shadow.color);
                        halo_color(color, under(&page), page.space)
                    });
                assert_eq!(ring.map(|ring| ring.color), wanted, "{at}");
            }
            // Not a link: the border alone.
            let mut page = one(Badge::new("New").variant(variant).invalid(true));
            page.theme = theme;
            let node = page.badges()[0];
            let output = page.settled();
            let border = around(&output, node, 0.)
                .and_then(|quad| quad.stroke)
                .expect("a border");
            let named = measured::root_border_color(measured_variant, true);
            assert_eq!(border.color, themed(&page, named), "{variant:?}");
            assert_eq!(around(&output, node, width), None, "{variant:?}");
        }
    }
}

#[test]
fn a_ghost_badge_takes_the_colour_around_it_with_a_warm_cache() {
    let _lock = preference();
    let mut page = one(Badge::new("New")
        .variant(BadgeVariant::Ghost)
        .icon(ButtonIconPosition::Start, chevron()));
    let tree = page.core.tree();
    let view = tree.get(page.badges()[0]).and_then(|node| node.parent);
    let view = view.expect("its container");
    for (step, token) in [Token::Destructive, Token::Primary].into_iter().enumerate() {
        let paint = Paint::Themed {
            light: Named::Token(token),
            dark: Named::Token(token),
        };
        page.core
            .tree_mut()
            .set_presentation(view, Foreground(paint));
        let wanted = recipe_color(Named::Token(token), &page.theme.tokens);
        let start = 1000 * step as u64;
        page.frame(start);
        let moved = page.frame(start + END);
        assert_eq!(moved.scene.primitives, page.settled().scene.primitives);
        assert_eq!(text(&moved, "New").style.color, wanted, "{token:?}");
        // A settled badge is replayed, not walked again.
        let (again, stats) = page.walk();
        assert!(stats.reused > 0, "{stats:?}");
        assert_eq!(again.scene.primitives, moved.scene.primitives);
    }
}

#[test]
fn hover_and_focus_move_as_the_reference_does() {
    let _lock = preference();
    let mut page = one(Badge::new("New").variant(BadgeVariant::Ghost).link("#"));
    let node = page.badges()[0];
    let rest = page.frame(0);
    let recipe = mikui_style::badge::badge();

    page.hovered = Some(node);
    page.frame(1000);
    let half = page.frame(1075);
    let after = page.frame(END);
    assert_eq!(after.scene.primitives, page.settled().scene.primitives);
    let from = text(&rest, "New").style.color;
    let to = text(&after, "New").style.color;
    let Inheritable::Own(paint) = measured::link_text_color(Variant::Ghost, true) else {
        panic!("a hovered ghost link has its own colour")
    };
    assert_eq!(to, themed(&page, paint));
    let mid = text(&half, "New").style.color;
    let wanted = halfway(from, to);
    assert!(
        close(mid, wanted) && mid != from && mid != to,
        "{mid:?} {wanted:?}"
    );

    // The ring grows with the focus.
    page.focus(node);
    page.frame(2000);
    let half = page.frame(2075);
    let after = page.frame(2150);
    assert_eq!(after.scene.primitives, page.settled().scene.primitives);
    let width = recipe.focus_width as f32;
    let share = measured::LINK_TRANSITION.progress(Duration::from_millis(75));
    let moving = around(&half, node, width * share).and_then(|quad| quad.stroke);
    assert!(
        (moving.expect("a ring").width - width * share).abs() < 1e-3,
        "{moving:?}"
    );
    assert!(around(&after, node, width).is_some());
}

#[test]
fn nothing_moves_with_reduced_motion_or_on_arrival() {
    let _lock = preference();
    for reduced in [false, true] {
        set_reduced_motion(reduced);
        let mut page = one(Badge::new("New").variant(BadgeVariant::Ghost).link("#"));
        let node = page.badges()[0];
        page.hovered = Some(node);
        let first = page.frame(0);
        let arrived = page.settled();
        page.hovered = None;
        let next = page.frame(1000);
        let settled = page.settled();
        let running = page.registry.motion_running();
        set_reduced_motion(false);
        assert_eq!(first.scene.primitives, arrived.scene.primitives);
        assert_eq!(running, !reduced);
        assert_eq!(next.scene.primitives == settled.scene.primitives, reduced);
    }
}

#[test]
fn a_focused_link_has_the_browsers_outline_over_its_ring() {
    let recipe = mikui_style::badge::badge();
    let width = recipe.outline_width as f32;
    let offset = recipe.outline_offset as f32;
    // The reference's greys, against the box and outside that.
    for (theme, greys) in [
        (WgpuTheme::light(), [208u8, 255]),
        (WgpuTheme::dark(), [66, 16]),
    ] {
        for (variant, _) in VARIANTS {
            for invalid in [false, true] {
                let badge = Badge::new("New").variant(variant).invalid(invalid);
                let mut page = one(badge.link("#"));
                page.theme = theme;
                let node = page.badges()[0];
                let at = format!("{variant:?} invalid={invalid}");
                assert_eq!(around(&page.settled(), node, offset + width), None);
                page.focus(node);
                let output = page.settled();
                let place = |outset| {
                    let found = around(&output, node, outset).expect("a quad");
                    quads(&output).position(|quad| *quad == found)
                };
                let mut last = place(recipe.focus_width as f32);
                for (outset, byte) in [offset, offset + width].into_iter().zip(greys) {
                    let stroke = around(&output, node, outset).and_then(|quad| quad.stroke);
                    let stroke = stroke.expect("a line of the outline");
                    let grey = f32::from(byte) / 255.0;
                    assert_eq!(stroke.color, Color::rgb(grey, grey, grey), "{at}");
                    assert_eq!(stroke.width, width, "{at}");
                    assert!(last < place(outset), "{at}");
                    last = place(outset);
                }
            }
        }
    }
}

#[test]
fn a_kept_badge_link_follows_the_focus() {
    let _lock = preference();
    let mut page = Page::new(row(["One", "Two"].map(|label| Badge::new(label).link("#"))));
    let badges = page.badges();
    page.frame(0);
    let focus = [Some(badges[0]), Some(badges[1]), None];
    for (step, focused) in focus.into_iter().enumerate() {
        page.focused = focused;
        let start = 1000 * (step as u64 + 1);
        page.frame(start);
        let shown = page.frame(start + END);
        assert_eq!(shown.scene.primitives, page.settled().scene.primitives);
        assert!(page.walk().1.reused > 0, "the badges are kept");
    }
}

#[test]
fn a_badge_with_a_spinner_asks_for_it_on_every_walk() {
    let mut page = one(Badge::new("New").spinner(ButtonIconPosition::Start));
    for _ in 0..2 {
        page.registry.animation_slots.replace(Some(Vec::new()));
        page.walk();
        let slots = page.registry.animation_slots.take().expect("recording");
        assert_eq!(slots.len(), 1);
    }
}

fn close(a: Color, b: Color) -> bool {
    [a.r - b.r, a.g - b.g, a.b - b.b, a.a - b.a]
        .into_iter()
        .all(|d| d.abs() < 1e-3)
}

/// What is painted of the badge's fill and of its label, with the opacity around each.
fn drawn_under(output: &WalkOutput, node: NodeId) -> [Color; 2] {
    let rect = snap_box(place(output, node), 1., 1.).expect("a box");
    let (mut open, mut found) = (vec![1.0], [Color::TRANSPARENT; 2]);
    for primitive in &output.scene.primitives {
        let under = *open.last().expect("the page");
        match primitive {
            Primitive::PushTransform(transform) => open.push(under * transform.opacity),
            Primitive::PopTransform => drop(open.pop()),
            Primitive::Quad(quad) if quad.rect == rect => {
                found[0] = quad.fill.multiply_alpha(under);
            }
            Primitive::Text(text) if text.content == "Beta" => {
                found[1] = text.style.color.multiply_alpha(under);
            }
            _ => {}
        }
    }
    found
}

#[test]
fn a_label_badge_follows_its_field_as_the_label_does() {
    let _lock = preference();
    let destructive =
        |page: &Page| recipe_color(Named::Token(Token::Destructive), &page.theme.tokens);
    let field = |variant, disabled, invalid| {
        let badge = Badge::new("Beta").variant(variant).nova();
        let field = Field::new("Name", TextField::new("").id("name"))
            .label_badge(badge)
            .disabled(disabled)
            .invalid(invalid);
        Page::new(View::new().child(field))
    };
    // CSS fades the finished badge, so its label keeps the badge's own fill under it.
    for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
        for variant in [BadgeVariant::Default, BadgeVariant::Secondary] {
            let [enabled, disabled] = [false, true].map(|disabled| {
                let mut page = field(variant, disabled, false);
                page.theme = theme;
                let output = page.frame(0);
                drawn_under(&output, page.badges()[0])
            });
            let backdrop = seed_ambient_background(&theme, None);
            let opacity = mikui_style::field::field().disabled_opacity;
            let fill = srgb_over(enabled[0], backdrop);
            let wanted = [fill, srgb_over(enabled[1], fill)]
                .map(|color| srgb_over(color.multiply_alpha(opacity), backdrop));
            let fill = srgb_over(disabled[0], backdrop);
            let shown = [fill, srgb_over(disabled[1], fill)];
            for (shown, wanted) in shown.into_iter().zip(wanted) {
                assert!(
                    close(shown, wanted),
                    "{variant:?}: {shown:?}, CSS {wanted:?}"
                );
            }
        }
    }
    // So does its border, translucent in dark: the group is mixed as CSS mixes it,
    // whatever the target blends in.
    for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
        for space in [BlendSpace::Linear, BlendSpace::SrgbDirect] {
            let mut page = field(BadgeVariant::Outline, true, false);
            (page.theme, page.space) = (theme, space);
            let output = page.frame(0);
            let rect = snap_box(place(&output, page.badges()[0]), 1., 1.).expect("a box");
            let mut quads = output.scene.primitives.iter().filter_map(|it| match it {
                Primitive::Quad(quad) if quad.rect == rect => quad.stroke,
                _ => None,
            });
            let shown = quads.next().expect("a border").color;
            let backdrop = seed_ambient_background(&theme, None);
            let border = recipe_color(Named::Token(Token::Border), &theme.tokens);
            let opacity = mikui_style::field::field().disabled_opacity;
            let wanted = srgb_over(
                srgb_over(border, backdrop).multiply_alpha(opacity),
                backdrop,
            );
            assert!(close(shown, wanted), "{space:?}: {shown:?}, CSS {wanted:?}");
        }
    }
    // Only a badge without a colour of its own takes the invalid field's.
    for (variant, takes) in [
        (BadgeVariant::Ghost, true),
        (BadgeVariant::Secondary, false),
    ] {
        let mut page = field(variant, false, true);
        let output = page.frame(0);
        let colour = text(&output, "Beta").style.color;
        assert_eq!(colour == destructive(&page), takes, "{variant:?}");
    }
}

fn middle(rect: Rect) -> Point {
    let (x, y) = (rect.origin.x, rect.origin.y);
    Point::new(x + rect.size.width / 2., y + rect.size.height / 2.)
}

/// Hover at `point` as a host does, and say whether a walk is owed.
fn point_at(page: &Page, output: &WalkOutput, point: Option<Point>) -> bool {
    page.registry
        .hover_passive(page.core.tree(), &output.hit_tests, point, |_| true)
}

#[test]
fn a_ghost_or_link_badge_without_a_link_hovers_without_a_hit() {
    let _lock = preference();
    for variant in [BadgeVariant::Ghost, BadgeVariant::Link] {
        let mut page = one(Badge::new("New").variant(variant).nova());
        let node = page.badges()[0];
        page.frame(0);
        let rest = page.frame(0);
        assert!(rest.hit_tests.iter().all(|hit| hit.node != node));
        let at = middle(place(&rest, node));

        assert!(point_at(&page, &rest, Some(at)), "{variant:?}");
        assert!(!point_at(&page, &rest, Some(at)));
        page.frame(0);
        let hovered = page.frame(END);
        assert_ne!(hovered.scene.primitives, rest.scene.primitives);
        assert_eq!(hovered.hit_tests.len(), rest.hit_tests.len());

        assert!(point_at(&page, &hovered, None));
        page.frame(END);
        let left = page.frame(2 * END);
        assert_eq!(left.scene.primitives, rest.scene.primitives, "{variant:?}");
    }
}

#[test]
fn a_covered_or_clipped_badge_is_not_hovered() {
    let mut page = Page::new(
        View::new()
            .child(Button::new("Before"))
            .child(
                ScrollArea::new()
                    .class("h-3")
                    .child(Badge::new("New").variant(BadgeVariant::Ghost).nova()),
            )
            .child(Button::new("After")),
    );
    let node = page.badges()[0];
    let output = page.frame(0);
    let rect = place(&output, node);
    let top = Point::new(middle(rect).x, rect.origin.y + 4.);
    let below = Point::new(top.x, rect.origin.y + 15.);
    assert!(!point_at(&page, &output, Some(below)), "clipped");
    assert!(point_at(&page, &output, Some(top)));
    assert!(point_at(&page, &output, None));

    // A button's own entry, laid over the badge.
    let mut buttons: Vec<_> = output
        .hit_tests
        .iter()
        .filter(|hit| {
            let node = page.core.tree().get(hit.node);
            matches!(node.map(|n| &n.kind), Some(NodeKind::Button(_)))
        })
        .cloned()
        .collect();
    buttons.dedup_by_key(|hit| hit.node);
    assert_eq!(buttons.len(), 2);
    for (button, covers) in buttons.into_iter().zip([false, true]) {
        let mut over = button;
        over.rect = rect;
        let hits = [over];
        let found = page
            .registry
            .hover_passive(page.core.tree(), &hits, Some(top), |_| true);
        assert_eq!(found, !covers, "painted after: {covers}");
        point_at(&page, &output, None);
    }
}

#[test]
fn a_list_of_ghost_badges_keeps_its_hits_once() {
    let rows = 200;
    let list = (0..rows).fold(View::new(), |list, _| {
        let badge = Badge::new("New").variant(BadgeVariant::Ghost).nova();
        list.child(row([badge]).child(Button::new("Open")))
    });
    let mut page = Page::new(list);
    let output = page.frame(0);
    assert!(output.hit_tests.len() >= rows);
    let kept = page.registry.passive.borrow().kept();
    let most = rows + output.hit_tests.len() + output.layouts.len();
    assert!(
        kept <= most,
        "{kept} entries for {rows} rows, at most {most}"
    );

    // Each row still answers for itself.
    for node in [page.badges()[0], page.badges()[rows - 1]] {
        let at = middle(place(&output, node));
        assert!(point_at(&page, &output, Some(at)));
        assert_eq!(page.registry.passive.borrow().hovered, Some(node));
    }
}
