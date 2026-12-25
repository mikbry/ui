//! What one delivered event did with the window's surface, for a run that
//! records frame times. Off unless the winit loop turns it on, and then only
//! on its thread.

#[cfg(winit_shell)]
use std::cell::Cell;
#[cfg(winit_shell)]
use std::time::{Duration, Instant};

/// What happened to a frame that was asked for.
#[cfg(winit_shell)]
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameOutcome {
    Drawn,
    /// The surface gave nothing to draw into.
    Skipped,
}

#[cfg(winit_shell)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Probe {
    /// Time blocked until the system gave a drawable.
    pub(crate) drawable_wait: Duration,
    pub(crate) frame: Option<FrameOutcome>,
}

#[cfg(winit_shell)]
thread_local! {
    static PROBE: Cell<Option<Probe>> = const { Cell::new(None) };
}

/// Look at what happens on this thread until [`finish`].
#[cfg(winit_shell)]
pub(crate) fn start() {
    PROBE.set(Some(Probe::default()));
}

#[cfg(winit_shell)]
pub(crate) fn finish() -> Probe {
    PROBE.take().unwrap_or_default()
}

/// Run `acquire`, which asks for a drawable, and time it when looked at.
pub(crate) fn drawable<R>(acquire: impl FnOnce() -> R) -> R {
    #[cfg(winit_shell)]
    if let Some(mut probe) = PROBE.get() {
        let asked = Instant::now();
        let given = acquire();
        probe.drawable_wait += asked.elapsed();
        PROBE.set(Some(probe));
        return given;
    }
    acquire()
}

/// A frame was presented, or the surface had nothing to draw into.
pub(crate) fn frame(drawn: bool) {
    #[cfg(winit_shell)]
    if let Some(mut probe) = PROBE.get() {
        probe.frame = Some(if drawn {
            FrameOutcome::Drawn
        } else {
            FrameOutcome::Skipped
        });
        PROBE.set(Some(probe));
    }
    #[cfg(not(winit_shell))]
    let _ = drawn;
}
