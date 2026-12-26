//! Selecting text beside previews and the Context Menu with `entries`. The
//! harness is the one of the previews.

use mikui_core::components::context_menu::{ContextEntry, RICH_CONTEXT_TRIGGER};
use mikui_core::components::{ContextMenu, Text};

use super::*;

const WORDS: &str = "Some words to select";

fn words() -> View {
    View::new().selectable(true).child(Text::new(WORDS))
}

/// Where the text starts and ends.
fn ends(app: &WgpuApp) -> (Point, Point) {
    let id = {
        let core = app.core().expect("core").borrow();
        let text = core
            .tree()
            .nodes()
            .find(|node| matches!(&node.kind, NodeKind::Text(text) if text.content == WORDS));
        text.expect("the text").id
    };
    let rect = frame(app, id);
    let y = rect.center().y;
    (
        Point::new(rect.origin.x + 2.0, y),
        Point::new(rect.origin.x + 60.0, y),
    )
}

fn profile(app: &WgpuApp) -> NodeId {
    let core = app.core().expect("core").borrow();
    let ids = mikui_core::components::hover_card::all_trigger_ids(core.tree());
    ids[0]
}

fn profile_open(app: &WgpuApp) -> bool {
    let id = profile(app);
    let core = app.core().expect("core").borrow();
    mikui_core::components::hover_card::is_hover_card_open(core.tree(), id)
}

fn selected(app: &mut WgpuApp) -> bool {
    app.text_to_copy().is_some_and(|text| !text.is_empty())
}

#[test]
fn no_preview_opens_while_a_drag_selects_text() {
    let window = Window::new()
        .child(words())
        .child(View::new().class("h-20"))
        .child(Tooltip::description(
            Button::new("Tip").on_press(|| {}),
            "A tip",
        ))
        .child(View::new().class("h-20"))
        .child(HoverCard::new("Profile").content("Details"));
    run(
        window,
        vec![
            step(10, |app| {
                let (from, to) = ends(app);
                move_to(app, from);
                mouse(app, ElementState::Pressed);
                move_to(app, to);
                assert!(app.dragging_text());
                over(app, "Tip");
                assert_eq!(waiting(app), None, "no delay during the drag");
            }),
            step(2_000, |app| {
                assert!(!is_open(app, "Tip"));
                let at = frame(app, profile(app)).center();
                move_to(app, at);
                assert_eq!(waiting(app), None, "nor on the older card");
            }),
            step(2_000, |app| {
                assert!(!profile_open(app));
                over(app, "Tip");
                assert!(selected(app));
                mouse(app, ElementState::Released);
            }),
            // The pointer rests there: now it is a hover.
            step(DESCRIPTION_MS + 10, |app| {
                assert!(is_open(app, "Tip"));
                assert!(selected(app), "a preview leaves the selection");
            }),
        ],
    );
}

#[test]
fn the_menu_with_entries_covers_the_text_under_it() {
    let window = Window::new()
        .child(ContextMenu::new("Target").entries([
            ContextEntry::heading("Heading"),
            ContextEntry::new("One"),
            ContextEntry::new("Two"),
        ]))
        .child(words());
    run(
        window,
        vec![step(10, |app| {
            let trigger = {
                let core = app.core().expect("core").borrow();
                let found = core.tree().nodes().find(|node| {
                    matches!(&node.kind, NodeKind::Custom { type_name, .. }
                        if type_name == RICH_CONTEXT_TRIGGER)
                });
                found.expect("a trigger").id
            };
            let (at, _) = ends(app);
            move_to(app, at);
            assert!(app.over_selectable_text(1.0), "text before the menu");
            assert!(app.invoke_context_popup(trigger, Some(Point::new(at.x, at.y - 20.0))));
            app.rebuild_scene_from_tree();
            let open = app.rich_menus.open_context_menu(trigger).expect("open");
            assert!(crate::types::rect_contains(open.root.rect, at), "covered");
            move_to(app, at);
            assert!(!app.over_selectable_text(1.0), "the menu is in front");
            mouse(app, ElementState::Pressed);
            move_to(app, Point::new(at.x + 60.0, at.y));
            assert!(!app.dragging_text());
            mouse(app, ElementState::Released);
            assert!(!selected(app));
        })],
    );
}
