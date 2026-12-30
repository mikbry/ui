use super::*;
use crate::platform::{KeyCode, PhysicalKey};
use crate::WgpuRendererRegistry;
use mikui_core::components::{
    Button, ContextMenu, Drawer, DropdownMenu, MenuEntry, Menubar, MenubarMenu, MenubarPanel,
    Mikui, ScrollArea, Select, SelectOption, Text, ToastViewport, Tooltip,
};
use mikui_core::headless::toast::ToastVariant;
use mikui_native::appkit::accessibility_tree_is_publishable;
use mikui_runtime::view_geometry::ElementAttributes;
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
    for node in &plan.nodes {
        assert!(plan.paint.contains_key(&node.id), "no paint rank: {node:?}");
    }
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
    assert!(
        request.is_some(),
        "the request resolves: {action:?} on {:?}",
        previous.nodes.iter().find(|node| node.id == id)
    );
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
    let compose = |text: &str| {
        let mut app = app.borrow_mut();
        app.ime_target = app.interaction.focused_node;
        app.apply_text_field_ime(crate::platform::Ime::Enabled);
        assert!(app.apply_text_field_ime(crate::platform::Ime::Preedit(text.into(), None)));
    };
    let resolve = |action| {
        let plum = named(&open, "Plum").id;
        let request = open.published.resolve_action(&app.borrow(), plum, action);
        assert!(request.is_some(), "{action:?}");
        request
    };
    // Resolved before the composition starts, dispatched during it.
    let saved = [(Press, resolve(Press)), (Focus, resolve(Focus))];
    compose("x");
    for (action, request) in saved {
        assert!(!dispatch_action(&app, request), "{action:?}");
    }
    assert_eq!(count.get(), 0);
    let composing = frame(&app, Some(&open), || {});
    let plum = named(&composing, "Plum");
    assert!(!plum.focusable && !plum.pressable, "{plum:?}");
    for action in [Press, Focus] {
        let plum = named(&open, "Plum").id;
        let request = open.published.resolve_action(&app.borrow(), plum, action);
        assert!(!dispatch_action(&app, request), "{action:?}");
    }
    assert_eq!(count.get(), 0);
    assert!(app
        .borrow_mut()
        .apply_text_field_ime(crate::platform::Ime::Disabled));
    let open = frame(&app, Some(&composing), || {});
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

// ---------------------------------------------------------------- panels

use mikui_core::components::{AlertDialog, Dialog, HoverCard, Popover, View};

/// The forms of panel made of nodes, with the panel's role and name.
const PANELS: [(&str, &str); 9] = [
    ("dialog", "Edit profile"),
    ("alert", "Delete it?"),
    ("sized alert", "Delete it?"),
    ("drawer", "Settings"),
    ("plain drawer", "Settings"),
    ("popover", "Details"),
    ("anchored popover", "Details"),
    ("preview", "Person"),
    ("navigation", "Learn"),
];

/// The trigger of each form, whose panel holds `button` run by `pressed`.
fn panel_app(
    form: &str,
    disabled: bool,
    pressed: impl Fn() + Clone + 'static,
) -> (App, &'static str) {
    let button = || {
        Button::new("Act")
            .on_press(pressed.clone())
            .disabled(disabled)
    };
    match form {
        "dialog" => (
            app(Dialog::new("Edit", "Edit profile")
                .description("Change it")
                .footer_button(button())),
            "Edit",
        ),
        "alert" | "sized alert" => {
            let mut alert = AlertDialog::new("Delete")
                .title("Delete it?")
                .description("This is final")
                .on_cancel(pressed.clone());
            if form == "sized alert" {
                alert = alert.size(mikui_core::components::AlertDialogSize::Default);
            }
            (app(alert), "Delete")
        }
        "drawer" | "plain drawer" => (
            app(Drawer::new(Button::new("Open"), "Settings")
                .modal(form == "drawer")
                .child(button())),
            "Open",
        ),
        "popover" => (app(Popover::new("Info", "Details").child(button())), "Info"),
        "anchored popover" => (
            app(Popover::with_trigger(Button::new("Info"))
                .title("Details")
                .child(button())),
            "Info",
        ),
        "preview" => (
            app(HoverCard::with_trigger(Button::new("Profile"))
                .heading("Person")
                .content("Card body")
                .child(button())
                .open_delay(std::time::Duration::ZERO)
                .open_on_press(true)),
            "Profile",
        ),
        "navigation" => (
            app(mikui_core::components::NavigationMenu::new("Main").group(
                mikui_core::components::NavigationMenuGroup::new("Learn").links([
                    mikui_core::components::NavigationMenuLink::new("Documentation", "/docs")
                        .current(true),
                    mikui_core::components::NavigationMenuLink::new("Examples", "/examples"),
                ]),
            )),
            "Learn",
        ),
        other => unreachable!("{other}"),
    }
}

fn panel_value(form: &str) -> Option<AccessibilityValue> {
    match form {
        "preview" | "navigation" => None,
        "alert" | "sized alert" => Some(AccessibilityValue::AlertDialog),
        _ => Some(AccessibilityValue::Dialog),
    }
}

/// The published panel of `form`.
fn panel_node<'a>(plan: &'a Plan, form: &str, name: &str) -> Option<&'a AccessibilityNode> {
    plan.nodes.iter().find(|node| {
        node.name.as_deref() == Some(name)
            && node.role == AccessibilityRole::Group
            && plan.values.get(&node.id) == panel_value(form).as_ref()
    })
}

#[test]
fn panels_are_published_pressed_once_and_refused_when_gone() {
    for (form, name) in PANELS {
        let (count, pressed) = counter();
        let (app, trigger) = panel_app(form, false, pressed);
        let closed = first(&app);
        assert!(panel_node(&closed, form, name).is_none(), "{form}");
        let trigger_id = named(&closed, trigger).id;
        assert_eq!(
            named(&closed, trigger).role,
            AccessibilityRole::Disclosure { expanded: false },
            "{form}"
        );
        let open = run(&app, &closed, trigger_id, Press);
        let panel = panel_node(&open, form, name)
            .unwrap_or_else(|| panic!("{form}: {:?} {:?}", open.nodes, open.values));
        assert!(!panel.pressable, "{form}");
        match form {
            "navigation" => {
                assert_eq!(
                    named(&open, "Documentation").role,
                    AccessibilityRole::Link { current: true }
                );
                assert_eq!(
                    named(&open, "Examples").role,
                    AccessibilityRole::Link { current: false }
                );
            }
            "alert" | "sized alert" => {
                assert_eq!(panel.help.as_deref(), Some("This is final"));
                let cancel = named(&open, "Cancel").id;
                let after = run(&app, &open, cancel, Press);
                assert_eq!(count.get(), 1, "{form}");
                assert!(panel_node(&after, form, name).is_none(), "{form}");
                refused(&app, &after, cancel);
                assert!(open
                    .published
                    .resolve_action(&app.borrow(), cancel, Press)
                    .is_none());
            }
            _ => {
                let act = named(&open, "Act").id;
                run(&app, &open, act, Press);
                assert_eq!(count.get(), 1, "{form}");
            }
        }
    }
}

/// Every element of the state `make` builds: what it offers is accepted by
/// dispatch, and what it does not offer is refused. Each action gets its own
/// copy of the state.
fn assert_offers(state: &str, make: &dyn Fn() -> (App, Plan)) {
    let (_, plan) = make();
    assert!(!plan.nodes.is_empty(), "{state}");
    for index in 0..plan.nodes.len() {
        for action in [Focus, Press] {
            let (app, plan) = make();
            let node = &plan.nodes[index];
            let offered = match action {
                Press => node.pressable,
                _ => node.focusable,
            };
            let request = plan
                .published
                .resolve_action(&app.borrow(), node.id, action);
            let accepted = request.is_some() && dispatch_action(&app, request);
            assert_eq!(accepted, offered, "{state}: {action:?} on {node:?}");
        }
    }
}

fn opened(form: &str, disabled: bool) -> (App, Plan) {
    let (app, trigger) = panel_app(form, disabled, || {});
    let closed = first(&app);
    let open = run(&app, &closed, named(&closed, trigger).id, Press);
    (app, open)
}

/// The same panels with more content, before and after the frame that paints
/// it.
fn grow(app: &App) {
    let app = app.borrow();
    let core = app.core().unwrap().clone();
    let mut core = core.borrow_mut();
    let tree = core.tree_mut();
    let mut pending = vec![tree.root()];
    while let Some(id) = pending.pop() {
        let node = tree.get(id).unwrap();
        if matches!(&node.kind, NodeKind::Button(button) if button.label == "Act" || button.label == "Cancel")
        {
            let parent = node.parent.unwrap();
            tree.push_text(parent, "More", mikui_runtime::TextVariant::Body, "")
                .unwrap();
            return;
        }
        pending.extend(node.children.iter().copied());
    }
}

#[test]
fn panels_offer_only_what_dispatch_accepts() {
    for (form, name) in PANELS {
        for disabled in [false, true] {
            let state = format!("{form} closed, disabled {disabled}");
            assert_offers(&state, &|| {
                let (app, _) = panel_app(form, disabled, || {});
                let plan = first(&app);
                (app, plan)
            });
            let state = format!("{form} open, disabled {disabled}");
            assert_offers(&state, &|| opened(form, disabled));
        }
        if form == "navigation" {
            continue;
        }
        // Content that grew, in the frame that paints it.
        assert_offers(&format!("{form} grown"), &|| {
            let (app, open) = opened(form, false);
            let grown = frame(&app, Some(&open), || grow(&app));
            (app, grown)
        });
        // Before that frame the published elements are stale: all refused.
        let (app, open) = opened(form, false);
        grow(&app);
        for node in &open.nodes {
            refused(&app, &open, node.id);
        }
        // Closing: nothing of the panel is accepted once Escape has run.
        let (app, open) = opened(form, false);
        let panel = panel_node(&open, form, name).unwrap().id;
        let inside: Vec<_> = open
            .nodes
            .iter()
            .filter(|node| {
                std::iter::successors(node.parent, |id| {
                    open.nodes.iter().find(|n| n.id == *id)?.parent
                })
                .any(|id| id == panel)
            })
            .map(|node| node.id)
            .collect();
        assert!(!inside.is_empty(), "{form}");
        let after = frame(&app, Some(&open), || {
            let mut app = app.borrow_mut();
            let key = PhysicalKey::Code(KeyCode::Escape);
            if app.route_overlay_key(key, true, false, false).is_some() {
                app.route_overlay_key(key, false, false, false);
            } else if !app.route_anchored_key(key, None, false) {
                app.apply_custom_control_key_down(key, false);
            }
        });
        assert!(panel_node(&after, form, name).is_none(), "{form}: closed");
        for id in inside {
            refused(&app, &after, id);
            for action in [Focus, Press] {
                let request = open.published.resolve_action(&app.borrow(), id, action);
                assert!(!dispatch_action(&app, request), "{form} {action:?}");
            }
        }
    }
}

/// The page behind an open modal has no element, and the requests made for it
/// before are refused.
#[test]
fn what_is_behind_an_open_modal_is_refused() {
    for form in ["dialog", "alert", "drawer"] {
        let (app, open) = opened(form, false);
        let (closed_app, trigger) = panel_app(form, false, || {});
        let closed = first(&closed_app);
        let behind = named(&closed, trigger).id;
        assert!(find(&open, trigger).is_none(), "{form}");
        refused(&app, &open, behind);
        assert_offers(&format!("behind {form}"), &|| opened(form, false));
    }
}

/// A toast, or a panel, is painted after the page it covers: it takes the
/// higher rank that inspection reads.
#[test]
fn a_panel_is_ranked_above_what_it_covers() {
    let app = app(View::new()
        .child(Button::new("Under").on_press(|| {}))
        .child(Popover::new("Info", "Details").child(Button::new("Act"))));
    let closed = first(&app);
    let open = run(&app, &closed, named(&closed, "Info").id, Press);
    let rank = |name: &str| open.paint[&named(&open, name).id];
    assert!(rank("Act") > rank("Under"), "{:?}", open.paint);
}

#[test]
fn disabled_triggers_and_composing_editors_offer_only_what_dispatch_accepts() {
    type Make = fn() -> App;
    let closed: [(&str, Make); 3] = [
        ("disabled alert", || {
            app(AlertDialog::new("Delete")
                .title("Delete it?")
                .disabled(true))
        }),
        ("disabled preview", || {
            app(HoverCard::with_trigger(Button::new("Profile"))
                .content("Card body")
                .open_on_press(true)
                .disabled(true))
        }),
        ("disabled drawer button", || {
            app(Drawer::new(Button::new("Open").disabled(true), "Settings"))
        }),
    ];
    for (state, make) in closed {
        assert_offers(state, &|| {
            let app = make();
            let plan = first(&app);
            (app, plan)
        });
    }
    // Marked text in a Combobox of a panel.
    assert_offers("composing in a drawer", &|| {
        let app = app(Drawer::new(Button::new("Open"), "Settings")
            .modal(false)
            .child(
                mikui_core::components::Combobox::new("Fruit")
                    .item("Apple")
                    .item("Plum"),
            ));
        let closed = first(&app);
        let open = run(&app, &closed, named(&closed, "Open").id, Press);
        let focused = run(&app, &open, named(&open, "Fruit").id, Focus);
        let listed = combobox_key(&app, &focused, KeyCode::ArrowDown);
        {
            let mut app = app.borrow_mut();
            app.ime_target = app.interaction.focused_node;
            app.apply_text_field_ime(crate::platform::Ime::Enabled);
            let preedit = crate::platform::Ime::Preedit("x".into(), None);
            assert!(app.apply_text_field_ime(preedit));
        }
        let composing = frame(&app, Some(&listed), || {});
        (app, composing)
    });
    // The mobile Sidebar, closed and open.
    let sidebar = || {
        let core = mikui_core::components::View::new().child(Button::new("Home").on_press(|| {}));
        let app = crate::Mikui::new()
            .unwrap()
            .with_sidebar(crate::sidebar::WgpuSidebar::new(
                "Navigation",
                core,
                Button::new("After").on_press(|| {}),
            ))
            .into_app();
        let app = Rc::new(RefCell::new(app));
        let plan = frame(&app, None, || {
            app.borrow_mut().set_surface_size(400, 600, 1.0)
        });
        (app, plan)
    };
    assert_offers("sidebar closed", &sidebar);
    assert_offers("sidebar open", &|| {
        let (app, closed) = sidebar();
        let trigger = app.borrow().sidebar.as_ref().unwrap().trigger;
        let open = frame(&app, Some(&closed), || {
            let mut app = app.borrow_mut();
            let hit = app
                .hit_test_entries()
                .iter()
                .find(|hit| hit.node == trigger);
            let point = hit.expect("the trigger").rect.center();
            app.handle_mouse_press(point, std::time::Instant::now());
            app.handle_mouse_release(point);
        });
        assert!(open
            .nodes
            .iter()
            .any(|node| { open.values.get(&node.id) == Some(&AccessibilityValue::Dialog) }));
        (app, open)
    });
}

#[test]
fn a_mounted_menu_and_a_centered_drawer_offer_only_what_dispatch_accepts() {
    let drawer = || {
        let drawer = Drawer::new(Button::new("Open"), "Settings")
            .wide_side(mikui_core::headless::surface::Edge::Center);
        let app = app(drawer);
        let closed = frame(&app, None, || {
            app.borrow_mut().set_surface_size(800, 600, 1.0)
        });
        let open = run(&app, &closed, named(&closed, "Open").id, Press);
        assert!(find(&open, "Close").is_some());
        (app, open)
    };
    assert_offers("centered drawer", &drawer);
    let mounted = || {
        use mikui_core::headless::{NavigationItem, NavigationLink, NavigationMenu as Model};
        let app = app(View::new());
        let slot = {
            let app = app.borrow();
            let core = app.core().unwrap().borrow();
            core.tree().get(core.tree().root()).unwrap().children[0]
        };
        app.borrow_mut()
            .mount_navigation_menu(
                slot,
                "Main",
                "",
                crate::components::WgpuNavigationMenu::new(
                    Model::new(vec![NavigationItem::Group {
                        label: "Learn".into(),
                        links: vec![NavigationLink::new("Documentation", "/docs")],
                    }]),
                    false,
                ),
                |_, _, _| {},
            )
            .unwrap();
        let plan = first(&app);
        (app, plan)
    };
    assert_offers("mounted navigation closed", &mounted);
    assert_offers("mounted navigation open", &|| {
        let (app, closed) = mounted();
        let open = run(&app, &closed, named(&closed, "Learn").id, Press);
        (app, open)
    });
}

/// What is painted over a menu row or the page takes a higher rank.
#[test]
fn a_toast_and_a_hover_card_rank_above_what_they_cover() {
    let entries = (0..30).map(|index| MenuEntry::new(format!("Row {index}")));
    let app = app(View::new()
        .child(DropdownMenu::new(Button::new("Menu")).entries(entries.collect::<Vec<_>>()))
        .child(ToastViewport::default()));
    let closed = frame(&app, None, || {
        app.borrow_mut().set_surface_size(360, 400, 1.0)
    });
    let open = run(&app, &closed, named(&closed, "Menu").id, Press);
    let shown = frame(&app, Some(&open), || {
        let mount = nodes(&app.borrow(), ToastViewport::TYPE_NAME);
        let mut app = app.borrow_mut();
        app.push_toast(mount, ToastVariant::Success, "Saved", None)
            .unwrap();
        app.update_frame();
        app.handle_render_outcome_for_redraw(crate::render::RenderOutcome::Drawn);
    });
    assert_above(&shown, "Saved", "Row ");

    let app = self::app(
        View::new()
            .child(HoverCard::new("Profile").content("Card body"))
            .child(Button::new("Under").on_press(|| {})),
    );
    let closed = first(&app);
    let shown = frame(&app, Some(&closed), || {
        let id = nodes(&app.borrow(), "hover_card_trigger");
        let mut app = app.borrow_mut();
        let hit = app.hit_test_entries().iter().find(|hit| hit.node == id);
        let point = hit.expect("the trigger").rect.center();
        app.pointer
            .update_cursor_raw(f64::from(point.x), f64::from(point.y));
        let previous = app.interaction.hovered_node;
        app.update_hovered_node();
        app.route_anchored_hover(previous);
        let now = std::time::Instant::now();
        for seconds in [0, 2, 4] {
            app.update_hover_cards(now + std::time::Duration::from_secs(seconds));
            app.rebuild_scene_from_tree();
        }
    });
    assert_above(&shown, "Card body", "Under");
}

fn nodes(app: &WgpuApp, type_name: &str) -> NodeId {
    let core = app.core().unwrap().borrow();
    let mut pending = vec![core.tree().root()];
    while let Some(id) = pending.pop() {
        let node = core.tree().get(id).unwrap();
        if matches!(&node.kind, NodeKind::Custom { type_name: found, .. } if found == type_name) {
            return id;
        }
        pending.extend(node.children.iter().copied());
    }
    panic!("no {type_name}")
}

/// Every element named `over` outranks each one starting with `under` that it
/// covers, and covers at least one.
fn assert_above(plan: &Plan, over: &str, under: &str) {
    let top = plan
        .nodes
        .iter()
        .find(|node| node.name.as_deref() == Some(over))
        .unwrap_or_else(|| panic!("missing {over} in {:?}", plan.nodes));
    let [x, y, width, height] = top.bounds;
    let covered: Vec<_> = plan
        .nodes
        .iter()
        .filter(|node| node.name.as_deref().is_some_and(|n| n.starts_with(under)))
        .filter(|node| {
            let [a, b, w, h] = node.bounds;
            a < x + width && x < a + w && b < y + height && y < b + h
        })
        .collect();
    assert!(
        !covered.is_empty(),
        "{over} covers no {under}: {:?}",
        plan.nodes
    );
    for node in covered {
        assert!(
            plan.paint[&top.id] > plan.paint[&node.id],
            "{over} {node:?} {:?}",
            plan.paint
        );
    }
}

fn escape(app: &App) {
    let mut app = app.borrow_mut();
    let key = PhysicalKey::Code(KeyCode::Escape);
    if app.route_overlay_key(key, true, false, false).is_some() {
        app.route_overlay_key(key, false, false, false);
    } else if !app.route_anchored_key(key, None, false) {
        app.apply_custom_control_key_down(key, false);
    }
}

/// The ids below the panel, and the panel's own.
fn panel_ids(plan: &Plan, form: &str, name: &str) -> Vec<u64> {
    let panel = panel_node(plan, form, name)
        .unwrap_or_else(|| panic!("{form}: {:?}", plan.nodes))
        .id;
    plan.nodes
        .iter()
        .filter(|node| {
            node.id == panel
                || std::iter::successors(node.parent, |id| {
                    plan.nodes.iter().find(|n| n.id == *id)?.parent
                })
                .any(|id| id == panel)
        })
        .map(|node| node.id)
        .collect()
}

#[test]
fn a_reopened_panel_has_new_ids() {
    for (form, name) in PANELS {
        let (app, trigger) = panel_app(form, false, || {});
        let closed = first(&app);
        let open = run(&app, &closed, named(&closed, trigger).id, Press);
        let before = panel_ids(&open, form, name);
        let after = frame(&app, Some(&open), || escape(&app));
        assert!(panel_node(&after, form, name).is_none(), "{form}: closed");
        let again = run(&app, &after, named(&after, trigger).id, Press);
        for id in panel_ids(&again, form, name) {
            assert!(!before.contains(&id), "{form}: id {id} was reused");
        }
    }
}

/// The published nodes and values of an app after `attributes` are added to the
/// node at `index` of its tree. `None` when there is no such node.
fn with_attributes(
    build: &dyn Fn() -> App,
    index: usize,
    attributes: &[(&'static str, &str)],
) -> Option<(Plan, NodeId)> {
    let app = build();
    first(&app);
    let id = {
        let app = app.borrow();
        let core = app.core().unwrap().clone();
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let id = tree.nodes().nth(index)?.id;
        let mut all = tree
            .presentation::<ElementAttributes>(id)
            .map_or_else(Vec::new, |found| found.0.clone());
        all.retain(|(key, _)| !attributes.iter().any(|(added, _)| added == key));
        all.extend(
            attributes
                .iter()
                .map(|&(key, value)| (key, value.to_owned())),
        );
        tree.set_presentation(id, ElementAttributes(all));
        id
    };
    app.borrow_mut().rebuild_scene_from_tree();
    let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
    let plan = plan(&app.borrow(), None, walk.unwrap()).unwrap();
    Some((plan, id))
}

/// One declared role, on any node, must never leave the window without a tree.
#[test]
fn no_declared_role_makes_the_host_refuse_the_tree() {
    use mikui_core::components::{
        Checkbox, Combobox, Dialog, HoverCard, Progress, Slider, TextField, ToggleGroup,
        ToggleGroupItem, View,
    };
    type Build = Box<dyn Fn() -> App>;
    let fixtures: Vec<(&str, Build)> = vec![
        ("text", Box::new(|| app(Text::new("Title")))),
        ("view", Box::new(|| app(View::new().child(Text::new("In"))))),
        (
            "button",
            Box::new(|| app(Button::new("Go").on_press(|| {}))),
        ),
        ("plain button", Box::new(|| app(Button::new("Still")))),
        ("checkbox", Box::new(|| app(Checkbox::new()))),
        (
            "toggle",
            Box::new(|| app(ToggleGroup::single("Style").item(ToggleGroupItem::new("Bold")))),
        ),
        ("field", Box::new(|| app(TextField::new("abc")))),
        ("slider", Box::new(|| app(Slider::new()))),
        ("progress", Box::new(|| app(Progress::new("Load")))),
        (
            "select",
            Box::new(|| app(Select::new().item(SelectOption::new("a", "Apple")))),
        ),
        (
            "native select",
            Box::new(|| app(Select::native("Fruit").item(SelectOption::new("a", "Apple")))),
        ),
        (
            "combobox",
            Box::new(|| app(Combobox::new("Fruit").item("Apple"))),
        ),
        (
            "context menu",
            Box::new(|| app(ContextMenu::new("Target").item("Copy"))),
        ),
        (
            "dropdown",
            Box::new(|| app(DropdownMenu::new(Button::new("Menu")).entries([]))),
        ),
        (
            "menubar",
            Box::new(|| {
                app(Menubar::new("Commands")
                    .dropdown(MenubarPanel::new("File").entries([MenuEntry::new("New")])))
            }),
        ),
        (
            "hover card",
            Box::new(|| app(HoverCard::new("Profile").content("Card"))),
        ),
        (
            "dialog trigger",
            Box::new(|| app(Dialog::new("Edit", "Edit profile"))),
        ),
        (
            "scroll area",
            Box::new(|| app(ScrollArea::new().class("h-24").child(Text::new("Row")))),
        ),
    ];
    let mut refused = Vec::new();
    for (name, build) in &fixtures {
        for attributes in [
            &[("role", "dialog")][..],
            &[("role", "alertdialog")],
            &[("role", "heading")],
            &[("role", "heading"), ("aria-level", "7")],
            &[("role", "heading"), ("aria-level", "0")],
            &[("role", "heading"), ("tabindex", "0")],
            &[("role", "tooltip")],
            &[("role", "menu")],
            &[("role", "menubar")],
            &[("role", "menuitem")],
            &[("role", "menuitemradio")],
            &[("role", "alert")],
        ] {
            for index in 0.. {
                let Some((plan, id)) = with_attributes(build, index, attributes) else {
                    break;
                };
                if !accessibility_tree_is_publishable(&plan.nodes, &plan.values) {
                    let app = build();
                    let kind = app
                        .borrow()
                        .core()
                        .unwrap()
                        .borrow()
                        .tree()
                        .nodes()
                        .nth(index)
                        .map(|node| {
                            format!("{:?}", node.kind)
                                .chars()
                                .take(40)
                                .collect::<String>()
                        });
                    refused.push(format!("{name} {id:?} {kind:?} {attributes:?}"));
                }
            }
        }
    }
    assert!(refused.is_empty(), "refused:\n{}", refused.join("\n"));
}

#[test]
fn a_declared_heading_level_is_one_the_host_accepts() {
    for (declared, published) in [
        (None, 2),
        (Some("1"), 1),
        (Some("6"), 6),
        (Some("7"), 6),
        (Some("300"), 6),
        (Some("99999999999999999999"), 6),
        (Some("0"), 2),
        (Some("-1"), 2),
        (Some("two"), 2),
    ] {
        let mut attributes = vec![("role", "heading")];
        attributes.extend(declared.map(|level| ("aria-level", level)));
        let build = || app(Text::new("Title"));
        // The root is first.
        let (plan, _) = with_attributes(&build, 1, &attributes).unwrap();
        assert!(
            accessibility_tree_is_publishable(&plan.nodes, &plan.values),
            "{declared:?}"
        );
        assert_eq!(
            plan.values.get(&named(&plan, "Title").id),
            Some(&AccessibilityValue::Heading(published)),
            "{declared:?}"
        );
    }
}

/// Push a toast over what `open` showed: the toast is painted later.
fn toast_over(app: &App, open: &Plan) -> Plan {
    frame(app, Some(open), || {
        let mount = nodes(&app.borrow(), ToastViewport::TYPE_NAME);
        let mut app = app.borrow_mut();
        app.push_toast(mount, ToastVariant::Success, "Saved", None)
            .unwrap();
        app.update_frame();
        app.handle_render_outcome_for_redraw(crate::render::RenderOutcome::Drawn);
    })
}

/// A narrow window, so that a toast covers what is near its top.
fn under_toasts(overlay: impl mikui_core::components::Component + 'static) -> (App, Plan) {
    let below = (0..6).fold(View::new(), |view, row| {
        view.child(Button::new(format!("Under {row}")).on_press(|| {}))
    });
    let app = app(View::new()
        .child(ToastViewport::default())
        .child(overlay)
        .child(below));
    let closed = frame(&app, None, || {
        app.borrow_mut().set_surface_size(360, 400, 1.0)
    });
    (app, closed)
}

/// The rank of a tooltip is where it was painted, also when a transform or a
/// clip shows less of it than its rectangle.
#[test]
fn a_tooltip_ranks_where_it_was_painted() {
    use mikui_core::components::Tooltip;
    // Painted in tree order: above what precedes it.
    let tip = || {
        View::new()
            .child(Button::new("Before").on_press(|| {}))
            .child(Tooltip::new("Tip").visible(true))
    };
    for scale in [1.0, 0.9] {
        let (app, closed) = under_toasts(tip());
        let shown = frame(&app, Some(&closed), || {
            let id = nodes(&app.borrow(), "tooltip");
            let app = app.borrow();
            let core = app.core().unwrap().clone();
            core.borrow_mut().tree_mut().set_scale(id, scale);
        });
        assert_above(&shown, "Tip", "Before");
        assert_above(&toast_over(&app, &shown), "Saved", "Tip");
    }
    // Under a clip.
    let (app, shown) = under_toasts(
        ScrollArea::new()
            .class("h-8")
            .child(Button::new("Before").on_press(|| {}))
            .child(Tooltip::new("Tip").visible(true)),
    );
    assert_above(&shown, "Tip", "Before");
    assert_above(&toast_over(&app, &shown), "Saved", "Tip");
    // The one a focused control shows.
    let (app, closed) =
        under_toasts(Tooltip::new("Tip").trigger(Button::new("Act").on_press(|| {})));
    let shown = run(&app, &closed, named(&closed, "Act").id, Focus);
    assert_above(&shown, "Tip", "Under");
    assert_above(&toast_over(&app, &shown), "Saved", "Tip");
}

/// Popups that the host paints rank below a toast painted over them.
#[test]
fn a_toast_ranks_above_the_popups_it_covers() {
    use mikui_core::components::{Combobox, HoverCard, MenubarMenu};
    let (app, closed) =
        under_toasts(Menubar::new("Commands").menu(MenubarMenu::new("File").item("New")));
    let open = run(&app, &closed, named(&closed, "File").id, Press);
    assert_above(&open, "New", "Under");
    assert_above(&toast_over(&app, &open), "Saved", "New");

    let (app, closed) = under_toasts(ContextMenu::new("Target").item("Copy"));
    let open = frame(&app, Some(&closed), || {
        let id = nodes(&app.borrow(), "context_menu_trigger");
        let mut app = app.borrow_mut();
        let hit = app.hit_test_entries().iter().find(|hit| hit.node == id);
        let point = hit.expect("the trigger").rect.center();
        assert!(app.handle_secondary_press(point));
    });
    assert_above(&open, "Copy", "Under");
    assert_above(&toast_over(&app, &open), "Saved", "Copy");

    let (app, closed) = under_toasts(Combobox::new("Fruit").item("Apple"));
    let focused = run(&app, &closed, named(&closed, "Fruit").id, Focus);
    let open = combobox_key(&app, &focused, KeyCode::ArrowDown);
    assert_above(&open, "Apple", "Under");
    assert_above(&toast_over(&app, &open), "Saved", "Apple");

    let (app, closed) = under_toasts(HoverCard::new("Profile").content("Card body"));
    let open = frame(&app, Some(&closed), || {
        let id = nodes(&app.borrow(), "hover_card_trigger");
        let mut app = app.borrow_mut();
        let hit = app.hit_test_entries().iter().find(|hit| hit.node == id);
        let point = hit.expect("the trigger").rect.center();
        app.pointer
            .update_cursor_raw(f64::from(point.x), f64::from(point.y));
        let previous = app.interaction.hovered_node;
        app.update_hovered_node();
        app.route_anchored_hover(previous);
        let now = std::time::Instant::now();
        for seconds in [0, 2, 4] {
            app.update_hover_cards(now + std::time::Duration::from_secs(seconds));
            app.rebuild_scene_from_tree();
        }
    });
    assert_above(&open, "Card body", "Under");
    assert_above(&toast_over(&app, &open), "Saved", "Card body");
}

/// The description shown under a link's title is read as its help, and the
/// title is not said twice.
#[test]
fn a_navigation_link_keeps_its_description_as_help() {
    use mikui_core::components::{NavigationMenu, NavigationMenuGroup, NavigationMenuLink};
    let described = |name: &str| NavigationMenuLink::new(name, "/docs").description("Read it");
    let app = app(NavigationMenu::new("Main")
        .group(NavigationMenuGroup::new("Learn").links([described("Documentation")]))
        .link(described("Blog")));
    let closed = first(&app);
    let open = run(&app, &closed, named(&closed, "Learn").id, Press);
    for name in ["Documentation", "Blog"] {
        let link = named(&open, name);
        assert_eq!(link.help.as_deref(), Some("Read it"), "{name}");
        let same = open.nodes.iter().filter(|node| {
            node.name.as_deref() == Some(name) || node.name.as_deref() == Some("Read it")
        });
        assert_eq!(same.count(), 1, "{name}: {:?}", open.nodes);
    }
    let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
    let app = app.borrow();
    let core = app.core().unwrap().borrow();
    let shared =
        overlay_accessibility::tree_with(&app, core.tree(), &walk.unwrap(), &Hits::new(&app));
    let links: Vec<_> = shared
        .targets()
        .filter(|(_, node)| node.role == AccessRole::Link)
        .map(|(_, node)| node.description.clone())
        .collect();
    assert_eq!(links, vec![Some("Read it".to_owned()); 2]);
}

/// Each keyboard stop is reported as the focused element, in the keyboard's
/// order, and a request for a scroll region moves the keyboard there.
fn assert_stops_are_reported(name: &str, app: &App, open: Plan, regions: usize) {
    let order = app.borrow().focus_order();
    let scrolls = |id: NodeId| {
        let app = app.borrow();
        let core = app.core().unwrap().borrow();
        matches!(
            core.tree().get(id).map(|node| &node.kind),
            Some(NodeKind::ScrollArea(_))
        )
    };
    assert_eq!(
        order.iter().filter(|&&id| scrolls(id)).count(),
        regions,
        "{name}: scroll regions the keyboard reaches"
    );
    assert_eq!(
        open.nodes.iter().filter(|node| node.focusable).count(),
        order.len(),
        "{name}: {:?}",
        open.nodes
    );
    let listed: Vec<_> = open.nodes.iter().map(|node| node.id).collect();
    let mut plan = open;
    // Last stop first: focus on a trigger can close its panel.
    let mut reported = Vec::new();
    for &id in order.iter().rev() {
        plan = frame(app, Some(&plan), || {
            app.borrow_mut().focus_tab_stop(id);
        });
        let focus = plan.focus;
        let element = plan.nodes.iter().find(|node| Some(node.id) == focus);
        let element =
            element.unwrap_or_else(|| panic!("{name}: no focus for {id:?} {:?}", plan.nodes));
        assert!(element.focusable, "{name}");
        let at = listed.iter().position(|&listed| listed == element.id);
        reported.push((at.expect("listed"), id));
        if !scrolls(id) {
            continue;
        }
        let element = element.id;
        plan = frame(app, Some(&plan), || {
            let mut app = app.borrow_mut();
            app.set_focused_node(None);
            app.invalidate_focus_paint();
        });
        plan = run(app, &plan, element, Focus);
        assert_eq!(app.borrow().focused_node(), Some(id), "{name}");
        assert_eq!(plan.focus, Some(element), "{name}");
    }
    assert!(
        reported.windows(2).all(|pair| pair[0].0 > pair[1].0),
        "{name}: {reported:?}"
    );
}

#[test]
fn a_scroll_region_of_a_panel_is_reported_where_the_keyboard_is() {
    use mikui_core::components::{
        Dialog, HoverCard, NavigationMenu, NavigationMenuGroup, NavigationMenuLink, Popover,
    };
    let dialog = || Dialog::new("Open", "Edit profile").scrollable(true);
    let act = || Button::new("Act").on_press(|| {});
    let rows = || View::new().child(Text::new("Row"));
    let open = |name: &str, app: App, regions: usize| {
        let closed = first(&app);
        let shown = run(&app, &closed, named(&closed, "Open").id, Press);
        assert_stops_are_reported(name, &app, shown, regions);
    };
    open(
        "text dialog",
        app(dialog().child(Text::new("Body copy"))),
        1,
    );
    open("dialog", app(dialog().child(act()).footer_button(act())), 1);
    // Nothing to scroll: no stop for the keyboard, none for macOS.
    open("empty dialog", app(dialog()), 0);
    let drawer = || Drawer::new(Button::new("Open"), "Settings");
    open("drawer", app(drawer().child(Text::new("Body copy"))), 1);
    open(
        "non-modal drawer",
        app(drawer().modal(false).child(act())),
        1,
    );
    open(
        "popover with a scroll area",
        app(Popover::new("Open", "Details")
            .child(View::new().child(ScrollArea::new().class("h-24").child(rows())))),
        1,
    );
    open(
        "anchored popover",
        app(Popover::with_trigger(Button::new("Open"))
            .title("Details")
            .child(Text::new("Body copy"))),
        1,
    );
    open(
        "preview",
        app(HoverCard::with_trigger(Button::new("Open"))
            .content("Card body")
            .child(act())
            .open_on_press(true)),
        1,
    );
    open(
        "navigation",
        app(NavigationMenu::new("Main").group(
            NavigationMenuGroup::new("Open")
                .links([NavigationMenuLink::new("Documentation", "/docs")]),
        )),
        1,
    );
    // The mobile Sidebar.
    let core = View::new().child(act());
    let sidebar = crate::Mikui::new()
        .unwrap()
        .with_sidebar(crate::sidebar::WgpuSidebar::new(
            "Navigation",
            core,
            Button::new("After").on_press(|| {}),
        ));
    let sidebar = Rc::new(RefCell::new(sidebar.into_app()));
    let closed = frame(&sidebar, None, || {
        sidebar.borrow_mut().set_surface_size(400, 600, 1.0)
    });
    let trigger = sidebar.borrow().sidebar.as_ref().unwrap().trigger;
    let shown = frame(&sidebar, Some(&closed), || {
        assert!(sidebar.borrow_mut().activate_sidebar(trigger));
    });
    assert_stops_are_reported("sidebar", &sidebar, shown, 1);

    // Outside a panel a scroll area is published as before: not at all.
    let page = app(ScrollArea::new().class("h-24").child(Text::new("Row")));
    let plan = first(&page);
    assert!(
        plan.nodes.iter().all(|node| !node.focusable),
        "{:?}",
        plan.nodes
    );
}

/// What AppKit publishes for every overlay form is what the shared tree holds:
/// the same elements, names, states and painted bounds.
#[test]
fn every_overlay_form_is_published_as_the_shared_tree_holds_it() {
    use crate::app::overlay_accessibility_tests::contract::clips::step::panels::hosts;
    use crate::app::overlay_accessibility_tests::host_checks::{is_of_an_overlay, may_be_absent};
    let mut forms = 0;
    hosts::each_form_app(|name, app| {
        let plan = frame(&app, None, || {});
        let borrowed = app.borrow();
        let core = borrowed.core().unwrap().borrow();
        let access = overlay_accessibility::tree(&borrowed, core.tree(), &plan.published.walk);
        // The same targets keep the IDs that the plan gave them.
        let mut projection = plan.published.projection.clone();
        let snapshot = projection
            .update_targets(&access, "", None, |_, _| HostActions::default())
            .expect("a projection");
        let target_of = |node: &mikui_a11y::native::NativeNode| {
            let part = snapshot.part(node.id).map(AccessTarget::Part);
            part.or_else(|| node.source.map(AccessTarget::Node))
        };
        let scale = f64::from(borrowed.ui_scale());
        let panels: Vec<_> = access
            .targets()
            .filter_map(|(target, _)| access.controls(target))
            .collect();
        // The bounds of the rest of the page are its layout boxes in the
        // shared tree, which do not say what shows.
        let of_overlay = |target: AccessTarget| {
            let element = access.node(target).expect("a shared element");
            std::iter::successors(Some(target), |&t| access.parent_of(t))
                .any(|t| panels.contains(&t))
                || is_of_an_overlay(&access, target, element)
        };
        for shown in &plan.nodes {
            let held = snapshot
                .iter()
                .find(|node| node.id.value() == shown.id)
                .unwrap_or_else(|| panic!("{name}: not in the shared tree: {shown:?}"));
            assert_eq!(shown.name, held.name, "{name}");
            assert_eq!(shown.enabled, !held.disabled, "{name}: {:?}", shown.name);
            if !of_overlay(target_of(held).expect("a target")) {
                continue;
            }
            let bounds = held.bounds.expect("bounds");
            let bounds = [
                bounds.origin.x,
                bounds.origin.y,
                bounds.size.width,
                bounds.size.height,
            ]
            .map(|value| f64::from(value) * scale);
            // AppKit's are cut to the surface, so a box that ends a fraction of
            // a pixel past it differs by that.
            assert!(
                std::iter::zip(shown.bounds, bounds).all(|(a, b)| (a - b).abs() < 0.1),
                "{name}: {:?} {:?} {bounds:?}",
                shown.name,
                shown.bounds
            );
        }
        for node in snapshot.iter() {
            let Some(target) = target_of(node) else {
                continue;
            };
            let element = access.node(target).expect("a shared element");
            let size = element.bounds.size;
            if !of_overlay(target) || size.width <= 0. || size.height <= 0. {
                continue;
            }
            assert!(
                plan.nodes.iter().any(|shown| shown.id == node.id.value())
                    || may_be_absent(&access, target, element),
                "{name}: {:?} {:?} is absent",
                element.role,
                element.name
            );
        }
        forms += 1;
    });
    assert!(forms > 25, "{forms}");
}

#[test]
fn a_named_scroll_area_is_one_group_and_its_bars_are_none() {
    let plan = |label: Option<&str>| {
        let mut area = ScrollArea::new().class("h-48 w-48").horizontal_scrollbar();
        if let Some(label) = label {
            area = area.label(label);
        }
        for index in 0..30 {
            area = area.child(Text::new(format!("Line {index}")));
        }
        first(&app(area))
    };
    let unnamed = plan(None);
    let named = plan(Some("Release notes"));
    assert_eq!(named.nodes.len(), unnamed.nodes.len() + 1);
    let groups: Vec<_> = named
        .nodes
        .iter()
        .filter(|node| matches!(node.role, AccessibilityRole::Group))
        .collect();
    let [group] = groups[..] else {
        panic!("not one group: {:?}", named.nodes);
    };
    assert_eq!(group.name.as_deref(), Some("Release notes"));
    let line = named
        .nodes
        .iter()
        .find(|node| node.name.as_deref() == Some("Line 0"))
        .unwrap();
    assert_eq!(line.parent, Some(group.id));
}
