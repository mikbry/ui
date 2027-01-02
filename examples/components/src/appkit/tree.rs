//! `MIKUI_APPKIT=tree`: write what the accessibility elements of one component
//! answer to `MIKUI_APPKIT_TREE_PATH`, then close the window.
//! `MIKUI_APPKIT_TREE_AFTER_MS` keeps a reading from counting before that
//! long, past a part that leaves by itself. `tests/accessibility_tree.rs`
//! runs it.

use super::ax::{sel_registerName, send0, send1, Id};
use super::reader;
use mikui_native::appkit::AppKitWindow;
use std::ffi::{c_char, c_void};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Tall enough that neither pane is clipped, which `Host` checks.
const SIZE: [f64; 2] = [900.0, 2200.0];
/// The tree has come to rest when it reads the same for this long.
const REST: Duration = Duration::from_millis(600);
const PAUSE: Duration = Duration::from_millis(100);
const FIRST_FRAME: Duration = Duration::from_secs(20);
const DEADLINE: Duration = Duration::from_secs(45);
/// The exit code when the window draws nothing.
const NOTHING_DRAWN: i32 = 3;
const RESTLESS: i32 = 4;

#[repr(C)]
struct Rect([f64; 4]);

#[link(name = "objc")]
extern "C" {
    fn object_getClass(object: Id) -> Id;
    fn class_addMethod(
        class: Id,
        name: *const c_void,
        imp: *const c_void,
        types: *const c_char,
    ) -> super::ax::Bool;
}

unsafe extern "C" fn unconstrained(_: Id, _: *const c_void, frame: Rect, _: Id) -> Rect {
    frame
}

pub(super) struct Dump {
    path: PathBuf,
    published: Arc<AtomicBool>,
    started: Instant,
    /// How long before a reading counts.
    after: Duration,
    /// The last reading, and since when the tree has read that way.
    last: Option<(String, Instant)>,
}

impl Dump {
    pub(super) fn new(path: PathBuf, window: &AppKitWindow) -> Self {
        crate::appkit::visible::report_visible(window);
        #[repr(C)]
        struct Size(f64, f64);
        // SAFETY: on main, on a live window whose class `report_visible`
        // made for this process; `NSSize` is two doubles.
        unsafe {
            // A lower screen must not change what is read.
            class_addMethod(
                object_getClass(window.as_raw().as_ptr()),
                sel_registerName(c"constrainFrameRect:toScreen:".as_ptr()),
                unconstrained as *const c_void,
                c"{CGRect={CGPoint=dd}{CGSize=dd}}@:{CGRect={CGPoint=dd}{CGSize=dd}}@".as_ptr(),
            );
            send1::<_, ()>(
                window.as_raw().as_ptr(),
                c"setContentSize:",
                Size(SIZE[0], SIZE[1]),
            );
        }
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
        Self {
            path,
            published,
            started: Instant::now(),
            after: std::env::var("MIKUI_APPKIT_TREE_AFTER_MS")
                .ok()
                .map_or(Duration::ZERO, |ms| {
                    Duration::from_millis(ms.parse().expect("milliseconds"))
                }),
            last: None,
        }
    }

    /// Read the tree of the frame just published. Returns it once it rests.
    pub(super) fn observe(&mut self, window: &AppKitWindow) -> Option<String> {
        self.published.store(true, Ordering::SeqCst);
        let size = window.content_view().metrics().logical_size;
        assert_eq!(size, SIZE, "the system gave the window another size");
        // SAFETY: on main, immediately after publishing the current view.
        let tree = unsafe {
            let view: Id = window.content_view().as_raw().as_ptr();
            let pool: Id = send0(super::ax::class(c"NSAutoreleasePool"), c"new");
            let tree = reader::tree(view);
            send0::<()>(pool, c"drain");
            tree
        };
        if self.started.elapsed() < self.after {
            return self.again(window);
        }
        match &self.last {
            Some((last, since)) if *last == tree => {
                if since.elapsed() >= REST {
                    return Some(tree);
                }
            }
            last => {
                if self.started.elapsed() >= DEADLINE {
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
        self.again(window)
    }

    /// Ask for another frame, a little later.
    fn again(&self, window: &AppKitWindow) -> Option<String> {
        std::thread::sleep(PAUSE);
        window.request_redraw();
        window.wake_for_retry();
        None
    }

    pub(super) fn write(&self, tree: &str) -> std::io::Result<()> {
        std::fs::write(&self.path, tree)
    }
}
