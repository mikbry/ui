//! The tests that ask for runs themselves.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use super::request_run;
use crate::application::{Application, EventContext, Window};
use crate::components::{Button, Table, TableCell, TableRow, Text, View};
use crate::platform::{PlatformEvent, TestPlatform, TimerToken};
use crate::state::engine::find;
use crate::state::{Scope, State, Task};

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

// 1
#[test]
fn one_change_and_two_requests_run_a_view_once() {
    let app = Application::new();
    let state = app.state(0);
    let runs: [Count; 2] = Default::default();
    let scopes: [Rc<Cell<Option<Scope>>>; 2] = Default::default();
    let [a, b] = runs.clone();
    let [scope_a, scope_b] = scopes.clone();
    let app = app
        .window(Window::new().view(move |cx| {
            bump(&a);
            scope_a.set(Some(cx.scope()));
            Text::new(state.get().to_string())
        }))
        // Reads no state.
        .window(Window::new().view(move |cx| {
            bump(&b);
            scope_b.set(Some(cx.scope()));
            Text::new("unrelated")
        }));
    let counts = move || runs.each_ref().map(|count| count.get());
    let (first, second) = (counts.clone(), counts.clone());
    let [a, b] = scopes;
    drive(
        app,
        vec![
            step(move |_| {
                state.set(1);
                assert!(request_run(a.get().unwrap()));
                assert!(request_run(a.get().unwrap()));
            }),
            step(move |_| {
                assert_eq!(first(), [2, 1]);
                assert!(request_run(b.get().unwrap()));
            }),
            step(move |_| assert_eq!(second(), [2, 2])),
        ],
    );
}

#[derive(Clone, Default)]
struct Child {
    runs: Count,
    scope: Rc<Cell<Option<Scope>>>,
    state: Rc<Cell<Option<State<u32>>>>,
}

fn screen(app: Application, row: State<u32>, child: &Child) -> Application {
    let child = child.clone();
    app.window(Window::new().view(move |cx| {
        let child = child.clone();
        View::new().child(cx.component(row.get(), move |cx| {
            bump(&child.runs);
            child.scope.set(Some(cx.scope()));
            child.state.set(Some(cx.state(|| 7)));
            Text::new("row")
        }))
    }))
}

// 2
#[test]
fn a_closed_or_foreign_handle_reaches_nobody() {
    let app = Application::new();
    let row = app.state(1);
    let child = Child::default();
    let app = screen(app, row, &child);
    let gone: Rc<Cell<Option<Scope>>> = Rc::default();
    let task: Rc<RefCell<Option<Task>>> = Rc::default();
    let (first, second, third, last) = (child.clone(), child.clone(), child.clone(), child);
    let (old, older, spawned, kept) = (
        Rc::clone(&gone),
        Rc::clone(&gone),
        Rc::clone(&task),
        Rc::clone(&task),
    );
    drive(
        app,
        vec![
            step(move |_| {
                let scope = first.scope.get().unwrap();
                old.set(Some(scope));
                assert!(request_run(scope));
                row.set(2);
            }),
            step(move |_| {
                // The queued row was removed by its parent's run.
                assert_eq!(second.runs.get(), 2);
                assert!(!request_run(older.get().unwrap()));
                row.set(3);
            }),
            step(move |_| {
                // The third row reuses the first one's place.
                let scope = third.scope.get().unwrap();
                let first = gone.get().unwrap();
                assert_eq!(scope.key().index, first.key().index);
                assert_ne!(scope.key().generation, first.key().generation);
                third.state.get().unwrap().set(8);
                *spawned.borrow_mut() = Some(scope.spawn(std::future::pending()));
                assert!(!request_run(first));

                // Another application, with the same place in its own engine.
                let other = Application::new();
                // Its states are made as its own code.
                let other_row = other.scope().run(|| other.state(1)).unwrap();
                let foreign = Child::default();
                let other = screen(other, other_row, &foreign);
                let (inside, unmoved) = (foreign.clone(), foreign.clone());
                drive(
                    other,
                    vec![
                        step(move |_| {
                            let own = inside.scope.get().unwrap();
                            assert_eq!(own.key(), first.key(), "an equal place");
                            assert!(!request_run(first), "from another application");
                            assert!(!request_run(scope), "from another application");
                        }),
                        step(move |_| {
                            assert_eq!(unmoved.runs.get(), 1);
                            assert!(request_run(unmoved.scope.get().unwrap()));
                        }),
                        step(|_| {}),
                    ],
                );
                assert_eq!(foreign.runs.get(), 2);
                assert!(!request_run(foreign.scope.get().unwrap()), "it has ended");
                assert_eq!(third.state.get().unwrap().try_get(), Ok(8));
                assert!(!spawned.borrow().as_ref().unwrap().is_finished());
                // Queued, then closed before the pass.
                assert!(request_run(scope));
                scope.close();
            }),
            step(move |_| {
                assert_eq!(last.runs.get(), 3);
                let task = kept.borrow();
                assert!(task.as_ref().unwrap().is_finished());
            }),
        ],
    );
    assert!(task.borrow().is_some());
}

/// Where the next owner, state and view would go. A run that leaves one behind
/// each time moves these up.
#[test]
fn a_thousand_runs_of_rows_that_come_and_go_grow_nothing() {
    const RUNS: u32 = 1_000;
    let app = Application::new();
    let at = app.state(0_u32);
    let app_scope = app.scope();
    let app = app.window(Window::new().view(move |cx| {
        let at = at.get();
        let table = Table::new().rows(
            cx,
            // One row goes and one comes each time.
            at..at + 8,
            |&id| id,
            |row, id| {
                let count = row.state(|| id);
                let part = row.component("part", move |part| {
                    let _ = part.state(|| 0);
                    Button::new("in").on_press(move || count.set(0))
                });
                TableRow::new().cell(TableCell::new().child(part))
            },
        );
        // The table moves every other time, so the view is built twice.
        if at.is_multiple_of(2) {
            View::new().child(View::new().child(table))
        } else {
            View::new().child(table)
        }
    }));
    type Sizes = (u32, u32, usize, usize);
    let seen: Rc<RefCell<Vec<Sizes>>> = Rc::default();
    let sizes = Rc::clone(&seen);
    let steps = (1..=RUNS).map(|run| {
        let sizes = Rc::clone(&sizes);
        step(move |cx| {
            let id = cx.shared.window_ids()[0];
            let window = cx.windows.get_mut(id).expect("open");
            assert_eq!(window.take_errors(), []);
            let owner = app_scope.child();
            let state = owner.state(());
            let engine = find(app_scope.application()).expect("open");
            sizes.borrow_mut().push((
                owner.key().index,
                state.key().index,
                engine.core.borrow().views.len(),
                window.tree.actions().len(),
            ));
            owner.close();
            at.set(run);
        })
    });
    drive(app, steps.collect());
    let seen = seen.borrow();
    for (run, &(owner, state, views, actions)) in seen.iter().enumerate() {
        // The main view, 8 rows and a component in each.
        assert!(run == 0 || views == 17, "{views} views at run {run}");
        // A place is used again. The most at once are the old rows and the
        // new ones of a table that moved.
        assert!(owner < 40 && state < 40, "{owner} {state} at run {run}");
        assert_eq!(actions, seen[20].3, "at run {run}");
    }
    assert_eq!(seen.len(), RUNS as usize);
}
