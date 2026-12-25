use super::*;
use crate::platform::{KeyCode, PhysicalKey};
use crate::WgpuRendererRegistry;
use mikui_core::components::{
    Button, ContextMenu, Drawer, DropdownMenu, MenuEntry, Menubar, MenubarMenu, MenubarPanel,
    Mikui, ScrollArea, Select, SelectOption, Text, ToastViewport, Tooltip,
};
use mikui_core::headless::toast::ToastVariant;
use mikui_native::appkit::accessibility_tree_is_publishable;
use std::cell::Cell;
use AccessibilityAction::{Focus, Press};

type App = Rc<RefCell<WgpuApp>>;

fn app(overlay: impl mikui_core::components::Component + 'static) -> App {
    Rc::new(RefCell::new(WgpuApp::with_app_tree(
        Mikui::new().child(overlay),
        WgpuRendererRegistry::with_defaults(),
    )))
}

fn frame(app: &App, previous: Option<&Plan>, change: impl FnOnce()) -> Plan {
    let (_, walk) = WgpuApp::update_owner_frame(app, || {}, change);
    let plan = plan(&app.borrow(), previous.map(|p| &p.published), walk.unwrap()).unwrap();
    assert!(accessibility_tree_is_publishable(&plan.nodes, &plan.values));
    plan
}

fn first(app: &App) -> Plan {
    frame(app, None, || {
        app.borrow_mut().set_surface_size(600, 500, 1.0)
    })
}

fn find<'a>(plan: &'a Plan, name: &str) -> Option<&'a AccessibilityNode> {
    // A popup shares its trigger's name; take the element that can be used.
    plan.nodes
        .iter()
        .find(|n| n.name.as_deref() == Some(name) && !matches!(n.role, AccessibilityRole::Group))
}

fn named<'a>(plan: &'a Plan, name: &str) -> &'a AccessibilityNode {
    find(plan, name).unwrap_or_else(|| panic!("missing {name} in {:?}", plan.nodes))
}

fn run(app: &App, previous: &Plan, id: u64, action: AccessibilityAction) -> Plan {
    let request = previous.published.resolve_action(&app.borrow(), id, action);
    assert!(request.is_some(), "the request resolves");
    frame(app, Some(previous), || {
        assert!(dispatch_action(app, request));
    })
}

fn refused(app: &App, plan: &Plan, id: u64) {
    for action in [Focus, Press] {
        assert!(plan
            .published
            .resolve_action(&app.borrow(), id, action)
            .is_none());
    }
}

fn counter() -> (Rc<Cell<u32>>, impl Fn() + Clone) {
    let count = Rc::new(Cell::new(0));
    let capture = count.clone();
    (count, move || capture.set(capture.get() + 1))
}

#[test]
fn dropdown_rows_take_focus_and_press_once() {
    let (count, select) = counter();
    let app = app(DropdownMenu::new(Button::new("Menu")).entries([
        MenuEntry::new("Copy").on_select(select),
        MenuEntry::new("Unavailable").disabled(true),
        MenuEntry::new("Ticked").checkbox(true),
        MenuEntry::new("More").submenu([MenuEntry::new("Nested")]),
    ]));
    let closed = first(&app);
    let trigger = named(&closed, "Menu").id;
    assert_eq!(
        named(&closed, "Menu").role,
        AccessibilityRole::Disclosure { expanded: false }
    );
    let open = run(&app, &closed, trigger, Press);
    assert_eq!(named(&open, "Menu").id, trigger);
    let copy = named(&open, "Copy").id;
    assert_eq!(open.focus, Some(copy));
    assert_eq!(
        open.values.get(&named(&open, "Ticked").id),
        Some(&AccessibilityValue::MenuItem {
            checked: Some(true)
        })
    );
    refused(&app, &open, named(&open, "Unavailable").id);

    let ticked = named(&open, "Ticked").id;
    let moved = run(&app, &open, ticked, Focus);
    assert_eq!(moved.focus, Some(ticked));
    assert_eq!(count.get(), 0);
    assert_eq!(named(&moved, "Copy").id, copy, "ids hold across frames");

    let after = run(&app, &moved, copy, Press);
    assert_eq!(count.get(), 1);
    assert!(find(&after, "Copy").is_none());
    refused(&app, &after, copy);
    assert!(moved
        .published
        .resolve_action(&app.borrow(), copy, Press)
        .is_none());
    let reopened = run(&app, &after, trigger, Press);
    assert_ne!(named(&reopened, "Copy").id, copy, "ids are not reused");
    assert_eq!(count.get(), 1);
}

#[test]
fn submenu_and_menubar_panel_rows_press_once() {
    let (count, select) = counter();
    let app = app(Menubar::new("Commands").dropdown(
        MenubarPanel::new("File").entries([
            MenuEntry::new("More").submenu([MenuEntry::new("Nested").on_select(select)])
        ]),
    ));
    let closed = first(&app);
    let open = run(&app, &closed, named(&closed, "File").id, Press);
    let nested = run(&app, &open, named(&open, "More").id, Press);
    assert_eq!(
        named(&nested, "More").role,
        AccessibilityRole::Disclosure { expanded: true }
    );
    let item = named(&nested, "Nested").id;
    let after = run(&app, &nested, item, Press);
    assert_eq!(count.get(), 1);
    refused(&app, &after, item);
}

#[test]
fn context_menu_rows_take_focus_and_press_once() {
    let (count, select) = counter();
    let app = app(ContextMenu::new("Target")
        .item("Copy")
        .item_disabled("Unavailable")
        .item("Paste")
        .on_select(move |_| select()));
    let closed = first(&app);
    let open = frame(&app, Some(&closed), || {
        let mut app = app.borrow_mut();
        let point = app.hit_test_entries()[0].rect.center();
        assert!(app.handle_secondary_press(point));
    });
    refused(&app, &open, named(&open, "Unavailable").id);
    let paste = named(&open, "Paste").id;
    let moved = run(&app, &open, paste, Focus);
    assert_eq!(moved.focus, Some(paste));
    assert_eq!(count.get(), 0);
    let after = run(&app, &moved, paste, Press);
    assert_eq!(count.get(), 1);
    assert!(find(&after, "Paste").is_none());
    refused(&app, &after, paste);
}

#[test]
fn select_options_take_focus_and_choose_once() {
    let (count, changed) = counter();
    let app = app(Select::native("Fruit")
        .item(SelectOption::new("a", "Apple"))
        .item(SelectOption::new("p", "Plum"))
        .disabled_group("Gone", [SelectOption::new("m", "Mango")])
        .on_change(move |_| changed()));
    let closed = first(&app);
    let trigger = named(&closed, "Fruit").id;
    let selected = |plan: &Plan| match plan.values.get(&trigger) {
        Some(AccessibilityValue::PopUpButton { selected }) => selected.clone(),
        other => panic!("not a pop-up button: {other:?}"),
    };
    assert_eq!(selected(&closed), "Apple");
    let open = run(&app, &closed, trigger, Press);
    refused(&app, &open, named(&open, "Mango").id);
    let plum = named(&open, "Plum").id;
    let moved = run(&app, &open, plum, Focus);
    assert_eq!(moved.focus, Some(plum));
    assert_eq!(count.get(), 0);
    let after = run(&app, &moved, plum, Press);
    assert_eq!(count.get(), 1);
    assert_eq!(selected(&after), "Plum");
    assert!(find(&after, "Plum").is_none());
    refused(&app, &after, plum);
}

#[test]
fn a_tooltip_is_help_on_its_control_and_cannot_be_pressed() {
    let app = app(Tooltip::new("Saves it").trigger(Button::new("Save").on_press(|| {})));
    let closed = first(&app);
    assert_eq!(named(&closed, "Save").help, None);
    let open = frame(&app, Some(&closed), || {
        let mut app = app.borrow_mut();
        app.route_overlay_key(PhysicalKey::Code(KeyCode::Tab), false, false, false);
        assert!(app.apply_tab_press(false));
    });
    assert_eq!(named(&open, "Save").help.as_deref(), Some("Saves it"));
    let tip = named(&open, "Saves it");
    assert_eq!(open.values.get(&tip.id), Some(&AccessibilityValue::HelpTag));
    refused(&app, &open, tip.id);
}

/// `overlay` two lines down a scroll area.
fn in_scroll_area(overlay: impl mikui_core::components::Component + 'static) -> (App, Plan) {
    let mut area = ScrollArea::new()
        .class("h-48")
        .child(Text::new("Line 0"))
        .child(Text::new("Line 1"))
        .child(overlay);
    for index in 0..12 {
        area = area.child(Text::new(format!("More {index}")));
    }
    let app = app(area);
    let plan = first(&app);
    (app, plan)
}

/// The published bounds of everything named `name`, `[x, y, width, height]`.
fn bounds_of(plan: &Plan, name: &str) -> Vec<[f64; 4]> {
    plan.nodes
        .iter()
        .filter(|node| node.name.as_deref() == Some(name))
        .map(|node| node.bounds)
        .collect()
}

#[test]
fn clipped_triggers_are_published_where_they_are_painted_or_not_at_all() {
    type Case = (fn() -> (App, Plan), &'static [&'static str]);
    let cases: [Case; 5] = [
        (
            || {
                in_scroll_area(
                    DropdownMenu::new(Button::new("Menu")).entries([MenuEntry::new("Copy")]),
                )
            },
            &["Menu"],
        ),
        (
            || in_scroll_area(Select::native("Fruit").item(SelectOption::new("a", "Apple"))),
            &["Fruit"],
        ),
        (
            || in_scroll_area(ContextMenu::new("Target").item("Copy")),
            &["Target"],
        ),
        (
            || {
                in_scroll_area(
                    Menubar::new("Commands")
                        .dropdown(MenubarPanel::new("File").entries([MenuEntry::new("Copy")])),
                )
            },
            &["Commands", "File"],
        ),
        (
            || in_scroll_area(Menubar::new("Commands").menu(MenubarMenu::new("File").item("Copy"))),
            &["Commands", "File"],
        ),
    ];
    for (build, names) in cases {
        for name in names {
            let (app, visible) = build();
            let [whole] = bounds_of(&visible, name)[..] else {
                panic!("{name} once in {:?}", visible.nodes);
            };
            let [_, y, _, height] = whole;
            let scroll_by = |plan: &Plan, by: f64| {
                let area = app.borrow().scroll_area_ids()[0];
                frame(&app, Some(plan), || {
                    assert!(app.borrow_mut().scroll_area_by(area, by as f32));
                })
            };
            let half = scroll_by(&visible, y + height / 2.);
            let [[_, top, _, shown]] = bounds_of(&half, name)[..] else {
                panic!("{name}, half scrolled out: {:?}", half.nodes);
            };
            assert!(
                // The scroll area clips inside its 1px border.
                (top - 1.).abs() < 0.5 && (shown - (height / 2. - 1.)).abs() < 0.5,
                "{name}: {top} {shown} of {whole:?}"
            );
            let out = scroll_by(&half, height);
            {
                // Clipped or not, the tree numbers what the keyboard does.
                let app = app.borrow();
                let core = app.core().unwrap().borrow();
                let access = overlay_accessibility::tree(&app, core.tree(), &out.published.walk);
                let mut order: Vec<_> = access
                    .targets()
                    .filter_map(|(target, node)| Some((node.focus_order?, target.owner())))
                    .collect();
                order.sort_by_key(|&(rank, _)| rank);
                let order: Vec<_> = order.into_iter().map(|(_, id)| id).collect();
                assert_eq!(order, app.focus_order(), "{name}");
            }
            assert!(
                bounds_of(&out, name).is_empty(),
                "{name}, scrolled out: {:?}",
                bounds_of(&out, name)
            );
        }
    }
}

#[test]
fn a_focus_request_moves_the_menubar_stop_to_an_inactive_trigger() {
    let app = app(Menubar::new("Commands")
        .dropdown(MenubarPanel::new("File").entries([MenuEntry::new("New")]))
        .dropdown(MenubarPanel::new("Edit").entries([MenuEntry::new("Undo")]))
        .dropdown(MenubarPanel::new("Off").disabled(true)));
    // The tree numbers what the keyboard does.
    let keyboard_order = |plan: &Plan| {
        let app = app.borrow();
        let core = app.core().unwrap().borrow();
        let access = overlay_accessibility::tree(&app, core.tree(), &plan.published.walk);
        let mut order: Vec<_> = access
            .targets()
            .filter_map(|(target, node)| Some((node.focus_order?, target.owner())))
            .collect();
        order.sort_by_key(|&(rank, _)| rank);
        let order: Vec<_> = order.into_iter().map(|(_, id)| id).collect();
        assert_eq!(order, app.focus_order());
        order
    };
    let closed = first(&app);
    let [file, edit, off] = ["File", "Edit", "Off"].map(|name| named(&closed, name).id);
    let first_stop = keyboard_order(&closed);
    assert_eq!(first_stop.len(), 1);
    assert!(named(&closed, "Edit").focusable);
    assert!(!named(&closed, "Off").focusable);
    refused(&app, &closed, off);

    let moved = run(&app, &closed, edit, Focus);
    assert_eq!(moved.focus, Some(edit));
    let stop = keyboard_order(&moved);
    assert_eq!(stop.len(), 1);
    assert_ne!(stop, first_stop);
    assert!(find(&moved, "Undo").is_none(), "nothing opens");
    assert!(find(&moved, "New").is_none());

    // With a menu open the request switches menus, as the arrow keys do.
    let open = run(&app, &moved, file, Press);
    assert!(find(&open, "New").is_some());
    let switched = run(&app, &open, edit, Focus);
    assert_eq!(switched.focus, Some(edit));
    assert!(find(&switched, "Undo").is_some());
    assert!(find(&switched, "New").is_none());
    keyboard_order(&switched);
}

#[test]
fn a_submenu_hangs_from_the_item_that_opens_it() {
    let entries = || [MenuEntry::new("More").submenu([MenuEntry::new("Nested")])];
    let parent_of = |plan: &Plan, child: &AccessibilityNode| {
        let parent = child.parent.expect("a parent");
        plan.nodes.iter().find(|n| n.id == parent).unwrap().clone()
    };
    let is_menu = |plan: &Plan, node: &AccessibilityNode| {
        plan.values.get(&node.id) == Some(&AccessibilityValue::Menu)
    };
    for bar in [false, true] {
        let app = if bar {
            app(Menubar::new("Commands").dropdown(MenubarPanel::new("File").entries(entries())))
        } else {
            app(DropdownMenu::new(Button::new("File")).entries(entries()))
        };
        let closed = first(&app);
        let open = run(&app, &closed, named(&closed, "File").id, Press);
        let nested = run(&app, &open, named(&open, "More").id, Press);
        let submenu = parent_of(&nested, named(&nested, "Nested"));
        assert!(is_menu(&nested, &submenu), "{bar}");
        assert_eq!(parent_of(&nested, &submenu).id, named(&nested, "More").id);
        // A bar's trigger is a menu item too. A button is not one.
        let menu = parent_of(&nested, named(&nested, "More"));
        assert!(is_menu(&nested, &menu));
        let above = parent_of(&nested, &menu);
        assert_eq!(above.id == named(&nested, "File").id, bar, "{above:?}");
    }
    // The popup of a bar that the host paints hangs from its trigger.
    let app = app(Menubar::new("Commands").menu(MenubarMenu::new("File").item("Copy")));
    let closed = first(&app);
    let open = run(&app, &closed, named(&closed, "File").id, Press);
    let menu = parent_of(&open, named(&open, "Copy"));
    assert!(is_menu(&open, &menu));
    assert_eq!(parent_of(&open, &menu).id, named(&open, "File").id);
}

#[test]
fn visible_disabled_triggers_stay_published() {
    let select = app(Select::native("Fruit")
        .item(SelectOption::new("a", "Apple"))
        .disabled(true));
    assert!(!named(&first(&select), "Fruit").enabled);
    let context = app(ContextMenu::new("Target").item("Copy").disabled(true));
    let plan = first(&context);
    assert!(
        plan.nodes
            .iter()
            .any(|n| n.name.as_deref() == Some("Target")),
        "{:?}",
        plan.nodes
    );
}

/// No frame is computed under a rotation; what has a hit region stays, and a
/// bar stays around its triggers.
#[test]
fn a_menubar_without_frames_still_holds_its_triggers() {
    let app = app(mikui_core::components::View::new().child(
        Menubar::new("Commands")
            .dropdown(MenubarPanel::new("File").entries([MenuEntry::new("Copy")])),
    ));
    let core = app.borrow().core().unwrap().clone();
    let view = {
        let core = core.borrow();
        let tree = core.tree();
        tree.get(tree.root()).unwrap().children[0]
    };
    assert!(core.borrow_mut().tree_mut().set_rotation(view, 0.02));
    let plan = first(&app);
    let file = named(&plan, "File");
    let parent = file.parent.expect("a bar around the trigger");
    let bar = plan.nodes.iter().find(|n| n.id == parent).unwrap();
    assert_eq!(bar.name.as_deref(), Some("Commands"));
}

fn combobox_key(app: &App, previous: &Plan, code: KeyCode) -> Plan {
    frame(app, Some(previous), || {
        assert!(app
            .borrow_mut()
            .combobox_key(PhysicalKey::Code(code), false, false));
    })
}

fn value_of(plan: &Plan, name: &str) -> AccessibilityValue {
    plan.values[&named(plan, name).id].clone()
}

#[test]
fn combobox_options_take_focus_and_choose_once() {
    let (count, changed) = counter();
    let app = app(mikui_core::components::Combobox::new("Fruit")
        .item("Apple")
        .item_disabled("Quince")
        .item("Plum")
        .on_select(move |_| changed()));
    let closed = first(&app);
    let editor = named(&closed, "Fruit").id;
    assert_eq!(
        named(&closed, "Fruit").role,
        AccessibilityRole::Disclosure { expanded: false }
    );
    assert_eq!(
        value_of(&closed, "Fruit"),
        AccessibilityValue::ComboboxText(String::new())
    );
    let focused = run(&app, &closed, editor, Focus);
    let open = combobox_key(&app, &focused, KeyCode::ArrowDown);
    assert_eq!(named(&open, "Fruit").id, editor);
    assert_eq!(
        named(&open, "Fruit").role,
        AccessibilityRole::Disclosure { expanded: true }
    );
    assert_eq!(open.focus, Some(editor), "the editor stays the focus stop");
    assert!(open
        .values
        .values()
        .any(|value| *value == AccessibilityValue::ListBox));
    assert_eq!(
        value_of(&open, "Plum"),
        AccessibilityValue::ListOption { selected: false }
    );
    assert_eq!(named(&open, "Plum").help, None);
    assert!(!named(&open, "Quince").enabled);
    refused(&app, &open, named(&open, "Quince").id);
    let plum = named(&open, "Plum").id;
    let moved = run(&app, &open, plum, Focus);
    assert_eq!(moved.focus, Some(editor));
    assert_eq!(named(&moved, "Plum").id, plum, "ids hold across frames");
    assert_eq!(count.get(), 0);
    assert!(named(&moved, "Fruit")
        .help
        .as_deref()
        .is_some_and(|help| help.contains("Plum")));
    let after = run(&app, &moved, plum, Press);
    assert_eq!(count.get(), 1);
    assert_eq!(
        value_of(&after, "Fruit"),
        AccessibilityValue::ComboboxText("Plum".into())
    );
    assert!(find(&after, "Apple").is_none());
    refused(&app, &after, plum);
    assert!(moved
        .published
        .resolve_action(&app.borrow(), plum, Press)
        .is_none());
    assert_eq!(count.get(), 1);
    let reopened = combobox_key(&app, &after, KeyCode::ArrowDown);
    assert_ne!(named(&reopened, "Plum").id, plum, "ids are not reused");
}

/// An input method owns the text until it commits: a press from outside must
/// not choose from the results of the old text.
#[test]
fn a_combobox_option_is_not_chosen_during_a_composition() {
    let (count, changed) = counter();
    let app = app(mikui_core::components::Combobox::new("Fruit")
        .item("Apple")
        .item("Plum")
        .on_select(move |_| changed()));
    let closed = first(&app);
    let editor = named(&closed, "Fruit").id;
    let focused = run(&app, &closed, editor, Focus);
    let open = combobox_key(&app, &focused, KeyCode::ArrowDown);
    let node = app.borrow().comboboxes.painted_list().unwrap().0;
    app.borrow_mut().preedit = Some(crate::app::TextFieldPreedit {
        node,
        revision: 0,
        state: crate::text_edit::TextEditState::new("x"),
        show_caret: true,
        visible: true,
    });
    for action in [Press, Focus] {
        let plum = named(&open, "Plum").id;
        let request = open.published.resolve_action(&app.borrow(), plum, action);
        assert!(!dispatch_action(&app, request), "{action:?}");
    }
    assert_eq!(count.get(), 0);
    app.borrow_mut().preedit = None;
    run(&app, &open, named(&open, "Plum").id, Press);
    assert_eq!(count.get(), 1);
}

#[test]
fn a_list_without_a_usable_option_is_no_focus_stop_beside_its_editor() {
    let app = app(mikui_core::components::Combobox::new("Fruit").item_disabled("Apple"));
    let closed = first(&app);
    let editor = named(&closed, "Fruit").id;
    let focused = run(&app, &closed, editor, Focus);
    let open = combobox_key(&app, &focused, KeyCode::ArrowDown);
    assert_eq!(open.focus, Some(editor));
    let (&list, _) = open
        .values
        .iter()
        .find(|(_, value)| **value == AccessibilityValue::ListBox)
        .expect("a list");
    let list = open.nodes.iter().find(|node| node.id == list).unwrap();
    assert!(!list.focusable);
    refused(&app, &open, list.id);
}

/// The row above the highlight is one step away, not a turn through the list.
#[test]
fn focusing_an_option_takes_one_step_from_anywhere() {
    let app = app((0..200).fold(
        mikui_core::components::Combobox::new("Fruit"),
        |combo, index| combo.item(format!("Row {index}")),
    ));
    let closed = first(&app);
    let editor = named(&closed, "Fruit").id;
    let focused = run(&app, &closed, editor, Focus);
    let open = combobox_key(&app, &focused, KeyCode::ArrowDown);
    let revision = || {
        let app = app.borrow();
        let core = app.core().unwrap().borrow();
        let tree = core.tree();
        tree.subtree_revision(tree.root()).unwrap()
    };
    let steps = |plan: &Plan, name: &str| {
        let request = plan
            .published
            .resolve_action(&app.borrow(), named(plan, name).id, Focus);
        let before = revision();
        assert!(dispatch_action(&app, request));
        let after = revision();
        (frame(&app, Some(plan), || {}), after - before)
    };
    let (second, down) = steps(&open, "Row 1");
    let (first, up) = steps(&second, "Row 0");
    assert!(down > 0);
    assert_eq!(up, down);
    assert!(named(&first, "Fruit")
        .help
        .as_deref()
        .unwrap()
        .contains("Row 0"));
    let (far, jump) = steps(&first, "Row 4");
    assert_eq!(jump, down);
    assert!(named(&far, "Fruit")
        .help
        .as_deref()
        .unwrap()
        .contains("Row 4"));
}

fn first_child(app: &App) -> NodeId {
    let app = app.borrow();
    let core = app.core().unwrap().borrow();
    let tree = core.tree();
    tree.get(tree.root()).unwrap().children[0]
}

fn push(app: &App, previous: &Plan, message: &str) -> Plan {
    let mount = first_child(app);
    frame(app, Some(previous), || {
        app.borrow_mut()
            .push_toast(mount, ToastVariant::Destructive, message, None)
            .expect("a toast");
    })
}

fn every<'a>(plan: &'a Plan, name: &str) -> Vec<&'a AccessibilityNode> {
    plan.nodes
        .iter()
        .filter(|node| node.name.as_deref() == Some(name))
        .collect()
}

#[test]
fn toast_buttons_press_once_and_a_gone_toast_is_refused() {
    let app = app(ToastViewport::default());
    let closed = first(&app);
    let shown = push(&app, &closed, "Failed");
    let toast = named_any(&shown, "Failed").id;
    assert_eq!(named_any(&shown, "Failed").role, AccessibilityRole::Group);
    assert_eq!(shown.focus, None);
    for button in ["Mark read", "Minimise", "Dismiss"] {
        let button = named(&shown, button);
        assert_eq!(button.role, AccessibilityRole::Button);
        assert_eq!(button.parent, Some(toast));
        assert!(!button.focusable && button.enabled);
        assert!(shown
            .published
            .resolve_action(&app.borrow(), button.id, Focus)
            .is_none());
    }
    let mark = named(&shown, "Mark read").id;
    let read = run(&app, &shown, mark, Press);
    assert!(find(&read, "Mark read").is_none(), "read once");
    refused(&app, &read, mark);
    let minimise = named(&read, "Minimise").id;
    let minimised = run(&app, &read, minimise, Press);
    assert!(find(&minimised, "Restore").is_some());
    assert_eq!(named_any(&minimised, "Failed").id, toast);
    let dismiss = named(&minimised, "Dismiss").id;
    let gone = run(&app, &minimised, dismiss, Press);
    assert!(every(&gone, "Failed").is_empty());
    refused(&app, &gone, dismiss);
    assert!(minimised
        .published
        .resolve_action(&app.borrow(), dismiss, Press)
        .is_none());

    let again = {
        let mount = first_child(&app);
        frame(&app, Some(&gone), || {
            let lasts = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
            app.borrow_mut()
                .push_toast(mount, ToastVariant::Info, "Brief", lasts)
                .expect("a toast");
        })
    };
    assert_ne!(named(&again, "Dismiss").id, dismiss, "ids are not reused");
    let stale = named(&again, "Dismiss").id;
    let request = again.published.resolve_action(&app.borrow(), stale, Press);
    assert!(request.is_some());
    let later = std::time::Instant::now() + std::time::Duration::from_secs(3600);
    app.borrow_mut().refresh_toasts(later);
    assert!(!dispatch_action(&app, request), "the toast has expired");
}

#[test]
fn a_hover_card_is_a_group_of_its_trigger_that_cannot_be_pressed() {
    let app = app(mikui_core::components::HoverCard::new("Profile").content("Card body"));
    let closed = first(&app);
    let trigger = named(&closed, "Profile").id;
    assert_eq!(
        named(&closed, "Profile").role,
        AccessibilityRole::Disclosure { expanded: false }
    );
    assert!(find(&closed, "Card body").is_none());
    assert!(closed
        .published
        .resolve_action(&app.borrow(), trigger, Press)
        .is_none());
    let open = run(&app, &closed, trigger, Focus);
    let open = frame(&app, Some(&open), || {
        let now = std::time::Instant::now();
        for seconds in [0, 2, 4] {
            let mut app = app.borrow_mut();
            app.update_hover_cards(now + std::time::Duration::from_secs(seconds));
            app.rebuild_scene_from_tree();
        }
    });
    assert_eq!(open.focus, Some(trigger));
    assert_eq!(
        named(&open, "Profile").role,
        AccessibilityRole::Disclosure { expanded: true }
    );
    let text = named(&open, "Card body");
    assert_eq!(text.role, AccessibilityRole::StaticText);
    let group = open
        .nodes
        .iter()
        .find(|node| Some(node.id) == text.parent)
        .expect("a group around the text");
    assert_eq!(group.role, AccessibilityRole::Group);
    refused(&app, &open, group.id);
    refused(&app, &open, text.id);
}

/// `find` passes over groups, which a toast is.
fn named_any<'a>(plan: &'a Plan, name: &str) -> &'a AccessibilityNode {
    every(plan, name)
        .first()
        .copied()
        .unwrap_or_else(|| panic!("missing {name} in {:?}", plan.nodes))
}

/// The frame that paints a Drawer at a new height is the one published: its
/// actions must work without another frame.
#[test]
fn drawer_actions_resolve_in_the_frame_that_changes_its_height() {
    let (count, pressed) = counter();
    let app = app(Drawer::new(Button::new("Open"), "Details")
        .child(mikui_core::components::View::new().class("h-64"))
        .close(Button::new("Done").on_press(pressed)));
    let closed = frame(&app, None, || {
        app.borrow_mut().set_surface_size(600, 300, 1.0)
    });
    let open = run(&app, &closed, named(&closed, "Open").id, Press);
    let height = || {
        let app = app.borrow();
        let core = app.core().unwrap().borrow();
        let panel = mikui_core::components::overlay::modal_panel(core.tree()).unwrap();
        let frame = app.layouts.iter().find(|frame| frame.node == panel);
        frame.unwrap().rect.size.height
    };
    let before = height();
    let resized = frame(&app, Some(&open), || {
        app.borrow_mut().set_surface_size(600, 500, 1.0)
    });
    assert!(height() > before);
    let done = named(&resized, "Done").id;
    for action in [Focus, Press] {
        let request = resized
            .published
            .resolve_action(&app.borrow(), done, action);
        assert!(request.is_some(), "{action:?}");
    }
    run(&app, &resized, done, Press);
    assert_eq!(count.get(), 1);
}
