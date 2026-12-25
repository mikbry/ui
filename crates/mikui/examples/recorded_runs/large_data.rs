//! A stand-in for 2 GB of model weights: loaded on a worker with progress,
//! held in a state by reference, read while text streams into the window, and
//! dropped on a worker. It imports `mikui` only.

use mikui::prelude::*;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

pub const BYTES: usize = 2 << 30;
const WORDS: usize = BYTES / 8;
/// How much is written between two looks at `stop`.
const CHUNK: usize = (64 << 20) / 8;
/// The window shows the last lines only, so the shown text stays this small.
pub const LINES: usize = 30;
const PIECES_PER_LINE: usize = 6;
const PIECE_EVERY: Duration = Duration::from_millis(10);

/// What the program tells whoever records it.
pub enum Note {
    /// The address of the data, seen from `by`.
    Address {
        by: &'static str,
        at: usize,
    },
    Percent(u32),
    Loaded(Duration),
    /// A piece of text was accepted, or refused because too many waited.
    Piece {
        accepted: bool,
    },
    Freed {
        took: Duration,
        on: thread::ThreadId,
    },
}

pub type Notes = Arc<dyn Fn(Note) + Send + Sync>;

/// Not `Clone`: the states hold it by reference.
struct Model {
    words: Vec<u64>,
    notes: Notes,
}

impl Drop for Model {
    fn drop(&mut self) {
        let started = Instant::now();
        self.words = Vec::new();
        (self.notes)(Note::Freed {
            took: started.elapsed(),
            on: thread::current().id(),
        });
    }
}

#[derive(Clone, Copy)]
pub struct Screen {
    percent: State<u32>,
    model: State<Option<Arc<Model>>>,
    text: State<Vec<String>>,
}

/// The states, and the task that loads and then streams.
pub fn start(app: &Application, notes: Notes) -> Screen {
    let screen = Screen {
        percent: app.state(0),
        model: app.state(None),
        text: app.state(Vec::new()),
    };
    let percent = screen.percent.remote();
    let model = screen.model.remote();
    let text = screen.text.remote();
    app.spawn(async move {
        // A failure shows as data that never appears.
        let _ = spawn_blocking(move |stop| {
            let started = Instant::now();
            let mut words = vec![0_u64; WORDS];
            (notes)(Note::Address {
                by: "load",
                at: words.as_ptr() as usize,
            });
            // Numbers that do not compress, so every page takes memory.
            let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
            for (index, chunk) in words.chunks_mut(CHUNK).enumerate() {
                if stop.is_set() {
                    break;
                }
                for word in chunk {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    *word = seed;
                }
                let done = ((index + 1) * CHUNK * 100 / WORDS) as u32;
                (notes)(Note::Percent(done));
                let _ = percent.set(done);
            }
            let data = Arc::new(Model {
                words,
                notes: Arc::clone(&notes),
            });
            if !stop.is_set() {
                (notes)(Note::Loaded(started.elapsed()));
                let _ = model.set(Some(Arc::clone(&data)));
                stream(&data, &text, stop, &notes);
            }
            // The states are freed with the window. This thread keeps its
            // reference until then, so that the last one is dropped here.
            while Arc::strong_count(&data) > 1 {
                thread::sleep(Duration::from_millis(5));
            }
        })
        .await;
    });
    screen
}

/// Append text that is read from the data, until nobody waits for it.
fn stream(data: &Model, text: &Remote<Vec<String>>, stop: &Stop, notes: &Notes) {
    // A step that shares no factor with the length, so it goes everywhere.
    const STRIDE: usize = 1_000_003;
    let (mut at, mut pieces) = (0, 0);
    while !stop.is_set() && !text.is_closed() {
        at = (at + STRIDE) % data.words.len();
        let piece = format!("{:08x} ", data.words[at] >> 32);
        let new_line = pieces % PIECES_PER_LINE == 0;
        let sent = text.update(move |lines| {
            if new_line {
                lines.push(String::new());
                if lines.len() > LINES {
                    lines.remove(0);
                }
            }
            if let Some(line) = lines.last_mut() {
                line.push_str(&piece);
            }
        });
        (notes)(Note::Piece {
            accepted: sent.is_ok(),
        });
        pieces += usize::from(sent.is_ok());
        thread::sleep(PIECE_EVERY);
    }
    (notes)(Note::Address {
        by: "worker read",
        at: data.words.as_ptr() as usize,
    });
}

pub fn view(cx: Cx, screen: Screen, notes: &Notes) -> impl Component {
    let _ = cx;
    let percent = screen.percent.get();
    let status = screen.model.read(|model| match model {
        Some(model) => {
            let at = model.words.as_ptr() as usize;
            (notes)(Note::Address { by: "view", at });
            format!("{} bytes loaded at {at:#x}", model.words.len() * 8)
        }
        None => format!("Loading {percent} %"),
    });
    let lines = screen.text.read(|lines| {
        lines.iter().fold(View::new().class("gap-1"), |view, line| {
            view.child(Text::new(line.clone()))
        })
    });
    View::new()
        .class("flex-1 gap-4 p-4")
        .child(Text::new(status))
        .child(ScrollArea::new().class("flex-1 h-0").child(lines))
}
