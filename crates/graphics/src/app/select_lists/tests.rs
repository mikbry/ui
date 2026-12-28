use super::*;
use crate::types::Point;
use crate::{types::Size, WgpuRendererRegistry};
use mikui_core::components::select::{Select, SelectOption};
use mikui_core::components::{overlay, Button, Mikui, ScrollArea, View};
use mikui_runtime::NodeKind;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

type Chosen = Rc<RefCell<Vec<String>>>;

struct Page {
    app: WgpuApp,
    trigger: NodeId,
    panel: NodeId,
    chosen: Chosen,
}

fn fruit(chosen: &Chosen) -> Select {
    let chosen = chosen.clone();
    Select::new()
        .aria_label("Fruit")
        .placeholder("Pick a fruit")
        .item(SelectOption::new("apple", "Apple"))
        .item(SelectOption::new("banana", "Banana"))
        .item(SelectOption::new("cherry", "Cherry").disabled(true))
        .item(SelectOption::new("date", "Date"))
        .on_value_change(move |value| chosen.borrow_mut().push(value.into()))
}

fn trigger_in(tree: &mikui_runtime::AppTree) -> NodeId {
    tree.nodes()
        .find(|node| {
            matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "select")
        })
        .unwrap()
        .id
}

fn page_of(select: impl FnOnce(&Chosen) -> Select) -> Page {
    let chosen = Chosen::default();
    let core = Mikui::new().child(
        View::new()
            .class("w-96 p-8 flex flex-col")
            .child(View::new().class("h-64"))
            .child(select(&chosen)),
    );
    let trigger = trigger_in(core.tree());
    let panel = select::list_panel(core.tree(), trigger).unwrap();
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.resize_scene_viewport(Size::new(600., 700.));
    Page {
        app,
        trigger,
        panel,
        chosen,
    }
}

fn page() -> Page {
    page_of(fruit)
}

impl Page {
    fn rect(&self, id: NodeId) -> crate::types::Rect {
        self.app
            .layouts
            .iter()
            .find(|frame| frame.node == id)
            .expect("laid out")
            .rect
    }

    fn item(&self, at: usize) -> NodeId {
        let core = self.app.core.as_ref().unwrap().borrow();
        select::list_items(core.tree(), self.trigger)[at].0
    }

    fn open(&self) -> bool {
        self.app.open_list().is_some()
    }

    fn highlighted(&self) -> Option<u64> {
        let core = self.app.core.as_ref().unwrap().borrow();
        let NodeKind::Custom { props, .. } = &core.tree().get(self.trigger).unwrap().kind else {
            panic!("not a Select")
        };
        props["highlighted"].as_u64()
    }

    fn hover(&mut self, id: NodeId) {
        let over = self.rect(id).center();
        self.app
            .pointer
            .update_cursor_raw(over.x as f64, over.y as f64);
        let previous = self.app.interaction.hovered_node;
        self.app.list_moved(over);
        self.app.update_hovered_node();
        self.app.route_anchored_hover(previous);
    }

    fn click(&mut self, id: NodeId) {
        let point = self.rect(id).center();
        self.app.handle_mouse_press(point, Instant::now());
        self.app.handle_mouse_release(point);
        self.app.rebuild_scene_from_tree();
    }

    fn key(&mut self, code: KeyCode, text: Option<&str>) -> bool {
        let handled = if code == KeyCode::Escape {
            self.app.apply_escape_press()
        } else {
            self.app
                .route_anchored_key(PhysicalKey::Code(code), text, false)
        };
        self.app.rebuild_scene_from_tree();
        handled
    }
}

#[test]
fn a_press_opens_on_the_way_down_and_the_list_stays_across_frames() {
    let mut page = page();
    let point = page.rect(page.trigger).center();
    page.app.handle_mouse_press(point, Instant::now());
    assert!(page.open());
    page.app.handle_mouse_release(point);
    assert!(page.open());
    let first = page.rect(page.panel);
    page.app.rebuild_scene_from_tree();
    page.app.rebuild_scene_from_tree();
    assert_eq!(page.rect(page.panel), first);
    // As wide as the measured least width.
    assert!(first.size.width >= mikui_style::measured::shadcn_nova::select_list::PANEL_MIN_WIDTH);
    let item = page.rect(page.item(0));
    assert!(crate::types::rect_contains_rounded(
        first,
        crate::types::CornerRadii::all(0.),
        item.center()
    ));
}

#[test]
fn a_click_chooses_an_item_closes_and_returns_the_focus() {
    let mut page = page();
    page.click(page.trigger);
    page.click(page.item(1));
    assert!(!page.open());
    assert_eq!(*page.chosen.borrow(), ["banana"]);
    assert_eq!(page.app.focused_node(), Some(page.trigger));
}

#[test]
fn a_press_that_leaves_its_item_chooses_nothing_and_keeps_the_list() {
    let mut page = page();
    page.click(page.trigger);
    let from = page.rect(page.item(1)).center();
    page.app.handle_mouse_press(from, Instant::now());
    page.app
        .handle_mouse_release(page.rect(page.item(3)).center());
    page.app.rebuild_scene_from_tree();
    assert!(page.open());
    assert!(page.chosen.borrow().is_empty());
}

#[test]
fn a_drag_from_the_trigger_chooses_where_it_is_released() {
    let mut page = page();
    let from = page.rect(page.trigger).center();
    page.app.handle_mouse_press(from, Instant::now());
    let to = page.rect(page.item(3)).center();
    page.app.list_moved(Point::new(to.x, to.y - 12.));
    page.app.list_moved(to);
    page.app.handle_mouse_release(to);
    assert!(!page.open());
    assert_eq!(*page.chosen.borrow(), ["date"]);
}

#[test]
fn a_release_far_outside_closes_and_a_press_outside_only_closes() {
    let mut page = page();
    let from = page.rect(page.trigger).center();
    page.app.handle_mouse_press(from, Instant::now());
    page.app.handle_mouse_release(Point::new(590., 690.));
    assert!(!page.open());

    page.click(page.trigger);
    assert!(page.open());
    let outside = Point::new(590., 690.);
    page.app.handle_mouse_press(outside, Instant::now());
    page.app.handle_mouse_release(outside);
    assert!(!page.open());
    assert!(page.chosen.borrow().is_empty());
}

#[test]
fn a_press_on_the_open_trigger_closes_once() {
    let mut page = page();
    page.click(page.trigger);
    page.click(page.trigger);
    assert!(!page.open());
}

#[test]
fn keys_open_move_choose_and_escape_closes() {
    let mut page = page();
    page.app.set_focused_node(Some(page.trigger));
    assert!(page.key(KeyCode::Enter, None));
    assert!(page.open());
    assert_eq!(page.highlighted(), Some(0));
    assert_eq!(page.app.focused_node(), Some(page.item(0)));
    assert!(page.key(KeyCode::ArrowDown, None));
    assert_eq!(page.app.focused_node(), Some(page.item(1)));
    assert!(page.key(KeyCode::Enter, None));
    assert!(!page.open());
    assert_eq!(*page.chosen.borrow(), ["banana"]);

    assert!(page.key(KeyCode::Space, Some(" ")));
    assert!(page.open());
    assert!(page.key(KeyCode::Escape, None));
    assert!(!page.open());
    assert_eq!(page.app.focused_node(), Some(page.trigger));
}

#[test]
fn a_character_searches_before_it_is_a_key() {
    let mut page = page();
    page.app.set_focused_node(Some(page.trigger));
    assert!(page.key(KeyCode::KeyD, Some("d")));
    assert!(!page.open());
    assert_eq!(*page.chosen.borrow(), ["date"]);
    assert!(page.key(KeyCode::ArrowDown, None));
    assert!(page.key(KeyCode::KeyB, Some("b")));
    // Typed within the reset time it extends the search, which finds nothing.
    assert!(page.open());
}

#[test]
fn a_repeated_activation_key_does_nothing() {
    let mut page = page();
    page.app.set_focused_node(Some(page.trigger));
    assert!(page.key(KeyCode::Enter, None));
    for code in [KeyCode::Enter, KeyCode::Space, KeyCode::Escape] {
        assert!(page
            .app
            .route_anchored_key(PhysicalKey::Code(code), None, true));
    }
    assert!(page.open());
    assert!(page.chosen.borrow().is_empty());
}

#[test]
fn hover_highlights_and_leaving_the_items_clears_it() {
    let mut page = page();
    page.click(page.trigger);
    page.hover(page.item(3));
    assert_eq!(page.highlighted(), Some(3));
    page.app.list_moved(Point::new(590., 690.));
    assert_eq!(page.highlighted(), None);
}

#[test]
fn shift_tab_from_an_open_list_stops_at_its_trigger() {
    let mut page = page();
    page.app.set_focused_node(Some(page.trigger));
    page.key(KeyCode::Enter, None);
    page.app.shift_held = true;
    assert!(page.key(KeyCode::Tab, None));
    assert!(!page.open());
    assert_eq!(page.app.focused_node(), Some(page.trigger));
}

#[test]
fn tab_from_an_open_list_closes_it_and_goes_on_from_the_trigger() {
    let chosen = Chosen::default();
    let core = Mikui::new()
        .child(fruit(&chosen))
        .child(Button::new("After").on_press(|| {}));
    let mut page = window(core);
    page.click(page.trigger);
    page.hover(page.item(1));
    page.app.apply_tab_press(false);
    page.app.rebuild_scene_from_tree();
    assert!(!page.open());
    let focused = page.app.focused_node().unwrap();
    let core = page.app.core.as_ref().unwrap().borrow();
    let next = &core.tree().get(focused).unwrap().kind;
    assert!(matches!(next, NodeKind::Button(_)), "{next:?}");
}

#[test]
fn leaving_the_items_returns_the_focus_to_the_list() {
    let mut page = page();
    page.click(page.trigger);
    page.hover(page.item(1));
    assert_eq!(page.app.focused_node(), Some(page.item(1)));
    page.app.list_moved(Point::new(590., 690.));
    assert_eq!(page.app.focused_node(), Some(page.panel));
}

#[test]
fn the_list_keeps_no_room_for_a_border() {
    let mut page = page();
    page.click(page.trigger);
    let panel = page.rect(page.panel);
    let item = page.rect(page.item(0));
    assert_eq!(item.origin.x, panel.origin.x);
    assert_eq!(item.size.width, panel.size.width);
}

#[test]
fn the_trigger_is_as_wide_as_its_label_unless_a_class_says() {
    let narrow = page();
    let wide = page_of(|chosen| fruit(chosen).class("w-64"));
    assert!(narrow.rect(narrow.trigger).size.width < 200.);
    assert_eq!(wide.rect(wide.trigger).size.width, 256.);
}

#[test]
fn another_focus_target_closes_the_list() {
    let mut page = page();
    page.click(page.trigger);
    page.app.set_focused_node(None);
    page.app.rebuild_scene_from_tree();
    assert!(!page.open());
}

fn long(chosen: &Chosen) -> Select {
    (0..60).fold(fruit(chosen), |select, at| {
        select.item(SelectOption::new(format!("row-{at}"), format!("Row {at}")))
    })
}

#[test]
fn a_long_aligned_list_scrolls_itself_and_closes_on_resize() {
    let mut page = page_of(long);
    page.click(page.trigger);
    let viewport = page
        .app
        .core
        .as_ref()
        .unwrap()
        .borrow()
        .tree()
        .get(page.panel)
        .unwrap()
        .children[0];
    let before = page.rect(page.panel);
    assert!(before.origin.y >= 0. && before.height_end() <= 700.);
    let at = before.center();
    assert!(page
        .app
        .apply_wheel_at(at, crate::scroll::WheelDelta::Pixels(400.)));
    page.app.rebuild_scene_from_tree();
    assert!(page.app.scroll_offsets[&viewport] > 0.);
    assert!(page.open());
    page.app.resize_scene_viewport(Size::new(500., 600.));
    assert!(!page.open());
    assert_eq!(page.app.focused_node(), Some(page.trigger));
}

#[test]
fn the_page_does_not_scroll_under_an_open_list() {
    let chosen = Chosen::default();
    let core = Mikui::new().child(
        ScrollArea::new()
            .class("w-96 h-80")
            .child(fruit(&chosen))
            .child(View::new().class("h-96")),
    );
    let trigger = trigger_in(core.tree());
    let area = core.tree().get(core.tree().root()).unwrap().children[0];
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.resize_scene_viewport(Size::new(600., 700.));
    assert!(app.route_anchored_input(trigger, overlay::Input::Activate));
    let point = Point::new(300., 300.);
    app.apply_wheel_at(point, crate::scroll::WheelDelta::Pixels(50.));
    assert_eq!(app.scroll_offsets.get(&area).copied().unwrap_or(0.), 0.);
}

#[test]
fn a_press_from_assistive_technology_chooses_an_item() {
    let mut page = page();
    page.click(page.trigger);
    let item = page.item(1);
    page.app.begin_native_press(item);
    assert!(page.app.activate_overlay(item));
    assert!(!page.open());
    assert_eq!(*page.chosen.borrow(), ["banana"]);
}

#[test]
fn a_list_past_the_edge_of_its_dialog_is_still_pressed() {
    use mikui_core::components::Dialog;

    let chosen = Chosen::default();
    let core = Mikui::new().child(Dialog::new("Open", "Fruit").child(fruit(&chosen)));
    let trigger = trigger_in(core.tree());
    let panel = select::list_panel(core.tree(), trigger).unwrap();
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.resize_scene_viewport(Size::new(600., 500.));
    let mut page = Page {
        app,
        trigger,
        panel,
        chosen,
    };
    let dialog = page
        .app
        .core
        .as_ref()
        .unwrap()
        .borrow()
        .tree()
        .nodes()
        .find(|node| matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "alert_dialog_trigger"))
        .unwrap()
        .id;
    page.click(dialog);
    page.click(page.trigger);
    assert!(page.open());
    let last = page.item(3);
    let card = page
        .app
        .core
        .as_ref()
        .and_then(|core| mikui_core::components::dialog::panel(core.borrow().tree(), dialog))
        .unwrap();
    assert!(
        page.rect(last).height_end() > page.rect(card).height_end(),
        "the fixture's list leaves the dialog"
    );
    page.click(last);
    assert_eq!(*page.chosen.borrow(), ["date"]);
    assert!(!page.open());
    page.click(page.trigger);
    assert!(page.open(), "the dialog is still there");
    assert!(page.key(KeyCode::Escape, None));
    assert!(!page.open());
    page.click(page.trigger);
    assert!(page.open(), "Escape closed the list alone");
}

/// A window of `core`, with its first Select.
fn window(core: Mikui) -> Page {
    let trigger = trigger_in(core.tree());
    let panel = select::list_panel(core.tree(), trigger).unwrap();
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.resize_scene_viewport(Size::new(600., 500.));
    Page {
        app,
        trigger,
        panel,
        chosen: Chosen::default(),
    }
}

#[test]
fn a_list_in_a_drawer_is_pressed_and_escape_closes_it_alone() {
    use mikui_core::components::{Button, Drawer};

    let chosen = Chosen::default();
    let core = Mikui::new()
        .child(Drawer::new(Button::new("Open").on_press(|| {}), "Fruit").child(fruit(&chosen)));
    let mut page = window(core);
    let open = page
        .app
        .core
        .as_ref()
        .unwrap()
        .borrow()
        .tree()
        .nodes()
        .find(|node| matches!(&node.kind, NodeKind::Button(button) if button.label == "Open"))
        .unwrap()
        .id;
    page.click(open);
    page.click(page.trigger);
    assert!(page.open());
    page.click(page.item(1));
    assert_eq!(*chosen.borrow(), ["banana"]);
    page.click(page.trigger);
    assert!(page.key(KeyCode::Escape, None));
    assert!(!page.open());
    page.click(page.trigger);
    assert!(page.open(), "the drawer stays");
}

#[test]
fn a_list_in_a_scroll_area_is_not_clipped_by_it() {
    let chosen = Chosen::default();
    let core = Mikui::new().child(ScrollArea::new().class("h-16 w-64").child(fruit(&chosen)));
    let mut page = window(core);
    page.click(page.trigger);
    assert!(page.open());
    page.click(page.item(3));
    assert_eq!(*chosen.borrow(), ["date"]);
    assert!(!page.open());
}

#[test]
fn opening_another_overlay_closes_the_list() {
    let chosen = Chosen::default();
    let core = Mikui::new().child(
        View::new()
            .class("flex flex-row gap-96")
            .child(fruit(&chosen))
            .child(fruit(&chosen)),
    );
    let mut page = window(core);
    let second = page
        .app
        .core
        .as_ref()
        .unwrap()
        .borrow()
        .tree()
        .nodes()
        .filter(|node| {
            matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "select")
        })
        .nth(1)
        .unwrap()
        .id;
    page.click(page.trigger);
    assert_eq!(page.app.open_list().unwrap().0, page.trigger);
    // The first press beside a list only closes it, as on the reference.
    page.click(second);
    assert!(page.app.open_list().is_none());
    page.click(second);
    assert_eq!(
        page.app.open_list().map(|(trigger, _)| trigger),
        Some(second)
    );
}

#[test]
fn a_list_opened_without_a_pointer_closes_the_one_already_open() {
    let chosen = Chosen::default();
    let core = Mikui::new().child(
        View::new()
            .class("flex flex-row gap-96")
            .child(fruit(&chosen))
            .child(fruit(&chosen)),
    );
    let mut page = window(core);
    let second = page
        .app
        .core
        .as_ref()
        .unwrap()
        .borrow()
        .tree()
        .nodes()
        .filter(|node| {
            matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "select")
        })
        .nth(1)
        .unwrap()
        .id;
    page.click(page.trigger);
    page.app.begin_native_press(second);
    assert!(page.app.activate_overlay(second));
    page.app.rebuild_scene_from_tree();
    assert_eq!(page.app.open_list().map(|(at, _)| at), Some(second));
    let still = {
        let core = page.app.core.as_ref().unwrap().borrow();
        let NodeKind::Custom { props, .. } = &core.tree().get(page.trigger).unwrap().kind else {
            panic!("not a Select")
        };
        props["open"].clone()
    };
    assert_eq!(still, false);
}

#[test]
fn a_view_that_runs_again_keeps_the_list_and_removal_closes_it() {
    use mikui_runtime::reconcile::reconcile;

    let chosen = Chosen::default();
    let view = |chosen: &Chosen, count: usize| {
        let seen = chosen.clone();
        let mut select = Select::new().on_value_change(move |v| seen.borrow_mut().push(v.into()));
        for at in 0..count {
            select = select.option(format!("Number {at}"));
        }
        Mikui::new().child(select)
    };
    let mut page = window(view(&chosen, 30));
    let run = |page: &mut Page, next: Mikui| {
        let core = Rc::clone(page.app.core.as_ref().unwrap());
        let (spare, spare_root) = {
            let spare = next.into_parts().0;
            let root = spare.root();
            (spare, root)
        };
        {
            let mut core = core.borrow_mut();
            let tree = core.tree_mut();
            let root = tree.root();
            reconcile(tree, root, spare, spare_root, &mut Default::default()).unwrap();
        }
        page.app.rebuild_scene_from_tree();
    };
    page.click(page.trigger);
    for _ in 0..25 {
        page.key(KeyCode::ArrowDown, None);
    }
    assert_eq!(page.highlighted(), Some(25));
    let (panel, item) = (page.rect(page.panel), page.rect(page.item(25)));
    run(&mut page, view(&chosen, 30));
    assert!(page.open());
    assert_eq!(page.highlighted(), Some(25));
    assert_eq!(page.rect(page.panel), panel);
    assert_eq!(page.rect(page.item(25)), item, "the scroll stays");
    page.key(KeyCode::Enter, None);
    assert_eq!(*chosen.borrow(), ["25"]);
    page.click(page.trigger);
    run(&mut page, Mikui::new().child(View::new()));
    assert!(!page.open());
    assert!(page.app.open_list().is_none());
}

/// A window with `select` in an open Dialog, and the Dialog's trigger.
fn in_dialog(select: Select) -> (Page, NodeId) {
    use mikui_core::components::Dialog;

    let core = Mikui::new().child(Dialog::new("Open", "Fruit").child(select));
    let mut page = window(core);
    let dialog = page
        .app
        .core
        .as_ref()
        .unwrap()
        .borrow()
        .tree()
        .nodes()
        .find(|node| {
            matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "alert_dialog_trigger")
        })
        .unwrap()
        .id;
    page.click(dialog);
    (page, dialog)
}

impl Page {
    fn tap(&mut self, point: Point) {
        self.app.handle_mouse_press(point, Instant::now());
        self.app.handle_mouse_release(point);
        self.app.rebuild_scene_from_tree();
    }

    fn card(&self, dialog: NodeId) -> Option<crate::types::Rect> {
        let core = self.app.core.as_ref().unwrap().borrow();
        let open = !mikui_core::components::alert_dialog::open_trigger_ids(core.tree()).is_empty();
        let panel = mikui_core::components::dialog::panel(core.tree(), dialog)?;
        drop(core);
        open.then(|| self.rect(panel))
    }
}

#[test]
fn an_inert_part_of_a_list_keeps_it_and_its_dialog_open() {
    let chosen = Chosen::default();
    let (mut page, dialog) = in_dialog(fruit(&chosen));
    page.click(page.trigger);
    let disabled = page.rect(page.item(2)).center();
    assert!(
        disabled.y > page.card(dialog).unwrap().height_end(),
        "past the card"
    );
    page.tap(disabled);
    assert!(page.open());
    assert!(page.card(dialog).is_some());
    let panel = page.rect(page.panel);
    page.tap(Point::new(panel.origin.x + 2., panel.height_end() - 2.));
    assert!(page.open(), "the padding of the list");
    assert!(page.card(dialog).is_some());
    assert!(chosen.borrow().is_empty());
}

#[test]
fn a_press_beside_the_list_closes_it_and_not_its_dialog() {
    let chosen = Chosen::default();
    let (mut page, dialog) = in_dialog(fruit(&chosen));
    for point in [None, Some(Point::new(4., 4.))] {
        page.click(page.trigger);
        assert!(page.open());
        let card = page.card(dialog).unwrap();
        let blank = point.unwrap_or(Point::new(card.width_end() - 40., card.height_end() - 6.));
        page.tap(blank);
        assert!(!page.open(), "{blank:?}");
        assert!(page.card(dialog).is_some(), "{blank:?}");
    }
}

#[test]
fn a_press_on_a_trigger_or_button_beside_a_list_in_a_dialog_only_closes_it() {
    use mikui_core::components::Dialog;
    use std::cell::Cell;

    let chosen = Chosen::default();
    let pressed = Rc::new(Cell::new(0));
    let count = pressed.clone();
    let core = Mikui::new().child(
        Dialog::new("Open", "Fruit").child(
            View::new()
                .class("flex flex-row gap-4")
                .child(fruit(&chosen).align_item_with_trigger(false))
                .child(fruit(&chosen))
                .child(Button::new("Apply").on_press(move || count.set(count.get() + 1))),
        ),
    );
    let mut page = window(core);
    let (dialog, selects, button) = {
        let core = page.app.core.as_ref().unwrap().borrow();
        let of = |name: &str| {
            core.tree()
                .nodes()
                .filter(|node| {
                    matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == name)
                })
                .map(|node| node.id)
                .collect::<Vec<_>>()
        };
        let button = core
            .tree()
            .nodes()
            .filter(|node| matches!(node.kind, NodeKind::Button(_)))
            .map(|node| node.id)
            .last()
            .unwrap();
        (of("alert_dialog_trigger")[0], of("select"), button)
    };
    page.click(dialog);
    for other in [selects[0], selects[1], button] {
        page.click(selects[0]);
        assert_eq!(page.app.open_list().map(|(at, _)| at), Some(selects[0]));
        let at = page.rect(other).center();
        page.tap(at);
        assert!(page.app.open_list().is_none(), "{other:?}");
        assert!(page.card(dialog).is_some(), "{other:?}");
        assert_eq!(pressed.get(), 0, "{other:?}");
    }
}

#[test]
fn a_long_list_past_its_dialog_scrolls_there() {
    let chosen = Chosen::default();
    let (mut page, _) = in_dialog(long(&chosen).align_item_with_trigger(false));
    page.click(page.trigger);
    let panel = page.rect(page.panel);
    let first = page.rect(page.item(0)).origin.y;
    let at = Point::new(panel.center().x, panel.height_end() - 20.);
    page.app
        .apply_wheel_at(at, crate::scroll::WheelDelta::Lines(3.));
    page.app.rebuild_scene_from_tree();
    assert!(page.rect(page.item(0)).origin.y < first);
}

#[test]
fn tab_in_a_dialog_closes_the_list_and_goes_on_from_the_trigger() {
    let chosen = Chosen::default();
    let (mut page, _) = in_dialog(fruit(&chosen));
    page.click(page.trigger);
    page.app.apply_tab_press(true);
    page.app.rebuild_scene_from_tree();
    assert!(!page.open());
    let backwards = page.app.focused_node;
    page.app.set_focused_node(Some(page.trigger));
    page.app.apply_tab_press(true);
    assert_eq!(page.app.focused_node, backwards);
}

#[test]
fn a_press_outside_a_popover_closes_its_list_first() {
    use mikui_core::components::Popover;

    let chosen = Chosen::default();
    let core = Mikui::new().child(Popover::new("Open", "Fruit").child(fruit(&chosen)));
    let mut page = window(core);
    page.tap(Point::new(20., 16.));
    page.click(page.trigger);
    assert!(page.open(), "open in a popover");
    page.tap(Point::new(590., 490.));
    assert!(!page.open());
    assert!(page.app.popovers.top().is_some(), "the popover stays");
    page.tap(Point::new(590., 490.));
    assert!(page.app.popovers.top().is_none());
}

fn three(labels: [&str; 3], chosen: &Chosen) -> Select {
    let chosen = chosen.clone();
    labels
        .into_iter()
        .fold(Select::new().aria_label("Fruit"), |select, label| {
            select.item(SelectOption::new(label, label))
        })
        .on_value_change(move |value| chosen.borrow_mut().push(value.into()))
}

/// The view runs again with another `select`.
fn run(page: &mut Page, select: Select) {
    let spare = Mikui::new()
        .child(
            View::new()
                .class("w-96 p-8 flex flex-col")
                .child(View::new().class("h-64"))
                .child(select),
        )
        .into_parts()
        .0;
    let core = page.app.core.as_ref().unwrap().clone();
    let (root, spare_root) = (core.borrow().tree().root(), spare.root());
    mikui_runtime::tree::Retired::with_borrow(&core, |live, retired| {
        let tree = live.tree_mut();
        mikui_runtime::reconcile::reconcile(tree, root, spare, spare_root, retired)
    })
    .unwrap();
    page.app.rebuild_scene_from_tree();
}

#[test]
fn a_row_press_does_not_choose_what_a_view_moved_under_it() {
    for (next, under) in [
        (["Apple", "Cherry", "Banana"], "reordered"),
        (["Apple", "Quince", "Cherry"], "replaced"),
    ] {
        let mut page = page_of(|chosen| three(["Apple", "Banana", "Cherry"], chosen));
        page.click(page.trigger);
        let at = page.rect(page.item(1)).center();
        page.app.handle_mouse_press(at, Instant::now());
        let chosen = page.chosen.clone();
        run(&mut page, three(next, &chosen));
        assert!(page.open(), "{under}");
        page.app
            .handle_mouse_release(page.rect(page.item(1)).center());
        page.app.rebuild_scene_from_tree();
        assert!(
            page.chosen.borrow().is_empty(),
            "{under}: {:?}",
            page.chosen.borrow()
        );
        assert!(page.open(), "{under}");
    }
}

/// A list of forty, below its trigger, with a scrollbar.
fn long_page() -> Page {
    page_of(|chosen| {
        let chosen = chosen.clone();
        (0..40)
            .fold(
                Select::new()
                    .aria_label("Number")
                    .align_item_with_trigger(false),
                |select, at| select.item(SelectOption::new(at.to_string(), format!("Number {at}"))),
            )
            .on_value_change(move |value| chosen.borrow_mut().push(value.into()))
    })
}

impl Page {
    /// The list's scrolling box and a point on its thumb at rest.
    fn thumb(&self) -> (NodeId, Point) {
        let core = self.app.core.as_ref().unwrap().borrow();
        let viewport = core.tree().get(self.panel).unwrap().children[0];
        let rect = self.app.scroll_viewports[&viewport].rect;
        let x = rect.width_end() - crate::walker::SCROLLBAR_TRACK_WIDTH_PX / 2.;
        (viewport, Point::new(x, rect.origin.y + 8.))
    }

    fn offset(&self, id: NodeId) -> f32 {
        self.app
            .interaction
            .scroll_offsets
            .get(&id)
            .copied()
            .unwrap_or(0.)
    }
}

#[test]
fn the_thumb_of_a_list_drags_it_and_chooses_nothing() {
    let mut page = long_page();
    page.click(page.trigger);
    let (viewport, thumb) = page.thumb();
    assert_eq!(page.offset(viewport), 0.);

    page.app.handle_mouse_press(thumb, Instant::now());
    page.app.handle_mouse_release(thumb);
    page.app.rebuild_scene_from_tree();
    assert!(
        page.chosen.borrow().is_empty(),
        "{:?}",
        page.chosen.borrow()
    );
    assert!(page.open(), "a press on the thumb keeps the list");

    page.app.handle_mouse_press(thumb, Instant::now());
    let to = Point::new(thumb.x, thumb.y + 60.);
    assert!(page.app.update_scroll_thumb_drag(to), "the thumb is held");
    page.app.rebuild_scene_from_tree();
    assert!(page.offset(viewport) > 0.);
    page.app.handle_mouse_release(to);
    page.app.rebuild_scene_from_tree();
    assert!(page.open());
    assert!(page.chosen.borrow().is_empty());
    let kept = page.offset(viewport);
    assert!(
        !page.app.update_scroll_thumb_drag(thumb),
        "the release let go"
    );
    assert_eq!(page.offset(viewport), kept);

    // A press beside the list still only closes it.
    let outside = Point::new(590., 690.);
    page.app.handle_mouse_press(outside, Instant::now());
    page.app.handle_mouse_release(outside);
    assert!(!page.open());
}

#[test]
fn the_thumb_of_a_list_in_a_dialog_is_held_too() {
    let core = Mikui::new().child(
        mikui_core::components::Dialog::new("Open", "Numbers").child(
            (0..40).fold(
                Select::new()
                    .aria_label("Number")
                    .align_item_with_trigger(false),
                |select, at| select.item(SelectOption::new(at.to_string(), at.to_string())),
            ),
        ),
    );
    let trigger = trigger_in(core.tree());
    let panel = select::list_panel(core.tree(), trigger).unwrap();
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.resize_scene_viewport(Size::new(600., 700.));
    let mut page = Page {
        app,
        trigger,
        panel,
        chosen: Chosen::default(),
    };
    let open = Point::new(20., 16.);
    page.app.handle_mouse_press(open, Instant::now());
    page.app.handle_mouse_release(open);
    page.app.rebuild_scene_from_tree();
    page.click(page.trigger);
    let (viewport, thumb) = page.thumb();
    page.app.handle_mouse_press(thumb, Instant::now());
    let to = Point::new(thumb.x, thumb.y + 60.);
    assert!(page.app.update_scroll_thumb_drag(to), "the thumb is held");
    page.app.handle_mouse_release(to);
    page.app.rebuild_scene_from_tree();
    assert!(page.offset(viewport) > 0.);
    assert!(page.open());
}

/// The index a reset leaves chosen after the view ran again with `next`.
fn reset_after(page: &mut Page, next: Select) -> Option<u64> {
    run(page, next);
    let core = page.app.core.as_ref().unwrap().clone();
    let mut core = core.borrow_mut();
    select::reset(core.tree_mut(), page.trigger);
    let NodeKind::Custom { props, .. } = &core.tree().get(page.trigger).unwrap().kind else {
        panic!("not a Select")
    };
    props["selected"].as_u64()
}

#[test]
fn a_reset_keeps_the_built_option_under_a_new_label() {
    let words = |words: [&str; 2]| {
        words
            .into_iter()
            .fold(Select::new().aria_label("Language"), Select::option)
    };
    let mut page = page_of(|_| words(["English", "French"]).selected(1));
    let next = words(["Anglais", "Francais"]);
    assert_eq!(reset_after(&mut page, next), Some(1), "positional");

    let listed = |prompt: &str| {
        Select::new()
            .aria_label("Fruit")
            .item(SelectOption::without_value(prompt))
            .item(SelectOption::new("apple", "Apple"))
    };
    let mut page = page_of(|_| listed("Choose"));
    let next = listed("Choisir").selected(1);
    assert_eq!(reset_after(&mut page, next), Some(0), "without a value");
}

#[test]
fn a_reset_to_an_option_that_is_gone_takes_the_views_start_value() {
    let mut page = page_of(|chosen| three(["Apple", "Banana", "Cherry"], chosen).selected(1));
    let next = three(["Apple", "Quince", "Cherry"], &page.chosen.clone()).selected(2);
    assert_eq!(reset_after(&mut page, next), Some(2));
}

#[cfg(all(target_os = "macos", feature = "appkit-host"))]
#[test]
fn a_held_thumb_scrolls_and_marks_no_item_the_pointer_crosses() {
    use mikui_native::appkit::{AppKitInput, AppKitPointerPosition};
    let mut page = long_page();
    page.click(page.trigger);
    let (viewport, thumb) = page.thumb();
    let at = |point: Point| AppKitPointerPosition {
        logical: [f64::from(point.x), f64::from(point.y)],
        scale_factor: 1.0,
    };
    let button = |point, pressed| AppKitInput::PointerButton {
        position: at(point),
        button: 0,
        pressed,
    };
    let moved = |point| AppKitInput::PointerMoved {
        position: at(point),
    };
    // Mark a row, then take the thumb.
    let row = page.rect(page.item(2)).center();
    page.app.dispatch_appkit_pointer(moved(row));
    page.app.rebuild_scene_from_tree();
    let marked = (page.highlighted(), page.app.focused_node());
    assert_eq!(marked, (Some(2), Some(page.item(2))));
    page.app.dispatch_appkit_pointer(button(thumb, true));
    // Over another row, then past the list.
    let past = Point::new(590., thumb.y + 60.);
    for to in [Point::new(row.x, thumb.y + 40.), past] {
        page.app.dispatch_appkit_pointer(moved(to));
        page.app.rebuild_scene_from_tree();
        assert_eq!((page.highlighted(), page.app.focused_node()), marked);
    }
    assert!(page.offset(viewport) > 0., "the list follows the thumb");
    page.app.dispatch_appkit_pointer(button(past, false));
    assert!(page.open());
    assert!(page.chosen.borrow().is_empty());
}
