//! When a tree has come to rest, the steps done on it and the record of them,
//! for both hosts. Objective-C only, as `reader.rs`: a host hands in the raw
//! pointers of its window, and says when a new frame is there to be read.
//!
//! `MIKUI_APPKIT_TREE_AFTER_MS` keeps a reading from counting before that
//! long, past a part that leaves by itself. `MIKUI_APPKIT_TREE_STEPS` holds
//! steps, one to a line (see `steps.rs`): each is done once the tree rests,
//! and what it returned is written ahead of the tree that rests after the
//! last one. A step `host|name` is not a call on an element: the host does it.
//! After the last step a reading counts only once the tree holds
//! `MIKUI_APPKIT_TREE_UNTIL`, for what a step opens later than it returns.

use super::reader::{self, selector, send0, send1, Bool, Id, Sel};
use super::steps;
use std::collections::VecDeque;
use std::ffi::{c_char, c_void};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The tree has come to rest when it reads the same for this long.
const REST: Duration = Duration::from_millis(600);
/// How long a host waits between two readings.
pub const PAUSE: Duration = Duration::from_millis(100);
const FIRST_FRAME: Duration = Duration::from_secs(20);
const DEADLINE: Duration = Duration::from_secs(45);
/// The exit code when the window draws nothing.
const NOTHING_DRAWN: i32 = 3;
const RESTLESS: i32 = 4;

#[repr(C)]
struct Rect([f64; 4]);

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn object_getClass(object: Id) -> Id;
    fn class_addMethod(class: Id, name: Sel, imp: *const c_void, types: *const c_char) -> Bool;
}

unsafe extern "C" fn unconstrained(_: Id, _: Sel, frame: Rect, _: Id) -> Rect {
    frame
}

/// What a reading came to.
pub enum Next {
    /// Read again after a new frame.
    Again,
    /// The record of the steps and the tree at rest after the last one.
    Done(String),
}

pub struct Rest {
    path: PathBuf,
    size: [f64; 2],
    published: Arc<AtomicBool>,
    /// The start, or the last step.
    since: Instant,
    /// How long after `since` before a reading counts.
    after: Duration,
    until: Option<String>,
    steps: VecDeque<String>,
    /// What the steps done so far returned.
    record: String,
    /// The tree the last step was done on.
    before: Option<String>,
    /// A step has sent a key.
    keys: bool,
    /// The last reading, and since when the tree has read that way.
    last: Option<(String, Instant)>,
}

impl Rest {
    /// Gives the window its size and starts the deadlines. The tree goes to
    /// `path`.
    ///
    /// # Safety
    /// `window` is a live window whose class was made for this process, on the
    /// main thread.
    pub unsafe fn new(path: PathBuf, window: Id, size: [f64; 2]) -> Self {
        #[repr(C)]
        struct Size(f64, f64);
        // A lower screen must not change what is read.
        class_addMethod(
            object_getClass(window),
            selector(c"constrainFrameRect:toScreen:"),
            unconstrained as *const c_void,
            c"{CGRect={CGPoint=dd}{CGSize=dd}}@:{CGRect={CGPoint=dd}{CGSize=dd}}@".as_ptr(),
        );
        send1::<_, ()>(window, c"setContentSize:", Size(size[0], size[1]));
        let published = Arc::new(AtomicBool::new(false));
        let drawn = Arc::clone(&published);
        std::thread::spawn(move || {
            std::thread::sleep(FIRST_FRAME);
            if !drawn.load(Ordering::SeqCst) {
                eprintln!("the window drew nothing in {FIRST_FRAME:?}");
                std::process::exit(NOTHING_DRAWN);
            }
            std::thread::sleep(DEADLINE);
            eprintln!("the tree was not written in time");
            std::process::exit(1);
        });
        let wait = |name: &str| {
            std::env::var(name).ok().map_or(Duration::ZERO, |ms| {
                Duration::from_millis(ms.parse().expect("milliseconds"))
            })
        };
        Self {
            path,
            size,
            published,
            since: Instant::now(),
            after: wait("MIKUI_APPKIT_TREE_AFTER_MS"),
            until: std::env::var("MIKUI_APPKIT_TREE_UNTIL").ok(),
            steps: std::env::var("MIKUI_APPKIT_TREE_STEPS").map_or_else(
                |_| VecDeque::new(),
                |steps| steps.lines().map(str::to_owned).collect(),
            ),
            record: String::new(),
            before: None,
            keys: false,
            last: None,
        }
    }

    /// Whether a step has sent a key, which the host then has to pass on.
    // Only the first host holds input back.
    #[allow(dead_code)]
    pub fn sent_keys(&self) -> bool {
        self.keys
    }

    /// Read the tree of the frame just published, `size` being the window's
    /// content size. `host` does a `host|name` step and returns its record.
    ///
    /// # Safety
    /// `view` is the live content view of `window`, on the main thread.
    pub unsafe fn observe(
        &mut self,
        view: Id,
        window: Id,
        size: [f64; 2],
        host: &mut dyn FnMut(&str) -> Result<String, String>,
    ) -> Result<Next, String> {
        self.published.store(true, Ordering::SeqCst);
        assert_eq!(size, self.size, "the system gave the window another size");
        let tree = pooled(|| reader::tree(view));
        if self.since.elapsed() < self.after {
            return Ok(Next::Again);
        }
        if let Some(until) = self.until.as_ref().filter(|_| self.steps.is_empty()) {
            if !tree.contains(until.as_str()) {
                if self.since.elapsed() >= DEADLINE {
                    eprintln!("the tree never held {until:?}:\n{tree}");
                    std::process::exit(RESTLESS);
                }
                self.last = None;
                return Ok(Next::Again);
            }
        }
        match &self.last {
            Some((last, since)) if *last == tree => {
                if since.elapsed() >= REST {
                    return self.rested(view, window, tree, host);
                }
            }
            last => {
                if self.since.elapsed() >= DEADLINE {
                    let before = last.as_ref().map_or("", |(tree, _)| tree);
                    eprintln!("the tree does not come to rest:");
                    for (was, is) in before.lines().zip(tree.lines()) {
                        if was != is {
                            eprintln!("- {was}\n+ {is}");
                        }
                    }
                    std::process::exit(RESTLESS);
                }
                self.last = Some((tree, Instant::now()));
            }
        }
        Ok(Next::Again)
    }

    /// Do the next step on the tree at rest, or hand out all there is.
    unsafe fn rested(
        &mut self,
        view: Id,
        window: Id,
        tree: String,
        host: &mut dyn FnMut(&str) -> Result<String, String>,
    ) -> Result<Next, String> {
        if let Some(before) = self.before.take() {
            let changed = if before == tree {
                "unchanged"
            } else {
                "changed"
            };
            self.record.push_str(&format!(">   tree: {changed}\n"));
        }
        let Some(step) = self.steps.pop_front() else {
            return Ok(Next::Done(std::mem::take(&mut self.record) + &tree));
        };
        let why = |why| format!("step {step:?}: {why}");
        if let Some(name) = step.strip_prefix("host|") {
            self.record.push_str(&host(name).map_err(why)?);
        } else {
            let done = pooled(|| steps::run(view, window, &step)).map_err(why)?;
            self.record.push_str(&done.text);
            self.keys |= done.key;
        }
        self.before = Some(tree);
        self.last = None;
        self.since = Instant::now();
        self.after = Duration::ZERO;
        Ok(Next::Again)
    }

    pub fn write(&self, tree: &str) -> std::io::Result<()> {
        std::fs::write(&self.path, tree)
    }
}

pub(super) unsafe fn pooled<R>(work: impl FnOnce() -> R) -> R {
    let pool: Id = send0(objc_getClass(c"NSAutoreleasePool".as_ptr()), c"new");
    let result = work();
    send0::<()>(pool, c"drain");
    result
}
