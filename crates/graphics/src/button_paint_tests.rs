use crate::theme::{recipe_color, WgpuTheme};
use crate::types::{Color, Primitive, Rect, Size};
use crate::walker::{walk_app_tree_windowed_with_snapshot, WalkPaint};
use crate::{
    walk_app_tree_windowed_with_overlays, WalkCache, WalkOptions, WalkOutput, WalkStats,
    WgpuRendererRegistry,
};
use mikui_core::components::popover::{Parts, Popover, Popovers};
use mikui_core::components::Mikui;
use mikui_core::components::{element_command::ButtonState, overlay};
use mikui_core::components::{Button, Component, DropdownMenu, MenuEntry, Text, View};
use mikui_runtime::{ButtonSize, ButtonVariant, NodeId, NodeKind};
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
            theme: WgpuTheme::light(),
            text_system: &self.text_system,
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
