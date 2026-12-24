#![cfg(target_arch = "wasm32")]
//! The state and task engine in a real page, on its one thread.

use std::cell::{Cell, RefCell};
use std::future::poll_fn;
use std::rc::Rc;
use std::task::Poll;

use mikui_core::platform::WakeSource;
use mikui_core::state::{Engine, StateError, TaskError};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

/// An engine whose wakes are page timers.
struct Host {
    engine: Engine,
    source: WakeSource,
}

thread_local! {
    // The wake closure must be `Send`, so it finds its host here.
    static HOSTS: RefCell<Vec<Rc<Host>>> = RefCell::default();
}

fn host() -> Rc<Host> {
    let index = HOSTS.with(|hosts| hosts.borrow().len());
    let source = WakeSource::new(move || {
        let run = Closure::once_into_js(move || turn(index));
        set_timeout(run.unchecked_ref(), 0);
    });
    let engine = Engine::new();
    engine.attach(source.handle());
    let host = Rc::new(Host { engine, source });
    HOSTS.with(|hosts| hosts.borrow_mut().push(Rc::clone(&host)));
    host
}

fn turn(index: usize) {
    let host = HOSTS.with(|hosts| Rc::clone(&hosts.borrow()[index]));
    if host.source.take() {
        host.engine.turn();
    }
}

fn set_timeout(run: &js_sys::Function, millis: i32) {
    web_sys::window()
        .expect("a page")
        .set_timeout_with_callback_and_timeout_and_arguments_0(run, millis)
        .expect("a timer");
}

/// A page timer's promise.
async fn sleep(millis: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| set_timeout(&resolve, millis));
    JsFuture::from(promise).await.expect("resolved");
}

async fn until(done: impl Fn() -> bool) {
    for _ in 0..2000 {
        if done() {
            return;
        }
        sleep(1).await;
    }
    panic!("never happened");
}

/// Wakes itself on every poll and never ends.
async fn spin(polls: Rc<Cell<u32>>) {
    poll_fn(|context| {
        polls.set(polls.get() + 1);
        context.waker().wake_by_ref();
        Poll::<()>::Pending
    })
    .await;
}

#[wasm_bindgen_test]
async fn a_task_awaits_a_page_timer_and_changes_a_state() {
    let host = host();
    let answer = host.engine.scope().state(0);
    let local = Rc::new(41);
    let task = host.engine.scope().spawn(async move {
        sleep(5).await;
        answer.set(*local + 1);
    });
    assert_eq!(answer.get(), 0, "spawning runs nothing");

    until(|| task.is_finished()).await;

    assert_eq!(task.result(), Some(Ok(())));
    assert_eq!(answer.get(), 42);
    host.engine.close();
}

#[wasm_bindgen_test]
async fn a_task_that_always_wakes_itself_does_not_stop_page_timers() {
    let host = host();
    let polls = Rc::new(Cell::new(0));
    let task = host.engine.scope().spawn(spin(Rc::clone(&polls)));

    until(|| polls.get() >= 3).await;
    sleep(10).await;

    assert!(!task.is_finished());
    task.cancel();
    let stopped_at = polls.get();
    sleep(20).await;
    assert_eq!(polls.get(), stopped_at);
    host.engine.close();
}

#[wasm_bindgen_test]
async fn two_engines_on_one_page_do_not_see_each_other() {
    let (first, second) = (host(), host());
    let of_first = first.engine.scope().state(1);
    let of_second = second.engine.scope().state(2);
    let seen = Rc::new(Cell::new(None));
    let inside = Rc::clone(&seen);
    let task = second.engine.scope().spawn(async move {
        sleep(1).await;
        inside.set(Some((of_first.try_get(), of_second.try_get())));
    });

    until(|| task.is_finished()).await;

    assert_eq!(seen.get(), Some((Err(StateError::OtherApplication), Ok(2))));
    first.engine.close();
    assert_eq!(of_first.try_get(), Err(StateError::Closed));
    assert_eq!(of_second.get(), 2);
    second.engine.close();
}

#[wasm_bindgen_test]
async fn closing_drops_the_task_and_its_timer_delivers_nothing() {
    struct Held(Rc<Cell<u32>>);
    impl Drop for Held {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }
    let host = host();
    let (drops, resumed) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(false)));
    let owner = host.engine.scope().child();
    let (held, after) = (Held(Rc::clone(&drops)), Rc::clone(&resumed));
    let started = Rc::new(Cell::new(false));
    let running = Rc::clone(&started);
    let task = owner.spawn(async move {
        let _held = held;
        running.set(true);
        sleep(5).await;
        after.set(true);
    });
    until(|| started.get()).await;

    owner.close();

    assert_eq!(drops.get(), 1);
    assert_eq!(task.result(), Some(Err(TaskError::Closed)));
    sleep(30).await;
    assert!(!resumed.get());
    host.engine.close();
}

/// Panics that end only their own task or owner. They need a build that unwinds,
/// which `mikui-web` does not compile in yet, so nothing runs them today.
/// `state_panic_abort_dom.rs` covers the default build.
#[cfg(panic = "unwind")]
mod unwinding {
    use super::*;

    /// Counts its drops.
    struct Counted(Rc<Cell<u32>>);

    impl Drop for Counted {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    #[wasm_bindgen_test]
    async fn a_panic_ends_only_its_task_and_the_next_turns_run() {
        let host = host();
        let scope = host.engine.scope();
        let (sent, done) = (scope.state(0), scope.state(0));
        let remote = sent.remote();
        let panicking = scope.spawn(async move {
            remote.update(|sent| *sent += 1).expect("open");
            panic!("on purpose");
        });
        let sibling = scope.spawn(async move {
            sleep(5).await;
            assert!(!std::thread::panicking());
            done.set(1);
        });

        until(|| sibling.is_finished() && sent.get() == 1).await;

        assert!(matches!(
            panicking.result(),
            Some(Err(TaskError::Panicked(text))) if !text.is_empty()
        ));
        assert_eq!(sibling.result(), Some(Ok(())));
        assert_eq!(done.get(), 1);
        let later = scope.spawn(async move { done.set(2) });
        until(|| later.is_finished()).await;
        assert_eq!(done.get(), 2);
        host.engine.close();
    }

    #[wasm_bindgen_test]
    async fn a_panic_after_an_await_drops_nothing_twice() {
        let host = host();
        let drops = Rc::new(Cell::new(0));
        let counted = Counted(Rc::clone(&drops));
        let task = host.engine.scope().spawn(async move {
            sleep(1).await;
            drop(counted);
            panic!("on purpose");
        });

        until(|| task.is_finished()).await;

        assert!(matches!(task.result(), Some(Err(TaskError::Panicked(_)))));
        host.engine.close();
        assert_eq!(drops.get(), 1);
    }

    #[wasm_bindgen_test]
    async fn a_panic_while_a_state_is_in_use_releases_it() {
        let host = host();
        let scope = host.engine.scope();
        let drops = Rc::new(Cell::new(0));
        let count = scope.state(0);
        let held = scope.state(Counted(Rc::clone(&drops)));
        let reading = scope.spawn(async move { count.read(|_| panic!("on purpose")) });
        let changing = scope.spawn(async move { held.update(|_| panic!("on purpose")) });
        until(|| reading.is_finished() && changing.is_finished()).await;
        assert_eq!(count.try_set(1), Ok(()));

        let remote = count.remote();
        remote.update(|_| panic!("on purpose")).expect("open");
        remote.update(|count| *count += 1).expect("open");
        until(|| count.try_get() == Ok(2)).await;

        host.engine.close();
        assert_eq!(drops.get(), 1, "the state's value is freed with its owner");
    }

    #[wasm_bindgen_test]
    async fn a_panic_in_scoped_code_closes_that_owner_only() {
        let host = host();
        let scope = host.engine.scope();
        let (child, kept) = (scope.child(), scope.state(1));

        let result = child.run(|| -> () { panic!("on purpose") });

        assert!(result.is_err());
        assert!(child.is_closed());
        assert_eq!(kept.get(), 1);
        let task = scope.spawn(async move { kept.set(2) });
        until(|| task.is_finished()).await;
        assert_eq!(kept.get(), 2);
        host.engine.close();
    }
}
