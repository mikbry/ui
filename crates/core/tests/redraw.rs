//! Redraw requests on the test platform, and the events that name a window but
//! carry no input (#1331).

use std::cell::RefCell;
use std::rc::Rc;

use mikui_core::application::{Application, EventContext, Window};
use mikui_core::platform::{PlatformEvent, TestPlatform, TimerToken, WindowId};

/// The first window of a [`TestPlatform`].
const WINDOW: WindowId = WindowId::new(1);

/// Run one window and record every event, after `react` has seen it.
fn run(
    platform: &mut TestPlatform,
    mut react: impl FnMut(&mut EventContext<'_>, usize) + 'static,
) -> Vec<PlatformEvent> {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let events = Rc::clone(&seen);
    Application::new()
        .window(Window::new())
        .run_on(platform, move |mut context| {
            let count = events.borrow().len();
            events.borrow_mut().push(context.event.clone());
            react(&mut context, count);
        })
        .expect("run");
    let events = seen.borrow().clone();
    events
}

#[test]
fn many_redraw_requests_give_one_redraw() {
    let mut platform = TestPlatform::new();
    let events = run(&mut platform, |context, _| {
        if *context.event == PlatformEvent::Started {
            for _ in 0..3 {
                context.platform.request_redraw(WINDOW);
            }
            context.platform.request_redraw(WindowId::new(9));
        }
    });
    assert_eq!(
        events,
        [PlatformEvent::Started, PlatformEvent::Redraw(WINDOW)]
    );
    assert_eq!(platform.window(WINDOW).expect("open").redraw_requests, 3);
}

#[test]
fn redraw_and_native_name_their_window() {
    let mut platform = TestPlatform::new();
    let other = WindowId::new(9);
    for event in [
        PlatformEvent::Native(other),
        PlatformEvent::Redraw(other),
        PlatformEvent::Native(WINDOW),
        PlatformEvent::Redraw(WINDOW),
    ] {
        platform.push_event(event);
    }
    let events = run(&mut platform, |context, _| {
        let named = matches!(
            context.event,
            PlatformEvent::Native(_) | PlatformEvent::Redraw(_)
        );
        assert_eq!(context.windows.current().is_some(), named);
    });
    assert_eq!(
        events,
        [
            PlatformEvent::Started,
            PlatformEvent::Native(WINDOW),
            PlatformEvent::Redraw(WINDOW),
        ]
    );
}

#[test]
fn a_window_that_always_redraws_starves_nothing() {
    const TIMER: TimerToken = TimerToken::new(1);
    let mut platform = TestPlatform::new();
    let events = run(&mut platform, |context, count| {
        // Stop asking after a while, so that the loop ends.
        if count < 10 {
            match context.event {
                PlatformEvent::Started => {
                    context.platform.set_timer(Default::default(), TIMER);
                    context.platform.wake_handle().wake().expect("open");
                    context.platform.request_redraw(WINDOW);
                }
                PlatformEvent::Redraw(_) => context.platform.request_redraw(WINDOW),
                PlatformEvent::Wake => {
                    context.platform.wake_handle().wake().expect("open");
                }
                _ => {}
            }
        }
    });
    let first = &events[1..5];
    assert!(first.contains(&PlatformEvent::Timer(TIMER)), "{events:?}");
    assert!(
        first.contains(&PlatformEvent::Redraw(WINDOW)),
        "a wake that asks for the next holds the redraw back: {events:?}"
    );
}

#[test]
fn a_timer_that_repeats_does_not_hold_the_redraw_back() {
    const TIMER: TimerToken = TimerToken::new(1);
    let mut platform = TestPlatform::new();
    let events = run(&mut platform, |context, count| {
        if *context.event == PlatformEvent::Started {
            context.platform.request_redraw(WINDOW);
        }
        // Stop after a while, so that the loop ends.
        if count < 10 {
            context
                .platform
                .set_timer(std::time::Duration::from_millis(1), TIMER);
        }
    });
    assert!(
        events[1..4].contains(&PlatformEvent::Redraw(WINDOW)),
        "{events:?}"
    );
}

#[test]
fn a_closed_window_is_not_drawn() {
    let mut platform = TestPlatform::new();
    let events = run(&mut platform, |context, _| {
        if *context.event == PlatformEvent::Started {
            context.platform.request_redraw(WINDOW);
            context.platform.close_window(WINDOW);
        }
    });
    assert_eq!(events, [PlatformEvent::Started]);
}
