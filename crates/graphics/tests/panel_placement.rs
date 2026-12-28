//! Popover, Dropdown Menu and Hover Card near the window's edges, as painted.
use std::collections::HashMap;
use std::time::Duration;

use mikui_core::components::overlay::{self, Bounds, Input};
use mikui_core::components::{Button, DropdownMenu, HoverCard, MenuEntry, Mikui, Popover, View};
use mikui_graphics::theme::WgpuTheme;
use mikui_graphics::types::{Point, Rect, Size};
use mikui_graphics::walker::{walk_app_tree_windowed_in_viewport, WalkOptions};
use mikui_graphics::{bridge::WgpuRendererRegistry, BlendSpace};
use mikui_runtime::{AppTree, NodeId, NodeKind};
use mikui_text::BitmapTextSystem;

#[derive(Clone, Copy)]
enum Kind {
    Popover,
    Menu,
    Card,
}

fn button(tree: &AppTree, id: NodeId) -> Option<NodeId> {
    let node = tree.get(id)?;
    if matches!(node.kind, NodeKind::Button(_)) {
        return Some(id);
    }
    node.children.iter().find_map(|&child| button(tree, child))
}

/// The trigger's and the open panel's painted boxes, the trigger below a space
/// of `top` and at the start or end of its line.
fn open(kind: Kind, window: Size, top: &str, end: bool) -> (Rect, Rect, Vec<Rect>) {
    let mut row = View::new().class("w-full flex");
    if end {
        row = row
            .child(View::new().class("w-96"))
            .child(View::new().class("w-80"));
    }
    let row = match kind {
        Kind::Popover => {
            row.child(Popover::with_trigger(Button::new("Open")).text("A popover's words."))
        }
        Kind::Menu => row.child(
            DropdownMenu::new(Button::new("Open"))
                .entries((0..8).map(|at| MenuEntry::new(format!("Entry {at}")))),
        ),
        Kind::Card => {
            row.child(HoverCard::with_trigger(Button::new("Open")).content("A card's words."))
        }
    };
    let column = top
        .split(' ')
        .fold(
            View::new().class("w-full flex flex-col"),
            |column, space| column.child(View::new().class(space)),
        )
        .child(row);
    let mut app = Mikui::new().child(column);
    let tree = app.tree_mut();
    let trigger = button(tree, tree.root()).unwrap();
    let viewport = Bounds {
        x: 0.,
        y: 0.,
        width: window.width,
        height: window.height,
    };
    match kind {
        Kind::Card => {
            overlay::update_hover_anchor(tree, trigger, true, Duration::ZERO, viewport);
            overlay::update_hover_anchor(tree, trigger, true, Duration::from_secs(2), viewport);
        }
        _ => {
            overlay::route(tree, trigger, Input::Activate, viewport).unwrap();
        }
    }
    let text = BitmapTextSystem::new();
    let offsets = HashMap::new();
    let options = WalkOptions {
        viewport: window,
        theme: WgpuTheme::default(),
        text_system: &text,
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
        blend_space: BlendSpace::Linear,
    };
    let visible = Rect::new(Point::new(0., 0.), window);
    let registry = WgpuRendererRegistry::with_defaults();
    let (out, _) = walk_app_tree_windowed_in_viewport(tree, &registry, &options, visible).unwrap();
    let panel = overlay::layers(tree, viewport)
        .first()
        .expect("the panel is open")
        .panel;
    let rect = |id| {
        out.layouts
            .iter()
            .find(|layout| layout.node == id)
            .unwrap()
            .rect
    };
    let clips = out
        .scroll_viewports
        .values()
        .map(|clip| clip.rect)
        .collect();
    (rect(trigger), rect(panel), clips)
}

fn assert_near(found: f32, wanted: f32, what: &str) {
    assert!(
        (found - wanted).abs() < 0.01,
        "{what}: {found}, not {wanted}"
    );
}

const KINDS: [Kind; 3] = [Kind::Popover, Kind::Menu, Kind::Card];

#[test]
fn below_with_room_and_shifted_off_the_side_edges() {
    let window = Size::new(800., 600.);
    for kind in KINDS {
        let (trigger, panel, _) = open(kind, window, "h-16", false);
        assert_near(panel.origin.y, trigger.height_end() + 4., "top");
        // A menu lines up with the trigger's start; a popup is shifted in.
        let left = if matches!(kind, Kind::Menu) {
            trigger.origin.x.max(5.)
        } else {
            5.
        };
        assert_near(panel.origin.x, left, "left");
        // One line and its padding: a ring around the panel adds no height.
        if !matches!(kind, Kind::Menu) {
            assert_near(panel.size.height, 40., "height");
        }
        let (trigger, panel, _) = open(kind, window, "h-16", true);
        let right = if matches!(kind, Kind::Menu) {
            trigger.width_end().min(795.)
        } else {
            795.
        };
        assert_near(panel.width_end(), right, "right");
    }
}

#[test]
fn above_at_the_bottom_edge() {
    let window = Size::new(800., 600.);
    for kind in KINDS {
        let (trigger, panel, _) = open(kind, window, "h-96 h-40", false);
        assert_near(panel.height_end(), trigger.origin.y - 4., "bottom");
    }
}

#[test]
fn a_short_window_cuts_the_menu_and_moves_the_popups_to_a_side() {
    let window = Size::new(800., 120.);
    let (trigger, menu, clips) = open(Kind::Menu, window, "h-10", false);
    assert_near(menu.origin.y, trigger.height_end() + 4., "menu top");
    assert_near(menu.height_end(), 115., "menu bottom");
    // The eight rows stay reachable: they scroll inside the shortened menu.
    assert!(clips
        .iter()
        .any(|clip| clip.height_end() <= menu.height_end()
            && clip.size.height < 8. * 28.
            && clip.size.height > 0.));
    for kind in [Kind::Popover, Kind::Card] {
        let window = Size::new(800., 80.);
        let (trigger, panel, _) = open(kind, window, "h-6", false);
        assert_near(panel.origin.x, trigger.width_end() + 4., "popup left");
    }
}
