use std::cell::{Cell as Flag, RefCell};
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::Duration;

use mikui_runtime::{AppTree, ButtonVariant, NodeId, NodeKind, TextVariant, WindowedRows};

use super::*;
use crate::application::{Application, EventContext, RunningWindow, Window};
use crate::components::{
    Button, Checkbox, Item, Mikui, Table, TableCell, TableRow, Text, TextField, Textarea, View,
};
use crate::platform::{PlatformEvent, TestPlatform, TimerToken};

fn text(tree: &AppTree, content: &str) -> NodeId {
    tree.nodes()
        .find(|node| matches!(&node.kind, NodeKind::Text(text) if text.content == content))
        .unwrap_or_else(|| panic!("no text {content:?}"))
        .id
}

fn first_child(tree: &AppTree) -> NodeId {
    tree.get(tree.root()).unwrap().children[0]
}

fn contents(tree: &AppTree, nodes: &[NodeId]) -> Vec<String> {
    nodes
        .iter()
        .map(|&id| source(tree, id).unwrap().to_owned())
        .collect()
}

fn at(node: NodeId, offset: usize) -> TextPosition {
    TextPosition::Node { node, offset }
}

/// A state with everything in `container` selected.
fn all(tree: &mut AppTree, container: NodeId) -> InteractionState {
    let mut state = InteractionState::default();
    state.bind(tree);
    assert!(state.select_all(tree, container));
    state
}

#[test]
fn the_nearest_setting_wins_in_both_directions() {
    let app = Mikui::new()
        .child(
            View::new()
                .selectable(true)
                .child(Text::new("in"))
                .child(Text::new("own off").selectable(false))
                .child(
                    View::new()
                        .selectable(false)
                        .child(Text::new("out"))
                        .child(Text::new("own on").selectable(true))
                        .child(View::new().selectable(true).child(Text::new("back"))),
                ),
        )
        .child(Text::new("unset"))
        .child(Text::new("lone").selectable(true));
    let tree = app.tree();
    let outer = first_child(tree);
    for (content, selectable, container) in [
        ("in", true, Some(outer)),
        ("own off", false, None),
        ("out", false, None),
        ("own on", true, Some(text(tree, "own on"))),
        ("unset", false, None),
        ("lone", true, Some(text(tree, "lone"))),
    ] {
        let node = text(tree, content);
        assert_eq!(takes_part(tree, node), selectable, "{content}");
        assert_eq!(selection_container(tree, node), container, "{content}");
    }
    let back = text(tree, "back");
    assert_eq!(
        selection_container(tree, back),
        tree.get(back).unwrap().parent
    );
    assert_eq!(selection_container(tree, outer), Some(outer));
    assert_eq!(
        contents(
            tree,
            &InteractionState::default().selectable_texts(tree, outer)
        ),
        ["in"]
    );
}

#[test]
fn the_outermost_selectable_view_is_the_container() {
    let app = Mikui::new().child(
        View::new()
            .selectable(true)
            .child(View::new().child(View::new().selectable(true).child(Text::new("deep")))),
    );
    let tree = app.tree();
    assert_eq!(
        selection_container(tree, text(tree, "deep")),
        Some(first_child(tree))
    );
}

#[test]
fn controls_and_fields_inside_a_selectable_view_take_no_part() {
    let app = Mikui::new().child(
        View::new()
            .selectable(true)
            .child(Text::new("heading"))
            .child(Button::new("button label"))
            .child(TextField::new("field value").placeholder("Name"))
            .child(
                TextField::new("hunter2")
                    .placeholder("Password")
                    .kind(mikui_runtime::TextFieldKind::Password),
            )
            .child(Textarea::new("area value"))
            .child(Checkbox::new())
            .child(
                crate::components::InputOtp::new(4)
                    .value("1234")
                    .with_feedback("Empty", "Entered "),
            )
            .child(Item::new("linked row").link("/there"))
            .child(Item::new("row with a button").action(Button::new("act"))),
    );
    let mut app = app;
    let tree = app.tree_mut();
    let container = first_child(tree);
    assert_eq!(
        contents(
            tree,
            &InteractionState::default().selectable_texts(tree, container)
        ),
        ["heading", "linked row", "row with a button"]
    );
    // The code is shown by ordinary texts beside its field.
    assert!(!takes_part(tree, text(tree, "1")));
    let state = all(tree, container);
    assert_eq!(
        state.copied_text(tree).as_deref(),
        Some("heading\nlinked row\nrow with a button")
    );
}

#[test]
fn text_inside_a_pressable_view_takes_no_part() {
    let mut tree = AppTree::new();
    let view = tree.push_view(tree.root(), "").unwrap();
    tree.set_selectable(view, Some(true));
    for (name, role) in [("tab", "tab"), ("switch", "switch"), ("link", "link")] {
        let control = tree.push_view(view, "").unwrap();
        tree.set_presentation(control, ElementAttributes(vec![("role", role.into())]));
        tree.push_text(control, name, TextVariant::Body, "")
            .unwrap();
    }
    let pressed = tree.push_view(view, "").unwrap();
    crate::components::view_input::button_view(&mut tree, pressed, "press", Rc::new(|| {}));
    tree.push_text(pressed, "pressed", TextVariant::Body, "")
        .unwrap();
    let button = tree
        .push_button(view, "label", ButtonVariant::Primary, "", None)
        .unwrap();
    tree.push_text(button, "child", TextVariant::Body, "")
        .unwrap();
    let custom = serde_json::json!({"a11y": {"role": "button"}});
    let custom = tree.push_custom(view, "mute", custom, "").unwrap();
    tree.push_text(custom, "muted", TextVariant::Body, "")
        .unwrap();
    assert_eq!(
        InteractionState::default().selectable_texts(&tree, view),
        []
    );
    assert!(!takes_part(&tree, text(&tree, "pressed")));
}

#[test]
fn two_containers_side_by_side_are_apart() {
    let mut app = Mikui::new()
        .child(View::new().selectable(true).child(Text::new("left")))
        .child(View::new().selectable(true).child(Text::new("right")));
    let tree = app.tree_mut();
    let (left, right) = (text(tree, "left"), text(tree, "right"));
    let container = first_child(tree);
    assert_ne!(
        selection_container(tree, left),
        selection_container(tree, right)
    );
    let mut state = all(tree, container);
    assert_eq!(state.copied_text(tree).as_deref(), Some("left"));
    assert!(!state.extend(tree, at(right, 2)));
    assert_eq!(state.selected_range(tree, left), Some(0..4));
    assert_eq!(state.selected_range(tree, right), None);
}

#[test]
fn a_nested_opt_out_is_skipped_by_a_selection_around_it() {
    let mut app = Mikui::new().child(
        View::new()
            .selectable(true)
            .child(Text::new("one"))
            .child(View::new().selectable(false).child(Text::new("two")))
            .child(Text::new("three")),
    );
    let tree = app.tree_mut();
    let container = first_child(tree);
    let state = all(tree, container);
    assert_eq!(state.copied_text(tree).as_deref(), Some("one\nthree"));
    assert_eq!(state.selected_range(tree, text(tree, "two")), None);
}

#[test]
fn a_backward_selection_copies_in_tree_order() {
    let mut app = Mikui::new().child(
        View::new()
            .selectable(true)
            .child(Text::new("first"))
            .child(Text::new("middle\nline"))
            .child(Text::new("last")),
    );
    let tree = app.tree_mut();
    let container = first_child(tree);
    let (first, middle, last) = (
        text(tree, "first"),
        text(tree, "middle\nline"),
        text(tree, "last"),
    );
    let mut state = InteractionState::default();
    state.bind(tree);
    assert!(state.set_text_selection(tree, container, at(last, 2), at(first, 3)));
    let selection = state.text_selection(tree).unwrap();
    assert_eq!(selection.ordered(tree), Some((at(first, 3), at(last, 2))));
    assert_eq!(state.selected_range(tree, first), Some(3..5));
    assert_eq!(state.selected_range(tree, middle), Some(0..11));
    assert_eq!(state.selected_range(tree, last), Some(0..2));
    assert_eq!(
        state.copied_text(tree).as_deref(),
        Some("st\nmiddle\nline\nla")
    );
}

#[test]
fn offsets_stay_on_character_boundaries() {
    let mut app = Mikui::new().child(Text::new("né à").selectable(true));
    let tree = app.tree_mut();
    let node = first_child(tree);
    let mut state = InteractionState::default();
    state.bind(tree);
    // Byte 2 is inside "é" and byte 5 inside "à".
    assert!(state.set_text_selection(tree, node, at(node, 2), at(node, 5)));
    assert_eq!(state.selected_range(tree, node), Some(1..4));
    assert_eq!(state.copied_text(tree).as_deref(), Some("é "));
    assert!(state.select_word(tree, node, 6));
    assert_eq!(state.copied_text(tree).as_deref(), Some("à"));
}

#[test]
fn words_and_lines_follow_the_shared_rules() {
    let mut app = Mikui::new().child(Text::new("one_2 two\nthree").selectable(true));
    let tree = app.tree_mut();
    let node = first_child(tree);
    let mut state = InteractionState::default();
    state.bind(tree);
    assert!(state.select_word(tree, node, 2));
    assert_eq!(state.copied_text(tree).as_deref(), Some("one_2"));
    assert!(state.select_line(tree, node, 7));
    assert_eq!(state.copied_text(tree).as_deref(), Some("one_2 two"));
    assert!(state.select_line(tree, node, 12));
    assert_eq!(state.copied_text(tree).as_deref(), Some("three"));
}

#[test]
fn equal_ends_select_nothing_and_keep_the_container() {
    let mut app = Mikui::new().child(View::new().selectable(true).child(Text::new("word")));
    let tree = app.tree_mut();
    let container = first_child(tree);
    let node = text(tree, "word");
    let mut state = InteractionState::default();
    state.bind(tree);
    assert!(state.set_text_selection(tree, container, at(node, 2), at(node, 2)));
    assert_eq!(state.selected_range(tree, node), None);
    assert_eq!(state.copied_text(tree), None);
    state.refresh_text_selection(tree);
    assert_eq!(state.text_selection(tree).unwrap().container, container);
    assert!(state.extend(tree, at(node, 4)));
    assert_eq!(state.copied_text(tree).as_deref(), Some("rd"));
    state.clear_text_selection();
    assert_eq!(state.copied_text(tree), None);
}

#[test]
fn cells_of_one_row_are_separated_by_tabs() {
    let cell = |content: &str| TableCell::new().child(Text::new(content));
    let mut app = Mikui::new().child(
        View::new().selectable(true).child(
            Table::new()
                .row(
                    TableRow::new()
                        .cell(cell("a"))
                        .cell(TableCell::new())
                        .cell(cell("c"))
                        .cell(TableCell::new()),
                )
                .row(
                    TableRow::new()
                        .cell(TableCell::new())
                        .cell(TableCell::new().child(Text::new("d")).child(Text::new("e")))
                        .cell(cell("f"))
                        .cell(TableCell::new()),
                ),
        ),
    );
    let tree = app.tree_mut();
    let container = first_child(tree);
    let state = all(tree, container);
    assert_eq!(
        state.copied_text(tree).as_deref(),
        Some("a\t\tc\t\n\td\ne\tf\t")
    );
}

#[test]
fn a_tables_caption_is_copied_first_as_in_the_tree() {
    let mut app = Mikui::new().child(
        View::new().selectable(true).child(
            Table::new()
                .row(
                    TableRow::new()
                        .cell(TableCell::text("a"))
                        .cell(TableCell::text("b")),
                )
                .caption("Invoices"),
        ),
    );
    let tree = app.tree_mut();
    let container = first_child(tree);
    let state = all(tree, container);
    assert_eq!(state.copied_text(tree).as_deref(), Some("Invoices\na\tb"));
}

#[test]
fn hidden_rows_and_cells_are_not_copied() {
    let cell = |content: &str| TableCell::new().child(Text::new(content));
    let mut app = Mikui::new().child(
        View::new().selectable(true).child(
            Table::new()
                .row(
                    TableRow::new()
                        .cell(cell("a"))
                        .cell(cell("b"))
                        .cell(cell("c")),
                )
                .row(
                    TableRow::new()
                        .cell(cell("d"))
                        .cell(cell("e"))
                        .cell(cell("f")),
                )
                .row(
                    TableRow::new()
                        .cell(cell("g"))
                        .cell(cell("h"))
                        .cell(cell("i")),
                ),
        ),
    );
    let tree = app.tree_mut();
    let container = first_child(tree);
    let parent = |tree: &AppTree, id| tree.get(id).unwrap().parent.unwrap();
    let row = parent(tree, parent(tree, text(tree, "d")));
    tree.set_class(row, "hidden").unwrap();
    for content in ["b", "h"] {
        let cell = parent(tree, text(tree, content));
        tree.set_class(cell, "hidden").unwrap();
    }
    let state = all(tree, container);
    assert_eq!(state.copied_text(tree).as_deref(), Some("a\tc\ng\ti"));
}

#[test]
fn text_hidden_at_the_viewport_width_is_left_out() {
    let mut app = Mikui::new().child(
        View::new()
            .selectable(true)
            .child(Text::new("always"))
            .child(Text::new("wide").class("hidden md:block")),
    );
    let tree = app.tree_mut();
    let container = first_child(tree);
    let mut state = InteractionState::default();
    state.bind(tree);
    state.viewport_width = Some(1200.0);
    assert!(state.select_all(tree, container));
    assert_eq!(state.copied_text(tree).as_deref(), Some("always\nwide"));
    state.viewport_width = Some(400.0);
    assert!(state.select_all(tree, container));
    assert_eq!(state.copied_text(tree).as_deref(), Some("always"));
}

#[test]
fn a_text_selection_and_a_field_selection_clear_each_other() {
    let mut app = Mikui::new()
        .child(Text::new("plain").selectable(true))
        .child(TextField::new("value"))
        .child(Textarea::new("area"));
    let tree = app.tree_mut();
    let node = first_child(tree);
    let field = tree.get(tree.root()).unwrap().children[1];
    let area = tree.get(tree.root()).unwrap().children[2];

    assert!(tree.focus_text_field(field));
    assert!(tree.set_text_field_value(field, "value", 3, Some(0)));
    let mut state = all(tree, node);
    let NodeKind::TextField(props) = &tree.get(field).unwrap().kind else {
        panic!("a field");
    };
    assert_eq!((props.caret, props.anchor), (3, None));
    state.yield_to_field_selection(tree);
    assert!(state.text_selection(tree).is_some(), "a caret is no range");
    assert!(tree.set_text_field_value(field, "value", 3, Some(1)));
    state.yield_to_field_selection(tree);
    assert!(state.text_selection(tree).is_none());

    tree.blur_text_field();
    state.focused_node = Some(area);
    assert!(crate::components::textarea::edit(tree, area, |edit| {
        edit.select_all();
    }));
    assert!(state.select_all(tree, node));
    state.yield_to_field_selection(tree);
    assert!(
        state.text_selection(tree).is_some(),
        "the range was cleared"
    );
    assert!(crate::components::textarea::edit(tree, area, |edit| {
        edit.select_all();
    }));
    state.yield_to_field_selection(tree);
    assert!(state.text_selection(tree).is_none());
}

#[test]
fn a_removed_node_or_another_tree_ends_the_selection() {
    let mut app = Mikui::new().child(
        View::new()
            .selectable(true)
            .child(Text::new("a"))
            .child(Text::new("b")),
    );
    let tree = app.tree_mut();
    let container = first_child(tree);
    let mut state = all(tree, container);
    state.prune(tree);
    assert!(state.text_selection(tree).is_some());
    assert!(state.bind(&AppTree::new()));
    assert!(state.text_selection.is_none());
    let mut state = all(tree, container);
    tree.remove_node(text(tree, "b"));
    state.prune(tree);
    assert!(state.text_selection.is_none());
}

/// What a view shows in the run tests.
#[derive(Clone, Copy)]
struct Shown {
    middle: &'static str,
    extra: bool,
    outside: &'static str,
    selectable: bool,
}

const SHOWN: Shown = Shown {
    middle: "two",
    extra: false,
    outside: "clock",
    selectable: true,
};

type Step = Box<dyn FnMut(&mut RunningWindow)>;

/// Run the steps one by one. The views that are due run between two of them.
fn drive(app: Application, steps: Vec<Step>) {
    let total = steps.len();
    let done = Rc::new(Flag::new(0));
    let taken = Rc::clone(&done);
    let mut steps = steps.into_iter();
    app.run_on(&mut TestPlatform::new(), move |mut cx: EventContext<'_>| {
        match cx.event {
            PlatformEvent::Started => {}
            PlatformEvent::Timer(_) => {
                let id = cx.shared.window_ids()[0];
                let window = cx.windows.get_mut(id).expect("open");
                steps.next().expect("a step")(window);
                taken.set(taken.get() + 1);
            }
            _ => return,
        }
        if taken.get() < total {
            cx.platform.set_timer(Duration::ZERO, TimerToken::new(1));
        }
    })
    .expect("run");
    assert_eq!(done.get(), total, "not every step ran");
}

/// Select everything, run the view again showing `next`, and give the result
/// of a refresh to `check`.
fn run_again(next: Shown, check: impl Fn(&RunningWindow, NodeId) + 'static) {
    let app = Application::new();
    let shown = app.state(SHOWN);
    let app = app.window(Window::new().view(move |_| {
        let now = shown.get();
        let mut view = View::new()
            .child(Text::new("one"))
            .child(Text::new(now.middle));
        if now.extra {
            view = view.child(Text::new("extra"));
        }
        view = view.child(Text::new("three"));
        if now.selectable {
            view = view.selectable(true);
        }
        View::new().child(view).child(Text::new(now.outside))
    }));
    let selected = Rc::new(RefCell::new(None));
    let kept = Rc::clone(&selected);
    drive(
        app,
        vec![
            Box::new(move |window| {
                let container = window.tree.get(first_child(&window.tree)).unwrap().children[0];
                window.interaction.bind(&window.tree);
                assert!(window.interaction.select_all(&mut window.tree, container));
                *kept.borrow_mut() = Some(container);
                shown.set(next);
            }),
            Box::new(move |window| {
                window.interaction.prune(&window.tree);
                window.interaction.refresh_text_selection(&window.tree);
                check(window, selected.borrow().expect("selected"));
            }),
        ],
    );
}

fn copied(window: &RunningWindow) -> Option<String> {
    window.interaction.copied_text(&window.tree)
}

#[test]
fn a_view_run_that_leaves_the_text_keeps_the_selection() {
    let kept = |window: &RunningWindow, container| {
        assert_eq!(copied(window).as_deref(), Some("one\ntwo\nthree"));
        assert_eq!(window.tree.local_selectable(container), Some(true));
    };
    run_again(SHOWN, kept);
    run_again(
        Shown {
            outside: "later",
            ..SHOWN
        },
        kept,
    );
}

#[test]
fn changed_or_added_text_ends_the_selection() {
    for next in [
        Shown {
            middle: "TWO",
            ..SHOWN
        },
        Shown {
            extra: true,
            ..SHOWN
        },
    ] {
        run_again(next, |window, _| assert_eq!(copied(window), None));
    }
}

#[test]
fn a_view_that_stops_setting_it_drops_the_setting() {
    run_again(
        Shown {
            selectable: false,
            ..SHOWN
        },
        |window, container| {
            assert_eq!(window.tree.local_selectable(container), None);
            assert!(window.interaction.text_selection(&window.tree).is_none());
        },
    );
}

/// A selectable View over a collection of `count` rows of two texts, with a
/// text before and after it.
fn collection(count: usize) -> (AppTree, NodeId, NodeId, Rc<Flag<usize>>) {
    let mut tree = AppTree::new();
    let container = tree.push_view(tree.root(), "").unwrap();
    tree.set_selectable(container, Some(true));
    tree.push_text(container, "before", TextVariant::Body, "")
        .unwrap();
    let area = tree.push_scroll_area(container, "").unwrap();
    let built = Rc::new(Flag::new(0));
    let builds = Rc::clone(&built);
    let rows = WindowedRows {
        count,
        row_height: NonZeroU32::new(20).unwrap(),
    };
    assert!(
        tree.install_windowed_rows(area, rows, move |tree, row, index| {
            builds.set(builds.get() + 1);
            tree.push_text(row, format!("name {index}"), TextVariant::Body, "")?;
            tree.push_text(row, format!("detail {index}"), TextVariant::Body, "")?;
            Ok(())
        })
    );
    tree.push_text(container, "after", TextVariant::Body, "")
        .unwrap();
    (tree, container, area, built)
}

fn row_position(area: NodeId, row: usize, nth_text: usize, offset: usize) -> TextPosition {
    TextPosition::Row {
        area,
        row,
        nth_text: Some(nth_text),
        offset,
    }
}

#[test]
fn a_row_end_outlives_its_mounted_row() {
    let (mut tree, container, area, _) = collection(100);
    tree.sync_windowed_rows(area, 0..5).unwrap();
    let detail = text(&tree, "detail 1");
    let position = TextPosition::at(&tree, container, detail, 2).unwrap();
    assert_eq!(position, row_position(area, 1, 1, 2));
    assert_eq!(position.mounted(&tree), Some((detail, 2)));
    let mut state = InteractionState::default();
    state.bind(&tree);
    let name = text(&tree, "name 3");
    assert!(state.set_text_selection(&mut tree, container, at(detail, 2), at(name, 4)));
    assert_eq!(state.selected_range(&tree, detail), Some(2..8));

    tree.sync_windowed_rows(area, 3..8).unwrap();
    state.prune(&tree);
    state.refresh_text_selection(&tree);
    assert!(tree.get(detail).is_none());
    assert_eq!(position.mounted(&tree), None);
    assert_eq!(
        state.copied_text(&tree).as_deref(),
        Some("name"),
        "what is mounted"
    );

    // Rows that come into view inside the selection are added to it.
    tree.sync_windowed_rows(area, 0..5).unwrap();
    state.prune(&tree);
    state.refresh_text_selection(&tree);
    let again = text(&tree, "detail 1");
    assert_ne!(again, detail);
    assert_eq!(state.selected_range(&tree, again), Some(2..8));
    assert_eq!(state.selected_range(&tree, text(&tree, "name 1")), None);
    assert_eq!(
        state.selected_range(&tree, text(&tree, "name 2")),
        Some(0..6)
    );
    assert_eq!(state.selected_range(&tree, text(&tree, "detail 3")), None);
    assert_eq!(
        state.copied_text(&tree).as_deref(),
        Some("tail 1\nname 2\ndetail 2\nname")
    );
}

#[test]
fn a_row_that_comes_back_with_other_text_ends_the_selection() {
    for (row, offset) in [(1, 2), (2, 1)] {
        let (mut tree, container, area, _) = collection(100);
        tree.sync_windowed_rows(area, 0..5).unwrap();
        let mut state = InteractionState::default();
        state.bind(&tree);
        let anchor = row_position(area, 1, 0, 2);
        let focus = row_position(area, 3, 0, 2);
        assert!(state.set_text_selection(&mut tree, container, anchor, focus));
        // A mounted row changes, an end or one between the ends.
        let node = text(&tree, &format!("name {row}"));
        tree.set_text(node, &"x".repeat(offset));
        state.refresh_text_selection(&tree);
        assert!(state.text_selection(&tree).is_none(), "row {row}");
    }
    let (mut tree, container, area, _) = collection(100);
    tree.sync_windowed_rows(area, 0..5).unwrap();
    let mut state = InteractionState::default();
    state.bind(&tree);
    let anchor = row_position(area, 1, 0, 2);
    let focus = row_position(area, 3, 0, 2);
    assert!(state.set_text_selection(&mut tree, container, anchor, focus));
    tree.sync_windowed_rows(area, 3..8).unwrap();
    state.refresh_text_selection(&tree);
    tree.sync_windowed_rows(area, 0..5).unwrap();
    // The end row moved on while it was away.
    let node = text(&tree, "name 1");
    tree.set_text(node, "another");
    state.refresh_text_selection(&tree);
    assert!(state.text_selection(&tree).is_none());
}

#[test]
fn a_count_below_an_end_ends_the_selection() {
    for refresh in [false, true] {
        let (mut tree, container, area, _) = collection(100);
        tree.sync_windowed_rows(area, 0..5).unwrap();
        let mut state = InteractionState::default();
        state.bind(&tree);
        let anchor = row_position(area, 0, 0, 0);
        let focus = row_position(area, 3, 0, 2);
        assert!(state.set_text_selection(&mut tree, container, anchor, focus));
        assert!(tree.set_windowed_count(area, 4));
        state.prune(&tree);
        assert!(state.text_selection(&tree).is_some());
        assert!(tree.set_windowed_count(area, 3));
        if refresh {
            state.refresh_text_selection(&tree);
        } else {
            state.prune(&tree);
        }
        assert!(state.text_selection(&tree).is_none());
    }
}

#[test]
fn select_all_builds_no_rows() {
    let (mut tree, container, area, built) = collection(1_000_000);
    tree.sync_windowed_rows(area, 10..13).unwrap();
    let state = all(&mut tree, container);
    assert_eq!(built.get(), 3);
    let selection = state.text_selection(&tree).unwrap();
    let (first, last) = selection.ordered(&tree).unwrap();
    assert_eq!(first, at(text(&tree, "before"), 0));
    assert_eq!(last, at(text(&tree, "after"), 5));
    assert_eq!(
        state.selected_range(&tree, text(&tree, "name 11")),
        Some(0..7)
    );

    // With the collection at both ends, the ends are rows.
    for content in ["before", "after"] {
        let node = text(&tree, content);
        tree.remove_node(node);
    }
    let mut state = all(&mut tree, container);
    assert_eq!(built.get(), 3);
    let selection = state.text_selection(&tree).unwrap();
    assert_eq!(selection.anchor, TextPosition::row_start(area, 0));
    assert_eq!(selection.focus, TextPosition::row_end(area, 999_999));
    assert_eq!(selection.focus.mounted(&tree), None);
    tree.sync_windowed_rows(area, 999_998..1_000_000).unwrap();
    state.refresh_text_selection(&tree);
    let last = text(&tree, "detail 999999");
    assert_eq!(state.selected_range(&tree, last), Some(0..13));
    assert_eq!(
        TextPosition::row_end(area, 999_999).mounted(&tree),
        Some((last, 13))
    );
}

#[test]
fn a_collection_that_opts_out_is_not_selected() {
    let (mut tree, container, area, _) = collection(10);
    tree.sync_windowed_rows(area, 0..2).unwrap();
    let mut state = all(&mut tree, container);
    let wrapper = tree.push_view(container, "").unwrap();
    tree.set_selectable(wrapper, Some(false));
    let row = tree.mounted_windowed_rows(area)[0].1;
    tree.set_selectable(row, Some(false));
    state.refresh_text_selection(&tree);
    assert!(state.text_selection(&tree).is_none(), "a selected row left");
    let state = all(&mut tree, container);
    assert_eq!(
        state.copied_text(&tree).as_deref(),
        Some("before\nname 1\ndetail 1\nafter")
    );
}

#[test]
fn copied_text_can_be_fed_row_by_row() {
    let (mut tree, _, area, _) = collection(10);
    let mut copied = CopiedText::new(None);
    for (row, range) in [(0, (1, 2)..(END, END)), (1, (0, 0)..(0, 4))] {
        tree.sync_windowed_rows(area, row..row + 1).unwrap();
        let id = tree.mounted_windowed_rows(area)[0].1;
        copied.push(&tree, id, range);
    }
    assert_eq!(copied.finish().as_deref(), Some("tail 0\nname"));
    assert_eq!(CopiedText::new(None).finish(), None);
}

#[test]
fn a_selection_inside_one_row_can_be_in_any_of_its_texts() {
    let (mut tree, container, area, _) = collection(10);
    tree.sync_windowed_rows(area, 0..3).unwrap();
    let detail = text(&tree, "detail 1");
    let mut state = InteractionState::default();
    state.bind(&tree);
    assert!(state.select_word(&mut tree, detail, 1));
    assert_eq!(state.copied_text(&tree).as_deref(), Some("detail"));
    assert!(state.select_line(&mut tree, detail, 1));
    assert_eq!(state.copied_text(&tree).as_deref(), Some("detail 1"));
    for (anchor, focus) in [(1, 4), (4, 1)] {
        let anchor = row_position(area, 1, 1, anchor);
        let focus = row_position(area, 1, 1, focus);
        assert!(state.set_text_selection(&mut tree, container, anchor, focus));
        assert_eq!(state.selected_range(&tree, detail), Some(1..4));
    }
}

#[test]
fn a_hidden_text_of_a_row_keeps_its_place_in_the_count() {
    let mut tree = AppTree::new();
    let container = tree.push_view(tree.root(), "").unwrap();
    tree.set_selectable(container, Some(true));
    let area = tree.push_scroll_area(container, "").unwrap();
    let rows = WindowedRows {
        count: 3,
        row_height: NonZeroU32::new(20).unwrap(),
    };
    assert!(tree.install_windowed_rows(area, rows, |tree, row, _| {
        tree.push_text(row, "wide", TextVariant::Body, "hidden md:block")?;
        tree.push_text(row, "always", TextVariant::Body, "")?;
        Ok(())
    }));
    tree.sync_windowed_rows(area, 0..1).unwrap();
    let always = text(&tree, "always");
    let mut state = InteractionState::default();
    state.bind(&tree);
    for width in [1200.0, 400.0] {
        state.viewport_width = Some(width);
        assert!(state.select_word(&mut tree, always, 0), "{width}");
        assert_eq!(state.copied_text(&tree).as_deref(), Some("always"));
        assert_eq!(state.selected_range(&tree, always), Some(0..6));
    }
    assert!(state.select_all(&mut tree, container));
    assert_eq!(state.copied_text(&tree).as_deref(), Some("always"));
    state.viewport_width = Some(1200.0);
    state.refresh_text_selection(&tree);
    assert_eq!(state.copied_text(&tree).as_deref(), Some("wide\nalways"));
}

#[test]
fn extending_keeps_the_text_of_an_anchor_that_is_away() {
    for start_empty in [false, true] {
        let (mut tree, container, area, _) = collection(100);
        tree.sync_windowed_rows(area, 0..5).unwrap();
        let mut state = InteractionState::default();
        state.bind(&tree);
        let anchor = row_position(area, 1, 0, 2);
        let focus = if start_empty {
            anchor
        } else {
            row_position(area, 2, 0, 2)
        };
        assert!(state.set_text_selection(&mut tree, container, anchor, focus));
        tree.sync_windowed_rows(area, 3..8).unwrap();
        state.refresh_text_selection(&tree);
        assert!(state.extend(&mut tree, row_position(area, 6, 0, 2)));
        tree.sync_windowed_rows(area, 0..5).unwrap();
        let node = text(&tree, "name 1");
        tree.set_text(node, "another");
        state.refresh_text_selection(&tree);
        assert!(state.text_selection(&tree).is_none(), "{start_empty}");
    }
}

#[test]
fn a_column_without_text_keeps_its_place_in_every_row() {
    let row = |name: &str| {
        TableRow::new()
            .cell(TableCell::new().child(Checkbox::new()))
            .cell(TableCell::new().child(Text::new(name)))
            .cell(TableCell::new().child(Checkbox::new()))
    };
    let mut app = Mikui::new().child(
        View::new()
            .selectable(true)
            .child(Table::new().row(row("one")).row(row("two"))),
    );
    let tree = app.tree_mut();
    let container = first_child(tree);
    let mut state = all(tree, container);
    assert_eq!(state.copied_text(tree).as_deref(), Some("\tone\t\n\ttwo\t"));
    assert!(state.select_word(tree, text(tree, "one"), 0));
    assert_eq!(state.copied_text(tree).as_deref(), Some("one"));
}

#[test]
fn nested_collections_name_the_outer_one() {
    let mut tree = AppTree::new();
    let container = tree.push_view(tree.root(), "").unwrap();
    tree.set_selectable(container, Some(true));
    let outer = tree.push_scroll_area(container, "").unwrap();
    let rows = WindowedRows {
        count: 5,
        row_height: NonZeroU32::new(20).unwrap(),
    };
    assert!(
        tree.install_windowed_rows(outer, rows, move |tree, row, index| {
            let inner = tree.push_scroll_area(row, "")?;
            tree.install_windowed_rows(inner, rows, move |tree, row, at| {
                tree.push_text(row, format!("{index}.{at}"), TextVariant::Body, "")?;
                Ok(())
            });
            tree.sync_windowed_rows(inner, 0..2)?;
            Ok(())
        })
    );
    tree.sync_windowed_rows(outer, 0..2).unwrap();
    let node = text(&tree, "1.1");
    assert_eq!(
        TextPosition::at(&tree, container, node, 1),
        Some(row_position(outer, 1, 1, 1))
    );
    let state = all(&mut tree, container);
    assert_eq!(
        state.copied_text(&tree).as_deref(),
        Some("0.0\n0.1\n1.0\n1.1")
    );
}

/// A selectable View around a dialog, or a drawer, that is open.
fn open_modal(drawer: bool, inside: View, between: Option<bool>) -> (AppTree, NodeId) {
    use crate::components::{alert_dialog, dialog, overlay, Dialog, Drawer};

    let mut middle = View::new();
    middle = if drawer {
        middle.child(Drawer::new(Button::new("open"), "title").child(inside))
    } else {
        middle.child(Dialog::new("open", "title").child(inside))
    };
    if let Some(selectable) = between {
        middle = middle.selectable(selectable);
    }
    let mut app = Mikui::new().child(
        View::new()
            .selectable(true)
            .child(Text::new("page"))
            .child(middle),
    );
    let mut tree = std::mem::take(app.tree_mut());
    let trigger = tree
        .nodes()
        .map(|node| node.id)
        .find(|&id| overlay::is_trigger(&tree, id) || dialog::is_dialog(&tree, id))
        .unwrap();
    let panel = if drawer {
        let viewport = overlay::Bounds {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        };
        overlay::activate(&mut tree, trigger, viewport);
        overlay::modal_panel(&tree).expect("an open drawer")
    } else {
        assert!(alert_dialog::open_alert_dialog(&mut tree, trigger));
        dialog::panel(&tree, trigger).unwrap()
    };
    (tree, panel)
}

#[test]
fn an_open_modal_panel_in_a_selectable_view_is_the_container() {
    let inside = || View::new().child(Text::new("body text"));
    for (drawer, between) in [(false, None), (false, Some(true)), (true, None)] {
        let name = (drawer, between);
        let (mut tree, panel) = open_modal(drawer, inside(), between);
        let body = text(&tree, "body text");
        assert_eq!(selection_container(&tree, body), Some(panel), "{name:?}");
        assert_eq!(container_at(&tree, panel), Some(panel), "{name:?}");
        let mut state = InteractionState::default();
        state.bind(&tree);
        assert!(state.select_word(&mut tree, body, 0));
        assert_eq!(state.text_selection(&tree).unwrap().container, panel);
        assert!(state.select_all(&mut tree, panel));
        assert_eq!(
            state.copied_text(&tree).as_deref(),
            Some("title\nbody text")
        );
        // The page stays its own container.
        let outer = first_child(&tree);
        assert_eq!(selection_container(&tree, text(&tree, "page")), Some(outer));
    }
}

#[test]
fn an_opt_out_above_a_modal_panel_still_wins() {
    for drawer in [false, true] {
        let inside = View::new().child(Text::new("body text"));
        let (tree, _) = open_modal(drawer, inside, Some(false));
        assert_eq!(selection_container(&tree, text(&tree, "body text")), None);
        // A View inside that sets it again keeps its own container.
        let inside = View::new().selectable(true).child(Text::new("body text"));
        let (tree, _) = open_modal(drawer, inside, Some(false));
        let body = text(&tree, "body text");
        assert_eq!(
            selection_container(&tree, body),
            tree.get(body).unwrap().parent,
            "{drawer}"
        );
    }
}

#[test]
fn a_selection_without_a_range_ends_when_its_container_is_hidden() {
    let mut tree = AppTree::new();
    let container = tree.push_view(tree.root(), "").unwrap();
    tree.set_selectable(container, Some(true));
    let node = tree
        .push_text(container, "text", TextVariant::Body, "")
        .unwrap();
    let mut state = InteractionState::default();
    state.bind(&tree);
    assert!(state.set_text_selection(&mut tree, container, at(node, 1), at(node, 1)));
    state.refresh_text_selection(&tree);
    assert!(state.text_selection(&tree).is_some());
    state.viewport_width = Some(500.0);
    let hidden = tree.push_view(tree.root(), "md:hidden").unwrap();
    tree.set_selectable(hidden, Some(true));
    let other = tree
        .push_text(hidden, "other", TextVariant::Body, "")
        .unwrap();
    assert!(state.set_text_selection(&mut tree, hidden, at(other, 1), at(other, 1)));
    state.refresh_text_selection(&tree);
    assert!(state.text_selection(&tree).is_some(), "shown at this width");
    state.viewport_width = Some(1000.0);
    state.refresh_text_selection(&tree);
    assert!(state.text_selection(&tree).is_none());
}

#[test]
fn an_extension_is_refused_when_the_anchor_text_changed() {
    let mut tree = AppTree::new();
    let container = tree.push_view(tree.root(), "").unwrap();
    tree.set_selectable(container, Some(true));
    let first = tree
        .push_text(container, "first", TextVariant::Body, "")
        .unwrap();
    let second = tree
        .push_text(container, "second", TextVariant::Body, "")
        .unwrap();
    let mut state = InteractionState::default();
    state.bind(&tree);
    for drag_back in [false, true] {
        tree.set_text(first, "first");
        assert!(state.set_text_selection(&mut tree, container, at(first, 2), at(first, 2)));
        if drag_back {
            assert!(state.extend(&mut tree, at(second, 3)));
            assert!(state.extend(&mut tree, at(first, 2)));
        }
        state.refresh_text_selection(&tree);
        assert!(state.extend(&mut tree, at(first, 2)), "the same text");
        tree.set_text(first, "other");
        state.refresh_text_selection(&tree);
        assert!(state.text_selection(&tree).is_some(), "kept for Select all");
        assert!(!state.extend(&mut tree, at(second, 3)), "{drag_back}");
        let selection = state.text_selection(&tree).unwrap();
        assert_eq!(selection.anchor, at(first, 2));
        assert_eq!(selection.focus, at(first, 2));
    }
}

#[test]
fn an_anchor_in_a_row_that_is_away_can_still_be_extended() {
    let (mut tree, container, area, _) = collection(100);
    tree.sync_windowed_rows(area, 0..5).unwrap();
    let mut state = InteractionState::default();
    state.bind(&tree);
    let anchor = row_position(area, 1, 0, 2);
    assert!(state.set_text_selection(&mut tree, container, anchor, anchor));
    tree.sync_windowed_rows(area, 10..15).unwrap();
    state.prune(&tree);
    state.refresh_text_selection(&tree);
    let name = text(&tree, "name 11");
    assert!(state.extend(&mut tree, at(name, 2)));
    // Back, with another text at the anchor.
    tree.sync_windowed_rows(area, 0..5).unwrap();
    let node = text(&tree, "name 1");
    tree.set_text(node, "another");
    let to = text(&tree, "name 3");
    assert!(!state.extend(&mut tree, at(to, 1)));
}

#[test]
fn a_cell_over_several_columns_copies_as_one_cell() {
    use crate::components::{Table, TableCell, TableRow};

    let app = crate::components::Mikui::new().child(
        Table::new()
            .row(
                TableRow::new()
                    .cell(TableCell::text("a"))
                    .cell(TableCell::text("b"))
                    .cell(TableCell::text("c")),
            )
            .row(
                TableRow::new()
                    .cell(TableCell::text("Total").col_span(2))
                    .cell(TableCell::text("d")),
            ),
    );
    let mut copied = CopiedText::new(None);
    copied.push(app.tree(), app.tree().root(), (0, 0)..(END, END));
    // One tab for each cell boundary, whatever the columns.
    assert_eq!(copied.finish().as_deref(), Some("a\tb\tc\nTotal\td"));
}
