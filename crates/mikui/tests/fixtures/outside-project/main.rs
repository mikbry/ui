//! Starts one program in its own window, as a new user would, and watches the
//! run: `starts hello` or `starts live_table`. It is not a part of the
//! repository's workspace; `scripts/check-outside-project.mjs` builds it
//! beside copies of the two programs.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use mikui_core::application::EventContext;
use mikui_core::platform::TimerToken;
use mikui_runtime::NodeKind;

mod hello;
mod live_table;

/// The repository's helper for AppKit windows that nobody sees.
#[cfg(target_os = "macos")]
#[allow(dead_code)]
mod visible;

/// Brings the loop back while the checks wait.
const AGAIN: TimerToken = TimerToken::new(100);
/// How long the checks may take. The script stops the process after 60 s.
const PATIENCE: Duration = Duration::from_secs(40);

/// What the run still has to show.
enum Wanted {
    /// The text of the first program of README.md, and a frame.
    Text(&'static str),
    /// A frame, and then the values of the table.
    Table,
    /// Another value than this one.
    Change(String),
    /// A frame after this many, which were there when the value changed.
    Frame(u64),
    Nothing,
}

struct Run {
    wanted: Wanted,
    since: Instant,
    done: Rc<Cell<bool>>,
}

impl Run {
    /// Look at the window after an event. True once, when it can be closed.
    fn at(&mut self, context: &mut EventContext<'_>, frames: u64) -> bool {
        if matches!(self.wanted, Wanted::Nothing) {
            return false;
        }
        let Some(id) = context.shared.window_ids().first().copied() else {
            return false;
        };
        let Some(window) = context.windows.get_mut(id) else {
            return false;
        };
        let tree = &window.tree;
        let mut texts = Vec::new();
        let mut pending = vec![tree.root()];
        while let Some(id) = pending.pop() {
            let node = tree.get(id).expect("a node");
            if let NodeKind::Text(text) = &node.kind {
                texts.push(text.content.clone());
            }
            pending.extend(node.children.iter().rev());
        }
        // Four headings, then the name, price and updates of the first row.
        let value = texts.get(6);
        match &self.wanted {
            Wanted::Text(wanted) if frames > 0 && texts.iter().any(|text| text == wanted) => {
                self.wanted = Wanted::Nothing;
            }
            Wanted::Table if frames > 0 => {
                if let Some(value) = value {
                    self.wanted = Wanted::Change(value.clone());
                }
            }
            Wanted::Change(before) if value.is_some_and(|value| value != before) => {
                self.wanted = Wanted::Frame(frames);
            }
            Wanted::Frame(before) if frames > *before => self.wanted = Wanted::Nothing,
            _ => {}
        }
        if matches!(self.wanted, Wanted::Nothing) {
            println!("starts: seen after {frames} frames");
            self.done.set(true);
            return true;
        }
        if self.since.elapsed() >= PATIENCE {
            let missing = match &self.wanted {
                _ if frames == 0 => "no frame was presented".to_string(),
                Wanted::Text(wanted) => format!("the text {wanted:?} is not in the tree"),
                Wanted::Table => "the table is not in the tree".to_string(),
                Wanted::Change(before) => {
                    format!("the value {before:?} of the table never changed")
                }
                _ => "no frame was presented after the value changed".to_string(),
            };
            texts.truncate(8);
            eprintln!("starts: FAIL {missing}; {frames} frames, texts {texts:?}");
            std::process::exit(1);
        }
        context.platform.set_timer(Duration::from_millis(5), AGAIN);
        false
    }
}

#[cfg(not(target_os = "macos"))]
fn observe(mut run: Run) {
    use mikui_graphics::winit_platform::DebugInput;

    mikui_graphics::__debug_observe_next_run(move |context, window| {
        // No hidden window is painted on Windows.
        let again = mikui_core::platform::PlatformEvent::Timer(AGAIN);
        if cfg!(target_os = "windows") && *context.event == again {
            window.send(DebugInput::Redraw);
        }
        if run.at(context, window.frames()) {
            window.send(DebugInput::Close);
        }
    });
}

#[cfg(target_os = "macos")]
fn observe(mut run: Run) {
    let mut started = false;
    mikui_graphics::__debug_observe_next_appkit_run(move |context, app, window| {
        // Shown or not, the window takes input and draws.
        if !std::mem::replace(&mut started, true) {
            window.__debug_assume_shown();
            visible::report_visible(window);
        }
        if run.at(context, app.frames()) {
            window.close();
        }
    });
}

fn main() {
    let name = std::env::args().nth(1).unwrap_or_default();
    let (wanted, start): (_, fn() -> Result<(), mikui::MikuiError>) = match name.as_str() {
        "hello" => (Wanted::Text("Hello World!"), hello::start),
        "live_table" => (Wanted::Table, live_table::start),
        other => panic!("no program is named {other:?}"),
    };
    let done = Rc::new(Cell::new(false));
    observe(Run {
        wanted,
        since: Instant::now(),
        done: Rc::clone(&done),
    });
    if let Err(error) = start() {
        eprintln!("starts: FAIL {name} returned an error: {error}");
        std::process::exit(1);
    }
    if !done.get() {
        eprintln!("starts: FAIL {name} returned before the checks were done");
        std::process::exit(1);
    }
    println!("starts: {name} ok");
}
