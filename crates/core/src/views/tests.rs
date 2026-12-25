//! The tests that ask for runs themselves.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use super::request_run;
use crate::application::{Application, EventContext, Window};
use crate::components::{Text, View};
use crate::platform::{PlatformEvent, TestPlatform, TimerToken};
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
