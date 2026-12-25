//! Combobox, Hover Card and Toast in the shared tree: painted bounds, focus,
//! clipping, hidden owners, modals and leaving (#1339).

use super::*;
use mikui_core::headless::toast::{ToastTarget, ToastVariant};
use mikui_runtime::view_geometry::ElementAttributes;

// ---------------------------------------------------------------- opening

fn editor(app: &App) -> NodeId {
    nodes_where(&app.borrow(), |k| matches!(k, NodeKind::TextField(_)))[0]
}

fn open_combo(app: &App) {
    let editor = editor(app);
    app.borrow_mut().focus_tab_stop(editor);
    app.borrow_mut().rebuild_scene_from_tree();
    arrow(app, KeyCode::ArrowDown);
}

/// A key the Combobox takes itself.
fn arrow(app: &App, code: KeyCode) {
    let mut app = app.borrow_mut();
    assert!(app.combobox_key(PhysicalKey::Code(code), false, false));
    app.rebuild_scene_from_tree();
}

fn hover_trigger(app: &App) -> NodeId {
    custom(&app.borrow(), "hover_card_trigger")
}

fn open_hover(app: &App) {
    let id = hover_trigger(app);
    focus_and_rest(&mut app.borrow_mut(), id);
}

fn card_of() -> HoverCard {
    HoverCard::new("Profile").content("Card body")
}

fn mount(app: &App) -> NodeId {
    custom(&app.borrow(), ToastViewport::TYPE_NAME)
}

fn push(app: &App, message: &str) {
    let mount = mount(app);
    let mut app = app.borrow_mut();
    app.push_toast(mount, ToastVariant::Success, message, None)
        .expect("a toast");
    app.update_frame();
    app.handle_render_outcome_for_redraw(crate::render::RenderOutcome::Drawn);
}

fn of_role(access: &AccessTree, want: AccessRole) -> (AccessTarget, AccessNode) {
    let mut found = role(access, want);
    assert_eq!(found.len(), 1, "{want:?}");
    found.remove(0)
}

fn options(access: &AccessTree) -> Vec<(AccessTarget, AccessNode)> {
    all(access, |node| {
        matches!(node.role, AccessRole::ListBoxOption(_))
    })
}

fn scene_texts(app: &App) -> Vec<(String, Rect)> {
    on_screen(app).1
}

/// Nothing of the three overlays is in the tree.
fn assert_gone(access: &AccessTree) {
    assert!(all(access, |node| matches!(
        node.role,
        AccessRole::ListBox | AccessRole::ListBoxOption(_) | AccessRole::Status
    ))
    .is_empty());
    assert!(all(access, |node| node.name.as_deref() == Some("Card body")).is_empty());
    for (target, _) in access.targets() {
        assert!(access.controls(target).is_none());
        assert!(access.active(target).is_none());
        assert_ne!(access.expanded(target), Some(true));
    }
}

fn assert_order(app: &App, access: &AccessTree) {
    let mut ranked: Vec<_> = access
        .iter()
        .filter_map(|node| Some((node.focus_order?, node.id)))
        .collect();
    ranked.sort_by_key(|&(rank, _)| rank);
    let ranked: Vec<_> = ranked.into_iter().map(|(_, id)| id).collect();
    assert_eq!(ranked, app.borrow().focus_order());
    assert!(access.targets().all(
        |(target, node)| matches!(target, AccessTarget::Node(_)) || node.focus_order.is_none()
    ));
}

// ---------------------------------------------------------------- bounds

/// The list and its rows are the popup the host painted, and each label is
/// inside its row.
fn assert_list_painted(app: &App, access: &AccessTree) {
    let painted = app.borrow().comboboxes.measure_popup();
    let list = of_role(access, AccessRole::ListBox).1;
    assert_near(&[rect(list.bounds)], &[painted[0].1]);
    let enabled: Vec<_> = options(access)
        .iter()
        .filter(|(_, node)| !node.disabled)
        .map(|(_, node)| rect(node.bounds))
        .collect();
    let rows: Vec<_> = painted[1..].iter().map(|(_, rect)| *rect).collect();
    assert_near(&enabled, &rows);
    let labels = scene_texts(app);
    let found = options(access);
    assert!(!found.is_empty());
    for (_, row) in found {
        let bounds = rect(row.bounds);
        let name = row.name.as_deref().unwrap();
        assert!(
            labels
                .iter()
                .any(|(text, painted)| text == name && holds(bounds, *painted)),
            "{name} is not painted in {bounds:?}"
        );
    }
}

/// The group is the painted card and its text the painted text.
fn assert_card_painted(app: &App, access: &AccessTree) {
    let text = of_role_named(access, AccessRole::StaticText, "Card body").1;
    let labels = scene_texts(app);
    let painted = labels.iter().find(|(t, _)| t == "Card body").unwrap().1;
    assert_near(&[rect(text.bounds)], &[painted]);
    let trigger = AccessTarget::Node(hover_trigger(app));
    let group = access.controls(trigger).expect("a card");
    let bounds = rect(access.node(group).unwrap().bounds);
    let (quads, _) = on_screen(app);
    assert!(
        quads.iter().any(|&quad| close_to(quad, bounds)),
        "{bounds:?} {quads:?}"
    );
    assert!(holds(bounds, painted));
}

fn of_role_named(access: &AccessTree, want: AccessRole, name: &str) -> (AccessTarget, AccessNode) {
    all(access, |node| {
        node.role == want && node.name.as_deref() == Some(name)
    })
    .pop()
    .unwrap_or_else(|| panic!("no {want:?} {name}"))
}

/// Each toast and button is where it is painted and where it takes a press.
fn assert_toasts_painted(app: &App, access: &AccessTree) {
    let mount = mount(app);
    let app_ref = app.borrow();
    let layout = app_ref.toast_stack(mount).unwrap().layout();
    let hit = |want: fn(&ToastTarget) -> bool| -> Vec<Rect> {
        layout
            .hit_regions
            .iter()
            .filter(|hit| want(&hit.target))
            .map(|hit| hit.rect)
            .collect()
    };
    let bounds = |found: Vec<(AccessTarget, AccessNode)>| -> Vec<Rect> {
        found.iter().map(|(_, node)| rect(node.bounds)).collect()
    };
    let rows = hit(|t| matches!(t, ToastTarget::MarkRead(_)));
    assert!(!rows.is_empty());
    assert_near(&bounds(role(access, AccessRole::Status)), &rows);
    let named = |name: &str| bounds(all(access, |node| node.name.as_deref() == Some(name)));
    assert_near(&named("Mark read"), &rows);
    assert_near(
        &named("Minimise"),
        &hit(|t| matches!(t, ToastTarget::ToggleMinimise(_))),
    );
    assert_near(
        &named("Dismiss"),
        &hit(|t| matches!(t, ToastTarget::Dismiss(_))),
    );
    drop(app_ref);
    let (quads, _) = on_screen(app);
    for row in rows {
        assert!(quads.iter().any(|&quad| close_to(quad, row)), "{row:?}");
    }
}

fn long_combo() -> Combobox {
    (0..30).fold(Combobox::new("Fruit"), |combo, index| {
        combo.item(format!("Row {index}"))
    })
}

fn padded(lines: usize, child: impl Component + 'static) -> View {
    let mut view = View::new();
    for index in 0..lines {
        view = view.child(Text::new(format!("Line {index}")));
    }
    view.child(child)
}

fn scrolled_page(child: impl Component + 'static) -> App {
    let mut area = ScrollArea::new().class("h-64").child(padded(4, child));
    for index in 0..12 {
        area = area.child(Text::new(format!("More {index}")));
    }
    let app = shared_app(Mikui::new().child(area), WIDE);
    read(&app);
    let id = app.borrow().scroll_area_ids()[0];
    assert!(app.borrow_mut().scroll_area_by(id, 40.));
    app
}

/// A view scaled around the overlay.
fn scaled_page(child: impl Component + 'static) -> App {
    let app = shared_app(
        page(View::new().child(View::new().class("h-64 shrink-0").child(child))),
        WIDE,
    );
    let wrapper = nodes_where(&app.borrow(), |k| matches!(k, NodeKind::View(_)))[0];
    scale(&app, wrapper);
    app
}

#[test]
fn a_combobox_list_is_where_it_is_painted() {
    // At rest, on a scrolled page, and moved above its editor to stay in the
    // window.
    for app in [
        shared_app(page(fruit()), WIDE),
        scrolled_page(fruit()),
        shared_app(Mikui::new().child(padded(6, fruit())), (300, 190)),
    ] {
        open_combo(&app);
        let access = read(&app);
        assert_list_painted(&app, &access);
        let control = access.node(editor(&app).into()).unwrap();
        let list = of_role(&access, AccessRole::ListBox).1;
        assert!(control.bounds.size.height > 0.);
        assert!(rect(list.bounds).height_end() <= app.borrow().scene().viewport.height);
    }
    // The small window puts the list above.
    let app = shared_app(Mikui::new().child(padded(6, fruit())), (300, 190));
    open_combo(&app);
    let access = read(&app);
    let control = rect(access.node(editor(&app).into()).unwrap().bounds);
    let list = rect(of_role(&access, AccessRole::ListBox).1.bounds);
    assert!(list.origin.y < control.origin.y, "{list:?} {control:?}");
}

#[test]
fn a_scrolled_combobox_list_keeps_the_painted_rows_and_their_identity() {
    let app = shared_app(page(long_combo()), WIDE);
    open_combo(&app);
    let first = read(&app);
    let before = options(&first);
    assert!(before.len() < 30, "rows scrolled out are absent");
    for _ in 0..before.len() {
        arrow(&app, KeyCode::ArrowDown);
    }
    let second = read(&app);
    assert_list_painted(&app, &second);
    let after = options(&second);
    assert!(after
        .iter()
        .any(|(target, node)| first.node(*target).is_some_and(|old| old.name == node.name)));
    assert!(after
        .iter()
        .any(|(target, _)| first.node(*target).is_none()));
    assert!(all(&second, |node| node.name.as_deref() == Some("Row 0")).is_empty());
}

#[test]
fn a_combobox_under_a_scaled_view_is_where_it_is_painted() {
    let app = scaled_page(fruit());
    let id = editor(&app);
    open_combo(&app);
    let access = read(&app);
    assert_list_painted(&app, &access);
    let control = rect(access.node(id.into()).unwrap().bounds);
    let (quads, _) = on_screen(&app);
    assert!(
        quads.iter().any(|&quad| close_to(quad, control)),
        "{control:?} {quads:?}"
    );
}

#[test]
fn a_hover_card_is_where_it_is_painted() {
    // At rest, on a scrolled page, moved above its trigger and in from the
    // right, and from a scaled view.
    let right = View::new()
        .class("flex flex-row")
        .child(View::new().class("w-95 shrink-0"))
        .child(card_of());
    for app in [
        shared_app(page(card_of()), WIDE),
        scrolled_page(card_of()),
        shared_app(Mikui::new().child(padded(6, right)), (440, 210)),
        scaled_page(card_of()),
    ] {
        open_hover(&app);
        let access = read(&app);
        assert_card_painted(&app, &access);
    }
}

#[test]
fn a_toast_is_where_it_is_painted() {
    let apps = [
        shared_app(page(ToastViewport::default()), WIDE),
        scrolled_page(ToastViewport::default()),
        // Narrower than a toast, which shrinks to stay in the window.
        shared_app(page(ToastViewport::default()), (200, 400)),
        scaled_page(ToastViewport::default()),
    ];
    for app in apps {
        push(&app, "First");
        push(&app, "Second");
        let access = read(&app);
        assert_toasts_painted(&app, &access);
        // Newest first, as painted.
        let names: Vec<_> = role(&access, AccessRole::Status)
            .into_iter()
            .map(|(_, node)| node.name.unwrap())
            .collect();
        assert_eq!(names, ["Second", "First"]);
    }
}

// ---------------------------------------------------------------- behaviour

#[test]
fn combobox_focus_relations_highlight_and_closing() {
    let app = shared_app(page(fruit()), WIDE);
    let closed = read(&app);
    let id = editor(&app);
    let control = AccessTarget::Node(id);
    assert_eq!(closed.expanded(control), Some(false));
    assert_eq!(closed.value(control), Some(""));
    assert_gone(&closed);
    assert_order(&app, &closed);

    open_combo(&app);
    let open = read(&app);
    let list = of_role(&open, AccessRole::ListBox).0;
    assert_eq!(open.expanded(control), Some(true));
    assert_eq!(open.controls(control), Some(list));
    let apple = of_role_named(&open, AccessRole::ListBoxOption(false), "Apple").0;
    assert_eq!(open.active(control), Some(apple));
    assert_eq!(open.active(list), Some(apple));
    assert_order(&app, &open);
    arrow(&app, KeyCode::ArrowDown);
    let next = read(&app);
    let banana = of_role_named(&next, AccessRole::ListBoxOption(false), "Banana").0;
    assert_eq!(next.active(control), Some(banana));

    arrow(&app, KeyCode::Enter);
    let chosen = read(&app);
    assert_eq!(chosen.value(control), Some("Banana"));
    assert_eq!(chosen.expanded(control), Some(false));
    assert_gone(&chosen);
    assert_order(&app, &chosen);
    arrow(&app, KeyCode::ArrowDown);
    let again = read(&app);
    of_role_named(&again, AccessRole::ListBoxOption(true), "Banana");
    key(&app, KeyCode::Escape);
    assert_gone(&read(&app));
}

#[test]
fn a_multiple_combobox_marks_each_chosen_option() {
    let appearance = mikui_core::components::combobox::ComboboxAppearance {
        nova: true,
        multiple: true,
        ..Default::default()
    };
    let app = shared_app(page(fruit().appearance(appearance).values([0, 2])), WIDE);
    open_combo(&app);
    let access = read(&app);
    let selected: Vec<_> = options(&access)
        .into_iter()
        .map(|(_, node)| node.role == AccessRole::ListBoxOption(true))
        .collect();
    assert_eq!(selected, [true, false, true]);
    // This renderer paints no chip and no remove button.
    assert_eq!(
        all(&access, |node| node.role == AccessRole::Button).len(),
        1
    );
}

#[test]
fn an_empty_combobox_list_says_why() {
    let app = shared_app(page(Combobox::new("Fruit").empty_message("Nothing")), WIDE);
    open_combo(&app);
    let access = read(&app);
    let message = of_role_named(&access, AccessRole::StaticText, "Nothing").1;
    let labels = scene_texts(&app);
    let painted = labels.iter().find(|(t, _)| t == "Nothing").unwrap().1;
    assert!(holds(rect(message.bounds), painted));
    assert!(options(&access).is_empty());
}

#[test]
fn a_hover_card_is_a_group_of_its_trigger_that_takes_no_focus() {
    let app = shared_app(page(card_of()), WIDE);
    let closed = read(&app);
    let trigger = AccessTarget::Node(hover_trigger(&app));
    assert_eq!(closed.expanded(trigger), Some(false));
    assert_eq!(closed.controls(trigger), None);
    assert_gone(&closed);
    assert_order(&app, &closed);

    open_hover(&app);
    let open = read(&app);
    let group = open.controls(trigger).expect("a card");
    assert_eq!(open.node(group).unwrap().role, AccessRole::Group);
    assert_eq!(open.parent_of(group), Some(trigger));
    assert_eq!(open.expanded(trigger), Some(true));
    assert_eq!(open.children_of(group).len(), 1);
    assert_eq!(
        app.borrow().interaction.focused_node,
        Some(hover_trigger(&app))
    );
    assert!(role(&open, AccessRole::Dialog).is_empty());
    assert_order(&app, &open);

    key(&app, KeyCode::Escape);
    let after = read(&app);
    assert_gone(&after);
    assert_order(&app, &after);
}

#[test]
fn toasts_take_no_focus_and_leave_with_their_buttons() {
    let app = shared_app(page(ToastViewport::default()), WIDE);
    let order = app.borrow().focus_order();
    push(&app, "Saved");
    let first = read(&app);
    assert_order(&app, &first);
    assert_eq!(app.borrow().focus_order(), order);
    // The page stays.
    named(&first, "After");
    let (status, node) = of_role(&first, AccessRole::Status);
    assert_eq!(node.description.as_deref(), Some("Success"));
    let children: Vec<_> = first
        .children_of(status)
        .into_iter()
        .map(|child| first.node(child).unwrap().name.clone().unwrap())
        .collect();
    assert_eq!(children, ["Mark read", "Minimise", "Dismiss"]);

    // The same toast keeps its address when another one moves it.
    push(&app, "Newer");
    let second = read(&app);
    assert_eq!(
        of_role_named(&second, AccessRole::Status, "Saved").0,
        status
    );
    let mount = mount(&app);
    let actions: Vec<_> = {
        let app = app.borrow();
        let stack = app.toast_stack(mount).unwrap();
        stack
            .stack()
            .active()
            .iter()
            .map(|toast| stack.action(ToastTarget::Dismiss(toast.id)))
            .collect()
    };
    for action in actions {
        assert!(app.borrow_mut().apply_toast(action));
    }
    app.borrow_mut().update_frame();
    assert_gone(&read(&app));
    push(&app, "Saved");
    assert_ne!(of_role(&read(&app), AccessRole::Status).0, status);
}

#[test]
fn a_declared_alert_is_published_as_one() {
    let app = shared_app(page(ToastViewport::default()), WIDE);
    let id = mount(&app);
    let core = app.borrow().core().unwrap().clone();
    core.borrow_mut()
        .tree_mut()
        .set_presentation(id, ElementAttributes(vec![("role", "alert".into())]));
    push(&app, "Failed");
    let access = read(&app);
    of_role_named(&access, AccessRole::Alert, "Failed");
    assert!(role(&access, AccessRole::Status).is_empty());
}

// ---------------------------------------------------------------- left out

fn set(app: &App, id: NodeId, aria_hidden: bool) {
    let core = app.borrow().core().unwrap().clone();
    let mut core = core.borrow_mut();
    let tree = core.tree_mut();
    if aria_hidden {
        tree.set_presentation(id, ElementAttributes(vec![("aria-hidden", "true".into())]));
    } else {
        tree.set_class(id, "hidden").unwrap();
    }
}

fn parent(app: &App, id: NodeId) -> NodeId {
    let app = app.borrow();
    let core = app.core().unwrap().borrow();
    core.tree().get(id).unwrap().parent.unwrap()
}

fn assert_absent(access: &AccessTree) {
    assert_gone(access);
    for name in ["Fruit", "Profile", "Saved", "Mark read", "Dismiss", "Apple"] {
        assert!(
            all(access, |node| node.name.as_deref() == Some(name)).is_empty(),
            "{name}"
        );
    }
}

#[test]
fn a_hidden_owner_or_ancestor_publishes_nothing() {
    for ancestor in [false, true] {
        // An open overlay of each kind, then the attribute.
        let app = shared_app(page(View::new().child(fruit())), WIDE);
        open_combo(&app);
        let mut id = custom(&app.borrow(), "combobox");
        if ancestor {
            id = parent(&app, id);
        }
        set(&app, id, true);
        app.borrow_mut().rebuild_scene_from_tree();
        assert_absent(&read(&app));

        let app = shared_app(page(View::new().child(card_of())), WIDE);
        open_hover(&app);
        let mut id = hover_trigger(&app);
        if ancestor {
            id = parent(&app, parent(&app, id));
        }
        set(&app, id, true);
        app.borrow_mut().rebuild_scene_from_tree();
        assert_absent(&read(&app));

        let app = shared_app(page(View::new().child(ToastViewport::default())), WIDE);
        let mut id = mount(&app);
        if ancestor {
            id = parent(&app, id);
        }
        set(&app, id, true);
        push(&app, "Saved");
        assert_absent(&read(&app));
    }
    // A hidden preview content keeps its trigger.
    let app = shared_app(page(card_of()), WIDE);
    let content = mikui_core::components::hover_card::content_id_of(
        app.borrow().core().unwrap().borrow().tree(),
        hover_trigger(&app),
    )
    .unwrap();
    set(&app, content, true);
    open_hover(&app);
    let access = read(&app);
    let trigger = named(&access, "Profile").0;
    assert_eq!(access.expanded(trigger), Some(true));
    assert_eq!(access.controls(trigger), None);
    assert!(role(&access, AccessRole::Group).is_empty());
    assert!(all(&access, |node| node.name.as_deref() == Some("Card body")).is_empty());
    // Not painted, so not published.
    let app = shared_app(page(View::new().child(ToastViewport::default())), WIDE);
    let id = mount(&app);
    set(&app, parent(&app, id), false);
    push(&app, "Saved");
    assert_absent(&read(&app));
}

// ---------------------------------------------------------------- modals

/// The renderer opens no Combobox list while a Dialog is open, so the one
/// inside it is published closed.
#[test]
fn a_combobox_inside_a_dialog_stays_with_it_and_its_toasts_are_covered() {
    let core = page(
        Dialog::new("Edit", "Edit profile")
            .description("Change it")
            .child(fruit()),
    )
    .child(ToastViewport::default());
    let app = shared_app(core, WIDE);
    push(&app, "Saved");
    assert!(!role(&read(&app), AccessRole::Status).is_empty());
    let trigger = custom(&app.borrow(), "alert_dialog_trigger");
    click(&mut app.borrow_mut(), trigger);
    assert!(app.borrow().has_open_alert_dialog());
    let id = editor(&app);
    app.borrow_mut().focus_tab_stop(id);
    assert!(!app
        .borrow_mut()
        .combobox_key(PhysicalKey::Code(KeyCode::ArrowDown), false, false));
    app.borrow_mut().update_frame();
    app.borrow_mut()
        .handle_render_outcome_for_redraw(crate::render::RenderOutcome::Drawn);
    let access = read(&app);
    let control = access.node(id.into()).expect("the editor");
    assert_eq!(control.role, AccessRole::ComboBox);
    assert_eq!(control.name.as_deref(), Some("Fruit"));
    assert_eq!(access.expanded(id.into()), Some(false));
    assert_eq!(access.controls(id.into()), None);
    assert_order(&app, &access);
    assert!(all(&access, |node| node.name.as_deref() == Some("After")).is_empty());
    // No toast is painted over an alert dialog surface, so none is published.
    assert!(role(&access, AccessRole::Status).is_empty());
    assert!(!scene_texts(&app).iter().any(|(text, _)| text == "Saved"));
}

/// A modal Drawer covers the page, not the toasts: they are painted above it
/// and take the pointer there.
#[test]
fn toasts_above_a_modal_drawer_are_published_as_the_pointer_reaches_them() {
    let core = page(
        Drawer::new(Button::new("Open"), "Settings")
            .child(fruit())
            .close(Button::new("Done")),
    )
    .child(ToastViewport::default());
    let app = shared_app(core, WIDE);
    let trigger = button(&app.borrow(), "Open");
    click(&mut app.borrow_mut(), trigger);
    push(&app, "Saved");
    let access = read(&app);
    assert!(all(&access, |node| node.name.as_deref() == Some("After")).is_empty());
    assert_toasts_painted(&app, &access);
    let dismiss = rect(
        of_role_named(&access, AccessRole::Button, "Dismiss")
            .1
            .bounds,
    );
    {
        let mut app = app.borrow_mut();
        let at = dismiss.center();
        app.pointer
            .update_cursor_raw(f64::from(at.x), f64::from(at.y));
        for state in [
            crate::platform::ElementState::Pressed,
            crate::platform::ElementState::Released,
        ] {
            assert!(app.route_toast_mouse(crate::platform::DeviceId::dummy(), Some(state)));
        }
        app.update_frame();
    }
    assert!(role(&read(&app), AccessRole::Status).is_empty());
    // A Combobox inside the Drawer stays with it.
    open_combo(&app);
    let access = read(&app);
    assert_list_painted(&app, &access);
    assert_order(&app, &access);
}

#[test]
fn the_page_stays_behind_overlays_that_do_not_cover_it() {
    use mikui_core::components::Popover;
    for app in [
        shared_app(page(Popover::new("Open", "Details")), WIDE),
        shared_app(
            page(Drawer::new(Button::new("Open"), "Details").modal(false)),
            WIDE,
        ),
    ] {
        let trigger = button(&app.borrow(), "Open");
        click(&mut app.borrow_mut(), trigger);
        let access = read(&app);
        assert!(scene_texts(&app).iter().any(|(text, _)| text == "Details"));
        named(&access, "After");
    }
}

// ---------------------------------------------------------------- clipping

/// A popup painted outside the clip that cuts its trigger is published whole.
#[test]
fn painted_popups_of_a_cut_trigger_are_published_as_painted() {
    for nesting in [
        Nesting::Unscaled,
        Nesting::ScaledAroundCard,
        Nesting::ScaledInsideCard,
        Nesting::CardInScrollArea,
        Nesting::ScrollAreaInCard,
    ] {
        let app = unscaled(nesting, half_cut(nesting), fruit());
        open_combo(&app);
        scale_as(&app, nesting);
        let open = app.borrow().comboboxes.measure_popup();
        let access = read(&app);
        assert!(!open.is_empty(), "{nesting:?}");
        assert_list_painted(&app, &access);

        let app = unscaled(nesting, half_cut(nesting), card_of());
        open_hover(&app);
        scale_as(&app, nesting);
        let access = read(&app);
        assert_card_painted(&app, &access);

        let app = clipped(nesting, half_cut(nesting), ToastViewport::default());
        push(&app, "Saved");
        let access = read(&app);
        // A toast floats above the page: no card cuts it.
        assert_toasts_painted(&app, &access);
    }
}

/// With its trigger wholly clipped, no list opens and a preview is dismissed.
#[test]
fn a_wholly_clipped_trigger_has_no_popup() {
    for nesting in [Nesting::Unscaled, Nesting::CardInScrollArea] {
        let app = unscaled(nesting, BELOW, fruit());
        let id = editor(&app);
        assert!(tab_to(&mut app.borrow_mut(), id));
        key(&app, KeyCode::ArrowDown);
        let access = read(&app);
        assert!(app.borrow().comboboxes.measure_popup().is_empty());
        assert!(role(&access, AccessRole::ListBox).is_empty(), "{nesting:?}");
        assert_eq!(access.controls(id.into()), None);
        assert_order(&app, &access);

        let app = unscaled(nesting, BELOW, card_of());
        let id = hover_trigger(&app);
        assert!(tab_to(&mut app.borrow_mut(), id));
        app.borrow_mut().update_hover_cards(Instant::now());
        let later = Instant::now() + Duration::from_secs(4);
        app.borrow_mut().update_hover_cards(later);
        app.borrow_mut().rebuild_scene_from_tree();
        let access = read(&app);
        assert_gone(&access);
        assert_eq!(access.node(id.into()).unwrap().bounds.size.height, 0.);
        assert_order(&app, &access);
    }
}

/// The host paints these popups apart from their trigger, which a scale can
/// move out of its card.
#[test]
fn a_popup_stays_when_its_trigger_is_clipped_away() {
    let wrapper = View::new().class("h-40 shrink-0").child(fruit());
    let app = shared_app(page(card("h-12", wrapper)), WIDE);
    open_combo(&app);
    let view = parent_of_first(&app, Nesting::ScaledInsideCard);
    scale(&app, view);
    assert!(!app.borrow().comboboxes.measure_popup().is_empty());
    let access = read(&app);
    let id = editor(&app);
    assert_eq!(access.node(id.into()).unwrap().bounds.size.height, 0.);
    assert_list_painted(&app, &access);
    assert!(access.active(id.into()).is_some());
    assert_order(&app, &access);
    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    assert_eq!(appkit_focus(&app).as_deref(), Some("Apple"));

    // With no row to highlight, the list takes the report.
    let wrapper = View::new()
        .class("h-40 shrink-0")
        .child(Combobox::new("Fruit").item_disabled("Apple"));
    let app = shared_app(page(card("h-12", wrapper)), WIDE);
    open_combo(&app);
    let view = parent_of_first(&app, Nesting::ScaledInsideCard);
    scale(&app, view);
    let access = read(&app);
    assert!(access.active(editor(&app).into()).is_none());
    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    assert_eq!(appkit_focus(&app).as_deref(), Some("Fruit"));
    assert!(!role(&access, AccessRole::ListBox).is_empty());

    let wrapper = View::new().class("h-40 shrink-0").child(card_of());
    let app = shared_app(page(card("h-12", wrapper)), WIDE);
    open_hover(&app);
    let view = parent_of_first(&app, Nesting::ScaledInsideCard);
    scale(&app, view);
    let access = read(&app);
    let trigger = access.node(hover_trigger(&app).into()).unwrap();
    assert_eq!(trigger.bounds.size.height, 0.);
    assert_card_painted(&app, &access);
    let card = access.controls(hover_trigger(&app).into());
    assert!(card.is_some());
    assert_eq!(access.active(hover_trigger(&app).into()), card);
    assert_order(&app, &access);
    // The card is unnamed, so the report is checked by role.
    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    {
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let (nodes, _, focus) = crate::app::appkit_accessibility::measure_nodes(
            &app.borrow(),
            walk.expect("a presented frame"),
        )
        .expect("a plan");
        let focused = nodes.into_iter().find(|node| Some(node.id) == focus);
        let focused = focused.expect("a focus report");
        assert_eq!(focused.role, mikui_native::appkit::AccessibilityRole::Group);
    }
}

#[cfg(all(target_os = "macos", feature = "appkit-host"))]
fn appkit_focus(app: &App) -> Option<String> {
    let (_, walk) = WgpuApp::update_owner_frame(app, || {}, || {});
    let (nodes, _, focus) = crate::app::appkit_accessibility::measure_nodes(
        &app.borrow(),
        walk.expect("a presented frame"),
    )
    .expect("a plan");
    let focused = nodes.into_iter().find(|node| Some(node.id) == focus)?;
    focused.name
}

/// A trigger behind the corner of a rounded mask, under a scale, is not
/// painted and so has no bounds.
#[test]
fn a_trigger_behind_a_rounded_corner_has_no_bounds() {
    let check = |child: Box<dyn Fn() -> View>, name: &str| {
        for change in [false, true] {
            let row = View::new()
                .class("flex flex-row w-[700px] shrink-0")
                .child(View::new().class("w-95 shrink-0"))
                .child(child());
            let area = ScrollArea::new()
                .class("h-96 w-96")
                .child(View::new().class("h-95 shrink-0"))
                .child(row);
            let app = shared_app(page(area), WIDE);
            if change {
                let root = app.borrow().core().unwrap().borrow().tree().root();
                scale(&app, root);
            }
            let access = read(&app);
            let found = all(&access, |node| node.name.as_deref() == Some(name));
            assert_eq!(found.len(), 1, "{name}");
            assert_eq!(found[0].1.bounds.size.height, 0., "{name} {change}");
        }
    };
    check(
        Box::new(|| View::new().class("w-40").child(fruit())),
        "Fruit",
    );
    check(Box::new(|| View::new().child(card_of())), "Profile");
}

#[path = "overlay_accessibility_panel_tests.rs"]
pub(in crate::app) mod panels;
