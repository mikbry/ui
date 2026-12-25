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

/// `outer` contains `inner`, up to rounding.
fn holds(outer: Rect, inner: Rect) -> bool {
    let shared = outer.intersect(inner);
    (shared.size.width - inner.size.width).abs() < 0.01
        && (shared.size.height - inner.size.height).abs() < 0.01
}

/// Each option's label is painted inside its bounds.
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

fn hide(app: &App, id: NodeId) {
    let mut app = app.borrow_mut();
    let core = app.core().unwrap().clone();
    core.borrow_mut().tree_mut().set_presentation(
        id,
        mikui_runtime::view_geometry::ElementAttributes(vec![("aria-hidden", "true".into())]),
    );
    app.rebuild_scene_from_tree();
}

fn parent(app: &App, id: NodeId) -> NodeId {
    let app = app.borrow();
    let core = app.core().unwrap().borrow();
    core.tree().get(id).unwrap().parent.unwrap()
}

#[test]
fn a_hidden_tooltip_is_not_published_and_describes_nothing() {
    for hide_wrapper in [false, true] {
        let app = shared_app(
            page(Tooltip::new("Saves it").trigger(Button::new("Save").on_press(|| {}))),
            WIDE,
        );
        let save = button(&app.borrow(), "Save");
        let tooltip = custom(&app.borrow(), "tooltip");
        let hidden = if hide_wrapper {
            parent(&app, tooltip)
        } else {
            tooltip
        };
        hide(&app, hidden);
        assert!(tab_to(&mut app.borrow_mut(), save));
        app.borrow_mut().rebuild_scene_from_tree();
        let open = read(&app);
        assert!(
            role(&open, AccessRole::Tooltip).is_empty(),
            "{hide_wrapper}"
        );
        assert!(all(&open, |node| node.description.is_some()).is_empty());
        assert!(open.described_by(save.into()).is_none());
    }
}

#[test]
fn a_tooltip_under_a_hidden_ancestor_is_not_published() {
    let app = shared_app(
        page(View::new().child(View::new().child(Tooltip::new("Hint").visible(true)))),
        WIDE,
    );
    assert_eq!(role(&read(&app), AccessRole::Tooltip).len(), 1);
    let tooltip = custom(&app.borrow(), "tooltip");
    let outer = parent(&app, parent(&app, tooltip));
    hide(&app, outer);
    assert!(role(&read(&app), AccessRole::Tooltip).is_empty());
}

#[test]
fn a_hidden_select_or_context_menu_publishes_no_parts() {
    let app = shared_app(page(long_select()), WIDE);
    let id = custom(&app.borrow(), "select");
    click(&mut app.borrow_mut(), id);
    assert!(!role(&read(&app), AccessRole::ListBox).is_empty());
    hide(&app, id);
    let hidden = read(&app);
    assert!(hidden.targets().all(|(target, _)| target.owner() != id));

    let app = shared_app(page(context(3)), WIDE);
    secondary_click(&app);
    assert!(!role(&read(&app), AccessRole::Menu).is_empty());
    let id = custom(&app.borrow(), "context_menu_trigger");
    hide(&app, id);
    let hidden = read(&app);
    assert!(hidden.targets().all(|(target, _)| target.owner() != id));
}

/// Every box, clip and text as the renderer places it: under the transforms open
/// around it, inside the clips as they stood when each was pushed.
fn on_screen(app: &App) -> (Vec<Rect>, Vec<(String, Rect)>) {
    let app = app.borrow();
    let viewport = Rect::new(Point::new(0., 0.), app.scene().viewport);
    let mut transforms = vec![crate::types::ActiveTransform::IDENTITY];
    let mut clips = vec![viewport];
    let (mut quads, mut texts) = (Vec::new(), Vec::new());
    for primitive in &app.scene().primitives {
        let active = *transforms.last().unwrap();
        let shown = |rect: Rect| {
            active
                .affine
                .transform_rect_bounds(rect)
                .intersect(*clips.last().unwrap())
        };
        match primitive {
            Primitive::PushTransform(local) => transforms.push(active.compose_local(*local)),
            Primitive::PopTransform => {
                transforms.pop();
            }
            Primitive::PushClip(rect) | Primitive::PushClipRounded(rect, _) => {
                let clip = shown(*rect);
                clips.push(clip);
            }
            Primitive::PopClip => {
                clips.pop();
            }
            Primitive::Quad(quad) => quads.push(shown(quad.rect)),
            Primitive::Backdrop(backdrop) | Primitive::BackdropWithShadow { backdrop, .. } => {
                quads.push(shown(backdrop.rect))
            }
            #[cfg(feature = "slug")]
            Primitive::VectorPath(placed)
            | Primitive::VectorPathWithBorder { fill: placed, .. } => {
                let bounds = placed.path.bounds;
                let unit = placed.scale_px_per_unit;
                quads.push(shown(Rect::new(
                    Point::new(
                        placed.origin_px[0] + bounds.min.x * unit,
                        // Path space is y-up.
                        placed.origin_px[1] - bounds.max.y * unit,
                    ),
                    crate::Size::new(bounds.width() * unit, bounds.height() * unit),
                )));
            }
            Primitive::Text(text) => texts.push((text.content.clone(), shown(text.rect))),
            _ => {}
        }
    }
    (quads, texts)
}

fn scale(app: &App, id: NodeId) {
    let mut app = app.borrow_mut();
    let core = app.core().unwrap().clone();
    assert!(core.borrow_mut().tree_mut().set_scale(id, 0.5));
    app.rebuild_scene_from_tree();
}

fn close_to(a: Rect, b: Rect) -> bool {
    let of = |r: Rect| [r.origin.x, r.origin.y, r.size.width, r.size.height];
    of(a).iter().zip(of(b)).all(|(a, b)| (a - b).abs() < 0.01)
}

/// The element's bounds are a rectangle the frame painted.
fn assert_painted(app: &App, access: &AccessTree, want: AccessRole) {
    let (quads, _) = on_screen(app);
    let found = role(access, want);
    assert!(!found.is_empty(), "no {want:?}");
    for (_, node) in found {
        let bounds = rect(node.bounds);
        assert!(
            quads.iter().any(|&quad| close_to(quad, bounds)),
            "{want:?} {bounds:?} is not painted: {quads:?}"
        );
    }
}

/// Each row holds the middle of its painted label and is no taller than
/// `height`.
fn assert_rows_on_labels(app: &App, rows: &[(AccessTarget, AccessNode)], height: f32) {
    let (_, texts) = on_screen(app);
    assert!(!rows.is_empty());
    for (_, row) in rows {
        let bounds = rect(row.bounds);
        let name = row.name.as_deref().unwrap();
        assert!(
            texts.iter().any(|(text, painted)| {
                let middle = painted.center();
                text == name
                    && middle.x > bounds.origin.x
                    && middle.x < bounds.width_end()
                    && middle.y > bounds.origin.y
                    && middle.y < bounds.height_end()
            }),
            "{name} {bounds:?} is not on its label: {texts:?}"
        );
        assert!(bounds.size.height <= height, "{name} {bounds:?}");
    }
}

/// The first painted node that opens a menu.
fn menu_trigger(app: &App) -> NodeId {
    let app = app.borrow();
    let found = nodes_where(&app, |_| true).into_iter().find(|&id| {
        app.hit_test_entries().iter().any(|h| h.node == id)
            && mikui_core::components::overlay::is_trigger(app.core().unwrap().borrow().tree(), id)
    });
    found.expect("a menu trigger")
}

/// The middle of the node's hit region, where it is painted.
fn on_screen_center(app: &App, id: NodeId) -> Point {
    let app = app.borrow();
    let hit = app.hit_test_entries().iter().find(|h| h.node == id);
    let hit = hit.unwrap();
    hit.transform
        .map_or(hit.rect, |transform| {
            transform.transform_rect_bounds(hit.rect)
        })
        .center()
}

/// `overlay` in a view scaled to half, and that view's id.
fn scaled(overlay: impl Component + 'static) -> App {
    let app = shared_app(page(View::new().child(overlay)), WIDE);
    let view = nodes_where(&app.borrow(), |kind| matches!(kind, NodeKind::View(_)))[0];
    scale(&app, view);
    app
}

#[test]
fn a_tooltip_in_a_scaled_view_is_reported_where_it_is_painted() {
    for root in [false, true] {
        let app = if root {
            let app = shared_app(page(Tooltip::new("Hint").visible(true)), WIDE);
            let id = app.borrow().core().unwrap().borrow().tree().root();
            scale(&app, id);
            app
        } else {
            scaled(Tooltip::new("Hint").visible(true))
        };
        let access = read(&app);
        assert_painted(&app, &access, AccessRole::Tooltip);
        assert!(role(&access, AccessRole::Tooltip)[0].1.bounds.size.width < 50.);
    }
}

#[test]
fn an_automatic_tooltip_of_a_scaled_control_is_reported_where_it_is_painted() {
    let app = scaled(Tooltip::new("Saves it").trigger(Button::new("Save").on_press(|| {})));
    let save = button(&app.borrow(), "Save");
    assert!(tab_to(&mut app.borrow_mut(), save));
    app.borrow_mut().rebuild_scene_from_tree();
    assert_painted(&app, &read(&app), AccessRole::Tooltip);
}

#[test]
fn select_rows_in_a_scaled_view_are_reported_where_they_are_painted() {
    for scrolled in [false, true] {
        let app = if scrolled {
            // The list is clipped by a scroll area inside the scaled view.
            scaled(ScrollArea::new().class("h-48").child(long_select()))
        } else {
            scaled(long_select())
        };
        let id = custom(&app.borrow(), "select");
        let point = on_screen_center(&app, id);
        click_at(&mut app.borrow_mut(), point);
        let access = read(&app);
        let rows = context_rows(&access);
        assert_rows_on_labels(&app, &rows, 20.);
        assert_painted(&app, &access, AccessRole::ListBox);
        let (quads, _) = on_screen(&app);
        let control = rect(access.node(id.into()).unwrap().bounds);
        assert!(
            quads.iter().any(|&quad| close_to(quad, control)),
            "{control:?}"
        );
    }
}

#[test]
fn popups_of_scaled_owners_are_reported_where_they_are_painted() {
    // Context Menu.
    let app = scaled(context(3));
    let id = custom(&app.borrow(), "context_menu_trigger");
    let point = on_screen_center(&app, id);
    assert!(app.borrow_mut().handle_secondary_press(point));
    app.borrow_mut().rebuild_scene_from_tree();
    let access = read(&app);
    assert_painted(&app, &access, AccessRole::Menu);
    assert_rows_on_labels(&app, &context_rows(&access), 40.);

    // Menubar::menu.
    let app = scaled(menubar(3));
    open_menubar(&app);
    let access = read(&app);
    assert_painted(&app, &access, AccessRole::Menu);
    let rows: Vec<_> = context_rows(&access)
        .into_iter()
        .filter(|(target, _)| {
            access
                .parent_of(*target)
                .and_then(|parent| access.node(parent))
                .is_some_and(|parent| parent.role == AccessRole::Menu)
        })
        .collect();
    assert_rows_on_labels(&app, &rows, 40.);

    // Dropdown Menu and Menubar::dropdown.
    for bar in [false, true] {
        let entries = [MenuEntry::new("Copy"), MenuEntry::new("Paste")];
        let app = if bar {
            scaled(Menubar::new("Commands").dropdown(MenubarPanel::new("File").entries(entries)))
        } else {
            scaled(DropdownMenu::new(Button::new("File")).entries(entries))
        };
        let trigger = menu_trigger(&app);
        let point = on_screen_center(&app, trigger);
        click_at(&mut app.borrow_mut(), point);
        let access = read(&app);
        assert_painted(&app, &access, AccessRole::Menu);
        assert_rows_on_labels(&app, &menu_rows(&access), 40.);
    }
}

/// A list painted in the flow, clipped by a scroll area that is itself scaled.
#[test]
fn an_inline_select_clipped_inside_a_scaled_view_is_reported_where_it_is_painted() {
    let select = (0..30).fold(Select::new(), |select, index| {
        select.option(format!("Row {index}"))
    });
    let app = scaled(ScrollArea::new().class("h-48").child(select));
    let id = custom(&app.borrow(), "select");
    let point = on_screen_center(&app, id);
    click_at(&mut app.borrow_mut(), point);
    let access = read(&app);
    let rows = context_rows(&access);
    assert_rows_on_labels(&app, &rows, 20.);
    let list = rect(role(&access, AccessRole::ListBox)[0].1.bounds);
    // The scaled scroll area ends where its clip is painted.
    let clip = app
        .borrow()
        .scene()
        .primitives
        .iter()
        .find_map(|primitive| match primitive {
            Primitive::PushClipRounded(rect, _) | Primitive::PushClip(rect) => Some(*rect),
            _ => None,
        })
        .unwrap();
    let hit = app
        .borrow()
        .hit_test_entries()
        .iter()
        .find(|h| h.node == id)
        .cloned();
    let end = hit
        .and_then(|hit| hit.transform)
        .unwrap()
        .transform_rect_bounds(clip)
        .height_end();
    for (_, row) in &rows {
        assert!(
            rect(row.bounds).height_end() <= end + 0.01,
            "{:?} ends after {end}",
            row.bounds
        );
    }
    assert!((list.height_end() - end).abs() < 0.01, "{list:?} {end}");
}

/// The other nesting: the scale is inside the clip.
#[test]
fn an_inline_select_scaled_inside_a_scroll_area_is_clipped_as_painted() {
    let select = (0..6).fold(Select::new(), |select, index| {
        select.option(format!("Row {index}"))
    });
    let area = ScrollArea::new()
        .class("h-24")
        .child(View::new().child(select));
    let app = shared_app(page(area), WIDE);
    // The view around the select, inside the scroll area.
    let id = custom(&app.borrow(), "select");
    scale(&app, parent(&app, id));
    let point = on_screen_center(&app, id);
    click_at(&mut app.borrow_mut(), point);
    let access = read(&app);
    let rows = context_rows(&access);
    // The first row is whole; a later one may show only a sliver.
    assert_rows_on_labels(&app, &rows[..1], 20.);
    let clip = app
        .borrow()
        .scene()
        .primitives
        .iter()
        .find_map(|primitive| match primitive {
            Primitive::PushClipRounded(rect, _) | Primitive::PushClip(rect) => Some(*rect),
            _ => None,
        })
        .unwrap();
    let list = rect(role(&access, AccessRole::ListBox)[0].1.bounds);
    assert!(
        (list.height_end() - clip.height_end()).abs() < 0.01,
        "{list:?} {clip:?}"
    );
    for (_, row) in &rows {
        assert!(rect(row.bounds).height_end() <= clip.height_end() + 0.01);
    }
}

/// Windows and Linux route a focus request to a trigger the keyboard skips,
/// and it moves the bar's Tab stop there.
#[test]
fn a_focus_request_moves_the_menubar_stop_on_these_hosts() {
    use crate::app::retained_accessibility::{Owner, Surface};

    let app = app_with(
        Menubar::new("Commands")
            .dropdown(MenubarPanel::new("File").entries([MenuEntry::new("New")]))
            .dropdown(MenubarPanel::new("Edit").entries([MenuEntry::new("Undo")])),
    );
    let mut owner = Owner::new(app).expect("an owner");
    let surface = Surface {
        width: WIDE.0,
        height: WIDE.1,
        dpi_scale: 1.0,
    };
    let turn = |owner: &mut Owner| {
        owner
            .turn(
                surface,
                || {},
                |_| {},
                |_| true,
                |snapshot, _, _, providers| {
                    let edit = snapshot
                        .iter()
                        .find(|node| node.name.as_deref() == Some("Edit"))
                        .expect("the trigger");
                    let id = providers.ids[&edit.id];
                    (edit.focusable, id, snapshot.focus == edit.id)
                },
            )
            .expect("published")
    };
    let (focusable, id, focused) = turn(&mut owner);
    assert!(focusable && !focused);
    let providers = &owner.published.as_ref().unwrap().providers;
    let generation = providers.admissions.clone();
    owner.inbox.lock().unwrap().publish(providers);
    assert!(owner.inbox.lock().unwrap().enqueue(
        &generation,
        id,
        mikui_a11y::native::NativeAction::Focus
    ));
    let (focusable, _, focused) = turn(&mut owner);
    assert!(focusable && focused);
}

#[path = "overlay_accessibility_clip_tests.rs"]
pub(in crate::app) mod clips;

fn walked(app: &App) -> u32 {
    read(app);
    crate::walker::LAST_WALK.get().walked
}

/// A rebuild that captures no snapshot, between two owner frames, leaves a
/// cache the second one can use.
#[test]
fn an_owner_frame_after_a_plain_rebuild_reuses_what_it_painted() {
    for flush in [false, true] {
        let mut area = ScrollArea::new().class("h-32");
        for index in 0..12 {
            area = area.child(View::new().child(Text::new(format!("Line {index}"))));
        }
        let app = shared_app(Mikui::new().child(area), WIDE);
        read(&app);
        let id = app.borrow().scroll_area_ids()[0];
        if flush {
            // A setter that empties the cache.
            let system = app.borrow().text_system.clone();
            app.borrow_mut().set_text_system(system);
        }
        assert!(app.borrow_mut().scroll_area_by(id, 20.));
        let after_scroll = walked(&app);
        let unchanged = walked(&app);
        assert_eq!(after_scroll, unchanged, "flush {flush}");
    }
}

/// An app that never publishes a snapshot keeps no marks.
#[test]
fn a_plain_app_keeps_no_paint_marks() {
    let area = ScrollArea::new()
        .class("h-32")
        .child(View::new().child(Text::new("Line")));
    let app = app_of(Mikui::new().child(area), WIDE);
    assert_eq!(app.walk_cache.kept_marks(), (true, false));
}
