//! Deferred owner callbacks (#1181). A headless model calls its user callback
//! synchronously while the web projection's `RefCell` is mutably borrowed, so a
//! callback that reads the owner back would panic. The projection instead
//! replaces the model's callback with a queue push; the owner calls
//! [`Deferred::flush`] after committing and releasing its borrow, delivering the
//! same values in the same order, exactly once each.
use std::{
    cell::Cell,
    collections::VecDeque,
    rc::Rc,
    sync::{Arc, Mutex},
};

pub(crate) struct Deferred<T> {
    // Arc/Mutex only so the queue closure satisfies `Send + Sync` models.
    queue: Arc<Mutex<VecDeque<T>>>,
    callback: Option<Rc<dyn Fn(T)>>,
    held: Cell<u32>,
}

impl<T: Send + 'static> Deferred<T> {
    /// `user` is the callback taken out of the model. Returns the queueing
    /// callback to install in its place.
    pub(crate) fn new(user: Option<Rc<dyn Fn(T)>>) -> (Rc<Self>, impl Fn(T) + Send + Sync) {
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let push = queue.clone();
        let deferred = Rc::new(Self {
            queue,
            callback: user,
            held: Cell::new(0),
        });
        (deferred, move |value| {
            push.lock().unwrap().push_back(value);
        })
    }

    /// A composing owner (Date Picker) holds delivery while its own projection
    /// is borrowed: synchronous focus events can re-enter the inner component's
    /// listeners, which would otherwise flush too early. Drop the guard, then
    /// call [`Self::flush`] once the owner's borrow is released.
    pub(crate) fn hold(self: &Rc<Self>) -> Hold<T> {
        self.held.set(self.held.get() + 1);
        Hold(self.clone())
    }

    /// Deliver queued values. Call only while no projection borrow is held. A
    /// callback may re-enter the owner; values it queues are delivered in turn.
    pub(crate) fn flush(&self) {
        if self.held.get() > 0 {
            return;
        }
        loop {
            let next = self.queue.lock().unwrap().pop_front();
            let Some(value) = next else { return };
            if let Some(callback) = &self.callback {
                callback(value);
            }
        }
    }
}

pub(crate) struct Hold<T>(Rc<Deferred<T>>);
impl<T> Drop for Hold<T> {
    fn drop(&mut self) {
        self.0.held.set(self.0.held.get() - 1);
    }
}
