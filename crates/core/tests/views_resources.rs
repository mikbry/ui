//! Resources of a view on the test platform (#1332): what starts a request, what
//! ends it, and what shows meanwhile.

mod common;

use std::cell::{Cell, RefCell};
use std::future::poll_fn;
use std::rc::Rc;
use std::task::{Poll, Waker};
use std::time::Duration;

use common::{buttons, on_press, texts, Token};
use mikui_core::application::{Application, Cx, EventContext, RunningWindow, ViewError, Window};
use mikui_core::components::{Button, Component, Text, View};
use mikui_core::geometry::Rect;
use mikui_core::platform::{
    ApplicationState, CursorKind, Menu, Platform, PlatformError, PlatformEvent, ShareRequest,
    TestPlatform, TimerToken, WakeHandle, WindowId, WindowOptions,
};
use mikui_core::state::{Resource, ResourceError, State, StateError};
use mikui_runtime::NodeKind;

type Answer = Result<String, String>;
type Step = Box<dyn FnMut(&mut EventContext<'_>)>;

/// Run a step with the first window.
fn step(mut step: impl FnMut(&mut RunningWindow) + 'static) -> Step {
    Box::new(move |cx| {
        let id = cx.shared.window_ids()[0];
        step(cx.windows.get_mut(id).expect("open"));
    })
}

/// The platform gives a wake and a timer in turn, so work that wakes the loop
/// again, such as a run that starts a request, is over after a few timers.
const TIMERS_PER_STEP: usize = 5;

/// Run the steps one by one, with every task and view that is due in between.
fn drive(app: Application, steps: Vec<Step>) {
    let total = steps.len();
    let done = Rc::new(Cell::new(0));
    let taken = Rc::clone(&done);
    let mut steps = steps.into_iter().peekable();
    let mut timers = 0;
    app.run_on(&mut TestPlatform::new(), move |mut cx| {
        match cx.event {
            PlatformEvent::Started => {}
            PlatformEvent::Timer(_) => timers += 1,
            _ => return,
        }
        if timers == TIMERS_PER_STEP {
            timers = 0;
            let mut run = steps.next().expect("a step");
            run(&mut cx);
            taken.set(taken.get() + 1);
        }
        if steps.peek().is_some() {
            cx.platform.set_timer(Duration::ZERO, TimerToken::new(1));
        }
    })
    .expect("run");
    assert_eq!(done.get(), total, "not every step ran");
}

struct Request {
    key: u32,
    answer: Option<Answer>,
    waker: Option<Waker>,
}

/// Holds every request until the test answers it.
#[derive(Clone, Default)]
struct Server {
    requests: Rc<RefCell<Vec<Request>>>,
    dropped: Rc<Cell<usize>>,
}

impl Server {
    async fn load(self, key: u32) -> Answer {
        let _token = Token(Rc::clone(&self.dropped));
        let index = self.requests.borrow().len();
        self.requests.borrow_mut().push(Request {
            key,
            answer: None,
            waker: None,
        });
        poll_fn(|context| {
            let request = &mut self.requests.borrow_mut()[index];
            request.waker = Some(context.waker().clone());
            request.answer.take().map_or(Poll::Pending, Poll::Ready)
        })
        .await
    }

    fn keys(&self) -> Vec<u32> {
        let requests = self.requests.borrow();
        requests.iter().map(|request| request.key).collect()
    }

    fn answer(&self, index: usize, answer: Result<&str, &str>) {
        let waker = {
            let request = &mut self.requests.borrow_mut()[index];
            request.answer = Some(answer.map(str::to_owned).map_err(str::to_owned));
            request.waker.take()
        };
        waker.expect("polled").wake();
    }
}

type Name = Resource<String, String>;

fn status(name: Name) -> String {
    let loading = if name.loading() { "loading" } else { "idle" };
    let value = name.value().unwrap_or_else(|| "-".into());
    let error = name.error().map_or("-".into(), |error| error.to_string());
    format!("{loading} {value} {error}")
}

fn shown(window: &RunningWindow) -> Vec<String> {
    let texts = texts(&window.tree).into_iter();
    texts.map(|(_, text)| text).collect()
}

fn press(window: &mut RunningWindow, label: &str) {
    let node = buttons(&window.tree).into_iter().find(|&id| {
        matches!(&window.tree.get(id).unwrap().kind,
            NodeKind::Button(button) if button.label == label)
    });
    let node = node.unwrap_or_else(|| panic!("no button {label}"));
    let action = on_press(&window.tree, node).expect("a handler");
    window.fire_action(node, action);
}

/// A server, the texts of every run, and a window that shows the resource of
/// the key in the state.
struct Page {
    server: Server,
    runs: Rc<RefCell<Vec<String>>>,
    key: State<u32>,
    app: Application,
}

fn page() -> Page {
    let app = Application::new();
    let server = Server::default();
    let runs = Rc::<RefCell<Vec<String>>>::default();
    let key = app.state(1);
    let (asked, seen) = (server.clone(), Rc::clone(&runs));
    let app = app.window(Window::new().view(move |cx| {
        let requests = asked.keys().len();
        let load = asked.clone();
        let name = cx.resource_for(key.get(), move |key| load.clone().load(key));
        let text = status(name);
        seen.borrow_mut().push(text.clone());
        assert_eq!(asked.keys().len(), requests, "a run loads nothing");
        View::new()
            .child(Text::new(text))
            .child(Button::new("Reload").on_press(move || name.reload()))
            .child(Button::new("Cancel").on_press(move || name.cancel()))
    }));
    Page {
        server,
        runs,
        key,
        app,
    }
}

#[test]
fn a_resource_loads_once_by_itself_after_its_run_is_applied() {
    let app = Application::new();
    let server = Server::default();
    let other = app.state(0);
    let load = server.clone();
    let app = app.window(Window::new().view(move |cx| {
        let load = load.clone();
        let name = cx.resource(move || load.clone().load(7));
        View::new()
            .child(Text::new(status(name)))
            .child(Text::new(other.get().to_string()))
    }));
    let (first, second) = (server.clone(), server.clone());
    drive(
        app,
        vec![
            step(move |window| {
                assert_eq!(first.keys(), [7]);
                assert_eq!(shown(window), ["loading - -", "0"]);
                other.set(1);
            }),
            step(move |window| {
                assert_eq!(shown(window), ["loading - -", "1"]);
                second.answer(0, Ok("Ada"));
            }),
            step(move |window| {
                assert_eq!(shown(window), ["idle Ada -", "1"]);
                other.set(2);
            }),
            step(|window| assert_eq!(shown(window), ["idle Ada -", "2"])),
        ],
    );
    assert_eq!(server.keys(), [7], "later runs do not start it again");
    assert_eq!(server.dropped.get(), 1);
}

#[test]
fn a_new_key_removes_the_value_at_once_and_older_results_never_show() {
    let Page {
        server,
        runs,
        key,
        app,
    } = page();
    let [a, b, c, d] = [(); 4].map(|()| server.clone());
    drive(
        app,
        vec![
            step(move |_| a.answer(0, Ok("one"))),
            step(move |window| {
                assert_eq!(shown(window), ["idle one -"]);
                key.set(2);
            }),
            step(move |window| {
                assert_eq!(shown(window), ["loading - -"]);
                assert_eq!(b.keys(), [1, 2]);
                key.set(1);
            }),
            step(move |window| {
                // Back at the first key: neither its old value nor the
                // request between them.
                assert_eq!(c.keys(), [1, 2, 1]);
                assert_eq!(c.dropped.get(), 2, "the request for 2 is cancelled");
                c.answer(1, Ok("late"));
                assert_eq!(shown(window), ["loading - -"]);
            }),
            step(move |window| {
                assert_eq!(shown(window), ["loading - -"]);
                d.answer(2, Ok("one again"));
            }),
            step(|window| assert_eq!(shown(window), ["idle one again -"])),
        ],
    );
    // The run that gives the key reads it as loading, and is not repeated.
    assert_eq!(
        *runs.borrow(),
        [
            "loading - -",
            "idle one -",
            "loading - -",
            "loading - -",
            "idle one again -"
        ]
    );
}

#[test]
fn a_reload_keeps_the_last_value_also_when_it_fails() {
    let Page {
        server, key, app, ..
    } = page();
    let [a, b, c, d, e, f] = [(); 6].map(|()| server.clone());
    drive(
        app,
        vec![
            step(move |_| a.answer(0, Ok("one"))),
            step(|window| press(window, "Reload")),
            step(move |window| {
                assert_eq!(b.keys(), [1, 1]);
                assert_eq!(shown(window), ["loading one -"]);
                b.answer(1, Err("offline"));
            }),
            step(move |window| {
                assert_eq!(shown(window), ["idle one offline"]);
                press(window, "Reload");
                press(window, "Reload");
            }),
            step(move |window| {
                // The second press took the place of the first one, which was
                // never polled.
                assert_eq!(c.keys(), [1, 1, 1]);
                c.answer(2, Ok("two"));
                assert_eq!(shown(window), ["loading one offline"]);
            }),
            step(move |window| {
                assert_eq!(shown(window), ["idle two -"]);
                press(window, "Reload");
            }),
            step(move |window| {
                d.answer(3, Err("gone"));
                assert_eq!(shown(window), ["loading two -"]);
            }),
            step(move |window| {
                assert_eq!(shown(window), ["idle two gone"]);
                key.set(2);
            }),
            step(move |window| {
                assert_eq!(shown(window), ["loading - -"], "the old error goes too");
                e.answer(4, Err("no"));
            }),
            step(|window| assert_eq!(shown(window), ["idle - no"])),
        ],
    );
    assert_eq!(f.keys(), [1, 1, 1, 1, 2]);
}

#[test]
fn a_cancelled_request_shows_as_ended_and_delivers_nothing() {
    let Page { server, app, .. } = page();
    let [a, b] = [(); 2].map(|()| server.clone());
    drive(
        app,
        vec![
            step(move |window| {
                press(window, "Cancel");
                assert_eq!(a.dropped.get(), 1);
                a.answer(0, Ok("late"));
            }),
            step(move |window| {
                assert_eq!(shown(window), ["idle - -"]);
                press(window, "Reload");
            }),
            step(move |window| {
                assert_eq!(shown(window), ["loading - -"]);
                b.answer(1, Ok("one"));
            }),
            step(|window| assert_eq!(shown(window), ["idle one -"])),
        ],
    );
}

#[test]
fn a_discarded_run_starts_nothing_and_keeps_the_running_request() {
    let app = Application::new();
    let server = Server::default();
    let key = app.state(1);
    let bad = app.state(false);
    let handle: Rc<Cell<Option<Name>>> = Rc::default();
    let (load, given) = (server.clone(), Rc::clone(&handle));
    let app = app.window(Window::new().view(move |cx| {
        let loads = load.clone();
        let name = cx.resource_for(key.get(), move |key| loads.clone().load(key));
        given.set(Some(name));
        let mut view = View::new().child(Text::new(status(name)));
        if bad.get() {
            // Refused, and reported.
            name.reload();
            name.cancel();
            assert_eq!(name.try_reload(), Err(StateError::ViewRun));
            let loads = load.clone();
            view = view
                .child(cx.component("twin", move |cx| {
                    let loads = loads.clone();
                    let new = cx.resource(move || loads.clone().load(9));
                    Text::new(status(new))
                }))
                .child(cx.component("twin", |_| Text::new("two")));
        }
        view
    }));
    let [a, b, c] = [(); 3].map(|()| server.clone());
    drive(
        app,
        vec![
            step(move |_| {
                assert_eq!(a.keys(), [1]);
                key.set(2);
                bad.set(true);
            }),
            step(move |window| {
                let errors = window.take_errors();
                let count = |wanted: fn(&&ViewError) -> bool| errors.iter().filter(wanted).count();
                assert_eq!(count(|e| matches!(e, ViewError::Refused { .. })), 3);
                assert_eq!(count(|e| matches!(e, ViewError::Discarded { .. })), 1);
                assert_eq!(shown(window), ["loading - -"]);
                assert_eq!(b.keys(), [1]);
                assert_eq!(b.dropped.get(), 0, "it still runs");
                b.answer(0, Ok("one"));
            }),
            step(move |_| {
                let name = handle.get().expect("declared");
                assert_eq!(name.value().as_deref(), Some("one"));
                assert!(!name.loading());
                bad.set(false);
            }),
            step(move |window| {
                assert_eq!(shown(window), ["loading - -"]);
                assert_eq!(c.keys(), [1, 2], "the applied run has the new key");
            }),
        ],
    );
    assert_eq!(server.keys(), [1, 2]);
}

#[test]
fn a_component_that_panics_after_its_declaration_loads_nothing() {
    let app = Application::new();
    let server = Server::default();
    let load = server.clone();
    let app = app.window(Window::new().view(move |cx| {
        let load = load.clone();
        View::new().child(cx.component("bad", move |cx| -> Text {
            let load = load.clone();
            let _: Name = cx.resource(move || load.clone().load(1));
            panic!("no output")
        }))
    }));
    drive(
        app,
        vec![step(|window| {
            let errors = window.take_errors();
            assert!(matches!(&errors[..], [ViewError::Panicked { .. }]));
        })],
    );
    assert_eq!(server.keys(), [0; 0]);
}

fn rows(cx: Cx, order: &[u32], server: &Server) -> View {
    order.iter().fold(View::new(), |view, &key| {
        let server = server.clone();
        view.child(cx.component(key, move |cx| {
            let load = server.clone();
            let name = cx.resource_for(key, move |key| load.clone().load(key));
            Text::new(format!("{key} {}", status(name)))
        }))
    })
}

#[test]
fn a_moved_row_keeps_its_request_and_a_removed_one_stops_it() {
    let app = Application::new();
    let order = app.state(vec![1, 2, 3]);
    let server = Server::default();
    let load = server.clone();
    let app = app.window(Window::new().view(move |cx| rows(cx, &order.get(), &load)));
    let [a, b] = [(); 2].map(|()| server.clone());
    drive(
        app,
        vec![
            step(move |_| order.set(vec![3, 1])),
            step(move |window| {
                assert_eq!(a.keys(), [1, 2, 3]);
                assert_eq!(a.dropped.get(), 1, "only the removed row stops");
                a.answer(2, Ok("c"));
                a.answer(0, Ok("a"));
                assert_eq!(shown(window), ["3 loading - -", "1 loading - -"]);
            }),
            step(move |window| {
                assert_eq!(shown(window), ["3 idle c -", "1 idle a -"]);
                order.set(vec![2, 1]);
            }),
            step(move |window| {
                assert_eq!(b.keys(), [1, 2, 3, 2], "a row that comes back is new");
                assert_eq!(shown(window), ["2 loading - -", "1 idle a -"]);
            }),
        ],
    );
    assert_eq!(
        server.dropped.get(),
        4,
        "the window's end stops the last one"
    );
}

/// Shows the resource that another component declares.
fn reader(shared: State<Option<Name>>) -> impl Component {
    Text::new(shared.get().map_or("none".into(), status))
}

/// A reader outside the run, and one that read it earlier in the same run,
/// both follow a new key.
#[test]
fn every_reader_follows_a_new_key() {
    let app = Application::new();
    let server = Server::default();
    let key = app.state(1);
    let both = app.state(0);
    let shared: State<Option<Name>> = app.state(None);
    let load = server.clone();
    let app = app.window(Window::new().view(move |cx| {
        both.get();
        let load = load.clone();
        View::new()
            .child(cx.component("before", move |_| reader(shared)))
            .child(cx.component("owner", move |cx| {
                let load = load.clone();
                let name = cx.resource_for(key.get(), move |key| load.clone().load(key));
                View::new()
                    .child(Text::new(status(name)))
                    .child(Button::new("Share").on_press(move || shared.set(Some(name))))
            }))
    }));
    let [a, b] = [(); 2].map(|()| server.clone());
    drive(
        app,
        vec![
            step(move |window| {
                press(window, "Share");
                a.answer(0, Ok("one"));
            }),
            step(move |window| {
                assert_eq!(shown(window), ["idle one -", "idle one -"]);
                key.set(2);
            }),
            step(move |window| {
                assert_eq!(shown(window), ["loading - -", "loading - -"]);
                b.answer(1, Ok("two"));
            }),
            step(move |window| {
                assert_eq!(shown(window), ["idle two -", "idle two -"]);
                // Now the whole window runs, the reader before the owner.
                both.set(1);
                key.set(3);
            }),
            step(|window| assert_eq!(shown(window), ["loading - -", "loading - -"])),
        ],
    );
}

/// A poll that is running goes on until it yields, so a request that starts
/// its successor can still end. Its result does not count.
#[test]
fn a_request_that_reloads_itself_does_not_deliver() {
    let app = Application::new();
    let handle: Rc<Cell<Option<Name>>> = Rc::default();
    let calls = Rc::new(Cell::new(0));
    let (given, counted) = (Rc::clone(&handle), Rc::clone(&calls));
    let app = app.window(Window::new().view(move |cx| {
        let (handle, calls) = (Rc::clone(&given), Rc::clone(&counted));
        let name = cx.resource(move || {
            let (handle, calls) = (Rc::clone(&handle), Rc::clone(&calls));
            async move {
                calls.set(calls.get() + 1);
                if calls.get() == 1 {
                    handle.get().expect("declared").reload();
                    return Ok("first".into());
                }
                std::future::pending::<Answer>().await
            }
        });
        given.set(Some(name));
        Text::new(status(name))
    }));
    drive(
        app,
        vec![step(|window| assert_eq!(shown(window), ["loading - -"]))],
    );
    assert_eq!(calls.get(), 2);
}

#[test]
fn a_panic_in_a_request_ends_that_request_alone() {
    let app = Application::new();
    let calls = Rc::new(Cell::new(0));
    let app = app.window(Window::new().view(move |cx| {
        let calls = Rc::clone(&calls);
        // The first panic is in the function, the second in its future.
        let name: Name = cx.resource(move || {
            calls.set(calls.get() + 1);
            let call = calls.get();
            assert_ne!(call, 1, "in the function");
            async move {
                assert_ne!(call, 2, "in the future");
                Ok("fine".into())
            }
        });
        let error = match name.error() {
            Some(ResourceError::Panicked(text)) => text,
            _ => String::new(),
        };
        View::new()
            .child(Text::new(format!("{} {:?}", name.loading(), name.value())))
            .child(Text::new(error))
            .child(Button::new("Reload").on_press(move || name.reload()))
    }));
    let failed = |window: &RunningWindow, wanted: &str| {
        let shown = shown(window);
        assert_eq!(shown[0], "false None");
        assert!(shown[1].contains(wanted), "{shown:?}");
    };
    drive(
        app,
        vec![
            step(move |window| {
                failed(window, "in the function");
                press(window, "Reload");
            }),
            step(move |window| {
                failed(window, "in the future");
                press(window, "Reload");
            }),
            step(|window| assert_eq!(shown(window), ["false Some(\"fine\")", ""])),
        ],
    );
}

#[test]
fn a_handle_kept_after_its_owner_reports_closed() {
    let app = Application::new();
    let present = app.state(true);
    let handle: Rc<Cell<Option<Name>>> = Rc::default();
    let given = Rc::clone(&handle);
    let app = app.window(Window::new().view(move |cx| {
        let given = Rc::clone(&given);
        let row = cx.component("row", move |cx| {
            let name = cx.resource(std::future::pending::<Answer>);
            given.set(Some(name));
            Text::new("row")
        });
        if present.get() {
            View::new().child(row)
        } else {
            View::new()
        }
    }));
    drive(
        app,
        vec![
            step(move |_| present.set(false)),
            step(move |_| {
                let name = handle.get().expect("declared");
                assert_eq!(name.try_read(|_| ()), Err(StateError::Closed));
                assert_eq!(name.try_reload(), Err(StateError::Closed));
                name.cancel();
            }),
        ],
    );
}

#[test]
fn a_resource_in_the_place_of_a_state_is_an_error() {
    let app = Application::new();
    let swapped = app.state(false);
    let server = Server::default();
    let load = server.clone();
    let app = app.window(Window::new().view(move |cx| {
        if swapped.get() {
            let load = load.clone();
            let _: Name = cx.resource(move || load.clone().load(1));
        } else {
            cx.state(|| 0);
        }
        Text::new("same")
    }));
    drive(
        app,
        vec![
            step(move |_| swapped.set(true)),
            step(|window| {
                let errors = window.take_errors();
                let [ViewError::Discarded { reason, .. }] = &errors[..] else {
                    panic!("{errors:?}")
                };
                assert!(reason.contains("must not depend"), "{reason}");
            }),
        ],
    );
    assert_eq!(server.keys(), [0; 0]);
}

/// Two windows that show the resource of the application, with a button for
/// each of its two controls.
fn shared_page(app: Application, name: Name) -> Application {
    let view = move |_: Cx| {
        View::new()
            .child(Text::new(status(name)))
            .child(Button::new("Reload").on_press(move || name.reload()))
            .child(Button::new("Cancel").on_press(move || name.cancel()))
    };
    app.window(Window::new().view(view))
        .window(Window::new().view(view))
}

/// Every one of the two windows shows `status`.
fn both(status: &'static str) -> Step {
    Box::new(move |cx| {
        let ids = cx.shared.window_ids().to_vec();
        assert_eq!(ids.len(), 2);
        for id in ids {
            let window = cx.windows.get_mut(id).expect("open");
            assert_eq!(shown(window), [status]);
        }
    })
}

/// A [`TestPlatform`] whose application can be asked to close a window.
#[derive(Default)]
struct Closer {
    platform: TestPlatform,
    close: Rc<Cell<Option<WindowId>>>,
}

impl Platform for Closer {
    fn run(&mut self, mut app: ApplicationState) -> Result<(), PlatformError> {
        let close = Rc::clone(&self.close);
        self.platform
            .run(ApplicationState::new(move |platform, event| {
                let flow = app.deliver(platform, event);
                match close.take() {
                    Some(id) if flow.is_continue() => {
                        app.deliver(platform, PlatformEvent::CloseRequested(id))
                    }
                    _ => flow,
                }
            }))
    }

    // The application is given the platform inside, so only `run` is called.
    fn create_window(&mut self, _: &WindowOptions) -> Result<WindowId, PlatformError> {
        unreachable!()
    }
    fn close_window(&mut self, _: WindowId) {
        unreachable!()
    }
    fn wake_handle(&self) -> WakeHandle {
        unreachable!()
    }
    fn clipboard_read(&mut self, _: Box<dyn FnOnce(Result<String, PlatformError>)>) {
        unreachable!()
    }
    fn clipboard_write(&mut self, _: &str, _: Box<dyn FnOnce(Result<(), PlatformError>)>) {
        unreachable!()
    }
    fn set_ime_area(&mut self, _: WindowId, _: Rect, _: bool) {
        unreachable!()
    }
    fn set_cursor(&mut self, _: WindowId, _: CursorKind) {
        unreachable!()
    }
    fn set_timer(&mut self, _: Duration, _: TimerToken) {
        unreachable!()
    }
    fn set_menu(&mut self, _: Option<WindowId>, _: &Menu) {
        unreachable!()
    }
    fn share(&mut self, _: &ShareRequest) -> Result<(), PlatformError> {
        unreachable!()
    }
}

#[test]
fn a_resource_of_the_application_loads_once_the_loop_runs() {
    let app = Application::new();
    let server = Server::default();
    let load = server.clone();
    let name: Name = app.resource(move || load.clone().load(1));
    assert!(name.loading());
    assert_eq!((name.value(), name.error()), (None, None));
    assert_eq!(server.keys(), [0; 0], "nothing loads before the loop");

    let [a, b] = [(); 2].map(|()| server.clone());
    drive(
        shared_page(app, name),
        vec![
            both("loading - -"),
            step(move |_| a.answer(0, Ok("Ada"))),
            both("idle Ada -"),
            step(move |window| press(window, "Reload")),
            both("loading Ada -"),
            step(move |_| b.answer(1, Err("offline"))),
            both("idle Ada offline"),
            step(|window| press(window, "Reload")),
            step(|window| press(window, "Cancel")),
            both("idle Ada offline"),
        ],
    );
    assert_eq!(server.keys(), [1, 1, 1]);
    assert_eq!(server.dropped.get(), 3);
}

#[test]
fn a_resource_of_the_application_goes_on_when_a_window_closes() {
    let app = Application::new();
    let server = Server::default();
    let load = server.clone();
    let name: Name = app.resource(move || load.clone().load(1));
    let app = shared_page(app, name);
    let closer = Closer::default();
    let close = closer.close.clone();
    let answering = server.clone();
    let mut platform = closer;
    let mut turns = 0;
    app.run_on(&mut platform, move |mut cx| {
        if !matches!(cx.event, PlatformEvent::Started | PlatformEvent::Timer(_)) {
            return;
        }
        turns += 1;
        match turns {
            3 => close.set(Some(cx.shared.window_ids()[0])),
            6 => {
                assert_eq!(cx.shared.window_ids().len(), 1);
                assert_eq!(answering.dropped.get(), 0, "it still loads");
                answering.answer(0, Ok("Ada"));
            }
            9 => {
                let id = cx.shared.window_ids()[0];
                let window = cx.windows.get_mut(id).expect("open");
                assert_eq!(shown(window), ["idle Ada -"]);
            }
            _ => {}
        }
        if turns < 9 {
            cx.platform.set_timer(Duration::ZERO, TimerToken::new(1));
        }
    })
    .expect("run");
    assert_eq!(server.keys(), [1]);
}

#[test]
fn a_resource_of_the_application_ends_with_it() {
    let app = Application::new();
    let server = Server::default();
    let load = server.clone();
    let name: Name = app.resource(move || load.clone().load(1));
    drive(shared_page(app, name), vec![step(|_| {})]);
    assert_eq!(server.dropped.get(), 1);
    assert_eq!(name.try_reload(), Err(StateError::Closed));
}

#[test]
fn a_platform_without_a_loop_refuses_a_resource() {
    let app = Application::new().window(Window::new());
    let _: Name = app.resource(std::future::pending::<Answer>);
    let error = app.into_single_window().err().expect("refused").to_string();
    assert!(error.contains("resources"), "{error}");
}

/// The async program of ADR 0026, with the window's view in place of
/// `mikui::run`.
#[cfg(not(target_arch = "wasm32"))]
mod adr_example {
    use std::sync::mpsc::{channel, Receiver, Sender};
    use std::sync::{Arc, Mutex};

    use mikui_core::state::{spawn_blocking, Stop};

    use super::*;

    /// Tells the test that a request has begun or was stopped, and waits for
    /// its answer.
    #[derive(Clone)]
    struct Fetch {
        events: Sender<String>,
        answers: Arc<Mutex<Receiver<Answer>>>,
    }

    impl Fetch {
        fn fetch_user(&self, id: i32, stop: &Stop) -> Answer {
            self.events.send(format!("begin {id}")).unwrap();
            loop {
                if stop.is_set() {
                    let _ = self.events.send(format!("stop {id}"));
                    return Err("stopped".into());
                }
                let answers = self.answers.lock().unwrap();
                if let Ok(answer) = answers.recv_timeout(Duration::from_millis(1)) {
                    return answer;
                }
            }
        }
    }

    fn user(cx: Cx, fetch: Fetch) -> impl Component {
        let id = cx.state(|| 1);
        let name = cx.resource_for(id.get(), move |id| {
            let fetch = fetch.clone();
            async move {
                match spawn_blocking(move |stop| fetch.fetch_user(id, stop)).await {
                    Ok(answer) => answer,
                    Err(panic) => Err(format!("the request panicked: {panic}")),
                }
            }
        });
        let status = if name.loading() {
            "Loading".to_string()
        } else {
            name.error()
                .map(|error| format!("Error: {error}"))
                .unwrap_or_default()
        };
        View::new()
            .child(Text::new(name.value().unwrap_or_default()))
            .child(Text::new(status))
            .child(Button::new("User 1").on_press(move || id.set(1)))
            .child(Button::new("User 2").on_press(move || id.set(2)))
            .child(Button::new("Reload").on_press(move || name.reload()))
    }

    #[test]
    fn the_async_program_loads_reloads_and_stops_with_its_window() {
        let (events, seen) = channel();
        let (answer, answers) = channel();
        let fetch = Fetch {
            events,
            answers: Arc::new(Mutex::new(answers)),
        };
        let window = Window::new().view(move |cx| user(cx, fetch.clone()));
        let app = Application::new().window(window);
        // What shows, one after the other.
        let expected = [
            ["", "Loading"],
            ["Ada", ""],
            ["Ada", "Loading"],
            ["Ada", "Error: offline"],
            ["", "Loading"],
        ];
        let seen = Rc::new(seen);
        let begun = Rc::clone(&seen);
        let reached = Cell::new(0);
        let mut turns = 0;
        app.run_on(&mut TestPlatform::new(), move |mut cx| {
            if !matches!(cx.event, PlatformEvent::Started | PlatformEvent::Timer(_)) {
                return;
            }
            turns += 1;
            assert!(turns < 20_000, "stuck after {} steps", reached.get());
            let id = cx.shared.window_ids()[0];
            let window = cx.windows.get_mut(id).expect("open");
            // A request also has to have begun on its thread.
            let ready = match reached.get() {
                step @ (0 | 2 | 4) => begun.try_recv().is_ok_and(|event| {
                    let user = if step == 4 { 2 } else { 1 };
                    assert_eq!(event, format!("begin {user}"));
                    true
                }),
                _ => shown(window) == expected[reached.get()],
            };
            if ready {
                assert_eq!(shown(window), expected[reached.get()]);
                match reached.get() {
                    0 => answer.send(Ok("Ada".into())).unwrap(),
                    1 => press(window, "Reload"),
                    2 => answer.send(Err("offline".into())).unwrap(),
                    3 => press(window, "User 2"),
                    _ => {}
                }
                reached.set(reached.get() + 1);
            }
            // Without a timer the application ends, and closes its window.
            if reached.get() < expected.len() {
                std::thread::sleep(Duration::from_millis(1));
                cx.platform.set_timer(Duration::ZERO, TimerToken::new(1));
            }
        })
        .expect("run");
        let stopped = seen.recv_timeout(Duration::from_secs(20));
        assert_eq!(stopped.as_deref(), Ok("stop 2"));
    }
}
