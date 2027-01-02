//! Opt-in host for the same retained catalogue as the default desktop loop.
#[path = "../../appkit-surface-probe/examples/accessibility/ax.rs"]
mod ax;
#[path = "../tests/accessibility_tree/reader.rs"]
mod reader;
#[path = "../tests/accessibility_tree/rest.rs"]
mod rest;
mod smoke;
#[path = "../tests/accessibility_tree/steps.rs"]
mod steps;
mod tree;
// A test helper: not all of it is used here, and its `objc` declarations
// differ from those of `ax` in the constness of a pointer.
#[allow(dead_code, clashing_extern_declarations)]
#[path = "../../../crates/graphics/tests/common/visible.rs"]
mod visible;

use crate::catalogue::{Catalogue, Entry, Event};
use mikui_graphics::app::{AppKitAccessibility, AppKitFrame, AppKitRetainedInput};
use mikui_graphics::render::AppKitRenderer;
use mikui_graphics::{RenderOutcome, WgpuApp};
use mikui_native::appkit::{
    AppKitApplication, AppKitEvent, AppKitInput, AppKitInputSnapshot, AppKitWindow,
};
use mikui_native::{
    install_menu_bar, poll_actions, KeyEquivalent, Menu, MenuBar, MenuItem, Modifiers,
};
use std::cell::RefCell;
use std::error::Error;
use std::rc::Rc;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Owned AppKit is the ordinary macOS window. `MIKUI_APPKIT=smoke` adds
/// the foreground proof and `tree` the accessibility dump; `0` or `winit`
/// selects the compatibility loop.
pub(super) fn selection(value: Option<&str>) -> Option<bool> {
    match value {
        Some("0" | "winit") => None,
        Some("smoke") => Some(true),
        _ => Some(false),
    }
}

pub(super) fn run(entry: &'static Entry, smoke: bool) -> Result<()> {
    let application = AppKitApplication::launch()?;
    let quit = MenuItem::new(1, "Quit Components")
        .key_equivalent(KeyEquivalent::with_modifiers('q', Modifiers::command()));
    // Copy and Select all are answered by the window itself.
    let edit = Menu::new("Edit")
        .item(MenuItem::copy("Copy"))
        .item(MenuItem::select_all("Select All"));
    install_menu_bar(
        &MenuBar::new()
            .menu(Menu::new("Components").item(quit))
            .menu(edit),
    );
    let window = AppKitWindow::new("Mik/ui Components", [100.0; 2], [900.0, 480.0]);
    let events = Rc::new(RefCell::new(Vec::new()));
    let pending = Rc::clone(&events);
    let wake = application.wake_handle();
    let (core, mut catalogue) = Catalogue::build(move |event| {
        pending.borrow_mut().push(event);
        wake.request_redraw();
    })?;
    let mut app = crate::desktop::renderer(core)?;
    catalogue.select(&mut app, entry)?;
    let proof = smoke.then(|| smoke::Proof::new(entry, &app));
    let dump = (std::env::var("MIKUI_APPKIT").as_deref() == Ok("tree"))
        .then(|| {
            let path = std::env::var_os("MIKUI_APPKIT_TREE_PATH")
                .ok_or("MIKUI_APPKIT=tree needs MIKUI_APPKIT_TREE_PATH")?;
            Ok::<_, &str>(tree::Dump::new(path.into(), &window))
        })
        .transpose()?;
    let mut owner = AppKitAccessibility::new(&window, app);
    if !owner.set_enabled(true) {
        return Err("could not attach Components accessibility".into());
    }
    let mut host = Host {
        window: &window,
        owner,
        catalogue,
        events,
        renderer: None,
        keyboard: AppKitRetainedInput::new(&window),
        input: Vec::new(),
        retry: false,
        proof,
        dump,
    };
    let mut result = Ok(());
    application.run(&window, |event| {
        if poll_actions().contains(&1) {
            window.close();
        } else if let Err(error) = host.handle(event) {
            result = Err(error);
            window.close();
        }
    });
    result?;
    host.owner.set_enabled(false);
    if host.dump.is_some() {
        return Err("the window closed before the tree was written".into());
    }
    if let Some(proof) = host.proof {
        proof.finish(&window);
    }
    Ok(())
}

struct Host<'a> {
    window: &'a AppKitWindow,
    owner: AppKitAccessibility<'a>,
    catalogue: Catalogue,
    events: Rc<RefCell<Vec<Event>>>,
    renderer: Option<AppKitRenderer<'a>>,
    keyboard: AppKitRetainedInput<'a>,
    input: Vec<Option<AppKitInputSnapshot>>,
    retry: bool,
    proof: Option<smoke::Proof>,
    dump: Option<tree::Dump>,
}

impl Host<'_> {
    fn handle(&mut self, event: AppKitEvent<'_>) -> Result<()> {
        // A dump keeps its window as one that takes input, whatever the
        // processes beside it do.
        let resigned = matches!(event, AppKitEvent::ResignedKey) && self.dump.is_none();
        if resigned || !self.window.is_key() {
            if self.keyboard.session().is_active() {
                self.keyboard.focus_lost();
                self.input.clear();
                self.input.push(None);
                self.window.request_redraw();
            }
        } else {
            if !self.keyboard.session().is_active() {
                self.keyboard.focus_gained();
                self.window.request_redraw();
            }
            if let AppKitEvent::BeforeDispatch(native) = &event {
                // Commit callbacks outside keyDown: against the selection
                // they were sent to before capturing another event. A command
                // that waits goes before that event too.
                if self.keyboard.has_edits() || self.owner.has_pending_commands() {
                    self.window.request_redraw();
                    self.draw()?;
                }
                // A dump takes no input but the keys of its own steps: a
                // pointer over the window would change what it reads.
                let snapshot = native.snapshot(self.keyboard.session());
                let dump = self.dump.as_ref();
                let wanted = |s: &AppKitInputSnapshot| dump.is_none_or(|d| d.takes(&s.input()));
                if let Some(snapshot) = snapshot.filter(wanted) {
                    if matches!(
                        snapshot.input(),
                        AppKitInput::Key {
                            pressed: true,
                            repeat: false,
                            ..
                        }
                    ) {
                        self.keyboard.session().claim_keyboard();
                    }
                    self.input.push(Some(snapshot));
                    self.window.request_redraw();
                }
            }
        }
        // Finish a focus change or edit before AppKit interprets the next
        // key. Motion and scrolling can still coalesce until BeforeWaiting.
        let discrete = matches!(event, AppKitEvent::AfterDispatch)
            && self.input.last().is_some_and(|snapshot| {
                matches!(
                    snapshot.as_ref().map(AppKitInputSnapshot::input),
                    Some(AppKitInput::PointerButton { .. } | AppKitInput::Key { .. })
                )
            });
        if self.keyboard.has_edits() || self.owner.has_pending_commands() {
            self.window.request_redraw();
            self.draw()?;
        } else if discrete || matches!(event, AppKitEvent::BeforeWaiting) {
            self.draw()?;
        }
        Ok(())
    }

    fn draw(&mut self) -> Result<()> {
        let [w, h] = self
            .window
            .content_view()
            .metrics()
            .backing_size
            .map(|size| size.round() as u32);
        if self.window.is_occluded() || w == 0 || h == 0 {
            // Nothing can be shown, and the redraw stays requested. A command
            // still runs now, so that later input does not get ahead of it.
            if self.owner.has_pending_commands() {
                self.turn(|_| false).1?;
                self.owner.sync_text_input(&mut self.keyboard)?;
            }
            return Ok(());
        }
        let fresh = self.window.take_redraw_request();
        if !fresh && !self.retry {
            return Ok(());
        }
        self.retry = false;
        if self.renderer.is_none() {
            self.renderer = Some(AppKitRenderer::for_appkit(self.window)?);
        }
        let mut renderer = self.renderer.take().unwrap();
        if renderer.size() != (w, h) {
            renderer.resize(w, h);
        }
        let mut outcome = Ok(RenderOutcome::Skipped);
        let (frame, changed) = self.turn(|app| {
            #[cfg(feature = "slug")]
            {
                renderer.set_slug_font(app.slug_font_id());
                renderer.set_slug_font_bold(app.slug_font_id_bold());
                renderer.set_slug_font_medium(app.slug_font_id_medium());
            }
            outcome = renderer.render(app.scene(), app.text_system().as_ref());
            matches!(outcome, Ok(RenderOutcome::Drawn))
        });
        let renderer = self.renderer.insert(renderer);
        changed?;
        self.owner.sync_text_input(&mut self.keyboard)?;
        if outcome? == RenderOutcome::NeedsReconfigure {
            renderer.resize(w, h);
        }
        if !frame.published && fresh {
            self.retry = true;
            self.window.wake_for_retry();
        }
        if let Some(proof) = &mut self.proof {
            if frame.published && self.window.is_key() && self.events.borrow().is_empty() {
                proof.observe(self.window);
            }
        }
        if frame.published && self.events.borrow().is_empty() {
            let read = self.dump.as_mut().map(|d| d.observe(self.window));
            if let Some(tree) = read.transpose()?.flatten() {
                self.finish_dump(&tree)?;
            }
        }
        Ok(())
    }

    fn finish_dump(&mut self, tree: &str) -> Result<()> {
        // A clipped pane would leave elements out without a sign of it.
        let mut clipped = false;
        self.owner.update(
            |app| {
                // The navigation, then the preview.
                for pane in app.scroll_area_ids().into_iter().take(2) {
                    clipped |= app.scroll_area_by(pane, 1.0);
                }
            },
            |_| false,
        );
        if clipped {
            return Err("the window is too low to show all of this component".into());
        }
        if let Some(dump) = self.dump.take() {
            dump.write(tree)?;
        }
        self.window.close();
        Ok(())
    }

    /// One owner turn: the queued input or the catalogue's changes, then any
    /// command of the platform.
    fn turn(&mut self, present: impl FnOnce(&WgpuApp) -> bool) -> (AppKitFrame, Result<()>) {
        // Drain callbacks only after dispatch releases the tree. AX requests
        // enter through redraw, never through an unvalidated action id.
        let events = self.events.take();
        let scroll = self.proof.as_mut().and_then(smoke::Proof::take_scroll);
        let mut changed = Ok(());
        let frame = if events.is_empty() && scroll.is_none() {
            self.owner.redraw_with_input(
                |app| {
                    for snapshot in self.input.drain(..) {
                        self.keyboard.apply(app, snapshot.as_ref());
                    }
                    changed = self
                        .keyboard
                        .drain_edits(app)
                        .map_err(Into::into)
                        .and_then(|_| self.catalogue.sync(app).map_err(Into::into));
                },
                present,
            )
        } else {
            // Queued pointer and key events were captured against the outgoing
            // preview. Do not replay them on the newly selected controls.
            let cancel = !self.input.is_empty() || self.keyboard.has_edits();
            self.input.clear();
            let apply = |app: &mut WgpuApp| -> Result<()> {
                if cancel {
                    self.keyboard.apply(app, None);
                }
                for event in events {
                    match event {
                        Event::Select(next) => {
                            self.catalogue.select(app, next)?;
                        }
                        Event::ShowToast(mount) => crate::toast::show(app, mount),
                    }
                }
                if let Some((pane, delta)) = scroll {
                    assert!(app.scroll_area_by(app.scroll_area_ids()[pane], delta));
                }
                self.catalogue.sync(app)?;
                Ok(())
            };
            self.owner.update(|app| changed = apply(app), present)
        };
        (frame, changed)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn owned_host_is_default_and_compat_is_explicit() {
        for value in [Some("0"), Some("winit")] {
            assert_eq!(super::selection(value), None);
        }
        for value in [None, Some("1"), Some("other")] {
            assert_eq!(super::selection(value), Some(false));
        }
        assert_eq!(super::selection(Some("smoke")), Some(true));
        assert_eq!(super::selection(Some("tree")), Some(false));
    }

    // The format of the stored accessibility trees, on elements made here.
    use super::ax::{class, send0, send1, Id};
    use super::reader;

    unsafe fn element() -> Id {
        send0(class(c"NSAccessibilityElement"), c"new")
    }

    unsafe fn string(text: &std::ffi::CStr) -> Id {
        send1(class(c"NSString"), c"stringWithUTF8String:", text.as_ptr())
    }

    /// The line of a fresh element after `set`.
    fn line(set: impl FnOnce(Id)) -> String {
        // SAFETY: a fresh element that only this thread sees.
        unsafe {
            let element = element();
            send1::<_, ()>(element, c"setAccessibilityRole:", string(c"AXGroup"));
            send1::<_, ()>(
                element,
                c"setAccessibilityEnabled:",
                super::ax::Bool::from(true),
            );
            set(element);
            let line = reader::line(element);
            send0::<()>(element, c"release");
            line
        }
    }

    /// The line without the actions, which the base class answers itself.
    fn answers(line: &str) -> &str {
        line.split(" actions=").next().unwrap()
    }

    #[test]
    fn stored_tree_writes_no_default_answer() {
        assert_eq!(answers(&line(|_| {})), "AXGroup");
    }

    #[test]
    fn stored_tree_keeps_a_number_apart_from_a_text() {
        let text = line(|element| unsafe {
            send1::<_, ()>(element, c"setAccessibilityValue:", string(c"1"));
        });
        let number = line(|element| unsafe {
            let one: Id = send1(class(c"NSNumber"), c"numberWithInt:", 1i32);
            send1::<_, ()>(element, c"setAccessibilityValue:", one);
        });
        assert_eq!(answers(&text), r#"AXGroup value=text:"1""#);
        assert_eq!(answers(&number), "AXGroup value=number:1");
    }

    #[test]
    fn stored_tree_keeps_an_empty_label_apart_from_a_missing_one() {
        let empty = line(|element| unsafe {
            send1::<_, ()>(element, c"setAccessibilityLabel:", string(c""));
        });
        assert_eq!(answers(&empty), r#"AXGroup label="""#);
        assert_eq!(answers(&line(|_| {})), "AXGroup");
    }

    #[test]
    fn stored_tree_counts_order_and_depth() {
        let read = |labels: [&std::ffi::CStr; 2]| {
            // SAFETY: fresh elements that only this thread sees.
            unsafe {
                let root = element();
                let children: Id = send0(class(c"NSMutableArray"), c"array");
                for label in labels {
                    let child = element();
                    send1::<_, ()>(child, c"setAccessibilityLabel:", string(label));
                    send1::<_, ()>(children, c"addObject:", child);
                    send0::<()>(child, c"release");
                }
                send1::<_, ()>(root, c"setAccessibilityChildren:", children);
                let tree = reader::tree(root);
                send0::<()>(root, c"release");
                tree.lines()
                    .map(|line| answers(line).to_owned())
                    .collect::<Vec<_>>()
            }
        };
        let first = read([c"a", c"b"]);
        assert_eq!(first.len(), 2);
        assert!(first[0].ends_with(r#"label="a" disabled"#), "{first:?}");
        assert_ne!(first, read([c"b", c"a"]));
    }

    use super::steps;

    /// A root with two buttons named `a`, one named `b` and one without a
    /// name, given to `check`.
    fn buttons(check: impl FnOnce(Id)) {
        // SAFETY: fresh elements that only this thread sees.
        unsafe {
            let root = element();
            let children: Id = send0(class(c"NSMutableArray"), c"array");
            for label in [Some(c"a"), Some(c"a"), Some(c"b"), None] {
                let child = element();
                send1::<_, ()>(child, c"setAccessibilityRole:", string(c"AXButton"));
                if let Some(label) = label {
                    send1::<_, ()>(child, c"setAccessibilityLabel:", string(label));
                }
                send1::<_, ()>(children, c"addObject:", child);
                send0::<()>(child, c"release");
            }
            send1::<_, ()>(root, c"setAccessibilityChildren:", children);
            check(root);
            send0::<()>(root, c"release");
        }
    }

    #[test]
    fn stored_tree_step_fails_for_two_elements_of_one_name() {
        buttons(|root| {
            let found = unsafe { steps::find(root, "AXButton", "a") };
            assert_eq!(found.unwrap_err(), r#"2 elements are AXButton "a""#);
        });
    }

    #[test]
    fn stored_tree_step_fails_for_a_missing_element() {
        buttons(|root| unsafe {
            for (role, name) in [("AXButton", "c"), ("AXSlider", "b"), ("AXButton", "#2")] {
                assert!(
                    steps::find(root, role, name).is_err(),
                    "{role} {name} was found"
                );
            }
            assert!(steps::find(root, "AXButton", "b").is_ok());
            assert!(steps::find(root, "AXButton", "#1").is_ok());
        });
    }

    #[test]
    fn stored_tree_writes_no_menu_action_for_a_plain_element() {
        assert!(!line(|_| {}).contains("menu"));
    }

    #[test]
    fn stored_tree_writes_a_title_and_a_placeholder() {
        let line = line(|element| unsafe {
            send1::<_, ()>(element, c"setAccessibilityTitle:", string(c"t"));
            send1::<_, ()>(element, c"setAccessibilityPlaceholderValue:", string(c""));
        });
        assert_eq!(answers(&line), r#"AXGroup title="t" placeholder="""#);
    }
}
