//! Views with keys on the test platform (#1332).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;

use mikui_core::application::{Application, Cx, EventContext, RunningWindow, ViewError, Window};
use mikui_core::components::overlay::{self, Bounds, Input};
use mikui_core::components::{
    Button, Card, Carousel, Component, DirectionProvider, DropdownMenu, LowerToTree,
    LoweringRegistry, MenuEntry, ScrollArea, Text, TextField, View,
};
use mikui_core::layout::Direction;
use mikui_core::platform::{PlatformEvent, TestPlatform, TimerToken, WindowId};
use mikui_core::state::{State, StateError, Task, TaskError};
use mikui_runtime::view_geometry::ElementAttributes;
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
fn drive_on(platform: &mut TestPlatform, app: Application, steps: Vec<Step>) {
    let total = steps.len();
    let done = Count::default();
    let taken = Rc::clone(&done);
    let mut steps = steps.into_iter();
    let mut next = steps.next();
    app.run_on(platform, move |mut cx| {
        match cx.event {
            PlatformEvent::Started => {}
            PlatformEvent::Timer(_) => {
                let mut run = next.take().expect("a step");
                run(&mut cx);
                bump(&taken);
                next = steps.next();
            }
            _ => return,
        }
        if next.is_some() {
            cx.platform.set_timer(Duration::ZERO, TimerToken::new(1));
        }
    })
    .expect("run");
    assert_eq!(done.get(), total, "not every step ran");
}

fn drive(app: Application, steps: Vec<Step>) {
    drive_on(&mut TestPlatform::new(), app, steps);
}

fn window<'a>(cx: &'a mut EventContext<'_>, index: usize) -> &'a mut RunningWindow {
    let id = cx.shared.window_ids()[index];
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

fn text_node(window: &RunningWindow, content: &str) -> NodeId {
    nodes(window)
        .into_iter()
        .find(|&id| {
            matches!(&window.tree.get(id).unwrap().kind,
                NodeKind::Text(text) if text.content == content)
        })
        .unwrap_or_else(|| panic!("no text {content}"))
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

fn revision(window: &RunningWindow, id: NodeId) -> u64 {
    window.tree.subtree_revision(id).expect("live")
}

fn column<C: Component>(children: impl IntoIterator<Item = C>) -> View {
    children.into_iter().fold(View::new(), View::child)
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
        .child(cx.component("twin", |cx| {
            let _ = cx.state(|| 0);
            Text::new("one")
        }))
        .child(cx.component("twin", |_| Text::new("two")))
}

// 3
#[test]
fn a_new_handler_behind_the_same_text_changes_no_revision() {
    let app = Application::new();
    let by = app.state(1);
    let bad = app.state(false);
    let total = app.state(0);
    let runs = Count::default();
    let seen = Rc::clone(&runs);
    let app = app.window(Window::new().view(move |cx| {
        bump(&seen);
        let by = by.get();
        let mut view = View::new()
            .child(Button::new("Add").on_press(move || total.update(|total| *total += by)));
        if bad.get() {
            view = view.child(twins(cx));
        }
        view
    }));
    let marks = Rc::new(Cell::new((0, 0)));
    let (before, after) = (Rc::clone(&marks), Rc::clone(&marks));
    let again = Rc::clone(&marks);
    let count = Rc::clone(&runs);
    drive(
        app,
        vec![
            step(move |cx| {
                let window = window(cx, 0);
                window.tree.clear_dirty();
                let root = window.tree.root();
                before.set((revision(window, root), window.tree.epoch()));
                by.set(5);
            }),
            step(move |cx| {
                assert_eq!(count.get(), 2);
                let window = window(cx, 0);
                let root = window.tree.root();
                assert_eq!((revision(window, root), window.tree.epoch()), after.get());
                assert!(!window.tree.is_dirty());
                press(window, "Add");
                assert_eq!(total.get(), 5);
                by.set(99);
                bad.set(true);
            }),
            step(move |cx| {
                let window = window(cx, 0);
                assert!(discarded(&window.take_errors(), "under one parent"));
                let root = window.tree.root();
                assert_eq!(revision(window, root), again.get().0);
                press(window, "Add");
                assert_eq!(total.get(), 10);
            }),
        ],
    );
    assert_eq!(runs.get(), 3);
}

// 4
#[test]
fn a_discarded_run_keeps_the_previous_reads_and_starts_nothing() {
    let app = Application::new();
    let mode = app.state(0);
    let a = app.state(0);
    let b = app.state(0);
    let runs = Count::default();
    let seen = Rc::clone(&runs);
    let made: Rc<RefCell<Vec<State<u8>>>> = Rc::default();
    let tasks: Rc<RefCell<Vec<Task>>> = Rc::default();
    let polls = Count::default();
    let older: Rc<RefCell<Option<Task>>> = Rc::default();
    let scope = app.scope();
    // The browser has no blocking work.
    #[cfg(not(target_arch = "wasm32"))]
    let started = Arc::new(AtomicBool::new(false));
    #[cfg(not(target_arch = "wasm32"))]
    let in_view = Arc::clone(&started);
    let (states, spawned, polled, old) = (
        Rc::clone(&made),
        Rc::clone(&tasks),
        Rc::clone(&polls),
        Rc::clone(&older),
    );
    let app = app.window(Window::new().view(move |cx| {
        bump(&seen);
        let mode = mode.get();
        if mode == 0 {
            return View::new().child(Text::new(format!("a {}", a.get())));
        }
        let b = b.get();
        let mut view = View::new().child(Text::new(format!("b {b}")));
        if mode == 1 {
            assert_eq!(a.try_set(7), Err(StateError::ViewRun));
            let polled = Rc::clone(&polled);
            let task = cx.spawn(async move { bump(&polled) });
            assert_eq!(task.result(), Some(Err(TaskError::ViewRun)));
            spawned.borrow_mut().push(task);
            #[cfg(not(target_arch = "wasm32"))]
            {
                let started = Arc::clone(&in_view);
                drop(mikui_core::state::spawn_blocking(move |_| {
                    started.store(true, Ordering::SeqCst)
                }));
            }
            old.borrow().as_ref().expect("spawned").cancel();
            let states = Rc::clone(&states);
            view = view
                .child(cx.component("new", move |cx| {
                    states.borrow_mut().push(cx.state(|| 1));
                    Text::new("made")
                }))
                .child(twins(cx));
        }
        view
    }));
    let (count, states) = (Rc::clone(&runs), Rc::clone(&made));
    let again = Rc::clone(&runs);
    let (kept, applied, later) = (Rc::clone(&older), Rc::clone(&runs), Rc::clone(&runs));
    drive(
        app,
        vec![
            step(move |_| {
                *kept.borrow_mut() = Some(scope.spawn(std::future::pending()));
                mode.set(1);
            }),
            step(move |cx| {
                assert_eq!(count.get(), 2);
                let window = window(cx, 0);
                assert_eq!(texts(window), ["a 0"]);
                let errors = window.take_errors();
                assert!(discarded(&errors, "under one parent"), "{errors:?}");
                let refused = |error: &&ViewError| matches!(error, ViewError::Refused { .. });
                let calls = if cfg!(target_arch = "wasm32") { 2 } else { 3 };
                assert_eq!(errors.iter().filter(refused).count(), calls);
                assert_eq!(states.borrow()[0].try_get(), Err(StateError::Closed));
                b.set(1);
            }),
            step(move |_| {
                assert_eq!(again.get(), 2, "B was only read by the discarded run");
                a.set(1);
            }),
            step(move |cx| {
                assert_eq!(applied.get(), 3, "A is still read");
                assert_eq!(texts(window(cx, 0)), ["a 0"]);
                mode.set(2);
            }),
            step(move |cx| {
                assert_eq!(texts(window(cx, 0)), ["b 1"]);
                a.set(2);
            }),
            step(move |_| {
                assert_eq!(later.get(), 4, "A is not read any more");
                b.set(2);
            }),
            step(|cx| assert_eq!(texts(window(cx, 0)), ["b 2"])),
        ],
    );
    assert_eq!(polls.get(), 0);
    // The refused closure was dropped, and with it the only other handle: no
    // thread holds it.
    #[cfg(not(target_arch = "wasm32"))]
    {
        assert!(!started.load(Ordering::SeqCst));
        assert_eq!(Arc::strong_count(&started), 1);
    }
    assert_eq!(runs.get(), 5);
    let older = older.borrow();
    let older = older.as_ref().expect("spawned");
    assert_eq!(
        older.result(),
        Some(Err(TaskError::Closed)),
        "not cancelled"
    );
}

#[test]
fn a_run_cannot_close_an_owner() {
    let app = Application::new();
    let mode = app.state(0);
    let own = Rc::new(Cell::new(None::<(Cx, State<i32>)>));
    let made = Rc::clone(&own);
    let app = app.window(Window::new().view(move |cx| {
        let mode = mode.get();
        let count = cx.state(|| 5);
        made.set(Some((cx, count)));
        let view = View::new().child(Text::new(format!("{mode}: {}", count.get())));
        match mode {
            1 => {
                cx.scope().close();
                view.child(twins(cx))
            }
            2 => {
                assert!(cx.scope().run(|| panic!("inside")).is_err());
                view.child(twins(cx))
            }
            // This run is applied.
            3 => {
                cx.scope().close();
                view
            }
            _ => view,
        }
    }));
    let task: Rc<RefCell<Option<Task>>> = Rc::default();
    let spawned = Rc::clone(&task);
    let first = Rc::clone(&own);
    let check = move |cx: &mut EventContext<'_>, shown: &str, thrown_away: bool| {
        let window = window(cx, 0);
        let errors = window.take_errors();
        let refused = |error: &&ViewError| matches!(error, ViewError::Refused { .. });
        assert_eq!(errors.iter().filter(refused).count(), 1, "{errors:?}");
        assert_eq!(discarded(&errors, "under one parent"), thrown_away);
        assert_eq!(texts(window), [shown]);
        let (view, count) = own.get().expect("run");
        assert!(!view.scope().is_closed());
        assert_eq!(count.try_get(), Ok(5));
        assert!(!task.borrow().as_ref().expect("spawned").is_finished());
    };
    let (closed, panicked, applied) = (check.clone(), check.clone(), check);
    drive(
        app,
        vec![
            step(move |_| {
                let (view, _) = first.get().expect("run");
                *spawned.borrow_mut() = Some(view.spawn(std::future::pending()));
                mode.set(1);
            }),
            step(move |cx| {
                closed(cx, "0: 5", true);
                mode.set(2);
            }),
            step(move |cx| {
                panicked(cx, "0: 5", true);
                mode.set(3);
            }),
            step(move |cx| {
                applied(cx, "3: 5", false);
                mode.set(4);
            }),
            step(|cx| assert_eq!(texts(window(cx, 0)), ["4: 5"])),
        ],
    );
}

/// Closes an owner, if it has one, when it is dropped.
struct Closes(Option<Cx>);

impl Drop for Closes {
    fn drop(&mut self) {
        if let Some(cx) = self.0 {
            cx.scope().close();
        }
    }
}

#[test]
fn a_destructor_that_closes_an_owner_during_a_run_ends_nothing_else() {
    let app = Application::new().register::<Breaks>();
    let bad = app.state(false);
    let app = app.window(Window::new().view(move |cx| {
        let bad = bad.get();
        View::new()
            .child(Text::new(format!("bad {bad}")))
            .child(cx.component("outer", move |inner| {
                let guard = Closes(bad.then_some(cx));
                let row = inner.component("row", move |_| {
                    let _ = &guard;
                    Text::new("row")
                });
                View::new().child(row).child(Breaks(bad))
            }))
    }));
    drive(
        app,
        vec![
            step(move |_| bad.set(true)),
            step(move |cx| {
                let window = window(cx, 0);
                assert!(panicked(&window.take_errors(), "component \"outer\""));
                assert_eq!(texts(window), ["bad true"]);
                bad.set(false);
            }),
            step(|cx| assert_eq!(texts(window(cx, 0)), ["bad false", "row"])),
        ],
    );
}

/// Panics while it is lowered, when told to.
struct Breaks(bool);

impl Component for Breaks {}

impl LowerToTree for Breaks {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        assert!(!self.0, "broken");
        tree.push_view(parent, "")
    }
}

const VIEWPORT: Bounds = Bounds {
    x: 0.,
    y: 0.,
    width: 800.,
    height: 600.,
};

// 5
#[test]
fn a_run_beside_a_text_field_and_an_open_menu_keeps_their_state() {
    let app = Application::new();
    let count = app.state(0);
    let app = app.window(Window::new().view(move |_| {
        View::new()
            .child(Text::new(format!("count {}", count.get())))
            .child(TextField::new("start").on_change(|_| {}))
            .child(DropdownMenu::new(Button::new("Open")).entries([MenuEntry::new("Copy")]))
            .child(ScrollArea::new().child(Text::new("row")))
    }));
    #[derive(Debug, PartialEq)]
    struct Held {
        nodes: Vec<NodeId>,
        field: (String, usize, Option<usize>),
        focused: Option<NodeId>,
        hovered: Option<NodeId>,
        scrolled: Option<f32>,
        menus: usize,
    }
    fn held(window: &RunningWindow) -> Held {
        let find = |wanted: fn(&NodeKind) -> bool| {
            nodes(window)
                .into_iter()
                .find(|&id| wanted(&window.tree.get(id).unwrap().kind))
                .expect("a node")
        };
        let field = find(|kind| matches!(kind, NodeKind::TextField(_)));
        let area = find(|kind| matches!(kind, NodeKind::ScrollArea(_)));
        let NodeKind::TextField(props) = &window.tree.get(field).unwrap().kind else {
            unreachable!()
        };
        Held {
            nodes: nodes(window),
            field: (props.value.clone(), props.caret, props.anchor),
            focused: window.tree.focused_text_field(),
            hovered: window.interaction.hovered(&window.tree),
            scrolled: window.interaction.scroll_offset(&window.tree, area),
            menus: overlay::layers(&window.tree, VIEWPORT).len(),
        }
    }
    let before: Rc<RefCell<Option<Held>>> = Rc::default();
    let after = Rc::clone(&before);
    drive(
        app,
        vec![
            step(move |cx| {
                let window = window(cx, 0);
                let (trigger, _) = nodes(window)
                    .into_iter()
                    .find_map(|id| match &window.tree.get(id).unwrap().kind {
                        NodeKind::Button(button) if button.label == "Open" => Some((id, ())),
                        _ => None,
                    })
                    .expect("trigger");
                overlay::route(&mut window.tree, trigger, Input::Activate, VIEWPORT);
                for id in nodes(window) {
                    match window.tree.get(id).unwrap().kind {
                        NodeKind::TextField(_) => {
                            window.tree.focus_text_field(id);
                            window.tree.begin_text_composition(id);
                            window.tree.edit_text_field(id, "Grace", 4, Some(1));
                        }
                        NodeKind::ScrollArea(_) => {
                            window.interaction.scroll_offsets.insert(id, 40.0);
                        }
                        _ => {}
                    }
                }
                window.interaction.hovered_node = Some(trigger);
                let held = held(window);
                assert_eq!(held.menus, 1);
                assert_eq!(held.hovered, Some(trigger));
                assert!(held.focused.is_some());
                // A composing field reports nothing until it ends.
                assert!(window.tree.take_action_report().is_none());
                *before.borrow_mut() = Some(held);
                count.set(1);
            }),
            step(move |cx| {
                let window = window(cx, 0);
                assert!(texts(window).contains(&"count 1".to_string()));
                assert_eq!(Some(held(window)), after.borrow_mut().take());
                assert!(window.tree.take_action_report().is_none());
                let field = nodes(window)
                    .into_iter()
                    .find(|&id| matches!(window.tree.get(id).unwrap().kind, NodeKind::TextField(_)))
                    .expect("the field");
                window.tree.end_text_composition(field);
                assert!(window.tree.take_action_report().is_some(), "composing");
            }),
        ],
    );
}

// 6
#[test]
fn a_change_runs_its_readers_alone_and_changes_only_what_differs() {
    let app = Application::new();
    let a = app.state(0);
    let b = app.state(0);
    let owner = app.scope().child();
    let lent = owner.state(5);
    let runs: [Count; 4] = Default::default();
    let [main, first, second, third] = runs.clone();
    let app = app.window(Window::new().view(move |cx| {
        bump(&main);
        let (first, second, third) = (first.clone(), second.clone(), third.clone());
        View::new()
            .child(cx.component(1, move |_| {
                bump(&first);
                View::new()
                    .child(Text::new("first"))
                    .child(Text::new(format!("a {}", a.get())))
            }))
            .child(cx.component(2, move |_| {
                bump(&second);
                Text::new(format!("b {}", b.get()))
            }))
            .child(cx.component(3, move |_| {
                bump(&third);
                Text::new(match lent.try_get() {
                    Ok(value) => value.to_string(),
                    Err(error) => error.to_string(),
                })
            }))
    }));
    let counts = {
        let runs = runs.clone();
        move || runs.each_ref().map(|count| count.get())
    };
    let (first_counts, second_counts) = (counts.clone(), counts.clone());
    let marks: Rc<RefCell<HashMap<NodeId, u64>>> = Rc::default();
    let before = Rc::clone(&marks);
    drive(
        app,
        vec![
            step(move |cx| {
                let window = window(cx, 0);
                for id in nodes(window) {
                    before.borrow_mut().insert(id, revision(window, id));
                }
                a.set(1);
                a.set(2);
                a.update(|a| *a += 1);
            }),
            step(move |cx| {
                assert_eq!(first_counts(), [1, 2, 1, 1]);
                let window = window(cx, 0);
                assert_eq!(texts(window), ["first", "a 3", "b 0", "5"]);
                for label in ["first", "b 0", "5"] {
                    let id = text_node(window, label);
                    assert_eq!(revision(window, id), marks.borrow()[&id], "{label}");
                }
                let id = text_node(window, "a 3");
                assert_ne!(revision(window, id), marks.borrow()[&id]);
                owner.close();
            }),
            step(move |cx| {
                assert_eq!(second_counts(), [1, 2, 1, 2]);
                let shown = texts(window(cx, 0));
                assert_eq!(shown[3], StateError::Closed.to_string());
            }),
        ],
    );
}

#[derive(Clone, Default)]
struct Rows {
    runs: Rc<RefCell<HashMap<String, usize>>>,
    states: Rc<RefCell<HashMap<String, State<u32>>>>,
    tasks: Rc<RefCell<Vec<Task>>>,
    dropped: Count,
}

fn list(cx: Cx, name: &'static str, ids: State<Vec<u32>>, rows: &Rows) -> View {
    let components = ids.get().into_iter().map(|id| {
        let rows = rows.clone();
        cx.component(id, move |cx| {
            let row = format!("{name}{id}");
            *rows.runs.borrow_mut().entry(row.clone()).or_default() += 1;
            let presses = cx.state(|| 0);
            rows.states.borrow_mut().insert(row.clone(), presses);
            let (tasks, dropped) = (Rc::clone(&rows.tasks), Rc::clone(&rows.dropped));
            View::new()
                .child(Text::new(format!("{row}:{}", presses.get())))
                .child(
                    Button::new(format!("add {row}"))
                        .on_press(move || presses.update(|presses| *presses += 1)),
                )
                .child(Button::new(format!("work {row}")).on_press(move || {
                    let held = Token(Rc::clone(&dropped));
                    tasks.borrow_mut().push(cx.spawn(async move {
                        let _held = held;
                        std::future::pending::<()>().await
                    }));
                }))
        })
    });
    column(components)
}

// 7
#[test]
fn rows_keep_their_state_by_key() {
    let app = Application::new();
    let a = app.state(vec![1, 2, 3]);
    let b = app.state(vec![1, 2]);
    let rows = Rows::default();
    let main = Count::default();
    let (seen, kept) = (Rc::clone(&main), rows.clone());
    let app = app.window(Window::new().view(move |cx| {
        bump(&seen);
        View::new()
            .child(list(cx, "a", a, &kept))
            .child(list(cx, "b", b, &kept))
    }));
    let focused: Rc<Cell<Option<NodeId>>> = Rc::default();
    let (set_focus, sorted_focus) = (Rc::clone(&focused), Rc::clone(&focused));
    let (own, removed, fresh, equal) = (rows.clone(), rows.clone(), rows.clone(), rows.clone());
    let (count, before) = (Rc::clone(&main), Rc::new(RefCell::new(HashMap::new())));
    let after = Rc::clone(&before);
    drive(
        app,
        vec![
            step(move |cx| {
                *before.borrow_mut() = own.runs.borrow().clone();
                let window = window(cx, 0);
                press(window, "add a2");
                press(window, "work a2");
                let (node, _) = button(window, "add a2");
                window.interaction.focused_node = Some(node);
                set_focus.set(Some(node));
            }),
            step(move |cx| {
                assert_eq!(count.get(), 1, "a row's own state runs only that row");
                for (row, runs) in removed.runs.borrow().iter() {
                    let more = usize::from(row == "a2");
                    assert_eq!(*runs, after.borrow()[row] + more, "{row}");
                }
                assert!(texts(window(cx, 0)).contains(&"a2:1".to_string()));
                a.set(vec![3, 1, 2]);
            }),
            step(move |cx| {
                let window = window(cx, 0);
                assert_eq!(
                    texts(window),
                    ["a3:0", "a1:0", "a2:1", "b1:0", "b2:0"],
                    "state follows the key, and the lists do not mix"
                );
                assert_eq!(window.interaction.focused(&window.tree), sorted_focus.get());
                assert_eq!(button(window, "add a2").0, sorted_focus.get().unwrap());
                assert!(!fresh.tasks.borrow()[0].is_finished());
                a.set(vec![3, 1]);
            }),
            step(move |_| {
                assert_eq!(equal.dropped.get(), 1);
                assert_eq!(
                    equal.tasks.borrow()[0].result(),
                    Some(Err(TaskError::Closed))
                );
                assert_eq!(
                    equal.states.borrow()["a2"].try_get(),
                    Err(StateError::Closed)
                );
                assert_eq!(equal.states.borrow()["b2"].try_get(), Ok(0));
                a.set(vec![3, 2, 1]);
            }),
            step(move |cx| {
                let window = window(cx, 0);
                assert_eq!(texts(window), ["a3:0", "a2:0", "a1:0", "b1:0", "b2:0"]);
                press(window, "add a3");
                b.set(vec![1, 1]);
            }),
            step(move |cx| {
                let window = window(cx, 0);
                assert!(discarded(&window.take_errors(), "under one parent have 1"));
                assert_eq!(texts(window), ["a3:0", "a2:0", "a1:0", "b1:0", "b2:0"]);
            }),
            step(move |cx| {
                let window = window(cx, 0);
                // The discarded run holds up the row's own run for one wake.
                assert_eq!(texts(window), ["a3:1", "a2:0", "a1:0", "b1:0", "b2:0"]);
                b.set(vec![2, 1]);
            }),
            step(|cx| {
                assert_eq!(
                    texts(window(cx, 0)),
                    ["a3:1", "a2:0", "a1:0", "b2:0", "b1:0"]
                );
            }),
        ],
    );
}

#[test]
fn a_row_whose_root_becomes_another_kind_keeps_its_place() {
    let app = Application::new();
    let ids = app.state(vec![1, 2, 3]);
    let main = Count::default();
    let seen = Rc::clone(&main);
    let states: Rc<RefCell<HashMap<u32, State<u32>>>> = Rc::default();
    let kept = Rc::clone(&states);
    let app = app
        .window(Window::new().view(move |cx| {
            bump(&seen);
            column(ids.get().into_iter().map(|id| {
                let kept = Rc::clone(&kept);
                cx.component(id, move |cx| {
                    let own = cx.state(|| 0);
                    kept.borrow_mut().insert(id, own);
                    let label = format!("{id}:{}", own.get());
                    Shape(match own.get() {
                        0 => Box::new(Text::new(label)),
                        _ => Box::new(Button::new(label).on_press(|| {})),
                    })
                })
            }))
        }))
        .register::<Shape>();
    let shown = |window: &RunningWindow| -> Vec<String> {
        let found = nodes(window).into_iter();
        found
            .filter_map(|id| match &window.tree.get(id).unwrap().kind {
                NodeKind::Text(text) => Some(format!("text {}", text.content)),
                NodeKind::Button(button) => Some(format!("button {}", button.label)),
                _ => None,
            })
            .collect()
    };
    let replaced: Rc<Cell<Option<NodeId>>> = Rc::default();
    let sorted = Rc::clone(&replaced);
    drive(
        app,
        vec![
            step(move |_| states.borrow()[&2].set(4)),
            step(move |cx| {
                assert_eq!(main.get(), 1, "the row ran alone");
                let window = window(cx, 0);
                assert_eq!(shown(window), ["text 1:0", "button 2:4", "text 3:0"]);
                replaced.set(Some(button(window, "2:4").0));
                ids.set(vec![3, 1, 2]);
            }),
            step(move |cx| {
                let window = window(cx, 0);
                assert_eq!(window.take_errors(), []);
                assert_eq!(shown(window), ["text 3:0", "text 1:0", "button 2:4"]);
                assert_eq!(Some(button(window, "2:4").0), sorted.get());
            }),
        ],
    );
}

/// Lowers whatever it holds, as its own output.
struct Shape(Box<dyn Component>);

impl Component for Shape {}

impl LowerToTree for Shape {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        registry.lower(self.0.as_mut(), tree, parent)
    }
}

#[test]
fn a_row_that_cannot_run_alone_is_run_by_an_ancestor() {
    let app = Application::new();
    let count = app.state(0);
    let order = app.state(vec![1, 2]);
    let main = Count::default();
    let seen = Rc::clone(&main);
    let app = app.window(Window::new().view(move |cx| {
        bump(&seen);
        let slides = order.get().into_iter().map(|id| {
            cx.component(id, move |cx| {
                let own = cx.state(|| id * 10);
                Button::new(format!("{id}:{}:{}", own.get(), count.get()))
                    .on_press(move || own.update(|own| *own += 1))
            })
        });
        View::new()
            .child(Card::new().child(cx.component("in card", move |_| {
                Text::new(format!("card {}", count.get()))
            })))
            .child(slides.fold(
                Carousel::new(Button::new("<"), Button::new(">")),
                Carousel::slide,
            ))
    }));
    let (one, two) = (Rc::clone(&main), Rc::clone(&main));
    drive(
        app,
        vec![
            step(move |_| count.set(1)),
            step(move |cx| {
                assert_eq!(one.get(), 2);
                let window = window(cx, 0);
                assert_eq!(texts(window), ["card 1"]);
                press(window, "2:20:1");
            }),
            step(move |cx| {
                assert_eq!(two.get(), 3);
                button(window(cx, 0), "2:21:1");
                order.set(vec![2, 1]);
            }),
            step(|cx| {
                let window = window(cx, 0);
                assert!(window.take_errors().is_empty());
                button(window, "2:21:1");
                button(window, "1:10:1");
            }),
        ],
    );
}

// 8
#[test]
fn ten_thousand_runs_grow_nothing_and_drop_each_handler_once() {
    const RUNS: usize = 10_000;
    let app = Application::new();
    let count = app.state(0);
    let dropped = Count::default();
    let drops = Rc::clone(&dropped);
    let app = app.window(Window::new().view(move |cx| {
        let _ = count.get();
        let button = |drops: &Count| {
            let token = Token(Rc::clone(drops));
            Button::new("Go").on_press(move || {
                let _ = &token;
            })
        };
        let inner = Rc::clone(&drops);
        View::new()
            .child(button(&drops))
            .child(cx.component(1, move |_| button(&inner)))
    }));
    let size: Rc<Cell<(usize, u32)>> = Rc::default();
    let measure = |window: &mut RunningWindow| {
        let root = window.tree.root();
        let probe = window.tree.push_view(root, "").expect("a view");
        window.tree.remove_node(probe);
        (window.tree.actions().len(), probe.index())
    };
    let (first, last) = (Rc::clone(&size), Rc::clone(&size));
    let mut steps = vec![step(move |_| count.set(1))];
    steps.push(step(move |cx| {
        first.set(measure(window(cx, 0)));
        count.set(2);
    }));
    steps.extend((2..RUNS).map(|run| step(move |_| count.set(run))));
    let seen = Rc::clone(&dropped);
    steps.push(step(move |cx| {
        assert_eq!(measure(window(cx, 0)), last.get());
        assert_eq!(seen.get(), 2 * RUNS);
    }));
    drive(app, steps);
    assert_eq!(dropped.get(), 2 * RUNS + 2);
}

// 9
#[test]
fn windows_run_and_close_on_their_own() {
    let app = Application::new();
    let a = app.state(0);
    let shared = app.state(0);
    let runs: [Count; 2] = Default::default();
    let [first, second] = runs.clone();
    let scope = Rc::new(Cell::new(None));
    let own: Rc<Cell<Option<State<u8>>>> = Rc::default();
    let (kept_scope, kept_own) = (Rc::clone(&scope), Rc::clone(&own));
    let app = app
        .window(Window::new().view(move |_| {
            bump(&first);
            Text::new(format!("{} {}", a.get(), shared.get()))
        }))
        .window(Window::new().view(move |cx| {
            bump(&second);
            kept_scope.set(Some(cx.scope()));
            kept_own.set(Some(cx.state(|| 0)));
            Text::new(format!("second {}", shared.get()))
        }));
    let mut platform = TestPlatform::new();
    platform.push_event(PlatformEvent::CloseRequested(WindowId::new(2)));
    let task: Rc<RefCell<Option<Task>>> = Rc::default();
    let spawned = Rc::clone(&task);
    let counts = runs.clone();
    // The close request is delivered before the views that are due.
    let mut steps = vec![step(move |cx| {
        assert_eq!(cx.shared.window_ids().len(), 1);
        assert_eq!(own.get().unwrap().try_get(), Err(StateError::Closed));
        assert!(scope.get().unwrap().is_closed());
        let task = spawned.borrow();
        assert_eq!(
            task.as_ref().unwrap().result(),
            Some(Err(TaskError::Closed))
        );
        a.set(1);
    })];
    steps.push(step(move |cx| {
        assert_eq!(counts.each_ref().map(|count| count.get()), [3, 1]);
        assert_eq!(texts(window(cx, 0)), ["1 1"]);
    }));
    let total = Count::default();
    let taken = Rc::clone(&total);
    let mut steps = steps.into_iter();
    app.run_on(&mut platform, move |mut cx| {
        match cx.event {
            PlatformEvent::Started => {}
            PlatformEvent::CloseRequested(window) => {
                let window = cx.windows.get_mut(*window).expect("open");
                shared.set(1);
                *task.borrow_mut() = Some(window.scope().spawn(std::future::pending()));
                return;
            }
            PlatformEvent::Timer(_) => {
                steps.next().expect("a step")(&mut cx);
                bump(&taken);
                if taken.get() == 2 {
                    return;
                }
            }
            _ => return,
        }
        cx.platform.set_timer(Duration::ZERO, TimerToken::new(1));
    })
    .expect("run");
    assert_eq!(total.get(), 2);
}

// 10
#[test]
fn a_panic_ends_the_component_it_happens_in() {
    let app = Application::new();
    let boom = app.state(false);
    let title = app.state("title");
    let other = app.state(false);
    let runs = Count::default();
    let child: Rc<Cell<Option<State<u8>>>> = Rc::default();
    let (seen, kept) = (Rc::clone(&runs), Rc::clone(&child));
    let app = app
        .window(Window::new().view(move |cx| {
            bump(&seen);
            let kept = Rc::clone(&kept);
            View::new()
                .child(Text::new(title.get()))
                .child(cx.component("fragile", move |cx| {
                    kept.set(Some(cx.state(|| 0)));
                    View::new()
                        .child(Text::new("fragile"))
                        .child(Button::new("half built").on_press(|| {}))
                        .child(cx.component("deep", move |_| {
                            assert!(!boom.get(), "boom in the run");
                            Text::new("deep")
                        }))
                        .child(cx.component("own", move |_| {
                            Button::new("explode").on_press(|| panic!("boom in a handler"))
                        }))
                }))
                .child(Text::new("sibling"))
        }))
        .window(Window::new().view(move |_| {
            assert!(!other.get(), "boom in the main view");
            Text::new("other")
        }));
    let (count, state) = (Rc::clone(&runs), Rc::clone(&child));
    drive(
        app,
        vec![
            // A component that runs alone.
            step(move |_| boom.set(true)),
            step(move |cx| {
                assert_eq!(count.get(), 1);
                let window = window(cx, 0);
                assert!(panicked(&window.take_errors(), "boom in the run"));
                assert_eq!(texts(window), ["title", "fragile", "sibling"]);
                assert!(state.get().unwrap().try_get().is_ok());
                // Its parent runs, and it panics inside that run.
                title.set("again");
            }),
            step(move |cx| {
                let window = window(cx, 0);
                assert!(panicked(&window.take_errors(), "component \"deep\""));
                assert_eq!(texts(window), ["again", "fragile", "sibling"]);
                press(window, "explode");
                assert!(panicked(&window.take_errors(), "boom in a handler"));
                assert_eq!(texts(window), ["again", "fragile", "sibling"]);
                assert_eq!(
                    nodes(window)
                        .iter()
                        .filter(|&&id| {
                            matches!(&window.tree.get(id).unwrap().kind,
                        NodeKind::Button(button) if button.label == "explode")
                        })
                        .count(),
                    0
                );
                press(window, "half built");
                other.set(true);
            }),
            step(move |cx| {
                assert_eq!(cx.shared.window_ids().len(), 2);
                let second = window(cx, 1);
                assert!(panicked(&second.take_errors(), "the main view"));
                assert_eq!(nodes(second).len(), 1);
                assert!(window(cx, 0).take_errors().is_empty());
                boom.set(false);
                title.set("last");
            }),
            step(|cx| {
                assert_eq!(texts(window(cx, 0)), ["last", "fragile", "deep", "sibling"]);
            }),
        ],
    );
}

#[test]
fn a_component_that_panics_in_its_parents_run_leaves_nothing_behind() {
    let app = Application::new();
    let boom = app.state(false);
    let kept: Rc<Cell<Option<State<u8>>>> = Rc::default();
    let state = Rc::clone(&kept);
    let app = app.window(Window::new().view(move |cx| {
        let kept = Rc::clone(&kept);
        let boom = boom.get();
        View::new()
            .child(cx.component(1, move |cx| {
                kept.set(Some(cx.state(|| 0)));
                let view = View::new().child(Button::new("made before").on_press(|| {}));
                if boom {
                    let _ = view.child(cx.component(2, |_| -> Text { panic!("boom") }));
                    panic!("boom after building");
                }
                view
            }))
            .child(Text::new(format!("{boom}")))
    }));
    let actions = Count::default();
    let before = Rc::clone(&actions);
    drive(
        app,
        vec![
            step(move |cx| {
                before.set(window(cx, 0).tree.actions().len());
                boom.set(true);
            }),
            step(move |cx| {
                let window = window(cx, 0);
                assert!(panicked(&window.take_errors(), "boom after building"));
                assert_eq!(texts(window), ["true"]);
                assert_eq!(window.tree.actions().len(), actions.get());
                assert_eq!(state.get().unwrap().try_get(), Err(StateError::Closed));
            }),
        ],
    );
}

/// Writes a state when it is dropped, once.
struct WritesOnDrop(State<u32>, Rc<Cell<bool>>);

impl Drop for WritesOnDrop {
    fn drop(&mut self) {
        if self.1.take() {
            self.0.update(|written| *written += 1);
        }
    }
}

// 10
#[test]
fn a_destructor_may_write_a_state_while_a_run_drops_what_it_replaced() {
    let app = Application::new();
    let count = app.state(0);
    let written = app.state(0);
    let armed: Rc<Cell<bool>> = Rc::default();
    let arm = Rc::clone(&armed);
    let app = app.window(Window::new().view(move |_| {
        let held = WritesOnDrop(written, Rc::clone(&armed));
        View::new()
            .child(Text::new(format!("{} {}", count.get(), written.get())))
            .child(Button::new("Go").on_press(move || {
                let _ = &held;
            }))
    }));
    drive(
        app,
        vec![
            step(move |_| {
                arm.set(true);
                count.set(1);
            }),
            // The write during the pass is served by a later wake.
            step(|_| {}),
            step(|cx| {
                let window = window(cx, 0);
                assert!(window.take_errors().is_empty());
                assert_eq!(texts(window), ["1 1"]);
            }),
        ],
    );
}

/// A component whose builder writes a state when the run drops it.
struct WritingText(#[allow(dead_code)] WritesOnDrop);

impl Component for WritingText {}

impl LowerToTree for WritingText {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        registry.lower(&mut Text::new("writer"), tree, parent)
    }
}

#[test]
fn writes_from_before_the_loop_and_from_a_remote_run_the_view() {
    let app = Application::new().register::<WritingText>();
    let written = app.state(0);
    let sent = app.state(0);
    let remote = sent.remote();
    let armed = Rc::new(Cell::new(true));
    let app = app.window(Window::new().view(move |_| {
        View::new()
            .child(Text::new(format!("{} {}", written.get(), sent.get())))
            .child(WritingText(WritesOnDrop(written, Rc::clone(&armed))))
    }));
    drive(
        app,
        vec![
            // The builder of the first run was dropped before the loop ran.
            step(move |cx| {
                assert_eq!(texts(window(cx, 0)), ["1 0", "writer"]);
                remote.set(2).expect("open");
            }),
            step(|cx| assert_eq!(texts(window(cx, 0)), ["1 2", "writer"])),
        ],
    );
}

// 11
#[test]
fn applications_never_see_each_others_places() {
    let run_alone = |value: &'static str| {
        let app = Application::new();
        // Its states are made as its own code.
        let count = app.scope().run(|| app.state(0)).unwrap();
        let app = app.window(Window::new().view(move |cx| {
            View::new().child(cx.component("x", move |cx| {
                let own = cx.state(|| value);
                Text::new(format!("{} {}", own.get(), count.get()))
            }))
        }));
        (app, count)
    };
    for value in ["first", "second"] {
        let (app, count) = run_alone(value);
        drive(
            app,
            vec![
                step(move |_| count.set(1)),
                step(move |cx| assert_eq!(texts(window(cx, 0)), [format!("{value} 1")])),
            ],
        );
    }
    let (outer, count) = run_alone("outer");
    drive(
        outer,
        vec![
            step(move |_| {
                let (inner, inner_count) = run_alone("inner");
                drive(
                    inner,
                    vec![
                        step(move |_| {
                            assert_eq!(count.try_set(9), Err(StateError::OtherApplication));
                            inner_count.set(2);
                        }),
                        step(|cx| assert_eq!(texts(window(cx, 0)), ["inner 2"])),
                    ],
                );
                count.set(1);
            }),
            step(|cx| assert_eq!(texts(window(cx, 0)), ["outer 1"])),
        ],
    );
}

fn refused(app: Application) -> String {
    app.run_on(&mut TestPlatform::new(), |_| {})
        .expect_err("refused")
        .to_string()
}

#[test]
fn what_a_window_or_its_first_run_cannot_take_is_an_error() {
    let both = Window::new()
        .child(Text::new("child"))
        .view(|_| Text::new("view"));
    assert!(refused(Application::new().window(both)).contains("children or a view"));

    let single = Application::new().window(Window::new().view(|_| Text::new("view")));
    let error = single.into_single_window().err().expect("refused");
    assert!(error.to_string().contains("run_on"), "{error}");

    let twice = Window::new().view(twins);
    assert!(refused(Application::new().window(twice)).contains("under one parent"));

    let nested = Window::new().view(|cx| {
        View::new().child(cx.component(1, |cx| cx.component(2, |_| Text::new("inner"))))
    });
    assert!(refused(Application::new().window(nested)).contains("put a `View` around it"));
}

#[test]
fn state_calls_that_change_and_calls_outside_a_run_are_errors() {
    let app = Application::new();
    let more = app.state(false);
    let parent: Rc<Cell<bool>> = Rc::default();
    let borrowed = Rc::clone(&parent);
    let app = app.window(Window::new().view(move |cx| {
        let borrowed = Rc::clone(&borrowed);
        View::new()
            .child(cx.component("row", move |_| {
                if more.get() {
                    let _ = cx.state(|| 0);
                }
                Text::new("row")
            }))
            .child(cx.component(2, move |cx| {
                let more = more.get();
                if more {
                    let _ = cx.state(|| 0);
                    borrowed.set(true);
                }
                Text::new(format!("{more}"))
            }))
            .child(Button::new("outside").on_press(move || {
                let _ = cx.state(|| 0);
            }))
    }));
    drive(
        app,
        vec![
            step(move |_| more.set(true)),
            step(move |cx| {
                let window = window(cx, 0);
                let errors = window.take_errors();
                // The parent's `Cx` in a child ends the child.
                assert!(panicked(&errors, "component \"row\""), "{errors:?}");
                assert!(panicked(&errors, "no run of this `Cx`"), "{errors:?}");
                assert!(discarded(&errors, "component 2"), "{errors:?}");
                assert!(discarded(&errors, "must not depend"), "{errors:?}");
                press(window, "outside");
                assert!(panicked(&window.take_errors(), "the main view"));
                assert_eq!(nodes(window).len(), 1);
            }),
        ],
    );
    assert!(parent.get());
}

/// Panics when it is dropped.
struct Bomb(Count);

impl Drop for Bomb {
    fn drop(&mut self) {
        bump(&self.0);
        if !std::thread::panicking() {
            panic!("boom in a destructor");
        }
    }
}

/// Has no lowering, which is an error of the run that meets it.
struct Unknown;

impl Component for Unknown {}

/// The spare tree of a refused run holds application values, whose destructors
/// must not reach the loop.
#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn a_refused_run_drops_its_spare_tree_without_passing_on_a_panic() {
    let app = Application::new();
    let mode = app.state(0);
    let dropped = Count::default();
    let drops = Rc::clone(&dropped);
    let app = app.window(Window::new().view(move |cx| {
        let mode = mode.get();
        let mut view = View::new().child(Text::new(format!("{mode}")));
        if mode == 1 || mode == 2 {
            let drops = Rc::clone(&drops);
            view = view.child(cx.component("bomb", move |_| {
                let bomb = Bomb(Rc::clone(&drops));
                Button::new("bomb").on_press(move || {
                    let _ = &bomb;
                })
            }));
        }
        match mode {
            1 => view.child(twins(cx)),
            2 => view.child(Unknown),
            _ => view,
        }
    }));
    let (first, second) = (Rc::clone(&dropped), Rc::clone(&dropped));
    drive(
        app,
        vec![
            step(move |_| mode.set(1)),
            step(move |cx| {
                assert_eq!(first.get(), 1);
                let window = window(cx, 0);
                assert!(discarded(&window.take_errors(), "under one parent"));
                mode.set(2);
            }),
            step(move |cx| {
                assert_eq!(second.get(), 2);
                let window = window(cx, 0);
                assert!(discarded(&window.take_errors(), "unregistered"));
                mode.set(3);
            }),
            step(|cx| assert_eq!(texts(window(cx, 0)), ["3"])),
        ],
    );
}

/// Notes the direction it is lowered under, as a component that mirrors its
/// keys or its drawing reads it.
struct Probe(String, Rc<RefCell<Vec<Direction>>>);

impl Component for Probe {}

impl LowerToTree for Probe {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        self.1.borrow_mut().push(tree.direction(parent));
        registry.lower(&mut Text::new(self.0.clone()), tree, parent)
    }
}

#[test]
fn a_part_under_a_direction_provider_runs_alone_in_the_same_direction() {
    let app = Application::new();
    let direction = app.state(Direction::Rtl);
    let count = app.state(0);
    let main = Count::default();
    let seen = Rc::clone(&main);
    let probed: Rc<RefCell<Vec<Direction>>> = Rc::default();
    let probes = Rc::clone(&probed);
    let app = app
        .window(Window::new().view(move |cx| {
            bump(&seen);
            let probes = Rc::clone(&probes);
            DirectionProvider::new().direction(direction.get()).child(
                cx.component("part", move |_| {
                    Probe(count.get().to_string(), Rc::clone(&probes))
                }),
            )
        }))
        .register::<Probe>();
    let (one, two, three) = (Rc::clone(&main), Rc::clone(&main), Rc::clone(&main));
    drive(
        app,
        vec![
            step(move |_| count.set(1)),
            step(move |cx| {
                assert_eq!(one.get(), 1, "the part ran alone");
                let window = window(cx, 0);
                assert_eq!(texts(window), ["1"]);
                direction.set(Direction::Ltr);
            }),
            step(move |_| {
                assert_eq!(two.get(), 2);
                count.set(2);
            }),
            step(move |cx| {
                assert_eq!(three.get(), 2, "the part ran alone");
                let window = window(cx, 0);
                let node = text_node(window, "2");
                assert_eq!(window.tree.direction(node), Direction::Ltr);
            }),
        ],
    );
    use Direction::{Ltr, Rtl};
    assert_eq!(*probed.borrow(), [Rtl, Rtl, Ltr, Ltr]);
}

#[test]
fn a_run_that_makes_a_button_valid_takes_the_attribute_off() {
    let app = Application::new();
    let bad = app.state(true);
    let app = app.window(Window::new().view(move |_| {
        let button = Button::new("Save").invalid(bad.get());
        View::new().child(button)
    }));
    let says = |window: &mut RunningWindow| {
        let id = nodes(window)
            .into_iter()
            .find(|&id| matches!(window.tree.get(id).expect("live").kind, NodeKind::Button(_)))
            .expect("the button");
        let attributes = window.tree.presentation::<ElementAttributes>(id);
        attributes.is_some_and(|all| all.0.iter().any(|(name, _)| *name == "aria-invalid"))
    };
    let check = move |cx: &mut EventContext<'_>, want: bool, then: Option<bool>| {
        assert_eq!(says(window(cx, 0)), want);
        if let Some(then) = then {
            bad.set(then);
        }
    };
    drive(
        app,
        vec![
            step(move |cx| check(cx, true, Some(false))),
            step(move |cx| check(cx, false, Some(true))),
            step(move |cx| check(cx, true, None)),
        ],
    );
}
