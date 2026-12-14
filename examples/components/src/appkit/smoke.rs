//! Exercise the real grouped and direct routes on a foreground Metal window.
use super::ax::{children, class, frame, press, send0, text, Bool, Document, Id, Retained};
use crate::catalogue::Entry;
use mikui_native::appkit::AppKitWindow;
use std::time::Duration;

enum Stage {
    Initial,
    Sidebar,
    Kbd,
    Reading,
    Switch,
    Replaced,
    Click,
    Keyboard,
    Closed,
}

pub(super) struct Proof {
    grouped: bool,
    stage: Stage,
    scroll: Option<(usize, f32)>,
    document: Document,
    button: Option<Retained>,
}

impl Proof {
    pub(super) fn new(entry: &Entry) -> Self {
        assert!(matches!(entry.id, "button" | "typography"));
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(30));
            eprintln!("Components AppKit smoke timed out");
            std::process::exit(1);
        });
        Self {
            grouped: entry.id == "button",
            stage: Stage::Initial,
            scroll: None,
            document: Document::default(),
            button: None,
        }
    }

    pub(super) fn take_scroll(&mut self) -> Option<(usize, f32)> {
        self.scroll.take()
    }

    pub(super) fn observe(&mut self, window: &AppKitWindow) {
        let view = window.content_view().as_raw().as_ptr();
        // SAFETY: On main, immediately after publishing the current view.
        let (row, preview) = unsafe {
            let app: Id = send0(class(c"NSApplication"), c"sharedApplication");
            assert_ne!(send0::<Bool>(app, c"isActive"), Bool::from(false));
            assert_ne!(
                send0::<Bool>(window.as_raw().as_ptr(), c"isVisible"),
                Bool::from(false)
            );
            assert!(window.is_key() && !window.is_occluded());
            let roots = children(view);
            assert_eq!(roots.len(), 1);
            let row = roots[0];
            let body = *children(row).last().unwrap();
            assert_eq!(text(body, c"accessibilityRole"), "AXGroup");
            (row, body)
        };
        let button = |label: &str| unsafe {
            children(row).into_iter().find(|&node| {
                text(node, c"accessibilityRole") == "AXButton"
                    && text(node, c"accessibilityLabel") == label
            })
        };
        let heading = || unsafe {
            let title = children(preview)[0];
            assert_eq!(text(title, c"accessibilityRole"), "AXHeading");
            text(title, c"accessibilityLabel")
        };
        match self.stage {
            Stage::Initial => {
                assert!(button("Typography").is_none());
                if self.grouped {
                    assert_eq!(heading(), "Button");
                } else {
                    assert!(!self.document.read(preview));
                }
                self.scroll = Some((0, 10_000.0));
                self.stage = Stage::Sidebar;
            }
            Stage::Sidebar => {
                assert!(button("Button").is_none());
                if self.grouped {
                    assert!(press(button("Kbd").expect("visible Kbd button")));
                    self.stage = Stage::Kbd;
                } else {
                    self.stage = Stage::Reading;
                }
            }
            Stage::Kbd => {
                assert_eq!(heading(), "Kbd");
                assert!(press(
                    button("Typography").expect("visible Typography button")
                ));
                self.stage = Stage::Reading;
            }
            Stage::Reading => {
                if self.document.read(preview) {
                    self.document.assert_complete();
                    self.scroll = Some((0, -10_000.0));
                    self.stage = Stage::Switch;
                } else {
                    self.scroll = Some((1, 120.0));
                }
            }
            Stage::Switch => {
                let first = button("Button").unwrap();
                self.button = Some(unsafe { Retained::new(first) });
                assert!(press(first));
                self.stage = Stage::Replaced;
            }
            Stage::Replaced => {
                assert_eq!(heading(), "Button");
                assert_eq!(button("Button"), Some(self.button.as_ref().unwrap().0));
                std::mem::take(&mut self.document).assert_removed();
                // Exercise the same interactive input path as the opt-in host.
                // Convert AX screen points to top-left content coordinates.
                let bounds = unsafe { frame(row) };
                let target = unsafe { frame(button("Toggle").unwrap()) };
                window.__debug_post_click(
                    target.x - bounds.x + target.width / 2.0,
                    bounds.y + bounds.height - target.y - target.height / 2.0,
                );
                self.stage = Stage::Click;
                return;
            }
            Stage::Click => {
                if heading() != "Toggle" {
                    return;
                }
                // The sidebar viewport precedes its first button in Tab order.
                window.__debug_post_key(48, "\t");
                window.__debug_post_key(48, "\t");
                window.__debug_post_key(36, "\r");
                self.stage = Stage::Keyboard;
                return;
            }
            Stage::Keyboard => {
                if heading() != "Button" {
                    return;
                }
                self.stage = Stage::Closed;
                window.close();
                return;
            }
            Stage::Closed => unreachable!(),
        }
        window.request_redraw();
        window.wake_for_retry();
    }

    pub(super) fn finish(self, window: &AppKitWindow) {
        assert!(matches!(self.stage, Stage::Closed) && window.is_closed());
        self.button.unwrap().assert_detached();
        assert!(unsafe { children(window.content_view().as_raw().as_ptr()) }.is_empty());
        let route = if self.grouped { "grouped" } else { "direct" };
        let lane = if cfg!(feature = "slug") {
            "Slug"
        } else {
            "bitmap"
        };
        println!("Components AppKit {route} {lane} passed 22 values, heading levels 1–4, order, clipping, AX Press, switch, click, Tab, Enter and teardown");
    }
}
