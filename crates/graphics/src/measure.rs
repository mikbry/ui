//! The hook of a run that records frame times: one for whichever window opens.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use mikui_core::platform::frame_probe::{self, FrameOutcome};
use mikui_core::platform::PlatformEvent;

/// One event the loop delivered and how long the interface thread was busy
/// with it, for a run that records frame times.
#[doc(hidden)]
#[derive(Debug)]
pub struct Delivered {
    pub kind: &'static str,
    pub started: Instant,
    /// From the delivery to its return, view runs included.
    pub total: Duration,
    /// The part of `total` spent blocked until the system gave a drawable.
    pub drawable_wait: Duration,
    /// `None` when no frame was asked of the surface.
    pub frame: Option<FrameOutcome>,
}

/// Sees each delivered event; the input it returns is delivered next.
pub(crate) type Measure = Box<dyn FnMut(&Delivered) -> Option<DebugInput>>;

/// What a user does to the window, for tests: it takes the same way as what
/// the window system reports.
///
/// The AppKit window takes only [`Close`](Self::Close), from the measuring
/// hook: any other answer ends its run with an error.
#[doc(hidden)]
#[derive(Debug)]
pub enum DebugInput {
    /// Move the pointer to this point of the content, in logical pixels.
    Move {
        x: f32,
        y: f32,
    },
    Press,
    Release,
    /// Turn the wheel, towards the end of the content when positive.
    Wheel {
        lines: f32,
    },
    /// The text of a key press. winit's key events cannot be made outside it,
    /// so the host takes this where it takes their text.
    Type(String),
    /// For a system that does not paint a hidden window.
    Redraw,
    Close,
}

thread_local! {
    static MEASURE: RefCell<Option<Measure>> = const { RefCell::new(None) };
}

/// Time each event of the next [`run_application`](crate::run_application) on
/// this thread that opens a window. The window is shown as usual, and stays on
/// top. The input `measure` returns is delivered next; see [`DebugInput`] for
/// what the AppKit window takes.
#[doc(hidden)]
pub fn __debug_measure_next_run(measure: impl FnMut(&Delivered) -> Option<DebugInput> + 'static) {
    MEASURE.with(|next| *next.borrow_mut() = Some(Box::new(measure)));
}

/// The hook of the run that is about to open a window.
pub(crate) fn take() -> Option<Measure> {
    MEASURE.with(RefCell::take)
}

fn kind(event: &PlatformEvent) -> &'static str {
    match event {
        PlatformEvent::Started => "started",
        PlatformEvent::Wake => "wake",
        PlatformEvent::Waiting => "waiting",
        PlatformEvent::Timer(_) => "timer",
        PlatformEvent::Redraw(_) => "redraw",
        PlatformEvent::Resized { .. } => "resized",
        PlatformEvent::Input { .. } => "input",
        PlatformEvent::CloseRequested(_) => "close",
        PlatformEvent::Native(_) => "native",
        _ => "other",
    }
}

/// An event that is being timed.
pub(crate) struct Timed {
    kind: &'static str,
    started: Instant,
}

impl Timed {
    /// Call just before `event` is delivered, and only with a hook: without
    /// one no clock is read.
    pub(crate) fn start(event: &PlatformEvent) -> Self {
        frame_probe::start();
        Self {
            kind: kind(event),
            started: Instant::now(),
        }
    }

    /// Tell the recorder about the event that just returned.
    pub(crate) fn report(self, measure: &mut Measure) -> Option<DebugInput> {
        let total = self.started.elapsed();
        let probe = frame_probe::finish();
        measure(&Delivered {
            kind: self.kind,
            started: self.started,
            total,
            drawable_wait: probe.drawable_wait,
            frame: probe.frame,
        })
    }
}
