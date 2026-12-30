use crate::components::{disabled_dim, BlendSpace};
use crate::conformance::{conformance_snapshot, ConformanceInteractionState};
use crate::theme::{recipe_color, WgpuTheme};
use crate::types::{Color, Primitive, Rect, Size};
use crate::walker::{
    seed_ambient_background, walk_app_tree_windowed_with_snapshot, WalkPaint, WgpuLeafMeasure,
};
use crate::{
    walk_app_tree_windowed_with_overlays, WalkCache, WalkOptions, WalkOutput, WalkStats,
    WgpuRendererRegistry,
};
use mikui_core::components::popover::{Parts, Popover, Popovers};
use mikui_core::components::Mikui;
use mikui_core::components::{element_command::ButtonState, overlay};
use mikui_core::components::{
    AlertDialog, AlertDialogSize, Button, ButtonIconPosition, Card, Component, Drawer,
    DropdownMenu, HoverCard, Kbd, MenuEntry, Text, Tooltip, View,
};
use mikui_runtime::snapshot::NodeSnapshot;
use mikui_runtime::view_geometry::ElementAttributes;
use mikui_runtime::{ButtonSize, ButtonVariant, FieldOrientation, FieldSlot, NodeId, NodeKind};
use mikui_style::element::{Foreground, Inheritable, Paint};
use mikui_style::{button, ColorTokens, Oklch};
use mikui_text::BitmapTextSystem;
use std::collections::HashMap;

/// The reference's secondary hover is `color-mix(in oklch, secondary,
/// foreground 5%)`. Both are greys, so only their lightness is mixed.
#[test]
fn the_secondary_hover_is_the_reference_s_mix() {
    for (dark, theme, tokens) in [
        (false, WgpuTheme::light(), ColorTokens::light()),
        (true, WgpuTheme::dark(), ColorTokens::dark()),
    ] {
        let (from, to) = (tokens.secondary, tokens.foreground);
        assert_eq!((from.c, to.c), (0.0, 0.0), "dark={dark}");
        let want = Oklch::new(from.l + (to.l - from.l) * 0.05, 0.0, 0.0).to_srgb();
        let got = recipe_color(
            button::colors("secondary", dark, false, false).hover.fill,
            &theme.tokens,
        );
        for (got, want) in [(got.r, want.r), (got.g, want.g), (got.b, want.b)] {
            let (got, want) = (got * 255.0, want * 255.0);
            assert!(
                (got - want).abs() <= 1.0,
                "dark={dark} canvas={got} oklch={want}"
            );
        }
    }
}

/// Expected values are Chrome 159's, read once from a headless page: the
/// computed `color(from color-mix(in oklch, a, b p%) srgb r g b / alpha)`.
#[test]
fn a_mix_of_two_colours_is_chrome_s() {
    use mikui_style::recipe::{Color as Paint, Token};

    let rgba = |r: u8, g: u8, b: u8, a: f32| {
        let channel = |value| f32::from(value) / 255.0;
        Color::from_srgb(channel(r), channel(g), channel(b)).multiply_alpha(a)
    };
    for (from, to, amount, want) in [
        // Hues of 354 and 27 degrees.
        (
            rgba(200, 90, 140, 1.0),
            rgba(200, 100, 90, 1.0),
            0.30,
            [0.793087, 0.359494, 0.485779, 1.0],
        ),
        // A grey has no hue of its own.
        (
            rgba(128, 128, 128, 1.0),
            rgba(40, 100, 200, 1.0),
            0.35,
            [0.391965, 0.474277, 0.608899, 1.0],
        ),
        (
            rgba(200, 90, 40, 0.8),
            rgba(40, 100, 200, 0.2),
            0.40,
            [0.730235, 0.312516, 0.565513, 0.56],
        ),
    ] {
        let mut tokens = WgpuTheme::light().tokens;
        (tokens.secondary, tokens.surface_foreground) = (from, to);
        let paint = Paint::Mix(Token::Secondary, Token::Foreground, amount);
        let got = recipe_color(paint, &tokens);
        for (got, want) in [got.r, got.g, got.b, got.a].into_iter().zip(want) {
            assert!((got - want).abs() * 255.0 <= 0.1, "{got} != {want}");
        }
    }
}

/// A Popover keeps its open state outside the tree.
#[test]
fn the_trigger_of_an_open_popover_takes_the_expanded_fill() {
    let trigger = Button::new("Info")
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Default);
    let mut core = Mikui::new().child(
        Popover::new("Title", "Body")
            .trigger_button(trigger)
            .child(Text::new("More")),
    );
    let trigger = core
        .tree()
        .nodes()
        .find(|node| matches!(node.kind, NodeKind::Button(_)))
        .unwrap()
        .id;
    let theme = WgpuTheme::light();
    let fill = |core: &mut Mikui, popovers: &Popovers| {
        let text_system = BitmapTextSystem::new();
        let offsets = HashMap::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme,
            text_system: &text_system,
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
            blend_space: crate::components::BlendSpace::SrgbDirect,
        };
        let output = walk_app_tree_windowed_with_overlays(
            core.tree_mut(),
            &WgpuRendererRegistry::with_defaults(),
            &options,
            Rect::new(crate::types::Point::new(0.0, 0.0), options.viewport),
            Some(popovers),
            None,
        )
        .expect("walk")
        .0;
        let rect = output
            .hit_tests
            .iter()
            .find(|hit| hit.node == trigger)
            .unwrap()
            .rect;
        output
            .scene
            .primitives
            .iter()
            .find_map(|primitive| match primitive {
                Primitive::Quad(quad) if quad.rect == rect => Some(quad.fill),
                _ => None,
            })
            .expect("the trigger's fill")
    };
    let mut popovers = Popovers::default();
    let colors = button::colors("outline", false, false, false);
    let color = |paint| recipe_color(paint, &theme.tokens);
    assert_eq!(fill(&mut core, &popovers), color(colors.idle.fill));
    let parts = Parts::for_trigger(core.tree(), trigger).unwrap();
    popovers.open(core.tree(), parts);
    assert_eq!(fill(&mut core, &popovers), color(colors.expanded.fill));
    assert_ne!(colors.expanded.fill, colors.idle.fill);
}

/// One cache kept across the steps of a test, and the walk without one that
/// every frame of it has to equal.
struct Warm {
    core: Mikui,
    popovers: Popovers,
    cache: WalkCache,
    registry: WgpuRendererRegistry,
    text_system: BitmapTextSystem,
    /// What a walk without cache visits while nothing is open.
    in_flow: u32,
    theme: WgpuTheme,
    hovered: Option<NodeId>,
    armed: Option<NodeId>,
}

impl Warm {
    fn new(core: Mikui) -> Self {
        Self {
            core,
            popovers: Popovers::default(),
            cache: WalkCache::new(),
            registry: WgpuRendererRegistry::with_defaults(),
            text_system: BitmapTextSystem::new(),
            in_flow: 0,
            theme: WgpuTheme::light(),
            hovered: None,
            armed: None,
        }
    }

    fn button(&self, label: &str) -> NodeId {
        let mut nodes = self.core.tree().nodes();
        let node = nodes
            .find(|node| matches!(&node.kind, NodeKind::Button(button) if button.label == label));
        node.expect("the button").id
    }

    fn open(&mut self, label: &str) {
        let parts = Parts::for_trigger(self.core.tree(), self.button(label)).unwrap();
        self.popovers.open(self.core.tree(), parts);
    }

    fn walk(&mut self, cached: bool) -> (WalkOutput, WalkStats) {
        let offsets = HashMap::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme: self.theme,
            text_system: &self.text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &offsets,
            hovered_node: self.hovered,
            armed_node: self.armed,
            focused_node: None,
            root_backdrop: None,
            blend_space: crate::components::BlendSpace::SrgbDirect,
        };
        walk_app_tree_windowed_with_snapshot(
            self.core.tree_mut(),
            &self.registry,
            &options,
            cached.then_some(&mut self.cache),
            false,
            WalkPaint {
                popovers: Some(&self.popovers),
                ..WalkPaint::default()
            },
            None,
        )
        .expect("walk")
    }

    /// Walks the frame after a change and then a still one. Both must equal
    /// the walk without cache and show the named buttons open or idle, and
    /// the still one must take everything from the cache.
    fn frames(&mut self, step: &str, buttons: &[(&str, bool)]) {
        let colors = button::colors("outline", false, false, false);
        let tokens = WgpuTheme::light().tokens;
        for still in [false, true] {
            let (fresh, fresh_stats) = self.walk(false);
            let (output, stats) = self.walk(true);
            assert_eq!(
                output.scene.primitives, fresh.scene.primitives,
                "{step} still={still}"
            );
            assert_eq!(output.hit_tests, fresh.hit_tests, "{step} still={still}");
            for &(label, open) in buttons {
                let node = self.button(label);
                let hit = output.hit_tests.iter().find(|hit| hit.node == node);
                let rect = hit.expect("the trigger").rect;
                let fill = output.scene.primitives.iter().find_map(|p| match p {
                    Primitive::Quad(quad) if quad.rect == rect => Some(quad.fill),
                    _ => None,
                });
                let paint = if open {
                    colors.expanded.fill
                } else {
                    colors.idle.fill
                };
                assert_eq!(fill, Some(recipe_color(paint, &tokens)), "{step} {label}");
            }
            // The sibling of the triggers is never walked again.
            assert!(stats.reused > 0, "{step} still={still}");
            if still {
                // A panel is painted without the cache. All that is in the
                // flow comes from it.
                if buttons.iter().all(|&(_, open)| !open) {
                    assert_eq!(stats.walked, 0, "{step}");
                } else {
                    let cached = fresh_stats.walked - stats.walked;
                    assert_eq!(cached, self.in_flow, "{step}");
                }
            }
        }
    }
}

fn outline(label: &str) -> Button {
    Button::new(label)
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Default)
}

fn popover(label: &str) -> Popover {
    Popover::new("Title", "Body").trigger_button(outline(label))
}

/// The trigger two containers deep, beside a subtree that never changes.
fn deep(component: impl Component + 'static) -> View {
    View::new().child(View::new().child(component))
}

fn warm(component: impl Component + 'static) -> Warm {
    let mut app = Warm::new(
        Mikui::new().child(
            View::new()
                .child(deep(outline("Other")))
                .child(deep(component)),
        ),
    );
    app.in_flow = app.walk(false).1.walked;
    app.walk(true);
    app
}

#[test]
fn a_warm_cache_follows_a_popover() {
    let mut app = warm(popover("Info"));
    app.frames("idle", &[("Info", false)]);
    app.open("Info");
    app.frames("open", &[("Info", true)]);
    app.popovers.close();
    app.frames("closed", &[("Info", false)]);
}

#[test]
fn a_warm_cache_follows_a_dropdown_menu() {
    let mut app = warm(DropdownMenu::new(outline("Menu")).entries([MenuEntry::new("One")]));
    app.frames("idle", &[("Menu", false)]);
    let trigger = app.button("Menu");
    let viewport = overlay::Bounds {
        x: 0.0,
        y: 0.0,
        width: 800.0,
        height: 600.0,
    };
    overlay::activate(app.core.tree_mut(), trigger, viewport).expect("opens");
    app.frames("open", &[("Menu", true)]);
    overlay::dismiss(app.core.tree_mut(), false);
    app.frames("closed", &[("Menu", false)]);
}

#[test]
fn a_warm_cache_follows_the_aria_expanded_state() {
    let mut app = warm(outline("State"));
    app.frames("idle", &[("State", false)]);
    let trigger = app.button("State");
    for (step, expanded) in [("expanded", true), ("collapsed", false)] {
        let state = ButtonState {
            controls: trigger,
            expanded: Some(expanded),
            pressed: None,
        };
        app.core.tree_mut().set_presentation(trigger, state);
        app.frames(step, &[("State", expanded)]);
    }
}

#[test]
fn a_warm_cache_follows_several_popovers() {
    let mut app = warm(
        View::new()
            .child(deep(popover("A").child(deep(popover("Inner")))))
            .child(deep(popover("B"))),
    );
    app.frames("idle", &[("A", false), ("B", false)]);
    app.open("A");
    app.frames("a", &[("A", true), ("B", false)]);
    app.open("Inner");
    app.frames("nested", &[("A", true), ("Inner", true)]);
    app.popovers.close();
    app.frames("nested closed", &[("A", true), ("Inner", false)]);
    app.open("B");
    app.frames("both", &[("A", true), ("B", true)]);
    app.popovers.close();
    app.frames("one", &[("A", true), ("B", false)]);
    app.popovers.close();
    app.frames("none", &[("A", false), ("B", false)]);
}

#[test]
fn a_warm_cache_follows_a_trigger_removed_while_open() {
    let mut app = warm(View::new().child(popover("Gone")).child(outline("Stays")));
    app.open("Gone");
    app.frames("open", &[("Gone", true), ("Stays", false)]);
    let trigger = app.button("Gone");
    app.core.tree_mut().remove_node(trigger);
    // Before the owner of the popovers hears of it, and after.
    app.frames("removed", &[("Stays", false)]);
    app.popovers.reconcile(app.core.tree());
    assert_eq!(app.popovers.panels().count(), 0);
    app.frames("reconciled", &[("Stays", false)]);
}

const VARIANTS: [(ButtonVariant, &str); 2] = [
    (ButtonVariant::Outline, "outline"),
    (ButtonVariant::Ghost, "ghost"),
];

/// Where a button gets the colour around it, by the label it has there.
const PLACES: [&str; 3] = ["In card", "Coloured", "In field"];

fn sized(label: &str, variant: ButtonVariant, link: bool) -> Button {
    let button = Button::new(label)
        .variant(variant)
        .size(ButtonSize::Default);
    if link {
        button.link("/there")
    } else {
        button
    }
}

fn field_slot(invalid: bool) -> FieldSlot {
    FieldSlot::Field {
        orientation: FieldOrientation::default(),
        automatic_id: false,
        disabled: false,
        invalid,
        declared_invalid: invalid,
        required: false,
    }
}

/// A button in a Card, one in a coloured container and one in an invalid Field.
fn places<C: Component + 'static>(button: impl Fn(&str) -> C) -> Warm {
    let field = View::new().class("p-1").child(deep(button(PLACES[2])));
    let mut app = Warm::new(
        Mikui::new().child(
            View::new()
                .child(Card::new().child(button(PLACES[0])))
                .child(
                    View::new()
                        .class("text-muted-foreground")
                        .child(deep(button(PLACES[1]))),
                )
                .child(field),
        ),
    );
    let field = app.classed("p-1");
    app.core.tree_mut().set_field_slot(field, field_slot(true));
    app
}

/// The colour a Text takes in each of [`PLACES`].
fn around(theme: &WgpuTheme) -> [Color; 3] {
    let tokens = &theme.tokens;
    [
        tokens.surface_foreground,
        tokens.muted_foreground,
        tokens.destructive,
    ]
}

impl Warm {
    fn parent(&self, id: NodeId) -> NodeId {
        self.core.tree().get(id).unwrap().parent.expect("a parent")
    }

    fn classed(&self, class: &str) -> NodeId {
        let mut nodes = self.core.tree().nodes();
        let node = nodes.find(|node| node.class.raw() == class);
        node.expect("the container").id
    }

    /// The colour of the named button's label.
    fn ink(&self, output: &WalkOutput, label: &str) -> Color {
        let mut texts = output.scene.primitives.iter();
        texts
            .find_map(|p| match p {
                Primitive::Text(text) if text.content == label => Some(text.style.color),
                _ => None,
            })
            .expect("the label")
    }
}

fn same(got: Color, want: Color) -> bool {
    [
        got.r - want.r,
        got.g - want.g,
        got.b - want.b,
        got.a - want.a,
    ]
    .iter()
    .all(|difference| difference.abs() < 1e-5)
}

#[track_caller]
fn assert_ink(got: Color, want: Color, at: &str) {
    assert!(same(got, want), "{at}: {got:?} != {want:?}");
}

#[test]
fn outline_and_ghost_take_the_colour_around_them_until_hovered_or_open() {
    for (dark, theme) in [(false, WgpuTheme::light()), (true, WgpuTheme::dark())] {
        for link in [false, true] {
            for (variant, name) in VARIANTS {
                let mut app = places(|label| sized(label, variant, link));
                app.theme = theme;
                let colors = button::colors(name, dark, false, link);
                assert_eq!(colors.idle.text, Inheritable::Inherited);
                let own = |paint: Inheritable<mikui_style::recipe::Color>| match paint {
                    Inheritable::Own(paint) => recipe_color(paint, &theme.tokens),
                    Inheritable::Inherited => panic!("{name} has no colour of its own"),
                };
                for (label, around) in PLACES.into_iter().zip(around(&theme)) {
                    let at = format!("{name} dark={dark} link={link} {label}");
                    let output = app.walk(false).0;
                    assert_ink(app.ink(&output, label), around, &at);

                    let node = app.button(label);
                    app.hovered = Some(node);
                    let output = app.walk(false).0;
                    assert_ink(app.ink(&output, label), own(colors.hover.text), &at);
                    app.hovered = None;

                    let state = ButtonState {
                        controls: node,
                        expanded: Some(true),
                        pressed: None,
                    };
                    app.core.tree_mut().set_presentation(node, state);
                    let output = app.walk(false).0;
                    let want = match colors.expanded.text {
                        Inheritable::Inherited => around,
                        paint => own(paint),
                    };
                    assert_ink(app.ink(&output, label), want, &at);
                    let state = ButtonState {
                        controls: node,
                        expanded: Some(false),
                        pressed: None,
                    };
                    app.core.tree_mut().set_presentation(node, state);
                }
            }
        }
    }
}

#[test]
fn the_other_variants_keep_their_colours_in_an_invalid_field() {
    for variant in [
        ButtonVariant::Primary,
        ButtonVariant::Secondary,
        ButtonVariant::Destructive,
        ButtonVariant::Link,
    ] {
        for (link, theme) in [false, true]
            .into_iter()
            .flat_map(|link| [(link, WgpuTheme::light()), (link, WgpuTheme::dark())])
        {
            let mut app = places(|label| sized(label, variant, link));
            app.theme = theme;
            let output = app.walk(false).0;
            assert_ink(
                app.ink(&output, "In field"),
                app.ink(&output, "In card"),
                variant.as_str(),
            );
        }
    }
}

#[test]
fn a_button_without_a_size_keeps_the_theme_s_colours() {
    for (variant, name) in VARIANTS {
        let mut app = places(|label| Button::new(label).variant(variant));
        let output = app.walk(false).0;
        for label in ["Coloured", "In field"] {
            assert_ink(app.ink(&output, label), app.ink(&output, "In card"), name);
        }
    }
}

#[test]
fn a_colour_of_its_own_wins_over_the_inherited_one() {
    let mut app = places(|label| sized(label, ButtonVariant::Ghost, false));
    let node = app.button("In field");
    app.core
        .tree_mut()
        .set_presentation(node, Foreground(Paint::Primary));
    let output = app.walk(false).0;
    assert_ink(
        app.ink(&output, "In field"),
        app.theme.tokens.primary,
        "toned",
    );
}

#[test]
fn a_disabled_button_fades_the_inherited_colour() {
    let mut outline = places(|label| sized(label, ButtonVariant::Outline, false).disabled(true));
    let output = outline.walk(false).0;
    // Its layer is faded as a whole.
    assert!(output
        .scene
        .primitives
        .iter()
        .any(|p| matches!(p, Primitive::PushLayer(_))));
    assert_ink(
        outline.ink(&output, "In field"),
        outline.theme.tokens.destructive,
        "outline",
    );
    let mut ghost = places(|label| sized(label, ButtonVariant::Ghost, false).disabled(true));
    let output = ghost.walk(false).0;
    // With no layer the label is faded over the page under it.
    let under = seed_ambient_background(&ghost.theme, None);
    let destructive = ghost.theme.tokens.destructive;
    assert_ink(
        ghost.ink(&output, "In field"),
        disabled_dim(destructive, under, under, BlendSpace::SrgbDirect),
        "ghost",
    );
}

fn chevron() -> mikui_vector::Document {
    use mikui_vector::{
        Affine2, Bounds, Document, FillRule, Paint as Ink, PathCommand, Shape, Stroke, Vec2,
        VectorPath,
    };
    let path = VectorPath {
        commands: vec![
            PathCommand::MoveTo(Vec2::new(9.0, -18.0)),
            PathCommand::LineTo(Vec2::new(15.0, -12.0)),
            PathCommand::LineTo(Vec2::new(9.0, -6.0)),
        ],
        fill: FillRule::NonZero,
        transform: Affine2::IDENTITY,
        bounds: Bounds::new(Vec2::new(9.0, -18.0), Vec2::new(15.0, -6.0)),
    };
    Document {
        width: Some(24.0),
        height: Some(24.0),
        view_box: None,
        shapes: vec![Shape {
            path,
            fill: None,
            fill_path: None,
            stroke: Some((Stroke::new(2.0), Ink::CurrentColor { opacity: 1.0 })),
        }],
    }
}

#[test]
fn the_icon_and_the_spinner_take_the_label_s_colour() {
    let chevron = chevron();
    let inks = |app: &mut Warm, color: Color| {
        let output = app.walk(false).0;
        let primitives = output.scene.primitives.iter();
        primitives
            .filter(|p| match p {
                Primitive::VectorPath(path) => path
                    .fill_color
                    .into_iter()
                    .chain(path.stroke.as_ref().map(|_| path.stroke_color))
                    .any(|ink| same(ink, color)),
                Primitive::Icon(icon) => same(icon.tint, color),
                Primitive::Quad(quad) => same(quad.fill, color),
                _ => false,
            })
            .count()
    };
    for loading in [false, true] {
        // A loading button is disabled: an outline one is faded as a layer.
        let mut app = places(|label| {
            let button = sized(label, ButtonVariant::Outline, false);
            if loading {
                button.loading(ButtonIconPosition::Start)
            } else {
                button.icon(ButtonIconPosition::Start, chevron.clone())
            }
        });
        let color = app.theme.tokens.destructive;
        assert!(inks(&mut app, color) > 0, "loading={loading}");
    }
}

#[test]
fn a_warm_cache_follows_the_colour_around_a_button() {
    for (variant, _) in VARIANTS {
        let field = View::new().child(deep(sized("Kept", variant, false)));
        let mut app = warm(View::new().class("p-1").child(field));
        let id = app.button("Kept");
        let field = app.parent(app.parent(app.parent(id)));
        let outer = app.parent(field);
        let tokens = app.theme.tokens;
        let check = |app: &mut Warm, want: Color, step: &str| {
            for still in [false, true] {
                let (fresh, _) = app.walk(false);
                let (output, _) = app.walk(true);
                assert_eq!(
                    output.scene.primitives, fresh.scene.primitives,
                    "{step} still={still}"
                );
                assert_ink(app.ink(&output, "Kept"), want, step);
            }
        };
        for (step, invalid) in [("valid", false), ("invalid", true), ("valid again", false)] {
            app.core
                .tree_mut()
                .set_field_slot(field, field_slot(invalid));
            let want = if invalid {
                tokens.destructive
            } else {
                tokens.surface_foreground
            };
            check(&mut app, want, step);
        }
        for (step, paint, want) in [
            ("primary", Paint::Primary, tokens.primary),
            ("muted", Paint::MutedForeground, tokens.muted_foreground),
        ] {
            app.core
                .tree_mut()
                .set_presentation(outer, Foreground(paint));
            check(&mut app, want, step);
        }
    }
}

#[test]
fn the_snapshot_has_the_colours_that_are_painted() {
    let mut app = places(|label| sized(label, ButtonVariant::Outline, label == "Coloured"));
    let coloured = app.classed("text-muted-foreground");
    let around = app.parent(coloured);
    app.core
        .tree_mut()
        .set_presentation(around, Foreground(Paint::Primary));
    // The Card has no colour of its own to say, so it takes this one too.
    let output = app.walk(false).0;
    let measure = WgpuLeafMeasure {
        theme: &app.theme,
        text_system: &app.text_system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        viewport_width: 800.0,
    };
    let interaction = ConformanceInteractionState {
        blend_space: crate::components::BlendSpace::SrgbDirect,
        ..ConformanceInteractionState::default()
    };
    let snapshot = conformance_snapshot(
        app.core.tree(),
        mikui_layout::Size::new(800.0, 600.0),
        &measure,
        interaction,
    );
    for label in PLACES {
        let id = app.button(label);
        let node = snapshot.nodes.iter().flat_map(flat).find(|n| n.id == id);
        let text = node.and_then(|n| n.theme.as_ref()?.text).expect("a colour");
        let painted = app.ink(&output, label);
        let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
        assert_eq!(
            [text.r, text.g, text.b],
            [byte(painted.r), byte(painted.g), byte(painted.b)],
            "{label}"
        );
    }
}

fn flat(node: &NodeSnapshot) -> Vec<&NodeSnapshot> {
    std::iter::once(node)
        .chain(node.children.iter().flat_map(flat))
        .collect()
}

/// The trigger of an AlertDialog is drawn by its own renderer.
#[test]
fn an_alert_dialog_trigger_takes_the_colour_around_it() {
    for (variant, _) in VARIANTS {
        for (dark, theme) in [(false, WgpuTheme::light()), (true, WgpuTheme::dark())] {
            let mut app = places(|label| {
                AlertDialog::new(label)
                    .size(AlertDialogSize::Sm)
                    .trigger_variant(variant)
            });
            app.theme = theme;
            let output = app.walk(false).0;
            for (label, around) in PLACES.into_iter().zip(around(&theme)) {
                let at = format!("{} dark={dark} {label}", variant.as_str());
                assert_ink(app.ink(&output, label), around, &at);
            }
        }
    }
}

/// How far down the chrome of the named button goes while it is pressed. Its
/// hit box stays.
fn press(app: &mut Warm, id: NodeId) -> (f32, Option<f32>) {
    app.armed = None;
    let idle = app.walk(false).0;
    app.armed = Some(id);
    let pressed = app.walk(false).0;
    assert_eq!(idle.hit_tests, pressed.hit_tests);
    // Nothing else is drawn, so the first quad is the button's.
    let top = |output: &WalkOutput| {
        let mut quads = output.scene.primitives.iter();
        quads
            .find_map(|p| match p {
                Primitive::Quad(quad) => Some(quad.rect.origin.y),
                _ => None,
            })
            .expect("the chrome")
    };
    // A shortcut at the button's end moves with it.
    let inner = |output: &WalkOutput| {
        let mut texts = output.scene.primitives.iter();
        texts.find_map(|p| match p {
            Primitive::Text(text) if text.content == "K" => Some(text.rect.origin.y),
            _ => None,
        })
    };
    let moved = inner(&pressed)
        .zip(inner(&idle))
        .map(|(to, from)| to - from);
    (top(&pressed) - top(&idle), moved)
}

#[test]
fn a_button_with_a_popup_does_not_move_when_pressed() {
    for link in [false, true] {
        let button = |label: &str| sized(label, ButtonVariant::Outline, link);
        let key = |label: &str| button(label).shortcut(Kbd::new("K"));
        let mut app = Warm::new(Mikui::new().child(button("Plain")));
        let id = app.button("Plain");
        let down = button::press_offset(false, link);
        assert!(down > 0.0);
        assert_eq!(press(&mut app, id).0, down, "plain link={link}");

        let state = ButtonState {
            controls: id,
            expanded: Some(true),
            pressed: None,
        };
        app.core.tree_mut().set_presentation(id, state);
        assert_eq!(press(&mut app, id).0, down, "only expanded");

        let attributes = ElementAttributes(vec![("aria-haspopup", "menu".into())]);
        app.core.tree_mut().set_presentation(id, attributes);
        assert_eq!(
            press(&mut app, id).0,
            button::press_offset(true, link),
            "attribute link={link}"
        );

        let mut app = Warm::new(Mikui::new().child(key("Key")));
        let id = app.button("Key");
        assert_eq!(press(&mut app, id), (down, Some(down)), "shortcut");
        let attributes = ElementAttributes(vec![("aria-haspopup", "menu".into())]);
        app.core.tree_mut().set_presentation(id, attributes);
        let still = button::press_offset(true, link);
        assert_eq!(press(&mut app, id), (still, Some(still)), "shortcut popup");
    }
}

#[test]
fn each_popup_trigger_stays_and_a_hover_trigger_moves() {
    let down = button::press_offset(false, false);
    let still = button::press_offset(true, false);
    assert_ne!(down, still);
    let offset = |component: Mikui, label: &str| {
        let mut app = Warm::new(component);
        let id = app.button(label);
        press(&mut app, id).0
    };
    // Closed: neither is known as open anywhere.
    let popup = Mikui::new().child(popover("Popover"));
    assert_eq!(offset(popup, "Popover"), still);
    let drawer = Mikui::new().child(Drawer::new(outline("Drawer"), "Title"));
    assert_eq!(offset(drawer, "Drawer"), still);
    let menu = DropdownMenu::new(outline("Menu")).entries([MenuEntry::new("One")]);
    assert_eq!(offset(Mikui::new().child(menu), "Menu"), still);
    // The trigger of an overlay counts without the attribute too.
    let mut bare = Warm::new(
        Mikui::new().child(DropdownMenu::new(outline("Bare")).entries([MenuEntry::new("One")])),
    );
    let id = bare.button("Bare");
    bare.core
        .tree_mut()
        .set_presentation(id, ElementAttributes(Vec::new()));
    assert_eq!(press(&mut bare, id).0, still);
    // Triggers of overlays that open on hover.
    let tip = Mikui::new().child(Tooltip::description(outline("Tip"), "More"));
    assert_eq!(offset(tip, "Tip"), down);
    let card = Mikui::new().child(HoverCard::with_trigger(outline("Card")));
    assert_eq!(offset(card, "Card"), down);
}
