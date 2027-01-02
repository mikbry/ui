//! The second host: a case that is an application of its own, not a component
//! of the catalogue. The test program runs it in a process of its own, named
//! by `CASE`, and what is read, when and after which steps is `rest.rs`. This
//! file is what names the toolkit.
//!
//! The applications are the core's, run on the AppKit window by name:
//! `mikui::Application` runs the renderer its features choose, and in a build
//! of the whole workspace that is the console one.
//!
//! The whole tree is stored: there is no navigation beside it.

use super::extra;
use super::live_table;
use super::reader::{send1, Bool};
use super::rest::{self, Next, Rest};
use super::visible::report_visible;
use mikui::{MikuiError, Window};
use mikui_core::application::Application;
use mikui_core::platform::{PlatformEvent, TimerToken};
use mikui_graphics::__debug_run_application_on_appkit;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

/// Names the case a child process runs.
pub const CASE: &str = "MIKUI_ACCESSIBILITY_TREE_CASE";
const SIZE: [f64; 2] = [900.0, 600.0];
const TICK: TimerToken = TimerToken::new(100);

/// What does a `host|name` step of a case, and returns its record, each line
/// of which starts with `>`.
type HostStep = Box<dyn FnMut(&str) -> Result<String, String>>;

/// Runs the application of `case` until its tree is written.
pub fn run(case: &str) -> Result<(), MikuiError> {
    match case {
        "live-table" => live_table_case(),
        // The rest have no step of their own.
        _ => show(
            extra::application(case)?,
            Box::new(|step| Err(format!("no step of this application: {step:?}"))),
        ),
    }
}

/// The table of the example, without the thread that feeds it.
fn live_table_case() -> Result<(), MikuiError> {
    let app = Application::new();
    let records = app.state(live_table::records());
    let feed = records.remote();
    let window = Window::new().view(move |cx| live_table::table_view(cx, records));
    show(
        app.window(window),
        Box::new(move |step| match step {
            "change" => {
                feed.update(live_table::change)
                    .map_err(|_| "the state takes no change".to_owned())?;
                Ok("> change: done once by the host on the state, \
                    not through accessibility\n"
                    .to_owned())
            }
            _ => Err(format!("no step of this application: {step:?}")),
        }),
    )
}

/// Runs `app`, reads a tree after each new frame and writes the one at rest.
fn show(app: Application, mut step: HostStep) -> Result<(), MikuiError> {
    let path =
        PathBuf::from(std::env::var_os("MIKUI_APPKIT_TREE_PATH").expect("MIKUI_APPKIT_TREE_PATH"));
    let written = Rc::new(Cell::new(false));
    let done = Rc::clone(&written);
    let mut resting: Option<Rest> = None;
    // The frames drawn when the tree was last read.
    let mut seen = 0;
    __debug_run_application_on_appkit(app, None, move |context, app, window| {
        let Some(rest) = &mut resting else {
            window.__debug_assume_shown();
            report_visible(window);
            let raw = window.as_raw().as_ptr();
            // SAFETY: on main, on the live window, whose class
            // `report_visible` has just made for this process.
            resting = Some(unsafe {
                // A pointer over the window would change what it reads.
                send1::<_, ()>(raw, c"setIgnoresMouseEvents:", Bool::from(true));
                Rest::new(path.clone(), raw, SIZE)
            });
            seen = app.frames();
            window.request_redraw();
            context.platform.set_timer(rest::PAUSE, TICK);
            return;
        };
        if *context.event != PlatformEvent::Timer(TICK) {
            return;
        }
        context.platform.set_timer(rest::PAUSE, TICK);
        // Only a tree of a frame drawn since the last reading counts: else the
        // one from before a step could read as at rest.
        if app.frames() <= seen {
            return;
        }
        seen = app.frames();
        let size = window.content_view().metrics().logical_size;
        // SAFETY: on main, on the live view and window, after a new frame.
        let next = unsafe {
            rest.observe(
                window.content_view().as_raw().as_ptr(),
                window.as_raw().as_ptr(),
                size,
                &mut step,
            )
        };
        match next {
            Ok(Next::Again) => {
                window.request_redraw();
                window.wake_for_retry();
            }
            Ok(Next::Done(tree)) => {
                rest.write(&tree).expect("write the tree");
                done.set(true);
                window.close();
            }
            Err(why) => {
                eprintln!("{why}");
                std::process::exit(1);
            }
        }
    })?;
    assert!(
        written.get(),
        "the window closed before the tree was written"
    );
    Ok(())
}
