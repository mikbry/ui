//! Timed previews in a window on [`TestPlatform`]: pointer events go through
//! the window's own handler, Tab and Escape through what its key arm calls,
//! and time is the platform's virtual clock.

use std::{cell::Cell, rc::Rc, time::Instant};

use mikui_core::application::{Application, Window};
use mikui_core::components::overlay;
use mikui_core::components::{
    AlertDialog, Button, Component, Drawer, DropdownMenu, HoverCard, KbdGroup, LowerToTree,
    MenuEntry, Mikui, NavigationMenu, NavigationMenuGroup, NavigationMenuLink, Popover, ScrollArea,
    TextField, ToastViewport, Tooltip, View,
};
use mikui_core::headless::toast::ToastVariant;
use mikui_core::platform::window_event::PhysicalPosition;
use mikui_core::platform::window_event::{
    DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent,
};
use mikui_core::platform::TestPlatform;
use mikui_runtime::{NodeId, NodeKind};

use super::WinitShell as Shell;
use super::*;
use crate::app::Clock;
use crate::platform::{Key, KeyCode, PhysicalKey};
use crate::types::Point;

const SCRIPT: TimerToken = TimerToken::new(9_001);
const DESCRIPTION_MS: u64 = 600;
const CARD_MS: u64 = 700;
const CARD_CLOSE_MS: u64 = 300;

/// A wait in virtual milliseconds, then what happens.
type Step = (u64, Box<dyn FnMut(&mut WgpuApp)>);

fn step(after: u64, run: impl FnMut(&mut WgpuApp) + 'static) -> Step {
    (after, Box::new(run))
}

/// The idle turn the window loop gives once an event is handled.
fn idle_turn(shell: &mut Shell, context: EventContext<'_>) {
    shell.handle(
        &mut EventContext {
            platform: context.platform,
            shared: context.shared,
            event: &PlatformEvent::Waiting,
            windows: context.windows,
        },
        &RefCell::new(Shared::default()),
    );
}

/// Run `window`, one step after another, with the idle turn that the window
/// loop gives after each. Returns the wakes counted by `ticks`.
fn play(window: Window, ticks: &Rc<Cell<u32>>, mut steps: Vec<Step>) {
    let mut platform = TestPlatform::new();
    let time = platform.clock();
    let start = Instant::now();
    let clock = Clock(Some(Rc::new(move || start + time())));
    let mut shell = Shell::new().expect("a host");
    let ticks = Rc::clone(ticks);
    let done = Rc::new(Cell::new(0));
    let ran = Rc::clone(&done);
    let count = steps.len();
    Application::new()
        .window(window)
        .run_on(&mut platform, move |mut context| {
            let id = context.shared.window_ids()[0];
            let next = ran.get();
            match *context.event {
                PlatformEvent::Started => {
                    shell.host.app.clock = clock.clone();
                    let window = context.windows.get_mut(id).expect("open");
                    shell.act(window, context.platform, |app| {
                        app.set_surface_size(600, 600, 1.0);
                        app.rebuild_scene_from_tree();
                    });
                }
                PlatformEvent::Timer(SCRIPT) => {
                    let window = context.windows.get_mut(id).expect("open");
                    shell.act(window, context.platform, |app| (steps[next].1)(app));
                    ran.set(next + 1);
                }
                PlatformEvent::Timer(TICK) if next < count => {
                    ticks.set(ticks.get() + 1);
                    idle_turn(&mut shell, context);
                    return;
                }
                _ => return,
            }
            let started = *context.event == PlatformEvent::Started;
            // The idle turn first: its timer is older than the next step's.
            let platform = context.platform;
            if !started {
                idle_turn(
                    &mut shell,
                    EventContext {
                        platform: &mut *platform,
                        shared: context.shared,
                        event: context.event,
                        windows: context.windows,
                    },
                );
            }
            if let Some((after, _)) = steps.get(ran.get()) {
                platform.set_timer(Duration::from_millis(*after), SCRIPT);
            }
        })
        .expect("run");
    assert_eq!(done.get(), count, "every step ran");
}

fn run(window: Window, steps: Vec<Step>) {
    play(window, &Rc::default(), steps);
}

/// The time the idle turn now asks to be woken after, in milliseconds.
fn waiting(app: &mut WgpuApp) -> Option<u64> {
    let now = app.clock.now();
    app.on_about_to_wait_tick()
        .map(|at| at.duration_since(now).as_millis() as u64)
}

fn button(app: &WgpuApp, label: &str) -> NodeId {
    let core = app.core().expect("core").borrow();
    let tree = core.tree();
    // A button by its label, or a timed trigger by a text somewhere inside
    // it: a Navigation Menu's trigger is a View.
    let found = tree.nodes().find(|node| {
        matches!(&node.kind, NodeKind::Button(props) if props.label == label)
            || overlay::hover_anchor(tree, node.id)
                && tree.nodes().any(|text| {
                    matches!(&text.kind, NodeKind::Text(text) if text.content == label)
                        && overlay::contains(tree, node.id, text.id)
                })
    });
    found.unwrap_or_else(|| panic!("no button {label}")).id
}

fn is_open(app: &WgpuApp, label: &str) -> bool {
    let id = button(app, label);
    overlay::expanded(app.core().expect("core").borrow().tree(), id)
}

/// The panel of the preview of the button `label`.
fn panel(app: &WgpuApp, label: &str) -> NodeId {
    let id = button(app, label);
    let core = app.core().expect("core").borrow();
    let tree = core.tree();
    let root = tree.get(id).and_then(|node| node.parent).expect("a root");
    overlay::parts(tree, root).expect("an overlay").1
}

fn frame(app: &WgpuApp, id: NodeId) -> crate::types::Rect {
    app.layouts
        .iter()
        .find(|frame| frame.node == id)
        .expect("a frame")
        .rect
}

fn event(app: &mut WgpuApp, event: WindowEvent) {
    app.own_window_event(event, &mut None);
}

fn move_to(app: &mut WgpuApp, point: Point) {
    let device_id = DeviceId::dummy();
    let position = PhysicalPosition::new(f64::from(point.x), f64::from(point.y));
    event(
        app,
        WindowEvent::CursorMoved {
            device_id,
            position,
        },
    );
}

fn over(app: &mut WgpuApp, label: &str) {
    let center = frame(app, button(app, label)).center();
    move_to(app, center);
}

fn mouse(app: &mut WgpuApp, state: ElementState) {
    let device_id = DeviceId::dummy();
    event(
        app,
        WindowEvent::MouseInput {
            device_id,
            state,
            button: MouseButton::Left,
        },
    );
}

fn click(app: &mut WgpuApp, label: &str) {
    over(app, label);
    mouse(app, ElementState::Pressed);
    mouse(app, ElementState::Released);
}

/// A click where nothing is.
fn click_outside(app: &mut WgpuApp) {
    move_to(app, Point::new(590.0, 590.0));
    mouse(app, ElementState::Pressed);
    mouse(app, ElementState::Released);
}

fn leave(app: &mut WgpuApp) {
    let device_id = DeviceId::dummy();
    event(app, WindowEvent::CursorLeft { device_id });
}

fn tab(app: &mut WgpuApp) {
    app.note_focus_input(None);
    if app.apply_tab_press(false) {
        app.rebuild_scene_from_tree();
    }
}

/// Tab forward to the button `label`; a card's scroll area is a stop too.
fn tab_until(app: &mut WgpuApp, label: &str) {
    for _ in 0..4 {
        if focused(app) != Some(button(app, label)) {
            tab(app);
        }
    }
    assert_eq!(focused(app), Some(button(app, label)));
}

fn escape(app: &mut WgpuApp) {
    if app.apply_escape_press() {
        app.rebuild_scene_from_tree();
    }
}

fn type_a(app: &mut WgpuApp) {
    app.note_focus_input(None);
    if app.apply_focused_text_field_logical_key(
        PhysicalKey::Code(KeyCode::KeyA),
        Some(&Key::Character("a".into())),
        Some("a"),
    ) {
        app.rebuild_scene_from_tree();
    }
}

fn focused(app: &WgpuApp) -> Option<NodeId> {
    app.interaction.focused_node
}

#[derive(Clone, Copy, Debug)]
enum Form {
    Description,
    Shortcut,
    Card,
}

const FORMS: [Form; 3] = [Form::Description, Form::Shortcut, Form::Card];

impl Form {
    /// How long a pointer rests before the preview opens.
    fn delay(self) -> u64 {
        match self {
            Self::Card => CARD_MS,
            _ => DESCRIPTION_MS,
        }
    }

    fn close_delay(self) -> u64 {
        match self {
            Self::Card => CARD_CLOSE_MS,
            _ => 0,
        }
    }

    /// How long keyboard focus waits: none for a description.
    fn focus_delay(self) -> u64 {
        match self {
            Self::Card => CARD_MS,
            _ => 0,
        }
    }
}

/// A window whose first button, `Save`, has the preview and counts its
/// presses, followed by `Other`, which counts its own.
fn window(form: Form, saves: &Rc<Cell<u32>>, others: &Rc<Cell<u32>>) -> Window {
    let (saves, others) = (Rc::clone(saves), Rc::clone(others));
    let save = Button::new("Save").on_press(move || saves.set(saves.get() + 1));
    let other = Button::new("Other").on_press(move || others.set(others.get() + 1));
    // Room for the panel, so that it does not cover `Other`.
    let room = View::new().class("h-64");
    match form {
        Form::Description => Window::new()
            .child(Tooltip::description(save, "Saves it"))
            .child(room)
            .child(other),
        Form::Shortcut => Window::new()
            .child(Tooltip::shortcut(
                save,
                "Saves it",
                KbdGroup::new().key("S"),
            ))
            .child(room)
            .child(other),
        Form::Card => Window::new()
            .child(
                HoverCard::with_trigger(save)
                    .content("Card body")
                    .child(Button::new("Follow").on_press(|| {})),
            )
            .child(room)
            .child(other),
    }
}

fn plain(form: Form) -> Window {
    window(form, &Rc::default(), &Rc::default())
}

#[test]
fn a_resting_pointer_opens_at_the_delay_and_leaving_closes() {
    for form in FORMS {
        let ticks = Rc::new(Cell::new(0));
        let seen = Rc::clone(&ticks);
        let delay = form.delay();
        let mut steps = vec![
            step(10, move |app| {
                assert_eq!(waiting(app), None, "{form:?}: idle");
                over(app, "Save");
                assert!(!is_open(app, "Save"), "{form:?}");
                assert_eq!(waiting(app), Some(delay), "{form:?}");
            }),
            step(delay - 1, move |app| {
                assert!(!is_open(app, "Save"), "{form:?}: before the delay");
                assert_eq!(waiting(app), Some(1), "{form:?}");
            }),
            step(1, move |app| {
                assert!(is_open(app, "Save"), "{form:?}: at the delay");
                assert_eq!(waiting(app), None, "{form:?}: nothing waits");
                assert_eq!(seen.get(), 1, "{form:?}: one timer");
                let core = app.core().expect("core").borrow();
                assert!(!core.tree().is_dirty(), "{form:?}: a quiet tree");
            }),
            step(10, move |app| {
                over(app, "Other");
                let close = Some(form.close_delay()).filter(|&ms| ms > 0);
                assert_eq!(waiting(app), close, "{form:?}");
            }),
        ];
        if form.close_delay() > 0 {
            steps.push(step(form.close_delay() - 1, move |app| {
                assert!(is_open(app, "Save"), "{form:?}: before the close delay");
            }));
            steps.push(step(1, move |app| {
                assert!(!is_open(app, "Save"), "{form:?}: left");
            }));
        }
        steps.push(step(10, move |app| {
            assert!(!is_open(app, "Save"), "{form:?}: left");
            assert_eq!(waiting(app), None, "{form:?}: idle again");
        }));
        play(plain(form), &ticks, steps);
    }
}

#[test]
fn keyboard_focus_opens_and_escape_closes_until_the_focus_has_left() {
    for form in FORMS {
        let delay = form.focus_delay();
        let mut steps = vec![step(10, move |app| {
            tab(app);
            assert_eq!(focused(app), Some(button(app, "Save")), "{form:?}");
            assert_eq!(waiting(app), Some(delay).filter(|&ms| ms > 0), "{form:?}");
        })];
        if delay > 0 {
            steps.push(step(delay - 1, move |app| {
                assert!(!is_open(app, "Save"), "{form:?}: before the delay");
            }));
            steps.push(step(1, |_| {}));
        }
        steps.extend([
            step(10, move |app| {
                assert!(is_open(app, "Save"), "{form:?}: focus opens it");
                escape(app);
                assert!(!is_open(app, "Save"), "{form:?}: Escape");
                assert_eq!(focused(app), Some(button(app, "Save")), "{form:?}");
            }),
            step(2_000, move |app| {
                assert!(!is_open(app, "Save"), "{form:?}: stays closed");
                assert_eq!(waiting(app), None, "{form:?}");
                // To `Other`, or through the card's own button, and back.
                while focused(app) != Some(button(app, "Other")) {
                    tab(app);
                }
            }),
            step(10, tab),
            step(delay + 10, move |app| {
                assert_eq!(focused(app), Some(button(app, "Save")), "{form:?}");
            }),
            step(10, move |app| {
                assert!(is_open(app, "Save"), "{form:?}: opens again");
            }),
        ]);
        run(plain(form), steps);
    }
}

#[test]
fn escape_on_a_resting_pointer_closes_until_it_has_left() {
    for form in FORMS {
        let delay = form.delay();
        run(
            plain(form),
            vec![
                step(10, |app| over(app, "Save")),
                step(delay + 10, move |app| {
                    assert!(is_open(app, "Save"), "{form:?}");
                    escape(app);
                    assert!(!is_open(app, "Save"), "{form:?}: Escape");
                }),
                step(2_000, move |app| {
                    over(app, "Save");
                    assert!(!is_open(app, "Save"), "{form:?}: not left");
                    assert_eq!(waiting(app), None, "{form:?}");
                }),
                step(10, leave),
                step(10, |app| over(app, "Save")),
                step(delay, move |app| {
                    assert!(is_open(app, "Save"), "{form:?}: again");
                }),
            ],
        );
    }
}

#[test]
fn a_press_outside_closes_and_cancels_a_delay() {
    for form in FORMS {
        let delay = form.delay();
        run(
            plain(form),
            vec![
                step(10, |app| over(app, "Save")),
                step(delay + 10, move |app| {
                    assert!(is_open(app, "Save"), "{form:?}");
                    click_outside(app);
                    assert!(!is_open(app, "Save"), "{form:?}: at once");
                }),
                step(2_000, move |app| {
                    assert!(!is_open(app, "Save"), "{form:?}");
                    assert_eq!(waiting(app), None, "{form:?}");
                }),
                // Focus starts a card's delay; a press elsewhere ends it.
                step(10, tab),
                step(10, click_outside),
                step(2_000, move |app| {
                    assert!(!is_open(app, "Save"), "{form:?}: cancelled");
                    assert_eq!(waiting(app), None, "{form:?}");
                }),
            ],
        );
    }
}

#[test]
fn a_press_fires_the_button_once_and_its_focus_does_not_open() {
    for form in FORMS {
        let (saves, others) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let (saved, othered) = (Rc::clone(&saves), Rc::clone(&others));
        let delay = form.delay();
        run(
            window(form, &saves, &others),
            vec![
                step(10, |app| over(app, "Save")),
                step(delay + 10, move |app| {
                    assert!(is_open(app, "Save"), "{form:?}");
                    click(app, "Save");
                    assert_eq!(saved.get(), 1, "{form:?}: once");
                    // A description goes away; a card stays for its links.
                    let stays = matches!(form, Form::Card);
                    assert_eq!(is_open(app, "Save"), stays, "{form:?}");
                }),
                step(10, leave),
                step(2_000, move |app| {
                    assert!(!is_open(app, "Save"), "{form:?}: press focus");
                    assert_eq!(waiting(app), None, "{form:?}");
                }),
                step(10, |app| over(app, "Save")),
                step(delay + 10, move |app| {
                    assert!(is_open(app, "Save"), "{form:?}");
                    click(app, "Other");
                    assert_eq!(othered.get(), 1, "{form:?}: the other button");
                }),
                step(form.close_delay() + 10, move |app| {
                    assert!(!is_open(app, "Save"), "{form:?}");
                }),
            ],
        );
    }
}

#[test]
fn the_pointer_moves_into_the_panel_without_closing_it() {
    for form in FORMS {
        let delay = form.delay();
        run(
            plain(form),
            vec![
                step(10, |app| over(app, "Save")),
                step(delay + 10, |app| {
                    let panel = frame(app, panel(app, "Save"));
                    move_to(app, panel.center());
                }),
                step(2_000, move |app| {
                    assert!(is_open(app, "Save"), "{form:?}");
                    assert_eq!(waiting(app), None, "{form:?}");
                    leave(app);
                }),
                step(form.close_delay() + 10, move |app| {
                    assert!(!is_open(app, "Save"), "{form:?}");
                }),
            ],
        );
    }
}

/// The preview's button, a field and another button.
fn field_window(form: Form) -> Window {
    let save = Button::new("Save").on_press(|| {});
    let window = match form {
        Form::Description => Window::new().child(Tooltip::description(save, "Saves it")),
        Form::Shortcut => Window::new().child(Tooltip::shortcut(
            save,
            "Saves it",
            KbdGroup::new().key("S"),
        )),
        Form::Card => Window::new().child(HoverCard::with_trigger(save).content("Card body")),
    };
    window
        .child(View::new().class("h-64"))
        .child(TextField::new("name"))
        .child(Button::new("Other").on_press(|| {}))
}

fn field(app: &WgpuApp) -> (NodeId, String) {
    let core = app.core().expect("core").borrow();
    let found = core.tree().nodes().find_map(|node| match &node.kind {
        NodeKind::TextField(field) => Some((node.id, field.value.clone())),
        _ => None,
    });
    found.expect("a field")
}

/// Tab to the field, then rest the pointer on the trigger.
fn field_then_hover(form: Form) -> Vec<Step> {
    vec![
        step(10, |app| {
            while focused(app) != Some(field(app).0) {
                tab(app);
            }
            over(app, "Save");
        }),
        step(form.delay() + 10, move |app| {
            assert!(is_open(app, "Save"), "{form:?}");
            assert_eq!(focused(app), Some(field(app).0), "{form:?}: not taken");
        }),
    ]
}

#[test]
fn a_focused_field_keeps_its_keys_beside_an_open_preview() {
    for form in FORMS {
        let mut steps = field_then_hover(form);
        steps.extend([
            step(10, move |app| {
                let before = field(app).1;
                type_a(app);
                assert_eq!(field(app).1.len(), before.len() + 1, "{form:?}: typing");
                assert!(is_open(app, "Save"), "{form:?}");
                escape(app);
                assert!(!is_open(app, "Save"), "{form:?}: Escape");
                assert_eq!(focused(app), Some(field(app).0), "{form:?}: kept");
                let core = app.core().expect("core").borrow();
                assert!(core.tree().focused_text_field().is_some(), "{form:?}");
            }),
            step(10, move |app| {
                // The next Escape is the field's own.
                escape(app);
                let core = app.core().expect("core").borrow();
                assert!(core.tree().focused_text_field().is_none(), "{form:?}");
            }),
        ]);
        run(field_window(form), steps);

        let mut steps = field_then_hover(form);
        steps.push(step(10, move |app| {
            tab(app);
            assert_eq!(focused(app), Some(button(app, "Other")), "{form:?}: Tab");
        }));
        steps.push(step(10, move |app| {
            assert_eq!(focused(app), Some(button(app, "Other")), "{form:?}");
        }));
        run(field_window(form), steps);
    }
}

#[test]
fn a_blur_closes_it_and_leaves_no_timer() {
    for form in FORMS {
        let delay = form.delay();
        run(
            plain(form),
            vec![
                step(10, |app| over(app, "Save")),
                step(delay + 10, move |app| {
                    assert!(is_open(app, "Save"), "{form:?}");
                    event(app, WindowEvent::Focused(false));
                    assert!(!is_open(app, "Save"), "{form:?}: blur");
                    assert_eq!(waiting(app), None, "{form:?}");
                }),
                step(10, leave),
                step(10, |app| over(app, "Save")),
                // A delay that runs is cancelled too.
                step(10, move |app| {
                    assert_eq!(waiting(app), Some(delay - 10), "{form:?}: pending");
                    event(app, WindowEvent::Focused(false));
                    assert_eq!(waiting(app), None, "{form:?}: cancelled");
                }),
                step(2_000, move |app| {
                    assert!(!is_open(app, "Save"), "{form:?}");
                }),
            ],
        );
    }
}

#[test]
fn an_alert_dialog_that_opens_closes_it() {
    for form in FORMS {
        let delay = form.delay();
        let window = plain(form).child(AlertDialog::new("Delete").title("Delete it?"));
        run(
            window,
            vec![
                step(10, |app| over(app, "Save")),
                step(delay + 10, move |app| {
                    assert!(is_open(app, "Save"), "{form:?}");
                    let core = Rc::clone(app.core().expect("core"));
                    let mut core = core.borrow_mut();
                    let trigger = core
                        .tree()
                        .nodes()
                        .find(|node| {
                            matches!(&node.kind, NodeKind::Custom { type_name, .. }
                                if type_name == "alert_dialog_trigger")
                        })
                        .expect("a trigger")
                        .id;
                    assert!(mikui_core::components::alert_dialog::open_alert_dialog(
                        core.tree_mut(),
                        trigger
                    ));
                }),
                step(1, move |app| {
                    assert!(!is_open(app, "Save"), "{form:?}: at once");
                    assert_eq!(waiting(app), None, "{form:?}");
                }),
                step(2_000, move |app| {
                    over(app, "Save");
                    assert!(!is_open(app, "Save"), "{form:?}");
                    assert_eq!(waiting(app), None, "{form:?}");
                }),
            ],
        );
    }
}

#[test]
fn a_trigger_removed_or_a_tree_replaced_leaves_no_timer() {
    for form in FORMS {
        for replace in [false, true] {
            for after in [10, form.delay() + 10] {
                run(
                    plain(form),
                    vec![
                        step(10, |app| over(app, "Save")),
                        step(after, move |app| {
                            // There is something to drop: a delay, or a surface.
                            if after < form.delay() {
                                assert_eq!(waiting(app), Some(form.delay() - after), "{form:?}");
                            } else {
                                assert!(is_open(app, "Save"), "{form:?}");
                            }
                            let core = Rc::clone(app.core().expect("core"));
                            let mut core = core.borrow_mut();
                            if replace {
                                *core = Mikui::new().child(Button::new("New").on_press(|| {}));
                            } else {
                                let tree = core.tree_mut();
                                let root = tree.get(tree.root()).expect("root").children[0];
                                tree.remove_node(root);
                            }
                            drop(core);
                            app.rebuild_scene_from_tree();
                            assert_eq!(waiting(app), None, "{form:?} {replace} {after}");
                        }),
                        step(2_000, move |app| {
                            let core = app.core().expect("core").borrow();
                            let tree = core.tree();
                            assert!(tree.nodes().all(|node| !overlay::expanded(tree, node.id)));
                            drop(core);
                            assert_eq!(waiting(app), None, "{form:?} {replace} {after}");
                        }),
                    ],
                );
            }
        }
    }
}

#[test]
fn a_trigger_scrolled_out_of_view_closes_and_leaves_no_timer() {
    for form in FORMS {
        let save = Button::new("Save").on_press(|| {});
        let area = ScrollArea::new().class("h-32");
        let filler = View::new().class("h-96");
        let area = match form {
            Form::Description => area.child(Tooltip::description(save, "Saves it")),
            Form::Shortcut => area.child(Tooltip::shortcut(
                save,
                "Saves it",
                KbdGroup::new().key("S"),
            )),
            Form::Card => area.child(HoverCard::with_trigger(save).content("Card body")),
        };
        let delay = form.focus_delay();
        run(
            Window::new().child(area.child(filler)),
            vec![
                step(10, |app| {
                    // The scroll area is a focus stop of its own.
                    tab(app);
                    tab(app);
                    assert_eq!(focused(app), Some(button(app, "Save")));
                }),
                step(delay + 10, move |app| {
                    assert!(is_open(app, "Save"), "{form:?}");
                    let area = app.scroll_area_ids()[0];
                    assert!(app.scroll_area_by(area, 1_000.0));
                }),
                step(form.close_delay() + 10, move |app| {
                    assert!(!is_open(app, "Save"), "{form:?}");
                    assert_eq!(waiting(app), None, "{form:?}");
                }),
            ],
        );
    }
}

#[test]
fn one_timer_while_a_preview_waits_and_none_otherwise() {
    let ticks = Rc::new(Cell::new(0));
    let (idle, pending, opened) = (Rc::clone(&ticks), Rc::clone(&ticks), Rc::clone(&ticks));
    play(
        plain(Form::Description),
        &ticks,
        vec![
            step(10, |app| assert_eq!(waiting(app), None)),
            step(5_000, move |app| {
                assert_eq!(idle.get(), 0, "no wake without a preview");
                over(app, "Other");
                assert_eq!(waiting(app), None);
                over(app, "Save");
            }),
            step(100, |app| {
                let center = frame(app, button(app, "Save")).center();
                move_to(app, Point::new(center.x + 1.0, center.y));
                assert_eq!(waiting(app), Some(500), "moving does not restart");
            }),
            step(499, move |_| assert_eq!(pending.get(), 0)),
            step(5_000, move |app| {
                assert_eq!(opened.get(), 1, "one wake, at the delay");
                assert!(is_open(app, "Save"));
                assert_eq!(waiting(app), None);
            }),
        ],
    );
}

#[test]
fn a_trigger_without_a_handler_is_a_focus_stop_that_opens() {
    run(
        Window::new().child(Tooltip::description(Button::new("Save"), "Saves it")),
        vec![
            step(10, tab),
            step(10, |app| {
                assert_eq!(focused(app), Some(button(app, "Save")));
                assert!(is_open(app, "Save"));
            }),
        ],
    );
}

#[test]
fn a_preview_in_a_drawer_takes_neither_its_focus_nor_its_press() {
    let saves = Rc::new(Cell::new(0));
    let (count, saved) = (Rc::clone(&saves), Rc::clone(&saves));
    let drawer = Drawer::new(Button::new("Open"), "Settings").child(Tooltip::description(
        Button::new("Save").on_press(move || count.set(count.get() + 1)),
        "Saves it",
    ));
    let drawer_open = |app: &WgpuApp| is_open(app, "Open");
    run(
        Window::new().child(drawer),
        vec![
            step(10, |app| click(app, "Open")),
            step(1_000, |app| over(app, "Save")),
            step(DESCRIPTION_MS + 10, move |app| {
                assert!(is_open(app, "Save"));
                click(app, "Save");
                assert_eq!(saved.get(), 1);
                assert!(!is_open(app, "Save"));
                assert!(drawer_open(app));
                // As a click on any button does on this host.
                assert_eq!(focused(app), None);
                leave(app);
            }),
            step(10, |app| over(app, "Save")),
            step(DESCRIPTION_MS + 10, move |app| {
                assert!(is_open(app, "Save"));
                let before = focused(app);
                escape(app);
                assert!(!is_open(app, "Save"), "the preview first");
                assert!(drawer_open(app));
                assert_eq!(focused(app), before);
            }),
            step(10, move |app| {
                escape(app);
                assert!(!drawer_open(app), "then the drawer");
            }),
        ],
    );
}

fn menu() -> impl Component + 'static {
    NavigationMenu::new("Site").group(
        NavigationMenuGroup::new("Learn").links([NavigationMenuLink::new("Intro", "#intro")]),
    )
}

#[test]
fn a_navigation_menu_opens_by_hover_and_closes_on_leaving() {
    run(
        Window::new().child(menu()),
        vec![
            step(10, |app| {
                over(app, "Learn");
                assert_eq!(waiting(app), Some(50));
            }),
            step(49, |app| assert!(!is_open(app, "Learn"))),
            step(1, |app| {
                assert!(is_open(app, "Learn"));
                leave(app);
            }),
            step(49, |app| assert!(is_open(app, "Learn"))),
            step(1, |app| assert!(!is_open(app, "Learn"))),
            // A press holds it open, as before.
            step(10, |app| click(app, "Learn")),
            step(10, leave),
            step(1_000, |app| {
                assert!(is_open(app, "Learn"), "pinned");
                escape(app);
                assert!(!is_open(app, "Learn"));
                assert_eq!(focused(app), Some(button(app, "Learn")));
            }),
        ],
    );
}

#[test]
fn a_cards_own_button_keeps_it_open_and_escape_hands_the_focus_back() {
    let presses = Rc::new(Cell::new(0));
    let count = Rc::clone(&presses);
    let card = HoverCard::with_trigger(Button::new("Save").on_press(|| {}))
        .child(Button::new("Follow").on_press(move || count.set(count.get() + 1)));
    run(
        Window::new().child(card),
        vec![
            step(10, tab),
            step(CARD_MS + 10, |app| {
                assert!(is_open(app, "Save"));
                tab_until(app, "Follow");
            }),
            step(2_000, move |app| {
                assert!(is_open(app, "Save"));
                click(app, "Follow");
                assert_eq!(presses.get(), 1);
                leave(app);
            }),
            step(10, |app| {
                // The click left no focus, so reach the button again.
                tab(app);
            }),
            step(CARD_MS + 10, |app| {
                tab_until(app, "Follow");
                escape(app);
                assert!(!is_open(app, "Save"));
                assert_eq!(focused(app), Some(button(app, "Save")));
            }),
            step(2_000, |app| assert!(!is_open(app, "Save"))),
        ],
    );
}

#[test]
fn a_toast_over_the_trigger_takes_the_pointer_from_it() {
    for form in FORMS {
        let delay = form.delay();
        let window = plain(form);
        run(
            window,
            vec![
                step(10, |app| {
                    // So narrow that a toast, at the top, covers the trigger.
                    app.set_surface_size(200, 600, 1.0);
                    app.rebuild_scene_from_tree();
                    over(app, "Save");
                }),
                step(delay + 10, move |app| {
                    assert!(is_open(app, "Save"), "{form:?}");
                    let core = Rc::clone(app.core().expect("core"));
                    let mount = {
                        let mut core = core.borrow_mut();
                        let registry = core.registry().clone();
                        let tree = core.tree_mut();
                        let root = tree.root();
                        ToastViewport::default()
                            .lower_to_tree(tree, root, &registry)
                            .expect("a viewport")
                    };
                    app.push_toast(mount, ToastVariant::Info, "Saved", None)
                        .expect("a toast");
                    app.rebuild_scene_from_tree();
                    app.present_toasts();
                    assert!(app.over_toast(), "{form:?}: the trigger is covered");
                }),
                step(form.close_delay() + 10, move |app| {
                    waiting(app);
                }),
                step(form.close_delay() + 10, move |app| {
                    assert!(!is_open(app, "Save"), "{form:?}: left for the toast");
                }),
                step(2_000, move |app| {
                    over(app, "Save");
                    assert!(!is_open(app, "Save"), "{form:?}");
                    assert_eq!(waiting(app), None, "{form:?}");
                }),
            ],
        );
    }
}

#[test]
fn a_press_on_a_navigation_menu_that_hover_opened_holds_it_open() {
    run(
        Window::new().child(menu()),
        vec![
            step(10, |app| over(app, "Learn")),
            step(60, |app| {
                assert!(is_open(app, "Learn"), "by hover");
                click(app, "Learn");
                assert!(is_open(app, "Learn"), "the press keeps it");
                leave(app);
            }),
            step(1_000, |app| {
                assert!(is_open(app, "Learn"), "pinned");
                over(app, "Learn");
            }),
            step(10, |app| {
                click(app, "Learn");
                assert!(!is_open(app, "Learn"), "the next press closes it");
            }),
            step(1_000, |app| {
                assert!(!is_open(app, "Learn"), "still pointed at");
                assert_eq!(waiting(app), None);
            }),
        ],
    );
}

/// A popover with a field and a button with a tooltip, beside another button
/// with a tooltip, all apart from each other.
fn popover_window(outside: &Rc<Cell<u32>>, inside: &Rc<Cell<u32>>) -> Window {
    let (outside, inside) = (Rc::clone(outside), Rc::clone(inside));
    let count = |of: Rc<Cell<u32>>| move || of.set(of.get() + 1);
    Window::new()
        .child(Tooltip::description(
            Button::new("Outside").on_press(count(outside)),
            "Out",
        ))
        .child(View::new().class("h-40"))
        .child(
            Popover::with_trigger(Button::new("Open"))
                .child(TextField::new("name"))
                .child(Tooltip::description(
                    Button::new("Inside").on_press(count(inside)),
                    "In",
                )),
        )
}

/// The core opens no preview outside the popup in front, so none can stand
/// between a popup and its press or keys.
#[test]
fn no_preview_opens_outside_an_open_popover() {
    let outside = Rc::new(Cell::new(0));
    let pressed = Rc::clone(&outside);
    run(
        popover_window(&outside, &Rc::default()),
        vec![
            step(10, |app| click(app, "Open")),
            step(10, |app| over(app, "Outside")),
            step(DESCRIPTION_MS + 10, move |app| {
                assert!(!is_open(app, "Outside"));
                assert!(is_open(app, "Open"));
                click(app, "Outside");
                assert!(!is_open(app, "Open"), "a press outside the popover");
                assert_eq!(pressed.get(), 0, "that only closes it");
            }),
        ],
    );
}

#[test]
fn a_preview_inside_a_popover_leaves_the_popover_its_press_and_escape() {
    let inside = Rc::new(Cell::new(0));
    let pressed = Rc::clone(&inside);
    run(
        popover_window(&Rc::default(), &inside),
        vec![
            step(10, |app| click(app, "Open")),
            step(10, |app| over(app, "Inside")),
            step(DESCRIPTION_MS + 10, move |app| {
                assert!(is_open(app, "Inside"));
                click(app, "Inside");
                assert_eq!(pressed.get(), 1);
                assert!(!is_open(app, "Inside"));
                assert!(is_open(app, "Open"));
                leave(app);
            }),
            step(10, |app| over(app, "Inside")),
            step(DESCRIPTION_MS + 10, |app| {
                assert!(is_open(app, "Inside"));
                let before = focused(app);
                escape(app);
                assert!(!is_open(app, "Inside"), "the preview first");
                assert!(is_open(app, "Open"));
                assert_eq!(focused(app), before);
                escape(app);
                assert!(!is_open(app, "Open"), "then the popover");
                assert_eq!(focused(app), Some(button(app, "Open")));
            }),
        ],
    );
}

#[test]
fn keys_reach_an_open_popover_and_menu_while_a_trigger_is_pointed_at() {
    run(
        popover_window(&Rc::default(), &Rc::default()),
        vec![
            step(10, |app| {
                click(app, "Open");
                while focused(app) != Some(field(app).0) {
                    tab(app);
                }
                over(app, "Inside");
            }),
            step(DESCRIPTION_MS + 10, |app| {
                assert!(is_open(app, "Inside"));
                let before = field(app).1.len();
                type_a(app);
                assert_eq!(field(app).1.len(), before + 1);
                assert!(is_open(app, "Open"));
            }),
        ],
    );

    let window = Window::new()
        .child(Tooltip::description(
            Button::new("Outside").on_press(|| {}),
            "Out",
        ))
        .child(View::new().class("h-40"))
        .child(
            DropdownMenu::new(Button::new("Menu"))
                .entries([MenuEntry::new("One"), MenuEntry::new("Two")]),
        );
    run(
        window,
        vec![
            step(10, |app| {
                click(app, "Menu");
                over(app, "Outside");
            }),
            step(DESCRIPTION_MS + 10, |app| {
                assert!(!is_open(app, "Outside"), "outside the menu");
                let arrow = |app: &mut WgpuApp| {
                    let key = PhysicalKey::Code(KeyCode::ArrowDown);
                    assert!(app.route_anchored_key(key, None, false), "the menu's key");
                    app.rebuild_scene_from_tree();
                    focused(app)
                };
                let first = arrow(app);
                assert_ne!(arrow(app), first, "the highlight moves");
                assert!(is_open(app, "Menu"));
            }),
        ],
    );
}

#[test]
fn the_page_scrolls_with_a_preview_open() {
    let page = ScrollArea::new()
        .class("h-64")
        .child(Tooltip::description(
            Button::new("Save").on_press(|| {}),
            "Saves it",
        ))
        .child(View::new().class("h-96"))
        .child(View::new().class("h-96"));
    run(
        Window::new().child(page),
        vec![
            step(10, |app| over(app, "Save")),
            step(DESCRIPTION_MS + 10, |app| {
                assert!(is_open(app, "Save"));
                assert!(app.apply_wheel_to_scroll_area(MouseScrollDelta::LineDelta(0.0, -1.0)));
            }),
        ],
    );
}

#[test]
fn a_card_whose_trigger_goes_leaves_no_focus_or_press_behind() {
    for text in [false, true] {
        let card = HoverCard::with_trigger(Button::new("Save").on_press(|| {}))
            .child(Button::new("Follow").on_press(|| {}))
            .child(TextField::new("note"));
        run(
            Window::new()
                .child(card)
                .child(Button::new("Other").on_press(|| {})),
            vec![
                step(10, tab),
                step(CARD_MS + 10, move |app| {
                    assert!(is_open(app, "Save"));
                    let target = if text {
                        field(app).0
                    } else {
                        button(app, "Follow")
                    };
                    for _ in 0..6 {
                        if focused(app) != Some(target) {
                            tab(app);
                        }
                    }
                    assert_eq!(focused(app), Some(target), "text {text}");
                    over(app, "Follow");
                    mouse(app, ElementState::Pressed);
                    let core = Rc::clone(app.core().expect("core"));
                    let mut core = core.borrow_mut();
                    let tree = core.tree_mut();
                    let root = tree.get(tree.root()).expect("root").children[0];
                    tree.remove_node(root);
                }),
                step(10, move |app| {
                    app.rebuild_scene_from_tree();
                    assert_eq!(waiting(app), None);
                    let core = app.core().expect("core").borrow();
                    assert_eq!(core.tree().focused_text_field(), None, "text {text}");
                    assert!(focused(app).is_none_or(|id| core.tree().get(id).is_some()));
                    drop(core);
                    mouse(app, ElementState::Released);
                    tab(app);
                    assert_eq!(focused(app), Some(button(app, "Other")), "text {text}");
                }),
            ],
        );
    }
}

#[test]
fn a_first_hover_after_a_blur_or_an_escape_opens() {
    for blur in [false, true] {
        run(
            plain(Form::Description),
            vec![
                step(10, move |app| {
                    if blur {
                        event(app, WindowEvent::Focused(false));
                        event(app, WindowEvent::Focused(true));
                    } else {
                        escape(app);
                    }
                }),
                step(10, |app| over(app, "Save")),
                step(DESCRIPTION_MS + 10, move |app| {
                    assert!(is_open(app, "Save"), "blur {blur}");
                }),
            ],
        );
    }
}

#[path = "shell_context_menu_tests.rs"]
mod context_menu;

#[path = "shell_preview_regression_tests.rs"]
mod regressions;

#[path = "shell_overlay_forms_tests.rs"]
mod overlay_forms;

#[path = "shell_text_selection_tests.rs"]
mod text_selection;
