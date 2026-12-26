//! A view that changes the entries of an open Context Menu.

use super::*;
use crate::Size;
use mikui_core::components::{ContextMenu, Mikui};
use mikui_runtime::{AppTree, NodeKind};

fn entry(label: &str) -> ContextEntry {
    ContextEntry::new(label)
}

fn group(label: &str, children: &[&str]) -> ContextEntry {
    entry(label).submenu(children.iter().map(|&child| entry(child)))
}

fn view(entries: Vec<ContextEntry>) -> (Mikui, NodeId) {
    let core = Mikui::new().child(
        ContextMenu::new("Target")
            .entries(entries)
            .on_select(|_| {}),
    );
    let id = core.tree().nodes().find_map(|node| match &node.kind {
        NodeKind::Custom { type_name, .. } if type_name == context_menu::RICH_CONTEXT_TRIGGER => {
            Some(node.id)
        }
        _ => None,
    });
    (core, id.expect("a trigger"))
}

struct Menu {
    core: Mikui,
    id: NodeId,
    menus: Dropdowns,
}

impl Menu {
    fn open(entries: Vec<ContextEntry>) -> Self {
        let (core, id) = view(entries);
        let mut menus = Dropdowns::default();
        menus.sync_contexts(core.tree());
        assert!(menus.open_context(id, Point::new(10.0, 10.0)));
        let mut menu = Self { core, id, menus };
        menu.paint();
        menu
    }

    fn paint(&mut self) {
        let anchor = Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 40.0));
        let mut scene = Scene::new(Size::new(600.0, 600.0));
        let menu = self.menus.menus.get_mut(&self.id).expect("a menu");
        menu.paint(&mut scene, &WgpuTheme::default(), anchor);
    }

    /// The view runs again with these entries; nothing is painted yet.
    fn change(&mut self, entries: Vec<ContextEntry>) {
        let (next, id) = view(entries);
        let Some(NodeKind::Custom { props, .. }) = next.tree().get(id).map(|node| &node.kind)
        else {
            panic!("a trigger");
        };
        let tree: &mut AppTree = self.core.tree_mut();
        tree.set_custom_props(self.id, props);
        self.menus.sync_contexts(self.core.tree());
    }

    fn key(&mut self, key: &str) {
        self.menus.key(Some(self.id), key, false);
    }

    /// The highlighted label, and the open submenu's.
    fn highlight(&self) -> (Option<String>, Option<Option<String>>) {
        let model = &self.menus.menus[&self.id].model;
        let label =
            |index: Option<usize>| index.map(|index| model.items()[index].label().to_owned());
        let child = model.active_submenu().map(|owner| {
            let menu = model.submenu(owner).expect("a submenu");
            menu.selected_index()
                .map(|index| menu.items()[index].label().to_owned())
        });
        (label(model.selected_index()), child)
    }

    fn root_row(&self, index: usize) -> Point {
        self.menus.active_panels().expect("painted").rows[index].center()
    }

    fn child_row(&self, index: usize) -> Point {
        let panels = self.menus.active_panels().expect("painted");
        panels.child.as_ref().expect("a submenu").rows[index].center()
    }

    fn command(&mut self) -> Option<usize> {
        self.menus.take_context_command().map(|(_, index)| index)
    }
}

fn some(label: &str) -> Option<String> {
    Some(label.to_owned())
}

#[test]
fn the_highlight_follows_an_entry_that_moved() {
    let mut menu = Menu::open(vec![entry("A"), entry("B"), entry("C")]);
    menu.key("ArrowDown");
    menu.change(vec![entry("New"), entry("A"), entry("B"), entry("C")]);
    assert_eq!(menu.highlight(), (some("B"), None));
    menu.change(vec![entry("B"), entry("A")]);
    assert_eq!(menu.highlight(), (some("B"), None));
}

#[test]
fn of_equal_labels_the_one_at_the_same_index_keeps_it() {
    let mut menu = Menu::open(vec![entry("Same"), entry("Same"), entry("Same")]);
    menu.key("ArrowDown");
    menu.change(vec![
        entry("Same"),
        entry("Same"),
        entry("Same").shortcut("x"),
    ]);
    assert_eq!(menu.menus.menus[&menu.id].model.selected_index(), Some(1));
    // The same label of another kind is another entry.
    menu.change(vec![
        entry("Same"),
        entry("Same").checkbox(false, false),
        entry("Same"),
    ]);
    assert_eq!(menu.menus.menus[&menu.id].model.selected_index(), Some(0));
}

#[test]
fn a_highlight_that_is_gone_or_disabled_goes_to_the_first_enabled() {
    for next in [
        vec![entry("A").disabled(true), entry("C")],
        vec![
            entry("A").disabled(true),
            entry("B").disabled(true),
            entry("C"),
        ],
    ] {
        let mut menu = Menu::open(vec![entry("A"), entry("B"), entry("C")]);
        menu.key("ArrowDown");
        menu.change(next);
        assert_eq!(menu.highlight(), (some("C"), None));
    }
}

fn submenu_on_two() -> Menu {
    let mut menu = Menu::open(vec![entry("A"), group("More", &["One", "Two", "Three"])]);
    menu.key("End");
    menu.key("ArrowRight");
    menu.key("ArrowDown");
    assert_eq!(menu.highlight(), (some("More"), Some(some("Two"))));
    menu
}

#[test]
fn a_submenu_follows_its_owner_and_its_row() {
    let mut menu = submenu_on_two();
    menu.change(vec![
        group("More", &["Zero", "One", "Two", "Three"]),
        entry("A"),
    ]);
    assert_eq!(menu.highlight(), (some("More"), Some(some("Two"))));
}

#[test]
fn a_submenu_row_that_is_gone_or_disabled_goes_to_the_first_enabled() {
    for rows in [
        vec![entry("One").disabled(true), entry("Three")],
        vec![
            entry("Zero").disabled(true),
            entry("Two").disabled(true),
            entry("Three"),
        ],
    ] {
        let mut menu = submenu_on_two();
        menu.change(vec![entry("A"), entry("More").submenu(rows)]);
        assert_eq!(menu.highlight(), (some("More"), Some(some("Three"))));
    }
}

#[test]
fn an_owner_that_went_or_lost_its_children_closes_the_submenu() {
    let cases = [
        (vec![entry("A"), entry("B")], "A"),
        (
            vec![entry("A"), group("More", &["One"]).disabled(true)],
            "A",
        ),
        (vec![entry("A"), entry("More")], "More"),
    ];
    for (next, highlighted) in cases {
        let mut menu = submenu_on_two();
        menu.change(next);
        assert_eq!(menu.highlight(), (some(highlighted), None));
    }
}

#[test]
fn a_change_between_press_and_release_activates_nothing() {
    let mut menu = Menu::open(vec![entry("A"), entry("B")]);
    let point = menu.root_row(1);
    assert!(menu.menus.pointer_down(point, 1, None));
    menu.change(vec![entry("B"), entry("A")]);
    menu.paint();
    assert!(menu.menus.pointer_up(point, 1));
    assert_eq!(menu.command(), None);

    let mut menu = submenu_on_two();
    menu.paint();
    let point = menu.child_row(1);
    assert!(menu.menus.pointer_down(point, 1, None));
    menu.change(vec![entry("A"), group("More", &["Two", "One"])]);
    menu.paint();
    assert!(menu.menus.pointer_up(point, 1));
    assert_eq!(menu.command(), None);
}

#[test]
fn a_press_before_the_next_paint_takes_no_row_of_the_old_one() {
    let mut menu = Menu::open(vec![entry("A"), entry("B")]);
    let point = menu.root_row(1);
    menu.change(vec![entry("B"), entry("C")]);
    assert!(menu.menus.pointer_down(point, 1, None));
    menu.menus.pointer_up(point, 1);
    assert_eq!(menu.command(), None);
    assert!(menu.menus.is_open_on(menu.id));

    let mut menu = submenu_on_two();
    menu.paint();
    let point = menu.child_row(1);
    menu.change(vec![entry("A"), entry("More")]);
    assert!(!menu.menus.contains(point), "the closed panel is gone");
}

#[test]
fn a_menu_left_with_no_enabled_entry_does_not_panic() {
    let dead = |label: &str| entry(label).disabled(true);
    for next in [
        vec![dead("A"), dead("More")],
        vec![ContextEntry::heading("Only a heading")],
        vec![entry("A"), entry("More").submenu([dead("One")])],
    ] {
        let mut menu = submenu_on_two();
        menu.change(next);
        menu.paint();
        for key in [
            "Enter",
            "Home",
            "End",
            "ArrowDown",
            "ArrowRight",
            "ArrowUp",
            " ",
        ] {
            if menu.menus.is_open_on(menu.id) {
                menu.key(key);
                menu.paint();
            }
        }
    }
}

/// Enter and Space choose nothing and leave the menu open, also once it is
/// painted; the highlight that a presented frame shows is then chosen.
fn assert_waits_for_a_frame(mut menu: Menu, shown: usize) {
    // A frame of the scene from before the change shows nothing new.
    menu.menus.presented();
    for _ in 0..2 {
        for key in ["Enter", "Enter", " ", " "] {
            menu.key(key);
            assert_eq!(menu.command(), None, "nobody saw this highlight");
            assert!(menu.menus.is_open_on(menu.id));
        }
        menu.paint();
    }
    menu.menus.presented();
    menu.key("Enter");
    assert_eq!(menu.command(), Some(shown));
}

#[test]
fn a_replaced_highlight_is_not_confirmed_before_it_is_presented() {
    for next in [
        vec![entry("Delete"), entry("C")],
        vec![entry("Delete"), entry("B").disabled(true)],
        // The same label of another kind is another entry.
        vec![entry("Delete"), entry("B").checkbox(false, false)],
    ] {
        let mut menu = Menu::open(vec![entry("A"), entry("B")]);
        menu.key("ArrowDown");
        menu.change(next);
        assert_waits_for_a_frame(menu, 0);
    }
    // It runs a command now, where it opened a submenu.
    let mut menu = Menu::open(vec![group("More", &["One"]), entry("A")]);
    menu.change(vec![entry("More"), entry("A")]);
    assert_waits_for_a_frame(menu, 0);
}

#[test]
fn a_replaced_submenu_highlight_is_not_confirmed_before_it_is_presented() {
    for (next, shown) in [
        (vec![entry("A"), group("More", &["One", "Three"])], 1),
        (vec![entry("A"), entry("More")], 1),
        (vec![entry("A"), entry("B")], 0),
    ] {
        let mut menu = submenu_on_two();
        menu.paint();
        menu.change(next);
        assert_waits_for_a_frame(menu, shown);
    }
}

#[test]
fn keys_and_further_changes_before_a_frame_confirm_no_unseen_entry() {
    let mut menu = Menu::open(vec![entry("A"), entry("B")]);
    menu.key("ArrowDown");
    menu.change(vec![entry("C"), entry("D")]);
    menu.change(vec![entry("C"), entry("D"), entry("E")]);
    assert_waits_for_a_frame(menu, 0);

    let mut menu = Menu::open(vec![entry("A"), entry("B")]);
    menu.change(vec![entry("A"), entry("New")]);
    menu.key("ArrowDown");
    assert_waits_for_a_frame(menu, 1);
}

#[test]
fn an_entry_that_is_still_highlighted_is_confirmed_before_a_paint() {
    let mut menu = Menu::open(vec![entry("A"), entry("B")]);
    menu.key("ArrowDown");
    menu.change(vec![entry("New"), entry("A"), entry("B")]);
    menu.change(vec![entry("B"), entry("A")]);
    menu.key("Enter");
    assert_eq!(menu.command(), Some(0));

    let mut menu = submenu_on_two();
    menu.change(vec![group("More", &["Two", "One"]), entry("A")]);
    menu.key("Enter");
    assert_eq!(menu.command(), Some(0));
}

#[test]
fn unchanged_entries_leave_the_painted_menu_alone() {
    let mut menu = Menu::open(vec![entry("A"), entry("B")]);
    menu.change(vec![entry("A"), entry("B")]);
    assert_eq!(menu.menus.active_panels().expect("painted").rows.len(), 2);
}
