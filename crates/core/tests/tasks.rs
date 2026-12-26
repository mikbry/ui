//! Tasks on the interface thread (ADR 0026).

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use mikui_core::application::{Application, Window};
use mikui_core::geometry::Rect;
use mikui_core::platform::{
    ApplicationState, ClipboardCompletion, CursorKind, Menu, MenuItemId, Platform, PlatformError,
    PlatformEvent, ShareRequest, TestPlatform, TimerToken, WakeHandle, WakeSource, WindowId,
    WindowOptions,
};
use mikui_core::state::{Engine, Scope, State, StateError, Task, TaskError};

#[derive(Default)]
struct GateState {
    open: bool,
    polls: usize,
    drops: usize,
    waker: Option<Waker>,
}

/// A future that ends when the test opens it.
#[derive(Clone, Default)]
struct Gate(Rc<RefCell<GateState>>);

struct Waiting(Gate);

impl Gate {
    /// The future of a task that waits here and counts its polls and drops.
    fn wait(&self) -> Waiting {
        Waiting(self.clone())
    }

    fn wake(&self) {
        let waker = self.0.borrow().waker.clone();
        waker.expect("polled").wake();
    }

    fn open(&self) {
        self.0.borrow_mut().open = true;
        self.wake();
    }

    fn polls(&self) -> usize {
        self.0.borrow().polls
    }

    fn drops(&self) -> usize {
        self.0.borrow().drops
    }
}

impl Future for Waiting {
    type Output = ();

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<()> {
        let mut state = self.0 .0.borrow_mut();
        state.polls += 1;
        state.waker = Some(context.waker().clone());
        if state.open {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        self.0 .0.borrow_mut().drops += 1;
    }
}

/// A future that runs a closure on each poll.
struct Each<F>(F);

impl<F: FnMut(&mut Context<'_>) -> Poll<()> + Unpin> Future for Each<F> {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<()> {
        (self.0)(context)
    }
}

fn each<F: FnMut(&mut Context<'_>) -> Poll<()> + Unpin>(run: F) -> Each<F> {
    Each(run)
}

/// Wakes itself on every poll and never ends.
fn spin(mut run: impl FnMut() + Unpin + 'static) -> impl Future<Output = ()> {
    each(move |context| {
        run();
        context.waker().wake_by_ref();
        Poll::Pending
    })
}

/// Runs a closure when dropped.
struct OnDrop(Option<Box<dyn FnOnce()>>);

impl OnDrop {
    fn new(run: impl FnOnce() + 'static) -> Self {
        Self(Some(Box::new(run)))
    }
}

impl Drop for OnDrop {
    fn drop(&mut self) {
        if let Some(run) = self.0.take() {
            run();
        }
    }
}

/// Adds one to `writes` after each wake at the gate, then waits again.
fn writer(gate: &Gate, writes: State<u32>) -> impl Future<Output = ()> {
    let mut wait = gate.wait();
    let mut woken = false;
    each(move |context| {
        if std::mem::replace(&mut woken, true) {
            writes.update(|writes| *writes += 1);
        }
        Pin::new(&mut wait).poll(context)
    })
}

/// An engine, and the source that records its wakes.
fn engine() -> (Engine, WakeSource) {
    let engine = Engine::new();
    let source = WakeSource::new(|| {});
    engine.attach(source.handle());
    (engine, source)
}

#[test]
fn work_waits_for_the_loop_and_attaching_wakes_it() {
    let engine = Engine::new();
    let gate = Gate::default();
    engine.scope().spawn(gate.wait());
    assert_eq!(gate.polls(), 0, "spawning does not poll");

    let source = WakeSource::new(|| {});
    engine.attach(source.handle());
    assert!(source.take());
    engine.turn();
    assert_eq!(gate.polls(), 1);
    assert!(!source.take(), "nothing is left");

    let idle = WakeSource::new(|| {});
    engine.attach(idle.handle());
    assert!(!idle.take());
    engine.scope().spawn(gate.wait());
    assert!(idle.take(), "spawning wakes the loop");
}

#[test]
fn a_task_woken_many_times_is_polled_once_and_one_woken_in_its_poll_waits() {
    let (engine, source) = engine();
    let gate = Gate::default();
    engine.scope().spawn(gate.wait());
    engine.turn();
    for _ in 0..10 {
        gate.wake();
    }
    engine.turn();
    assert_eq!(gate.polls(), 2);
    engine.turn();
    assert_eq!(gate.polls(), 2);

    let polls = Rc::new(Cell::new(0));
    let count = Rc::clone(&polls);
    engine
        .scope()
        .spawn(spin(move || count.set(count.get() + 1)));
    source.take();
    engine.turn();
    assert_eq!(polls.get(), 1);
    assert!(source.take(), "it asks for another turn");
    engine.turn();
    assert_eq!(polls.get(), 2);
}

#[test]
fn one_turn_does_a_limited_amount_of_work_and_asks_for_the_rest() {
    let (engine, source) = engine();
    let done = Rc::new(Cell::new(0));
    for _ in 0..1000 {
        let done = Rc::clone(&done);
        engine
            .scope()
            .spawn(async move { done.set(done.get() + 1) });
    }
    source.take();
    engine.turn();
    let first = done.get();
    assert!(first > 0 && first < 1000, "{first}");
    assert!(source.take(), "it asks for the rest");
    for _ in 0..1000 {
        engine.turn();
    }
    assert_eq!(done.get(), 1000);
}

#[test]
fn a_waker_wakes_the_loop_from_another_thread() {
    let engine = Engine::new();
    let (signal, signalled) = mpsc::channel();
    let source = WakeSource::new(move || {
        let _ = signal.send(());
    });
    engine.attach(source.handle());
    let (waker, wakers) = mpsc::channel::<Waker>();
    let ready = Arc::new(AtomicBool::new(false));
    let seen = Arc::clone(&ready);
    let task = engine.scope().spawn(each(move |context| {
        if seen.load(Ordering::SeqCst) {
            return Poll::Ready(());
        }
        waker.send(context.waker().clone()).expect("listening");
        Poll::Pending
    }));
    signalled.try_recv().expect("spawned");
    source.take();
    engine.turn();

    let other = std::thread::spawn(move || {
        let waker = wakers.recv().expect("polled");
        ready.store(true, Ordering::SeqCst);
        waker.wake();
    });
    signalled
        .recv_timeout(Duration::from_secs(30))
        .expect("woken");
    assert!(source.take());
    engine.turn();
    other.join().expect("woke");
    assert_eq!(task.result(), Some(Ok(())));
}

type Step = Box<dyn FnOnce(&mut Scripted, &mut ApplicationState)>;

/// The test platform, with a loop that does the given steps in their order.
/// The test platform's own loop delivers queued events before any wake.
struct Scripted {
    inner: TestPlatform,
    steps: Vec<Step>,
}

fn deliver(event: PlatformEvent) -> Step {
    Box::new(move |platform, app| {
        let _ = app.deliver(platform, event);
    })
}

fn check(run: impl FnOnce() + 'static) -> Step {
    Box::new(move |_, _| run())
}

impl Platform for Scripted {
    fn create_window(&mut self, options: &WindowOptions) -> Result<WindowId, PlatformError> {
        self.inner.create_window(options)
    }

    fn close_window(&mut self, id: WindowId) {
        self.inner.close_window(id);
    }

    fn run(&mut self, mut app: ApplicationState) -> Result<(), PlatformError> {
        for step in std::mem::take(&mut self.steps) {
            step(self, &mut app);
        }
        Ok(())
    }

    fn wake_handle(&self) -> WakeHandle {
        self.inner.wake_handle()
    }

    fn clipboard_read(&mut self, done: Box<dyn FnOnce(Result<String, PlatformError>)>) {
        self.inner.clipboard_read(done);
    }

    fn clipboard_write(&mut self, text: &str, done: Box<dyn FnOnce(Result<(), PlatformError>)>) {
        self.inner.clipboard_write(text, done);
    }

    fn set_ime_area(&mut self, id: WindowId, caret: Rect, enabled: bool) {
        self.inner.set_ime_area(id, caret, enabled);
    }

    fn set_cursor(&mut self, id: WindowId, cursor: CursorKind) {
        self.inner.set_cursor(id, cursor);
    }

    fn set_timer(&mut self, delay: Duration, token: TimerToken) {
        self.inner.set_timer(delay, token);
    }

    fn set_menu(&mut self, id: Option<WindowId>, menu: &Menu) {
        self.inner.set_menu(id, menu);
    }

    fn share(&mut self, request: &ShareRequest) -> Result<(), PlatformError> {
        self.inner.share(request)
    }
}

#[test]
fn a_task_ends_with_its_window_or_application_and_writes_no_more() {
    let first = WindowId::new(1);
    let app = Application::new()
        .window(Window::new())
        .window(Window::new());
    let writes = app.state(0);
    let (of_app, of_window) = (Gate::default(), Gate::default());
    let app_task = app.spawn(writer(&of_app, writes));
    let window_task: Rc<RefCell<Option<Task>>> = Rc::default();

    let (app_gate, window_gate) = (of_app.clone(), of_window.clone());
    let (again_app, again_window) = (of_app.clone(), of_window.clone());
    let kept = Rc::clone(&window_task);
    let mut platform = Scripted {
        inner: TestPlatform::new(),
        steps: vec![
            deliver(PlatformEvent::Started),
            deliver(PlatformEvent::Wake),
            deliver(PlatformEvent::CloseRequested(first)),
            check(move || {
                assert_eq!((window_gate.polls(), window_gate.drops()), (1, 1));
                let result = kept.borrow().as_ref().and_then(Task::result);
                assert_eq!(result, Some(Err(TaskError::Closed)));
                app_gate.wake();
                window_gate.wake();
            }),
            deliver(PlatformEvent::Wake),
            check(move || {
                assert_eq!((again_app.polls(), again_app.drops()), (2, 0));
                assert_eq!(again_window.polls(), 1);
                assert_eq!(writes.get(), 1, "only the application's task wrote");
            }),
        ],
    };

    let (spawned, gate) = (Rc::clone(&window_task), of_window.clone());
    app.run_on(&mut platform, move |mut context| {
        if *context.event == PlatformEvent::Started {
            let scope = context.windows.get_mut(first).expect("open").scope();
            *spawned.borrow_mut() = Some(scope.spawn(writer(&gate, writes)));
        }
    })
    .expect("run");

    // The loop is over, and the application with it.
    assert_eq!(app_task.result(), Some(Err(TaskError::Closed)));
    of_app.wake();
    assert_eq!((of_app.polls(), of_app.drops()), (2, 1));
}

#[test]
fn a_task_ends_with_its_component() {
    let (engine, source) = engine();
    let writes = engine.scope().state(0);
    let gate = Gate::default();
    let component = engine.scope().child().child();
    let task = component.spawn(writer(&gate, writes));
    engine.turn();
    component.close();
    source.take();
    gate.wake();
    engine.turn();

    assert_eq!((gate.polls(), gate.drops(), writes.get()), (1, 1, 0));
    assert_eq!(task.result(), Some(Err(TaskError::Closed)));
}

#[test]
fn a_closed_owners_task_is_never_polled_or_delivered_again() {
    let (engine, source) = engine();
    let writes = engine.scope().state(0);
    let gate = Gate::default();
    let owner = engine.scope().child();
    let task = owner.spawn(writer(&gate, writes));
    engine.turn();
    gate.wake();
    owner.close();
    source.take();
    engine.turn();
    gate.open();

    assert!(!source.take(), "a waker used after the end does nothing");
    assert_eq!((gate.polls(), gate.drops(), writes.get()), (1, 1, 0));
    assert_eq!(task.result(), Some(Err(TaskError::Closed)));
}

#[test]
fn a_cancelled_task_stops_and_keeps_its_first_outcome() {
    let (engine, source) = engine();
    let writes = engine.scope().state(0);
    let gate = Gate::default();
    let task = engine.scope().spawn(writer(&gate, writes));
    engine.turn();
    assert!(!task.is_finished());
    gate.wake();
    task.cancel();
    source.take();
    engine.turn();
    gate.open();

    assert!(!source.take());
    assert_eq!((gate.polls(), gate.drops(), writes.get()), (1, 1, 0));
    engine.close();
    assert_eq!(task.result(), Some(Err(TaskError::Cancelled)));
}

#[test]
fn a_task_that_ends_itself_goes_on_until_it_yields_and_delivers_nothing() {
    type Stop = fn(Scope, &Task);
    let stops: [(Stop, TaskError); 3] = [
        (|_, task| task.cancel(), TaskError::Cancelled),
        (|owner, _| owner.close(), TaskError::Closed),
        (
            |owner, _| drop(owner.spawn_named("it", std::future::pending())),
            TaskError::Replaced,
        ),
    ];
    for (stop, error) in stops {
        for ready in [false, true] {
            let (engine, _source) = engine();
            let owner = engine.scope().child();
            let slot: Rc<RefCell<Option<Task>>> = Rc::default();
            let gate = Gate::default();
            let after = Rc::new(Cell::new(false));
            let (own, mut wait, ran) = (Rc::clone(&slot), gate.wait(), Rc::clone(&after));
            let task = owner.spawn_named(
                "it",
                each(move |context| {
                    let _ = Pin::new(&mut wait).poll(context);
                    stop(owner, own.borrow().as_ref().expect("kept"));
                    ran.set(true);
                    context.waker().wake_by_ref();
                    if ready {
                        Poll::Ready(())
                    } else {
                        Poll::Pending
                    }
                }),
            );
            *slot.borrow_mut() = Some(task);

            engine.turn();
            engine.turn();

            assert!(after.get());
            assert_eq!((gate.polls(), gate.drops()), (1, 1), "{error:?} {ready}");
            let task = slot.borrow();
            let result = task.as_ref().and_then(Task::result);
            assert_eq!(result, Some(Err(error.clone())), "{ready}");
        }
    }
}

#[test]
fn a_newer_task_of_the_same_name_and_owner_replaces_the_running_one() {
    let (engine, _source) = engine();
    let gates = [Gate::default(), Gate::default(), Gate::default()];
    let (first, second) = (engine.scope().child(), engine.scope().child());
    let writes = engine.scope().state(0);
    let old = first.spawn_named("save", writer(&gates[0], writes));
    let elsewhere = second.spawn_named("save", gates[1].wait());
    engine.turn();
    gates[0].wake();
    let new = first.spawn_named(String::from("save"), gates[2].wait());

    assert_eq!(old.result(), Some(Err(TaskError::Replaced)));
    assert_eq!(gates[0].drops(), 1);
    assert_eq!(elsewhere.result(), None);
    assert_eq!(new.result(), None);
    engine.turn();
    assert_eq!((gates[0].polls(), writes.get()), (1, 0));
    gates[1].open();
    gates[2].open();
    engine.turn();
    assert_eq!(elsewhere.result(), Some(Ok(())));
    assert_eq!(new.result(), Some(Ok(())));
}

#[test]
fn another_applications_code_may_still_stop_work() {
    let (engine, _source) = engine();
    let other = Engine::new();
    let owner = engine.scope().child();
    let task = engine.scope().spawn(std::future::pending());

    other
        .scope()
        .run(|| {
            task.cancel();
            owner.close();
        })
        .expect("no panic");

    assert_eq!(task.result(), Some(Err(TaskError::Cancelled)));
    assert!(owner.is_closed());
}

#[test]
fn an_ignored_task_runs_to_its_end() {
    let (engine, _source) = engine();
    let gate = Gate::default();
    drop(engine.scope().spawn(gate.wait()));
    engine.turn();
    gate.open();
    engine.turn();
    assert_eq!((gate.polls(), gate.drops()), (2, 1));
}

#[test]
fn spawning_on_a_closed_owner_drops_the_future_unpolled() {
    let (engine, source) = engine();
    let owner = engine.scope().child();
    owner.close();
    let gate = Gate::default();

    let task = owner.spawn(gate.wait());
    let named = owner.spawn_named("save", gate.wait());

    assert_eq!(task.result(), Some(Err(TaskError::Closed)));
    assert_eq!(named.result(), Some(Err(TaskError::Closed)));
    assert_eq!((gate.polls(), gate.drops()), (0, 2));
    assert!(!source.take());
    task.cancel();
    assert_eq!(task.result(), Some(Err(TaskError::Closed)));
}

#[test]
fn a_panic_ends_only_its_task() {
    let (engine, _source) = engine();
    let gate = Gate::default();
    let writes = engine.scope().state(0);
    let in_poll = engine.scope().spawn(async { panic!("in the poll") });
    let guard = OnDrop::new(|| panic!("in the drop"));
    let in_drop = engine.scope().spawn(async move {
        let _guard = guard;
    });
    let guard = OnDrop::new(|| panic!("in the drop of a cancelled task"));
    let cancelled = engine.scope().spawn(async move {
        let _guard = guard;
        std::future::pending::<()>().await;
    });
    let other = engine.scope().spawn(writer(&gate, writes));

    engine.turn();
    cancelled.cancel();
    gate.open();
    engine.turn();

    let panicked = |text: &str| Some(Err(TaskError::Panicked(text.into())));
    assert_eq!(in_poll.result(), panicked("in the poll"));
    assert_eq!(in_drop.result(), panicked("in the drop"));
    assert_eq!(cancelled.result(), Some(Err(TaskError::Cancelled)));
    assert_eq!(other.result(), Some(Ok(())));
    assert_eq!(writes.get(), 1);
}

#[test]
fn a_task_that_always_wakes_itself_starves_nothing() {
    // A loop that never ends must fail, not hang.
    within_a_deadline(|| {
        let mut platform = TestPlatform::new();
        platform.set_clipboard_completion(ClipboardCompletion::Deferred);
        platform.push_event(PlatformEvent::Menu(MenuItemId::new(1)));
        let app = Application::new().window(Window::new());
        let spinning = app.spawn(spin(|| {}));
        let seen: Rc<RefCell<Vec<&str>>> = Rc::default();

        let served = Rc::clone(&seen);
        let mut wakes = 0;
        app.run_on(&mut platform, move |context| {
            let mut served_now = served.borrow_mut();
            match context.event {
                PlatformEvent::Menu(_) => served_now.push("input"),
                PlatformEvent::Timer(_) => served_now.push("timer"),
                PlatformEvent::Wake => {
                    wakes += 1;
                    if wakes == 1 {
                        context
                            .platform
                            .set_timer(Duration::from_millis(1), TimerToken::new(1));
                        let done = Rc::clone(&served);
                        context
                            .platform
                            .clipboard_read(Box::new(move |_| done.borrow_mut().push("clipboard")));
                    }
                    // Stop the task when all are served, or give up.
                    if served_now.len() == 3 || wakes == 100 {
                        assert_eq!(served_now.len(), 3, "starved: {served_now:?}");
                        spinning.cancel();
                    }
                }
                _ => {}
            }
        })
        .expect("run");

        let mut seen = seen.borrow().clone();
        seen.sort_unstable();
        assert_eq!(seen, ["clipboard", "input", "timer"]);
    });
}

#[test]
fn input_between_two_wakes_is_served_while_a_task_keeps_waking_itself() {
    let app = Application::new().window(Window::new());
    let polls = Rc::new(Cell::new(0));
    let count = Rc::clone(&polls);
    let spinning = app.spawn(spin(move || count.set(count.get() + 1)));
    let mut platform = Scripted {
        inner: TestPlatform::new(),
        steps: vec![
            deliver(PlatformEvent::Started),
            deliver(PlatformEvent::Wake),
            deliver(PlatformEvent::Menu(MenuItemId::new(1))),
            deliver(PlatformEvent::Wake),
        ],
    };
    let served = Rc::new(Cell::new(None));
    let (at, seen) = (Rc::clone(&served), Rc::clone(&polls));

    app.run_on(&mut platform, move |context| {
        if matches!(context.event, PlatformEvent::Menu(_)) {
            at.set(Some((seen.get(), spinning.is_finished())));
        }
    })
    .expect("run");

    assert_eq!(served.get(), Some((1, false)));
    assert_eq!(polls.get(), 2);
}

/// Fails, instead of hanging, when `test` does not return.
fn within_a_deadline(test: impl FnOnce() + Send + 'static) {
    let (done, finished) = mpsc::channel();
    let thread = std::thread::spawn(move || {
        test();
        done.send(()).expect("the test waits");
    });
    let waited = finished.recv_timeout(Duration::from_secs(60));
    assert_ne!(waited, Err(mpsc::RecvTimeoutError::Timeout), "hung");
    thread.join().expect("the test passed");
}

#[test]
fn destructors_may_use_states_tasks_and_owners() {
    within_a_deadline(|| {
        let app = Application::new().window(Window::new());
        let count = app.state(0);
        let root = app.scope();
        let ran: Rc<Cell<u32>> = Rc::default();
        let spawned: Rc<RefCell<Vec<Task>>> = Rc::default();

        // Changes a state, spawns, cancels and closes, all from a destructor.
        let busy = {
            let (ran, spawned) = (Rc::clone(&ran), Rc::clone(&spawned));
            move || {
                let (ran, spawned) = (Rc::clone(&ran), Rc::clone(&spawned));
                OnDrop::new(move || {
                    count.update(|count| *count += 1);
                    count.set(count.get());
                    let task = root.spawn_named("from a drop", std::future::pending());
                    root.spawn(std::future::pending()).cancel();
                    let child = root.child();
                    child.state(0);
                    child.close();
                    spawned.borrow_mut().push(task);
                    ran.set(ran.get() + 1);
                })
            }
        };
        let held = |guard: OnDrop| async move {
            let _guard = guard;
            std::future::pending::<()>().await;
        };

        let value = app.state(Some(busy()));
        value.set(None);
        app.spawn(held(busy())).cancel();
        app.spawn_named("same", held(busy()));
        app.spawn_named("same", std::future::pending());
        let owner = root.child();
        owner.state(busy());
        owner.spawn(held(busy()));
        owner.close();
        assert_eq!(ran.get(), 5);
        assert_eq!(count.get(), 5);

        app.run_on(&mut TestPlatform::new(), move |mut context| {
            if *context.event == PlatformEvent::Started {
                let id = context.shared.window_ids()[0];
                let window = context.windows.get_mut(id).expect("open").scope();
                window.state(busy());
                window.spawn(held(busy()));
            }
        })
        .expect("run");

        assert_eq!(ran.get(), 7);
        assert_eq!(count.try_get(), Err(StateError::Closed));
        assert!(spawned.borrow().iter().all(|task| task.result().is_some()));
    });
}

#[test]
fn destructors_that_use_a_closing_application_do_not_hang() {
    within_a_deadline(|| {
        let app = Application::new();
        let count = app.state(0);
        let root = app.scope();
        let ran: Rc<Cell<u32>> = Rc::default();
        let guard = || {
            let ran = Rc::clone(&ran);
            OnDrop::new(move || {
                assert_eq!(count.try_set(1), Err(StateError::Closed));
                let task = root.spawn(std::future::pending());
                assert_eq!(task.result(), Some(Err(TaskError::Closed)));
                task.cancel();
                root.child().close();
                root.close();
                ran.set(ran.get() + 1);
            })
        };
        app.state(guard());
        let held = guard();
        app.spawn(async move {
            let _held = held;
        });

        drop(app);

        assert_eq!(ran.get(), 2);
    });
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_task_awaits_what_a_tokio_runtime_does_on_its_own_thread() {
    let (runtime, started) = mpsc::channel();
    let (quit, run_until) = tokio::sync::oneshot::channel::<()>();
    let thread = std::thread::spawn(move || {
        let tokio = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("a runtime");
        runtime.send(tokio.handle().clone()).expect("listening");
        let _ = tokio.block_on(run_until);
    });
    let tokio = started.recv().expect("started");

    let engine = Engine::new();
    let (signal, signalled) = mpsc::channel();
    let source = WakeSource::new(move || {
        let _ = signal.send(());
    });
    engine.attach(source.handle());
    let answer = engine.scope().state(0);
    let task = engine.scope().spawn(async move {
        let slept = tokio.spawn(async {
            tokio::time::sleep(Duration::from_millis(1)).await;
            42
        });
        answer.set(slept.await.expect("ran"));
    });
    while !task.is_finished() {
        signalled
            .recv_timeout(Duration::from_secs(60))
            .expect("woken");
        while source.take() {
            engine.turn();
        }
    }

    assert_eq!(task.result(), Some(Ok(())));
    assert_eq!(answer.get(), 42);
    drop(quit);
    thread.join().expect("stopped");
}

/// The names in every dependency table of a manifest but the dev ones.
fn dependencies(manifest: &str) -> Vec<&str> {
    let mut names = Vec::new();
    let mut listing = false;
    for line in manifest.lines().map(str::trim) {
        if let Some(header) = line.strip_prefix('[') {
            let header = header.trim_end_matches(']');
            let counted = !header.contains("dev-dependencies");
            listing = counted && header.ends_with("dependencies");
            // The `[dependencies.name]` form.
            if let Some((table, name)) = header.rsplit_once('.') {
                if counted && table.ends_with("dependencies") {
                    names.push(name);
                }
            }
        } else if listing && !line.starts_with('#') {
            if let Some((name, _)) = line.split_once('=') {
                names.push(name.trim());
            }
        }
    }
    names.sort_unstable();
    names
}

#[test]
fn mikui_core_depends_on_nothing_else_and_on_no_runtime() {
    let manifest = include_str!("../Cargo.toml");
    assert_eq!(
        dependencies(manifest),
        [
            "image-webp",
            "mikui-runtime",
            "mikui-style",
            "mikui-text",
            "mikui-vector",
            "png",
            "serde",
            "serde_json",
            "thiserror",
            "unicode-segmentation",
            "wasm-bindgen",
        ]
    );
    let other = "[dev-dependencies]\na = 1\n[build-dependencies]\nb = 1\n\
                 [dependencies.c]\nversion = 1\n[target.'x'.dependencies]\nd = 1\n";
    assert_eq!(dependencies(other), ["b", "c", "d"]);
}
