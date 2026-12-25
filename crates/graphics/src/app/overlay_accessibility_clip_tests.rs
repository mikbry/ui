//! Bounds end where the paint ends: inside every clip in force where the
//! element was painted, under a transform or not (#1339).

use super::*;
use crate::types::ActiveTransform;

/// Every clip of the frame on screen, inside the clips open when it was pushed.
fn painted_clips(app: &App) -> Vec<Rect> {
    let app = app.borrow();
    let viewport = Rect::new(Point::new(0., 0.), app.scene().viewport);
    let mut transforms = vec![ActiveTransform::IDENTITY];
    let mut open = vec![viewport];
    let mut out = Vec::new();
    for primitive in &app.scene().primitives {
        let active = *transforms.last().unwrap();
        match primitive {
            Primitive::PushTransform(local) => transforms.push(active.compose_local(*local)),
            Primitive::PopTransform => {
                transforms.pop();
            }
            Primitive::PushClip(rect) | Primitive::PushClipRounded(rect, _) => {
                let shown = active
                    .affine
                    .transform_rect_bounds(*rect)
                    .intersect(*open.last().unwrap());
                open.push(shown);
                out.push(shown);
            }
            Primitive::PopClip => {
                open.pop();
            }
            _ => {}
        }
    }
    out
}

/// Where the card, or the scroll area nested with it, stops painting. The
/// first two clips of the frame are those two, the second inside the first.
fn clip_end(app: &App, nesting: Nesting) -> f32 {
    let index = match nesting {
        Nesting::CardInScrollArea | Nesting::ScrollAreaInCard => 1,
        _ => 0,
    };
    let clips = painted_clips(app);
    assert!(clips.len() > index, "{nesting:?} {clips:?}");
    clips[index].height_end()
}

/// A composed card of `height`. With `below`, a spacer pushes `child` past
/// its edge.
fn card(height: &str, child: impl Component + 'static) -> Card {
    let card = Card::new().spacing(4).class(height);
    if height == BELOW {
        card.child(View::new().class("h-24")).child(child)
    } else {
        card.child(child)
    }
}

const BELOW: &str = "h-7";

fn inline_select(rows: usize) -> Select {
    (0..rows).fold(Select::new(), |select, index| {
        select.option(format!("Row {index}"))
    })
}

#[derive(Clone, Copy, Debug)]
enum Nesting {
    Unscaled,
    ScaledAroundCard,
    ScaledInsideCard,
    CardInScrollArea,
    ScrollAreaInCard,
}

/// `overlay` in a composed card of `height`, nested as said.
fn clipped(nesting: Nesting, height: &str, overlay: impl Component + 'static) -> App {
    let app = unscaled(nesting, height, overlay);
    scale_as(&app, nesting);
    app
}

fn scale_as(app: &App, nesting: Nesting) {
    if !matches!(nesting, Nesting::Unscaled) {
        let view = parent_of_first(app, nesting);
        scale(app, view);
    }
}

fn unscaled(nesting: Nesting, height: &str, overlay: impl Component + 'static) -> App {
    // The view to scale is the first one painted.
    let core = match nesting {
        Nesting::Unscaled => page(card(height, overlay)),
        Nesting::ScaledAroundCard => page(View::new().child(card(height, overlay))),
        Nesting::ScaledInsideCard => page(card(height, View::new().child(overlay))),
        Nesting::CardInScrollArea => {
            page(View::new().child(ScrollArea::new().class("h-32").child(card(height, overlay))))
        }
        Nesting::ScrollAreaInCard => page(View::new().child(card(
            height,
            ScrollArea::new().class("h-64 shrink-0").child(overlay),
        ))),
    };
    shared_app(core, WIDE)
}

fn parent_of_first(app: &App, nesting: Nesting) -> NodeId {
    let app = app.borrow();
    let core = app.core().unwrap().borrow();
    let tree = core.tree();
    let views = nodes_where(&app, |kind| matches!(kind, NodeKind::View(_)));
    views
        .into_iter()
        .find(|&id| {
            // The card's own content views are not the wrapper asked for.
            let holds_card = tree
                .get(id)
                .unwrap()
                .children
                .iter()
                .any(|&child| matches!(tree.get(child).unwrap().kind, NodeKind::Card(_)));
            let in_card = tree
                .get(id)
                .and_then(|node| tree.get(node.parent?))
                .is_some_and(|node| matches!(node.kind, NodeKind::Card(_)));
            match nesting {
                Nesting::ScaledInsideCard => in_card && !tree.get(id).unwrap().children.is_empty(),
                Nesting::CardInScrollArea => !in_card && !holds_card,
                _ => holds_card,
            }
        })
        .expect("a view to scale")
}

/// Click just below the top of the trigger, which stays painted when the card
/// cuts its middle.
fn open_select(app: &App) {
    let id = custom(&app.borrow(), "select");
    let mut point = on_screen_center(app, id);
    {
        let app = app.borrow();
        let hit = app.hit_test_entries().iter().find(|hit| hit.node == id);
        let hit = hit.unwrap();
        let top = hit.transform.map_or(hit.rect, |transform| {
            transform.transform_rect_bounds(hit.rect)
        });
        point.y = top.origin.y + 2.;
    }
    click_at(&mut app.borrow_mut(), point);
}

#[test]
fn inline_select_rows_under_a_card_end_at_its_edge() {
    for nesting in [
        Nesting::Unscaled,
        Nesting::ScaledAroundCard,
        Nesting::ScaledInsideCard,
        Nesting::CardInScrollArea,
        Nesting::ScrollAreaInCard,
    ] {
        let count = match nesting {
            Nesting::ScaledInsideCard => 8,
            _ => 30,
        };
        let app = clipped(nesting, "h-48", inline_select(count));
        open_select(&app);
        let access = read(&app);
        let end = clip_end(&app, nesting);
        let rows = context_rows(&access);
        // Some rows are above the edge, the rest below it.
        assert!(
            !rows.is_empty() && rows.len() < count,
            "{nesting:?} {}",
            rows.len()
        );
        for (index, (_, row)) in rows.iter().enumerate() {
            assert_eq!(row.name, Some(format!("Row {index}")), "{nesting:?}");
            let bounds = rect(row.bounds);
            assert!(bounds.size.height > 0., "{nesting:?} {bounds:?}");
            assert!(
                bounds.height_end() <= end + 0.01,
                "{nesting:?} {bounds:?} ends after {end}"
            );
        }
        // The first row is whole and the last one is cut at the edge.
        let first = rect(rows[0].1.bounds);
        let last = rect(rows[rows.len() - 1].1.bounds);
        assert!(last.size.height < first.size.height, "{nesting:?} {last:?}");
        assert!(
            (last.height_end() - end).abs() < 0.01,
            "{nesting:?} {last:?}"
        );
        let list = rect(role(&access, AccessRole::ListBox)[0].1.bounds);
        assert!(
            (list.height_end() - end).abs() < 0.01,
            "{nesting:?} {list:?}"
        );
        assert_rows_on_labels(&app, &rows[..1], 40.);
    }
}

/// The clips a floating list leaves are the card's and those inside it.
#[test]
fn a_floating_list_keeps_only_the_clips_around_its_card() {
    for nesting in [
        Nesting::ScaledAroundCard,
        Nesting::ScaledInsideCard,
        Nesting::CardInScrollArea,
        Nesting::ScrollAreaInCard,
    ] {
        // Opened before the scale: a press is tested against clips that stay
        // in the coordinates inside it.
        let app = unscaled(nesting, half_cut(nesting), long_select());
        open_select(&app);
        scale_as(&app, nesting);
        let access = read(&app);
        let id = custom(&app.borrow(), "select");
        let clips = painted_clips(&app);
        let found = role(&access, AccessRole::ListBox);
        assert!(!found.is_empty(), "{nesting:?} {clips:?}");
        let list = rect(found[0].1.bounds);
        let control = rect(access.node(id.into()).unwrap().bounds);
        // The card's clip is the tightest one; it cuts the trigger.
        let card_end = clip_end(&app, nesting);
        assert!(
            (control.height_end() - card_end).abs() < 0.01,
            "{nesting:?} {control:?} {clips:?}"
        );
        assert!(
            list.height_end() > card_end + 1.,
            "{nesting:?} {list:?} {clips:?}"
        );
        assert_painted(&app, &access, AccessRole::ListBox);
        if matches!(nesting, Nesting::CardInScrollArea) {
            // It stays inside the scroll area around the card.
            assert!(
                list.height_end() <= clips[0].height_end() + 0.01,
                "{list:?} {clips:?}"
            );
        }
        let rows = context_rows(&access);
        assert_rows_on_labels(&app, &rows, 40.);
        for (_, row) in &rows {
            assert!(rect(row.bounds).height_end() <= list.height_end() + 0.01);
        }
    }
}

/// A card height that cuts through a trigger. One scaled inside the card
/// starts lower, and one in a scroll area starts below its border.
fn half_cut(nesting: Nesting) -> &'static str {
    match nesting {
        Nesting::ScaledInsideCard | Nesting::ScrollAreaInCard => "h-8",
        _ => "h-6",
    }
}

/// An app holding one kind of trigger, for a nesting and a card height.
type Make = Box<dyn Fn(Nesting, &str) -> App>;

/// One of each trigger this tree bounds, and the element that stands for it.
fn triggers() -> Vec<(&'static str, Make)> {
    fn of<C: Component + 'static>(make: impl Fn() -> C + 'static) -> Make {
        Box::new(move |nesting, height| clipped(nesting, height, make()))
    }
    vec![
        ("select", of(long_select)),
        ("inline select", of(|| inline_select(8))),
        ("context", of(|| context(3))),
        (
            "File",
            of(|| DropdownMenu::new(Button::new("File")).entries([MenuEntry::new("Copy")])),
        ),
        (
            "Edit",
            of(|| {
                Menubar::new("Commands")
                    .dropdown(MenubarPanel::new("Edit").entries([MenuEntry::new("Copy")]))
            }),
        ),
        ("menubar", of(|| menubar(3))),
        ("combobox", of(fruit)),
        (
            "hover card",
            of(|| HoverCard::new("Profile").content("Card body")),
        ),
    ]
}

/// The bounds of the named trigger, or of each part of a `Menubar::menu` bar.
fn trigger_bounds(app: &App, access: &AccessTree, name: &str) -> Vec<Rect> {
    let of = |target: AccessTarget| rect(access.node(target).unwrap().bounds);
    match name {
        "select" | "inline select" => {
            vec![of(custom(&app.borrow(), "select").into())]
        }
        "context" => vec![of(custom(&app.borrow(), "context_menu_trigger").into())],
        "combobox" => vec![of(nodes_where(&app.borrow(), |k| {
            matches!(k, NodeKind::TextField(_))
        })[0]
            .into())],
        "hover card" => vec![of(custom(&app.borrow(), "hover_card_trigger").into())],
        "menubar" => all(access, |node| {
            matches!(node.role, AccessRole::MenuBar | AccessRole::MenuItem)
        })
        .into_iter()
        .map(|(target, _)| of(target))
        .collect(),
        name => vec![of(named(access, name).0)],
    }
}

#[test]
fn triggers_under_a_card_end_at_its_edge() {
    for (name, make) in triggers() {
        for nesting in [
            Nesting::Unscaled,
            Nesting::ScaledAroundCard,
            Nesting::ScaledInsideCard,
            Nesting::CardInScrollArea,
            Nesting::ScrollAreaInCard,
        ] {
            // Half of the trigger is below the card's edge. One scaled inside
            // the card starts lower.
            let app = make(nesting, half_cut(nesting));
            for _ in 0..2 {
                // The second frame replays what the walk cached.
                app.borrow_mut().rebuild_scene_from_tree();
                let access = read(&app);
                let end = clip_end(&app, nesting);
                let found = trigger_bounds(&app, &access, name);
                assert!(!found.is_empty(), "{name} {nesting:?}");
                for bounds in found {
                    assert!(
                        bounds.size.height > 0. && (bounds.height_end() - end).abs() < 0.01,
                        "{name} {nesting:?} {bounds:?} does not end at {end}"
                    );
                }
            }
            // All of it is below the edge.
            let app = make(nesting, BELOW);
            let access = read(&app);
            let id = match name {
                "menubar" => Vec::new(),
                _ => trigger_bounds(&app, &access, name),
            };
            for bounds in id {
                assert_eq!(bounds.size.height, 0., "{name} {nesting:?} {bounds:?}");
            }
            if name == "menubar" {
                assert!(
                    role(&access, AccessRole::MenuItem).is_empty(),
                    "{nesting:?}"
                );
                for (_, bar) in role(&access, AccessRole::MenuBar) {
                    assert_eq!(bar.bounds.size.height, 0., "{nesting:?}");
                }
            }
        }
    }
}

#[test]
fn a_tooltip_under_a_card_is_reported_where_it_is_painted() {
    for nesting in [
        Nesting::Unscaled,
        Nesting::ScaledAroundCard,
        Nesting::ScaledInsideCard,
        Nesting::CardInScrollArea,
        Nesting::ScrollAreaInCard,
    ] {
        let app = clipped(
            nesting,
            half_cut(nesting),
            Tooltip::new("Hint").visible(true),
        );
        let access = read(&app);
        // In a scroll area in the card, nothing of the tooltip is painted.
        if matches!(nesting, Nesting::ScrollAreaInCard) {
            assert!(role(&access, AccessRole::Tooltip).is_empty());
        } else {
            assert_painted(&app, &access, AccessRole::Tooltip);
        }
    }
}

/// Without a transform the three callers of `painted` already stop at the edge.
#[test]
fn unscaled_select_and_context_triggers_end_at_the_card_edge() {
    for (name, make) in triggers() {
        if !matches!(name, "select" | "inline select" | "context") {
            continue;
        }
        let app = make(Nesting::Unscaled, "h-6");
        let found = trigger_bounds(&app, &read(&app), name);
        let end = clip_end(&app, Nesting::Unscaled);
        assert!(
            (found[0].height_end() - end).abs() < 0.01,
            "{name} {found:?}"
        );
    }
}

/// Two scales that cancel out still leave the inner clip in the coordinates
/// inside them.
#[test]
fn scales_that_cancel_out_keep_the_card_clip() {
    let app = shared_app(
        page(View::new().child(card(
            "h-48",
            View::new().class("h-40 shrink-0").child(inline_select(8)),
        ))),
        WIDE,
    );
    open_select(&app);
    let outer = parent_of_first(&app, Nesting::ScaledAroundCard);
    let inner = parent_of_first(&app, Nesting::ScaledInsideCard);
    {
        let mut app = app.borrow_mut();
        let core = app.core().unwrap().clone();
        assert!(core.borrow_mut().tree_mut().set_scale(outer, 0.5));
        assert!(core.borrow_mut().tree_mut().set_scale(inner, 2.));
        app.rebuild_scene_from_tree();
    }
    // The card is clipped under the outer scale alone, to the middle of the
    // window. The list is painted left of that, so none of it shows.
    let clip = painted_clips(&app)[0];
    let (_, texts) = on_screen(&app);
    assert!(clip.origin.x >= 200., "{clip:?}");
    assert!(texts
        .iter()
        .filter(|(text, _)| text.starts_with("Row "))
        .all(|(_, shown)| shown.size.width <= 0.));
    let access = read(&app);
    assert!(role(&access, AccessRole::ListBox).is_empty());
    assert!(context_rows(&access).is_empty());
}

/// The walk replays what it cached at another place in the scene, after
/// something painted earlier changed.
#[test]
fn a_replayed_trigger_keeps_its_clip() {
    let menu = DropdownMenu::new(Button::new("File")).entries([MenuEntry::new("Copy")]);
    let core = Mikui::new()
        .child(Button::new("Before").on_press(|| {}))
        .child(View::new().child(card("h-6", menu)));
    let app = shared_app(core, WIDE);
    let view = parent_of_first(&app, Nesting::ScaledAroundCard);
    scale(&app, view);
    let first = named(&read(&app), "File").1.bounds;
    let before = button(&app.borrow(), "Before");
    let painted = app.borrow().scene().primitives.len();
    // A focus ring is painted ahead of the card.
    assert!(tab_to(&mut app.borrow_mut(), before));
    app.borrow_mut().rebuild_scene_from_tree();
    assert!(app.borrow().scene().primitives.len() > painted);
    let access = read(&app);
    assert_eq!(named(&access, "File").1.bounds, first);
    let end = clip_end(&app, Nesting::ScaledAroundCard);
    assert!((rect(first).height_end() - end).abs() < 0.01, "{first:?}");
}

/// The host paints a menu bar's popup apart from the bar, which a scale can
/// move out of its card.
#[test]
fn a_menubar_popup_is_published_when_its_bar_is_clipped_away() {
    let wrapper = View::new().class("h-40 shrink-0").child(menubar(3));
    let app = shared_app(page(card("h-12", wrapper)), WIDE);
    open_menubar(&app);
    let view = parent_of_first(&app, Nesting::ScaledInsideCard);
    scale(&app, view);
    assert!(app.borrow().menubars.popup.is_some());
    let access = read(&app);
    let bar = role(&access, AccessRole::MenuBar);
    assert_eq!(bar.len(), 1);
    assert_eq!(bar[0].1.bounds.size.height, 0.);
    assert_painted(&app, &access, AccessRole::Menu);
    let menu = role(&access, AccessRole::Menu)[0].0;
    assert_eq!(access.parent_of(menu), Some(bar[0].0));
    // No trigger is left, so every item is a row of the popup.
    let rows = role(&access, AccessRole::MenuItem);
    let names: Vec<_> = rows
        .iter()
        .filter_map(|(_, row)| row.name.clone())
        .collect();
    assert_eq!(names, ["Row 0", "Row 1", "Row 2"]);
    assert_rows_on_labels(&app, &rows, 40.);
}

/// With no row to highlight and no bar on screen, the menu takes the report.
#[test]
fn a_menu_of_disabled_commands_keeps_the_focus_report_when_its_bar_is_clipped_away() {
    let file = MenubarMenu::new("File")
        .item_disabled("Row 0")
        .item_disabled("Row 1");
    let bar = Menubar::new("Commands").menu(file);
    let wrapper = View::new().class("h-40 shrink-0").child(bar);
    let app = shared_app(page(card("h-12", wrapper)), WIDE);
    open_menubar(&app);
    let view = parent_of_first(&app, Nesting::ScaledInsideCard);
    scale(&app, view);
    assert!(app.borrow().menubars.popup.is_some());
    let access = read(&app);
    let bar = role(&access, AccessRole::MenuBar)[0].0;
    assert_eq!(rect(access.node(bar).unwrap().bounds).size.height, 0.);
    let menu = role(&access, AccessRole::Menu)[0].0;
    assert_eq!(access.active(bar), Some(menu));
    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    {
        let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let (nodes, _, focus) =
            super::super::appkit_accessibility::measure_nodes(&app.borrow(), walk.unwrap())
                .unwrap();
        let focused = nodes.iter().find(|node| Some(node.id) == focus);
        assert_eq!(focused.and_then(|node| node.name.as_deref()), Some("File"));
    }
}

/// What the rectangle of the first clip leaves of the node, on screen.
fn clip_overlap(app: &App, node: NodeId) -> Rect {
    let clip = painted_clips(app)[0];
    let app = app.borrow();
    let mut hits = app.hit_test_entries().iter();
    let hit = hits.find(|hit| hit.node == node).unwrap();
    hit.transform
        .map_or(hit.rect, |t| t.transform_rect_bounds(hit.rect))
        .intersect(clip)
}

/// A trigger behind the corner of a rounded mask is not painted, whatever the
/// opacity or the scale of its bar.
#[test]
fn a_menubar_trigger_behind_a_rounded_corner_stays_out() {
    let triggers = |change: fn(&mut mikui_runtime::AppTree, NodeId)| {
        // Two pixels of the bar are inside the bottom right corner of the
        // area, and none of them inside its rounding.
        let row = View::new()
            .class("flex flex-row w-[700px] shrink-0")
            .child(View::new().class("w-95 shrink-0"))
            .child(menubar(3));
        let area = ScrollArea::new()
            .class("h-96 w-96")
            .child(View::new().class("h-95 shrink-0"))
            .child(row);
        let app = shared_app(page(area), WIDE);
        let bar = custom(&app.borrow(), "menubar");
        {
            let mut app = app.borrow_mut();
            let core = app.core().unwrap().clone();
            change(core.borrow_mut().tree_mut(), bar);
            app.rebuild_scene_from_tree();
        }
        assert!(app
            .borrow()
            .scene()
            .primitives
            .iter()
            .any(|primitive| matches!(primitive, Primitive::PushClipRounded(..))));
        let shown = clip_overlap(&app, bar);
        assert!(shown.size.width > 0. && shown.size.height > 0., "{shown:?}");
        assert!(
            shown.size.width <= 2. && shown.size.height <= 2.,
            "{shown:?}"
        );
        role(&read(&app), AccessRole::MenuItem).len()
    };
    assert_eq!(triggers(|_, _| {}), 0);
    assert_eq!(triggers(|tree, bar| assert!(tree.set_opacity(bar, 0.5))), 0);
    // The mask is scaled with what it cuts.
    let scaled = triggers(|tree, _| {
        let root = tree.root();
        assert!(tree.set_scale(root, 0.5));
    });
    assert_eq!(scaled, 0);
}

#[path = "overlay_accessibility_step_tests.rs"]
pub(in crate::app) mod step;
