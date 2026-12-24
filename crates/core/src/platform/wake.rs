//! Waking an event loop from another thread.
//!
//! A platform owns a [`WakeSource`] built from a closure that signals its loop.
//! Any thread holds [`WakeHandle`] clones. One flag per loop coalesces them:
//! the closure runs only when the flag turns from clear to set, and the loop
//! clears it with [`WakeSource::take`] before it delivers the wake. A mailbox
//! whose receiver is dropped withdraws the wake it asked for.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

type Waker = Box<dyn Fn() + Send + Sync>;

struct State {
    /// The closure has run since the last `take`.
    signalled: bool,
    /// `wake` was called since the last `take`.
    direct: bool,
    /// How many mailboxes posted since the last `take` and still have a receiver.
    mailboxes: usize,
    /// Counts calls of `take`, to tell whether a mailbox's request is still due.
    turn: u64,
    /// `None` once the loop is gone.
    waker: Option<Waker>,
}

impl State {
    fn signal(&mut self) -> Result<(), WakeClosed> {
        let waker = self.waker.as_ref().ok_or(WakeClosed)?;
        if !self.signalled {
            waker();
            // Set afterwards, so a waker that panics does not leave it set.
            self.signalled = true;
        }
        Ok(())
    }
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
                signalled: false,
                direct: false,
                mailboxes: 0,
                turn: 0,
                waker: Some(Box::new(waker)),
            })),
        }
    }

    pub fn handle(&self) -> WakeHandle {
        WakeHandle {
            state: Arc::clone(&self.state),
        }
    }

    /// Clear the pending wake and return whether to deliver one. Call this
    /// before delivering it, so that a later post schedules another one, and
    /// whenever the closure has signalled the loop.
    pub fn take(&self) -> bool {
        let mut state = lock(&self.state);
        state.signalled = false;
        state.turn += 1;
        let direct = std::mem::take(&mut state.direct);
        let mailboxes = std::mem::take(&mut state.mailboxes);
        direct || mailboxes > 0
    }
}

impl Drop for WakeSource {
    fn drop(&mut self) {
        let waker = {
            let mut state = lock(&self.state);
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
        state.signal()?;
        state.direct = true;
        Ok(())
    }

    /// A slot for the latest value of some state, such as progress. It is not
    /// a queue of commands: a newer value replaces an unread one.
    pub fn mailbox<T: Send>(&self) -> (WakeSender<T>, WakeReceiver<T>) {
        let slot = Arc::new(Mutex::new(Slot {
            value: None,
            closed: false,
            asked: None,
        }));
        (
            WakeSender {
                slot: Arc::clone(&slot),
                wake: self.clone(),
            },
            WakeReceiver {
                slot,
                wake: self.clone(),
            },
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
    /// The turn in which this mailbox last asked for a wake.
    asked: Option<u64>,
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
        // Lock order: the slot, then the wake state. Declared before the
        // guards, so a value that is not kept is dropped after unlocking, also
        // when the waker panics.
        let mut unkept = Some(value);
        let mut slot = lock(&self.slot);
        if slot.closed {
            return Err(WakeClosed);
        }
        std::mem::swap(&mut slot.value, &mut unkept);
        let mut state = lock(&self.wake.state);
        if let Err(closed) = state.signal() {
            std::mem::swap(&mut slot.value, &mut unkept);
            return Err(closed);
        }
        if slot.asked != Some(state.turn) {
            slot.asked = Some(state.turn);
            state.mailboxes += 1;
        }
        Ok(())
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
    wake: WakeHandle,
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
            // Withdraw a wake that would find nothing.
            let mut state = lock(&self.wake.state);
            if slot.asked == Some(state.turn) {
                state.mailboxes = state.mailboxes.saturating_sub(1);
            }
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
