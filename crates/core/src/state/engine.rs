//! The engine under the typed handles: owners, value slots and the task table.
//!
//! No borrow of the engine and no lock is held while application code runs,
//! and dropping anything that came from outside is application code.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use super::handle::{Scope, StateError, StateId};
use super::remote::{Change, Changes, Limits};
use super::task::{lock, BoxFuture, Ready, TaskEntry, TaskError};
use crate::platform::WakeHandle;

/// A place in an [`Arena`]. The generation tells a reused place apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct Key {
    pub(super) index: u32,
    pub(super) generation: u32,
}

impl Key {
    /// Never live: generations start at 1.
    pub(super) const NONE: Self = Self {
        index: 0,
        generation: 0,
    };
}

struct Entry<T> {
    generation: u32,
    value: Option<T>,
}

pub(super) struct Arena<T> {
    entries: Vec<Entry<T>>,
    free: Vec<u32>,
    live: usize,
}

impl<T> Default for Arena<T> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            free: Vec::new(),
            live: 0,
        }
    }
}

impl<T> Arena<T> {
    pub(super) fn insert_with(&mut self, value: impl FnOnce(Key) -> T) -> Key {
        let index = self.free.pop().unwrap_or_else(|| {
            let index = u32::try_from(self.entries.len()).expect("fewer than 2^32 places");
            self.entries.push(Entry {
                generation: 1,
                value: None,
            });
            index
        });
        let entry = &mut self.entries[index as usize];
        let key = Key {
            index,
            generation: entry.generation,
        };
        entry.value = Some(value(key));
        self.live += 1;
        key
    }

    fn entry(&mut self, key: Key) -> Option<&mut Entry<T>> {
        self.entries
            .get_mut(key.index as usize)
            .filter(|entry| entry.generation == key.generation)
    }

    pub(super) fn get(&self, key: Key) -> Option<&T> {
        self.entries
            .get(key.index as usize)
            .filter(|entry| entry.generation == key.generation)?
            .value
            .as_ref()
    }

    pub(super) fn get_mut(&mut self, key: Key) -> Option<&mut T> {
        self.entry(key)?.value.as_mut()
    }

    pub(super) fn remove(&mut self, key: Key) -> Option<T> {
        let entry = self.entry(key)?;
        let value = entry.value.take()?;
        // A place whose generation would wrap is not used again.
        if let Some(next) = entry.generation.checked_add(1) {
            entry.generation = next;
            self.free.push(key.index);
        }
        self.live -= 1;
        Some(value)
    }

    fn is_empty(&self) -> bool {
        self.live == 0
    }
}

#[derive(Default)]
pub(super) struct Owner {
    parent: Option<Key>,
    children: BTreeSet<Key>,
    slots: BTreeSet<Key>,
    pub(super) tasks: BTreeSet<Key>,
    /// Cleared when the owner closes. Other threads read it.
    alive: Arc<AtomicBool>,
}

struct Slot {
    value: Rc<dyn Any>,
    /// The flag of its owner.
    alive: Arc<AtomicBool>,
}

/// What closing owners took out, to be dropped after the engine is released.
#[derive(Default)]
struct Removed {
    futures: Vec<BoxFuture>,
    changes: Vec<Change>,
    values: Vec<Rc<dyn Any>>,
}

#[derive(Default)]
pub(super) struct Core {
    pub(super) owners: Arena<Owner>,
    slots: Arena<Slot>,
    pub(super) tasks: Arena<TaskEntry>,
}

impl Core {
    fn add_owner(&mut self, parent: Option<Key>) -> Key {
        let key = self.owners.insert_with(|_| Owner {
            parent,
            alive: Arc::new(AtomicBool::new(true)),
            ..Owner::default()
        });
        if let Some(parent) = parent.and_then(|parent| self.owners.get_mut(parent)) {
            parent.children.insert(key);
        }
        key
    }

    pub(super) fn remove_task(&mut self, key: Key) -> Option<TaskEntry> {
        let task = self.tasks.remove(key)?;
        if let Some(owner) = self.owners.get_mut(task.owner) {
            owner.tasks.remove(&key);
        }
        Some(task)
    }

    fn remove_owner(&mut self, key: Key) -> Removed {
        // Parents come before their children here, so walk it backwards.
        let mut tree = vec![key];
        let mut next = 0;
        while let Some(&key) = tree.get(next) {
            if let Some(owner) = self.owners.get(key) {
                tree.extend(&owner.children);
            }
            next += 1;
        }
        let mut removed = Removed::default();
        for &key in tree.iter().rev() {
            let Some(owner) = self.owners.remove(key) else {
                continue;
            };
            owner.alive.store(false, Ordering::SeqCst);
            if let Some(parent) = owner.parent.and_then(|parent| self.owners.get_mut(parent)) {
                parent.children.remove(&key);
            }
            for task in owner.tasks {
                let task = self.tasks.remove(task);
                removed
                    .futures
                    .extend(task.and_then(|task| task.end(Err(TaskError::Closed))));
            }
            let values = owner
                .slots
                .iter()
                .filter_map(|&slot| Some(self.slots.remove(slot)?.value));
            removed.values.extend(values);
        }
        removed
    }
}

thread_local! {
    /// How a `Copy` handle finds its engine. It keeps nothing alive.
    static ENGINES: RefCell<HashMap<u64, Weak<Inner>>> = RefCell::default();
    /// The application whose code is running.
    static CURRENT: Cell<Option<u64>> = const { Cell::new(None) };
}

/// Restores the previous current application, also on unwind.
pub(crate) struct Current(Option<u64>);

impl Drop for Current {
    fn drop(&mut self) {
        let _ = CURRENT.try_with(|current| current.set(self.0));
    }
}

/// Make `application` current until the guard is dropped.
pub(crate) fn enter(application: u64) -> Current {
    Current(
        CURRENT
            .try_with(|current| current.replace(Some(application)))
            .ok()
            .flatten(),
    )
}

fn check_current(application: u64) -> Result<(), StateError> {
    match CURRENT.try_with(Cell::get).ok().flatten() {
        Some(current) if current != application => Err(StateError::OtherApplication),
        _ => Ok(()),
    }
}

/// The engine of `application`, for teardown, which any code may ask for.
pub(super) fn find(application: u64) -> Option<Rc<Inner>> {
    ENGINES
        .try_with(|engines| engines.borrow().get(&application).and_then(Weak::upgrade))
        .ok()
        .flatten()
}

/// The engine of `application`, for a handle that is used.
pub(super) fn access(application: u64) -> Result<Rc<Inner>, StateError> {
    check_current(application)?;
    find(application).ok_or(StateError::Closed)
}

/// Run application code and keep its panic. In the browser the text is that of
/// the page's error, and what the code held is never dropped.
pub(crate) fn contain<R>(run: impl FnOnce() -> R) -> Result<R, String> {
    #[cfg(target_arch = "wasm32")]
    {
        // A guard in the stopped code does not restore it.
        let _current = Current(CURRENT.try_with(Cell::get).ok().flatten());
        super::trap::catch(run).map_err(|error| super::trap::report(&error))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::panic::{catch_unwind, AssertUnwindSafe};

        catch_unwind(AssertUnwindSafe(run)).map_err(|payload| {
            let text = payload
                .downcast_ref::<&str>()
                .map(|text| (*text).to_string())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "a value that is not text".to_string());
            // The payload's destructor is application code too.
            if let Err(again) = catch_unwind(AssertUnwindSafe(|| drop(payload))) {
                std::mem::forget(again);
            }
            text
        })
    }
}

/// Drop something of the application's, so that a panic in its destructor
/// does not skip the drops that follow.
pub(crate) fn discard<T>(item: T) {
    let _ = contain(move || drop(item));
}

/// Give up a future whose poll panicked.
pub(super) fn abandon(future: BoxFuture) {
    // Nothing unwound it in the browser: it still counts as waiting where it was
    // before the poll, and dropping it would drop again what the poll consumed.
    #[cfg(target_arch = "wasm32")]
    std::mem::forget(future);
    #[cfg(not(target_arch = "wasm32"))]
    discard(future);
}

pub(super) struct Inner {
    pub(super) id: u64,
    root: Key,
    pub(super) core: RefCell<Core>,
    pub(super) ready: Arc<Mutex<Ready>>,
    /// A turn is running, so another one inside it does nothing.
    pub(super) turning: Cell<bool>,
}

impl Inner {
    pub(super) fn child(&self, owner: Key) -> Option<Key> {
        let mut core = self.core.borrow_mut();
        core.owners.get(owner)?;
        Some(core.add_owner(Some(owner)))
    }

    pub(super) fn has_owner(&self, owner: Key) -> bool {
        self.core.borrow().owners.get(owner).is_some()
    }

    pub(super) fn insert(&self, owner: Key, value: Rc<dyn Any>) -> Result<StateId, StateError> {
        let mut core = self.core.borrow_mut();
        let Some(alive) = core.owners.get(owner).map(|owner| Arc::clone(&owner.alive)) else {
            drop(core);
            drop(value);
            return Err(StateError::Closed);
        };
        let key = core.slots.insert_with(|_| Slot { value, alive });
        if let Some(owner) = core.owners.get_mut(owner) {
            owner.slots.insert(key);
        }
        Ok(StateId::from_key(self.id, key))
    }

    pub(super) fn value(&self, key: Key) -> Result<Rc<dyn Any>, StateError> {
        let core = self.core.borrow();
        let value = core.slots.get(key).map(|slot| Rc::clone(&slot.value));
        value.ok_or(StateError::Closed)
    }

    /// The flag that says whether a state's owner is open.
    pub(super) fn alive(&self, key: Key) -> Result<Arc<AtomicBool>, StateError> {
        let core = self.core.borrow();
        let alive = core.slots.get(key).map(|slot| Arc::clone(&slot.alive));
        alive.ok_or(StateError::Closed)
    }

    fn replace(&self, key: Key, value: Rc<dyn Any>) -> Result<Rc<dyn Any>, StateError> {
        let mut core = self.core.borrow_mut();
        let Some(slot) = core.slots.get_mut(key) else {
            drop(core);
            drop(value);
            return Err(StateError::Closed);
        };
        Ok(std::mem::replace(&mut slot.value, value))
    }

    /// Close an owner and everything under it.
    pub(super) fn close_owner(&self, owner: Key) {
        let removed = {
            let mut core = self.core.borrow_mut();
            let changes = if owner == self.root {
                lock(&self.ready).close()
            } else {
                Vec::new()
            };
            let mut removed = core.remove_owner(owner);
            removed.changes = changes;
            removed
        };
        let _current = enter(self.id);
        removed.futures.into_iter().for_each(discard);
        removed.changes.into_iter().for_each(discard);
        removed.values.into_iter().for_each(discard);
    }
}

/// The states and tasks of one application, without the types of its values.
///
/// [`Application`](crate::application::Application) has one. A host that has no
/// [`Platform`](crate::platform::Platform) makes its own, attaches its wake
/// handle and calls [`turn`](Self::turn) after each wake. Dropping the engine
/// closes it.
pub struct Engine {
    inner: Rc<Inner>,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

impl Engine {
    /// An engine with its application's root owner and nothing else.
    pub fn new() -> Self {
        Self::with_limits(Limits::default())
    }

    /// [`new`](Self::new) with other limits of waiting changes. Provisional, as
    /// [`Limits`] is.
    pub fn with_limits(limits: Limits) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let mut core = Core::default();
        let root = core.add_owner(None);
        let inner = Rc::new(Inner {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            root,
            core: RefCell::new(core),
            ready: Arc::new(Mutex::new(Ready::new(Changes::new(limits)))),
            turning: Cell::new(false),
        });
        let _ = ENGINES.try_with(|engines| {
            engines.borrow_mut().insert(inner.id, Rc::downgrade(&inner));
        });
        Self { inner }
    }

    /// The application's id, never used again in this process.
    pub fn id(&self) -> u64 {
        self.inner.id
    }

    /// The application's root owner.
    pub fn scope(&self) -> Scope {
        Scope::new(self.inner.id, self.inner.root)
    }

    /// Wake the loop through `wake` from now on, and now if work waits.
    pub fn attach(&self, wake: WakeHandle) {
        let waiting = lock(&self.inner.ready).attach(wake);
        if let Some(wake) = waiting {
            // The loop is gone: nothing can run the work.
            let _ = wake.wake();
        }
    }

    /// Do a limited amount of the waiting work, and wake the loop again if
    /// some is left.
    pub fn turn(&self) {
        self.inner.turn();
    }

    /// Close the root owner, and with it every state and task.
    pub fn close(&self) {
        self.inner.close_owner(self.inner.root);
    }

    /// Keep `value` for `owner`. On an error the value is dropped.
    pub fn insert(&self, owner: Scope, value: Rc<dyn Any>) -> Result<StateId, StateError> {
        self.check(owner.application())?;
        self.inner.insert(owner.key(), value)
    }

    /// The value of a live state.
    pub fn get(&self, id: StateId) -> Result<Rc<dyn Any>, StateError> {
        self.check(id.application())?;
        self.inner.value(id.key())
    }

    /// Put `value` in a live state and return the old one. On an error the
    /// new value is dropped.
    pub fn replace(&self, id: StateId, value: Rc<dyn Any>) -> Result<Rc<dyn Any>, StateError> {
        self.check(id.application())?;
        self.inner.replace(id.key(), value)
    }

    fn check(&self, application: u64) -> Result<(), StateError> {
        if application != self.inner.id {
            return Err(StateError::OtherApplication);
        }
        check_current(self.inner.id)
    }

    /// Whether the application has no state and no task.
    pub(crate) fn is_empty(&self) -> bool {
        let core = self.inner.core.borrow();
        core.slots.is_empty() && core.tasks.is_empty()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.close();
        let _ = ENGINES.try_with(|engines| engines.borrow_mut().remove(&self.inner.id));
    }
}

impl std::fmt::Debug for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Engine")
            .field("id", &self.inner.id)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::{Arena, Key};

    #[test]
    fn a_place_is_reused_under_a_new_generation_and_retired_before_it_wraps() {
        let mut arena = Arena::default();
        let first = arena.insert_with(|_| 1);
        arena.remove(first);
        let second = arena.insert_with(|_| 2);
        assert_eq!(second.index, first.index);
        assert_eq!(arena.get(first), None);

        arena.entries[0].generation = u32::MAX;
        let last = Key {
            index: 0,
            generation: u32::MAX,
        };
        assert_eq!(arena.remove(last), Some(2));
        assert_eq!(arena.get(last), None);
        assert_eq!(arena.insert_with(|_| 3).index, 1);
    }
}
