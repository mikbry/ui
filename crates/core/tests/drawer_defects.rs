//! An open Drawer across later runs of its view, its own breakpoint and nesting.
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use mikui_core::application::{Application, EventContext, RunningWindow, Window};
use mikui_core::components::{
    drawer::{Edge, SnapPoint},
    overlay, Button, Drawer, View,
};
use mikui_core::platform::{PlatformEvent, TestPlatform, TimerToken};
use mikui_core::prelude::*;
use mikui_layout::{LayoutResult, LeafMeasure, Measured, Point, Rect, Size};
use mikui_runtime::{view_geometry::ElementAttributes, AppTree, ButtonVariant, NodeId};
use mikui_runtime::{ResolvedStyle, TextVariant};
use mikui_style::drawer::{drawer, DrawerRecipe};

const WINDOW: overlay::Bounds = overlay::Bounds {
    x: 0.0,
    y: 0.0,
    width: 448.0,
    height: 896.0,
};

/// The first Drawer's root below `id`, then those nested in it.
fn drawers(tree: &AppTree, id: NodeId, found: &mut Vec<(NodeId, NodeId)>) {
    if let Some(parts) = overlay::parts(tree, id) {
        found.push(parts);
    }
    for &child in &tree.get(id).unwrap().children {
        drawers(tree, child, found);
    }
}

fn parts(tree: &AppTree) -> Vec<(NodeId, NodeId)> {
    let mut found = Vec::new();
    drawers(tree, tree.root(), &mut found);
    found
}

fn height(tree: &AppTree) -> Option<f32> {
    overlay::layers(tree, WINDOW).last().map(|l| l.rect.height)
}

// ---------------------------------------------------------------------------
// Snap points that a later run of the view takes away
// ---------------------------------------------------------------------------

type Step = Box<dyn FnMut(&mut RunningWindow)>;

/// Open a Drawer with the stops `before`, swipe it `up` stops higher, run the
/// view again with the stops `after`, then swipe towards closing once. Returns
/// the panel's height before the second run, after it and after that swipe.
fn close_after_new_stops(before: &[f32], up: usize, after: &[f32]) -> [Option<f32>; 3] {
    let app = Application::new();
    let changed = app.state(false);
    let (before, after) = (before.to_vec(), after.to_vec());
    let app = app.window(Window::new().view(move |_| {
        let stops = if changed.get() { &after } else { &before };
        View::new().child(
            Drawer::new(Button::new("Open"), "Title")
                .snap_points(stops.iter().map(|&px| SnapPoint::Pixels(px))),
        )
    }));
    let seen = Rc::new(RefCell::new([None; 3]));
    let record = Rc::clone(&seen);
    let mut steps: Vec<Step> = vec![Box::new(move |window| {
        let trigger = parts(&window.tree)[0].0;
        overlay::activate(&mut window.tree, trigger, WINDOW).unwrap();
        for _ in 0..up {
            overlay::swipe(&mut window.tree, 0.0, -200.0, WINDOW);
        }
    })];
    let first = Rc::clone(&record);
    steps.push(Box::new(move |window| {
        first.borrow_mut()[0] = height(&window.tree);
        changed.set(true);
    }));
    steps.push(Box::new(move |window| {
        record.borrow_mut()[1] = height(&window.tree);
        overlay::swipe(&mut window.tree, 0.0, 200.0, WINDOW);
        record.borrow_mut()[2] = height(&window.tree);
    }));
    let done = Rc::new(Cell::new(0));
    let (taken, total) = (Rc::clone(&done), steps.len());
    let mut steps = steps.into_iter();
    app.run_on(&mut TestPlatform::new(), move |mut cx: EventContext<'_>| {
        match cx.event {
            PlatformEvent::Started => {}
            PlatformEvent::Timer(_) => {
                let id = cx.shared.window_ids()[0];
                steps.next().expect("a step")(cx.windows.get_mut(id).expect("open"));
                taken.set(taken.get() + 1);
            }
            _ => return,
        }
        if taken.get() < total {
            cx.platform.set_timer(Duration::ZERO, TimerToken::new(1));
        }
    })
    .expect("run");
    assert_eq!(done.get(), total, "not every step ran");
    let seen = *seen.borrow();
    seen
}

#[test]
fn a_closing_swipe_moves_a_panel_whose_highest_stop_is_still_there() {
    let stops = [300.0, 450.0, 600.0];
    let [first, second, swiped] = close_after_new_stops(&stops, 2, &stops);
    assert_eq!(
        [first, second, swiped],
        [Some(600.0), Some(600.0), Some(450.0)]
    );
}

#[test]
fn a_closing_swipe_moves_a_panel_whose_active_stop_was_removed() {
    let [first, second, swiped] = close_after_new_stops(&[300.0, 450.0, 600.0], 2, &[300.0, 450.0]);
    assert_eq!((first, second), (Some(600.0), Some(450.0)));
    assert_eq!(
        swiped,
        Some(300.0),
        "the first closing swipe changed nothing"
    );
}

#[test]
fn a_closing_swipe_moves_a_panel_after_two_stops_above_it_were_removed() {
    let [_, second, swiped] =
        close_after_new_stops(&[200.0, 300.0, 450.0, 600.0], 3, &[200.0, 300.0]);
    assert_eq!(second, Some(300.0));
    assert_eq!(
        swiped,
        Some(200.0),
        "the first closing swipe changed nothing"
    );
}

#[test]
fn a_closing_swipe_closes_a_panel_left_with_one_stop() {
    let [_, second, swiped] = close_after_new_stops(&[300.0, 450.0, 600.0], 2, &[300.0]);
    assert_eq!((second, swiped), (Some(300.0), None));
}

// ---------------------------------------------------------------------------
// The Drawer's own breakpoint
// ---------------------------------------------------------------------------

struct Fixed;

impl LeafMeasure for Fixed {
    fn measure_text(
        &self,
        content: &str,
        _: TextVariant,
        _: &ResolvedStyle,
        _: Option<f32>,
    ) -> Measured {
        Measured::new(content.chars().count() as f32 * 8.0, 20.0)
    }
    fn measure_button(
        &self,
        label: &str,
        _: ButtonVariant,
        _: &ResolvedStyle,
        _: Option<f32>,
    ) -> Measured {
        Measured::new(label.chars().count() as f32 * 8.0 + 20.0, 32.0)
    }
    fn measure_text_field(&self, _: &str, _: &str, _: &ResolvedStyle, _: Option<f32>) -> Measured {
        Measured::new(100.0, 32.0)
    }
}

fn from(breakpoint: f32) -> DrawerRecipe {
    let mut recipe = drawer();
    recipe.geometry.breakpoint = breakpoint;
    recipe
}

struct Open {
    app: Mikui,
    panel: NodeId,
    layout: LayoutResult,
}

/// The panel of an open Drawer laid out in a window of this width.
fn open(drawer: Drawer, window: f32) -> Open {
    let mut app = Mikui::new().child(drawer);
    let tree = app.tree_mut();
    let (trigger, panel) = parts(tree)[0];
    let view = overlay::Bounds {
        width: window,
        ..WINDOW
    };
    overlay::activate(tree, trigger, view).unwrap();
    let size = Size::new(window, WINDOW.height);
    let mut layout = mikui_layout::compute_layout(app.tree(), size, &Fixed);
    let height = mikui_layout::measure_fixed_height(app.tree(), &Fixed, window, panel, 400.0);
    let rect = Rect::new(Point::new(0.0, 0.0), Size::new(400.0, height));
    layout.insert_fixed(app.tree(), &Fixed, window, panel, rect);
    Open { app, panel, layout }
}

impl Open {
    fn slot(&self, slot: &str) -> Option<Rect> {
        let tree = self.app.tree();
        tree.nodes()
            .filter(|node| {
                tree.presentation::<ElementAttributes>(node.id)
                    .is_some_and(|a| a.0.iter().any(|(k, v)| *k == "data-slot" && v == slot))
            })
            .find_map(|node| self.layout.get(node.id))
            .filter(|rect| rect.size.width > 0.0 && rect.size.height > 0.0)
    }
}

fn centered(breakpoint: f32) -> Drawer {
    Drawer::new(Button::new("Open"), "Title")
        .wide_side(Edge::Center)
        .recipe(from(breakpoint))
}

/// The header's inset from the panel's top left corner: the border of an edge
/// panel, or the padding of a centered one.
fn header_inset(open: &Open) -> f32 {
    let header = open.slot("drawer-header").expect("a header");
    header.origin.x - open.layout.get(open.panel).unwrap().origin.x
}

#[test]
fn the_centered_padding_starts_at_the_recipes_breakpoint() {
    for (breakpoint, window, inset) in [
        (600.0, 599.0, 1.0),
        (600.0, 700.0, 24.0),
        (1000.0, 800.0, 1.0),
        (1000.0, 1000.0, 24.0),
    ] {
        let found = header_inset(&open(centered(breakpoint), window));
        assert_eq!(found, inset, "breakpoint {breakpoint}, window {window}");
    }
}

#[test]
fn the_close_button_of_a_centered_panel_shows_at_the_default_breakpoint() {
    assert!(open(centered(768.0), 767.0)
        .slot("drawer-close-button")
        .is_none());
    assert!(open(centered(768.0), 768.0)
        .slot("drawer-close-button")
        .is_some());
}

#[test]
fn the_close_button_shows_from_a_lower_breakpoint() {
    let open = open(centered(600.0), 700.0);
    assert_eq!(header_inset(&open), 24.0, "the panel is centered here");
    assert!(
        open.slot("drawer-close-button").is_some(),
        "a centered panel from 600 px has no close button at 700 px"
    );
}

#[test]
fn the_close_button_waits_for_a_higher_breakpoint() {
    let open = open(centered(1000.0), 800.0);
    assert_eq!(
        header_inset(&open),
        1.0,
        "the panel is on the bottom edge here"
    );
    assert!(
        open.slot("drawer-close-button").is_none(),
        "a bottom panel below 1000 px has the centered panel's close button at 800 px"
    );
}

#[test]
fn the_narrow_window_handle_follows_the_recipes_breakpoint() {
    let handle = |window| {
        let drawer = centered(1000.0).mobile_swipe_handle(true);
        open(drawer, window).slot("drawer-handle").is_some()
    };
    assert!(handle(767.0));
    assert!(!handle(1000.0));
    assert!(
        handle(800.0),
        "no handle on a bottom panel below the breakpoint"
    );
}

#[test]
fn a_centered_side_is_a_centered_panel_below_the_breakpoint() {
    for wide in [Edge::Center, Edge::Bottom] {
        let drawer = || centered(768.0).side(Edge::Center).wide_side(wide);
        let narrow = open(drawer(), 500.0);
        assert_eq!(header_inset(&narrow), 24.0, "{wide:?}");
        assert!(narrow.slot("drawer-close-button").is_some(), "{wide:?}");
        let past = open(drawer(), 800.0);
        let centered = wide == Edge::Center;
        assert_eq!(header_inset(&past), if centered { 24.0 } else { 1.0 });
        assert_eq!(past.slot("drawer-close-button").is_some(), centered);
    }
}

/// A button that is not shown is not in the focus order either: a panel with
/// nothing else to focus takes the focus itself.
#[test]
fn a_hidden_close_button_takes_no_focus() {
    for (side, wide, width, button) in [
        (Edge::Bottom, Edge::Bottom, 800.0, false),
        (Edge::Bottom, Edge::Center, 800.0, false),
        (Edge::Bottom, Edge::Center, 1000.0, true),
        (Edge::Center, Edge::Bottom, 800.0, true),
        (Edge::Center, Edge::Bottom, 1000.0, false),
    ] {
        let (mut tree, _) = Mikui::new()
            .child(centered(1000.0).side(side).wide_side(wide))
            .into_parts();
        let (trigger, panel) = parts(&tree)[0];
        let view = overlay::Bounds { width, ..WINDOW };
        let focused = overlay::activate(&mut tree, trigger, view).unwrap();
        assert_eq!(focused != panel, button, "{side:?} to {wide:?} at {width}");
    }
}

/// Beside a classic scrollbar the page's media queries see a wider window than
/// the one the panel is placed in, and they decide the breakpoint.
#[test]
fn the_width_media_queries_see_decides_the_breakpoint() {
    let (mut tree, _) = Mikui::new().child(centered(768.0)).into_parts();
    let (trigger, panel) = parts(&tree)[0];
    let view = overlay::Bounds {
        width: 760.0,
        ..WINDOW
    };
    overlay::set_media_width(&mut tree, 775.0);
    let focused = overlay::activate(&mut tree, trigger, view).unwrap();
    assert_ne!(focused, panel, "the close button shows");
    assert_eq!(overlay::panel_edge(&tree, panel, 760.0), Some(Edge::Center));
    let rect = overlay::layers(&tree, view)[0].rect;
    // Placed inside the 760 px.
    assert_eq!((rect.width, rect.x), (425.0, (760.0 - 425.0) / 2.0));
}

// ---------------------------------------------------------------------------
// A parent under a nested Drawer
// ---------------------------------------------------------------------------

/// The heights of an outer and a nested Drawer, both as high as their content:
/// `content` is what a renderer lays each of them out at.
fn nested(outer: DrawerRecipe, content: [f32; 2]) -> [f32; 2] {
    let inner = Drawer::new(Button::new("More"), "Inner");
    let (mut tree, _) = Mikui::new()
        .child(
            Drawer::new(Button::new("Open"), "Outer")
                .recipe(outer)
                .footer(inner),
        )
        .into_parts();
    let found = parts(&tree);
    for (&(trigger, panel), height) in found.iter().zip(content) {
        overlay::activate(&mut tree, trigger, WINDOW).unwrap();
        overlay::record_extent(&mut tree, panel, height);
    }
    let layers = overlay::layers(&tree, WINDOW);
    // A shorter parent stays on its edge; one as high as the front one peeks.
    let [back, front] = [layers[0].rect, layers[1].rect];
    if back.height < front.height {
        assert_eq!(back.y + back.height, front.y + front.height, "off its edge");
    } else {
        assert!(back.y < front.y, "nothing of the parent shows");
    }
    [back.height, front.height]
}

#[test]
fn a_parent_takes_a_taller_nested_height_within_its_own_limit() {
    // The same recipe: both have the window less the gap, 896 - 16 - 96.
    assert_eq!(nested(drawer(), [200.0, 2000.0]), [784.0, 784.0]);
    assert_eq!(nested(drawer(), [200.0, 600.0]), [600.0, 600.0]);
}

#[test]
fn a_nested_drawer_leaves_its_parent_within_the_recipes_height() {
    let mut recipe = drawer();
    recipe.geometry.height = 300.0;
    let [outer, inner] = nested(recipe, [500.0, 600.0]);
    assert_eq!(inner, 600.0);
    assert_eq!(outer, 300.0, "the parent's height is at most 300");
}

#[test]
fn a_nested_drawer_leaves_the_parents_gap_to_the_window() {
    let mut recipe = drawer();
    recipe.geometry.max_vertical_gap = 400.0;
    let [outer, inner] = nested(recipe, [900.0, 900.0]);
    assert_eq!(inner, 784.0);
    // 896 - 16 - 400
    assert_eq!(outer, 480.0, "the parent keeps 400 of the window free");
}

// ---------------------------------------------------------------------------
// A part of a Drawer that is as wide as its content
// ---------------------------------------------------------------------------

/// The width of the footer of a centered panel whose footer's own classes are
/// `footer`, and its button's width.
fn fitted_footer(footer: &'static str) -> [f32; 2] {
    let mut recipe = drawer();
    recipe.panel = "flex flex-col items-center";
    recipe.footer = footer;
    let open = open(
        Drawer::new(Button::new("Open"), "Title")
            .wide_side(Edge::Center)
            .recipe(recipe)
            .footer(View::new().class("h-4 w-20")),
        800.0,
    );
    [open.slot("drawer-footer").unwrap().size.width, 80.0]
}

/// A centered panel's footer has no padding of its own, so fitted to its
/// content it is as wide as that content.
#[test]
fn a_fitted_footer_of_a_centered_panel_is_as_wide_as_its_content() {
    let [footer, content] = fitted_footer("flex flex-col shrink-0");
    assert_eq!(footer, content);
}
