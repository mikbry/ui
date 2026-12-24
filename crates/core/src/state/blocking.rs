//! Work on another thread, awaited by a task.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

use super::engine::{contain, current};
use super::task::lock;

/// Why work on another thread has no result.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BlockingError {
    /// It panicked, with this text.
    #[error("the work panicked: {0}")]
    Panicked(String),
    /// Its thread could not be created, for this reason.
    #[error("the worker thread did not start: {0}")]
    NotStarted(String),
    /// It was asked for while a view was running.
    #[error("a view is running, so start work in a handler or a task")]
    ViewRun,
}

/// Tells work on another thread that nobody waits for its result.
#[derive(Debug)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    /// Whether to stop. A thread cannot be stopped from outside, so the work
    /// asks this between its steps.
    pub fn is_set(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

struct Shared<R> {
    result: Option<Result<R, BlockingError>>,
    /// Of the latest poll.
    waker: Option<Waker>,
}

/// The result of [`spawn_blocking`], to be awaited. Dropping it sets the
/// work's [`Stop`], as does cancelling or closing the task that awaits it.
#[must_use = "dropping it tells the work to stop"]
pub struct Blocking<R> {
    shared: Arc<Mutex<Shared<R>>>,
    stop: Arc<AtomicBool>,
}

/// Run `work` on a new thread, started now.
pub fn spawn_blocking<R: Send + 'static>(
    work: impl FnOnce(&Stop) -> R + Send + 'static,
) -> Blocking<R> {
    let stop = Arc::new(AtomicBool::new(false));
    let shared = Arc::new(Mutex::new(Shared {
        result: None,
        waker: None,
    }));
    if let Some(engine) = current() {
        if let Some(run) = engine.run.borrow_mut().as_mut() {
            // Nothing is dropped while the view runs.
            run.refuse(Some(Box::pin(async move { drop(work) })));
            lock(&shared).result = Some(Err(BlockingError::ViewRun));
            return Blocking { shared, stop };
        }
    }
    let (of_worker, flag) = (Arc::clone(&shared), Stop(Arc::clone(&stop)));
    let started = std::thread::Builder::new()
        .name("mikui-blocking".into())
        .spawn(move || {
            let result = contain(move || work(&flag)).map_err(BlockingError::Panicked);
            let waker = {
                let mut shared = lock(&of_worker);
                shared.result = Some(result);
                shared.waker.take()
            };
            if let Some(waker) = waker {
                waker.wake();
            }
        });
    if let Err(error) = started {
        lock(&shared).result = Some(Err(BlockingError::NotStarted(error.to_string())));
    }
    Blocking { shared, stop }
}

impl<R> Future for Blocking<R> {
    type Output = Result<R, BlockingError>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        // A waker's clone and drop are foreign code: neither runs under the lock.
        let waker = context.waker().clone();
        let (polled, unkept) = {
            let mut shared = lock(&self.shared);
            match shared.result.take() {
                Some(result) => (Poll::Ready(result), Some(waker)),
                None => (Poll::Pending, shared.waker.replace(waker)),
            }
        };
        drop(unkept);
        polled
    }
}

impl<R> Drop for Blocking<R> {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl<R> std::fmt::Debug for Blocking<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Blocking").finish_non_exhaustive()
    }
}
