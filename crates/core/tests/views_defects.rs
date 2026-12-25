//! What a run of a view must still do when the code it runs misbehaves, and what
//! it must keep and remove, on the test platform and through the comparison.

mod common;

use std::cell::{Cell, RefCell};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;
use std::time::Duration;

use common::Screen;
use mikui_core::application::{Application, Cx, EventContext, RunningWindow, ViewError, Window};
use mikui_core::components::{
    Button, Component, LowerToTree, LoweringRegistry, Table, TableCell, TableRow, Text, View,
};
use mikui_core::platform::{PlatformEvent, TestPlatform, TimerToken};
use mikui_core::state::State;
use mikui_runtime::reconcile::{Ids, ReconcileError, RemapIds};
use mikui_runtime::{AppTree, ButtonVariant, ClassParseError, NodeId, NodeKind};

type Step = Box<dyn FnMut(&mut RunningWindow)>;

fn step(step: impl FnMut(&mut RunningWindow) + 'static) -> Step {
    Box::new(step)
}

/// Run the steps one by one. The views that are due run between two of them.
/// An error is the message of a panic that left the loop.
fn drive(app: Application, steps: Vec<Step>) -> Result<(), String> {
    let total = steps.len();
    let done = Rc::new(Cell::new(0));
    let taken = Rc::clone(&done);
    let mut steps = steps.into_iter();
    let outcome = catch_unwind(AssertUnwindSafe(move || {
        app.run_on(&mut TestPlatform::new(), move |mut cx: EventContext<'_>| {
            match cx.event {
                PlatformEvent::Started => {}
                PlatformEvent::Timer(_) => {
                    let id = cx.shared.window_ids()[0];
                    steps.next().expect("a step")(cx.windows.get_mut(id).expect("open"));
                    taken.set(taken.get() + 1);
                }
                _ => return,
            }
            if taken.get() < total {
                cx.platform.set_timer(Duration::ZERO, TimerToken::new(1));
            }
        })
        .expect("run");
    }));
    match outcome {
        Ok(()) => {
            assert_eq!(done.get(), total, "not every step ran");
            Ok(())
        }
        Err(payload) => Err(message(payload)),
    }
}

fn message(payload: Box<dyn std::any::Any + Send>) -> String {
    let text = payload.downcast_ref::<&str>().map(|text| text.to_string());
    text.or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "not text".into())
}

fn nodes(tree: &AppTree) -> Vec<NodeId> {
    let mut found = vec![tree.root()];
    found.extend(common::below(tree, tree.root()));
    found
}

fn texts(tree: &AppTree) -> Vec<String> {
    common::texts(tree)
        .into_iter()
        .map(|(_, text)| text)
        .collect()
}

fn press(window: &mut RunningWindow, wanted: &str) {
    let found =
        nodes(&window.tree)
            .into_iter()
            .find_map(|id| match &window.tree.get(id).unwrap().kind {
                NodeKind::Button(button) if button.label == wanted => Some((id, button.on_press?)),
                _ => None,
            });
    let (node, action) = found.unwrap_or_else(|| panic!("no button {wanted}"));
    window.fire_action(node, action);
}

// ---------------------------------------------------------------------------
// A panic in what a comparison calls
// ---------------------------------------------------------------------------

/// A component with a hook that runs after a comparison. It panics while
/// `armed` is set, and otherwise notes that it ran.
struct Hooked {
    name: &'static str,
    armed: Rc<Cell<bool>>,
    ran: Rc<RefCell<Vec<&'static str>>>,
}

impl Component for Hooked {}

impl LowerToTree for Hooked {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let id = tree.push_view(parent, "")?;
        let (name, armed, ran) = (self.name, Rc::clone(&self.armed), Rc::clone(&self.ran));
        tree.set_after_run(id, move |_, _, _| {
            assert!(!armed.get(), "boom in {name}");
            ran.borrow_mut().push(name);
        });
        Ok(id)
    }
}

#[derive(Clone, Default)]
struct Hooks {
    armed: Rc<Cell<bool>>,
    never: Rc<Cell<bool>>,
    ran: Rc<RefCell<Vec<&'static str>>>,
    /// A state of the keyed component whose hook panics.
    local: Rc<Cell<Option<State<u32>>>>,
}

impl Hooks {
    fn bad(&self) -> Hooked {
        Hooked {
            name: "bad",
            armed: Rc::clone(&self.armed),
            ran: Rc::clone(&self.ran),
        }
    }

    fn good(&self, name: &'static str) -> Hooked {
        Hooked {
            name,
            armed: Rc::clone(&self.never),
            ran: Rc::clone(&self.ran),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Holder {
    Main,
    Keyed,
    Row,
}

#[derive(Clone, Copy, PartialEq)]
enum When {
    FirstRun,
    LaterRun,
    /// Only the keyed component runs again, not the view above it.
    LaterRunAlone,
}

/// A sibling with a state of its own.
fn counter(cx: Cx, hooks: &Hooks, name: &'static str) -> View {
    let count = cx.state(|| 0);
    View::new()
        .child(Text::new(format!("{name} {}", count.get())))
        .child(Button::new(format!("add {name}")).on_press(move || count.update(|n| *n += 1)))
        .child(hooks.good(name))
}

/// Two siblings around the part whose hook panics. `again` makes it run.
fn scene(
    cx: Cx,
    holder: Holder,
    again: State<u32>,
    hooks: Hooks,
    own: Rc<Cell<Option<State<u32>>>>,
) -> View {
    let version = if own.get().is_none() { again.get() } else { 0 };
    let before = hooks.clone();
    let after = hooks.clone();
    let kept = Rc::clone(&hooks.local);
    let view = View::new().child(cx.component("before", move |cx| counter(cx, &before, "before")));
    let view = match holder {
        Holder::Main => view
            .child(Text::new(format!("main {version}")))
            .child(hooks.bad()),
        Holder::Keyed => view.child(cx.component("bad", move |cx| {
            let local = cx.state(|| 0);
            own.set(Some(local));
            kept.set(Some(local));
            View::new()
                .child(Text::new(format!("bad {version}{}", local.get())))
                .child(hooks.bad())
        })),
        Holder::Row => view.child(Table::new().rows(
            cx,
            [1_u32, 2, 3],
            |&id| id,
            move |_, id| {
                let cell = TableCell::new().child(Text::new(format!("row {id} {version}")));
                let cell = if id == 2 {
                    cell.child(hooks.bad())
                } else {
                    cell.child(hooks.good("row"))
                };
                TableRow::new().cell(cell)
            },
        )),
    };
    view.child(cx.component("after", move |cx| counter(cx, &after, "after")))
}

/// The innermost holder of the node ends, it is reported, and the rest of the
/// window goes on.
fn a_panic_after_a_run_ends_only_its_holder(holder: Holder, when: When) {
    let hooks = Hooks::default();
    let app = Application::new().register::<Hooked>();
    let again = app.state(0);
    let own: Rc<Cell<Option<State<u32>>>> = Rc::default();
    hooks.armed.set(when == When::FirstRun);
    let (given, seen) = (hooks.clone(), Rc::clone(&own));
    let app = app.window(Window::new().view(move |cx| {
        // Outside of the "alone" case the main view reads `again`.
        let alone = if when == When::LaterRunAlone {
            Rc::clone(&seen)
        } else {
            Rc::default()
        };
        if when != When::LaterRunAlone {
            seen.set(None);
        }
        scene(cx, holder, again, given.clone(), alone)
    }));

    let mut steps = Vec::new();
    if when != When::FirstRun {
        let hooks = hooks.clone();
        let own = Rc::clone(&own);
        steps.push(step(move |window| {
            press(window, "add before");
            hooks.armed.set(true);
            hooks.ran.borrow_mut().clear();
            match own.get() {
                Some(local) if when == When::LaterRunAlone => local.set(1),
                _ => again.set(1),
            }
        }));
    }
    let ran = Rc::clone(&hooks.ran);
    let local = Rc::clone(&hooks.local);
    steps.push(step(move |window| {
        let errors = window.take_errors();
        assert!(
            matches!(errors.as_slice(), [ViewError::Panicked { message, .. }] if message.contains("boom")),
            "errors: {errors:?}"
        );
        let shown = texts(&window.tree);
        match holder {
            Holder::Main => assert!(shown.is_empty(), "the main view stayed: {shown:?}"),
            Holder::Keyed => {
                assert!(!shown.iter().any(|t| t.starts_with("bad")), "{shown:?}");
                let local = local.get().expect("the component ran");
                assert!(local.try_get().is_err(), "its owner stayed open");
            }
            Holder::Row => {
                assert!(!shown.iter().any(|t| t.starts_with("row 2")), "{shown:?}");
                assert!(shown.iter().any(|t| t.starts_with("row 1")), "{shown:?}");
                assert!(shown.iter().any(|t| t.starts_with("row 3")), "{shown:?}");
            }
        }
        if holder != Holder::Main {
            let ran = ran.borrow();
            // The one component that runs alone has no other hook.
            if when != When::LaterRunAlone {
                assert!(ran.contains(&"before") && ran.contains(&"after"), "other hooks: {ran:?}");
            }
            press(window, "add after");
        }
    }));
    if holder != Holder::Main {
        steps.push(step(move |window| {
            let shown = texts(&window.tree);
            let kept = if when == When::FirstRun {
                "before 0"
            } else {
                "before 1"
            };
            assert!(shown.iter().any(|t| t == kept), "{shown:?}");
            assert!(shown.iter().any(|t| t == "after 1"), "{shown:?}");
        }));
    }

    if let Err(panic) = drive(app, steps) {
        panic!("a panic left run_on, or a check failed: {panic}");
    }
}

/// Without the panic the scene runs, so the tests above reach what they say.
#[test]
fn the_hooks_of_the_scene_run() {
    for holder in [Holder::Main, Holder::Keyed, Holder::Row] {
        let hooks = Hooks::default();
        let app = Application::new().register::<Hooked>();
        let again = app.state(0);
        let given = hooks.clone();
        let app = app.window(
            Window::new().view(move |cx| scene(cx, holder, again, given.clone(), Rc::default())),
        );
        let ran = Rc::clone(&hooks.ran);
        drive(
            app,
            vec![
                step(move |window| {
                    assert!(window.take_errors().is_empty());
                    ran.borrow_mut().clear();
                    again.set(1);
                }),
                step({
                    let ran = Rc::clone(&hooks.ran);
                    move |window| {
                        assert!(window.take_errors().is_empty());
                        assert!(ran.borrow().contains(&"bad"), "{:?}", ran.borrow());
                    }
                }),
            ],
        )
        .expect("no panic");
    }
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn a_hook_panic_on_the_first_run_of_the_main_view() {
    a_panic_after_a_run_ends_only_its_holder(Holder::Main, When::FirstRun);
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn a_hook_panic_on_a_later_run_of_the_main_view() {
    a_panic_after_a_run_ends_only_its_holder(Holder::Main, When::LaterRun);
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn a_hook_panic_on_the_first_run_of_a_keyed_component() {
    a_panic_after_a_run_ends_only_its_holder(Holder::Keyed, When::FirstRun);
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn a_hook_panic_on_a_later_run_of_a_keyed_component() {
    a_panic_after_a_run_ends_only_its_holder(Holder::Keyed, When::LaterRun);
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn a_hook_panic_when_a_keyed_component_runs_alone() {
    a_panic_after_a_run_ends_only_its_holder(Holder::Keyed, When::LaterRunAlone);
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn a_hook_panic_on_the_first_run_of_a_table_row() {
    a_panic_after_a_run_ends_only_its_holder(Holder::Row, When::FirstRun);
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn a_hook_panic_on_a_later_run_of_a_table_row() {
    a_panic_after_a_run_ends_only_its_holder(Holder::Row, When::LaterRun);
}

/// A view whose hook removes the nodes below it: all of them, or only those
/// below its first child.
struct Clearing {
    whole: bool,
    content: View,
}

impl Component for Clearing {}

impl LowerToTree for Clearing {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let id = tree.push_view(parent, "")?;
        self.content.lower_to_tree(tree, id, registry)?;
        let whole = self.whole;
        tree.set_after_run(id, move |tree, id, _| {
            let content = tree.get(id).expect("live").children[0];
            let gone = if whole {
                vec![content]
            } else {
                tree.get(content).expect("live").children.clone()
            };
            tree.remove_nodes(&gone);
        });
        Ok(id)
    }
}

/// The hook of a node panics, and the hook of a node above it then removes that
/// node. The component that held it ends all the same.
fn a_later_hook_does_not_hide_who_panicked(whole: bool) {
    let hooks = Hooks::default();
    hooks.armed.set(true);
    let given = hooks.clone();
    let app = Application::new()
        .register::<Hooked>()
        .register::<Clearing>();
    let app = app.window(Window::new().view(move |cx| {
        let (hooks, after) = (given.clone(), given.clone());
        let bad = move |cx: Cx| {
            hooks.local.set(Some(cx.state(|| 0)));
            let content = View::new().child(hooks.bad());
            let clearing = Clearing { whole, content };
            View::new().child(Text::new("bad")).child(clearing)
        };
        View::new()
            .child(cx.component("bad", bad))
            .child(cx.component("after", move |cx| counter(cx, &after, "after")))
    }));
    let local = Rc::clone(&hooks.local);
    let check = step(move |window| {
        let errors = window.take_errors();
        let [ViewError::Panicked { component, message }] = errors.as_slice() else {
            panic!("errors: {errors:?}");
        };
        assert!(message.contains("boom"), "{message}");
        assert!(component.contains("bad"), "{component}");
        assert_eq!(texts(&window.tree), ["after 0"]);
        let local = local.get().expect("the component ran");
        assert!(local.try_get().is_err(), "its owner stayed open");
    });
    drive(app, vec![check]).expect("no panic");
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn a_hook_panic_on_a_node_that_a_later_hook_removes() {
    a_later_hook_does_not_hide_who_panicked(false);
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn a_hook_panic_below_a_node_that_a_later_hook_removes() {
    a_later_hook_does_not_hide_who_panicked(true);
}

// The other code of a component that a comparison calls.

#[derive(Clone, Copy, PartialEq, Debug)]
enum Call {
    BeforeCompare,
    Equality,
    /// From the first call on, which is while the run is checked.
    Remap,
    /// Only from the second call on, which is while the run is written.
    RemapWhileWriting,
}

#[derive(Clone)]
struct Trap {
    call: Call,
    armed: Rc<Cell<bool>>,
    remaps: Rc<Cell<u32>>,
    version: u32,
}

impl PartialEq for Trap {
    fn eq(&self, other: &Self) -> bool {
        assert!(
            !(self.call == Call::Equality && self.armed.get()),
            "boom in eq"
        );
        self.version == other.version
    }
}

impl RemapIds for Trap {
    fn remap_ids(&self, _: &Ids) -> Self {
        if self.armed.get() {
            self.remaps.set(self.remaps.get() + 1);
            assert!(self.call != Call::Remap, "boom in remap");
            assert!(
                !(self.call == Call::RemapWhileWriting && self.remaps.get() >= 2),
                "boom in remap"
            );
        }
        self.clone()
    }
}

impl Component for Trap {}

impl LowerToTree for Trap {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let id = tree.push_view(parent, "")?;
        tree.set_binding(id, self.clone());
        tree.set_binding(id, i64::from(self.version));
        match self.call {
            Call::BeforeCompare => {
                let armed = Rc::clone(&self.armed);
                tree.set_before_compare(id, move |_, _, _| {
                    assert!(!armed.get(), "boom before compare");
                });
            }
            Call::Remap | Call::RemapWhileWriting => tree.declare_ids::<Trap>(id),
            Call::Equality => {}
        }
        Ok(id)
    }
}

fn trap(call: Call, armed: &Rc<Cell<bool>>, version: u32) -> Trap {
    Trap {
        call,
        armed: Rc::clone(armed),
        remaps: Rc::default(),
        version,
    }
}

fn a_panic_while_comparing_is_reported(call: Call) {
    let armed = Rc::new(Cell::new(false));
    let app = Application::new().register::<Trap>();
    let version = app.state(0_u32);
    let given = Rc::clone(&armed);
    let app = app.window(Window::new().view(move |cx| {
        let armed = Rc::clone(&given);
        View::new()
            .child(cx.component("bad", move |_| {
                View::new().child(trap(call, &armed, version.get()))
            }))
            .child(cx.component("after", |cx| counter(cx, &Hooks::default(), "after")))
    }));
    let app = app.register::<Hooked>();
    let steps = vec![
        step(move |_| {
            armed.set(true);
            version.set(1);
        }),
        step(|window| {
            // A run that was thrown away may be reported too.
            let errors = window.take_errors();
            let panicked = |error: &ViewError| matches!(error, ViewError::Panicked { .. });
            assert!(errors.iter().any(panicked), "errors: {errors:?}");
            press(window, "add after");
        }),
        step(|window| {
            let shown = texts(&window.tree);
            assert!(shown.iter().any(|text| text == "after 1"), "{shown:?}");
        }),
    ];
    if let Err(panic) = drive(app, steps) {
        panic!("a panic left run_on, or a check failed: {panic}");
    }
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn a_panic_before_a_comparison_is_reported() {
    a_panic_while_comparing_is_reported(Call::BeforeCompare);
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn a_panic_in_the_equality_of_an_attachment_is_reported() {
    a_panic_while_comparing_is_reported(Call::Equality);
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn a_panic_while_ids_are_checked_is_reported() {
    a_panic_while_comparing_is_reported(Call::Remap);
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn a_panic_while_ids_are_written_is_reported() {
    a_panic_while_comparing_is_reported(Call::RemapWhileWriting);
}

/// A live tree must be either as before or as the new view says.
fn a_panic_while_comparing_leaves_no_half_written_tree(call: Call) {
    let armed = Rc::new(Cell::new(false));
    let pressed = Rc::new(Cell::new(0));
    let view = |version: u32| {
        let pressed = Rc::clone(&pressed);
        View::new()
            .child(Text::new(format!("first {version}")))
            .child(Button::new("go").on_press(move || pressed.set(version)))
            .child(trap(call, &armed, version))
            .child(Text::new(format!("last {version}")))
            .child(if version == 1 {
                View::new().child(Text::new("new"))
            } else {
                View::new()
            })
    };
    let screen = {
        let screen = Screen::default();
        let build = |version| {
            let mut spare = AppTree::new();
            let mut registry = LoweringRegistry::with_defaults();
            registry.register::<Trap>();
            let root = spare.root();
            registry
                .lower_boxed(Box::new(view(version)), &mut spare, root)
                .expect("lowers");
            spare
        };
        screen.apply(build(0)).expect("the first run applies");
        armed.set(true);
        let spare = build(1);
        let result = screen.apply(spare);
        armed.set(false);
        match (call, result) {
            // Found while the ids are checked, before the first write.
            (Call::Remap, Err(ReconcileError::Panicked { message, .. })) => {
                assert_eq!(message, "boom in remap");
            }
            (Call::Remap, result) => panic!("not refused: {result:?}"),
            (_, Ok(outcome)) => assert_eq!(outcome.panics.len(), 1, "{outcome:?}"),
            (_, Err(error)) => panic!("refused: {error:?}"),
        }
        screen
    };

    let button = common::buttons(&screen.live.borrow())[0];
    common::press_button(&screen, button);
    let live = screen.live.borrow();
    let trapped = common::below(&live, live.root())
        .into_iter()
        .find(|&id| !live.attachment_types(id).is_empty() && live.binding::<i64>(id).is_some());
    let binding = trapped.and_then(|id| live.binding::<i64>(id).copied());
    let shown = texts(&live);
    let state = (shown.clone(), pressed.get(), binding);
    let expected = if call == Call::Remap {
        (vec!["first 0".to_string(), "last 0".into()], 0, Some(0))
    } else {
        let texts = ["first 1", "last 1", "new"].map(String::from);
        (texts.to_vec(), 1, Some(1))
    };
    assert_eq!(
        state, expected,
        "texts, handler's version, the node's binding"
    );
    // The attachment that could not be translated is left out, and no other.
    let attached = live.attachment_types(trapped.expect("the trapped node"));
    let traps = attached
        .iter()
        .filter(|name| name.ends_with("Trap"))
        .count();
    let left_out = call == Call::RemapWhileWriting;
    assert_eq!(traps, usize::from(!left_out), "{attached:?}");
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn a_panic_before_a_comparison_leaves_a_whole_tree() {
    a_panic_while_comparing_leaves_no_half_written_tree(Call::BeforeCompare);
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn a_panic_in_the_equality_of_an_attachment_leaves_a_whole_tree() {
    a_panic_while_comparing_leaves_no_half_written_tree(Call::Equality);
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn a_panic_while_ids_are_checked_leaves_a_whole_tree() {
    a_panic_while_comparing_leaves_no_half_written_tree(Call::Remap);
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn a_panic_while_ids_are_written_leaves_a_whole_tree() {
    a_panic_while_comparing_leaves_no_half_written_tree(Call::RemapWhileWriting);
}

/// Two hooks of one component panic, and the component would load.
#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn two_panics_end_their_component_once_and_its_load_never_starts() {
    let loads = Rc::new(Cell::new(0));
    let hooks = Hooks::default();
    hooks.armed.set(true);
    let app = Application::new().register::<Hooked>();
    let (given, counted) = (hooks.clone(), Rc::clone(&loads));
    let app = app.window(Window::new().view(move |cx: Cx| {
        let (hooks, loads) = (given.clone(), Rc::clone(&counted));
        View::new()
            .child(cx.component("bad", move |cx| {
                let loads = Rc::clone(&loads);
                let _ = cx.resource(move || {
                    loads.set(loads.get() + 1);
                    std::future::pending::<Result<(), ()>>()
                });
                View::new().child(hooks.bad()).child(hooks.bad())
            }))
            .child(Text::new("rest"))
    }));
    drive(
        app,
        vec![
            step(move |window| {
                let errors = window.take_errors();
                assert!(
                    matches!(errors.as_slice(), [ViewError::Panicked { component, .. }]
                        if component.contains("bad")),
                    "errors: {errors:?}"
                );
                assert_eq!(texts(&window.tree), ["rest"]);
            }),
            step(move |_| assert_eq!(loads.get(), 0, "the load of an ended component started")),
        ],
    )
    .expect("no panic");
}

/// Refused while the ids are checked: the run goes, and both are said.
#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn a_panic_while_ids_are_checked_names_the_component_and_discards_the_run() {
    let armed = Rc::new(Cell::new(false));
    let app = Application::new().register::<Trap>();
    let version = app.state(0_u32);
    let given = Rc::clone(&armed);
    let app = app.window(Window::new().view(move |cx: Cx| {
        let armed = Rc::clone(&given);
        let version = version.get();
        View::new().child(cx.component("bad", move |_| {
            View::new().child(trap(Call::Remap, &armed, version))
        }))
    }));
    drive(
        app,
        vec![
            step(move |_| {
                armed.set(true);
                version.set(1);
            }),
            step(|window| {
                let errors = window.take_errors();
                assert!(
                    matches!(errors.as_slice(), [
                        ViewError::Panicked { component, .. },
                        ViewError::Discarded { .. },
                    ] if component.contains("bad")),
                    "errors: {errors:?}"
                );
            }),
        ],
    )
    .expect("no panic");
}

/// Each row ends, and the table counts the ones that are left.
#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn rows_that_panic_in_one_run_all_end() {
    let hooks = Hooks::default();
    hooks.armed.set(true);
    let app = Application::new().register::<Hooked>();
    let given = hooks.clone();
    let app = app.window(Window::new().view(move |cx: Cx| {
        let hooks = given.clone();
        View::new().child(Table::new().rows(
            cx,
            [1_u32, 2, 3, 4],
            |&id| id,
            move |_, id| {
                let cell = TableCell::new().child(Text::new(format!("row {id}")));
                let cell = if id % 2 == 0 {
                    cell.child(hooks.bad()).child(hooks.bad())
                } else {
                    cell
                };
                TableRow::new().cell(cell)
            },
        ))
    }));
    drive(
        app,
        vec![step(|window| {
            let errors = window.take_errors();
            assert_eq!(errors.len(), 2, "errors: {errors:?}");
            assert_eq!(texts(&window.tree), ["row 1", "row 3"]);
        })],
    )
    .expect("no panic");
}

/// Its own hook panics, and then an earlier sibling's hook takes its node away.
struct Remover(Rc<Cell<bool>>);

impl Component for Remover {}

impl LowerToTree for Remover {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let id = tree.push_view(parent, "")?;
        let armed = Rc::clone(&self.0);
        tree.set_after_run(id, move |live, id, _| {
            let parent = live.get(id).and_then(|node| node.parent);
            let next = parent.and_then(|parent| live.get(parent)?.children.get(1).copied());
            if let Some(next) = next.filter(|_| armed.get()) {
                live.remove_node(next);
            }
        });
        Ok(id)
    }
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn a_panic_of_a_node_of_the_main_view_that_is_gone_again_ends_the_main_view() {
    let hooks = Hooks::default();
    hooks.armed.set(true);
    let app = Application::new()
        .register::<Hooked>()
        .register::<Remover>();
    let given = hooks.clone();
    let app = app.window(Window::new().view(move |_: Cx| {
        View::new()
            .child(Remover(Rc::clone(&given.armed)))
            .child(given.bad())
            .child(Text::new("rest"))
    }));
    drive(
        app,
        vec![step(|window| {
            let errors = window.take_errors();
            assert!(
                matches!(errors.as_slice(), [ViewError::Panicked { .. }]),
                "errors: {errors:?}"
            );
            assert!(texts(&window.tree).is_empty(), "the main view stayed");
        })],
    )
    .expect("no panic");
}

// ---------------------------------------------------------------------------
// What a view no longer says, in a tree that was built through the registry
// ---------------------------------------------------------------------------

fn copying() -> Button {
    Button::new("Copy").copy_text("old")
}

/// Compare `live` with a view that has no copy command and say whether the
/// button still copies.
fn still_copies(screen: &Screen) -> bool {
    screen.run(Button::new("Copy")).expect("applies");
    let mut live = screen.live.borrow_mut();
    let button = common::buttons(&live)[0];
    mikui_core::components::element_command::dispatch(&mut live, button).is_some()
}

#[test]
fn a_command_lowered_by_the_registry_goes_with_the_view() {
    let screen = Screen::default();
    let root = screen.root();
    LoweringRegistry::with_defaults()
        .lower_boxed(Box::new(copying()), &mut screen.live.borrow_mut(), root)
        .expect("lowers");
    assert!(!still_copies(&screen));
}

/// Lowers its child itself, not through the registry.
struct Wrapper(Button);

impl Component for Wrapper {}

impl LowerToTree for Wrapper {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        self.0.lower_to_tree(tree, parent, registry)
    }
}

#[test]
fn a_command_of_a_child_lowered_by_its_parent_goes_with_the_view() {
    let screen = Screen::default();
    let root = screen.root();
    let mut registry = LoweringRegistry::with_defaults();
    registry.register::<Wrapper>();
    registry
        .lower_boxed(
            Box::new(Wrapper(copying())),
            &mut screen.live.borrow_mut(),
            root,
        )
        .expect("lowers");
    assert!(!still_copies(&screen));
}

/// The same child, in a window with a view.
#[test]
fn a_command_of_such_a_child_goes_in_a_window_with_a_view() {
    let app = Application::new().register::<Wrapper>();
    let copies = app.state(true);
    let app = app.window(Window::new().view(move |_: Cx| {
        let button = if copies.get() {
            copying()
        } else {
            Button::new("Copy")
        };
        View::new().child(Wrapper(button))
    }));
    let dispatch = |window: &mut RunningWindow| {
        let button = common::buttons(&window.tree)[0];
        mikui_core::components::element_command::dispatch(&mut window.tree, button).is_some()
    };
    drive(
        app,
        vec![
            step(move |window| {
                assert!(dispatch(window));
                copies.set(false);
            }),
            step(move |window| assert!(!dispatch(window))),
        ],
    )
    .expect("no panic");
}

// ---------------------------------------------------------------------------
// The cost of a long keyed list
// ---------------------------------------------------------------------------

/// Timed tests take turns, so that they do not slow each other down.
static TIMED: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// `time` of `large` items over `time` of `small`, from the best of up to three
/// runs of each. It stops as soon as that is below `limit`. The sizes take
/// turns, so that a busy moment of the machine hits both.
fn assert_in_proportion(small: u32, large: u32, limit: f64, time: impl Fn(u32) -> Duration) {
    let _turn = TIMED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut best = [Duration::MAX; 2];
    let mut ratio = f64::MAX;
    for _ in 0..3 {
        for (best, items) in best.iter_mut().zip([small, large]) {
            *best = (*best).min(time(items));
        }
        ratio = best[1].as_secs_f64() / best[0].as_secs_f64();
        if ratio < limit {
            return;
        }
    }
    panic!(
        "{large} items took {:?} and {small} took {:?}: {ratio:.1} times for {} times the items",
        best[1],
        best[0],
        large / small,
    );
}

/// The time from the start of the loop to the window with its first content.
fn mount(app: Application) -> Duration {
    let took = Rc::new(Cell::new(Duration::ZERO));
    let seen = Rc::clone(&took);
    let start = std::time::Instant::now();
    app.run_on(&mut TestPlatform::new(), move |cx: EventContext<'_>| {
        if matches!(cx.event, PlatformEvent::Started) {
            seen.set(start.elapsed());
        }
    })
    .expect("run");
    took.get()
}

fn item(cx: Cx, loads: bool) -> View {
    let text = if loads {
        let data = cx.resource(std::future::pending::<Result<(), ()>>);
        if data.loading() {
            "loading"
        } else {
            "loaded"
        }
    } else {
        "plain"
    };
    View::new().child(Text::new(text))
}

fn keyed_list(count: u32, loads: bool, wrapped: bool) -> Application {
    Application::new().window(Window::new().view(move |cx: Cx| {
        (0..count).fold(View::new(), |list, id| {
            let item = cx.component(id, move |cx| item(cx, loads));
            if wrapped {
                list.child(View::new().child(item))
            } else {
                list.child(item)
            }
        })
    }))
}

// Without more work per item the square is small next to the rest until the
// list is long, so these two compare sizes 16 apart: in proportion is about 16
// times the time, and the square is 256.

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "there is no clock")]
fn keyed_components_mount_in_proportion_to_their_number() {
    assert_in_proportion(2_500, 40_000, 30.0, |count| {
        mount(keyed_list(count, false, false))
    });
}

// Here sizes 4 apart are enough: in proportion is 4 times, the square 16.

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "there is no clock")]
fn ten_thousand_keyed_components_that_load_mount_in_proportion() {
    assert_in_proportion(2_500, 10_000, 8.0, |count| {
        mount(keyed_list(count, true, false))
    });
}

/// A list often puts each item in a box of its own.
#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "there is no clock")]
fn ten_thousand_keyed_components_each_in_a_view_mount_in_proportion() {
    assert_in_proportion(2_500, 10_000, 8.0, |count| {
        mount(keyed_list(count, false, true))
    });
}

/// On a later run every state and resource that was declared is found again.
#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "there is no clock")]
fn ten_thousand_resources_take_a_new_key_in_proportion() {
    assert_in_proportion(2_500, 10_000, 8.0, |count| {
        let app = Application::new();
        let version = app.state(0_u32);
        let app = app.window(Window::new().view(move |cx: Cx| {
            let version = version.get();
            (0..count).fold(View::new(), |list, id| {
                list.child(cx.component(id, move |cx| {
                    let data =
                        cx.resource_for(version, |_| std::future::pending::<Result<(), ()>>());
                    View::new().child(Text::new(if data.loading() { "new" } else { "old" }))
                }))
            })
        }));
        time_of_a_change(app, move || version.set(1))
    });
}

/// From `change` until the window has run for it.
fn time_of_a_change(app: Application, change: impl FnOnce() + 'static) -> Duration {
    let start = Rc::new(Cell::new(std::time::Instant::now()));
    let took = Rc::new(Cell::new(Duration::ZERO));
    let (from, seen) = (Rc::clone(&start), Rc::clone(&took));
    let mut change = Some(change);
    drive(
        app,
        vec![
            step(move |_| {
                from.set(std::time::Instant::now());
                change.take().expect("once")();
            }),
            step(move |window| {
                seen.set(start.get().elapsed());
                assert!(window.take_errors().is_empty());
            }),
        ],
    )
    .expect("no panic");
    took.get()
}

/// Rows of one table that come from the first call of two, and then from the
/// second.
fn table(count: u32, loads: bool, moved: State<bool>) -> impl Fn(Cx) -> Table {
    move |cx| {
        let (first, second) = if moved.get() { (0, count) } else { (count, 0) };
        let row = move |row: Cx, _| TableRow::new().cell(TableCell::new().child(item(row, loads)));
        Table::new()
            .rows(cx, 0..first, |&id| id, row)
            .rows(cx, 0..second, |&id| id, row)
    }
}

fn mount_rows(count: u32, loads: bool) -> Duration {
    let app = Application::new();
    let moved = app.state(false);
    mount(app.window(Window::new().view(table(count, loads, moved))))
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "there is no clock")]
fn table_rows_mount_in_proportion_to_their_number() {
    assert_in_proportion(2_500, 40_000, 30.0, |count| mount_rows(count, false));
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "there is no clock")]
fn ten_thousand_table_rows_that_load_mount_in_proportion() {
    assert_in_proportion(2_500, 10_000, 8.0, |count| mount_rows(count, true));
}

#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "there is no clock")]
fn table_rows_move_between_calls_in_proportion_to_their_number() {
    assert_in_proportion(2_500, 40_000, 30.0, |count| {
        let app = Application::new();
        let moved = app.state(false);
        let app = app.window(Window::new().view(table(count, false, moved)));
        time_of_a_change(app, move || moved.set(true))
    });
}

// ---------------------------------------------------------------------------
// Two buttons that a component gives one action
// ---------------------------------------------------------------------------

struct Pair(Rc<RefCell<Vec<&'static str>>>);

impl Component for Pair {}

impl LowerToTree for Pair {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let id = tree.push_view(parent, "")?;
        let fired = Rc::clone(&self.0);
        let shared = tree
            .actions_mut()
            .register_local(move |_| fired.borrow_mut().push("shared"));
        for label in ["one", "other"] {
            tree.push_button(id, label, ButtonVariant::Primary, "", Some(shared))?;
        }
        Ok(id)
    }
}

/// Lowered directly, then one of the two is compared with a new button.
#[test]
fn comparing_one_button_of_a_lowered_pair_keeps_the_other_handler() {
    let fired: Rc<RefCell<Vec<&'static str>>> = Rc::default();
    let screen = Screen::default();
    let root = screen.root();
    let mut registry = LoweringRegistry::with_defaults();
    registry.register::<Pair>();
    let pair = Box::new(Pair(Rc::clone(&fired)));
    registry
        .lower_boxed(pair, &mut screen.live.borrow_mut(), root)
        .expect("lowers");
    let [one, other] = common::buttons(&screen.live.borrow())[..] else {
        panic!("two buttons")
    };
    let new = Rc::clone(&fired);
    let spare = screen.build(Button::new("changed").on_press(move || new.borrow_mut().push("new")));
    let node = common::buttons(&spare)[0];
    let mut retired = mikui_runtime::tree::Retired::default();
    mikui_runtime::reconcile::reconcile_node(
        &mut screen.live.borrow_mut(),
        one,
        spare,
        node,
        &mut retired,
    )
    .expect("applies");
    common::press_button(&screen, one);
    common::press_button(&screen, other);
    assert_eq!(*fired.borrow(), ["new", "shared"]);
}
