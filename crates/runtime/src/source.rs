//! Where in application code a node was made, in development builds.
//!
//! While a component is lowered, every node it allocates takes the location
//! entered here. Outside of that, a node takes its parent's. Release builds
//! keep nothing.

use std::marker::PhantomData;
use std::panic::Location;

#[cfg(debug_assertions)]
thread_local! {
    static ENTERED: std::cell::RefCell<Vec<Option<&'static Location<'static>>>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Leaves the location again when dropped.
pub struct Entered(PhantomData<*const ()>);

/// Give nodes allocated until the guard is dropped the location `at`; with
/// `None`, no location.
pub fn enter(at: Option<&'static Location<'static>>) -> Entered {
    #[cfg(debug_assertions)]
    let _ = ENTERED.try_with(|entered| entered.borrow_mut().push(at));
    #[cfg(not(debug_assertions))]
    let _ = at;
    Entered(PhantomData)
}

#[cfg(debug_assertions)]
impl Drop for Entered {
    fn drop(&mut self) {
        let _ = ENTERED.try_with(|entered| entered.borrow_mut().pop());
    }
}

/// The innermost location entered, if any was.
#[cfg(debug_assertions)]
pub(crate) fn current() -> Option<Option<&'static Location<'static>>> {
    ENTERED.with(|entered| entered.borrow().last().copied())
}
