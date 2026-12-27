//! The owner that Windows and Linux share, with each overlay open: what it
//! publishes, what it offers and what it refuses (#1339).

use super::super::super::super::super::host_checks::assert_published;
use super::*;
use crate::app::retained_accessibility::{Owner, Surface};
use crate::platform::Ime;
use mikui_a11y::native::{NativeAction, NativeNode, NativeNodeId, NativeSnapshot};
use std::cell::Cell;

type Count = Rc<Cell<u32>>;

fn owner_of(app: App) -> (Owner, Surface) {
    let Ok(app) = Rc::try_unwrap(app) else {
        panic!("a shared app")
    };
    let app = app.into_inner();
    let (width, height, dpi) = app.last_surface_size.expect("sized");
    let surface = Surface {
        width,
        height,
        dpi_scale: dpi as f32,
    };
    (Owner::new(app).expect("an owner"), surface)
}

/// One presented frame, admitted to the providers.
fn turn(owner: &mut Owner, surface: Surface) -> NativeSnapshot {
    let snapshot = owner
        .turn(
            surface,
            || {},
            |_| {},
            |_| true,
            |snapshot, _, _, _| snapshot.clone(),
        )
        .expect("the frame is published");
    let providers = &owner.published.as_ref().unwrap().providers;
    owner.inbox.lock().unwrap().publish(providers);
    snapshot
}

/// Compare the first owner frame of `app` with the shared tree of the same
/// state, at `scale` times its size.
fn check_at(name: &str, app: App, scale: u32) -> (Owner, Surface, NativeSnapshot) {
    let access = read(&app);
    let focused = app.borrow().interaction.focused_node;
    let (mut owner, surface) = owner_of(app);
    let surface = Surface {
        width: surface.width * scale,
        height: surface.height * scale,
        dpi_scale: surface.dpi_scale * scale as f32,
    };
    let snapshot = turn(&mut owner, surface);
    assert_published(name, &access, focused, &snapshot);
    (owner, surface, snapshot)
}

fn check(name: &str, app: App) -> (Owner, Surface, NativeSnapshot) {
    check_at(name, app, 1)
}

fn id_of(owner: &Owner, node: NativeNodeId) -> u64 {
    owner.published.as_ref().unwrap().providers.ids[&node]
}

fn request(owner: &Owner, node: NativeNodeId, action: NativeAction) -> bool {
    let providers = &owner.published.as_ref().unwrap().providers;
    let id = id_of(owner, node);
    owner
        .inbox
        .lock()
        .unwrap()
        .enqueue(&providers.admissions, id, action)
}

fn named_nodes<'a>(snapshot: &'a NativeSnapshot, name: &str) -> Vec<&'a NativeNode> {
    snapshot
        .iter()
        .filter(|node| node.name.as_deref() == Some(name))
        .collect()
}

/// The element called `name` that can be pressed.
fn pressable<'a>(snapshot: &'a NativeSnapshot, name: &str) -> &'a NativeNode {
    named_nodes(snapshot, name)
        .into_iter()
        .find(|node| node.actions.contains(&NativeAction::Press))
        .unwrap_or_else(|| panic!("nothing to press called {name}"))
}

fn core_of(app: &App) -> Rc<RefCell<Mikui>> {
    app.borrow().core().unwrap().clone()
}

fn owned_ids(tree: &mikui_runtime::AppTree, node: NodeId) -> Vec<mikui_runtime::ActionId> {
    tree.actions().owned(node).to_vec()
}

/// Escape, in the order the shell tries it.
fn escape(app: &mut WgpuApp) {
    let code = PhysicalKey::Code(KeyCode::Escape);
    if app.route_overlay_key(code, true, false, false).is_some() {
        app.route_overlay_key(code, false, false, false);
    } else if !app.route_anchored_key(code, None, false)
        && !app.apply_focused_context_menu_key(code, false)
    {
        app.apply_custom_control_key_down(code, false);
    }
}

// ---------------------------------------------------------------- fixtures

fn counter() -> (Count, impl Fn() + Clone + 'static) {
    let count = Count::default();
    let seen = count.clone();
    (count, move || seen.set(seen.get() + 1))
}

fn counted_entries(run: impl Fn() + Clone + 'static) -> [MenuEntry; 3] {
    let change = run.clone();
    [
        MenuEntry::new("Copy").on_select(run.clone()),
        MenuEntry::new("Ticked")
            .checkbox(false)
            .on_checked_change(move |_| change()),
        MenuEntry::new("More").submenu([MenuEntry::new("Nested").on_select(run)]),
    ]
}

fn rest(overlay: impl Component + 'static) -> App {
    shared_app(page(overlay), WIDE)
}

fn click_on(app: &App, find: impl Fn(&WgpuApp) -> NodeId) {
    let id = find(&app.borrow());
    click(&mut app.borrow_mut(), id);
}

fn context_open(run: impl Fn() + 'static) -> App {
    let app = rest(
        ContextMenu::new("Target")
            .item("Copy")
            .item_disabled("Unavailable")
            .item("Paste")
            .on_select(move |_| run()),
    );
    let trigger = custom(&app.borrow(), "context_menu_trigger");
    let point = center(&app.borrow(), trigger);
    assert!(app.borrow_mut().handle_secondary_press(point));
    read(&app);
    app
}

/// A Context Menu with `entries`, open at its root.
fn rich_open(run: impl Fn(usize) + 'static) -> App {
    let app = rest(rich_menu(run));
    let trigger = custom(&app.borrow(), "rich_context_menu_trigger");
    let point = center(&app.borrow(), trigger);
    assert!(app.borrow_mut().handle_secondary_press(point));
    read(&app);
    app
}

/// A client moves through the menu, its submenu and its checkable row, and
/// each press runs what a click runs.
#[test]
fn a_client_uses_a_context_menu_with_entries() {
    let chosen = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&chosen);
    let app = rich_open(move |index| seen.borrow_mut().push(index));
    let trigger = custom(&app.borrow(), "rich_context_menu_trigger");
    let open = read(&app);
    let target = AccessTarget::Node(trigger);
    let menu = role(&open, AccessRole::Menu)[0].0;
    assert_eq!(open.controls(target), Some(menu));
    assert_eq!(open.active(target), Some(named(&open, "Copy").0));
    let ticked = named(&open, "Ticked");
    assert_eq!(ticked.1.role, AccessRole::MenuItemCheckbox(true));
    assert_eq!(open.expanded(named(&open, "More").0), Some(false));

    let (mut owner, surface) = owner_of(app);
    let press = |owner: &mut Owner, name: &str| {
        let snapshot = turn(owner, surface);
        let node = pressable(&snapshot, name).id;
        assert!(request(owner, node, NativeAction::Press), "{name}");
        turn(owner, surface);
    };
    press(&mut owner, "Ticked");
    assert_eq!(*chosen.borrow(), [3]);
    press(&mut owner, "More");
    assert_eq!(*chosen.borrow(), [3], "a branch only opens");
    let snapshot = turn(&mut owner, surface);
    let more = pressable(&snapshot, "More").id;
    assert_eq!(snapshot.expanded(more), Some(true));
    assert!(snapshot.controls(more).is_some());
    let after = &named_nodes(&snapshot, "Ticked")[0];
    assert_eq!(after.role, AccessRole::MenuItemCheckbox(false));
    press(&mut owner, "Nested");
    assert_eq!(*chosen.borrow(), [3, 4]);
    let snapshot = turn(&mut owner, surface);
    assert!(named_nodes(&snapshot, "Copy").is_empty(), "closed");
}

/// Checking a row does not make it another element.
#[test]
fn a_checked_row_of_a_context_menu_keeps_its_identity() {
    let app = rich_open(|_| {});
    let before = named(&read(&app), "Ticked");
    let trigger = custom(&app.borrow(), "rich_context_menu_trigger");
    assert!(app.borrow_mut().choose_rich_row(trigger, None, 3, true));
    let after = named(&read(&app), "Ticked");
    assert_eq!(before.0, after.0);
    assert_ne!(before.1.role, after.1.role);
    escape(&mut app.borrow_mut());
    assert_closed(&read(&app));
}

fn menubar_open(run: impl Fn() + 'static) -> App {
    let app = rest(
        Menubar::new("Commands")
            .menu(
                MenubarMenu::new("File")
                    .item("Open")
                    .item_disabled("Unavailable"),
            )
            .menu(MenubarMenu::new("Edit").item("Undo"))
            .on_select(move |_| run()),
    );
    let bar = custom(&app.borrow(), "menubar");
    assert!(tab_to(&mut app.borrow_mut(), bar));
    key(&app, KeyCode::Enter);
    read(&app);
    app
}

fn dropdown_open(run: impl Fn() + Clone + 'static) -> App {
    let app = rest(DropdownMenu::new(Button::new("Menu")).entries(counted_entries(run)));
    click_on(&app, |app| button(app, "Menu"));
    read(&app);
    app
}

fn panels_open(run: impl Fn() + Clone + 'static) -> App {
    let app = rest(
        Menubar::new("Commands")
            .dropdown(MenubarPanel::new("File").entries(counted_entries(run)))
            .dropdown(MenubarPanel::new("Edit").entries([MenuEntry::new("Undo")])),
    );
    let trigger = {
        let app = app.borrow();
        let core = app.core().unwrap().borrow();
        nodes_where(&app, |k| {
            matches!(k, NodeKind::Button(_) | NodeKind::View(_))
        })
        .into_iter()
        .find(|&id| {
            app.hit_test_entries().iter().any(|h| h.node == id)
                && mikui_core::components::overlay::is_trigger(core.tree(), id)
        })
        .expect("a trigger")
    };
    click_on(&app, |_| trigger);
    read(&app);
    app
}

fn select_open(run: impl Fn() + 'static) -> App {
    let app = rest(
        Select::new()
            .option("One")
            .option("Two")
            .selected(0)
            .on_change(move |_| run()),
    );
    click_on(&app, |app| custom(app, "select"));
    read(&app);
    app
}

fn combo_open(run: impl Fn() + 'static) -> App {
    let app = rest(fruit().on_select(move |_| run()));
    open_combo(&app);
    read(&app);
    app
}

fn popover_open(run: impl Fn() + 'static) -> App {
    let app = rest(
        Popover::with_trigger(Button::new("Info"))
            .title("Details")
            .child(Button::new("Apply").on_press(run)),
    );
    click_on(&app, |app| button(app, "Info"));
    read(&app);
    app
}

fn dialog_open(run: impl Fn() + 'static) -> App {
    let app = rest(
        mikui_core::components::Dialog::new("Edit", "Edit profile")
            .footer_button(Button::new("Save").on_press(run)),
    );
    click_on(&app, |app| custom(app, "alert_dialog_trigger"));
    read(&app);
    app
}

fn drawer_open(run: impl Fn() + 'static) -> App {
    let app = rest(
        Drawer::new(Button::new("Open"), "Settings")
            .child(Button::new("Apply").on_press(run))
            .close(Button::new("Done")),
    );
    click_on(&app, |app| button(app, "Open"));
    read(&app);
    app
}

fn toast_shown(_: impl Fn() + 'static) -> App {
    let app = rest(ToastViewport::default());
    push(&app, "Saved");
    read(&app);
    app
}

type Make = Box<dyn Fn() -> (App, Count)>;

/// Each fixture, with the count of the handlers it runs.
fn fixtures() -> Vec<(&'static str, Make)> {
    fn of(make: impl Fn(Rc<dyn Fn()>) -> App + 'static) -> Make {
        Box::new(move || {
            let (count, run) = counter();
            (make(Rc::new(run)), count)
        })
    }
    macro_rules! fixture {
        ($name:ident) => {
            (stringify!($name), of(|run| $name(move || run())))
        };
    }
    fn cloned(run: Rc<dyn Fn()>) -> impl Fn() + Clone + 'static {
        move || run()
    }
    vec![
        fixture!(context_open),
        fixture!(menubar_open),
        ("dropdown_open", of(|run| dropdown_open(cloned(run)))),
        ("panels_open", of(|run| panels_open(cloned(run)))),
        fixture!(select_open),
        fixture!(combo_open),
        fixture!(popover_open),
        fixture!(dialog_open),
        fixture!(drawer_open),
        fixture!(toast_shown),
    ]
}

/// What a frame says, without identifiers that a new element would change.
fn signature(snapshot: &NativeSnapshot) -> Vec<String> {
    let mut lines: Vec<_> = snapshot
        .iter()
        .map(|node| {
            format!(
                "{:?} {:?} {} {:?} {:?} {} {}",
                node.role,
                node.name,
                node.disabled,
                snapshot.expanded(node.id),
                snapshot.value(node.id),
                snapshot.active(node.id).is_some(),
                snapshot.focus == node.id,
            )
        })
        .collect();
    lines.sort();
    lines
}

// ------------------------------------------------------- offered and accepted

/// One presented frame of a fresh fixture, and its handler count.
type Presented<'a> = dyn Fn() -> (Owner, Surface, Count, NativeSnapshot) + 'a;

fn present(make: &dyn Fn() -> (App, Count)) -> (Owner, Surface, Count, NativeSnapshot) {
    let (app, count) = make();
    let (mut owner, surface) = owner_of(app);
    let snapshot = turn(&mut owner, surface);
    (owner, surface, count, snapshot)
}

/// Every action of a frame is accepted by the next turn in that state, does
/// something, and runs a handler at most once.
fn assert_offers_run(name: &str, make: &Presented<'_>) -> u32 {
    let offered: Vec<_> = make()
        .3
        .iter()
        .enumerate()
        .flat_map(|(index, node)| node.actions.iter().map(move |&action| (index, action)))
        .collect();
    let mut ran = 0;
    for (index, action) in offered {
        let (mut owner, surface, count, before) = make();
        let node = before.iter().nth(index).expect("the same state").clone();
        let what = format!("{name}: {action:?} {:?} {:?}", node.role, node.name);
        assert!(request(&owner, node.id, action), "{what}");
        turn(&mut owner, surface);
        let after = turn(&mut owner, surface);
        assert!(count.get() <= 1, "{what} ran {} times", count.get());
        ran += count.get();
        match action {
            NativeAction::Press => assert!(
                // These buttons of the fixtures have handlers that do nothing.
                // A press on the row of an open submenu leaves it open, as a
                // click does.
                count.get() == 1
                    || before.expanded(node.id) == Some(true) && node.role == AccessRole::MenuItem
                    || node
                        .name
                        .as_deref()
                        .is_some_and(|name| ["After", "Apply", "Follow", "Save"].contains(&name))
                    // The press leaves a preview that hover opens as it is.
                    || name == "hover card, hover" && node.name.as_deref() == Some("Profile")
                    || signature(&before) != signature(&after),
                "{what} did nothing"
            ),
            NativeAction::Focus => {
                assert_eq!(count.get(), 0, "{what}");
                assert!(
                    // A highlighted row is the focus report of its popup, and
                    // a Combobox editor keeps the report for its row.
                    after.focus == node.id
                        || after.active(node.id) == Some(after.focus)
                        || after.active(after.focus) == Some(node.id)
                        || before.focus == node.id,
                    "{what} left the focus on {:?}",
                    after.get(after.focus).map(|node| &node.name)
                );
            }
        }
    }
    ran
}

#[test]
fn each_offered_action_is_accepted_and_runs_once() {
    for (name, make) in fixtures() {
        let ran = assert_offers_run(name, &|| present(&make));
        // A toast button runs no application handler.
        assert_eq!(ran > 0, name != "toast_shown", "{name}");
    }
}

fn submenu() -> App {
    let app = dropdown_open(|| {});
    let more = {
        let app = app.borrow();
        let core = app.core().unwrap().borrow();
        app.hit_test_entries()
            .iter()
            .map(|hit| hit.node)
            .filter(|&id| mikui_core::components::overlay::is_trigger(core.tree(), id))
            .find(|&id| button(&app, "Menu") != id)
            .expect("the submenu row")
    };
    click_on(&app, |_| more);
    read(&app);
    app
}

fn native_select() -> App {
    let app = rest(
        Select::native("Fruit")
            .item(SelectOption::new("a", "Apple"))
            .group("Stone", [SelectOption::new("p", "Plum")])
            .disabled_group("Gone", [SelectOption::new("m", "Mango")]),
    );
    click_on(&app, |app| custom(app, "select"));
    read(&app);
    app
}

#[test]
fn an_open_select_list_says_its_names_and_states() {
    let app = rest(
        Select::new()
            .aria_label("Fruit")
            .item(SelectOption::new("a", "Apple"))
            .group("Stone", [SelectOption::new("p", "Plum")])
            .disabled_group("Gone", [SelectOption::new("m", "Mango")])
            .selected(0),
    );
    click_on(&app, |app| custom(app, "select"));
    let (_, _, snapshot) = check("an open Select list", app);
    let said: Vec<_> = snapshot
        .iter()
        .filter_map(|node| {
            let name = node.name.as_deref()?;
            Some((format!("{:?} {name}", node.role), node.disabled))
        })
        .collect();
    for (line, disabled) in [
        ("ComboBox Fruit", false),
        ("ListBox Fruit", false),
        ("Group Stone", false),
        ("Group Gone", false),
        ("ListBoxOption(true) Apple", false),
        ("ListBoxOption(false) Plum", false),
        ("ListBoxOption(false) Mango", true),
    ] {
        assert!(
            said.contains(&(line.to_owned(), disabled)),
            "{line}: {said:?}"
        );
    }
    let trigger = named_nodes(&snapshot, "Fruit")
        .into_iter()
        .find(|node| node.role == AccessRole::ComboBox)
        .unwrap();
    assert_eq!(snapshot.expanded(trigger.id), Some(true));
    assert_eq!(snapshot.value(trigger.id), Some("Apple"));
}

#[test]
fn a_select_in_a_field_is_named_and_described_by_it() {
    let app = rest(
        mikui_core::components::Field::new("Fruit", Select::new().option("Apple").selected(0))
            .description("One a day"),
    );
    let (_, _, snapshot) = check("a Select in a Field", app);
    let trigger = snapshot
        .iter()
        .find(|node| node.role == AccessRole::ComboBox)
        .unwrap();
    assert_eq!(trigger.name.as_deref(), Some("Fruit"));
    assert_eq!(trigger.description.as_deref(), Some("One a day"));
    assert_eq!(snapshot.value(trigger.id), Some("Apple"));
}

fn sidebar(open: bool) -> App {
    let content = View::new().child(Button::new("After").on_press(|| {}));
    let navigation = View::new().child(Button::new("Home").on_press(|| {}));
    let app = crate::Mikui::new()
        .unwrap()
        .with_sidebar(crate::sidebar::WgpuSidebar::new(
            "Navigation",
            navigation,
            content,
        ))
        .into_app();
    let app = Rc::new(RefCell::new(app));
    app.borrow_mut().set_surface_size(NARROW.0, NARROW.1, 1.0);
    app.borrow_mut().rebuild_scene_from_tree();
    if open {
        let trigger = app.borrow().sidebar.as_ref().unwrap().trigger;
        click_on(&app, |_| trigger);
    }
    read(&app);
    app
}

fn mounted_navigation(open: bool) -> App {
    use mikui_core::headless::{NavigationItem, NavigationLink, NavigationMenu as Model};
    let app = shared_app(
        Mikui::new()
            .child(Text::new("Text before"))
            .child(View::new())
            .child(Button::new("After").on_press(|| {})),
        WIDE,
    );
    let slot = {
        let app = app.borrow();
        let core = app.core().unwrap().borrow();
        core.tree().get(core.tree().root()).unwrap().children[1]
    };
    let menu = app
        .borrow_mut()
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
    app.borrow_mut().rebuild_scene_from_tree();
    if open {
        let trigger = {
            let app = app.borrow();
            let core = app.core().unwrap().borrow();
            core.tree().get(menu).unwrap().children[0]
        };
        click_on(&app, |_| trigger);
    }
    read(&app);
    app
}

fn hover_card() -> App {
    let app = shared_app(page(card_of()), WIDE);
    open_hover(&app);
    read(&app);
    app
}

fn tooltip() -> App {
    let app = rest(Tooltip::new("Saves it").trigger(Button::new("Save").on_press(|| {})));
    let save = button(&app.borrow(), "Save");
    assert!(tab_to(&mut app.borrow_mut(), save));
    read(&app);
    app
}

/// The forms no counted fixture holds.
fn other_forms() -> Vec<Opened> {
    vec![
        ("submenu", submenu),
        ("native select", native_select),
        ("sidebar closed", || sidebar(false)),
        ("sidebar open", || sidebar(true)),
        ("mounted navigation closed", || mounted_navigation(false)),
        ("mounted navigation open", || mounted_navigation(true)),
        ("hover card", hover_card),
        ("tooltip", tooltip),
        ("tooltip described, hover", || {
            hovered(described(false), "Save")
        }),
        ("tooltip shortcut, hover", || {
            hovered(described(true), "Save")
        }),
        ("hover card, hover", || hovered(preview(), "Profile")),
        ("context entries", || rich_open(|_| {})),
        ("context entries, submenu", || {
            let app = rich_open(|_| {});
            let trigger = custom(&app.borrow(), "rich_context_menu_trigger");
            assert!(app.borrow_mut().choose_rich_row(trigger, None, 4, true));
            read(&app);
            app
        }),
    ]
}

#[test]
fn each_offered_action_of_every_form_is_accepted_open_and_closed() {
    for form in FORMS {
        for open_it in [false, true] {
            let make = move || {
                let app = at_rest(form, WIDE);
                if open_it {
                    open(&app, form);
                }
                (app, Count::default())
            };
            assert_offers_run(&format!("{form:?} open {open_it}"), &|| present(&make));
        }
    }
    for (name, app) in other_forms() {
        let make = move || (app(), Count::default());
        assert_offers_run(name, &|| present(&make));
    }
}

/// The frame that follows a change offers only what the next turn accepts.
#[test]
fn the_frame_that_changes_the_content_offers_only_what_is_accepted() {
    fn grow(app: &mut WgpuApp) {
        let apply = button(app, "Apply");
        let core = app.core().unwrap().clone();
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let parent = tree.get(apply).unwrap().parent.unwrap();
        tree.push_text(parent, "Grown", mikui_runtime::TextVariant::Body, "h-12")
            .unwrap();
    }
    fn close(app: &mut WgpuApp) {
        escape(app);
    }
    type Change = (&'static str, fn(Box<dyn Fn()>) -> App, fn(&mut WgpuApp));
    let changes: [Change; 2] = [
        ("grown", |run| drawer_open(run), grow),
        (
            "closing",
            |run| {
                let run: Rc<dyn Fn()> = run.into();
                dropdown_open(move || run())
            },
            close,
        ),
    ];
    for (name, app, change) in changes {
        let present = || {
            let (count, run) = counter();
            let (mut owner, surface) = owner_of(app(Box::new(run)));
            turn(&mut owner, surface);
            let snapshot = owner
                .turn(
                    surface,
                    || {},
                    change,
                    |_| true,
                    |snapshot, _, _, _| snapshot.clone(),
                )
                .expect("the changed frame is published");
            let providers = &owner.published.as_ref().unwrap().providers;
            owner.inbox.lock().unwrap().publish(providers);
            (owner, surface, count, snapshot)
        };
        let snapshot = present().3;
        match name {
            "grown" => assert!(!named_nodes(&snapshot, "Grown").is_empty()),
            _ => assert!(named_nodes(&snapshot, "Copy").is_empty()),
        }
        assert_offers_run(name, &present);
    }
}

#[test]
fn each_offered_action_runs_in_the_states_that_limit_them() {
    let disabled: Make = Box::new(|| {
        let app = rest(
            View::new()
                .child(Select::new().option("One").disabled(true))
                .child(ContextMenu::new("Target").item("Copy").disabled(true)),
        );
        read(&app);
        (app, Count::default())
    });
    let only_disabled: Make = Box::new(|| {
        let app = rest(ContextMenu::new("Target").item_disabled("Copy"));
        let trigger = custom(&app.borrow(), "context_menu_trigger");
        let point = center(&app.borrow(), trigger);
        assert!(app.borrow_mut().handle_secondary_press(point));
        read(&app);
        (app, Count::default())
    });
    let composing: Make = Box::new(|| {
        let (count, run) = counter();
        let app = combo_open(run);
        {
            let mut app = app.borrow_mut();
            let field = app.text_field_ime_target().unwrap().0;
            app.ime_target = Some(field);
            app.apply_text_field_ime(Ime::Enabled);
            assert!(app.apply_text_field_ime(Ime::Preedit("x".into(), Some((1, 1)))));
        }
        read(&app);
        (app, count)
    });
    let behind_modal: Make = Box::new(|| {
        let (count, run) = counter();
        let app = shared_app(
            page(
                View::new()
                    .child(Button::new("Behind").on_press(run.clone()))
                    .child(Drawer::new(Button::new("Open"), "Settings").close(Button::new("Done"))),
            ),
            WIDE,
        );
        click_on(&app, |app| button(app, "Open"));
        read(&app);
        (app, count)
    });
    for (name, make) in [
        ("disabled", disabled),
        ("only disabled children", only_disabled),
        ("composing", composing),
        ("behind a modal", behind_modal),
    ] {
        assert_offers_run(name, &|| present(&make));
        let (app, _) = make();
        let (mut owner, surface) = owner_of(app);
        let snapshot = turn(&mut owner, surface);
        let offers = |role: fn(AccessRole) -> bool| {
            snapshot
                .iter()
                .any(|node| role(node.role) && !node.actions.is_empty())
        };
        match name {
            "disabled" => assert!(!offers(|role| matches!(
                role,
                AccessRole::ComboBox | AccessRole::Group
            ))),
            "only disabled children" => {
                assert!(!named_nodes(&snapshot, "Copy").is_empty());
                assert!(!offers(|role| role == AccessRole::MenuItem));
            }
            "composing" => {
                assert!(!named_nodes(&snapshot, "Banana").is_empty());
                assert!(!offers(|role| matches!(role, AccessRole::ListBoxOption(_))));
            }
            _ => assert!(named_nodes(&snapshot, "Behind").is_empty()),
        }
    }
}

// ---------------------------------------------------------------- geometry

#[test]
fn panels_are_published_where_they_are_painted_and_leave() {
    for form in FORMS {
        for (host, app) in [
            ("rest", at_rest(form, WIDE)),
            ("narrow", at_rest(form, NARROW)),
            ("short", at_rest(form, (330, 260))),
            ("scrolled", with_form!(form, c => scrolled_page(c))),
            ("scaled", with_form!(form, c => scaled_page(c))),
        ] {
            let name = format!("{form:?} {host}");
            // The same state on a surface of twice the density.
            let twice = at_rest(form, WIDE);
            open(&twice, form);
            check_at(&name, twice, 2);
            open(&app, form);
            let (mut owner, surface, snapshot) = check(&name, app);
            let panel = named_nodes(&snapshot, form.names().0)
                .into_iter()
                .find(|node| node.role == form.role())
                .unwrap_or_else(|| panic!("{name}: no panel"));
            let bounds = panel.bounds.unwrap();
            assert!(bounds.size.width > 0. && bounds.size.height > 0., "{name}");
            owner
                .turn(
                    surface,
                    || {},
                    |app| {
                        let code = PhysicalKey::Code(KeyCode::Escape);
                        if app.route_overlay_key(code, true, false, false).is_some() {
                            app.route_overlay_key(code, false, false, false);
                        } else {
                            app.apply_escape_press();
                        }
                    },
                    |_| true,
                    |_, _, _, _| (),
                )
                .expect("published");
            let after = turn(&mut owner, surface);
            assert!(
                after.iter().all(|node| node.role != form.role()
                    || node.name.as_deref() != Some(form.names().0)
                    || form == Form::Navigation),
                "{name}: still there"
            );
        }
    }
}

type Opened = (&'static str, fn() -> App);

fn opened() -> Vec<Opened> {
    fn nothing() {}
    vec![
        ("context", || context_open(nothing)),
        ("menubar", || menubar_open(nothing)),
        ("dropdown", || dropdown_open(nothing)),
        ("panels", || panels_open(nothing)),
        ("select", || select_open(nothing)),
        ("combobox", || combo_open(nothing)),
        ("toast", || toast_shown(nothing)),
        ("combobox on a scrolled page", || {
            let app = scrolled_page(fruit());
            open_combo(&app);
            app
        }),
        ("combobox scaled", || {
            let app = scaled_page(fruit());
            open_combo(&app);
            app
        }),
        ("combobox moved inside the window", || {
            let app = shared_app(Mikui::new().child(padded(6, fruit())), (300, 190));
            open_combo(&app);
            app
        }),
        ("scrolled popup", || {
            let app = shared_app(page(long_combo()), WIDE);
            open_combo(&app);
            for _ in 0..20 {
                arrow(&app, KeyCode::ArrowDown);
            }
            app
        }),
        ("hover card", || {
            let app = shared_app(page(card_of()), WIDE);
            open_hover(&app);
            app
        }),
    ]
}

/// Where a form is put once it is built.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Put {
    Rest,
    ScrolledPage,
    /// Scaled once it is open.
    ScaledView,
    ClippedCard,
    /// Opened, then scaled inside a card that cuts its trigger away.
    ScaledCard,
}

const PUTS: [Put; 5] = [
    Put::Rest,
    Put::ScrolledPage,
    Put::ScaledView,
    Put::ClippedCard,
    Put::ScaledCard,
];

fn put<C: Component + 'static>(at: Put, component: C, zoom: bool, open_it: fn(&App)) -> App {
    let wrapped = |class: &str| View::new().class(class);
    let app = match at {
        Put::Rest => rest(component),
        Put::ScrolledPage => scrolled_page(component),
        Put::ScaledView => shared_app(
            page(View::new().child(wrapped("h-64 shrink-0").child(component))),
            WIDE,
        ),
        Put::ClippedCard => shared_app(page(card("h-16", component)), WIDE),
        Put::ScaledCard => shared_app(
            page(card("h-12", wrapped("h-40 shrink-0").child(component))),
            WIDE,
        ),
    };
    if zoom {
        app.borrow_mut().set_ui_scale(1.25);
    }
    read(&app);
    open_it(&app);
    read(&app);
    match at {
        Put::ScaledView => {
            let view = nodes_where(&app.borrow(), |k| matches!(k, NodeKind::View(_)))[0];
            scale(&app, view);
        }
        Put::ScaledCard => {
            let view = parent_of_first(&app, Nesting::ScaledInsideCard);
            scale(&app, view);
        }
        _ => {}
    }
    app
}

fn press_named(app: &App, label: &str) {
    let id = button(&app.borrow(), label);
    press(app, id);
}

fn open_context(app: &App) {
    let trigger = custom(&app.borrow(), "context_menu_trigger");
    let point = on_screen_center(app, trigger);
    assert!(app.borrow_mut().handle_secondary_press(point));
}

fn open_bar(app: &App) {
    let bar = custom(&app.borrow(), "menubar");
    assert!(tab_to(&mut app.borrow_mut(), bar));
    key(app, KeyCode::Enter);
}

fn open_choice(app: &App) {
    let id = custom(&app.borrow(), "select");
    press(app, id);
}

fn open_tip(app: &App) {
    let save = button(&app.borrow(), "Save");
    assert!(tab_to(&mut app.borrow_mut(), save));
}

type Placed = Box<dyn Fn(Put, bool) -> App>;

/// Every form with a popup that can stand anywhere in a page.
fn movable() -> Vec<(&'static str, Placed)> {
    fn of<C: Component + 'static>(make: fn() -> C, open_it: fn(&App)) -> Placed {
        Box::new(move |at, zoom| put(at, make(), zoom, open_it))
    }
    vec![
        (
            "context",
            of(|| ContextMenu::new("Target").item("Copy"), open_context),
        ),
        ("menubar", of(|| menubar(3), open_bar)),
        (
            "dropdown",
            of(
                || DropdownMenu::new(Button::new("Menu")).entries([MenuEntry::new("Copy")]),
                |app| press_named(app, "Menu"),
            ),
        ),
        (
            "panels",
            of(
                || {
                    Menubar::new("Commands")
                        .dropdown(MenubarPanel::new("File").entries([MenuEntry::new("Copy")]))
                },
                |app| {
                    let trigger = {
                        let app = app.borrow();
                        let core = app.core().unwrap().borrow();
                        app.hit_test_entries()
                            .iter()
                            .map(|hit| hit.node)
                            .find(|&id| {
                                mikui_core::components::overlay::is_trigger(core.tree(), id)
                            })
                            .expect("a trigger")
                    };
                    press(app, trigger);
                },
            ),
        ),
        (
            "select",
            of(|| Select::new().option("One").option("Two"), open_choice),
        ),
        (
            "native select",
            of(
                || Select::native("Fruit").item(SelectOption::new("a", "Apple")),
                open_choice,
            ),
        ),
        ("combobox", of(fruit, open_combo)),
        ("hover card", of(card_of, open_hover)),
        (
            "tooltip",
            of(
                || Tooltip::new("Saves it").trigger(Button::new("Save").on_press(|| {})),
                open_tip,
            ),
        ),
    ]
}

/// Popups longer than a short window shows, their highlight moved past the
/// first rows. A combobox is in [`opened`].
fn scrolled_popups() -> Vec<(&'static str, App)> {
    fn short(component: impl Component + 'static, open_it: fn(&App)) -> App {
        let app = shared_app(page(component), (400, 200));
        read(&app);
        open_it(&app);
        read(&app);
        for _ in 0..20 {
            key(&app, KeyCode::ArrowDown);
            read(&app);
        }
        app
    }
    let rows = || (0..30).map(|index| format!("Row {index}"));
    let entries = rows().map(|row| MenuEntry::new(row).on_select(|| {}));
    vec![
        (
            "long context",
            short(
                rows().fold(ContextMenu::new("Target"), |menu, row| menu.item(row)),
                open_context,
            ),
        ),
        ("long menubar", short(menubar(30), open_bar)),
        (
            "long dropdown",
            short(
                DropdownMenu::new(Button::new("Menu")).entries(entries),
                |app| press_named(app, "Menu"),
            ),
        ),
        (
            "long select",
            short(
                rows().fold(Select::native("Fruit"), |select, row| {
                    select.item(SelectOption::new(row.clone(), row))
                }),
                open_choice,
            ),
        ),
    ]
}

fn has_popup(access: &AccessTree) -> bool {
    !all(access, |node| {
        matches!(
            node.role,
            AccessRole::Menu | AccessRole::ListBox | AccessRole::Tooltip
        ) || node.name.as_deref() == Some("Card body")
    })
    .is_empty()
}

fn assert_each_form_wherever_it_is_put() {
    for (name, make) in movable() {
        for at in PUTS {
            // Its list is in the flow of the card, which cuts it away whole.
            if name == "select" && at == Put::ScaledCard {
                continue;
            }
            for (zoom, size) in [(false, 1), (false, 2), (true, 1)] {
                let name = format!("{name} {at:?} zoom {zoom} at {size}x");
                let app = make(at, zoom);
                assert!(has_popup(&read(&app)), "{name}: not open");
                let (_, _, snapshot) = check_at(&name, app, size);
                assert!(
                    snapshot.iter().any(|node| matches!(
                        node.role,
                        AccessRole::Menu | AccessRole::ListBox | AccessRole::Tooltip
                    ) || node.name.as_deref() == Some("Card body")),
                    "{name}: no popup"
                );
            }
        }
    }
    for (name, app) in scrolled_popups() {
        assert!(has_popup(&read(&app)), "{name}: not open");
        let (_, _, snapshot) = check(name, app);
        let names: Vec<_> = snapshot
            .iter()
            .filter_map(|node| node.name.clone())
            .collect();
        let later = |row: &String| {
            let number = row.strip_prefix("Row ");
            number.and_then(|n| n.parse::<u32>().ok()) >= Some(10)
        };
        assert!(names.iter().any(later), "{name}: {names:?}");
        assert!(!names.iter().any(|row| row == "Row 0"), "{name}: {names:?}");
    }
}

#[test]
fn parts_are_published_where_they_are_painted() {
    assert_each_form_wherever_it_is_put();
    for (name, make) in opened() {
        for scale in [1, 2] {
            let (_, _, snapshot) = check_at(name, make(), scale);
            assert!(
                snapshot.iter().any(|node| snapshot.part(node.id).is_some()
                    || matches!(
                        node.role,
                        AccessRole::MenuItem | AccessRole::Menu | AccessRole::ListBox
                    )),
                "{name}"
            );
        }
    }
}

#[test]
fn elements_stay_published_under_ui_zoom() {
    for (name, make) in opened().into_iter().chain(other_forms()) {
        let app = make();
        app.borrow_mut().set_ui_scale(1.25);
        read(&app);
        check(name, app);
    }
    for form in FORMS {
        let app = at_rest(form, WIDE);
        app.borrow_mut().set_ui_scale(1.25);
        read(&app);
        open(&app, form);
        check(&format!("{form:?} zoomed"), app);
    }
}

// ---------------------------------------------------------------- refusing

#[test]
fn rows_of_one_list_are_different_elements_and_an_old_one_is_refused() {
    let (count, run) = counter();
    let app = shared_app(page(long_combo().on_select(move |_| run())), WIDE);
    open_combo(&app);
    let (mut owner, surface) = owner_of(app);
    let first = turn(&mut owner, surface);
    let row = pressable(&first, "Row 0").id;
    let other = pressable(&first, "Row 1").id;
    assert_ne!(id_of(&owner, row), id_of(&owner, other));
    let providers = &owner.published.as_ref().unwrap().providers;
    let (old, generation) = (id_of(&owner, row), providers.admissions.clone());
    let highest = providers.last;
    for _ in 0..20 {
        owner
            .turn(
                surface,
                || {},
                |app| {
                    let code = PhysicalKey::Code(KeyCode::ArrowDown);
                    assert!(app.combobox_key(code, false, false));
                },
                |_| true,
                |_, _, _, _| (),
            )
            .expect("published");
    }
    let scrolled = turn(&mut owner, surface);
    assert!(named_nodes(&scrolled, "Row 0").is_empty(), "scrolled out");
    // The request of an earlier generation, and the row's id now.
    let providers = &owner.published.as_ref().unwrap().providers;
    let mut inbox = owner.inbox.lock().unwrap();
    assert!(!inbox.enqueue(&generation, old, NativeAction::Press));
    assert!(!inbox.enqueue(&providers.admissions, old, NativeAction::Press));
    drop(inbox);
    for node in scrolled.iter() {
        let id = id_of(&owner, node.id);
        if node.name.as_deref().is_some_and(|name| name != "Row 0")
            && !first.iter().any(|before| before.id == node.id)
        {
            assert!(id > highest, "an id is not used again");
        }
    }
    assert_eq!(count.get(), 0);
}

#[test]
fn a_request_made_stale_by_the_next_frame_or_a_closed_owner_is_refused() {
    let (count, run) = counter();
    let (mut owner, surface) = owner_of(context_open(run));
    let snapshot = turn(&mut owner, surface);
    let row = pressable(&snapshot, "Paste").id;
    let id = id_of(&owner, row);
    let inbox = owner.inbox.clone();
    let generation = owner
        .published
        .as_ref()
        .unwrap()
        .providers
        .admissions
        .clone();
    assert!(inbox
        .lock()
        .unwrap()
        .enqueue(&generation, id, NativeAction::Press));
    // A change before the request is applied: the next frame refuses it.
    owner
        .turn(
            Surface {
                width: surface.width - 100,
                ..surface
            },
            || {},
            |_| {},
            |_| true,
            |_, _, _, _| (),
        )
        .expect("published");
    turn(&mut owner, surface);
    assert_eq!(count.get(), 0, "stale");
    assert!(!inbox
        .lock()
        .unwrap()
        .enqueue(&generation, id, NativeAction::Press));
    let current = owner
        .published
        .as_ref()
        .unwrap()
        .providers
        .admissions
        .clone();
    drop(owner);
    assert!(!inbox
        .lock()
        .unwrap()
        .enqueue(&current, id, NativeAction::Press));
    assert_eq!(count.get(), 0);
}

#[test]
fn a_handler_replaced_in_the_registry_retires_the_element_and_refuses_the_request() {
    fn nothing() {}
    for (name, row, make) in [
        (
            "context row",
            "Paste",
            (|| context_open(nothing)) as fn() -> App,
        ),
        ("menubar row", "Open", || menubar_open(nothing)),
        ("dropdown row", "Copy", || dropdown_open(nothing)),
        ("select option", "Two", || select_open(nothing)),
        ("combobox option", "Banana", || combo_open(nothing)),
        ("button in a popover", "Apply", || popover_open(nothing)),
    ] {
        let app = make();
        let core = core_of(&app);
        let (mut owner, surface) = owner_of(app);
        let snapshot = turn(&mut owner, surface);
        let node = pressable(&snapshot, row).id;
        let old = id_of(&owner, node);
        assert!(request(&owner, node, NativeAction::Press), "{name}");
        let source = snapshot.get(node).unwrap().source.unwrap();
        let replaced = Count::default();
        {
            let mut core = core.borrow_mut();
            let tree = core.tree_mut();
            let revision = tree.subtree_revision(tree.root());
            let owned = owned_ids(tree, source);
            let registry = tree.actions_mut();
            *registry = Default::default();
            for _ in 0..64 {
                let count = replaced.clone();
                registry.register_local(move |_| count.set(count.get() + 1));
            }
            // The same ids for the same node: only the handlers differ.
            for id in owned {
                assert!(tree.own_action(source, id), "{name}");
            }
            assert_eq!(revision, tree.subtree_revision(tree.root()));
        }
        let after = turn(&mut owner, surface);
        turn(&mut owner, surface);
        assert_eq!(replaced.get(), 0, "{name}");
        assert!(
            after.iter().any(|node| node.name.as_deref() == Some(row)),
            "{name}: the request did not run"
        );
        for node in named_nodes(&after, row) {
            assert_ne!(id_of(&owner, node.id), old, "{name}");
        }
    }
}

#[test]
fn a_failed_presentation_publishes_nothing_and_the_retry_works() {
    let (count, run) = counter();
    let (mut owner, surface) = owner_of(menubar_open(run));
    let snapshot = turn(&mut owner, surface);
    let row = pressable(&snapshot, "Open").id;
    let id = id_of(&owner, row);
    let generation = owner
        .published
        .as_ref()
        .unwrap()
        .providers
        .admissions
        .clone();
    assert!(owner
        .turn(surface, || {}, |_| {}, |_| false, |_, _, _, _| ())
        .is_none());
    assert!(!owner
        .inbox
        .lock()
        .unwrap()
        .enqueue(&generation, id, NativeAction::Press));
    turn(&mut owner, surface);
    assert!(request(&owner, row, NativeAction::Press));
    turn(&mut owner, surface);
    assert_eq!(count.get(), 1);
}

// ---------------------------------------------------------------- handlers

type Slot = Rc<RefCell<Option<Rc<RefCell<Mikui>>>>>;

/// A handler that takes the core mutably, as an application's may, and puts a
/// new tree there.
fn replacing(slot: &Slot, next: fn() -> Mikui) -> (Count, impl Fn() + Clone + 'static) {
    let slot = slot.clone();
    let count = Count::default();
    let seen = count.clone();
    (count, move || {
        let core = slot.borrow().as_ref().expect("a core").clone();
        let mut core = core.try_borrow_mut().expect("the core is free");
        *core = next();
        seen.set(seen.get() + 1);
    })
}

fn next_page() -> Mikui {
    page(ContextMenu::new("Target").item("Copy"))
}

#[test]
fn the_core_is_free_in_each_handler_and_the_new_tree_is_left_alone() {
    type Fixture = (&'static str, &'static str, fn(Box<dyn Fn()>) -> App);
    let fixtures: [Fixture; 8] = [
        ("select option", "Two", |run| select_open(run)),
        ("context row", "Paste", |run| context_open(run)),
        ("dropdown item", "Copy", |run| {
            let run: Rc<dyn Fn()> = run.into();
            dropdown_open(move || run())
        }),
        ("menubar item", "Open", |run| menubar_open(run)),
        ("combobox option", "Banana", |run| combo_open(run)),
        ("button in a popover", "Apply", |run| popover_open(run)),
        ("drawer trigger", "Open", |run| {
            let app = rest(
                Drawer::new(Button::new("Open").on_press(run), "Settings")
                    .child(Text::new("Body copy")),
            );
            read(&app);
            app
        }),
        ("popover trigger", "Info", |run| {
            let app = rest(
                Popover::with_trigger(Button::new("Info").on_press(run))
                    .title("Details")
                    .child(Text::new("Body copy")),
            );
            read(&app);
            app
        }),
    ];
    for (name, target, make) in fixtures {
        let slot = Slot::default();
        let (count, run) = replacing(&slot, next_page);
        let app = make(Box::new(run));
        *slot.borrow_mut() = Some(core_of(&app));
        let before = core_of(&app).borrow().tree().identity();
        let (mut owner, surface) = owner_of(app);
        let snapshot = turn(&mut owner, surface);
        let node = pressable(&snapshot, target).id;
        assert!(request(&owner, node, NativeAction::Press), "{name}");
        turn(&mut owner, surface);
        let after = turn(&mut owner, surface);
        assert_eq!(count.get(), 1, "{name}");
        let core = slot.borrow().as_ref().unwrap().clone();
        assert!(!before.ptr_eq(&core.borrow().tree().identity()), "{name}");
        // Nothing of the old request reached the new tree.
        assert_eq!(after.focus, NativeNodeId::WINDOW, "{name}");
        assert!(
            after
                .iter()
                .all(|node| after.expanded(node.id) != Some(true)),
            "{name}"
        );
    }
}

/// A toast button runs no application handler: its route works on the stack
/// while the application holds nothing.
#[test]
fn a_toast_button_runs_its_route() {
    fn nothing() {}
    let (mut owner, surface) = owner_of(toast_shown(nothing));
    let snapshot = turn(&mut owner, surface);
    let dismiss = pressable(&snapshot, "Dismiss").id;
    assert!(request(&owner, dismiss, NativeAction::Press));
    turn(&mut owner, surface);
    assert!(named_nodes(&turn(&mut owner, surface), "Saved").is_empty());
}

#[test]
fn triggers_and_popups_cut_by_a_card_are_published_as_painted() {
    for (name, make) in triggers() {
        for nesting in [
            Nesting::Unscaled,
            Nesting::ScaledAroundCard,
            Nesting::ScaledInsideCard,
            Nesting::CardInScrollArea,
            Nesting::ScrollAreaInCard,
        ] {
            // Half of the trigger is below the card's edge, then all of it.
            for height in [half_cut(nesting), BELOW] {
                check(
                    &format!("{name} {nesting:?} {height}"),
                    make(nesting, height),
                );
            }
        }
    }
    for nesting in [Nesting::Unscaled, Nesting::ScaledAroundCard] {
        let app = clipped(nesting, "h-16", fruit());
        open_combo(&app);
        let (_, _, snapshot) = check(&format!("open list {nesting:?}"), app);
        assert!(!named_nodes(&snapshot, "Banana").is_empty());
    }
}

#[test]
fn parts_are_gone_after_their_overlay_closes() {
    for (name, make) in opened() {
        // A toast leaves by its button.
        if name == "toast" {
            continue;
        }
        let (mut owner, surface) = owner_of(make());
        let open = turn(&mut owner, surface);
        let popup = |snapshot: &NativeSnapshot| {
            snapshot.iter().any(|node| {
                matches!(
                    node.role,
                    AccessRole::Menu | AccessRole::ListBox | AccessRole::ListBoxOption(_)
                ) || node.name.as_deref() == Some("Card body")
            })
        };
        assert!(popup(&open), "{name}");
        owner
            .turn(
                surface,
                || {},
                |app| {
                    escape(app);
                },
                |_| true,
                |_, _, _, _| (),
            )
            .expect("published");
        let closed = turn(&mut owner, surface);
        assert!(!popup(&closed), "{name}: still there");
        for node in closed.iter() {
            assert_ne!(closed.expanded(node.id), Some(true), "{name}");
        }
    }
}

/// An element with nothing painted does not take the rectangle of what hangs
/// from it.
#[test]
fn a_clipped_away_trigger_has_no_rectangle_of_its_popup() {
    let wrapper = |child: Box<dyn FnOnce(View) -> View>| child(View::new().class("h-40 shrink-0"));
    type Case = (&'static str, AccessRole, fn(View) -> View, fn(&App));
    let cases: [Case; 3] = [
        (
            "combobox",
            AccessRole::ComboBox,
            |view| view.child(fruit()),
            open_combo,
        ),
        (
            "menubar",
            AccessRole::MenuBar,
            |view| view.child(menubar(3)),
            open_menubar,
        ),
        (
            "hover card",
            AccessRole::Button,
            |view| view.child(card_of()),
            open_hover,
        ),
    ];
    for (name, role, content, open_it) in cases {
        let view = wrapper(Box::new(content));
        let app = shared_app(page(card("h-12", view)), WIDE);
        open_it(&app);
        let parent = parent_of_first(&app, Nesting::ScaledInsideCard);
        scale(&app, parent);
        let (_, _, snapshot) = check(name, app);
        let trigger = snapshot
            .iter()
            .find(|node| node.role == role && node.name.as_deref() != Some("After"))
            .unwrap_or_else(|| panic!("{name}: no trigger"));
        assert_eq!(trigger.bounds.unwrap().size.height, 0., "{name}");
        assert!(!trigger.children.is_empty(), "{name}");
    }
}

/// A focused control these hosts have no element for leaves the report to the
/// nearest element that holds it, which is offered no Focus for that.
#[test]
fn the_focus_of_an_unmapped_control_goes_to_what_holds_it() {
    let app = rest(
        mikui_core::components::Dialog::new("Edit", "Edit profile")
            .child(TextField::new("abc"))
            .footer_button(Button::new("Save").on_press(|| {})),
    );
    click_on(&app, |app| custom(app, "alert_dialog_trigger"));
    let field = nodes_where(&app.borrow(), |k| matches!(k, NodeKind::TextField(_)))[0];
    assert!(tab_to(&mut app.borrow_mut(), field));
    let (_, _, snapshot) = check("a field in a dialog", app);
    let focused = snapshot.get(snapshot.focus).expect("a focused element");
    assert_ne!(snapshot.focus, NativeNodeId::WINDOW);
    assert!(snapshot.iter().all(|node| node.source != Some(field)));
    assert!(focused.focusable && !focused.actions.contains(&NativeAction::Focus));
}

/// Asking for the focus a control already has shows it again, once the page
/// was scrolled away from it.
#[test]
fn a_focus_request_shows_the_control_that_already_has_the_focus() {
    let mut area = ScrollArea::new().class("h-48");
    for index in 0..4 {
        area = area.child(Text::new(format!("Line {index}")));
    }
    area = area.child(Button::new("Run").on_press(|| {}));
    for index in 0..20 {
        area = area.child(Text::new(format!("More {index}")));
    }
    let app = shared_app(Mikui::new().child(area), WIDE);
    let button = nodes_where(&app.borrow(), |k| matches!(k, NodeKind::Button(_)))[0];
    assert!(tab_to(&mut app.borrow_mut(), button));
    read(&app);
    let (mut owner, surface) = owner_of(app);
    let whole = pressable(&turn(&mut owner, surface), "Run").bounds.unwrap();
    // Half of the button leaves over the top edge.
    let by = whole.origin.y + whole.size.height / 2.;
    let scroll = |app: &mut WgpuApp| {
        let page = app.scroll_area_ids()[0];
        assert!(app.scroll_area_by(page, by));
    };
    owner
        .turn(surface, || {}, scroll, |_| true, |_, _, _, _| ())
        .expect("published");
    let cut = turn(&mut owner, surface);
    let run = pressable(&cut, "Run");
    assert_eq!(cut.focus, run.id, "still focused");
    let cut_at = run.bounds.unwrap();
    assert!(cut_at.origin.y < whole.origin.y, "{cut_at:?}");
    assert!(request(&owner, run.id, NativeAction::Focus));
    turn(&mut owner, surface);
    let shown = turn(&mut owner, surface);
    let run = pressable(&shown, "Run");
    assert_eq!(shown.focus, run.id);
    let bounds = run.bounds.unwrap();
    assert!(bounds.origin.y >= 0., "{bounds:?}");
    assert_eq!(bounds.size, whole.size);
}

/// A link or button made of a view hides only the text it already says.
#[test]
fn text_a_control_does_not_say_stays_readable() {
    let app = rest(
        View::new()
            .child(
                Item::new("Billing")
                    .description("Your last invoice is due")
                    .link("/billing"),
            )
            .child(
                Marker::new("Three new messages")
                    .accessible_name("Open the inbox")
                    .link("/inbox"),
            )
            .child(Marker::new("Read more").link("/more")),
    );
    let (_, _, snapshot) = check("links of the page", app);
    let count = |name: &str, role: AccessRole| {
        named_nodes(&snapshot, name)
            .iter()
            .filter(|node| node.role == role)
            .count()
    };
    for link in ["Billing", "Open the inbox", "Read more"] {
        assert_eq!(count(link, AccessRole::Link), 1, "{link}");
        assert_eq!(count(link, AccessRole::StaticText), 0, "{link} twice");
    }
    for text in ["Your last invoice is due", "Three new messages"] {
        assert_eq!(count(text, AccessRole::StaticText), 1, "{text}");
    }
}

/// The Windows/Linux publication of every overlay form is what the shared tree
/// holds. AppKit's is compared by the test of the same name in its own tests.
#[test]
fn every_overlay_form_is_published_as_the_shared_tree_holds_it() {
    let mut forms = 0;
    each_form_app(|name, app| {
        check(name, app);
        forms += 1;
    });
    assert!(forms > 25, "{forms}");
}

/// Each form, open, as the app a host attaches to.
pub(in crate::app) fn each_form_app(mut run: impl FnMut(&str, App)) {
    for form in FORMS {
        let app = at_rest(form, WIDE);
        open(&app, form);
        run(&format!("{form:?}"), app);
    }
    for (name, app) in opened().into_iter().chain(other_forms()) {
        run(name, app());
    }
    // The forms that have no listing of their own.
    for (name, multiple, popup) in [
        ("combobox multiple", true, false),
        ("combobox popup", false, true),
    ] {
        let appearance = mikui_core::components::combobox::ComboboxAppearance {
            nova: true,
            multiple,
            popup,
            ..Default::default()
        };
        let app = shared_app(page(fruit().appearance(appearance)), WIDE);
        open_combo(&app);
        read(&app);
        run(name, app);
    }
    let app = shared_app(page(Tooltip::new("Hint").visible(true)), WIDE);
    read(&app);
    run("tooltip visible", app);
}

/// `component` with the preview of its button `label` opened by its timer.
fn hovered(component: impl Component + 'static, label: &str) -> App {
    let app = shared_app(page(component), WIDE);
    read(&app);
    open_preview(&app, label);
    app
}

/// Each form, open, in a fresh owner: for the mapping tests of one host.
pub(in crate::app) fn each_overlay(mut run: impl FnMut(&str, Owner, Surface)) {
    for form in FORMS {
        let app = at_rest(form, WIDE);
        open(&app, form);
        let (owner, surface) = owner_of(app);
        run(&format!("{form:?}"), owner, surface);
    }
    for (name, app) in opened().into_iter().chain(other_forms()) {
        let (owner, surface) = owner_of(app());
        run(name, owner, surface);
    }
}

#[path = "overlay_accessibility_atspi_tests.rs"]
mod atspi;
#[path = "overlay_accessibility_uia_tests.rs"]
mod uia;
