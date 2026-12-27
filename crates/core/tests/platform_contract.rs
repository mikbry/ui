//! The platform trait, driven through `TestPlatform`.

use std::cell::RefCell;
use std::ops::ControlFlow;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use mikui_core::components::{textarea, Mikui, TextField, Textarea};
use mikui_core::error::MikuiError;
use mikui_core::geometry::{Point, Rect, Size};
use mikui_core::input::{InputEvent, Key};
use mikui_core::platform::{
    cut_focused_selection, ApplicationState, ClipboardCompletion, CursorKind, CutOutcome, Menu,
    MenuItem, MenuItemId, Platform, PlatformError, PlatformEvent, ShareRequest, TestPlatform,
    TimerToken, WakeClosed, WakeSource, WindowOptions,
};
use mikui_runtime::view_geometry::DisabledScope;
use mikui_runtime::{NodeId, NodeKind, TextFieldKind};

type Log<T> = Rc<RefCell<Vec<T>>>;

fn log<T>() -> Log<T> {
    Rc::new(RefCell::new(Vec::new()))
}

/// Run until idle, returning every event delivered.
fn drain(platform: &mut TestPlatform) -> Vec<PlatformEvent> {
    let events = log();
    let seen = Rc::clone(&events);
    platform
        .run(ApplicationState::new(move |_, event| {
            seen.borrow_mut().push(event);
            ControlFlow::Continue(())
        }))
        .unwrap();
    events.take()
}

fn wakes(events: &[PlatformEvent]) -> usize {
    events
        .iter()
        .filter(|event| **event == PlatformEvent::Wake)
        .count()
}

#[test]
fn a_dyn_platform_creates_closes_runs_times_and_uses_the_clipboard() {
    let mut test = TestPlatform::new();
    let platform: &mut dyn Platform = &mut test;
    let first = platform
        .create_window(&WindowOptions::new().title("one"))
        .unwrap();
    let second = platform
        .create_window(&WindowOptions::new().size(Size::new(10.0, 20.0)))
        .unwrap();
    assert_ne!(first, second);

    let seen = log();
    let read = log();
    let (events, reads) = (Rc::clone(&seen), Rc::clone(&read));
    platform
        .run(ApplicationState::new(move |platform, event| {
            events.borrow_mut().push(event.clone());
            match event {
                PlatformEvent::Started => {
                    platform.set_timer(Duration::from_millis(5), TimerToken::new(1));
                    let reads = Rc::clone(&reads);
                    platform
                        .clipboard_write("copied", Box::new(|result| assert_eq!(result, Ok(()))));
                    platform.clipboard_read(Box::new(move |result| {
                        reads.borrow_mut().push(result);
                    }));
                    ControlFlow::Continue(())
                }
                PlatformEvent::Timer(_) => {
                    platform.close_window(first);
                    platform.close_window(second);
                    ControlFlow::Break(())
                }
                _ => ControlFlow::Continue(()),
            }
        }))
        .unwrap();

    assert_eq!(
        *seen.borrow(),
        [
            PlatformEvent::Started,
            PlatformEvent::Timer(TimerToken::new(1))
        ]
    );
    assert_eq!(*read.borrow(), [Ok("copied".to_string())]);
    assert_eq!(test.window_count(), 0);
    assert_eq!(test.clipboard(), "copied");
    let third = test.create_window(&WindowOptions::default()).unwrap();
    assert!(third != first && third != second);
}

#[test]
fn timers_fire_in_virtual_time_order_and_a_replaced_one_fires_once() {
    let mut platform = TestPlatform::new();
    let ms = Duration::from_millis;
    platform.set_timer(ms(10), TimerToken::new(1));
    platform.set_timer(ms(30), TimerToken::new(2));
    platform.set_timer(ms(20), TimerToken::new(3));
    platform.set_timer(ms(20), TimerToken::new(4));
    platform.set_timer(ms(40), TimerToken::new(1));
    let fired = log();
    let seen = Rc::clone(&fired);
    platform
        .run(ApplicationState::new(move |_, event| {
            if let PlatformEvent::Timer(token) = event {
                seen.borrow_mut().push(token.get());
            }
            ControlFlow::Continue(())
        }))
        .unwrap();
    assert_eq!(*fired.borrow(), [3, 4, 2, 1]);
    assert_eq!(platform.now(), ms(40));
}

#[test]
fn a_close_request_closes_nothing_and_events_of_closed_windows_are_dropped() {
    let mut platform = TestPlatform::new();
    let window = platform.create_window(&WindowOptions::default()).unwrap();
    let request = PlatformEvent::CloseRequested(window);
    platform.push_event(request.clone());
    assert_eq!(
        drain(&mut platform),
        [PlatformEvent::Started, request.clone()]
    );
    assert!(platform.window(window).is_some());

    // Queued while open, closed before delivery.
    let input = PlatformEvent::Input {
        window,
        event: InputEvent::KeyDown(Key::Enter),
    };
    platform.push_event(request);
    platform.push_event(input);
    platform.push_event(PlatformEvent::Menu(MenuItemId::new(7)));
    let seen = log();
    let events = Rc::clone(&seen);
    platform
        .run(ApplicationState::new(move |platform, event| {
            if let PlatformEvent::CloseRequested(window) = event {
                platform.close_window(window);
            }
            events.borrow_mut().push(event);
            ControlFlow::Continue(())
        }))
        .unwrap();
    assert_eq!(
        *seen.borrow(),
        [
            PlatformEvent::Started,
            PlatformEvent::CloseRequested(window),
            PlatformEvent::Menu(MenuItemId::new(7)),
        ]
    );
}

#[test]
fn cursor_ime_menus_and_shares_are_recorded() {
    let mut platform = TestPlatform::new();
    let window = platform.create_window(&WindowOptions::default()).unwrap();
    let caret = Rect::new(Point::new(1.0, 2.0), Size::new(1.0, 16.0));
    platform.set_cursor(window, CursorKind::Text);
    platform.set_ime_area(window, caret, true);
    let menu = Menu::new()
        .item(MenuItem::Action {
            id: MenuItemId::new(1),
            label: "Quit".into(),
            enabled: true,
        })
        .item(MenuItem::Separator);
    platform.set_menu(None, &menu);
    let request = ShareRequest::new().url("https://example.com");
    assert_eq!(platform.share(&request), Ok(()));
    platform.script_share(Err(PlatformError::Unsupported("share")));
    assert_eq!(
        platform.share(&request),
        Err(PlatformError::Unsupported("share"))
    );

    let state = platform.window(window).unwrap();
    assert_eq!(state.cursor, CursorKind::Text);
    assert_eq!(state.ime_area, Some((caret, true)));
    assert_eq!(platform.menus(), [(None, menu)]);
    assert_eq!(platform.shares(), [request.clone(), request]);
}

// A browser page cannot block its thread.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_blocked_loop_ends_at_its_deadline_and_a_nested_run_is_refused() {
    let mut platform = TestPlatform::new();
    platform.block_for_wake(Duration::from_millis(20));
    let nested = log();
    let seen = Rc::clone(&nested);
    let result = platform.run(ApplicationState::new(move |platform, _| {
        let idle = ApplicationState::new(|_, _| ControlFlow::Continue(()));
        seen.borrow_mut().push(platform.run(idle).is_err());
        ControlFlow::Continue(())
    }));
    assert!(matches!(result, Err(PlatformError::Failed(_))));
    assert_eq!(*nested.borrow(), [true]);

    // A timer that keeps re-arming itself does not outlast the deadline.
    let result = platform.run(ApplicationState::new(|platform, _| {
        platform.set_timer(Duration::ZERO, TimerToken::new(1));
        ControlFlow::Continue(())
    }));
    assert!(matches!(result, Err(PlatformError::Failed(_))));
}

#[test]
fn platform_errors_cross_threads_and_convert() {
    fn assert_error<T: std::error::Error + Send + Sync + 'static>() {}
    assert_error::<PlatformError>();
    let error = MikuiError::from(PlatformError::Unsupported("tray"));
    assert!(matches!(error, MikuiError::Platform(_)));
}

#[test]
fn many_posts_before_the_loop_runs_wake_it_once_with_the_latest_value() {
    let mut platform = TestPlatform::new();
    let (sender, receiver) = platform.wake_handle().mailbox::<u32>();
    std::thread::spawn(move || {
        for value in 0..1000 {
            sender.post(value).unwrap();
        }
    })
    .join()
    .unwrap();
    assert_eq!(platform.wake_signals(), 1);
    // The sender is gone; its last value is still received.
    assert_eq!(wakes(&drain(&mut platform)), 1);
    assert_eq!(receiver.take(), Some(999));
    assert_eq!(wakes(&drain(&mut platform)), 0);
}

#[test]
fn a_post_while_the_wake_is_handled_wakes_again() {
    let mut platform = TestPlatform::new();
    let (sender, receiver) = platform.wake_handle().mailbox::<u32>();
    sender.post(1).unwrap();
    let values = log();
    let seen = Rc::clone(&values);
    platform
        .run(ApplicationState::new(move |_, event| {
            if event == PlatformEvent::Wake {
                let value = receiver.take();
                if value == Some(1) {
                    sender.post(2).unwrap();
                }
                seen.borrow_mut().push(value);
            }
            ControlFlow::Continue(())
        }))
        .unwrap();
    assert_eq!(*values.borrow(), [Some(1), Some(2)]);
}

// A browser page cannot block its thread.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_post_wakes_a_blocked_loop() {
    let mut platform = TestPlatform::new();
    platform.block_for_wake(Duration::from_secs(10));
    let (sender, receiver) = platform.wake_handle().mailbox::<u32>();
    let poster = std::cell::Cell::new(Some(sender));
    let thread = Rc::new(RefCell::new(None));
    let spawned = Rc::clone(&thread);
    let value = Rc::new(std::cell::Cell::new(None));
    let got = Rc::clone(&value);
    platform
        .run(ApplicationState::new(move |_, event| match event {
            PlatformEvent::Started => {
                let sender = poster.take().unwrap();
                *spawned.borrow_mut() = Some(std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(50));
                    sender.post(5).unwrap();
                }));
                ControlFlow::Continue(())
            }
            PlatformEvent::Wake => {
                got.set(receiver.take());
                ControlFlow::Break(())
            }
            _ => ControlFlow::Continue(()),
        }))
        .unwrap();
    thread.take().unwrap().join().unwrap();
    assert_eq!(value.get(), Some(5));
}

// A browser page cannot block its thread.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn several_posting_threads_lose_no_final_value() {
    const THREADS: usize = 4;
    const POSTS: u32 = 2000;
    let mut platform = TestPlatform::new();
    platform.block_for_wake(Duration::from_secs(30));
    let mut threads = Vec::new();
    let mut receivers = Vec::new();
    for _ in 0..THREADS {
        let (sender, receiver) = platform.wake_handle().mailbox::<u32>();
        receivers.push(receiver);
        threads.push(std::thread::spawn(move || {
            for value in 1..=POSTS {
                sender.post(value).unwrap();
                if value % 64 == 0 {
                    std::thread::yield_now();
                }
            }
        }));
    }
    let mut latest = [0; THREADS];
    platform
        .run(ApplicationState::new(move |_, event| {
            if event == PlatformEvent::Wake {
                for (latest, receiver) in latest.iter_mut().zip(&receivers) {
                    if let Some(value) = receiver.take() {
                        assert!(value > *latest);
                        *latest = value;
                    }
                }
            }
            if latest == [POSTS; THREADS] {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        }))
        .unwrap();
    for thread in threads {
        thread.join().unwrap();
    }
}

/// Counts drops, to see that values and the waker are released.
struct Dropped(Arc<AtomicUsize>);

impl Drop for Dropped {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn a_dropped_receiver_rejects_posts_without_a_wake() {
    let mut platform = TestPlatform::new();
    let drops = Arc::new(AtomicUsize::new(0));
    let (sender, receiver) = platform.wake_handle().mailbox::<Dropped>();
    drop(receiver);
    assert_eq!(sender.post(Dropped(Arc::clone(&drops))), Err(WakeClosed));
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert_eq!(wakes(&drain(&mut platform)), 0);
}

#[test]
fn a_receiver_dropped_after_a_post_withdraws_only_its_own_wake() {
    let mut platform = TestPlatform::new();
    let handle = platform.wake_handle();
    let (sender, receiver) = handle.mailbox::<u32>();
    sender.post(1).unwrap();
    sender.post(2).unwrap();
    drop(receiver);
    assert_eq!(wakes(&drain(&mut platform)), 0);

    // Another mailbox, and a plain wake, keep theirs.
    let (gone, dropped) = handle.mailbox::<u32>();
    let (kept, receiver) = handle.mailbox::<u32>();
    gone.post(1).unwrap();
    kept.post(2).unwrap();
    drop(dropped);
    assert_eq!(wakes(&drain(&mut platform)), 1);
    assert_eq!(receiver.take(), Some(2));
    handle.wake().unwrap();
    kept.post(3).unwrap();
    drop(receiver);
    assert_eq!(wakes(&drain(&mut platform)), 1);

    // A wake already delivered is not withdrawn from a later turn.
    let (old, receiver) = handle.mailbox::<u32>();
    old.post(1).unwrap();
    assert_eq!(wakes(&drain(&mut platform)), 1);
    let (new, other) = handle.mailbox::<u32>();
    new.post(2).unwrap();
    drop(receiver);
    assert_eq!(wakes(&drain(&mut platform)), 1);
    assert_eq!(other.take(), Some(2));
}

/// Posts again when dropped: deadlocks if that happens under the lock.
struct PostsOnDrop(Option<mikui_core::platform::WakeSender<PostsOnDrop>>);

impl Drop for PostsOnDrop {
    fn drop(&mut self) {
        if let Some(sender) = self.0.take() {
            let _ = sender.post(PostsOnDrop(None));
        }
    }
}

#[test]
fn a_value_replaced_while_the_waker_panics_is_dropped_unlocked() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let source = WakeSource::new(move || {
        assert!(counted.fetch_add(1, Ordering::SeqCst) != 1, "second call");
    });
    let (sender, receiver) = source.handle().mailbox::<PostsOnDrop>();
    sender.post(PostsOnDrop(Some(sender.clone()))).unwrap();
    assert!(source.take());
    let (ended, end) = std::sync::mpsc::channel();
    let poster = sender.clone();
    std::thread::spawn(move || {
        let post = std::panic::AssertUnwindSafe(|| poster.post(PostsOnDrop(None)));
        let _ = ended.send(std::panic::catch_unwind(post).is_err());
    });
    assert_eq!(end.recv_timeout(Duration::from_secs(10)), Ok(true));
    assert!(receiver.take().is_some());
}

#[test]
fn a_dropped_sender_leaves_no_wake() {
    let mut platform = TestPlatform::new();
    let (sender, receiver) = platform.wake_handle().mailbox::<u32>();
    drop(sender);
    assert_eq!(wakes(&drain(&mut platform)), 0);
    assert_eq!(receiver.take(), None);
}

#[test]
fn a_dropped_platform_rejects_posts_and_wakes() {
    let platform = TestPlatform::new();
    let handle = platform.wake_handle();
    let drops = Arc::new(AtomicUsize::new(0));
    let (sender, receiver) = handle.mailbox::<Dropped>();
    sender.post(Dropped(Arc::clone(&drops))).unwrap();
    drop(platform);
    assert_eq!(handle.wake(), Err(WakeClosed));
    assert_eq!(sender.post(Dropped(Arc::clone(&drops))), Err(WakeClosed));
    assert_eq!(drops.load(Ordering::SeqCst), 1, "only the rejected value");
    drop(receiver);
    assert_eq!(drops.load(Ordering::SeqCst), 2);
}

#[test]
fn dropping_the_source_releases_the_waker_and_calls_it_no_more() {
    let calls = Arc::new(AtomicUsize::new(0));
    let released = Arc::new(AtomicUsize::new(0));
    let (counted, guard) = (Arc::clone(&calls), Dropped(Arc::clone(&released)));
    let source = WakeSource::new(move || {
        let _keep = &guard;
        counted.fetch_add(1, Ordering::SeqCst);
    });
    let handle = source.handle();
    handle.wake().unwrap();
    handle.wake().unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(source.take());
    assert!(!source.take());
    drop(source);
    assert_eq!(released.load(Ordering::SeqCst), 1);
    assert_eq!(handle.wake(), Err(WakeClosed));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn a_panicking_waker_does_not_break_later_wakes() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let source = WakeSource::new(move || {
        assert!(counted.fetch_add(1, Ordering::SeqCst) > 0, "first call");
    });
    let handle = source.handle();
    let poisoner = handle.clone();
    assert!(std::thread::spawn(move || poisoner.wake()).join().is_err());
    handle.wake().unwrap();
    assert!(source.take());
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

/// An app with one focused editor, `value` selected from `anchor` to `caret`.
fn focused(
    component: impl mikui_core::components::Component + 'static,
) -> (Rc<RefCell<Mikui>>, NodeId) {
    let mut app = Mikui::new().child(component);
    let id = app.tree().get(app.tree().root()).unwrap().children[0];
    assert!(app.tree_mut().focus_text_field(id));
    (Rc::new(RefCell::new(app)), id)
}

type State = (String, usize, Option<usize>);

fn state(core: &Rc<RefCell<Mikui>>, id: NodeId) -> State {
    match &core.borrow().tree().get(id).unwrap().kind {
        NodeKind::TextField(field) => (field.value.clone(), field.caret, field.anchor),
        NodeKind::Custom { props, .. } => (
            props["value"].as_str().unwrap().to_string(),
            props["caret"].as_u64().unwrap() as usize,
            props["anchor"].as_u64().map(|anchor| anchor as usize),
        ),
        other => panic!("not an editor: {other:?}"),
    }
}

/// "hello world" with "hello " selected backwards.
fn field() -> (Rc<RefCell<Mikui>>, NodeId) {
    let (core, id) = focused(TextField::new("hello world"));
    core.borrow_mut()
        .tree_mut()
        .set_text_field_value(id, "hello world", 0, Some(6));
    (core, id)
}

fn cut(core: &Rc<RefCell<Mikui>>, platform: &mut TestPlatform) -> (bool, Log<CutOutcome>) {
    let outcomes = log();
    let seen = Rc::clone(&outcomes);
    let started = cut_focused_selection(
        core,
        platform,
        || false,
        move |outcome| {
            seen.borrow_mut().push(outcome);
        },
    );
    (started, outcomes)
}

fn denied() -> PlatformError {
    PlatformError::Failed("denied".into())
}

#[test]
fn the_clipboard_gets_all_that_a_cut_removes() {
    let flag = "\u{1f1eb}\u{1f1f7}";
    let (core, id) = focused(TextField::new(format!("a{flag}b")));
    core.borrow_mut()
        .tree_mut()
        .set_text_field_value(id, &format!("a{flag}b"), 10, Some(5));
    let mut platform = TestPlatform::new();
    assert!(cut(&core, &mut platform).0);
    assert_eq!(state(&core, id).0, "a");
    assert_eq!(platform.clipboard(), format!("{flag}b"));
}

#[test]
fn cut_deletes_after_an_immediate_success() {
    let (core, id) = field();
    let mut platform = TestPlatform::new();
    let (started, outcomes) = cut(&core, &mut platform);
    assert!(started);
    assert_eq!(*outcomes.borrow(), [CutOutcome::Cut]);
    assert_eq!(state(&core, id), ("world".into(), 0, None));
    assert_eq!(platform.clipboard(), "hello ");
}

#[test]
fn a_cut_reports_once_and_its_handler_can_borrow_the_app() {
    let holder: Rc<RefCell<Option<Rc<RefCell<Mikui>>>>> = Rc::default();
    let seen = log();
    let (app, reports) = (Rc::clone(&holder), Rc::clone(&seen));
    let (core, id) = focused(TextField::new("hello world").on_change(move |text| {
        let app = app.borrow().clone().unwrap();
        app.borrow_mut().tree_mut().mark_dirty();
        reports.borrow_mut().push(text);
    }));
    *holder.borrow_mut() = Some(Rc::clone(&core));
    core.borrow_mut()
        .tree_mut()
        .set_text_field_value(id, "hello world", 0, Some(6));
    let mut platform = TestPlatform::new();
    let (started, _) = cut(&core, &mut platform);
    assert!(started);
    assert_eq!(*seen.borrow(), ["world"]);
    holder.borrow_mut().take();
}

#[test]
fn cut_deletes_only_once_a_deferred_write_succeeds() {
    let (core, id) = field();
    let before = state(&core, id);
    let mut platform = TestPlatform::new();
    platform.set_clipboard_completion(ClipboardCompletion::Deferred);
    let (_, outcomes) = cut(&core, &mut platform);
    assert_eq!(state(&core, id), before);
    assert!(outcomes.borrow().is_empty());
    drain(&mut platform);
    assert_eq!(*outcomes.borrow(), [CutOutcome::Cut]);
    assert_eq!(state(&core, id), ("world".into(), 0, None));
}

#[test]
fn a_failed_write_deletes_nothing() {
    for completion in [
        ClipboardCompletion::Immediate,
        ClipboardCompletion::Deferred,
    ] {
        let (core, id) = field();
        let before = state(&core, id);
        let mut platform = TestPlatform::new();
        platform.set_clipboard("kept");
        platform.set_clipboard_completion(completion);
        platform.script_clipboard_write(Err(denied()));
        let (started, outcomes) = cut(&core, &mut platform);
        assert!(started);
        drain(&mut platform);
        assert_eq!(*outcomes.borrow(), [CutOutcome::WriteFailed(denied())]);
        assert_eq!(state(&core, id), before, "{completion:?}");
        assert_eq!(platform.clipboard(), "kept");
    }
}

#[test]
fn a_change_before_completion_deletes_nothing() {
    type Change = fn(&mut Mikui, NodeId);
    let changes: [Change; 4] = [
        |app, id| {
            app.tree_mut()
                .set_text_field_value(id, "hello there", 0, Some(6));
        },
        |app, id| {
            app.tree_mut()
                .set_text_field_value(id, "hello world", 6, Some(0));
        },
        |app, _| {
            app.tree_mut().blur_text_field();
        },
        |app, id| {
            app.tree_mut()
                .set_text_field_state(id, "hello world", 0, Some(6), "", true);
        },
    ];
    for change in changes {
        let (core, id) = field();
        let mut platform = TestPlatform::new();
        platform.set_clipboard_completion(ClipboardCompletion::Deferred);
        let (_, outcomes) = cut(&core, &mut platform);
        change(&mut core.borrow_mut(), id);
        let edited = state(&core, id);
        drain(&mut platform);
        assert_eq!(*outcomes.borrow(), [CutOutcome::FieldChanged]);
        assert_eq!(state(&core, id), edited);
    }
}

#[test]
fn a_replaced_tree_or_a_new_composition_deletes_nothing() {
    for replaced in [true, false] {
        let (core, id) = field();
        let mut platform = TestPlatform::new();
        platform.set_clipboard_completion(ClipboardCompletion::Deferred);
        let composing = Rc::new(std::cell::Cell::new(false));
        let (asked, outcomes) = (Rc::clone(&composing), log());
        let seen = Rc::clone(&outcomes);
        assert!(cut_focused_selection(
            &core,
            &mut platform,
            move || asked.get(),
            move |outcome| seen.borrow_mut().push(outcome),
        ));
        if replaced {
            let (other, same) = field();
            assert_eq!(same, id, "the new tree repeats the id");
            core.swap(&other);
        } else {
            composing.set(true);
        }
        let before = state(&core, id);
        drain(&mut platform);
        assert_eq!(*outcomes.borrow(), [CutOutcome::FieldChanged]);
        assert_eq!(state(&core, id), before);
    }
}

#[test]
fn focus_moved_to_an_identical_field_deletes_nothing() {
    let mut app = Mikui::new()
        .child(TextField::new("same"))
        .child(TextField::new("same"));
    let children = app.tree().get(app.tree().root()).unwrap().children.clone();
    for &id in &children {
        app.tree_mut().set_text_field_value(id, "same", 4, Some(0));
    }
    app.tree_mut().focus_text_field(children[0]);
    let core = Rc::new(RefCell::new(app));
    let mut platform = TestPlatform::new();
    platform.set_clipboard_completion(ClipboardCompletion::Deferred);
    let (_, outcomes) = cut(&core, &mut platform);
    core.borrow_mut().tree_mut().focus_text_field(children[1]);
    drain(&mut platform);
    assert_eq!(*outcomes.borrow(), [CutOutcome::FieldChanged]);
    for id in children {
        assert_eq!(state(&core, id), ("same".into(), 4, Some(0)));
    }
}

/// Nothing is written, deleted or reported.
fn assert_no_cut(core: &Rc<RefCell<Mikui>>, id: NodeId, composing: bool) {
    let before = state(core, id);
    let mut platform = TestPlatform::new();
    platform.set_clipboard("kept");
    let started = cut_focused_selection(
        core,
        &mut platform,
        move || composing,
        |outcome| {
            panic!("unexpected {outcome:?}");
        },
    );
    assert!(!started);
    drain(&mut platform);
    assert_eq!(platform.clipboard(), "kept");
    assert_eq!(state(core, id), before);
}

#[test]
fn a_composition_open_in_the_tree_stops_a_cut() {
    let (core, id) = field();
    core.borrow_mut().tree_mut().begin_text_composition(id);
    assert_no_cut(&core, id, false);

    // Opened while the write is under way.
    let (core, id) = field();
    let before = state(&core, id);
    let mut platform = TestPlatform::new();
    platform.set_clipboard_completion(ClipboardCompletion::Deferred);
    let (_, outcomes) = cut(&core, &mut platform);
    core.borrow_mut().tree_mut().begin_text_composition(id);
    drain(&mut platform);
    assert_eq!(*outcomes.borrow(), [CutOutcome::FieldChanged]);
    assert_eq!(state(&core, id), before);
}

#[test]
fn a_password_field_is_neither_written_nor_cut() {
    let (core, id) = focused(TextField::new("secret").kind(TextFieldKind::Password));
    core.borrow_mut()
        .tree_mut()
        .set_text_field_value(id, "secret", 6, Some(0));
    assert!(state(&core, id).2.is_some(), "has a selection");
    assert_no_cut(&core, id, false);
}

#[test]
fn a_disabled_field_is_neither_written_nor_cut() {
    let (core, id) = field();
    core.borrow_mut()
        .tree_mut()
        .set_text_field_state(id, "hello world", 0, Some(6), "", true);
    assert!(state(&core, id).2.is_some(), "has a selection");
    assert_no_cut(&core, id, false);
}

#[test]
fn nothing_is_cut_while_composing_or_without_a_selection_or_focus() {
    let (core, id) = field();
    assert_no_cut(&core, id, true);
    core.borrow_mut()
        .tree_mut()
        .set_text_field_value(id, "hello world", 3, None);
    assert_no_cut(&core, id, false);
    core.borrow_mut().tree_mut().blur_text_field();
    assert_no_cut(&core, id, false);
}

#[test]
fn a_read_only_field_is_not_cut_and_keeps_its_text() {
    let (core, id) = focused(TextField::new("share").read_only(true));
    core.borrow_mut()
        .tree_mut()
        .set_text_field_value(id, "share", 5, Some(0));
    assert_no_cut(&core, id, false);
    assert_eq!(state(&core, id), ("share".into(), 5, Some(0)));
}

#[test]
fn a_textarea_is_cut_on_success_and_untouched_on_failure() {
    let (core, id) = focused(Textarea::new("one\ntwo"));
    textarea::edit(core.borrow_mut().tree_mut(), id, |state| {
        state.move_home(false);
        state.move_left(true);
        state.move_left(true);
    });
    let before = state(&core, id);
    let mut platform = TestPlatform::new();
    platform.script_clipboard_write(Err(denied()));
    let (_, outcomes) = cut(&core, &mut platform);
    assert_eq!(*outcomes.borrow(), [CutOutcome::WriteFailed(denied())]);
    assert_eq!(state(&core, id), before);

    platform.set_clipboard_completion(ClipboardCompletion::Deferred);
    let (_, outcomes) = cut(&core, &mut platform);
    drain(&mut platform);
    assert_eq!(*outcomes.borrow(), [CutOutcome::Cut]);
    assert_eq!(platform.clipboard(), "e\n");
    assert_eq!(state(&core, id), ("ontwo".into(), 2, None));
}

#[test]
fn a_disabled_textarea_is_neither_written_nor_cut() {
    let (core, id) = focused(Textarea::new("abc"));
    {
        let mut app = core.borrow_mut();
        textarea::edit(app.tree_mut(), id, |state| state.select_all());
        let NodeKind::Custom { props, .. } = &app.tree().get(id).unwrap().kind else {
            panic!("not a textarea");
        };
        let mut props = props.clone();
        props["disabled"] = true.into();
        app.tree_mut().set_custom_props(id, &props);
    }
    assert!(state(&core, id).2.is_some(), "has a selection");
    assert_no_cut(&core, id, false);
}

#[test]
fn a_field_in_a_disabled_scope_is_neither_written_nor_cut() {
    let (core, id) = field();
    {
        let mut app = core.borrow_mut();
        let root = app.tree().root();
        app.tree_mut().set_presentation(root, DisabledScope);
        assert!(app.tree().inherits_disabled(id));
    }
    assert!(state(&core, id).2.is_some(), "has a selection");
    assert_no_cut(&core, id, false);
}

#[test]
fn a_field_made_read_only_during_the_write_keeps_its_text() {
    let (core, id) = field();
    let before = state(&core, id);
    let mut platform = TestPlatform::new();
    platform.set_clipboard_completion(ClipboardCompletion::Deferred);
    let (started, outcomes) = cut(&core, &mut platform);
    assert!(started);
    core.borrow_mut()
        .tree_mut()
        .set_class(id, "readonly")
        .unwrap();
    drain(&mut platform);
    assert_eq!(*outcomes.borrow(), [CutOutcome::ReadOnly]);
    assert_eq!(state(&core, id), before);
}

#[test]
fn a_read_only_editor_is_not_cut() {
    for (core, id) in [field(), focused(Textarea::new("hello world"))] {
        {
            let mut app = core.borrow_mut();
            let tree = app.tree_mut();
            if matches!(tree.get(id).unwrap().kind, NodeKind::Custom { .. }) {
                assert!(textarea::edit(tree, id, |state| state.select_all()));
            }
            tree.set_class(id, "readonly").unwrap();
        }
        let before = state(&core, id);
        assert_no_cut(&core, id, false);
        assert_eq!(state(&core, id), before);
    }
}
