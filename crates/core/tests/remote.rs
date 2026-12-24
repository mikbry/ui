#![cfg(not(target_arch = "wasm32"))]
//! Changes from other threads and work on them (ADR 0026).

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};
use std::time::Duration;

use mikui_core::application::{Application, Window};
use mikui_core::platform::{PlatformEvent, TestPlatform, WakeSource};
use mikui_core::state::{
    spawn_blocking, BlockingError, Engine, Limits, Remote, State, StateError, TaskError,
};

const DEADLINE: Duration = Duration::from_secs(60);

/// An engine with a loop of its own, which turns once for each wake.
struct Host {
    engine: Engine,
    source: WakeSource,
    signalled: mpsc::Receiver<()>,
}

impl Host {
    fn new() -> Self {
        Self::with_limits(Limits::default())
    }

    fn with_limits(limits: Limits) -> Self {
        let engine = Engine::with_limits(limits);
        let (signal, signalled) = mpsc::channel();
        let source = WakeSource::new(move || {
            let _ = signal.send(());
        });
        engine.attach(source.handle());
        Self {
            engine,
            source,
            signalled,
        }
    }

    fn state<T: 'static>(&self, value: T) -> State<T> {
        self.engine.scope().state(value)
    }

    /// Turn while wakes are waiting.
    fn settle(&self) {
        while self.source.take() {
            self.engine.turn();
        }
    }

    /// Wait for wakes from other threads until `done`.
    fn run_until(&self, done: impl Fn() -> bool) {
        while !done() {
            self.signalled.recv_timeout(DEADLINE).expect("woken");
            self.settle();
        }
    }
}

fn limits(per_sender: usize, total: usize) -> Limits {
    let mut limits = Limits::default();
    limits.per_sender = per_sender;
    limits.total = total;
    limits
}

/// Runs a closure when dropped, on whichever thread that is.
struct OnDrop(Option<Box<dyn FnOnce() + Send>>);

impl OnDrop {
    fn new(run: impl FnOnce() + Send + 'static) -> Self {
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

/// Fails, instead of hanging, when `test` does not return.
fn within_a_deadline(test: impl FnOnce() + Send + 'static) {
    let (done, finished) = mpsc::channel();
    let thread = std::thread::spawn(move || {
        test();
        done.send(()).expect("the test waits");
    });
    let waited = finished.recv_timeout(DEADLINE);
    assert_ne!(waited, Err(mpsc::RecvTimeoutError::Timeout), "hung");
    thread.join().expect("the test passed");
}

fn append(remote: &Remote<Vec<&'static str>>, item: &'static str) -> Result<(), StateError> {
    remote.update(move |items| items.push(item))
}

#[test]
fn a_remote_can_be_sent_and_shared_whatever_the_type_is() {
    fn needs<T: Send + Sync + Clone>() {}
    needs::<Remote<Rc<Cell<u8>>>>();
}

#[test]
fn set_and_update_of_one_sender_keep_their_order() {
    /// Notes its number when a later value takes its place.
    struct Value(u32, Arc<Mutex<Vec<u32>>>);
    impl Drop for Value {
        fn drop(&mut self) {
            self.1.lock().expect("log").push(self.0);
        }
    }
    let host = Host::new();
    let replaced = Arc::new(Mutex::new(Vec::new()));
    let state = host.state(Value(0, Arc::clone(&replaced)));
    let remote = state.remote();

    remote.set(Value(1, Arc::clone(&replaced))).expect("sent");
    remote.update(|value| value.0 += 1).expect("sent");
    remote.set(Value(10, Arc::clone(&replaced))).expect("sent");
    host.settle();

    // The update saw the 1 set before it, and made it 2.
    assert_eq!(*replaced.lock().expect("log"), [0, 2]);
    assert_eq!(state.read(|value| value.0), 10);
}

#[test]
fn only_values_that_wait_right_after_one_another_are_merged() {
    let host = Host::new();
    let state = host.state(0);
    let remote = state.remote();
    let clone = remote.clone();

    remote.set(1).expect("sent");
    remote.set(2).expect("sent");
    // A clone is another sender, with its own place.
    clone.set(3).expect("sent");
    remote.set(4).expect("sent");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    clone
        .update(move |value| log.lock().expect("log").push(*value))
        .expect("sent");
    host.settle();

    // The sender's 4, then the clone's 3 and the update that followed it.
    assert_eq!(*seen.lock().expect("log"), [3]);
    assert_eq!(state.get(), 3);
}

#[test]
fn senders_take_turns_and_each_keeps_its_order() {
    let host = Host::new();
    let state = host.state(Vec::new());
    let (first, second) = (state.remote(), state.remote());
    for item in ["a1", "a2", "a3"] {
        append(&first, item).expect("sent");
    }
    for item in ["b1", "b2"] {
        append(&second, item).expect("sent");
    }
    host.settle();
    assert_eq!(state.get(), ["a1", "b1", "a2", "b2", "a3"]);
}

#[test]
fn senders_on_their_own_threads_each_keep_their_order() {
    let host = Host::new();
    let state = host.state(Vec::new());
    let threads: Vec<_> = (0..4)
        .map(|sender| {
            let remote = state.remote();
            std::thread::spawn(move || {
                for number in 0..100 {
                    remote
                        .update(move |seen| seen.push((sender, number)))
                        .expect("sent");
                }
            })
        })
        .collect();
    host.run_until(|| state.read(|seen| seen.len()) == 400);
    for thread in threads {
        thread.join().expect("sent");
    }
    for sender in 0..4 {
        let numbers: Vec<u32> = state.read(|seen| {
            let of_sender = seen.iter().filter(|(from, _)| *from == sender);
            of_sender.map(|(_, number)| *number).collect()
        });
        assert_eq!(numbers, (0..100).collect::<Vec<_>>());
    }
}

#[test]
fn one_turn_applies_a_limited_number_and_a_fast_sender_holds_up_nobody() {
    let host = Host::new();
    let state = host.state(Vec::new());
    let (fast, slow) = (state.remote(), state.remote());
    for _ in 0..1000 {
        append(&fast, "fast").expect("sent");
    }
    append(&slow, "slow").expect("sent");

    assert!(host.source.take());
    host.engine.turn();

    let applied = state.read(Vec::len);
    assert!(applied > 1 && applied < 1001, "{applied}");
    assert!(state.read(|seen| seen[1] == "slow"));
    assert!(host.source.take(), "it asks for the rest");
    host.engine.turn();
    host.settle();
    assert_eq!(state.read(Vec::len), 1001);
}

#[test]
fn a_change_that_sends_another_one_does_not_keep_the_turn_going() {
    fn again(remote: Remote<u32>) {
        let next = remote.clone();
        let _ = remote.update(move |count| {
            *count += 1;
            again(next);
        });
    }
    within_a_deadline(|| {
        let host = Host::new();
        let count = host.state(0);
        again(count.remote());
        host.source.take();
        host.engine.turn();
        assert!(count.get() > 0);
        assert!(host.source.take(), "it asks for the rest");
    });
}

#[test]
fn a_sender_is_full_at_its_own_limit_and_at_the_applications() {
    let host = Host::with_limits(limits(2, 3));
    let state = host.state(Vec::new());
    let (first, second) = (state.remote(), state.remote());

    append(&first, "1").expect("room");
    append(&first, "2").expect("room");
    assert_eq!(append(&first, "own limit"), Err(StateError::Full));
    append(&second, "3").expect("room");
    assert_eq!(
        append(&second, "application's limit"),
        Err(StateError::Full)
    );
    host.settle();
    assert_eq!(state.get(), ["1", "3", "2"], "nothing of the refused calls");

    // Applying made room again.
    append(&first, "4").expect("room");
    append(&second, "5").expect("room");
}

#[test]
fn an_application_takes_other_limits() {
    let app = Application::with_limits(limits(1, 1));
    let remote = app.state(0).remote();
    remote.update(|_| ()).expect("room");
    assert_eq!(remote.update(|_| ()), Err(StateError::Full));
}

#[test]
fn a_waiting_value_moves_into_the_queue_only_when_both_changes_fit() {
    for limits in [limits(2, 100), limits(100, 2)] {
        let host = Host::with_limits(limits);
        let state = host.state(vec!["start"]);
        let remote = state.remote();
        append(&remote, "lost").expect("room");
        remote.set(vec!["set"]).expect("a value always has room");
        let refused = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&refused);
        let guard = OnDrop::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        });

        let result = remote.update(move |items| {
            let _guard = &guard;
            items.push("refused");
        });

        assert_eq!(result, Err(StateError::Full));
        assert_eq!(refused.load(Ordering::SeqCst), 1, "the closure is dropped");
        host.settle();
        assert_eq!(state.get(), ["set"]);
    }
    // One free place is not enough for the value and the update, two are.
    let host = Host::with_limits(limits(2, 2));
    let state = host.state(Vec::new());
    let remote = state.remote();
    remote.set(vec!["set"]).expect("sent");
    append(&remote, "after").expect("room for both");
    assert_eq!(append(&remote, "no room"), Err(StateError::Full));
    host.settle();
    assert_eq!(state.get(), ["set", "after"]);
}

#[test]
fn a_sender_that_only_sets_is_never_full() {
    let host = Host::with_limits(limits(1, 1));
    let state = host.state(0);
    let ordered = state.remote();
    ordered.update(|_| ()).expect("room");
    assert_eq!(ordered.update(|_| ()), Err(StateError::Full));

    let sets = state.remote();
    for value in 1..=100 {
        sets.set(value).expect("never full");
    }
    ordered
        .set(0)
        .expect("never full, also behind a full queue");
    state.remote().set(7).expect("another sender");
    host.settle();
    // The first sender's value waits behind its update, so it comes last.
    assert_eq!(state.get(), 0);
}

#[test]
fn latest_values_keep_memory_flat_when_nothing_turns() {
    #[derive(Default)]
    struct Count {
        live: AtomicUsize,
        most: AtomicUsize,
    }
    struct Value(u32, Arc<Count>);
    impl Value {
        fn new(number: u32, count: &Arc<Count>) -> Self {
            let live = count.live.fetch_add(1, Ordering::SeqCst) + 1;
            count.most.fetch_max(live, Ordering::SeqCst);
            Self(number, Arc::clone(count))
        }
    }
    impl Drop for Value {
        fn drop(&mut self) {
            self.1.live.fetch_sub(1, Ordering::SeqCst);
        }
    }
    let host = Host::new();
    let count = Arc::<Count>::default();
    let state = host.state(Value::new(0, &count));
    let remote = state.remote();
    let of_thread = Arc::clone(&count);
    std::thread::spawn(move || {
        for number in 1..=100_000 {
            remote.set(Value::new(number, &of_thread)).expect("sent");
        }
    })
    .join()
    .expect("sent");

    // The state's value, the waiting one and the one being sent.
    assert!(count.most.load(Ordering::SeqCst) <= 3);
    assert_eq!(count.live.load(Ordering::SeqCst), 2);
    host.settle();
    assert_eq!(state.read(|value| value.0), 100_000);
    assert_eq!(count.live.load(Ordering::SeqCst), 1);
}

#[test]
fn a_sender_that_is_dropped_still_delivers() {
    let host = Host::new();
    let state = host.state(Vec::new());
    let remote = state.remote();
    append(&remote, "update").expect("sent");
    drop(remote);
    let value = state.remote();
    value.set(vec!["set"]).expect("sent");
    drop(value);
    host.settle();
    assert_eq!(state.get(), ["set"]);

    let last = state.remote();
    last.set(vec!["last"]).expect("sent");
    drop(last);
    host.settle();
    assert_eq!(state.get(), ["last"]);
}

#[test]
fn changes_sent_before_the_loop_runs_reach_the_handler() {
    let app = Application::new().window(Window::new());
    let state = app.state(0);
    let remote = state.remote();
    std::thread::spawn(move || remote.set(5).expect("sent"))
        .join()
        .expect("sent");
    assert_eq!(state.get(), 0, "applied by the loop only");
    let seen = Rc::new(Cell::new(None));
    let at_wake = Rc::clone(&seen);

    app.run_on(&mut TestPlatform::new(), move |context| {
        if *context.event == PlatformEvent::Wake {
            at_wake.set(Some(state.get()));
        }
    })
    .expect("run");

    assert_eq!(seen.get(), Some(5));
}

#[test]
fn a_closed_owner_is_reported_and_its_waiting_changes_never_run() {
    let host = Host::new();
    let owner = host.engine.scope().child();
    let state = owner.state(0);
    let kept = host.state(0);
    let remote = state.remote();
    let here = std::thread::current().id();
    let dropped_on = Arc::new(Mutex::new(None));
    let (ran, seen) = (Arc::new(AtomicUsize::new(0)), Arc::clone(&dropped_on));
    let runs = Arc::clone(&ran);
    let guard = OnDrop::new(move || {
        *seen.lock().expect("log") = Some(std::thread::current().id());
    });
    let sender = remote.clone();
    std::thread::spawn(move || {
        sender
            .update(move |_| {
                let _guard = &guard;
                runs.fetch_add(1, Ordering::SeqCst);
            })
            .expect("sent");
    })
    .join()
    .expect("sent");
    assert!(!remote.is_closed());

    owner.close();

    assert!(remote.is_closed());
    assert_eq!(remote.set(1), Err(StateError::Closed));
    assert_eq!(remote.update(|_| ()), Err(StateError::Closed));
    assert!(matches!(state.try_remote(), Err(StateError::Closed)));
    host.settle();
    assert_eq!(ran.load(Ordering::SeqCst), 0);
    assert_eq!(*dropped_on.lock().expect("log"), Some(here));
    assert!(!kept.remote().is_closed());
}

#[test]
fn closing_an_application_empties_its_queue_and_leaves_the_others_open() {
    let (first, second) = (Application::new(), Application::new());
    let (of_first, of_second) = (first.state(1), second.state(2));
    let (remote_first, remote_second) = (of_first.remote(), of_second.remote());
    let dropped = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&dropped);
    let guard = OnDrop::new(move || {
        count.fetch_add(1, Ordering::SeqCst);
    });
    remote_first
        .update(move |_| drop(guard))
        .expect("waits for the loop");

    drop(first);

    assert_eq!(dropped.load(Ordering::SeqCst), 1);
    assert!(remote_first.is_closed());
    assert_eq!(remote_first.set(3), Err(StateError::Closed));
    assert!(!remote_second.is_closed());
    remote_second.set(3).expect("open");
}

#[test]
fn a_panic_in_a_change_ends_that_change_only() {
    let host = Host::new();
    let state = host.state(Vec::new());
    let remote = state.remote();
    append(&remote, "before").expect("sent");
    remote.update(|_| panic!("in the change")).expect("sent");
    append(&remote, "after").expect("sent");
    host.settle();
    assert_eq!(state.get(), ["before", "after"]);
}

#[test]
fn a_remote_of_another_applications_state_is_not_given_out() {
    let (first, second) = (Application::new(), Application::new());
    let state = first.state(0);
    second
        .scope()
        .run(|| {
            assert!(matches!(
                state.try_remote(),
                Err(StateError::OtherApplication)
            ));
        })
        .expect("no panic");
}

#[test]
fn destructors_may_send_changes_from_wherever_they_run() {
    within_a_deadline(|| {
        let host = Host::with_limits(limits(1, 1));
        let ran = Arc::new(AtomicUsize::new(0));
        let log = host.state(0);
        // Sends from a destructor. A refusal is fine, a hang is not.
        let sends = {
            let (ran, remote) = (Arc::clone(&ran), log.remote());
            move || {
                let (ran, remote) = (Arc::clone(&ran), remote.clone());
                OnDrop::new(move || {
                    let _ = remote.set(1);
                    let _ = remote.update(|_| ());
                    ran.fetch_add(1, Ordering::SeqCst);
                })
            }
        };
        let count = || ran.load(Ordering::SeqCst);

        let value = host.state(Some(sends()));
        let remote = value.remote();
        remote.set(Some(sends())).expect("sent");
        // The waiting value is replaced.
        remote.set(None).expect("sent");
        assert_eq!(count(), 1);
        // The state's value is replaced, in the turn.
        host.settle();
        assert_eq!(count(), 2);

        // A refused change.
        remote.update(|_| ()).expect("room");
        let guard = sends();
        let refused = remote.update(move |_| drop(guard));
        assert_eq!(refused, Err(StateError::Full));
        assert_eq!(count(), 3);
        host.settle();

        // A change that waits when the application closes, and a value.
        value.set(Some(sends()));
        let guard = sends();
        remote.update(move |_| drop(guard)).expect("room");
        host.engine.close();
        assert_eq!(count(), 5);
        assert_eq!(remote.set(None), Err(StateError::Closed));
    });
}

/// Answers whether its stop is set, each time it is asked.
struct Worker {
    ask: mpsc::Sender<()>,
    answer: mpsc::Receiver<bool>,
}

impl Worker {
    fn stopped(&self) -> bool {
        self.ask.send(()).expect("working");
        self.answer.recv_timeout(DEADLINE).expect("answered")
    }
}

fn worker() -> (Worker, impl Future<Output = ()>) {
    let (ask, asked) = mpsc::channel::<()>();
    let (tell, answer) = mpsc::channel();
    let work = spawn_blocking(move |stop| {
        while asked.recv().is_ok() {
            tell.send(stop.is_set()).expect("listening");
        }
    });
    let future = async move {
        let _ = work.await;
    };
    (Worker { ask, answer }, future)
}

#[test]
fn work_is_told_to_stop_when_nobody_waits_and_not_before() {
    let host = Host::new();

    let (cancelled, future) = worker();
    let task = host.engine.scope().spawn(future);
    host.settle();
    assert!(!cancelled.stopped());
    task.cancel();
    assert!(cancelled.stopped());

    let (closed, future) = worker();
    let owner = host.engine.scope().child();
    let task = owner.spawn(future);
    host.settle();
    assert!(!closed.stopped());
    owner.close();
    assert!(closed.stopped());
    assert_eq!(task.result(), Some(Err(TaskError::Closed)));

    let (replaced, future) = worker();
    host.engine.scope().spawn_named("work", future);
    host.settle();
    assert!(!replaced.stopped());
    host.engine.scope().spawn_named("work", async {});
    assert!(replaced.stopped());

    let (dropped, future) = worker();
    assert!(!dropped.stopped(), "started at the call, before any poll");
    drop(future);
    assert!(dropped.stopped());
}

#[test]
fn work_on_a_thread_reports_progress_and_its_result() {
    let host = Host::new();
    let progress = host.state(0);
    let result = host.state(None);
    let remote = progress.remote();
    let (go, wait) = mpsc::channel::<()>();
    let task = host.engine.scope().spawn(async move {
        let answer = spawn_blocking(move |_| {
            remote.set(50).expect("sent");
            wait.recv_timeout(DEADLINE).expect("told");
            String::from("done")
        })
        .await;
        result.set(Some(answer));
    });

    host.run_until(|| progress.get() == 50);
    assert!(result.read(Option::is_none));
    go.send(()).expect("working");
    host.run_until(|| task.is_finished());

    assert_eq!(result.get(), Some(Ok(String::from("done"))));
}

#[test]
fn a_panic_in_the_work_arrives_as_an_error() {
    let host = Host::new();
    let seen: Rc<RefCell<Option<Result<(), BlockingError>>>> = Rc::default();
    let out = Rc::clone(&seen);
    let task = host.engine.scope().spawn(async move {
        let answer = spawn_blocking(|_| panic!("boom")).await;
        *out.borrow_mut() = Some(answer);
    });
    host.run_until(|| task.is_finished());

    assert_eq!(task.result(), Some(Ok(())));
    let expected = BlockingError::Panicked("boom".into());
    assert_eq!(*seen.borrow(), Some(Err(expected.clone())));
    assert_eq!(expected.to_string(), "the work panicked: boom");
    assert_eq!(
        BlockingError::NotStarted("no threads".into()).to_string(),
        "the worker thread did not start: no threads"
    );
}

/// Counts its wakes and reports each one.
struct Counted(AtomicUsize, mpsc::Sender<()>);

impl Wake for Counted {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
        let _ = self.1.send(());
    }
}

#[test]
fn work_wakes_the_waker_of_the_latest_poll_only() {
    let (go, wait) = mpsc::channel::<()>();
    let mut work = spawn_blocking(move |_| wait.recv_timeout(DEADLINE).is_ok());
    let (signal, woken) = mpsc::channel();
    let first = Arc::new(Counted(AtomicUsize::new(0), signal.clone()));
    let last = Arc::new(Counted(AtomicUsize::new(0), signal));
    let mut poll = |waker: &Arc<Counted>| {
        let waker = Waker::from(Arc::clone(waker));
        Pin::new(&mut work).poll(&mut Context::from_waker(&waker))
    };
    assert!(poll(&first).is_pending());
    assert!(poll(&last).is_pending());
    assert_eq!(Arc::strong_count(&first), 1, "the older waker is dropped");

    go.send(()).expect("working");
    woken.recv_timeout(DEADLINE).expect("woken");

    assert_eq!(first.0.load(Ordering::SeqCst), 0);
    assert_eq!(last.0.load(Ordering::SeqCst), 1);
    assert_eq!(poll(&last), Poll::Ready(Ok(true)));
}
