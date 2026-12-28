//! The real Select: its list, keys, pointer, and agreement with the overlay
//! stack.

mod common;

use common::*;
use mikui_core::components::overlay::{self, Bounds, Input};
use mikui_core::components::{
    alert_dialog, field::set_field_errors, select, Button, Checkbox, Dialog, DropdownMenu, Field,
    FieldGroup, FieldOrientation, FieldSet, MenuEntry, Mikui, Select, SelectOption, Text,
};
use mikui_runtime::semantics::{declared_access_semantics, AccessRole};
use mikui_runtime::{AppTree, NodeId, NodeKind};
use mikui_style::measured::shadcn_nova::select_list;
use serde_json::Value;

const VIEW: Bounds = Bounds {
    x: 0.,
    y: 0.,
    width: 800.,
    height: 600.,
};

/// Banana is disabled.
fn fruit() -> Select {
    Select::new()
        .aria_label("Fruit")
        .placeholder("Pick")
        .item(SelectOption::new("apple", "Apple"))
        .item(SelectOption::new("banana", "Banana").disabled(true))
        .item(SelectOption::new("blueberry", "Blueberry"))
        .item(SelectOption::new("cherry", "Cherry"))
}

fn built(select: Select) -> (AppTree, NodeId) {
    let tree = Mikui::new().child(select).into_parts().0;
    let id = triggers(&tree)[0];
    (tree, id)
}

fn triggers(tree: &AppTree) -> Vec<NodeId> {
    below(tree, tree.root())
        .into_iter()
        .filter(|&id| {
            matches!(&tree.get(id).unwrap().kind,
                NodeKind::Custom { type_name, .. } if type_name == "select")
        })
        .collect()
}

fn props(tree: &AppTree, id: NodeId) -> Value {
    let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
        panic!("not a select")
    };
    props.clone()
}

/// Whether the props and the overlay stack both say the list is open.
fn open(tree: &AppTree, id: NodeId) -> bool {
    let said = props(tree, id)["open"] == true;
    let root = tree.get(id).unwrap().parent.unwrap();
    let stacked = overlay::layers(tree, VIEW)
        .iter()
        .any(|layer| layer.root == root);
    assert_eq!(said, stacked, "the props and the overlay stack disagree");
    assert_eq!(
        attribute(tree, id, "aria-expanded").as_deref(),
        Some(if said { "true" } else { "false" })
    );
    said
}

/// `(selected, highlighted)`.
fn at(tree: &AppTree, id: NodeId) -> (Option<u64>, Option<u64>) {
    let props = props(tree, id);
    (props["selected"].as_u64(), props["highlighted"].as_u64())
}

fn attribute(tree: &AppTree, id: NodeId, name: &str) -> Option<String> {
    let attributes = tree.presentation::<mikui_runtime::view_geometry::ElementAttributes>(id)?;
    attributes
        .0
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.clone())
}

fn with_role(tree: &AppTree, role: &str) -> Vec<NodeId> {
    below(tree, tree.root())
        .into_iter()
        .filter(|&id| attribute(tree, id, "role").as_deref() == Some(role))
        .collect()
}

fn press(tree: &mut AppTree, id: NodeId, key: &str) {
    if let Some(action) = select::key_down(tree, id, key) {
        tree.fire_action(action);
    }
}

#[test]
fn closed_keys() {
    for (start, key, opens, highlighted) in [
        (None, "Enter", true, Some(0)),
        (None, " ", true, Some(0)),
        (None, "ArrowDown", true, Some(0)),
        (None, "ArrowUp", true, Some(3)),
        (Some(2), "Enter", true, Some(2)),
        (Some(2), "ArrowUp", true, Some(2)),
        (None, "Home", false, None),
        (None, "End", false, None),
        (None, "PageDown", false, None),
        (None, "Escape", false, None),
        (None, "Tab", false, None),
    ] {
        let (mut tree, id) = built(match start {
            Some(at) => fruit().selected(at),
            None => fruit(),
        });
        let before = at(&tree, id);
        press(&mut tree, id, key);
        assert_eq!(open(&tree, id), opens, "{key}");
        assert_eq!(at(&tree, id).0, start.map(|at| at as u64), "{key}");
        let expected = if opens { highlighted } else { before.1 };
        assert_eq!(at(&tree, id).1, expected, "{key}");
    }
}

#[test]
fn open_keys() {
    for (from, key, stays, selected, highlighted) in [
        (0, "ArrowDown", true, None, Some(1)),
        (1, "ArrowDown", true, None, Some(2)),
        (3, "ArrowDown", true, None, Some(3)),
        (0, "ArrowUp", true, None, Some(0)),
        (2, "Home", true, None, Some(0)),
        (0, "End", true, None, Some(3)),
        (0, "PageDown", true, None, Some(0)),
        (2, "PageUp", true, None, Some(2)),
        (2, "Enter", false, Some(2), Some(2)),
        (2, " ", false, Some(2), Some(2)),
        (1, "Enter", true, None, Some(1)),
        (2, "Tab", false, None, None),
        (2, "Escape", false, None, None),
    ] {
        let (mut tree, id) = built(fruit());
        press(&mut tree, id, "Enter");
        press(&mut tree, id, "Home");
        for _ in 0..from {
            press(&mut tree, id, "ArrowDown");
        }
        press(&mut tree, id, key);
        assert_eq!(open(&tree, id), stays, "{from} {key}");
        assert_eq!(at(&tree, id), (selected, highlighted), "{from} {key}");
    }
}

fn typed(tree: &mut AppTree, id: NodeId, text: &str, mut now: f64) {
    for character in text.chars() {
        if let Some(Some(action)) = select::typeahead(tree, id, character, now) {
            tree.fire_action(action);
        }
        now += 10.;
    }
}

#[test]
fn typeahead() {
    let (mut tree, id) = built(fruit());
    typed(&mut tree, id, "c", 0.);
    assert!(!open(&tree, id));
    assert_eq!(at(&tree, id).0, Some(3));
    typed(&mut tree, id, "b", 2000.);
    assert_eq!(at(&tree, id).0, Some(2), "Banana is disabled");

    let (mut tree, id) = built(fruit());
    press(&mut tree, id, "Enter");
    typed(&mut tree, id, "blu", 0.);
    assert!(open(&tree, id));
    assert_eq!(at(&tree, id), (None, Some(2)));
    typed(&mut tree, id, "a", 2000.);
    assert_eq!(at(&tree, id).1, Some(0));
}

#[test]
fn a_first_search_starts_at_the_first_option() {
    let (mut tree, id) = built(Select::new().option("Apple").option("Apricot"));
    typed(&mut tree, id, "a", 0.);
    assert_eq!(at(&tree, id).0, Some(0));
}

#[test]
fn a_closed_list_keeps_its_search_after_a_match() {
    let typed_from_closed = |labels: [&str; 2], text: &str| {
        let (mut tree, id) = built(Select::new().option(labels[0]).option(labels[1]));
        typed(&mut tree, id, text, 0.);
        assert!(!open(&tree, id));
        at(&tree, id).0
    };
    assert_eq!(typed_from_closed(["Banana", "Blueberry"], "bl"), Some(1));
    assert_eq!(typed_from_closed(["Banana", "Blueberry"], "bb"), Some(1));
    assert_eq!(typed_from_closed(["New", "New York"], "new y"), Some(1));
}

/// A host offers a character to the search before it offers it as a key.
#[test]
fn space_belongs_to_a_running_search() {
    let (mut tree, id) = built(Select::new().option("New").option("New York"));
    press(&mut tree, id, "Enter");
    typed(&mut tree, id, "new y", 0.);
    assert!(open(&tree, id));
    assert_eq!(at(&tree, id), (None, Some(1)));
    assert!(select::typeahead(&mut tree, id, ' ', 2000.).is_none());
}

#[test]
fn the_pointer() {
    let (mut tree, id) = built(fruit());
    select::toggle(&mut tree, id);
    assert!(open(&tree, id));
    assert_eq!(at(&tree, id), (None, Some(0)));
    select::hover(&mut tree, id, Some(2));
    assert_eq!(at(&tree, id).1, Some(2));
    select::hover(&mut tree, id, Some(1));
    assert_eq!(at(&tree, id).1, None, "a disabled item is out of reach");
    select::hover(&mut tree, id, None);
    assert_eq!(at(&tree, id).1, None);

    assert!(select::release_on_item(&mut tree, id, 2, 100., 0.).is_none());
    assert!(open(&tree, id), "too soon and not dragged");
    select::release_on_item(&mut tree, id, 2, 100., 8.);
    assert!(!open(&tree, id));
    assert_eq!(at(&tree, id).0, Some(2));

    select::toggle(&mut tree, id);
    select::release_on_item(&mut tree, id, 2, 100., 20.);
    assert!(open(&tree, id), "the chosen item waits");
    select::release_on_item(&mut tree, id, 2, 400., 0.);
    assert!(!open(&tree, id));

    select::toggle(&mut tree, id);
    let trigger = Bounds {
        x: 10.,
        y: 10.,
        width: 100.,
        height: 32.,
    };
    select::release_outside(&mut tree, id, (111., 20.), trigger);
    assert!(open(&tree, id));
    select::release_outside(&mut tree, id, (300., 300.), trigger);
    assert!(!open(&tree, id));

    select::toggle(&mut tree, id);
    select::toggle(&mut tree, id);
    assert!(!open(&tree, id));
}

#[test]
fn routed_input_opens_chooses_and_closes() {
    let (mut tree, id) = built(fruit());
    assert!(overlay::routed(&tree, id));
    overlay::route(&mut tree, id, Input::Activate, VIEW);
    assert!(open(&tree, id));
    let item = with_role(&tree, "option")[3];
    overlay::route(&mut tree, item, Input::Hover, VIEW);
    assert_eq!(at(&tree, id).1, Some(3));
    let focus = overlay::route(&mut tree, item, Input::Activate, VIEW);
    assert_eq!(focus, Some(id));
    assert!(!open(&tree, id));
    assert_eq!(at(&tree, id).0, Some(3));
}

#[test]
fn every_way_of_closing_reaches_both_sides() {
    type Way = (&'static str, fn(&mut AppTree, NodeId));
    let ways: [Way; 6] = [
        ("a press outside", |tree, _| {
            overlay::dismiss(tree, true);
        }),
        ("Escape on the stack", |tree, _| {
            overlay::dismiss(tree, false);
        }),
        ("Tab", |tree, id| {
            select::key_down(tree, id, "Tab");
        }),
        ("focus loss", |tree, id| {
            assert!(overlay::dismiss_on_focus_exit(tree, id));
        }),
        ("select::close", |tree, id| {
            select::close(tree, id);
        }),
        ("select::toggle", |tree, id| {
            select::toggle(tree, id);
        }),
    ];
    for (name, way) in ways {
        let (mut tree, id) = built(fruit().selected(2));
        select::open(&mut tree, id);
        assert!(open(&tree, id), "{name}");
        select::highlight_next(&mut tree, id);
        way(&mut tree, id);
        assert!(!open(&tree, id), "{name}");
        assert_eq!(at(&tree, id), (Some(2), Some(2)), "{name}");
        select::open(&mut tree, id);
        assert!(open(&tree, id), "{name}: opens again");
    }
}

#[test]
fn another_list_closes_this_one() {
    let mut tree = Mikui::new().child(fruit()).child(fruit()).into_parts().0;
    let [first, second] = triggers(&tree)[..] else {
        panic!("two selects")
    };
    select::open(&mut tree, first);
    select::open(&mut tree, second);
    assert!(!open(&tree, first));
    assert!(open(&tree, second));
}

#[test]
fn a_view_that_runs_again_keeps_the_open_list() {
    let screen = Screen::new(fruit().selected(0));
    let id = triggers(&screen.live.borrow())[0];
    select::open(&mut screen.live.borrow_mut(), id);
    press(&mut screen.live.borrow_mut(), id, "End");
    let outcome = screen.run(fruit().selected(0)).unwrap();
    {
        let tree = screen.live.borrow();
        assert!(open(&tree, id));
        assert_eq!(at(&tree, id), (Some(0), Some(3)));
        assert!(!outcome.changed, "{outcome:?}");
    }

    // Other words for the same choices.
    let renamed = Select::new()
        .aria_label("Fruit")
        .placeholder("Choisir")
        .item(SelectOption::new("apple", "Pomme"))
        .item(SelectOption::new("banana", "Banane").disabled(true))
        .item(SelectOption::new("blueberry", "Myrtille"))
        .item(SelectOption::new("cherry", "Cerise"));
    screen.run(renamed).unwrap();
    let tree = screen.live.borrow();
    assert!(open(&tree, id));
    assert_eq!(at(&tree, id), (Some(0), Some(3)));
    assert_eq!(select::trigger_label(&props(&tree, id)), "Pomme");
    let names: Vec<_> = with_role(&tree, "option")
        .into_iter()
        .filter_map(|id| attribute(&tree, id, "aria-label"))
        .collect();
    assert_eq!(names, ["Pomme", "Banane", "Myrtille", "Cerise"]);
}

#[test]
fn a_reset_does_not_take_another_kind_of_item_for_the_built_one() {
    let valued = |value: &str, label: &str| SelectOption::new(value, label);
    let without = SelectOption::without_value;
    let positional = || Select::new().option("A").option("B").selected(1);
    for (under, built_with, next) in [
        (
            "a placeholder replaced by a valued option",
            Select::new().item(valued("a", "A")).item(without("Any")),
            Select::new()
                .item(valued("a", "A"))
                .item(valued("b", "B"))
                .selected(0),
        ),
        (
            "a placeholder replaced by an option of the same label",
            Select::new().item(valued("a", "A")).item(without("Any")),
            Select::new()
                .item(valued("a", "A"))
                .option("Any")
                .selected(0),
        ),
        (
            "a positional option replaced by a placeholder",
            positional(),
            Select::new().option("A").item(without("Any")).selected(0),
        ),
        (
            "a positional option replaced by one of the same label without a value",
            positional(),
            Select::new().option("A").item(without("B")).selected(0),
        ),
        (
            "a positional option replaced by a valued one",
            positional(),
            Select::new().option("A").item(valued("c", "C")).selected(0),
        ),
    ] {
        let screen = Screen::new(built_with);
        let id = triggers(&screen.live.borrow())[0];
        screen.run(next).unwrap();
        select::reset(&mut screen.live.borrow_mut(), id);
        assert_eq!(at(&screen.live.borrow(), id).0, Some(0), "{under}");
    }

    // A renamed option named by its place keeps it.
    let screen = Screen::new(positional());
    let id = triggers(&screen.live.borrow())[0];
    screen
        .run(Select::new().option("A").option("Bee").selected(0))
        .unwrap();
    select::reset(&mut screen.live.borrow_mut(), id);
    assert_eq!(at(&screen.live.borrow(), id).0, Some(1));
}

#[test]
fn options_that_go_away_take_the_choice_with_them() {
    let screen = Screen::new(fruit().selected(3));
    let id = triggers(&screen.live.borrow())[0];
    select::open(&mut screen.live.borrow_mut(), id);
    let fewer = Select::new()
        .aria_label("Fruit")
        .placeholder("Pick")
        .item(SelectOption::new("apple", "Apple"))
        .item(SelectOption::new("kiwi", "Kiwi"));
    screen.run(fewer).unwrap();
    let tree = screen.live.borrow();
    assert!(open(&tree, id));
    assert_eq!(at(&tree, id).0, None);
    assert_eq!(with_role(&tree, "option").len(), 2);
    assert_eq!(
        attribute(&tree, id, "data-placeholder"),
        Some(String::new())
    );
}

#[test]
fn a_select_disabled_or_removed_by_its_view_leaves_no_list() {
    let screen = Screen::new(fruit());
    let id = triggers(&screen.live.borrow())[0];
    select::open(&mut screen.live.borrow_mut(), id);
    screen.run(fruit().disabled(true)).unwrap();
    assert!(!open(&screen.live.borrow(), id));
    select::open(&mut screen.live.borrow_mut(), id);
    assert!(!open(&screen.live.borrow(), id));

    let screen = Screen::new(fruit());
    let id = triggers(&screen.live.borrow())[0];
    select::open(&mut screen.live.borrow_mut(), id);
    screen.run(Text::new("gone")).unwrap();
    assert!(overlay::layers(&screen.live.borrow(), VIEW).is_empty());
}

#[test]
fn nothing_is_chosen_until_something_is() {
    let (tree, id) = built(Select::new().option("A").option("B"));
    assert_eq!(at(&tree, id).0, None);
    assert!(select::is_placeholder(&props(&tree, id)));
    let (tree, id) = built(Select::native("x").option("A"));
    assert_eq!(at(&tree, id).0, Some(0));
    assert!(with_role(&tree, "listbox").is_empty());
}

#[test]
fn an_item_without_a_value_is_a_choice_with_an_empty_value() {
    let (mut tree, id) = built(
        Select::new()
            .item(SelectOption::new("a", "A"))
            .item(SelectOption::without_value("Any")),
    );
    assert_eq!(at(&tree, id).0, Some(1));
    assert!(select::is_placeholder(&props(&tree, id)));
    assert_eq!(select::trigger_label(&props(&tree, id)), "Any");
    assert_eq!(select::selected_value(&props(&tree, id)), Some(""));
    select::select(&mut tree, id, 0);
    assert!(!select::is_placeholder(&props(&tree, id)));
    select::reset(&mut tree, id);
    assert!(select::is_placeholder(&props(&tree, id)));
}

#[test]
fn the_nodes_say_what_they_are() {
    let (mut tree, id) = built(
        Select::new()
            .aria_label("Food")
            .group("Fruit", [SelectOption::new("a", "Apple")])
            .separator()
            .group("Other", [SelectOption::new("b", "Bread").disabled(true)])
            .selected(0),
    );
    assert_eq!(attribute(&tree, id, "role").as_deref(), Some("combobox"));
    assert_eq!(attribute(&tree, id, "aria-label").as_deref(), Some("Food"));
    assert_eq!(attribute(&tree, id, "aria-controls"), None);
    select::open(&mut tree, id);
    let list = with_role(&tree, "listbox")[0];
    assert_eq!(
        attribute(&tree, id, "aria-controls"),
        attribute(&tree, list, "id")
    );
    let groups: Vec<_> = with_role(&tree, "group")
        .into_iter()
        .filter_map(|id| attribute(&tree, id, "aria-label"))
        .collect();
    assert_eq!(groups, ["Fruit", "Other"]);
    let options = with_role(&tree, "option");
    let states: Vec<_> = options
        .iter()
        .map(|&id| {
            (
                attribute(&tree, id, "aria-selected").unwrap(),
                attribute(&tree, id, "aria-disabled").unwrap(),
            )
        })
        .collect();
    assert_eq!(
        states,
        [
            ("true".into(), "false".into()),
            ("false".into(), "true".into())
        ]
    );
    for &node in &with_role(&tree, "separator") {
        assert_eq!(
            attribute(&tree, node, "aria-hidden").as_deref(),
            Some("true")
        );
    }
    assert_eq!(with_role(&tree, "separator").len(), 1);
    let role = |id| {
        let node = tree.get(id).unwrap();
        declared_access_semantics(&tree, node, Default::default()).map(|found| found.role)
    };
    assert_eq!(role(list), Some(AccessRole::ListBox));
    assert_eq!(role(options[0]), Some(AccessRole::ListBoxOption(true)));
}

#[test]
fn a_field_with_an_empty_label_leaves_the_name_to_the_control() {
    let labelled = |label: &str| {
        let tree = Mikui::new()
            .child(Field::new(label, fruit()))
            .into_parts()
            .0;
        let texts = below(&tree, tree.root())
            .into_iter()
            .filter(|&id| {
                matches!(&tree.get(id).unwrap().kind,
                    NodeKind::Text(text) if text.for_id.is_some())
            })
            .count();
        let id = triggers(&tree)[0];
        (texts, attribute(&tree, id, "aria-label"))
    };
    assert_eq!(labelled("Snack"), (1, Some("Fruit".into())));
    assert_eq!(labelled(""), (0, Some("Fruit".into())));
}

#[test]
fn the_overlay_places_the_list_where_the_position_says() {
    let trigger = Bounds {
        x: 100.,
        y: 300.,
        width: 200.,
        height: 32.,
    };
    let inside = |x, y| Bounds {
        x,
        y,
        width: 60.,
        height: 20.,
    };
    let (value, text) = (inside(111., 306.), inside(10., 34.));
    for touch in [false, true] {
        let (mut tree, id) = built(fruit().selected(2));
        select::open(&mut tree, id);
        select::set_list_metrics(
            &mut tree,
            id,
            select::ListMetrics {
                value: Some(value),
                text: Some(text),
                content_height: 120.,
                touch,
            },
        );
        let mut layer = overlay::layers(&tree, VIEW)[0];
        overlay::place(&tree, &mut layer, VIEW, trigger);
        let expected = select::position::place_list(&select::position::ListInput {
            viewport: VIEW,
            trigger,
            value: Some(value),
            text: Some(text),
            width: 200_f32.max(select_list::PANEL_MIN_WIDTH),
            content_height: 120.,
            rtl: false,
            align_item: !touch,
        });
        assert_eq!(layer.rect, expected.rect, "touch {touch}");
        let over = layer.rect.y < trigger.y + trigger.height;
        assert_eq!(over, !touch, "{:?}", layer.rect);
    }
}

fn button(tree: &AppTree, label: &str) -> NodeId {
    below(tree, tree.root())
        .into_iter()
        .find(|&id| {
            matches!(&tree.get(id).unwrap().kind,
                NodeKind::Button(button) if button.label == label)
        })
        .expect("a button")
}

#[test]
fn another_popup_and_the_list_take_turns() {
    let mut tree = Mikui::new()
        .child(DropdownMenu::new(Button::new("More")).entries([MenuEntry::new("One")]))
        .child(fruit())
        .into_parts()
        .0;
    let id = triggers(&tree)[0];
    let more = button(&tree, "More");
    select::open(&mut tree, id);
    overlay::activate(&mut tree, more, VIEW);
    assert!(!open(&tree, id));
    assert_eq!(overlay::layers(&tree, VIEW).len(), 1);
    select::open(&mut tree, id);
    assert!(open(&tree, id));
    assert_eq!(overlay::layers(&tree, VIEW).len(), 1);
}

#[test]
fn a_list_in_a_dialog_closes_alone() {
    let mut tree = Mikui::new()
        .child(Dialog::new("Edit", "Title").child(fruit()))
        .into_parts()
        .0;
    let id = triggers(&tree)[0];
    let dialog = below(&tree, tree.root())
        .into_iter()
        .find(|&id| {
            matches!(&tree.get(id).unwrap().kind,
                NodeKind::Custom { type_name, .. } if type_name == "alert_dialog_trigger")
        })
        .unwrap();
    assert!(alert_dialog::open_alert_dialog(&mut tree, dialog));
    select::open(&mut tree, id);
    assert!(open(&tree, id));
    overlay::dismiss(&mut tree, false);
    assert!(!open(&tree, id));
    assert_eq!(alert_dialog::open_trigger_ids(&tree), [dialog]);
}

#[test]
fn a_field_shows_its_invalid_and_required_state_on_the_trigger() {
    let mut tree = Mikui::new()
        .child(Field::new("Snack", fruit()).required(true))
        .into_parts()
        .0;
    let id = triggers(&tree)[0];
    let field = tree.get(tree.root()).unwrap().children[0];
    let shows = |tree: &AppTree, name| attribute(tree, id, name).is_some();
    assert!(shows(&tree, "aria-required"));
    assert!(!shows(&tree, "aria-invalid"));
    set_field_errors(&mut tree, field, ["Choose one."]).unwrap();
    assert!(shows(&tree, "aria-invalid"));
    set_field_errors(&mut tree, field, Vec::<String>::new()).unwrap();
    assert!(!shows(&tree, "aria-invalid"));
    let (tree, id) = built(fruit().invalid(true));
    assert!(attribute(&tree, id, "aria-invalid").is_some());
}

/// A field with no words has no box beside its control to take a gap.
#[test]
fn an_empty_label_leaves_no_empty_box_in_any_layout() {
    let empty_boxes = |field: Field| {
        let tree = Mikui::new().child(field).into_parts().0;
        let field = tree.get(tree.root()).unwrap().children[0];
        tree.get(field)
            .unwrap()
            .children
            .iter()
            .filter(|&&id| {
                let node = tree.get(id).unwrap();
                node.children.is_empty() && !matches!(node.kind, NodeKind::Custom { .. })
            })
            .count()
    };
    for orientation in [
        FieldOrientation::Vertical,
        FieldOrientation::Horizontal,
        FieldOrientation::Responsive,
    ] {
        let select = Field::new("", fruit()).orientation(orientation);
        assert_eq!(empty_boxes(select), 0, "{orientation:?}");
        let checkbox = Field::new("", Checkbox::new()).orientation(orientation);
        assert_eq!(empty_boxes(checkbox), 0, "{orientation:?}");
        let required = Field::new("", fruit())
            .orientation(orientation)
            .required_indicator();
        assert_eq!(empty_boxes(required), 0, "{orientation:?}");
    }
}

#[test]
fn a_field_set_disabled_by_its_view_closes_the_list_inside() {
    let form = |disabled| {
        FieldSet::new(
            "Order",
            FieldGroup::new().child(Field::new("Snack", fruit())),
        )
        .disabled(disabled)
    };
    let screen = Screen::new(form(false));
    let id = triggers(&screen.live.borrow())[0];
    select::open(&mut screen.live.borrow_mut(), id);
    assert!(open(&screen.live.borrow(), id));
    screen.run(form(true)).unwrap();
    assert!(!open(&screen.live.borrow(), id));
}

#[test]
fn a_disabled_option_chosen_for_the_list_is_shown_as_the_choice() {
    let (mut tree, id) = built(fruit().selected(1));
    assert_eq!(at(&tree, id), (Some(1), Some(1)));
    select::open(&mut tree, id);
    assert_eq!(at(&tree, id), (Some(1), Some(1)));
}

#[test]
fn a_group_without_a_name_has_no_heading() {
    let (tree, _) = built(Select::new().group("", [SelectOption::new("a", "A")]));
    let group = with_role(&tree, "group");
    assert_eq!(group.len(), 1);
    assert_eq!(attribute(&tree, group[0], "aria-label"), None);
    assert_eq!(with_slot_count(&tree, "select-label"), 0);
}

fn with_slot_count(tree: &AppTree, slot: &str) -> usize {
    below(tree, tree.root())
        .into_iter()
        .filter(|&id| attribute(tree, id, "data-slot").as_deref() == Some(slot))
        .count()
}
