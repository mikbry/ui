//! Left, Right and focus into view of the Scroll Area, through the app.

use mikui_core::components::{dialog, Button, Dialog, Mikui, ScrollArea, Tabs, TextField, View};
use mikui_runtime::view_geometry::Frameless;
use mikui_runtime::{Direction, NodeId, NodeKind};

use crate::app::WgpuApp;
use crate::bridge::WgpuRendererRegistry;
use crate::platform::{KeyCode, PhysicalKey};
use crate::types::{Rect, Size};

const LEFT: PhysicalKey = PhysicalKey::Code(KeyCode::ArrowLeft);
const RIGHT: PhysicalKey = PhysicalKey::Code(KeyCode::ArrowRight);

fn app(core: Mikui) -> WgpuApp {
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.resize_scene_viewport(Size::new(800.0, 600.0));
    app.rebuild_scene_from_tree();
    app
}

fn block(class: &str) -> View {
    View::new().class(format!("{class} shrink-0"))
}

/// A 190 px wide viewport.
fn area() -> ScrollArea {
    ScrollArea::new()
        .class("w-48 h-24 shrink-0")
        .horizontal_scrollbar()
}

fn row() -> View {
    block("flex flex-row")
}

fn button(class: &str) -> Button {
    Button::new("Go")
        .on_press(|| {})
        .class(format!("{class} h-8 shrink-0"))
}

/// A button `class` wide, 400 px of content on each side of it.
fn between(class: &str) -> View {
    row()
        .child(block("w-100 h-8"))
        .child(button(class))
        .child(block("w-100 h-8"))
}

fn node(app: &WgpuApp, is: impl Fn(&NodeKind) -> bool) -> NodeId {
    let core = app.core.as_ref().unwrap().borrow();
    let found = core.tree().nodes().find(|node| is(&node.kind));
    found.expect("the node").id
}

fn x(app: &WgpuApp, id: NodeId) -> f32 {
    app.interaction
        .scroll_offsets_x
        .get(&id)
        .copied()
        .unwrap_or(0.0)
}

fn rect(app: &WgpuApp, id: NodeId) -> Rect {
    let layout = app.layouts.iter().find(|layout| layout.node == id);
    layout.expect("a layout").rect
}

/// The button of [`between`].
fn go(app: &WgpuApp) -> NodeId {
    node(
        app,
        |kind| matches!(kind, NodeKind::Button(button) if button.label == "Go"),
    )
}

/// Tabbing to `target` as the app does it.
fn reveal(app: &mut WgpuApp, target: NodeId) -> bool {
    let changed = app.scroll_into_view(target);
    app.rebuild_scene_from_tree();
    changed
}

/// The two sides of `target`, less the same sides of the viewport of `area`.
fn sides(app: &WgpuApp, area: NodeId, target: NodeId) -> (f32, f32) {
    let view = app.scroll_viewports[&area].rect;
    let target = rect(app, target);
    (
        target.origin.x - view.origin.x,
        target.origin.x + target.size.width - view.origin.x - view.size.width,
    )
}

#[track_caller]
fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.6, "{actual} != {expected}");
}

fn wide(direction: Direction) -> Mikui {
    Mikui::new().child(
        View::new()
            .direction(direction)
            .child(area().child(block("w-125 h-12"))),
    )
}

#[test]
fn left_and_right_move_the_focused_area_as_the_screen_does() {
    for (direction, away, back) in [(Direction::Ltr, RIGHT, LEFT), (Direction::Rtl, LEFT, RIGHT)] {
        let mut app = app(wide(direction));
        let id = app.scroll_area_ids()[0];
        app.interaction.focused_node = Some(id);
        assert!(!app.apply_key_to_scroll_area(back), "at the start");
        assert!(app.apply_key_to_scroll_area(away));
        assert_eq!(x(&app, id), 20.0);
        assert!(app.apply_key_to_scroll_area(away));
        assert!(app.apply_key_to_scroll_area(back));
        assert_eq!(x(&app, id), 20.0);
        // To the end: 310 px in all.
        for _ in 0..20 {
            app.apply_key_to_scroll_area(away);
        }
        assert_eq!(x(&app, id), 310.0);
        assert!(!app.apply_key_to_scroll_area(away), "at the end");
    }
}

#[test]
fn a_shortcut_leaves_left_and_right_alone() {
    let mut app = app(wide(Direction::Ltr));
    let id = app.scroll_area_ids()[0];
    app.interaction.focused_node = Some(id);
    for modifier in 0..4 {
        app.alt_held = modifier == 0;
        app.ctrl_held = modifier == 1;
        app.cmd_held = modifier == 2;
        app.shift_held = modifier == 3;
        assert!(!app.apply_key_to_scroll_area(RIGHT), "{modifier}");
        assert_eq!(x(&app, id), 0.0, "{modifier}");
    }
}

#[test]
fn a_text_field_keeps_left_and_right() {
    let content = View::new()
        .child(TextField::new("a").class("w-24"))
        .child(block("w-125 h-12"));
    let mut app = app(Mikui::new().child(area().child(content)));
    let id = app.scroll_area_ids()[0];
    let field = node(&app, |kind| matches!(kind, NodeKind::TextField(_)));
    let core = app.core.clone().unwrap();
    core.borrow_mut().tree_mut().focus_text_field(field);
    app.interaction.focused_node = Some(field);
    // The caret cannot move, and the area still does not.
    assert!(!app.apply_key_to_scroll_area(LEFT));
    assert!(!app.apply_key_to_scroll_area(RIGHT));
    assert_eq!(x(&app, id), 0.0);
}

#[test]
fn a_control_that_uses_the_arrows_keeps_them_at_its_end() {
    let tabs = Tabs::new().tab("One", View::new()).tab("Two", View::new());
    let content = View::new().child(tabs).child(block("w-125 h-12"));
    let mut app = app(Mikui::new().child(area().child(content)));
    let id = app.scroll_area_ids()[0];
    let trigger = {
        let core = app.core.as_ref().unwrap().borrow();
        let tree = core.tree();
        let found = tree
            .nodes()
            .find_map(|node| mikui_core::components::tabs::read(tree, node.id));
        found.expect("the tabs").triggers[0]
    };
    app.interaction.focused_node = Some(trigger);
    // As the key handler chains them.
    for _ in 0..3 {
        assert!(
            app.apply_focused_view_input_key(RIGHT, false) || app.apply_key_to_scroll_area(RIGHT)
        );
    }
    assert_eq!(x(&app, id), 0.0);
}

#[test]
fn focus_brings_a_target_into_view_sideways() {
    for (direction, sign) in [(Direction::Ltr, 1.0), (Direction::Rtl, -1.0)] {
        let core = Mikui::new().child(
            View::new()
                .direction(direction)
                .child(area().child(between("w-12"))),
        );
        let mut app = app(core);
        let id = app.scroll_area_ids()[0];
        let target = go(&app);
        assert!(reveal(&mut app, target));
        // The target's far side, seen from the inline start, is at the edge.
        let (before, after) = sides(&app, id, target);
        near(if sign > 0.0 { after } else { before }, 0.0);
        near(x(&app, id), 400.0 + 48.0 - 190.0);
        assert!(!reveal(&mut app, target), "it is in view");
        // And from the far end back.
        app.interaction.scroll_offsets_x.insert(id, 658.0);
        app.rebuild_scene_from_tree();
        assert!(reveal(&mut app, target));
        let (before, after) = sides(&app, id, target);
        near(if sign > 0.0 { before } else { after }, 0.0);
        near(x(&app, id), 400.0);
    }
}

#[test]
fn a_target_wider_than_the_viewport_does_not_swing() {
    let mut app = app(Mikui::new().child(area().child(between("w-64"))));
    let id = app.scroll_area_ids()[0];
    let target = go(&app);
    assert!(reveal(&mut app, target));
    near(sides(&app, id, target).0, 0.0);
    let held = x(&app, id);
    assert!(!reveal(&mut app, target));
    assert_eq!(x(&app, id), held);
}

#[test]
fn focus_moves_every_area_around_the_target_sideways() {
    for direction in [Direction::Ltr, Direction::Rtl] {
        let inner = area().child(between("w-12"));
        let outer = ScrollArea::new()
            .class("w-32 h-32")
            .child(row().child(block("w-100 h-8")).child(inner));
        let mut app = app(Mikui::new().child(View::new().direction(direction).child(outer)));
        let [outer, inner] = app.scroll_area_ids()[..] else {
            panic!("two areas")
        };
        let target = go(&app);
        assert!(reveal(&mut app, target));
        assert!(x(&app, inner) > 0.0 && x(&app, outer) > 0.0);
        for around in [inner, outer] {
            let (before, after) = sides(&app, around, target);
            assert!(before > -0.6 && after < 0.6, "{before} {after}");
        }
    }
}

#[test]
fn a_dialog_panel_still_moves_down_to_an_area_that_moves_sideways() {
    let content = View::new()
        .child(block("h-200"))
        .child(area().child(between("w-12")));
    let core = Mikui::new().child(Dialog::new("Open", "Edit").scrollable(true).child(content));
    let trigger = core
        .tree()
        .nodes()
        .find(|node| dialog::is_dialog(core.tree(), node.id))
        .expect("a dialog")
        .id;
    let mut app = app(core);
    assert!(app.open_alert_dialog_if_trigger(trigger));
    app.rebuild_scene_from_tree();
    let built_in = |app: &WgpuApp, id| {
        let core = app.core.as_ref().unwrap().borrow();
        core.tree().presentation::<Frameless>(id).is_some()
    };
    let ids = app.scroll_area_ids();
    let inner = *ids
        .iter()
        .find(|&&id| !built_in(&app, id))
        .expect("the user's area");
    let target = go(&app);
    assert!(reveal(&mut app, target));
    near(x(&app, inner), 400.0 + 48.0 - 190.0);
    let panel = ids.iter().find(|&&id| {
        built_in(&app, id) && app.interaction.scroll_offsets.get(&id).copied() > Some(0.0)
    });
    assert!(panel.is_some(), "the panel did not move");
}
