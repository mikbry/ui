//! A Context Menu with `entries` while its view changes it, its trigger goes,
//! other overlays open and nothing happens. The harness is the one of the
//! other tests of this menu.

use mikui_core::components::{Combobox, Menubar, MenubarMenu, Select};
use mikui_runtime::{AppTree, Direction};

use super::*;

/// New entries, as a view that runs again gives them; nothing is rebuilt.
fn replace_entries(app: &mut WgpuApp, entries: Vec<ContextEntry>) {
    let next = Mikui::new().child(ContextMenu::new("Target").entries(entries));
    let next = next.tree().nodes().find_map(|node| match &node.kind {
        NodeKind::Custom { type_name, props } if type_name == RICH_CONTEXT_TRIGGER => {
            Some(props.clone())
        }
        _ => None,
    });
    let id = trigger(app);
    let mut core = app.core().expect("core").borrow_mut();
    let tree = core.tree_mut();
    let Some(NodeKind::Custom { props, .. }) = tree.get(id).map(|node| node.kind.clone()) else {
        panic!("a trigger");
    };
    let mut next = next.expect("a trigger");
    next["actions"] = props["actions"].clone();
    tree.set_custom_props(id, &next);
}

fn labels(app: &WgpuApp) -> (Option<String>, Option<String>) {
    let open = app.rich_menus.open_context_menu(trigger(app));
    let open = open.expect("an open menu");
    let root = open.selected.map(|i| open.entries[i].label.clone());
    let child = open.child.and_then(|(owner, selected, _)| {
        selected.map(|i| open.entries[owner].children[i].label.clone())
    });
    (root, child)
}

fn named(labels: &[&str]) -> Vec<ContextEntry> {
    labels
        .iter()
        .map(|&label| ContextEntry::new(label))
        .collect()
}

fn text(label: &str) -> Option<String> {
    Some(label.to_owned())
}

/// A window with the first `labels`, and what its commands ran.
fn changing(labels: &[&str]) -> (Window, Chosen) {
    let chosen = Chosen::default();
    let seen = Rc::clone(&chosen);
    let menu = ContextMenu::new("Target")
        .entries(named(labels))
        .on_select(move |index| seen.borrow_mut().push(index));
    (Window::new().child(menu), chosen)
}

#[test]
fn the_highlight_follows_an_entry_that_a_view_moved() {
    let (window, chosen) = changing(&["A", "B", "C"]);
    let seen = Rc::clone(&chosen);
    run(
        window,
        vec![step(10, move |app| {
            open_at_trigger(app);
            press_key(app, KeyCode::ArrowDown);
            replace_entries(app, named(&["New", "A", "B"]));
            app.rebuild_scene_from_tree();
            assert_eq!(labels(app), (text("B"), None));
            // A key that arrives before any rebuild reads the new entries.
            replace_entries(app, named(&["B", "New", "A"]));
            press_key(app, KeyCode::Enter);
            assert_eq!(*seen.borrow(), [0]);
        })],
    );
}

#[test]
fn enter_does_not_run_an_entry_that_replaced_the_highlighted_one_unseen() {
    let gone = named(&["Delete", "C"]);
    let disabled = vec![
        ContextEntry::new("Delete"),
        ContextEntry::new("B").disabled(true),
    ];
    for next in [gone, disabled] {
        for code in [KeyCode::Enter, KeyCode::Space] {
            let next = next.clone();
            let (window, chosen) = changing(&["A", "B"]);
            let seen = Rc::clone(&chosen);
            run(
                window,
                vec![step(10, move |app| {
                    open_at_trigger(app);
                    press_key(app, KeyCode::ArrowDown);
                    app.rebuild_scene_from_tree();
                    replace_entries(app, next.clone());
                    // Twice, with no rebuild in between.
                    for _ in 0..2 {
                        app.apply_focused_context_menu_key(PhysicalKey::Code(code), false);
                        assert!(seen.borrow().is_empty(), "{code:?}");
                        assert!(rich_open(app));
                    }
                    // A key rebuilds the scene at once, but no frame shows it
                    // until the window presents one.
                    for _ in 0..2 {
                        press_key(app, code);
                        assert!(seen.borrow().is_empty(), "{code:?}: not presented");
                        assert_eq!(labels(app), (text("Delete"), None));
                        app.handle_render_outcome_for_redraw(RenderOutcome::Skipped);
                    }
                    app.handle_render_outcome_for_redraw(RenderOutcome::Drawn);
                    press_key(app, code);
                    assert_eq!(*seen.borrow(), [0]);
                })],
            );
        }
    }
}

#[test]
fn a_release_after_a_change_runs_nothing() {
    let (window, chosen) = changing(&["A", "B"]);
    let seen = Rc::clone(&chosen);
    run(
        window,
        vec![step(10, move |app| {
            open_at_trigger(app);
            let point = row(app, 1);
            move_to(app, point);
            mouse(app, ElementState::Pressed);
            replace_entries(app, named(&["B", "A"]));
            mouse(app, ElementState::Released);
            assert!(seen.borrow().is_empty());
            assert!(menu_open(app));
        })],
    );
}

#[test]
fn a_submenu_row_and_a_gone_highlight_in_a_window() {
    let window = Window::new().child(ContextMenu::new("Target").entries([
        ContextEntry::new("A"),
        ContextEntry::new("More").submenu(named(&["One", "Two"])),
    ]));
    run(
        window,
        vec![step(10, |app| {
            open_at_trigger(app);
            for code in [KeyCode::End, KeyCode::ArrowRight, KeyCode::ArrowDown] {
                press_key(app, code);
            }
            let more = |rows: &[&str]| ContextEntry::new("More").submenu(named(rows));
            replace_entries(
                app,
                vec![more(&["Zero", "One", "Two"]), ContextEntry::new("A")],
            );
            app.rebuild_scene_from_tree();
            assert_eq!(labels(app), (text("More"), text("Two")));
            replace_entries(app, vec![ContextEntry::new("A")]);
            app.rebuild_scene_from_tree();
            assert_eq!(labels(app), (text("A"), None));
            replace_entries(app, vec![ContextEntry::new("A").disabled(true)]);
            app.rebuild_scene_from_tree();
            press_key(app, KeyCode::Enter);
            assert!(menu_open(app), "nothing to run");
        })],
    );
}

fn rich_open(app: &WgpuApp) -> bool {
    app.open_rich_trigger().is_some()
}

#[test]
fn opened_near_each_edge_both_panels_stay_inside_the_window() {
    // The height of what is above the trigger, and where in its width.
    for (above, across) in [(0, 2.0), (0, 0.5), (2, 2.0), (2, -2.0), (2, 0.5), (0, -2.0)] {
        let mut window = Window::new();
        for _ in 0..above {
            window = window.child(View::new().class("h-64"));
        }
        run(
            window.child(menu(&Chosen::default())),
            vec![step(10, move |app| {
                if across < 0.0 {
                    // The window ends where the trigger does.
                    let end = frame(app, trigger(app)).width_end().ceil();
                    let height = app.scene.viewport.height;
                    app.set_surface_size(end as u32, height as u32, 1.0);
                    app.rebuild_scene_from_tree();
                }
                let target = frame(app, trigger(app));
                if above > 0 {
                    assert!(target.height_end() > 500.0, "near the bottom");
                }
                let x = match across {
                    x if x < 0.0 => target.width_end() + x,
                    x if x < 1.0 => target.origin.x + target.size.width * x,
                    x => target.origin.x + x,
                };
                right_press(app, Point::new(x, target.center().y));
                assert!(menu_open(app));
                let inside = |rect: crate::types::Rect| {
                    let view = app.scene.viewport;
                    rect.origin.x >= 0.0
                        && rect.origin.y >= 0.0
                        && rect.width_end() <= view.width
                        && rect.height_end() <= view.height
                };
                let open = app.rich_menus.open_context_menu(trigger(app)).unwrap();
                assert!(inside(open.root.rect), "{above} {across}");
                if across < 0.0 {
                    let room = app.scene.viewport.width - x;
                    assert!(
                        room < open.root.rect.size.width,
                        "near the right edge: {room}"
                    );
                }
                let point = row(app, MORE);
                move_to(app, point);
                app.rebuild_scene_from_tree();
                let open = app.rich_menus.open_context_menu(trigger(app)).unwrap();
                let child = open.child.expect("a submenu").2.rect;
                let view = app.scene.viewport;
                assert!(
                    child.origin.x >= 0.0
                        && child.origin.y >= 0.0
                        && child.width_end() <= view.width
                        && child.height_end() <= view.height,
                    "{above} {across}: {child:?}"
                );
            })],
        );
    }
}

#[test]
fn right_to_left_turns_the_submenu_keys() {
    let chosen = Chosen::default();
    run(
        Window::new().child(View::new().direction(Direction::Rtl).child(menu(&chosen))),
        vec![step(10, |app| {
            open_at_trigger(app);
            press_key(app, KeyCode::End);
            press_key(app, KeyCode::ArrowUp);
            press_key(app, KeyCode::ArrowRight);
            assert_eq!(highlight(app), (Some(MORE), None), "not the opening key");
            press_key(app, KeyCode::ArrowLeft);
            assert_eq!(highlight(app), (Some(MORE), Some((MORE, Some(1)))));
            press_key(app, KeyCode::ArrowRight);
            assert_eq!(highlight(app), (Some(MORE), None));
        })],
    );
}

#[test]
fn enter_runs_once_and_a_disabled_entry_never_runs() {
    let chosen = Chosen::default();
    let seen = Rc::clone(&chosen);
    run(
        menu_window(&chosen, &Rc::default()),
        vec![step(10, move |app| {
            tab(app);
            press_key(app, KeyCode::Enter);
            press_key(app, KeyCode::Enter);
            assert_eq!(*seen.borrow(), [COPY]);
            app.apply_focused_context_menu_key(PhysicalKey::Code(KeyCode::Enter), true);
            app.rebuild_scene_from_tree();
            assert!(!menu_open(app), "a held key does not open it again");
            assert_eq!(*seen.borrow(), [COPY]);

            open_at_trigger(app);
            let id = trigger(app);
            // By assistive technology: the entry, and one of the submenu.
            assert!(!app.choose_rich_row(id, None, 1, true));
            assert!(app.choose_rich_row(id, None, MORE, true));
            app.rebuild_scene_from_tree();
            assert!(!app.choose_rich_row(id, Some(MORE), 0, true));
            assert!(menu_open(app));
            assert_eq!(*seen.borrow(), [COPY]);
        })],
    );

    let chosen = Chosen::default();
    let seen = Rc::clone(&chosen);
    let all_disabled = ContextMenu::new("Target")
        .entries([ContextEntry::new("A").disabled(true)])
        .on_select(move |index| chosen.borrow_mut().push(index));
    run(
        Window::new().child(all_disabled),
        vec![step(10, move |app| {
            open_at_trigger(app);
            for code in [KeyCode::Enter, KeyCode::Space, KeyCode::End, KeyCode::Enter] {
                press_key(app, code);
            }
            assert!(seen.borrow().is_empty());
            assert!(menu_open(app));
        })],
    );
}

#[test]
fn the_view_decides_a_controlled_check_and_radio() {
    let chosen = Chosen::default();
    let seen = Rc::clone(&chosen);
    let entries = [
        ContextEntry::new("Grid").checkbox(true, true),
        ContextEntry::new("Small").radio("size", true, true),
        ContextEntry::new("Large").radio("size", false, true),
    ];
    let menu = ContextMenu::new("Target")
        .entries(entries)
        .on_select(move |index| chosen.borrow_mut().push(index));
    run(
        Window::new().child(menu),
        vec![step(10, move |app| {
            open_at_trigger(app);
            for index in [0, 2] {
                let point = row(app, index);
                click_at(app, point);
            }
            assert!(menu_open(app));
            assert!(checked(app, 0) && checked(app, 1) && !checked(app, 2));
            assert_eq!(*seen.borrow(), [0, 2]);
        })],
    );
}

/// What happens to a menu's trigger.
#[derive(Clone, Copy, Debug)]
enum Loss {
    Removed,
    Disabled,
    Hidden,
    Scrolled,
    Replaced,
}

/// Where the focus is, in terms that both menus share.
#[derive(Debug, PartialEq)]
enum Focus {
    Trigger,
    Nowhere,
    Elsewhere,
}

/// Open the menu on `name`'s trigger, take the trigger away, and report where
/// the focus is.
fn lose(rich: bool, loss: Loss) -> Focus {
    let target = if rich {
        menu(&Chosen::default())
    } else {
        ContextMenu::new("Target").item("Copy")
    };
    let area = ScrollArea::new()
        .class("h-32")
        .child(target)
        .child(View::new().class("h-96"));
    let kind = if rich {
        RICH_CONTEXT_TRIGGER
    } else {
        "context_menu_trigger"
    };
    let result = Rc::new(RefCell::new(None));
    let report = Rc::clone(&result);
    run(
        Window::new()
            .child(area)
            .child(Button::new("Other").on_press(|| {})),
        vec![
            step(10, move |app| {
                let id = custom_trigger(app, kind);
                let point = frame(app, id).center();
                right_press(app, point);
                assert!(app.context_popup.is_some(), "{rich} {loss:?}: open");
                if matches!(loss, Loss::Scrolled) {
                    let area = app.scroll_area_ids()[0];
                    assert!(app.scroll_area_by(area, 1_000.0));
                } else {
                    let core = Rc::clone(app.core().expect("core"));
                    let mut core = core.borrow_mut();
                    match loss {
                        Loss::Replaced => {
                            *core = Mikui::new().child(Button::new("New").on_press(|| {}));
                        }
                        _ => lose_in(core.tree_mut(), id, loss),
                    }
                }
                app.rebuild_scene_from_tree();
            }),
            step(10, move |app| {
                app.rebuild_scene_from_tree();
                assert!(app.context_popup.is_none(), "{rich} {loss:?}: closed");
                assert!(!rich_open(app), "{rich} {loss:?}");
                let core = app.core().expect("core").borrow();
                let trigger = core.tree().nodes().find(|node| {
                    matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == kind)
                });
                *report.borrow_mut() = Some(match focused(app) {
                    None => Focus::Nowhere,
                    Some(id) if trigger.is_some_and(|node| node.id == id) => Focus::Trigger,
                    Some(_) => Focus::Elsewhere,
                });
            }),
        ],
    );
    let focus = result.borrow_mut().take();
    focus.expect("a report")
}

fn custom_trigger(app: &WgpuApp, name: &str) -> NodeId {
    let core = app.core().expect("core").borrow();
    let found = core
        .tree()
        .nodes()
        .find(|node| matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == name));
    found.expect("a trigger").id
}

fn lose_in(tree: &mut AppTree, id: NodeId, loss: Loss) {
    match loss {
        Loss::Removed => {
            tree.remove_node(id);
        }
        Loss::Hidden => {
            tree.set_class(id, "hidden").expect("a class");
        }
        Loss::Disabled => {
            let Some(NodeKind::Custom { props, .. }) = tree.get(id).map(|node| node.kind.clone())
            else {
                panic!("a trigger");
            };
            let mut props = props;
            props["disabled"] = true.into();
            tree.set_custom_props(id, &props);
        }
        Loss::Scrolled | Loss::Replaced => unreachable!("not a change of the node"),
    }
}

#[test]
fn a_trigger_that_goes_closes_it_and_leaves_the_focus_as_the_plain_menu_does() {
    for loss in [
        Loss::Removed,
        Loss::Disabled,
        Loss::Hidden,
        Loss::Scrolled,
        Loss::Replaced,
    ] {
        assert_eq!(lose(true, loss), lose(false, loss), "{loss:?}");
    }
}

/// An overlay that shares the window with the menu.
#[derive(Clone, Copy, Debug)]
enum Other {
    Plain,
    Bar,
    Combo,
    List,
}

impl Other {
    fn open(self, app: &mut WgpuApp) {
        match self {
            Self::Plain => {
                let point = frame(app, custom_trigger(app, "context_menu_trigger")).center();
                right_press(app, point);
            }
            Self::Bar => click_at(app, bar_trigger(app)),
            Self::Combo => {
                let editor = combo_editor(app);
                let point = frame(app, editor).center();
                click_at(app, point);
                if app.comboboxes.overlay.escape_target().is_none() {
                    app.combobox_key(PhysicalKey::Code(KeyCode::ArrowDown), false, false);
                    app.rebuild_scene_from_tree();
                }
            }
            Self::List => {
                let point = frame(app, custom_trigger(app, "select")).center();
                click_at(app, point);
            }
        }
    }

    fn is_open(self, app: &WgpuApp) -> bool {
        match self {
            Self::Plain => app.context_popup.is_some() && !rich_open(app),
            Self::Bar => app.menubars.is_open(focused(app)),
            Self::Combo => app.comboboxes.overlay.escape_target().is_some(),
            Self::List => app.select_is_open(custom_trigger(app, "select")),
        }
    }
}

fn combo_editor(app: &WgpuApp) -> NodeId {
    let core = app.core().expect("core").borrow();
    let found = core
        .tree()
        .nodes()
        .find(|node| matches!(&node.kind, NodeKind::TextField(_)));
    found.expect("an editor").id
}

/// The bar's first trigger, at the left of its painted row.
fn bar_trigger(app: &WgpuApp) -> Point {
    let bar = custom_trigger(app, "menubar");
    let rect = frame(app, bar);
    Point::new(rect.origin.x + 20.0, rect.center().y)
}

#[test]
fn it_closes_and_is_closed_by_each_other_menu_and_list() {
    for other in [Other::Plain, Other::Bar, Other::Combo, Other::List] {
        let window = Window::new();
        let window = match other {
            Other::Plain => window.child(ContextMenu::new("Plain").item("Copy")),
            Other::Bar => {
                window.child(Menubar::new("Bar").menu(MenubarMenu::new("File").item("Open")))
            }
            Other::Combo => window.child(Combobox::new("Fruit").item("Apple").item("Pear")),
            Other::List => window.child(Select::new().option("One").option("Two")),
        };
        run(
            window
                .child(View::new().class("h-64"))
                .child(menu(&Chosen::default())),
            vec![
                step(10, move |app| {
                    other.open(app);
                    assert!(other.is_open(app), "{other:?}: opens");
                    open_at_trigger(app);
                    assert!(!other.is_open(app), "{other:?}: closed by the menu");
                }),
                step(10, move |app| {
                    assert!(menu_open(app), "{other:?}");
                    other.open(app);
                    assert!(other.is_open(app), "{other:?}: opens over it");
                    assert!(!rich_open(app), "{other:?}: closes the menu");
                }),
            ],
        );
    }
}

/// A tooltip above the menu, and one that its panel covers.
fn tooltip_window() -> Window {
    Window::new()
        .child(Tooltip::description(
            Button::new("Above").on_press(|| {}),
            "A",
        ))
        .child(View::new().class("h-20"))
        .child(menu(&Chosen::default()))
        .child(Tooltip::description(
            Button::new("Under").on_press(|| {}),
            "U",
        ))
}

#[test]
fn a_tooltip_closes_as_the_menu_opens_and_none_starts_under_its_panels() {
    run(
        tooltip_window(),
        vec![
            step(10, |app| over(app, "Above")),
            step(DESCRIPTION_MS + 10, |app| {
                assert!(is_open(app, "Above"));
                open_at_trigger(app);
            }),
            step(10, |app| {
                assert!(menu_open(app));
                assert!(!is_open(app, "Above"), "closed beside the menu");
                let under = frame(app, button(app, "Under"));
                let open = app.rich_menus.open_context_menu(trigger(app)).unwrap();
                let covered = under.intersect(open.root.rect);
                assert!(covered.size.width > 0.0 && covered.size.height > 0.0);
                move_to(app, covered.center());
                assert_eq!(waiting(app), None, "no delay under the panel");
            }),
            step(2_000, |app| {
                assert!(!is_open(app, "Under"));
                assert!(menu_open(app));
            }),
        ],
    );
}

#[test]
fn a_tooltip_that_opens_by_hover_leaves_both_menus_alike() {
    let outcome = |rich: bool| {
        let target = if rich {
            menu(&Chosen::default())
        } else {
            ContextMenu::new("Target").item("Copy")
        };
        let window = Window::new()
            .child(Tooltip::description(
                Button::new("Above").on_press(|| {}),
                "A",
            ))
            .child(View::new().class("h-20"))
            .child(target);
        let kind = if rich {
            RICH_CONTEXT_TRIGGER
        } else {
            "context_menu_trigger"
        };
        let result = Rc::new(Cell::new((false, false)));
        let report = Rc::clone(&result);
        run(
            window,
            vec![
                step(10, move |app| {
                    let point = frame(app, custom_trigger(app, kind)).center();
                    right_press(app, point);
                    assert!(app.context_popup.is_some());
                    over(app, "Above");
                }),
                step(DESCRIPTION_MS + 10, move |app| {
                    report.set((is_open(app, "Above"), app.context_popup.is_some()));
                }),
            ],
        );
        result.get()
    };
    // Both stay, as neither menu is an overlay of the core.
    assert_eq!(outcome(true), (true, true));
    assert_eq!(outcome(false), (true, true));
}

/// The menus and the trigger's state in the shared accessibility tree.
fn published(app: &Rc<RefCell<WgpuApp>>) -> (usize, usize, Option<bool>) {
    let (_, walk) = WgpuApp::update_owner_frame(app, || {}, || {});
    let walk = walk.expect("a presented frame");
    let app = app.borrow();
    let core = app.core().expect("core").borrow();
    let access = crate::app::overlay_accessibility::tree(&app, core.tree(), &walk);
    let count = |role| {
        access
            .targets()
            .filter(|(_, node)| node.role == role)
            .count()
    };
    let id = core.tree().nodes().find(|node| {
        matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == RICH_CONTEXT_TRIGGER)
    });
    let trigger = mikui_a11y::AccessTarget::Node(id.expect("a trigger").id);
    (
        count(mikui_runtime::AccessRole::Menu),
        count(mikui_runtime::AccessRole::MenuItem),
        access.expanded(trigger),
    )
}

#[test]
fn the_accessibility_tree_follows_it() {
    let core = Mikui::new().child(menu(&Chosen::default()));
    let mut app = WgpuApp::with_app_tree(core, crate::WgpuRendererRegistry::with_defaults());
    app.set_surface_size(600, 600, 1.0);
    app.rebuild_scene_from_tree();
    let app = Rc::new(RefCell::new(app));
    assert_eq!(published(&app), (0, 0, Some(false)), "before");
    open_at_trigger(&mut app.borrow_mut());
    // Copy, Cut, More and Delete; the others are checks, a radio and a heading.
    assert_eq!(published(&app), (1, 4, Some(true)), "open");
    press_key(&mut app.borrow_mut(), KeyCode::End);
    press_key(&mut app.borrow_mut(), KeyCode::ArrowUp);
    press_key(&mut app.borrow_mut(), KeyCode::ArrowRight);
    assert_eq!(published(&app), (2, 7, Some(true)), "with the submenu");
    press_key(&mut app.borrow_mut(), KeyCode::Escape);
    press_key(&mut app.borrow_mut(), KeyCode::Escape);
    assert_eq!(published(&app), (0, 0, Some(false)), "closed");
}

#[test]
fn an_open_menu_that_nothing_changes_keeps_the_window_idle() {
    let ticks = Rc::new(Cell::new(0));
    let seen = Rc::clone(&ticks);
    play(
        plain_menu(),
        &ticks,
        vec![
            step(10, open_at_trigger),
            step(10, |app| {
                let point = row(app, MORE);
                move_to(app, point);
                app.rebuild_scene_from_tree();
            }),
            step(5_000, move |app| {
                assert_eq!(seen.get(), 0, "no wake");
                assert_eq!(waiting(app), None);
                assert!(menu_open(app));
                assert!(!app.tree_repaint && !app.redraw_requested);
                assert!(!app.core().expect("core").borrow().tree().is_dirty());
                // The pointer where it already is changes nothing either.
                let point = row(app, MORE);
                move_to(app, point);
                assert!(!app.tree_repaint && !app.redraw_requested);
            }),
        ],
    );
}
