//! A Context Menu made with `entries`, in a window on [`TestPlatform`]. The
//! mouse goes through the window's own handler, keys through what its key arm
//! calls.

use super::*;
use mikui_core::components::context_menu::{self, ContextEntry, RICH_CONTEXT_TRIGGER};
use mikui_core::components::ContextMenu;

type Chosen = Rc<RefCell<Vec<usize>>>;

const COPY: usize = 0;
const GRID: usize = 3;
const SMALL: usize = 4;
const LARGE: usize = 5;
const MORE: usize = 6;
const DELETE: usize = 7;

fn entries() -> [ContextEntry; 8] {
    [
        ContextEntry::new("Copy").shortcut("Ctrl+C"),
        ContextEntry::new("Cut").disabled(true),
        ContextEntry::heading("View").separated(),
        ContextEntry::new("Grid").checkbox(false, false),
        ContextEntry::new("Small").radio("size", true, false),
        ContextEntry::new("Large").radio("size", false, false),
        ContextEntry::new("More").submenu([
            ContextEntry::new("Gone").disabled(true),
            ContextEntry::new("Nested"),
            ContextEntry::new("Last"),
        ]),
        ContextEntry::new("Delete").destructive(true).separated(),
    ]
}

fn menu(chosen: &Chosen) -> ContextMenu {
    let chosen = Rc::clone(chosen);
    ContextMenu::new("Target")
        .entries(entries())
        .on_select(move |index| chosen.borrow_mut().push(index))
}

/// The menu's trigger, then `Other`, which counts its presses.
fn menu_window(chosen: &Chosen, others: &Rc<Cell<u32>>) -> Window {
    let others = Rc::clone(others);
    Window::new()
        .child(menu(chosen))
        .child(Button::new("Other").on_press(move || others.set(others.get() + 1)))
}

fn plain_menu() -> Window {
    menu_window(&Chosen::default(), &Rc::default())
}

fn trigger(app: &WgpuApp) -> NodeId {
    let core = app.core().expect("core").borrow();
    let found = core.tree().nodes().find(|node| {
        matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == RICH_CONTEXT_TRIGGER)
    });
    found.expect("a trigger").id
}

fn menu_open(app: &WgpuApp) -> bool {
    let id = trigger(app);
    let open = app.rich_menus.open_context_menu(id).is_some();
    assert_eq!(open, app.context_popup.is_some(), "one state");
    open
}

fn highlight(app: &WgpuApp) -> (Option<usize>, Option<(usize, Option<usize>)>) {
    let open = app.rich_menus.open_context_menu(trigger(app));
    let open = open.expect("an open menu");
    let child = open.child.map(|(owner, selected, _)| (owner, selected));
    (open.selected, child)
}

fn checked(app: &WgpuApp, index: usize) -> bool {
    let open = app.rich_menus.open_context_menu(trigger(app));
    open.expect("an open menu").entries[index].checked()
}

fn row(app: &WgpuApp, index: usize) -> Point {
    let open = app.rich_menus.open_context_menu(trigger(app));
    open.expect("an open menu").root.rows[index].center()
}

fn child_row(app: &WgpuApp, index: usize) -> Point {
    let open = app.rich_menus.open_context_menu(trigger(app));
    let child = open.expect("an open menu").child;
    child.expect("an open submenu").2.rows[index].center()
}

fn right_press(app: &mut WgpuApp, point: Point) {
    move_to(app, point);
    for state in [ElementState::Pressed, ElementState::Released] {
        event(
            app,
            WindowEvent::MouseInput {
                device_id: DeviceId::dummy(),
                state,
                button: MouseButton::Right,
            },
        );
    }
}

fn open_at_trigger(app: &mut WgpuApp) {
    let point = frame(app, trigger(app)).center();
    right_press(app, point);
    assert!(menu_open(app), "the right button opens it");
}

fn click_at(app: &mut WgpuApp, point: Point) {
    move_to(app, point);
    mouse(app, ElementState::Pressed);
    mouse(app, ElementState::Released);
}

/// A key press, in the order the window tries its handlers.
fn press_key(app: &mut WgpuApp, code: KeyCode) {
    let key = PhysicalKey::Code(code);
    if app.route_overlay_key(key, true, false, false).is_some() {
        app.route_overlay_key(key, false, false, false);
    } else if code == KeyCode::Tab {
        tab(app);
    } else {
        app.apply_focused_context_menu_key(key, false);
    }
    app.rebuild_scene_from_tree();
}

#[test]
fn the_right_button_opens_it_at_the_pointer_and_a_click_chooses_once() {
    let (chosen, others) = (Chosen::default(), Rc::new(Cell::new(0)));
    let seen = Rc::clone(&chosen);
    run(
        menu_window(&chosen, &others),
        vec![
            step(10, |app| {
                assert!(!menu_open(app));
                let point = frame(app, trigger(app)).center();
                open_at_trigger(app);
                let open = app.rich_menus.open_context_menu(trigger(app)).unwrap();
                assert!((open.root.rect.origin.x - point.x).abs() < 8.0);
                assert!((open.root.rect.origin.y - point.y).abs() < 8.0);
                assert_eq!(focused(app), Some(trigger(app)));
                // It opens by input alone: no timer runs for it.
                assert_eq!(waiting(app), None);
            }),
            step(10, move |app| {
                // A disabled row and a heading are not choices.
                for index in [1, 2] {
                    let point = row(app, index);
                    click_at(app, point);
                    assert!(menu_open(app));
                }
                assert!(seen.borrow().is_empty());
                let point = row(app, DELETE);
                click_at(app, point);
                assert!(!menu_open(app));
                assert_eq!(*seen.borrow(), [DELETE]);
                assert_eq!(focused(app), Some(trigger(app)));
            }),
        ],
    );
}

#[test]
fn a_press_elsewhere_closes_it_and_reaches_the_button_there() {
    let (chosen, others) = (Chosen::default(), Rc::new(Cell::new(0)));
    let (seen, pressed) = (Rc::clone(&chosen), Rc::clone(&others));
    run(
        menu_window(&chosen, &others),
        vec![
            step(10, open_at_trigger),
            step(10, |app| {
                click_outside(app);
                assert!(!menu_open(app));
                open_at_trigger(app);
            }),
            step(10, move |app| {
                let other = frame(app, button(app, "Other"));
                let open = app.rich_menus.open_context_menu(trigger(app)).unwrap();
                let corner = Point::new(other.origin.x + 4.0, other.center().y);
                assert!(!crate::types::rect_contains(open.root.rect, corner));
                click_at(app, corner);
                assert!(!menu_open(app));
                assert_eq!(pressed.get(), 1);
                assert!(seen.borrow().is_empty());
            }),
        ],
    );
}

#[test]
fn the_page_under_it_takes_no_press_and_does_not_scroll() {
    let (chosen, others) = (Chosen::default(), Rc::new(Cell::new(0)));
    let pressed = Rc::clone(&others);
    let cover = Button::new("Other").on_press(move || others.set(others.get() + 1));
    let window = Window::new().child(
        ScrollArea::new()
            .class("h-64")
            .child(menu(&chosen))
            .child(cover)
            .child(View::new().class("h-96"))
            .child(View::new().class("h-96")),
    );
    run(
        window,
        vec![step(10, move |app| {
            let id = trigger(app);
            // At the bottom of the trigger, so that the panel is over `Other`.
            let rect = frame(app, id);
            right_press(
                app,
                Point::new(rect.origin.x + 40.0, rect.height_end() - 12.0),
            );
            assert!(menu_open(app));
            let other = frame(app, button(app, "Other"));
            let open = app.rich_menus.open_context_menu(id).unwrap();
            let shared = other.intersect(open.root.rect);
            assert!(shared.size.width > 0.0 && shared.size.height > 0.0);
            click_at(app, shared.center());
            assert_eq!(pressed.get(), 0);

            if !menu_open(app) {
                open_at_trigger(app);
            }
            let before = frame(app, id);
            let point = row(app, COPY);
            move_to(app, point);
            let wheel = |app: &mut WgpuApp| {
                event(
                    app,
                    WindowEvent::MouseWheel {
                        device_id: DeviceId::dummy(),
                        delta: MouseScrollDelta::LineDelta(0.0, -1.0),
                        phase: mikui_core::platform::window_event::TouchPhase::Moved,
                    },
                );
            };
            wheel(app);
            assert_eq!(frame(app, id), before);
            assert!(menu_open(app));
            // The same wheel does scroll the page once the menu is gone.
            press_key(app, KeyCode::Escape);
            wheel(app);
            assert_ne!(frame(app, id), before);
        })],
    );
}

#[test]
fn a_submenu_opens_on_hover_and_its_rows_run_their_owner() {
    let chosen = Chosen::default();
    let seen = Rc::clone(&chosen);
    run(
        menu_window(&chosen, &Rc::default()),
        vec![
            step(10, open_at_trigger),
            step(10, |app| {
                let point = row(app, MORE);
                move_to(app, point);
                assert_eq!(highlight(app), (Some(MORE), Some((MORE, Some(1)))));
                let point = child_row(app, 2);
                move_to(app, point);
                assert_eq!(highlight(app), (Some(MORE), Some((MORE, Some(2)))));
                // Another row of the menu closes it again.
                let point = row(app, COPY);
                move_to(app, point);
                assert_eq!(highlight(app), (Some(COPY), None));
                let point = row(app, MORE);
                click_at(app, point);
                assert!(highlight(app).1.is_some(), "a click keeps it open");
            }),
            step(10, move |app| {
                let point = child_row(app, 0);
                click_at(app, point);
                assert!(menu_open(app), "a disabled row");
                assert!(seen.borrow().is_empty());
                let point = child_row(app, 2);
                click_at(app, point);
                assert!(!menu_open(app));
                assert_eq!(*seen.borrow(), [MORE]);
            }),
        ],
    );
}

#[test]
fn escape_closes_the_submenu_and_then_the_menu() {
    run(
        plain_menu(),
        vec![
            step(10, open_at_trigger),
            step(10, |app| {
                let point = row(app, MORE);
                move_to(app, point);
                press_key(app, KeyCode::Escape);
                assert_eq!(highlight(app), (Some(MORE), None));
                press_key(app, KeyCode::Escape);
                assert!(!menu_open(app));
                assert_eq!(focused(app), Some(trigger(app)));
            }),
        ],
    );
}

#[test]
fn each_opening_key_opens_it_and_the_arrows_reach_every_level() {
    let opening = [
        (KeyCode::ContextMenu, false, COPY),
        (KeyCode::F10, true, COPY),
        (KeyCode::Enter, false, COPY),
        (KeyCode::Space, false, COPY),
        (KeyCode::ArrowDown, false, COPY),
        (KeyCode::ArrowUp, false, DELETE),
    ];
    for (code, shift, first) in opening {
        let chosen = Chosen::default();
        let seen = Rc::clone(&chosen);
        run(
            menu_window(&chosen, &Rc::default()),
            vec![step(10, move |app| {
                tab(app);
                assert_eq!(focused(app), Some(trigger(app)), "a Tab stop");
                app.shift_held = shift;
                // A held key does not open it.
                app.apply_focused_context_menu_key(PhysicalKey::Code(code), true);
                app.rebuild_scene_from_tree();
                assert!(!menu_open(app), "{code:?} held");
                press_key(app, code);
                app.shift_held = false;
                assert!(menu_open(app), "{code:?}");
                assert_eq!(highlight(app), (Some(first), None), "{code:?}");
                press_key(app, KeyCode::Home);
                assert_eq!(highlight(app).0, Some(COPY));
                // Over the disabled row and the heading.
                press_key(app, KeyCode::ArrowDown);
                assert_eq!(highlight(app).0, Some(GRID));
                press_key(app, KeyCode::End);
                press_key(app, KeyCode::ArrowUp);
                press_key(app, KeyCode::ArrowRight);
                assert_eq!(highlight(app), (Some(MORE), Some((MORE, Some(1)))));
                press_key(app, KeyCode::ArrowLeft);
                assert_eq!(highlight(app), (Some(MORE), None));
                press_key(app, KeyCode::ArrowRight);
                press_key(app, KeyCode::Enter);
                assert!(!menu_open(app));
                assert_eq!(*seen.borrow(), [MORE], "{code:?}");
            })],
        );
    }
}

#[test]
fn tab_closes_it_and_moves_on() {
    run(
        plain_menu(),
        vec![step(10, |app| {
            open_at_trigger(app);
            press_key(app, KeyCode::Tab);
            assert!(!menu_open(app));
            assert_eq!(focused(app), Some(button(app, "Other")));
        })],
    );
}

#[test]
fn a_checkable_row_leaves_it_open_and_keeps_its_state_as_on_the_canvas() {
    let chosen = Chosen::default();
    let seen = Rc::clone(&chosen);
    run(
        menu_window(&chosen, &Rc::default()),
        vec![step(10, move |app| {
            open_at_trigger(app);
            for index in [GRID, LARGE] {
                let point = row(app, index);
                click_at(app, point);
                assert!(menu_open(app) && checked(app, index));
            }
            assert!(!checked(app, SMALL), "one of a group");
            assert_eq!(*seen.borrow(), [GRID, LARGE]);
            press_key(app, KeyCode::Escape);
            open_at_trigger(app);
            // A checkbox starts again with the menu, a radio choice stays.
            assert!(!checked(app, GRID));
            assert!(checked(app, LARGE) && !checked(app, SMALL));
        })],
    );
}

/// Change what the view said of the menu, as a new view does.
fn set_entries(app: &mut WgpuApp, change: impl FnOnce(&mut serde_json::Value)) {
    let id = trigger(app);
    {
        let mut core = app.core().expect("core").borrow_mut();
        let tree = core.tree_mut();
        let Some(NodeKind::Custom { props, .. }) = tree.get(id).map(|node| node.kind.clone())
        else {
            panic!("a trigger");
        };
        let mut props = props;
        change(&mut props);
        tree.set_custom_props(id, &props);
    }
    app.rebuild_scene_from_tree();
}

#[test]
fn a_view_that_changes_the_entries_updates_the_open_menu() {
    let window = Window::new().child(ContextMenu::new("Target").entries([
        ContextEntry::new("Copy"),
        ContextEntry::new("Grid").checkbox(false, true),
        ContextEntry::new("Local").checkbox(false, false),
    ]));
    run(
        window,
        vec![step(10, |app| {
            open_at_trigger(app);
            for index in [2, 1] {
                let point = row(app, index);
                click_at(app, point);
            }
            assert!(!checked(app, 1), "the view decides");
            assert!(checked(app, 2));
            set_entries(app, |props| props["entries"][1]["checked"] = true.into());
            assert!(menu_open(app) && checked(app, 1));
            assert_eq!(highlight(app).0, Some(1), "the same row");
            set_entries(app, |props| props["disabled"] = true.into());
            assert!(!menu_open(app), "a disabled menu closes");
            let point = frame(app, trigger(app)).center();
            right_press(app, point);
            assert!(!menu_open(app), "and does not open");
        })],
    );
}

#[test]
fn a_command_may_remove_the_menu() {
    let owner = Rc::new(RefCell::new(std::rc::Weak::<RefCell<Mikui>>::new()));
    let callback = Rc::clone(&owner);
    let menu = ContextMenu::new("Target")
        .entries([ContextEntry::new("Remove")])
        .on_select(move |_| {
            let core = callback.borrow().upgrade().expect("core");
            let mut core = core.borrow_mut();
            let tree = core.tree_mut();
            let wrapper = tree.get(tree.root()).expect("root").children[0];
            tree.remove_node(wrapper).expect("removed");
        });
    let core = Mikui::new().child(menu);
    let mut app = WgpuApp::with_app_tree(core, crate::WgpuRendererRegistry::with_defaults());
    *owner.borrow_mut() = Rc::downgrade(app.core().expect("core"));
    app.set_surface_size(600, 600, 1.0);
    app.rebuild_scene_from_tree();
    let id = trigger(&app);
    open_at_trigger(&mut app);
    press_key(&mut app, KeyCode::Enter);
    assert!(app.core().expect("core").borrow().tree().get(id).is_none());
    assert!(app.context_popup.is_none());
    assert!(!app.rich_menus.is_open_on(id));
}

#[test]
fn losing_the_window_focus_or_an_open_modal_closes_it() {
    run(
        plain_menu(),
        vec![step(10, |app| {
            open_at_trigger(app);
            event(app, WindowEvent::Focused(false));
            app.route_menubar_event(&WindowEvent::Focused(false));
            app.rebuild_scene_from_tree();
            assert!(!menu_open(app));
        })],
    );
    let window = Window::new()
        .child(menu(&Chosen::default()))
        .child(AlertDialog::new("Ask"));
    run(
        window,
        vec![step(10, |app| {
            open_at_trigger(app);
            let dialog = {
                let core = app.core().expect("core").borrow();
                let found = core.tree().nodes().find(|node| {
                    matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "alert_dialog_trigger")
                });
                found.expect("a dialog").id
            };
            app.open_alert_dialog_if_trigger(dialog);
            app.rebuild_scene_from_tree();
            assert!(!menu_open(app));
            let id = trigger(app);
            assert!(!app.invoke_context_popup(id, None), "behind the dialog");
        })],
    );
}

#[test]
fn its_action_is_the_one_of_the_top_level_row() {
    let core = Mikui::new().child(menu(&Chosen::default()));
    let id = core
        .tree()
        .nodes()
        .find(|node| matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == RICH_CONTEXT_TRIGGER))
        .expect("a trigger")
        .id;
    assert!(context_menu::rich_action(core.tree(), id, MORE).is_some());
    assert!(context_menu::rich_action(core.tree(), id, 8).is_none());
}

#[path = "shell_context_menu_change_tests.rs"]
mod changes;
