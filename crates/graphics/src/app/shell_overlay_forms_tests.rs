//! Every overlay component and constructor of the library, opened in a native
//! window by input. The forms are those of the last table of the accessibility
//! report of the overlays; `docs/reports/native-overlays-1357` records what
//! this prints.

use mikui_core::components::context_menu::ContextEntry;
use mikui_core::components::{
    Combobox, ContextMenu, Dialog, Menubar, MenubarMenu, MenubarPanel, Select, SelectOption, Text,
    ToastViewport,
};
use mikui_core::headless::toast::ToastVariant;
use mikui_core::headless::{NavigationItem, NavigationLink, NavigationMenu as Model};

use super::*;
use crate::{Primitive, WgpuRendererRegistry};

const TABLE: &str = include_str!("../../../../docs/reports/overlay-accessibility-1339/README.md");
const REPORT: &str = include_str!("../../../../docs/reports/native-overlays-1357/README.md");

/// The first column of the last table.
fn listed_forms() -> Vec<&'static str> {
    let last = TABLE.split("### Every form, by host").nth(1);
    let rows = last.expect("the last table").lines();
    rows.skip_while(|line| !line.starts_with('|'))
        .take_while(|line| line.starts_with('|'))
        .skip(2)
        .map(|line| line.split('|').nth(1).expect("a cell").trim())
        .collect()
}

/// Every overlay of these tests paints this text, and only while it is open.
const MARK: &str = "Inside";

fn painted(app: &WgpuApp) -> bool {
    app.scene
        .primitives
        .iter()
        .any(|primitive| matches!(primitive, Primitive::Text(text) if text.content.contains(MARK)))
}

/// Whether the overlay of `window` is painted a second after `input`.
fn opens(window: Window, input: impl Fn(&mut WgpuApp) + 'static) -> bool {
    let opened = Rc::new(Cell::new(false));
    let seen = Rc::clone(&opened);
    run(
        window,
        vec![
            step(10, move |app| {
                assert!(!painted(app), "closed at first");
                input(app);
            }),
            step(1_000, move |app| {
                app.present_toasts();
                seen.set(painted(app));
            }),
        ],
    );
    opened.get()
}

fn node(app: &WgpuApp, found: impl Fn(&NodeKind) -> bool) -> NodeId {
    let core = app.core().expect("core").borrow();
    let node = core.tree().nodes().find(|node| found(&node.kind));
    node.expect("a node").id
}

fn custom(app: &WgpuApp, name: &str) -> NodeId {
    node(
        app,
        |kind| matches!(kind, NodeKind::Custom { type_name, .. } if type_name == name),
    )
}

fn click_node(app: &mut WgpuApp, id: NodeId) {
    let point = frame(app, id).center();
    move_to(app, point);
    mouse(app, ElementState::Pressed);
    mouse(app, ElementState::Released);
}

fn click_custom(name: &'static str) -> impl Fn(&mut WgpuApp) {
    move |app| {
        let id = custom(app, name);
        click_node(app, id);
    }
}

fn right_click(name: &'static str) -> impl Fn(&mut WgpuApp) {
    move |app| {
        let id = custom(app, name);
        let point = frame(app, id).center();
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
}

/// Click the first control that opens an overlay and has a hit area, or the
/// one with the label `label`.
fn click_trigger(app: &mut WgpuApp) {
    let id = {
        let core = app.core().expect("core").borrow();
        let tree = core.tree();
        let found = app
            .hit_tests
            .iter()
            .find(|hit| overlay::is_trigger(tree, hit.node));
        found.expect("a trigger").node
    };
    click_node(app, id);
}

fn key(app: &mut WgpuApp, code: KeyCode) {
    let key = PhysicalKey::Code(code);
    let handled = app.route_overlay_key(key, true, false, false).is_some();
    if handled {
        app.route_overlay_key(key, false, false, false);
    } else {
        app.combobox_key(key, false, false);
    }
    app.rebuild_scene_from_tree();
}

fn save() -> Button {
    Button::new("Save").on_press(|| {})
}

fn menu_entries() -> [MenuEntry; 2] {
    [
        MenuEntry::new(MARK).on_select(|| {}),
        MenuEntry::new("Other").on_select(|| {}),
    ]
}

fn combobox(multiple: bool, popup: bool) -> Window {
    let appearance = mikui_core::components::combobox::ComboboxAppearance {
        nova: true,
        multiple,
        popup,
        ..Default::default()
    };
    Window::new().child(Combobox::new("Fruit").item(MARK).appearance(appearance))
}

fn combobox_keys(app: &mut WgpuApp) {
    tab(app);
    key(app, KeyCode::ArrowDown);
}

fn drawer(modal: bool) -> Window {
    Window::new().child(
        Drawer::new(Button::new("Open"), "Settings")
            .modal(modal)
            .child(Text::new(MARK)),
    )
}

fn card() -> HoverCard {
    HoverCard::with_trigger(save()).content(MARK)
}

fn alert() -> AlertDialog {
    AlertDialog::new("Delete").title(MARK)
}

/// The mounted Navigation Menu and the mobile Sidebar are parts of the window
/// that a host adds, not components of a view.
fn mounted_navigation() -> bool {
    let core = Mikui::new().child(View::new());
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.set_surface_size(600, 600, 1.0);
    app.rebuild_scene_from_tree();
    let slot = {
        let core = app.core().expect("core").borrow();
        core.tree().get(core.tree().root()).expect("root").children[0]
    };
    let menu = app
        .mount_navigation_menu(
            slot,
            "Main",
            "",
            crate::components::WgpuNavigationMenu::new(
                Model::new(vec![NavigationItem::Group {
                    label: "Learn".into(),
                    links: vec![NavigationLink::new(MARK, "/docs")],
                }]),
                false,
            ),
            |_, _, _| {},
        )
        .expect("mounted");
    app.rebuild_scene_from_tree();
    assert!(!painted(&app), "closed at first");
    let core = Rc::clone(app.core().expect("core"));
    let trigger = core.borrow().tree().get(menu).expect("a menu").children[0];
    click_node(&mut app, trigger);
    painted(&app)
}

fn mobile_sidebar() -> bool {
    let mut app = crate::Mikui::new()
        .expect("a builder")
        .with_sidebar(crate::sidebar::WgpuSidebar::new(
            "Navigation",
            View::new().child(Button::new(MARK).on_press(|| {})),
            View::new().child(Button::new("After").on_press(|| {})),
        ))
        .into_app();
    app.set_surface_size(400, 600, 1.0);
    app.rebuild_scene_from_tree();
    assert!(!painted(&app), "closed at first");
    let trigger = app.sidebar.as_ref().expect("a sidebar").trigger;
    click_node(&mut app, trigger);
    painted(&app)
}

/// A button shows a tooltip that the host controls, through a view. This one
/// needs the wakes and redraws that run a view, so it has a loop of its own.
fn host_tooltip() -> bool {
    let application = Application::new();
    let shown = application.state(false);
    let window = Window::new().view(move |_| {
        let anchor = mikui_core::geometry::Rect::new(
            mikui_core::geometry::Point::new(100.0, 200.0),
            mikui_core::geometry::Size::new(80.0, 30.0),
        );
        View::new()
            .child(Button::new("Show").on_press(move || shown.set(true)))
            .child(
                Tooltip::new(MARK)
                    .anchor(anchor)
                    .content_size(mikui_core::geometry::Size::new(90.0, 28.0))
                    .visible(shown.get()),
            )
    });
    let mut shell = Shell::new().expect("a host");
    let cell = RefCell::new(Shared::default());
    let opened = Rc::new(Cell::new(None));
    let seen = Rc::clone(&opened);
    application
        .window(window)
        .run_on(&mut TestPlatform::new(), move |mut context| {
            let id = context.shared.window_ids()[0];
            let target = context.windows.get_mut(id).expect("open");
            match context.event {
                PlatformEvent::Started => {
                    shell.act(target, context.platform, |app| {
                        app.set_surface_size(600, 600, 1.0);
                        app.rebuild_scene_from_tree();
                        assert!(!painted(app), "closed at first");
                        click(app, "Show");
                    });
                    context
                        .platform
                        .set_timer(Duration::from_millis(1_000), SCRIPT);
                }
                PlatformEvent::Timer(SCRIPT) => {
                    shell.act(target, context.platform, |app| {
                        // As the redraw that the view asked for does; the test
                        // platform has no window to deliver it to.
                        app.rebuild_scene_from_tree();
                        seen.set(Some(painted(app)));
                    });
                }
                _ => shell.handle(&mut context, &cell),
            }
        })
        .expect("run");
    opened.get().expect("the last step ran")
}

/// A toast is data of the host: the button tells the host, which calls
/// `push_toast`. This window stands for both.
fn toast() -> bool {
    let pressed = Rc::new(Cell::new(false));
    let told = Rc::clone(&pressed);
    let window = Window::new()
        .child(ToastViewport::default())
        .child(Button::new("Save").on_press(move || told.set(true)));
    opens(window, move |app| {
        click(app, "Save");
        assert!(pressed.get(), "the handler ran");
        let mount = custom(app, ToastViewport::TYPE_NAME);
        app.push_toast(mount, ToastVariant::Success, MARK, None)
            .expect("a toast");
        // As the redraw that `push_toast` asks for does.
        app.update_frame();
    })
}

/// Each form of the table: its input, and whether it opened. `None` is a form
/// that no input can be given to here.
fn open_each() -> Vec<(&'static str, &'static str, Option<bool>)> {
    let window = || Window::new();
    let dropdown =
        || window().child(DropdownMenu::new(Button::new("Menu")).entries(menu_entries()));
    let bar = || Menubar::new("Commands");
    let learn = NavigationMenu::new("Site")
        .group(NavigationMenuGroup::new("Learn").links([NavigationMenuLink::new(MARK, "#intro")]));
    let click_menu = "click on the trigger";
    vec![
        (
            "Dropdown Menu",
            click_menu,
            Some(opens(dropdown(), click_trigger)),
        ),
        (
            "Dropdown Menu, submenu",
            "click on the trigger, then on the row of the submenu",
            Some(opens(
                window().child(DropdownMenu::new(Button::new("Menu")).entries([
                    MenuEntry::new("More").submenu([MenuEntry::new(MARK).on_select(|| {})]),
                ])),
                |app| {
                    click_trigger(app);
                    let row = {
                        let core = app.core().expect("core").borrow();
                        let tree = core.tree();
                        let menu = app.hit_tests.iter().rev().find(|hit| {
                            overlay::is_trigger(tree, hit.node)
                                && !matches!(tree.get(hit.node).map(|n| &n.kind),
                                    Some(NodeKind::Button(b)) if b.label == "Menu")
                        });
                        menu.expect("the row of the submenu").node
                    };
                    click_node(app, row);
                },
            )),
        ),
        (
            "Context Menu, `item`",
            "right button on the trigger",
            Some(opens(
                window().child(ContextMenu::new("Target").item(MARK)),
                right_click("context_menu_trigger"),
            )),
        ),
        (
            "Context Menu, `entries`",
            "right button on the trigger",
            Some(opens(
                window().child(ContextMenu::new("Target").entries([ContextEntry::new(MARK)])),
                right_click(mikui_core::components::context_menu::RICH_CONTEXT_TRIGGER),
            )),
        ),
        (
            "Menubar, `menu(MenubarMenu)`",
            "Tab to the bar, then Enter",
            Some(opens(
                window().child(bar().menu(MenubarMenu::new("File").item(MARK))),
                |app| {
                    tab(app);
                    key(app, KeyCode::Enter);
                },
            )),
        ),
        (
            "Menubar, `dropdown(MenubarPanel)`",
            click_menu,
            Some(opens(
                window().child(bar().dropdown(MenubarPanel::new("File").entries(menu_entries()))),
                click_trigger,
            )),
        ),
        (
            "Navigation Menu, `NavigationMenu`",
            click_menu,
            Some(opens(window().child(learn), click_trigger)),
        ),
        (
            "Navigation Menu, `mount_navigation_menu`",
            click_menu,
            Some(mounted_navigation()),
        ),
        (
            "Select, `Select::new().option`",
            "click on the field",
            Some(opens(
                window().child(Select::new().option("One").option(MARK)),
                click_custom("select"),
            )),
        ),
        (
            "Select, `Select::native`",
            "click on the field",
            Some(opens(
                window().child(
                    Select::native("Fruit")
                        .item(SelectOption::new("a", "Apple"))
                        .item(SelectOption::new("i", MARK)),
                ),
                click_custom("select"),
            )),
        ),
        (
            "Combobox, default",
            "Tab to the editor, then ArrowDown",
            Some(opens(combobox(false, false), combobox_keys)),
        ),
        (
            "Combobox, `multiple` appearance",
            "Tab to the editor, then ArrowDown",
            Some(opens(combobox(true, false), combobox_keys)),
        ),
        (
            "Combobox, `popup` appearance",
            "Tab to the editor, then ArrowDown",
            Some(opens(combobox(false, true), combobox_keys)),
        ),
        (
            "Popover, `Popover::new`",
            click_menu,
            Some(opens(
                window().child(
                    mikui_core::components::Popover::new("Info", "Details").child(Text::new(MARK)),
                ),
                |app| click(app, "Info"),
            )),
        ),
        (
            "Popover, `Popover::with_trigger`",
            click_menu,
            Some(opens(
                window().child(Popover::with_trigger(Button::new("Info")).child(Text::new(MARK))),
                click_trigger,
            )),
        ),
        (
            "Hover Card, `HoverCard::new`",
            "pointer at rest on the trigger",
            Some(opens(
                window().child(HoverCard::new("Profile").content(MARK)),
                |app| {
                    let id = custom(app, "hover_card_trigger");
                    let point = frame(app, id).center();
                    move_to(app, point);
                },
            )),
        ),
        (
            "Hover Card, `with_trigger` with `open_on_press`",
            click_menu,
            Some(opens(window().child(card().open_on_press(true)), |app| {
                click(app, "Save");
            })),
        ),
        (
            "Hover Card, `with_trigger`, hover or focus",
            "pointer at rest on the trigger",
            Some(opens(window().child(card()), |app| over(app, "Save"))),
        ),
        (
            "Tooltip, `description`",
            "pointer at rest on the trigger",
            Some(opens(
                window().child(Tooltip::description(save(), MARK)),
                |app| over(app, "Save"),
            )),
        ),
        (
            "Tooltip, `shortcut`",
            "pointer at rest on the trigger",
            Some(opens(
                window().child(Tooltip::shortcut(save(), MARK, KbdGroup::new().key("S"))),
                |app| over(app, "Save"),
            )),
        ),
        (
            "Tooltip, `new().trigger`",
            "Tab to the trigger",
            Some(opens(
                window().child(Tooltip::new(MARK).trigger(save())),
                tab,
            )),
        ),
        (
            "Tooltip, host-controlled `visible`",
            "click on a button whose view then sets `visible`",
            Some(host_tooltip()),
        ),
        (
            "Dialog",
            click_menu,
            Some(opens(
                window().child(Dialog::new("Edit", MARK)),
                click_custom("alert_dialog_trigger"),
            )),
        ),
        (
            "Alert Dialog, no size",
            click_menu,
            Some(opens(
                window().child(alert()),
                click_custom("alert_dialog_trigger"),
            )),
        ),
        (
            "Alert Dialog, `size`",
            click_menu,
            Some(opens(
                window().child(alert().size(mikui_core::components::AlertDialogSize::Default)),
                click_custom("alert_dialog_trigger"),
            )),
        ),
        (
            "Sheet (`WgpuSheet`, host-driven; no tree builder)",
            "none: no component of a view makes one",
            None,
        ),
        (
            "Drawer, modal",
            click_menu,
            Some(opens(drawer(true), click_trigger)),
        ),
        (
            "Drawer, not modal",
            click_menu,
            Some(opens(drawer(false), click_trigger)),
        ),
        (
            "Toast",
            "click on a button; the host, told by its handler, calls `push_toast`",
            Some(toast()),
        ),
        (
            "Mobile Sidebar",
            "click on its trigger",
            Some(mobile_sidebar()),
        ),
    ]
}

#[test]
fn every_overlay_form_is_opened_by_input_in_a_native_window() {
    let records = open_each();
    let forms: Vec<_> = records.iter().map(|record| record.0).collect();
    assert_eq!(forms, listed_forms(), "a form of the table is missing");
    for (form, input, opened) in &records {
        let result = match opened {
            Some(true) => "opens",
            Some(false) => "does not open",
            None => "not run",
        };
        let row = format!("| {form} | {input} | {result} |");
        println!("{row}");
        assert!(REPORT.contains(&row), "not in the report: {row}");
    }
}
