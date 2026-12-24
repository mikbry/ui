//! The typed handles of a state and of an owner.

use std::any::Any;
use std::cell::RefCell;
use std::future::Future;
use std::marker::PhantomData;
use std::rc::Rc;

use super::engine::{access, contain, enter, find, Key};
use super::task::{self, Task};
use super::trap::{catch, resume};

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
}

/// Code run with [`Scope::run`] panicked, and its owner is closed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the code panicked: {0}")]
pub struct Panicked(String);

impl Panicked {
    /// The panic's text, or in the browser that of the page's error.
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
pub(super) fn expect<R>(result: Result<R, StateError>) -> R {
    match result {
        Ok(value) => value,
        Err(error) => panic!("{error}"),
    }
}

impl<T> State<T> {
    pub(super) fn id(&self) -> StateId {
        self.id
    }
}

impl<T: 'static> State<T> {
    // The engine is released before the value is borrowed.
    fn cell(&self) -> Result<Rc<RefCell<T>>, StateError> {
        let value = access(self.id.application)?.value(self.id.key)?;
        value.downcast().map_err(|_| StateError::Closed)
    }

    /// Call `read` with the value.
    pub fn try_read<R>(&self, read: impl FnOnce(&T) -> R) -> Result<R, StateError> {
        let cell = self.cell()?;
        let value = cell.try_borrow().map_err(|_| StateError::AlreadyBorrowed)?;
        // A panic releases the value in the browser too.
        let result = catch(|| read(&value));
        drop(value);
        drop(cell);
        Ok(resume(result))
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
        let cell = self.cell()?;
        let mut value = cell
            .try_borrow_mut()
            .map_err(|_| StateError::AlreadyBorrowed)?;
        let result = catch(|| update(&mut value));
        drop(value);
        drop(cell);
        Ok(resume(result))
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
    pub(super) fn new(application: u64, owner: Key) -> Self {
        Self {
            application,
            owner,
            local: PhantomData,
        }
    }

    pub(super) fn application(self) -> u64 {
        self.application
    }

    pub(super) fn key(self) -> Key {
        self.owner
    }

    /// A state of this owner. On an error the value is dropped.
    pub fn try_state<T: 'static>(&self, value: T) -> Result<State<T>, StateError> {
        let value: Rc<dyn Any> = Rc::new(RefCell::new(value));
        let id = access(self.application)?.insert(self.owner, value)?;
        Ok(State {
            id,
            value: PhantomData,
        })
    }

    /// A state of this owner.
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
    /// from the start when this owner is closed, or when another application's
    /// code asks for it.
    pub fn child(&self) -> Scope {
        let child = access(self.application)
            .ok()
            .and_then(|engine| engine.child(self.owner));
        Scope::new(self.application, child.unwrap_or(Key::NONE))
    }

    /// Stop the owner's tasks and free its states, children first. It may be
    /// called from anywhere on the interface thread.
    pub fn close(&self) {
        if let Some(engine) = find(self.application) {
            engine.close_owner(self.owner);
        }
    }

    /// Whether the owner is gone.
    pub fn is_closed(&self) -> bool {
        find(self.application).is_none_or(|engine| !engine.has_owner(self.owner))
    }

    /// Run code for this owner, with its application current. A panic closes
    /// this owner and no other. In the browser, what the code held is then never
    /// dropped.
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
