//! The typed handles of a state and of an owner.

use std::cell::RefCell;
use std::future::Future;
use std::marker::PhantomData;
use std::rc::Rc;

use super::engine::{access, contain, enter, find, Inner, Key};
use super::task::{self, Task};

/// Why a state or an owner cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum StateError {
    /// The owner is gone.
    #[error("the owner is closed, so use a handle whose owner is still open")]
    Closed,
    /// A limit of waiting changes is reached.
    #[error("too many changes are waiting, so send again after the application has caught up")]
    Full,
    /// The handle is used while another application is running.
    #[error("the handle belongs to another application, so use it only in its own")]
    OtherApplication,
    /// The state is in use by an enclosing `read` or `update`.
    #[error("the state is already borrowed, so change it after that read or update returns")]
    AlreadyBorrowed,
    /// A view changes a state, makes one beside its `Cx`, or starts or cancels
    /// work, while it runs.
    #[error(
        "a view is running, so declare its states with `cx.state`, and change states and start or \
         cancel work in a handler or a task"
    )]
    ViewRun,
    /// A call that belongs to a view's run is made outside of it.
    #[error(
        "no run of this `Cx` is going on, so use it only in the view function it was given to"
    )]
    OutsideViewRun,
}

/// Code run with [`Scope::run`] panicked, and its owner is closed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the code panicked: {0}")]
pub struct Panicked(String);

impl Panicked {
    /// The panic's text.
    pub fn message(&self) -> &str {
        &self.0
    }
}

/// Names a value in an [`Engine`](super::Engine), without its type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StateId {
    application: u64,
    key: Key,
}

impl StateId {
    /// An id from its parts. A generation of 0 is never live.
    pub fn new(application: u64, index: u32, generation: u32) -> Self {
        Self::from_key(application, Key { index, generation })
    }

    pub(super) fn from_key(application: u64, key: Key) -> Self {
        Self { application, key }
    }

    /// The application's id.
    pub fn application(self) -> u64 {
        self.application
    }

    /// The place of the value.
    pub fn index(self) -> u32 {
        self.key.index
    }

    /// Which use of that place this is.
    pub fn generation(self) -> u32 {
        self.key.generation
    }

    pub(super) fn key(self) -> Key {
        self.key
    }
}

/// A handle of a value with one owner.
///
/// It is `Copy`, whatever `T` is. It stays on the interface thread:
///
/// ```
/// # use mikui_core::application::Application;
/// let app = Application::new();
/// let count = app.state(0);
/// std::thread::spawn(move || ()).join().unwrap();
/// count.set(1);
/// ```
///
/// ```compile_fail,E0277
/// # use mikui_core::application::Application;
/// let app = Application::new();
/// let count = app.state(0);
/// std::thread::spawn(move || count.set(1)).join().unwrap();
/// ```
///
/// [`read`](Self::read), [`get`](Self::get), [`set`](Self::set) and
/// [`update`](Self::update) panic with the text of the [`StateError`]; the
/// `try_` forms return it.
pub struct State<T> {
    id: StateId,
    value: PhantomData<*const T>,
}

impl<T> Clone for State<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for State<T> {}

impl<T> std::fmt::Debug for State<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("State")
            .field("application", &self.id.application)
            .field("index", &self.id.key.index)
            .field("generation", &self.id.key.generation)
            .finish()
    }
}

#[track_caller]
pub(crate) fn expect<R>(result: Result<R, StateError>) -> R {
    match result {
        Ok(value) => value,
        Err(error) => panic!("{error}"),
    }
}

impl<T> State<T> {
    pub(super) fn id(&self) -> StateId {
        self.id
    }

    /// The handle of a state that is known to hold a `T`.
    pub(crate) fn from_parts(application: u64, key: Key) -> Self {
        Self {
            id: StateId::from_key(application, key),
            value: PhantomData,
        }
    }

    pub(crate) fn key(&self) -> Key {
        self.id.key
    }
}

impl<T: 'static> State<T> {
    /// A new state of `owner`, also during a run, which then has to free it.
    pub(crate) fn insert(engine: &Inner, owner: Key, value: T) -> Result<Self, StateError> {
        let id = engine.insert(owner, Rc::new(RefCell::new(value)))?;
        Ok(Self {
            id,
            value: PhantomData,
        })
    }

    // The engine is released before the value is borrowed.
    fn cell(&self, engine: &Inner) -> Result<Rc<RefCell<T>>, StateError> {
        let value = engine.value(self.id.key)?;
        value.downcast().map_err(|_| StateError::Closed)
    }

    /// Call `read` with the value.
    pub fn try_read<R>(&self, read: impl FnOnce(&T) -> R) -> Result<R, StateError> {
        let engine = access(self.id.application)?;
        let cell = self.cell(&engine)?;
        let value = cell.try_borrow().map_err(|_| StateError::AlreadyBorrowed)?;
        engine.record_read(self.id.key);
        let result = read(&value);
        drop(value);
        Ok(result)
    }

    /// Call `read` with the value.
    #[track_caller]
    pub fn read<R>(&self, read: impl FnOnce(&T) -> R) -> R {
        expect(self.try_read(read))
    }

    /// A copy of the value.
    pub fn try_get(&self) -> Result<T, StateError>
    where
        T: Clone,
    {
        self.try_read(T::clone)
    }

    /// A copy of the value.
    #[track_caller]
    pub fn get(&self) -> T
    where
        T: Clone,
    {
        expect(self.try_get())
    }

    /// Call `update` with the value, to change it.
    pub fn try_update<R>(&self, update: impl FnOnce(&mut T) -> R) -> Result<R, StateError> {
        let engine = access(self.id.application)?;
        engine.check_no_run()?;
        let cell = self.cell(&engine)?;
        let mut value = cell
            .try_borrow_mut()
            .map_err(|_| StateError::AlreadyBorrowed)?;
        // Before `update`, which may panic after it has changed something.
        engine.changed(self.id.key);
        let result = update(&mut value);
        drop(value);
        Ok(result)
    }

    /// Call `update` with the value, to change it.
    #[track_caller]
    pub fn update<R>(&self, update: impl FnOnce(&mut T) -> R) -> R {
        expect(self.try_update(update))
    }

    /// Replace the value. The old one is dropped after the change.
    pub fn try_set(&self, value: T) -> Result<(), StateError> {
        let old = self.try_update(|slot| std::mem::replace(slot, value))?;
        drop(old);
        Ok(())
    }

    /// Replace the value. The old one is dropped after the change.
    #[track_caller]
    pub fn set(&self, value: T) {
        expect(self.try_set(value));
    }
}

/// A handle of one owner: the application, a window or a component. It creates
/// the states and tasks that are freed with the owner.
#[derive(Clone, Copy)]
pub struct Scope {
    application: u64,
    owner: Key,
    local: PhantomData<*const ()>,
}

impl Scope {
    pub(crate) fn new(application: u64, owner: Key) -> Self {
        Self {
            application,
            owner,
            local: PhantomData,
        }
    }

    pub(crate) fn application(self) -> u64 {
        self.application
    }

    pub(crate) fn key(self) -> Key {
        self.owner
    }

    /// A state of this owner. On an error the value is dropped.
    ///
    /// It is refused while a view runs, whose own states come from
    /// [`Cx::state`](crate::application::Cx::state): a run that is thrown away
    /// would leave this one behind.
    pub fn try_state<T: 'static>(&self, value: T) -> Result<State<T>, StateError> {
        let engine = access(self.application)?;
        engine.check_no_run()?;
        State::insert(&engine, self.owner, value)
    }

    /// A state of this owner. Not while a view runs, see
    /// [`try_state`](Self::try_state).
    #[track_caller]
    pub fn state<T: 'static>(&self, value: T) -> State<T> {
        expect(self.try_state(value))
    }

    /// Run `future` on the interface thread while this owner lives. A refused
    /// future is dropped, and the returned task says why.
    pub fn spawn(&self, future: impl Future<Output = ()> + 'static) -> Task {
        task::spawn(self.application, self.owner, None, Box::pin(future))
    }

    /// [`spawn`](Self::spawn) under a name. It replaces the running task of the
    /// same name and owner.
    pub fn spawn_named(
        &self,
        name: impl Into<String>,
        future: impl Future<Output = ()> + 'static,
    ) -> Task {
        let name = name.into();
        task::spawn(self.application, self.owner, Some(name), Box::pin(future))
    }

    /// A new owner that is closed with this one, or earlier. It is closed
    /// from the start when this owner is closed, when another application's
    /// code asks for it, or while a view runs, where it is refused as
    /// [`close`](Self::close) is.
    pub fn child(&self) -> Scope {
        let child = access(self.application).ok().and_then(|engine| {
            if engine.refuses() {
                return None;
            }
            engine.child(self.owner)
        });
        Scope::new(self.application, child.unwrap_or(Key::NONE))
    }

    /// Stop the owner's tasks and free its states, children first. It may be
    /// called from anywhere on the interface thread, but not while a view runs,
    /// where it is refused as [`Cx::spawn`](crate::application::Cx::spawn) is.
    pub fn close(&self) {
        if let Some(engine) = find(self.application) {
            if !engine.refuses() {
                engine.close_owner(self.owner);
            }
        }
    }

    /// Whether the owner is gone.
    pub fn is_closed(&self) -> bool {
        find(self.application).is_none_or(|engine| !engine.has_owner(self.owner))
    }

    /// Run code for this owner, with its application current. A panic closes
    /// this owner and no other, in a build whose panics unwind. While a view
    /// runs, the owner stays open, as [`close`](Self::close) is refused. With
    /// `panic=abort`, the default for `wasm32-unknown-unknown`, it ends the
    /// whole program.
    pub fn run<R>(&self, run: impl FnOnce() -> R) -> Result<R, Panicked> {
        let _current = enter(self.application);
        contain(run).map_err(|text| {
            self.close();
            Panicked(text)
        })
    }
}

impl std::fmt::Debug for Scope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scope")
            .field("application", &self.application)
            .field("index", &self.owner.index)
            .field("generation", &self.owner.generation)
            .finish()
    }
}
