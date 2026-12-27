//! The window's interaction state across rebuilds and tree replacement.

use super::*;
use mikui_core::components::{Button, MenuList, ScrollArea, Select, Text};
use std::{cell::Cell, rc::Rc};

/// Two calls build trees with equal ids that differ in one text.
fn fixture(tag: &str, presses: &Rc<Cell<u32>>) -> mikui_core::components::Mikui {
    let button = |label: &str| {
        let presses = presses.clone();
        Button::new(label).on_press(move || presses.set(presses.get() + 1))
    };
    let mut area = ScrollArea::new();
    for row in 0..60 {
        area = area.child(Text::new(format!("row {row}")));
    }
    mikui_core::components::Mikui::new()
        .child(Text::new(tag))
        .child(button("first"))
        .child(button("second"))
        .child(area)
}

fn console(tag: &str, presses: &Rc<Cell<u32>>) -> Mikui {
    let mut app = Mikui::from_core(fixture(tag, presses)).unwrap();
    app.app.set_last_terminal_size((80, 24));
    app.build_layout();
    app
}

fn row_node(app: &Mikui, index: usize) -> Option<NodeId> {
    match app.selectables[index].id() {
        crate::components::SelectableId::Node(node) => Some(node),
        _ => None,
    }
}

fn painted(app: &Mikui) -> String {
    let mut frame = StyledFrame::new((80, 24));
    app.render_content(true, (80, 24), &mut frame).unwrap();
    format!("{:?}", frame.rows)
}

/// Move the cursor and page the area, so there is state to lose.
fn use_it(app: &mut Mikui) -> NodeId {
    app.step_cursor(false);
    let area = app.scroll_area_ids[0];
    app.app.scroll_page_down();
    app.build_layout();
    assert_eq!(app.app.selected_index(), 1);
    assert_eq!(app.app.scroll_page(), 1);
    area
}

#[test]
fn the_focused_node_follows_the_cursor() {
    let presses = Rc::default();
    let mut app = console("old", &presses);
    assert_eq!(app.app.interaction.focused_node, row_node(&app, 0));
    app.step_cursor(false);
    assert_eq!(app.app.interaction.focused_node, row_node(&app, 1));
    app.focus_control(0);
    assert_eq!(app.app.interaction.focused_node, row_node(&app, 0));

    let mut menu = Mikui::new().unwrap().child(MenuList::new().item("one"));
    menu.build_layout();
    assert_eq!(row_node(&menu, 0), None);
    assert_eq!(menu.app.interaction.focused_node, None);
}

#[test]
fn a_rebuild_keeps_live_state_and_drops_it_with_the_node() {
    let presses = Rc::default();
    let mut app = console("old", &presses);
    let area = use_it(&mut app);
    let second = row_node(&app, 1).unwrap();
    app.core.tree_mut().mark_dirty();
    app.build_layout();
    assert_eq!(app.app.interaction.focused_node, Some(second));
    assert_eq!(app.app.scroll_page(), 1);

    app.core.tree_mut().remove_node(area).unwrap();
    app.core.tree_mut().remove_node(second).unwrap();
    app.build_layout();
    assert!(app.app.scroll_pages().is_empty());
    assert_eq!(app.app.focused_scroll_area(), None);
    assert_eq!(app.app.interaction.focused_node, row_node(&app, 0));
}

#[test]
fn a_replaced_tree_takes_no_state_from_the_old_one() {
    let presses = Rc::default();
    let mut app = console("old", &presses);
    app.retained_layout = Some(RetainedLayout::default());
    app.build_layout();
    use_it(&mut app);
    app.editing = true;

    app.core = fixture("new", &presses);
    app.build_layout();

    assert_eq!(app.app.selected_index(), 0);
    assert_eq!(app.app.scroll_page(), 0);
    assert!(!app.editing);
    assert_eq!(app.app.interaction.focused_node, row_node(&app, 0));
    let screen = painted(&app);
    assert!(
        screen.contains("new") && !screen.contains("old"),
        "{screen}"
    );
}

#[test]
fn input_before_the_rebuild_does_not_act_on_an_old_row() {
    let old = Rc::default();
    let new = Rc::default();
    let mut app = console("old", &old);
    use_it(&mut app);

    app.core = fixture("new", &new);
    app.handle_enter();

    assert_eq!((old.get(), new.get()), (0, 0));
    assert_eq!(app.app.selected_index(), 0);
    assert!(painted(&app).contains("new"));
    // The next input acts on the new rows.
    app.handle_enter();
    assert_eq!(new.get(), 1);
}

#[test]
fn two_consoles_hold_independent_focus_and_scroll() {
    let presses = Rc::default();
    let mut first = console("one", &presses);
    let mut second = console("two", &presses);
    use_it(&mut first);
    second.build_layout();
    assert_eq!(second.app.scroll_page(), 0);
    assert_eq!(second.app.interaction.focused_node, row_node(&second, 0));
    assert_eq!(first.app.interaction.focused_node, row_node(&first, 1));
    assert_eq!(row_node(&first, 1), row_node(&second, 1));
}

/// Equal-id trees with no scrolling, so the retained row cache is used.
fn plain(tag: &str) -> mikui_core::components::Mikui {
    mikui_core::components::Mikui::new()
        .child(Text::new(tag))
        .child(Button::new("go"))
}

#[test]
fn a_replaced_tree_is_not_replayed_from_the_row_cache() {
    let mut app = Mikui::from_core(plain("old")).unwrap();
    app.app.set_last_terminal_size((80, 24));
    app.retained_layout = Some(RetainedLayout::default());
    app.build_layout();
    app.build_layout();
    assert!(painted(&app).contains("old"));

    let next = plain("new");
    let (old, new) = (app.core.tree(), next.tree());
    assert_eq!(
        old.nodes().map(|n| n.id).collect::<Vec<_>>(),
        new.nodes().map(|n| n.id).collect::<Vec<_>>()
    );
    assert_eq!(
        old.subtree_revision(old.root()),
        new.subtree_revision(new.root())
    );
    assert_eq!(old.epoch(), new.epoch());
    app.core = next;
    app.build_layout();

    let screen = painted(&app);
    assert!(
        screen.contains("new") && !screen.contains("old"),
        "{screen}"
    );
}

#[test]
fn a_replaced_tree_keeps_its_own_open_select() {
    let select = || {
        let mut core = mikui_core::components::Mikui::new()
            .child(Button::new("first"))
            .child(Select::new().option("a").option("b"));
        // As the console's own constructors do.
        mikui_core::components::overlay::keep_select_inline(core.tree_mut());
        let tree = core.tree_mut();
        // A real Select's trigger is inside its wrapper.
        let wrapper = tree.get(tree.root()).unwrap().children[1];
        let node = tree.get(wrapper).unwrap().children[0];
        mikui_core::components::select::open(tree, node);
        core
    };
    let mut app = Mikui::from_core(select()).unwrap();
    app.app.set_last_terminal_size((80, 24));
    app.build_layout();
    app.app.set_selected_index(1);
    let node = app.selected_select().expect("the select row");
    let open = |app: &Mikui| {
        matches!(
            app.core.tree().get(node).map(|n| &n.kind),
            Some(NodeKind::Custom { props, .. }) if props["open"] == true
        )
    };
    assert!(open(&app));

    app.core = select();
    app.build_layout();

    assert!(open(&app));
}
