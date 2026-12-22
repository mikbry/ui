//! Waking an event loop from another thread.
//!
//! A platform owns a [`WakeSource`] built from a closure that signals its loop.
//! Any thread holds [`WakeHandle`] clones. One flag per loop coalesces them:
//! the closure runs only when the flag turns from clear to set, and the loop
//! clears it with [`WakeSource::take`] before it delivers the wake.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

type Waker = Box<dyn Fn() + Send + Sync>;

struct State {
    pending: bool,
    /// `None` once the loop is gone.
    waker: Option<Waker>,
}

// Every critical section leaves its data consistent, so a lock poisoned by a
// panic elsewhere stays usable.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The event loop is gone, or the receiver of a mailbox is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("nothing is left to wake")]
pub struct WakeClosed;

/// The loop's side of the wake mechanism. Dropping it closes every handle and
/// releases the waker closure.
pub struct WakeSource {
    state: Arc<Mutex<State>>,
}

impl WakeSource {
    /// `waker` only signals the loop. It runs on the posting thread, under a
    /// lock: it must not block, call application code or use a wake handle.
    pub fn new(waker: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            state: Arc::new(Mutex::new(State {
                pending: false,
                waker: Some(Box::new(waker)),
            })),
        }
    }

    pub fn handle(&self) -> WakeHandle {
        WakeHandle {
            state: Arc::clone(&self.state),
        }
    }

    /// Clear the pending flag and return whether it was set. Call this before
    /// delivering the wake, so that a later post schedules another one.
    pub fn take(&self) -> bool {
        std::mem::take(&mut lock(&self.state).pending)
    }
}

impl Drop for WakeSource {
    fn drop(&mut self) {
        let waker = {
            let mut state = lock(&self.state);
            state.pending = false;
            state.waker.take()
        };
        // Dropped outside the lock: it may own anything.
        drop(waker);
    }
}

impl std::fmt::Debug for WakeSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WakeSource").finish_non_exhaustive()
    }
}

/// Wakes an event loop from any thread.
#[derive(Clone)]
pub struct WakeHandle {
    state: Arc<Mutex<State>>,
}

impl WakeHandle {
    /// Schedule one wake, unless one is already pending.
    pub fn wake(&self) -> Result<(), WakeClosed> {
        let mut state = lock(&self.state);
        let State { pending, waker } = &mut *state;
        let Some(waker) = waker else {
            return Err(WakeClosed);
        };
        if !*pending {
            waker();
            // Set afterwards, so a waker that panics does not leave it set.
            *pending = true;
        }
        Ok(())
    }

    /// A slot for the latest value of some state, such as progress. It is not
    /// a queue of commands: a newer value replaces an unread one.
    pub fn mailbox<T: Send>(&self) -> (WakeSender<T>, WakeReceiver<T>) {
        let slot = Arc::new(Mutex::new(Slot {
            value: None,
            closed: false,
        }));
        (
            WakeSender {
                slot: Arc::clone(&slot),
                wake: self.clone(),
            },
            WakeReceiver { slot },
        )
    }
}

impl std::fmt::Debug for WakeHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WakeHandle").finish_non_exhaustive()
    }
}

struct Slot<T> {
    value: Option<T>,
    closed: bool,
}

/// The posting side of a mailbox.
pub struct WakeSender<T> {
    slot: Arc<Mutex<Slot<T>>>,
    wake: WakeHandle,
}

impl<T: Send> WakeSender<T> {
    /// Store `value`, replacing an unread one, then wake the loop. Fails, and
    /// stores and wakes nothing, once the receiver or the loop is gone.
    pub fn post(&self, value: T) -> Result<(), WakeClosed> {
        // Lock order: the slot, then the wake state. Values that are not kept
        // are dropped after unlocking.
        let mut slot = lock(&self.slot);
        if slot.closed {
            drop(slot);
            drop(value);
            return Err(WakeClosed);
        }
        let previous = slot.value.replace(value);
        match self.wake.wake() {
            Ok(()) => {
                drop(slot);
                drop(previous);
                Ok(())
            }
            Err(closed) => {
                let rejected = std::mem::replace(&mut slot.value, previous);
                drop(slot);
                drop(rejected);
                Err(closed)
            }
        }
    }
}

impl<T> Clone for WakeSender<T> {
    fn clone(&self) -> Self {
        Self {
            slot: Arc::clone(&self.slot),
            wake: self.wake.clone(),
        }
    }
}

impl<T> std::fmt::Debug for WakeSender<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WakeSender").finish_non_exhaustive()
    }
}

/// The loop's side of a mailbox. Read it on [`super::PlatformEvent::Wake`].
/// The wake flag is shared by the loop, so a wake may find nothing here.
pub struct WakeReceiver<T> {
    slot: Arc<Mutex<Slot<T>>>,
}

impl<T> WakeReceiver<T> {
    /// The latest value posted since the last call.
    pub fn take(&self) -> Option<T> {
        lock(&self.slot).value.take()
    }
}

impl<T> Drop for WakeReceiver<T> {
    fn drop(&mut self) {
        let value = {
            let mut slot = lock(&self.slot);
            slot.closed = true;
            slot.value.take()
        };
        drop(value);
    }
}

impl<T> std::fmt::Debug for WakeReceiver<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WakeReceiver").finish_non_exhaustive()
    }
}
