//! What a run keeps and removes: attachments of a directly lowered tree, and,
//! through a view on the test platform, the open state of a disclosure.

mod common;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use common::{below, buttons, Screen};
use mikui_core::application::{Application, Cx, EventContext, RunningWindow, ViewError, Window};
use mikui_core::components::{
    disclosure, element_command, Button, Collapsible, CollapsibleContent, CollapsibleTrigger,
    Component, LowerToTree, LoweringRegistry, Text, View,
};
use mikui_core::platform::{PlatformEvent, TestPlatform, TimerToken};
use mikui_core::state::State;
use mikui_runtime::{AppTree, ClassParseError, NodeId, NodeKind};

type Step = Box<dyn FnMut(&mut EventContext<'_>)>;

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
