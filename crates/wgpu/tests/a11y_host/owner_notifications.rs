//! Take/review/post for the bounded owner. No owner, tree, registry, mailbox or
//! adapter borrow spans the notification call (including synchronous observers).
use super::*;

struct Posting<'p, 'm>(&'p Rc<RefCell<Pilot<'m>>>);
impl Drop for Posting<'_, '_> {
    fn drop(&mut self) {
        self.0.borrow_mut().posting = false;
    }
}

fn native_post(object: Id, notification: Id) {
    unsafe { NSAccessibilityPostNotification(object, notification) }
}

pub(super) fn post(
    owner: &Rc<RefCell<Owner>>,
    pilot: &Rc<RefCell<Pilot<'_>>>,
    token: Notifications,
) -> bool {
    post_with(owner, pilot, token, native_post)
}

pub(super) fn flush(owner: &Rc<RefCell<Owner>>, pilot: &Rc<RefCell<Pilot<'_>>>) -> bool {
    let token = {
        let mut pilot = pilot.borrow_mut();
        if pilot.posting {
            // A reentrant publication keeps its batch for the next owner turn.
            return false;
        }
        pilot.pending.take()
    };
    token.is_some_and(|token| post(owner, pilot, token))
}

/// The test seam wraps exactly one native notification invocation. Production
/// dispatch remains off; tests mirror it through a synchronous native observer.
pub(super) fn post_with(
    owner: &Rc<RefCell<Owner>>,
    pilot: &Rc<RefCell<Pilot<'_>>>,
    token: Notifications,
    mut emit: impl FnMut(Id, Id),
) -> bool {
    {
        let mut pilot = pilot.borrow_mut();
        if pilot.posting
            || !token.mailbox.ptr_eq(&Arc::downgrade(&pilot.shared))
            || !pilot.review(owner)
            || pilot.attached != Some(token.generation)
            || pilot.posted_generation == Some(token.generation)
        {
            return false;
        }
        // Consume before calling native code, even when the call supersedes us.
        pilot.posting = true;
        pilot.posted_generation = Some(token.generation);
    }
    let _posting = Posting(pilot);
    for (enabled, focus) in [(token.layout, false), (token.focus, true)] {
        if !enabled {
            continue;
        }
        let (target, notification) = {
            let mut pilot = pilot.borrow_mut();
            if !pilot.review(owner) || pilot.attached != Some(token.generation) {
                return false;
            }
            let object = if focus {
                pilot.objects.get(&pilot.focus).unwrap_or(&pilot.host.view)
            } else {
                &pilot.host.view
            };
            // Pin only this call's target. A callback may close, remove nodes or
            // replace the host graph. Never carry a raw future focus target.
            let target = object.retained(pilot.main);
            // Record the invocation before entering native code. A publication
            // made by its observer compares against exactly the state being
            // announced, including a layout-only prefix of a two-call batch.
            pilot.posted += 1;
            if focus {
                pilot.announced_focus = pilot.focus;
            } else {
                pilot.announced = pilot.last.clone();
            }
            (target, unsafe {
                if focus {
                    NSAccessibilityFocusedUIElementChangedNotification
                } else {
                    NSAccessibilityLayoutChangedNotification
                }
            })
        };
        emit(target.0, notification);
        // Release the native pin outside the adapter borrow as well.
        drop(target);
        let mut pilot = pilot.borrow_mut();
        if !pilot.review(owner) || pilot.attached != Some(token.generation) {
            // No stale focus call or bookkeeping may overwrite the observer's
            // fresh publication. Its pending batch keeps the remaining changes.
            return false;
        }
    }
    true
}
