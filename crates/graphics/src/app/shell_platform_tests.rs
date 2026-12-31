//! What the window code asks of its window reaches the platform, here the
//! core's [`TestPlatform`].

use std::cell::Cell;
use std::time::Duration;

use super::effects::Effect;
use super::WinitShell as Shell;
use super::*;
use crate::platform::{DeviceId, PhysicalPosition};
use mikui_core::application::Window;
use mikui_core::components::{Button, InputOtp, TextField, TextFieldKind};
use mikui_core::geometry::{Point as CorePoint, Rect as CoreRect, Size as CoreSize};
use mikui_core::platform::{
    ApplicationState, ClipboardCompletion, CursorKind, Menu, Platform, PlatformError, ShareRequest,
    WakeHandle, WindowOptions,
};

#[derive(Clone, Debug, PartialEq)]
enum Call {
    Cursor(CursorKind),
    Ime(CoreRect, bool),
    Password(bool),
    Redraw,
    Timer(TimerToken),
    Read,
    Write(String),
}

type Calls = Rc<RefCell<Vec<Call>>>;

/// Notes each call in order and passes it on.
struct Recorder<'a> {
    inner: &'a mut dyn Platform,
    calls: Calls,
}

impl Recorder<'_> {
    fn note(&self, call: Call) {
        self.calls.borrow_mut().push(call);
    }
}

impl Platform for Recorder<'_> {
    fn create_window(&mut self, options: &WindowOptions) -> Result<WindowId, PlatformError> {
        self.inner.create_window(options)
    }
    fn close_window(&mut self, id: WindowId) {
        self.inner.close_window(id);
    }
    fn run(&mut self, app: ApplicationState) -> Result<(), PlatformError> {
        self.inner.run(app)
    }
    fn wake_handle(&self) -> WakeHandle {
        self.inner.wake_handle()
    }
    fn clipboard_read(&mut self, done: Box<dyn FnOnce(Result<String, PlatformError>)>) {
        self.note(Call::Read);
        self.inner.clipboard_read(done);
    }
    fn clipboard_write(&mut self, text: &str, done: Box<dyn FnOnce(Result<(), PlatformError>)>) {
        self.note(Call::Write(text.into()));
        self.inner.clipboard_write(text, done);
    }
    fn set_ime_area(&mut self, id: WindowId, caret: CoreRect, enabled: bool) {
        self.note(Call::Ime(caret, enabled));
        self.inner.set_ime_area(id, caret, enabled);
    }
    fn set_ime_password(&mut self, id: WindowId, password: bool) {
        self.note(Call::Password(password));
        self.inner.set_ime_password(id, password);
    }
    fn set_cursor(&mut self, id: WindowId, cursor: CursorKind) {
        self.note(Call::Cursor(cursor));
        self.inner.set_cursor(id, cursor);
    }
    fn set_timer(&mut self, delay: Duration, token: TimerToken) {
        self.note(Call::Timer(token));
        self.inner.set_timer(delay, token);
    }
    fn set_menu(&mut self, id: Option<WindowId>, menu: &Menu) {
        self.inner.set_menu(id, menu);
    }
    fn share(&mut self, request: &ShareRequest) -> Result<(), PlatformError> {
        self.inner.share(request)
    }
    fn request_redraw(&mut self, id: WindowId) {
        self.note(Call::Redraw);
        self.inner.request_redraw(id);
    }
}

/// Give the event to the host, with the calls on its platform noted.
fn handle(shell: &mut Shell, context: EventContext<'_>, calls: &Calls) {
    let mut recorder = Recorder {
        inner: context.platform,
        calls: Rc::clone(calls),
    };
    shell.handle(
        &mut EventContext {
            platform: &mut recorder,
            shared: context.shared,
            event: context.event,
            windows: context.windows,
        },
        &RefCell::new(Shared::default()),
    );
}

/// Run code on the host as an event of the first window would.
fn act(
    shell: &mut Shell,
    context: &mut EventContext<'_>,
    calls: &Calls,
    run: impl FnOnce(&mut WgpuApp),
) {
    let id = context.shared.window_ids()[0];
    let window = context.windows.get_mut(id).expect("open");
    let mut recorder = Recorder {
        inner: &mut *context.platform,
        calls: Rc::clone(calls),
    };
    shell.act(window, &mut recorder, run);
}

/// A window with a field that counts its changes.
fn field_window(changes: &Rc<Cell<u32>>) -> Window {
    let changes = Rc::clone(changes);
    Window::new()
        .child(TextField::new("hello").on_change(move |_| changes.set(changes.get() + 1)))
        .child(TextField::new("other"))
}

fn field_at(tree: &mikui_runtime::AppTree, nth: usize) -> NodeId {
    tree.nodes()
        .filter(|node| matches!(node.kind, NodeKind::TextField(_)))
        .nth(nth)
        .expect("a field")
        .id
}

fn value(tree: &mikui_runtime::AppTree) -> String {
    match &tree.get(field_at(tree, 0)).expect("there").kind {
        NodeKind::TextField(field) => field.value.clone(),
        _ => unreachable!(),
    }
}

/// Focus the first field with its whole value selected.
fn select_all(app: &mut WgpuApp) {
    let core = app.core().expect("core");
    {
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let field = field_at(tree, 0);
        tree.focus_text_field(field);
        let end = value(tree).len();
        tree.edit_text_field(field, &value(tree), end, Some(0));
    }
    // Drawn, so that only what follows asks for a frame.
    app.rebuild_scene_from_tree();
}

fn shortcut(app: &mut WgpuApp, letter: &str) {
    app.ctrl_held = true;
    app.try_clipboard_shortcut(&Key::Character(letter.into()));
    app.ctrl_held = false;
}

/// What a test sees: the host, the event, the calls so far and the turn.
type Each = dyn FnMut(&mut Shell, EventContext<'_>, &Calls, usize);

fn run_windows(
    platform: &mut TestPlatform,
    application: Application,
    mut each: Box<Each>,
) -> Vec<Call> {
    let mut shell = Shell::new().expect("a host");
    let calls = Calls::default();
    let seen = Rc::clone(&calls);
    let mut turn = 0;
    application
        .run_on(platform, move |context| {
            each(&mut shell, context, &seen, turn);
            turn += 1;
        })
        .expect("run");
    let calls = calls.borrow().clone();
    calls
}

fn run(platform: &mut TestPlatform, window: Window, each: Box<Each>) -> Vec<Call> {
    run_windows(platform, Application::new().window(window), each)
}

#[test]
fn effects_reach_the_platform_in_the_order_recorded() {
    let mut platform = TestPlatform::new();
    let calls = run(
        &mut platform,
        field_window(&Rc::default()),
        Box::new(|shell, mut context, calls, turn| {
            if turn == 0 {
                act(shell, &mut context, calls, |app| {
                    select_all(app);
                    app.set_window_cursor(PointerCursor::Pointer);
                    shortcut(app, "c");
                    app.redraw_window();
                    app.set_window_cursor(PointerCursor::Text);
                });
            }
        }),
    );
    assert_eq!(
        calls,
        [
            Call::Cursor(CursorKind::Pointer),
            Call::Write("hello".into()),
            Call::Redraw,
            Call::Cursor(CursorKind::Text),
        ]
    );
    assert_eq!(platform.clipboard(), "hello");
}

#[test]
fn cut_and_paste_go_through_the_platforms_clipboard() {
    let changes = Rc::new(Cell::new(0));
    let mut platform = TestPlatform::new();
    let calls = run(
        &mut platform,
        field_window(&changes),
        Box::new(|shell, mut context, calls, turn| {
            if turn != 0 {
                return;
            }
            act(shell, &mut context, calls, |app| {
                select_all(app);
                shortcut(app, "x");
            });
            let id = context.shared.window_ids()[0];
            let tree = &context.windows.get_mut(id).expect("open").tree;
            assert_eq!(value(tree), "", "applied before the turn ended");
            act(shell, &mut context, calls, |app| {
                shortcut(app, "v");
                shortcut(app, "v");
            });
            let tree = &context.windows.get_mut(id).expect("open").tree;
            // Both reads were made for the empty field: the second is stale.
            assert_eq!(value(tree), "hello");
        }),
    );
    assert_eq!(
        calls,
        [
            Call::Write("hello".into()),
            Call::Redraw,
            Call::Read,
            Call::Read,
            Call::Redraw,
        ]
    );
    assert_eq!(changes.get(), 2);
}

#[test]
fn a_failed_write_cuts_nothing() {
    for completion in [
        ClipboardCompletion::Immediate,
        ClipboardCompletion::Deferred,
    ] {
        let changes = Rc::new(Cell::new(0));
        let mut platform = TestPlatform::new();
        platform.set_clipboard_completion(completion);
        platform.script_clipboard_write(Err(PlatformError::Unsupported("clipboard")));
        let calls = run(
            &mut platform,
            field_window(&changes),
            Box::new(|shell, mut context, calls, turn| {
                if turn == 0 {
                    act(shell, &mut context, calls, |app| {
                        select_all(app);
                        shortcut(app, "x");
                    });
                } else {
                    handle(shell, context, calls);
                }
            }),
        );
        assert_eq!(calls, [Call::Write("hello".into())], "{completion:?}");
        assert_eq!(changes.get(), 0, "{completion:?}");
    }
}

#[test]
fn a_write_that_ends_later_wakes_the_loop_and_cuts_then() {
    let changes = Rc::new(Cell::new(0));
    let cut = Rc::new(Cell::new(false));
    let (seen, done) = (Rc::clone(&changes), Rc::clone(&cut));
    let mut platform = TestPlatform::new();
    platform.set_clipboard_completion(ClipboardCompletion::Deferred);
    let calls = run(
        &mut platform,
        field_window(&changes),
        Box::new(move |shell, mut context, calls, turn| {
            if turn == 0 {
                act(shell, &mut context, calls, |app| {
                    select_all(app);
                    shortcut(app, "x");
                });
                assert_eq!(seen.get(), 0, "not before the write has ended");
                return;
            }
            if *context.event == PlatformEvent::Wake {
                let id = context.shared.window_ids()[0];
                let shared = context.shared;
                let mut context = EventContext {
                    platform: context.platform,
                    shared,
                    event: context.event,
                    windows: context.windows,
                };
                // Not lent: nothing has happened to the window's tree.
                assert_eq!(
                    value(&context.windows.get_mut(id).expect("open").tree),
                    "hello"
                );
                handle(shell, context, calls);
                done.set(true);
            }
        }),
    );
    assert!(cut.get(), "nothing woke the loop");
    assert_eq!(changes.get(), 1);
    assert_eq!(calls, [Call::Write("hello".into()), Call::Redraw]);
}

/// The next event applies what has ended, before anything it brings.
#[test]
fn a_paste_that_ended_is_applied_before_the_next_event() {
    let changes = Rc::new(Cell::new(0));
    let applied = Rc::new(Cell::new(false));
    let (seen, done) = (Rc::clone(&changes), Rc::clone(&applied));
    let mut platform = TestPlatform::new();
    platform.set_clipboard("new");
    platform.set_clipboard_completion(ClipboardCompletion::Deferred);
    run(
        &mut platform,
        field_window(&changes),
        Box::new(move |shell, mut context, calls, turn| {
            if turn == 0 {
                act(shell, &mut context, calls, |app| {
                    select_all(app);
                    shortcut(app, "v");
                });
            } else if turn == 1 {
                let seen = Rc::clone(&seen);
                act(shell, &mut context, calls, move |_| {
                    assert_eq!(seen.get(), 1, "pasted first");
                });
                done.set(true);
            }
        }),
    );
    assert!(applied.get());
}

#[test]
fn a_late_cut_leaves_a_field_that_changed_alone() {
    type Change = fn(&mut RunningWindow, &Rc<Cell<u32>>);
    let edited: Change = |window, _| {
        let field = field_at(&window.tree, 0);
        window.tree.edit_text_field(field, "hello!", 6, Some(0));
    };
    let refocused: Change = |window, _| {
        let field = field_at(&window.tree, 1);
        window.tree.focus_text_field(field);
    };
    // Same ids and value, in another tree.
    let replaced: Change = |window, changes| {
        let changes = Rc::clone(changes);
        let mut other = mikui_core::components::Mikui::new()
            .child(TextField::new("hello").on_change(move |_| changes.set(changes.get() + 1)))
            .child(TextField::new("other"));
        let field = field_at(other.tree_mut(), 0);
        other.tree_mut().focus_text_field(field);
        other.tree_mut().edit_text_field(field, "hello", 5, Some(0));
        std::mem::swap(&mut window.tree, other.tree_mut());
    };
    for (name, change) in [
        ("edited", edited),
        ("refocused", refocused),
        ("replaced", replaced),
    ] {
        let changes = Rc::new(Cell::new(0));
        let ended = Rc::new(Cell::new(false));
        let done = Rc::clone(&ended);
        let counted = Rc::clone(&changes);
        let mut platform = TestPlatform::new();
        platform.set_clipboard_completion(ClipboardCompletion::Deferred);
        run(
            &mut platform,
            field_window(&changes),
            Box::new(move |shell, mut context, calls, turn| {
                if turn == 0 {
                    act(shell, &mut context, calls, |app| {
                        select_all(app);
                        shortcut(app, "x");
                    });
                    let id = context.shared.window_ids()[0];
                    change(context.windows.get_mut(id).expect("open"), &counted);
                } else {
                    handle(shell, context, calls);
                    done.set(true);
                }
            }),
        );
        assert!(ended.get(), "{name}");
        assert_eq!(platform.clipboard(), "hello", "{name}");
        assert_eq!(changes.get(), 0, "{name}");
    }
}

#[test]
fn a_late_cut_leaves_a_composition_alone() {
    let changes = Rc::new(Cell::new(0));
    let mut platform = TestPlatform::new();
    platform.set_clipboard_completion(ClipboardCompletion::Deferred);
    run(
        &mut platform,
        field_window(&changes),
        Box::new(|shell, mut context, calls, turn| {
            if turn != 0 {
                handle(shell, context, calls);
                return;
            }
            act(shell, &mut context, calls, |app| {
                select_all(app);
                shortcut(app, "x");
            });
            act(shell, &mut context, calls, |app| {
                let core = app.core().expect("core");
                let field = field_at(core.borrow().tree(), 0);
                app.ime_target = Some(field);
                app.apply_text_field_ime(Ime::Enabled);
                assert!(app.apply_text_field_ime(Ime::Preedit("x".into(), None)));
            });
        }),
    );
    assert_eq!(changes.get(), 0);
}

#[test]
fn a_late_cut_of_a_closed_window_changes_nothing() {
    let (closed, open) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let woken = Rc::new(Cell::new(false));
    let seen = Rc::clone(&woken);
    let mut platform = TestPlatform::new();
    platform.set_clipboard_completion(ClipboardCompletion::Deferred);
    // Queued events go before completions.
    platform.push_event(PlatformEvent::CloseRequested(WindowId::new(1)));
    let application = Application::new()
        .window(field_window(&closed))
        .window(field_window(&open));
    run_windows(
        &mut platform,
        application,
        Box::new(move |shell, mut context, calls, turn| {
            if turn == 0 {
                // The host takes one window, so it does not see `Started`.
                act(shell, &mut context, calls, |app| {
                    select_all(app);
                    shortcut(app, "x");
                });
                // The other window's field is in the very same state.
                let id = context.shared.window_ids()[1];
                let tree = &mut context.windows.get_mut(id).expect("open").tree;
                let field = field_at(tree, 0);
                tree.focus_text_field(field);
                tree.edit_text_field(field, "hello", 5, Some(0));
                return;
            }
            if *context.event == PlatformEvent::Wake {
                seen.set(true);
            }
            handle(shell, context, calls);
        }),
    );
    assert!(woken.get());
    assert_eq!((closed.get(), open.get()), (0, 0));
}

#[test]
fn a_late_paste_into_a_one_time_code_needs_it_as_it_was() {
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Meanwhile {
        Nothing,
        Typed,
        FocusMoved,
    }
    for meanwhile in [Meanwhile::Nothing, Meanwhile::Typed, Meanwhile::FocusMoved] {
        let completed = Rc::new(Cell::new(0));
        let fired = Rc::clone(&completed);
        let window =
            Window::new().child(InputOtp::new(4).on_complete(move || fired.set(fired.get() + 1)));
        let mut platform = TestPlatform::new();
        platform.set_clipboard("1234");
        platform.set_clipboard_completion(ClipboardCompletion::Deferred);
        run(
            &mut platform,
            window,
            Box::new(move |shell, mut context, calls, turn| {
                if turn != 0 {
                    handle(shell, context, calls);
                    return;
                }
                let id = context.shared.window_ids()[0];
                let tree = &context.windows.get_mut(id).expect("open").tree;
                let otp = tree
                    .nodes()
                    .find(|node| matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "input_otp"))
                    .expect("an input")
                    .id;
                act(shell, &mut context, calls, |app| {
                    app.interaction.focused_node = Some(otp);
                    shortcut(app, "v");
                });
                let window = context.windows.get_mut(id).expect("open");
                match meanwhile {
                    Meanwhile::Nothing => {}
                    Meanwhile::Typed => {
                        mikui_core::components::input_otp::replace_value(
                            &mut window.tree,
                            otp,
                            "9",
                        );
                    }
                    Meanwhile::FocusMoved => window.interaction.focused_node = None,
                }
            }),
        );
        let expected = u32::from(meanwhile == Meanwhile::Nothing);
        assert_eq!(completed.get(), expected, "{meanwhile:?}");
    }
}

#[test]
fn the_pointers_shape_is_set_through_the_platform() {
    let mut platform = TestPlatform::new();
    let calls = run(
        &mut platform,
        Window::new().child(Button::new("press").on_press(|| {})),
        Box::new(|shell, mut context, calls, turn| {
            if turn != 0 {
                return;
            }
            act(shell, &mut context, calls, |app| {
                app.rebuild_scene_from_tree();
                let rect = app.hit_test_entries()[0].rect;
                app.pointer.update_cursor_raw(
                    f64::from(rect.origin.x + rect.size.width / 2.0),
                    f64::from(rect.origin.y + rect.size.height / 2.0),
                );
                app.update_cursor_icon();
                app.pointer.update_cursor_raw(1000.0, 700.0);
                app.update_cursor_icon();
            });
        }),
    );
    assert_eq!(
        calls,
        [
            Call::Cursor(CursorKind::Pointer),
            Call::Cursor(CursorKind::Default),
        ]
    );
}

#[test]
fn the_input_method_is_switched_off_and_on_in_order_with_a_logical_caret() {
    let areas = Rc::new(RefCell::new(Vec::new()));
    let laid_out = Rc::clone(&areas);
    let mut platform = TestPlatform::new();
    for _ in 0..4 {
        platform.push_event(PlatformEvent::Waiting);
    }
    let calls = run(
        &mut platform,
        field_window(&Rc::default()),
        Box::new(move |shell, mut context, calls, turn| {
            // What the `Waiting` of a turn finds: the first field, the second,
            // then none. A `Waiting` flushes the input method.
            match turn {
                0 => act(shell, &mut context, calls, |app| {
                    app.ui_scale = 2.0;
                    select_all(app);
                    app.rebuild_scene_from_tree();
                    let core = app.core().expect("core");
                    for nth in [0, 1] {
                        let field = field_at(core.borrow().tree(), nth);
                        let layout = app.layouts.iter().find(|layout| layout.node == field);
                        let rect = layout.expect("laid out").rect;
                        laid_out.borrow_mut().push(CoreRect::new(
                            CorePoint::new(rect.origin.x * 2.0, rect.origin.y * 2.0),
                            CoreSize::new(rect.size.width * 2.0, rect.size.height * 2.0),
                        ));
                    }
                    let first = field_at(core.borrow().tree(), 0);
                    app.reset_native_text_field_ime(Some(first));
                }),
                2 => act(shell, &mut context, calls, |app| {
                    let core = app.core().expect("core");
                    let second = field_at(core.borrow().tree(), 1);
                    core.borrow_mut().tree_mut().focus_text_field(second);
                    app.reset_native_text_field_ime(Some(second));
                }),
                // Linux takes the turn between for the second field.
                4 => act(shell, &mut context, calls, |app| {
                    app.reset_native_text_field_ime(None);
                }),
                _ => {}
            }
            if *context.event == PlatformEvent::Waiting {
                handle(shell, context, calls);
            }
        }),
    );
    let ime: Vec<_> = calls
        .into_iter()
        .filter(|call| matches!(call, Call::Ime(..)))
        .collect();
    let areas = areas.borrow();
    let (first, second) = (areas[0], areas[1]);
    assert_ne!(first, second);
    assert_eq!(
        ime,
        [
            // No caret was told yet.
            Call::Ime(CoreRect::default(), true),
            Call::Ime(first, true),
            Call::Ime(first, false),
            Call::Ime(first, true),
            Call::Ime(second, true),
            Call::Ime(second, false),
        ]
    );
}

#[test]
fn redraws_and_the_caret_blink_timer_go_through_the_platform() {
    let timers = Rc::new(Cell::new(0));
    let fired = Rc::clone(&timers);
    let mut platform = TestPlatform::new();
    platform.push_event(PlatformEvent::Waiting);
    let calls = run(
        &mut platform,
        field_window(&Rc::default()),
        Box::new(move |shell, mut context, calls, turn| match context.event {
            PlatformEvent::Timer(TICK) => fired.set(fired.get() + 1),
            PlatformEvent::Waiting => handle(shell, context, calls),
            _ if turn == 0 => act(shell, &mut context, calls, |app| {
                select_all(app);
                app.request_redraw();
            }),
            _ => {}
        }),
    );
    // One redraw for the request, one for the caret that has just appeared.
    assert_eq!(calls, [Call::Redraw, Call::Redraw, Call::Timer(TICK)]);
    assert_eq!(timers.get(), 1);
    assert!(platform.now() > Duration::ZERO && platform.now() <= Duration::from_secs(1));
}

#[test]
fn a_close_request_closes_the_window_through_the_platform() {
    let requested = Rc::new(Cell::new(false));
    let seen = Rc::clone(&requested);
    let mut platform = TestPlatform::new();
    platform.push_event(PlatformEvent::CloseRequested(WindowId::new(1)));
    // Never delivered: the loop ends with its last window.
    platform.push_event(PlatformEvent::Waiting);
    let calls = run(
        &mut platform,
        field_window(&Rc::default()),
        Box::new(move |shell, context, calls, _| {
            if matches!(context.event, PlatformEvent::CloseRequested(_)) {
                seen.set(true);
                handle(shell, context, calls);
            } else {
                assert_eq!(*context.event, PlatformEvent::Started);
            }
        }),
    );
    assert!(requested.get());
    assert_eq!(platform.window_count(), 0);
    assert_eq!(calls, []);
}

/// The window's own events, without the renderer a real window needs.
#[test]
fn pointer_focus_and_theme_events_behave_and_reach_the_platform() {
    let presses = Rc::new(Cell::new(0));
    let pressed = Rc::clone(&presses);
    let mut platform = TestPlatform::new();
    let calls = run(
        &mut platform,
        Window::new().child(Button::new("press").on_press(move || pressed.set(pressed.get() + 1))),
        Box::new(move |shell, mut context, calls, turn| {
            if turn != 0 {
                return;
            }
            let presses = Rc::clone(&presses);
            act(shell, &mut context, calls, move |app| {
                app.rebuild_scene_from_tree();
                let rect = app.hit_test_entries()[0].rect;
                let device_id = DeviceId::dummy();
                let send = |app: &mut WgpuApp, event| app.own_window_event(event, &mut None);
                let button = |state| WindowEvent::MouseInput {
                    device_id,
                    state,
                    button: MouseButton::Left,
                };
                send(
                    app,
                    WindowEvent::CursorMoved {
                        device_id,
                        position: PhysicalPosition::new(
                            f64::from(rect.origin.x + rect.size.width / 2.0),
                            f64::from(rect.origin.y + rect.size.height / 2.0),
                        ),
                    },
                );
                send(app, button(ElementState::Pressed));
                send(app, button(ElementState::Released));
                assert_eq!(presses.get(), 1);
                // Losing the window's focus cancels a held press.
                send(app, button(ElementState::Pressed));
                send(app, WindowEvent::Focused(false));
                send(app, button(ElementState::Released));
                assert_eq!(presses.get(), 1);
                app.set_theme_mode(ThemeMode::System);
                app.rebuild_scene_from_tree();
                app.outbox
                    .as_ref()
                    .expect("set")
                    .push(Effect::Cursor(CursorKind::Text));
                send(app, WindowEvent::ThemeChanged(Theme::Dark));
                assert_eq!(app.theme.tokens.surface, WgpuTheme::dark().tokens.surface);
            });
        }),
    );
    assert!(
        calls.contains(&Call::Cursor(CursorKind::Pointer)),
        "{calls:?}"
    );
    // The theme change asked for its frame after what came before it.
    let mark = calls
        .iter()
        .position(|call| *call == Call::Cursor(CursorKind::Text))
        .expect("the mark");
    assert_eq!(calls[mark + 1..], [Call::Redraw]);
}

/// Between a press and its release a state turns the button off, and nothing
/// is drawn: the release finds the button as it is now.
#[test]
fn a_release_after_a_view_changed_does_not_use_the_old_hit_areas() {
    let presses = Rc::new(Cell::new(0));
    let pressed = Rc::clone(&presses);
    let application = Application::new();
    let off = application.state(false);
    let application = application.window(Window::new().view(move |_| {
        let pressed = Rc::clone(&pressed);
        Button::new("press")
            .disabled(off.get())
            .on_press(move || pressed.set(pressed.get() + 1))
    }));
    let release = || WindowEvent::MouseInput {
        device_id: DeviceId::dummy(),
        state: ElementState::Released,
        button: MouseButton::Left,
    };
    let steps = Rc::new(Cell::new(0));
    let done = Rc::clone(&steps);
    let mut platform = TestPlatform::new();
    run_windows(
        &mut platform,
        application,
        Box::new(move |shell, mut context, calls, _| match context.event {
            PlatformEvent::Started => {
                act(shell, &mut context, calls, |app| {
                    app.rebuild_scene_from_tree();
                    let rect = app.hit_test_entries()[0].rect;
                    let device_id = DeviceId::dummy();
                    let position = PhysicalPosition::new(
                        f64::from(rect.origin.x + rect.size.width / 2.0),
                        f64::from(rect.origin.y + rect.size.height / 2.0),
                    );
                    for event in [
                        WindowEvent::CursorMoved {
                            device_id,
                            position,
                        },
                        WindowEvent::MouseInput {
                            device_id,
                            state: ElementState::Pressed,
                            button: MouseButton::Left,
                        },
                    ] {
                        app.own_window_event(event, &mut None);
                    }
                });
                off.set(true);
                done.set(1);
            }
            PlatformEvent::Wake => {
                handle(shell, context, calls);
                done.set(2);
            }
            PlatformEvent::Redraw(_) => {
                // The release arrives before the redraw is served. Without a
                // native window the host only gets ready for it, and the test
                // hands it over.
                let native = Native::Window(winit::window::WindowId::dummy(), release());
                let cell = RefCell::new(Shared::default());
                cell.borrow_mut().native = Some(native);
                shell.handle(&mut context, &cell);
                act(shell, &mut context, calls, |app| {
                    app.own_window_event(release(), &mut None);
                });
                done.set(3);
            }
            _ => {}
        }),
    );
    assert_eq!(steps.get(), 3);
    assert_eq!(presses.get(), 0, "a button that is off was pressed");
}

#[test]
fn the_platform_is_told_of_a_password_before_its_input_method_goes_on() {
    let window = Window::new()
        .child(TextField::new("name"))
        .child(TextField::new("secret").kind(TextFieldKind::Password));
    let mut platform = TestPlatform::new();
    let calls = run(
        &mut platform,
        window,
        Box::new(|shell, mut context, calls, turn| {
            if turn != 0 {
                return;
            }
            for nth in [0, 1, 0] {
                act(shell, &mut context, calls, |app| {
                    let core = app.core().expect("core");
                    let field = field_at(core.borrow().tree(), nth);
                    app.pending_ime_target = Some(Some(field));
                    app.flush_native_text_field_ime();
                    // The next turn, for a system that waits one.
                    app.flush_native_text_field_ime();
                });
            }
        }),
    );
    let told: Vec<_> = calls
        .iter()
        .filter_map(|call| match call {
            Call::Password(password) => Some(if *password { "password" } else { "normal" }),
            Call::Ime(_, true) => Some("on"),
            Call::Ime(_, false) => Some("off"),
            _ => None,
        })
        .collect();
    assert_eq!(
        told,
        ["normal", "on", "off", "password", "on", "off", "normal", "on"]
    );
}

/// What the window was told of its input method and of frames, in order.
fn ime_calls(calls: &Calls) -> Vec<&'static str> {
    std::mem::take(&mut *calls.borrow_mut())
        .into_iter()
        .filter_map(|call| match call {
            Call::Ime(_, true) => Some("on"),
            Call::Ime(_, false) => Some("off"),
            Call::Redraw => Some("redraw"),
            _ => None,
        })
        .collect()
}

#[test]
fn a_hosted_window_on_linux_waits_a_turn_between_two_sessions() {
    for (system, waits) in [("linux", true), ("macos", false), ("windows", false)] {
        let mut shell = Shell::for_platform(system).expect("a host");
        let calls = Calls::default();
        let seen = Rc::clone(&calls);
        let application = Application::new().window(field_window(&Rc::default()));
        application
            .run_on(&mut TestPlatform::new(), move |mut context| {
                if *context.event != PlatformEvent::Started {
                    return;
                }
                // What the loop's waiting turn runs.
                let turn = |app: &mut WgpuApp| {
                    app.on_about_to_wait_tick();
                };
                let focus = |app: &mut WgpuApp, nth: usize| {
                    let core = app.core().expect("core");
                    let field = field_at(core.borrow().tree(), nth);
                    core.borrow_mut().tree_mut().focus_text_field(field);
                    app.reset_native_text_field_ime(Some(field));
                };
                act(&mut shell, &mut context, &seen, |app| {
                    focus(app, 0);
                    turn(app);
                });
                assert!(ime_calls(&seen).contains(&"on"), "{system}");

                act(&mut shell, &mut context, &seen, |app| {
                    focus(app, 1);
                    turn(app);
                });
                let mut moved = ime_calls(&seen);
                moved.retain(|&call| call != "redraw" || waits);
                if !waits {
                    // The new field's caret area follows.
                    assert_eq!(moved[..2], ["off", "on"], "{system}");
                    return;
                }
                // Off alone, and a frame asked for, which brings the next turn.
                assert_eq!(moved, ["off", "redraw"], "{system}");
                // That frame tells no caret, which would turn it on again.
                act(&mut shell, &mut context, &seen, |app| {
                    app.own_window_event(WindowEvent::RedrawRequested, &mut None);
                });
                assert!(!ime_calls(&seen).contains(&"on"), "{system}");
                act(&mut shell, &mut context, &seen, |app| {
                    // The commit of the editor that was left.
                    assert!(!app.apply_text_field_ime(Ime::Commit("late".into())));
                    turn(app);
                });
                assert!(ime_calls(&seen).contains(&"on"), "{system}");
            })
            .expect("run");
    }
}

#[test]
fn the_appearance_reaches_the_app_at_the_start_and_once_when_it_changes() {
    let mut platform = TestPlatform::new();
    for _ in 0..4 {
        platform.push_event(PlatformEvent::Waiting);
    }
    let waited = Rc::new(Cell::new(0));
    let seen = Rc::clone(&waited);
    let application = Application::new()
        .appearance(ThemeMode::Dark)
        .window(Window::new());
    run_windows(
        &mut platform,
        application,
        Box::new(move |shell, mut context, calls, _| {
            let redraws = || {
                let calls = calls.borrow();
                calls.iter().filter(|call| **call == Call::Redraw).count()
            };
            if *context.event == PlatformEvent::Started {
                handle(shell, context, calls);
                return;
            }
            if *context.event != PlatformEvent::Waiting {
                return;
            }
            seen.set(seen.get() + 1);
            let turn = seen.get();
            // What the events so far left, before this one.
            act(shell, &mut context, calls, |app| {
                let dark = app.theme == WgpuTheme::dark();
                match turn {
                    1 => {
                        assert_eq!(app.theme_mode(), ThemeMode::Dark);
                        assert!(dark);
                        app.set_theme(WgpuTheme::default());
                    }
                    // What the program chose stayed.
                    2 => assert!(!dark),
                    3 => {
                        assert_eq!(app.theme_mode(), ThemeMode::System);
                        app.set_theme(WgpuTheme::dark());
                    }
                    _ => assert!(dark),
                }
            });
            if turn == 2 {
                context.shared.set_appearance(ThemeMode::System);
            }
            let before = redraws();
            handle(shell, context, calls);
            assert_eq!(redraws() - before, usize::from(turn == 2), "turn {turn}");
        }),
    );
    assert_eq!(waited.get(), 4);
}
