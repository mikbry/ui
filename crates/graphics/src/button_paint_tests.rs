use crate::components::{disabled_dim, BlendSpace};
use crate::conformance::{conformance_snapshot, ConformanceInteractionState};
use crate::scene::Primitive;
use crate::theme::{recipe_color, WgpuTheme};
use crate::types::{Color, Rect, Size};
use crate::walker::{
    seed_ambient_background, walk_app_tree_windowed_with_snapshot, WalkPaint, WgpuLeafMeasure,
};
use crate::{
    walk_app_tree_windowed_with_overlays, WalkCache, WalkOptions, WalkOutput, WalkStats,
    WgpuRendererRegistry,
};
use mikui_core::components::popover::{Parts, Popover, Popovers};
#[cfg(feature = "slug")]
use mikui_core::components::ButtonIconPosition;
use mikui_core::components::Mikui;
use mikui_core::components::{element_command::ButtonState, overlay};
use mikui_core::components::{
    AlertDialog, AlertDialogSize, Breadcrumb, Button, ButtonGroup, Card, Collapsible,
    CollapsibleTrigger, Component, Drawer, DropdownMenu, HoverCard, InputGroup, InputGroupAlign,
    Kbd, MenuEntry, Text, TextField, Tooltip, View,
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
    /// Boxed: as in a host, the tree stays where it is while the cache lives.
    core: Box<Mikui>,
    popovers: Popovers,
    cache: WalkCache,
    registry: WgpuRendererRegistry,
    text_system: BitmapTextSystem,
    /// What a walk without cache visits while nothing is open.
    in_flow: u32,
    theme: WgpuTheme,
    hovered: Option<NodeId>,
    armed: Option<NodeId>,
    focused: Option<NodeId>,
    space: BlendSpace,
    layers: bool,
}

impl Warm {
    fn new(core: Mikui) -> Self {
        Self {
            core: Box::new(core),
            popovers: Popovers::default(),
            cache: WalkCache::new(),
            registry: WgpuRendererRegistry::with_defaults(),
            text_system: BitmapTextSystem::new(),
            in_flow: 0,
            theme: WgpuTheme::light(),
            hovered: None,
            armed: None,
            focused: None,
            space: BlendSpace::SrgbDirect,
            layers: false,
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
            focused_node: self.focused,
            root_backdrop: None,
            blend_space: self.space,
        };
        walk_app_tree_windowed_with_snapshot(
            self.core.tree_mut(),
            &self.registry,
            &options,
            cached.then_some(&mut self.cache),
            self.layers,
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

#[cfg(feature = "slug")]
pub(crate) fn chevron() -> mikui_vector::Document {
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

#[cfg(feature = "slug")]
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

const EVERY_VARIANT: [(ButtonVariant, &str); 6] = [
    (ButtonVariant::Primary, "primary"),
    (ButtonVariant::Secondary, "secondary"),
    (ButtonVariant::Destructive, "destructive"),
    (ButtonVariant::Outline, "outline"),
    (ButtonVariant::Ghost, "ghost"),
    (ButtonVariant::Link, "link"),
];

/// Whether CSS has an opaque fill for a button in this state.
fn opaque(dark: bool, name: &str, state: &str) -> bool {
    let hovered = state == "hover" || state == "press";
    match name {
        "primary" => !hovered,
        "secondary" => true,
        "outline" => !dark,
        "ghost" => state == "open" || (!dark && hovered),
        _ => false,
    }
}

/// The border and halo of an invalid button over `page`, from the measured
/// values of this theme. With an `opaque` fill the border lies over the halo.
#[allow(clippy::too_many_arguments)]
fn invalid_paint(
    theme: &WgpuTheme,
    dark: bool,
    name: &str,
    link: bool,
    page: Color,
    space: BlendSpace,
    opaque: bool,
) -> (Color, Color) {
    let colors = button::colors(name, dark, false, link);
    let border = recipe_color(colors.invalid_border, &theme.tokens);
    let ring = recipe_color(colors.invalid_ring, &theme.tokens);
    let below = if opaque {
        crate::theme::srgb_over(ring, page)
    } else {
        page
    };
    (
        crate::theme::srgb_over(border, below),
        crate::components::halo_color(ring, page, space),
    )
}

/// What is painted of a button's border and halo, and where in the scene.
#[derive(Debug)]
struct Edge {
    rect: Rect,
    /// The colour of the border, and the fill of the quad that carries it.
    border: Option<(Color, Color)>,
    /// The halo: its colour, its corner, its place among the primitives and
    /// its width.
    ring: Option<(Color, f32, usize, f32)>,
}

fn edge(output: &WalkOutput, id: NodeId) -> Edge {
    edge_below(output, id, 0.0)
}

/// The same of a button that is drawn `down` below its place.
fn edge_below(output: &WalkOutput, id: NodeId, down: f32) -> Edge {
    let hit = output.hit_tests.iter().find(|hit| hit.node == id);
    let mut rect = hit.expect("the button").rect;
    rect.origin.y += down;
    let mut found = Edge {
        rect,
        border: None,
        ring: None,
    };
    let width = button::FOCUS_WIDTH as f32;
    for (at, primitive) in output.scene.primitives.iter().enumerate() {
        let Primitive::Quad(quad) = primitive else {
            continue;
        };
        let Some(stroke) = quad.stroke else { continue };
        if quad.rect == rect {
            found.border = Some((stroke.color, quad.fill));
        } else if quad.rect == rect.expand(width) && stroke.width >= width {
            let radius = quad.corner_radii.top_left;
            found.ring = Some((stroke.color, radius, at, stroke.width));
        }
    }
    found
}

/// One button in a muted container, so that the page under it is not the
/// theme's own.
fn on_muted(button: Button) -> Warm {
    let container = View::new().class("bg-muted p-4").child(button);
    Warm::new(Mikui::new().child(container))
}

#[track_caller]
fn assert_invalid(edge: &Edge, border: Color, ring: Color, at: &str) {
    let Some((stroke, fill)) = edge.border else {
        panic!("{at}: no border in {edge:?}");
    };
    assert_ink(stroke, border, at);
    // The border lies over the page: the fill stops inside it.
    assert_eq!(fill.a, 0.0, "{at}");
    assert_ink(edge.ring.expect("a halo").0, ring, at);
}

#[test]
fn an_invalid_button_has_the_measured_border_and_halo_in_every_state() {
    for (dark, theme) in [(false, WgpuTheme::light()), (true, WgpuTheme::dark())] {
        for (variant, name) in EVERY_VARIANT {
            for link in [false, true] {
                let at = format!("dark={dark} {name} link={link}");
                let mut app = on_muted(sized("Go", variant, link).invalid(true));
                app.theme = theme;
                let id = app.button("Go");
                let paint = |opaque| {
                    let page = theme.tokens.muted;
                    let space = BlendSpace::SrgbDirect;
                    invalid_paint(&theme, dark, name, link, page, space, opaque)
                };
                for state in ["idle", "hover", "press", "open", "focus", "focus ring"] {
                    app.hovered = (state == "hover" || state == "press").then_some(id);
                    app.armed = (state == "press").then_some(id);
                    app.focused = state.starts_with("focus").then_some(id);
                    let tree = app.core.tree_mut();
                    if state == "open" {
                        tree.set_presentation(
                            id,
                            ButtonState {
                                controls: id,
                                expanded: Some(true),
                                pressed: None,
                            },
                        );
                    } else {
                        tree.clear_presentation::<ButtonState>(id);
                    }
                    if state == "focus ring" {
                        tree.set_presentation(
                            id,
                            ElementAttributes(vec![
                                ("aria-invalid", "true".into()),
                                ("data-focus-border", "ring".into()),
                            ]),
                        );
                    }
                    let output = app.walk(false).0;
                    let down = if state == "press" {
                        button::press_offset(false, link)
                    } else {
                        0.0
                    };
                    let edge = edge_below(&output, id, down);
                    let opaque = opaque(dark, name, state);
                    let (border, ring) = paint(opaque);
                    let at = format!("{at} {state}");
                    assert_invalid(&edge, border, ring, &at);
                    let width = button::FOCUS_WIDTH as f32 + f32::from(u8::from(opaque));
                    assert_eq!(edge.ring.unwrap().3, width, "{at}");
                }
            }
        }
    }
}

#[test]
fn only_a_measured_button_that_is_invalid_has_the_halo() {
    for button in [
        sized("Go", ButtonVariant::Outline, false),
        sized("Go", ButtonVariant::Outline, false).invalid(false),
        Button::new("Go").invalid(true),
        Button::new("Go").size(ButtonSize::Inline).invalid(true),
    ] {
        let mut app = on_muted(button);
        let id = app.button("Go");
        let output = app.walk(false).0;
        assert!(edge(&output, id).ring.is_none());
    }
    // Inside an invalid Field a Button takes the text colour and nothing else.
    let mut app = places(|label| sized(label, ButtonVariant::Outline, false));
    let output = app.walk(false).0;
    let id = app.button(PLACES[2]);
    assert!(edge(&output, id).ring.is_none());
}

#[test]
fn a_disabled_invalid_button_fades_its_border_and_halo_with_it() {
    for (dark, theme) in [(false, WgpuTheme::light()), (true, WgpuTheme::dark())] {
        for (variant, name) in EVERY_VARIANT {
            for (layers, space) in [
                (true, BlendSpace::SrgbDirect),
                (true, BlendSpace::Linear),
                (false, BlendSpace::SrgbDirect),
                (false, BlendSpace::Linear),
            ] {
                let at = format!("dark={dark} {name} layers={layers} {space:?}");
                let mut app = on_muted(sized("Go", variant, false).invalid(true).disabled(true));
                (app.theme, app.layers, app.space) = (theme, layers, space);
                let id = app.button("Go");
                let output = app.walk(false).0;
                let edge = edge(&output, id);
                let page = theme.tokens.muted;
                let under = opaque(dark, name, "idle");
                let (border, ring) = invalid_paint(&theme, dark, name, false, page, space, under);
                let halo = edge.ring.expect("a halo").2;
                let before = &output.scene.primitives[..halo];
                // On an encoded target an outline one gets a layer anyway, as
                // does one with the halo under its border.
                let layered = layers
                    || (space == BlendSpace::SrgbDirect
                        && (variant == ButtonVariant::Outline || under));
                if layered {
                    assert_invalid(&edge, border, ring, &at);
                    let layer = before.iter().rev().find_map(|p| match p {
                        Primitive::PushLayer(layer) => Some(layer.rect),
                        _ => None,
                    });
                    let outer = edge.rect.expand(button::FOCUS_WIDTH as f32);
                    assert_eq!(layer.expect("a layer").union(outer), layer.unwrap(), "{at}");
                    assert!(!before.iter().any(|p| matches!(p, Primitive::PopLayer)));
                } else if space == BlendSpace::SrgbDirect {
                    assert_invalid(&edge, border, ring, &at);
                    let open = before.iter().fold(None, |open, p| match p {
                        Primitive::PushTransform(t) => Some(t.opacity),
                        Primitive::PopTransform => None,
                        _ => open,
                    });
                    assert_eq!(open, Some(button::DISABLED_OPACITY), "{at}");
                } else {
                    let fade = |color| disabled_dim(color, page, page, space);
                    assert_invalid(&edge, fade(border), fade(ring), &at);
                }
            }
        }
    }
}

#[test]
fn the_halo_of_a_rounded_button_is_round() {
    let mut app = on_muted(
        sized("Go", ButtonVariant::Outline, false)
            .rounded(true)
            .invalid(true),
    );
    let id = app.button("Go");
    let output = app.walk(false).0;
    let edge = edge(&output, id);
    let radius = edge.ring.expect("a halo").1;
    assert_eq!(
        radius,
        edge.rect.size.height / 2.0 + button::FOCUS_WIDTH as f32
    );
}

/// Where the label of a button is painted.
fn label_at(output: &WalkOutput, label: &str) -> usize {
    let is = |p: &Primitive| matches!(p, Primitive::Text(text) if text.content == label);
    output
        .scene
        .primitives
        .iter()
        .position(is)
        .expect("a label")
}

#[test]
fn only_a_focused_segment_s_halo_lies_over_the_next_one() {
    let segment = |label| sized(label, ButtonVariant::Outline, false);
    let group = ButtonGroup::new()
        .child(segment("Bad").invalid(true))
        .child(segment("Next"))
        .child(segment("Last"));
    let mut app = Warm::new(Mikui::new().child(group));
    let ids = ["Bad", "Next", "Last"].map(|label| app.button(label));
    let output = app.walk(false).0;
    let halo = edge(&output, ids[0]).ring.expect("a halo").2;
    for label in ["Next", "Last"] {
        assert!(halo < label_at(&output, label), "{label}");
    }
    app.focused = Some(ids[0]);
    let output = app.walk(false).0;
    let halo = edge(&output, ids[0]).ring.expect("a halo").2;
    for label in ["Next", "Last"] {
        assert!(halo > label_at(&output, label), "{label}");
    }
    app.focused = Some(ids[1]);
    let output = app.walk(false).0;
    let halo = edge(&output, ids[1]).ring.expect("its focus").2;
    assert!(halo > edge(&output, ids[0]).ring.unwrap().2);
}

#[test]
fn a_warm_cache_follows_a_button_turning_invalid_and_back() {
    let segment = |label| sized(label, ButtonVariant::Outline, false);
    let group = ButtonGroup::new()
        .child(segment("Turns"))
        .child(segment("Next"));
    let mut app =
        Warm::new(Mikui::new().child(View::new().child(deep(segment("Alone"))).child(deep(group))));
    app.walk(true);
    for label in ["Alone", "Turns"] {
        let id = app.button(label);
        for invalid in [true, false, true] {
            let tree = app.core.tree_mut();
            if invalid {
                let says = vec![("aria-invalid", "true".into())];
                tree.set_presentation(id, ElementAttributes(says));
            } else {
                tree.clear_presentation::<ElementAttributes>(id);
            }
            for still in [false, true] {
                let fresh = app.walk(false).0;
                let (output, stats) = app.walk(true);
                let at = format!("{label} invalid={invalid} still={still}");
                assert_eq!(output.scene.primitives, fresh.scene.primitives, "{at}");
                assert_eq!(output.hit_tests, fresh.hit_tests, "{at}");
                assert_eq!(edge(&output, id).ring.is_some(), invalid, "{at}");
                if still {
                    assert_eq!(stats.walked, 0, "{at}");
                }
            }
        }
    }
}

#[test]
fn a_breadcrumb_link_keeps_its_look() {
    let crumbs = Breadcrumb::list().link("Home", "/").page("Now");
    let mut app = Warm::new(Mikui::new().child(crumbs));
    let id = app.button("Home");
    let valid = app.walk(false).0;
    let tree = app.core.tree_mut();
    let says = vec![("aria-invalid", "true".into())];
    tree.set_presentation(id, ElementAttributes(says));
    assert_eq!(app.walk(false).0.scene.primitives, valid.scene.primitives);

    // A Button with a size keeps its halo there, as a link too.
    let button = sized("Docs", ButtonVariant::Link, true).invalid(true);
    let mut app = Warm::new(Mikui::new().child(Breadcrumb::list().control(button).page("Now")));
    let id = app.button("Docs");
    let resting = app.walk(false).0;
    assert!(edge(&resting, id).ring.is_some());
    // Focus adds no outline to it.
    app.focused = Some(id);
    assert_eq!(app.walk(false).0.scene.primitives, resting.scene.primitives);
}

#[test]
fn owners_of_a_trigger_keep_it_invalid() {
    let trigger = || {
        sized("Go", ButtonVariant::Outline, false)
            .title("Why")
            .invalid(true)
    };
    let owners: [Mikui; 6] = [
        Mikui::new().child(DropdownMenu::new(trigger())),
        Mikui::new().child(Tooltip::description(trigger(), "Help")),
        Mikui::new().child(HoverCard::with_trigger(trigger())),
        Mikui::new().child(Drawer::new(trigger(), "Title")),
        Mikui::new().child(Popover::new("Title", "Body").trigger_button(trigger())),
        Mikui::new().child(Collapsible::composed(CollapsibleTrigger::new(trigger()))),
    ];
    for (at, core) in owners.into_iter().enumerate() {
        let mut app = Warm::new(core);
        let id = app
            .core
            .tree()
            .nodes()
            .find(|node| {
                app.core
                    .tree()
                    .presentation::<ElementAttributes>(node.id)
                    .is_some_and(|all| all.0.iter().any(|(name, _)| *name == "aria-invalid"))
            })
            .expect("the trigger says invalid")
            .id;
        let attributes = app.core.tree().presentation::<ElementAttributes>(id);
        let titled = attributes
            .unwrap()
            .0
            .iter()
            .any(|(name, _)| *name == "title");
        // A composed trigger has never carried a title.
        assert_eq!(titled, at != 5, "{at}");
        let output = app.walk(false).0;
        assert!(edge(&output, id).ring.is_some(), "{at}");
    }
}

#[test]
fn the_snapshot_has_the_invalid_border_that_is_painted() {
    let mut app = on_muted(sized("Go", ButtonVariant::Outline, false).invalid(true));
    let id = app.button("Go");
    let painted = edge(&app.walk(false).0, id).border.unwrap().0;
    let measure = WgpuLeafMeasure {
        theme: &app.theme,
        text_system: &app.text_system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        viewport_width: 800.0,
    };
    let interaction = ConformanceInteractionState {
        blend_space: BlendSpace::SrgbDirect,
        ..ConformanceInteractionState::default()
    };
    let snapshot = conformance_snapshot(
        app.core.tree(),
        mikui_layout::Size::new(800.0, 600.0),
        &measure,
        interaction,
    );
    let node = snapshot.nodes.iter().flat_map(flat).find(|n| n.id == id);
    let border = node
        .and_then(|n| n.theme.as_ref()?.border)
        .expect("a border");
    let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
    assert_eq!(
        [border.r, border.g, border.b],
        [byte(painted.r), byte(painted.g), byte(painted.b)]
    );
}

/// The fill quad without a stroke and the border quad of a button's box.
fn box_of(output: &WalkOutput, id: NodeId) -> (Option<Color>, Color, Color) {
    let rect = edge(output, id).rect;
    let mut quads = output.scene.primitives.iter().filter_map(|p| match p {
        Primitive::Quad(quad) => Some(quad),
        _ => None,
    });
    let inside = quads
        .clone()
        // A fifth of the line reaches under it between two pixels.
        .find(|q| {
            let less = rect.size.width - q.rect.size.width;
            q.stroke.is_none() && less > 1.0 && less <= 2.0
        })
        .map(|q| q.fill);
    let quad = quads.find(|q| q.stroke.is_some() && q.rect == rect);
    let quad = quad.expect("a border");
    (inside, quad.fill, quad.stroke.unwrap().color)
}

/// What a browser shows of `top` over `bottom`.
fn css_over(top: Color, bottom: Color) -> [f32; 3] {
    let mix = |t: f32, b: f32| t * top.a + b * (1.0 - top.a);
    [
        mix(top.r, bottom.r),
        mix(top.g, bottom.g),
        mix(top.b, bottom.b),
    ]
}

#[track_caller]
fn assert_bytes(got: [f32; 3], want: [f32; 3], at: &str) {
    for (got, want) in got.into_iter().zip(want) {
        assert!((got - want).abs() * 255.0 <= 1.0, "{at}: {got} != {want}");
    }
}

#[test]
fn a_translucent_idle_border_of_an_outline_button_lies_over_the_page() {
    for disabled in [false, true] {
        for space in [BlendSpace::SrgbDirect, BlendSpace::Linear] {
            let button = sized("Go", ButtonVariant::Outline, false).disabled(disabled);
            let mut app = on_muted(button);
            (app.theme, app.space) = (WgpuTheme::dark(), space);
            let id = app.button("Go");
            let (inside, fill, border) = box_of(&app.walk(false).0, id);
            let at = format!("disabled={disabled} {space:?}");
            assert!(inside.is_some() && fill.a == 0.0, "{at}");
            // Without a layer in linear light the colour is faded already.
            if disabled && space == BlendSpace::Linear {
                let page = app.theme.tokens.muted;
                let paint = button::colors("outline", true, false, false).idle.border;
                let mut css = recipe_color(paint, &app.theme.tokens);
                css.a *= button::DISABLED_OPACITY;
                assert_bytes([border.r, border.g, border.b], css_over(css, page), &at);
            }

            // An opaque border stays on one quad with its fill.
            app.theme = WgpuTheme::light();
            let (inside, _, border) = box_of(&app.walk(false).0, id);
            assert!(inside.is_none() && border.a == 1.0, "{at}");
        }
    }
}

#[test]
fn the_ring_lies_under_the_border_only_where_the_fill_is_opaque() {
    let spread = button::FOCUS_WIDTH as f32;
    for (variant, opaque) in [
        (ButtonVariant::Secondary, true),
        (ButtonVariant::Destructive, false),
        (ButtonVariant::Ghost, false),
    ] {
        for invalid in [false, true] {
            let mut app = on_muted(sized("Go", variant, false).invalid(invalid));
            app.theme = WgpuTheme::dark();
            let id = app.button("Go");
            app.focused = (!invalid).then_some(id);
            let output = app.walk(false).0;
            let edge = edge(&output, id);
            let (_, radius, ring, width) = edge.ring.expect("a ring");
            let at = format!("{variant:?} invalid={invalid}");
            assert_eq!(width, spread + f32::from(u8::from(opaque)), "{at}");
            let border = output.scene.primitives.iter().position(
                |p| matches!(p, Primitive::Quad(q) if q.rect == edge.rect && q.stroke.is_some()),
            );
            let border = border.expect("a border");
            assert_eq!(ring < border, opaque, "{at}");
            let corner = match &output.scene.primitives[border] {
                Primitive::Quad(quad) => quad.corner_radii.top_left,
                _ => unreachable!(),
            };
            assert_eq!(radius, corner + spread, "{at}");
            // The focus border is opaque and hides the ring under it.
            if opaque && !invalid {
                let Primitive::Quad(quad) = &output.scene.primitives[border] else {
                    unreachable!()
                };
                let got = quad.stroke.unwrap().color;
                let paint = button::colors("secondary", true, false, false).focus_border;
                let want = recipe_color(paint, &app.theme.tokens);
                assert_bytes([got.r, got.g, got.b], [want.r, want.g, want.b], &at);
            }
        }
    }
    // A segment of a Button Group has its ring where a lone Button does.
    let segment = |label| sized(label, ButtonVariant::Secondary, false);
    let group = ButtonGroup::new()
        .child(segment("Bad").invalid(true))
        .child(segment("Next"));
    let mut app = Warm::new(Mikui::new().child(group));
    let id = app.button("Bad");
    let output = app.walk(false).0;
    assert_eq!(edge(&output, id).ring.expect("a ring").3, spread + 1.0);
}

#[test]
fn a_disabled_invalid_ring_is_faded_once_in_each_way_of_drawing() {
    // Alone, a segment of a Button Group and a grouped action of an Input Group.
    let places: [fn(Button) -> Warm; 3] = [
        on_muted,
        |button| {
            let next = sized("Next", ButtonVariant::Secondary, false);
            let group = ButtonGroup::new().child(button).child(next);
            Warm::new(Mikui::new().child(View::new().class("bg-muted p-4").child(group)))
        },
        |button| {
            let group = InputGroup::new(TextField::new(""))
                .action(InputGroupAlign::InlineEnd, button.on_press(|| {}));
            Warm::new(Mikui::new().child(View::new().class("bg-muted p-4").child(group)))
        },
    ];
    for (place, variant) in (0..3).flat_map(|place| {
        [ButtonVariant::Secondary, ButtonVariant::Destructive].map(|variant| (place, variant))
    }) {
        for (layers, space) in [
            (true, BlendSpace::SrgbDirect),
            (true, BlendSpace::Linear),
            (false, BlendSpace::SrgbDirect),
            (false, BlendSpace::Linear),
        ] {
            let button = sized("Go", variant, false).invalid(true).disabled(true);
            let mut app = places[place](button);
            (app.layers, app.space) = (layers, space);
            let id = app.button("Go");
            let output = app.walk(false).0;
            let (color, _, at, width) = edge(&output, id).ring.expect("a ring");
            // Under the border too where the fill is opaque, in every place.
            let under = f32::from(u8::from(variant == ButtonVariant::Secondary));
            assert_eq!(
                width,
                button::FOCUS_WIDTH as f32 + under,
                "{place} {variant:?}"
            );
            // The opacity the scene still applies to the ring.
            let mut open = Vec::new();
            for primitive in &output.scene.primitives[..at] {
                match primitive {
                    Primitive::PushTransform(t) => open.push(t.opacity),
                    Primitive::PushLayer(_) => open.push(button::DISABLED_OPACITY),
                    Primitive::PopTransform | Primitive::PopLayer => {
                        open.pop();
                    }
                    _ => {}
                }
            }
            let page = app.theme.tokens.muted;
            let name = if variant == ButtonVariant::Secondary {
                "secondary"
            } else {
                "destructive"
            };
            let paint = button::colors(name, false, false, false).invalid_ring;
            let mut css = recipe_color(paint, &app.theme.tokens);
            css.a *= button::DISABLED_OPACITY;
            // A linear target blends the colour painted in linear light, and
            // the opacity in encoded sRGB.
            let ring = if space == BlendSpace::SrgbDirect {
                css_over(color, page)
            } else {
                linear_over(color, page)
            };
            let faded: f32 = open.iter().product();
            let seen = css_over(
                Color::from_srgb(ring[0], ring[1], ring[2]).with_alpha(faded),
                page,
            );
            let at = format!("{place} {variant:?} layers={layers} {space:?}");
            assert_bytes(seen, css_over(css, page), &at);
        }
    }
}

/// What a linear target shows of `top` over `bottom`.
fn linear_over(top: Color, bottom: Color) -> [f32; 3] {
    let decode = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let encode = |c: f32| {
        if c <= 0.003_130_8 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
    };
    let mix = |t: f32, b: f32| encode(decode(t) * top.a + decode(b) * (1.0 - top.a));
    [
        mix(top.r, bottom.r),
        mix(top.g, bottom.g),
        mix(top.b, bottom.b),
    ]
}

/// The width of a Button, and where its label and its icon start in it.
#[cfg(feature = "slug")]
fn placed(button: Button) -> (f32, f32, Option<f32>) {
    let mut app = Warm::new(Mikui::new().child(View::new().class("flex").child(button)));
    let node = app.button("Go");
    let output = app.walk(false).0;
    let rect = output
        .hit_tests
        .iter()
        .find(|hit| hit.node == node)
        .expect("the button")
        .rect;
    let primitives = output.scene.primitives.iter();
    let label = primitives.clone().find_map(|primitive| match primitive {
        Primitive::Text(text) if text.content == "Go" => Some(text.rect.origin.x),
        _ => None,
    });
    let icon = primitives
        .into_iter()
        .find_map(|primitive| match primitive {
            Primitive::VectorPath(path) => Some(path.origin_px[0]),
            _ => None,
        });
    (
        rect.size.width,
        label.expect("the label") - rect.origin.x,
        icon.map(|x| x - rect.origin.x),
    )
}

#[cfg(feature = "slug")]
#[test]
fn an_icon_that_keeps_the_text_s_padding_stands_inside_it() {
    let metrics = mikui_style::button::button("default", false);
    let more = (metrics.padding - metrics.icon_padding) as f32;
    let room = (metrics.icon + metrics.gap) as f32;
    assert!(more > 0.0);
    let make = |class: &str| outline("Go").class(class);
    for position in [ButtonIconPosition::Start, ButtonIconPosition::End] {
        let start = position == ButtonIconPosition::Start;
        let (text_width, text_label, _) = placed(make(""));
        let near = placed(make("").icon(position, chevron()));
        let full = placed(make("").icon(position, chevron()).keep_text_padding());
        // The text Button's padding, with the icon and its gap between.
        assert_eq!(full.0, text_width + room, "{position:?}");
        assert_eq!(full.0, near.0 + more, "{position:?}");
        assert_eq!(full.1, text_label + if start { room } else { 0.0 });
        let shift = if start { more } else { 0.0 };
        assert_eq!(full.2.unwrap(), near.2.unwrap() + shift, "{position:?}");

        // A wide one places its content from an edge.
        for class in ["w-40 justify-start", "w-40 justify-between"] {
            let near = placed(make(class).icon(position, chevron()));
            let full = placed(make(class).icon(position, chevron()).keep_text_padding());
            let (x, was) = (full.2.unwrap(), near.2.unwrap());
            let want = match (start, class.ends_with("between")) {
                (true, _) => was + more,
                (false, true) => was - more,
                (false, false) => was,
            };
            assert_eq!(x, want, "{position:?} {class}");
        }
    }
}
