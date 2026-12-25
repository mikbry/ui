//! Tasks: futures that the engine polls on the interface thread.

use std::cell::OnceCell;
use std::collections::{BTreeSet, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Wake, Waker};

use super::engine::{access, contain, discard, enter, find, Inner, Key};
use super::handle::StateError;
use super::remote::{Change, Changes};
use crate::platform::WakeHandle;

/// How many tasks one turn polls, at most.
const POLLS_PER_TURN: usize = 64;

/// How a task ended, when it did not run to its end.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum TaskError {
    /// Its owner is gone.
    #[error("the task's owner is closed")]
    Closed,
    /// [`Task::cancel`] stopped it.
    #[error("the task was cancelled")]
    Cancelled,
    /// A newer task took its name.
    #[error("a newer task of the same name replaced this one")]
    Replaced,
    /// It was spawned while another application was running.
    #[error("the owner belongs to another application, so spawn only in its own")]
    OtherApplication,
    /// It panicked, with this text. With `panic=abort`, the default for
    /// `wasm32-unknown-unknown`, a panic ends the whole program instead.
    #[error("the task panicked: {0}")]
    Panicked(String),
    /// It was spawned while a view was running.
    #[error("a view is running, so spawn in a handler or a task")]
    ViewRun,
}

pub(super) type BoxFuture = Pin<Box<dyn Future<Output = ()>>>;
type Outcome = Rc<OnceCell<Result<(), TaskError>>>;

// Every critical section leaves its data consistent, so a poisoned lock stays
// usable.
pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The work that waits for a turn: the woken tasks, oldest first, and the sent
/// changes. Wakers and senders reach it from any thread.
#[derive(Default)]
pub(super) struct Ready {
    queue: VecDeque<Key>,
    pub(super) changes: Changes,
    pub(super) wake: Option<WakeHandle>,
    pub(super) closed: bool,
    /// The views that are asked to run again.
    pub(super) due: BTreeSet<Key>,
}

impl Ready {
    pub(super) fn new(changes: Changes) -> Self {
        Self {
            changes,
            ..Self::default()
        }
    }

    /// Keep the handle, and return it if it has to be woken now.
    pub(super) fn attach(&mut self, wake: WakeHandle) -> Option<WakeHandle> {
        if self.closed {
            return None;
        }
        self.wake = Some(wake);
        if self.due.is_empty() {
            self.waiting()
        } else {
            self.wake.clone()
        }
    }

    fn waiting(&self) -> Option<WakeHandle> {
        let idle = self.queue.is_empty() && self.changes.is_empty();
        self.wake.clone().filter(|_| !idle)
    }

    /// Refuse further work, and hand back the changes to be dropped.
    pub(super) fn close(&mut self) -> Vec<Change> {
        self.closed = true;
        self.queue.clear();
        self.due.clear();
        self.wake = None;
        self.changes.drain()
    }
}

struct TaskWaker {
    key: Key,
    /// The task is in the queue, or has ended.
    queued: AtomicBool,
    ready: Arc<Mutex<Ready>>,
}

impl TaskWaker {
    fn queue(&self) {
        // The guard is gone before the handle is used.
        let wake = {
            let mut ready = lock(&self.ready);
            if ready.closed {
                return;
            }
            ready.queue.push_back(self.key);
            ready.wake.clone()
        };
        if let Some(wake) = wake {
            // The loop is gone: the task waits for another one.
            let _ = wake.wake();
        }
    }
}

impl Wake for TaskWaker {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        if !self.queued.swap(true, Ordering::SeqCst) {
            self.queue();
        }
    }
}

pub(super) struct TaskEntry {
    pub(super) owner: Key,
    name: Option<String>,
    /// `None` while it is polled.
    future: Option<BoxFuture>,
    waker: Arc<TaskWaker>,
    outcome: Outcome,
}

impl TaskEntry {
    /// Record how the task ended and hand back its future, to be dropped.
    pub(super) fn end(self, outcome: Result<(), TaskError>) -> Option<BoxFuture> {
        self.waker.queued.store(true, Ordering::SeqCst);
        // A task keeps its first outcome.
        let _ = self.outcome.set(outcome);
        self.future
    }
}

pub(super) fn spawn(application: u64, owner: Key, name: Option<String>, future: BoxFuture) -> Task {
    let outcome = Outcome::default();
    let refused = match access(application) {
        Ok(engine) if engine.is_running() => {
            // Nothing is dropped while the view runs.
            if let Some(run) = engine.run.borrow_mut().as_mut() {
                run.refuse(Some(future));
            }
            let _ = outcome.set(Err(TaskError::ViewRun));
            return Task::new(application, Key::NONE, outcome);
        }
        Ok(engine) => match engine.spawn(owner, name, future, &outcome) {
            Ok(key) => return Task::new(application, key, outcome),
            Err(future) => (TaskError::Closed, future),
        },
        Err(StateError::OtherApplication) => (TaskError::OtherApplication, future),
        Err(_) => (TaskError::Closed, future),
    };
    let (error, future) = refused;
    let _ = outcome.set(Err(error));
    discard(future);
    Task::new(application, Key::NONE, outcome)
}

impl Inner {
    /// Add a task and queue it, or give the future back when the owner is gone.
    pub(super) fn spawn(
        &self,
        owner: Key,
        name: Option<String>,
        future: BoxFuture,
        outcome: &Outcome,
    ) -> Result<Key, BoxFuture> {
        let (key, waker, replaced) = {
            let mut core = self.core.borrow_mut();
            let core = &mut *core;
            let Some(tasks) = core.owners.get(owner).map(|owner| &owner.tasks) else {
                return Err(future);
            };
            let replaced = name.as_ref().and_then(|name| {
                tasks
                    .iter()
                    .copied()
                    .find(|&task| core.tasks.get(task).and_then(|t| t.name.as_ref()) == Some(name))
            });
            let replaced = replaced
                .and_then(|task| core.remove_task(task))
                .and_then(|task| task.end(Err(TaskError::Replaced)));
            let mut waker = None;
            let key = core.tasks.insert_with(|key| {
                let new = Arc::new(TaskWaker {
                    key,
                    queued: AtomicBool::new(true),
                    ready: Arc::clone(&self.ready),
                });
                waker = Some(Arc::clone(&new));
                TaskEntry {
                    owner,
                    name,
                    future: Some(future),
                    waker: new,
                    outcome: Rc::clone(outcome),
                }
            });
            if let Some(owner) = core.owners.get_mut(owner) {
                owner.tasks.insert(key);
            }
            (key, waker, replaced)
        };
        if let Some(waker) = waker {
            waker.queue();
        }
        if let Some(future) = replaced {
            let _current = enter(self.id);
            discard(future);
        }
        Ok(key)
    }

    pub(super) fn cancel(&self, key: Key) {
        let future = {
            let task = self.core.borrow_mut().remove_task(key);
            task.and_then(|task| task.end(Err(TaskError::Cancelled)))
        };
        if let Some(future) = future {
            let _current = enter(self.id);
            discard(future);
        }
    }

    pub(super) fn turn(&self) {
        if self.turning.replace(true) {
            return;
        }
        let _current = enter(self.id);
        self.apply_changes();
        // Tasks woken from here on wait for the next turn.
        let due = lock(&self.ready).queue.len().min(POLLS_PER_TURN);
        for _ in 0..due {
            let next = lock(&self.ready).queue.pop_front();
            let Some(key) = next else {
                break;
            };
            self.poll(key);
        }
        self.turning.set(false);
        let waiting = lock(&self.ready).waiting();
        if let Some(wake) = waiting {
            let _ = wake.wake();
        }
    }

    fn poll(&self, key: Key) {
        // The future leaves its place, so the task may end itself.
        let taken = {
            let mut core = self.core.borrow_mut();
            core.tasks
                .get_mut(key)
                .and_then(|task| Some((task.future.take()?, Arc::clone(&task.waker))))
        };
        let Some((mut future, waker)) = taken else {
            return;
        };
        // Cleared first, so a wake during the poll is kept.
        waker.queued.store(false, Ordering::SeqCst);
        let waker = Waker::from(waker);
        let polled = contain(|| future.as_mut().poll(&mut Context::from_waker(&waker)));
        match polled {
            Ok(Poll::Pending) => self.put_back(key, future),
            Ok(Poll::Ready(())) => {
                let dropped = contain(move || drop(future));
                self.finish(key, dropped);
            }
            Err(text) => {
                discard(future);
                self.finish(key, Err(text));
            }
        }
    }

    fn put_back(&self, key: Key, future: BoxFuture) {
        let ended = {
            let mut core = self.core.borrow_mut();
            match core.tasks.get_mut(key) {
                Some(task) => {
                    task.future = Some(future);
                    None
                }
                None => Some(future),
            }
        };
        if let Some(future) = ended {
            discard(future);
        }
    }

    fn finish(&self, key: Key, result: Result<(), String>) {
        let task = self.core.borrow_mut().remove_task(key);
        if let Some(task) = task {
            drop(task.end(result.map_err(TaskError::Panicked)));
        }
    }
}

/// A spawned task. Dropping it does nothing: the owner keeps the task.
pub struct Task {
    application: u64,
    key: Key,
    outcome: Outcome,
}

impl Task {
    fn new(application: u64, key: Key, outcome: Outcome) -> Self {
        Self {
            application,
            key,
            outcome,
        }
    }

    /// Stop the task: it is not polled again. A poll that is running goes on
    /// until it yields. It may be called from anywhere on the interface thread.
    pub fn cancel(&self) {
        if let Some(engine) = find(self.application) {
            if let Some(run) = engine.run.borrow_mut().as_mut() {
                run.refuse(None);
                return;
            }
            engine.cancel(self.key);
        }
    }

    /// Whether the task has ended, in any way.
    pub fn is_finished(&self) -> bool {
        self.outcome.get().is_some()
    }

    /// How the task ended; `None` while it runs.
    pub fn result(&self) -> Option<Result<(), TaskError>> {
        self.outcome.get().cloned()
    }
}

impl std::fmt::Debug for Task {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Task")
            .field("application", &self.application)
            .field("index", &self.key.index)
            .field("generation", &self.key.generation)
            .field("result", &self.outcome.get())
            .finish()
    }
}
