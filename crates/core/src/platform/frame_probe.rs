//! What a renderer tells the loop about the frame an event asked for, for a
//! run that records frame times.
//!
//! The loop of a platform calls [`start`] before it delivers an event and
//! [`finish`] after. Between the two the renderer reports through
//! [`drawable`] and [`frame`]. Neither side names the other: both use only
//! this module. Nothing is recorded, and no clock is read, on a thread where
//! no loop has called [`start`].

use std::cell::Cell;
use std::time::{Duration, Instant};

/// What happened to a frame that was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameOutcome {
    /// The frame was presented.
    Drawn,
    /// The surface gave nothing to draw into.
    Skipped,
}

/// What the renderer reported between [`start`] and [`finish`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameProbe {
    /// Time blocked until the system gave a drawable.
    pub drawable_wait: Duration,
    /// `None` when no frame was asked of the surface.
    pub frame: Option<FrameOutcome>,
}

thread_local! {
    static PROBE: Cell<Option<FrameProbe>> = const { Cell::new(None) };
}

/// Look at what happens on this thread until [`finish`].
pub fn start() {
    PROBE.set(Some(FrameProbe::default()));
}

/// What was reported since [`start`]; nothing when it was not called.
pub fn finish() -> FrameProbe {
    PROBE.take().unwrap_or_default()
}

/// Run `acquire`, which asks for a drawable, and time it when looked at.
pub fn drawable<R>(acquire: impl FnOnce() -> R) -> R {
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
pub fn frame(drawn: bool) {
    if let Some(mut probe) = PROBE.get() {
        probe.frame = Some(if drawn {
            FrameOutcome::Drawn
        } else {
            FrameOutcome::Skipped
        });
        PROBE.set(Some(probe));
    }
}
