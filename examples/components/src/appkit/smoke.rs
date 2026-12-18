//! Exercise the real grouped and direct routes on a foreground Metal window.
use super::ax::{children, class, frame, press, send0, text, Bool, Document, Id, Retained};
use crate::catalogue::Entry;
use mikui_native::appkit::AppKitWindow;
use std::{cell::Cell, rc::Rc, time::Duration};

enum Stage {
    Initial,
    OpenPopover,
    PressChild,
    ReplacePopover,
    StaleChild,
    CheckCallback,
    Combobox(usize),
    Slider(usize),
    Sidebar,
    Kbd,
    Item,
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
    child_calls: Rc<Cell<usize>>,
    sliders: Option<[Retained; 2]>,
}

impl Proof {
    pub(super) fn new(entry: &Entry, app: &mikui_graphics::WgpuApp) -> Self {
        assert!(matches!(
            entry.id,
            "button" | "typography" | "combobox" | "popover" | "slider"
        ));
        let child_calls = Rc::new(Cell::new(0));
        if entry.id == "popover" {
            // Give the real Dimensions panel a countable action only in this smoke.
            use mikui_core::components::{popover::Parts, Button, LowerToTree};
            let mut core = app.core().unwrap().borrow_mut();
            let registry = core.registry().clone();
            let tree = core.tree_mut();
            let panel = tree
                .nodes()
                .find_map(|node| match &node.kind {
                    mikui_runtime::NodeKind::Button(b) if b.label == "Open popover" => {
                        Parts::for_trigger(tree, node.id)
                    }
                    _ => None,
                })
                .unwrap();
            let called = child_calls.clone();
            tree.with_owned_actions(panel.body, |tree| {
                Button::new("Apply dimensions")
                    .on_press(move || called.set(called.get() + 1))
                    .lower_to_tree(tree, panel.body, &registry)
            })
            .unwrap();
        }
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(30));
            eprintln!("Components AppKit smoke timed out");
            std::process::exit(1);
        });
        Self {
            grouped: entry.id == "button",
            child_calls,
            sliders: None,
            stage: match entry.id {
                "combobox" => Stage::Combobox(0),
                "slider" => Stage::Slider(0),
                "popover" => Stage::OpenPopover,
                _ => Stage::Initial,
            },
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
        let (row, sidebar, preview) = unsafe {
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
            let panes = children(row);
            let &[sidebar, body] = panes.as_slice() else {
                panic!("expected navigation and preview panes");
            };
            assert_eq!(text(sidebar, c"accessibilityRole"), "AXGroup");
            assert_eq!(text(body, c"accessibilityRole"), "AXGroup");
            (row, sidebar, body)
        };
        let button = |label: &str| unsafe {
            children(sidebar).into_iter().find(|&node| {
                text(node, c"accessibilityRole") == "AXButton"
                    && text(node, c"accessibilityLabel") == label
            })
        };
        let heading = || unsafe {
            let title = children(preview)[0];
            assert_eq!(text(title, c"accessibilityRole"), "AXHeading");
            text(title, c"accessibilityLabel")
        };
        let preview_button = |label: &str| unsafe {
            let mut pending = children(preview);
            while let Some(node) = pending.pop() {
                match text(node, c"accessibilityRole").as_str() {
                    "AXButton" if text(node, c"accessibilityLabel") == label => return Some(node),
                    "AXGroup" => pending.extend(children(node)),
                    _ => {}
                }
            }
            None
        };
        match self.stage {
            Stage::OpenPopover => {
                assert_eq!(heading(), "Popover");
                assert!(preview_button("Apply dimensions").is_none());
                assert!(press(preview_button("Open popover").unwrap()));
                self.stage = Stage::PressChild;
            }
            Stage::PressChild => {
                let child = preview_button("Apply dimensions").unwrap();
                self.button = Some(unsafe { Retained::new(child) });
                assert!(press(child));
                self.stage = Stage::ReplacePopover;
            }
            Stage::ReplacePopover => {
                assert_eq!(self.child_calls.get(), 1);
                assert!(press(button("Button").unwrap()));
                self.stage = Stage::StaleChild;
            }
            Stage::StaleChild => {
                assert_eq!(heading(), "Button");
                assert!(preview_button("Apply dimensions").is_none());
                self.button.as_ref().unwrap().assert_detached();
                // Give any mistakenly queued action a full owner redraw.
                self.stage = Stage::CheckCallback;
            }
            Stage::CheckCallback => {
                assert_eq!(self.child_calls.get(), 1);
                self.stage = Stage::Closed;
                window.close();
                return;
            }
            Stage::Slider(step) => {
                use super::ax::{sel_registerName, send1};
                let focus = |id| unsafe {
                    send1::<_, ()>(id, c"setAccessibilityFocused:", Bool::from(true))
                };
                let focused = |id| unsafe {
                    send0::<Bool>(id, c"isAccessibilityFocused") != Bool::from(false)
                };
                if step == 7 {
                    assert_eq!(heading(), "Toast");
                    for slider in self.sliders.as_ref().unwrap() {
                        slider.assert_detached();
                        for selector in [
                            c"accessibilityValue",
                            c"accessibilityMinValue",
                            c"accessibilityMaxValue",
                        ] {
                            assert!(unsafe { send0::<Id>(slider.0, selector) }.is_null());
                        }
                    }

                    self.stage = Stage::Closed;
                    window.close();
                    return;
                }
                let mut leaves = Vec::new();
                collect_sliders(preview, &mut leaves);
                let [slider, disabled] = leaves[..] else {
                    panic!("expected two AXSliders")
                };
                if let Some(pair) = &self.sliders {
                    assert_eq!([pair[0].0, pair[1].0], [slider, disabled]);
                } else {
                    self.sliders =
                        Some(unsafe { [Retained::new(slider), Retained::new(disabled)] });
                }
                let number = |id, selector| unsafe {
                    let n: Id = send0(id, selector);
                    assert!(!n.is_null());
                    send0::<f64>(n, c"doubleValue")
                };
                for (id, enabled) in [(slider, true), (disabled, false)] {
                    let bounds = unsafe { frame(id) };
                    assert!(bounds.width > 0. && bounds.height > 0.);
                    assert_eq!(number(id, c"accessibilityMinValue"), 0.);
                    assert_eq!(number(id, c"accessibilityMaxValue"), 100.);
                    assert!(!press(id));
                    unsafe {
                        assert_eq!(
                            send0::<Bool>(id, c"isAccessibilityEnabled"),
                            Bool::from(enabled)
                        );
                        assert_eq!(
                            send1::<_, Bool>(
                                id,
                                c"isAccessibilitySelectorAllowed:",
                                sel_registerName(c"setAccessibilityFocused:".as_ptr())
                            ),
                            Bool::from(enabled)
                        );
                    }
                }
                assert!(!focused(disabled));
                assert_eq!(number(disabled, c"accessibilityValue"), 30.);
                let value = number(slider, c"accessibilityValue");
                match step {
                    0 => {
                        assert!(!focused(slider));
                        assert_eq!(value, 60.);
                        self.scroll = Some((0, 10_000.));
                    }
                    1 => focus(button("Toast").unwrap()),
                    2 if focused(button("Toast").unwrap()) => {
                        // Cross the preview scroll stop into the first thumb.
                        window.__debug_post_key(48, "\t");
                        window.__debug_post_key(48, "\t");
                    }
                    3 if focused(slider) && value == 60. => {
                        window.__debug_post_held_key(124, "\u{f703}", 3);
                    }
                    4 if focused(slider) && value == 64. => {
                        window.__debug_post_key(48, "\t");
                    }
                    5 if !focused(slider) && value == 64. => {
                        // A disabled request must not occupy the one pending slot.
                        focus(disabled);
                        focus(slider);
                    }
                    6 if focused(slider) && value == 64. => {
                        assert!(press(button("Toast").unwrap()));
                    }
                    _ => return,
                }
                eprintln!(
                    "AXSlider step {step}, focused {}, value {value}",
                    focused(slider)
                );
                self.stage = Stage::Slider(step + 1);
            }
            Stage::Combobox(step) => {
                // Check the published editor after real NSEvent dispatch. Send
                // the click, text and navigation together to catch reordering.
                let editor = unsafe {
                    children(preview)
                        .into_iter()
                        .find(|&node| {
                            text(node, c"accessibilityRole") == "AXComboBox"
                                && text(node, c"accessibilityLabel") == "Project framework"
                        })
                        .unwrap()
                };
                let help = unsafe { text(editor, c"accessibilityHelp") };
                let expanded = unsafe { send0::<Bool>(editor, c"isAccessibilityExpanded") }
                    != Bool::from(false);
                let focused = unsafe { send0::<Bool>(editor, c"isAccessibilityFocused") }
                    != Bool::from(false);
                let actual = (help.as_str(), expanded, focused);

                match step {
                    0 => {
                        assert_eq!(actual, ("Yew", false, false));
                        let bounds = unsafe { frame(row) };
                        let target = unsafe { frame(editor) };
                        window.__debug_post_click(
                            target.x - bounds.x + target.width / 2.0,
                            bounds.y + bounds.height - target.y - target.height / 2.0,
                        );
                        window.__debug_post_key(9, "v");
                        window.__debug_post_key(125, "\u{f701}");
                    }
                    1 if actual == ("v · Vue", true, true) => window.__debug_post_key(36, "\r"),
                    2 if actual == ("Vue", false, true) => {
                        // Same hardware code as "s" below, different native text.
                        window.__debug_post_key(1, "é");
                    }
                    3 if actual == ("No matching frameworks", true, true) => {
                        window.__debug_post_key(51, "\u{7f}");
                        window.__debug_post_key(1, "s");
                    }
                    4 if actual == ("s · Leptos", true, true) => {
                        window.__debug_post_key(126, "\u{f700}")
                    }
                    5 if actual == ("s · Solid", true, true) => {
                        window.__debug_post_key(53, "\u{1b}")
                    }
                    6 if actual == ("Vue", false, true) => window.__debug_post_key(48, "\t"),
                    7 if actual == ("Vue", false, false) => {
                        self.stage = Stage::Closed;
                        window.close();
                        return;
                    }
                    _ => return,
                }
                eprintln!("Combobox step {step} {actual:?}");
                self.stage = Stage::Combobox(step + 1);
                return;
            }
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
                assert!(press(button("Item").expect("visible Item button")));
                self.stage = Stage::Item;
            }
            Stage::Item => {
                assert_eq!(heading(), "Item");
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

        assert!(unsafe { children(window.content_view().as_raw().as_ptr()) }.is_empty());
        let route = if self.grouped { "grouped" } else { "direct" };
        let lane = if cfg!(feature = "slug") {
            "Slug"
        } else {
            "bitmap"
        };
        if self.child_calls.get() == 1 {
            println!("Components AppKit Popover {lane} passed AX Press, one child callback, replacement, stale press rejection and teardown");
            return;
        }
        if self.sliders.is_some() {
            println!("Components AppKit Slider {lane} passed Tab, held Right, AX focus, numeric range, disabled and retirement");
            return;
        }
        let Some(button) = self.button else {
            println!("Components AppKit Combobox {lane} passed click, filter, arrows, Enter, Backspace, Escape, Tab and teardown");
            return;
        };
        button.assert_detached();
        println!("Components AppKit {route} {lane} passed 22 values, heading levels 1–4, order, clipping, AX Press, switch, click, Tab, Enter and teardown");
    }
}

fn collect_sliders(parent: Id, sliders: &mut Vec<Id>) {
    for child in unsafe { children(parent) } {
        match unsafe { text(child, c"accessibilityRole") }.as_str() {
            "AXSlider" => sliders.push(child),
            "AXGroup" => collect_sliders(child, sliders),
            _ => {}
        }
    }
}
