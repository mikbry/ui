//! Relations, identity and painted geometry of open overlays in the shared tree.

use super::*;
use mikui_a11y::{AccessNode, AccessTarget};
use mikui_core::components::icon::fixture;
use mikui_runtime::AccessRole;

type App = Rc<RefCell<WgpuApp>>;

fn shared_app(core: Mikui, size: (u32, u32)) -> App {
    Rc::new(RefCell::new(app_of(core, size)))
}

fn read(app: &App) -> AccessTree {
    let (_, walk) = WgpuApp::update_owner_frame(app, || {}, || {});
    let walk = walk.expect("a presented frame");
    let app = app.borrow();
    let core = app.core().unwrap().borrow();
    published_tree(&app, core.tree(), &walk)
}

fn all(access: &AccessTree, want: impl Fn(&AccessNode) -> bool) -> Vec<(AccessTarget, AccessNode)> {
    access
        .targets()
        .filter(|(_, node)| want(node))
        .map(|(target, node)| (target, node.clone()))
        .collect()
}

fn role(access: &AccessTree, role: AccessRole) -> Vec<(AccessTarget, AccessNode)> {
    all(access, |node| node.role == role)
}

fn named(access: &AccessTree, name: &str) -> (AccessTarget, AccessNode) {
    all(access, |node| {
        node.name.as_deref() == Some(name)
            && !matches!(
                node.role,
                AccessRole::StaticText | AccessRole::Menu | AccessRole::ListBox
            )
    })
    .pop()
    .unwrap_or_else(|| panic!("no element named {name}"))
}

fn rect(bounds: mikui_layout::Rect) -> Rect {
    Rect::new(
        Point::new(bounds.origin.x, bounds.origin.y),
        crate::Size::new(bounds.size.width, bounds.size.height),
    )
}

fn key(app: &App, code: KeyCode) {
    let key = PhysicalKey::Code(code);
    let mut app = app.borrow_mut();
    // The order the shell tries them in, for the keys used here.
    if app.route_overlay_key(key, true, false, false).is_some() {
        app.route_overlay_key(key, false, false, false);
    } else if !app.route_anchored_key(key, None, false)
        && !app.apply_focused_context_menu_key(key, false)
    {
        app.apply_custom_control_key_down(key, false);
    }
    app.rebuild_scene_from_tree();
}

/// The same rectangle up to the rounding of a clip intersection.
fn assert_near(found: &[Rect], painted: &[Rect]) {
    let of = |r: &Rect| [r.origin.x, r.origin.y, r.size.width, r.size.height];
    assert_eq!(found.len(), painted.len(), "{found:?} {painted:?}");
    for (a, b) in found.iter().zip(painted) {
        assert!(
            of(a).iter().zip(of(b)).all(|(a, b)| (a - b).abs() < 0.01),
            "{found:?} {painted:?}"
        );
    }
}

/// No popup, row, description or relation is left.
fn assert_closed(access: &AccessTree) {
    assert!(all(access, |node| matches!(
        node.role,
        AccessRole::Menu
            | AccessRole::MenuItem
            | AccessRole::MenuItemCheckbox(_)
            | AccessRole::ListBox
            | AccessRole::ListBoxOption(_)
            | AccessRole::Tooltip
    ))
    .iter()
    // A menubar keeps its triggers.
    .all(|(target, _)| access
        .parent_of(*target)
        .and_then(|parent| access.node(parent))
        .is_some_and(|parent| parent.role != AccessRole::Menu)));
    for (target, _) in access.targets() {
        assert!(access.controls(target).is_none());
        // A focused menubar still says which trigger has the highlight.
        assert!(access.active(target).is_none_or(|active| access
            .parent_of(active)
            .and_then(|bar| access.node(bar))
            .is_some_and(|bar| bar.role == AccessRole::MenuBar)));
        assert!(access.described_by(target).is_none() || access.node(target).is_none());
        assert_ne!(access.expanded(target), Some(true));
    }
}

/// Every element stands on the hit region painted for its node.
fn assert_on_hits(app: &App, access: &AccessTree, elements: &[(AccessTarget, AccessNode)]) {
    let app = app.borrow();
    assert!(!elements.is_empty());
    for (target, node) in elements {
        let hit = app
            .hit_test_entries()
            .iter()
            .find(|hit| hit.node == target.owner())
            .unwrap_or_else(|| panic!("no hit region for {:?}", node.name));
        let painted = hit.rect.intersect(hit.clip_rect.unwrap_or(hit.rect));
        assert_near(&[rect(node.bounds)], &[painted]);
        assert!(access.node(*target).is_some());
    }
}

fn menu_rows(access: &AccessTree) -> Vec<(AccessTarget, AccessNode)> {
    all(access, |node| {
        matches!(
            node.role,
            AccessRole::MenuItem | AccessRole::MenuItemCheckbox(_)
        ) && !node.actions.is_empty()
    })
}

#[test]
fn dropdown_relations_highlight_and_closing() {
    let app = shared_app(
        page(DropdownMenu::new(Button::new("Menu")).entries([
            MenuEntry::new("Copy").icon(fixture::check_document()),
            MenuEntry::new("Paste"),
        ])),
        WIDE,
    );
    let closed = read(&app);
    let trigger = named(&closed, "Menu").0;
    assert_eq!(closed.expanded(trigger), Some(false));
    assert_eq!(closed.controls(trigger), None);
    assert_closed(&closed);

    let id = button(&app.borrow(), "Menu");
    click(&mut app.borrow_mut(), id);
    let open = read(&app);
    let menu = role(&open, AccessRole::Menu)[0].0;
    assert_eq!(open.expanded(trigger), Some(true));
    assert_eq!(open.controls(trigger), Some(menu));
    // A row is one element: no repeated label, no decorative icon.
    for (row, _) in menu_rows(&open) {
        assert_eq!(open.children_of(row).len(), 0);
    }
    assert!(all(&open, |node| node.role == AccessRole::Image).is_empty());
    let copy = named(&open, "Copy").0;
    assert_eq!(open.active(menu), Some(copy));
    assert_eq!(open.active(trigger), Some(copy));
    key(&app, KeyCode::ArrowDown);
    let next = read(&app);
    let paste = named(&next, "Paste").0;
    assert_eq!(next.active(menu), Some(paste));
    assert_eq!(next.active(trigger), Some(paste));

    key(&app, KeyCode::Escape);
    let after = read(&app);
    assert!(role(&after, AccessRole::Menu).is_empty());
    assert_eq!(after.expanded(trigger), Some(false));
    assert_closed(&after);
}

fn context(items: usize) -> ContextMenu {
    (0..items)
        .fold(ContextMenu::new("Target"), |menu, index| {
            menu.item(format!("Row {index}"))
        })
        .on_select(|_| {})
}

fn secondary_click(app: &App) {
    let id = custom(&app.borrow(), "context_menu_trigger");
    let point = center(&app.borrow(), id);
    assert!(app.borrow_mut().handle_secondary_press(point));
    app.borrow_mut().rebuild_scene_from_tree();
}

/// The rows painted by a popup are exactly the rows of the tree.
fn assert_rows(painted: &[(String, Rect)], rows: &[(AccessTarget, AccessNode)]) {
    let painted: Vec<_> = painted
        .iter()
        .filter(|(label, _)| label.starts_with("popup row "))
        .map(|(_, rect)| *rect)
        .collect();
    assert!(!painted.is_empty());
    let listed: Vec<_> = rows.iter().map(|(_, node)| rect(node.bounds)).collect();
    assert_near(&listed, &painted);
}

fn context_rows(access: &AccessTree) -> Vec<(AccessTarget, AccessNode)> {
    all(access, |node| {
        node.name.as_deref().is_some_and(|n| n.starts_with("Row "))
    })
}

#[test]
fn context_menu_rows_are_the_painted_rows() {
    // At rest, moved inside a small window, and longer than the window.
    for (items, size) in [(3, WIDE), (3, (170, 90)), (30, (400, 200))] {
        let app = shared_app(page(context(items)), size);
        secondary_click(&app);
        let open = read(&app);
        let painted = app.borrow().context_popup.as_ref().unwrap().measure();
        assert_rows(&painted, &context_rows(&open));
        for (_, row) in context_rows(&open) {
            let bounds = rect(row.bounds);
            assert!(bounds.origin.x >= 0. && bounds.origin.y >= 0.);
            assert!(bounds.origin.y + bounds.size.height <= size.1 as f32);
        }
        key(&app, KeyCode::Escape);
        assert_closed(&read(&app));
    }
}

#[test]
fn a_scrolled_row_keeps_its_identity() {
    let app = shared_app(page(context(30)), (400, 200));
    secondary_click(&app);
    let first = read(&app);
    let before = context_rows(&first);
    assert!(before.len() < 30, "rows scrolled out are absent");
    for _ in 0..before.len() + 3 {
        key(&app, KeyCode::ArrowDown);
    }
    let second = read(&app);
    let after = context_rows(&second);
    let shared = after
        .iter()
        .filter(|(target, node)| first.node(*target).is_some_and(|old| old.name == node.name))
        .count();
    assert!(shared > 0, "the same row has the same address");
    assert!(after
        .iter()
        .any(|(target, _)| first.node(*target).is_none()));
    let painted = app.borrow().context_popup.as_ref().unwrap().measure();
    assert_rows(&painted, &after);
    let trigger = AccessTarget::Node(after[0].0.owner());
    let active = second.active(trigger).expect("a highlighted row");
    assert!(after.iter().any(|(target, _)| *target == active));
}

fn menubar(items: usize) -> Menubar {
    let file = (0..items).fold(MenubarMenu::new("File"), |menu, index| {
        menu.item(format!("Row {index}"))
    });
    Menubar::new("Commands")
        .menu(file)
        .menu(MenubarMenu::new("Edit").item("Undo"))
        .on_select(|_| {})
}

fn open_menubar(app: &App) {
    let bar = custom(&app.borrow(), "menubar");
    assert!(tab_to(&mut app.borrow_mut(), bar));
    key(app, KeyCode::Enter);
}

#[test]
fn menubar_rows_are_the_painted_rows() {
    for (items, size) in [(3, WIDE), (3, (130, 130)), (30, (400, 220))] {
        let app = shared_app(page(menubar(items)), size);
        open_menubar(&app);
        let open = read(&app);
        let painted = app.borrow().menubars.measure_popup();
        assert_rows(&painted, &context_rows(&open));
        let file = named(&open, "File").0;
        let edit = named(&open, "Edit").0;
        assert_eq!(open.expanded(file), Some(true));
        assert_eq!(open.expanded(edit), Some(false));
        let menu = role(&open, AccessRole::Menu)[0].0;
        assert_eq!(open.controls(file), Some(menu));
        assert_eq!(open.active(menu), Some(named(&open, "Row 0").0));
        key(&app, KeyCode::ArrowDown);
        let next = read(&app);
        assert_eq!(next.active(menu), Some(named(&next, "Row 1").0));
        key(&app, KeyCode::Escape);
        let after = read(&app);
        assert!(role(&after, AccessRole::Menu).is_empty());
        assert_closed(&after);
    }
}

fn many_entries() -> Vec<MenuEntry> {
    (0..40)
        .map(|index| MenuEntry::new(format!("Row {index}")))
        .collect()
}

#[test]
fn dropdown_rows_follow_page_scroll_menu_scroll_and_window_edges() {
    // A page scrolled before the menu opens.
    let mut scrolled = ScrollArea::new().class("h-48");
    for index in 0..6 {
        scrolled = scrolled.child(Text::new(format!("Line {index}")));
    }
    let mut scrolled =
        scrolled.child(DropdownMenu::new(Button::new("Menu")).entries(many_entries()));
    for index in 0..12 {
        scrolled = scrolled.child(Text::new(format!("More {index}")));
    }
    let app = shared_app(Mikui::new().child(scrolled), WIDE);
    let page_area = app.borrow().scroll_area_ids()[0];
    assert!(app.borrow_mut().scroll_area_by(page_area, 90.));
    app.borrow_mut().rebuild_scene_from_tree();
    let id = button(&app.borrow(), "Menu");
    click(&mut app.borrow_mut(), id);
    let open = read(&app);
    let rows = menu_rows(&open);
    assert_on_hits(&app, &open, &rows);
    assert!(rows.len() < 40, "rows clipped away are absent");

    // The menu itself scrolled.
    let menu_area = *app.borrow().scroll_area_ids().last().unwrap();
    assert!(app.borrow_mut().scroll_area_by(menu_area, 100.));
    app.borrow_mut().rebuild_scene_from_tree();
    let moved = read(&app);
    let moved_rows = menu_rows(&moved);
    assert_on_hits(&app, &moved, &moved_rows);
    assert_ne!(rows[0].0, moved_rows[0].0);
    assert!(all(&moved, |node| node.name.as_deref() == Some("Row 0")).is_empty());

    // Near the bottom right corner the popup is moved.
    let app = shared_app(
        page(DropdownMenu::new(Button::new("Menu")).entries(many_entries())),
        (90, 120),
    );
    let id = button(&app.borrow(), "Menu");
    click(&mut app.borrow_mut(), id);
    let open = read(&app);
    assert_on_hits(&app, &open, &menu_rows(&open));
}

fn long_select() -> Select {
    (0..30).fold(Select::native("Fruit"), |select, index| {
        select.item(SelectOption::new(
            format!("{index}"),
            format!("Row {index}"),
        ))
    })
}

#[test]
fn select_options_are_where_a_click_takes_them() {
    for (size, steps) in [(WIDE, 0), ((300, 200), 0), ((300, 200), 20)] {
        let app = shared_app(page(long_select()), size);
        let id = custom(&app.borrow(), "select");
        click(&mut app.borrow_mut(), id);
        for _ in 0..steps {
            key(&app, KeyCode::ArrowDown);
        }
        let open = read(&app);
        let combo = AccessTarget::Node(id);
        let list = role(&open, AccessRole::ListBox)[0].0;
        assert_eq!(open.expanded(combo), Some(true));
        assert_eq!(open.controls(combo), Some(list));
        let rows = context_rows(&open);
        assert!(!rows.is_empty());
        let active = open.active(combo).expect("a highlighted option");
        assert_eq!(open.active(list), Some(active));
        assert_eq!(
            open.node(active).unwrap().name,
            Some(format!("Row {steps}"))
        );
        let labels = texts(&app.borrow());
        for (_, row) in &rows {
            let bounds = rect(row.bounds);
            let name = row.name.as_deref().unwrap();
            assert!(
                labels
                    .iter()
                    .any(|(text, painted)| text == name && holds(bounds, *painted)),
                "{name} is painted inside its bounds"
            );
        }
        // A click in the middle of the last listed row takes that row.
        let (_, last) = rows.last().unwrap().clone();
        click_at(&mut app.borrow_mut(), rect(last.bounds).center());
        let after = read(&app);
        assert_closed(&after);
        let chosen = app
            .borrow()
            .core()
            .map(|core| {
                let core = core.borrow();
                let NodeKind::Custom { props, .. } = &core.tree().get(id).unwrap().kind else {
                    unreachable!()
                };
                mikui_core::components::select::trigger_label(props).to_owned()
            })
            .unwrap();
        assert_eq!(Some(chosen), last.name);
    }
}

#[test]
fn a_tooltip_describes_its_control_where_it_is_painted() {
    for size in [WIDE, (80, 100)] {
        let app = shared_app(
            page(Tooltip::new("Saves it").trigger(Button::new("Save").on_press(|| {}))),
            size,
        );
        assert_closed(&read(&app));
        let save = button(&app.borrow(), "Save");
        assert!(tab_to(&mut app.borrow_mut(), save));
        app.borrow_mut().rebuild_scene_from_tree();
        let open = read(&app);
        let (tooltip, node) = role(&open, AccessRole::Tooltip).pop().expect("a tooltip");
        let control = AccessTarget::Node(save);
        assert_eq!(open.described_by(control), Some(tooltip));
        assert_eq!(
            open.node(control).unwrap().description.as_deref(),
            Some("Saves it")
        );
        let bounds = rect(node.bounds);
        let app_ref = app.borrow();
        assert!(app_ref
            .scene()
            .primitives
            .iter()
            .any(|p| matches!(p, Primitive::Quad(quad) if quad.rect == bounds)));
    }
}

#[test]
fn hidden_and_decorative_elements_stay_out() {
    let app = shared_app(
        page(
            Menubar::new("Commands").dropdown(MenubarPanel::new("File").entries([
                MenuEntry::new("Ticked").checkbox(true),
                MenuEntry::new("Iconic").icon(fixture::check_document()),
            ])),
        ),
        WIDE,
    );
    let trigger = {
        let app = app.borrow();
        let found = nodes_where(&app, |_| true).into_iter().find(|&id| {
            app.hit_test_entries().iter().any(|h| h.node == id)
                && mikui_core::components::overlay::is_trigger(
                    app.core().unwrap().borrow().tree(),
                    id,
                )
        });
        found.expect("a menubar trigger")
    };
    click(&mut app.borrow_mut(), trigger);
    let open = read(&app);
    assert!(all(&open, |node| node.role == AccessRole::Image).is_empty());
    for (row, _) in menu_rows(&open) {
        assert_eq!(open.children_of(row).len(), 0);
    }
    let hidden = {
        let app = app.borrow();
        let core = app.core().unwrap().borrow();
        let tree = core.tree();
        nodes_where(&app, |_| true)
            .into_iter()
            .filter(|&id| {
                tree.presentation::<mikui_runtime::view_geometry::ElementAttributes>(id)
                    .is_some_and(|a| a.0.iter().any(|(k, v)| *k == "aria-hidden" && v == "true"))
            })
            .collect::<Vec<_>>()
    };
    assert!(!hidden.is_empty());
    assert!(hidden.iter().all(|&id| open.node(id.into()).is_none()));
}

/// `overlay` under `above` lines in a scroll area, scrolled by `by`.
fn scrolled_page(overlay: impl Component + 'static, above: usize, by: f32) -> App {
    let mut area = ScrollArea::new().class("h-48");
    for index in 0..above {
        area = area.child(Text::new(format!("Line {index}")));
    }
    let mut area = area.child(overlay);
    for index in 0..12 {
        area = area.child(Text::new(format!("More {index}")));
    }
    let app = shared_app(Mikui::new().child(area), WIDE);
    let page = app.borrow().scroll_area_ids()[0];
    assert!(app.borrow_mut().scroll_area_by(page, by));
    app.borrow_mut().rebuild_scene_from_tree();
    app
}

/// Each option's label is painted inside its bounds.
/// `outer` contains `inner`, up to rounding.
fn holds(outer: Rect, inner: Rect) -> bool {
    let shared = outer.intersect(inner);
    (shared.size.width - inner.size.width).abs() < 0.01
        && (shared.size.height - inner.size.height).abs() < 0.01
}

fn assert_labelled(app: &App, rows: &[(AccessTarget, AccessNode)]) {
    let labels = texts(&app.borrow());
    assert!(!rows.is_empty());
    for (_, row) in rows {
        let bounds = rect(row.bounds);
        let name = row.name.as_deref().unwrap();
        assert!(
            labels
                .iter()
                .any(|(text, painted)| text == name && holds(bounds, *painted)),
            "{name} is painted inside {bounds:?}: {labels:?}"
        );
    }
}

#[test]
fn painted_rows_follow_a_scrolled_page() {
    let app = scrolled_page(context(3), 6, 90.);
    secondary_click(&app);
    let open = read(&app);
    let painted = app.borrow().context_popup.as_ref().unwrap().measure();
    assert_rows(&painted, &context_rows(&open));

    let app = scrolled_page(menubar(3), 6, 90.);
    open_menubar(&app);
    let open = read(&app);
    let painted = app.borrow().menubars.measure_popup();
    assert_rows(&painted, &context_rows(&open));
}

#[test]
fn select_options_near_the_bottom_of_a_scrolled_area() {
    let two = || Select::new().option("Row 0").option("Row 1");
    let native = || {
        Select::native("Fruit")
            .item(SelectOption::new("0", "Row 0"))
            .item(SelectOption::new("1", "Row 1"))
    };
    // The trigger ends near the bottom edge of the 192px area.
    for select in [two(), native()] {
        let app = scrolled_page(select, 11, 130.);
        let id = custom(&app.borrow(), "select");
        click(&mut app.borrow_mut(), id);
        let open = read(&app);
        let rows = context_rows(&open);
        assert_labelled(&app, &rows);
        let (_, last) = rows.last().unwrap().clone();
        click_at(&mut app.borrow_mut(), rect(last.bounds).center());
        let app_ref = app.borrow();
        let core = app_ref.core().unwrap().borrow();
        let NodeKind::Custom { props, .. } = &core.tree().get(id).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(
            Some(mikui_core::components::select::trigger_label(props).to_owned()),
            last.name
        );
    }
}

#[test]
fn a_tooltip_follows_a_scrolled_page_and_keeps_an_existing_description() {
    let app = scrolled_page(
        Tooltip::new("Saves it").trigger(Button::new("Save").on_press(|| {})),
        6,
        90.,
    );
    let save = button(&app.borrow(), "Save");
    assert!(tab_to(&mut app.borrow_mut(), save));
    app.borrow_mut().rebuild_scene_from_tree();
    let open = read(&app);
    let (_, node) = role(&open, AccessRole::Tooltip).pop().expect("a tooltip");
    // A description the control already has is kept.
    let mut described = read(&app);
    let control = AccessTarget::Node(save);
    let tooltip = described.described_by(control).unwrap();
    described.amend(control, |node| node.description = Some("To disk".into()));
    crate::app::overlay_accessibility::describe(&mut described, control, tooltip, "Saves it");
    assert_eq!(
        described.node(control).unwrap().description.as_deref(),
        Some("To disk Saves it")
    );
    let bounds = rect(node.bounds);
    assert_labelled(
        &app,
        &[(AccessTarget::Node(save), {
            let mut named = node.clone();
            named.name = Some("Saves it".into());
            named
        })],
    );
    assert!(app
        .borrow()
        .scene()
        .primitives
        .iter()
        .any(|p| matches!(p, Primitive::Quad(quad) if quad.rect == bounds)));
}

#[test]
fn radio_rows_submenus_and_menubar_panels_stand_on_their_hit_regions() {
    let entries = [
        MenuEntry::new("Small").radio("size", false),
        MenuEntry::new("Large").radio("size", true),
        MenuEntry::new("More").submenu([MenuEntry::new("Nested")]),
    ];
    let app = scrolled_page(
        Menubar::new("Commands").dropdown(MenubarPanel::new("File").entries(entries)),
        6,
        90.,
    );
    let trigger = {
        let app = app.borrow();
        let found = nodes_where(&app, |_| true).into_iter().find(|&id| {
            app.hit_test_entries().iter().any(|h| h.node == id)
                && mikui_core::components::overlay::is_trigger(
                    app.core().unwrap().borrow().tree(),
                    id,
                )
        });
        found.expect("a menubar trigger")
    };
    click(&mut app.borrow_mut(), trigger);
    let open = read(&app);
    let small = named(&open, "Small").1;
    let large = named(&open, "Large").1;
    assert_eq!(small.role, AccessRole::MenuItemRadio(false));
    assert_eq!(large.role, AccessRole::MenuItemRadio(true));
    let rows = |access: &AccessTree| {
        all(access, |node| {
            matches!(
                node.role,
                AccessRole::MenuItem | AccessRole::MenuItemRadio(_)
            ) && node.name.as_deref() != Some("File")
        })
    };
    assert_on_hits(&app, &open, &rows(&open));
    let more = named(&open, "More").0.owner();
    click(&mut app.borrow_mut(), more);
    let nested = read(&app);
    assert!(rows(&nested)
        .iter()
        .any(|(_, node)| node.name.as_deref() == Some("Nested")));
    assert_on_hits(&app, &nested, &rows(&nested));
}

#[test]
fn a_tooltip_in_an_unchanged_view_stays_in_the_tree() {
    let app = shared_app(
        page(View::new().child(View::new().child(Tooltip::new("Hint").visible(true)))),
        WIDE,
    );
    let first = role(&read(&app), AccessRole::Tooltip);
    assert_eq!(first.len(), 1);
    // Nothing changed: the walk may reuse what it painted.
    for _ in 0..2 {
        assert_eq!(role(&read(&app), AccessRole::Tooltip), first);
    }
}
