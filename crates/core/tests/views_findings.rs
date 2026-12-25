//! What a run keeps and removes: attachments of a directly lowered tree, and,
//! through a view on the test platform, the open state of a disclosure.

mod common;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use common::{below, buttons, texts, Screen, Token};
use mikui_core::application::{Application, Cx, EventContext, RunningWindow, ViewError, Window};
use mikui_core::components::{
    disclosure, element_command, Button, Collapsible, CollapsibleContent, CollapsibleTrigger,
    Component, LowerToTree, LoweringRegistry, Text, View,
};
use mikui_core::platform::{PlatformEvent, TestPlatform, TimerToken};
use mikui_core::state::{Scope, State, StateError};
use mikui_runtime::{AppTree, ClassParseError, NodeId, NodeKind};

type Step = Box<dyn FnMut(&mut EventContext<'_>)>;
type Count = Rc<Cell<usize>>;
/// What a run left for the steps to look at.
type Left<T> = Rc<Cell<Option<T>>>;

fn step(step: impl FnMut(&mut RunningWindow) + 'static) -> Step {
    let mut step = step;
    Box::new(move |cx| {
        let id = cx.shared.window_ids()[0];
        step(cx.windows.get_mut(id).expect("open"));
    })
}

/// Run the steps one by one. The views that are due run between two of them.
fn drive(app: Application, steps: Vec<Step>) {
    let total = steps.len();
    let done = Rc::new(Cell::new(0));
    let taken = Rc::clone(&done);
    let mut steps = steps.into_iter();
    let mut next = steps.next();
    app.run_on(&mut TestPlatform::new(), move |mut cx| {
        match cx.event {
            PlatformEvent::Started => {}
            PlatformEvent::Timer(_) => {
                let mut run = next.take().expect("a step");
                run(&mut cx);
                taken.set(taken.get() + 1);
                next = steps.next();
            }
            _ => return,
        }
        if next.is_some() {
            cx.platform.set_timer(Duration::ZERO, TimerToken::new(1));
        }
    })
    .expect("run");
    assert_eq!(done.get(), total, "not every step ran");
}

#[test]
fn a_binding_of_a_directly_lowered_node_goes_with_the_view() {
    let screen = Screen::default();
    let lowered = screen.build(Button::new("Copy").copy_text("old"));
    *screen.live.borrow_mut() = lowered;
    let button = buttons(&screen.live.borrow())[0];
    // Added while running, so it stays.
    screen.live.borrow_mut().set_binding(button, 7_u32);

    screen.run(Button::new("Copy")).unwrap();
    let mut live = screen.live.borrow_mut();
    assert_eq!(buttons(&live), [button]);
    assert!(element_command::dispatch(&mut live, button).is_none());
    assert_eq!(live.binding::<u32>(button), Some(&7));
}

fn disclosure_view(wrapped: State<bool>) -> Collapsible {
    let content = CollapsibleContent::new().child(Text::new("content"));
    let trigger = CollapsibleTrigger::new(Button::new("More"));
    let layout = View::new().child(trigger);
    let layout = if wrapped.get() {
        layout.child(View::new().child(content))
    } else {
        layout.child(content)
    };
    Collapsible::composed(layout)
}

/// Wraps the trigger, which loses its open state with its node.
fn moved_trigger_view(wrapped: State<bool>) -> Collapsible {
    let content = CollapsibleContent::new().child(Text::new("content"));
    let trigger = CollapsibleTrigger::new(Button::new("More"));
    let layout = if wrapped.get() {
        View::new().child(View::new().child(trigger))
    } else {
        View::new().child(trigger)
    };
    Collapsible::composed(layout.child(content)).highlight_open(true)
}

fn all(tree: &AppTree) -> Vec<NodeId> {
    below(tree, tree.root())
}

fn trigger(tree: &AppTree) -> NodeId {
    let found = all(tree).into_iter().find(|&id| {
        matches!(&tree.get(id).unwrap().kind,
            NodeKind::Custom { type_name, .. } if type_name == "disclosure_trigger")
    });
    found.expect("a trigger")
}

#[test]
fn a_replaced_panel_of_an_open_collapsible_is_shown() {
    let app = Application::new();
    let wrapped = app.state(false);
    let app = app.window(Window::new().view(move |_: Cx| disclosure_view(wrapped)));
    let before = Rc::new(Cell::new(None));
    let seen = Rc::clone(&before);
    drive(
        app,
        vec![
            step(move |window| {
                let id = trigger(&window.tree);
                disclosure::toggle_disclosure(&mut window.tree, id).expect("toggled");
                seen.set(disclosure::content_id_of(&window.tree, id));
                wrapped.set(true);
            }),
            step(move |window| {
                let id = trigger(&window.tree);
                let panel = disclosure::content_id_of(&window.tree, id).expect("a panel");
                assert_ne!(Some(panel), before.get(), "the panel was not replaced");
                assert!(disclosure::is_disclosure_open(&window.tree, id));
                assert!(!window.tree.get(panel).unwrap().resolved.hidden);
            }),
        ],
    );
}

#[test]
fn a_replaced_trigger_takes_the_highlight_with_its_closed_panel() {
    let app = Application::new();
    let wrapped = app.state(false);
    let app = app.window(Window::new().view(move |_: Cx| moved_trigger_view(wrapped)));
    let highlighted = |tree: &AppTree| {
        let root = tree.get(tree.root()).unwrap().children[0];
        let class = tree.get(root).unwrap().class.raw();
        class.split_whitespace().any(|token| token == "bg-muted")
    };
    drive(
        app,
        vec![
            step(move |window| {
                let id = trigger(&window.tree);
                disclosure::toggle_disclosure(&mut window.tree, id).expect("toggled");
                assert!(highlighted(&window.tree));
                wrapped.set(true);
            }),
            step(move |window| {
                let id = trigger(&window.tree);
                let panel = disclosure::content_id_of(&window.tree, id).expect("a panel");
                assert!(!disclosure::is_disclosure_open(&window.tree, id));
                assert!(window.tree.get(panel).unwrap().resolved.hidden);
                assert!(!highlighted(&window.tree));
            }),
        ],
    );
}

/// A custom node whose props are not an object.
struct Listed {
    names_a_node: bool,
}

impl Component for Listed {}

impl LowerToTree for Listed {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let props = if self.names_a_node {
            serde_json::json!([parent])
        } else {
            serde_json::json!(["plain"])
        };
        tree.push_custom(parent, "listed", props, "")
    }
}

#[test]
fn a_run_with_an_id_in_listed_props_is_discarded() {
    let app = Application::new().register::<Listed>();
    let names_a_node = app.state(false);
    let app = app.window(Window::new().view(move |_: Cx| {
        let label = if names_a_node.get() { "new" } else { "old" };
        View::new()
            .child(Button::new(label).on_press(|| {}))
            .child(Listed {
                names_a_node: names_a_node.get(),
            })
    }));
    let before = Rc::new(Cell::new(None));
    let seen = Rc::clone(&before);
    drive(
        app,
        vec![
            step(move |window| {
                let tree = &window.tree;
                let press = buttons(tree)[0];
                seen.set(Some((tree.subtree_revision(tree.root()), press)));
                assert_eq!(window.take_errors(), []);
                names_a_node.set(true);
            }),
            step(move |window| {
                let errors = window.take_errors();
                assert!(
                    matches!(&errors[..], [ViewError::Discarded { reason, .. }]
                        if reason.contains("not declared")),
                    "{errors:?}"
                );
                let (revision, press) = before.get().expect("seen");
                let tree = &window.tree;
                assert_eq!(tree.subtree_revision(tree.root()), revision);
                assert_eq!(labels(tree), ["old"]);
                let NodeKind::Button(button) = &tree.get(press).unwrap().kind else {
                    panic!("a button")
                };
                assert!(tree.actions().get(button.on_press.unwrap()).is_some());
            }),
        ],
    );
}

fn labels(tree: &AppTree) -> Vec<String> {
    let found = buttons(tree).into_iter();
    found
        .map(|id| match &tree.get(id).unwrap().kind {
            NodeKind::Button(button) => button.label.clone(),
            _ => unreachable!(),
        })
        .collect()
}

fn bump(count: &Count) {
    count.set(count.get() + 1);
}

fn shown(window: &RunningWindow) -> Vec<String> {
    let found = texts(&window.tree).into_iter();
    found.map(|(_, text)| text).collect()
}

/// Two components with one key, which discards a run.
fn twins(cx: Cx) -> View {
    View::new()
        .child(cx.component("twin", |_| Text::new("one")))
        .child(cx.component("twin", |_| Text::new("two")))
}

#[test]
fn a_state_or_an_owner_that_a_run_makes_beside_its_own_calls_is_refused() {
    let app = Application::new();
    let mode = app.state(0);
    let dropped = Count::default();
    let made: Left<Result<State<Token>, StateError>> = Rc::default();
    let owner: Left<Scope> = Rc::default();
    let (value, state, child) = (Rc::clone(&dropped), Rc::clone(&made), Rc::clone(&owner));
    let app = app.window(Window::new().view(move |cx| {
        let mode = mode.get();
        let view = View::new().child(Text::new(mode.to_string()));
        if mode == 0 {
            return view;
        }
        state.set(Some(cx.scope().try_state(Token(Rc::clone(&value)))));
        child.set(Some(cx.scope().child()));
        // The first of these runs is thrown away.
        if mode == 1 {
            return view.child(twins(cx));
        }
        view
    }));
    let check = move |window: &mut RunningWindow, text: &str, runs: usize| {
        assert_eq!(shown(window), [text]);
        assert_eq!(dropped.get(), runs, "the state was not freed");
        assert!(owner.get().unwrap().is_closed(), "the owner was not closed");
        let refused = made.get().unwrap().expect_err("refused");
        assert_eq!(refused, StateError::ViewRun);
        assert!(refused.to_string().contains("`cx.state`"), "{refused}");
        let errors = window.take_errors();
        let named = |error: &ViewError| {
            matches!(error, ViewError::Refused { .. })
                && error.to_string().contains("`cx.component`")
        };
        assert!(errors.iter().any(named), "{errors:?}");
    };
    let again = check.clone();
    drive(
        app,
        vec![
            step(move |_| mode.set(1)),
            step(move |window| {
                check(window, "0", 1);
                mode.set(2);
            }),
            step(move |window| again(window, "2", 2)),
        ],
    );
}

#[test]
fn a_child_built_in_a_discarded_run_runs_again_at_the_next_wake() {
    let app = Application::new();
    let bad = app.state(false);
    let value = app.state(0);
    let runs = Count::default();
    let seen = Rc::clone(&runs);
    let app = app.window(Window::new().view(move |cx| {
        let bad = bad.get();
        let seen = Rc::clone(&seen);
        let view = View::new().child(cx.component("child", move |_| {
            bump(&seen);
            Text::new(value.get().to_string())
        }));
        if bad {
            view.child(twins(cx))
        } else {
            view
        }
    }));
    let (first, second, last) = (Rc::clone(&runs), Rc::clone(&runs), runs);
    drive(
        app,
        vec![
            step(move |_| {
                bad.set(true);
                value.set(1);
            }),
            step(move |window| {
                assert_eq!(window.take_errors().len(), 1);
                assert_eq!(first.get(), 2, "built twice in one wake");
                assert_eq!(shown(window), ["0"]);
            }),
            // Nothing but the kept request woke the loop.
            step(move |window| {
                assert_eq!(second.get(), 3, "the child is still due");
                assert_eq!(shown(window), ["1"]);
                assert_eq!(window.take_errors(), []);
            }),
            step(move |_| assert_eq!(last.get(), 3, "it runs once")),
        ],
    );
}

/// Lowers to so many texts, side by side.
struct Roots(usize);

impl Component for Roots {}

impl LowerToTree for Roots {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let mut last = parent;
        for at in 0..self.0 {
            last = registry.lower(&mut Text::new(format!("root {at}")), tree, parent)?;
        }
        Ok(last)
    }
}

fn refused(errors: &[ViewError], component: &str) -> bool {
    errors.iter().any(|error| {
        let text = error.to_string();
        matches!(error, ViewError::Discarded { .. })
            && text.contains(&format!("a run of component \"{component}\""))
            && text.contains("exactly one root")
    })
}

#[test]
fn a_component_with_a_key_has_exactly_one_root() {
    for count in [0, 2] {
        let app = Application::new().register::<Roots>();
        let app = app.window(Window::new().view(move |cx| {
            View::new()
                .child(Text::new("before"))
                .child(cx.component("several", move |_| Roots(count)))
        }));
        let error = app.run_on(&mut TestPlatform::new(), |_| {});
        let error = error.expect_err("refused").to_string();
        assert!(error.contains("component \"several\""), "{error}");
        assert!(error.contains("exactly one root"), "{error}");
    }
}

#[test]
fn a_component_that_gets_a_second_root_is_refused_once_for_each_change() {
    let app = Application::new().register::<Roots>();
    let roots = app.state(1);
    let other = app.state(0);
    let runs = Count::default();
    let seen = Rc::clone(&runs);
    let app = app.window(Window::new().view(move |cx| {
        let seen = Rc::clone(&seen);
        View::new()
            .child(Text::new(other.get().to_string()))
            .child(cx.component("grows", move |_| {
                bump(&seen);
                Roots(roots.get())
            }))
    }));
    let counts: [Count; 3] = std::array::from_fn(|_| Rc::clone(&runs));
    let [first, second, third] = counts;
    drive(
        app,
        vec![
            step(move |_| roots.set(2)),
            step(move |window| {
                assert_eq!(first.get(), 2);
                let errors = window.take_errors();
                assert!(refused(&errors, "grows"), "{errors:?}");
                assert_eq!(errors.len(), 1);
                assert_eq!(shown(window), ["0", "root 0"]);
            }),
            step(move |window| {
                assert_eq!(second.get(), 2, "it runs only after a change");
                assert_eq!(window.take_errors(), []);
                // Its parent cannot take it either, and says the same.
                other.set(1);
            }),
            step(move |window| {
                assert_eq!(third.get(), 3);
                let errors = window.take_errors();
                assert!(refused(&errors, "grows"), "{errors:?}");
                assert_eq!(shown(window), ["0", "root 0"]);
                roots.set(1);
                other.set(2);
            }),
            step(move |window| {
                assert_eq!(window.take_errors(), []);
                assert_eq!(shown(window), ["2", "root 0"]);
            }),
        ],
    );
}

/// Sets a key on its own root.
struct Keyed(String);

impl Component for Keyed {}

impl LowerToTree for Keyed {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let root = registry.lower(&mut Text::new(self.0.clone()), tree, parent)?;
        tree.set_key(root, "own".into());
        Ok(root)
    }
}

#[test]
fn the_key_of_a_place_wins_over_the_one_a_component_sets_on_its_root() {
    let app = Application::new().register::<Keyed>();
    let value = app.state(0);
    let app = app.window(Window::new().view(move |cx| {
        View::new().child(cx.component("place", move |_| Keyed(value.get().to_string())))
    }));
    let node = Rc::new(Cell::new(None));
    let seen = Rc::clone(&node);
    drive(
        app,
        vec![
            step(move |window| {
                seen.set(Some(texts(&window.tree)[0].0));
                value.set(1);
            }),
            step(move |window| {
                assert_eq!(window.take_errors(), []);
                let expected = (node.get().unwrap(), "1".to_owned());
                assert_eq!(texts(&window.tree), [expected]);
            }),
        ],
    );
}

/// Two views side by side, as the output of one component.
struct Columns([Option<View>; 2]);

impl Component for Columns {}

impl LowerToTree for Columns {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let mut last = parent;
        for column in &mut self.0 {
            last = registry.lower(&mut column.take().expect("one run"), tree, parent)?;
        }
        Ok(last)
    }
}

/// Shows which of the states made so far is its own.
fn numbered(cx: Cx, name: &'static str, made: &Count, tick: State<u32>) -> impl Component {
    let made = Rc::clone(made);
    cx.component("same", move |cx| {
        let own = cx.state(|| {
            bump(&made);
            made.get()
        });
        Text::new(format!("{name} {} at {}", own.get(), tick.get()))
    })
}

#[test]
fn equal_keys_below_two_top_level_parents_are_two_places() {
    let app = Application::new().register::<Columns>();
    let swapped = app.state(0);
    let tick = app.state(0);
    let made = Count::default();
    let app = app.window(Window::new().view(move |cx| {
        let _ = swapped.get();
        Columns(
            ["left", "right"].map(|name| Some(View::new().child(numbered(cx, name, &made, tick)))),
        )
    }));
    drive(
        app,
        vec![
            step(move |window| {
                assert_eq!(shown(window), ["left 1 at 0", "right 2 at 0"]);
                tick.set(1);
            }),
            step(move |window| {
                assert_eq!(shown(window), ["left 1 at 1", "right 2 at 1"]);
                swapped.set(1);
            }),
            step(move |window| {
                assert_eq!(window.take_errors(), []);
                assert_eq!(shown(window), ["left 1 at 1", "right 2 at 1"]);
            }),
        ],
    );
}

#[test]
fn a_component_that_runs_alone_finds_the_places_of_the_full_run() {
    let app = Application::new();
    let all = app.state(0);
    let own = app.state(0);
    let tick = app.state(0);
    let made = Count::default();
    let app = app.window(Window::new().view(move |cx| {
        let _ = all.get();
        let made = Rc::clone(&made);
        View::new()
            .child(View::new())
            .child(cx.component("second", move |cx| {
                let _ = own.get();
                View::new().child(View::new().child(numbered(cx, "in", &made, tick)))
            }))
    }));
    let same = |window: &mut RunningWindow| {
        assert_eq!(window.take_errors(), []);
        assert_eq!(shown(window), ["in 1 at 0"]);
    };
    drive(
        app,
        vec![
            step(move |_| own.set(1)),
            step(move |window| {
                same(window);
                all.set(1);
            }),
            step(move |window| {
                same(window);
                own.set(2);
            }),
            step(same),
        ],
    );
}

#[test]
fn a_remote_sends_nothing_from_a_running_view() {
    let app = Application::new();
    let run = app.state(false);
    let value = app.state(0);
    let remote = value.remote();
    let handler = remote.clone();
    let results: Left<[Result<(), StateError>; 2]> = Rc::default();
    let seen = Rc::clone(&results);
    let app = app.window(Window::new().view(move |_: Cx| {
        if run.get() {
            seen.set(Some([remote.set(7), remote.update(|value| *value += 7)]));
            // A worker's change goes on while the view runs.
            #[cfg(not(target_arch = "wasm32"))]
            {
                let worker = remote.clone();
                let sent = std::thread::spawn(move || worker.update(|value| *value += 1));
                assert_eq!(sent.join().unwrap(), Ok(()));
            }
        }
        Text::new("view")
    }));
    drive(
        app,
        vec![
            step(move |_| run.set(true)),
            step(move |_| {
                assert_eq!(results.get(), Some([Err(StateError::ViewRun); 2]));
            }),
            step(move |window| {
                assert_eq!(window.take_errors(), []);
                let by_worker = usize::from(cfg!(not(target_arch = "wasm32")));
                assert_eq!(value.get(), by_worker);
                assert_eq!(handler.set(3), Ok(()));
            }),
            step(move |_| assert_eq!(value.get(), 3)),
        ],
    );
}
