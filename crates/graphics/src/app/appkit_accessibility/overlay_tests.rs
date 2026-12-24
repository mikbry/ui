use super::*;
use crate::platform::{KeyCode, PhysicalKey};
use crate::WgpuRendererRegistry;
use mikui_core::components::{
    Button, ContextMenu, DropdownMenu, MenuEntry, Menubar, MenubarPanel, Mikui, Select,
    SelectOption, Tooltip,
};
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
