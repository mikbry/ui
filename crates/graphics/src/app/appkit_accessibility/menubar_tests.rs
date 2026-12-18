use super::*;
use crate::platform::{KeyCode, PhysicalKey};
use crate::WgpuRendererRegistry;
use mikui_core::components::{menubar, Menubar, MenubarMenu, Mikui, ScrollArea, View};
use mikui_core::headless::MenubarSelection;
use std::cell::Cell;
use AccessibilityAction::{Focus, Press};

fn frame(app: &Rc<RefCell<WgpuApp>>, previous: Option<&Plan>, change: impl FnOnce()) -> Plan {
    let (_, walk) = WgpuApp::update_owner_frame(app, || {}, change);
    plan(&app.borrow(), previous.map(|p| &p.published), walk.unwrap()).unwrap()
}

fn named<'a>(plan: &'a Plan, name: &str) -> &'a AccessibilityNode {
    plan.nodes
        .iter()
        .find(|n| n.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("missing {name} in {:?}", plan.nodes))
}

#[test]
fn keyboard_focus_and_visible_commands_follow_the_retained_bar() {
    let seen = Rc::new(Cell::new(None));
    let capture = seen.clone();
    let core = Mikui::new().child(
        Menubar::new("Commands")
            .menu(
                MenubarMenu::new("File")
                    .item("First")
                    .item_disabled("Unavailable")
                    .item("Last"),
            )
            .menu(MenubarMenu::new("Edit").disabled(true))
            .on_select(move |item| capture.set(Some(item))),
    );
    let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
        core,
        WgpuRendererRegistry::with_defaults(),
    )));
    let baseline = frame(&app, None, || {
        let mut app = app.borrow_mut();
        app.set_ui_scale(1.25);
        app.set_surface_size(370, 190, 2.0);
    });
    let initial = frame(&app, Some(&baseline), || {
        assert!(app.borrow_mut().apply_tab_press(false));
    });
    let trigger = named(&initial, "File");
    assert_eq!(initial.focus, Some(trigger.id));
    assert_eq!(trigger.parent, Some(named(&initial, "Commands").id));
    assert!(trigger.focusable && trigger.pressable);
    let disabled = named(&initial, "Edit");
    assert!(!disabled.enabled && !disabled.pressable && !disabled.focusable);
    for action in [Focus, Press] {
        assert!(initial
            .published
            .resolve_action(&app.borrow(), disabled.id, action)
            .is_none());
    }
    let key = |code| {
        assert_eq!(
            app.borrow_mut()
                .route_overlay_key(PhysicalKey::Code(code), true, false, false),
            Some(true)
        )
    };
    let opened = frame(&app, Some(&initial), || key(KeyCode::ArrowDown));
    assert_eq!(opened.nodes.len(), 5);
    let first = named(&opened, "First");
    assert_eq!(opened.focus, Some(first.id));
    assert_eq!(first.parent, opened.published.menus.popup);
    assert_eq!(named(&opened, "File").id, trigger.id);
    assert_eq!(
        named(&opened, "File").role,
        AccessibilityRole::Disclosure { expanded: true }
    );
    let last = frame(&app, Some(&opened), || key(KeyCode::End));
    let command = named(&last, "Last");
    assert_eq!(last.focus, Some(command.id));
    assert_eq!(first.bounds, command.bounds);
    assert!(command.bounds[0] + command.bounds[2] <= 185.0);
    for action in [Focus, Press] {
        assert!(last
            .published
            .resolve_action(&app.borrow(), first.id, action)
            .is_none());
    }
    let request = last
        .published
        .resolve_action(&app.borrow(), command.id, Press);
    let closed = frame(&app, Some(&last), || {
        assert!(dispatch_action(&app, request))
    });
    assert_eq!(seen.get(), Some(MenubarSelection { menu: 0, item: 2 }));
    assert_eq!(closed.focus, Some(trigger.id));
    assert!(closed.published.menus.popup.is_none());
    assert!(closed
        .published
        .resolve_action(&app.borrow(), command.id, Press)
        .is_none());
}

#[test]
fn checkbox_press_retires_open_commands_without_losing_the_bar() {
    use mikui_core::components::{Checkbox, Text};
    use mikui_runtime::TextVariant;

    let core = Mikui::new().child(
        View::new()
            .class("flex flex-col")
            .child(Text::new("Preferences").variant(TextVariant::Heading4))
            .child(Checkbox::new().indeterminate(true))
            .child(
                Menubar::new("Commands")
                    .menu(MenubarMenu::new("File").item("Open"))
                    .on_select(|_| panic!("checkbox press dispatched a menu command")),
            ),
    );
    let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
        core,
        WgpuRendererRegistry::with_defaults(),
    )));
    let initial = frame(&app, None, || {
        app.borrow_mut().set_surface_size(400, 240, 1.0)
    });
    let checkbox = *initial
        .values
        .iter()
        .find(|(_, value)| matches!(value, AccessibilityValue::Checkbox(_)))
        .unwrap()
        .0;
    let trigger = named(&initial, "File").id;
    let press = |plan: &Plan, id| {
        let request = plan.published.resolve_action(&app.borrow(), id, Press);
        assert!(dispatch_action(&app, request));
    };
    let opened = frame(&app, Some(&initial), || press(&initial, trigger));
    let command = named(&opened, "Open").id;
    assert_eq!(opened.focus, Some(command));
    assert_eq!(
        opened.values[&named(&opened, "Preferences").id],
        AccessibilityValue::Heading(4)
    );
    assert_eq!(opened.values[&checkbox], AccessibilityValue::Checkbox(None));
    let toggled = frame(&app, Some(&opened), || press(&opened, checkbox));
    assert_eq!(toggled.focus, Some(checkbox));
    assert_eq!(
        toggled.values[&checkbox],
        AccessibilityValue::Checkbox(Some(true))
    );
    assert_eq!(named(&toggled, "File").id, trigger);
    assert!(toggled.published.menus.popup.is_none());
    assert!(toggled
        .published
        .resolve_action(&app.borrow(), command, Press)
        .is_none());
}

#[test]
fn editor_and_menu_exchange_focus_without_reviving_commands_or_composition() {
    use crate::platform::Ime;
    use mikui_core::components::{Progress, TextField};

    let core = Mikui::new()
        .child(TextField::new("Jo").placeholder("Name"))
        .child(Progress::new("Upload").value(1.0).max(4.0))
        .child(
            Menubar::new("Commands")
                .menu(MenubarMenu::new("File").item("Open"))
                .on_select(|_| panic!("focus dispatched a menu command")),
        );
    let field = core.tree().get(core.tree().root()).unwrap().children[0];
    let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
        core,
        WgpuRendererRegistry::with_defaults(),
    )));
    let core = app.borrow().core().unwrap().clone();
    let initial = frame(&app, None, || {
        app.borrow_mut().set_surface_size(400, 240, 1.0);
        assert!(core.borrow_mut().tree_mut().focus_text_field(field));
    });
    let editor = named(&initial, "Name").id;
    let upload = named(&initial, "Upload").id;
    let trigger = named(&initial, "File").id;
    assert_eq!(initial.focus, Some(editor));
    let dispatch = |plan: &Plan, id, action| {
        let request = plan.published.resolve_action(&app.borrow(), id, action);
        assert!(dispatch_action(&app, request));
    };
    let opened = frame(&app, Some(&initial), || {
        {
            let mut app = app.borrow_mut();
            app.ime_target = Some(field);
            app.apply_text_field_ime(Ime::Enabled);
            assert!(app.apply_text_field_ime(Ime::Preedit("仮".into(), None)));
        }
        dispatch(&initial, trigger, Press);
    });
    let command = named(&opened, "Open").id;
    assert_eq!(opened.focus, Some(command));
    assert_eq!(
        opened.values[&upload],
        AccessibilityValue::Progress {
            value: 1.0,
            max: 4.0
        }
    );
    for action in [Focus, Press] {
        assert!(opened
            .published
            .resolve_action(&app.borrow(), upload, action)
            .is_none());
    }
    assert_eq!(
        opened.values[&editor],
        AccessibilityValue::TextField("Jo".into())
    );
    assert_eq!(core.borrow().tree().focused_text_field(), None);
    assert!(app.borrow().preedit.is_none());
    let restored = frame(&app, Some(&opened), || dispatch(&opened, editor, Focus));
    assert_eq!(restored.focus, Some(editor));
    assert_eq!(core.borrow().tree().focused_text_field(), Some(field));
    assert!(restored.published.menus.popup.is_none());
    assert!(opened
        .published
        .resolve_action(&app.borrow(), command, Press)
        .is_none());
    assert!(!app
        .borrow_mut()
        .apply_text_field_ime(Ime::Commit("late".into())));
    let tabbed = frame(&app, Some(&restored), || {
        assert!(app.borrow_mut().apply_tab_press(false));
    });
    assert_eq!(tabbed.focus, Some(trigger));
    assert_eq!(tabbed.values, initial.values);
    assert_eq!(core.borrow().tree().focused_text_field(), None);
}

#[test]
fn stale_handlers_and_clipped_or_reconfigured_bars_lose_their_routes() {
    let core = Mikui::new().child(
        ScrollArea::new()
            .class("h-16")
            .child(
                Menubar::new("Commands")
                    .class("shrink-0")
                    .menu(MenubarMenu::new("File").item("Open"))
                    .on_select(|_| panic!("stale command fired")),
            )
            .child(View::new().class("h-48 shrink-0")),
    );
    let scroll = core.tree().get(core.tree().root()).unwrap().children[0];
    let bar = core.tree().get(scroll).unwrap().children[0];
    let app = Rc::new(RefCell::new(WgpuApp::with_app_tree(
        core,
        WgpuRendererRegistry::with_defaults(),
    )));
    let core = app.borrow().core().unwrap().clone();
    let initial = frame(&app, None, || {
        app.borrow_mut().set_surface_size(400, 240, 1.0)
    });
    let trigger = named(&initial, "File").id;
    let request = initial
        .published
        .resolve_action(&app.borrow(), trigger, Press);
    let opened = frame(&app, Some(&initial), || {
        assert!(dispatch_action(&app, request))
    });
    let item = named(&opened, "Open");
    assert!(item.pressable);
    let action = menubar::action(
        core.borrow().tree(),
        bar,
        MenubarSelection { menu: 0, item: 0 },
    )
    .unwrap();
    core.borrow_mut()
        .tree_mut()
        .actions_mut()
        .remove(action)
        .unwrap();
    assert!(opened
        .published
        .resolve_action(&app.borrow(), item.id, Press)
        .is_none());
    let missing = frame(&app, Some(&opened), || {});
    assert!(!named(&missing, "Open").pressable);
    let replaced = frame(&app, Some(&missing), || {
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let mut props = crate::walker::menubar::props(tree, bar).unwrap().clone();
        props["menus"][0]["label"] = "New".into();
        tree.set_custom_props(bar, &props);
    });
    assert!(replaced
        .published
        .resolve_action(&app.borrow(), trigger, Focus)
        .is_none());
    let current = named(&replaced, "New").id;
    let hidden = frame(&app, Some(&replaced), || {
        assert!(app.borrow_mut().scroll_area_by(scroll, 100.0))
    });
    assert!(hidden.nodes.is_empty());
    assert!(hidden
        .published
        .resolve_action(&app.borrow(), current, Press)
        .is_none());
    let back = frame(&app, Some(&hidden), || {
        assert!(app.borrow_mut().scroll_area_by(scroll, -100.0))
    });
    assert_ne!(named(&back, "New").id, current);
}
