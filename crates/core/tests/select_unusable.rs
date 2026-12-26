//! An open Select must close when a new run of its view leaves nothing to
//! choose: no option, only disabled ones, or a disabled control. Its list could
//! not be used, and Escape could not close it.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use mikui_core::application::{Application, Cx, EventContext, RunningWindow, Window};
use mikui_core::components::{select, Component, Field, Select, SelectOption, View};
use mikui_core::platform::{PlatformEvent, TestPlatform, TimerToken};
use mikui_core::state::State;
use mikui_runtime::{AppTree, NodeId, NodeKind};
use mikui_style::element::Raised;

type Step = Box<dyn FnMut(&mut RunningWindow)>;

fn step(step: impl FnMut(&mut RunningWindow) + 'static) -> Step {
    Box::new(step)
}

fn drive(app: Application, steps: Vec<Step>) {
    let total = steps.len();
    let done = Rc::new(Cell::new(0));
    let taken = Rc::clone(&done);
    let mut steps = steps.into_iter();
    app.run_on(&mut TestPlatform::new(), move |mut cx: EventContext<'_>| {
        match cx.event {
            PlatformEvent::Started => {}
            PlatformEvent::Timer(_) => {
                let id = cx.shared.window_ids()[0];
                steps.next().expect("a step")(cx.windows.get_mut(id).expect("open"));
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

fn find(tree: &AppTree) -> NodeId {
    let mut queue = vec![tree.root()];
    while let Some(id) = queue.pop() {
        let node = tree.get(id).unwrap();
        if matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "select") {
            return id;
        }
        queue.extend(&node.children);
    }
    panic!("no select")
}

fn prop(tree: &AppTree, name: &str) -> serde_json::Value {
    let NodeKind::Custom { props, .. } = &tree.get(find(tree)).unwrap().kind else {
        unreachable!()
    };
    props[name].clone()
}

fn raised(tree: &AppTree) -> Option<bool> {
    tree.presentation::<Raised>(find(tree))
        .map(|raised| raised.0)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    /// `Select::native` with `item`.
    Native,
    /// `Select::new` with `option`.
    Legacy,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Change {
    NoOption,
    AllDisabled,
    DisabledGroup,
    Disabled,
    DisabledField,
    /// One option is left to choose, so the list stays open.
    OneLeft,
}

fn made(kind: Kind, change: Option<Change>) -> Box<dyn Component> {
    let mut select = match kind {
        Kind::Native => Select::native("Fruit"),
        Kind::Legacy => Select::new(),
    };
    let item = |value: &str, disabled| SelectOption::new(value, value).disabled(disabled);
    select = match (kind, change) {
        (_, Some(Change::NoOption)) => select,
        (Kind::Legacy, Some(Change::OneLeft)) => select.option("b"),
        (Kind::Legacy, _) => select.option("a").option("b"),
        (_, Some(Change::AllDisabled)) => select.item(item("a", true)).item(item("b", true)),
        (_, Some(Change::DisabledGroup)) => {
            select.disabled_group("g", [item("a", false), item("b", false)])
        }
        (_, Some(Change::OneLeft)) => select.item(item("a", true)).item(item("b", false)),
        (_, _) => select.item(item("a", false)).item(item("b", false)),
    };
    let select = select.disabled(change == Some(Change::Disabled));
    // The same node either way, so that only its state changes.
    let field = Field::new("Fruit", select).disabled(change == Some(Change::DisabledField));
    Box::new(View::new().child(field))
}

struct Made(Kind, Option<Change>);

impl Made {
    fn view(self) -> View {
        View::new().child(Boxed(made(self.0, self.1)))
    }
}

/// Lowers what it holds, so that one view can give different types.
struct Boxed(Box<dyn Component>);

impl Component for Boxed {}

impl mikui_core::components::LowerToTree for Boxed {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &mikui_core::components::LoweringRegistry,
    ) -> Result<NodeId, mikui_runtime::ClassParseError> {
        let wrapper = tree.push_view(parent, "")?;
        registry.lower(&mut *self.0, tree, wrapper)?;
        Ok(wrapper)
    }
}

/// Open the list, let the view say `change`, and look at what is left.
fn after(kind: Kind, change: Change, alone: bool, look: impl Fn(&mut AppTree) + 'static) {
    let app = Application::new().register::<Boxed>();
    let changed: State<bool> = app.state(false);
    let given = move || Made(kind, changed.get().then_some(change)).view();
    let app = app.window(Window::new().view(move |cx: Cx| {
        // `alone`: only the component reads the state, so only it runs again.
        if alone {
            View::new().child(cx.component("part", move |_| given()))
        } else {
            View::new().child(given())
        }
    }));
    drive(
        app,
        vec![
            step(move |window| {
                let id = find(&window.tree);
                select::open(&mut window.tree, id);
                assert_eq!(prop(&window.tree, "open"), true, "the list did not open");
                if kind == Kind::Native {
                    assert_eq!(raised(&window.tree), Some(true));
                }
                changed.set(true);
            }),
            step(move |window| {
                assert!(window.take_errors().is_empty());
                look(&mut window.tree);
            }),
        ],
    );
}

fn closes(kind: Kind, change: Change) {
    for alone in [false, true] {
        after(kind, change, alone, move |tree| {
            assert_eq!(
                prop(tree, "open"),
                false,
                "the list stayed open, disabled: {}, options: {}",
                prop(tree, "disabled"),
                prop(tree, "options"),
            );
            // A native list is painted above its neighbours while it is open.
            if kind == Kind::Native {
                assert_eq!(raised(tree), Some(false), "it is still raised");
            }
        });
    }
}

#[test]
fn a_native_select_without_options_closes() {
    closes(Kind::Native, Change::NoOption);
}

#[test]
fn a_native_select_with_only_disabled_options_closes() {
    closes(Kind::Native, Change::AllDisabled);
}

#[test]
fn a_native_select_with_only_a_disabled_group_closes() {
    closes(Kind::Native, Change::DisabledGroup);
}

#[test]
fn a_disabled_native_select_closes() {
    closes(Kind::Native, Change::Disabled);
}

#[test]
fn a_native_select_in_a_disabled_field_closes() {
    closes(Kind::Native, Change::DisabledField);
}

#[test]
fn a_select_without_options_closes() {
    closes(Kind::Legacy, Change::NoOption);
}

#[test]
fn a_disabled_select_closes() {
    closes(Kind::Legacy, Change::Disabled);
}

#[test]
fn a_select_in_a_disabled_field_closes() {
    closes(Kind::Legacy, Change::DisabledField);
}

#[test]
fn a_select_with_an_option_left_stays_open() {
    for kind in [Kind::Native, Kind::Legacy] {
        after(kind, Change::OneLeft, false, |tree| {
            assert_eq!(prop(tree, "open"), true);
        });
    }
}

// What a host can do with such a list: the keys and the calls it has.

fn escape_closes(kind: Kind, change: Change) {
    after(kind, change, false, |tree| {
        let id = find(tree);
        select::key_down(tree, id, "Escape");
        assert_eq!(prop(tree, "open"), false, "Escape left the list open");
    });
}

#[test]
fn escape_closes_a_select_without_options() {
    escape_closes(Kind::Native, Change::NoOption);
}

#[test]
fn escape_closes_a_select_with_only_disabled_options() {
    escape_closes(Kind::Native, Change::AllDisabled);
}

#[test]
fn escape_closes_a_disabled_select() {
    escape_closes(Kind::Native, Change::Disabled);
}

/// Props written straight to the node are not a comparison: the list stays
/// open until it is closed.
#[test]
fn close_works_on_a_list_that_props_made_unusable() {
    for kind in [Kind::Native, Kind::Legacy] {
        let select = match kind {
            Kind::Native => Select::native("Fruit").item(SelectOption::new("a", "a")),
            Kind::Legacy => Select::new().option("a"),
        };
        let (mut tree, _) = mikui_core::components::Mikui::new()
            .child(select)
            .into_parts();
        let id = find(&tree);
        select::open(&mut tree, id);
        let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
            unreachable!()
        };
        let mut props = props.clone();
        props["disabled"] = true.into();
        tree.set_custom_props(id, &props);

        select::toggle(&mut tree, id);
        assert_eq!(prop(&tree, "open"), true, "only closing is accepted");
        select::close(&mut tree, id);
        assert_eq!(prop(&tree, "open"), false);
        select::open(&mut tree, id);
        assert_eq!(prop(&tree, "open"), false, "a disabled list opened");
    }
}

/// Type into an open native list, have the view say `change`, give the list its
/// options back and type again, all within the search's half second.
fn selected_after_typing_across(change: Option<Change>) -> serde_json::Value {
    let app = Application::new().register::<Boxed>();
    let changed: State<u8> = app.state(0);
    let app = app.window(Window::new().view(move |_| {
        let change = change.filter(|_| changed.get() == 1);
        let _ = changed.get();
        let fruit = |value: &str| SelectOption::new(value, value);
        let mut select = Select::native("Fruit");
        if change != Some(Change::NoOption) {
            select = select
                .item(fruit("apple"))
                .item(fruit("cherry"))
                .item(fruit("banana"));
        }
        View::new().child(select)
    }));
    let found = Rc::new(Cell::new(None));
    let seen = Rc::clone(&found);
    drive(
        app,
        vec![
            step(move |window| {
                let id = find(&window.tree);
                select::open(&mut window.tree, id);
                select::typeahead(&mut window.tree, id, 'c', 0.);
                changed.set(1);
            }),
            step(move |_| changed.set(2)),
            step(move |window| {
                let id = find(&window.tree);
                select::typeahead(&mut window.tree, id, 'b', 100.);
                seen.set(prop(&window.tree, "selected").as_u64());
            }),
        ],
    );
    serde_json::json!(found.get())
}

#[test]
fn a_list_that_a_run_closed_starts_a_new_search() {
    // "b" alone finds banana; "cb" finds nothing.
    assert_eq!(selected_after_typing_across(Some(Change::NoOption)), 2);
}

#[test]
fn a_run_of_a_closed_list_keeps_the_search() {
    let app = Application::new();
    let changed: State<bool> = app.state(false);
    let app = app.window(Window::new().view(move |_| {
        let _ = changed.get();
        let fruit = |value: &str| SelectOption::new(value, value);
        View::new().child(
            Select::native("Fruit")
                .item(fruit("apple"))
                .item(fruit("cat"))
                .item(fruit("citrus")),
        )
    }));
    drive(
        app,
        vec![
            step(move |window| {
                let id = find(&window.tree);
                select::typeahead(&mut window.tree, id, 'c', 0.);
                changed.set(true);
            }),
            step(|window| {
                let id = find(&window.tree);
                select::typeahead(&mut window.tree, id, 'i', 100.);
                assert_eq!(prop(&window.tree, "selected"), 2, "\"ci\" is citrus");
            }),
        ],
    );
}

#[test]
fn a_run_that_leaves_a_list_open_keeps_the_search() {
    let app = Application::new();
    let changed: State<bool> = app.state(false);
    let app = app.window(Window::new().view(move |_| {
        let _ = changed.get();
        let fruit = |value: &str| SelectOption::new(value, value);
        View::new().child(
            Select::native("Fruit")
                .item(fruit("apple"))
                .item(fruit("cat"))
                .item(fruit("citrus")),
        )
    }));
    drive(
        app,
        vec![
            step(move |window| {
                let id = find(&window.tree);
                select::open(&mut window.tree, id);
                select::typeahead(&mut window.tree, id, 'c', 0.);
                changed.set(true);
            }),
            step(|window| {
                let id = find(&window.tree);
                assert_eq!(prop(&window.tree, "open"), true);
                select::typeahead(&mut window.tree, id, 'i', 100.);
                assert_eq!(prop(&window.tree, "highlighted"), 2, "\"ci\" is citrus");
            }),
        ],
    );
}
