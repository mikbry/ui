//! Changes sent from other threads.

use std::any::Any;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::marker::PhantomData;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use super::engine::{access, contain, current, discard, find, Inner, Key};
use super::handle::{expect, State, StateError};
use super::task::{lock, Ready};

/// How many changes one turn applies, at most. Provisional, until measurements
/// settle it.
const CHANGES_PER_TURN: usize = 256;

/// How many changes sent with [`Remote::update`] may wait. A value sent with
/// [`Remote::set`] does not count until an update moves it into the queue.
///
/// Provisional: the fields and their defaults may change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Limits {
    /// For each sender.
    pub per_sender: usize,
    /// For the whole application.
    pub total: usize,
}

impl Default for Limits {
    fn default() -> Self {
        // Provisional, until measurements settle them.
        Self {
            per_sender: 1024,
            total: 8192,
        }
    }
}

/// A change on its way to a state. Dropping it drops what it carries.
pub(super) type Change = Box<dyn FnOnce(&dyn Any) + Send>;

/// Ok with the change it replaced, or the refused one back.
type Sent = Result<Option<Change>, Change>;

/// The waiting work of one sender.
struct Lane {
    slot: Key,
    ordered: VecDeque<Change>,
    /// The value of a `set` that nothing follows yet.
    latest: Option<Change>,
}

/// The waiting changes of one application. A sender has a lane while it has
/// work, and then one place in `turns`.
#[derive(Default)]
pub(super) struct Changes {
    limits: Limits,
    lanes: HashMap<u64, Lane>,
    turns: VecDeque<u64>,
    /// The ordered changes of all lanes.
    ordered: usize,
}

impl Changes {
    pub(super) fn new(limits: Limits) -> Self {
        Self {
            limits,
            ..Self::default()
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.turns.is_empty()
    }

    fn lane(&mut self, sender: u64, slot: Key) -> &mut Lane {
        self.lanes.entry(sender).or_insert_with(|| {
            self.turns.push_back(sender);
            Lane {
                slot,
                ordered: VecDeque::new(),
                latest: None,
            }
        })
    }

    /// Put `change` in the sender's reserved place and return what was there.
    fn set(&mut self, sender: u64, slot: Key, change: Change) -> Sent {
        Ok(self.lane(sender, slot).latest.replace(change))
    }

    /// Queue `change` behind everything of this sender, or give it back when a
    /// limit is reached.
    fn push(&mut self, sender: u64, slot: Key, change: Change) -> Sent {
        let (queued, waiting) = self.lanes.get(&sender).map_or((0, 0), |lane| {
            (lane.ordered.len(), usize::from(lane.latest.is_some()))
        });
        // A waiting value moves into the queue with it, or neither does.
        let added = 1 + waiting;
        if queued + added > self.limits.per_sender || self.ordered + added > self.limits.total {
            return Err(change);
        }
        let lane = self.lane(sender, slot);
        let before = lane.latest.take();
        lane.ordered.extend(before);
        lane.ordered.push_back(change);
        self.ordered += added;
        Ok(None)
    }

    /// The next change, from the sender whose turn it is.
    fn pop(&mut self) -> Option<(Key, Change)> {
        let sender = self.turns.pop_front()?;
        let lane = self.lanes.get_mut(&sender)?;
        let slot = lane.slot;
        let change = match lane.ordered.pop_front() {
            Some(change) => {
                self.ordered -= 1;
                change
            }
            None => lane.latest.take()?,
        };
        if lane.ordered.is_empty() && lane.latest.is_none() {
            self.lanes.remove(&sender);
        } else {
            self.turns.push_back(sender);
        }
        Some((slot, change))
    }

    /// Take everything out, to be dropped by the caller.
    pub(super) fn drain(&mut self) -> Vec<Change> {
        self.turns.clear();
        self.ordered = 0;
        self.lanes
            .drain()
            .flat_map(|(_, lane)| lane.ordered.into_iter().chain(lane.latest))
            .collect()
    }
}

fn next_sender() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Sends changes of one state from any thread. They are applied on the
/// interface thread, after a wake.
///
/// Each handle is one sender, also a clone: the changes of one sender keep
/// their order, and senders take turns. It keeps no value alive, and what it
/// sent is delivered after it is dropped.
pub struct Remote<T> {
    application: u64,
    ready: Arc<Mutex<Ready>>,
    sender: u64,
    slot: Key,
    /// Whether the state's owner is open.
    alive: Arc<AtomicBool>,
    value: PhantomData<fn(T)>,
}

impl<T> Remote<T> {
    /// Whether the owner is gone. A thread that waits for data asks this
    /// between two waits.
    pub fn is_closed(&self) -> bool {
        !self.alive.load(Ordering::SeqCst)
    }
}

impl<T> Clone for Remote<T> {
    fn clone(&self) -> Self {
        Self {
            application: self.application,
            ready: Arc::clone(&self.ready),
            sender: next_sender(),
            slot: self.slot,
            alive: Arc::clone(&self.alive),
            value: PhantomData,
        }
    }
}

impl<T> std::fmt::Debug for Remote<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Remote")
            .field("sender", &self.sender)
            .field("closed", &self.is_closed())
            .finish_non_exhaustive()
    }
}

impl<T: 'static> Remote<T> {
    /// Change the value with `change`. Every change is delivered, in the order
    /// this sender made them.
    ///
    /// Fails with [`StateError::Full`] when a limit of waiting changes is
    /// reached, with [`StateError::Closed`] when the owner is gone, and with
    /// [`StateError::ViewRun`] when a running view calls it, which changes no
    /// state. The closure is then dropped.
    pub fn update(&self, change: impl FnOnce(&mut T) + Send + 'static) -> Result<(), StateError> {
        let change: Change = Box::new(move |value| {
            if let Some(cell) = value.downcast_ref::<RefCell<T>>() {
                change(&mut cell.borrow_mut());
            }
        });
        self.send(change, Changes::push)
    }

    /// Replace the value. It replaces a value of this sender that still waits
    /// right before it, so only the latest one is kept.
    ///
    /// It is never refused as full. Fails with [`StateError::Closed`] when the
    /// owner is gone, and with [`StateError::ViewRun`] when a running view calls
    /// it, and `value` is then dropped.
    pub fn set(&self, value: T) -> Result<(), StateError>
    where
        T: Send,
    {
        let change: Change = Box::new(move |slot| {
            if let Some(cell) = slot.downcast_ref::<RefCell<T>>() {
                // The borrow ends before the old value is dropped.
                drop(cell.replace(value));
            }
        });
        self.send(change, Changes::set)
    }

    fn send(
        &self,
        change: Change,
        put: fn(&mut Changes, u64, Key, Change) -> Sent,
    ) -> Result<(), StateError> {
        // Another thread finds no engine, so its changes go on during a run.
        let engines = [find(self.application), current()];
        if engines.iter().flatten().any(|engine| engine.is_running()) {
            return Err(StateError::ViewRun);
        }
        let (result, unkept, wake) = {
            let mut ready = lock(&self.ready);
            if ready.closed || self.is_closed() {
                (Err(StateError::Closed), Some(change), None)
            } else {
                match put(&mut ready.changes, self.sender, self.slot, change) {
                    Ok(replaced) => (Ok(()), replaced, ready.wake.clone()),
                    Err(refused) => (Err(StateError::Full), Some(refused), None),
                }
            }
        };
        if let Some(wake) = wake {
            // The loop is gone: the change waits for another one.
            let _ = wake.wake();
        }
        // Unlocked, so its destructor may send again.
        drop(unkept);
        result
    }
}

impl<T: 'static> State<T> {
    /// A sender of changes for another thread.
    pub fn try_remote(&self) -> Result<Remote<T>, StateError> {
        let (application, slot) = (self.id().application(), self.id().key());
        let engine = access(application)?;
        let alive = engine.alive(slot)?;
        Ok(Remote {
            application,
            ready: Arc::clone(&engine.ready),
            sender: next_sender(),
            slot,
            alive,
            value: PhantomData,
        })
    }

    /// A sender of changes for another thread.
    #[track_caller]
    pub fn remote(&self) -> Remote<T> {
        expect(self.try_remote())
    }
}

impl Inner {
    /// Apply a limited number of the waiting changes. One whose state is gone
    /// is dropped without running.
    pub(super) fn apply_changes(&self) {
        for _ in 0..CHANGES_PER_TURN {
            let next = lock(&self.ready).changes.pop();
            let Some((slot, change)) = next else {
                break;
            };
            match self.value(slot) {
                Ok(value) => {
                    self.changed(slot);
                    // A panic ends this change only.
                    let _ = contain(|| change(value.as_ref()));
                    // The owner may have closed: then this drops the value.
                    discard(value);
                }
                Err(_) => discard(change),
            }
        }
    }
}
