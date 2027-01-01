//! The grounds of a row: under the pointer, open, selected, and how they move.

use std::rc::Rc;

use mikui_core::components::context_menu::ContextEntry;
use mikui_core::components::{
    Button, Checkbox, Collapsible, CollapsibleContent, CollapsibleTrigger, Combobox, ContextMenu,
    DropdownMenu, MenuEntry, Select,
};
use mikui_core::headless::ButtonVariant;
use mikui_runtime::animation::set_reduced_motion;

use super::*;
use crate::platform::{MouseScrollDelta, PhysicalPosition};
use crate::transitions::tests::preference;
use crate::types::Point;

/// A body of `count` rows, each with a button in its first cell.
fn with_buttons(count: usize, clicks: &Rc<Cell<u32>>) -> Table {
    (0..count).fold(Table::new().header(header()), |table, id| {
        let clicks = Rc::clone(clicks);
        table.row(
            TableRow::new()
                .cell(TableCell::new().child(
                    Button::new(format!("Go {id}")).on_press(move || clicks.set(clicks.get() + 1)),
                ))
                .cell(TableCell::text("a"))
                .cell(TableCell::text("b"))
                .cell(TableCell::text("c")),
        )
    })
}

fn nodes(app: &WgpuApp, what: fn(&NodeKind) -> bool) -> Vec<NodeId> {
    let core = app.core().expect("setup: a core").borrow();
    let tree = core.tree();
    app.layouts
        .iter()
        .map(|layout| layout.node)
        .filter(|&id| tree.get(id).is_some_and(|node| what(&node.kind)))
        .collect()
}

fn row_ids(app: &WgpuApp) -> Vec<NodeId> {
    nodes(app, |kind| matches!(kind, NodeKind::TableRow(_)))
}

fn row_rect(app: &WgpuApp, row: usize) -> Rect {
    rect_of(app, row_ids(app)[row])
}

fn button_rect(app: &WgpuApp, index: usize) -> Rect {
    let buttons = nodes(app, |kind| matches!(kind, NodeKind::Button(_)));
    rect_of(app, buttons[index])
}

/// The fills painted on exactly the box of `row`.
fn grounds(app: &WgpuApp, row: Rect) -> Vec<Color> {
    quads(app)
        .filter(|&(quad, _)| {
            near(quad.origin.x, row.origin.x)
                && near(quad.origin.y, row.origin.y)
                && near(quad.size.width, row.size.width)
                && near(quad.size.height, row.size.height)
        })
        .map(|(_, fill)| fill)
        .collect()
}

fn grounded(app: &WgpuApp) -> Vec<usize> {
    (0..row_ids(app).len())
        .filter(|&row| !grounds(app, row_rect(app, row)).is_empty())
        .collect()
}

/// A clock a test moves.
fn clocked(app: &mut WgpuApp) -> Rc<Cell<Instant>> {
    let now = Rc::new(Cell::new(Instant::now()));
    let read = Rc::clone(&now);
    app.clock = Clock(Some(Rc::new(move || read.get())));
    now
}

fn after(app: &mut WgpuApp, now: &Cell<Instant>, milliseconds: u64) {
    now.set(now.get() + Duration::from_millis(milliseconds));
    app.update_frame();
}

fn settle(app: &mut WgpuApp, now: &Cell<Instant>) {
    after(app, now, 1000);
}

fn point(app: &mut WgpuApp, x: f32, y: f32) {
    let scale = app.cursor_scale_factor();
    app.pointer
        .update_cursor_raw(f64::from(x) * scale, f64::from(y) * scale);
    app.update_hovered_node();
    app.update_frame();
}

fn click(app: &mut WgpuApp, rect: Rect) {
    let at = rect.center();
    point(app, at.x, at.y);
    app.handle_mouse_press(at, Instant::now());
    app.handle_mouse_release(at);
    app.update_frame();
}

/// A wheel that moves the view under `at` down by `y`.
fn wheel_over(app: &mut WgpuApp, at: Point, y: f32) -> bool {
    let scale = app.cursor_scale_factor();
    app.pointer
        .update_cursor_raw(f64::from(at.x) * scale, f64::from(at.y) * scale);
    let delta = PhysicalPosition::new(0.0, -f64::from(y) * scale);
    let changed = app.apply_wheel_to_scroll_area(MouseScrollDelta::PixelDelta(delta));
    if changed {
        app.rebuild_scene_from_tree();
    }
    changed
}

#[test]
fn a_button_in_a_row_and_the_row_both_react_and_the_row_takes_nothing() {
    let _lock = preference();
    let fonts = Fonts::new();
    let clicks = Rc::new(Cell::new(0));
    let mut app = shown(&fonts, with_buttons(40, &clicks));
    let now = clocked(&mut app);
    redraw(&mut app, &fonts);
    let button = button_rect(&app, 1);
    // Beside the button, then on it: only the button changes.
    let row = row_rect(&app, 2);
    point(&mut app, right(row) - 2.0, row.center().y);
    settle(&mut app, &now);
    let beside = app.scene.primitives.clone();
    let at = button.center();
    point(&mut app, at.x, at.y);
    settle(&mut app, &now);
    assert_eq!(grounded(&app), [2], "the header is row 0");
    assert_ne!(app.scene.primitives, beside, "the button's own hover");
    let rows = row_ids(&app);
    assert!(
        app.hit_test_entries()
            .iter()
            .all(|hit| !rows.contains(&hit.node)),
        "no row takes input"
    );
    click(&mut app, button);
    assert_eq!(clicks.get(), 1);

    let revision = edit(&app, |tree| tree.subtree_revision(tree.root()));
    let area = nodes(&app, |kind| matches!(kind, NodeKind::ScrollArea(_)))[0];
    let height = row_rect(&app, 1).size.height;
    assert!(wheel_over(&mut app, at, height));
    app.update_frame();
    assert_eq!(app.interaction.scroll_offsets[&area], height);
    // The next row is under the still pointer now.
    settle(&mut app, &now);
    assert_eq!(grounded(&app), [3]);
    assert_eq!(
        edit(&app, |tree| tree.subtree_revision(tree.root())),
        revision
    );
}

#[test]
fn the_header_row_and_a_footer_row_have_a_ground_under_the_pointer() {
    let _lock = preference();
    let fonts = Fonts::new();
    let mut app = shown(&fonts, table(ROWS).footer_row(footer()));
    let now = clocked(&mut app);
    redraw(&mut app, &fonts);
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        app.set_theme_mode(mode);
        point_at(&mut app, None);
        redraw(&mut app, &fonts);
        settle(&mut app, &now);
        let want = half_muted(&app);
        let header = row_rect(&app, 0);
        let foot = row_rect(&app, ROWS + 1);
        assert_eq!(grounds(&app, header), []);
        assert_eq!(grounds(&app, foot), [want], "the footer's own");
        point_at(&mut app, Some(header));
        settle(&mut app, &now);
        assert_eq!(grounds(&app, header), [want]);
        point_at(&mut app, Some(foot));
        settle(&mut app, &now);
        assert_eq!(grounds(&app, header), []);
        assert_eq!(grounds(&app, foot), [want, want], "the row over its footer");
    }
}

#[test]
fn selection_wins_over_the_pointer_and_the_pointer_over_a_class() {
    let _lock = preference();
    let fonts = Fonts::new();
    let chosen = |id: &'static str| {
        let checkbox = Checkbox::new().id(id).default_checked(true);
        TableRow::new().cell(TableCell::new().child(checkbox.select_table_row()))
    };
    let table = Table::new()
        .row(chosen("one"))
        .row(row(1).class("bg-accent"))
        .row(chosen("two").class("bg-accent"));
    let mut app = shown(&fonts, table);
    let now = clocked(&mut app);
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        app.set_theme_mode(mode);
        redraw(&mut app, &fonts);
        let muted = app.theme().tokens.muted;
        let [selected, classed, both] = [0, 1, 2].map(|i| row_rect(&app, i));
        // The class's colour, as it is painted with no pointer.
        let own = grounds(&app, classed);
        let [accent] = own[..] else {
            panic!("setup: {own:?}")
        };
        assert_ne!(accent, half_muted(&app));
        for row in [selected, classed, both] {
            point_at(&mut app, Some(row));
            settle(&mut app, &now);
            let pointed = |rect: Rect, idle: Color, over: Color| {
                let want = if rect == row { over } else { idle };
                assert_eq!(grounds(&app, rect), [want], "{mode:?}");
            };
            pointed(selected, muted, muted);
            pointed(classed, accent, half_muted(&app));
            pointed(both, muted, muted);
        }
        point_at(&mut app, None);
        settle(&mut app, &now);
    }
}

#[test]
fn an_open_menu_keeps_its_row_s_ground_and_covers_the_rows_below() {
    let _lock = preference();
    let fonts = Fonts::new();
    let menu = DropdownMenu::new(Button::new("Menu"))
        .entries(["One", "Two", "Three", "Four"].map(MenuEntry::new));
    let table = (1..6).fold(
        Table::new().row(TableRow::new().cell(TableCell::new().child(menu))),
        |table, id| table.row(row(id)),
    );
    let mut app = shown(&fonts, table);
    let now = clocked(&mut app);
    redraw(&mut app, &fonts);
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        app.set_theme_mode(mode);
        point_at(&mut app, None);
        redraw(&mut app, &fonts);
        settle(&mut app, &now);
        let trigger = button_rect(&app, 0);
        let below = row_rect(&app, 2);
        click(&mut app, trigger);
        settle(&mut app, &now);
        let want = half_muted(&app);
        point_at(&mut app, None);
        settle(&mut app, &now);
        assert_eq!(grounds(&app, row_rect(&app, 0)), [want], "open, no pointer");

        let panel = app
            .hit_test_entries()
            .iter()
            .find(|hit| {
                hit.disabled
                    && hit.rect.origin.y < below.center().y
                    && bottom(hit.rect) > below.center().y
            })
            .map(|hit| hit.rect)
            .expect("setup: the panel lies over the third row");
        point(&mut app, panel.origin.x + 1.0, below.center().y);
        settle(&mut app, &now);
        assert_eq!(grounds(&app, below), [], "under the panel");
        assert_eq!(grounds(&app, row_rect(&app, 0)), [want]);
        // Beside the panel the same row is hovered.
        point(&mut app, right(below) - 2.0, below.center().y);
        settle(&mut app, &now);
        assert_eq!(grounds(&app, below), [want], "beside the panel");

        click(&mut app, trigger);
        point_at(&mut app, None);
        settle(&mut app, &now);
        assert_eq!(grounds(&app, row_rect(&app, 0)), [], "closed again");
    }
}

#[test]
fn a_row_with_an_open_select_or_combobox_has_the_open_ground() {
    let _lock = preference();
    let fonts = Fonts::new();
    let select = Select::new().option("One").option("Two");
    let combobox = Combobox::new("Fruit").item("Apple");
    let table = Table::new()
        .row(TableRow::new().cell(TableCell::new().child(select)))
        .row(TableRow::new().cell(TableCell::new().child(combobox)))
        .row(row(2))
        .row(row(3))
        .row(row(4));
    let mut app = shown(&fonts, table);
    let now = clocked(&mut app);
    redraw(&mut app, &fonts);
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        app.set_theme_mode(mode);
        point_at(&mut app, None);
        redraw(&mut app, &fonts);
        settle(&mut app, &now);
        for row in [0, 1] {
            let inside = |app: &WgpuApp| {
                let row = row_rect(app, row);
                let hit = app.hit_test_entries().iter().find(|hit| {
                    !hit.disabled
                        && row.origin.y <= hit.rect.origin.y
                        && bottom(hit.rect) <= bottom(row)
                });
                hit.expect("setup: a control").rect
            };
            let control = inside(&app);
            click(&mut app, control);
            point_at(&mut app, None);
            settle(&mut app, &now);
            assert_eq!(
                grounds(&app, row_rect(&app, row)),
                [half_muted(&app)],
                "row {row}"
            );
            // A press away from the list closes it.
            app.handle_mouse_press(Point::new(790.0, 590.0), Instant::now());
            app.handle_mouse_release(Point::new(790.0, 590.0));
            app.update_frame();
            settle(&mut app, &now);
            assert_eq!(grounds(&app, row_rect(&app, row)), [], "row {row} closed");
        }
    }
}

#[test]
fn a_row_half_scrolled_out_is_not_hovered_outside_the_clip() {
    let _lock = preference();
    let fonts = Fonts::new();
    let mut app = shown(&fonts, table(MANY));
    let now = clocked(&mut app);
    redraw(&mut app, &fonts);
    let area = nodes(&app, |kind| matches!(kind, NodeKind::ScrollArea(_)))[0];
    let view = rect_of(&app, area);
    let half = row_rect(&app, 1).size.height / 2.0;
    let by = row_rect(&app, 0).size.height + half;
    assert!(wheel_over(&mut app, view.center(), by));
    app.update_frame();
    let row = row_rect(&app, 1);
    assert!(
        row.origin.y < view.origin.y && bottom(row) > view.origin.y,
        "setup: {row:?}"
    );
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        app.set_theme_mode(mode);
        point_at(&mut app, None);
        redraw(&mut app, &fonts);
        settle(&mut app, &now);
        point(&mut app, row.center().x, view.origin.y - 2.0);
        settle(&mut app, &now);
        assert_eq!(grounds(&app, row), []);
        point(&mut app, row.center().x, view.origin.y + 2.0);
        settle(&mut app, &now);
        assert_eq!(grounds(&app, row), [half_muted(&app)]);
    }
}

#[test]
fn the_ground_moves_there_and_back_and_not_with_reduced_motion() {
    let _lock = preference();
    let fonts = Fonts::new();
    let mut app = shown(&fonts, table(ROWS));
    let now = clocked(&mut app);
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        app.set_theme_mode(mode);
        redraw(&mut app, &fonts);
        settle(&mut app, &now);
        let want = half_muted(&app);
        let row = row_rect(&app, 2);
        let still = app.scene.primitives.clone();
        let halfway = |app: &WgpuApp| {
            let found = grounds(app, row);
            assert_eq!(found.len(), 1, "{mode:?}");
            let fill = found[0];
            assert!(
                fill.a > 0.05 && fill.a < want.a - 0.05,
                "{mode:?}: {fill:?}"
            );
            // Only the alpha moves: the colour does not pass through black.
            assert!(
                (fill.r - want.r).abs() < 0.01,
                "{mode:?}: {fill:?}, {want:?}"
            );
        };
        point_at(&mut app, Some(row));
        after(&mut app, &now, 75);
        halfway(&app);
        after(&mut app, &now, 200);
        assert_eq!(grounds(&app, row), [want], "{mode:?}");
        point_at(&mut app, None);
        after(&mut app, &now, 75);
        halfway(&app);
        after(&mut app, &now, 200);
        assert_eq!(app.scene.primitives, still, "{mode:?}: as before");

        set_reduced_motion(true);
        point_at(&mut app, Some(row));
        let found = grounds(&app, row);
        set_reduced_motion(false);
        assert_eq!(found, [want], "{mode:?}: at once");
        point_at(&mut app, None);
        settle(&mut app, &now);
    }
}

#[test]
fn a_drag_through_cells_selects_their_text_and_hovers_no_row() {
    let _lock = preference();
    let fonts = Fonts::new();
    let mut app = fonts.app(Mikui::new().child(View::new().selectable(true).child(table(ROWS))));
    app.set_surface_size(800, 600, 1.0);
    redraw(&mut app, &fonts);
    let now = clocked(&mut app);
    let [first, last] = [1, 3].map(|row| row_rect(&app, row));
    let from = Point::new(first.origin.x + 9.0, first.center().y);
    let to = Point::new(last.origin.x + 40.0, last.center().y);
    point(&mut app, from.x, from.y);
    app.handle_mouse_press(from, Instant::now());
    point(&mut app, to.x, to.y);
    app.drag_selectable_text(to);
    app.update_hovered_node();
    app.rebuild_scene_from_tree();
    settle(&mut app, &now);
    assert!(app.dragging_text(), "setup: a drag");
    assert_eq!(grounded(&app), Vec::<usize>::new());
    app.handle_mouse_release(to);
    let copied = {
        let core = app.core().unwrap().borrow();
        app.interaction.copied_text(core.tree())
    };
    assert!(copied.is_some_and(|text| text.contains("Item 001")));
    app.update_hovered_node();
    app.update_frame();
    settle(&mut app, &now);
    assert_eq!(grounded(&app), [3]);
}

#[test]
fn going_from_one_of_300_rows_to_the_next_walks_those_two_alone() {
    let _lock = preference();
    let fonts = Fonts::new();
    let mut app = shown(&fonts, table(MANY));
    let now = clocked(&mut app);
    redraw(&mut app, &fonts);
    let [first, next] = [4, 5].map(|row| row_rect(&app, row));
    point_at(&mut app, Some(first));
    settle(&mut app, &now);
    let scale = app.cursor_scale_factor();
    app.pointer.update_cursor_raw(
        f64::from(first.center().x + 20.0) * scale,
        f64::from(first.center().y) * scale,
    );
    assert!(!app.update_hovered_node(), "a move inside a row");
    assert!(!app.update_frame(), "asks for no frame");
    point_at(&mut app, Some(next));
    settle(&mut app, &now);
    let counts = crate::walker::LAST_WALK.get();
    // The two rows with their cells and texts, and what holds the table.
    assert!(counts.walked <= 30, "{counts:?}");
    assert!(counts.reused >= MANY as u32 - 2, "{counts:?}");
}

#[test]
fn a_row_of_a_nested_table_and_the_row_that_holds_it_are_both_hovered() {
    let _lock = preference();
    let fonts = Fonts::new();
    let inner = table(2);
    let outer = Table::new()
        .row(TableRow::new().cell(TableCell::new().child(inner)))
        .row(row(9));
    let mut app = shown(&fonts, outer);
    let now = clocked(&mut app);
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        app.set_theme_mode(mode);
        redraw(&mut app, &fonts);
        // The outer row, the inner header, its two rows, the other outer row.
        let rows = row_ids(&app).len();
        assert_eq!(rows, 5);
        let mut rects: Vec<Rect> = (0..rows).map(|at| row_rect(&app, at)).collect();
        rects.sort_by(|a, b| {
            (a.origin.y, -a.size.height)
                .partial_cmp(&(b.origin.y, -b.size.height))
                .unwrap()
        });
        let [holds, _, _, second, other] = rects[..] else {
            panic!("setup: {rects:?}")
        };
        point_at(&mut app, Some(second));
        settle(&mut app, &now);
        let want = half_muted(&app);
        assert_eq!(grounds(&app, second), [want], "{mode:?}");
        assert_eq!(grounds(&app, holds), [want], "{mode:?}");
        assert_eq!(grounds(&app, other), [], "{mode:?}");
        point_at(&mut app, None);
        settle(&mut app, &now);
    }
}

#[test]
fn a_row_with_an_open_context_menu_has_the_open_ground() {
    let _lock = preference();
    let plain = ContextMenu::new("Target").item("Copy");
    let rich = ContextMenu::new("Target").entries([ContextEntry::new("Copy")]);
    for (menu, kind) in [(plain, "plain"), (rich, "rich")] {
        let fonts = Fonts::new();
        let table = Table::new()
            .row(TableRow::new().cell(TableCell::new().child(menu)))
            .row(row(1));
        let mut app = shown(&fonts, table);
        let now = clocked(&mut app);
        redraw(&mut app, &fonts);
        let first = row_rect(&app, 0);
        let trigger = app
            .hit_test_entries()
            .iter()
            .find(|hit| first.origin.y <= hit.rect.origin.y && bottom(hit.rect) <= bottom(first))
            .expect("setup: a trigger")
            .node;
        assert!(app.invoke_context_popup(trigger, None), "setup: it opens");
        app.update_frame();
        settle(&mut app, &now);
        let found = grounds(&app, row_rect(&app, 0));
        assert_eq!(found, [half_muted(&app)], "{kind}");
        app.dismiss_context_popup();
        app.tree_repaint = true;
        app.update_frame();
        settle(&mut app, &now);
        assert_eq!(grounds(&app, row_rect(&app, 0)), [], "{kind} closed");
    }
}

#[test]
fn a_row_with_an_expanded_collapsible_has_the_open_ground_and_the_trigger_s_own_height() {
    let _lock = preference();
    let fonts = Fonts::new();
    let trigger = Button::new("Open")
        .variant(ButtonVariant::Link)
        .class("h-5 p-0");
    let parts = View::new()
        .child(CollapsibleTrigger::new(trigger))
        .child(CollapsibleContent::new());
    let open = Collapsible::composed(parts).default_open(true);
    let table = Table::new()
        .row(TableRow::new().cell(TableCell::new().child(open)))
        .row(row(1));
    let mut app = shown(&fonts, table);
    redraw(&mut app, &fonts);

    assert!(near(trigger_height(&app), 20.0), "the class h-5");
    assert_eq!(grounded(&app), [0]);
    assert_eq!(grounds(&app, row_rect(&app, 0)), [half_muted(&app)]);
}

fn trigger_height(app: &WgpuApp) -> f32 {
    let triggers = nodes(
        app,
        |kind| matches!(kind, NodeKind::Custom { type_name, .. } if type_name == "disclosure_trigger"),
    );
    rect_of(app, triggers[0]).size.height
}
