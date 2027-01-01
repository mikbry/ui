//! The rows of `Table::rows` on the test platform (#1332).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;
use std::time::Duration;

use mikui_core::application::{Application, Cx, EventContext, RunningWindow, ViewError, Window};
use mikui_core::components::{
    tabs, Button, Checkbox, Component, LowerToTree, LoweringRegistry, Table, TableCell, TableRow,
    Tabs, Text, View,
};
use mikui_core::platform::{PlatformEvent, TestPlatform, TimerToken};
use mikui_core::state::{Resource, State, StateError, Task, TaskError};
use mikui_runtime::{ActionId, AppTree, ClassParseError, NodeId, NodeKind};

type Count = Rc<Cell<usize>>;
type Step = Box<dyn FnMut(&mut EventContext<'_>)>;

fn bump(count: &Count) {
    count.set(count.get() + 1);
}

fn step(step: impl FnMut(&mut EventContext<'_>) + 'static) -> Step {
    Box::new(step)
}

/// Run the steps one by one. The views that are due run between two of them.
fn drive(app: Application, steps: Vec<Step>) {
    let total = steps.len();
    let done = Count::default();
    let taken = Rc::clone(&done);
    let mut steps = steps.into_iter();
    app.run_on(&mut TestPlatform::new(), move |mut cx| {
        match cx.event {
            PlatformEvent::Started => {}
            PlatformEvent::Timer(_) => {
                steps.next().expect("a step")(&mut cx);
                bump(&taken);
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

fn window<'a>(cx: &'a mut EventContext<'_>) -> &'a mut RunningWindow {
    let id = cx.shared.window_ids()[0];
    cx.windows.get_mut(id).expect("open")
}

fn nodes(window: &RunningWindow) -> Vec<NodeId> {
    let mut found = Vec::new();
    let mut queue = vec![window.tree.root()];
    while let Some(id) = queue.pop() {
        found.push(id);
        let children = &window.tree.get(id).expect("live").children;
        queue.extend(children.iter().rev());
    }
    found
}

/// The texts on screen, in order.
fn texts(window: &RunningWindow) -> Vec<String> {
    let found = nodes(window).into_iter();
    found
        .filter_map(|id| match &window.tree.get(id).unwrap().kind {
            NodeKind::Text(text) => Some(text.content.clone()),
            _ => None,
        })
        .collect()
}

fn button(window: &RunningWindow, label: &str) -> (NodeId, ActionId) {
    nodes(window)
        .into_iter()
        .find_map(|id| match &window.tree.get(id).unwrap().kind {
            NodeKind::Button(button) if button.label == label => Some((id, button.on_press?)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no button {label}"))
}

fn press(window: &mut RunningWindow, label: &str) {
    let (node, action) = button(window, label);
    window.fire_action(node, action);
}

/// Every child of a table section is a row.
fn assert_only_rows(window: &RunningWindow) {
    for id in nodes(window) {
        let node = window.tree.get(id).unwrap();
        if matches!(node.kind, NodeKind::TableSection(_)) {
            for &child in &node.children {
                let kind = &window.tree.get(child).unwrap().kind;
                assert!(matches!(kind, NodeKind::TableRow(_)), "{kind:?}");
            }
        }
    }
}

/// Counts its own drop.
struct Token(Count);

impl Drop for Token {
    fn drop(&mut self) {
        bump(&self.0);
    }
}

fn discarded(errors: &[ViewError], wanted: &str) -> bool {
    errors.iter().any(|error| {
        matches!(error, ViewError::Discarded { .. }) && error.to_string().contains(wanted)
    })
}

fn panicked(errors: &[ViewError], wanted: &str) -> bool {
    errors.iter().any(|error| {
        matches!(error, ViewError::Panicked { .. }) && error.to_string().contains(wanted)
    })
}

/// Two components with one key, which discards a run.
fn twins(cx: Cx) -> View {
    View::new()
        .child(cx.component("twin", |_| Text::new("one")))
        .child(cx.component("twin", |_| Text::new("two")))
}

/// What the rows of [`list`] leave for a test to look at.
#[derive(Clone, Default)]
struct Seen {
    states: Rc<RefCell<HashMap<String, State<u32>>>>,
    tasks: Rc<RefCell<HashMap<String, Task>>>,
}

/// A table of rows with a count of their own: `a1:0`, and buttons that add to
/// it and that start a task.
#[track_caller]
fn list(cx: Cx, name: &'static str, ids: Vec<u32>, seen: &Seen) -> Table {
    Table::new().rows(
        cx,
        ids,
        |&id| id,
        move |row, id| own_row(row, format!("{name}{id}"), seen),
    )
}

/// [`list`] without `#[track_caller]`: every call is from one line.
fn untracked(cx: Cx, name: &'static str, ids: Vec<u32>, seen: &Seen) -> Table {
    list(cx, name, ids, seen)
}

fn own_row(row: Cx, name: String, seen: &Seen) -> TableRow {
    let count = row.state(|| 0);
    seen.states.borrow_mut().insert(name.clone(), count);
    let tasks = Rc::clone(&seen.tasks);
    let (add, work) = (format!("add {name}"), format!("work {name}"));
    TableRow::new()
        .cell(TableCell::text(format!("{name}:{}", count.get())))
        .cell(TableCell::new().child(Button::new(add).on_press(move || count.update(|n| *n += 1))))
        .cell(TableCell::new().child(Button::new(work).on_press(move || {
            let task = row.spawn(std::future::pending());
            tasks.borrow_mut().insert(name.clone(), task);
        })))
}

struct Quote {
    id: u64,
    symbol: String,
    price: f64,
}

// As ADR 0026 writes it.
fn quotes_table(cx: Cx, quotes: State<Vec<Quote>>) -> impl Component {
    quotes.read(|quotes| {
        // Proposed spelling: the records, their key, and a builder for one row
        // with the row's own `Cx`.
        Table::new().rows(
            cx,
            quotes,
            |quote| quote.id,
            |_row, quote| {
                TableRow::new()
                    .cell(TableCell::text(quote.symbol.clone()))
                    .cell(TableCell::text(format!("{:.2}", quote.price)))
            },
        )
    })
}

fn quote(id: u64, symbol: &str, price: f64) -> Quote {
    Quote {
        id,
        symbol: symbol.into(),
        price,
    }
}

#[test]
fn the_live_table_of_the_adr_follows_its_records() {
    let app = Application::new();
    let quotes = app.state(vec![quote(1, "AAA", 1.0), quote(2, "BBB", 2.0)]);
    let app = app.window(Window::new().view(move |cx| quotes_table(cx, quotes)));
    drive(
        app,
        vec![
            step(move |cx| {
                assert_eq!(texts(window(cx)), ["AAA", "1.00", "BBB", "2.00"]);
                quotes.set(vec![quote(2, "BBB", 2.5), quote(1, "AAA", 1.0)]);
            }),
            step(|cx| assert_eq!(texts(window(cx)), ["BBB", "2.50", "AAA", "1.00"])),
        ],
    );
}

#[test]
fn a_sort_moves_state_focus_and_task_and_a_row_that_goes_frees_them() {
    let app = Application::new();
    let ids = app.state(vec![1, 2, 3]);
    let seen = Seen::default();
    let rows = seen.clone();
    let app = app.window(Window::new().view(move |cx| list(cx, "a", ids.get(), &rows)));
    let focused: Rc<Cell<Option<NodeId>>> = Rc::default();
    let (set, kept) = (Rc::clone(&focused), focused);
    let (old, gone, fresh) = (seen.clone(), seen.clone(), seen);
    drive(
        app,
        vec![
            step(move |cx| {
                let window = window(cx);
                press(window, "add a2");
                press(window, "work a2");
                let (node, _) = button(window, "add a2");
                window.interaction.focused_node = Some(node);
                set.set(Some(node));
            }),
            step(move |_| ids.set(vec![3, 1, 2])),
            step(move |cx| {
                let window = window(cx);
                assert_eq!(texts(window), ["a3:0", "a1:0", "a2:1"]);
                assert_eq!(window.interaction.focused(&window.tree), kept.get());
                assert_eq!(button(window, "add a2").0, kept.get().unwrap());
                assert!(!old.tasks.borrow()["a2"].is_finished());
                ids.set(vec![3, 1]);
            }),
            step(move |_| {
                assert_eq!(
                    gone.tasks.borrow()["a2"].result(),
                    Some(Err(TaskError::Closed))
                );
                assert_eq!(
                    gone.states.borrow()["a2"].try_get(),
                    Err(StateError::Closed)
                );
                ids.set(vec![3, 2, 1]);
            }),
            step(move |cx| {
                let window = window(cx);
                assert_eq!(texts(window), ["a3:0", "a2:0", "a1:0"]);
                assert_eq!(fresh.states.borrow()["a2"].try_get(), Ok(0));
                assert_eq!(window.take_errors(), []);
            }),
        ],
    );
}

#[test]
fn a_state_that_only_a_row_reads_runs_the_view_again() {
    let app = Application::new();
    let shared = app.state(0);
    let runs = Count::default();
    let main = Rc::clone(&runs);
    let seen = Seen::default();
    let rows = seen.clone();
    let app = app.window(Window::new().view(move |cx| {
        bump(&main);
        let extra = Table::new().rows(
            cx,
            [1],
            |&id| id,
            |_, _| TableRow::new().cell(TableCell::text(format!("shared {}", shared.get()))),
        );
        View::new()
            .child(extra)
            .child(list(cx, "a", vec![1], &rows))
    }));
    let (one, two) = (Rc::clone(&runs), runs);
    drive(
        app,
        vec![
            step(move |_| shared.set(1)),
            step(move |cx| {
                assert_eq!(one.get(), 2);
                let window = window(cx);
                assert_eq!(texts(window), ["shared 1", "a1:0"]);
                // A row's own state too: a row does not run alone.
                press(window, "add a1");
            }),
            step(move |cx| {
                assert_eq!(two.get(), 3);
                assert_eq!(texts(window(cx)), ["shared 1", "a1:1"]);
            }),
        ],
    );
}

/// Two calls of `rows` with equal row keys, each in a container that stays or
/// side by side, and the first one can go.
fn two_tables(apart: bool, helper_tracks: bool, steps: [Vec<&'static str>; 3]) {
    let app = Application::new();
    let first = app.state(true);
    let seen = Seen::default();
    let rows = seen.clone();
    let app = app.window(Window::new().view(move |cx| {
        let first = first.get();
        let (a, b) = if helper_tracks {
            (
                first.then(|| list(cx, "a", vec![1], &rows)),
                list(cx, "b", vec![1], &rows),
            )
        } else {
            // One line calls `rows` for both.
            (
                first.then(|| untracked(cx, "a", vec![1], &rows)),
                untracked(cx, "b", vec![1], &rows),
            )
        };
        let mut view = View::new();
        if apart {
            view = view.child(a.into_iter().fold(View::new(), View::child));
            view.child(View::new().child(b))
        } else {
            a.into_iter().fold(view, View::child).child(b)
        }
    }));
    let [start, without, back] = steps;
    drive(
        app,
        vec![
            step(move |cx| {
                let window = window(cx);
                press(window, "add a1");
                press(window, "add b1");
                press(window, "add b1");
            }),
            step(move |cx| {
                assert_eq!(texts(window(cx)), start);
                first.set(false);
            }),
            step(move |cx| {
                let window = window(cx);
                assert_eq!(window.take_errors(), []);
                assert_eq!(texts(window), without);
                first.set(true);
            }),
            step(move |cx| {
                let window = window(cx);
                assert_eq!(window.take_errors(), []);
                assert_eq!(texts(window), back);
            }),
        ],
    );
}

#[test]
fn a_table_keeps_its_rows_when_an_earlier_one_from_another_line_goes() {
    two_tables(
        true,
        true,
        [vec!["a1:1", "b1:2"], vec!["b1:2"], vec!["a1:0", "b1:2"]],
    );
}

#[test]
fn a_table_that_takes_the_place_of_an_earlier_one_does_not_get_its_rows() {
    // Side by side, the second table is matched to the first one's node.
    two_tables(
        false,
        true,
        [vec!["a1:1", "b1:2"], vec!["b1:0"], vec!["a1:0", "b1:0"]],
    );
}

#[test]
fn tables_of_one_line_are_told_apart_by_their_order() {
    // The second one is counted as the first when that goes. It is in a node
    // of its own, so it starts fresh instead of taking those rows.
    two_tables(
        true,
        false,
        [vec!["a1:1", "b1:2"], vec!["b1:0"], vec!["a1:0", "b1:0"]],
    );
    // Side by side it also takes the first one's node, and with it the rows:
    // nothing tells the two apart, as with any part without a key.
    two_tables(
        false,
        false,
        [vec!["a1:1", "b1:2"], vec!["b1:1"], vec!["a1:1", "b1:0"]],
    );
}

#[test]
fn a_table_that_moves_gets_new_rows_in_one_applied_run() {
    for alone in [false, true] {
        let app = Application::new();
        let wrapped = app.state(false);
        let runs = Count::default();
        let loads = Count::default();
        let dropped = Count::default();
        let seen = Seen::default();
        let counts = (Rc::clone(&runs), Rc::clone(&loads), Rc::clone(&dropped));
        let rows = seen.clone();
        let app = app.window(Window::new().view(move |cx| {
            let (runs, loads, dropped) = counts.clone();
            let rows = rows.clone();
            let part = move |cx: Cx| {
                bump(&runs);
                let table = Table::new().rows(
                    cx,
                    [1, 2],
                    |&id| id,
                    |row, id| {
                        let _ = row.state(|| Token(Rc::clone(&dropped)));
                        let loads = Rc::clone(&loads);
                        let _ = row.resource(move || {
                            bump(&loads);
                            std::future::ready(Ok::<(), ()>(()))
                        });
                        own_row(row, format!("a{id}"), &rows)
                    },
                );
                if wrapped.get() {
                    View::new().child(View::new().child(table))
                } else {
                    View::new().child(table)
                }
            };
            // The same in a component that runs without the view.
            if alone {
                View::new().child(cx.component("part", part))
            } else {
                part(cx)
            }
        }));
        let (first, second, third) = (seen.clone(), seen.clone(), seen);
        let (before, after) = (Rc::clone(&runs), runs);
        let (once, twice) = (Rc::clone(&loads), loads);
        let (none, old) = (Rc::clone(&dropped), dropped);
        let kept: Rc<Cell<Option<State<u32>>>> = Rc::default();
        let keep = Rc::clone(&kept);
        drive(
            app,
            vec![
                step(move |cx| {
                    let window = window(cx);
                    press(window, "add a1");
                    press(window, "work a1");
                    keep.set(Some(first.states.borrow()["a1"]));
                }),
                step(move |_| {
                    assert_eq!(before.get(), 2);
                    assert_eq!(once.get(), 2);
                    assert_eq!(none.get(), 0);
                    wrapped.set(true);
                }),
                step(move |cx| {
                    let window = window(cx);
                    assert_eq!(window.take_errors(), []);
                    assert_eq!(texts(window), ["a1:0", "a2:0"]);
                    // Built twice, applied once.
                    assert_eq!(after.get(), 4);
                    assert_eq!(kept.get().unwrap().try_get(), Err(StateError::Closed));
                    let task = second.tasks.borrow()["a1"].result();
                    assert_eq!(task, Some(Err(TaskError::Closed)));
                    press(window, "add a1");
                }),
                step(move |cx| {
                    assert_eq!(texts(window(cx)), ["a1:1", "a2:0"]);
                    assert_eq!(third.states.borrow()["a1"].try_get(), Ok(1));
                    // Nothing was loaded for the build that was thrown away.
                    assert_eq!(twice.get(), 4);
                    // The states of the two rows that left. The thrown away
                    // build made none: it had those rows' own.
                    assert_eq!(old.get(), 2);
                }),
            ],
        );
    }
}

#[test]
fn a_table_that_is_built_and_not_lowered_leaves_nothing() {
    let app = Application::new();
    let shown = app.state(false);
    let tick = app.state(0);
    let loads = Count::default();
    let dropped = Count::default();
    let built = Count::default();
    let seen = Seen::default();
    let counts = (Rc::clone(&loads), Rc::clone(&dropped), Rc::clone(&built));
    let rows = seen.clone();
    let app = app.window(Window::new().view(move |cx| {
        let (loads, dropped, built) = counts.clone();
        let _ = tick.get();
        let table = Table::new().rows(
            cx,
            [1],
            |&id| id,
            |row, id| {
                bump(&built);
                let _ = row.state(|| Token(Rc::clone(&dropped)));
                let loads = Rc::clone(&loads);
                let _ = row.resource(move || {
                    bump(&loads);
                    std::future::ready(Ok::<(), ()>(()))
                });
                own_row(row, format!("a{id}"), &rows)
            },
        );
        let view = View::new().child(Text::new("view"));
        if shown.get() {
            view.child(table)
        } else {
            view
        }
    }));
    let (first, later) = (
        (Rc::clone(&loads), Rc::clone(&dropped), Rc::clone(&built)),
        (loads, dropped, built),
    );
    let (hidden, again) = (seen.clone(), seen);
    drive(
        app,
        vec![
            step(move |_| tick.set(1)),
            step(move |cx| {
                let (loads, dropped, built) = &first;
                assert_eq!((loads.get(), built.get()), (0, 2));
                assert_eq!(dropped.get(), 2, "their owners are closed");
                assert_eq!(texts(window(cx)), ["view"]);
                shown.set(true);
            }),
            step(move |cx| {
                press(window(cx), "add a1");
                press(window(cx), "work a1");
            }),
            step(move |_| shown.set(false)),
            step(move |cx| {
                let (loads, dropped, _) = &later;
                assert_eq!(window(cx).take_errors(), []);
                assert_eq!(loads.get(), 1);
                assert_eq!(dropped.get(), 3);
                let task = hidden.tasks.borrow()["a1"].result();
                assert_eq!(task, Some(Err(TaskError::Closed)));
                assert_eq!(
                    again.states.borrow()["a1"].try_get(),
                    Err(StateError::Closed)
                );
            }),
        ],
    );
}

/// Panics while it is lowered, when it is told to.
struct Fragile(bool);

impl Component for Fragile {}

impl LowerToTree for Fragile {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        assert!(!self.0, "boom in a cell");
        registry.lower(&mut Text::new("sound"), tree, parent)
    }
}

/// Panics when it is dropped.
struct Bomb;

impl Drop for Bomb {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            panic!("boom in a destructor");
        }
    }
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn a_panic_in_a_row_ends_that_row_alone() {
    let app = Application::new();
    // Which row panics, in its builder and while its cells are lowered.
    let builder = app.state(0);
    let cell = app.state(0);
    let states: Rc<RefCell<HashMap<u32, State<u32>>>> = Rc::default();
    let seen = Rc::clone(&states);
    let app = app
        .window(Window::new().view(move |cx| {
            let (builder, cell) = (builder.get(), cell.get());
            Table::new().rows(
                cx,
                [1, 2, 3],
                |&id| id,
                |row, id| {
                    seen.borrow_mut().insert(id, row.state(|| 0));
                    assert!(id != builder, "boom in a builder");
                    let bomb = (id == cell).then(|| Bomb);
                    TableRow::new()
                        .cell(TableCell::text(format!("{id}")))
                        .cell(
                            TableCell::new().child(
                                Button::new(format!("explode {id}"))
                                    .on_press(|| panic!("boom in a handler")),
                            ),
                        )
                        .cell(TableCell::new().child(Fragile(id == cell)))
                        .cell(
                            TableCell::new().child(Button::new("after").on_press(move || {
                                let _ = &bomb;
                            })),
                        )
                },
            )
        }))
        .register::<Fragile>();
    let actions = Count::default();
    let (before, after) = (Rc::clone(&actions), actions);
    let (built, lowered, handled) = (Rc::clone(&states), Rc::clone(&states), states);
    drive(
        app,
        vec![
            step(move |cx| {
                before.set(window(cx).tree.actions().len());
                builder.set(2);
            }),
            step(move |cx| {
                let window = window(cx);
                assert!(panicked(&window.take_errors(), "boom in a builder"));
                assert_eq!(texts(window), ["1", "sound", "3", "sound"]);
                assert_only_rows(window);
                assert_eq!(built.borrow()[&1].try_get(), Ok(0));
                assert_eq!(built.borrow()[&3].try_get(), Ok(0));
                assert_eq!(built.borrow()[&2].try_get(), Err(StateError::Closed));
                builder.set(0);
                cell.set(2);
            }),
            step(move |cx| {
                let window = window(cx);
                let errors = window.take_errors();
                assert!(panicked(&errors, "boom in a cell"), "{errors:?}");
                assert!(panicked(&errors, "row 2 in"), "{errors:?}");
                assert_eq!(texts(window), ["1", "sound", "3", "sound"]);
                assert_only_rows(window);
                // The slots of the lost row's handlers are free again.
                assert_eq!(window.tree.actions().len(), after.get());
                assert_eq!(lowered.borrow()[&2].try_get(), Err(StateError::Closed));
                cell.set(0);
            }),
            step(move |cx| {
                let window = window(cx);
                assert_eq!(texts(window).len(), 6);
                press(window, "explode 2");
                assert!(panicked(&window.take_errors(), "row 2 in"));
                assert_eq!(texts(window), ["1", "sound", "3", "sound"]);
                assert_only_rows(window);
                assert_eq!(handled.borrow()[&2].try_get(), Err(StateError::Closed));
                assert_eq!(handled.borrow()[&1].try_get(), Ok(0));
            }),
        ],
    );
}

/// Reads a state when it is dropped.
struct ReadsLate(State<u32>);

impl Drop for ReadsLate {
    fn drop(&mut self) {
        let _ = self.0.try_get();
    }
}

/// A part whose own part is done when it panics.
fn half_done(cx: Cx, state: State<u32>, boom: bool) -> View {
    let late = ReadsLate(state);
    View::new()
        .child(cx.component("inner", move |_| {
            let _ = &late;
            Text::new("inner")
        }))
        .child(Fragile(boom))
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn a_panic_ends_its_part_alone_when_what_it_drops_reads_a_state() {
    // In the main view, in another component, and in a row.
    for place in 0..3 {
        let app = Application::new();
        let boom = app.state(false);
        let state = app.state(0);
        let app = app
            .window(Window::new().view(move |cx| {
                let boom = boom.get();
                let part = move |cx: Cx| half_done(cx, state, boom);
                let view = View::new().child(Text::new("beside"));
                match place {
                    0 => view.child(cx.component("part", part)),
                    1 => view.child(cx.component("outer", move |cx| {
                        View::new()
                            .child(Text::new("outer"))
                            .child(cx.component("part", part))
                    })),
                    _ => view.child(Table::new().rows(
                        cx,
                        [1],
                        |&id| id,
                        |row, _| {
                            TableRow::new()
                                .cell(TableCell::text("outer"))
                                .cell(TableCell::new().child(row.component("part", part)))
                        },
                    )),
                }
            }))
            .register::<Fragile>();
        let steps = vec![
            step(move |_| boom.set(true)),
            step(move |cx| {
                let window = window(cx);
                let errors = window.take_errors();
                assert!(
                    matches!(&errors[..], [ViewError::Panicked { component, message }]
                        if component.starts_with("component \"part\"") && message.contains("boom")),
                    "{errors:?}"
                );
                let shown: &[_] = if place == 0 {
                    &["beside"]
                } else {
                    &["beside", "outer"]
                };
                assert_eq!(texts(window), shown);
            }),
        ];
        drive(app, steps);
    }
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn a_panic_in_the_key_function_is_the_views() {
    let app = Application::new();
    let boom = app.state(false);
    let app = app.window(Window::new().view(move |cx| {
        let boom = boom.get();
        Table::new().rows(
            cx,
            [1],
            |&id| {
                assert!(!boom, "boom in a key");
                id
            },
            |_, _| TableRow::new(),
        )
    }));
    drive(
        app,
        vec![
            step(move |_| boom.set(true)),
            step(|cx| {
                let window = window(cx);
                assert!(panicked(&window.take_errors(), "the main view"));
                assert_eq!(nodes(window).len(), 1);
            }),
        ],
    );
}

#[test]
fn equal_keys_discard_the_run_and_name_the_key() {
    let app = Application::new();
    let ids = app.state(vec![1, 2]);
    let seen = Seen::default();
    let rows = seen.clone();
    let app = app.window(Window::new().view(move |cx| {
        Table::new().rows(
            cx,
            ids.get(),
            |&id| id,
            // The key of `rows` wins over this one, which all rows share.
            |row, id| own_row(row, format!("a{id}"), &rows).key("same"),
        )
    }));
    drive(
        app,
        vec![
            step(move |cx| {
                assert_eq!(window(cx).take_errors(), []);
                press(window(cx), "add a2");
            }),
            step(move |_| ids.set(vec![2, 7, 7])),
            step(move |cx| {
                let window = window(cx);
                let errors = window.take_errors();
                assert!(discarded(&errors, "have the key 7"), "{errors:?}");
                assert_eq!(texts(window), ["a1:0", "a2:1"]);
                ids.set(vec![2, 1]);
            }),
            step(|cx| assert_eq!(texts(window(cx)), ["a2:1", "a1:0"])),
        ],
    );
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn rows_outside_a_run_panics() {
    let app = Application::new();
    let kept: Rc<Cell<Option<Cx>>> = Rc::default();
    let keep = Rc::clone(&kept);
    let app = app.window(Window::new().view(move |cx| {
        keep.set(Some(cx));
        Text::new("view")
    }));
    drive(
        app,
        vec![step(move |_| {
            let cx = kept.get().unwrap();
            // Also with no records.
            let caught = catch_unwind(AssertUnwindSafe(|| {
                Table::new().rows(cx, None::<u32>, |&id| id, |_, _| TableRow::new())
            }));
            let message = caught.err().expect("a panic");
            let message = message.downcast_ref::<String>().expect("text");
            assert!(message.contains("no run of this `Cx`"), "{message}");
        })],
    );
}

#[test]
fn a_cell_holds_components_resources_and_tables_of_its_row() {
    let app = Application::new();
    let ids = app.state(vec![1, 2]);
    let runs = Count::default();
    let loads = Count::default();
    let main = Rc::clone(&runs);
    let loaded = Rc::clone(&loads);
    let seen = Seen::default();
    let rows = seen.clone();
    let app = app.window(Window::new().view(move |cx| {
        bump(&main);
        let rows = rows.clone();
        Table::new().rows(
            cx,
            ids.get(),
            |&id| id,
            |row, id| {
                let loaded = Rc::clone(&loaded);
                let name = row.resource(move || {
                    bump(&loaded);
                    std::future::ready(Ok::<_, ()>(format!("name {id}")))
                });
                let part = row.component("part", move |part| {
                    let count = part.state(|| 0);
                    Button::new(format!("part {id}:{}", count.get()))
                        .on_press(move || count.update(|n| *n += 1))
                });
                let inner = list(row, "in", vec![id], &rows);
                TableRow::new()
                    .cell(TableCell::text(name.value().unwrap_or_default()))
                    .cell(TableCell::new().child(part))
                    .cell(TableCell::new().child(inner))
            },
        )
    }));
    let count = Rc::clone(&runs);
    let (first, after) = (Rc::clone(&loads), loads);
    drive(
        app,
        vec![
            step(|_| {}),
            step(move |cx| {
                assert_eq!(first.get(), 2);
                let window = window(cx);
                assert_eq!(texts(window), ["name 1", "in1:0", "name 2", "in2:0"]);
                press(window, "part 2:0");
                press(window, "add in2");
            }),
            step(move |cx| {
                button(window(cx), "part 2:1");
                ids.set(vec![2, 1]);
            }),
            step(move |cx| {
                let window = window(cx);
                assert_eq!(window.take_errors(), []);
                assert_eq!(texts(window), ["name 2", "in2:1", "name 1", "in1:0"]);
                button(window, "part 2:1");
                button(window, "part 1:0");
                assert_eq!(after.get(), 2, "a row that moves loads nothing again");
                assert!(count.get() >= 3, "the view runs for what is in a row");
                ids.set(vec![1]);
            }),
            step(move |_| {
                assert_eq!(
                    seen.states.borrow()["in2"].try_get(),
                    Err(StateError::Closed)
                );
            }),
        ],
    );
}

#[test]
fn a_thrown_away_run_keeps_rows_and_handlers() {
    let app = Application::new();
    let bad = app.state(false);
    let ids = app.state(vec![1, 2]);
    let pressed = app.state(Vec::new());
    let version = app.state(1);
    let loads = Count::default();
    let loaded = Rc::clone(&loads);
    let states: Rc<RefCell<HashMap<u32, State<u32>>>> = Rc::default();
    let seen = Rc::clone(&states);
    let app = app.window(Window::new().view(move |cx| {
        let version = version.get();
        let table = Table::new().rows(
            cx,
            ids.get(),
            |&id| id,
            |row, id| {
                seen.borrow_mut().insert(id, row.state(|| id * 10));
                let loaded = Rc::clone(&loaded);
                let _ = row.resource(move || {
                    bump(&loaded);
                    std::future::ready(Ok::<(), ()>(()))
                });
                TableRow::new().cell(
                    TableCell::new().child(
                        Button::new(format!("row {id}"))
                            .on_press(move || pressed.update(|all| all.push((id, version)))),
                    ),
                )
            },
        );
        let view = View::new().child(table);
        if bad.get() {
            view.child(twins(cx))
        } else {
            view
        }
    }));
    let (first, later) = (Rc::clone(&loads), loads);
    let (made, kept) = (Rc::clone(&states), states);
    drive(
        app,
        vec![
            step(|_| {}),
            step(move |_| {
                assert_eq!(first.get(), 2);
                bad.set(true);
                version.set(2);
                ids.set(vec![3, 2]);
            }),
            step(move |cx| {
                let window = window(cx);
                assert!(discarded(&window.take_errors(), "under one parent"));
                press(window, "row 1");
                press(window, "row 2");
                assert_eq!(pressed.get(), [(1, 1), (2, 1)]);
                assert_eq!(made.borrow()[&3].try_get(), Err(StateError::Closed));
                assert_eq!(made.borrow()[&1].try_get(), Ok(10));
                assert_eq!(later.get(), 2);
            }),
            step(move |_| assert_eq!(kept.borrow()[&2].try_get(), Ok(20))),
        ],
    );
}

// The row's frame is put aside when the resource gets its new key.
#[test]
fn a_row_that_read_a_resource_before_its_new_key_runs_again() {
    let app = Application::new();
    let key = app.state(1);
    let tick = app.state(0);
    let kept: Rc<Cell<Option<Resource<u32, ()>>>> = Rc::default();
    let app = app.window(Window::new().view(move |cx| {
        let _ = tick.get();
        let resource = Rc::clone(&kept);
        let table = Table::new().rows(
            cx,
            [1],
            |&id| id,
            |_, _| {
                let text = resource.get().map(|resource| {
                    let loading = resource.loading();
                    format!("{loading} {:?}", resource.value())
                });
                TableRow::new().cell(TableCell::text(text.unwrap_or_default()))
            },
        );
        // Only the first key ever arrives.
        kept.set(Some(cx.resource_for(key.get(), |key| async move {
            if key > 1 {
                std::future::pending::<()>().await;
            }
            Ok(key)
        })));
        table
    }));
    drive(
        app,
        vec![
            step(move |_| tick.set(1)),
            step(move |cx| {
                assert_eq!(texts(window(cx)), ["false Some(1)"]);
                key.set(2);
            }),
            step(|_| {}),
            step(|cx| assert_eq!(texts(window(cx)), ["true None"])),
        ],
    );
}

#[test]
fn a_row_that_declares_fewer_states_than_before_discards_the_run() {
    let app = Application::new();
    let fewer = app.state(false);
    let states: Rc<RefCell<HashMap<u32, State<u32>>>> = Rc::default();
    let seen = Rc::clone(&states);
    let app = app.window(Window::new().view(move |cx| {
        Table::new().rows(
            cx,
            [1, 2],
            |&id| id,
            |row, id| {
                let fewer = fewer.get();
                let _ = row.state(|| 0);
                if id != 2 || !fewer {
                    seen.borrow_mut().insert(id, row.state(|| id));
                }
                TableRow::new().cell(TableCell::text(format!("{id} {fewer}")))
            },
        )
    }));
    drive(
        app,
        vec![
            step(move |_| fewer.set(true)),
            step(move |cx| {
                let window = window(cx);
                let errors = window.take_errors();
                assert!(discarded(&errors, "row 2 in"), "{errors:?}");
                assert!(discarded(&errors, "differ from the last run"));
                assert_eq!(texts(window), ["1 false", "2 false"]);
                assert_eq!(states.borrow()[&2].try_get(), Ok(2));
                fewer.set(false);
            }),
            step(|cx| assert_eq!(window(cx).take_errors(), [])),
        ],
    );
}

fn checkbox_nodes(window: &RunningWindow) -> Vec<NodeId> {
    let found = nodes(window).into_iter();
    found
        .filter(|&id| {
            matches!(&window.tree.get(id).unwrap().kind,
                NodeKind::Custom { type_name, .. } if type_name == "checkbox")
        })
        .collect()
}

/// `checked` of each checkbox, the header's first, and whether that one is
/// mixed.
fn selection(window: &RunningWindow) -> (Vec<bool>, bool) {
    let props = |id: NodeId| match &window.tree.get(id).unwrap().kind {
        NodeKind::Custom { props, .. } => props.clone(),
        _ => unreachable!(),
    };
    let all = checkbox_nodes(window);
    let checked = all.iter().map(|&id| props(id)["checked"] == true).collect();
    (checked, props(all[0])["indeterminate"] == true)
}

fn press_checkbox(window: &mut RunningWindow, at: usize) {
    let id = checkbox_nodes(window)[at];
    let action = mikui_core::components::checkbox::activate(&mut window.tree, id);
    if let Some(action) = action {
        window.fire_action(id, action);
    }
}

#[test]
fn checkboxes_select_the_rows_of_rows() {
    let app = Application::new();
    let ids = app.state(vec![1, 2]);
    let app = app.window(Window::new().view(move |cx| {
        let all = TableCell::header().child(Checkbox::new().select_all_rows());
        Table::new().header(TableRow::new().cell(all)).rows(
            cx,
            ids.get(),
            |&id| id,
            |_, id| {
                let select = Checkbox::new().select_table_row();
                TableRow::new()
                    .cell(TableCell::new().child(select))
                    .cell(TableCell::text(format!("{id}")))
            },
        )
    }));
    drive(
        app,
        vec![
            step(|cx| press_checkbox(window(cx), 2)),
            step(move |cx| {
                assert_eq!(selection(window(cx)).0, [false, false, true]);
                ids.set(vec![2, 3, 1]);
            }),
            step(|cx| {
                let window = window(cx);
                assert_eq!(selection(window).0, [false, true, false, false]);
                press_checkbox(window, 0);
            }),
            step(move |cx| {
                assert_eq!(selection(window(cx)).0, [true; 4]);
                ids.set(vec![3, 4]);
            }),
            step(|cx| assert_eq!(selection(window(cx)).0, [false, true, false])),
        ],
    );
}

/// `cargo test -p mikui-core --release --test views_rows -- --ignored
/// --nocapture`
#[test]
#[ignore = "a measurement"]
#[cfg(not(target_arch = "wasm32"))]
fn time_of_one_changed_cell_in_300_rows() {
    use std::time::Instant;

    const RUNS: usize = 200;
    for through_rows in [true, false] {
        let app = Application::new();
        let changed = app.state(0);
        let app = app.window(Window::new().view(move |cx| {
            let changed = changed.get();
            let row = move |id: usize| {
                (0..6).fold(TableRow::new(), |row, column| {
                    let value = if (id, column) == (150, 3) { changed } else { 0 };
                    row.cell(TableCell::text(format!("{id}.{column}.{value}")))
                })
            };
            if through_rows {
                Table::new().rows(cx, 0..300, |&id| id, |_, id| row(id))
            } else {
                (0..300).fold(Table::new(), |table, id| table.row(row(id)))
            }
        }));
        let times: Rc<RefCell<Vec<Duration>>> = Rc::default();
        let seen = Rc::clone(&times);
        let mut since: Option<Instant> = None;
        let steps = (1..=RUNS + 1).map(|run| {
            step(move |_| {
                changed.set(run);
            })
        });
        let mut steps: Vec<Step> = steps.collect();
        app.run_on(&mut TestPlatform::new(), move |mut cx| {
            match cx.event {
                PlatformEvent::Started => {}
                PlatformEvent::Timer(_) => {
                    if let Some(since) = since.take() {
                        seen.borrow_mut().push(since.elapsed());
                    }
                    let Some(mut next) = steps.pop() else {
                        return;
                    };
                    next(&mut cx);
                    since = Some(Instant::now());
                }
                _ => return,
            }
            cx.platform.set_timer(Duration::ZERO, TimerToken::new(1));
        })
        .expect("run");
        let mut times = times.borrow().clone();
        times.sort();
        assert!(times.len() >= RUNS);
        let name = if through_rows { "rows" } else { "row" };
        println!(
            "300 x 6 through `{name}`: median {:?}, p90 {:?} of {}",
            times[times.len() / 2],
            times[times.len() * 9 / 10],
            times.len()
        );
    }
}

#[test]
fn a_chosen_tab_is_followed_by_its_key_before_its_label() {
    let app = Application::new();
    // Keys and titles, in order.
    let pages = app.state(vec![(1, "a"), (2, "b")]);
    let app = app.window(Window::new().view(move |cx| {
        pages
            .get()
            .into_iter()
            .fold(Tabs::new(), |tabs, (id, title)| {
                tabs.tab(
                    title,
                    cx.component(id, move |_| Text::new(format!("page {id}"))),
                )
            })
    }));
    let chosen = |window: &RunningWindow| {
        nodes(window)
            .into_iter()
            .find_map(|id| {
                let reading = tabs::read(&window.tree, id)?;
                Some((id, reading.selected.unwrap()))
            })
            .expect("a bar")
    };
    drive(
        app,
        vec![
            step(move |cx| {
                let window = window(cx);
                let (bar, _) = chosen(window);
                tabs::select(&mut window.tree, bar, 1);
                // The chosen page takes the other one's title.
                pages.set(vec![(3, "new"), (1, "b"), (2, "a")]);
            }),
            step(move |cx| {
                let window = window(cx);
                assert_eq!(chosen(window).1, 2);
                let shown: Vec<_> = nodes(window)
                    .into_iter()
                    .filter_map(|id| match &window.tree.get(id).unwrap().kind {
                        NodeKind::Text(text) => {
                            let panel = window.tree.get(id).unwrap().parent.unwrap();
                            let hidden = window.tree.get(panel).unwrap().resolved.hidden;
                            let in_panel =
                                tabs::part(&window.tree, panel) == Some(tabs::TabsPart::Panel);
                            (in_panel && !hidden).then(|| text.content.clone())
                        }
                        _ => None,
                    })
                    .collect();
                assert_eq!(shown, ["page 2"]);
            }),
        ],
    );
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn a_row_that_ends_leaves_the_header_checkbox_up_to_date() {
    let app =
        Application::new().window(Window::new().view(move |cx| {
            let header =
                TableRow::new().cell(TableCell::header().child(Checkbox::new().select_all_rows()));
            Table::new().header(header).rows(
                cx,
                [1, 2],
                |&id| id,
                |_, id| {
                    TableRow::new()
                        .cell(
                            TableCell::new()
                                .child(Checkbox::new().default_checked(id == 1).select_table_row()),
                        )
                        .cell(TableCell::new().child(
                            Button::new(format!("explode {id}")).on_press(|| panic!("boom")),
                        ))
                },
            )
        }));
    let header_checked = |window: &RunningWindow| {
        nodes(window)
            .into_iter()
            .find_map(|id| match &window.tree.get(id).unwrap().kind {
                NodeKind::Custom { type_name, props } if type_name == "checkbox" => {
                    Some(props["checked"] == true)
                }
                _ => None,
            })
            .expect("a header checkbox")
    };
    drive(
        app,
        vec![step(move |cx| {
            let window = window(cx);
            assert!(!header_checked(window));
            press(window, "explode 2");
            assert!(panicked(&window.take_errors(), "boom"));
            // No run is due: the view read no state.
            assert!(header_checked(window));
        })],
    );
}

#[test]
fn a_row_that_goes_to_another_call_of_its_table_keeps_its_state_and_task() {
    let app = Application::new();
    let pinned = app.state(Vec::<u32>::new());
    let others = app.state(vec![1, 2, 3]);
    let states: Rc<RefCell<HashMap<u32, State<u32>>>> = Rc::default();
    let (loads, drops) = (Count::default(), Count::default());
    let still = Rc::clone(&drops);
    let (seen, loaded) = (Rc::clone(&states), Rc::clone(&loads));
    let dropped = Rc::clone(&drops);
    let app = app.window(Window::new().view(move |cx| {
        let row = |row: Cx, id: u32| {
            let state = row.state(|| id * 10);
            seen.borrow_mut().insert(id, state);
            let (loaded, dropped) = (Rc::clone(&loaded), Rc::clone(&dropped));
            // It never ends, so it is dropped only when it is cancelled.
            let _ = row.resource(move || {
                bump(&loaded);
                let token = Token(Rc::clone(&dropped));
                async move {
                    let _token = token;
                    std::future::pending::<Result<(), ()>>().await
                }
            });
            TableRow::new().cell(TableCell::text(format!("{id}: {}", state.get())))
        };
        Table::new()
            .rows(cx, pinned.get(), |&id| id, row)
            .rows(cx, others.get(), |&id| id, row)
    }));
    drive(
        app,
        vec![
            step(|_| {}),
            step(move |_| {
                states.borrow()[&2].set(21);
                pinned.set(vec![2]);
                others.set(vec![1, 3]);
            }),
            step(move |cx| {
                let window = window(cx);
                assert_eq!(texts(window), ["2: 21", "1: 10", "3: 30"]);
                assert!(window.take_errors().is_empty());
                assert_eq!((loads.get(), drops.get()), (3, 0));
                // One goes back while another comes.
                pinned.set(vec![3]);
                others.set(vec![2, 1]);
            }),
            step(move |cx| {
                let window = window(cx);
                assert_eq!(texts(window), ["3: 30", "2: 21", "1: 10"]);
                assert!(window.take_errors().is_empty());
                assert_eq!(still.get(), 0);
                pinned.set(vec![2]);
                others.set(vec![2, 1]);
            }),
            step(move |cx| {
                let window = window(cx);
                assert!(discarded(&window.take_errors(), "one table have the key 2"));
                assert_eq!(texts(window), ["3: 30", "2: 21", "1: 10"]);
            }),
        ],
    );
}

// The calls that made one table make two now, and both have the key.
#[test]
fn two_tables_never_share_the_row_of_one() {
    let app = Application::new();
    let split = app.state(false);
    let app = app.window(Window::new().view(move |cx| {
        let row = |row: Cx, id: u32| {
            let own = row.state(|| id);
            TableRow::new().cell(TableCell::text(format!("{id}: {}", own.get())))
        };
        let split = split.get();
        let one = Table::new().rows(cx, split.then_some(7), |&id| id, row);
        let second = |table: Table| table.rows(cx, [7], |&id| id, row);
        if split {
            View::new().child(one).child(second(Table::new()))
        } else {
            View::new().child(second(one))
        }
    }));
    drive(
        app,
        vec![
            step(|_| {}),
            step(move |_| split.set(true)),
            step(move |cx| {
                let window = window(cx);
                let errors = window.take_errors();
                assert!(errors.is_empty(), "{errors:?}");
                assert_eq!(texts(window), ["7: 7", "7: 7"]);
            }),
        ],
    );
}

#[test]
fn a_part_that_panics_in_a_thrown_away_run_goes_on() {
    let app = Application::new();
    let bad = app.state(false);
    let presses = app.state(0);
    let states: Rc<RefCell<Vec<State<u32>>>> = Rc::default();
    let seen = Rc::clone(&states);
    let app = app.window(Window::new().view(move |cx| {
        let bad = bad.get();
        let made = Rc::clone(&seen);
        let table = Table::new().rows(
            cx,
            [1],
            |&id| id,
            |row, _| {
                made.borrow_mut().push(row.state(|| 5));
                assert!(!bad, "row");
                let press = Button::new("row").on_press(move || presses.update(|n| *n += 1));
                TableRow::new().cell(TableCell::new().child(press))
            },
        );
        let made = Rc::clone(&seen);
        let part = cx.component("part", move |cx| {
            made.borrow_mut().push(cx.state(|| 6));
            assert!(!bad, "part");
            Button::new("part").on_press(move || presses.update(|n| *n += 1))
        });
        let view = View::new().child(table).child(part);
        if bad {
            view.child(twins(cx))
        } else {
            view
        }
    }));
    drive(
        app,
        vec![
            step(|_| {}),
            step(move |_| bad.set(true)),
            step(move |cx| {
                let window = window(cx);
                let errors = window.take_errors();
                assert!(panicked(&errors, "row") && panicked(&errors, "part"));
                assert!(discarded(&errors, "under one parent"), "{errors:?}");
                press(window, "row");
                press(window, "part");
                assert_eq!(presses.get(), 2);
                let values = states
                    .borrow()
                    .iter()
                    .map(|state| state.try_get())
                    .collect::<Vec<_>>();
                assert!(values.iter().all(|value| value.is_ok()), "{values:?}");
                bad.set(false);
            }),
            step(move |cx| {
                let window = window(cx);
                assert!(window.take_errors().is_empty());
                press(window, "row");
                press(window, "part");
                assert_eq!(presses.get(), 4);
            }),
        ],
    );
}
