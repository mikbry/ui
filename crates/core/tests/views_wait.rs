//! A host may have a window's views wait for its next redraw.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use mikui_core::application::{Application, EventContext, RunningWindow, Window};
use mikui_core::components::Text;
use mikui_core::platform::{PlatformEvent, TestPlatform, TimerToken};
use mikui_runtime::NodeKind;

/// Set after each step, and served once the loop has nothing else to do.
const NEXT: TimerToken = TimerToken::new(1);

fn shown(window: &RunningWindow) -> String {
    let text = window.tree.nodes().find_map(|node| match &node.kind {
        NodeKind::Text(text) => Some(text.content.clone()),
        _ => None,
    });
    text.expect("a text")
}

fn window<'a>(cx: &'a mut EventContext<'_>, at: usize) -> &'a mut RunningWindow {
    let id = cx.shared.window_ids()[at];
    cx.windows.get_mut(id).expect("open")
}

#[test]
fn waiting_views_run_before_the_redraws_handler_and_wake_nothing() {
    let app = Application::new();
    let value = app.state(0);
    let task_ran = Rc::new(Cell::new(false));
    let view = move |_| Text::new(value.get().to_string());

    let (wakes, step, done) = (Cell::new(0), Cell::new(0), Rc::new(Cell::new(false)));
    let (ran, finished) = (Rc::clone(&task_ran), Rc::clone(&done));
    app.window(Window::new().view(view))
        .window(Window::new().view(view))
        .window(Window::new().child(Text::new("no view")))
        .run_on(&mut TestPlatform::new(), move |mut cx| {
            match cx.event {
                PlatformEvent::Started => {
                    assert!(window(&mut cx, 0).wait_for_redraw());
                    assert!(!window(&mut cx, 2).wait_for_redraw(), "it has no view");
                    value.set(1);
                    let ran = Rc::clone(&ran);
                    cx.shared.scope().spawn(async move { ran.set(true) });
                }
                PlatformEvent::Wake => wakes.set(wakes.get() + 1),
                // What the next step finds: the loop went quiet.
                PlatformEvent::Timer(NEXT) => match step.replace(step.get() + 1) {
                    0 => {
                        assert_eq!(wakes.get(), 1, "a held view woke the loop again");
                        assert!(task_ran.get());
                        assert!(window(&mut cx, 0).views_waiting());
                        assert_eq!(shown(window(&mut cx, 0)), "0");
                        assert!(!window(&mut cx, 0).take_views_ran());
                        assert_eq!(shown(window(&mut cx, 1)), "1", "held with the other");
                        assert!(window(&mut cx, 1).take_views_ran());
                        let id = cx.shared.window_ids()[0];
                        cx.platform.request_redraw(id);
                    }
                    1 => {
                        assert!(window(&mut cx, 0).wait_for_redraw());
                        value.set(2);
                    }
                    2 => {
                        assert_eq!(shown(window(&mut cx, 0)), "1");
                        // A redraw that does not come.
                        assert!(window(&mut cx, 0).release_views());
                        assert!(!window(&mut cx, 0).release_views(), "nothing is left");
                        cx.platform.wake_handle().wake().expect("open");
                    }
                    _ => {
                        assert_eq!(shown(window(&mut cx, 0)), "2");
                        finished.set(true);
                        return;
                    }
                },
                PlatformEvent::Redraw(_) => {
                    assert_eq!(shown(window(&mut cx, 0)), "1", "before the handler");
                    assert!(window(&mut cx, 0).take_views_ran());
                    assert!(!window(&mut cx, 0).views_waiting());
                }
                _ => return,
            }
            cx.platform.set_timer(Duration::from_secs(1), NEXT);
        })
        .expect("run");
    assert!(done.get());
}
