//! Escape inside a card, a pinned card beside a tooltip, and gestures held
//! while a view takes a preview away. The harness is the one of the previews.

use mikui_core::components::context_menu::ContextEntry;
use mikui_core::components::{Combobox, ContextMenu, Menubar, MenubarMenu, Popover, Select, Text};
use mikui_core::platform::window_event::Ime;
use mikui_runtime::AppTree;

use super::*;

/// A key, in the order the window tries its handlers.
fn key(app: &mut WgpuApp, code: KeyCode) {
    let key = PhysicalKey::Code(code);
    let changed = if let Some(changed) = app.route_overlay_key(key, true, false, false) {
        app.route_overlay_key(key, false, false, false);
        changed
    } else if app.route_anchored_key(key, None, false) {
        true
    } else if code == KeyCode::Tab {
        tab(app);
        true
    } else if app.menubars.is_open(focused(app)) || is_bar(app, focused(app)) {
        app.route_overlay_key(key, true, false, false).is_some()
    } else if let Some(changed) = app.route_activation_key(key, true, false, false) {
        let released = app.route_activation_key(key, false, false, false);
        changed || released.unwrap_or(false)
    } else {
        app.apply_focused_context_menu_key(key, false)
            || app.combobox_key(key, false, false)
            || app.apply_custom_control_key_down(key, false)
    };
    if changed {
        app.rebuild_scene_from_tree();
    }
}

fn is_bar(app: &WgpuApp, id: Option<NodeId>) -> bool {
    let core = app.core().expect("core").borrow();
    let node = id.and_then(|id| core.tree().get(id));
    matches!(node.map(|node| &node.kind),
        Some(NodeKind::Custom { type_name, .. }) if type_name == "menubar")
}

fn find(app: &WgpuApp, found: impl Fn(&NodeKind) -> bool) -> NodeId {
    let core = app.core().expect("core").borrow();
    let node = core.tree().nodes().find(|node| found(&node.kind));
    node.expect("a node").id
}

fn custom(app: &WgpuApp, name: &str) -> NodeId {
    find(
        app,
        |kind| matches!(kind, NodeKind::Custom { type_name, .. } if type_name == name),
    )
}

fn tab_to(app: &mut WgpuApp, id: NodeId) {
    for _ in 0..8 {
        if focused(app) != Some(id) {
            tab(app);
        }
    }
    assert_eq!(focused(app), Some(id));
}

fn card(child: impl Component + 'static) -> Window {
    Window::new()
        .child(HoverCard::with_trigger(Button::new("Save").on_press(|| {})).child(child))
        .child(Button::new("Other").on_press(|| {}))
}

/// Open the card by keyboard focus, use `open` on the control inside it, then
/// press Escape: `steps` checks each level that the control closes first. The
/// last Escape closes the card.
fn escape_in_card(
    window: Window,
    target: impl Fn(&WgpuApp) -> NodeId + Copy + 'static,
    open: impl Fn(&mut WgpuApp) + 'static,
    steps: Vec<fn(&WgpuApp) -> bool>,
) {
    run(
        window,
        vec![
            step(10, tab),
            step(CARD_MS + 10, move |app| {
                assert!(is_open(app, "Save"));
                let id = target(app);
                tab_to(app, id);
                open(app);
            }),
            step(10, move |app| {
                let id = target(app);
                for (level, closed) in steps.iter().enumerate() {
                    key(app, KeyCode::Escape);
                    assert!(is_open(app, "Save"), "level {level}: the card stays");
                    assert!(closed(app), "level {level}: the control's own Escape");
                    assert_eq!(focused(app), Some(id), "level {level}: focus");
                }
                key(app, KeyCode::Escape);
                assert!(!is_open(app, "Save"), "then the card");
                assert_eq!(focused(app), Some(button(app, "Save")));
            }),
        ],
    );
}

fn select_closed(app: &WgpuApp) -> bool {
    app.open_list().is_none()
}

#[test]
fn escape_closes_an_open_select_before_the_card_around_it() {
    escape_in_card(
        card(Select::new().option("One").option("Two")),
        |app| custom(app, "select"),
        |app| {
            key(app, KeyCode::ArrowDown);
            assert!(!select_closed(app), "the list is open");
        },
        vec![select_closed],
    );
}

#[test]
fn escape_closes_a_popover_before_the_card_around_it() {
    run(
        card(Popover::new("More", "Details").child(View::new().class("h-4"))),
        vec![
            step(10, tab),
            step(CARD_MS + 10, |app| {
                tab_until(app, "More");
                key(app, KeyCode::Enter);
                assert!(app.popovers.top().is_some(), "the popover is open");
            }),
            step(10, |app| {
                key(app, KeyCode::Escape);
                assert!(app.popovers.top().is_none(), "the popover first");
                assert!(is_open(app, "Save"), "the card stays");
                assert_eq!(focused(app), Some(button(app, "More")));
                key(app, KeyCode::Escape);
                assert!(!is_open(app, "Save"), "then the card");
                assert_eq!(focused(app), Some(button(app, "Save")));
            }),
        ],
    );
}

#[test]
fn escape_closes_a_plain_context_menu_before_the_card_around_it() {
    escape_in_card(
        card(ContextMenu::new("Target").item("Copy")),
        |app| custom(app, "context_menu_trigger"),
        |app| {
            key(app, KeyCode::ContextMenu);
            assert!(app.context_popup.is_some(), "the menu is open");
        },
        vec![|app| app.context_popup.is_none()],
    );
}

#[test]
fn escape_closes_each_level_of_a_menu_with_entries_before_the_card() {
    let menu = ContextMenu::new("Target")
        .entries([ContextEntry::new("More").submenu([ContextEntry::new("Nested")])]);
    escape_in_card(
        card(menu),
        |app| {
            custom(
                app,
                mikui_core::components::context_menu::RICH_CONTEXT_TRIGGER,
            )
        },
        |app| {
            key(app, KeyCode::ContextMenu);
            key(app, KeyCode::ArrowRight);
            assert!(app.rich_menus.submenu_open(), "the submenu is open");
        },
        vec![
            |app| app.context_popup.is_some() && !app.rich_menus.submenu_open(),
            |app| app.context_popup.is_none(),
        ],
    );
}

#[test]
fn escape_closes_a_combobox_list_before_the_card_around_it() {
    let editor = |app: &WgpuApp| field(app).0;
    escape_in_card(
        card(Combobox::new("Fruit").item("Apple").item("Pear")),
        editor,
        |app| {
            key(app, KeyCode::ArrowDown);
            assert!(app.comboboxes.overlay.escape_target().is_some(), "open");
        },
        vec![|app| app.comboboxes.overlay.escape_target().is_none()],
    );
}

#[test]
fn escape_ends_a_composition_before_the_card_around_it() {
    escape_in_card(
        card(TextField::new("note")),
        |app| field(app).0,
        |app| {
            app.ime_target = Some(field(app).0);
            app.apply_text_field_ime(Ime::Enabled);
            app.apply_text_field_ime(Ime::Preedit("x".into(), Some((1, 1))));
            app.rebuild_scene_from_tree();
            assert!(app.preedit.is_some(), "composing");
        },
        vec![|app| app.preedit.is_none()],
    );
}

/// A menu of the tree is above the card, so it is what Escape closes first.
#[test]
fn escape_closes_a_menu_or_popover_of_the_tree_before_the_card() {
    let menu = DropdownMenu::new(Button::new("More")).entries([MenuEntry::new("One")]);
    let popover = Popover::with_trigger(Button::new("More")).child(Button::new("One"));
    for window in [card(menu), card(popover)] {
        run(
            window,
            vec![
                step(10, tab),
                step(CARD_MS + 10, |app| {
                    tab_until(app, "More");
                    key(app, KeyCode::Enter);
                    assert!(is_open(app, "More"), "open");
                }),
                step(10, |app| {
                    key(app, KeyCode::Escape);
                    assert!(!is_open(app, "More"), "first");
                    assert!(is_open(app, "Save"), "the card stays");
                    assert_eq!(focused(app), Some(button(app, "More")));
                    key(app, KeyCode::Escape);
                    assert!(!is_open(app, "Save"), "then the card");
                    assert_eq!(focused(app), Some(button(app, "Save")));
                }),
            ],
        );
    }
}

#[test]
fn escape_closes_a_menu_bar_menu_before_the_card_around_it() {
    let bar = Menubar::new("Bar").menu(MenubarMenu::new("File").item("Open"));
    escape_in_card(
        card(bar),
        |app| custom(app, "menubar"),
        |app| {
            key(app, KeyCode::Enter);
            assert!(app.menubars.is_open(focused(app)), "the menu is open");
        },
        vec![|app| !app.menubars.is_open(focused(app))],
    );
}

/// A card that a press holds open, with a field, far from a tooltip.
fn pinned_window() -> Window {
    Window::new()
        .child(Tooltip::description(
            Button::new("Aside").on_press(|| {}),
            "Aside",
        ))
        .child(View::new().class("h-20"))
        .child(
            HoverCard::with_trigger(Button::new("Save"))
                .open_on_press(true)
                .child(TextField::new("note")),
        )
        .child(View::new().class("h-64"))
}

#[test]
fn a_tooltip_leaves_a_pinned_card_and_the_focus_in_it() {
    run(
        pinned_window(),
        vec![
            step(10, |app| {
                click(app, "Save");
                assert!(is_open(app, "Save"), "pinned by the press");
                assert_eq!(focused(app), Some(field(app).0));
                over(app, "Aside");
            }),
            step(DESCRIPTION_MS + 10, |app| {
                assert!(is_open(app, "Aside"), "the tooltip opens");
                assert!(is_open(app, "Save"), "the pinned card stays");
                assert_eq!(focused(app), Some(field(app).0));
                key(app, KeyCode::Escape);
                assert!(!is_open(app, "Aside"), "the tooltip first");
                assert!(is_open(app, "Save"));
                assert_eq!(focused(app), Some(field(app).0));
                key(app, KeyCode::Escape);
                assert!(!is_open(app, "Save"), "then the card");
            }),
        ],
    );
}

/// What happens to the trigger of a visible tooltip.
#[derive(Clone, Copy, Debug)]
enum Gone {
    Hidden,
    Removed,
    Disabled,
}

fn take_away(tree: &mut AppTree, trigger: NodeId, gone: Gone) {
    match gone {
        Gone::Hidden => {
            tree.set_class(trigger, "hidden").expect("a class");
        }
        Gone::Removed => {
            tree.remove_node(trigger);
        }
        Gone::Disabled => {
            tree.set_button_state(trigger, "Tip", true);
        }
    }
}

/// Open the preview of `trigger`, as a delay that ends does.
fn show(app: &mut WgpuApp, trigger: NodeId) {
    let viewport = app.overlay_bounds();
    change(app, |tree| {
        overlay::update_preview(tree, trigger, true, true, Duration::ZERO, viewport);
    });
}

fn change(app: &mut WgpuApp, change: impl FnOnce(&mut AppTree)) {
    change(app.core().expect("core").borrow_mut().tree_mut());
    app.rebuild_scene_from_tree();
}

#[test]
fn a_preview_that_a_view_takes_away_leaves_a_held_key_or_button() {
    for gone in [Gone::Hidden, Gone::Removed, Gone::Disabled] {
        for mouse_held in [false, true] {
            let presses = Rc::new(Cell::new(0));
            let (count, pressed) = (Rc::clone(&presses), Rc::clone(&presses));
            let window = Window::new()
                .child(Tooltip::description(
                    Button::new("Tip").on_press(|| {}),
                    "A tip",
                ))
                .child(View::new().class("h-64"))
                .child(Button::new("Act").on_press(move || count.set(count.get() + 1)));
            let space = PhysicalKey::Code(KeyCode::Space);
            run(
                window,
                vec![
                    step(10, move |app| {
                        if !mouse_held {
                            over(app, "Tip");
                        }
                    }),
                    step(DESCRIPTION_MS + 10, move |app| {
                        let trigger = button(app, "Tip");
                        if mouse_held {
                            // A press closes a preview that it lands outside
                            // of, and none starts while it is held: show this
                            // one as its timer would.
                            let at = frame(app, button(app, "Act")).center();
                            move_to(app, at);
                            mouse(app, ElementState::Pressed);
                            show(app, trigger);
                        } else {
                            tab_until(app, "Act");
                            app.route_activation_key(space, true, false, false);
                        }
                        assert!(is_open(app, "Tip"), "{gone:?}, mouse {mouse_held}: up");
                        change(app, |tree| take_away(tree, trigger, gone));
                    }),
                    step(10, move |app| {
                        if mouse_held {
                            let act = frame(app, button(app, "Act")).center();
                            move_to(app, act);
                            mouse(app, ElementState::Released);
                        } else {
                            app.route_activation_key(space, false, false, false);
                        }
                        assert_eq!(pressed.get(), 1, "{gone:?}, mouse {mouse_held}");
                    }),
                ],
            );
        }
    }
}

#[test]
fn a_popover_that_goes_with_the_focus_still_cancels_a_held_button() {
    let presses = Rc::new(Cell::new(0));
    let (count, pressed) = (Rc::clone(&presses), Rc::clone(&presses));
    let window = Window::new().child(
        Popover::with_trigger(Button::new("Open"))
            .child(Button::new("Act").on_press(move || count.set(count.get() + 1))),
    );
    let space = PhysicalKey::Code(KeyCode::Space);
    run(
        window,
        vec![
            step(10, |app| click(app, "Open")),
            step(10, move |app| {
                tab_until(app, "Act");
                app.route_activation_key(space, true, false, false);
                assert!(app.key_pressed_button.is_some());
                let trigger = button(app, "Open");
                change(app, |tree| {
                    tree.set_class(trigger, "hidden").expect("a class");
                });
                assert!(app.key_pressed_button.is_none(), "cancelled");
            }),
            step(10, move |app| {
                app.route_activation_key(space, false, false, false);
                assert_eq!(pressed.get(), 0);
            }),
        ],
    );
}

#[test]
fn a_card_around_a_pinned_card_waits_for_it_and_then_closes() {
    let inner = HoverCard::with_trigger(Button::new("Inner"))
        .open_on_press(true)
        .content("Deep");
    run(
        card(inner),
        vec![
            step(10, tab),
            step(CARD_MS + 10, |app| {
                assert!(is_open(app, "Save"));
                click(app, "Inner");
                assert!(is_open(app, "Inner"), "pinned by the press");
                // Both the pointer and the focus leave the two cards.
                let other = button(app, "Other");
                app.set_focused_node(Some(other));
                move_to(app, Point::new(590.0, 590.0));
            }),
            step(5_000, |app| {
                assert!(is_open(app, "Save"), "it holds the pinned card");
                assert!(is_open(app, "Inner"));
                assert_eq!(waiting(app), None, "no wake while it is held");
                key(app, KeyCode::Escape);
                assert!(!is_open(app, "Inner"), "the pinned card first");
                assert!(is_open(app, "Save"));
                // The focus goes back to the pinned card's trigger, which is
                // inside the outer card, so it moves out once more.
                assert_eq!(focused(app), Some(button(app, "Inner")));
                let other = button(app, "Other");
                app.set_focused_node(Some(other));
            }),
            // No further input.
            step(5_000, |app| {
                assert!(!is_open(app, "Save"), "then the card around it");
                assert_eq!(waiting(app), None);
            }),
        ],
    );
}

/// Run the handler of the button `label` without moving the focus to it, as a
/// change that comes from elsewhere. The view runs before the next step.
fn change_from_elsewhere(app: &mut WgpuApp, label: &str) {
    let id = button(app, label);
    let core = app.core().expect("core").borrow();
    let NodeKind::Button(props) = &core.tree().get(id).expect("live").kind else {
        panic!("a button");
    };
    let action = props.on_press.expect("a handler");
    drop(core);
    app.fire_action_id(action);
}

#[test]
fn an_open_combobox_stays_while_a_view_runs_again_for_new_state() {
    let window = Window::new().view(|cx| {
        let runs = cx.state(|| 0);
        let beside = cx.state(|| 0);
        View::new()
            .child(
                Combobox::new("Framework")
                    .placeholder(format!("Pick {}", runs.get()))
                    .item("Astro")
                    .item("Ember"),
            )
            .child(Button::new("Next").on_press(move || runs.update(|runs| *runs += 1)))
            .child(Button::new("Beside").on_press(move || beside.update(|n| *n += 1)))
            .child(Text::new(format!("beside {}", beside.get())))
    });
    let editor = Rc::new(Cell::new(None));
    let noted = Rc::clone(&editor);
    let check = move |app: &mut WgpuApp, placeholder: &str| {
        app.rebuild_scene_from_tree();
        let id = editor.get().expect("noted");
        assert_eq!(focused(app), Some(id));
        let core = app.core().expect("core").borrow();
        assert_eq!(core.tree().focused_text_field(), Some(id));
        let (_, state) = crate::app::combobox::owner(core.tree(), id).expect("its editor");
        assert_eq!(state.placeholder, placeholder);
        assert_eq!(state.model.query(), "Ast");
        assert!(state.model.is_open());
        assert!(app.comboboxes.painted_list().is_some());
    };
    let (again, last) = (check.clone(), check.clone());
    let shown = |app: &WgpuApp, text: &str| {
        find(
            app,
            |kind| matches!(kind, NodeKind::Text(node) if node.content == text),
        );
    };
    run(
        window,
        vec![
            step(10, move |app| {
                tab(app);
                let key = PhysicalKey::Code(KeyCode::KeyA);
                assert!(app.apply_focused_text_field_key(key, Some("Ast")));
                app.rebuild_scene_from_tree();
                noted.set(focused(app));
                change_from_elsewhere(app, "Next");
            }),
            step(10, move |app| {
                check(app, "Pick 1");
                change_from_elsewhere(app, "Next");
            }),
            step(10, move |app| {
                again(app, "Pick 2");
                change_from_elsewhere(app, "Beside");
            }),
            step(10, move |app| {
                last(app, "Pick 2");
                shown(app, "beside 1");
                assert!(app.apply_escape_press());
                app.rebuild_scene_from_tree();
                assert!(app.comboboxes.painted_list().is_none());
            }),
        ],
    );
}
