//! Resources: data that loads by itself, for a view or the application.
//!
//! A resource is a slot of its view, as a state is, so reads are recorded and
//! it is freed in the same way. A run only declares it. What it asks for
//! happens when the run is applied ([`Declared::commit`]).

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::future::{poll_fn, Future};
use std::marker::PhantomData;
use std::pin::Pin;
use std::rc::Rc;
use std::task::Poll;

use super::engine::{access, contain, discard, Inner, Key};
use super::handle::{expect, StateError};
use super::task::BoxFuture;

/// Why the last request of a [`Resource`] gave no value.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ResourceError<E> {
    /// Its future returned this error.
    #[error("{0}")]
    Failed(E),
    /// It panicked, with this text. With `panic=abort`, the default for
    /// `wasm32-unknown-unknown`, a panic ends the whole program instead.
    #[error("the request panicked: {0}")]
    Panicked(String),
}

/// What a resource shows. No borrow of it is held while application code runs.
struct Content<T, E> {
    loading: bool,
    value: Option<Rc<T>>,
    error: Option<Rc<ResourceError<E>>>,
}

impl<T, E> Clone for Content<T, E> {
    fn clone(&self) -> Self {
        Self {
            loading: self.loading,
            value: self.value.clone(),
            error: self.error.clone(),
        }
    }
}

impl<T, E> Content<T, E> {
    /// The first request for a key.
    fn first() -> Self {
        Self {
            loading: true,
            value: None,
            error: None,
        }
    }

    fn is_same(&self, other: &Self) -> bool {
        fn same<T>(a: &Option<Rc<T>>, b: &Option<Rc<T>>) -> bool {
            match (a, b) {
                (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
        }
        self.loading == other.loading
            && same(&self.value, &other.value)
            && same(&self.error, &other.error)
    }
}

type Loading<T, E> = Pin<Box<dyn Future<Output = Result<T, E>>>>;
type Load<T, E> = Rc<dyn Fn() -> Loading<T, E>>;

/// The slot's value.
struct Loader<T, E> {
    owner: Key,
    content: RefCell<Content<T, E>>,
    /// Counts the requests. Only the latest one may deliver.
    request: Cell<u64>,
    task: Cell<Option<Key>>,
    /// The key and the function of the last applied run.
    key: RefCell<Rc<dyn Any>>,
    load: RefCell<Load<T, E>>,
}

impl<T: 'static, E: 'static> Loader<T, E> {
    fn find(engine: &Inner, slot: Key) -> Result<Rc<Self>, StateError> {
        let value = engine.value(slot)?;
        value.downcast().map_err(|_| StateError::Closed)
    }

    /// Show `content`, and run the views again that read the old one, except
    /// those in `seen`.
    fn show(
        &self,
        engine: &Inner,
        slot: Key,
        content: Content<T, E>,
        seen: &dyn Fn(Key) -> bool,
    ) -> Content<T, E> {
        let old = self.content.replace(content);
        if !old.is_same(&self.content.borrow()) {
            engine.changed_except(slot, seen);
        }
        old
    }

    /// End the running request, whose result no longer counts.
    fn stop(&self, engine: &Inner) {
        self.request.set(self.request.get() + 1);
        if let Some(task) = self.task.take() {
            engine.cancel(task);
        }
    }

    /// Start a request that takes the place of the running one.
    fn start(&self, engine: &Inner, slot: Key, content: Content<T, E>, seen: &dyn Fn(Key) -> bool) {
        let old = self.show(engine, slot, content, seen);
        let request = self.request.get() + 1;
        self.request.set(request);
        let load = Rc::clone(&self.load.borrow());
        let future = run(engine.id, slot, request, load);
        let task = match engine.spawn(self.owner, None, future, &Rc::default()) {
            Ok(task) => Some(task),
            Err(future) => {
                discard(future);
                None
            }
        };
        // Last, because dropping the old request is application code.
        if let Some(stopped) = self.task.replace(task) {
            engine.cancel(stopped);
        }
        discard(old);
    }
}

/// One request, from the call of `load` to the delivery of its result.
fn run<T: 'static, E: 'static>(
    application: u64,
    slot: Key,
    request: u64,
    load: Load<T, E>,
) -> BoxFuture {
    let mut load = Some(load);
    let mut loading: Option<Loading<T, E>> = None;
    let result = poll_fn(move |context| {
        let polled = contain(|| {
            let loading = loading.get_or_insert_with(|| {
                let load = load.as_ref().expect("a request that has not ended");
                load()
            });
            loading.as_mut().poll(context)
        });
        let result = match polled {
            Ok(Poll::Pending) => return Poll::Pending,
            Ok(Poll::Ready(result)) => result.map_err(ResourceError::Failed),
            Err(text) => Err(ResourceError::Panicked(text)),
        };
        // Here, so that a panic in a destructor does not lose the result.
        discard((loading.take(), load.take()));
        Poll::Ready(result)
    });
    Box::pin(async move { deliver(application, slot, request, result.await) })
}

fn deliver<T: 'static, E: 'static>(
    application: u64,
    slot: Key,
    request: u64,
    result: Result<T, ResourceError<E>>,
) {
    let found = access(application).and_then(|engine| {
        let loader = Loader::<T, E>::find(&engine, slot)?;
        Ok((engine, loader))
    });
    let (engine, loader) = match found {
        Ok(found) if found.1.request.get() == request => found,
        _ => return discard(result),
    };
    loader.task.set(None);
    let content = match result {
        Ok(value) => Content {
            loading: false,
            value: Some(Rc::new(value)),
            error: None,
        },
        Err(error) => Content {
            loading: false,
            value: loader.content.borrow().value.clone(),
            error: Some(Rc::new(error)),
        },
    };
    discard(loader.show(&engine, slot, content, &|_| false));
}

/// Tells the declarations of a view apart by their types.
pub(crate) struct Kind<K, T, E>(PhantomData<(K, T, E)>);

/// A resource that a run has declared, until the run is applied or discarded.
pub(crate) struct Declared {
    pub(crate) view: Key,
    pub(crate) slot: Key,
    /// It is new, or its key is, so the run reads it as loading.
    pub(crate) starts: bool,
    /// The views that read it in this run before it was declared.
    pub(crate) early: HashSet<Key>,
    commit: Box<Commit>,
}

type Commit = dyn FnOnce(&Inner, &dyn Fn(Key) -> bool);

impl Declared {
    /// Take over the key and the function of the applied run, and start the
    /// request if there is one. The views in `ran` were part of the run.
    pub(crate) fn commit(self, engine: &Inner, ran: &HashSet<Key>) {
        let early = self.early;
        (self.commit)(engine, &|view| {
            ran.contains(&view) && !early.contains(&view)
        });
    }
}

/// Declare a resource of `view`, whose slot is `kept` since the last run.
pub(crate) fn declare<K, T, E, F>(
    engine: &Inner,
    view: Key,
    kept: Option<Key>,
    key: K,
    load: impl Fn(K) -> F + 'static,
) -> Result<(Resource<T, E>, Declared), StateError>
where
    K: Clone + Eq + 'static,
    T: 'static,
    E: 'static,
    F: Future<Output = Result<T, E>> + 'static,
{
    let key = Rc::new(key);
    let given = Rc::clone(&key);
    let load: Load<T, E> = Rc::new(move || Box::pin(load(K::clone(&given))));
    let (slot, loader, starts) = match kept {
        Some(slot) => {
            let loader = Loader::<T, E>::find(engine, slot)?;
            let old = Rc::clone(&loader.key.borrow());
            let same = old.downcast_ref::<K>().is_some_and(|old| *old == *key);
            (slot, loader, !same)
        }
        None => {
            let loader = Rc::new(Loader {
                owner: view,
                content: RefCell::new(Content::first()),
                request: Cell::new(0),
                task: Cell::new(None),
                key: RefCell::new(Rc::clone(&key) as Rc<dyn Any>),
                load: RefCell::new(Rc::clone(&load)),
            });
            let value: Rc<dyn Any> = Rc::clone(&loader) as Rc<dyn Any>;
            (engine.insert(view, value)?.key(), loader, true)
        }
    };
    let commit = move |engine: &Inner, seen: &dyn Fn(Key) -> bool| {
        let old_key = loader.key.replace(key);
        let old_load = loader.load.replace(load);
        if starts {
            loader.start(engine, slot, Content::first(), seen);
        }
        discard(old_key);
        discard(old_load);
    };
    let declared = Declared {
        view,
        slot,
        starts,
        early: HashSet::new(),
        commit: Box::new(commit),
    };
    Ok((Resource::new(engine.id, slot), declared))
}

/// A resource of an owner that runs no view: it is committed at once, and its
/// request waits, as every task does, for the loop.
pub(crate) fn of_owner<T, E, F>(
    engine: &Inner,
    owner: Key,
    load: impl Fn() -> F + 'static,
) -> Result<Resource<T, E>, StateError>
where
    T: 'static,
    E: 'static,
    F: Future<Output = Result<T, E>> + 'static,
{
    let (resource, declared) = declare(engine, owner, None, (), move |()| load())?;
    declared.commit(engine, &HashSet::new());
    Ok(resource)
}

/// A handle of data that loads by itself, from
/// [`Cx::resource`](crate::application::Cx::resource) or
/// [`Application::resource`](crate::application::Application::resource).
///
/// It is `Copy` and stays on the interface thread. A view that reads it runs
/// again when it changes. It ends with the application, view or component that
/// declared it;
/// a handle used later panics, except for [`cancel`](Self::cancel) and the
/// `try_` forms.
pub struct Resource<T, E> {
    application: u64,
    slot: Key,
    content: PhantomData<*const (T, E)>,
}

impl<T, E> Clone for Resource<T, E> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T, E> Copy for Resource<T, E> {}

impl<T, E> std::fmt::Debug for Resource<T, E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Resource")
            .field("application", &self.application)
            .field("index", &self.slot.index)
            .field("generation", &self.slot.generation)
            .finish()
    }
}

impl<T: 'static, E: 'static> Resource<T, E> {
    fn new(application: u64, slot: Key) -> Self {
        Self {
            application,
            slot,
            content: PhantomData,
        }
    }

    fn content(&self) -> Result<Content<T, E>, StateError> {
        let engine = access(self.application)?;
        let loader = Loader::<T, E>::find(&engine, self.slot)?;
        engine.record_read(self.slot);
        if engine.starts_in_run(self.slot) {
            return Ok(Content::first());
        }
        let content = loader.content.borrow().clone();
        Ok(content)
    }

    /// Whether a request is running or about to start.
    #[track_caller]
    pub fn loading(&self) -> bool {
        expect(self.content()).loading
    }

    /// A copy of the last value. It stays during a [`reload`](Self::reload),
    /// also when that fails, and goes when the key changes.
    #[track_caller]
    pub fn value(&self) -> Option<T>
    where
        T: Clone,
    {
        self.read(|value| value.cloned())
    }

    /// A copy of the error, if the last request that ended gave one.
    #[track_caller]
    pub fn error(&self) -> Option<ResourceError<E>>
    where
        E: Clone,
    {
        let error = expect(self.content()).error;
        error.map(|error| ResourceError::clone(&error))
    }

    /// Call `read` with the last value, as [`value`](Self::value) gives it.
    #[track_caller]
    pub fn read<R>(&self, read: impl FnOnce(Option<&T>) -> R) -> R {
        expect(self.try_read(read))
    }

    /// [`read`](Self::read) for a handle that may outlive its owner.
    pub fn try_read<R>(&self, read: impl FnOnce(Option<&T>) -> R) -> Result<R, StateError> {
        let content = self.content()?;
        Ok(read(content.value.as_deref()))
    }

    /// Start a new request with the key and the function of the last applied
    /// run. It takes the place of a running one. Not while a view runs, where
    /// it is refused as [`Cx::spawn`](crate::application::Cx::spawn) is.
    #[track_caller]
    pub fn reload(&self) {
        match self.try_reload() {
            Err(StateError::ViewRun) => {}
            result => expect(result),
        }
    }

    /// [`reload`](Self::reload) for a handle that may outlive its owner.
    pub fn try_reload(&self) -> Result<(), StateError> {
        let engine = access(self.application)?;
        if let Some(run) = engine.run.borrow_mut().as_mut() {
            run.refuse(None);
            return Err(StateError::ViewRun);
        }
        let loader = Loader::<T, E>::find(&engine, self.slot)?;
        let content = Content {
            loading: true,
            ..loader.content.borrow().clone()
        };
        loader.start(&engine, self.slot, content, &|_| false);
        Ok(())
    }

    /// Stop the running request, if there is one. The last value and error
    /// stay. Not while a view runs, where it is refused.
    pub fn cancel(&self) {
        let Ok(engine) = access(self.application) else {
            return;
        };
        if let Some(run) = engine.run.borrow_mut().as_mut() {
            run.refuse(None);
            return;
        }
        let Ok(loader) = Loader::<T, E>::find(&engine, self.slot) else {
            return;
        };
        let content = Content {
            loading: false,
            ..loader.content.borrow().clone()
        };
        discard(loader.show(&engine, self.slot, content, &|_| false));
        loader.stop(&engine);
    }
}
