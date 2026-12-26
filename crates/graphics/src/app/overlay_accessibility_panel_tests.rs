//! Panels made of nodes: Dialog, both Alert Dialog forms, Drawer, mobile
//! Sidebar, Popover, a pressed Hover Card and Navigation Menu (#1339).

use super::*;

/// The window is too short for one option, so no list is painted: the editor
/// is not said to be expanded, while the model stays open for the keyboard.
#[test]
fn a_combobox_without_a_painted_list_is_closed() {
    let app = shared_app(page(fruit()), (400, 62));
    open_combo(&app);
    assert!(app.borrow().comboboxes.measure_popup().is_empty());
    let id = editor(&app);
    let open = |app: &App| {
        let app = app.borrow();
        let core = app.core().unwrap().borrow();
        crate::app::combobox::owner(core.tree(), id).is_some_and(|(_, state)| state.model.is_open())
    };
    assert!(open(&app), "the model is open");
    let access = read(&app);
    assert_eq!(access.expanded(id.into()), Some(false));
    assert_eq!(access.controls(id.into()), None);
    assert!(role(&access, AccessRole::ListBox).is_empty());
    key(&app, KeyCode::Escape);
    assert!(!open(&app), "Escape still dismisses it");
}

// ---------------------------------------------------------------- forms

#[derive(Clone, Copy, Debug, PartialEq)]
enum Form {
    Dialog,
    AlertDialog,
    SizedAlertDialog,
    Drawer,
    PlainDrawer,
    Popover,
    AnchoredPopover,
    Preview,
    Navigation,
}

const FORMS: [Form; 9] = [
    Form::Dialog,
    Form::AlertDialog,
    Form::SizedAlertDialog,
    Form::Drawer,
    Form::PlainDrawer,
    Form::Popover,
    Form::AnchoredPopover,
    Form::Preview,
    Form::Navigation,
];

impl Form {
    fn modal(self) -> bool {
        matches!(
            self,
            Form::Dialog | Form::AlertDialog | Form::SizedAlertDialog | Form::Drawer
        )
    }

    fn role(self) -> AccessRole {
        match self {
            Form::AlertDialog | Form::SizedAlertDialog => AccessRole::AlertDialog,
            Form::Preview | Form::Navigation => AccessRole::Group,
            _ => AccessRole::Dialog,
        }
    }

    /// The name of the panel and of its trigger.
    fn names(self) -> (&'static str, &'static str) {
        match self {
            Form::Dialog => ("Edit profile", "Edit"),
            Form::AlertDialog | Form::SizedAlertDialog => ("Delete it?", "Delete"),
            Form::Drawer | Form::PlainDrawer => ("Settings", "Open"),
            Form::Popover | Form::AnchoredPopover => ("Details", "Info"),
            Form::Preview => ("Person", "Profile"),
            Form::Navigation => ("Learn", "Learn"),
        }
    }
}

/// Run `$use` with the component of `$form`.
macro_rules! with_form {
    ($form:expr, $component:ident => $use:expr) => {
        match $form {
            Form::Dialog => {
                let $component = mikui_core::components::Dialog::new("Edit", "Edit profile")
                    .description("Change it")
                    .child(Text::new("Body copy"))
                    .footer_button(Button::new("Save").on_press(|| {}));
                $use
            }
            Form::AlertDialog => {
                let $component = confirm();
                $use
            }
            Form::SizedAlertDialog => {
                let $component = confirm().size(AlertDialogSize::Default);
                $use
            }
            Form::Drawer => {
                let $component = drawer(true);
                $use
            }
            Form::PlainDrawer => {
                let $component = drawer(false);
                $use
            }
            Form::Popover => {
                let $component = mikui_core::components::Popover::new("Info", "Details")
                    .child(Text::new("Body copy"))
                    .child(Button::new("Apply").on_press(|| {}));
                $use
            }
            Form::AnchoredPopover => {
                let $component = mikui_core::components::Popover::with_trigger(Button::new("Info"))
                    .title("Details")
                    .description("Describes it")
                    .child(Button::new("Apply").on_press(|| {}));
                $use
            }
            Form::Preview => {
                let $component = preview().open_on_press(true);
                $use
            }
            Form::Navigation => {
                let $component = learn();
                $use
            }
        }
    };
}

fn at_rest(form: Form, size: (u32, u32)) -> App {
    with_form!(form, c => shared_app(page(c), size))
}

fn trigger_of(app: &App, form: Form) -> NodeId {
    let app = app.borrow();
    match form {
        Form::Dialog | Form::AlertDialog | Form::SizedAlertDialog => {
            custom(&app, "alert_dialog_trigger")
        }
        Form::Drawer
        | Form::PlainDrawer
        | Form::Popover
        | Form::AnchoredPopover
        | Form::Preview => button(&app, form.names().1),
        Form::Navigation => {
            let core = app.core().unwrap().borrow();
            nodes_where(&app, |k| matches!(k, NodeKind::View(_)))
                .into_iter()
                .find(|&id| mikui_core::components::overlay::is_trigger(core.tree(), id))
                .expect("a navigation trigger")
        }
    }
}

fn press(app: &App, id: NodeId) {
    let point = on_screen_center(app, id);
    click_at(&mut app.borrow_mut(), point);
    read(app);
}

fn open(app: &App, form: Form) -> NodeId {
    let trigger = trigger_of(app, form);
    press(app, trigger);
    trigger
}

/// The open panel of `trigger`, with the address it has.
fn panel(access: &AccessTree, trigger: NodeId, form: Form) -> (AccessTarget, AccessNode) {
    let found = all(access, |node| {
        node.role == form.role() && node.name.as_deref() == Some(form.names().0)
    });
    assert_eq!(found.len(), 1, "{form:?}: one panel");
    let (target, node) = found[0].clone();
    if form.modal() {
        // A trigger outside an open modal is out of scope, as the page is.
        assert!(access.node(trigger.into()).is_none(), "{form:?}");
    } else {
        assert_eq!(access.expanded(trigger.into()), Some(true), "{form:?}");
        assert_eq!(access.controls(trigger.into()), Some(target), "{form:?}");
    }
    (target, node)
}

fn below(access: &AccessTree, root: AccessTarget) -> Vec<(AccessTarget, AccessNode)> {
    access
        .targets()
        .filter(|(target, _)| {
            std::iter::successors(access.parent_of(*target), |&at| access.parent_of(at))
                .any(|at| at == root)
        })
        .map(|(target, node)| (target, node.clone()))
        .collect()
}

/// The panel is a rectangle of the frame, and its words are inside what shows.
fn assert_panel_painted(app: &App, access: &AccessTree, trigger: NodeId, form: Form) {
    let (target, node) = panel(access, trigger, form);
    let bounds = rect(node.bounds);
    let (quads, texts) = on_screen(app);
    // An Alert Dialog with no size is a box of the page, which draws nothing
    // of its own: its layout, cut and moved as its buttons are.
    if form == Form::AlertDialog {
        let expected = inline_rect(app, target.owner());
        assert!(
            close_to(bounds, expected),
            "{form:?} {bounds:?} is not {expected:?}"
        );
    } else {
        assert!(
            quads.iter().any(|&quad| close_to(quad, bounds)),
            "{form:?} {bounds:?} is not painted: {quads:?}"
        );
    }
    let mut words = 0;
    for (_, node) in below(access, target) {
        let shown = rect(node.bounds);
        if !matches!(node.role, AccessRole::StaticText | AccessRole::Heading(_))
            || shown.size.height <= 0.
        {
            continue;
        }
        let name = node.name.as_deref().unwrap();
        assert!(
            texts.iter().any(|(text, painted)| {
                text == name && close_to(shown.intersect(*painted), *painted)
            }),
            "{form:?} {name} is not painted in {shown:?}: {texts:?}"
        );
        words += 1;
    }
    assert!(words > 0, "{form:?}");
}

/// The layout box of `panel` under the clip and transform of a button in it.
fn inline_rect(app: &App, panel: NodeId) -> Rect {
    let app = app.borrow();
    let core = app.core().unwrap().borrow();
    let frame = node_frame(&app, panel).expect("laid out");
    let hit = app
        .hit_test_entries()
        .iter()
        .find(|hit| mikui_core::components::overlay::contains(core.tree(), panel, hit.node))
        .expect("a painted button");
    let shown = hit.clip_rect.map_or(frame, |clip| frame.intersect(clip));
    hit.transform
        .map_or(shown, |transform| transform.transform_rect_bounds(shown))
}

/// Nothing of the panel is left.
fn assert_no_panel(access: &AccessTree, form: Form) {
    assert!(role(access, AccessRole::Dialog).is_empty(), "{form:?}");
    assert!(role(access, AccessRole::AlertDialog).is_empty(), "{form:?}");
    for name in [
        "Body copy",
        "Follow",
        "Apply",
        "Documentation",
        "Save",
        "Done",
        "Continue",
    ] {
        assert!(
            all(access, |node| node.name.as_deref() == Some(name)
                && node.bounds.size.height > 0.)
            .is_empty(),
            "{form:?} {name}"
        );
    }
    for (target, _) in access.targets() {
        assert!(access.controls(target).is_none(), "{form:?}");
        assert_ne!(access.expanded(target), Some(true), "{form:?}");
    }
}

// ---------------------------------------------------------------- bounds

#[test]
fn panels_are_where_they_are_painted() {
    for form in FORMS {
        // At rest, narrow and short (moved to stay in the window), on a
        // scrolled page and in a scaled view.
        for (_host, app) in [
            ("rest", at_rest(form, WIDE)),
            ("narrow", at_rest(form, NARROW)),
            ("short", at_rest(form, (330, 260))),
            ("scrolled", with_form!(form, c => scrolled_page(c))),
            ("scaled", with_form!(form, c => scaled_page(c))),
        ] {
            let trigger = open(&app, form);
            let access = read(&app);
            assert_panel_painted(&app, &access, trigger, form);
            assert_order(&app, &access);
        }
    }
}

/// The tree of the very first frame after `change`.
fn frame_after(app: &App, change: impl FnOnce()) -> AccessTree {
    let (_, walk) = WgpuApp::update_owner_frame(app, || {}, change);
    let walk = walk.expect("a presented frame");
    let app = app.borrow();
    let core = app.core().unwrap().borrow();
    published_tree(&app, core.tree(), &walk)
}

/// A panel as high as its content: in its first frame, and in the first frame
/// after the content grew.
#[test]
fn a_panel_follows_the_height_of_its_content() {
    let narrow = [
        Form::Drawer,
        Form::PlainDrawer,
        Form::Dialog,
        Form::SizedAlertDialog,
        Form::AnchoredPopover,
    ]
    .map(|form| (form, at_rest(form, NARROW)));
    // The same Drawer, centered from 768px.
    let centered = drawer(true).wide_side(mikui_core::headless::surface::Edge::Center);
    let centered = (Form::Drawer, shared_app(page(centered), WIDE));
    for (form, app) in narrow.into_iter().chain([centered]) {
        let trigger = trigger_of(&app, form);
        let point = on_screen_center(&app, trigger);
        let access = frame_after(&app, || {
            let mut app = app.borrow_mut();
            app.handle_mouse_press(point, Instant::now());
            app.handle_mouse_release(point);
        });
        assert_panel_painted(&app, &access, trigger, form);
        let (target, before) = panel(&access, trigger, form);
        // Where the content of the panel is: its body, its description, or
        // its own box.
        let named_below = |name: &str| {
            below(&access, target)
                .into_iter()
                .find(|(_, node)| node.name.as_deref() == Some(name))
                .map(|(text, _)| text.owner())
        };
        let body = named_below("Body copy");
        let description = named_below("This is final");
        let grown = frame_after(&app, || {
            let app = app.borrow();
            let core = app.core().unwrap().clone();
            let mut core = core.borrow_mut();
            let tree = core.tree_mut();
            if let Some(description) = description {
                // An alert dialog takes no content: its description grows.
                assert!(tree.set_text(description, &"This cannot be undone. ".repeat(12)));
            } else {
                let parent = body.map_or(target.owner(), |text| {
                    tree.get(text).unwrap().parent.unwrap()
                });
                for index in 0..3 {
                    let variant = mikui_runtime::TextVariant::Body;
                    tree.push_text(parent, format!("Added {index}"), variant, "")
                        .unwrap();
                }
            }
        });
        for access in [grown, read(&app)] {
            assert_panel_painted(&app, &access, trigger, form);
            let (_, after) = panel(&access, trigger, form);
            assert!(
                after.bounds.size.height > before.bounds.size.height,
                "{form:?} {:?} {:?}",
                before.bounds,
                after.bounds
            );
        }
    }
}

/// Where each element of a panel is, after the panel's own content scrolled.
#[test]
fn a_scrolled_panel_reports_what_shows() {
    for form in [
        Form::Drawer,
        Form::AnchoredPopover,
        Form::Preview,
        Form::Navigation,
    ] {
        let app = at_rest(form, (400, 240));
        let trigger = open(&app, form);
        let before = read(&app);
        let (target, _) = panel(&before, trigger, form);
        let area = {
            let app = app.borrow();
            let core = app.core().unwrap().borrow();
            let tree = core.tree();
            app.scroll_area_ids()
                .into_iter()
                .find(|&id| mikui_core::components::overlay::contains(tree, target.owner(), id))
                .expect("a scroll area in the panel")
        };
        {
            let app = app.borrow();
            let core = app.core().unwrap().clone();
            let mut core = core.borrow_mut();
            let tree = core.tree_mut();
            let mut inside = tree
                .get(area)
                .unwrap()
                .children
                .first()
                .copied()
                .unwrap_or(area);
            if let Some(&deeper) = tree.get(inside).unwrap().children.first() {
                if matches!(tree.get(inside).unwrap().kind, NodeKind::View(_))
                    && matches!(tree.get(deeper).unwrap().kind, NodeKind::View(_))
                    && form == Form::Drawer
                {
                    inside = deeper;
                }
            }
            for index in 0..12 {
                let variant = mikui_runtime::TextVariant::Body;
                tree.push_text(inside, format!("Added {index}"), variant, "")
                    .unwrap();
            }
        }
        app.borrow_mut().rebuild_scene_from_tree();
        assert!(app.borrow_mut().scroll_area_by(area, 60.), "{form:?}");
        app.borrow_mut().rebuild_scene_from_tree();
        let access = read(&app);
        assert_panel_painted(&app, &access, trigger, form);
        let clips = painted_clips(&app);
        for (_, node) in below(&access, panel(&access, trigger, form).0) {
            let bounds = rect(node.bounds);
            if bounds.size.width > 0. && bounds.size.height > 0. {
                let (target, _) = panel(&access, trigger, form);
                let outer = rect(access.node(target).unwrap().bounds);
                assert!(
                    holds(outer, bounds),
                    "{form:?} {bounds:?} {outer:?} {clips:?}"
                );
            }
        }
    }
}

/// AppKit takes the bounds of the shared tree for everything in a panel.
#[cfg(all(target_os = "macos", feature = "appkit-host"))]
#[test]
fn appkit_places_panel_content_where_the_shared_tree_does() {
    for form in FORMS {
        for (host, app) in [
            ("rest", at_rest(form, WIDE)),
            ("short", at_rest(form, (400, 240))),
            ("scrolled", with_form!(form, c => scrolled_page(c))),
            ("scaled", with_form!(form, c => scaled_page(c))),
        ] {
            let trigger = open(&app, form);
            let area = app.borrow().scroll_area_ids().last().copied();
            if let Some(area) = area {
                if host == "short" {
                    app.borrow_mut().scroll_area_by(area, 30.);
                }
            }
            app.borrow_mut().rebuild_scene_from_tree();
            let access = read(&app);
            let (target, _) = panel(&access, trigger, form);
            let (nodes, _, _) = measured(&app);
            let scale = f64::from(app.borrow().ui_scale());
            let mut checked = 0;
            for (element, node) in below(&access, target) {
                if !matches!(element, AccessTarget::Node(_)) {
                    continue;
                }
                // The panel's own group shares its title's name.
                let Some(native) = nodes.iter().find(|native| {
                    node.name.is_some()
                        && native.name == node.name
                        && native.role != mikui_native::appkit::AccessibilityRole::Group
                        && (native.role == mikui_native::appkit::AccessibilityRole::StaticText)
                            == matches!(node.role, AccessRole::StaticText | AccessRole::Heading(_))
                }) else {
                    continue;
                };
                let want = [
                    node.bounds.origin.x,
                    node.bounds.origin.y,
                    node.bounds.size.width,
                    node.bounds.size.height,
                ]
                .map(|value| f64::from(value) * scale);
                assert!(
                    native
                        .bounds
                        .iter()
                        .zip(want)
                        .all(|(a, b)| (a - b).abs() < 0.01),
                    "{form:?} {host} {:?} {:?} {want:?}",
                    node.name,
                    native.bounds
                );
                checked += 1;
            }
            assert!(checked > 0, "{form:?} {host}");
        }
    }
}

#[cfg(all(target_os = "macos", feature = "appkit-host"))]
type Measured = (
    Vec<mikui_native::appkit::AccessibilityNode>,
    std::collections::HashMap<u64, mikui_native::appkit::AccessibilityValue>,
    Option<u64>,
);

#[cfg(all(target_os = "macos", feature = "appkit-host"))]
fn measured(app: &App) -> Measured {
    let (_, walk) = WgpuApp::update_owner_frame(app, || {}, || {});
    let (nodes, values, focus) = super::super::super::super::appkit_accessibility::measure_nodes(
        &app.borrow(),
        walk.expect("a presented frame"),
    )
    .expect("an AppKit plan");
    (nodes, values, focus)
}

// ---------------------------------------------------------------- behaviour

#[test]
fn panels_are_related_to_their_triggers_and_leave() {
    for form in FORMS {
        let app = at_rest(form, WIDE);
        let closed = read(&app);
        let trigger = trigger_of(&app, form);
        assert_eq!(closed.expanded(trigger.into()), Some(false), "{form:?}");
        assert_eq!(closed.controls(trigger.into()), None, "{form:?}");
        assert_no_panel(&closed, form);
        assert_order(&app, &closed);
        // Focus is on the page's order only.
        let targets: Vec<_> = closed.targets().map(|(target, _)| target).collect();
        assert_eq!(
            targets,
            read(&app)
                .targets()
                .map(|(target, _)| target)
                .collect::<Vec<_>>()
        );

        open(&app, form);
        let access = read(&app);
        let (target, _) = panel(&access, trigger, form);
        assert_eq!(
            panel(&read(&app), trigger, form).0,
            target,
            "{form:?}: stable"
        );
        assert_order(&app, &access);
        // The page is there behind a panel that is not modal.
        let page = all(&access, |node| node.name.as_deref() == Some("After"));
        assert_eq!(page.is_empty(), form.modal(), "{form:?}");
        // Tab keeps the report on app.focus_order().
        app.borrow_mut().apply_tab_press(false);
        app.borrow_mut().rebuild_scene_from_tree();
        assert_order(&app, &read(&app));

        key(&app, KeyCode::Escape);
        let after = read(&app);
        assert_no_panel(&after, form);
        assert_order(&app, &after);
    }
}

#[test]
fn a_hidden_panel_publishes_nothing() {
    for form in FORMS {
        for aria_hidden in [true, false] {
            // The owner of the panel, then an ancestor of the owner.
            for ancestor in [false, true] {
                let app = with_form!(form, c => shared_app(
                    page(View::new().child(View::new().child(c))),
                    WIDE,
                ));
                let trigger = open(&app, form);
                panel(&read(&app), trigger, form);
                let mut hide = parent(&app, trigger);
                if ancestor {
                    hide = parent(&app, hide);
                }
                set(&app, hide, aria_hidden);
                app.borrow_mut().rebuild_scene_from_tree();
                let access = read(&app);
                assert!(
                    all(&access, |node| node.name.as_deref() == Some(form.names().0)
                        || node.name.as_deref() == Some(form.names().1))
                    .is_empty(),
                    "{form:?} {aria_hidden} {ancestor}"
                );
                assert_no_panel(&access, form);
            }
        }
    }
}

// ---------------------------------------------------------------- clipping

#[test]
fn panel_triggers_under_a_card_end_at_its_edge() {
    for form in FORMS {
        for nesting in [
            Nesting::Unscaled,
            Nesting::ScaledAroundCard,
            Nesting::ScaledInsideCard,
            Nesting::CardInScrollArea,
            Nesting::ScrollAreaInCard,
        ] {
            let app = with_form!(form, c => clipped(nesting, half_cut(nesting), c));
            let trigger = trigger_of(&app, form);
            // The card masks with its rounded corners, under the scale too.
            assert!(app
                .borrow()
                .scene()
                .primitives
                .iter()
                .any(|primitive| { matches!(primitive, Primitive::PushClipRounded(..)) }));
            for _ in 0..2 {
                app.borrow_mut().rebuild_scene_from_tree();
                let bounds = rect(read(&app).node(trigger.into()).unwrap().bounds);
                let end = clip_end(&app, nesting);
                assert!(
                    bounds.size.height > 0. && (bounds.height_end() - end).abs() < 0.01,
                    "{form:?} {nesting:?} {bounds:?} does not end at {end}"
                );
            }
            let app = with_form!(form, c => clipped(nesting, BELOW, c));
            let trigger = trigger_of(&app, form);
            let access = read(&app);
            assert_eq!(
                access.node(trigger.into()).unwrap().bounds.size.height,
                0.,
                "{form:?} {nesting:?}"
            );
        }
    }
}

/// The panel is painted over what clips its trigger, and is reported where it
/// is painted.
#[test]
fn panels_opened_from_a_card_are_reported_where_they_are_painted() {
    for form in FORMS {
        for nesting in [
            Nesting::Unscaled,
            Nesting::ScaledAroundCard,
            Nesting::ScaledInsideCard,
            Nesting::CardInScrollArea,
            Nesting::ScrollAreaInCard,
        ] {
            // Opened before the scale, as a press is tested inside it.
            let app = with_form!(form, c => unscaled(nesting, "h-48", c));
            let trigger = open(&app, form);
            scale_as(&app, nesting);
            let access = read(&app);
            let found = all(&access, |node| {
                node.role == form.role() && node.name.as_deref() == Some(form.names().0)
            });
            assert_eq!(found.len(), 1, "{form:?} {nesting:?}");
            let bounds = rect(found[0].1.bounds);
            let (quads, texts) = on_screen(&app);
            if bounds.size.width > 0. && bounds.size.height > 0. {
                assert_panel_painted(&app, &access, trigger, form);
            } else {
                assert!(
                    texts
                        .iter()
                        .filter(|(text, _)| text == form.names().0 && form != Form::Navigation)
                        .all(|(_, shown)| shown.size.height <= 0. || shown.size.width <= 0.),
                    "{form:?} {nesting:?} {quads:?}"
                );
            }
        }
    }
}

/// The trigger leaves its card while the panel stays: the panel is published,
/// and focus is still reported.
#[test]
fn a_panel_stays_when_its_trigger_is_clipped_away() {
    for form in [
        Form::PlainDrawer,
        Form::Popover,
        Form::AnchoredPopover,
        Form::Preview,
        Form::Navigation,
    ] {
        let app = with_form!(form, c => shared_app(
            page(Card::new().spacing(4).class("h-48").child(View::new()).child(c)),
            WIDE,
        ));
        let trigger = open(&app, form);
        // The card's first child, beside the branch that holds the trigger.
        let spacer = {
            let mut at = trigger;
            loop {
                let above = parent(&app, at);
                let app = app.borrow();
                let core = app.core().unwrap().borrow();
                let node = core.tree().get(above).unwrap();
                if matches!(node.kind, NodeKind::Card(_)) {
                    break node.children[0];
                }
                at = above;
            }
        };
        {
            let app = app.borrow();
            let core = app.core().unwrap().clone();
            core.borrow_mut()
                .tree_mut()
                .set_class(spacer, "h-64 shrink-0")
                .unwrap();
        }
        app.borrow_mut().rebuild_scene_from_tree();
        let access = read(&app);
        assert_eq!(
            access.node(trigger.into()).unwrap().bounds.size.height,
            0.,
            "{form:?}: the trigger is clipped away"
        );
        // `Popover::new` paints nothing for a trigger that is off screen.
        if !on_screen(&app)
            .1
            .iter()
            .any(|(text, _)| text == form.names().0)
            && form == Form::Popover
        {
            assert!(all(&access, |node| node.name.as_deref() == Some("Apply")
                && node.bounds.size.height > 0.)
            .is_empty());
            continue;
        }
        let (target, node) = panel(&access, trigger, form);
        assert!(node.bounds.size.height > 0., "{form:?}");
        assert!(!below(&access, target).is_empty(), "{form:?}");
        assert_order(&app, &access);
        #[cfg(all(target_os = "macos", feature = "appkit-host"))]
        {
            let (nodes, _, focus) = measured(&app);
            let focused = nodes.iter().find(|node| Some(node.id) == focus);
            let focused = focused.unwrap_or_else(|| panic!("{form:?}: no focus: {nodes:?}"));
            // The trigger has left the screen; what holds focus is shown.
            assert!(focused.bounds[2] > 0. && focused.bounds[3] > 0., "{form:?}");
            assert!(nodes
                .iter()
                .any(|node| node.name.as_deref() == Some(form.names().0)));
            if form != Form::Navigation {
                assert!(nodes
                    .iter()
                    .all(|node| node.name.as_deref() != Some(form.names().1)));
            }
        }
    }
}

// ---------------------------------------------------------------- no title

/// The one panel of `role` after the trigger is pressed.
fn untitled(app: App, trigger: &str, role_of: AccessRole) -> AccessNode {
    let id = match trigger {
        "" => custom(&app.borrow(), "alert_dialog_trigger"),
        label => button(&app.borrow(), label),
    };
    press(&app, id);
    let access = read(&app);
    let found = role(&access, role_of);
    assert_eq!(found.len(), 1, "{role_of:?}");
    found[0].1.clone()
}

#[test]
fn no_name_is_made_up_for_a_panel_without_a_title() {
    use mikui_core::components::{Dialog, Drawer, HoverCard, Popover};
    let node = untitled(
        shared_app(page(Dialog::new("Edit", "").description("Change it")), WIDE),
        "",
        AccessRole::Dialog,
    );
    assert_eq!(
        (node.name, node.description),
        (None, Some("Change it".into()))
    );
    // A description never becomes the name, with or without media.
    let described = || AlertDialog::new("Delete").description("This is final");
    for alert in [
        described(),
        described().size(AlertDialogSize::Default),
        described().media(mikui_core::components::Icon::from_document(
            fixture::check_document(),
            mikui_core::components::icon::IconLabel::Decorative,
        )),
    ] {
        let node = untitled(shared_app(page(alert), WIDE), "", AccessRole::AlertDialog);
        assert_eq!(node.name, None);
        assert_eq!(node.description, Some("This is final".into()));
    }
    let node = untitled(
        shared_app(page(Drawer::new(Button::new("Open"), "")), WIDE),
        "Open",
        AccessRole::Dialog,
    );
    assert_eq!(node.name, None);
    let card = HoverCard::with_trigger(Button::new("Profile"))
        .content("Card body")
        .open_delay(Duration::ZERO)
        .open_on_press(true);
    // A preview without a heading and a `Popover::with_trigger` without a
    // title declare a label of their own, and a declared label is kept.
    let node = untitled(shared_app(page(card), WIDE), "Profile", AccessRole::Group);
    assert_eq!(node.name, Some("Profile".into()));
    let popover = Popover::with_trigger(Button::new("Info")).child(Text::new("Body copy"));
    let node = untitled(shared_app(page(popover), WIDE), "Info", AccessRole::Dialog);
    assert_eq!(node.name, Some("Info".into()));
}

/// The words of a panel inside a panel, open or not, describe only that one.
#[test]
fn a_panel_is_not_described_by_one_inside_it() {
    use mikui_core::components::Drawer;
    let inner = Drawer::new(Button::new("More"), "Inner").description("Inner words");
    let outer = Drawer::new(Button::new("Open"), "Outer").child(inner);
    let app = shared_app(page(outer), WIDE);
    let node = untitled(app.clone(), "Open", AccessRole::Dialog);
    assert_eq!((node.name, node.description), (Some("Outer".into()), None));
    let node = untitled(app, "More", AccessRole::Dialog);
    assert_eq!(
        (node.name, node.description),
        (Some("Inner".into()), Some("Inner words".into()))
    );
}

/// The media of an Alert Dialog is neither its name nor its description.
#[test]
fn an_alert_dialog_with_media_keeps_its_title() {
    for sized in [false, true] {
        let mut alert = confirm().media(mikui_core::components::Icon::from_document(
            fixture::check_document(),
            mikui_core::components::icon::IconLabel::Decorative,
        ));
        if sized {
            alert = alert.size(AlertDialogSize::Default);
        }
        let node = untitled(shared_app(page(alert), WIDE), "", AccessRole::AlertDialog);
        assert_eq!(node.name, Some("Delete it?".into()), "sized: {sized}");
        assert_eq!(
            node.description,
            Some("This is final".into()),
            "sized: {sized}"
        );
    }
}

// ---------------------------------------------------------------- the rest

/// The centered and side Drawers and the mobile Sidebar: closed, painted and
/// gone.
#[test]
fn a_centered_drawer_and_a_mobile_sidebar_open_and_leave() {
    let centered = || {
        let drawer = drawer(true).wide_side(mikui_core::headless::surface::Edge::Center);
        let app = shared_app(page(drawer), WIDE);
        let trigger = button(&app.borrow(), "Open");
        (app, trigger, "Settings")
    };
    let sidebar = || {
        let navigation = View::new().child(Button::new("Home").on_press(|| {}));
        let mut app = crate::Mikui::new()
            .unwrap()
            .with_sidebar(crate::sidebar::WgpuSidebar::new(
                "Navigation",
                navigation,
                Text::new("Content"),
            ))
            .into_app();
        app.set_surface_size(NARROW.0, NARROW.1, 1.0);
        app.rebuild_scene_from_tree();
        let trigger = app.sidebar.as_ref().unwrap().trigger;
        (Rc::new(RefCell::new(app)), trigger, "Navigation")
    };
    // The side form, which an application's tree uses where a Sheet would be.
    let side = || {
        let drawer = drawer(true).side(mikui_core::headless::surface::Edge::Right);
        let app = shared_app(page(drawer), WIDE);
        let trigger = button(&app.borrow(), "Open");
        (app, trigger, "Settings")
    };
    for (app, trigger, name) in [centered(), side(), sidebar()] {
        let closed = read(&app);
        assert_eq!(closed.expanded(trigger.into()), Some(false), "{name}");
        assert_eq!(closed.controls(trigger.into()), None, "{name}");
        assert!(role(&closed, AccessRole::Dialog).is_empty(), "{name}");
        press(&app, trigger);
        let access = read(&app);
        let found = role(&access, AccessRole::Dialog);
        assert_eq!(found.len(), 1, "{name}");
        assert_eq!(found[0].1.name.as_deref(), Some(name));
        assert_painted(&app, &access, AccessRole::Dialog);
        assert_order(&app, &access);
        key(&app, KeyCode::Escape);
        let after = read(&app);
        assert!(role(&after, AccessRole::Dialog).is_empty(), "{name}");
        assert_eq!(after.expanded(trigger.into()), Some(false), "{name}");
        assert_order(&app, &after);
    }
}

// ---------------------------------------------------------------- links

/// Nothing in this renderer follows a Navigation Menu link, so none offers a
/// press.
#[test]
fn a_click_or_enter_on_a_navigation_link_does_nothing() {
    let app = at_rest(Form::Navigation, WIDE);
    let trigger = open(&app, Form::Navigation);
    let access = read(&app);
    let link = named(&access, "Examples").0.owner();
    assert!(access.node(link.into()).unwrap().actions.is_empty());
    let hit = app
        .borrow()
        .hit_test_entries()
        .iter()
        .find(|hit| hit.node == link)
        .map(|hit| hit.action);
    assert_eq!(hit, Some(None));
    let painted = |app: &App| texts(&app.borrow());
    for enter in [false, true] {
        let before = painted(&app);
        if enter {
            app.borrow_mut().focus_tab_stop(link);
            app.borrow_mut().rebuild_scene_from_tree();
            assert_eq!(app.borrow().interaction.focused_node, Some(link));
            key(&app, KeyCode::Enter);
        } else {
            press(&app, link);
        }
        assert_eq!(painted(&app), before, "enter {enter}");
        panel(&read(&app), trigger, Form::Navigation);
    }
}

// ---------------------------------------------------------------- mounted

/// A mounted Navigation Menu in the slot that `wrap` places.
fn mounted(wrap: impl FnOnce(View) -> Mikui) -> (App, NodeId) {
    use mikui_core::headless::{NavigationItem, NavigationLink, NavigationMenu as Model};
    let app = shared_app(wrap(View::new().class("shrink-0")), WIDE);
    let slot = {
        let app = app.borrow();
        nodes_where(&app, |k| matches!(k, NodeKind::View(_)))
            .into_iter()
            .find(|&id| {
                let core = app.core().unwrap().borrow();
                let node = core.tree().get(id).unwrap();
                node.children.is_empty() && format!("{:?}", node.class).contains("shrink-0")
            })
            .expect("the slot")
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
    (app, menu)
}

fn assert_controls_painted(app: &App, access: &AccessTree, menu: NodeId) {
    let controls: Vec<_> = {
        let app = app.borrow();
        let core = app.core().unwrap().borrow();
        core.tree().get(menu).unwrap().children.clone()
    };
    let mut shown = 0;
    for control in controls {
        let Some(node) = access.node(control.into()) else {
            continue;
        };
        let app = app.borrow();
        let Some(hit) = app
            .hit_test_entries()
            .iter()
            .find(|hit| hit.node == control)
        else {
            continue;
        };
        let clipped = hit
            .clip_rect
            .map_or(hit.rect, |clip| hit.rect.intersect(clip));
        let painted = hit.transform.map_or(clipped, |transform| {
            transform.transform_rect_bounds(clipped)
        });
        assert!(
            close_to(rect(node.bounds), painted),
            "{:?} {:?} is not {painted:?}",
            node.name,
            node.bounds
        );
        shown += 1;
    }
    assert!(shown > 0);
}

#[test]
fn a_mounted_menu_is_related_painted_and_gone() {
    let rest = mounted(page);
    let scrolled = {
        let mounted = mounted(|slot| {
            let mut area = ScrollArea::new().class("h-64").child(padded(4, slot));
            for index in 0..12 {
                area = area.child(Text::new(format!("More {index}")));
            }
            Mikui::new().child(area)
        });
        let area = mounted.0.borrow().scroll_area_ids()[0];
        assert!(mounted.0.borrow_mut().scroll_area_by(area, 40.));
        mounted.0.borrow_mut().rebuild_scene_from_tree();
        mounted
    };
    let scaled = {
        let mounted = mounted(|slot| page(View::new().child(View::new().child(slot))));
        let wrapper = nodes_where(&mounted.0.borrow(), |k| matches!(k, NodeKind::View(_)))[0];
        scale(&mounted.0, wrapper);
        mounted
    };
    let cut = mounted(|slot| page(card("h-14", slot)));
    for (host, (app, menu)) in [
        ("rest", rest),
        ("scrolled", scrolled),
        ("scaled", scaled),
        ("cut", cut),
    ] {
        let trigger = {
            let app = app.borrow();
            let core = app.core().unwrap().borrow();
            core.tree().get(menu).unwrap().children[0]
        };
        let closed = read(&app);
        assert_eq!(closed.expanded(trigger.into()), Some(false), "{host}");
        assert_eq!(closed.controls(trigger.into()), None, "{host}");
        assert_controls_painted(&app, &closed, menu);
        let point = on_screen_center(&app, trigger);
        let point = match host {
            // Only its top is inside the card.
            "cut" => {
                let top = app
                    .borrow()
                    .hit_test_entries()
                    .iter()
                    .find(|h| h.node == trigger)
                    .unwrap()
                    .rect
                    .origin
                    .y;
                Point::new(point.x, top + 2.)
            }
            _ => point,
        };
        click_at(&mut app.borrow_mut(), point);
        let open = read(&app);
        assert_eq!(open.expanded(trigger.into()), Some(true), "{host}");
        assert_eq!(open.controls(trigger.into()), Some(menu.into()), "{host}");
        if host != "cut" {
            assert_controls_painted(&app, &open, menu);
            named(&open, "Documentation");
        }
        assert_order(&app, &open);
        key(&app, KeyCode::Escape);
        let after = read(&app);
        assert!(
            all(&after, |node| node.name.as_deref() == Some("Documentation")
                && node.bounds.size.height > 0.)
            .is_empty(),
            "{host}"
        );
        assert_eq!(after.expanded(trigger.into()), Some(false), "{host}");
        assert_eq!(after.controls(trigger.into()), None, "{host}");
    }
}

// ---------------------------------------------------------------- corners

/// A trigger behind the corner of a rounded mask is not painted, scaled or not.
#[test]
fn a_trigger_behind_a_rounded_corner_stays_out() {
    for form in FORMS {
        for scaled in [false, true] {
            let app = with_form!(form, c => {
                let row = View::new()
                    .class("flex flex-row w-[700px] shrink-0")
                    .child(View::new().class("w-95 shrink-0"))
                    .child(View::new().class("w-64 shrink-0").child(c));
                let area = ScrollArea::new()
                    .class("h-96 w-96")
                    .child(View::new().class("h-95 shrink-0"))
                    .child(row);
                shared_app(page(area), WIDE)
            });
            let trigger = trigger_of(&app, form);
            if scaled {
                let root = app.borrow().core().unwrap().borrow().tree().root();
                scale(&app, root);
            }
            let clip = painted_clips(&app)[0];
            let shown = {
                let app = app.borrow();
                let frame = node_frame(&app, trigger).expect("laid out");
                let hit = app.hit_test_entries().iter().find(|h| h.node == trigger);
                hit.and_then(|hit| hit.transform)
                    .map_or(frame, |t| t.transform_rect_bounds(frame))
                    .intersect(clip)
            };
            assert!(
                shown.size.width <= 2. || shown.size.height <= 2.,
                "{form:?} {scaled} {shown:?}"
            );
            let access = read(&app);
            let bounds = access.node(trigger.into()).unwrap().bounds.size;
            assert!(
                bounds.width <= 0. || bounds.height <= 0.,
                "{form:?} {scaled} {bounds:?}"
            );
            #[cfg(all(target_os = "macos", feature = "appkit-host"))]
            {
                let (nodes, _, _) = measured(&app);
                assert!(
                    nodes
                        .iter()
                        .all(|node| node.name.as_deref() != Some(form.names().1)),
                    "{form:?} {scaled}: {nodes:?}"
                );
            }
        }
    }
}

/// The size of the element of the first control `find` takes.
fn size_of(app: &App, find: fn(&WgpuApp) -> NodeId) -> (f32, f32) {
    let id = find(&app.borrow());
    let access = read(app);
    let node = access.node(id.into()).expect("a published control");
    (node.bounds.size.width, node.bounds.size.height)
}

/// A panel that holds a control keeps the bounds the control's own step gave:
/// an inline Select list is not part of its trigger.
#[test]
fn a_control_in_a_panel_keeps_its_own_bounds() {
    use mikui_core::components::{
        ContextMenu, Dialog, DropdownMenu, HoverCard, MenuEntry, Menubar, MenubarPanel, Popover,
        Select, TextField, Tooltip,
    };
    type Find = fn(&WgpuApp) -> NodeId;
    type Open = fn(&App, NodeId);
    fn select() -> Select {
        Select::new().option("Apple").option("Plum")
    }
    fn field(app: &WgpuApp) -> NodeId {
        nodes_where(app, |k| matches!(k, NodeKind::TextField(_)))[0]
    }
    let by_press: Open = |app, id| press(app, id);
    // A click only focuses a Combobox editor.
    let by_arrow: Open = |app, id| {
        let mut app = app.borrow_mut();
        app.focus_tab_stop(id);
        app.rebuild_scene_from_tree();
        app.combobox_key(PhysicalKey::Code(KeyCode::ArrowDown), false, false);
        app.rebuild_scene_from_tree();
    };
    let by_secondary: Open = |app, id| {
        let point = on_screen_center(app, id);
        let mut app = app.borrow_mut();
        app.handle_secondary_press(point);
        app.rebuild_scene_from_tree();
    };
    let by_focus: Open = |app, id| {
        app.borrow_mut().focus_tab_stop(id);
        app.borrow_mut().rebuild_scene_from_tree();
    };
    // `shut` lists the hosts the control does not open in: 0 is the Drawer,
    // 1 the Dialog, 2 the Popover.
    let run = |name: &str,
               put: &dyn Fn(u8) -> App,
               bare: App,
               find: Find,
               open: Option<(Open, &[u8])>| {
        let want = size_of(&bare, find);
        for host in 0..3 {
            let app = put(host);
            let opener = {
                let app = app.borrow();
                match host {
                    1 => custom(&app, "alert_dialog_trigger"),
                    _ => button(&app, "Host"),
                }
            };
            press(&app, opener);
            let closed = size_of(&app, find);
            assert_eq!(closed.1, want.1, "{name}, host {host}");
            let Some((open, shut)) = open else { continue };
            let id = find(&app.borrow());
            open(&app, id);
            let access = read(&app);
            let shown = match name {
                // Its preview and its bubble are parts, not an expanded state.
                "tooltip" => !role(&access, AccessRole::Tooltip).is_empty(),
                _ => access.expanded(id.into()) == Some(true),
            };
            assert_eq!(shown, !shut.contains(&host), "{name}, host {host}");
            if shown {
                assert_eq!(size_of(&app, find), closed, "{name} open, host {host}");
            }
        }
    };
    macro_rules! case {
        ($name:literal, $control:expr, $find:expr, $open:expr) => {
            run(
                $name,
                &|host| {
                    let core = match host {
                        0 => page(Drawer::new(Button::new("Host"), "Host").child($control)),
                        1 => page(Dialog::new("Host", "Host").child($control)),
                        _ => page(Popover::new("Host", "Host").child($control)),
                    };
                    shared_app(core, WIDE)
                },
                shared_app(page($control), WIDE),
                $find,
                $open,
            )
        };
    }
    let select_of: Find = |app| custom(app, "select");
    case!("select", select(), select_of, Some((by_press, &[])));
    case!("native select", Select::native("Fruit"), select_of, None);
    case!("combobox", fruit(), field, Some((by_arrow, &[1])));
    case!("text field", TextField::new("abc"), field, None);
    case!(
        "context menu",
        ContextMenu::new("Target").item("Copy"),
        |app| custom(app, "context_menu_trigger"),
        Some((by_secondary, &[1]))
    );
    case!(
        "hover card",
        HoverCard::new("Profile").content("Card"),
        |app| custom(app, "hover_card_trigger"),
        // Resting on it opens no preview inside a panel.
        None
    );
    case!(
        "dropdown",
        DropdownMenu::new(Button::new("Menu")).entries([MenuEntry::new("Copy")]),
        |app| button(app, "Menu"),
        Some((by_press, &[2]))
    );
    case!(
        "tooltip",
        Tooltip::new("Saves it").trigger(Button::new("Save").on_press(|| {})),
        |app| button(app, "Save"),
        Some((by_focus, &[]))
    );
    case!(
        "menubar",
        Menubar::new("Commands")
            .dropdown(MenubarPanel::new("File").entries([MenuEntry::new("New")])),
        |app| nodes_where(app, |k| matches!(k, NodeKind::View(_)))
            .into_iter()
            .find(|&id| {
                let core = app.core().unwrap().borrow();
                mikui_core::components::overlay::is_trigger(core.tree(), id)
                    && app.hit_test_entries().iter().any(|hit| hit.node == id)
                    && core
                        .tree()
                        .presentation::<ElementAttributes>(id)
                        .is_some_and(|found| {
                            found
                                .0
                                .iter()
                                .any(|(key, value)| *key == "role" && value == "menuitem")
                        })
            })
            .expect("a menubar trigger"),
        Some((by_press, &[2]))
    );
}

/// A Popover inside another panel is its card, not the box laid out for it.
#[test]
fn a_nested_popover_is_its_card() {
    use mikui_core::components::{Dialog, Popover};
    let inner = || Popover::new("Info", "Details").child(Text::new("Body copy"));
    for host in 0..3 {
        let core = match host {
            0 => page(Drawer::new(Button::new("Host"), "Host").child(inner())),
            1 => page(Dialog::new("Host", "Host").child(inner())),
            _ => page(Popover::new("Host", "Host").child(inner())),
        };
        let app = shared_app(core, WIDE);
        let opener = {
            let app = app.borrow();
            match host {
                1 => custom(&app, "alert_dialog_trigger"),
                _ => button(&app, "Host"),
            }
        };
        press(&app, opener);
        let trigger = button(&app.borrow(), "Info");
        press(&app, trigger);
        let access = read(&app);
        let found = all(&access, |node| {
            node.role == AccessRole::Dialog && node.name.as_deref() == Some("Details")
        });
        assert_eq!(found.len(), 1, "host {host}");
        let card = {
            let app = app.borrow();
            let panel = app.popovers.panels().find(|parts| parts.trigger == trigger);
            let panel = panel.expect("an open popover").panel;
            let core = app.core().unwrap().borrow();
            let card = core.tree().get(panel).unwrap().children[0];
            let layout = app.layouts.iter().find(|layout| layout.node == card);
            layout.expect("a laid out card").rect
        };
        let bounds = rect(found[0].1.bounds);
        assert!(
            bounds.size.height <= card.size.height + 0.01
                && bounds.size.width <= card.size.width + 0.01,
            "host {host}: {bounds:?} {card:?}"
        );
    }
}

// ---------------------------------------------------------------- previews

/// Panels that only a hover or focus opens. No input opens them on this
/// renderer: a host that drives the timer itself does.
fn described(shortcut: bool) -> mikui_core::components::tooltip::ShortcutTooltip {
    let save = Button::new("Save").on_press(|| {});
    if shortcut {
        Tooltip::shortcut(save, "Saves it", KbdGroup::new().key("S"))
    } else {
        Tooltip::description(save, "Saves it")
    }
}

/// Open the preview of the button `label`, as a host that times it does.
fn open_preview(app: &App, label: &str) {
    let trigger = button(&app.borrow(), label);
    let viewport = app.borrow().scene().viewport;
    let bounds = mikui_core::components::overlay::Bounds {
        x: 0.,
        y: 0.,
        width: viewport.width,
        height: viewport.height,
    };
    let core = app.borrow().core().unwrap().clone();
    mikui_core::components::overlay::update_preview(
        core.borrow_mut().tree_mut(),
        trigger,
        true,
        true,
        Duration::from_secs(1),
        bounds,
    );
    read(app);
}

fn close_preview(app: &App, label: &str) {
    let trigger = button(&app.borrow(), label);
    let core = app.borrow().core().unwrap().clone();
    assert!(mikui_core::components::overlay::dismiss_hover_anchor(
        core.borrow_mut().tree_mut(),
        trigger
    ));
}

#[test]
fn a_described_tooltip_that_a_host_opens_is_a_tooltip() {
    for shortcut in [false, true] {
        let app = shared_app(page(described(shortcut)), WIDE);
        open_preview(&app, "Save");
        let save = button(&app.borrow(), "Save");
        let access = read(&app);
        let found = role(&access, AccessRole::Tooltip);
        assert_eq!(found.len(), 1, "shortcut {shortcut}");
        let (target, node) = &found[0];
        // The key is part of what the shortcut form shows, and is said once.
        let text = if shortcut { "Saves it S" } else { "Saves it" };
        assert_eq!(node.name.as_deref(), Some(text), "shortcut {shortcut}");
        assert!(node.actions.is_empty() && !node.focusable);
        assert_eq!(access.described_by(save.into()), Some(*target));
        let trigger = access.node(save.into()).expect("the trigger");
        assert_eq!(trigger.description.as_deref(), Some(text));
        assert_eq!(access.expanded(save.into()), None);
        assert_eq!(access.controls(save.into()), None);
        let bounds = rect(node.bounds);
        let (quads, _) = on_screen(&app);
        assert!(
            quads.iter().any(|&quad| close_to(quad, bounds)),
            "{bounds:?} is not painted: {quads:?}"
        );

        close_preview(&app, "Save");
        let access = read(&app);
        assert!(role(&access, AccessRole::Tooltip).is_empty());
        assert_eq!(access.described_by(save.into()), None);
    }
}

#[test]
fn a_hover_card_that_a_host_opens_is_a_group_its_trigger_controls() {
    let app = shared_app(page(preview()), WIDE);
    let follow = |access: &AccessTree| all(access, |node| node.name.as_deref() == Some("Follow"));
    let access = read(&app);
    let profile = button(&app.borrow(), "Profile");
    assert_eq!(access.expanded(profile.into()), Some(false));
    assert!(follow(&access).is_empty());

    open_preview(&app, "Profile");
    let access = read(&app);
    let found = all(&access, |node| {
        node.role == AccessRole::Group && node.name.as_deref() == Some("Person")
    });
    assert_eq!(found.len(), 1);
    let (target, node) = &found[0];
    assert!(node.actions.is_empty());
    assert_eq!(access.expanded(profile.into()), Some(true));
    assert_eq!(access.controls(profile.into()), Some(*target));
    let bounds = rect(node.bounds);
    let (quads, _) = on_screen(&app);
    assert!(
        quads.iter().any(|&quad| close_to(quad, bounds)),
        "{bounds:?} is not painted: {quads:?}"
    );
    assert_eq!(follow(&access).len(), 1);
    assert!(below(&access, *target)
        .iter()
        .any(|(_, node)| node.name.as_deref() == Some("Follow")));
    assert_order(&app, &access);

    close_preview(&app, "Profile");
    let access = read(&app);
    assert_eq!(access.expanded(profile.into()), Some(false));
    assert_eq!(access.controls(profile.into()), None);
    assert!(follow(&access).is_empty());
}

#[path = "overlay_accessibility_host_tests.rs"]
pub(in crate::app) mod hosts;

#[test]
fn a_close_button_follows_the_drawers_breakpoint_for_focus_and_assistive_technology() {
    use mikui_core::components::drawer::Edge;
    for (side, wide, breakpoint, shown) in [
        (Edge::Bottom, Edge::Bottom, 600.0, false),
        (Edge::Bottom, Edge::Center, 1000.0, false),
        (Edge::Bottom, Edge::Center, 600.0, true),
        (Edge::Center, Edge::Bottom, 1000.0, true),
        (Edge::Center, Edge::Bottom, 600.0, false),
    ] {
        let mut recipe = mikui_style::drawer::drawer();
        recipe.geometry.breakpoint = breakpoint;
        let drawer = Drawer::new(Button::new("Open"), "Settings")
            .side(side)
            .wide_side(wide)
            .recipe(recipe);
        let app = shared_app(page(drawer), (800, 600));
        let trigger = button(&app.borrow(), "Open");
        press(&app, trigger);
        let case = format!("{side:?} to {wide:?} from {breakpoint}");
        let access = read(&app);
        let close = all(&access, |node| node.name.as_deref() == Some("Close"));
        assert_eq!(close.len(), usize::from(shown), "{case}: announced");
        let mut reached = false;
        for _ in 0..4 {
            key(&app, KeyCode::Tab);
            let app = app.borrow();
            let core = app.core().unwrap().borrow();
            reached |= app.interaction.focused_node.is_some_and(|id| {
                mikui_runtime::tree_access_semantics(core.tree(), core.tree().get(id).unwrap())
                    .name
                    .as_deref()
                    == Some("Close")
            });
        }
        assert_eq!(reached, shown, "{case}: focused");
    }
}
